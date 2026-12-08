# Hytale's game interface (UI) system, as of 7 December 2026

**How to read the tags.** `[read]` = seen through a fetch tool that returns a small model's summary of the page. `[secondary]` = a third party's account, or only a search tool's summary. `[inference]` = my reasoning. `[recalled]` = my training data, not checked online. **Nothing here is `[re-read]`**: no page came back as raw text, so wording and exact identifiers should be checked at the source before anything depends on them.

**Provenance.** No Hytale server source, jar or decompiled listing was read. "Official docs" means Hypixel's Custom UI documentation as hosted on hytalemodding.dev. Some third-party tools may be derived from the game's jar (flagged where seen); their READMEs were used, their listings were not.

**The one thing to know first.** There are two server-driven UI systems. The one that works today is the old "Custom UI" (`.ui` markup plus Java commands), announced for eventual retirement. Its replacement ("serverside UI" on NoesisGUI/XAML) was promised for about September 2026 and on 19 November 2026 was still not usable. Everything below about authoring describes the old one unless it says Noesis.

---

## 1. The authoring format (`.ui` files)

### Takeaway
`.ui` is a small proprietary declarative language: a tree of typed elements with `#id`s and properties, rectangle anchoring plus stacking layout modes, and good reuse (named values, spread-override, cross-file references, templates with insertion points). It has no logic. Styling is by typed style objects, not CSS selectors.

### Cited Findings

Syntax and reuse
- A document holds one or more element trees (several roots allowed). An element is a type name, an optional `#name` that code uses to address it, and properties; compound values are written as parenthesised objects such as `Anchor: (Height: 10, Width: 20)`. [read] [Official docs: markup](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/markup)
- Named values use `@Name`, are scoped to their subtree and are declared at the top of a block. `...@Base` spreads a value so that only some fields are overridden. [read] [Official docs: markup](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/markup)
- `$Alias = "path.ui"` references another document, whose values are then used as `$Alias.@Value`. Paths are relative to the declaring file. [read] [Official docs: markup](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/markup)
- A template is an element tree stored as a named value. It can be instantiated many times, with its local values overridden and children inserted at named points. [read] [Official docs: markup](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/markup)
- A translation key written `%some.key` is accepted wherever a string is. Colours are `#rrggbb`, `#rrggbb(alpha)` or `#rrggbbaa`. [read] [Official docs: markup](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/markup)
- The game ships a shared `Common/UI/Custom/Common.ui` with standard styles and templates (buttons, containers, scrollbars) so mod UI matches the game; the `/ui-gallery` command shows them live. [read] [Official docs: common styling](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/common-styling)

Layout
- The parent gives each element a rectangle. `Anchor` places and sizes it inside (Width/Height, Top/Left/Bottom/Right, `Full`), `Padding` insets children, `LayoutMode` arranges children, and `FlexWeight` shares out the space left after fixed sizes. [read] [Official docs: layout](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/layout)
- Layout modes: Top, Bottom, Left, Right (stacks); Center, Middle, CenterMiddle, MiddleCenter (centring); Full (absolute); TopScrolling, BottomScrolling, LeftScrolling, RightScrolling (stack with scrollbar); LeftCenterWrap (wrapping rows). `Visible: false` removes an element from layout. [read] [Official docs: layout](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/layout)
- There is no separate gap property; spacing comes from anchor offsets. Units in examples are pixels. [read] [Official docs: layout](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/layout)

Elements, styles, textures, fonts
- The element list is large: Group, Panel, Label, TimerLabel, HotkeyLabel; Button, TextButton, ToggleButton, ActionButton, BackButton, MenuItem, TabNavigation; CheckBox, DropdownBox, Slider and FloatSlider (with number-field variants), ColorPicker; TextField, CompactTextField, MultilineTextField, NumberField, CodeEditor; ProgressBar, CircularProgressBar; AssetImage, Sprite, SceneBlur; ItemGrid, ItemSlot, ItemIcon, ItemPreviewComponent, CharacterPreviewComponent, BlockSelector; ReorderableList, DynamicPane. [read] [Official docs: type documentation](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/type-documentation)
- Each widget has its own style type, often with per-state variants (ButtonStyle/ButtonStyleState and the like), plus tooltip, popup, scrollbar and sound styles. [read] [Official docs: type documentation](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/type-documentation)
- Textured backgrounds use `PatchStyle` with TexturePath, Border, HorizontalBorder, VerticalBorder, Area, Color and Anchor. The page lists names and types only. [read] [Official docs: PatchStyle](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/type-documentation/property-types/patchstyle)
- Fonts are chosen by name from three: Default, Secondary (headlines) and Mono (development use). [read] [Official docs: markup](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/markup)
- A mod's files go under `resources/Common/UI/Custom/`, the manifest must declare that it includes an asset pack, and textures sit beside the `.ui` files that reference them. [secondary] [HytaleModding UI guide](https://hytalemodding.dev/de-DE/docs/guides/plugin/ui)

### Inferences
- `PatchStyle` with borders is a nine-slice. [inference] (the names say so; the page does not)
- The mod's `Common/` assets are sent to the client when it joins, so the client holds the documents before the server asks for one by path. [inference] (consistent with the asset-pack requirement and with no client mods; not seen stated)
- Worth copying for a data-pack engine: named values + spread override + cross-file references + templates with insertion points + a shipped common style file + a gallery command. All of this is pure data.

### Gaps
- How UI scales with resolution or a UI-scale setting: the layout page does not say.
- Whether mods can ship fonts: only the three names are documented; no statement either way.
- Whether a `@2x` texture convention exists: not found.

---

## 2. Showing, updating and receiving events; HUDs versus pages; several mods at once

### Takeaway
Java builds a list of commands (append a document into a container, set a property by selector, clear children) plus event bindings; the client applies them and sends back a typed payload containing the element values the binding asked for. Pages are interactive and one at a time, with the server gating each response; HUDs are display-only and, since Update 5, stack as keyed, z-ordered layers.

### Cited Findings

Model and commands
- The server builds UI with a command builder; the client parses the `.ui` files, renders, and sends interactions back; the server answers with updates. [read] [Official docs: Custom UI](https://hytalemodding.dev/en/docs/official-documentation/custom-ui)
- Documented commands: `append` (add a document/template to a container), `set` (one property, for example a label's text), `clear` (remove all children). [read] [Official docs: Custom UI](https://hytalemodding.dev/en/docs/official-documentation/custom-ui)
- Selectors: `#Id`, `#List[0]` (nth child), `#List[0] #Title` (descendant), `#Label.TextColor` (property). [read] [Official docs: Custom UI](https://hytalemodding.dev/en/docs/official-documentation/custom-ui)
- Further builder operations (inline markup append, insert-before, remove one element) exist as far as I remember. [recalled] (medium confidence; the official overview shows no remove command)
- A partial update is sent with an update call whose flag says not to clear the existing UI. [secondary] [HytaleModding UI guide](https://hytalemodding.dev/de-DE/docs/guides/plugin/ui)
- Re-appending the whole document on every tick resets values and can disconnect the client; the advice is to send structure once and then only changes. [secondary] [HytaleDocs troubleshooting](https://hytale-docs.com/docs/api/server-internals/troubleshooting) (search summary only; the page body did not load, and a "server internals" section may be derived from decompiled code)

Events and form values
- A binding names an event type (for example value-changed), a selector, and a data map. A key beginning `@` whose value is a property selector (such as `#MyInput.Value`) makes the client read that property at event time and send it. The plugin declares a codec that decodes the payload into a Java object, handled in `handleDataEvent`. [secondary] [HytaleModding UI guide](https://hytalemodding.dev/de-DE/docs/guides/plugin/ui)
- After an event the plugin must either update the page or switch pages; otherwise the client sits on a "Loading..." state and cannot be used. [secondary] [HytaleModding UI guide](https://hytalemodding.dev/de-DE/docs/guides/plugin/ui)
- One mod author reports that a click arriving while the page is still updating is dropped, so fast clicking can skip steps, and that raw pages have no press-and-hold event, so buttons cannot auto-repeat. [read] [ModSettingsManager README](https://github.com/Hledjolf/ModSettingsManager)
- Clicks travel to the server, so ping affects responsiveness. [read] [HytaleModding: UI customization](https://hytalemodding.dev/en/docs/established-information/server/interface/ui-customization)

Pages and HUDs
- Custom Pages are full-screen overlays that take keyboard and mouse input, can be dismissed with Escape and support loading states (shops, dialogs, menus). Custom HUDs stay visible during play and accept no interaction. [read] [Official docs: Custom UI](https://hytalemodding.dev/en/docs/official-documentation/custom-ui)
- A page declares a lifetime value that controls whether the player may close it. Pages without input and pages with typed input are separate base classes. A HUD API can also hide parts of the built-in HUD. [secondary] [HytaleModding UI guide](https://hytalemodding.dev/de-DE/docs/guides/plugin/ui)

Other attachment points
- Update 3 (February 2026) added "Anchor UI": server plugins insert elements into predefined points of client pages, such as the world map, with more points to come. [read] [Update 3 notes](https://hytale.com/news/2026/2/hytale-patch-notes-update-3)
- Update 4 added custom HUD UI for items. [read] [Update 4 notes](https://hytale.com/news/2026/3/hytale-patch-notes-update-4)
- Content (not only code) can open pages: Update 7 added a generic `Confirmation` page for the `OpenCustomUI` action, taking translation keys for title, message and buttons. [read] [Update 7 modder notes](https://hytale.com/news/2026/10/modder-facing-patch-notes-update-7)

Several mods at once
- Originally there was exactly one custom HUD slot, so HUD mods overwrote or broke each other. The community mod MultipleHUD wrapped several HUDs into the one slot and reached about 354,000 downloads; its page now says it is not needed after game version 0.5.0. [read] [MultipleHUD](https://www.curseforge.com/hytale/mods/multiplehud)
- Update 5 pre-release (April to May 2026) added several coexisting custom HUD layers: `addCustomHud`/`removeCustomHud` with string keys and z-order, an `onRemove` lifecycle hook, and later removal (not just deprecation) of the single-slot `setCustomHud`/`getCustomHud`. This was a breaking change for plugins. [read] [Update 5 pre-release notes](https://hytale.com/news/2026/4/hytale-pre-release-patch-notes-update-5)

### Inferences
- Copy: declarative documents as assets, a small command set, typed event payloads that name exactly which client values to return, and a server that stays the only authority. It maps directly onto a recorded server message stream. [inference]
- Replay caveat: scroll position, focus, half-typed text and hover are client-local in such a design and never appear in the server stream. Decide early whether replays need them. [inference]
- Avoid: a round trip that locks or ignores input for every interaction. Tabs, steppers, hover, scroll, hold-to-repeat and local validation are better expressed as declared client behaviours (data, not code). [inference]
- Key HUD layers (and anchor insertions) by namespaced id from the first day; each plugin or script then owns its layers and they are removed with it. [inference]
- Layers stop mods overwriting each other, but nothing found arbitrates screen space, so two HUDs can still overlap. [inference]

### Gaps
- Whether more than one page can be open or stacked; no source found (only one page at a time appears to be the model).
- The full list of event binding types and page lifetime values: not on any page I could read.
- Whether selectors are scoped per HUD layer: not stated.
- Any limit on update rate or command batch size: not found.

---

## 3. What the UI cannot do

### Takeaway
No client mods and no client code, so anything not expressible in markup, bindings or a built-in widget is impossible. HUDs take no input, there is effectively no animation beyond sprite sheets, input and keybind customisation is restricted, and much of the built-in client UI cannot be changed.

### Cited Findings
- Hypixel does not intend to support client mods; players should be able to join any modded server without downloading client packs. [read] [Modding strategy, 20 November 2025](https://hytale.com/news/2025/11/hytale-modding-strategy-and-status)
- Stated reasons include not exposing most players to untrusted code, account theft seen from malicious mods, and avoiding a tangle of client versions. [read] [CurseForge developer FAQ, 26 November 2025](https://blog.curseforge.com/hytale-faq-answered-by-simon-and-slikey-from-hypixel-studios/)
- The built-in client UI (main menu, settings, character creation, built-in HUD, inventory, crafting, developer tools) cannot be modified through Custom UI. [read] [Official docs: Custom UI](https://hytalemodding.dev/en/docs/official-documentation/custom-ui). A community page says instead that many player-facing pages can be modified by server mods [read] [HytaleModding: UI customization](https://hytalemodding.dev/en/docs/established-information/server/interface/ui-customization). Probably both: server-opened pages are replaceable, client-owned screens are not. [inference]
- HUDs cannot receive interaction. [read] [Official docs: Custom UI](https://hytalemodding.dev/en/docs/official-documentation/custom-ui)
- Limits added mostly as crash fixes: markup depth limits (19 November 2026); at most 256 element levels below the root of a page, HUD or anchor, `ItemGrid` minimum slots per row, and server-sent images must be valid `.png` (3 December 2026). These are in the Update 8 pre-release. [read] [Update 8 pre-release notes](https://hytale.com/news/2026/10/pre-release-patch-notes-update-8)
- Text input exists (single-line, multi-line, number, code editor); the game has had to fix crashes and copy/paste bugs in text boxes. [read] [Type documentation](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/type-documentation), [Update 6 notes](https://hytale.com/news/2026/8/update-6-patch-notes), [Update 8 pre-release](https://hytale.com/news/2026/10/pre-release-patch-notes-update-8)
- Localisation: `%key` in markup [read] [markup](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/markup); the server can set a translatable message object on an element, resolved in the player's language [secondary] [UI guide](https://hytalemodding.dev/de-DE/docs/guides/plugin/ui); Update 6 added strikethrough tags for localised text in both UI frameworks [read] [Update 6 pre-release](https://hytale.com/news/2026/5/pre-release-patch-notes-update-6); Update 7 renders markup inside translated message tags with a nesting depth of 4 and 16 tags per text [read] [Update 7 modder notes](https://hytale.com/news/2026/10/modder-facing-patch-notes-update-7).
- Controllers: Updates 6 to 8 repeatedly improve controller navigation of the game's menus; an Update 7 fix concerns the controller cue on a page's default button, without saying whether custom pages are meant. [read] [Update 6 notes](https://hytale.com/news/2026/8/update-6-patch-notes), [Update 7 modder notes](https://hytale.com/news/2026/10/modder-facing-patch-notes-update-7)
- Animation: sprite-sheet elements (tint/opacity and holding the last frame added in Update 7) [read] [Update 7 modder notes](https://hytale.com/news/2026/10/modder-facing-patch-notes-update-7). In May 2026 the Technical Director said NoesisGUI could later bring animated UI with particle and shader effects, and that server-driven full-screen effects were not planned. [read] [Modding Q&A, 26 May 2026](https://hytalemodding.dev/en/docs/qnas-and-townhalls/qna-26-05-2026)
- Input and nameplate customisation are described as restricted for now. [secondary] [HytaleModding developer Q&A digest](https://hytalemodding.dev/en/docs/established-information/developer-qa-insights) (undated)
- HyUI reports client crashes from setting a font size on some buttons and a language on a code editor (January and March 2026). [read] [HyUI changelog](https://hyui.gitbook.io/docs/home/changelog)

### Inferences
- A client that renders UI from an untrusted server needs hard caps (depth, element count, text length, image size and format) and must fail softly. Hytale added these after crashes rather than before. [inference]
- No tween or transition facility is documented for `.ui`; a designer should treat this as a hole to fill with declarative, tick-driven transitions. [inference]

### Gaps
- Whether custom `.ui` pages are fully controller-navigable: **not found**.
- Whether a mod can register its own keybind that opens a UI: **not found** either way. Mods in the sample open menus with chat commands.
- Element-count or packet-size limits: none found beyond depth.
- Drag-and-drop between custom item grids: not checked.

---

## 4. Tooling, hot reload and failure behaviour

### Takeaway
Official tooling for `.ui` is thin: a syntax-highlighting extension, a style gallery and a client "Diagnostic Mode". There is no official visual `.ui` editor, hot reload is at best unreliable, and a bad UI command disconnects the player.

### Cited Findings
- There is an official VS Code extension for `.ui` syntax highlighting. [read] [Official docs: markup](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/markup)
- When the client receives an invalid CustomUI command it disconnects; a June 2026 change only made the error log show the message chain instead of a full stack trace. [read] [Update 6 pre-release, Part 4](https://hytale.com/news/2026/5/pre-release-patch-notes-update-6)
- A related fix: mouse input stopped working on the disconnect screen if the disconnect happened while a custom server UI was open. [read] [Update 6 pre-release](https://hytale.com/news/2026/5/pre-release-patch-notes-update-6)
- Typical errors: `Failed to apply Custom UI HUD commands` (something wrong in the `.ui` or the commands) and `Could not find document ... for Custom UI Append command` (wrong path). The client setting Diagnostic Mode gives more detail. [secondary] [HytaleModding UI guide](https://hytalemodding.dev/de-DE/docs/guides/plugin/ui)
- Real example: in January 2026 an update to a HUD mod got players kicked with the HUD-commands error the moment they attacked a monster. [read] [GitHub issue](https://github.com/Kaupenjoe/Hytale-Example-Plugin/issues/16)
- Listed causes also include case mismatches, missing asset-pack flag, stale cached packs and (then) competing HUD mods. [secondary] [TheSpike guide, 27 January 2026](https://www.thespike.gg/hytale/beginner-guides/hytale-failed-to-apply-customui-hud-commands-error-fix)
- Hardening history: Update 4 fixed crashes from missing UI elements and from servers sending null interface commands [read] [Update 4 notes](https://hytale.com/news/2026/3/hytale-patch-notes-update-4); Update 8 pre-release turns over-deep markup into a markup error instead of a client crash and fixes crashes from broken server-sent images [read] [Update 8 pre-release](https://hytale.com/news/2026/10/pre-release-patch-notes-update-8).
- In the new Noesis path, a server page or widget with no matching template shows a localised error panel instead of nothing (29 October 2026). [read] [Update 8 pre-release](https://hytale.com/news/2026/10/pre-release-patch-notes-update-8)
- Hot reload: one developer's workflow post says UI assets do not hot reload and changes need a hard reload [read] [dev.to, 1 February, year not shown, presumably 2026](https://dev.to/mbround18/hytale-mod-development-hot-reloading-46je). A modder praises assets reloading right after saving in the Asset Editor, not specifically UI [read] [Nodecraft interview, 13 January 2026](https://nodecraft.com/blog/miscellaneous/talking-mods-with-jared-and-darkhax-what-it-s-like-building-for-hytale). HyUI added live reload of UI/HTML files without closing the page or HUD (version 0.8.8, 17 February 2026) [read] [HyUI changelog](https://hyui.gitbook.io/docs/home/changelog).
- Community tooling: a web "Hytale UI Builder" at [hytale.ellie.au](https://hytale.ellie.au/) (the fetch showed only its title; features not verified) [read]; a Kotlin parser and property/type validator, [HytaleUIParser](https://github.com/MrMineO5/HytaleUIParser) (MIT; the README does not say how the format rules were obtained) [read]; a JetBrains plugin with highlighting and completion, and mod-specific browser editors with drag-and-drop and preview (Hynfinity Menu, QuestLines GUI) [secondary] [QuestLines GUI](https://www.curseforge.com/hytale/mods/questlines-gui), [search summary].

### Inferences
- The most avoidable failure here: one mod's UI mistake removes the player from the server. Better: validate documents when the pack loads on the server (with file, line and column), validate commands against those documents server-side before sending, and have the client draw an error box and carry on. [inference]
- Because the community had to write its own parser/validator, a published schema plus a headless validator and previewer shipped with the engine would be high value for third parties. [inference]

### Gaps
- Official statement on whether `.ui` files hot reload (dedicated server or singleplayer): **not found**; evidence conflicts.
- What happens when a `.ui` file in a pack is broken at join time (as opposed to a bad runtime command): **not verified**. I vaguely recall a disconnect with a document-loading error. [recalled] (low confidence)
- No official visual UI editor for `.ui` was found. NoesisGUI has its own commercial studio tool (see section 5); whether Hytale modders are meant to use it is not stated.

---

## 5. Where it is going

### Takeaway
Hytale is consolidating on NoesisGUI (XAML). The client's own screens are moving over piece by piece, but the server-side API for mods has slipped: estimated at 1-2 months on 16 July 2026, present only as an unusable `dev_` API on 7 December 2026. The new design shape is XAML templates on the client bound to view models supplied by the server.

### Cited Findings

Timeline
- 20 November 2025: the game used three UI frameworks at once; two were being removed in favour of NoesisGUI. Existing asset-driven UI was called incomplete and limited. Logic for creators would be visual scripting instead of text scripting, with Java plugins remaining. [read] [Modding strategy](https://hytale.com/news/2025/11/hytale-modding-strategy-and-status)
- 26 November 2025: the three were CoherentUI (an HTML-based middleware), NoesisGUI and an in-house one; the full switch would take time. [read] [CurseForge developer FAQ](https://blog.curseforge.com/hytale-faq-answered-by-simon-and-slikey-from-hypixel-studios/) ("HTML-based" is [recalled])
- 26 May 2026 Q&A: move planned for Update 6; the legacy custom UI gets no further documentation, is not removed soon but will eventually be retired; Hytale-specific server UI docs come some time after, with no date; node-based client-side UI scripting is only a possibility for later; the goal is to turn the tab menu, character frame, inventories and benches into asset-driven custom UI, though not every hard-coded screen. [read] [Modding Q&A](https://hytalemodding.dev/en/docs/qnas-and-townhalls/qna-26-05-2026)
- 16 July 2026: new server-side Custom UI based on NoesisGUI estimated within 1-2 months. UI rework to roll out over several chapters. The Asset Editor's whole UI is moving to NoesisGUI (rework date TBD). [read] [First Look: Chapter 1](https://hytale.com/news/2026/7/first-look-chapter-1-and-more)
- 27 August 2026, Update 6 released: no server-side Noesis API in the part of the notes I read. [read] [Update 6 notes](https://hytale.com/news/2026/8/update-6-patch-notes) (page only partly read)
- 12 October 2026, Update 7: a tentative server-side Noesis API is in the server, not usable, all new APIs prefixed `dev_`. [read] [Update 7 modder notes](https://hytale.com/news/2026/10/modder-facing-patch-notes-update-7)
- 29 October 2026 (Update 8 pre-release): `UIPage` and `UIHudWidget` take an optional XAML path and must create a data context (view model); without a path the client picks a `DataTemplate` by view-model type. [read] [Update 8 pre-release](https://hytale.com/news/2026/10/pre-release-patch-notes-update-8)
- 19 November 2026: view-model types and global resource dictionaries are registered per plugin and cleaned up when the plugin shuts down; the same entry says the API is "still work in progress and not available to be used". [read] [Update 8 pre-release](https://hytale.com/news/2026/10/pre-release-patch-notes-update-8)
- 26 November 2026: the world map page moved to Noesis and its texture paths changed. [read] [Update 8 pre-release](https://hytale.com/news/2026/10/pre-release-patch-notes-update-8). Custom UI that borrowed the old map textures needs its own copies. [secondary] (search summary of the same page)
- Also in the Update 8 pre-release (part date not determined): UI now renders during world transitions, so a server can cover the switch with its own HUD or serverside UI. [read] [Update 8 pre-release](https://hytale.com/news/2026/10/pre-release-patch-notes-update-8)
- The old system is still being extended and altered while in this state: `PlayerPortrait` element and tab overflow paging (Update 6), shared runic-themed panel and text styles and item cooldown overlay styling (Update 7); built-in portal pages stopped being legacy custom pages in Update 7. [read] [Update 6 pre-release](https://hytale.com/news/2026/5/pre-release-patch-notes-update-6), [Update 7 modder notes](https://hytale.com/news/2026/10/modder-facing-patch-notes-update-7)

NoesisGUI itself
- NoesisGUI is proprietary, commercially licensed middleware (per-project tiers, from an indie tier at 195 EUR to five-figure per-platform prices), including its own studio and inspector tools. The licensing page says nothing about copyleft projects. [read] [Noesis licensing](https://www.noesisengine.com/licensing.php)

### Inferences
- NoesisGUI is not an option for a GPL-3.0/AGPL-3.0 engine: linking and distributing a proprietary UI library with copyleft code is a licence conflict unless an explicit exception covers it, and third-party contributors would inherit the problem. [inference] (not legal advice; the EULA was not read)
- The direction is from imperative patching (set property by selector) to state sync (template plus view model, bound on the client). For a server-authoritative, replayable engine that is attractive: updates are plain data, small, and independent of document structure, and mod code stops depending on element ids. Hytale has not shipped it, so there is no field evidence about how it works. [inference]
- Announcing retirement and freezing documentation before the successor ships leaves modders with an undocumented-from-now system and no replacement for six months or more. Avoid. [inference]

### Gaps
- No release date for the server-side Noesis API after July's estimate; no post explaining the delay; Update 8 not yet released; no news posts dated December 2026 on the news index when fetched.
- How XAML reaches clients, and what a server-supplied XAML file is forbidden to do (sandboxing of types, bindings, resources): **not found**.
- Whether the new system keeps selector-style updates and the same event model: not found.

---

## 6. What modders say, and what they built on top

### Takeaway
Early reaction was positive about server-side GUIs needing no client mods or custom packets. What developers then built shows the missing pieces: several HUDs at once, familiar markup and templating, reactive data binding with diffed updates, easy form values, runtime images, hot reload, validation and a shared menu entry point.

### Cited Findings

Praise
- The modder Darkhax said custom GUIs are tedious in other games but straightforward in Hytale, without hacks, mod loaders or custom packets; the same interview says documentation was still lacking and a few client-owned systems could not be changed. Early (13 January 2026). [read] [Nodecraft interview](https://nodecraft.com/blog/miscellaneous/talking-mods-with-jared-and-darkhax-what-it-s-like-building-for-hytale)

Complaints and friction (evidence is mostly indirect)
- Documentation: modders asked for more Custom UI docs; the answer was that the old system will get none. [read] [Q&A, 26 May 2026](https://hytalemodding.dev/en/docs/qnas-and-townhalls/qna-26-05-2026)
- Dropped clicks and no hold-to-repeat; the same author used number steppers rather than sliders because no built-in page sets a slider's range from the server. [read] [ModSettingsManager](https://github.com/Hledjolf/ModSettingsManager)
- HUD mod conflicts and kicks (see sections 2 and 4). [read] [MultipleHUD](https://www.curseforge.com/hytale/mods/multiplehud), [GitHub issue](https://github.com/Kaupenjoe/Hytale-Example-Plugin/issues/16)

Libraries and tools

| Project | What it adds | Reach and state |
|---|---|---|
| [HyUI](https://curseforge.com/hytale/mods/hyui) [read] | HTML/CSS-like "HYUIML", Java builder, templates with loops and conditionals, lambda event handlers, multi-HUD, tabs, item grids, runtime-downloaded PNGs, live reload; raw escape hatch | LGPL-3.0; about 75,000 downloads; last file 0.9.8, 3 July 2026, tagged for game 0.5 |
| [MultipleHUD](https://www.curseforge.com/hytale/mods/multiplehud) [read] | Several HUDs in the one slot ([source](https://github.com/Buuz135/MHUD), MIT) | about 354,000 downloads; obsolete since native layers |
| [UiManager](https://www.curseforge.com/hytale/mods/uimanager) [read] | Kotlin DSL, change tracking with diffed updates, observable binding, form field binding, vanilla-looking templates | 212 downloads; June 2026 |
| [Vuetale](https://www.curseforge.com/hytale/mods/vuetale) [read] | Vue 3 + TypeScript components run on the server and translated to native elements, per-player instances, hot reload; its type CLI reads the game's JARs | Apache-2.0; about 200 downloads; June 2026 |
| [ReactiveUI](https://www.curseforge.com/hytale/mods/reactiveui) [read] | Field-level data binding, event cleanup, reusable lifecycle-managed elements, lists, view swapping (calls itself successor to a "HyUi", apparently a different earlier library by its author [inference]) | MIT; 79 downloads; February 2026 |
| [UnifiedUI](https://www.curseforge.com/hytale/mods/unifiedui) [read] | One shared in-game menu (`/uui`) where mods register pages and commands | 93 downloads; March 2026 |
| [ModSettingsManager](https://github.com/Hledjolf/ModSettingsManager) [read] | A generic settings screen for any mod from a sidecar schema file | MIT |

- HyUI's own limitation list is a good picture of the gap between web expectations and the native system: no CSS grid, no absolute/fixed positioning, flexbox only approximated through layout modes, no units, last-rule-wins styles, `:hover` as the only pseudo-class, no scripts, alphanumeric ids only, form values not tracked automatically, no animated images, and a library-imposed cap of 25 runtime images per player with short caching. [read] [HYUIML limitations](https://hyui.gitbook.io/docs/home/hyuiml-htmlish-in-hytale/hyuiml-limitations), [dynamic images](https://hyui.gitbook.io/docs/home/dynamic-images)

### Inferences
- Heavily downloaded projects are dependencies that server owners must install (HUD slot, HyUI); the "modern framework" wrappers have tiny reach. The download figures show which gaps blocked mods, less which authoring style developers prefer. [inference]
- Games' built-in answers should cover: keyed HUD layers, list/repeat and conditional templating in the document itself, binding of state to properties so authors do not hand-patch, automatic form values, a mod-settings screen generated from a schema, a shared mod menu, server-supplied images within caps, hot reload and validation. [inference]
- HTML/CSS look-alikes create expectations they cannot meet; a small honest format with excellent errors and a previewer is likely the better trade. [inference] (medium-low confidence: no direct modder testimony either way)

Copy and avoid, in short [inference]
- Copy: documents as pack assets; named values, spread, references, templates; shared style file and gallery; translation keys in markup; small server command set and typed events; keyed, z-ordered HUD layers; named insertion points in built-in screens; ready-made generic pages that pure data can open; error panel for a missing template.
- Avoid: a single global slot; disconnecting on a UI mistake; locking or dropping input while waiting for the server; no declared client-side behaviour at all; limits added only after crashes; mods depending on internal asset paths (publish a stable set); several UI systems at once; a proprietary middleware dependency.

### Gaps
- **Direct modder opinion is thin.** Searches surfaced no Reddit, forum or devlog threads discussing `.ui` strengths and weaknesses, and Discord is not reachable. Complaints about the Noesis delay in particular: none found. Absence here says little about what modders think.
- Whether the community libraries work on Update 6 or 7 was not checked; their listings' version tags stop at 0.5. [read]
- No survey of how many popular mods use raw `.ui` versus a wrapper.
