# Game engine in-game UI systems (Unreal, Unity, Godot, Bevy), as of December 2026

Researched 2026-12-07. Tags: **[read]** the source seen through a fetch summary; **[secondary]** a third-party page, or an official page seen only as a search-result summary; **[inference]** my own conclusion; **[recalled]** from training, not checked online; **[re-read]** is not used anywhere, because every fetch went through a summarising model and no page's own text was seen whole. **(old)** marks information from before 2025 or about superseded versions.

## 1. Authoring model, widget tree and layout

### Takeaway
All four use a retained tree for player UI, but they differ in what a screen is on disk: a Blueprint asset (Unreal), markup plus style sheet (Unity UI Toolkit), a scene file of nodes (Godot), or Rust code (Bevy, whose asset format is still not shipped). Layout splits into anchors/offsets for placing things on screen and containers or flexbox/grid for arranging content.

### Cited Findings

#### Versions current at the time of writing
- [read] Unreal 5.8 was announced 17 June 2026, with hotfixes 5.8.1 to 5.8.3 since — [Epic forum](https://forums.unrealengine.com/t/unreal-engine-5-8-released/2729274)
- [secondary] UE6 is announced, with early access around the end of 2027 and full release 12 to 18 months later — [God is a Geek](https://godisageek.com/2026/06/epic-ue6-uefn-payouts/)
- [read] Unity 6.3 is the newest LTS listed; the 6.6 manual is marked current and the 6.7 manual is still labelled beta — [6.6 comparison](https://docs.unity.com/en-us/engine/current/manual/uitoolkits/ui-system-compare), [6.7 comparison](https://docs.unity.com/en-us/engine/6000.7/manual/uitoolkits/ui-system-compare)
- [secondary] Godot 4.7 was released 18 June 2026 — [Phoronix](https://phoronix.com/news/godot-4.7-released). [read] 4.8 beta 1 was posted 15 October 2026 — [Godot blog](https://godotengine.org/article/dev-snapshot-godot-4-8-beta-1/)
- [secondary] Bevy 0.20 was released 8 October 2026 — [AlternativeTo](https://alternativeto.net/news/2026/10/bevy-0-20-brings-major-rendering-shading-and-ui-enhancements-to-open-source-game-engine/)

#### Unreal
- [read] Slate is the C++ UI framework for both the editor and games. Widgets are composed declaratively in code (`SNew`, `::Slot()` with padding and alignment, named content slots) — [Slate overview](https://dev.epicgames.com/documentation/en-us/unreal-engine/slate-overview-for-unreal-engine)
- [secondary] UMG is the visual, Blueprint-based layer that wraps Slate widgets; CommonUI is a plugin adding menu activation and input routing on top — [Unreal Directive, checked 2026-08-11 against 5.8](https://unrealdirective.com/resources/unreal-decoder/systems/umg-vs-commonui-vs-slate/)
- [read] Canvas Panel layout uses anchors (min/max pairs from 0,0 to 1,1) plus offsets in Slate units; splitting the anchors makes a widget stretch with its parent — [UMG anchors](https://dev.epicgames.com/documentation/en-us/unreal-engine/umg-anchors-in-unreal-engine-ui)
- [read] Epic advises using Canvas Panels sparingly, mainly as the root of a HUD or menu, because they cost more draw calls than other panels — [UMG optimization](https://dev.epicgames.com/documentation/en-us/unreal-engine/optimization-guidelines-for-umg-in-unreal-engine)
- [secondary, search summary] SlateIM is an experimental immediate-mode wrapper over Slate, aimed at debugging tools — [Epic API index](https://dev.epicgames.com/documentation/unreal-engine/API/Plugins/SlateIM)
- [read] UEFN (Fortnite) UI is designed in the UMG Widget Editor with panels such as Overlay, Grid Panel and Stack Box — [UEFN UMG widgets](https://dev.epicgames.com/documentation/en-us/fortnite/umg-widgets-in-unreal-editor-for-fortnite)
- [read] UEFN's code-built Verse UI is a small set: `widget`, `canvas` (anchored, free positioning), `overlay`, `stack_box`, `button`, and `player_ui` to add or remove widgets for one player — [Verse UI module](https://dev.epicgames.com/documentation/en-us/fortnite/verse-api/unrealenginedotcom/temporary/ui)

#### Unity
- [read] IMGUI is code-driven immediate mode (`OnGUI` runs every frame), meant for debug displays and editor tools, and not generally for player-facing UI — [IMGUI guide, 6.3](https://docs.unity.com/en-us/engine/6000.3/manual/uitoolkits/ui-imgui/guiscripting-guide)
- [read] UI Toolkit is a web-inspired retained system: UXML for structure and reusable templates, USS (a CSS subset) for style, Flexbox layout, the UI Builder visual editor and a browser-like UI Debugger, for editor and runtime — [UI Toolkit introduction, 6.3](https://docs.unity.com/en-us/engine/6000.3/manual/uitoolkits/uielements/introduction-ui-toolkit)
- [read] The 6.6 manual still recommends **uGUI** (GameObject-based) for runtime UI with UI Toolkit as the alternative, and UI Toolkit for editor UI — [6.6 comparison](https://docs.unity.com/en-us/engine/current/manual/uitoolkits/ui-system-compare)
- [read] The 6.7 beta manual drops the runtime recommendation (choose by features) and says IMGUI is not recommended for new editor projects — [6.7 comparison](https://docs.unity.com/en-us/engine/6000.7/manual/uitoolkits/ui-system-compare)
- [read] Unity staff (16 September 2026) say that with 6.7 UI Toolkit covers most game UI needs. `gap`, `z-index`, gradients, drop shadow, backdrop filter, in-scene authoring and keyframe animation are supported; **Grid layout is only experimental** — [State of UI Toolkit in 6.7](https://discussions.unity.com/t/state-of-ui-toolkit-in-unity-6-7/1736756)
- [read] 6.7 also adds experimental "UI Components": structs attached to any element (from C#, UXML or UI Builder) that add data and logic without subclassing — [same thread](https://discussions.unity.com/t/state-of-ui-toolkit-in-unity-6-7/1736756)
- [read] World-space runtime UI arrived in 6.2; SVG import, Shader Graph UI shaders (URP) and USS filters in 6.3 — [status post, November 2025](https://discussions.unity.com/t/ui-toolkit-development-status-and-next-milestones-november-2025/1698009)

#### Godot
- [read] Every UI element is a `Control` node. Each edge has an anchor (0.0 to 1.0 of the parent) and an offset in pixels from it; editor presets cover the common cases — [Size and anchors](https://docs.godotengine.org/en/stable/tutorials/ui/size_and_anchors.html)
- [read] A `Container` takes over its children's positions; children express wishes through size flags (fill, expand, shrink, stretch ratio). Built in: box, grid, margin, scroll, flow, tab, split, panel, foldable, aspect-ratio, center and sub-viewport containers. Custom containers are scripts that call `fit_child_in_rect()` — [Containers](https://docs.godotengine.org/en/stable/tutorials/ui/gui_containers.html)
- [read] 4.7 added offset transforms: move, rotate or scale a Control without disturbing the container's layout, visual-only by default — [Godot 4.7](https://godotengine.org/releases/4.7/)
- [read] Rich text is `RichTextLabel` with BBCode, clickable `[url]` meta (does nothing until the game handles it), and custom tags through `RichTextEffect` — [BBCode docs](https://raw.githubusercontent.com/godotengine/godot-docs/master/tutorials/ui/bbcode_in_richtextlabel.rst)

#### Bevy
- [read] `bevy_ui` nodes are ECS entities laid out by Taffy 0.16 (flexbox, grid, block, `calc`); text uses Parley and swash, accessibility uses AccessKit — [bevy_ui manifest, main](https://raw.githubusercontent.com/bevyengine/bevy/main/crates/bevy_ui/Cargo.toml)
- [read] 0.19 introduced BSN through the `bsn!` macro: scenes are patches layered over each other, component "templates" can load assets, `SceneComponent` binds a scene to a component, `on()` attaches observers inline, `#Name` references entities. The `.bsn` asset loader did not ship — [Bevy 0.19](https://bevy.org/news/bevy-0-19/)
- [read] 0.19 added the first upstream text input (`EditableText`), basic and unstyled, without placeholder, undo/redo or password masking — [Bevy 0.19](https://bevy.org/news/bevy-0-19/)
- [read] 0.20 changed BSN syntax again (`@` for scene references, `--` between list entries), calls it largely settled, and still lists BSN files on disk as future work — [Bevy 0.20](https://bevy.org/news/bevy-0-20/), [migration guide](https://bevy.org/learn/migration-guides/0-19-to-0-20/)
- [read] The `bevy_ui_widgets` crate on main has button, checkbox, dialog, dock, drag proxy, list, menu, modal, numeric, popover, radio, scroll area, scrollbar, slider, split pane, tabs, text input and tree modules — [lib.rs](https://raw.githubusercontent.com/bevyengine/bevy/main/crates/bevy_ui_widgets/src/lib.rs)

### Inferences
- [inference] Of the four, only Unity (UXML/USS) and Godot (`.tscn`/`.tres` text files) have a human-readable declarative screen format today. Godot's can carry scripts (section 2); whether UXML can reference anything executable was not checked.
- [recalled] uGUI places elements with `RectTransform` anchors and optional layout-group components; Godot UI can also be built entirely in code; Bevy has no official visual UI editor yet.
- [inference] Taffy, Parley and AccessKit are standalone Rust crates (that they are usable outside Bevy is [recalled]), so an engine with its own renderer can take Bevy's layout, text and accessibility building blocks without Bevy.

### Gaps
- Epic's UMG slot/panel and named-slot pages returned only a table of contents.
- No description of a UE6 runtime UI framework was found.
- Whether Unity 6.7 LTS has shipped by 7 December 2026 could not be confirmed (its manual still says beta).

## 2. Styling, theming, reusable components and reskinning

### Takeaway
Four different answers: CSS-like sheets (Unity), a theme resource inherited down the node tree (Godot), style assets referenced per widget (Unreal CommonUI), and unstyled widgets with the app supplying looks (Bevy). I found no engine documenting a first-class, safe way for a third-party data pack to reskin a shipped game; the mod routes found replace files.

### Cited Findings

#### Unreal
- [read] Slate styles are named sets of brushes, fonts and per-state variants applied to parts of widgets — [Slate overview](https://dev.epicgames.com/documentation/en-us/unreal-engine/slate-overview-for-unreal-engine)
- [read] CommonUI adds style assets (button, text and so on) assigned in a widget's Style field; editing one updates every user, and project-level "template styles" cover widgets with none assigned — [CommonUI quickstart](https://dev.epicgames.com/documentation/en-us/unreal-engine/common-ui-quickstart-guide-for-unreal-engine)
- [read] Reuse is nesting User Widgets; per-instance looks come from variables exposed as instance-editable, per-instance behaviour from Event Dispatchers — [widget templates](https://dev.epicgames.com/documentation/unreal-engine/creating-umg-widget-templates-in-unreal-engine)
- [secondary, search summary] Community UI reskins work by shipping replacement assets at the same paths in a pak file, not through a theme system — [widget library](https://ohotnik.duckdns.org/PuddlePumpkin/ObvrWidgetLibrary), [UMG modding notes](https://wistfulhopes.github.io/asw-modding-book/modding-ui/umg.html) (I could not tell for certain which of the two said what)

#### Unity
- [read] A theme (TSS) is a USS file treated as its own asset type, built by `@import`ing sheets, with the importing file winning. It is meant for platform, device or language-font variants, can be set as default per Panel Settings, and can be switched at runtime. A custom theme must still import the default runtime theme for stock controls to work — [TSS](https://docs.unity.com/en-us/engine/6000.3/manual/uitoolkits/uielements/uie-uss/uie-tss)
- [read] Templates: `<Template>` imports a UXML file, `<Instance>` places it, `<AttributeOverrides element-name=...>` changes attributes; the outermost override wins. Overrides cannot change `class`, `name` or `style`, and **data binding does not work through attribute overrides** — [Reuse UXML files](https://docs.unity.com/en-us/engine/6000.3/manual/uitoolkits/uielements/uie-structure-ui/uie-uxml/uie-reuse-uxml-files)
- [read] uGUI has no global style management; UI Toolkit does — [6.7 comparison](https://docs.unity.com/en-us/engine/6000.7/manual/uitoolkits/ui-system-compare)
- [secondary, search summary] Supported runtime loading of UI assets goes through Addressables or the Resources folder — [Addressables example](https://docs.unity.com/en-us/engine/6000.5/manual/uitoolkits/uielements/uie-structure-ui/uie-uxml-examples/load-ui-assets-with-addressables)
- [secondary, search summary] (old, about five years) loading a user's raw USS text at runtime appeared unsupported because the importer depends on the editor's asset database — [forum thread](https://discussions.unity.com/t/loading-uxml-and-uss-from-text-in-runtime/862790)
- [read] APIs to manipulate UI assets and load UXML/USS at runtime were only "under consideration after 6.7" in November 2025 — [status post](https://discussions.unity.com/t/ui-toolkit-development-status-and-next-milestones-november-2025/1698009)

#### Godot
- [read] A `Theme` holds items keyed by name and data type (color, constant, font, font size, icon, StyleBox, sound), grouped by theme type, with class inheritance and named "type variations". Lookup order: the control's local override, themes up its branch of the tree, the project theme, the default theme — [GUI skinning](https://raw.githubusercontent.com/godotengine/godot-docs/master/tutorials/ui/gui_skinning.rst)
- [read] Theme sound items played on common UI events are new in 4.8 — [4.8 beta 1](https://godotengine.org/article/dev-snapshot-godot-4-8-beta-1/)
- [read] Mods load a `.pck` or `.zip` with `load_resource_pack()`; by default its files replace project files at the same path, pack order matters, and it should load before anything preloads the old file. The docs themselves name pack loading a security vulnerability when mods, tampered files or a compromised launcher carry malicious code — [Exporting packs](https://docs.godotengine.org/en/stable/tutorials/export/exporting_pcks.html)
- [read] (old, October 2024, still open) Resource files can carry scripts that run on load; a maintainer says loading itself can execute code and that filtering at load time is whack-a-mole; resource formats are not meant to be loaded from outside the project — [proposal 10968](https://github.com/godotengine/godot-proposals/issues/10968)

#### Bevy
- [read] `bevy_ui_widgets` is headless: behaviour only, no styling — [lib.rs](https://raw.githubusercontent.com/bevyengine/bevy/main/crates/bevy_ui_widgets/src/lib.rs)
- [read] Feathers, the styled set, is for editors and inspectors, says it is **not meant for game UI**, and favours consistency over customisation; copying its code is encouraged as a starting point — [bevy_feathers lib.rs](https://raw.githubusercontent.com/bevyengine/bevy/main/crates/bevy_feathers/src/lib.rs)
- [read] 0.20 gave Feathers contextual theming: theme variables can differ by parent, through a smaller set of semantic tokens that resolve in two stages — [Bevy 0.20](https://bevy.org/news/bevy-0-20/)
- [read] (old, 2024 proposal) A general style system for BSN was wanted but still needed its own design — [discussion 14437](https://github.com/bevyengine/bevy/discussions/14437)

### Inferences
- [inference] "Reskin the whole UI" is only easy where looks are looked up by name at draw time (USS classes and variables, Godot theme types, semantic tokens). Where each widget instance holds its own brushes (plain UMG), a reskin means replacing many assets.
- [inference] Path-based file replacement (Godot packs, Unreal paks) lets two mods silently clobber each other and breaks when the base game restructures a screen. Namespaced ids plus a defined merge order would avoid the first problem; none of these engines documents that for UI.
- [inference] Godot's case is the warning for a data-pack UI format: a format that can embed or reference code cannot later be made safe by filtering.
- [recalled] Unreal has Named Slots for filling holes in a reused widget; Godot's unit of reuse is the instanced scene with exported properties.

### Gaps
- No official Unreal or Unity guidance on letting end users reskin a shipped game's UI was found.
- No source on how Unreal pak load order resolves two UI mods.

## 3. Getting data into the UI

### Takeaway
Unreal and Unity added declarative binding (Unreal event-driven and still labelled beta; Unity polling every frame unless the data source reports changes); Godot and Bevy have none built in. Bevy's widgets are "controlled": they propose a new value and the app decides.

### Cited Findings

#### Unreal
- [read] Old UMG property bindings poll every frame; Epic advises updating widgets from events instead — [UMG optimization](https://dev.epicgames.com/documentation/en-us/unreal-engine/optimization-guidelines-for-umg-in-unreal-engine)
- [read] The UMG Viewmodel plugin (still marked **Beta**, with a caution about shipping on it) exists so data and visuals can be worked on separately. Properties marked `FieldNotify` push changes (C++ must broadcast by hand); modes are one-time, one-way to widget, one-way to viewmodel, two-way; conversion functions adapt types; the viewmodel can be per-widget, assigned manually, from a global collection or found by property path. Arrays need hand-written notify functions — [UMG Viewmodel](https://dev.epicgames.com/documentation/en-us/unreal-engine/umg-viewmodel-for-unreal-engine)
- [secondary] A studio write-up on scaling Epic's Lyra sample proposes: gameplay never holds a widget class, UI never holds a gameplay class; callers announce tags, data maps tags to widgets and screen layers; viewmodels carry the state (publication year not shown) — [UX is Fine](https://www.uxisfine.com/blog/search-for-a-better-ui-architecture)
- [read] Users raised unanswered questions about viewmodel lifetime and re-creation, and errors with global viewmodel collections (August 2025) — [tutorial thread](https://forums.unrealengine.com/t/tutorial-handling-ui-navigation-with-mvvm-and-common-activatable-widgets/2584457)

#### UEFN (server-side code driving client UI)
- [read] A User Widget declares **Verse fields** (variables and events) that Verse code sets or subscribes to; **View Bindings** inside the widget map its own events (hover, unhover, click) to animations and to those fields. Verse adds the widget to one player's `player_ui` — [Custom Buttons](https://dev.epicgames.com/documentation/fortnite/custom-buttons-in-fortnite)
- [read] Verse UI input needs `player_ui_slot{InputMode := ui_input_mode.All}`; only buttons (`OnClick`) and sliders (`OnValueChanged`) are listed as interactive, and handlers receive a `widget_message` naming the player and widget — [Making widgets interactable](https://dev.epicgames.com/documentation/en-us/fortnite/making-widgets-interactable-in-unreal-editor-for-fortnite)
- [secondary, search summary] Community notes say Verse field types include int, float, string, event and color but not arrays or maps (not confirmed in Epic's reference) — [forum](https://forums.unrealengine.com/t/is-there-a-way-to-show-a-widget-blueprint-on-screen/834597) (attribution among the search's forum results is uncertain)
- [read] Bug report (1 August 2026): a Verse-set field shown through a view binding on an in-world widget reached some clients and not others, and re-setting it did not recover them; closed 11 September 2026 as a duplicate of a known issue — [forum](https://forums.unrealengine.com/t/in-world-umg-verse-bound-field-values-do-not-reliably-replicate-to-all-clients/2739975)

#### Unity
- [read] uGUI has no data binding — [6.7 comparison](https://docs.unity.com/en-us/engine/6000.7/manual/uitoolkits/ui-system-compare)
- [read] UI Toolkit runtime binding: any C# object with `[CreateProperty]` members is a source; paths set in UXML, Builder or code; children inherit the data source; modes TwoWay (default), ToTarget, ToSource, ToTargetOnce. **Updates every frame by default**; alternatives are on-change (needs `IDataSourceViewHashProvider` or `INotifyBindablePropertyChanged`) or only when marked dirty; type converters, global or per binding — [data binding, 6.4](https://docs.unity3d.com/6000.4/Documentation/Manual/best-practice-guides/ui-toolkit-for-advanced-unity-developers/data-binding.html)
- [read] Without source generation, property access uses reflection on first use — [UI Toolkit performance](https://docs.unity.com/en-us/engine/6000.6/manual/best-practice-guides/bpg-uiad-index/optimizing-performance)
- [read] Still wanted: event binding in UXML, mock data in the editor, simpler ListView binding, binding debugging — [November 2025 status](https://discussions.unity.com/t/ui-toolkit-development-status-and-next-milestones-november-2025/1698009)

#### Godot
- [read] No built-in binding. A proposal for one (August 2025) is open with no commitment; a maintainer suggested building it as an extension — [proposal 12988](https://github.com/godotengine/godot-proposals/issues/12988)
- [secondary, search summary] Several community MVVM add-ons fill the gap — [GDVM](https://github.com/qt911025/godot-gdvm), [GMUI](https://github.com/GodotHub/GMUI)

#### Bevy
- [read] Widgets mostly keep state outside themselves: they emit `ValueChange` with the proposed value and the app updates both its model and the widget's state component. Opt-in "self update" observers make them uncontrolled. Buttons emit `Activate`; text inputs own their state; scrollbars write the scroll position directly — [bevy_ui_widgets](https://raw.githubusercontent.com/bevyengine/bevy/main/crates/bevy_ui_widgets/src/lib.rs)
- [read] (old, 2024 proposal) Reactive BSN was an open question, with the lead favouring fine-grained observer-style reactivity — [discussion 14437](https://github.com/bevyengine/bevy/discussions/14437)
- [read] Neither the 0.19 nor the 0.20 announcement describes a reactivity or binding system — [0.19](https://bevy.org/news/bevy-0-19/), [0.20](https://bevy.org/news/bevy-0-20/)

### Inferences
- [recalled] Godot games normally update UI from signals or per-frame code; Verse runs on the game server and widget values replicate to clients. Epic's pages fetched here do not state where view bindings execute.
- [inference] UEFN is the closest analogue to server-described UI: layout authored ahead as assets, a typed parameter-and-event interface, server code setting values per player, events returning with player identity, and declarative cosmetic reactions that need no round trip. A data-only version would replace Verse with messages: template id, typed field values, named events.
- [inference] The replication bug shows the failure mode of "set value once" over a network: the protocol needs the current UI state to be reconstructible for a late or reloaded client (which also serves replays).
- [inference] The controlled-widget model fits an authoritative server well for toggles, sliders and buttons; text fields, scroll offset, focus and hover need client-owned state, or typing will feel the round trip.

### Gaps
- No official Epic statement on Verse UI replication, ordering or late join.
- No measured binding cost comparison for any engine was found.

## 4. Input: focus, routing between UI and world, stacked screens

### Takeaway
All have a focus owner, directional navigation and a consume-or-pass-through chain to the game. Of the four, only Unreal was found to ship a screen-stack, back-button and glyph layer (CommonUI), and focus is a recurring source of bugs and requests.

### Cited Findings

#### Unreal
- [read] CommonUI addresses layered menus (background must not react), one UI for mouse and gamepad, and per-console button icons. "Activatable" widgets form a tree; each tick input goes to the topmost-painted root and down to the first ready leaf; widgets underneath stay active and regain input when the overlay closes — [CommonUI overview](https://dev.epicgames.com/documentation/en-us/unreal-engine/overview-of-advanced-multiplatform-user-interfaces-with-common-ui-for-unreal-engine)
- [read] It requires `CommonGameViewportClient`; UI actions are a data table separate from gameplay input actions; controller data assets map keys to glyph images per platform and pad — [quickstart](https://dev.epicgames.com/documentation/en-us/unreal-engine/common-ui-quickstart-guide-for-unreal-engine)
- [secondary, August 2025] Each activatable states its desired focus target and input config (do not set input mode by hand); on close the new top widget is asked again rather than a saved state restored; modal ones swallow input; `CommonUI.DumpActivatableTree` debugs it. Pitfalls: with no focus target focus falls to the game viewport; closing the last activatable leaves no config; sibling order is insertion order — [Milton Candelero](https://miltoncandelero.github.io/focus-navigation-input)
- [read] Clicking a non-focusable element moves focus to the viewport and kills keyboard navigation; switching mouse to keyboard does not re-evaluate focus (July 2025) — [tutorial thread](https://forums.unrealengine.com/t/tutorial-handling-ui-navigation-with-mvvm-and-common-activatable-widgets/2584457)
- [secondary] CommonUI became production-ready in 5.8 — [Unreal Directive](https://unrealdirective.com/resources/unreal-decoder/systems/umg-vs-commonui-vs-slate/); **contradicted** by a user comment of 18 June 2026 saying it was not so marked — [5.8 thread](https://forums.unrealengine.com/t/unreal-engine-5-8-released/2729274)
- [read] (old, February 2024, UEFN) Controller focus could be lost or soft-locked when buttons were hidden, disabled or re-added; diagonally placed buttons were unreachable; no Epic reply on the page — [Verse UI review](https://forums.unrealengine.com/t/a-big-review-of-the-verse-ui-and-ui-problems/1686931)

#### Unity
- [read] UI Toolkit has its own default event system; if a uGUI `EventSystem` exists it takes over through bridge components. Pointer recipient is chosen by comparing panel and canvas sort order. Navigation move/submit/cancel are distinct events; stopping propagation and taking focus are separate; there are two input backends to configure — [runtime event system](https://docs.unity.com/en-us/engine/6000.3/manual/uitoolkits/uielements/uie-support-for-runtime-ui/uie-render-runtime-ui/uie-runtime-event-system)
- [read] Custom navigation order is supported by uGUI and not by UI Toolkit in the 6.7 table — [6.7 comparison](https://docs.unity.com/en-us/engine/6000.7/manual/uitoolkits/ui-system-compare)
- [read] Developers ask for better navigation and focus; staff say it is on the roadmap with no date (September 2026) — [6.7 thread](https://discussions.unity.com/t/state-of-ui-toolkit-in-unity-6-7/1736756)

#### Godot
- [read] Event order: `_input` on nodes, then GUI controls (`_gui_input`; `accept_event()`; `mouse_filter` decides pass-through), then `_shortcut_input`, `_unhandled_key_input`, `_unhandled_input`, then physics picking. Gameplay that should be silent under a GUI belongs in `_unhandled_input` — [InputEvent](https://docs.godotengine.org/en/stable/tutorials/inputs/inputevent.html)
- [read] Focus moves on `ui_*` actions (which should not be reused for gameplay), with per-node directional and next/previous neighbours, an automatic guess otherwise, focus modes All/Click/None, and an initial `grab_focus()` the game must supply — [keyboard/controller navigation](https://docs.godotengine.org/en/stable/tutorials/ui/gui_navigation.html)
- [read] 4.5 added recursive disabling of focus and mouse behaviour for a whole subtree, and experimental AccessKit screen-reader support — [Godot 4.5](https://godotengine.org/releases/4.5/)
- [read] 4.6 separated mouse/touch focus from keyboard/gamepad focus, so clicking no longer draws the focus outline — [Godot 4.6](https://godotengine.org/releases/4.6/)
- [read] 4.8 changes the default automatic focus-neighbour algorithm — [4.8 beta 1](https://godotengine.org/article/dev-snapshot-godot-4-8-beta-1/)

#### Bevy
- [read] `bevy_input_focus` keeps one `InputFocus` resource and `Focusable` markers; input events start at the focused entity and bubble up; tab and directional navigation sit on top — [lib.rs](https://raw.githubusercontent.com/bevyengine/bevy/main/crates/bevy_input_focus/src/lib.rs)
- [read] 0.18 added `AutoDirectionalNavigation`, with hand-set edges taking precedence; also popover and menu widgets and pickable text spans (links, keyword tooltips) — [Bevy 0.18](https://bevy.org/news/bevy-0-18/)
- [read] 0.20: Escape in a text input clears focus and is no longer consumed; the old `Interaction` component is deprecated for `Hovered` and `Pressed` — [migration guide](https://bevy.org/learn/migration-guides/0-19-to-0-20/)
- [secondary, search summary] Open issue: the single focus resource blocks several players navigating at once — [issue 23289](https://github.com/bevyengine/bevy/issues/23289); a click-to-focus conflict with directional navigation is also filed — [issue 25596](https://github.com/bevyengine/bevy/issues/25596)

### Inferences
- [inference] A durable design: a screen declares its layer, whether it is modal, its default focus and whether it captures the cursor; the client derives the input mode from the topmost screen every time instead of saving and restoring. That is CommonUI's model and avoids the "stuck in menu mode" class of bug.
- [inference] Focus must survive the tree being rebuilt. For a server-described UI this means stable element ids and a fallback rule when the focused element vanishes.
- [recalled] Godot has `CanvasLayer` and popup windows but no screen-stack manager with back handling; Unity and Bevy likewise leave stacking to the game (Bevy has modal and dialog widget modules).

### Gaps
- Unreal's own navigation-rule documentation (wrap, stop, explicit) was not fetched.
- Rebinding-aware button prompts outside CommonUI were not researched.

## 5. Iteration tools and performance traps

### Takeaway
Unreal and Unity document the same families of trap: work redone because something small was marked dirty (rebuild, relayout, restyle, rebind) and batches broken by textures, masks or materials; the cures are separating kinds of invalidation and recycling list rows. No comparable guide was found for Godot or Bevy.

### Cited Findings

#### Unreal
- [read] Invalidation caches widget paint data: Invalidation Box per subtree, Global Invalidation for a whole window (`Slate.EnableGlobalInvalidation`), "volatile" flags for things that change every frame, Retainer Panel to render a subtree to a texture (costly to repaint, more memory). The page says colour/material changes cause cheap paint invalidation while render-transform changes cause the dearer layout invalidation — [invalidation](https://dev.epicgames.com/documentation/en-us/unreal-engine/invalidation-in-slate-and-umg-for-unreal-engine)
- [read] Other traps: polled bindings, logic in Tick/Paint, children constructed even when invisible (load rare screens asynchronously), Sequencer animations dearer than Blueprint ones, material-only animation cheapest — [UMG optimization](https://dev.epicgames.com/documentation/en-us/unreal-engine/optimization-guidelines-for-umg-in-unreal-engine)
- [read] The Widget Reflector shows the live hierarchy, hit-test grid, focused widget and invalidation/update/paint debug flags, and takes snapshots that can be hit-tested and navigated — [Widget Reflector](https://dev.epicgames.com/documentation/en-us/unreal-engine/using-the-slate-widget-reflector-in-unreal-engine)

#### Unity
- [read] uGUI: changing one element dirties its whole Canvas (split canvases by update rate); Animators dirty every frame even when nothing changes; layout groups make dirtying dearer; turn off raycast targets on non-interactive items; recycle list items (page undated) — [uGUI optimization tips](https://unity.com/how-to/unity-ui-optimization-tips)
- [read] UI Toolkit: an uber shader batches up to eight textures (more splits batches); rounded or complex masks use stencil, can break batches and nest at most seven deep, rectangular masks nest freely; animate transforms (with `DynamicTransform`/`GroupTransform` hints), not width/top; `display: none`, `visible: false` and removal have different costs; class changes on large trees make style resolution expensive — [UI Toolkit performance, 6.6](https://docs.unity.com/en-us/engine/6000.6/manual/best-practice-guides/bpg-uiad-index/optimizing-performance)
- [read] 6.3 added UI Test Fixtures that control the update loop and simulate interaction — [November 2025 status](https://discussions.unity.com/t/ui-toolkit-development-status-and-next-milestones-november-2025/1698009)
- [read] Complaints about tooling: UI Builder not matching the game, errors not naming the failing UXML/USS file (late 2025) — [same thread](https://discussions.unity.com/t/ui-toolkit-development-status-and-next-milestones-november-2025/1698009); debugger cannot edit elements created from code (staff call it a likely bug, September 2026) — [6.7 thread](https://discussions.unity.com/t/state-of-ui-toolkit-in-unity-6-7/1736756)
- [secondary, search summary] Threads report per-frame binding polling as a bottleneck at large counts (2025) — [runtime bindings](https://discussions.unity.com/t/ui-toolkit-runtime-bindings-performance/1593988), [thousands of bindings](https://discussions.unity.com/t/ui-toolkit-editor-best-practices-for-optimizing-heavy-custom-inspector-with-thousands-of-bindings/1698183)

#### Godot
- [read] Live iteration: the Remote scene tree edits the running game; "Synchronize Scene Changes" and "Synchronize Script Changes" push editor edits into it; redraw flashing shows what repaints — [debugging tools](https://docs.godotengine.org/en/stable/tutorials/scripting/debug/overview_of_debugging_tools.html)
- [read] 4.8 adds moving/resizing CanvasItems in the running game with undo, pseudolocalisation in the editor, and text auto-sizing for labels — [4.8 beta 1](https://godotengine.org/article/dev-snapshot-godot-4-8-beta-1/)
- [read] Setting `RichTextLabel.text` re-parses everything; `append_text()` parses only the addition; threaded parsing avoids hitches but is not faster. Untrusted text must be escaped (replace `[` with `[lb]`) or users can inject tags — [BBCode docs](https://raw.githubusercontent.com/godotengine/godot-docs/master/tutorials/ui/bbcode_in_richtextlabel.rst)

#### Bevy
- [read] 0.17 added experimental hot-patching of system code at run time (binary crate only, no Wasm) — [Bevy 0.17](https://bevy.org/news/bevy-0-17/)
- [read] A remote inspector is listed as future work; BSN file hot reload waits on the asset loader — [Bevy 0.20](https://bevy.org/news/bevy-0-20/)

### Inferences
- [inference] The engines disagree on what a transform animation costs (Unity: avoids layout; Epic's page: causes layout invalidation), but Godot 4.7, Bevy's `UiTransform` and UI Toolkit all keep a visual transform apart from the layout box, which is the thing to copy.
- [inference] If the server sends whole UI trees, the client must diff by stable id; rebuilding on every message reproduces every engine's worst trap and also loses focus, scroll and animation state.
- [inference] Any chat or player-name text placed into markup needs escaping by construction (best: send text runs with style attributes, not markup strings).
- [recalled] Bevy has a UI debug outline overlay; UI Toolkit's `ListView` and Unreal's `ListView`/`TileView` virtualise rows.

### Gaps
- No official UI performance guide was found for Godot or Bevy.
- Unity's UI live-reload documentation was not fetched.

## 6. Why systems were added or replaced, and what developers complain about

### Takeaway
Replacements were driven by authoring and scale: designers needing a visual or markup workflow, global styling, decoupling data from widgets, and boilerplate. The replacements then draw complaints about maturity, gaps against the old system, and learning cost.

### Cited Findings

#### Unreal
- [read] CommonUI was added for layered, cross-platform menus (see section 4); Viewmodel for separating data from visuals (section 3) — [CommonUI](https://dev.epicgames.com/documentation/en-us/unreal-engine/overview-of-advanced-multiplatform-user-interfaces-with-common-ui-for-unreal-engine), [Viewmodel](https://dev.epicgames.com/documentation/en-us/unreal-engine/umg-viewmodel-for-unreal-engine)
- [secondary] Complaints about Lyra-style architecture: widget-class coupling to gameplay, UI changes needing engineers, asset checkout conflicts, HUD show/hide bugs, thin docs, clumsy text styles — [UX is Fine](https://www.uxisfine.com/blog/search-for-a-better-ui-architecture)
- [read] (old, February 2024) UEFN Verse UI complaints: one font with no size control, no scrolling widget, fewer visibility states than UMG (no "not hit-testable"), one widget instance per player, `AddWidget` taking up to seconds at game start — [Verse UI review](https://forums.unrealengine.com/t/a-big-review-of-the-verse-ui-and-ui-problems/1686931). Some of these may be fixed since; not checked.
- [secondary] UE5 and UEFN are to be merged into UE6 — [God is a Geek](https://godisageek.com/2026/06/epic-ue6-uefn-payouts/); claims about Blueprints being deprecated for Verse conflict between sources and were not confirmed

#### Unity
- [read] IMGUI was never meant for player UI; uGUI and IMGUI are now updated infrequently while UI Toolkit is actively developed; uGUI is still the better choice for keyframe-heavy work and direct script references (6.6) — [IMGUI guide](https://docs.unity.com/en-us/engine/6000.3/manual/uitoolkits/ui-imgui/guiscripting-guide), [6.6 comparison](https://docs.unity.com/en-us/engine/current/manual/uitoolkits/ui-system-compare)
- [read] Complaints (September/October 2025): too many classes per control, default theme hard to strip, confusing pseudo-states, UXML binding references not updated on moves, no button-to-action binding in UXML — [UI Toolkit frustrations](https://discussions.unity.com/t/ui-toolkit-frustrations/1685389)
- [read] Complaints (September 2026): UI code is mostly event registration and reference lookup, list binding is code-heavy, no media-query equivalent — [6.7 thread](https://discussions.unity.com/t/state-of-ui-toolkit-in-unity-6-7/1736756)
- [read] A developer asked why elements cannot be ordinary components; an apparent staff member (the thread is tagged official) answered that visual elements are not GameObjects (December 2026) — [thread page 4](https://discussions.unity.com/t/state-of-ui-toolkit-in-unity-6-7/1736756?page=4)

#### Godot
- [read] Changes answer specific pain: focus outlines on mouse click (4.6), containers fighting transform animation (4.7) — [4.6](https://godotengine.org/releases/4.6/), [4.7](https://godotengine.org/releases/4.7/)
- [read] Style-sheet proposal (September 2025, still open November 2026): no transitions, weak cascade forcing every property to be overridden, wrapper-node pile-ups; others warn against copying web layout assumptions; no maintainer decision — [proposal 13269](https://github.com/godotengine/godot-proposals/issues/13269)
- [read] Forum (April to October 2025): UI is hard and slow, too complex for beginners yet limiting for experts; others find it reliable and familiar from web work — [forum](https://forum.godotengine.org/t/the-ui-system-of-godot-is-too-difficult-to-use/107080)
- [secondary, search summary] Renaming a theme type variation does not update its users — [proposal 13324](https://github.com/godotengine/godot-proposals/issues/13324); theme-editor crashes are reported — [issue 115500](https://github.com/godotengine/godot/issues/115500)

#### Bevy
- [read] (old, November 2023, Bevy 0.12) Leafwing's analysis: spawn boilerplate, no widget abstraction, systems fit poorly as callbacks, weak input and no gamepad navigation, no styling, no editor, weak world-space UI; ECS judged not fundamentally unsuited — [Leafwing](https://www.leafwing-studios.com/blog/ecs-gui-framework/)
- [read] BSN replaces bundles and spawn functions that made nested UI verbose and dependency-laden — [Bevy 0.19](https://bevy.org/news/bevy-0-19/)
- [read] Churn continues: 0.20 deprecates the old button and `Interaction`, splits text input into two components, changes default font size units and BSN syntax — [migration guide](https://bevy.org/learn/migration-guides/0-19-to-0-20/)

### Inferences
- [recalled] UMG was added (UE4) because Slate is C++-only and unsuited to designers; CommonUI grew out of Fortnite's cross-platform needs. Unity began UI Toolkit (as UIElements) for the editor around 2019 and has been extending it to runtime since.
- [inference] Unity shows how long a replacement takes: years on, the 6.6 manual still recommends the old system for runtime. Designing styling, ids, binding and focus into the first version is cheaper than adding a second system.

### Gaps
- No 2026 developer write-up of current `bevy_ui`/BSN pain was found.
- Epic's 5.8 release-notes UI section could not be fetched (only a contents stub). A search summary of it mentioned better list/tile-view navigation and a Slate navigation tie-break option: [secondary] — [5.8 notes](https://dev.epicgames.com/documentation/en-us/unreal-engine/unreal-engine-5-8-release-notes)

## 7. Converged patterns and disagreements

### Takeaway
They agree on the skeleton (retained tree, containers plus anchors, named styles, templates, focus with spatial navigation, layered input, change-driven updates) and disagree on the three things a data-driven design must choose deliberately: the styling model, the binding model and the on-disk format.

### Cited Findings
- [read] Immediate mode survives for tools, not player UI: IMGUI is documented that way — [Unity IMGUI](https://docs.unity.com/en-us/engine/6000.3/manual/uitoolkits/ui-imgui/guiscripting-guide); [secondary] SlateIM is positioned for debugging — [Epic API](https://dev.epicgames.com/documentation/unreal-engine/API/Plugins/SlateIM)
- [read] Accessibility is being retrofitted: Godot 4.5 (AccessKit, experimental), Bevy (AccessKit dependency), Unity 6.7 (runtime hierarchy, experimental) — [Godot](https://godotengine.org/releases/4.5/), [Bevy](https://raw.githubusercontent.com/bevyengine/bevy/main/crates/bevy_ui/Cargo.toml), [Unity](https://discussions.unity.com/t/state-of-ui-toolkit-in-unity-6-7/1736756)
- The other facts this section rests on are cited in sections 1 to 6.

### Inferences

#### Converged [inference]
1. A retained tree of elements; behaviour (button, slider, list) separable from looks (headless widgets, style assets, USS, themes).
2. Two layout tools: anchors/offsets to pin to the screen, flow containers or flexbox for content; grid as a second step; scroll views and virtualised lists as basics.
3. A visual-only transform separate from layout, for animation.
4. Looks looked up by name (class, theme type, style asset, token), with local override, and a default theme underneath.
5. Reusable sub-trees with per-instance parameters.
6. One focus owner per user; directional navigation guessed from geometry with explicit overrides; a declared initial focus; keyboard/gamepad focus shown differently from mouse hover.
7. Input offered to the top UI layer first, falling through to the world if unconsumed; distinct navigate/submit/cancel actions.
8. A drift from per-frame polling towards change notification.

#### Disagreements [inference]
| Question | Unreal | Unity UI Toolkit | Godot | Bevy |
|---|---|---|---|---|
| Screen on disk | binary Blueprint asset | UXML + USS text | scene/resource text, may carry scripts | Rust `bsn!`; asset format pending |
| Layout | panels with slots, canvas anchors | flexbox (grid experimental) | container nodes, anchors | flexbox, grid, block |
| Styling | style assets per widget | selector sheets, themes | theme inherited down the tree | none built in; tokens in the editor kit |
| Binding | optional MVVM, notify-driven, beta | built in, polls by default | none | none; controlled widgets |
| Screen stack and glyphs | CommonUI | game's job | game's job | game's job |

("binary Blueprint asset" and the "game's job" cells are [recalled]; the rest is cited above.)

#### Relevance to a server-described, data-only, moddable UI [inference]
- Take from UEFN: templates with a typed field/event interface; client-side declarative reactions; per-player instances.
- Take from the Lyra critique: the server names a screen or state by id; data (overridable by packs) decides which template and layer show it.
- Take from Bevy: widgets report proposed values; the server stays the owner of state.
- Take from USS/Godot themes: look-up by namespaced style name with a cascade a pack can append to, rather than file replacement.
- Avoid from Unity: parameters applied as by-name attribute overrides that binding cannot see; make parameters part of a template's declared interface.
- Avoid from Godot: any UI or style format able to embed code.
- Decide up front, because every engine retrofitted at least one: stable element ids, focus rules, text input and IME, scrolling and virtualised lists, text escaping, localisation, accessibility roles and UI scaling.

### Gaps
- No engine examined documents a UI protocol in which an untrusted server sends UI descriptions to clients; the UEFN case is server code over a proprietary replication layer. Games that do this (for example Minecraft's data-driven screens or Roblox) were outside this assignment.
- Localisation, DPI/resolution scaling and IME were only touched in passing.
- The 25-search allowance was used up; anything marked as a gap was not searched further.
