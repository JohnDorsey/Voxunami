# What developers like and dislike when building game user interfaces (checked 2026-12-07)

How to read the tags: **[re-read]** the source's own text was seen verbatim (GitHub API, READMEs, one documentation page);
**[read]** seen through a fetch tool's summary; **[secondary]** only a search result summary; **[inference]** my reasoning;
**[recalled]** from training, not checked online. "(older)" marks material from before 2025.
Evidence weight used below: *strong* = counts (upvotes, downloads, stars) or many independent reports; *medium* = several
independent people; *anecdote* = one or two.

Overall limits: **no survey with numbers about game UI preference was found**. The two searches for one returned general
industry surveys and advice pages. Reddit was not reached. No conference talk comparing UI approaches was found.
Forum samples are small and self-selected. Issue upvotes measure the users of one engine, not developers in general.

## 1. Retained tree, immediate mode, or declarative/reactive?

### Takeaway
Medium evidence: immediate mode is liked for debug panels, tools and small programmer-only UI; player-facing UI is mostly a
retained tree; reactive layers are where some platforms are heading, but a sizeable share of creators reject UI frameworks.
Roughly 40 people across five sources (not all taking a side); no vote settles it.

### Cited Findings
- Immediate-mode libraries are very popular as projects: Dear ImGui 77,412 stars, egui 32,713, Nuklear 11,557. Stars do not
  say what they are used for. [re-read] — [imgui](https://github.com/ocornut/imgui), [egui](https://github.com/emilk/egui), [Nuklear](https://github.com/Immediate-Mode-UI/Nuklear)
- Unity forum "main UI system" thread, Dec 2025 to Jan 2026, 13 people: about 9 mainly the old retained object system (uGUI),
  2 the web-like UI Toolkit (one of them authors a React-style layer for it), 1 immediate mode (IMGUI), 1 NoesisGUI. Reasons
  for uGUI: easier for beginners, results visible at once, risk of migrating. Two people call IMGUI the fastest way to get a
  trivial UI up. The thread's poll counts were not visible. [read] — [Unity Discussions](https://discussions.unity.com/t/what-is-your-main-ui-system-for-unity-development-and-why/1701518)
- Hacker News, Jan 2024 (older), mixed: one finds immediate mode fine for quick debug tools but unmaintainable for real tools
  because people end up imitating retained mode inside it; one dislikes having to write the event loop; one praises the
  linear control flow for debugging; one chose egui for its easy graphics integration; the Dear ImGui author says the pain
  comes from usage, not the paradigm. [read] — [HN 39006383](https://news.ycombinator.com/item?id=39006383)
- Hacker News, June 2026: at least 4 commenters reject immediate mode for end-user software because it lacks accessibility
  (screen readers); others say it is for debug menus; one complains of constant repainting and CPU load. [read] — [HN 48569205](https://news.ycombinator.com/item?id=48569205)
- A studio leaving Rust game development (April 2024, older) built most UI with egui although it found it confusing; it argues
  reactive data binding solves the wrong problem for games, and that the hard part is custom look and animation. [read] — [LogLog Games](https://loglog.games/blog/leaving-rust-gamedev/)
- Roblox forum, May 2025, 8 people on whether React/Fusion-style frameworks are worth it: 2 yes, 1 only for teams or complex
  UI, 3 no (they create more problems than they solve; one would never use such a library again), 2 neutral. [read] — [DevForum](https://devforum.roblox.com/t/use-case-for-fusion-react-etc/3663300)
- Minecraft Bedrock's script UI is moving from static forms (content cannot change while open) to a reactive one: observable
  values update an open form, values the player may change are marked client-writable, buttons take callbacks (page updated
  2026-05-05). This is a vendor's design choice, not proof of preference. [re-read] — [Microsoft Learn, DDUI](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui)
- The Luanti community library "flow" (UI described by the server) is a build function that returns a widget tree from state,
  keeps field values across redraws and hides form names. [re-read] — [flow README](https://github.com/luk3yx/minetest-flow)

### Inferences
- [inference] For UI described by a server and drawn by a client, a pure immediate mode does not fit (the client would need the
  script every frame). What immediate-mode fans like (linear code, no state to synchronise) can be had with "a function
  builds the whole tree from state; the system diffs it and keeps what the player typed, focused and scrolled".
- [inference] The objections to frameworks (setup, concepts to learn) argue for reactivity that is built in and invisible,
  not a library the creator has to adopt.

### Gaps
- No survey, adoption share or talk comparing the three models for game UI.
- Nothing found from players writing UI in Python for a game.

## 2. Markup files, code, or visual editors? What do modders use?

### Takeaway
Modding ecosystems mostly show creators calling builder functions or ready-made dialogs from their scripting language;
markup is used when it is the only way or when it resembles the web; visual tools serve non-programmers. Strong for "helper
libraries are heavily used", weak for any ranking of the three (download counts include automatic dependency installs).

### Cited Findings
- Minecraft Java (Modrinth downloads): Cloth Config 192.3 million and YetAnotherConfigLib 139.5 million (both configuration
  libraries; that they generate the settings screens from code is [recalled]), FancyMenu 71.9 million (customising menus),
  owo-lib 52.5 million (UI and config library), MidnightLib 32.2 million. For scale, Fabric API has 297.5 million. [read] — [Modrinth API](https://api.modrinth.com/v2/projects?ids=%5B%22cloth-config%22%2C%22yacl%22%2C%22fancymenu%22%2C%22owo-lib%22%2C%22midnightlib%22%2C%22fabric-api%22%5D)
- FancyMenu is used through an in-game drag-and-drop editor, mostly by modpack makers. [recalled] — [Modrinth](https://modrinth.com/mod/fancymenu)
- owo-ui lets a screen be written in code or in its own XML. [read] — [owo docs](https://docs.wispforest.io/owo/ui/)
- Minecraft server plugins, which can only drive inventory screens: InventoryFramework (513 stars) offers loading GUIs from XML
  to write less code; triumph-gui (464) and InvUI (433) are code libraries; sgui (158). [re-read] — [IF](https://github.com/stefvanschie/IF), [triumph-gui](https://github.com/TriumphTeam/triumph-gui), [InvUI](https://github.com/NichtStudioCode/InvUI), [sgui](https://github.com/Patbox/sgui)
- World of Warcraft addons, Jan 2015 (older), 9 people: 6 lean to Lua code, 1 prefers XML for large projects (templates), 2 no
  preference; complaints about XML are effort and poor debugging. [read] — [WoWInterface](https://wowinterface.com/forums/showthread.php?p=304746)
- FiveM (GTA multiplayer) servers: custom screens are commonly HTML with React or Svelte; quick menus, inputs and
  notifications come from the ox_lib library's ready-made calls. [secondary] — [guide](https://sammethot.github.io/learn-fivem/07-nui/02-react-nui/), [ox](https://github.com/overextended/ox)
- Hytale: server-controlled custom UI in its own ".ui" markup. [read] — [docs mirror](https://hytalemodding.dev/en/docs/official-documentation/custom-ui)
  The community answered with HyUI: a Java builder, an HTML/CSS-like syntax and a web UI builder (74,847 CurseForge
  downloads, last update 2026-07-03). [re-read for the README, read for downloads] — [HyUI](https://github.com/Elliesaur/HyUI), [CurseForge](https://curseforge.com/hytale/mods/hyui)
- Minecraft Bedrock: the JSON markup UI (resource packs) is documented as deprecated in favour of a hardcoded one that packs
  cannot modify, and the wiki calls manipulating it challenging. [read] — [Bedrock Wiki](https://wiki.bedrock.dev/json-ui/json-ui-intro)
  Creators petitioned and filed feedback posts against the change in 2026. [secondary] — [petition](https://www.change.org/p/minecraft-bedrock-stop-enforcing-the-ore-ui), [feedback post](https://feedback.minecraft.net/hc/en-us/community/posts/45318455325325-Please-back-to-JSON-UI)
- Bevy's most-reacted UI issue is "Editor-Ready UI" (221 reactions, 134 comments, since 2020, closed). [re-read] — [bevy#254](https://github.com/bevyengine/bevy/issues/254)

### Inferences
- [inference] Three entry levels seem to match observed behaviour: (1) one call for a message, choice or form; (2) a tree built
  in script or written as data with reusable templates; (3) later, a visual editor that reads and writes the same data.
  Level 1 is what most script authors would use most.
- [inference] A custom markup is accepted when it is the official path, but people soon wrap it (HyUI). Data-pack markup and
  script builders should be two spellings of one model, so nothing is learnt twice.
- [inference] The Bedrock backlash shows that taking away the ability to change built-in screens is resented far more than a
  clumsy format.

### Gaps
- No figure for how many creators in any ecosystem use visual editors rather than code.
- Nothing quantitative for Roblox's built-in visual editor, though it is the baseline there [recalled].
- Minecraft Java's data-pack "dialogs" (1.21.6) are a close analogue; no creator feedback on them was found. [secondary] — [release notes](https://www.minecraft.net/article/minecraft-java-edition-1-21-6)

## 3. Layout: flexbox/grid, anchors and offsets, or container nodes?

### Takeaway
Best-evidenced area. No approach is complaint-free: anchors and offsets cannot size a parent to its content; container nodes
make deep trees and fight animation; flexbox is where engines and libraries converge but has a learning curve. Mixing several
mechanisms on one node is a documented source of confusion.

### Cited Findings
- The three most-upvoted Godot proposals with the GUI label are all about layout: control origin (167 upvotes, open since
  2019), a maximum size (143, done), redesigning how sizing is presented (115, done). [re-read] — [#129](https://github.com/godotengine/godot-proposals/issues/129), [#1802](https://github.com/godotengine/godot-proposals/issues/1802), [#2841](https://github.com/godotengine/godot-proposals/issues/2841)
- In #2841 its author (user reduz, a Godot co-founder [recalled]) says users often complain that sizing is complex and
  confusing: three mechanisms (anchors, position/size, containers) are all shown at once although some override others.
  [re-read] — [#2841](https://github.com/godotengine/godot-proposals/issues/2841)
- Feb 2026 proposal (79 upvotes, open): anchors cannot make a parent account for its children's size; containers override
  anchoring completely. [re-read] — [#14222](https://github.com/godotengine/godot-proposals/issues/14222)
- Replies there: containers bloat trees, one HTML div does what takes about five nested containers, and margin or panel
  should be properties of any node (17 upvotes on that comment); another developer works around one of the cases in six of six
  real projects and says reorganising a UI while prototyping is a major cost. [re-read] — [#14222](https://github.com/godotengine/godot-proposals/issues/14222)
- Adding maximum sizes to Godot's bottom-up layout produced order-dependent behaviour; a July 2026 proposal rewrites it as an
  explicit multi-pass layout service. [re-read] — [#15248](https://github.com/godotengine/godot-proposals/issues/15248)
- Godot forum, April 2025, 10 people on "the UI system is too difficult": 4 agree, 3 disagree, 3 neither. [read] — [forum](https://forum.godotengine.org/t/the-ui-system-of-godot-is-too-difficult-to-use/107080)
  A July 2026 thread shows the same container and scaling confusion. [read] — [forum](https://forum.godotengine.org/t/confused-about-ui-containers-and-scaling/141747)
- Luanti (server-sent UI with absolute coordinates): the replacement requirements list flexbox/grid and breakpoints; the
  developer who later wrote the replacement dismisses the present absolute-positioning-with-containers model with distaste
  (2021). [re-read] — [luanti#6527](https://github.com/luanti-org/luanti/issues/6527)
  The "flow" library's first selling point is no manual positioning (rows and columns, labels grow for long translations). [re-read] — [flow](https://github.com/luk3yx/minetest-flow)
- Factorio's developers (2017, older) found that ad-hoc additions to their layout code caused random margins and that fixing
  one thing broke another; they rewrote it, added GUI tests and a debug view. [read] — [FFF-216](https://factorio.com/blog/post/fff-216)
- Unity, both directions (note: one forum regular, spiney199, is behind several pro-UI-Toolkit remarks in these notes and
  counts as one voice): that user calls the old anchor-based layout indecipherable (older) [read] — [thread](https://discussions.unity.com/t/state-of-ui-toolkit-runtime/943269);
  others find the old system far easier for beginners [read] — [thread](https://discussions.unity.com/t/what-is-your-main-ui-system-for-unity-development-and-why/1701518);
  one calls the flexbox-based system difficult [read] — [status thread](https://discussions.unity.com/t/ui-toolkit-development-status-and-next-milestones-november-2025/1698009)
- Unreal: one developer dislikes how anchor and weight resizing behaves and moved to a web view (Oct 2025). [read] — [Epic forum](https://forums.unrealengine.com/t/umg-vs-web-browser-widget-html-css-and-js-to-make-a-ui/2668224)
- Layout engines adopted widely: Yoga (flexbox) 18,974 stars; Taffy (block, flexbox, grid) 3,858 stars, powering Bevy, Slint
  and Zed's UI among others; Clay 18,521 stars. [re-read] — [Yoga](https://github.com/facebook/yoga), [Taffy](https://github.com/DioxusLabs/taffy), [Clay](https://github.com/nicbarker/clay)

### Inferences
- [inference] For outside creators: rows, columns and grid by default, with gap, padding, grow and minimum/maximum size on
  every node; anchoring only to place windows and HUD pieces on the screen; one mechanism decides any node's size.
- [inference] Use a known algorithm (the flexbox subset, for example through Taffy) and do not grow a home-made one: Factorio
  and Godot both report that piecemeal layout rules interact badly.
- [inference] The flexbox complaints are about concepts and defaults, so fewer properties with better names probably matter
  more than CSS fidelity.

### Gaps
- No controlled comparison or complaint count across the three families.
- No direct, substantial source saying flexbox is wrong for games; nothing on Roblox layout complaints.

## 4. Styling, themes, components, data binding: liked or resented?

### Takeaway
Medium-to-weak: creators want to re-skin and reuse; heavy styling machinery is met with indifference or confusion; data
binding is welcomed for live values and called overkill or cumbersome elsewhere.

### Cited Findings
- Roblox released a stylesheet system (beta May 2025, full January 2026, queries and transitions after). In the release thread
  about 5 comments praise it and 2 complain about it specifically (the style editor is unintuitive; a bug). [read] — [DevForum](https://devforum.roblox.com/t/full-release-ui-styling-is-officially-released/4275082)
- Godot: a better theme editor (66 upvotes, done) and a stable theming API definable from scripts (55, open). [re-read] — [#2505](https://github.com/godotengine/godot-proposals/issues/2505), [#4486](https://github.com/godotengine/godot-proposals/issues/4486)
- Luanti: one maintainer called a CSS-themeable, client-extensible new toolkit far too ambitious (14 upvotes); the issue author
  put theming low in priority but wanted the design to allow it (20 upvotes); a texture-pack-minded user was angry that the
  grey boxes cannot be re-skinned. [re-read] — [#6527](https://github.com/luanti-org/luanti/issues/6527)
- Unity UI Toolkit: stylesheets praised by one regular [read] — [thread](https://discussions.unity.com/t/state-of-ui-toolkit-runtime/943269); a missing pseudo-class forces a script workaround for another, and list data binding was found cumbersome by a third [read] — [status thread](https://discussions.unity.com/t/ui-toolkit-development-status-and-next-milestones-november-2025/1698009)
- Components: a Godot user says that putting an icon, a label and a description in one button comes up in every project and
  means breaking the node in a hacky way. [re-read] — [#14222](https://github.com/godotengine/godot-proposals/issues/14222)
- Factorio's own game has about 800 styles defined in Lua and 400 widget types (2020, older). [secondary] — [FFF-348](https://factorio.com/blog/post/fff-348)
- Data binding: Unreal's built-in bindings poll and a ViewModel plugin is advised instead [secondary] — [blog](https://miltoncandelero.github.io/unreal-viewmodel);
  an old forum view that MVVM is overkill for nearly all games [secondary, older] — [Epic forum](https://forums.unrealengine.com/t/ui-best-practices-mvvm-mvc/420801);
  Bedrock's new API makes observable binding its headline feature [re-read] — [DDUI](https://learn.microsoft.com/en-us/minecraft/creator/documents/scripting/intro-to-ddui)
- Look and feel (wiggling, animated text, shaders, particles) is the hardest part for the LogLog team (one team, older). [read] — [LogLog](https://loglog.games/blog/leaving-rust-gamedev/)

### Inferences
- [inference] Named styles plus a few design tokens (colours, spacing, fonts, nine-slice images) and fixed states (hover,
  pressed, focused, disabled), all replaceable by packs, likely give most of the value without a selector cascade.
- [inference] Make composition cheap: a button is a container that can hold anything and still behaves as a button.
- [inference] For a server-authoritative design, binding is best kept narrow: named values the server pushes, and an explicit
  list of values the client may write. It saves rebuilding screens and saves bandwidth.

### Gaps
- No numbers on whether creators use theme features at all. No strong first-hand praise or hatred of CSS cascading in games.

## 5. Iteration: hot reload, live preview, inspectors, error messages

### Takeaway
About ten independent sources value fast feedback or ways to see why a layout is wrong; none measures it. Complaints about
silent or hard-to-debug failure in modder-facing formats rest on only two sources (Hytale, World of Warcraft XML).

### Cited Findings
- owo-ui advertises XML reloading each time a screen opens in development, and an always-available inspector like browser
  developer tools. [read] — [owo docs](https://docs.wispforest.io/owo/ui/)
- "flow" ships a separate inspector mod. [re-read] — [flow](https://github.com/luk3yx/minetest-flow)
- Factorio left its GUI debug view in the game so modders could use it (2017, older). [read] — [FFF-216](https://factorio.com/blog/post/fff-216)
- Hytale: one bad property can make custom UI fail with a generic "failed to apply" error; a diagnostic mode gives clearer
  messages. [read] — [troubleshooting guide](https://www.thespike.gg/hytale/beginner-guides/hytale-failed-to-apply-customui-hud-commands-error-fix)
- One World of Warcraft addon author hates XML for its poor debugging (2015, older). [read] — [WoWInterface](https://wowinterface.com/forums/showthread.php?p=304746)
- Luanti requirement lists ask that errors such as typos be detectable and the server API validate submitted fields. [re-read] — [#6527](https://github.com/luanti-org/luanti/issues/6527)
- Unity's live reload rebuilds the whole UI, so state must be saved and restored. [secondary] — [Unity manual](https://docs.unity3d.com/Manual/ui-systems/ui-toolkit-live-reload.html)
- The LogLog team values hot reload for UI because it avoids re-creating game state, and named Unity's hot reload among reasons
  to go back (older). [read] — [LogLog](https://loglog.games/blog/leaving-rust-gamedev/)
- Four separate Hacker News commenters (2024 to 2026) name hot reload as what makes game or UI work pleasant (Godot widgets,
  asset-pipeline reload of Lua-driven UI, prototyping). [read] — [HN search](https://hn.algolia.com/?q=game+UI+hot+reload&type=comment)
- An Unreal developer comparing the native UI with a web view chose the web view after two days of tests (one voice). [read] — [Epic forum](https://forums.unrealengine.com/t/umg-vs-web-browser-widget-html-css-and-js-to-make-a-ui/2668224)

### Inferences
- [inference] Minimum set for outside creators: reload data packs and scripts into a running game keeping scroll, focus and
  typed text; an overlay showing each node's box, name, size rule and source file and line; errors that name file, line and
  property and suggest the correct spelling; a bad node draws as a visible placeholder and never breaks the whole screen or
  the connection.

### Gaps
- No measurement of how much any of these change creator success or retention.
- No report found of what error messages creators praise.

## 6. The most-hated chores

### Takeaway
No ranking exists. Recurring across engines: sizing across resolutions, gamepad/keyboard focus, text (fit, translation,
scripts), and animating things a layout controls. Medium evidence for the first two, thinner for localisation.

### Cited Findings
- Resolution and scaling: Godot's sizing redesign (above); automatic best-fit font size (75 upvotes, delivered 2026-08).
  [re-read] — [#7750](https://github.com/godotengine/godot-proposals/issues/7750)
  Luanti has a long run of GUI-scaling issues, one open since 2017. [re-read] — [#6296](https://github.com/luanti-org/luanti/issues/6296), [#5054](https://github.com/luanti-org/luanti/issues/5054)
- A server cannot know text size: "flow" notes that label size depends on the client's font, DPI, window and scaling. [re-read] — [flow](https://github.com/luk3yx/minetest-flow)
- Focus and gamepad: a Unity user reports focus being lost entirely (2023, older) [read] — [thread](https://discussions.unity.com/t/focus-and-navigation-support-is-suboptimal/936001);
  focus and event registration called hell (Dec 2025) [read] — [status thread](https://discussions.unity.com/t/ui-toolkit-development-status-and-next-milestones-november-2025/1698009);
  Godot accessibility incl. keyboard navigation (74 upvotes) and per-player focus (53), both open [re-read] — [#983](https://github.com/godotengine/godot-proposals/issues/983), [#4295](https://github.com/godotengine/godot-proposals/issues/4295);
  a solo developer says setting navigation per menu state took a long time [secondary] — [devlog](https://king-studio.itch.io/disavowed/devlog/447856/ui-controller-navigation)
- Text and localisation: Luanti's replacement discussion in 2026 turns on shaping, bidirectional text and line breaking, which
  narrows the choice of libraries. [re-read] — [#6527](https://github.com/luanti-org/luanti/issues/6527)
  Translations often run 20 to 35% longer than English (vendor and advice pages). [secondary] — [Transifex](https://www.transifex.com/?p=17790)
  Manual line breaks scale badly when localising (older). [secondary] — [Canabalt lessons](https://gamedeveloper.com/production/lessons-learned-from-localizing-canabalt)
- Animation: the author of the Godot proposal agrees with a commenter that animating children of containers is a common
  pain. [re-read] — [#14222](https://github.com/godotengine/godot-proposals/issues/14222)
  A 2026 forum reply points to a visual-only offset transform that containers do not overwrite. [read] — [forum](https://forum.godotengine.org/t/confused-about-ui-containers-and-scaling/141747)
- Live updates against typing (server-described UI): the "flow" README warns that on an update "players may lose text typed
  into fields that hasn't been sent to the server". [re-read] — [flow](https://github.com/luk3yx/minetest-flow)
- Input from clients must be distrusted: "flow" drops buttons and fields never shown to that client and out-of-range
  choices. [re-read] — [flow](https://github.com/luk3yx/minetest-flow)

### Inferences
- [inference] The engine should do these for creators by default: automatic focus order from the layout with an override,
  an initial focus, back/cancel behaviour, wrapping and shrink-to-fit, string keys instead of literal text, one scale
  setting owned by the client, and layout-independent animation offsets.
- [inference] Text size is known only on the client, so layout must run on the client and the server must never send pixel
  positions that assume a text width.
- [inference] Updates must patch nodes by stable identity so that a live value never resets a field being typed in.

### Gaps
- No developer survey or talk ranking these chores. Little first-hand material on localisation pain in game UI.
- Nothing found on UI latency complaints in server-authoritative games (for example Factorio multiplayer).

## 7. Revealed preference: what people build when the official system disappoints

### Takeaway
Strongest evidence of behaviour: creators add layout managers, ready-made dialogs and builders on top of server-described UI;
web-style layers appear repeatedly; React renderers for native engines stay small. Stars and downloads are crude.

### Cited Findings
Repository figures from the GitHub API on 2026-12-07 (stars; last push; latest release). [re-read]

| Project | What it is | Stars | Last push | Latest release |
|---|---|---|---|---|
| [mikke89/RmlUi](https://github.com/mikke89/RmlUi) | HTML/CSS-like UI for games | 4,706 | 2026-12-05 | 6.3 (2026-08-22) |
| [ultralight-ux/Ultralight](https://github.com/ultralight-ux/Ultralight) | small web renderer | 5,041 | 2024-04-22 | none on GitHub |
| [ReactUnity/core](https://github.com/ReactUnity/core) | React for Unity | 906 | 2026-12-03 | 0.27.2 (2026-12-02) |
| [Singtaa/OneJS](https://github.com/Singtaa/OneJS) | JS/React-style on UI Toolkit | 365 | 2026-12-08 | 3.9.19 (2026-11-18) |
| [ncsoft/React-UMG](https://github.com/ncsoft/React-UMG) | React for Unreal | 298 | 2022-12-20 | not checked |
| [ncsoft/Unreal.js](https://github.com/ncsoft/Unreal.js) | JavaScript in Unreal | 3,743 | 2023-07-20 | 2016 |
| [Tencent/puerts](https://github.com/Tencent/puerts) | TypeScript scripting (not UI only) | 6,276 | 2026-12-03 | Unity 3.0.5 (2026-12-03) |
| [dphfox/Fusion](https://github.com/dphfox/Fusion) | reactive UI for Roblox | 833 | 2026-02-02 | 0.3-beta (2024-08-30) |
| [jsdotlua/react-lua](https://github.com/jsdotlua/react-lua) | React port to Lua | 587 | 2025-05-23 | 17.2.1 (2024-12-04) |
| [centau/vide](https://github.com/centau/vide) | reactive UI for Roblox | 375 | 2026-10-26 | none on GitHub |
| [Roblox/roact](https://github.com/Roblox/roact) | older React-like, archived | 623 | 2023-12-13 | 1.4.4 (2022) |
| [Elliesaur/HyUI](https://github.com/Elliesaur/HyUI) | builder and HTML-like layer for Hytale | 77 | 2026-07-03 | none on GitHub |
| [luk3yx/minetest-flow](https://github.com/luk3yx/minetest-flow) | layout manager over Luanti formspecs | 8 | 2026-10-27 | not checked |

- Roblox, npm downloads 2026-11-07 to 12-06 (only the TypeScript-to-Luau users, so a skewed slice): react 17,179, vide 10,221,
  roact 2,090, fusion 513. This disagrees with the star order, where Fusion leads. [read] — [react](https://api.npmjs.org/downloads/point/last-month/@rbxts/react), [vide](https://api.npmjs.org/downloads/point/last-month/@rbxts/vide), [fusion](https://api.npmjs.org/downloads/point/last-month/@rbxts/fusion)
- Bevy: the opt-in bevy_egui crate has 3.16 million downloads (652,000 recent) against 8.54 million (2.07 million recent) for
  the built-in bevy_ui, which comes by default with the engine. [read] — [bevy_egui](https://crates.io/crates/bevy_egui), [bevy_ui](https://crates.io/crates/bevy_ui)
- Factorio's utility library flib, which includes GUI helpers: 1,089,862 mod portal downloads (many as a dependency). [read] — [mod portal](https://mods.factorio.com/mod/flib)
- Luanti "flow": 29,487 downloads. [read] — [ContentDB](https://content.luanti.org/packages/luk3yx/flow/)
- Luanti's official replacement for its string-based formspecs has been wanted since 2017 (29 upvotes, 190 comments, open). A
  large rewrite pull request, in review from January 2024 with 86 comments, was closed unmerged on 2026-01-25 and labelled as
  needing someone to adopt it. [re-read] — [#6527](https://github.com/luanti-org/luanti/issues/6527), [#14263](https://github.com/luanti-org/luanti/pull/14263)
- Luanti's maintainers decided against HTML/CSS: too heavy (a browser engine), and a poor fit for game widgets such as
  inventory lists without client scripting. [re-read] — [#6527](https://github.com/luanti-org/luanti/issues/6527)
- Where a Minecraft server cannot describe UI, creators fake it: a font of negative-width spaces (349 stars) used to move text
  and pictures to exact places (its use for custom screens is [recalled]), a server-side HUD plugin (270), and the
  inventory GUI libraries in section 2. [re-read] — [NegativeSpaceFont](https://github.com/AmberWat/NegativeSpaceFont), [BetterHud](https://github.com/toxicity188/BetterHud)
- Hytale's own studio reports that its old engine had three UI frameworks (CoherentUI, NoesisGUI, a custom one) and is
  consolidating on NoesisGUI (2025-11-26). [read] — [CurseForge FAQ](https://blog.curseforge.com/hytale-faq-answered-by-simon-and-slikey-from-hypixel-studios/)
  A May 2026 Q&A reportedly said the current ".ui" system gets no further documentation until after that change. [secondary] — [Q&A (the page returned 404 when fetched)](https://hytalemodding.dev/en/docs/qna/26-05-2026)

### Inferences
- [inference] What gets built on top tells what the base lacked: automatic layout, one-call dialogs, kept input state,
  inspectors, and escape from raw strings. Build these into the base.
- [inference] A server-sent UI format becomes very hard to replace once mods depend on it (Luanti: nine years; Bedrock: a
  painful break). Version the format from the first release, send structured data and not a hand-parsed string, and keep
  unknown nodes harmless.
- [inference] React itself is not what native-engine developers flock to; its component and state ideas travel better than the
  runtime.

### Gaps
- No usage figures for RmlUi, NoesisGUI or Gameface in shipped games or by modders; no first-hand RmlUi devlog found.
- Roblox package-manager (Wally) download counts were not obtained.

## 8. Which systems are named as good examples to copy?

### Takeaway
No consensus and no list with votes. Nominations are scattered and each rests on a handful of voices; the reasons repeat
(familiar web ideas, automatic layout, inspectors) more than any one product does.

### Cited Findings
- Web ideas (flexbox/grid, a styled box that can do many jobs): Luanti's requirement list and a later commenter on the rewrite;
  a Godot user comparing container nesting with one div. Counter-view: full HTML/CSS is too heavy and ill-suited. [re-read] — [#6527](https://github.com/luanti-org/luanti/issues/6527), [#14263](https://github.com/luanti-org/luanti/pull/14263), [#14222](https://github.com/godotengine/godot-proposals/issues/14222)
- Flutter and GTK style trees of rows and columns: the stated inspiration of "flow" (one author). [re-read] — [flow](https://github.com/luk3yx/minetest-flow)
- Browser developer tools as the model for a UI inspector: owo-ui. [read] — [owo docs](https://docs.wispforest.io/owo/ui/)
- NoesisGUI (WPF/XAML): praised by 3 people including a Unity staff member (2022 to 2023, older), one of whom shipped several
  titles with it. [read] — [thread](https://discussions.unity.com/t/thoughts-on-noesis-gui/892365)
- Godot: its founder calls it very powerful once understood [re-read] — [#2841](https://github.com/godotengine/godot-proposals/issues/2841); a Unity user prefers its flow containers (older) [read] — [thread](https://discussions.unity.com/t/state-of-ui-toolkit-runtime/943269). Against this, section 3's confusion reports.
- Unreal's SizeBox is cited as the model for a Godot size-limiting container (one proposal, 67 upvotes). [re-read] — [#8333](https://github.com/godotengine/godot-proposals/issues/8333)
- Dear ImGui for debug and tool UI: see section 1; that is the recurring recommendation, and not for player screens. [read] — [HN](https://news.ycombinator.com/item?id=48569205)

### Inferences
- [inference] Copy parts, not a product: flexbox's box model with fewer properties; Flutter/"flow" style building in code;
  browser-style inspection; Bedrock DDUI's observable values for server-driven live updates; Factorio's habit of shipping its
  own debug view and tests. Confidence: moderate for the first and third, lower for the rest.

### Gaps
- No source with many voices praising a particular game's modding UI system. Factorio's GUI is often admired [recalled], but no
  first-hand modder praise of its API was found; the one complaint found (small and rigid API) is old. [secondary] — [issue](https://www.github.com/Afforess/Factorio-Stdlib/issues/13)
- Not researched for lack of material or budget: Defold, Source's Panorama, Scaleform, Garry's Mod Derma, first-hand Gameface
  experience.
