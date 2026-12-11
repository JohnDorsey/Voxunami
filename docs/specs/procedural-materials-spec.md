# Procedural materials (decided by the owner, 2026-11-26 to 2026-12-01; secret, private file, records, a prototype texture generator, materials in planet terrain, their visible traits and their density are built, section 10)

What materials made for each planet are, who knows what about them, and what is kept. Sections 1 to 7 are **decided**. Section 8 is what the decisions mean for the engine. Section 9 is **not decided**. How this was reached, with the reasoning and the measurements, is `procedural-materials-discussion.md`; the research on secrets is `seed-secrecy-survey.md`.

## 1. The aim

- Each planet has materials found nowhere else.
- A material has **hidden properties** (density, toughness, hardness, friction, impact elasticity, conductivity and others) and a **visible side** (texture, colour, roughness, metalness, glow). A texture blends authored textures and noise layers.
- It serves **markets**: a player who travels far finds a material with a wanted look or property and sells it. Holding a block of it must not lead to its planet, except for someone who has been near enough to that planet to be sent its looks (section 7).

## 2. What a material is

A material is a block with a string id. It has **one seed: its id**.

| Part | What it is | Who has it |
|---|---|---|
| **Id** | `my_generator_pack:m` and 32 hexadecimal digits (128 bits) from `keyed_hash(id key, generator, planet and slot)`. The namespace names the generator's pack; the digits mean nothing | public |
| **Visible traits** | colour family, glow, roughness, metalness, chosen by the property generator (below) | clients that are shown the material |
| **Look** | `texture_generator(id, visible traits)`; the id is the texture's seed | the client draws it |
| **Properties** | `property_generator(keyed_hash(property key, id), terrain traits)` | the server; a client only on discovery |

- A **planet** is a body, and it is the same planet while its **name in the world** is the same (`voxunami_cave:planet`; two bodies cannot share a name): it keeps its materials when its terrain generator is upgraded or it is moved. A level's own terrain (the overworld, the great rivers) has no materials in the first version.
- A **slot** is the number a planet's terrain generator writes for one of its materials. **Terrain traits** are inputs a material gets from where it comes from. A terrain generator declares them as named keys with whole-number values; they are public, and no seed is searched for to fit them.
- The id key and the property key are derived from the **world's secret**, which never reaches a client. Derivation uses **BLAKE3**, never the engine's `mix` or noise, which can be run backwards.
- **Each property and each visible trait is drawn separately**, by BLAKE3 over the material's derived value and the property's name, never through the engine's noise. Knowing one property then says nothing, through the arithmetic, about the derived value or any other property. What a generator ties together by design stays tied.
- The look and the properties share only the public id, so a look says nothing about a property beyond what the visible traits are chosen to say. The texture generator only draws, so the server never runs client code to learn a number.
- **Related properties are tied together, as in real life** (owner, 2026-12-04): a generator may draw one property from another or work it out from others (thermal mass from density and specific heat; a metal that conducts electricity well conducts heat well). The first ties are friction and the rebound to roughness and metal (below); the others are not yet decided. Knowing one property then tells something of those tied to it, which is meant.
- **Friction** (owner, 2026-12-06), the second: 0.05 to 1.5, a triangle over the **logarithm** with its peak at 0.6, **tied to the visible traits**: the logarithm is moved by up to half an octave toward rougher, and a metal is then kept between 0.2 and 0.9. A player is not told it: how a ship slides and a walker rubs show it (section 7).
- **Strength** (owner, 2026-12-08: blocks break, with medium strengths): the force a face takes before it breaks, a triangle over the logarithm from 200 to 12,500 kN with its peak at 1,500, **tied** to density (half as many octaves as it is from 1,000, at most one) and to metal (an octave up); 100 to 50,000 in all. Not told to players. Mine, the owner's to overrule. Of 20,000 materials: 11 in 100 under 500, 53 under stone's 2,000, 5 over 10,000.
- **Density** (owner, 2026-12-04), the first hidden property: 20 to 38,600 kilograms a voxel (a cubic metre), a triangle over the **logarithm** of the density with its peak at water, 1,000. The lowest, 20, is the owner's figure for half the density of an aerogel; the highest is twice tungsten's 19,300. A player is told it by a chat line the first time they mine or place the material. The planet does not yet bear on it.
- **The visible traits** (owner, 2026-12-01):
  - **Colour family** (2026-12-02): one of 64: **bright or dim**, **saturated or greyish**, and 1 of 16 hues. Bright and saturated are the upper halves of the texture generator's own brightness and saturation channels. A channel whose average is in the wrong half is **inverted** (each value taken from 1), which keeps every difference between pixels; the hues are all turned alike until the average colour's hue is in the family.
  - **Roughness:** one value for the whole material.
  - **Metal:** the whole material is a metal or not. Finer flecks, and textures that mix two others by a noise map, are wished for later (`future-goals.md`).
- The far colour of a material is the client's own average of the texture it drew. The server sends no colour for it.
- **No generated material gives light until the owner says otherwise** (2026-11-30). The design keeps room for it: glow stays among the visible traits, and a material's block and pictures can carry light as any block's can.

## 3. Generators

- A world may use **several material generators**, and third parties may write them as **wasm**. A body's definition names the one that makes its materials, and otherwise the world's default does, so installing another changes nothing that exists.
- **A planet keeps the generator version in force when its set was first sent**, as terrain regions keep theirs. This is a small record for each planet visited.
- The **texture generator runs on the client**, as wasm (the first version differs, section 7).
- The **property generator is never sent to a client**. Secrecy does not rest on that: a generator pack may be published, since the key is what is secret.
- A third-party generator is given **one number for each property and visible trait it declares**, drawn by the engine, and the terrain traits. It is given neither the derived value nor a key, so a careless generator cannot tie properties through the hidden number.
- A world that has used a material generator **depends on it from then on**. The two ways off: rewrite the generator, or replace its pack with static block types equal to what was depended on (the same ids). The second is practical only for a world with few materials, since every id in use must be defined.
- **Properties are recomputed, not saved**, so they must come out the same on every machine and every later build. Looks and properties are made with **whole-number arithmetic**, test values are checked at load, and a released generator version is never edited.
- Generated output that is stored is a **cache** and may be deleted.

## 4. What a client is told, and when

- **A planet's material set**, before its ground is drawn: for each slot, the id, the visible traits, the texture generator version that draws it and any look override. The **server** sets the distance at which it goes; a client's view settings do not. It may be sent before the player lands.
- **A material met away from its planet** (on a ship, in a trade) is sent the same way, for that material alone, **the first time the server sends the client a block of it** (owner, 2026-12-01), and no planet is named.
- **A property only when it is discovered**, one material and one property at a time. This is every server's default: density perhaps on picking the material up, conductivity only in a machine that measures it. An operator may choose to send more.
- The server accepts **only ids it made**. It never takes a material id from a client, an imported build or a command without checking it. The one exception is the development command of section 7, which makes a material of any well-formed id, and which has to be gone or limited before others play.

## 5. What the server keeps

- **Kept permanently:** the world's secrets, the generators' code and the textures they blend, and a record of each material that has been taken: where it came from, its terrain traits, the generator version, which secret made it, who found it and the name they gave it.
- A material is **recorded the first time its id enters saved data** (an edited brick, a ship, a held thing) **or a property of it is told** to anyone. An id cannot be turned back into a planet, so without the record its properties could not be worked out again.
- A planet's slot that has a record keeps the record's id.
- **The secrets and the records are in a private file beside the world file**, not in it, so a copy of the world gives away neither a secret nor which planet each material came from. The world file holds a **fingerprint** of each secret, worked out one way, so that a private file that is missing or another world's is noticed.
- **A world opened without its private file is refused**, unless the program is told to run without it: then its materials are unknown blocks, preserved, none is made, and no new secret takes the old one's place.
- **The first player to pick a material up names it** and is recorded as its finder. A name is checked like a nickname, an operator may change it, and the finder chooses whether to be shown.
- A hint about a material's origin is coarse, and the same every time it is asked.
- **Not kept:** properties. A large server running for decades may discover billions of materials.

### The secret

- 256 bits from the operating system. It is never described, sent or recorded in a replay; its type cannot be encoded, and a test searches everything sent for it. It is never used for gameplay randomness.
- A copy of a world given to a player does not hold it.
- **For experimenting** (owner, 2026-12-11: trying the same material in two runs), `--material-seed TEXT` makes a new world's secret from the text instead, so the same text always gives the same materials. Such a secret is only as secret as the text. It is chosen when the world gets its first materials: a world that has others is refused.

### Recovering from a leaked secret

A server can **partly** recover (owner, 2026-11-29): it **switches to a new secret and keeps the old one for the materials already recorded**, those taken between the leak and its discovery included. They stay as they were, and what the thief could work out about them stays known. **A material that was seen but never recorded changes**: new id, look and properties. Properties are still not stored.

## 6. Overrides and packs

- A hard-coded definition may **override part** of a generated material, for example to replace a texture that turns out to look like a swastika.
- The same id may be instructions to a generator, or the id of a static block in a drop-in replacement pack.
- A bad texture can also be answered by giving that id **another texture seed**, with no picture to draw.
- A property override stays on the server. A look override reaches a client together with the id.
- An operator's overrides are kept in the operator's own pack.
- **Every pack says whether it is sent whole or lazily**, and it must be possible to send only the part a client needs. A generating pack has no file for each material; a static pack with picture files has to send those in part. From a lazy pack the server pushes what a client may see; a client does not ask by name.

## 7. What is accepted

- **A look is a fingerprint.** Whoever has been sent a planet's set can match a bought block to that planet.
- **Behaviour reveals.** Walking, bouncing and how a ship moves show some properties without a machine.
- Where each slot lies can be computed by anyone from the public terrain seeds. What fills it cannot.
- **Losing a world's secret changes every material made with it.** A copy of a world without it cannot work out any such material, discovered ones included.
- **Materials do not move between worlds**: another server did not make the id, so it does not accept it. In a build brought from another world they stay as unknown blocks, preserved.
- **A recording** holds ids and visible traits, so it must carry the texture generator, or name it by hash and keep it, or old looks change or go missing.

### The first version

- **Built first:** the derivation from the secret, then the material record. Neither needs the wasm host or a new dependency (BLAKE3 and the operating system's randomness are used already).
- A **simple prototype texture generator** comes next (owner, 2026-11-30, in place of interactive prototypes). Its only channels are red, green and blue. The seed gives the parameters of Perlin noise in three channels, hue, saturation and brightness: for each a minimum, a maximum, a low frequency intensity and a high frequency intensity for the noise, and an exponent from 0.25 to 4 that works on what the noise makes. **Fifteen parameters.** For **brightness** the exponent works before the minimum and maximum, so that those two are its limits; for hue and saturation it works on the value between them (owner, 2026-11-30).
- A **development command**, `/dev_discover_material ID` (owner, 2026-11-30): it gives any item as if it were mined in the wild, and an id that is not valid is answered with hints of what a valid one looks like.
- A measuring machine **shows its reading**; the server keeps no record of who knows what.
- **Texture code built into the client** first; third-party wasm texture generators later.
- It may keep material names in today's block registry (perhaps 150 to 200 MB for a million materials; an estimate), which **must be replaced before the first release**.
- Materials numbered one after another may hint that they share a planet.

## 8. What the engine needs

Except the first, none of these is built as it is wanted. Facts about today's code were read there; the rest is my judgement.

| Need | Today |
|---|---|
| Block properties that stay on the server | built 2026-12-04: values beside a block's definition, in the server's tables and not in the bytes of the package (section 10) |
| Blocks made while the world runs, and a client's block table that grows | the prototype replaces the whole package, as `/reload` does: every player is sent every block and server picture again. Meshes are kept, since 2026-11-30 (`package-replacement-spec.md`, "Appended blocks keep the meshes") |
| Room for billions of material names | a registry holds every name in memory, removes none and is listed whole to each client; each ship file lists the whole registry (`ShipFormat`); its numbers are 32 bits |
| Messages for material sets and discovered properties (a change to the wire) | none |
| A picture cache that evicts | a client holds at most 1,024 pictures at once |
| Overrides for a material that does not exist yet | a patch changes only a block that exists when packs load |
| Packs sent in part | a pack's file list is sent whole, and is limited to 10,000 files and 1 GiB |
| Third-party generators in wasm | planned in `wasm-generator-host-spec.md` |

The time a client takes to draw a planet's textures has not been measured.

## 9. Not decided

The right column is **my proposal** only.

| Question | Proposal |
|---|---|
| Where material ids and finders' names are kept, at scale | each saved file lists only the ids it uses (a ship's or a planet's file; a level's terrain by region, once regions are saved apart); a finder's name is in the material's record; numbers in memory are given out as files load and used again |
| How much a planet's public kind (ice world, volcanic moon...) may shape its materials | it may move the limits and odds of the random draws, with overlap between kinds, and never decide which material or what value |

## 10. As built

- **The derivation (2026-11-29):** `engine/secret_derivation`. Its documentation spells out the bytes, which are from now on a file format.
- **The private file, the records and the fingerprints (2026-11-29):** `engine/world_storage` (`private_world.rs`; the bytes are in `world-file-format.md`), `--without-private-file`, and a test that searches what a client is sent and every file but the private one for the secret.
- **The prototype texture generator and the development command (2026-11-30):** `games/voxunami_cave/src/materials` (`look.rs` spells out the formula and the bytes) and `plugins/materials.rs`. A material's id here is `voxunami_cave:m` and 32 hexadecimal digits. The server makes its block (a whole cube that can be placed, and nothing else) between two ticks and replaces the package; each client draws the 16 by 16 picture from the id, puts it on every face and takes its average for the flat colour. Whole-number arithmetic throughout. Neither the protocol nor the world file changed shape. A saved world holds the ids and makes the blocks again when opened. A typed id has no planet or slot, so the command starts no secret, writes no private file and makes no record.
- **What I chose, for the owner to overrule:** for hue and saturation the exponent is applied after the noise has been put between the minimum and the maximum; an exponent is drawn evenly in its logarithm; the low noise has 2 cells across a face and the high 8; an intensity is how far that noise moves the channel from the middle of its range, which it never leaves; the minimum and maximum are the lesser and greater of two draws; hue goes once round the circle and its range does not wrap past red; any id of the right shape is accepted, and any player of a server may use the command (this branch has no permissions).
- **Measured:** of 20,000 ids, 2.7% make a picture that is nearly black (mean brightness under 0.1) and 15.6% a dim one (under 0.25). While the exponent of brightness worked after the minimum and maximum it was 11.2% and 24.8%.
- **Limits of the prototype:** a picture size holds 256 pictures and the game's own take some, so past about 245 materials the rest are flat colour; past about 20 the hotbar is wider than a 1280-pixel screen; each discovery sends every player the whole package again (the view no longer vanishes: `package-replacement-spec.md`, "Appended blocks keep the meshes"; before that it was drawn again for 0.39 to 5.8 s); **in survival a material made after the server started cannot be picked up or placed until it is started again** (the list of items is made at the start, and the item system is the owner's to change); it is a prototype, so no generator version is released and any change to it changes every material.
- **Materials in planet terrain (2026-11-30):**
  - **The ground.** `voxunami_cave:planet_v2` is `planet_v1` with four slots, and the planet of a new world is of it (a world made before keeps `planet_v1` and has none). Until its generator is told which blocks they are, it makes the ground of `planet_v1` to the voxel. Told, it puts **deposits** in it: at most one in a brick and wholly inside, in one brick in eight, a ball of radius 3 to 8 voxels of one slot, replacing ground (grass, dirt or stone) and never air. Where they lie comes from the terrain seed, so it is public.
  - **When the world is opened to be run** (`game_shell::place_planet_materials`) the secret is started if there is none, each planet keeps `voxunami_cave:material_prototype` 0.1.0, the secret gives each slot's id, a block is made of each (in the order of the ids, which says nothing of the planets) and the planet's generator is told them.
  - **Records.** A material is recorded when it enters saved data (a stored brick at a save; a ship put into its file, with the private file written first) or when a player places or breaks a block of it.
  - **On the wire** (protocol 17): `PlanetMaterials`, once, when a client's body is within 16,384 voxels of the planet's solid core (`ServerConfig::material_set_distance`); the client tells its own copy of the generator and makes the planet's meshes again. Recordings hold it.
- **What I chose, for the owner to overrule:** four slots; the shape, size and number of the deposits; the 16,384 voxels; a planet is known by its terrain generator's name in the world's table; every planet's blocks are made when the world is opened, not when someone first comes near.
- **Limits:** because the blocks are made at the start, **every player is welcomed with the definition of every planet's materials, and finds them all in their hotbar** (their looks, not which planet each is of; with one planet, as a new world has, that hides nothing). Distant views are drawn without deposits, so they appear as bricks are loaded. A planet from a pack's body with `planet_v1` has none. Planet materials count toward the pictures a client can hold.
- **Visible traits (2026-12-01).**
  - **Drawn** by the server for every material of a planet's slots and every one with a record, when the world is opened to be run, each on its own from the world's secret (names `voxunami_cave:color_family`, `:metal`, `:roughness`); not saved.
  - **The byte of a colour family** (0 to 63): bright in bit 5, saturated in bit 4, the hue in the four lowest; a hue is a sixteenth of the circle with its middle at that many sixteenths from red. A channel is inverted when its mean over the picture's pixels is in the other half (a mean of exactly a half counts as the upper). The average colour whose hue is meant is the one the engine gives a block from far off (the mean in linear light); the turn is corrected until the average comes near the point of the sixteenth drawn from the id, looking all round the circle if correcting does not get there. All in whole numbers (`materials/look/family.rs`).
  - **Roughness** is a byte, 0 a mirror, 255 the roughest; **metal** is yes or no. Both go into the picture's specular companion (LabPBR `_s`), the same at every pixel.
  - **On the wire** (protocol 18; 19 since the families became 64): in `PlanetMaterials` for a planet's set; `MaterialsMet` for a material shown away from it: in a brick or an edit, as a dropped item, or in a distant picture of the world. The client draws the material again when told.
- **What I chose for the traits, for the owner to overrule:** every colour family, and every roughness, as likely as any other; 1 material in 4 a metal; where in its hue's sixteenth an average lands comes from the id, anywhere but the outermost sixteenth at each side; a plain material reflects 4 in 100.
- **What the traits do not do:** roughness and metal show **only as the sun's glint** (the engine has no reflections), so they make no difference in shade, at night or beyond the distance at which pictures are drawn, and little in most views: in a picture of the ground at noon, rough metal differed from rough plain stone-like material by at most 10 levels of 255, and a smooth surface shows its glint only where the sun mirrors into the eye. A family says which half the **generator's channels** average in, which is not exactly what the average colour then looks like: over 4,096 materials the average colour's own brightness was in the family's half for 97%, its saturation for 90% (80% of the saturated, since many hues average to a greyer colour). 4.6% have a nearly black average colour, as many as without families (4.1%): a texture that is very dark and in a dim family stays so. A texture whose channel averages near a half looks much alike on average in both halves. Dim families are hard to tell apart by saturation. A texture whose average is all but grey may miss its hue (2 of 4,096, with a chroma of 0.0001). A material never shown to a client (one only listed in its hotbar, or held in its inventory) is drawn from its id alone, and changes when it is first shown. Another pack's generator would have to give its own looks; nothing yet picks a look by the generator's name and version, which the client is told and does not use.
- **Not built:** the command that changes a secret after a leak; a record's finder and name; glow (no generated material gives light until the owner says otherwise); properties of materials other than density; and the server does not yet refuse an id it did not make (the development command makes any).
- **Friction in the engine (2026-12-04).** Blocks may grip differently (`engine:friction`, `decisions/players-and-ships.md`, "blocks that grip differently"). A material's friction is drawn since 2026-12-06 (section 2) and kept on the server (`PackageData::server_only`), and reaches ships' bodies as it is. **What I chose, for the owner to overrule:** the half octave, the 0.2 to 0.9 of a metal, and that no chat line tells it. **Measured** (floating point, 200,000 draws): the 10th, 25th, 50th, 75th and 90th are 0.14, 0.21, 0.39, 0.63 and 0.89; 17% grip under 0.2 and 7% over 0.9. Characters walk the same on every block still.
- **Rebound of materials (2026-12-06).** Blocks may bounce (`engine:restitution`, `decisions/players-and-ships.md`, "blocks that bounce"). A material's rebound is drawn from the property draw `voxunami_cave:restitution` (`materials/properties.rs`) and kept on the server as the friction is. **The owner:** rare above 10 in 100, possible up to 99 in 100, extremely rare. **What I chose, for the owner to overrule:** the table of quantiles (half of the table's draws under 0.02, 97 in 100 under 0.1, 995 in 1,000 under 0.3, 9,995 in 10,000 under 0.65, the top 0.99), and the tie (a metal's share moved a quarter of the way to the top, a smooth surface's up to an eighth). **Measured** over 40,000 materials of one secret: 3.6 in 100 rebound by more than 0.1, 0.6 in 100 by more than 0.3, 0.29 in 100 by more than 0.5, 0.06 in 100 by more than 0.65 and 0.02 in 100 (7 materials) by more than 0.9; 43 in 100 are under 0.02. Dead stone is the usual material and a ball that bounces is a find.
- **Density (2026-12-04).**
  - **Drawn** by the server with the visible traits, for every material of a planet's slots and every one with a record, from the property draw named `voxunami_cave:density`; recomputed when the world is opened, not saved. The formula is in `materials/properties.rs`, in whole numbers.
  - **Kept on the server** (`PackageData::server_only`): the value is in the table the server's rules read, as the block's `engine:density`, and in no byte a client or a recording is sent; a client's block of the material has the default, 1,000. Neither the protocol nor a saved file changed.
  - **What it does:** ships are as heavy as their blocks, so a ship of a heavy material is harder to push, turn and lift. Nothing else reads it.
  - **Told** by a chat line (a command's reply) the first time a connected player mines or places a block of the material, planet material or recorded one.
  - **What I chose, for the owner to overrule:** the formula in whole numbers; what a player has been told is remembered while they are connected and not saved, so they are told again after joining anew; the line gives the full id; an id typed into the development command that is no planet's material and has no record has no density of its own (it weighs 1,000 and no line is said).
  - **Measured:** of 20,000 materials about 52% are lighter than water, 9% under 100, 5% denser than lead; the middle one is near 940. A ship of ten blocks of a material and one development engine cannot lift off against gravity from about 4,000 up, 19% of materials. A cube of 27 blocks of the heaviest dropped on a raft of 36 of the lightest comes to rest, pressed 0.08 of a voxel into the floor and 0.13 into the raft (under 0.001 at one density); two cars joined by a ball, one 470 times the other's weight, stayed within 0.1 mm at the joint.
  - **What gives it away:** how a ship moves (accepted, section 7), among others the acceleration a pilot's readout shows.
