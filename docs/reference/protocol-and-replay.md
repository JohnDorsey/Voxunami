# The message stream and replays (protocol version 21)

Implemented by `engine/protocol` (messages), `engine/transport` (carrying frames), `engine/server`, `engine/client`
and `engine/replay`; scenarios that run them together are in `engine/end_to_end_tests`.

The rule everything follows: **a client's view of the world comes only from the server's message stream.** Singleplayer
runs an integrated server behind a loopback connection, so it is the same code path as multiplayer. It also makes a
recording of the stream a complete replay: `replay` writes what a client received to a file, and plays a file back by
standing in for the server, so the unchanged client code rebuilds the views tick by tick.

All integers are little-endian unless stated; "varint" is unsigned LEB128, "zigzag" a signed varint, "bytes" a varint
length then that many bytes, a "string" is bytes of UTF-8, an "identifier" is a string holding `namespace:name`
(see `docs/reference/world-file-format.md` for the same primitives).

## Frames and connections

A *frame* is one encoded message. A `Connection` moves frames, in order and without loss, between two ends, never
blocks, and reports a closed peer only after delivering every frame the peer sent. Two exist: an in-process
`loopback`, and `tcp`. Frames are always encoded bytes, even in loopback, so singleplayer exercises the real codec.

**TCP framing:** each frame is its length (`u32`, little-endian) then its bytes; nothing else. A length over 16 MiB is a
protocol violation and closes the connection. There is no encryption, no authentication and no handshake of its own:
use it on networks you trust. The protocol above it refuses what is malformed, drops connections that never say hello
(counted in ticks), and limits how much of the world one client may watch; it cannot tell *who* is connecting.

Connections never block: `send` queues bytes and sends what the network takes, `receive` collects what has arrived, and
both happen inside those calls, so a program that polls once per tick keeps them moving. A peer that falls so far
behind that 64 MiB are queued for it is treated as gone, so one slow client cannot use unbounded memory or stall the
rest. Reading always comes before writing: writing to a peer that has already gone makes the network stack reset the
connection, which can throw away what that peer sent and we had not yet read. Closing gives queued bytes (a farewell
message) a moment to leave and waits briefly for the peer to finish too, for the same reason.

**Playing over a network:** `voxunami GAME --host [ADDRESS]` runs the server in the game's process and lets others
join, `voxunami serve GAME` runs a dedicated server (saving every `--autosave` seconds and on Ctrl-C), and
`voxunami GAME --join HOST[:PORT]` plays on someone else's. The default port is 24816. Recording works on any of them,
since a recording is just the frames a client received.

## The conversation

1. The client sends `Hello` (protocol version, game id, its public key, and the name it would like to be called). The server refuses another version or game, or a
   key that is already playing, with `Disconnected` and closes the connection. A client that never says hello, or never
   proves who it is, is dropped after a number of *ticks* (`ServerConfig::handshake_timeout_ticks`); the server never
   reads a clock.
2. The server answers `Challenge`: 32 bytes it has not used before. The client answers `Prove`: its signature (Ed25519,
   checked strictly) of a text made of a fixed prefix, the game id, the challenge and the public key, so a proof is good
   for one login to one game. A wrong proof is refused with a reason. A real server draws challenges from the operating
   system's randomness; a test server, or one whose only clients are in its own process, counts them, so streams repeat. Each
   key is one player and one connection at a time; there are no accounts (`entities-spec.md` section 2.7). Joining takes two
   server ticks: the challenge is sent in the tick after the hello and the welcome in the tick after the proof.
3. The server answers `Welcome`: protocol version, game id, the id it gave the client, the nickname it made of the name asked for (version 14: the letters `A-Z a-z 0-9 _`, one to 32 of them, every other character turned into `_`, with `_2`, `_3`, ... after it if another player has it, compared without regard to case), ticks per second, the last tick
   completed before the client joined, the world's clock at that tick (protocol 10: the time of the world, which is saved with it and which the client counts a tick at a time, is what the sun is a function of), the *package* (how blocks look, which channels the view reads) and a *world description*: a world file (`WorldData::describe`) with seed,
   registry tables, channel layout and, for each level, its name and generator setup, but no assignments, bricks or
   plugin sections. Levels are numbered by their order in it. The client loads
   it like a save (placeholders for content it lacks) and keeps the translator for everything that follows.
4. The client sends `SetInterest` with a level, a box of bricks (round its body) and, since version 13, up to eight **free regions**: more boxes of the same
   level, the places of viewpoints that have no body (a map kept ready, `docs/specs/viewpoints-spec.md`). The server answers, at the end of its next tick, with
   `InterestChanged` then `BrickContents` for each *edited* brick in the newly watched part (of any of the boxes). A client watches one level at a time; asking
   for the same boxes of another level makes all of it new, and the client forgets what it held of the first. Unedited terrain is never
   sent: the client generates it from the seed, using the generator the assignments name. **A free region is read-only and terrain only:** the server does not
   write the generator of a cube of it that has none (it says the one the cube would have, and the client uses that to generate bricks there), and what is told
   of a free region is the edited bricks of the level's own terrain and the edits made to them: the entities, the ships (apart from the planets, which a client is
   told of whole wherever it is in their level) and the game's messages that reach a place go to the region round the body only. A server limits the free regions
   of a client in number and in bricks (`ServerConfig::maximum_free_regions`, `maximum_free_bricks`) and sends away a client that asks for more.
5. Every tick, each joined client is sent, in this order: the interest change and bricks gained (if it asked), the edits
   inside what it already watched, the game messages meant for it, and `TickCompleted`. The client applies a tick's
   messages together, when its `TickCompleted` arrives, so its view is never half a tick.
6. `Goodbye` (or just closing) ends it. Ticks are numbered consecutively in each stream; the client treats a gap as an
   error.

## Messages

Client to server (first byte is the kind):

| Kind | Message | Body |
|---|---|---|
| 1 | `Hello` | protocol version (`u32`), game (identifier), public key (32 bytes), the name asked for (string, at most 256 bytes; the server makes it valid, so it may be anything) |
| 2 | `SetInterest` | level (varint), box: min x, y, z then max x, y, z (zigzag), then the free regions: a count (at most 8) and a box each |
| 3 | `GameMessage` | kind (identifier), payload (bytes) |
| 4 | `Goodbye` | none |
| 5 | `Command` | text (string, at most 1024 bytes): a line the player typed, such as `/level go cellar` |
| 6 | `Prove` | signature (64 bytes) of the login text for the challenge the server sent |
| 7 | `RequestPacks` | count (1 to 256), then that many root hashes (32 bytes each, none twice): the packs of the server's list that the client lacks |
| 8 | `Chat` | text (string, at most 1024 bytes): a line for every player (version 14; kind 7 until version 21) |

Server to client:

| Kind | Message | Body |
|---|---|---|
| 1 | `Welcome` | protocol version (`u32`), game (identifier), client id (`u32`), nickname (string), ticks per second (`u32`), tick (`u64`), world clock (`u64`), world description (bytes), package (bytes) |
| 2 | `InterestChanged` | level (varint), box, the free regions (a count and a box each), then count and per assignment: cube origin x, y, z (zigzag), cube size level (`u8`), generator file id plus one (varint, 0 = none) |
| 3 | `BrickContents` | grid (varint: a level's number for its terrain, from 2^32 up for a ship), brick x, y, z (zigzag), the brick in its stored form (bytes; see the world file format) |
| 4 | `VoxelEdits` | grid (varint), brick x, y, z, digest of the result (`u64`), count and per change: voxel index, channel number, value (varints) |
| 5 | `GameMessage` | kind (identifier), payload (bytes) |
| 6 | `TickCompleted` | tick (`u64`) |
| 7 | `Disconnected` | reason (string) |
| 8 | `CommandReply` | text (string, at most 1024 bytes): the answer to a command this client sent |
| 9 | `EntitiesSpawned` | count, then per entity: id (varint), kind (identifier), pose, components (see below). Entities that came into the watched region, in order of id |
| 10 | `EntitiesChanged` | count, then per entity: id, a byte (1 if a pose follows, else 0) and the pose, components. Only what changed |
| 11 | `EntitiesDespawned` | count, then ids (varints): entities that left the watched region or no longer exist |
| 12 | `Challenge` | nonce (32 bytes): what the client must sign to say it holds the private key of the key it announced |
| 13 | `GridsSpawned` | count, then per ship: grid id (varint, never a level's number), level (varint), pose without a grid (the position and orientation as in a pose), and a byte that is 0 or 1; if 1, the ship has terrain (a planet): the generator (a varint, the number it has in the world description's table of generators, as in a `GeneratorAssignment`) and the box of bricks it makes (two bricks as three zigzag varints each). Ships that came into the watched region, and every planet of the level that is watched, wherever it is (Phase 39e), in order of id; each is followed in the same tick by a `BrickContents` of every brick it has: of every brick for a ship that nothing generates, and of the stored (edited) bricks only for a ship with terrain, whose other bricks the client makes |
| 14 | `GridsChanged` | count, then per ship: grid id, pose without a grid. Ships the client knows that moved |
| 15 | `GridsDespawned` | count, then ids: ships that left the watched region or no longer exist; the client forgets their bricks |
| 16 | `PackageReplaced` | count of registries, then for each: the registry's kind (identifier), a count, and the identifiers appended to it, in order; then the package (bytes). Registries in order of their kinds, none with no entries, no entry twice |
| 17 | `Packs` | a byte, 1 if the list is every pack the server runs besides the game's own and 0 if not (since version 14); count (0 to 256), then per pack: id (string: 1 to 64 characters of `a-z 0-9 _`, none twice), its file index (bytes: `VXPI`, version, count, then per file its path, size, hash and whether clients are sent it), and the size of the archive a client is sent (varint, at most 1 GiB). The pack's identity, its root hash, is the hash of the index bytes. Every hash is BLAKE3, 32 bytes, and the index's version is 2 (since version 15; before, SHA-256 and version 1) |
| 18 | `PackChunk` | root hash (32 bytes), offset (varint), bytes (at most 65,536, never none): a piece of the canonical archive of the pack with that root |
| 19 | `PlanetMaterials` | the planet (identifier: its name in the world, which is its terrain generator's), the generator of materials (identifier) and its version (three varints), a count of slots (1 to 256), then per slot: the material (identifier), a count of visible traits, and per trait in order of name an identifier and a signed varint (since version 17). Sent once to a client whose body comes near the planet; the client then has its copy of the planet's generator place these blocks |
| 20 | `MaterialsMet` | the generator of materials (identifier) and its version (three varints), a count (1 to 256), then per material as a slot of message 19 (since version 18). Sent the first time a client is shown a block of a material whose traits it does not have (in a brick, an edit, a dropped item or a distant picture), before what shows it in the same tick. No planet is named. Since version 19 the values of a material's traits mean something else (a colour family is 0 to 63), with no change of any message's shape |
| 21 | `Chat` | a byte (0: the server speaking; 1: a player, then their public key (32 bytes) and their nickname (string)), then the text (string, at most 1024 bytes). Version 14; kind 16 until version 21 |

A **pose** is the grid id (varint), the brick x, y, z (zigzag), the offset in the brick (three `f64` since version 11, each in [0, 32)) and the orientation
(four `f64` since version 7, a unit quaternion within 1e-3). **Components** are a count, then each identifier and its bytes (a varint length, then the
bytes the component's own codec made), in order of identifier and once each. Only the components the entity's kind says are replicated are
sent. Messages 9 to 11 were added in version 3; the public key in `Hello`, `Prove` and `Challenge` in version 4; the package in `Welcome` in version 5; messages 13 to 15, and the grid in place of the level in `BrickContents` and `VoxelEdits` (the same bytes for the terrain of a level), in version 6; message 16, in version 12; messages 17 and 18 and the client's message 7, in version 13, and the byte of message 17 that says whether the list is the whole, in version 14; the orientation of a pose as four `f64` instead of four `f32`, in version 7; the offset of a position as three `f64` instead of three `f32` (in poses, in the player presence messages and in the movement messages, which also carry their view angles as `f64`), in version 11; and version 16 is where two lines of development that had both numbered changes 12 and 13 were joined (a ship told of as far and the free regions of an interest on one, the replaced package and the packs on the other): its messages are both lines'; message 19 was added in version 17 and message 20 in version 18. A program
reads only its own version (nothing is kept to read older streams before a first release).

The **package** is opaque to the protocol and the server: the game's *package data* (`content-package-spec.md`), which the client decodes after
loading the world description. It is in every welcome, so a recording carries it.

Brick contents, channel numbers, content ids and generator ids use the *server's* numbering, which the world description's
tables define. The client translates (`SourceTranslator`): enabling a plugin that shifts every id on one side changes
nothing about what the stream means. **Game messages should name content by identifier text**, not by number, for the
same reason.

`GameMessage` is how games and plugins add their own messages in either direction (entities, chat, inventory): an
identifier saying whose message it is, and bytes only that game reads. The engine never interprets them, and a client
that lacks the plugin that sends one ignores it. The engine does read three of its own, in the `engine:` namespace (Phase 27h): `engine:prompt`
(server to one client: an id, a title, up to 9 options), `engine:prompt_answer` (client to server: the id and the option, counted from 0) and
`engine:prompt_closed` (server to that client: the question is over, answered or withdrawn), and, since Phase 30, `engine:ui_show` (server to one client: a form's number and the
interface to draw, replacing the form with that number if there is one), `engine:ui_close` (the form is over) and `engine:ui_response` (client to server: the form's number and either a
button pressed or `Dismissed`). The interface's byte form is the `ui` crate's (canonical; at most 6 deep and 200 parts). None of these changed the protocol version. The server host reads the answer itself; no plugin
registers it.

## What the server sends when

- **Chat** (version 14): a line from a joined client is cleaned (control characters removed, blanks at both ends trimmed, dropped if nothing is left) and told to every joined client, the speaker too, in the updates of the tick it was handled in: after the game's messages and the answers to commands, before `TickCompleted`, in the order the lines were handled (clients in id order, each client's lines in the order it sent them). The server reads no sigil: what is a command and what is chat is the client's choice, and a `/`, `.`, `>` or `{` in chat is text. A player may chat a burst of `ServerConfig::chat_burst` lines (5) and then one line every `chat_ticks_between_lines` (10) ticks, counted in ticks like every other limit; a line over it is dropped, and the speaker, once a tick, is told "you are chatting too fast" by a `Chat` with no speaker, for them alone.

- **Entities** (version 3): after the voxel edits of the tick and before the game's own messages, the difference between what this
  client was last told and what is now, for the entities in the region it watches (those whose grid is the root grid of the watched level
  and whose brick is in the box): first the despawns, then the spawns, then the changes. A client that moves its region is told of the
  entities that left and came in by the same rule, and one that changes level is told the old level's entities are gone. An entity
  whose kind the game lacks is kept in the world and never shown. A view of each entity is made once for all clients and kept until the
  entity changes, so an entity that did not change costs a pointer comparison per client. Measured, 1000 entities and 4 clients: 0.5 ms a
  tick when nothing moves (9 bytes a client), 0.7 ms with a tenth moving (3.6 KB a client), 1.4 ms with all moving (36 KB a client: 20 Hz is
  about 700 KB/s per client; poses are sent whole, 33 bytes, not as deltas, which is the first thing to change if this matters).

- **Newly watched part of a region** (the box minus the previously watched box, found without visiting the bricks both
  share): which generator made each assignment cube touching it, and the contents of every brick there that has ever
  been edited. With free regions, what is new is what none of the boxes held before (each brick of it is in one piece, however many boxes it is in), and the
  edits of a tick are sent for the bricks that the client held before and holds now, once each.
- **A brick the client already holds** and that changes this tick: `VoxelEdits` if the brick was already edited before
  this tick; the whole `BrickContents` if this tick is its first edit (the client's copy is what it generated itself,
  and a change list can only be applied to what the server has). Bricks sent in full this tick are not sent edits too.
- **Digest check:** `VoxelEdits` carries the digest of the brick after the changes. A client whose numbering matches the
  server's (`SourceTranslator::is_identity`) checks it and treats a mismatch as being out of sync. This is what notices a
  generator that changed under a world, or any bug in the pipeline, instead of showing a wrong picture. A client with
  different numbering cannot compare digests and does not.
- **Limits:** a client may watch at most `ServerConfig::maximum_watched_bricks`; asking for more disconnects it. So does
  asking to watch a level the world does not have.
- **Commands:** a command reaches the game's `GameLogic::command_received` with the client's other messages, in the order
  sent. The game answers with `ServerWorld::reply`; replies go only to the sender, in the tick's stream after the game
  messages and before `TickCompleted`. A command longer than 1024 bytes is a protocol violation.

## What the tests establish

- Every message survives encoding; the layouts above are pinned by byte-exact tests; truncated, trailing, damaged and
  random frames are errors, never panics.
- The server's streams are byte-identical for identical inputs, and independent of which clients are watching what.
- A client of any plugin set sees, in the region it watches, exactly what the server has: edited bricks, generator
  assignments, and (checked at the end of each run) all generated terrain. Checked after every tick of random play with
  three players, one with a differently numbered game.
- **Replay equals live:** a recording of a client's stream, played back, gives the same events and the same view after
  every tick as the live client had, and the same picture as the server. A replay with fewer plugins keeps edited
  bricks and shows missing terrain as missing. Recordings of identical sessions are byte-identical, and the recording
  of a standard 40-tick, two-player session has a pinned length and checksum that Windows and Linux both reproduce.
- A recording cut short plays its complete ticks and reports it was interrupted; a damaged one plays up to the damage.

## The replay file

```
magic "VOXREPLY" (8 bytes) | format version (u32, currently 1)
then until the end of the file, per frame:
    frame length (varint) | CRC-32 of the frame (u32) | the frame
```

A frame is one server message exactly as the client received it. The first is the `Welcome`, which names the game (so a
launcher can start the right game to play the file) and describes the world. Recording starts when the connection does
(wrap it before the handshake), is flushed at the end of every tick, and never rewrites anything, so a crash loses at
most the tick in progress. If writing fails the game carries on and the error is kept. A recording is valid while the
terrain generators it names keep producing what they produced when it was made, which the generator-version rule
guarantees.

## Known limits and future work

- Servers do not tell clients how much of the world they may watch (`maximum_watched_bricks`), so a client with a larger
  view radius than its server expects is refused with a reason rather than adjusted. Accounts, passwords, encryption
  of the stream and per-client bandwidth limits do not exist (a player is a keypair; the stream is proof of who, not secret).
- Seeking inside a replay means replaying from the start; periodic keyframes (a snapshot of the view) would fix that.
- A client that finds itself out of sync can only reconnect; a request-and-resend for single bricks would repair it.
- Finding who an edit concerns scans all clients each tick; a spatial index over watched regions takes this from dozens
  of clients to thousands.
- Only full-detail bricks are sent. Distant terrain (LOD) will need interest regions with a level of detail, and a new
  protocol version.
- A recorder that wants to see the whole action (not one player's view) connects as a spectator with a large region.
- Players are entities since Phase 27f (a client knows those in the region it watches); structures will be in Phase 32.

## A package replaced while the world runs (since version 12)

`PackageReplaced` says that the package the client holds is replaced from this tick on, and that registries have grown (`docs/specs/package-replacement-spec.md` is the reasoning and the rules). **The first message of a tick** for every joined client, before the interest change, so that the bricks and edits of the same tick, which may use a new block, are read with the new tables; the same bytes for every client. A registry only grows: an appended entry is the next number of the server's table, and an entry the package had never goes. A client applies it with the tick, at `TickCompleted`: its own registry gets an entry for each identifier appended (the one it has for the name, or a placeholder that keeps it), its translator learns the numbers, and the session reads the new package and makes its table (and its meshes again, unless the table draws every old block as before, as one with appended blocks does), and the program draws with the new palette and pictures. It does all of that beside what it has and swaps only if all of it is good; **a replacement that does not follow the rules (a block gone, an appended block that is not in the package, a package that cannot be read or drawn, an entry the table already has) is an error that stops the client with the reason**, and a replay of that stream stops the same way. A client that joins later is given the new package in its `Welcome` and is never sent the message. A recording holds the message as a frame like any other, so a replay needs nothing more. **Built: the message, its codec, the client's rules and the session's rebuild, and replay equals live across replacements (tested with a pretend server). Not built: a server that sends it** (step 5 of `hot-reload-plan.md` is not finished).

## Packs a server replicates (since version 13)

A pack is a set of files (`docs/reference/pack-format.md`), and a server that was started with packs tells its clients of the ones whose manifest does not say `"replicate": false`, so that a client can keep the very pack the server runs (`docs/specs/pack-archive-spec.md`). **Nothing else about the stream changes**: the package in `Welcome` is still what the client draws with, and a server with no packs sends no message of the new kinds.

- **`Packs` is the whole list, and replaces the client's.** It is sent right after `Welcome` if the server has any packs, and again, first in a tick after `PackageReplaced`, when a reload changed the list; a list that ends empty is sent so that a client forgets what it was told. A pack is its id and its **file index**; the **root hash** of the index is its identity, so two servers run the same pack when the roots are equal, and a change to any file, one that is withheld from clients too, is another root. The size is of the archive of the files that are **sent**: every file of the pack except those in its `server` folder, which the index lists as not sent (a client sees that they exist, with their size and hash, and is never sent them; the root hash is over the whole index, so a change to one is another pack).
- **`RequestPacks` asks for what the client lacks**, by root. A client takes first from its store (a folder of `ID-HASH.zip` files) what it has, and checks it against the index it was told: a file in the store that is not the pack is not trusted and the pack is asked for. A root the server has not got (a replacement took it out while the request was on its way) is ignored; the client that is told of the new list asks again for what it lacks.
- **`PackChunk`** carries the archive in order, 64 KiB at most a piece, and the server sends at most `ServerConfig::pack_bytes_per_tick` (256 KiB) bytes a tick to a client, at least one piece, so a pack is spread over ticks and never makes one long. The pieces of a tick go before its `TickCompleted`, so a tick is whole in a recording. A client that has all the bytes the list says checks the archive: it is the canonical archive (`pack_archive`), holds exactly the files the index says were sent, and each file has the size and hash the index lists. **A pack that fails is an error that stops the client with the pack's name and the reason**; a piece of a pack that is not in the list, or is not being asked for, is ignored (a replaced list may have taken it out).
- **A client's packs are no part of the tick.** `Packs` and `PackChunk` are taken in as they arrive, not at the end of a tick, and a view of the world does not depend on them: the client draws with the package the server sent, whatever its packs are.
- **The packs are checked against the package (since version 14).** The byte of `Packs` says whether the list is **every pack the server runs** besides the game's own. A pack that says `"replicate": false`, or one the server was given in memory, makes it 0, and a server with such a pack says so even when its list is empty; a server that runs only the game's own says nothing, which is an empty list that is the whole. When the list is the whole and the client holds every pack in it, the client loads them (`data_packs::read_archive`, then the game's `apply_packs`) over **its own copy of the game** and compares the package that makes with the one the server sent, **by block name, not number** (`game_shell::pack_check::differences`: the definition of every block that has one, the pictures, the properties, the channels, the unlit brightness). The result is `PackCheck` (`Session::pack_check`): `Waiting`, `NotApplicable` (the list is not the whole), `Agrees`, or `Disagrees` with a line for each difference. **A disagreement is told, and not hidden**: once, on the error stream, where the player sees it (`Session::take_pack_check_report`); the client goes on drawing with what the server sent. It is made again when the list or the package changes, and a replay of a recording makes it from the packs the recording holds and gets the result the live client did.
- **A recording holds every pack its client had.** A pack the server sent is in the recording as the frames it was. A pack the client **took from its own store** was never sent, so the client tells its connection of the pieces the server would have sent (`Connection::note_frame`, which only a recording connection does anything with), and they are recorded right after the list as if they had been sent. A replay then reads them like a live client and holds the same packs, with nothing installed (`engine/end_to_end_tests/tests/packs_replay.rs`: the packs a replay holds are the packs the live client held, whether sent or kept, and across a replaced list).

## Ships in the stream (since version 6)

A client watches a box of bricks of one level, as before. A **ship** is in its picture if it is in that level and the box of bricks its
turned bricks touch meets the watched box (the bound is `MovingGrid::world_brick_bounds`; a ship with no bricks is in nobody's picture).
A client is sent every brick of a ship it is newly told of (every brick that is stored, for a ship with terrain, whose other bricks inside its box the client generates from the generator the message names; a brick that an edit stores later is sent whole, as for terrain, and then edited in place), and forgets them all when told the ship is gone. (Protocol 8, Phase 39c, is the byte and what follows it in `GridsSpawned`; nothing else changed.)
Per tick, after the change of region and the edits of the terrain and before the entities and the messages of the game: the ships that left
(`GridsDespawned`), the ones that came in (`GridsSpawned`, then their bricks), the ones that moved (`GridsChanged`), then the edits to ships the
client already had (a brick the ship did not have is sent whole, as for terrain; a ship told of this tick has its bricks in their final
state and gets no edits). The server limits the bricks of ships in one client's picture (`ServerConfig::maximum_ship_bricks`); a ship that would take
it over the limit is not sent, in order of id. A replay records all of this like any other message, so a recording shows a ship as it moved.

**Entities aboard a ship (since Phase 32g).** An entity's pose names its frame (`grid`: a level's root grid, or a ship), and a client is told of every
entity aboard each ship it holds, after the ship and its bricks, wherever in the ship the entity is (hidden ones excepted, as always); a ship that
leaves the picture takes them with it (they are despawned for that client), and a ship that is taken away leaves them in the level at the world
pose they had, as a change of pose of the same entity. A client finds where an entity is in the world from the ship's pose it holds
(`ClientWorld::entity_in_the_world`), so a replay does the same with the recorded stream. The orientation of a player entity is the turn of the
player's view in its frame (the body's frame, then the angles in `PlayerLook`); for a player in a level who was never aboard it is the angles' own, as before.
The presence message `player_presence:placed` (server to one client, a world position: the brick as three zigzag varints and the offsets as three 32-bit floats, the position part of a pose) says
where a returning player is, so that the client's view and the region it watches go there.

