# Time warp (design; **phases 1 to 6 of section 6 built 2026-12-20 to 22**, phase 7 not; drafted 2026-12-16, the owner's answers of 2026-12-20 written in, the last two included)

Step after step 4 of `many-bodies-options.md` (rails told to clients once, `rail-messages-spec.md`). The owner wants the date set to anything, the rate at which time advances for rails
changed, and ships in atmospheres or landed **not** to have their motion affected; crops to grow quickly before a player's eyes while dropped items do not vanish faster (item expiry is a
performance feature, not a copy of anything real). Labels: **[verified]** I read it in the code or ran it; **[belief]** I reason it; **[mine]** a choice of mine, for the owner to change.

## 1. Decided (the owner, 2026-12-20)

| | Decision |
|---|---|
| Nature and housekeeping | Processes of nature run in universe time (elapsed time and the sky date, section 3), **a furnace among them**; a player's motion and actions and the server's housekeeping (expiry, bans, timers) run in play time. |
| Setting the date back | Changes **only the sky**: nothing that has grown or burnt goes back. |
| Rates | Up to **a billion**: 0 (pause), 1, 10, 100, ... 1,000,000,000. Integers, no reverse, no slow motion. The cap is a server setting. |
| Atmosphere and orbit | In the atmosphere a ship is **not** on a rail. **Anywhere above it** a ship can be on one, however low; a rail that stays inside the planet's sphere of influence is a stable orbit and **is** sped. Entering the atmosphere takes the ship off its rail. |
| One universe | A player in an atmosphere plays at normal speed and watches the universe outside change fast. They see **the same** universe and the same progress of nature as everyone. Physics at normal speed beside a racing sky looks unrealistic, **and that is accepted**, so that **no multiple timelines and no merging of time is ever built**. |
| What holds a warp back | A free thing carried by nothing and on no rail (**a ship thrusting above the atmosphere**, a player outside one there) holds it at 1, and is named; a ship quiet for 1 s is settled onto a rail. **For a start**: letting such a ship carry on at normal speed while the universe races may be added later. |
| Fast days | The picture never cycles fast: the sun is smeared into its arc, the sky holds a steady twilight, stars are trails; a client setting. |
| Saving and joining | Universe time is saved, the rate is not; a joiner is told the rate. |
| Dates | **Historical dates are promises**: the planets and the Moon within a tenth of a degree from 3000 BC to 3000 AD; a date outside that may be set and is called approximate. |
| Telling the player | The date and rate are on the screen while the rate is not 1; a chat line at each change names who made it. |
| Who | A permission (`engine:time`), operators by default. |

## 2. What was true in the code before phase 1

- **[verified] One clock does two jobs.** `WorldData::clock` (whole ticks since the world was made, saved as `engine:clock`) is what rails and the sun are a function of, **and** it is the `now` of the plugin host: bans and mutes, forms,
  shared commands, script timers (about 30 call sites in `engine/plugin_host`). A warp that moved it would expire every ban and timer at once.
- **[verified] Nothing moves it but one a tick** (`Server::step`); `WorldClockSet` (protocol 23) tells a client of a jump; there is no command or rate.
- **[verified] A planet carries by displacement, not by turn** (`ServerWorld::carry`): nothing is carried by a spin.
- **[verified] What a planet carries** is what is inside its sphere (1.5 times the reach of its ground, at most the reach plus 120 km), and **an orbit may not come lower than that** (`is_not_too_low`, `least_to_go_round`).
- **[verified] The simulation has no atmosphere.** The word is the renderer's (light and sky); no body has a height of air. It is new data of a body.
- **[verified] Leaving a sphere of influence is already exact at any rate**: `Orbit::leaves_at` finds the instant in closed form, independent of the tick rate, and the ship is on the right orbit at every tick however many spheres it has crossed since the last (`hand_over.rs`).
- **[verified] Entering one is found by looking each tick** (a railed ship in another body's sphere is taken off its rail, `coasting.rs`): section 4, **an encounter can be jumped over**.
- **[verified] Server and client agree on a rail's place to the bit up to tick 10^18** (`rail_on_a_client.rs`; 1.6 thousand million years at 20 a second). That is agreement, not accuracy.
- **[verified] Crops and item expiry do not exist** in the code.
- **[verified, measured 2026-12-20] The Cosmos sky is wrong away from the year 2000**, the Moon grossly. Direction as seen from the Earth, against JPL Horizons, in degrees (`docs/history/spikes/time_warp/cosmos_drift.py`; the Moon and the Sun are half a degree wide):

  | Date | Sun | Moon | Mars | Jupiter |
  |---|---|---|---|---|
  | 1066-10-14 | 1.83 | 75.2 | 2.67 | 12.05 |
  | 1600-01-01 | 0.76 | 129.7 | 2.28 | 6.56 |
  | 1900-01-01 | 0.19 | 123.3 | 0.27 | 1.15 |
  | 1969-07-20 | 0.06 | 12.7 | 0.16 | 0.37 |
  | 2000-01-01 | 0.00 | 0.73 | 0.00 | 0.10 |
  | 2026-12-20 | 0.05 | 116.8 | 0.12 | 0.35 |
  | 2100-01-01 | 0.19 | 125.8 | 0.42 | 1.19 |

  Clock 0 is 2000-01-01 12:00 TT (`tools/make_cosmos_bodies.py`). The Moon's month is 0.47 percent long (it is worked out from the Earth's mass alone), and its orbit's plane and nearest point do not turn.

## 3. The model

**Three times [mine].**

| | Play time | Elapsed time | Sky date |
|---|---|---|---|
| Moves | one a tick | `rate` a tick, **only forward** | `rate` a tick; set to any date, forward or back |
| Set forward | no | advances by as much | advances |
| Set back | no | **unchanged** | goes back |
| Drives | physics, actions, expiry, bans, timers, scripts | crops, furnaces, growth, decay, weather, **and the rails of ships** | planets, moons, the sun, the stars |

**A ship's rail runs on elapsed time and a natural body's on the sky date [mine]**, so that setting the date back never drags a ship back along its orbit (and across a hand-over it has made): a ship round the Earth goes where the Earth goes and keeps its place on its orbit; a ship round the Sun stays while the planets move back.

A process that is a function of the time it was started at (a crop's `planted_at`, a furnace's) costs nothing per tick and runs where nobody is.

**Where a ship is.** *Landed or in the atmosphere*: in the planet's frame, play time, **turning with the planet**. *Above the atmosphere* (above the ground and a margin, for a body with none): on a rail if it is quiet, elapsed time; an orbit that dips into the air is a rail **until the instant it enters**, found in closed
form as the hand-over is, so that it does not depend on the rate, and from then the ship is in the planet's frame. *A rail that leaves the sphere of influence* is handed over as today and goes on warping **[mine: the owner spoke of stable orbits; I take an escaping ship to be sped too]**.

**The turning carry [mine, corrected in phase 2]**: a jump of the date (and later a rate) turns a planet far more than a tick of play does, so what is near it must be turned with it, or a player is left in space and a ship inside the ground. **At the pace of play nothing changes.** My earlier text said nothing was carried by a spin today and that this would give an eastward launch the Earth's 465 m/s: that was wrong. What stands on the ground is carried by the ground (players are aboard the planet's frame, ships meet its turning surface), so it has that speed already. At a rate the ground must still be met as turning at the pace of play (phase 4).

**Cost [belief]**: a rate costs no more than 1 (a rail is a function of the time). At a billion, 31.7 years pass each second of real time and a tick is 1.6 years: the Earth is somewhere else on its orbit every tick, so **the smoothing of the sky must cover every body drawn**, not the sun alone.

## 4. Encounters at high rates

A railed ship entering a moon's sphere is found only if a tick falls inside the visit. At 1x it always does; at a billion a ship passes through the Moon's sphere between two ticks and is not pulled. **The outcome would depend on the rate**, which "the same progress of nature" forbids.
**[mine] Compute the instant of entry when the orbit is made** (deterministic root finding on the distance of two rails; harder than leaving a sphere, its own probe first). Slowing the warp near an encounter, as other games do, would let one ship slow everyone. **Built** (phase 5, section 12).

## 5. Historical dates

**Two-body rails cannot keep the promise** (section 2): no choice of elements does, since the Moon's orbit turns under the Sun's pull. Natural bodies need their places from an ephemeris:

- **(a) Computed series [mine]**: VSOP87 for the planets and a truncated lunar theory (ELP), evaluated with `libm` (deterministic), small. Measured below.
- **(b) Tables from JPL DE440/441** as data: **[belief]** metres of accuracy; about 100 MB for 1550-2650, gigabytes for tens of thousands of years.

**Measured 2026-12-22** (`docs/history/spikes/time_warp/ephemeris_probe.py`: VSOP87A and ELP2000-82B from `ftp.imcce.fr`, downloaded with the owner's yes, against JPL Horizons every 997 days from 3000 BC to 3000 AD). **(a) keeps the promise, with fitted corrections.** As published, the planets are within 0.09 degrees (Saturn worst, at 3000 BC) but **the Moon is 0.89 degrees out at 3000 BC**, mostly its tidal slowing (-0.92 arcseconds a century squared). Six numbers on the Moon's mean longitude, perigee and node bring it to 0.008 degrees; fifteen each on Jupiter's and Saturn's longitudes, at the period of their resonance, bring them to 0.007 and 0.025. **What ships** is every term over 1e-5 au (the planets, some 3,000 terms in all) and over 1 arcsecond (the Moon, 187): **the worst of any body in any millennium is 0.026 degrees**, a quarter of the promise. The files state no licence; the trimmed numbers go into the repository (the owner's yes, 2026-12-22).

Both make a **new kind of rail** for natural bodies; ships' rails do not change. The Earth's turn at a date needs a real rotation angle and, over centuries, the turn of its axis. **Calendar [mine]**: Julian before 15 October 1582, Gregorian from then, as historians and JPL write dates (my draft said Gregorian throughout, which would have broken historical dates by days). Ancient eclipses' paths on the ground are not to be promised: the Earth's rotation then is only known to within minutes.

## 6. Order of building [mine] (each: tests first, the checks, a commit)

1. **Split the clocks with no change in behaviour** — **built** (section 8). Play time stays the clock; elapsed time and sky date beside it, equal at rate 1; every rail, sun and client reader moves over. A test that a ban does not expire when the date jumps.
2. **The turning carry** — **built** (section 9): what is near a planet is turned with it by a jump of the date.
3. **The atmosphere** — **built** (section 10): its height on a body; rails above it however low; entry into the air computed.
4. **Rate and date** — **built, but for the drawing of the sky at high rates** (section 11): messages (protocol 24), the welcome, `/time`, settle and hold. The end-to-end test: a landed player and a jump of a year, the player's place against the ground the same bits before and after.
5. **Encounters** (section 4) — **built** (section 12).
6. **Historical dates** (section 5), then the comparison of section 2 run again as its test — **built** (section 13).
7. Later, if wanted: the server setting that holds everyone at 1 while anyone is in an atmosphere.

## 7. Open

No question is open with the owner. To be measured before it is promised: that the computed series reach a tenth of a degree from 3000 BC to 3000 AD, and what they cost (section 5).

## 8. Phase 1 as built (2026-12-20)

- **Names.** `WorldData::clock` is play time (unchanged, so bans and timers are untouched); `elapsed_time()`, `sky_date()`, `times()` and `set_date()` are new (`WorldTimes`). `ServerWorld::set_date` and `Server::set_date` set the date; **no command does yet**.
- **Saved** as `engine:universe_time`, only in a world whose date has been set: how far elapsed time is ahead of play time, and the sky date ahead of elapsed time, so that a build that does not know the section keeps them that far apart.
- **Rails**: `RailTimes` gives natural bodies (ships with terrain) the sky date and other ships the elapsed time. A hand-over takes the planet at its own time at the instant the ship leaves (`Orbit::handed_over_between`).
- **The wire**: what was `world_clock` and `WorldClockSet` is now `sky_date` and `SkyDateSet`, signed; the same bytes for a date after the world began, so the protocol stays 23 until the rate is added.
- **The window** smoothed its frames by the world clock, which a jump of the date would upset; it counts ticks now.
- **For phase 4**: `ServerWorld::rails_are_at` takes the times of the last tick to be one less than now, which holds at a rate of 1 only; with a rate, the step must keep what they were.

## 9. Phase 2 as built (2026-12-20)

- **A jump is one rigid move** (`server_world/date_jump.rs`): `set_date` itself puts the planets of the levels that have something in them at the new date, and moves and turns everything each carries with it: entities, ships (place, facing, speed against the planet, spin). What is aboard is in its frame and needs nothing. Ticks carry by displacement alone, as before.
- **Who keeps a state of their own** is told once (`take_date_jump`): a player's body in a level is moved and turned by it.
- **Nothing is felt** across a jump: a body aboard a ship is moved in the tick of one as it was in the tick before (in the ship's axes), and a jointed group's physics frame begins to go with its planet again (`date_jumps`).
- **Not yet, for phase 4** (a rate jumps every tick, not now and then): the ground must be met as turning at the pace of play while the world turns it faster (today the planet's spin in the physics is the rail's, which is the pace of play already, and a rate must keep it so); and a body aboard a ship on a rail would be moved by what it felt before the warp began, for as long as it lasts.
- **Not looked at**: a player who is away when the date jumps comes back at the old place in the world, not the same place over the ground (as they do today when a planet has gone on while they were away).

## 10. Phase 3 as built (2026-12-20)

- **The air** is one number of a planet, how far from its middle it reaches (`GridTerrain::atmosphere_radius`, the `atmosphere_radius` of a body file; `server_world/coasting/air.rs`). Where a planet has none, or less than
  its ground, the reach of its ground and 64 voxels stand for it. A planet carries at least as far as its air. Cosmos gives Venus, the Earth, Mars and the giants air; **the first planet of a new game has none**.
- **Rails**: a ship may go on one anywhere above the air, also inside what the planet carries (a ship on a rail is carried by nothing). **What counts is where the ship is, not how low its path goes**: a path that drops
  into the air is a rail until it does (`Orbit::falls_to`, the closed form beside `leaves_at`, on the same grid of 2^-31 of a second), and then the ship is off it.
- **Coming down**: at the pace of play it is left where the last tick put it and goes on as the physics has it. Where the date has jumped past the instant, it is put where it came in and turned with the planet's ground
  from then to now, so where it comes down does not depend on how the time went by.
- **This changes play now, at the normal pace.** Before, nothing inside what a planet carries (one and a half times the reach of its ground) went on a rail: a ship or a chain falling freely high over the ground was the
  physics'. Now, after a quiet second above the air, it rides a rail until it comes down into the air. Three tests that watch the physics with something falling from high up give their planet air for it.
- **A prediction** of a path ends where it comes into the air (`PredictionEnd::ComesDown`).
- **Not built**: anything in the air itself (no drag, no heat); the player is not told where the air begins.

## 11. Phase 4 as built (2026-12-21)

- **The rate** (`server_world/time_rate.rs`): a tick of play brings `rate` ticks of the elapsed time and the sky date (`WorldData::advance_at_rate`), and one of play time. It is a whole number from 0 to what the server allows
  (`ServerConfig::max_time_rate`, a billion by default); 0 stops the sky. **Not saved** (a world starts at 1), told to a client that joins.
- **What a planet carries is turned by what the physics does not**: the physics goes on seeing the planet turn at the pace of play, and the world turns what is carried by the rest (`rate - 1` ticks of the planet's spin, nothing at
  a rate of 1, so that ordinary play runs the same arithmetic as before; it is turned once in a tick however often the rails are put). Players' bodies are told of the turn as of a jump of the date. A test compares what stands on, hangs over and falls
  toward a planet after a hundred ticks at 1, 100 and 1,000: the same places against the ground.
- **What holds a rate back**: a free ship, or a player out in a level, that nothing carries and no rail has, in a level with a planet on a rail: the rate is 1 while one exists, and everyone is told who (the first of them). A ship left alone
  for a second **of play** goes on a rail and holds no more. A ship that has just come into the world holds it for the one tick before it is known to be carried. Held ships (held, frozen) hold nothing.
- **The wire (protocol 24)**: `TimeRateSet { rate }`, the first message of the tick in which the rate changes, and to a joiner right after the welcome when it is not 1; the client adds the rate to the sky date at the end of each tick. A date that
  is set is still told (`SkyDateSet`). (I did not change `Welcome`: a joiner is told the rate by the message, which kept the change small.)
- **`/time`**: `/time` shows the date (counted from the day the world began, **with no calendar**: that is phase 6) and the rate; `/time rate N`, `/time set AMOUNT [UNIT]` and `/time skip AMOUNT [UNIT]` are for ops (`engine:time.rate` and the like).
  Everyone is told in chat who set what. The screen shows `time xN | date` while the rate is not 1.
- **Not built**: **the drawing of the sky at a rate**: the sun and the planets are drawn at the date of the last tick, so at a high rate they jump each tick (the spec accepts a smeared sky; the smoothing it asks for, over every body drawn, is not there, and
  I could not look at a window); **the felt weight aboard a ship on a rail while a rate goes on** is what it was
  in the tick before the rate began (a ship that thrusts during it is not felt: it holds the rate anyway).

## 12. Phase 5 as built (2026-12-22)

- **The instant of entry** is searched for (`wide_kepler::Meeting`; `world_storage::rail::Approach`): the first instant on the grid of 2^-31 of a second at which the ship is within the sphere of a body that goes round what the ship
  goes round. It steps on by no more than the two orbits allow the gap to close (**conservative advancement**: a bound on the pull gives how fast the gap can close, so a step cannot jump over a visit), works in `f64` far from
  the sphere and in wide numbers near it, and ends by halving. The answer is a function of the two orbits, the distance and where the search began, so it does not depend on the tick rate, the time warp or how the search was cut into pieces.
- **The hand-over down** (`Orbit::handed_down_between`, `server_world/coasting/encounters.rs`): at that instant the ship goes on a rail round the body, as one that leaves a sphere goes on round what the planet goes round.
  It stays on rails, so it **holds no warp**. Where the body's air reaches past its sphere, to come to it is to come down (there is no rail round the body).
- **This changes play at the pace of play too.** Before, a ship on a rail that went into a moon's sphere was taken off its rail and became the physics'; now it rides a rail round the moon.
- **What it costs.** A look (where the two are, and how far the next may be) is 2 to 3 microseconds (release, measured on a century of an orbit that misses the Moon: 53,355 looks, 139 ms). The searches of all ships share
  2,000 looks a placing of the rails (at least 16 a ship), about 5 ms; a ship that is farther behind keeps its rail and catches up at the next placing, and is handed over at the instant it crossed whenever that is found.
  At a rate of a billion one ship passing round the Earth and Moon needs about 850 looks a tick (calculated from the same measurement), so two or three such ships are followed and more fall behind.
- **Behind means late, not wrong**: the instant is the same, but the ship is on its old orbit until it is found, and a ship coming into air is put there late. No message says that a ship is behind.
- **Visits do not make an orbit wide** (the owner's rule, built after this phase, `decisions/world-and-sky.md`): a ship that meets a moon again and again, as a high rate lets it, stays at 128 bits unless a player asked for a path further ahead. (As this phase was first pushed, each hand-over added 32 bits, and a hand-over cost 19 ms after 126 visits and 177 ms after 510.)
- **A date set back** starts the searches again from then (`WorldData::sky_set_back_at`, saved): before it the bodies were not where their rails now say, and nothing is come to in the past. A body that changes (its mass, its path)
  is searched for from where the ship has been looked at to, never earlier. **One case this does not cover**: the searches are not saved, so after a restart they begin at the start of the ship's orbit; a moon whose mass was changed
  between then and the restart would be searched over that time with its new sphere. The same is what a restart costs: each ship's search catches up at the budget's rate, which for an orbit of minutes that is months old is some seconds.
- **A predicted path** shows entries. It follows an orbit for 8 of the longest periods at most (and 40,000 looks), and says `PredictionEnd::NothingAsFarAsSearched` where a body may yet be come to past that.
- **Not built**: a free ship inside a moon's sphere where the planet pulls more is still not put on a rail (it is there as `planet_that_pulls_most` picks it, then refused for the moon), so it holds the warp until it drifts in or out
  (as before this phase). Entering is looked for only among the bodies that go round what the ship goes round (a moon of a moon is come to from its moon's sphere, not from the planet's).

## 13. Phase 6 as built (2026-12-22)

- **The places** (`engine/ephemeris`, `tools/make_series.py`, `tools/data/series/`): VSOP87A for the eight planets and ELP2000-82B for the Moon, trimmed and corrected as section 5 says, evaluated with `libm`. **The series is part of the body's rail**
  (`Orbit::series`): saved with the world, told to a client in the rail's bytes, with no table of theories on either side, and open to any pack (`rail.series` in a body file). The orbit's ellipse stays and says how large the path is and how long it takes
  (the sphere of influence, the search for meetings, the line on the map). Outside the dates a series is made for it goes on at the steady rate it had at the end.
- **Encounters** follow the series (`wide_kepler::Followed`): the search's bounds are the ellipse's, a tenth wide of them; the bodies stray by 0.04 at most (Neptune's pull), and a test holds them to 0.08 over all their dates.
  The hand-over takes the body from its series too (it took it from the ellipse at first: a test caught it).
- **The Earth's turn** (`rail::Precession`): its axis goes round the ecliptic's pole in 25,772 years, its day is counted from the equinox (86,164.0905 s), and at time 0 its meridian of longitude 0 (the body's +x) is where Greenwich was.
  Against JPL Horizons at eleven dates the Sun stands within 0.24 degrees of height and 0.84 of right ascension from 3000 BC to 3000 AD (the tilt is not changed, and was 0.6 degrees more in 3000 BC), and near today is over the longitude it is really over.
- **The calendar** (`world_storage::CalendarTime`, `SkyCalendar`): Julian before 15 October 1582, Gregorian from then, BC years, noon of 1 January 2000 at tick 0, and the time of day is the sky's steady clock's (TT, so 64 to 70 seconds ahead of civil
  time today, and hours ahead in antiquity). A world has a calendar **if its sky has a series**: the world file remembers it (`engine:sky_calendar`), the welcome says it, `/time set 1969-07-20 20:17` and `44BC-03-15` set it, and `/time` and the screen say days.
  A date outside those every series is made for is called **approximate**. A world with no series says amounts of time, as before.
- **The wire (protocols 25 and 26)**: a rail may carry a series and a turn of its axis and may be 256 KiB (25); the welcome says the calendar (26).
- **Checked against JPL** through a new world, at thirteen dates the corrections were not fitted to (`tests/cosmos_series.rs`): the worst direction from the Earth is 0.024 degrees (Neptune), the Moon's 0.0024.

**Not done**: the ground of no body is its real ground, so only the Earth's turn is real and no map is; the other bodies turn about a fixed axis from an angle of nothing (the Moon keeps one face to the Earth, not its real one); the tilt of the Earth's
axis stays today's; nothing models the unsteadiness of the Earth's turning, so where an ancient eclipse fell on the ground is not promised; a ship's own rail knows nothing of the Sun's pull on the Moon (the Moon it goes round moves as the real one, and its month against the ship's ellipse is 0.47 percent off the mass's).

