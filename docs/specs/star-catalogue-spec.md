# Star catalogue and promotion: how billions of stars, and other galaxies, can cost a world nothing (spec, 2026-12-12)

**A spec, nothing built. Proposed (Claude), for the owner.** Step 5 of `many-bodies-options.md`, under the rules of `decisions/scale-charter.md` (existence is free; the universe is a function; doors before rooms; a stand-in proves a promise). The owner's aim (2026-12-11): billions of stars from public astronomical data, and the stars of other galaxies, in the **same level**, with **no loading screen** and **no cost** to a world for the ones nobody is near.
Tags: **[read]** from the code or a document I read; **[web]** a fact from a search on 2026-12-12 that I did not check at its source (links below); **[arithmetic]** worked out here; **[inference]** mine.

## 1. What is being asked, in three tiers

| Tier | A star is | Costs the server | Where it lives |
|---|---|---|---|
| **Catalogue** | a row: place in its galaxy's frame, absolute brightness, colour, an id | **nothing**: the server never holds it | tiles, static files, named by their hash like a pack (`pack-archive-spec.md`), read by clients that look |
| **Dormant system** | a number: the star's catalogue id | nothing; no ship exists | made **when something comes near**, from the id (section 5), dropped when it leaves, keeping only what players changed |
| **Engaged system** | its bodies as ships on rails, as Cosmos is | what a level with something in it costs (step 2: built) | the world, while something is near |

The server is involved only at the third tier. The first two are **data the client reads**, so they scale with what a player looks at, not with what exists. This is the charter's rule 1 applied to stars.

## 2. Where the data is, and what it is [web]

- **Gaia DR3**: 1,811,709,771 sources; the main table is 757 GB as compressed CSV for bulk download ([ESA documentation, counts](https://gea.esac.esa.int/archive/documentation/GDR3/Catalogue_consolidation/chap_cu9cva/sec_cu9cva_consolidation/ssec_cu9cva_counts.html), [contents summary](https://www.cosmos.esa.int/web/gaia/dr3)). Most of those 757 GB are columns the game does not need.
- **Gaia DR4**: a search of 2026-12-12 reported it released on 2 December 2026 with about 2.8 billion objects and over 400 TB ([ESA calendar](https://www.cosmos.esa.int/en/web/gaia/data-release-4), [a news report](https://www.natureworldnews.com/articles/74192/20261202/esas-gaia-data-release-4-maps-about-28-billion-stars-objects-across-milky-way.htm)); I could not confirm that the archive is open. **The owner or I must look at the archive before any work starts.**
- **Licence**: the Gaia Users page says the data are open and free to use "provided credit is given to ESA/Gaia/DPAC" ([licence page](https://cosmos.esa.int/web/gaia-users/license)); the exact terms of the catalogue were not shown in what I read. The game is GPL-3.0-or-later and the data would be a **pack of its own** (not code), with the credit in the pack and in the game's credits. **Open:** whether a derived, tiled form needs more than credit; to be read at the source before a tile is made.
- **Galaxies beyond ours**: catalogues of **galaxies** (not their stars) are of the order of 10^7: DESI DR1 over 18 million redshifts, SDSS about 2.8 million spectra ([DESI DR1](https://arxiv.org/pdf/2512.03229), [SDSS summary](https://www.aanda.org/articles/aa/full_html/2021/02/aa39049-20/T1.html)); Euclid forecast up to 1.5 billion galaxy images with photometric redshifts, a forecast and not a count ([Euclid forecast](https://arxiv.org/pdf/1606.00180)). **Single stars of other galaxies are public only for the nearest few**; beyond that a galaxy is a point or a light, and its stars are **generated** (section 6). So "based on public data" ends at the catalogues' edge, and the game must say so in its credits and not claim more.
- **Tile practice**: astronomers tile a sky of catalogue sources by HEALPix cell, order by order (HiPS, [Fernique et al. 2015](https://arxiv.org/abs/1505.02291)). **That is a tiling of directions, for an observer who stays at the Sun.** A player who flies needs tiles of **space**: section 3.

## 3. The tile: an octree of stars with a summary at every node (a door)

The engine already has what is wanted: an octree to level 116 whose coarse cells hold a **summary** of what is below them (`lod-spec.md`: dominant block, fill fraction, light; the keys are `u128`). A star tile is **the same idea with stars for the contents**:

- A **node** is a cube of a galaxy's frame (an octree key). It holds the **brightest stars in it** (those above a luminosity set by the node's level: a coarse node holds few, the brightest) and a **summary of all the rest**: their count, total light, mean colour and centre of light. A viewer far away draws the summary as a glow; one nearer opens the children.
- **Stars are placed by luminosity, not by distance from the Sun**, so a node is the same for every observer. What a viewer sees of a star (its apparent brightness) is worked out on the client from where the viewer is. **[inference]** This is what makes "no loading screen" true: the view is refined by descending the octree, as a planet's ground is, and the same rule (cell size against distance) decides what is opened.
- **Size [arithmetic]:** 1.8 x 10^9 stars at 8 to 16 bytes (a place to a small fraction of a light year in the node's frame, a brightness, a colour, 16 bits of kind) is **14 to 29 GB** for the whole catalogue, **not the 757 GB** of Gaia's table. A view that draws a million points moves about **12 MB** at 12 bytes. With 10^4 stars to a leaf the octree is about 6 levels deep where stars are evenly spread and deeper where they crowd (the disc and the bulge); the real depth is **for the prototype to measure**.
- **Distances are the catch [inference, from memory, to be checked]**: Gaia measures a parallax, and for most of its billions of stars a distance from it is uncertain; a published catalogue of estimated distances exists for about 1.5 billion of them (Bailer-Jones et al.), and a game that places a star at a wrong distance by a hundred light years is wrong only where a player looks closely. The tile format must hold **a place and an error**, so that a star seen from near can be replaced by a better one without changing its id.
- **The format is a pack file** (a header with the node's key, the count, the summary, then the stars), named by its hash; a client keeps what it has read as it keeps a pack. A **manifest of the octree** (which nodes exist) is a small file, so that the client does not ask for a node that is empty: the same use of `bounds` as the terrain's.

## 4. A galaxy is a frame (so that a galaxy that moves moves all its stars)

A galaxy is a body with a rail (its place and its motion are a function of the world's clock, as a planet's: `rails-and-recipes-spec.md`), and its stars are **tiles in its own frame**. One evaluation of the rail places the galaxy, so **a galaxy costs one rail whatever it holds**, and a galaxy that nobody is in is dormant (step 2). Our own galaxy's frame is the frame of the Cosmos level's Sun (**[inference]** a catalogue with the Sun at its origin is moved by the Sun's place in the galaxy, which the level already has as its star).
Frames nest: **a meta-galaxy is a frame whose "stars" are frames of galaxies**, by the same tile format (a row whose kind says "a galaxy, with this frame and this seed") and the same rule. The range holds one faithful level of that (`scale-charter.md`: 2^109 against a world of 2^121 across); a second level needs wider numbers or a scale on a frame, which is the charter's open door.

## 5. Promotion: a star becomes a system when something comes (a room, built late)

When a player comes within a distance of a catalogue star (set by what they could affect: the sphere that a planet carries, a few light years at most), the star is **promoted**: its system is made as dormant bodies from its **catalogue id**, and engaged when something is in a sphere. When the last player leaves, the system is dropped, **keeping only what players changed** (as a planet keeps only the bricks that were edited).

- **What a system is made of** is a function of `(catalogue id, the star's kind and mass from the catalogue, the generator's version)` and, if the owner chooses, of the world's secret. Gaia has no planets of its own to give; they would be **generated** from the star's kind, so the same each time. This is a design of its own and a matter of the owner's taste (`many-bodies-options.md`, question 2).
- **A generator version is a file format** (`CLAUDE.md`): once a world has a player's edit in a generated system, the system's generator is frozen for that world. A system generator is therefore **the thing to keep out of the first release unless it is worth keeping for good**, or to release under `experimental:` (`scale-charter.md`, rule 5).
- **Cost [inference]:** promotion is local to what is near. With the spatial index of step 3 (spheres of influence in an octree) a thousand stars in a player's neighbourhood cost nothing until one is entered.

## 6. Other galaxies and the generated part: the same function

Where no catalogue has the stars (nearly every galaxy), a galaxy's stars are **a function** and not rows: for a cube of the galaxy's frame, a hash of `(galaxy seed, the cube's key)` gives **how many stars it holds**, split among the eight children (a binomial split from the same hash), and a leaf's stars are made from the hash and the leaf's key. **Nothing is stored; a cube with no stars is known to have none without looking below** (the same bound as `DensityField::bounds`, which the engine already requires of a generator: `engine/terrain/src/density.rs`). Its shape (spiral, ellipse, the density with distance from the middle) is the density the counts are drawn against. A catalogue galaxy and a generated one are then **the same tile format**: a node either comes from a file or from the function.
This is the only place where "billions of stars in another galaxy" can come from, and it is **the stand-in** for the prototype below.

## 7. The prototype to build before any of it is built into the server

A throwaway program (a spike in `docs/history/spikes/`, as `many_bodies_spike.rs`), no server, no game:
1. **A generated galaxy of 10^11 stars** by section 6, with a disc, a bulge and arms, **and a count of how many nodes a view opens**: for a camera at the middle, at the edge, 10^6 light years out, and 10^9 light years out, at a limit of a million points drawn. The cost must be **a function of the view and not of the stars** (the stand-in test of rule 4): ask again with 10^9 stars and with 10^12, and the answer must not change.
2. **The cost in bytes and time of a view** from the tile format of section 3, on a **real sample** of a catalogue (a few million rows of Gaia from the archive's own query tool, which is a small download), to check the size of a star and the depth of the octree against the figures above.
3. **Whether the client can place a star in a galaxy that moves** to the exactness a flight needs, at 10^12 m and beyond, in its own numbers (the unknown of step 4).
It should say, for each, what it costs and what does not change, in the form of `many-bodies-options.md`.

## 8. What is not decided, for the owner

1. **Which catalogues**, and whether Gaia DR3 (a release with a known size) or DR4 (reported as just out) is the first.
2. **Is a star's system the same in every world** (a function of the catalogue id, so it is public) **or part of the world's secret** (as the materials are)? Both are a function of the id.
3. **Are far galaxies' stars generated** when no catalogue has them? (Section 6, and the honest credit that "public data" ends at the catalogues.)
4. **Does the first release hold any of this?** My view: **no room of it**. The first release should hold the doors (the octree key, the pack format that can hold a tile file, the frame of a galaxy as a body with a rail, `experimental:`), and the prototype's numbers, and let the star field of the sky (`renderer/sky.rs`, a hash on a sphere) stay what it is.
