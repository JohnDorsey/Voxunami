# Make screens data that players can change

*A survey written on 2026-12-07 for the owner of Voxunami, who asked how the best game interface systems are made (Hytale, game engines, and what developers like to use) before interface work starts; it is research and a proposal, not a design, and none of the proposal is built.*

**How far to trust it.** Six research streams read documentation, release notes, issue trackers and forums. Their notes, with the detail and the sources, are in `docs/history/interface-survey/`. Tags on claims:

**[code]** read in Voxunami's own code or documents on 2026-12-07. **[checked]** looked at again in the primary source after the streams finished. **[re-read]** the source's own text was seen. **[read]** seen through a fetch tool that summarises pages with a small model, so wording and numbers may be the summary's. **[secondary]** a search snippet or a third party's account. **[inference]** reasoning, mine or a research stream's.

Four limits matter. Nothing was built, run or measured. **No developer survey with numbers about game interface preference was found**, so "what developers like" rests on vote counts, download counts and small forum threads. Hytale's server source was not read, because its licence forbids competitive use. Remarks on licences and law are not legal advice.

## The short version

1. **Copy a shape, not a product.** The designs worth copying treat a screen as data: a tree of named parts, looks looked up by name, values pushed in, and typing, focus and scrolling kept on the player's machine. Nothing found can be adopted whole **[inference]**.
2. **I recommend both screen files in data packs and screens built by script code**, arriving at the client as one kind of tree (confidence medium-high).
3. **Hytale has a good authoring format and a rough runtime:** at first one slot for every mod's overlay, a disconnect for a bad command, and a replacement that is months late.
4. **Game engines agree on the skeleton** and disagree on three things we must choose: the file format, the styling model, and how data gets in.
5. **The best-evidenced developer complaint is layout.** Developers also value quick feedback, and they build ready-made dialogs and builders where the base lacks them.
6. **Server-described screens fail in repeatable ways:** a resent screen loses typing, missing pictures breed hacks, a weak format becomes permanent, and font files from a server are a security hole.
7. **Our format is cheap to change today**, because no game uses it **[code]**. That ends when other people write packs and scripts against it.
8. **Build our own format, widgets and drawing. Borrow a text engine and a screen-reader bridge later.** The three big commercial toolkits fail the licence filter.
9. **The biggest openings for player content, in my order:** the game's own screens as replaceable files, screens from players' scripts, the interface pictures of Minecraft resource packs as skins, a form for every command, panels in the world.
10. **Settle one security rule before scripts get screens:** pressing a button must never lend your permissions to whoever made the screen.

## Voxunami has a skeleton that no game uses yet

The `ui` crate describes a tree of panels, labels, buttons, bars, colour swatches and spaces, anchored at one of nine screen places, with limits (6 levels, 200 parts, 80 letters a label) and a layout in whole pixels at a whole-number scale. The server can show, update and close such a form. **An update resends the whole tree, and the only events are "button pressed" and "dismissed". No game calls any of this; only tests do** **[code]** (`ui-spec.md`).

Cave's hotbar and inventory are compiled into the client. Players' Python scripts cannot put anything on screen, and no text can be translated. The client does have a multi-line text editor with syntax colours, which books and notes are meant to reuse **[code]**.

The standing rules narrow the choice usefully. The client's view comes only from the server's message stream, the server never sends code, saved files hold only namespaced ids, animation must count game ticks, and screenshot tests are pixel-exact on Windows and Linux **[code]**.

## Hytale wraps a good format in a rough runtime

**Today a Hytale server mod describes screens in `.ui` files**, a markup of Hytale's own. Each element has a type, an optional name and properties. Files support named values, overriding a few fields of a shared value, references to other files, templates with insertion points, and translation keys ([markup](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/markup)) **[read]**. A shared style file keeps mods looking like the game, and a gallery command shows it ([styles](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/common-styling)) **[read]**.

Java code then sends a few commands: add a document, set a property of a named element, clear a container ([overview](https://hytalemodding.dev/en/docs/official-documentation/custom-ui)) **[read]**. An event can ask for named values from the screen, so typed text arrives with the click ([community guide](https://hytalemodding.dev/de-DE/docs/guides/plugin/ui)) **[secondary]**. "Pages" take input and "HUDs" only display. There are no client mods and no client code ([modding strategy](https://hytale.com/news/2025/11/hytale-modding-strategy-and-status)) **[read]**.

**The runtime is where it hurt.** At first there was one custom HUD slot, so mods overwrote each other. A community mod that worked around it shows about **354,000 downloads** ([MultipleHUD](https://www.curseforge.com/hytale/mods/multiplehud)). The game has since added named, ordered layers, which broke existing plugins ([Update 5](https://hytale.com/news/2026/4/hytale-pre-release-patch-notes-update-5)) **[read]**. An invalid interface command disconnects the player ([Update 6](https://hytale.com/news/2026/5/pre-release-patch-notes-update-6)) **[read]**. After a click the plugin must answer, or the page sits on "Loading" ([guide](https://hytalemodding.dev/de-DE/docs/guides/plugin/ui)) **[secondary]**. Depth limits arrived later, as crash fixes ([Update 8 pre-release](https://hytale.com/news/2026/10/pre-release-patch-notes-update-8)) **[read]**.

**It is also changing.** Hytale is moving to NoesisGUI, a commercial toolkit where a screen is a template on the client bound to values the server supplies. On 16 July 2026 the server side was estimated at "1-2 months" ([post](https://hytale.com/news/2026/7/first-look-chapter-1-and-more)). On 19 November it was "not available to be used" ([notes](https://hytale.com/news/2026/10/pre-release-patch-notes-update-8)) **[checked]**. That the old `.ui` system will eventually be retired rests on a community site's record of a 26 May developer question session, not on an official post ([record](https://hytalemodding.dev/en/docs/qnas-and-townhalls/qna-26-05-2026)) **[secondary]**.

**Modders built the missing pieces.** [HyUI](https://github.com/Elliesaur/HyUI) adds an HTML-like syntax and a builder (LGPL-3.0, 77 stars **[checked]**, about 75,000 [downloads](https://curseforge.com/hytale/mods/hyui) **[read]**). Much smaller projects add automatic updates, a bridge to the Vue web framework, one shared mod menu and a generated settings screen (`hytale.md`). Download counts say more about what was missing than about which style people prefer **[inference]**. Praise exists too: one modder found custom screens straightforward compared with other games ([interview](https://nodecraft.com/blog/miscellaneous/talking-mods-with-jared-and-darkhax-what-it-s-like-building-for-hytale), January 2026) **[read]**.

**Copy:** screens as pack files, named values and templates, a shared style file with a gallery, translation keys, a few server operations, named HUD layers, and named places in built-in screens where mods may insert things ([Update 3](https://hytale.com/news/2026/2/hytale-patch-notes-update-3)). **Avoid:** one global slot, disconnecting over a screen mistake, waiting on the server for every click, limits added after crashes, and announcing a retirement before the successor works. NoesisGUI itself is proprietary and cannot ship in a GPL program ([terms](https://www.noesisengine.com/legal/eula.php)) **[inference from the terms]**.

## Four engines agree on the skeleton

| Engine | A screen is | Looks come from | Data gets in by |
|---|---|---|---|
| Unreal | a visual asset | style assets | optional [view models](https://dev.epicgames.com/documentation/en-us/unreal-engine/umg-viewmodel-for-unreal-engine), still beta |
| Unity (UI Toolkit) | [markup and style files](https://docs.unity.com/en-us/engine/6000.3/manual/uitoolkits/uielements/introduction-ui-toolkit) | style sheets and themes | [binding](https://docs.unity3d.com/6000.4/Documentation/Manual/best-practice-guides/ui-toolkit-for-advanced-unity-developers/data-binding.html), checked every frame by default |
| Godot | a scene file | a [theme](https://raw.githubusercontent.com/godotengine/godot-docs/master/tutorials/ui/gui_skinning.rst) inherited down the tree | [your own code](https://github.com/godotengine/godot-proposals/issues/12988) |
| Bevy | Rust code; a [file format](https://bevy.org/news/bevy-0-20/) is still to come | the game's own styling | [your own code](https://raw.githubusercontent.com/bevyengine/bevy/main/crates/bevy_ui_widgets/src/lib.rs) |

**What they share** **[inference from `engines.md`]**: a tree that persists between frames; anchors to pin things to the screen, plus rows, columns and grids to arrange content; named looks; reusable pieces with parameters; one keyboard and gamepad focus that moves by direction; and input offered to the top screen first, then to the world. Redrawing everything from code every frame ("immediate mode") is for developer tools, not player screens ([Unity](https://docs.unity.com/en-us/engine/6000.3/manual/uitoolkits/ui-imgui/guiscripting-guide)) **[read]**.

**Three warnings.** Replacing an interface system takes years: Unity's 6.6 manual still recommends the older one for game screens ([comparison](https://docs.unity.com/en-us/engine/current/manual/uitoolkits/ui-system-compare)); the 6.7 beta manual stops saying so **[read]**. Godot resource files can carry scripts that run on loading, and a maintainer calls filtering them whack-a-mole ([proposal](https://github.com/godotengine/godot-proposals/issues/10968)) **[read]**, so a screen format must be unable to hold code. Unreal had to add a separate layer for stacked menus and gamepads ([CommonUI](https://dev.epicgames.com/documentation/en-us/unreal-engine/overview-of-advanced-multiplatform-user-interfaces-with-common-ui-for-unreal-engine)) **[read]**.

**The closest relative of our problem is Unreal Editor for Fortnite.** A screen is designed ahead with declared fields and events. Server code sets the fields for each player, while hover and click animations are wired up inside the screen and need none of that code ([Epic](https://dev.epicgames.com/documentation/fortnite/custom-buttons-in-fortnite)) **[read]**. A 2026 bug report, where a value reached some players and not others ([forum](https://forums.unrealengine.com/t/in-world-umg-verse-bound-field-values-do-not-reliably-replicate-to-all-clients/2739975)), points to a rule: the present state of every screen must be rebuildable for a late viewer, which replays need too **[inference]**.

## Developers fight layout and build what is missing

**There is no survey with numbers.** The evidence below has three grades: counts, several independent people, and one or two voices.

**Layout is the best-evidenced complaint.** Godot's three most-voted interface proposals are all about placing and sizing: [number 129](https://github.com/godotengine/godot-proposals/issues/129) (167 votes), [1802](https://github.com/godotengine/godot-proposals/issues/1802) (143, closed) and [2841](https://github.com/godotengine/godot-proposals/issues/2841) (115, closed) **[checked]**. The last says that three overlapping sizing methods confuse users. Factorio's developers rewrote their layout after piecemeal rules caused random margins, then left their debug view in for modders ([2017](https://factorio.com/blog/post/fff-216)) **[read]**. These are counts, but from one engine's users.

**Fast feedback is liked.** Reloading screens while the game runs, an inspector, and errors that name the broken thing come up in about ten independent places, none of them measured (`developer-preference.md`).

**Code, markup or a visual editor: no ranking exists.** Helpers are clearly used. Two Minecraft settings-screen libraries show 192 and 139 million [downloads](https://api.modrinth.com/v2/projects?ids=%5B%22cloth-config%22%2C%22yacl%22%2C%22fancymenu%22%2C%22owo-lib%22%2C%22midnightlib%22%2C%22fabric-api%22%5D), though automatic installs inflate such figures **[read]**. Official markup gets wrapped, as HyUI shows. Reactive web-style frameworks split opinion: in one Roblox thread of eight people, three were against and two for ([thread](https://devforum.roblox.com/t/use-case-for-fusion-react-etc/3663300)) **[read]**. That is a handful of voices.

**The recurring chores** are fitting different screen sizes, keyboard and gamepad focus, translated text that grows, and animating things the layout controls. The sharpest resentment found is about losing access to the game's own screens: Minecraft Bedrock's move away from screens that packs can change drew a [petition](https://www.change.org/p/minecraft-bedrock-stop-enforcing-the-ore-ui) **[secondary]**.

**What people name as worth copying** is scattered, with no list and no votes (`developer-preference.md`, section 8): the web's box model with fewer properties, building rows and columns in code, and an inspector like a browser's. NoesisGUI was praised by three people in an older thread, and the immediate-mode library Dear ImGui is recommended for developer tools only.

What this suggests **[inference]**: offer one call for a message, a choice or a form; a full tree for those who want it; and perhaps later a visual editor over the same files. Focus order, the way out and text wrapping should work without the author doing anything.

## Server-described screens fail in repeatable ways

The richest mod interfaces run code on the player's machine: Roblox and Garry's Mod send it from the server, which our rules forbid, and World of Warcraft runs add-ons the player installs, which we have no equivalent of. The ones that send only data are mostly small, with Hytale the notable exception (`moddable-games.md`).

| Game | What went wrong | What to take |
|---|---|---|
| Luanti | updating means resending, and [typed text can be lost](https://github.com/luk3yx/minetest-flow) | send changes; the client keeps typing |
| Minecraft Java | [tiny dialog vocabulary](https://minecraft.wiki/w/Dialog); authors draw screens with [font tricks](https://github.com/AmberWat/NegativeSpaceFont) | give pictures and placement early |
| Minecraft Bedrock | old forms [could not change while open](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui); new built-in screens [shut out packs](https://minecraft.wiki/w/Resource_pack) | live values; never take restyling away |
| Second Life | a button reply is [ordinary chat text](https://wiki.secondlife.com/wiki/LlDialog) | events need their own checked channel |
| Roblox (2021) | a game maker's screen [covered a purchase prompt](https://devforum.roblox.com/t/malicious-code-is-able-to-show-ui-over-the-purchase-prompt-and-trick-users-into-purchasing-items/1153644) | engine screens stay on top and look unlike any other |

**A weak format becomes nearly permanent.** Luanti's request to replace its text-string screen format has been open since October 2017, with 190 comments. A large rewrite was [closed unmerged](https://github.com/luanti-org/luanti/pull/14263) on 2026-01-25 and labelled "Adoption needed" ([request](https://github.com/luanti-org/luanti/issues/6527)) **[checked]**.

**Font files are a real attack surface.** The Minecraft flaw nicknamed "Minecraft2Shell" is real: its author showed code running on one build (26.3, 64-bit Windows) through a crafted font in a server-sent resource pack that the player had accepted **[checked]**. A fix is reported from 24 November ([community page](https://wurst.wiki/minecraft2shell)); Mojang's own notice was not read.

**Several ideas work well.** Bedrock's newer forms bind parts to live values and mark which ones the player may write ([Microsoft](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui)) **[re-read]**. Factorio records which mod owns each element and gives mods one [shared button bar](https://raw.githubusercontent.com/wube/factorio-data/master/core/lualib/mod-gui.lua) **[read]**. Minecraft puts a warning mark on server dialogs that [offers a way out](https://minecraft.wiki/w/Java_Edition_1.21.6) **[read]**.

## Eight choices get expensive once outsiders write screens

Before the first release our formats may break freely **[code]**. The cost starts when other people's packs and scripts depend on them. Details are in `hard-to-retrofit.md`.

**1. Every part has a name, and updates are changes.** Today only buttons have a number, and an update resends everything **[code]**. Give every part a stable name (a list row takes the name of the thing it shows) and send "set, insert, remove". A full copy stays available for joining and replays.

**2. Say who owns what.** Typed text, cursor, focus, scroll and open tab belong to the client and survive updates. The web framework [Phoenix LiveView](https://raw.githubusercontent.com/phoenixframework/phoenix_live_view/main/guides/client/form-bindings.md) treats typed values this way **[read]**. Events carry the screen, its version, the part and named values, and the server checks them all. I would let replays show screens and submitted values, not half-typed text.

**3. Text is more than a string.** Send either literal text, or a translation key with named values and a fallback, or "the key bound to this action". [Minecraft's format](https://minecraft.wiki/w/Text_component_format) has all three, with numbered values **[read]**. Anything saved stores the key. The client never sends translated text back; doing so has [leaked which mods players run](https://github.com/ModLabsCC/ModDetectionPreventer) **[secondary]**.

**4. Looks are names.** Today panels and labels carry raw colour numbers **[code]**, so no theme or high-contrast mode could change them. Use style names that packs define and override.

**5. Only the client measures.** No pixel positions or line counts on the server, and "start" and "end" rather than "left" and "right" (our anchors say left and right), so mirrored layouts stay possible. Our scale comes from window height alone, with no player setting **[code]**. The Xbox guideline asks for text a player can [enlarge to 200 percent](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/101) **[re-read]**.

**6. Parts say what they are.** A role, a label and a description for pictures let a screen reader be added later through [AccessKit](https://github.com/AccessKit/accesskit), with no pack rewritten **[inference]**. Chat matters legally: a US accessibility law [has covered game chat and the menus leading to it since 2019](https://igda-gasig.org/what-and-why/demystifying-cvaa/), and the EU Accessibility Act [may](https://igda-gasig.org/what-and-why/demystifying-eaa-gpsr/), exempting very small firms **[read]**. Voxunami has chat.

**7. Closed formats and published limits.** No font files from servers or packs. Keep today's rule that pictures reach the client as raw pixels it never has to decode **[code]**. Cap parts, depth, text length after translation, pictures and update rate. Raising a limit later is harmless; lowering one breaks content.

**8. Every screen has an owner.** Today up to 8 forms per player come from one shared pool; panels at the same anchor already stack **[code]**. Add an owner (pack or player), removal when the owner stops, limits per owner, one input-taking screen at a time with a "busy" answer, a client-drawn "who made this", and Escape that always works on anything a player made.

## Own the format and borrow the text engine

| Candidate | Licence | Verdict |
|---|---|---|
| [egui](https://github.com/emilk/egui) 0.38 | MIT or Apache-2.0 | developer tools only; [no right-to-left text](https://github.com/emilk/egui/issues/1016) |
| [iced](https://github.com/iced-rs/iced/blob/0.14.0/Cargo.toml) 0.14 | MIT | no: [no screen reader](https://github.com/iced-rs/iced/issues/552); its year-old release is on an older graphics library, though its unreleased code has caught up |
| [Slint](https://github.com/slint-ui/slint/blob/master/LICENSE.md) 1.19 | GPL-3.0-only (open option) | no: draws its own way; its language would be our mod format |
| Bevy's interface crate | MIT or Apache-2.0 | no: brings much of Bevy |
| [RmlUi](https://github.com/mikke89/RmlUi) | MIT | no (C++, no wgpu drawing); copy ideas |
| NoesisGUI, [Gameface](https://assets.coherent-labs.com/pricing), [Ultralight](https://github.com/ultralight-ux/Ultralight) | proprietary | excluded |
| [Parley](https://github.com/linebender/parley) 0.14 or [cosmic-text](https://github.com/pop-os/cosmic-text) 0.19 | MIT or Apache-2.0 | take one for text, later |
| AccessKit | MIT or Apache-2.0 | take for screen readers |
| [Taffy](https://github.com/DioxusLabs/taffy) 0.16 (layout only) | MIT | take if sizing rules grow |

**My recommendation: own the file format, the tree, the widgets, focus and drawing** (confidence high). A format that third parties write must stay stable for years, while these libraries ship breaking changes. Anything that draws through wgpu, our graphics library, also holds our upgrades hostage: we are on version 30 and [31.0.1 came out on 5 December](https://github.com/gfx-rs/wgpu/releases) **[checked]**. Veloren, an open-source voxel game, shows the cost of switching: after starting a move in 2020 it still builds [three interface libraries](https://gitlab.com/veloren/veloren/-/blob/master/voxygen/Cargo.toml) into its source **[re-read]**.

**Borrow what stays hidden behind our format.** Shaping Arabic, falling back between fonts and editing composed text are not worth writing. Which text library is open (confidence medium): Parley has calls for half-composed Chinese or Japanese typing, and the research saw none in cosmic-text. Neither has been tried against our pixel-exact tests. For layout, keep our code while it is rows, columns, gaps and "grow"; beyond that take Taffy rather than extend by hand, without exposing its settings in our format (confidence medium-low).

On licences, there is no licence file yet. Your answer of 2026-11-15 was GPL-3.0-or-later, while `world-and-sky.md` still says AGPL **[code]**. Every candidate marked "take" fits either. Slint would fit too, but would pin the combined program to GPL version 3.

## What players could bring from elsewhere

Little interface content is portable, because a screen is usually wired to its own game's code. Pictures are the exception **[inference]**.

- **Minecraft interface pictures (worth doing, S on top of picture-pack import).** A resource pack's buttons, panels and slots are separate pictures, each saying whether it stretches, tiles or keeps its borders ([wiki](https://minecraft.wiki/w/Resource_pack)) **[read]**. If our style files use the same three rules, a pack a player already has can skin our interface. The [interoperability survey](interoperability-survey.md) counted 38,281 resource-pack projects on one site, and you answered yes to player-supplied imports. Mojang's terms are still unread, and many packs carry their own licences.
- **Minecraft dialog files (cheap, little to gain).** The vocabulary is small enough to translate, but no sizeable library of them was found.
- **Hytale and Bedrock screen files (not recommended).** Both lean on their game's code or built-in styles, and both formats are being replaced.

## A proposal: screen files and script trees, one stream

**This is a proposal.** The model: a screen is a tree. A pack writes it as a file with named holes. The server fills the holes and sends the tree, then only changes. The client lays it out, applies the style, keeps what the player is doing and returns named values.

**Files, code, or both? Both.** Files let someone with no code add, restyle or replace screens, and the pack loader already reports every error with its file and path **[code]**. Code is needed because players' scripts cannot install packs, and some screens (a list of ships) are built on the spot. They must be two spellings of one thing, so a script can also open a pack's screen and fill it. A sketch of the idea, not a format:

```json
{ "title": {"key": "mypack:shop"},
  "parts": [
    {"text": {"key": "mypack:coins", "with": "$coins"}},
    {"list": "$wares",
     "each": {"button": "buy", "label": "$ware"}} ] }
```

```python
shop = ui.open(player, "mypack:shop",
               coins=40, wares=names, buy=sell)
shop.set(coins=39)   # one small change goes out
```

The names in both sketches are placeholders: script names come to you for review before anything is built.

**Fill the holes on the server** (confidence medium). The client then understands one thing, the file format can grow without a protocol change, and replays need nothing new. Looks, pictures and language files go to the client in the content package, which already carries block pictures at joining and is kept in recordings **[code]**. A viewer could then read in their own language. The cost: Hytale's and Unreal's newer designs fill on the client, which sends fewer bytes. A few things only the client knows, such as the chosen hotbar slot, it would fill itself.

Sizes below are relative: S is one short phase of work, M a few, L a long run.

### Phase 1 (M): scripts reach the screen

Change the format (names, changes, style names, translatable text, owners), then give scripts messages, choices, bars and readouts. **A script writer can for the first time ask players things, make menus and show a scoreboard.** A button runs the screen maker's code with the maker's power, limited as a marked function is (question 3). Scripts have no events or timers today (`scripting-spec.md`, gap 1) **[code]**, so button presses belong in the planned review of triggers. A readout that follows something needs those timers or the live values of phase 2.

### Phase 2 (L): screens and looks become pack files

**A pack author can add a screen, restyle the whole game, replace Cave's hotbar and inventory, and translate, with no code.** (A new screen's file must also say what opens it: a key, a command or a block.) Cave's own screens move into files, which proves the format. Add a list of live values a screen may show by name (speed, altitude, what you carry), so a cockpit readout needs no code. Ship the author's tools with it: errors with file and path, reload without restart, an inspector showing each part's name and source, and a command that draws a screen to a picture at several sizes (S, since headless pictures already exist).

### Phase 3 (M): forms and parts of the world

Add toggles, choices, numbers, one-line text, scrolling lists, item grids and tabs. **Authors can build shops, crafting and settings, and attach a screen to a block or ship part.** Command blocks need this too, for their claim button and operator warning (`scripting-spec.md`) **[code]**. One cheap addition with a large reach: **generate a form for any command from the typed arguments it already declares** (S to M), so commands become usable without knowing their syntax.

### Phase 4 (L): writing and the world's alphabets

The existing editor becomes a screen part. **Players can write books, notes and documents, and packs can offer many languages.** Start with accented Latin, Greek and Cyrillic letters, fall back to [GNU Unifont](https://unifoundry.com/unifont/) (a free font that fits our licences and covers most characters) for the rest, and accept composed typing for Chinese, Japanese and Korean. Arabic and Indian scripts wait for the text library, because a font with one picture per character draws them badly; right-to-left order needs it too.

### Later and wilder

| Idea | What it opens | Size |
|---|---|---|
| Screens drawn on panel blocks in ships | player-made cockpits and signs | L |
| Copy a screen as a pasteable string | trading creations in chat | S |
| Move, resize or hide any overlay | each player's own layout | M |
| Screen add-ons the player installs, running sandboxed on their own machine | the World of Warcraft kind of add-on community; needs your decision, since today the client runs only built-in code | L |
| Visual editor writing the same files | authors who never see the text | L |
| Gamepad navigation | handheld and sofa play | M |
| Screen reader | blind and low-sight players | M |

## Six questions for you

*Answered on 2026-12-08. The owner accepted the recommendations on questions 2 to 6, and on question 1 chose one format for both: JSON in pack files, Python dictionaries and lists (not JSON strings) in scripts. The design that follows is `docs/specs/screens-spec.md`.*

**1. Should screens be files in packs, things scripts build, or both?** I recommend both, as one kind of tree, filled in by the server. Files alone would leave players' scripts without screens; code alone would leave non-programmers unable to change anything.

**2. Should the game's own hotbar, inventory and menus be ordinary files that a pack may restyle or replace?** I recommend yes. It is the largest opening for player content, and moving our own screens exposes weak spots in the format early. Keep a few engine screens fixed: leaving, settings, and "who made this".

**3. Bob presses a button on a screen made by Alice's script. Whose permissions does the code use?** I recommend never Bob's. Your rule today is that an ordinary shared function runs with its caller's power; if a press counted as Bob calling, a button labelled "Claim prize" could use Bob's operator rights. I would treat the press like a call to one of Alice's marked functions: her power, only for the commands she listed, no turning typed text into code, and her code is told that Bob pressed. Showing a screen to someone else should itself need a permission. If a pack's file gives a button a command to run, which no player owns, it should run only what is open to everyone, or show Bob the exact command and ask.

**4. Which languages should the game be able to show one day?** I recommend making every text translatable from phase 1, drawing more alphabets in phase 4, and keeping right-to-left possible in the format without building it yet. Adding translation after packs exist means every author revisits their work.

**5. May servers and packs bring their own lettering and pictures?** I recommend yes as grids of pixel letters and plain pictures, and no font files of the TrueType kind. This costs authors some polish and removes the kind of hole Minecraft had.

**6. Should gamepad and screen-reader support be in the first release?** I recommend designing for both now (named parts, roles, a focus order, nothing shown only on mouse hover or done only by dragging) and building them later. Before opening public servers with chat, get advice on the accessibility laws above.

## What was not found or checked

No survey, conference talk or controlled study comparing interface approaches for games was found. Reddit and Discord were not reached, and direct opinion from Hytale modders is thin. Nothing shows how players writing Python for a game like to build screens. Whether Hytale keeps typed text across a server update is unknown, and Hytale's newer system cannot yet be judged, because it is not usable.

No library was built or measured: compile time, size, speed, and identical pixels on Windows and Linux from Parley, cosmic-text or Taffy are all untested. How any game records typing and scrolling in replays was not found. Touch screens were barely covered. Most web pages were seen as summaries, so check exact wording at the source before anything depends on it.

## Conclusion

The interface is where packs, scripting and permissions meet. A widget list is the easy part; a screen is also a way for one person's content to ask another person to act. That is why the owner of each screen, the power behind each button and the trigger review matter more than which controls come first. Voxunami already has pieces that screen files need: a content package that reaches clients and recordings, and a pack loader with exact errors. What it lacks is a format ready to be depended on, and now is when changing it costs least.
