# How moddable games let servers and mods build user interfaces (as of December 2026)

Collected 2026-12-07. Hytale is left out (another researcher). 23 web searches used.

Tags: **[re-read]** the page's own text came back to me verbatim; **[read]** read through a fetch summary (quotes are as the
summariser gave them); **[secondary]** from a search-result summary or a third party, page not opened; **[inference]** my
reasoning; **[recalled]** training memory, not checked online.

## 1. Who describes the UI, and what can it express? What do authors hit first?

### Takeaway
Systems that work with an unmodified client describe UI as data and are small (Minecraft dialogs and forms, formspec, Second Life);
authors hit images, positioning/layout and live update first, then fake them with fonts, textures and resource-pack overrides
that later engine updates break. The expressive systems (Roblox, WoW, Garry's Mod, Vintage Story, Minecraft client mods) all run
code on the client.

### Cited Findings

#### Minecraft Java: dialogs (server or data pack describes, vanilla client draws)
- [read] Five types: notice, confirmation, multi_action, server_links, dialog_list. Body elements: only plain_message and item.
  Inputs: only text, boolean, single_option, number_range. Actions: open_url, run_command, suggest_command, change_page,
  copy_to_clipboard, show_dialog, custom, and dynamic/run_command and dynamic/custom (which carry the input values) —
  [wiki: Dialog](https://minecraft.wiki/w/Dialog)
- [read] Options: `pause` (default true), `after_action` close / none / wait_for_response (`none` only when not pausing),
  `can_close_with_escape`. Widths 1-1024; text input `max_length` defaults to 32; `columns` defaults to 2. `show_dialog` takes
  a registered ID or an inline definition — [wiki: Dialog](https://minecraft.wiki/w/Dialog)
- [read] Added in 1.21.6 (2025). The wiki page's history lists nothing after the 1.21.6 pre-releases —
  [wiki: Dialog](https://minecraft.wiki/w/Dialog). [secondary] I found no 2026 snapshot (26.1 to 26.4) that adds dialog elements
  or inputs (searched, not proven absent).
- [read] Dialogs can be shown during the connection's configuration phase (for example rules to accept before joining) —
  [Paper docs](https://docs.papermc.io/paper/dev/dialogs/)

#### Minecraft Java: faking GUIs with resource packs
- [read] GUI sprites are data-driven: every texture under `assets/<namespace>/textures/gui/sprites/`, with `.mcmeta`
  `gui.scaling` of `stretch`, `tile` or `nine_slice` (width, height, border, stretch_inner) —
  [wiki: Resource pack](https://minecraft.wiki/w/Resource_pack)
- [read] Fonts are data: `bitmap` providers map characters to texture regions (height, ascent); a `space` provider sets
  advances ("Negative values are forced to 0 when typed in chat") —
  [wiki: Font definition](https://minecraft.wiki/w/Font_definition)
- [secondary] The common fake-GUI technique maps PNGs to Unicode codepoints and uses negative-space characters to position them
  ([recalled] typically inside a container screen's title);
  [NegativeSpaceFont](https://github.com/AmberWat/NegativeSpaceFont) is a pack for the spacing.
  Reported breakage: all negative-space glyphs vanish if the font file has any error
  ([Mojang tracker MC-253169](https://bugs.mojang.com/browse/MC-253169)); a plugin GUI overlapping its own buttons
  ([ItemsAdder issue](https://github.com/PluginBugs/Issues-ItemsAdder/issues/2654)).
- [read] Since 25w32a (1.21.9) text can hold an `object` component: an atlas sprite or a player head, drawn 8x8; a `fallback`
  field was added in 26.1-pre1 — [wiki: Text component format](https://minecraft.wiki/w/Text_component_format)
- [secondary] Server packs that also override core shaders met 26.2's new Vulkan renderer: a server-specific fix pack exists and
  says most, not all, core-shader features work ([wynncraft-vulkan-fix](https://modrinth.com/project/wynncraft-vulkan-fix)).
  A VulkanMod-related page in the same search warned that core shaders are an internal interface that may change.
- [read] Server-side libraries such as sgui build GUIs for clients without the mod
  ([sgui README](https://raw.githubusercontent.com/Patbox/sgui/master/README.md), which says only "server side guis").

#### Minecraft Java: client mod libraries (client must install)
- [read] owo-ui: declarative component tree, computed sizing, layouts in code or XML, XML hot reload —
  [owo docs](https://docs.wispforest.io/owo/ui/)
- [read] ModernUI-MC: a desktop-style toolkit inside Minecraft with its own text engine (bidirectional text, emoji, SDF) —
  [ModernUI-MC](https://github.com/BloCamLimb/ModernUI-MC)
- [secondary] Vanilla's GUI rendering refactor in 1.21.6 made owo-lib's port bug-prone by its own release notes
  (search summary of its Modrinth version listings, e.g. [owo-lib](https://modrinth.com/mod/owo-lib/version/0.12.22+1.21.8)).

#### Minecraft Bedrock: Script API forms (server describes)
- [re-read] Legacy forms: ActionFormData (buttons with captions and images), MessageFormData (two buttons), ModalFormData
  (questionnaire of controls) — [server-ui module](https://learn.microsoft.com/en-us/minecraft/creator/scriptapi/minecraft/server-ui/minecraft-server-ui?view=minecraft-bedrock-stable).
  "These forms are **static**—once displayed, their content cannot change until the player closes and reopens them." —
  [Intro to DDUI](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui)
- [re-read] The newer Data-Driven UI (`CustomForm`, `MessageBox`) methods: button, close, closeButton, divider, dropdown,
  header, image (path inside a named resource pack; "Gifs are supported but are extremely slow to load"), isShowing, label,
  multiButtonRow (experimental, at most 3 buttons), show, slider, spacer, textField, toggle. No scroll list, grid, tabs or
  styling method is listed — [CustomForm class](https://learn.microsoft.com/en-us/minecraft/creator/scriptapi/minecraft/server-ui/customform?view=minecraft-bedrock-stable)
  (page dated 2026-12-02; stable module 2.3.0)
- [re-read] "New modal forms is the first step in our UI journey for creators." —
  [Intro to DDUI](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui) (page dated 2026-05-05)

#### Minecraft Bedrock: JSON UI and Ore UI (resource packs)
- [read] JSON UI lets packs modify the game's own screens; packs' `modifications` merge with each other. Limits listed include
  constant one-way global variables, whole-property overwrite on derived elements and byte-counted string formatting. The page
  says "JSON UI is being deprecated in favor of Ore UI" and add-ons using it "will eventually break in the coming years" —
  [Bedrock Wiki (community)](https://wiki.bedrock.dev/json-ui/json-ui-intro)
- [read] "Ore UI is intentionally unable to be modified by resource packs." —
  [wiki: Resource pack](https://minecraft.wiki/w/Resource_pack)
- [read] Creators restyle server forms with JSON UI: Chest-UI draws an action form as a chest (slots 0-26 or 0-53; enabling
  unused layouts can cause lag spikes) — [Chest-UI README](https://raw.githubusercontent.com/Herobrine643928/Chest-UI/main/README.md).
  Bedrock Core UI ships a shared resource pack plus JSX components, flexbox, navigation and container screens, still beta —
  [Bedrock Core UI](https://www.curseforge.com/minecraft-bedrock/scripts/bedrock-core-ui)
- [secondary] The same project is reported to say DDUI does not use JSON UI, so those methods cannot restyle DDUI forms (my
  fetch of its page did not show the sentence).

#### Roblox (code on client and server; a replicated object tree)
- [read] UI is ordinary object instances. A ScreenGui in StarterGui is cloned into each player's PlayerGui on join/spawn;
  `ResetOnSpawn` (default true) rebuilds it on respawn —
  [on-screen containers](https://create.roblox.com/docs/en-us/ui/on-screen-containers)
- [read] Styling is a CSS-like system: StyleSheet, StyleRule, selectors by class/name/tag/hierarchy/state, tokens, swappable
  themes, StyleLink to attach; "Only one StyleSheet can apply to a given tree" —
  [UI styling](https://create.roblox.com/docs/en-us/ui/styling)
- [read] StyleQuery (container and media queries: size, aspect ratio, input type, reduced motion, preferred text size) was fully
  released 2026-05-11 — [DevForum](https://devforum.roblox.com/t/full-release-stylequery-more-styling-features/4566519).
  [secondary] Style transitions followed (post updated 2026-07-27) —
  [DevForum](https://devforum.roblox.com/t/full-release-styling-transitions/4646870)
- [read] React Lua is a translation of ReactJS 17.x; Roblox's own repository is a read-only mirror, and a community fork exists —
  [react-lua](https://raw.githubusercontent.com/jsdotlua/react-lua/main/README.md). Fusion is a Luau library for declarative
  chains of logic — [Fusion](https://raw.githubusercontent.com/dphfox/Fusion/main/README.md)

#### Factorio (Lua mods run on every peer; retained element tree)
- [read] Element types include button, sprite-button, checkbox, radiobutton, switch, textfield, text-box, slider, progressbar,
  flow, frame, table, line, scroll-pane, tabbed-pane, drop-down, list-box, choose-elem-button, camera, minimap, sprite,
  inventory, entity-preview. `add{}` takes a name unique in its parent, `tags`, a `style` naming a style prototype, and an
  `anchor` — [LuaGuiElement](https://lua-api.factorio.com/latest/classes/LuaGuiElement.html)
- [read] Limits met in the API: a table's column count cannot change after creation; writing `style` clears custom style values —
  [LuaGuiElement](https://lua-api.factorio.com/latest/classes/LuaGuiElement.html)
- [read] 2.1.x (2026) added tag methods, a scroll policy, sprite opacity, `secondary_number`, and `LuaPlayer::opened` support for
  more built-in screens — [version history](https://wiki.factorio.com/Version_history/2.1.0)

#### Luanti (server sends a formspec string and separate HUD elements)
- [read] Position and size units are inventory slots unless the newer coordinate system is enabled; `style[]` applies only to
  elements written after it — [formspec reference](https://api.luanti.org/formspec/)
- [read] `set_formspec_prepend` adds a string (background, colours) to every formspec shown to a player unless it opts out —
  [lua_api](https://raw.githubusercontent.com/luanti-org/luanti/master/doc/lua_api.md)
- [read] HUD elements use position as a screen fraction, offset in unscaled pixels, alignment -1..1, and `z_index` —
  [HUD reference](https://api.luanti.org/hud/)

#### Garry's Mod
- [read] VGUI panels are scripted in Lua ([wiki: VGUI](https://wiki.facepunch.com/gmod/VGUI)); the server sends Lua files to
  clients (`AddCSLuaFile`, up to 8192 files, 64 KB compressed each) —
  [AddCSLuaFile](https://wiki.facepunch.com/gmod/Global.AddCSLuaFile). So the UI is code the server distributes.

#### World of Warcraft
- [read] Addons are client Lua/XML; code from addons is "tainted" and cannot call protected functions; secure templates are XML
  templates whose attributes can only be set out of combat; protected frames are locked in combat, and the lock spreads to
  parents and anchor targets — [Secure execution and tainting](https://warcraft.wiki.gg/wiki/Secure_Execution_and_Tainting)
- [read] Midnight (12.0, 2026) added "secret values": addon code may store, pass and display some combat values but not do
  arithmetic, compare, take length or use them as keys —
  [Secret Values](https://warcraft.wiki.gg/wiki/Secret_Values). The stated aim: "Addons should no longer offer a competitive
  advantage in WoW combat", while remaining tools for look and presentation —
  [Blizzard](https://news.blizzard.com/en-us/article/24246290/combat-philosophy-and-addon-disarmament-in-midnight)
- [read] Restrictions kept changing: 12.1 added "forbidden aspects" and AuraContainer/AuraButton frames
  ([12.1.0 API changes](https://warcraft.wiki.gg/wiki/Patch_12.1.0/API_changes)); entries reach 12.2.0
  ([Secret Values](https://warcraft.wiki.gg/wiki/Secret_Values)). [secondary] Some limits were loosened in 12.0.1 and 12.0.5
  ([12.0.5 notes](https://warcraft.wiki.gg/wiki/Patch_12.0.5/API_changes/notes)).

#### Vintage Story
- [read] GUIs are client-side C#: GuiDialog, HudElement, a composer with computed bounds. The wiki calls the layout "very
  primitive" compared with CSS and says nothing prevents two children overlapping; scrolling is assembled by hand —
  [Modding:GUIs](https://wiki.vintagestory.at/Modding:GUIs)
- [secondary] Joining a modded server prompts the client to download the required mods
  ([forum](https://www.vintagestory.at/forums/topic/22447-question-about-joining-multiplayer-and-mods/)).

#### Second Life
- [read] `llDialog`: at most 12 buttons, 24-byte labels, message under 512 bytes; size and colour fixed; `llTextBox` for free
  text — [llDialog](https://wiki.secondlife.com/wiki/LlDialog) (long-standing API)

#### Space Engineers
- [read] Programmable-block scripts draw text and texture sprites on LCDs with `DrawFrame`; each frame overwrites the previous;
  sprite updates are capped at every 10 ticks —
  [MDK wiki](https://github.com/malware-dev/MDK-SE/wiki/Text-Panels-and-Drawing-Sprites) (marked deprecated: old)
- [secondary] Mods query, add and remove block terminal controls; a delegate can edit the list each time it is shown —
  [IMyTerminalControls](https://keensoftwarehouse.github.io/SpaceEngineersModAPI/api/Sandbox.ModAPI.IMyTerminalControls.html)

### Inferences
- [inference] Condensed from sections 1 and 2:

| System | Who describes | Updating an open screen | Events back |
|---|---|---|---|
| MC Java dialog | server/data pack data | send another dialog | click ID + NBT payload, or a command |
| Bedrock legacy form | server script | not possible | one response on close |
| Bedrock DDUI | server script | bound values patch | callbacks and client-writable values, while open |
| Luanti formspec | server string | resend whole form | table of field values |
| Luanti HUD | server | change one field of one element | none |
| Factorio | mod code, all peers | mutate the element | `on_gui_*` events |
| Roblox | client or server code | property replication | remote events you write |
| Second Life | server script | new dialog | chat line on a channel |
| SE LCD | server script | redraw whole frame | none (display only) |

- [inference] The order of what authors hit: images and icons; free placement, alignment and columns; updating without reopening;
  then theming. Each missing piece produced a hack (fonts as pictures, forms disguised as chests) that depends on engine
  internals.

### Gaps
- Wire format and size limits of Minecraft's show-dialog and custom-click packets: not looked up. [recalled] the click payload is
  size- and depth-limited; I do not trust a number.
- No official Mojang statement on JSON UI's end date, or on core-shader support.
- [recalled] Long-used vanilla-client channels besides dialogs: chest-inventory menus, boss bar, action bar and title text as HUD,
  text-display entities. Not re-checked.
- Derma specifically, and Garry's Mod's HTML panels: pages not obtained. [recalled] `DHTML` embeds web pages.
- [recalled] Factorio styles are prototypes defined at load time, with a smaller set of runtime overrides.

## 2. How are updates and events handled? Latency, flicker and typed text

### Takeaway
Resending a whole screen is the root of lost typing and reset state; the systems that fixed it (Bedrock DDUI, Factorio, Roblox,
Luanti's HUD) keep a retained tree or bound values and change pieces. Wherever input must round-trip before the screen changes,
players see delay.

### Cited Findings

#### Minecraft Java
- [read] Buttons with dynamic actions send all input values together in one compound tag; the server gets a key plus payload —
  [1.21.6](https://minecraft.wiki/w/Java_Edition_1.21.6), [Paper docs](https://docs.papermc.io/paper/dev/dialogs/)
- [read] Paper wraps this in callbacks that default to 1 use and a 12-hour lifetime —
  [Paper docs](https://docs.papermc.io/paper/dev/dialogs/)
- [secondary] A requested feature is a packet when a dialog is closed with Escape, so today the server may never hear of it
  ([feedback: Dialog improvements](https://feedback.minecraft.net/hc/en-us/community/posts/40975071143949-Dialog-improvements);
  page itself refused my fetch).

#### Bedrock
- [re-read] DDUI binds controls to `Observable` values: server `setData` updates the open form; the client may write only to
  values created with `clientWritable: true`; text "will update as the player types"; button callbacks run while the form stays
  open; controls can be shown, hidden and disabled by bound values —
  [Intro to DDUI](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui),
  [CustomForm](https://learn.microsoft.com/en-us/minecraft/creator/scriptapi/minecraft/server-ui/customform?view=minecraft-bedrock-stable)
- [re-read] Legacy responses were read by index (`response.formValues[0]`, `response.selection`) —
  [Intro to DDUI](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui)
- [re-read] A form does not appear if another UI is open: the result is `UserBusy` (or `UserClosed`) —
  [FormCancelationReason](https://learn.microsoft.com/en-us/minecraft/creator/scriptapi/minecraft/server-ui/formcancelationreason?view=minecraft-bedrock-stable)

#### Luanti
- [read] The normal update is calling `show_formspec` again with the same form name, keeping server-side per-player "context" —
  [Modding Book](https://rubenwardy.com/minetest_modding_book/en/players/formspecs.html)
- [read] On a re-sent form of the same name, `set_focus` is by default not applied, so the player's focus is kept —
  [formspec reference](https://api.luanti.org/formspec/)
- [read] The `flow` library remembers field, scrollbar and checkbox values across redraws, but warns that text typed and not yet
  sent to the server may be lost on a server-initiated update, "because of formspec limitations" —
  [flow README](https://raw.githubusercontent.com/luk3yx/minetest-flow/main/README.md)
- [read] Closing needs the exact form name; closing any form with an empty name is documented "USE THIS ONLY WHEN ABSOLUTELY
  NECESSARY!" — [lua_api](https://raw.githubusercontent.com/luanti-org/luanti/master/doc/lua_api.md)
- [read] HUD is patched: `hud_add` returns an ID, `hud_change(id, stat, value)`, `hud_remove(id)` —
  [lua_api](https://raw.githubusercontent.com/luanti-org/luanti/master/doc/lua_api.md)

#### Factorio
- [read] Mods stay in sync if scripts are deterministic and use only game state; inputs from all players reach all clients, which
  run the same code (community explanation quoting a developer, boskid) —
  [forum](https://forums.factorio.com/viewtopic.php?p=566411)
- [read] Consequence: a mod overriding a built-in screen showed "an appreciable delay" for non-host clients, while the built-in
  screen opened at once as latency hiding (user explanation; undated thread, probably old) —
  [forum](https://forums.factorio.com/viewtopic.php?p=518617)
- [read] The tree is retained and per player; elements are mutated, focused and scrolled by API calls; destroyed elements'
  references become invalid — [LuaGuiElement](https://lua-api.factorio.com/latest/classes/LuaGuiElement.html),
  [LuaGui](https://lua-api.factorio.com/latest/classes/LuaGui.html)
- [secondary] Live-value GUIs get expensive with many players; the advice is to stagger updates over ticks
  (search summary; probably [this thread](https://forums.factorio.com/viewtopic.php?p=572672), age unknown). A 2026 desync from
  `event.in_gui` was fixed
  ([forum](https://forums.factorio.com/133274)).

#### Roblox
- [read] Remote events are reliable and ordered (also across different event objects); remote function replies can arrive out of
  order; unreliable events drop or reorder, may drop payloads over 1,000 bytes; client-to-server messages are rate limited —
  [remote events](https://create.roblox.com/docs/en-us/scripting/events/remote)
- [read] A TextBox is read in client script on `FocusLost` or per change of `Text` —
  [text input](https://create.roblox.com/docs/en-us/ui/text-input)
- [read] A server calling into a client and waiting can hang forever or error; the docs warn against it —
  [remote events](https://create.roblox.com/docs/en-us/scripting/events/remote)

#### Second Life and Space Engineers
- [read] A dialog reply is the button label spoken as chat on a channel the script listens to; it cannot be told apart from the
  user typing there; Ignore sends nothing; a script cannot close a dialog; `llDialog` delays the script 1 s —
  [llDialog](https://wiki.secondlife.com/wiki/LlDialog)
- [read] A 2021 change limited sprite streaming to 32 m from a grid's centre, so seated players stopped seeing updates; Keen says
  fixed in 1.208 — [Keen tracker](https://support.keenswh.com/spaceengineers/pc/topic/1-197-168-fix-programmable-block-sprite-streaming-for-clients)

### Inferences
- [inference] Three kinds of state are mixed up when a screen is resent: server data (labels, bars), client-owned edit state
  (typed text, cursor, focus, scroll, open dropdown), and values both write (a slider the server may reset). DDUI makes the third
  explicit with `clientWritable`; formspec has no way to say it.
- [inference] Minecraft dialogs have no patch operation, so a refresh replaces the screen and anything typed but unsubmitted is
  lost unless the server learned it from a button press. I found no document saying either way.

### Gaps
- [recalled] `wait_for_response` shows a waiting screen until the server answers; not verified.
- [recalled] Roblox client changes to GUI properties do not replicate to the server, so the server learns typed text only through
  a remote; a later server write to the same property overwrites the client's. Not found stated.
- No source found describing how DDUI resolves a server write racing with the player typing.
- [recalled] Factorio mods commonly feel latency on every GUI click in multiplayer. I found nothing on textfield typing lag.
- No specific flicker reports found for formspec. Roblox warns only that size conditions fighting size styles may flicker
  ([DevForum](https://devforum.roblox.com/t/full-release-stylequery-more-styling-features/4566519), [read]).

## 3. How do many mods' HUD elements and screens coexist?

### Takeaway
Mostly weakly: a numeric z-order and good manners. The better ideas are shared flowing containers (Factorio), element ownership
per mod (Factorio), reserved safe areas (Roblox), and "one modal at a time, say busy" (Bedrock).

### Cited Findings
- [read] Factorio gives every player fixed roots: `top` and `left` (flows inside scroll panes, so entries stack), `center`,
  `goal`, `screen` (free placement), `relative` (attached to a built-in GUI) —
  [LuaGui](https://lua-api.factorio.com/latest/classes/LuaGui.html)
- [read] The base game ships a small `mod_gui` helper giving all mods one shared button bar and one frame flow —
  [mod-gui.lua](https://raw.githubusercontent.com/wube/factorio-data/master/core/lualib/mod-gui.lua)
- [read] Each element knows its owning mod (`get_mod`); `screen` frames can be dragged and brought to front —
  [LuaGuiElement](https://lua-api.factorio.com/latest/classes/LuaGuiElement.html). In 2.1.18 a mod can take ownership of a removed
  mod's GUI elements (and storage) — [version history](https://wiki.factorio.com/Version_history/2.1.0)
- [read] Roblox layers whole ScreenGuis by `DisplayOrder`; `ScreenInsets` keeps UI clear of the platform's top bar and device
  cutouts; built-in elements (chat, health, backpack) can be switched off —
  [on-screen containers](https://create.roblox.com/docs/en-us/ui/on-screen-containers)
- [read] Luanti: `z_index` with suggested bands (-400 graphical effects, -300 name tags, 0 default, 1000 full-screen); equal
  values draw in arbitrary order — [HUD reference](https://api.luanti.org/hud/)
- [re-read] Bedrock forms do not stack over another UI (`UserBusy`); the script retries or gives up —
  [Intro to DDUI](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui)
- [read] Bedrock JSON UI packs merge targeted `modifications` rather than replacing files —
  [Bedrock Wiki](https://wiki.bedrock.dev/json-ui/json-ui-intro)
- [read] Luanti formspec names should be `modname:something`, which is how replies are routed —
  [lua_api](https://raw.githubusercontent.com/luanti-org/luanti/master/doc/lua_api.md)
- [read] Second Life: by default one dialog per object is shown, in a corner of the screen —
  [llDialog](https://wiki.secondlife.com/wiki/LlDialog)
- [secondary] Space Engineers: registering terminal controls for a block type before any such block exists can strip the
  vanilla controls (a user's unconfirmed report) —
  [Keen tracker](https://support.keenswh.com/spaceengineers/pc/topic/58642-mod-api-registering-controls-in-onload-removes-default-controls)

### Inferences
- [inference] Shared containers beat coordinates: two mods adding to a flow never overlap; two mods choosing `0.5, 0.9` do.

### Gaps
- [recalled] WoW orders frames by strata and level and anchors them to each other; Edit Mode (2022) moves Blizzard's own frames
  only; addons bring their own movers. Not re-checked.
- [recalled] Factorio raises a GUI event to every mod that subscribed, so mods filter by owner, name or tags.
- [recalled] Second Life HUDs are objects attached to a handful of screen points; several HUDs at one point overlap.
- [recalled] Garry's Mod HUDs draw in a shared paint hook with no defined order.

## 4. What stops a hostile server or mod from abusing the UI?

### Takeaway
The recurring defences are: client-drawn marking and an always-working exit; confirmations before anything with consequences;
caps and rate limits; and treating every reply as hostile. Fidelity cuts the other way: the more freely UI can be drawn, the more
easily it imitates system screens.

### Cited Findings

#### Fake screens, lock-in, spam
- [read] "To avoid user confusion, dialog screens are marked with a warning sign next to the title." Clicking it explains that
  custom content provides the screen and offers to leave the world, to escape "infinite loop of dialogs" —
  [1.21.6](https://minecraft.wiki/w/Java_Edition_1.21.6)
- [read] A dialog button running a command that needs permission above 0 asks for confirmation; chat and book `run_command`
  clicks gained prompts under similar conditions — [1.21.6](https://minecraft.wiki/w/Java_Edition_1.21.6). Servers cannot send `open_file`;
  `open_url` must be http/https — [Text component format](https://minecraft.wiki/w/Text_component_format)
- [read] `after_action: none` is refused for pausing dialogs, to avoid locking singleplayer —
  [Dialog](https://minecraft.wiki/w/Dialog)
- [read] Second Life shows the sending object's name and its owner's name on every dialog; special labels trigger the viewer's
  own Mute and Ignore — [llDialog](https://wiki.secondlife.com/wiki/LlDialog)
- [read] Luanti 5.17+ clients: a server can mark a HUD element not hideable, which the docs note can obstruct the player's view —
  [HUD reference](https://api.luanti.org/hud/)
- [read] Roblox, 2021 (old): user GUI drawn over a hidden built-in purchase prompt tricked players into buying; the reporter's
  expectation was that platform UI can never be behind user UI; no staff fix visible in what I read —
  [DevForum](https://devforum.roblox.com/t/malicious-code-is-able-to-show-ui-over-the-purchase-prompt-and-trick-users-into-purchasing-items/1153644)

#### Hostile client replies (the server's side)
- [read] Luanti: "A malicious client can submit anything they like at any time"; check privileges on receipt —
  [Modding Book](https://rubenwardy.com/minetest_modding_book/en/players/formspecs.html)
- [read] Minecraft: "server does not validate individual values as they arrive as filled commands or custom payloads" —
  [1.21.6](https://minecraft.wiki/w/Java_Edition_1.21.6)
- [read] Roblox: "Every piece of data sent from a client must be validated"; check context, type, size, range, NaN and infinity,
  and rate limit on the server —
  [client-server boundary](https://create.roblox.com/docs/en-us/scripting/security/client-server-boundary)
- [read] Garry's Mod: "DON'T TRUST THE CLIENT"; watch for message spam; messages up to 65,533 bytes, and large reliable ones can
  disconnect the client — [Net library usage](https://wiki.facepunch.com/gmod/Net_Library_Usage)

#### Text and code
- [read] Roblox requires filtering any displayed text the developer does not control, including player input, and removes games
  that skip it — [text input](https://create.roblox.com/docs/en-us/ui/text-input)
- [re-read] Bedrock's UI module has text-filtering error reasons (disabled by player, service unreachable) —
  [TextFilteringError](https://learn.microsoft.com/en-us/minecraft/creator/scriptapi/minecraft/server-ui/textfilteringerror?view=minecraft-bedrock-stable)
- [read] Luanti's server-sent client scripting treats the server as a potential attacker, adds process isolation, coarsens clocks,
  and for now cannot be enabled beyond `localhost` —
  [sscsm_security](https://raw.githubusercontent.com/luanti-org/luanti/master/doc/sscsm_security.md)
- [read] WoW's model limits capability rather than appearance: tainted code can draw but cannot act, and secret values can be
  shown but not reasoned about — [Secret Values](https://warcraft.wiki.gg/wiki/Secret_Values)

### Inferences
- [inference] A data-only UI removes the largest risk (running server code) but keeps impersonation, lock-in, spam, oversized
  layouts and phishing through links. Minecraft's marker plus exit is the cheapest complete answer to the first two.

### Gaps
- I did not find Roblox's written rule on imitating platform prompts, or whether the 2021 overlay was fixed. [recalled] Roblox's
  own CoreGui normally draws above developer UI.
- No published node-count, depth or update-rate budgets found for any of these UI systems, beyond the element and message limits
  above.
- [recalled] Minecraft asks the player to accept a server resource pack, which the server may make required.

## 5. What would the community change?

### Takeaway
More layout and pictures from the data-driven systems; a replacement with real layout, theming and error reporting from Luanti
(unfinished after nine years); stability from anyone who builds on internals (Bedrock JSON UI, WoW).

### Cited Findings
- [secondary] Minecraft Java dialog requests: images and non-item buttons, flexible or X/Y layout, text alignment, buttons placed
  other than at the bottom, buttons as inputs, a close notification; runtime-made dialogs cannot join the pause menu list, which
  comes from data pack tags — [images/layout](https://feedback.minecraft.net/hc/en-us/community/posts/48148157630221-More-Flexible-Layout-Options-for-Dialogs),
  [alignment](https://feedback.minecraft.net/hc/en-us/community/posts/45726285842445-Add-Text-Allignment-to-Dialogs),
  [positioning](https://feedback.minecraft.net/hc/en-us/community/posts/38874467532813-Add-Positioning-X-Y-for-Dialog-UI-Elements)
- [secondary] Bedrock: keep UI resource packs working, offer a supported customisation path for Ore UI, or a toggle (petition
  opened 2026-02-26) — [petition](https://www.change.org/p/minecraft-bedrock-stop-enforcing-the-ore-ui)
- [read] Luanti [issue #6527](https://github.com/luanti-org/luanti/issues/6527), "Formspec replacement": opened 2017-10, still
  open, high priority, discussion into 2026-07. Wishes: good layouting, theming, detectable errors, a sane coordinate system, an
  event system, better text shaping. HTML/CSS is stated as already decided against. One maintainer warned that aiming too high
  keeps the project on formspecs longer.
- [read] The roadmap says a formspec replacement is needed and could also replace HUDs —
  [direction](https://raw.githubusercontent.com/luanti-org/luanti/master/doc/direction.md)
- [read] The large new UI API pull request (flex and grid, CSS-like selectors, `ui.open`/`ui.update`, text editing deferred) was
  closed 2026-01-25 and labelled "Adoption needed" — [PR #14263](https://github.com/luanti-org/luanti/pull/14263).
  [secondary] An "experimental UI API" behind a `BUILD_UI` build flag appears in a mirror
  ([mirror](https://forge.niblock.tech/oss/luanti/src/commit/b36fe7aff6de977c24f2dda5c6ab94d4d3caee66/doc/experimental_ui_api.md),
  not opened); I did not find it in upstream's doc folder today.
- [secondary] Meanwhile authors use libraries: [flow](https://content.luanti.org/packages/luk3yx/flow/),
  [ReSpec](https://content.luanti.org/packages/ZenonSeth/respec/), [imfs](https://content.luanti.org/packages/Signal_/imfs/)
  (releases in 2025-2026).
- [read] Roblox styling thread: queries on text content and gamepad state, more accessibility queries, a better style editor —
  [DevForum](https://devforum.roblox.com/t/full-release-stylequery-more-styling-features/4566519)
- [read] WoW: the WeakAuras team will not support Midnight, calling it "fundamentally incompatible with Blizzard's vision"
  (2025-11) — [PCGamesN](https://www.pcgamesn.com/world-of-warcraft/midnight-weakauras-update)

### Inferences
- [inference] Every ecosystem with a weak native model grew a declarative layer on top (flow, Chest-UI, Core UI, owo-ui, React
  Lua, Fusion). Authors want "describe the screen from state", with the plumbing handled.

### Gaps
- No community wishlists researched for Factorio, Second Life, Space Engineers, Garry's Mod or Vintage Story GUI.

## 6. Lessons for a server-authoritative engine whose server describes UI as data

### Takeaway
Build a retained, keyed, versioned UI tree that the server patches and the client lays out and styles; make client-owned state and
local interactions explicit in the data; validate every event against the tree; and give images, sprites and styles supported,
namespaced extension points before creators invent unsupported ones.

### Cited Findings
- The evidence is in sections 1-5; nothing new here. Anchors: formspec resend loses typing
  ([flow](https://raw.githubusercontent.com/luk3yx/minetest-flow/main/README.md)); bound, client-writable values
  ([DDUI](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui)); retained tree with owners
  ([Factorio](https://lua-api.factorio.com/latest/classes/LuaGuiElement.html)); marker and exit
  ([1.21.6](https://minecraft.wiki/w/Java_Edition_1.21.6)); override of internals breaks
  ([JSON UI](https://wiki.bedrock.dev/json-ui/json-ui-intro)). All [read] or [re-read] as tagged above.

### Inferences
All [inference]; confidence in brackets.
1. **Patch by key, snapshot on demand** (high). Stable element keys; operations such as set property, insert, remove, move. A full
   snapshot of the open UI is needed for joining, reconnecting and starting a replay mid-session.
2. **Separate client-owned state** (high on the need, medium on the mechanism). Text, cursor, focus, scroll, selected tab survive
   patches by key. For values both sides write, send an edit number with each client change and have server writes name the last
   number they saw, so a late write cannot erase newer typing. A forced reset is a separate, explicit operation.
3. **Replay must decide about local state** (medium). If typing and scrolling stay client-only, a replay cannot show them; if they
   should show, they must go to the server and come back in the stream, or be recorded separately.
4. **Local behaviour as data** (medium-high). Hover and press looks, scrolling, tabs, collapse, show/hide, input constraints,
   transitions and a pending state after a click should not wait a round trip, and need no code (compare `show_dialog`,
   `change_page`, style transitions).
5. **The engine validates events** (high). Each event names screen instance, tree version and element key. The server rejects it
   unless that element exists for that player, is visible and enabled, and values fit type, length, range and option list; plus
   rate limits. Script and pack authors should receive only checked, named values (never positional indices).
6. **Layout on the client in logical units** (high). Row, column, grid, scroll list, stack/anchor, min/max sizes; no pixel or
   slot coordinates as the main model; the server never needs the screen size. Responsive conditions (screen size, text scale,
   reduced motion, input type) belong in the data, evaluated by the client.
7. **Pictures early** (high). Namespaced sprite IDs from asset packs, nine-slice/tile metadata, block and item icons, a slot grid,
   progress shapes. Otherwise creators will encode pictures in text.
8. **Styles as a public, namespaced contract** (high). Named classes and tokens defined in packs, with a stated override order.
   Let packs override tokens and classes, not the client's internal widget structure. Treat the node vocabulary as a file format:
   version it, tolerate unknown properties, give new node types a declared fallback.
9. **Coexistence by construction** (medium-high). Every screen and HUD item has an owner (pack or script); the engine removes it
   when the owner stops. Named HUD regions that stack, with an order key and a deterministic tie-break; named layers instead of
   free z numbers; one modal screen at a time, with a "busy"/queued answer returned to the caller. Players can hide any owner's
   HUD.
10. **Client-drawn trust chrome** (high). Show who made a screen (important when players' scripts show screens to other players),
    keep an exit key no screen can take, reserve a layer and a look for engine screens, confirm anything leaving the game (links,
    clipboard) or invoking privileged commands, fetch no remote assets, and cap nodes, depth, text length, image size, patches per
    second and screen opens per minute.
11. **Author-facing: render from state; wire: diffs** (medium). Let scripts return a tree from state and let the server diff it by
    key. Offer observables or imperative patching only if profiling shows the need.
12. **Grow the small tree compatibly** (medium). Luanti's all-at-once replacement is still unfinished after nine years; Bedrock's
    replacement strands existing packs. Add text field, scroll container, image and style classes to the existing vocabulary in
    steps, with keys and patching designed first, since those are the hard ones to retrofit.

### Gaps
- No source compares these designs under replay or deterministic recording beyond Factorio's lockstep.
- Accessibility (screen readers, keyboard/gamepad focus order) was barely covered; only Roblox's queries surfaced.
- Localisation: only Bedrock's translate-key text was seen
  ([DDUI](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui), [re-read]); a data-described UI
  should probably send translation keys, not strings [inference].
