# World file format (version 1)

Implemented by `engine/world_storage` (container, engine sections) and `engine/voxel_grid` (brick encoding).
The governing rule: **loading and saving a world must never lose data, even when the plugins that wrote it are not
installed.** All integers are little-endian unless stated; "varint" is unsigned LEB128, "zigzag" is a signed varint, a
"string" is a varint byte length followed by UTF-8, and an "identifier" is a string holding `namespace:name`.

## Container

```
magic "VOXUNAMI" (8 bytes) | container version (u32, currently 1) | section count (varint)
per section: identifier | section version (varint) | payload length (varint)
             | CRC-32 of identifier text, version (u32) and payload (u32) | payload
```

Sections have distinct identifiers. The checksum covers the identifier and version as well as the payload, so any
single damaged byte anywhere in a section is detected. Unknown sections are carried along untouched.

## Engine sections (all version 1, except `engine:generators`, which is version 2, and the sections that hold poses, which are version 4)

**Poses (2026-10-23, Phase 38a).** An orientation is four `f64` (it was four `f32`), so that a turned planet is placed exactly (an `f32` turn can put a point 5 x 10^7 m out
by metres, measured). The sections that hold poses are `engine:entities`, `engine:grids` and a ship file's `engine:grid_flight`: this program writes them as version 4 and reads no other. A version it does not know is refused. The other sections are still version 1.
**Positions and speeds (2026-11-02).** The offset of a position inside its brick is three `f64` (it was three `f32`), and so are the six speeds of a ship in its `engine:grid_flight`: nothing that is physics is rounded to `f32` in a file (version 3 had the `f32` offset, with the coordinate of three wide integers; 2 had `f64` orientations, and 1 `f32` ones). Old worlds are not read: until a first release there is no upgrade code, and the version is what shows what can be removed then.

A world file has a list of levels, in `engine:levels`. Files written before levels existed have an `engine:generators` and
an `engine:override_bricks` instead, which describe one level; they load as a world of one level that the game names, and
are saved in the new form. A file with both is refused.

Everything else in the file refers to content by *file id*: an index into a registry table below.

| Section | Contents |
|---|---|
| `engine:header` | world seed (`u64`), engine version text |
| `engine:registries` | count, then per registry kind: identifier, entry count, the entries' identifiers in file-id order |
| `engine:channels` | count, then per channel: identifier, default value (`u32`), value kind (`0` number, or `1` + the registry kind its ids come from) |
| `engine:generators` | default terrain generator (identifier), assignment cube level (`u8`), leaf count, then per leaf of the generator-assignment octree, in Morton order: one varint, (generator file id plus one, `0` = unassigned) times 64 plus the cube's level. The leaves tile the whole space, so each leaf's place follows from the levels before it. A leaf count of 0 means no assignments are given (a description of a world's shape). Version 1, which this program still reads, gave each leaf's origin x, y, z (zigzag) and level (`u8`) before its generator number, about ten times the size. |
| `engine:levels` | count (at least 1), then per level in order, the first being the main level: its identifier, its generator setup as length-prefixed bytes (the payload of `engine:generators`, version 2), and its edited bricks as length-prefixed bytes (the payload of `engine:override_bricks`). Level identifiers are distinct. |
| `engine:entities` | the entity counter (varint: the id the next entity gets, never reused), a count, then per entity in strictly increasing id order, each id below the counter: id (varint), kind (identifier), pose (grid id varint; brick x, y, z zigzag; three `f32` offsets in [0, 32); four `f64` of a unit quaternion since version 2 of the section, four `f32` in version 1), a reserved byte (0 now; 1 will mean a world-space fallback pose follows, for an entity in a grid that is not a root grid, and is refused until then rather than dropped), and its components (a count, then identifier and length-prefixed bytes, in order of identifier). Written only when the world has entities or has had any, so a world that never had any is the same bytes as before; not in a description. Entities of kinds, and components, that no loaded plugin has are kept unread. |
| `engine:override_bricks` | count, then per brick in strictly increasing coordinate order: x, y, z (zigzag), length-prefixed brick bytes |
| `engine:generator_recipes` | the terrain generators that are data: a count, then per recipe, in the order they were added to the world: the instance name (the name the generator has in the table of generators), the family (code that makes generators from parameters) and the parameters (length-prefixed bytes, whose form the family decides). Instance names are distinct. Written only when the world has any, and **also in a description** (a client makes the same generators from it); a world without any is the same bytes as before. A family the loading program lacks, or one that refuses the parameters, leaves a placeholder in the table (reported) and the recipe is kept and written back as it was read. A recipe that names a generator the program makes itself refuses the file. Phase 40b. |
| `engine:clock` | the world's clock: whole ticks since the world was made (one varint; a tick is a twentieth of a second). Written after `engine:entities` only when the clock is not 0, so a world that has not ticked is the same bytes as before; not in a description (a client is told the time another way, when anything needs it). A file without it is at tick 0. Trailing bytes are refused. Phase 40a. |

| `engine:secret_fingerprints` | the fingerprints of the secrets of the world's materials, in the order it came to use them: a count (at least 1), then 32 bytes each, no two the same. Written only for a world with materials (2026-11-29); not in a description. The secrets are in the private file, below. |

The generator table is the registry kind `engine:terrain_generator`.

**A ship file's `engine:grid_terrain`** (optional, version 3: the mass is an `f64`, 2026-11-02; Phase 39a): for a planet, the terrain generator version that makes the bricks the ship does not store, by name (an identifier, looked up in the reading world's generator table like the content of a
channel), the box of bricks it makes (the lowest and the highest corner, each three zigzag varints) and the mass in kilograms (`f64` bits since version 3; finite and not negative). The ship's `engine:ship` section then holds only its edits. A file with no such section is a ship that
nothing generates.

**A ship file's `engine:rail`** (optional, version 3; Phase 40d; version 2 of 2026-11-02 added ellipses and version 3 of 2026-11-03 made the elements of an orbit wide numbers; versions 1 and 2 are not read): for a ship on rails, how it moves, as a function of the time of the world (`engine:clock`): a byte of flags (1 a spin, 2 an orbit, 4 the orbit has a start, 8 it has a place in a path); the spin's axis (a unit vector), period and angle; the orbit's centre (a byte, 0 and a point of the level (three `f64`s, the bits little-endian) or 1 and the number of another ship, which has a lower number), then the normal (three numbers), radius, period, phase, ratio (1 - eccentricity: from 2^-64 to 1 for an ellipse; **from -2^-64 to -2^64 for a hyperbola**, E16) and periapsis (radians; a circle has a ratio of 1 and a periapsis of nothing), **each a wide number of 128 bits or more in its one saved form**: a varint of its precision in bits, a byte (0 for zero, 1 above, 2 below), and for a number that is not zero the exponent as a zigzag varint and the mantissa as a length-prefixed run of little-endian bytes, the value being the sign times the mantissa times 2 to the exponent; the mantissa is odd and has no zero byte on top, so a number has one encoding, and any other is refused. A double widened to 128 bits is `8001`, the sign, the exponent and a few bytes. The spin's axis, period and angle are still `f64`s. Seconds and radians; a negative period goes the other way. **Two optional parts of an orbit, flags 4 and 8 of the first byte** (E16 phase B; a rail without them is what it was, byte for byte): flag 4 (the orbit starts at a time, `Orbit::since`) adds, after the orbit's numbers, the time as a wide signed integer (a length byte and the zigzag bytes, `write_wide_signed`) of units, under 2^96 either way, and a varint of how many units make a second (above nothing, under 2^32); flag 8 (the orbit is some sphere changes along a path and a prediction was asked for, `Orbit::changes` and `Orbit::predicted`) adds two varints after that, the changes gone through and the changes asked for, not both nothing. Both only with an orbit. A ship with no rail has no such section, so its file is what it was; a ship file is refused if the section is damaged, has a spin axis that is not a unit vector, an orbit that `Orbit::from_elements` refuses (a normal of nothing, a radius that is not above nothing or is over 2^120 voxels, a ratio outside 2^-64 to 1 or -2^-64 to -2^64 (no ratio of nothing: a parabola), a period outside 2^-20 to 2^80 seconds either way, a periapsis over 2^63 radians, or a phase over 2^63 radians for an ellipse and over 2^120 for a hyperbola), a number in a form that is not the one, or is of another version. (A normal need not be a unit vector.) The place in the file's flight section is where the ship was when it was saved; a ship on a rail is put where its rail says in the first tick after it is in memory.

**The world file's list of ships** (`engine:grids`) gives each ship a flags byte after its file's checksum: bit 0 is that it waits for those aboard, bit 1 is that it has terrain (a planet; Phase 39f), **bit 2 is that it was on a rail when it was put away** (2026-11-09: it is brought in whatever the distance, as a planet is). A byte over 7 is refused. A world from before the second or the third bit reads as it always did (a bit it does not have is not set), and a world with a planet is not read by a program from before it.

A **brick** is its channel count (`u16`) then each channel's storage: tag `0` uniform (`u32`); tag `1` paletted (palette
length `u16`, 2 to 256; index width `u8`: 1, 2, 4 or 8; palette `u32`s; `512 x width` packed `u64` index words); tag `2`
dense (32768 `u32`s). Storage is always written in its minimal form, so equal contents give identical bytes.

Terrain that the generator reproduces is **not** stored. A brick in `engine:override_bricks` replaces the generated
one completely, and is only stored if it differs from what the generator makes (`WorldData::prune_unmodified_overrides`).

## `engine:scripts`

Written by `plugin_host`, not by `world_storage`, to which it is a section like any other it does not know: what players and the console have defined in code (`docs/specs/scripting-spec.md` section 9.3). Version 1: a count, then per owner a byte (`0` the console, `1` a player, followed by the 32 bytes of their public key) and the owner's record as length-prefixed bytes. The console comes first and players in the order of their keys; no owner is there twice. Written only when something has been saved, and from then on even with a count of 0. Not in a description.

A **record** (`script_host::KeptSession`, version 1 in its first byte): a varint of the names left out beyond the limit, a count, then per name its text and a byte: `0` a value, `1` a statement (text) that binds the name, `2` nothing, being too large, `3` nothing, with the name of its type (text). A **value** is a byte and what follows it: `0` none; `1` false; `2` true; `3` an integer (zigzag varint); `4` a wider integer (length-prefixed, two's complement, least byte first); `5` a float (`u64` bits); `6` text; `7` bytes; `8` list, `9` tuple, `10` set, `11` frozenset (a count, then the values); `12` dict (a count, then key and value in turn). Values nest at most 40 deep.

A section of another version, or one that does not read, is written back as it was; so is a single record that does not read, with the others saved beside it.

## `engine:shared_variables`

Written by `plugin_host`: the variables scripts share (`docs/specs/scripting-sharing-review.md`). Version 1: a varint of the serial of the newest variable ever made, a count, then per variable, in order of name: its name (text), its serial (varint, no greater than the newest), its owner (a byte, `0` the console, `1` a player followed by the 32 bytes of their public key), its value (as a value of a script record, above), and a count of what is written of grants. Each of those: the subject (`0` everyone; `1` a group, with its name; `2` a player, with the key), the verb (`0` read, `1` write, `2` share), then `0` held for good; `1` held until a time of the world (varint); `2` taken away, with who took it (text) and when (varint). Written once a variable has been made, and from then on. Not in a description.

A section of another version, or one that does not read, is written back as it was, and the server shares nothing while it holds it.

## `engine:shared_functions`

Written by `plugin_host`: the functions scripts share (`docs/specs/scripting-functions-review.md`). Version 1: laid out as `engine:shared_variables`, with the source of the function (text; the definition as its owner's session saved it) where a variable has its value, and two more verbs: `3` call, `4` call as owner. A grant of a verb a function has not (`0` read) does not read. The marks and loans of the review (F12) are not here: they are in a file of the server's. Written once a function has been made, and from then on. Not in a description. A section that does not read is written back as it was, and no function is shared while the server holds it.
## The private file

A world with materials has a second file beside it, `<world file>.private` (`cave.vox.private`), which a copy of the world given away
leaves behind (`specs/procedural-materials-spec.md`, section 5). Implemented by `engine/world_storage` (`private_world.rs`). It is the same
container as a world file with exactly three sections, in this order, all version 1:

| Section | Contents |
|---|---|
| `engine:secrets` | a count (at least 1), then the 32 bytes of each secret, oldest first, no two the same. The last makes new materials |
| `engine:planet_materials` | the generator version each planet was first shown with: a count, then per planet in order of identifier: the planet, the generator, and its version as three varints |
| `engine:material_records` | a count, then per record in order of the material's id: the id, the planet, the slot (varint), the generator, its version (three varints), the number of the secret that made it (varint), a count of terrain traits, then per trait in order of identifier: identifier and a signed varint |

A file whose record has another id than its secret, generator, planet and slot give is refused, as is one with anything out of order, any other
section or any damage. How an id is derived is the documentation of `engine/secret_derivation`.

**Which private file goes with a world.** The world file's fingerprints are to be the beginning of those of the private file's secrets, so a file
that knows more (a save that stopped between the two) is taken, and one that is missing, older or another world's is refused, unless the program is
told `--without-private-file`. A world with no fingerprints takes no private file. A save writes the private file first, readable by its owner alone
on Linux (on Windows it has its folder's permissions), and never over a file that holds a secret the world does not, or that cannot be read. A ship that is put into its file while the server runs and holds a
planet's material has the private file written before its ship file (`ShipFiles::write_private`). A planet is known in these files by its name in the world,
which is its terrain generator's in the world's table of generators.
**Back the two up together.**

## Descriptions

`WorldData::describe` writes the same container with only `engine:header`, `engine:registries`, `engine:channels` and
`engine:levels` (each level with no assignment leaves and no bricks): the world's shape without its contents. A server sends it to a joining
client (`docs/reference/protocol-and-replay.md`), which loads it exactly like a save, and keeps the `SourceTranslator` that loading
builds to translate the bricks, values and generator ids the server sends afterwards.

## What happens when something is missing

| Situation on load | Behaviour |
|---|---|
| A registry entry (block type, ...) whose plugin is not loaded | A content-less placeholder is registered under the same identifier; voxels keep a valid id that renders as magenta and is saved back under its original name. Reported in `LoadReport::missing_content`. |
| A terrain generator whose plugin is not loaded | Same: a placeholder; its regions report `MissingGenerator`, nothing is lost. |
| The world's preferred default generator is unavailable | The game's fallback is used for new regions, the preference is remembered in the file, and `LoadReport::unavailable_default_generator` says so. |
| A channel the game does not define | Appended to the layout after the game's channels, with all its data. |
| A registry kind the game supplies no registry for | Its table and the ids that use it are kept as they are. |
| A section nobody owns (plugin data, or unknown engine-namespace sections) | Kept byte for byte, in order. |
| A plugin newly added | Its content simply is not in the file; its channels start at their defaults. |
| An `engine:*` section with a newer version than this program supports | Refused (`UnsupportedEngineSection`): loading would lose data. |
| A channel the game defines with a different value meaning than the file | Refused (`ChannelKindMismatch`). |
| An id outside its registry table, a damaged checksum, a truncated file, malformed data | Refused with an error naming what is wrong; never a panic, never silently different data. |

## Guarantees checked by tests

- Load then save with the same plugins gives identical bytes.
- For random edits and every tested subset or ordering of plugins, saving through the reduced game and loading with all
  plugins restores the original world exactly (compared by identifier, not by runtime id).
- Enabling a plugin that shifts every runtime id does not change what a world means.
- Plugin sections survive byte for byte and in order.
- Damaging any single byte of the container, or truncating it anywhere, is an error.

## Known limits and future work

- A world is one file, written whole. Large worlds need regions saved incrementally; the section mechanism allows
  adding that as new section kinds with a new container version.
- `WorldData::save` returns bytes; `file::write_atomically` writes them to disk all-or-nothing (temporary file, flush,
  rename), so a crash during a save leaves the previous world intact.
- The brick section is not streamed: all edited bricks are decoded at load.
- Save and load of entities, structures and plugin state are the plugins' to define as sections.
