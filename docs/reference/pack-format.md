# Writing a data pack

A *pack* is a folder of JSON files that adds blocks to a game and changes the blocks it has, with no code. A server loads
packs when it starts; players need nothing installed: a client is sent what blocks look like when it joins, and a
recording carries it. `docs/specs/data-packs-spec.md` has the design and why; this page is for writing one.

## The layout

```
packs/                      the folder you give the server: --packs packs
  my_pack/                  one folder per pack; its name is the pack's id
    pack.json               who the pack is and what it needs
    blocks/marble.json      a block, named by its file: my_pack:marble
    blocks/glow_stone.json
    patches/dim_lamps.json  a change to blocks that already exist
    bodies/moon.json        a planet in the world: my_pack:moon
    textures/marble_top.png the pictures of blocks (see "Pictures")
    screens/dashboard.json  a screen: my_pack:dashboard (see "Screens", with styles and languages)
    server/rules.py         anything the server keeps to itself (see below); nothing reads it
```

Names are lowercase letters, digits and `_`, starting with a letter, at most 64 characters. A file's name without `.json` is
the block's, patch's or body's name. Names that start with `.` and files that are not `.json` are left alone. A folder
inside a pack that is not `blocks`, `patches`, `bodies`, `textures`, `screens`, `styles`, `screen_additions` or `languages` is an error (`check-pack` names it and suggests the nearest), so a
folder that nothing reads is never reported as fine. The one exception is `server`.

**`server/` is the folder a server keeps to itself.** A server that replicates the pack sends clients every file of it except those in `server/`; they are
in the pack's file index all the same, with their size and hash, so a client can see that a file exists and **cannot read it**, and a change of one byte of one
is another pack (another root hash: `check-pack` prints it, and says how many files are kept back). Nothing reads the folder today: it is for code that is not
WebAssembly, which does not exist yet, and for anything else you do not want in a client's copy. **Not a hiding place for data a client draws with**: what a
block looks like and a picture's pixels are in the package every client is sent. A file in `server/` that a client needs is a file it will not have.

## `pack.json`

```json
{ "id": "my_pack", "depends_on": ["base_blocks", "other_pack"] }
```

`id` must be the folder's name (and not `engine`). Three optional keys: `"format": 1` says which pack format the file is written
for (1 is the only one so far; a later engine that reads others can tell), and `"version": "0.3.1"` is your own version of the pack, as text. `"replicate": false` says that a client that joins a server running this pack is **not** sent it as a file to keep (it has what the pack made of the game's blocks and pictures, as every client has); without it, or with `true`, the server tells its clients of the pack and sends its whole archive (every file in the folder, a readme too) to each that lacks it. It is not a way to keep anything secret: what a client draws, it has either way.
`depends_on` lists what must load before this pack: other packs, or the
name of a plugin the game has blocks from (`base_blocks`). A pack may change only blocks of its own and of the names it
depends on (and what those depend on). Packs load in dependency order, ties by id, and the files of a pack in order of their
names, so the result never depends on how the folder happens to be listed.

## A block

```json
{
  "color": [0.9, 0.9, 0.95],
  "sight_through": false,
  "light_through": false,
  "transparency": "opaque",
  "states": ["full", "half:negative_y", "stair:positive_x", { "boxes": [[0,0,0, 8,4,8], [2,4,2, 6,8,6]] }],
  "state_colors": [[0.9, 0.9, 0.95], [0.8, 0.8, 0.9]],
  "face_colors": { "top": [0.75, 0.58, 0.36], "bottom": [0.75, 0.58, 0.36], "positive_x": [1, 0.85, 0] },
  "properties": { "base_blocks:emission": 3, "base_blocks:passable": false, "engine:axis_face": "up" },
  "state_properties": { "1": { "base_blocks:emission": 0 } }
}
```

Only `color` is needed, or a `texture` (see "Pictures"). A block is one whole cube unless `states` says more. The game's own blocks are written in this format and are the best examples to copy:
`plugins/base_blocks/data/blocks` (a log with lighter ends, a fire with a colour for each age, slabs and stairs) and `games/voxunami_cave/data/blocks` (a block with a front and a face that docks).

- **`color`**: red, green, blue, each 0 to 1.
- **`sight_through`**: whether you can see through it, so that it hides nothing behind it (glass, leaves, air): the faces of what is behind it are drawn. Default false.
- **`light_through`**: whether light passes through it and the voxel holds light itself (glass, leaves, air). It is separate from `sight_through`: a block you see through
  may stop light, and one you cannot see through may pass it. Default false.
- **`transparency`**: how a block that is `sight_through` draws its pictures and its faces, as one of three words (default `"opaque"`). A mode other than `opaque` needs
  `"sight_through": true`, or the block is refused. In every mode the faces that look at the player are drawn.

  | mode | clear pixels of its pictures | faces between two voxels of the block | faces seen from behind |
  |---|---|---|---|
  | `opaque` | drawn (as the colour stored there; alpha is ignored) | not drawn | not drawn |
  | `leaves` | holes: what is behind shows | drawn | drawn |
  | `glass` | holes | not drawn | drawn |

  "Seen from behind" is a face drawn to someone inside the voxel, as the far side of a leaf block is seen through a hole in its near side.
- **`states`**: the shape of each state, state 0 first. A name (`full`, `empty`, `half:SIDE`, `stair:SIDE`, with SIDE one of
  `negative_x`, `positive_x`, `negative_y`, `positive_y`, `negative_z`, `positive_z`) or `{"boxes": [...]}`: boxes of six
  whole numbers from 0 to 8 (eighths of a voxel): min x, y, z, then max x, y, z, each min below its max.
- **`state_colors`**: a colour for each state, repeating if there are fewer than states. Each colour takes one of the
  1,048,576 colours the renderer has (a block takes one too).
- **`face_colors`**: faces that are drawn in a colour of their own, the others being `color` (or the state's). The keys are the groups `top`
  (+y), `side` (the other four) and `bottom` (-y), or one exact face, `negative_x`, `positive_x`, `negative_y`, `positive_y`, `negative_z`,
  `positive_z` (the words of the shapes); an exact face beats its group, wherever it is written. The faces are those of the block as it is made, and turn with
  the voxel (a log placed on its side has its ends on its sides). Each colour is three numbers like `color`.
- **`texture`**: the base name of the block's pictures: `"marble"` is a picture of this pack, `"base_blocks:stone"` of another pack (which this pack must
  depend on). With a texture `color` may be left out: it is then the average of the pictures.
- **`properties`**: what the game's rules read about the block. The names, kinds and ranges are the game's: `voxunami pack-schema`
  lists them with their documentation. Booleans are `true`/`false` and numbers are whole numbers inside the declared range. A property that names a face
  (`engine:front_face`, `engine:axis_face`, `engine:docking_face`) takes a word, `"none"`, `"west"`, `"east"`, `"down"`, `"up"`, `"north"` or `"south"`, or its number 0 to 6
  (east is along +x, up along +y, north along -z).
- **`state_properties`**: values that differ in one state, by the state's number.

## Pictures

A block with a `texture` is drawn with pictures, the faces of a block being a top (+y, the face away from the one a player clicked to place it), four sides, and a
bottom. The pictures are PNG files in the pack's `textures` folder, and *which faces differ is decided by which files exist*, never by the block's file: for the
texture `marble`,

| face | the picture is the first that exists |
|---|---|
| top | `marble_top.png`, then `marble.png` |
| side | `marble_side.png`, then `marble.png`, then the top's |
| bottom | `marble_bottom.png`, then the top's |

So adding `marble_bottom.png` changes the block with no change to its file. A texture with no file at all for its top is an error.

```json
{ "texture": "marble", "states": ["full", "half:negative_y"], "properties": { "engine:axis_face": "up" } }
```

- **Size and format.** A picture is square, a power of two from 8 to 256 pixels on a side, 8-bit RGB or RGBA (a file of another kind is refused, not converted). All the
  pictures that blocks use must be of at most 4 different sizes, and at most 256 of a size.
- **Clear pixels are holes, in the blocks that say so.** In a block whose `transparency` is `leaves` or `glass`, a pixel of a picture that is at least half clear (alpha
  under 128) is not drawn: what is behind it shows. In an `opaque` block the alpha of a picture is ignored and the picture is drawn whole. There is no blending of partly
  clear pixels, so such a picture is made of pixels that are there and pixels that are not. Beyond the texture distance and in the coarse levels of detail a face is one flat
  colour with no holes.
- **The colour.** A block with a texture and no `color` has the average of its pictures: the top counted once and each of the four sides once, the bottom not at all,
  clear pixels not at all, worked out in linear light. A `color` that is written always wins (and it is what far views and the hotbar use). The colour follows the
  pictures: if a later pack replaces one, the block's colour follows, unless it was written.
- **Replacing a picture.** A `.png` file in a folder of `textures` named for a namespace puts a picture in that namespace: `textures/base_blocks/stone_top.png`
  is `base_blocks:stone_top`, and replaces the game's if there is one (the pack must depend on that namespace; `check-pack` and the server console say so). Packs
  apply in dependency order, so a later one wins. A patch can also point a block at other pictures:
  `{ "op": "set", "path": "texture", "value": "my_pack:oak" }` (a patch writes the namespace), and `test` and `remove` work too (a block whose colour follows its
  pictures needs a `color` first).
- **What `check-pack` says besides errors:** a picture that no block uses, a picture that replaces another, a block with a top that differs from its other faces
  that nothing turns (no `engine:axis_face` or `engine:front_face`, so the top is always up), and a written `color` far from the average of the pictures.

## A patch

```json
{
  "target": "base_blocks:lamp",
  "optional": false,
  "operations": [
    { "op": "test",   "property": "base_blocks:emission", "value": 64 },
    { "op": "set",    "property": "base_blocks:emission", "value": 90 },
    { "op": "set",    "property": "base_blocks:passable", "state": 0, "value": false },
    { "op": "set",    "property": "base_blocks:flammability", "value": 40 },
    { "op": "set",    "path": "color", "value": [1.0, 0.8, 0.5] },
    { "op": "set",    "path": "sight_through", "value": true },
    { "op": "set",    "path": "light_through", "value": true },
    { "op": "set",    "path": "transparency", "value": "glass" },
    { "op": "set",    "path": "state_colors", "value": [[0,0,0], [1,1,1]] },
    { "op": "remove", "path": "state_colors" },
    { "op": "set",    "path": "face_colors", "value": { "side": [0.4, 0.4, 0.4], "top": [1, 0.8, 0.5] } },
    { "op": "set",    "property": "engine:axis_face", "value": "up" },
    { "op": "set",    "path": "texture", "value": "base_blocks:stone" },
    { "op": "add",    "shape": "half:positive_y" }
  ]
}
```

- **`test`** says "I was written against this": the whole patch is refused unless the value is as stated. Use it before
  `set` when you depend on what the block was. A failed `test` is an error even in an optional patch.
- **`set`** changes a property (in every state, or in one with `"state": N`; setting for every state leaves a state's own
  value alone) or one of the fields `color`, `sight_through`, `light_through`, `transparency`, `state_colors`, `face_colors` (which replaces all the face colours, as the state colours are
  replaced as a whole) or `texture`.
- **`remove`** takes a property back to the game's default (for every state, or one state), or removes the state colours or the face colours. It is an
  error to remove what is not set (a lamp has no flammability, so removing it fails; the example removes `state_colors` after setting them). `transparency` can be removed (it is then `opaque`), but `color`, `sight_through` and `light_through` cannot be removed (set them).
- **`add`** appends a state with this shape. Later operations in the same patch may use it.
- A patch is applied as a whole or not at all: if one operation fails, none of it happened.
- Two packs that both set a tag (a true/false property) to true agree; a pack that wants it off sets it false or removes it.
- **`optional`**: skip the patch, with a warning on the server's console, if its target block does not exist or it names a
  property the game does not declare (the plugin is not loaded). This is how a pack improves another mod's blocks when that
  mod is installed, and does nothing when it is not. Without it, either is an error (so a typo is never silent).

## A body

A body is a planet: a ship in a level of the world that is held where it is put and has ground of its own, which a *family* of terrain
generators makes from a few numbers (so a planet of another size or seed is a file, not a change of code). Cave's own planet is a body, written
in this same format (`games/voxunami_cave/data/bodies/planet.json`).

```json
{
  "level": "voxunami_cave:mini_cosmos",
  "position": [400000, 0, 0],
  "terrain": {
    "family": "voxunami_cave:planet_v1",
    "parameters": { "seed": 99, "radius": 10000, "hill_height": 20, "largest_hill_wavelength_log2": 7,
                    "hill_octave_count": 4, "cave_wavelength_log2": 5, "cave_half_thickness": 0.05 }
  },
  "extent_bricks": 340,
  "surface_gravity": 8
}
```

- **`level`**: the level it is in. Cave has `voxunami_cave:mini_cosmos` (space, where its planet is) and `voxunami_cave:overworld`.
- **`position`**: where its centre is in the level, in voxels (x, y, z). The origin if left out.
- **`terrain.family`**: the family of generators that makes its ground. Cave has one, `voxunami_cave:planet_v1`: a ball whose surface is hills (noise bent
  round it) with sheet caves under it. `pack-schema` lists the families a game has.
- **`terrain.parameters`**: what the family takes. For planets: `seed` (a whole number, or `"world"` for the seed of the world it is made in, which makes
  the planet the world's own) and `radius` (voxels, from the centre to the surface where the hills add nothing) are required; `hill_height` (voxels, the height
  of the largest hills), `largest_hill_wavelength_log2` (the largest hills are 2 to this power voxels across; 10), `hill_octave_count` (how many sizes of hill,
  each half the one before; 0), `cave_wavelength_log2` (5) and `cave_half_thickness` (0 for no caves) make a smooth ball if left out.
- **`extent_bricks`**: how many bricks (32 voxels) either way of its centre its ground reaches. Ground beyond is not made, so this wants to be the radius and the
  height of the hills, with a brick or two to spare.
- **`surface_gravity`** (metres a second a second) **or `mass`** (kilograms): one of them. A planet given its pull weighs what that takes at its radius with the
  game's gravity. (In Cave a body pulls at all only if it weighs at least 10^19 kilograms, which is a pull of ten at a radius of some eight kilometres.)

**`rail`** (optional) says how the body moves, as a function of the time of the world (seconds from when the world was made, counted in ticks of a twentieth of a
second in Cave; it is saved with the world, so a restart goes on from where it was):

```json
"rail": {
  "spin":  { "axis": [0, 1, 0], "period": 86400, "angle": 15 },
  "orbit": { "around": "my_pack:star", "normal": [0, 1, 0], "radius": 1.5e9, "period": 31557600, "phase": 90 }
}
```

- **`spin`**: the body turns once in `period` seconds (negative the other way) about `axis`, which is where its own up goes (a tilt is an axis that is not `[0, 1, 0]`); `angle` is
  how far it has turned at time 0, in degrees (0).
- **`orbit`**: it goes round `around` on a circle of `radius` voxels (at most 10^15), once in `period` seconds (negative the other way), counter-clockwise looking down `normal`
  (up if left out), from `phase` degrees at time 0 (0). The circle starts toward the +x axis taken into its plane. With `eccentricity` or `ratio` it is an ellipse (below). `around` is a point of the level (`[x, y, z]`) or another body
  (`"my_pack:star"`), which must be made before this one (bodies are made in the order of the packs and then of their files' names, so name them to sort). A body that goes round
  has its place from the orbit, and gives no `position`; a body that only spins stays where it was put. A moon goes round a planet that goes round a star.
- **An ellipse** is an orbit with **`eccentricity`** (from 0, a circle, up to but not including 1) **or `ratio`** (1 - eccentricity, from 2^-64 to 1: for an orbit so long and thin that
  its eccentricity has no digits left to say how near 1 it is; a ratio of 1e-12 is an eccentricity of 0.999999999999; one or the other, not both), and **`periapsis`**, the angle in degrees of
  the nearest point from where a circle starts, counter-clockwise looking down `normal` (0). `radius` is then the semi-major axis: the nearest point is at `radius x ratio` and the farthest at
  `radius x (2 - ratio)`. `period` is the time to go once round, and `phase` is the *mean anomaly* at time 0 (degrees; 0 is the nearest point, 180 the farthest). The rail is worked out in whole
  numbers like a circle's, the same on every machine. The body goes fastest at the nearest point, at `2 pi radius / period x sqrt((2 - ratio) / ratio)` voxels a second: a circle's speed times 1.4e6 for a ratio of 1e-12.
  **`period` may be left out for an orbit round a body**: it is then worked out from the mass of that body, T = 2 pi sqrt(a^3 / (G M)) with G the game's pull strength and a the `radius`
  (the semi-major axis), positive, so a body that weighs what its `mass` or its `surface_gravity` says is gone round in the time Kepler's third law gives. If you give one as well and it is
  more than a thousandth different from that (the sign does not matter: negative is the other way round), yours is used and the load prints a warning saying so. An orbit round a *point*
  has no mass to go by, and needs its `period`.

**An ellipse, in full** (a comet round a point; this file is checked with the others, so it is right):

```json
{
  "level": "voxunami_cave:mini_cosmos",
  "terrain": { "family": "voxunami_cave:planet_v1", "parameters": { "seed": 7, "radius": 300 } },
  "extent_bricks": 12,
  "surface_gravity": 2,
  "rail": {
    "orbit": { "around": [0, 0, 0], "normal": [0, 1, 0], "radius": 1.5e9, "eccentricity": 0.0167,
               "periapsis": 102.9, "period": 31557600, "phase": 90 }
  }
}
```

- A body on a rail is in free fall with what it goes round: what stands on it feels its pull and not the pull of what it goes round.
- **What a planet on a rail carries.** Everything within one and a half times the reach of its ground (`extent_bricks`; at most 120,000 voxels) of its middle goes with it:
  players and items in the air, and ships, free or held. Ships are simulated in a frame that goes with the planet, so they fall to it, rest on it and are carried round by its
  turn however fast it goes, and a ship that leaves goes on in the world at the speed it had. Where spheres overlap (a moon in its planet's) the smallest carries; what is
  carried stays so a quarter farther out than it was taken in. Blocks built in space, which stand still in the world, are not solid to what a planet carries (blocks built on
  the planet are). A ship made empty near a planet that moves starts at rest in the world, so it is going at the planet's speed against it; one carved from a planet or from
  another ship has the speed of the blocks it was carved from. There is no speed limit (Rapier's default of 400 metres a second is turned off); past some 380 voxels a second a tick can no longer be cut finely enough to keep a ship from going through thin ground, and the result is not promised to be the same on every machine.
- *Not yet:* ships on rails of their own; time faster than real. `docs/specs/rails-and-recipes-spec.md`.
- **A solar system** is a few bodies that go round each other: `games/voxunami_cave/examples/packs/solar_system` has a star, a planet and a moon (the star is a large planet: a ball of ground, with no light of its own yet). Periods there are those the game's pull would keep, `T = 2 pi sqrt(r^3 / (G M))` with `G` 6.674e-11 and the mass the file's `surface_gravity` gives (`g r r / G`). Name the files so that what is gone round sorts first (`star`, `star_planet`, `star_planet_moon`).

A body is made when a *world* is made: the planets of a world that exists are not changed by a pack added later, and do not go if the pack is taken away (the
world keeps the recipe of each planet's generator, so it makes the same ground). A body with no `rail` stands still (`docs/specs/rails-and-recipes-spec.md`).
Bodies come into a new world after the game's own, in the order the packs load.

## Screens

A pack adds screens to the game, replaces its screens, adds to them, restyles them and translates them. A screen is a tree of parts; every part is a dictionary with a `type`, and **anything unknown is an error that says where**. The design is `docs/specs/pack-screens-spec.md`.

```
my_pack/
  screens/dashboard.json              a new screen, my_pack:dashboard
  screens/voxunami_cave/hotbar.json   replaces Cave's hotbar (the pack depends on voxunami_cave)
  screen_additions/players.json       adds parts to a screen without replacing it
  styles/colours.json                 looks by name
  languages/de.json                   words by key
```

**A screen** that is part of the head-up display says `"shown": "always"` and fills itself from *live values*, which the player's own window knows:

```json
{
  "type": "screen",
  "shown": "always",
  "if": {"value": "voxunami_cave:flight.seated"},
  "place": "top_end",
  "style": "hud_pack:glass",
  "title": {"key": "hud_pack:flight", "fallback": "Flight"},
  "children": [
    {"type": "label", "text": {"value": "voxunami_cave:flight.speed"}},
    {"type": "bar", "fraction": {"value": "voxunami_cave:flight.throttle"}, "style": "good"},
    {"type": "each", "list": {"value": "voxunami_cave:flight.lines"}, "as": "line",
     "children": [{"type": "label", "text": {"value": "line"}, "style": "muted"}]}
  ]
}
```

| `type` | Keys of its own |
|---|---|
| `screen` (the whole) | `title`, `children`, `place`, `direction`, `style`, `takes_input`, `shown` |
| `panel` | `title`, `children`, `direction` (`column` or `row`), `style` |
| `label` | `text`, `style` |
| `button` | `text`, `action` |
| `bar` | `fraction` (0 to 1), `width` (letters), `style` |
| `swatch` | `block`, `count`, `selected` |
| `space` | `size` |
| `each` | `list`, `as`, `children`, `empty` |

Every part may have a `name`, `if` and `unless` (`{"value": ...}` that is true or false). `place` is `center`, `top`, `bottom`, `start`, `end` or a corner such as `top_start`. A text is a string, `{"value": "name.field"}`, or `{"key": "pack:name", "fallback": "words", "with": {...}}`, which languages translate.

**A screen the player opens** has a `key` (a letter, digit or F1 to F12, such as `"KeyJ"`), or is opened with `.screen pack:name` or by another screen's button. Its buttons say what the window does, one each of `"command": "/fly"` (plain ASCII; the player is shown the line and asked before it is sent), `"open": "pack:name"` and `"close": true`. **A screen a script shows** (`server.screens.show(player, "pack:name", values=..., actions=...)`) has `"action"` buttons instead, and values with no namespace. A file is one or the other.

**The live values** of Cave are `voxunami_cave:placeable` (a list: `block`, `name`, `count`, `selected`), `voxunami_cave:carried` (a list: `block`, `name`, `count`), `voxunami_cave:selected` (`block`, `name`, `shape`), `voxunami_cave:survival`, `voxunami_cave:inventory_open` and `voxunami_cave:flight` (`seated`, `lines`, `speed`, `distance`, `speed_away`, `throttle`); every game has `engine:position` and `engine:players`. A misspelt value or field is an error when the pack loads.

**An addition** puts parts at the end of a screen, or of the panel it names with `into`; `"optional": true` skips it, with a warning, if the screen or panel is not there:

```json
{
  "to": "voxunami_cave:inventory",
  "children": [{"type": "label", "text": {"value": "engine:position"}, "style": "muted"}]
}
```

**Looks** are names. The engine has `default`, `muted`, `good`, `warning` and `bad`; a file changes them or adds its own, each with `panel`, `text` and `border` colours:

```json
{
  "hud_pack:glass": {"panel": [10, 30, 50], "border": [80, 160, 200]},
  "warning": {"text": [255, 220, 90]}
}
```

**A language** file is named for its language (`de.json`) and gives words by key. A block's name is keyed by the block's own identifier:

```json
{
  "hud_pack:flight": "Flug",
  "voxunami_cave:inventory": "Inventar",
  "base_blocks:grass": "Gras"
}
```

A player chooses with `.language de`. A pack speaks only for its own namespace and those of the packs it depends on (translating `base_blocks:grass` needs `base_blocks` in `depends_on`).

**Your own, in your window only:** `voxunami cave --interface DIRECTORY` reads `screens`, `screen_additions`, `styles` and `languages` from that folder (no `pack.json`) over what the server sends; your own new screens are `my:name`. `.reload interface` reads it again, or `--watch` does by itself.

**Looking at a screen** without playing:

```
voxunami draw-screen cave voxunami_cave:inventory inventory.png --packs packs --size 640x360 --language de
```

**Asking where something was written.** `--inspect` on `draw-screen` outlines every part (each depth in another colour) and prints one line for each: its place in the
file and where it landed.

```
(the screen itself)  at 540,156 92x48
children[0].children[0] (row 0)  at 545,173 82x26
children[0].children[0].children[0] (row 0)  at 550,178 28x16
```

In the game, `.screen inspect` does the same for what is under the pointer (or under the crosshair while the mouse turns the camera), over everything: the part is outlined
and the bottom of the window says which screen and which place in its file made it, and for a repeat which row, counted from 0 as the places are (`(row 1, then row 4)`
inside one repeat in another). A part of a screen a script shows says so, and so does one the game's own code draws. `.screen inspect` again stops. It works out where
everything was written only while it is on.

## Checking a pack

```
voxunami check-pack cave packs        what the server would say, for every pack in `packs`
voxunami pack-schema cave schemas     writes pack.schema.json, block.schema.json, patch.schema.json, body.schema.json,
                                      and for screens: screen.schema.json, screen_addition.schema.json, style.schema.json,
                                      language.schema.json
```

`check-pack` loads the packs exactly as a server does and prints *every* problem, each with the file and the place in it:

```
my_pack/blocks/marble.json: /properties/base_blocks:emission: 300 is outside 0 to 255
my_pack/patches/dim.json: /operations/0: the test failed: base_blocks:emission is 64, not 65
```

The schemas are made from the properties, the families of generators and the levels the game declares, never written by hand. Put one in a file's `$schema` key (a path
relative to the file works in most editors) and the editor completes and checks it as you type:

```json
{ "$schema": "../../schemas/block.schema.json", "color": [0.9, 0.9, 0.95] }
```

The schemas of screens work the same way: `"$schema": "../../schemas/screen.schema.json"` in a file of `screens/` (and `screen_addition`, `style` and
`language` for the other folders). The keys of every kind of part come from the very table the game reads files by, and the live values the game's
window offers are listed beside every `{"value": ...}` with what each holds, so an editor can say what is there. The schema asks that a key be left out and
not set to `null`, which the game would take as left out. It cannot say which values, screens and panels exist, that a file is for a window or for a script and
not both, how deep a screen nests, or that a name is free: those are `check-pack`'s.

A schema can check the shape of a file, not everything: that a box has some size, that a state number is one the block has,
that a name is free, that dependencies exist and do not form a loop, and that a `test` holds are checked only by `check-pack` (and
the server).

## Running a server with packs

```
voxunami serve cave --packs packs
voxunami cave --packs packs            playing, with a server in this process
voxunami cave --host --packs packs
```

A server that finds any problem does not start. Blocks are numbered after the game's own, in the order the packs load; a
world saved with a pack's blocks loads without the pack (those blocks show as magenta cubes and are kept exactly as they were) and
the blocks come back when the pack is loaded again.

**Editing while it runs.** `/reload` in the game's chat makes a running server read the folder again. With `--watch` (on `serve`, or on a game that starts its own
server) the server does it by itself: it looks at the folder a few times a second, waits until the files have been still for a moment (an editor's save is never
read half done), and reads the packs again only if some file's content really changed. **Every file counts**, a readme and the files in `server/` too, since each
is part of the pack's identity; the players are told of the new pack list, and of the new package if it changed. Packs that are no good change nothing, the reason is
printed on the server, and they are not tried again until a file changes. It happens between two ticks of the server and does not touch a recording's replay.

## Limits

- At most 1,048,576 colours in all: every block takes one, and so does each state colour and each distinct colour that a block gives a face.
- At most 4 sizes of picture, and 256 pictures of a size, in use at once; a picture is a PNG file of at most 1 MiB.
- A pack changes what blocks look like and the properties the game's rules read, so a block's *behaviour* is as rich as the
  properties the game gives (light, burning, walking through). New kinds of behaviour need code, which is later.
