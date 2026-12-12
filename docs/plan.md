# Plan

What is built, what is next, how the plugin and mod system is meant to grow, and what is still open. Decisions that hold
everywhere are in `design-decisions.md`; wishes that are not scheduled are in `future-goals.md`; what each finished phase
built is in `build-log.md`. Status key as in `design-decisions.md`.

## Build plan
Phase 1 is the walking skeleton. Each step ends with passing tests, clippy, rustfmt and a suggested commit.
- 1a Foundations: identifiers, coordinates, grid storage, registry. **Done.**
- 1b Terrain: density fields with bounds and footprint, deterministic noise, generator-version octree, brick
  generation with pinned golden digests. **Done.**
- 1c Seeing it: CPU meshing, wgpu renderer, window with fly camera, offscreen render tests, integrated-GPU check. **Done.**
- 1d Saving: world container with sections, edits over generated terrain, unknown-data preservation tests. **Done.**
- 1e Server and stream: message protocol, loopback transport, recorder, replay-equals-live test. **Done.**
- 2 Second game (Voxunami 2048) and the shared shell. **Done.**
- 3 The network: TCP, hosting, joining, dedicated servers. **Done.**
- 4 Infinite 2048: numbered landscape, pushing, coasting, merging. **Done.**
- 5 Other players drawn, server brick cache, compact generator tree. **Done.**
- 6 Levels (protocol 2, file format, server, client, session) and a text command channel with `/level`. **Done.**
- 7 Block states and shapes in block definitions, detailed quads, light in the quad (with its spike). **Done.**
- 8 Numbers as block states in 2048 (colours by state in the engine, generator v2). **Done.**
- 9 Tools in 2048: the push names a tool, and the tool decides how blocks combine. **Done.**
- 10 Chain pushing in 2048: stone pushes a row of up to 12 blocks. **Done.**
- 11 The light rule (first lattice rule), tested against a search from the sources. **Done.**
- 12 Block light in Cave: lamp block, light channel, streaming, ambient light in the renderer. **Done.**
- 13 Fire in Cave (the second lattice rule). **Done.**
- 14 The `lattice` crate (active voxels, voxel chance) and a budget for the light. **Done.**
- 15 The `physics` crate: a walking body on Rapier, pinned across Windows and Linux. **Done.**
- 16 Cave gravity and collision: the server moves the players (`/fly`, `/tp`). **Done.**
- 17 Voxunami Eels (3D Tron) and the shell hooks it needed. **Done.**
- 18 Mod stage 1, first step: a game's content as one declared package (`ContentPackage`). **Done.**
- 39 (built, owner 2026-10-23, 2026-10-24 and 2026-10-25: 39-1 and 39a to 39g; 39g is that ships meet the ground of a planet, with the same weakness looked for elsewhere. The planet's ground, bricks and coarse nodes in `terrain`; a ship with terrain and its file; the server reading it; the wire (protocol 8) and the client generating its bricks; walkers on a planet, the gravity of a level and a planet's mass; the levels of detail of a planet; and the level `mini_cosmos` with a planet of 1% of the Earth's radius in it, which is the first level of a new world. What is open is listed at the end of 39f in `planet-spec.md`) Planets are ships: a ship may have terrain generator versions and send them to the client, so that the client generates its unmodified bricks without downloading them (`lod-spec.md` 3.8): `GridTerrain` on
  `MovingGrid`, the ship-file section `engine:grid_terrain`, read-through generation on the server, the wire and the client, colliders from generated bricks, a sphere generator with analytic coarse cells, and then the ground of a level as a ship. Phase 38 is
  built to fit it.
- 38 (in progress, owner 2026-10-23; before 33; 38a to 38i built, and tight bounds with pruning of cubes that hold nothing (`lod-spec.md` 9b); Cave waits for faster coarse cells, see `lod-spec.md` section 9) Levels of detail for terrain and ships alike (`lod-spec.md`, steps 38a to 38l): coarse cells (dominant block, fill, light), one octree
  refinement rule by distance, hybrid streaming (the client derives unedited terrain, the server sends edits and ships' nodes), reverse-Z with an infinite far plane, orientations in `f64`
  (protocol 7), coarse nodes in the stream (protocol 8). Planets are a later phase that this one must leave room for.
- 37 (far future) Learning NPCs: brains as data (a network in a fixed format plus a manifest of sensors and actions, in the content
  package), learning in the background with results applied at a tick boundary, weights saved with the world (`future-goals.md`, goal 3).
- 36 (far future) Tentacle locomotion: an octopus character and NPC on articulated sub-grids (goal 1).
- 35 (far future) Airship features: command chair and third-person view, clicking parts for menus, drills, turrets, headlights (goal 2).
- 34 (far future) Dynamic lights: lights carried by entities and grids and drawn by the renderer (headlights, a lit ship passing over ground).
- 33 (planned, after 32) The native and WASM loaders (mod stages 3 to 8): dogfood the API, spike and measure both loaders, generator
  mods, hostile-mod tests, the mod list in the handshake, server-side hooks with budgets, assets and an SDK. The ABI is frozen only
  after Phase 32, because it encodes frames. Phases 34 to 37 are not ordered against it.
- 32 (planned) Moving grids (structures), with the owner's decisions of 2026-10-18 (`design-decisions.md`): grids in the stream with
  transforms; a matrix per grid in the renderer; Rapier bodies from blocks (mass from `engine:density`), full rotation, world gravity
  aboard; connectivity and splitting; docking connectors with a configurable attraction force; players and entities simulated in their
  frame; levels of detail per grid for drawing, for collision (coarse colliders, aggregated mass) and for streaming; a grid saved in
  flight as a file of its own. Specified in `moving-grids-spec.md` (steps 32a to 32m, with a pause after 32h), answered 2026-10-20; 32a (frames), 32b (grids on the server), 32c (protocol and replay), 32d (renderer and picking) and 32e (bodies), 32f (the gravity field) and 32g (aboard) and 32h (Cave's ship commands and the first flight) and 32i (saving and loading) and 32j (fast ships stop at thin ground) and 32k (terrain colliders on a budget) and 32l (splitting) and 32m parts 1 and 2 (merging; docking, the dev docking port and `/ship undock`) built; the pause after 32h is over. and the invariance tests of 32m, every block in every orientation, the lever, and metric gravity (5 metres a second a second) built; 32m is done. Next: to be chosen with the owner (see Open).
- 31 (built) A wider material palette: the renderer's palette in a storage buffer, 1,048,576 game materials instead of 240 (renderer-only; saves and protocol unchanged). Phase 32 (moving grids) is next.
- 30 (built; `ui-spec.md`) Server-driven UI: a UI the server describes in the value vocabulary and the stream drives; the HUD, the command line, questions and Cave's hotbar are on the screen, not in the title. Phase 31 is next.
- 29 (built; `data-packs-spec.md`, `pack-format.md`) Data-driven block packs (JSON), the generated JSON Schema, `check-pack`, and patches: tags by
  union, patch operations, dependency order, loud failures (revision 5; mod stage 2). Phase 30 is next.
- 28 (built; `content-package-spec.md`) The content package at the handshake, carried by recordings (revision 3). Phase 29 is next.
- 27 (built, 27a to 27i; Phase 28 is next) Entities and items: server-owned entities with typed components, inventories, the protocol messages and the
  `engine:entities` section reserved before 1.0; players become entities; the prompt facility. Specified in `entities-spec.md` (steps 27a to 27h,
  with a pause after 27d). Control targets, the `Brain` slot and block data stay planned for the phases that first need them.
- 26 The client interface (client plugins: message handlers, view hook, HUD line, key and mouse actions, `.`-commands) and the bulk light
  hook that took the scaled-light concepts out of `world_view`. **Done.** Specified in `client-interface-spec.md` (steps 26a to 26d).
- 25 Declared messages (a `Message` trait and a generated check, no codegen) and a command registry with `/help` (revision 4). **Done.** Specified in
  `messages-and-commands-spec.md` (steps 25a to 25d).
- 24 Property bags on block definitions, per state; `emission`, `flammability` and `passable` left the engine (revision 2). **Done.** Specified in
  `property-bags-spec.md` (steps 24a to 24d); the multiscale benchmark did not regress. A tag is a bool property; no separate tag type.
- 23 The registrar and events; Cave's light, fire and movement become plugins, and 2048 and Eels too (revision 1). **Done.** Specified and
  recorded in `plugin-api-spec.md` (steps 23a to 23e); the new crate is `plugin_host`. Golden sessions lock the recorded stream and the saved
  world of each game bit for bit, on Windows and Linux, in any order of the plugin list.
- 22 Multiscale light cells of any width (1 to 32), a hook for the client's view, four odd-width schemes benchmarked. **Done (a spike).**
- 21 Multiscale light schemes (32/16/8/4 levels, cells to 4/8/16/32) and per-scale weights, benchmarked. **Done (a spike).**
- 20 Cave's sky is dark until there is sky light, and the window's own commands start with a period. **Done.**
- 19 Multiscale light spike in Cave: four scales of 16-level flood fill (cells of 1, 2, 4, 8), switched with `/light`. **Done (a spike).**
- 1f Launcher and first game crate: `world_view`, the `base_blocks` plugin, Voxunami Cave, the launcher; the old viewer
  retired. **Done.**
The physics spike is done (`docs/history/physics-spike.md`); the adapter for rigid structures belongs with the structures work.

## Proposed
- The level Cosmos, the real solar system at its real size for rockets, orbits and the map (owner, 2026-12-11): built (the Sun, eight planets and the Moon, real masses, orbits, spins and heights, arrival on the Earth; four engine limits that were set for a 64 km planet raised): `specs/cosmos-spec.md`. **Before** the home planet is changed (the next thing the owner wants: a weight that is not the mass, `lift-off-and-antigravity-options.md`: the owner said yes to a ratio below nothing and to rare buoyant materials, and not to worry about fuel yet).
- Squishy blocks, from sponge to waterbed (2026-12-10): phases 1 to 5 are built (springs, sleep and edge cases, breaking, memory foam, firming, crumple, and 1 generated material in 20 squishy): `specs/squishy-blocks-spec.md`.
- Order of features, to let real uses shape the engine and the plugin API before either is frozen (proposed 2026-10-16;
  the guide is: do first what is expensive to change later, what is most uncertain, and what gives a second user to a
  shared piece). 1. Levels: a level id through the protocol, save format and server, with one level existing; then a text
  command channel (done: Phase 6). 2. Block shapes in block definitions (open faces, collision shape, translucency, light), with a spike
  on how light reaches the 8-byte quad (done: Phase 7). 3. 2048 tools: chain pushing and tool-chosen merging (done:
  Phases 8 to 10, with numbers as block states). 4. Lighting with
  directional flood fill: the first lattice rule, under the phased-tick rule and its partition-invariance test (block
  light, the rule and its tests: done, Phases 11 and 12; sky light with directions: not).
  5. Random ticks and fire in Cave: the second lattice rule; only then extract the common lattice-rule shape
  (neighbourhood snapshot in, edits out, deterministic random numbers, active region, budget; done: Phases 13 and
  14, see `design-decisions.md`, "Decided (rules for lattice simulation and physics)"). 6. Cave gravity and
  collision on Rapier (done for players: Phases 15 and 16). 7. Eels (done: Phase 17). 8. Mod stages 1 to 5 (see below),
  started once step 5 shows what a block definition and a rule hook carry. 9. Sub-grids with hinges and pistons, and Sculpt.
  10. Mod hooks: lattice rules first, then physics (engine-provided motor and piston parts that mods configure rather than
  implement). 11. Portals, user shaders, assets and an SDK. Level awareness must be in the mod API from its first version.
- Mods for players (proposed 2026-10-16; today plugins are compile-time crates, see `design-decisions.md`, "Decided"). One host API, two loaders:
  the contract is a versioned table of C-callable functions the host hands to a mod, plus a few functions the mod exports
  (register content, generate a brick, later: tick and message hooks). A native-library loader (C ABI, for mods the owner
  trusts: first-party add-ons, server-admin installs) and a WASM loader (sandboxed, one file for every platform, for mods
  players download) sit behind that one contract, so a mod written in C can be built either way. Native code cannot be
  sandboxed and cannot be forced to give the same floating-point results on every machine, so only the WASM loader is
  for untrusted mods and for anything clients must reproduce, such as terrain generators. Bulk calls only (whole bricks),
  never per-voxel calls across the boundary. Staged, each stage ending with something that runs and is tested:
  1. Settle the in-tree plugin API with the games we have (more of 2048's materials and Cave's rules into plugins), so the
     contract is shaped by real uses. 2. Data-driven mods (a folder or zip with a manifest: blocks, colours, materials):
     no code runs, and it forces the manifest, mods folder, ids, versions and missing-mod behaviour. 3. Dogfood the API:
     run `base_blocks`' generator through it; the pinned digests must match the native output exactly. 4. Spike both
     loaders as throwaway prototypes and measure boundary cost, generator speed against native, and identical results on
     Windows and Linux; choose from the numbers. 5. One narrow code mod type, terrain generators, with tests that
     hostile mods (endless loop, huge memory, wild writes, crash) are stopped. 6. Multiplayer: the handshake lists the
     mods a world needs by id and hash, and mismatches are refused clearly; downloading comes later. 7. Server-side
     logic hooks with CPU and memory budgets, on top of the phased-tick rule. 8. Assets, an SDK, templates and an example
     mod; only then promise compatibility. The API is labelled experimental until others have written real mods. A mod
     cannot add GPU code, change the engine's internals (save container, network protocol, renderer, physics), touch the OS,
     or depend on wall-clock time or unseeded randomness.
- Plugin shape revisions (proposed 2026-10-17; the owner wants the first release shaped as well as it can be while there are
  no players and no saved worlds to protect, especially the parts modders touch). They come from comparing this design with
  Hytale, Minecraft (Java and Bedrock), Factorio, Luanti, Vintage Story, RimWorld, Starbound and Veloren. The eight weaknesses
  they answer, the options weighed for each, what they leave open, and the sources are in
  `docs/history/plugin-architecture-review.md`. Five changes, in the order they depend on each other, each small in API terms:
  1. **A registrar and a few events (Phase 23).** A plugin is one function handed a `Registrar` (on the server and on every
     client) and registers what it adds: blocks, channels, property keys, commands, message kinds, tick systems, event handlers,
     save sections, and client hooks (a HUD line, key actions, client commands). That list is the API's size budget: an eighth
     kind of thing needs a reason written here first. Events are few, named and batched: `BlocksChanged` carries a slice of
     changes, never one call per voxel, so the later WASM boundary stays bulk-only; `PlayerJoined`, `PlayerLeft`, `LevelChanged`,
     `WorldLoaded` and `WorldSaving`; and two "ask first" events, `BlockPlaceRequested` and `BlockBreakRequested`, whose handlers
     may refuse. Order is part of the replay contract: every handler and system runs in one sequential order given by explicit
     `after`/`before` and, for ties, plugin id (never hash order, never in parallel), so one stream gives one world on every
     machine. Declared channel reads and writes are checked, not trusted and not scheduled: in tests and debug builds a system
     that writes a channel it did not declare fails, and so do two systems that write one channel with no order between them (the
     check Bevy calls ambiguity detection). Rules keep the shape of the lattice decisions above: snapshot in, edits out, budget;
     a system that writes the world directly is marked exclusive, and the partition-invariance test stays. Whether the common
     shape of the three rules (classic light, multiscale light, fire) is extracted as a `LatticeRule` kind is decided by
     converting them, not in advance (the earlier decision was that two rules did not show it). Cave's light, fire and movement
     become three plugins that talk through events (`set_block` stops calling them); 2048's and Eels' rules follow; and
     `GameDefinition` shrinks to what only a game says (name, controls, camera, tick rate). Done the way Phase 18 was: tests
     that pin the saved bytes, the generator digests and every existing Cave test come first and pass unmodified afterwards.
  2. **Property bags on block definitions (Phase 24).** A block definition carries namespaced, typed properties that plugins
     register, instead of fixed fields. `emission` and `flammability` (read only by Cave's rules) move to `base_blocks`' own
     keys; `passable` goes with movement; the engine keeps only what it reads itself: colour, shapes, see-through, state colours.
     A key has an identifier, a value kind (bool, integer with a range, the id of a registry entry, string; nothing a rule reads is
     a float, which keeps simulation bit-identical), a default, a doc line, and whether only clients read it. A bool property is a
     tag (set membership; packs merge tags by union). A table is built from definitions once into one column per key, indexed by
     block id, read through a typed handle (a plain array index in the hot loops); an unknown key, a wrong type or a value out of
     range is an error naming the file and the path. The same value-kind vocabulary serves message fields, command arguments and
     configuration, so there is one small schema language, not three. Per-voxel data stays in channels (already a namespaced bag
     per voxel); properties are the same for every voxel of a block.
  3. **The server sends the content package at the handshake (Phase 28).** `Welcome` carries, or names by hash, the package: block
     definitions with their properties and shapes now, assets and generator WASM later. A client needs no plugin installed and
     builds its block table from the package; a recording carries it, so a replay plays with no plugins present; clients cache by
     content hash (Minecraft's server resource packs do the same). Until WASM generators exist, terrain generators stay compiled in
     (clients still regenerate terrain from the seed) and the package carries data only. For a generator that cannot be made
     bit-identical, a *server-streamed* generator kind (its bricks are sent, nothing is regenerated by the client) is the escape
     hatch, at the cost of bandwidth. Client code finds blocks by identifier on connecting, never by compiled-in ids.
  4. **Messages and commands that are declared (Phase 25).** A plugin's message kinds are declared with a field list in the shared
     value vocabulary, so both ends come from one definition, the round-trip test is generated, and unknown kinds stay ignorable;
     the engine's own hot-path messages (brick edits) keep their hand-written compiled codecs. A command registry takes a name,
     typed arguments, a usage line, a handler and a permission level, and `/help` and the unknown-command reply are generated from
     it; the window's period-prefixed commands are registered the same way by client plugins. Not Brigadier-sized.
  5. **A generated schema for the data format (Phase 29, with data-driven mods = mod stage 2).** A JSON Schema is generated from the
     registered keys and kinds (never written by hand, so it cannot drift), so editors complete and check files, and
     `voxunami check-pack` reports errors with file and path. How one mod changes another's blocks (patch and overlay order) is
     designed in the same phase; see "Open".
  How they map onto the mod stages above: stage 1 (settle the in-tree API) is revisions 1, 2 and 4; stage 2 (data-driven mods)
  is 5 and the patch design; the handshake of stage 6 is 3, which needs only serializable definitions and so does not have to wait
  for JSON loading. None of this adds a loader: the native and WASM loaders (stages 3 to 8) are the last phase, still decided from
  measurements.
- More improvements added to the plan (owner, 2026-10-17: do them all, put the palette widening and the WASM and native loaders
  last; the review's "worth it" verdicts for a team of two are advice about order and size, not a reason to leave any out). Besides
  the five revisions above:
  - **Client interface (Phase 26):** plugins register a HUD line, key actions and period-prefixed client commands (pure functions of
    the stream plus local state, so replay is unaffected); and the scaled-light leak is closed: a bulk client hook turns a brick's
    channels into brightness, `ScaledLight`, `LevelFormat` and `MAXIMUM_LIGHT_SCALES` leave `world_view` for Cave, and the multiscale
    light stops being a spike.
  - **Entities and items (Phase 27):** server-owned entities (id, kind from a registry, pose, typed components from the property
    machinery; large or articulated things are grids with a transform, as decided), items as registry content with stacks that carry
    components, an inventory, and the protocol messages and the `engine:entities` save section, reserved before 1.0 so old recordings
    never need a second decoder. No ECS.
  - **Patches (inside Phase 29):** tags merge by union; other changes to a definition are patch operations by namespaced id (`set`,
    `add`, `remove` on properties, and a JSON-Patch-style `test`); mods apply in dependency order, ties by id; a patch that does not
    apply is a loud error naming file and path. No scripted data stage.
  - **Data-driven JSON blocks and packs (Phase 29)** with `check-pack`, and **server-driven UI (Phase 30)**: UI described by the server
    in the value vocabulary and driven by the stream, so replay holds.
  - **Wider palette (Phase 31):** the renderer's material palette moves to a storage buffer; a renderer-only change (see "Open").
  - **Native and WASM loaders (Phase 33):** mod stages 3 to 8 as listed above: dogfood the API, spike both loaders and measure,
    generator mods so generators can travel in the content package, hostile-mod tests, the mod list in the handshake, server-side
    hooks with budgets, assets and an SDK. The last phase, because it matters only with code from outside.
- Requirements pulled forward from the far-future goals (proposed 2026-10-17; the goals and their difficulty are in `future-goals.md`: an
  octopus that walks by touching walls with tentacles, airships whose blocks and mods work aboard a moving grid, and NPCs with learning
  neural networks). None of them is scheduled before the phases above, but each needs something to be true of the plugin API now,
  because it would break mods later; all are cheap while no world, mod or recording exists.
  1. **Rules see a grid, not the world (Phase 23).** What a rule or handler is given is a `GridView`: one grid and local voxel
     coordinates. A grid is addressed by a `GridId` (a stable unique id; a level's terrain is its root grid), which replaces
     `(LevelIndex, VoxelCoordinate)` as the address in `ActiveVoxels`, in `ServerWorld` voxel access, in events (`BlocksChanged` says
     which grid) and in the saved pending-work sections. Only root grids exist until structures are built, so this is a type change
     now. A plugin has no way to read a neighbour in world coordinates, which is what lets a modded wire, piston or door work on a
     moving grid with no work by its author. Facts about the world come as services on the context in the grid's own terms
     (`gravity()` is the world's gravity as a direction in the grid's local axes, so it changes as a ship turns; `world_position(local)`;
     `sky_exposure(local)`), never as raw coordinates.
  2. **Named tick phases (Phase 23):** messages, decide (brains), pre-physics, physics, post-physics, rules, send; systems and handlers
     are ordered within a phase. Physics is an engine phase, single-threaded as decided, so a plugin's controller applies forces
     before it and reads contacts after it.
  3. **A determinism class on each system (Phase 23):** `Deterministic` (the default; covered by the pinned digests and the
     partition-invariance test) or `Mind` (may differ between machines, so it may only emit *intents* through the validated path a
     player's input takes, and never writes the world). One enum now; it is what lets a learning NPC exist without breaking the rule
     that simulation is bit-identical.
  4. **A `BlockUsed` event (Phase 23):** a player used a block (grid, local position, player, hit), beside the two ask-first events.
  5. **Engine-reserved properties (Phase 24):** the engine registers some keys in the same bag: `engine:density` (a block's mass, for
     bodies) and `engine:placeable_on_moving_grids` (bool, default true: the one thing a mod author sets for airships).
  6. **A frame-invariance test (Phase 23, then required of every plugin rule):** the same rule on the same scene in a moving grid, turned
     by multiples of 90 degrees, and in a static grid whose local gravity is the same vector gives identical local results (the
     partition-invariance idea applied to frames; gravity is the one input that depends on the turn, so the static grid is given
     it). It makes "works aboard an airship" a tested property.
  7. **Client (Phase 26):** view modes (a server-set camera, a third-person orbit about an entity or grid) per control target, and
     picking that returns a grid and a local position.
  8. **Entities (Phase 27):** an entity's pose is a frame and a local pose, players included, the frame being the world or a grid (so
     a minecart on a ship's rail, or a player aboard, is simple to represent); a *control target* (a player's inputs go to an entity
     whose kind supplies the controller and the input mapping: walking, flying, a ship through a command chair, an octopus); *block
     data* (sparse per-block component bags for furnaces, chests and the like, saved and replicated with the grid in its own
     coordinates); a `Brain` slot that emits intents; and inventories.
  9. **The API's size budget counts verbs, not kinds of content.** The verbs: content (into any registry: blocks, items, entity kinds,
     brain models), channel, property, command, message, system or handler, save section, client hook. A new kind of content is not a
     new verb.
  10. **A `GridId` is a stable unique id within a world, not an index (Phase 23):** ships are made, split, merged, saved and loaded
     independently of any level. Ids come from a counter saved with the world (so a replay and a reload agree). A ship file carries an
     origin id of its own; loading it into another world, or twice into one, allocates a fresh `GridId`.
  11. **Nothing in the API assumes a grid is small (Phase 23):** no call returns a whole grid or scans one densely; access is by region,
     by active set, or by neighbourhood; so a grid the size of a moon, and levels of detail for drawing, collision and streaming, can
     come later without changing a rule.
  12. **Grid files (reserved in Phase 27, built in Phase 32):** a grid's saved form is a standalone file in the container format with its
     own registry and channel tables and its block data, so it is portable to another world (decided 2026-10-18); sections that are
     optional hold its flight state (pose, velocities, pending rule work), and a load into another world drops them. A world file refers
     to a ship by `GridId`; the world and its ships are saved at one tick so that they agree. Entities aboard belong to the world, not
     the ship file.
  13. **Merge and split are grid operations (reserved in Phase 23, built in Phase 32):** docking merges two grids into one (decided
     2026-10-18). `GridMerged { from, into, transform }` and `GridSplit { from, parts }` are events and stream messages; the transform is
     lattice-aligned (a turn by a multiple of 90 degrees and a whole-voxel offset); ids of parts come from the saved counter; a
     merged-away id leaves a tombstone naming its successor and the transform, so a saved reference to it still resolves; entities in
     the frame are re-framed. Anything that blocks the merge or the split is the engine's to refuse, not a plugin's.
  14. **Plugin state must survive a merge and a split (Phase 23):** persistent per-grid state is keyed by voxels (so it can be moved by
     the transform) or is a cache the plugin can rebuild from the voxels; the registrar's save-section hook says which. The tests
     of requirement 6 grow two: a scene built as two grids and merged settles to what it would have been built as one (merge
     invariance), and the converse for a split.
  15. **A prompt facility (Phase 27):** a choice sent to one client (a title and options) and its answer, with the entity held until
     answered. First use: the missing-ship case (spawn at the world spawn, spawn in midair, quit to title). The UI of Phase 30 can
     restyle it.
  16. **A world-space fallback pose is saved with every entity whose frame is a grid (Phase 27's entity section),** for the midair choice
     and for any grid that cannot be loaded.
  17. **Gravity is a field (Phase 32, owner 2026-10-20):** `gravity_at(local position)`, summed from sources, where a source is the level's own
     and any ship above a configurable mass; replaces `gravity()` in requirement 1. Huge ships pull (the earlier "undecided" is now yes).
  18. **One cross-grid conversion and one door (Phase 32 builds the conversion; the door waits for the first fluid):** `voxel_in_other(from, voxel, to)`
     is a pure function; a mailbox of outflows and inflows (conserving, ordered, rate-limited) is the only way a rule affects another grid, for
     fluids and for current on a channel (`future-goals.md`, "Ship goals" 3). Rules still never read another grid.
  19. **Grids can be loaded and unloaded while the server runs (Phase 32):** parking for the simulation distance and for a ship that leaves with its
     pilot; a grid's header says what to do when its pilot logs out (`stay` or `vanish`); a server setting can override it.
  20. **Ship simulation distance and unload distance are server settings (Phase 32);** terrain should get the same shape later.
  21. **Mesh keys are `(grid, brick)` and can grow a level of detail** (Phase 32 draws level 0): terrain's levels of detail, when built, serve
     grids too (`future-goals.md`, "Ship goals" 1). Phase 38 builds them: `lod-spec.md`.
  Not changed by the goals: the content package, the schema, patches, the palette. One ordering consequence, accepted by the owner
  2026-10-18: the loader ABI (Phase 33) encodes the coordinate model, so it is frozen only after grids, frames and entities exist
  (Phases 27 and 32).
- **Draw only the faces of a brick that can look at the camera** (**built 2026-11-09**: `GpuBrick::each_range_facing_camera`, `Placement::camera_in_cells`, the switch `set_skip_faces_looking_away` (`VOX_WITH_EVERY_FACE=1` in a screenshot or a benchmark); the numbers and tests are in `contact-trace-spec.md` section 12 and the build log; what follows is the proposal as it was made, with the tests it asked for). The quads of a brick are in the order of their faces (`GpuBrick::quad_faces`, `detailed_faces`; the shadow maps already draw ranges of them), but the picture draws all six faces of every brick and the rasteriser throws away the half that look away, after shading their vertices. A face can look at the camera from somewhere in a brick only if the camera is on its side of the brick's far end, taking the brick's turn and scale into account (a brick the camera is inside of draws all six). Measured on the integrated GPU, Cave, with the sun's ray walk: 23.05 to 17.19 ms (pitch -35), 17.21 to 13.64 (pitch 0), 16.91 to 11.20 (pitch -80); the pictures identical (0 of 921,600 pixels differ, at two pitches). Tests to write first: the ranges against a brute-force test of every quad of random bricks (turned and scaled ones too, the camera inside, outside and on a face's plane); a GPU test that the picture equals the picture drawn whole, from many camera places, on every adapter. Costs up to three draws a brick in place of one (the pool of bricks drawn by indirect calls, proposed for the shadow maps, would remove that). Details: `contact-trace-spec.md`, section 11, and the build log.

## Open
- **For the owner (2026-12-09, measured, nothing changed): what to do about the ground a fast ship needs.** A ship that is in the ground or comes down on it at 3,000 voxels a second stops the server for 12 s, at 10,000 for 29 s (5.6 ms a brick to make and 2.7 to drop, linear in the speed); the options, with what each cost and did to the ground-and-ship tests, and what I would do, are in `decisions/players-and-ships.md`, "Open, measured, nothing changed"; the measurements in `ship-terrain-cost.md`.
- **To do, not scheduled (owner, 2026-12-04): a full `functools.lru_cache` costs a script run time that its steps do not show.** The interpreter
  searches the cache's entries to drop one and charges nothing for the search (what was measured: `history/build-log.md`, "Scripting: sets and
  dictionaries whose keys shared one chain"). The change belongs in the fork of the interpreter. By default only ops run code.
- **To do before the dev ball joint is called finished (owner, 2026-11-10; the numbers are those of the owner's reply to the ship audit of 2026-11-09; the reasoning, with what was read and what was run, is in `decisions/joints-and-cars.md`, "The owner's reply to the ship audit").**
  *Decided (owner, 2026-11-10):* (3) a player aboard a ship in orbit floats, and walks in a spinning ship by the centrifugal pull; the floating player moves with **suit thrusters** (in air by ducted fans, in a vacuum by EVA thrusters that may need fuel later), **with no dampeners**, "up" **follows a ship's thrust**, the EVA thrusters are **not strong enough to hover** over the 5 m/s/s planet but **add to a jump**, and they are **toggled with the key KSP uses for RCS (R)**; (4) **the present behaviour stays** (a block placed or broken steps the whole ship by the shift of its centre of mass): fitting the rail at the edit, deferring it with a saved offset and ramping the mass of new blocks are written up in `ship-centre-of-mass-edit-options.md` and are on the unscheduled list in `future-goals.md`; (6) rotation never keeps a ship off a rail, it is worked out in the frame; (7) a ship sleeps only while it touches another ship or the ground; (8) **colliders are copied from one frame to another** (an export and an import on `BodyWorld`, no scan of the voxels); (11) `/ship pilot` is for testing only, so its hover law is not a finding; (12) the coupled pairs are saved, before the group rail (4c-3); planet ids **stay as they are**, with the options kept open (one record of what a split, merge, dock or detach did, for a rename or a client-side split later).
  *The order I propose* (the owner may change it; **4c-0, the collider copy, 4c-1 and 4c-2 are done**, 2026-11-10; **the sleep rule (7), the pairs saved (12) and 4c-3 (a group rides a rail) are done**, 2026-11-11): 4c-0 (tests that pin today, and the measurements) -> the collider copy (8) -> 4c-1 -> 4c-2 (6) -> the sleep rule (7) -> the pairs saved (12) -> 4c-3 -> **the aboard frame terms and the suit thrusters (3), done 2026-11-11 (strength 350 N on 75 kg, the vertical keys thrust); the owner approved my choices on 2026-11-12: 75 kg and 350 N, the block shapes on C, air control kept in a pull, the 0.05 dead zone, sitting buckles, the carrier's free-fall field)** -> **4c-4 (for a group that is alone, 2026-11-11) and 4d (the pairs saved: item 12, done earlier)** -> **the change record and the test-only `renumber` (planet ids): done 2026-11-11**.
  *Still open:* the contact frame (promise (a) with a stranger near: step 4c-5 of `decisions/joints-and-cars.md`, measured and designed 2026-11-13, tests first in `contact_frame.rs`, with a question for the owner there; the owner's whole-body impulse variant and a "ghost" were measured on landing gear, doors, a rover and a ship carrying a ship the same day, `history/loop-probe.md` sections 16 to 18: the whole-body forms do not suit mechanisms that move, the ghost does, best with its rigid parts welded; what a player sees is the outcome of a hit, which today depends on the step count and the moment of the step, and levers settle it for A and the ghost alike: **step 4c-5-A is built (2026-11-14, `history/loop-probe.md` sections 19 and 20): passes for every body, 16 settling passes (a landing neither bounces nor turns, and promise (a) holds to 5e-10 again), made only where there is a hit, and always in a world with a coupling (the cost cut, `history/loop-probe.md` section 21: an awake ship at rest 2.2 and 2.3 to 2.8 times before 4c-5-A, not 5.1 and 5.6 to 7.6; and with the 15 extra passes made only in a hit as well, 1.0 to 1.1 times: section 22; and on a planet that turns too, the fix of section 23), a cut of the step at the first touch and one fixed joint for a rigid coupling; the merged-body weld was not built and the owner kept the variable step count; what is left of the contact frame is the ghost, which the owner chose on 2026-11-15 ("The bits for a mechanism should never change when nothing touches it"): the hull (4c-5-1) is built, and so is the layer of the ghost in `engine/physics` (4c-5-2, `ContactGhost`, `history/loop-probe.md` section 24, tested alone and not wired into the game); it is wired into the plugin now (2026-11-15, `decisions/joints-and-cars.md` 4c-5-2 (a) to (e): `ServerWorld::ships_near_group`, a group is alone whatever ships are near, except for ends that pull on its own, and a ghost for each set of groups that are near each other; the two red tests of `contact_frame.rs` are on and green); the ground of a planet is built too (4c-5-3, 2026-11-15, owner: "Yes, go on": a group keeps its frame over the ground until it touches it, and is in the frame everything is in after, `decisions/joints-and-cars.md`); what is left, the rail's kick being built (2026-11-17: a group on a rail stays on it while a stranger is near and a touch kicks it off, `decisions/joints-and-cars.md`, 4c-5-4a; its two open design choices, for the owner: ~~a single ship on a rail that is hit needs a frame for every railed ship~~ (built 2026-11-18, 4c-5-4c: the frame is made on demand, while a stranger is near), and a group put on a rail with a stranger near needs the bodies to tell the server when a docking port pulls): **the ground on a planet on a rail** (the default planet once the game is finished, owner 2026-11-16: the own frame was lost at the carrying ring of such a planet (16,320 to 20,400 voxels for the wanderer: built away, 2026-11-16, and the bits of a mechanism there were 4.5e-4) and at its carrying radius (built away the same day: the world keeps carrying, whole by the anchor of a group, and the frame of a group that is alone goes with the planet's displacement and its own motion once each, against the planet: `Carrying`); a group is alone, with a frame of its own, at any distance from such a planet until it touches the ground; findings in `decisions/joints-and-cars.md`, 4c-5-3, items 1 to 8; the cost of the ground does not depend on the planet's speed on its rail, for a ship and for a chain, and a test says it), the cost of the ground in a group's frame (+1.2 ms a tick at 70 km round the home planet) and the step of the frame of a group that is alone, which was found the same day to part from a ship beside it by 0.2 metres a second in orbit, was measured and **changed to velocity Verlet** (owner: "Yes please", 2026-11-15; 5,000 times better in energy, a ship beside it parts by 0.012 voxel in three seconds and not 0.61: `decisions/joints-and-cars.md`, 4c-5-2, for the table, the tests and the mutants)**). Questions 3 to 5 of the 4c plan were answered (owner, 2026-11-10: a frame of its own for every ship near a player, to be built after 4c-2; a frozen turning ship stops turning; the gyroscopic drift is left); the frame for every ship near a player is not built.
- **Found by the look for weaknesses like "ships do not meet the ground of a planet" (39g, 2026-10-25), for the owner to decide**; fixed in 39g: ships meeting a planet's unmodified and edited ground (also past its generator's bricks), a ship arriving into a planet's ground, the world's spawn inside a planet, and merging a planet by mistake. **Not fixed, with my opinion (`planet-spec.md`, end of 39f, has the detail):**
  (1) *Done after 39g (2026-10-25):* free ships were simulated only within 16 km of the first ship of a level (verified: one 40 km off did not move at all); there is now a frame for each place (`planet-spec.md`, "Frames"), and the distance from a player beyond which ships stop is a server setting with a command (`/ship distance`). The owner's reply: ships on rails (far from players, or in a time warp) are a later goal (`future-goals.md`, "Space exploration"). A planet more than 131 km from the origin of a frame has still no body in it. (2) *Done after 39g (2026-10-25) for planets:* a worker thread makes the bricks ahead (`planet-spec.md`, "Bricks made ahead by a worker"); a walker's worst tick on new ground went from 37 to 43 ms to 8 ms. A player's first contact with a planet is asked ahead for too (the poles when the world begins, 125 bricks round a faller; the worst tick of a join went from 300 to 51 ms; `planet-spec.md`). The terrain of levels has the worker too (a walker's ring; worst tick 23 to 4 ms in hops). Still waiting: the collider building itself (8 ms), and the size of the cache (256, first in first out) against the players and ships there are.
  (3) *Done after 39g (2026-10-26):* dropped items fall along the grid's gravity and survival picks them up on planets and ships (`planet-spec.md`, "Looking for other things that cannot be done"). (4) *Done after 39g (2026-10-25):* **docking with a planet** (`planet-spec.md`, "A ship docks with a planet"). **Rails:** the function of the clock, the ship file, the system and the data are built (Phase 40d, `rails-and-recipes-spec.md`), and so are the kinematic body and the frame that follows a planet (40e: ships and players in the air near a planet that moves) and an example solar system (40f); ships on rails: `future-goals.md`.
  (5) (`/ship create` on a planet and on ships is done; so is undocking from a planet); `/tp` into a planet deeper than a few voxels leaves the player stuck in the rock; nodes of a planet not corrected by the server; parameters of a generator in the file (data-driven planets: Phase 40, `rails-and-recipes-spec.md`; 40a, the world clock, 40b, generator recipes, 40c, bodies in data, and 40d, the rails, are built; the kinematic body and the frame that follows a planet (40e) and an example solar system (40f) are built); the sky and light of a planet and of a star. (6) *Seen, not understood:* a cube flush against a one-voxel step on a planet, pulled into it, jitters at a hundredth of a metre a second and does not sleep.
- **To do, not scheduled (owner, 2026-10-26): the building of colliders for new ground.** After the worker (`planet-spec.md`, "Bricks made ahead by a worker") a walker's worst tick on new ground is about 8 ms, all of it `physics::terrain::build_brick` (a greedy merge of the cubes of a brick into boxes, which also reads the voxels beside the brick to tell which boxes are buried and where bricks overlap). Ideas, none tried: build the boxes on the worker too (the colliders are made from the same reads), merge less, remember the boxes of a brick that was dropped and comes back; the colliders themselves are Rapier's and must be made on the thread of the tick.
- **Left open by Phase 32m (docking; 2026-10-22), for the owner:** the answers of 2026-10-22 are built (the pull is at the port; chance keyed by grid stays; every block can stand every way; gravity is 5 metres a second a second).
  What is left: (a) *Orientation* is built (a channel for every block; pistons and logs placed as in Minecraft, 2026-10-22, see the build log); slabs and stairs are still chosen by the shape key and are not yet placed by the face or half of the face the player clicks, and there is no tool to turn a block already placed. (b) The defaults of the pull (10 kN), the range (6 m), the twist (10 kN m), the speed ships are set apart at (0.5 m/s) and the retry after an overlap (a second) are guesses, for
  your feel; with the pull at the port a ship that has its port far from its middle swings (a port near the middle of a face docks without fuss). (c) Ports of different kinds that refuse each other, docking two held ships, and a message
  `GridMerged` (clients see two ships leave and one arrive, as for a split: `future-goals.md` 8) are not built. (d) *Ships with no blocks in them stay:* a part of a split that was only flames becomes a ship and, when the flames go out,
  an empty ship that nothing removes (seen in the fire test of docking; not new, not mended): should a ship with no blocks vanish? (e) *Gravity is now 5:* the tests written for a fast fall use an explicit planet of 32 (`heavy_planet`), and
  Windows and Linux agree on every pin that moved. Jumps are as high as they were; falls are six times slower, so a ship falls 40 metres in 4 seconds, not 1.6; whether the base planet should have a terminal speed for ships is open.
- **Found after the owner's first play of 32h (2026-10-21):** (a) fixed the same day, see the build log: a walker hitched (100 to 125 ms) when it walked into new ground;
  the character has colliders for the terrain within 8 voxels and a quarter second of its speed, not the 27 bricks around it (no pin changed). Planned, with their design and
  tests in `moving-grids-spec.md` section 4: (b) big ships (900 blocks and more) still have single ticks of 70 to 80 ms when they reach new ground: **32k**, a per-tick budget
  (counted, not timed) for the colliders that are not needed this tick; (c) ships go through ground that is thinner than they move in a step, measured: a floor of 1 voxel from
  about 96 voxels a second, of 3 from about 200 (the earlier text said "no continuous collision detection"; it is that Rapier's leaves out voxel colliders, so a flag does not
  help): **32j**, more solver steps for fast bodies. Both come after 32i and before splitting. Not planned yet: (d) natural terrain costs 5 to 10 ms a brick to generate, which every
  reader of voxels pays when the world's cache of 128 bricks has forgotten it (a worker thread filling the cache ahead of the tick would change no result; see 32k).
- **Found by the owner's fire on a ship (2026-10-22); the fire is fixed, the level-keyed voxel calls are gone (2026-10-22), and the rest is open.** (a) Closed: every rule reads and writes voxels
  through `ServerWorld::grid`; 2048's blocks and movers are keyed by grid, Eels' arena says `GridId::MAIN`, and Cave's light-model switch now reaches ships too. 2048's push message still names only a
  voxel (of the terrain of the player's level), not a grid; ships do not exist in 2048. (b) Grids that touch do not interact: nothing crosses between a ship and the ground it rests on. Docked ships
  are one ship (a merge, 32m), so nothing needs to cross there; a hinge or an axle joining two ships is not planned to carry natural processes across (owner, 2026-10-22). (c) No rule uses gravity in the ship's axes; a rule that has a "down" would be wrong on a turned
  ship. (d) The parity scenarios cover fire, light and block editing; items, movement and the lifecycle's questions are not in them.
- **To try after Phase 32i (saving and loading; 2026-10-21):** make a ship and stand on it as below, quit, and start again with the same `--world FILE` (`cargo run --release -p launcher -- cave
  --world FILE`): the ship is in `FILE.ships/` and you are aboard it where you were. A pilot's ship goes into its file with them only when they *leave a server that goes on running*, so for that
  run `serve cave --world FILE` and join with two windows (`cave --join localhost`): the first makes a ship, stands on it, says `/ship pilot` and `/ship vanish on` and closes the window; the
  ship is put in its file (and is not there for the second player). The second builds a wall where it was, and when the first joins again they are asked what to do (`.choose 1` to `.choose 5`);
  with no wall the ship is just there, at rest. Delete the ship's file from `FILE.ships/` while the first is away, and they are asked where to go (`.choose 1` to `.choose 3`).
  `serve cave --ship-simulation-distance 100 --ship-unload-distance 300` shows ships freezing and being put away as you walk off (the defaults are 256 and 1024 voxels). What I would like your
  feel on: the words and the order of the questions, whether a ship should ask at all when the only thing in its way is one block, and whether a pilot's ship should vanish by default (now it
  stays unless told).
- **Left open by Phase 32i (2026-10-21), for the owner:** closing a singleplayer window, or stopping a server with Ctrl-C, does not run the logout of the players who are connected (the server
  just stops, and the world is saved with them where they are), so a pilot's ship does not vanish then: it is saved where it is, in the world, and is there when they join. That is harmless
  for a ship nobody else touches, but the blocked-landing question only comes up when the server keeps running while the pilot is away. Making a stop mean "everyone leaves" (their players
  hidden, the pilots' ships put away, one tick before the save) is small, but it would change what a recording of a session ends with, so it is yours to say.
- **To try after Phase 32h (the pause for the owner, 2026-10-21):** `cargo run --release -p launcher -- cave`; build something of stone that is
  joined to nothing else but the ground (a raft, a boat on the beach), look at a block of it and type `/ship create` (it falls, so `/ship hold on`
  first if you want to stand on it in the air; `/ship create all` takes the ground too and is refused as too many), walk or fall onto it, then
  `/ship pilot`: W A S D fly it the way you look, space and shift go up and down, control goes faster, `/ship pilot` again lets go; `/ship push X Y Z`
  and `/ship hold on|off` are for testing. What I would like your feel on: the thrust and the drag (24 and 1 a second), flying where the view
  points (pitch included), that nothing turns a ship but a force off its middle, and how it feels to stand on a ship that accelerates (no
  fictitious forces, as decided). Saving (32i) is built (see the bullets above); the two fixes come next, and splitting and docking (32l and 32m) wait for you.
- **Left open by Phase 32g (aboard; 2026-10-21), for the owner's review after 32h:** (a) boarding and leaving are looked at once a tick and
  need no count (the first text said three ticks; the two conditions cannot hold together, so nothing flaps; yours to overrule); (b) a player
  leaving a ship keeps its speed and the air control (14 a second a second) pulls it toward the keys, which gives about a metre of carry from a
  ship at 6 a second: if you want the momentum kept in the air, the air control is what changes; (c) a body aboard does not see terrain or other
  ships, so the leave rule is what keeps it from walking through a cliff that touches the hull, and a ship that stops dead throws no one forward
  (no fictitious forces, as decided; the goal in `future-goals.md`, "Ship goals" 6, adds them); (d) the controller sometimes loses a slide
  along a wall (seen once in the pinned Cave session against terrain, and found with turned ship walls): made again for walls of terrain too in 32h,
  which changed the pinned Cave session (the walker no longer stands still for a hundred steps); (e) `/tp` far from the start does not tell the client where it
  is (returning players now are told); (f) nothing is hurt by being pushed or pressed: a ship that falls on a player lifts them onto itself.
- Plugin architecture (2026-10-17; `docs/history/plugin-architecture-review.md` has the options and sources; each item is now in the
  Build plan, and what stays open is the detail): (a) *Entities and items* (Phase 27; built since, 27a to 27i, so entities, inventories and their messages exist): when this was
  written only players existed. The design says creatures are finite grids, which is not built, and what the first mob is stays open. (b) *Patches* (Phase 29): the operations
  and failure rules are written above; the policy for a patch to a property whose plugin is missing (ignore with a warning, or
  refuse) is open. (c) *Materials* (Phase 31): built in Phase 31: the renderer draws up to 1,048,576 game materials (it was 240: a 256-entry palette less 16 for
  avatars); the packed quad has 24 bits for the material and saves hold block ids, so widening it was a renderer-only change; whether
  the first release has textures is open, and a texture path (an array indexed by material and face, UVs from position) is a larger
  decision than the palette. (d) *Scaled light in the engine*: closed in Phase 26 (the `BrickLight` hook; Cave's concepts live in Cave). (e) *Client interface*
  (Phases 26 and 30): plugins now register a HUD line, key and mouse actions and `.`-commands (Phase 26); the HUD was the window
  title then, and since Phase 30 the server describes a UI that the client draws on the screen. Rebinding actions with client commands is a later phase (the owner's decision: any
  number of actions may share a key or button; they are keyed by action identifier so that rebinding can name them).
- **Explained and fixed (2026-10-19):** `a_walker_standing_in_flames_falls_when_the_fire_burns_the_ground_away` failed about 1 full Linux run in 4 and
  2 of 30 runs of Cave's play tests. The failure printed that the walker had dropped 0.0533 voxel (one tick of free fall) in the two ticks after
  fire was placed, and that the grass under them was gone: the fire rule burns grass by chance from the tick number, the tick the test starts
  its script on depends on how many rounds the loading before it took (a busy machine takes more), and a grass that burned inside the two-tick
  window started the walker falling. Engine and physics are deterministic (both failures were bit-identical); the test raced the chance. The
  assertion now says what is true in both cases: with the grass there they have not moved; with it burnt they have only fallen. 0 failures in 20
  runs after.
- A second flaky test, unexplained (2026-10-18): `walkers_pass_through_flames_and_the_cellar_has_the_same_ground` failed once in a full
  parallel Linux run, at its last check, which compares the player's height with a ground height read from the client's mesher. Run alone
  (`--test-threads=1`) it failed 0 times in 30 on the commit before Phase 23 and 0 in 30 after Phase 23b, so nothing says Phase 23 caused
  it. My belief, not tested: it depends on how far the client's worker threads have got, which a loaded machine changes; the first flaky
  test above also reads client state. A fix would make such tests wait on a condition, as the `world_view` meshing test now does.
- **`an_edit_changes_the_picture_and_a_replay_draws_exactly_what_the_player_saw`: EXPLAINED AND FIXED (2026-10-21, Phase 30).** It compares a live picture with
  a replayed one byte for byte, and on the integrated AMD GPU the first frames of a fresh renderer sometimes leave pixels out (measured: 15 pixels of a world
  picture on DX12, in 1 run of about 40; 1 to 7 of 2000 one-pixel rectangles in the first four frames; 2 pixels of a line of text in the sixth), never
  on the NVIDIA card. The belief below that it depended on client worker threads was wrong for this test. Pictures compared to the pixel are now
  taken once a frame after them repeats them (`settled`); 30 runs afterwards were clean. The two walker tests are a different matter (explained below).
- More occurrences of the flaky tests (2026-10-18, during Phases 24 and 25): `an_edit_changes_the_picture_and_a_replay_draws_exactly_what_the_player_saw`
  (`games/voxunami_cave/tests/pictures.rs`, the replayed picture differed from the live one) failed in 2 of about 6 full parallel Windows runs and in
  0 of 3 runs of `cargo test -p voxunami_cave` alone; `walkers_pass_through_flames_and_the_cellar_has_the_same_ground` failed once more in a full Linux
  run and passed on the rerun. Both only under the load of a whole-workspace run, so the same belief applies (the result depends on how far the
  client's worker threads have got); not tested. `a_walker_standing_in_flames_falls_when_the_fire_burns_the_ground_away` failed once more in
  a full parallel Linux run (end of Phase 26) and 0 of 15 times alone (explained above). Also: `cargo test --workspace` stops at the first failing crate, so use `--no-fail-fast`.
- `walkers_pass_through_flames_and_the_cellar_has_the_same_ground`: EXPLAINED AND FIXED (2026-10-19). It failed in about 1 of 8 whole-file runs
  under load, and about 1.7 percent of the time by a sweep of the tick the fire starts at. The chain, each link checked: (1) how many ticks
  `rig.settle` runs depends on how busy the client's threads are, so the tick at which the test's fire is placed differs between runs; (2) fire
  burns grass by chance from the tick, and when two or more grass columns burn in the walker's path they are a trench it cannot climb out of, so
  it stops there; (3) `/level go cellar` teleports the body to the same eyes in a level whose ground is whole, so the body is one voxel inside
  solid grass; (4) the physics did not resolve that: Rapier pushed the body some way sideways and left it still inside blocks (39 of 256 probe
  teleports into hills), and a body put several voxels deep fell through the ground, because the colliders leave out boxes buried inside solid
  terrain. The fix is in the physics: a body that is made or teleported is moved the shortest way out of terrain (see `design-decisions.md`).
  Regression tests: `a_player_in_a_trench_sent_to_a_level_whose_ground_is_whole_ends_up_on_it_not_in_it` reproduces the original failure exactly
  (eyes at [15.78, 103.63, 12.31] inside voxels (15, 102, 12) and (16, 102, 12)) without the fix and passes with it; the teleport probe in
  Cave; and in `engine/physics/tests/walking.rs`, 16 new tests and 2 properties, of which 6 tests and both properties fail without the fix (the rest guard the policy). The original test no longer asserts the walker
  got more than 3 voxels into the flames (2 now: a burnt trench can stop it short, which is not the flames stopping it). A fix that
  fixed the tick the fire starts at was tried and removed: how long settling takes is unbounded under load (it exceeded 1000 ticks during a
  cold Linux build), so any fixed tick is a new way to fail. Measured on Windows, 10 whole-file runs with every core busy, all clean, and on Linux, 8 whole-file runs with every
  core busy, all clean (the condition that failed about 1 in 8 before).
  Left open, small: (a) a body put within a hair (under the controller's 0.01 skin) of two walls at once can be left standing a little above the
  ground it falls beside (the controller counts the walls as support): it is not inside anything, and the properties do not assert on how a body
  rests; (b) editing a block into a body that is already standing there is not cleared (only placing a body is).
  (The `/tp` reply used to name the place asked for even when the body was moved out of terrain; it now clears the body during the
  command and says where the eyes are: `teleported to X Y Z (moved from X Y Z, which is inside the terrain)`.)
- Light (Phase 12): cost is one lamp's 64 ticks of spreading averaged 15 ms a tick in a release build (with two clients
  watching; measured once, not repeated), and a tick is 50 ms, so a few lamps placed at once would overrun it. The budget
  of 20 000 voxels a tick (Phase 14) is a guess, not tuned, and its streaming cost to clients is not measured. The sky light
  with its six directions and how block and sky light combine are not built (a daylight cycle was built on 2026-10-28, `sun-spec.md`),
  and the glow of a lamp could not be judged by eye here.
- Keyboard controls in a window (reported by the owner, 2026-10-16): in both games the keys type into the title bar instead
  of moving the player. Not reproduced: with real key events sent to the real window (Windows 10, RTX 3090, built from
  this code), pressing W and A left the title as it was, and holding W for two seconds changed the picture (the camera
  moved). The title shows typed text only while the command line is open, and it was opened by Enter or `/`. The owner
  gets control back by pressing Enter, so an Enter (or a `/`) reached the window first. One way was reproduced, an Enter
  still down when the window is brought to the front, but not shown to be the owner's. Changes: only `/` opens the
  command line now (Enter only sends it), a repeated or made-up press does not, a change of focus drops a half-typed
  command, and the console says when it opens. Whether that cures the owner's case is not known.
- 2048 shows numbers by colour only (the renderer draws no text; the title names the block you look at), and only
  stone, ice and spring ice exist. Materials that pass momentum on, other tools (a line push, an undo), and players
  being in the way of blocks are not built. The play controls were never tried with a real mouse and keyboard.
- Levels: a world cannot gain a level while a server runs, no game ships a second level yet, and `add_level` cannot check
  that a level's generators were built from the world's seed (a mismatch shows up as clients going out of sync). Typing
  commands in the window was written but never tried with a real keyboard.
- Client-side prediction (owner, 2026-10-16: walking and falling feel jerky and stuttery; deferred). My view: the stutter is
  as likely to come from the 20 Hz updates and the dead reckoning in `PoseFollower` as from latency, so smoothing the
  followed pose comes first; real prediction (the client runs the same `CharacterBody` and corrects toward the server) changes no
  API: `movement_message` and the server's `Movement` stay as they are. Eels already glides by sending a pose every tick.
- Movement (Phases 15 and 16): Cave players walk with gravity and collision, on the server. Not built: prediction on the
  client (a player's own keys show after the round trip to the server, plus a tick; on a distant server that will be felt),
  swimming, ladders, crouching and edge-holding, damage from falls, and pushing other players. The camera bobs by up to
  about 1.4 cm where bricks meet (the body is momentarily held by two colliders), too little to see but not zero. How it feels
  was not judged by eye: the tests measure heights and distances, and the real window was tried only with synthetic keys.
  Other players are drawn as a plain pillar that does not face where they look, and there is no inventory.
- Network scale: a spatial index over watched regions (an edit currently scans all clients); passwords or at least a
  shared secret, and encryption, before play over the internet; resending single bricks to repair a client that fell out of sync; replay keyframes for seeking; interest with a
  level of detail. See "Known limits" in `docs/reference/protocol-and-replay.md`.
- The server's cache of generated bricks is 128 bricks, chosen without measuring; it matters when logic reads many
  different bricks every tick (large moving structures, simulation across a wide area).
- Which replicated entity state (players, structures) is common to all games; it travels as game messages until a second
  game shows what to promote.
- Active-voxel budget per tick for Game 4; set empirically once simulation exists.
- Generator boundaries: hard cuts, or may a new generator blend toward its neighbour? Who can trigger regeneration?
- How joints are authored, how merging aligns rotations (snap to 90 degrees?), and what happens on overlap.
- How "sky light" is computed from open space.
- Terrain performance: skip sampling known-uniform columns, reuse planar noise across a column, and design caves so
  bounds can classify more bricks.
- Determinism is verified only for x86-64 and rustc 1.99.0 (Windows and Linux); other architectures and compiler
  versions are untested.

- Rendering at scale: the 5.5 M-quad view at radius 12 needs LOD (coarser bricks far away) and GPU-driven culling to
  scale further; draw calls are currently one per visible brick.
- GPU tests that are *failing* while running in parallel have twice crashed or hung the test process (an access violation,
  and a ten-minute hang); neither reproduced in later parallel runs and passing runs have been stable. When debugging a
  GPU test failure, run `--test-threads=1` under a timeout.
- Interactive controls (keyboard, mouse capture, resizing) were written but not exercised by the assistant, who cannot
  see or touch the window; the window opens, renders and closes cleanly on both GPUs.
