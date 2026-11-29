# Procedural materials (decided by the owner, 2026-11-26 to 2026-11-29; not built)

What materials made for each planet are, who knows what about them, and what is kept. Sections 1 to 7 are **decided**. Section 8 is what the decisions mean for the engine. Section 9 is **not decided**. How this was reached, with the reasoning and the measurements, is `procedural-materials-discussion.md`; the research on secrets is `seed-secrecy-survey.md`.

## 1. The aim

- Each planet has materials found nowhere else.
- A material has **hidden properties** (density, toughness, hardness, friction, impact elasticity, conductivity and others) and a **visible side** (texture, colour, roughness, metalness, glow). A texture blends authored textures and noise layers.
- It serves **markets**: a player who travels far finds a material with a wanted look or property and sells it. Holding a block of it must not lead to its planet, except for someone who has been near enough to that planet to be sent its looks (section 7).

## 2. What a material is

A material is a block with a string id. It has **one seed: its id**.

| Part | What it is | Who has it |
|---|---|---|
| **Id** | `my_generator_pack:m` and hexadecimal digits from `keyed_hash(id key, planet and slot)`. The namespace names the generator; the digits mean nothing | public |
| **Visible traits** | colour family, glow, roughness, metalness, chosen by the property generator | clients that are shown the material |
| **Look** | `texture_generator(id, visible traits)`; the id is the texture's seed | the client draws it |
| **Properties** | `property_generator(keyed_hash(property key, id), terrain traits)` | the server; a client only on discovery |

- A **slot** is the number a planet's terrain generator writes for one of its materials. **Terrain traits** are inputs a material gets from where it comes from.
- The id key and the property key are derived from the **world's secret**, which never reaches a client. Derivation uses **BLAKE3**, never the engine's `mix` or noise, which can be run backwards.
- The look and the properties share only the public id, so a look says nothing about a property beyond what the visible traits are chosen to say. The texture generator only draws, so the server never runs client code to learn a number.
- The far colour of a material is the client's own average of the texture it drew. The server sends no colour for it.

## 3. Generators

- A world may use **several material generators**, and third parties may write them as **wasm**.
- The **texture generator runs on the client**, as wasm (the first version differs, section 7).
- The **property generator is never sent to a client**. Secrecy does not rest on that: a generator pack may be published, since the key is what is secret.
- A third-party generator is given a material's derived value and traits, never a key.
- A world that has used a material generator **depends on it from then on**. The two ways off: rewrite the generator, or replace its pack with static block types equal to what was depended on (the same ids). The second is practical only for a world with few materials, since every id in use must be defined.
- **Properties are recomputed, not saved**, so they must come out the same on every machine and every later build.
- Generated output that is stored is a **cache** and may be deleted.

## 4. What a client is told, and when

- **A planet's material set**, before its ground is drawn: for each slot, the id, the visible traits and any look override. The **server** sets the distance at which it goes; a client's view settings do not. It may be sent before the player lands.
- **A property only when it is discovered**, one material and one property at a time. This is every server's default: density perhaps on picking the material up, conductivity only in a machine that measures it. An operator may choose to send more.
- The server accepts **only ids it made**. It never takes a material id from a client, an imported build or a command without checking it.

## 5. What the server keeps

- **Kept permanently:** the world's secret, the generators' code and the textures they blend, and a record of each material that has entered saved data: where it came from, its terrain traits, the generator version, who found it and the name they gave it.
- Origin, traits and version are written **the first time the id enters saved data** (an edited brick, a ship, a held thing). An id cannot be turned back into a planet, so without them its properties could not be worked out again.
- **The first player to pick a material up names it** and is recorded as its finder.
- **Not kept:** properties. A large server running for decades may discover billions of materials.

## 6. Overrides and packs

- A hard-coded definition may **override part** of a generated material, for example to replace a texture that turns out to look like a swastika.
- The same id may be instructions to a generator, or the id of a static block in a drop-in replacement pack.
- A bad texture can also be answered by giving that id **another texture seed**, with no picture to draw.
- A property override stays on the server. A look override reaches a client together with the id.
- **Every pack says whether it is sent whole or lazily**, and it must be possible to send only the part a client needs. A generating pack has no file for each material; a static pack with picture files has to send those in part.

## 7. What is accepted

- **A look is a fingerprint.** Whoever has been sent a planet's set can match a bought block to that planet.
- **Behaviour reveals.** Walking, bouncing and how a ship moves show some properties without a machine.
- Where each slot lies can be computed by anyone from the public terrain seeds. What fills it cannot.
- **Losing the world's secret changes every material.** A copy of a world without it cannot work out any material, discovered ones included.
- **Materials do not move between worlds**: another server did not make the id, so it does not accept it.
- **A recording** holds ids and visible traits, so it must carry the texture generator, or name it by hash and keep it, or old looks change or go missing.

### The first version

- A measuring machine **shows its reading**; the server keeps no record of who knows what.
- **Texture code built into the client** first; third-party wasm texture generators later.
- It may keep material names in today's block registry (perhaps 150 to 200 MB for a million materials; an estimate), which **must be replaced before the first release**.

## 8. What the engine needs

None of this is built. Facts about today's code were read there; the rest is my judgement.

| Need | Today |
|---|---|
| Block properties that stay on the server | a block's definition is sent with every property it sets (`BlockDefinition::encode`) |
| A place in the world file that is never sent, and the secret in it | the world description sent to each client holds the seed and the recipes |
| Blocks made while the world runs, and a client's block table that grows | block definitions reach a client in one package, sent whole |
| Room for billions of material names | a registry holds every name in memory, removes none and is listed whole to each client; its numbers are 32 bits |
| Messages for material sets and discovered properties (a change to the wire) | none |
| A picture cache that evicts | a client holds at most 1,024 pictures at once |
| Overrides for a material that does not exist yet | a patch changes only a block that exists when packs load |
| Packs sent in part | a pack's file list is sent whole, and is limited to 10,000 files and 1 GiB |
| Third-party generators in wasm | planned in `wasm-generator-host-spec.md` |

The time a client takes to draw a planet's textures has not been measured.

## 9. Not decided

The right column is **my proposal** only. The first row is needed for section 4 to hold.

| Question | Proposal |
|---|---|
| How one known property is kept from giving away the others, which all start from one derived value | each property and each visible trait is drawn separately, by BLAKE3 over that value and its name; never through the engine's noise, which gave a seed back from one property in about 40 µs (measured) |
| How many digits an id has | 32 (128 bits); with 16 the chance of two materials sharing an id would be 2.7% at a billion |
| Where material names are kept, at scale | with the data that uses them, not in the world's registry |
| How the secret is handled | 256 bits from the operating system; never described, sent or recorded; a type that cannot be encoded, and a test that searches everything sent for it; never used for gameplay randomness |
| Whether a copy of a world given to a player holds the secret | no |
| How looks and properties stay the same for ever | whole-number arithmetic; test values checked at load; released generator versions never edited |
| How a client knows which texture generator version draws a material | sent with the visible traits |
| What is sent for a material met away from its planet (on a ship, in a trade) | the same id, traits and override, for that material alone |
| What happens to a build brought from another world | its materials stay as unknown blocks, preserved |
| How terrain generators declare traits (the owner's idea) | named keys with whole-number values, public, with no search for a seed that fits |
| How much a planet's public kind may shape its materials | it may move ranges, never decide which material |
| Hints about origin, and names | a hint is coarse and the same every time asked; a name is checked like a nickname, an operator may change it, the finder chooses whether to be shown |
| Materials numbered in order may hint that two share a planet | accept in the first version |
| Where an operator's overrides live, and how a lazy pack is sent | in the operator's own pack; the server pushes what a client may see, and a client does not ask by name |
| What to build first | the wasm host's steps 1 to 3, which change no file format |
