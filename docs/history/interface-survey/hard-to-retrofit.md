# Hard-to-retrofit parts of a game UI system, with the focus on server-described UI (as of December 2026)

Research date: 2026-12-07. 24 web searches used. Nothing here is legal advice.

Tags:
- **[re-read]** the fetch returned the page's own text and I read it directly (only some Microsoft Learn pages did).
- **[read]** through a fetch summary of the page; I did not see the whole page.
- **[secondary]** from a search-result summary (page not opened) or a third party's account of a primary source.
- **[inference]** my reasoning. **[recalled]** from training, not checked online.
- "(old)" marks material that predates roughly 2024 or describes superseded systems.

Lists of what to decide at the start sit under each question's Inferences.

## 1. Text: Unicode, shaping, bidirectional text, fallback, emoji, font technology, IME

### Takeaway
Glyph coverage is cheap to add later; the assumptions that are expensive to remove are one character per 8 px cell, byte or code point cursor positions, hard-coded left and right, and key handling with no notion of text composition. Put those behind interfaces now, even if shaping, bidi and CJK come much later.

### Cited Findings

Rust text stack
- [read] cosmic-text lists HarfRust shaping, right-to-left and bidirectional layout and selection, locale-aware font fallback per line and per character, swash rasterisation with colour emoji and hinting, and text editing. It loads system fonts (through fontdb) as well as supplied ones. Copy/paste and ellipsis were still unchecked. — [README](https://raw.githubusercontent.com/pop-os/cosmic-text/main/README.md)
- [secondary] Latest indexed versions: cosmic-text 0.19.0 and Parley 0.11.1. Parley builds on Fontique (fallback), HarfRust (shaping), Skrifa and ICU4X. — [cosmic-text](https://docs.rs/crate/cosmic-text/latest), [Parley](https://docs.rs/crate/parley/latest)

Coverage and pixel fonts
- [read] GNU Unifont 18.0.02 (November 2026) has a glyph for every printable code point of the Basic Multilingual Plane and partial coverage of the supplementary plane. Cells are monochrome, 8 or 16 wide by 16 tall. It stores one glyph per code point, so Arabic and Indic scripts render badly and it is a last resort for them. Licence: OFL 1.1, or GPL 2+ with the font embedding exception. — [Unifoundry](https://unifoundry.com/unifont/)
- [read] Minecraft Java falls back to Unifont for characters its own pixel font lacks. — [Font](https://minecraft.wiki/w/Font)
- [read] A Minecraft font is data: a list of providers (`bitmap`, `space`, `ttf`, `unihex`, `reference`), each filterable by the player options `uniform` and `jp` (Japanese glyph variants). Bitmap glyphs are limited to 256x256. Text components name a font by namespaced id. — [Font definition](https://minecraft.wiki/w/Font_definition), [Text component format](https://minecraft.wiki/w/Text_component_format)
- [secondary] Open pixel CJK fonts: Ark Pixel (10, 12, 16 px, OFL 1.1) says it still lacks many Chinese characters; Fusion Pixel (8, 10, 12 px, OFL) fills gaps by merging fonts. Neither is confirmed complete. — [Ark Pixel README](https://cdn.jsdelivr.net/gh/takwolf/ark-pixel-font@master/README.md)
- [read] Multi-channel signed distance fields keep sharp corners far better than single-channel ones, but need a median-of-three shader, linear (not sRGB) sampling and a screen pixel range of at least 1 (anti-aliasing is likely to fail below 2). — [msdfgen](https://raw.githubusercontent.com/Chlumsky/msdfgen/master/README.md)

Unicode rules that shape APIs
- [read] Grapheme clusters are the default unit for selection, arrow-key movement and forward delete; backspace may delete by code point. Emoji joiner sequences are never split. — [UAX #29](https://www.unicode.org/reports/tr29/)
- [read] An unsupported emoji joiner sequence is shown as its separate emoji. Colour emoji keep their colour when text colour changes. — [UTS #51](https://www.unicode.org/reports/tr51/)
- [read] CJK ideographs and kana can normally break between any two characters; South East Asian scripts such as Thai need morphological analysis to find breaks. — [UAX #14](https://www.unicode.org/reports/tr14/)
- [read] For code editors: offer to make invisible characters visible, mark explicit bidirectional controls prominently without changing their effect, and do not simply forbid them. They can be used to fool a code reviewer. — [UTS #55](https://www.unicode.org/reports/tr55/)
- [read] Hytale Update 6 (August 2026) fixed commands, game modes and platform names being misread on servers running in languages such as Turkish (locale-dependent text handling). — [patch notes mirror](https://www.bisecthosting.com/blog/hytale-update-6-patch-notes-highlights-more)

IME
- [read] winit 0.30: IME events arrive only after `set_ime_allowed`; `Preedit` carries the composing string and a byte-indexed cursor range; `Commit` inserts; the application places the candidate box with `set_ime_cursor_area`. Marked unsupported on iOS, Android and Web. — [event.rs](https://raw.githubusercontent.com/rust-windowing/winit/v0.30.x/src/event.rs)
- [re-read] (old, Windows XP era) Full-screen games may have to draw the composition, candidate and reading windows themselves. Korean IMEs compose directly in the edit box, unlike Chinese and Japanese ones. — [Microsoft](https://learn.microsoft.com/en-us/windows/win32/dxtecharts/using-an-input-method-editor-in-a-game)
- [secondary] (old) LÖVE reports that key press events do not fire while a CJK input method is active, so game bindings and text input interact. — [love2d #2031](https://github.com/love2d/love/issues/2031)

Retrofit cost
- [secondary] A localisation vendor calls late Arabic support a classic source of expensive UI rework when the game assumed one writing direction. — [Alconost](https://alconost.com/en/blog/hardest-languages-game-localization)
- [secondary] Ubisoft's XDefiant team found the interface unintuitive for Arabic speakers during Arabic work; their engine gained automatic right-to-left alignment. No cost figure. — [Ubisoft](https://winnipeg.ubisoft.com/?p=171607)

### Inferences
Cost to retrofit (my judgement, medium confidence; no measured figures found):

| Feature | Cost later | What makes it cheap or dear |
|---|---|---|
| More glyphs, fallback chain | Low | Cheap if text never assumes a fixed cell and the atlas can grow |
| Emoji pictures | Low to medium | Needs grapheme-aware layout and colour glyphs that ignore tint |
| CJK display | Medium | Line height, line breaking, atlas size |
| IME composition | Medium to high | Dear if the editor has no "uncommitted text" state and keys go straight to bindings |
| Complex shaping | High | Dear if rendering is a per-code-point glyph lookup |
| Bidirectional text and mirrored layout | High | Touches cursor movement, selection, hit testing and every left/right in the layout format |

Decide at the start:
- [inference] One text interface: (string, language tag, style, width) to positioned glyphs, line breaks and hit testing. Its first body can be the 8x8 loop.
- [inference] Only the client measures text. The server, data packs and saved books never depend on line counts or pixel widths (they differ by font, language and scale).
- [inference] The layout format says start/end, not left/right.
- [inference] The editor stores UTF-8, moves by grapheme cluster, and holds composition text as a separate span. Input routing has an explicit text-entry mode that suppresses game bindings.
- [inference] Ship the fonts and never fall back to system fonts: pixel-exact tests on two operating systems depend on identical font bytes. With the same bytes, a pure-Rust shaper and CPU rasteriser should give identical output (not tested).
- [inference] Make the glyph atlas dynamic or paged: 65,536 glyphs of 16x16 are 16.8 million texels, a full 4096x4096 texture.
- [inference] Carry a language tag with text so Japanese and Chinese forms of the same code point can differ.
- [inference] Recommendation (medium confidence): nearest-sampled bitmap atlases at integer scale, not SDF. Distance fields solve smooth scaling to arbitrary sizes, which a pixel look does not want, and they add GPU-dependent filtering to pixel-exact tests.
- [inference] An 8 px cell cannot carry most CJK legibly. Mixing 8 px Latin with 10, 12 or 16 px CJK mixes pixel densities or line heights, so line height must come from the font. [recalled] Misaki is an 8x8 Japanese font and shows the limit.
- [inference] For the code editor: show bidi controls and invisible characters from the first Unicode version. Compare identifiers with locale-independent rules.

### Gaps
- No developer postmortem with a measured retrofit cost.
- Not checked: whether Parley draws colour emoji or loads system fonts by default; IME behaviour on Linux (X11, Wayland); newer winit IME API than 0.30; candidate windows over exclusive full screen on current Windows.

## 2. Localisation of server-described UI

### Takeaway
Established games send a key plus arguments (and ideally a fallback) and let the viewer's client resolve it. The traps are unbounded nesting, leaking client-resolved text back to the server, and replays that lack the language files they need.

### Cited Findings

How games do it
- [read] Minecraft text components: `translate` (key), `with` (argument components, slots like `%s` and `%3$s`), `fallback` (used when the key is unknown, otherwise the key is shown). Missing arguments render empty. A `keybind` component shows the viewer's own binding. `score`, `selector` and `nbt` components must be resolved by the server and are static snapshots. — [Text component format](https://minecraft.wiki/w/Text_component_format)
- [read] That format has broken compatibility several times: storage moved to NBT and fields were renamed in 1.21.5 (`clickEvent` to `click_event`); some previously ignored errors became hard errors. — [same page](https://minecraft.wiki/w/Text_component_format)
- [read] Hytale UI markup accepts a translation key anywhere a string is allowed (`%ui.general.cancel;`), converted to a string when the element is instantiated. — [Hytale docs mirror](https://hytalemodding.dev/en/docs/official-documentation/custom-ui/markup)
- [read] Community server docs describe Hytale's wire message as `rawText`, `messageId`, `params` (primitives), `messageParams` (nested messages), `color`, `link`, style flags and `children`. — [HytaleServerDocs](https://github.com/HyperSystemsDev/HytaleServerDocs) (the messaging page, number 06, in its architecture folder)
- [secondary] Community docs say Hytale clients resolve keys by player language, while the server also resolves some (for example console output). — [docs site](https://hytale-docs-mcp.craftserve.com/translations)
- [read] Hytale Update 6 fixed names showing as raw text after server restarts, and one mistake in translation files blanking every name. — [patch notes mirror](https://www.bisecthosting.com/blog/hytale-update-6-patch-notes-highlights-more)
- [read] Luanti translates on the client. Arguments are literal and are not translated; plurals work only with `.po`/`.mo` files, not `.tr`. A server that needs the translated text must resolve it itself with `get_translated_string` and the player's language code. — [Luanti translations](https://api.luanti.org/translations/)
- [read] Factorio's `LocalisedString` is a key plus parameters, nestable, capped at 20 levels and 20 parameters. A `?` key selects the first parameter whose template exists (a fallback chain). — [Factorio API](https://lua-api.factorio.com/latest/concepts/LocalisedString.html)
- [read] Factorio mod code that needs a translated result requests it per player and receives it later in an event; for an offline player it happens at next connect. — [LuaPlayer](https://lua-api.factorio.com/latest/classes/LuaPlayer.html)

Message formats
- [read] Unicode MessageFormat 2.0 is a stable, recommended part of CLDR; some default functions and `u:` options are still draft. — [working group README](https://raw.githubusercontent.com/unicode-org/message-format-wg/main/README.md)
- [secondary] It became stable in CLDR 47 (March 2025), integrated in ICU 77; the ICU4J and ICU4C implementations were described as technology previews. — [Unicode blog](https://blog.unicode.org/2025/03/unicode-cldr-47-release-messageformat-2.html), [ICU guide](https://unicode-org.github.io/icu/userguide/format_parse/messages/mf2.html)
- [read] MF2: formatting errors are not fatal (the placeholder gets a fallback value), and single-string output applies bidi isolation by default, inserting Unicode isolate controls. — [formatting spec](https://raw.githubusercontent.com/unicode-org/message-format-wg/main/spec/formatting.md)
- [read] Fluent degrades on errors instead of producing an empty string, isolates inserted values with bidi controls, lets messages reference messages, and gives a message attributes besides its value (useful for UI elements). — [Fluent vs ICU](https://github.com/projectfluent/fluent/wiki/Fluent-and-ICU-MessageFormat)
- [read] fluent-rs ships `fluent-bundle`, `fluent-fallback`, `fluent-syntax` and `fluent-pseudo` (pseudolocalisation). — [fluent-rs](https://raw.githubusercontent.com/projectfluent/fluent-rs/main/README.md)

Abuse of client-side resolution
- [secondary] Minecraft servers can put mod-specific translation or keybind keys on a sign or in the anvil rename slot; the client resolves them and sends the text back, revealing installed mods. Mitigation mods stop resolving such keys there. — [ModDetectionPreventer](https://github.com/ModLabsCC/ModDetectionPreventer)
- [read] Nested `with` arguments widen that leak. — [Meteor issue 5864](https://github.com/MeteorDevelopment/meteor-client/issues/5864)
- [secondary] Recursively expanding translatable components are a known denial-of-service class. — [CrashExploitFixer](https://modrinth.com/mod/crashexploitfixer)

Replays
- [read] ReplayMod's archive has `resourcepack/index.json` and `resourcepack/%s.zip` entries beside the packet recording: recordings carry the server's packs. — [ReplayStudio source](https://raw.githubusercontent.com/ReplayMod/ReplayStudio/master/src/main/java/com/replaymod/replaystudio/replay/AbstractReplayFile.java)

### Inferences
Decide at the start:
- [inference] The protocol's text type is a bounded tree, not a `String`: literal, key (namespaced id + named, typed arguments + fallback), input-action reference, concatenation. Typed arguments (integer, id, player name, nested text) let the client format numbers and plurals.
- [inference] Anything saved (signs, item names, notes made from templates) stores key and arguments, never resolved text. Player-typed text stays literal and is never interpreted as a key or markup.
- [inference] Keys are namespaced like other ids; each pack carries its own language files; define override order, missing-key behaviour and a per-file failure rule (one bad line must not blank everything).
- [inference] Bound depth, argument count and the **expanded** length, not only the encoded size.
- [inference] The client never sends resolved or rendered text back to the server.
- [inference] Pack message files are a file format, so choose the syntax before third parties write them. Opinion (medium-low confidence): Fluent fits a Rust client today; use named arguments from day one whatever the syntax. I did not verify any Rust MF2 implementation.
- [inference] Even the 8x8 renderer must treat bidi isolate characters as zero width, because both formats insert them.
- [inference] Replays: record keys and arguments so a viewer reads in their own language; embed or content-address the packs' language files and images. Input-action references will show the viewer's keys, not the recorder's: decide whether that is wanted.
- [inference] The simulation and server logic never branch on translated text. Searching or sorting by display name is client work.
- [recalled] In Minecraft, translations ship in resource packs, not data packs; the `fallback` field arrived in 1.19.4.

### Gaps
- No official documentation of Hytale's wire format.
- No official Mojang position on the translation-key leak.
- No source on how any game localises UI in replays, beyond ReplayMod storing packs.
- ICU4X support for MF2 not found.

## 3. Input: focus navigation, gamepad, remapping, touch

### Takeaway
Focus order, device-independent actions and action-named prompts belong in the UI tree format from the first version. Hover-only information, drag-only operations and prompts with literal key names are what cost the most to undo once packs exist.

### Cited Findings
- [re-read] Xbox guideline 112: UI fully navigable by keyboard and by controller digital input alone; logical focus order that follows the visual layout and updates when scaling changes the layout; one-dimensional menus loop, grids do not; anything focusable can be left with the same input; consistent back action; accessibility settings reachable from first launch. — [XAG 112](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/112) (page marked archived; current docs on docs.xbox.com)
- [re-read] Xbox guideline 107: remap all controls in the game, including Esc; prompts show the remapped input; no required simultaneous presses or long holds; activate on release; alternatives to path and multi-finger gestures; suggested touch targets at least 15 mm on phones and 24 mm on tablets, resizable and movable. — [XAG 107](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/107)
- [read] Game Accessibility Guidelines put control remapping, and reaching all UI with the same input method as gameplay, in the basic level. — [full list](https://gameaccessibilityguidelines.com/full-list/)
- [read] Godot: four directional focus neighbours plus next/previous; the engine guesses when unset; initial focus must be grabbed in code or keyboard and controller do nothing; focus modes none, click, all. — [GUI navigation](https://raw.githubusercontent.com/godotengine/godot-docs/master/tutorials/ui/gui_navigation.rst)
- [read] Luanti's server forms have `set_focus`; on a resend of the same form it is not reapplied unless forced, so the player's focus survives. — [formspec](https://api.luanti.org/formspec/)
- [read] Steam Input: the game receives named actions, not buttons; action sets plus layers; internal action names are separate from localisable labels; the game queries bindings to draw glyphs. — [concepts](https://partner.steamgames.com/doc/features/steam_controller/concepts)
- [read] Steam Deck Verified: default controller setup reaches all content; glyphs match the active input; text entry must open the on-screen keyboard or work with a controller; launchers must comply too. — [compatibility](https://partner.steamgames.com/doc/steamdeck/compat)
- [read] Hytale needed numerous fixes in Update 6 to make server-list filter, search and detail panels fully controller-navigable. — [patch notes mirror](https://www.bisecthosting.com/blog/hytale-update-6-patch-notes-highlights-more)

### Inferences
Decide at the start:
- [inference] Every interactive element has a stable id; containers (row, column, grid, list) define navigation so pack authors do not wire neighbours by hand; each screen names a default focus and a cancel behaviour.
- [inference] Events to the server are semantic (activate, change value, submit, cancel), never mouse coordinates or buttons.
- [inference] No hover-only content and no drag-only operation: tooltips open on focus, and an inventory move can be done as two activations.
- [inference] Server text references input actions by namespaced id; the client draws the key or glyph.
- [inference] Bindings are action id to a list of (device, control). Reserve some inputs (close, accessibility, chat) that server UI cannot capture.
- [inference] Text entry goes through one abstraction that can later open an on-screen keyboard.
- [recalled] winit does not deliver gamepad input; Rust projects commonly add gilrs.

### Gaps
- Touch was covered only by the Xbox guideline; no research on touch layouts for server UI.
- No source comparing the cost of adding focus navigation late.

## 4. Accessibility and legal duties

### Takeaway
What must be in the format early is semantics (role, label, state, alternative text, theme colours, relative sizes). In law, in-game text chat is the likely trigger: the US CVAA applies to it, and the EU Accessibility Act may, with an exemption for microenterprises and an uncertain exception for minor ancillary features.

### Cited Findings

Guidelines
- [re-read] Xbox 101: minimum default text height 26 px at 1080p on console, 18 px at 1080p on PC/VR, 18 px at 100 DPI on mobile scaling linearly; resizable to 200% without losing content and without two-direction scrolling; at least one sans-serif and a non-stylised option; fonts complete for supported languages; for text blocks, line width at most 80 characters (40 CJK) and line spacing 1.5 unless configurable. — [XAG 101](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/101)
- [re-read] Xbox 102: contrast 4.5:1 standard text, 3:1 large and inactive text, a high-contrast mode at 7:1; keep text out of images; let players configure colours; follow the platform contrast setting. — [XAG 102](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/102)
- [read] Xbox 106: narrate core UI including incoming chat, toasts and errors; order is name, role, value or state, position, how to interact; name and role must be programmatically available; prefer the platform screen reader. — [XAG 106](https://docs.xbox.com/build/game-principles/accessibility/xag-deep-dives/xag-106-screen-narration)
- [read] Game Accessibility Guidelines: basic includes readable default size, high contrast, no information by colour alone; intermediate includes resizable interfaces and text/voice chat alternatives; adjustable font size and screen reader support for menus are advanced. — [full list](https://gameaccessibilityguidelines.com/full-list/)
- [read] AccessKit: a tree of nodes with integer ids, pushed once then updated incrementally; needs stable ids; adapters for Windows, macOS, Linux (AT-SPI), Android and iOS, web only planned; winit adapter recommended; single- and multi-line text input supported; rich text and hypertext not yet. — [AccessKit](https://github.com/AccessKit/accesskit)
- [secondary] Bevy has had AccessKit built in since 0.10; Godot added AccessKit screen reader support in the 4.5 cycle. — [Godot PR](https://github.com/godotengine/godot/pull/76829), [bevy_a11y](https://docs.rs/crate/bevy_a11y/0.18.0/source/src/lib.rs)

EU: European Accessibility Act (Directive 2019/882)
- [read] Applies to listed services provided to consumers after 28 June 2025, including electronic communications services and e-commerce. Microenterprises providing services are exempt. A transitional period to 28 June 2030 covers providers still using products lawfully used before. — [EUR-Lex](https://eur-lex.europa.eu/legal-content/EN/TXT/HTML/?uri=CELEX:32019L0882)
- [read] Electronic communications services must provide real-time text in addition to voice, and total conversation where there is also video. Real-time text is text sent so that it is perceived as continuous, character by character (Art. 3(14), Annex I IV). — [same](https://eur-lex.europa.eu/legal-content/EN/TXT/HTML/?uri=CELEX:32019L0882)
- [read] The communications code that supplies the definition excludes features that are minor and purely ancillary, names as a possible case "a communication channel in online games", says the exception is read narrowly, and makes it depend on the feature itself. — [Directive 2018/1972, recital 17](https://eur-lex.europa.eu/legal-content/EN/TXT/HTML/?uri=CELEX:32018L1972)
- [read] IGDA Game Accessibility SIG (self-described lay reading): games in general are not covered; player chat used to a reasonable extent can be; voice chat then requires text chat; microenterprise means fewer than 10 staff and turnover or balance sheet under EUR 2 million. — [IGDA GASIG](https://igda-gasig.org/what-and-why/demystifying-eaa-gpsr/)
- [secondary] Bird & Bird (2026): games are not themselves a covered category; in-game chat may qualify only if more than minor and ancillary. The page refused my fetch. — [article](https://www.twobirds.com/en/insights/2026/the-impact-of-the-european-accessibility-act-on-online-gaming-and-gaming-devices)

US: CVAA
- [read] The game software waiver ended 31 December 2018. Duty covers the communication feature and any UI or information needed to reach and operate it; the test is what is achievable with reasonable effort and expense; records, consultation with disabled people and annual certification by 1 April are required. Menu-selected messages count as text chat; icon-only emotes do not. — [IGDA GASIG](https://igda-gasig.org/what-and-why/demystifying-cvaa/)
- [read] Performance objectives include input and controls that are locatable, identifiable and operable, and visual information available in at least one auditory form. — [47 CFR 14.21](https://www.law.cornell.edu/cfr/text/47/14.21)
- [secondary] FCC guidance: games' voice and text chat must be accessible and usable. fcc.gov refused my fetch. — [FCC guide](https://www.fcc.gov/consumers/guides/accessibility-communications-video-games)
- [read] November 2026: the FCC proposed revising its accessibility rules (Parts 6, 7, 14) and asked what drove progress in cross-platform gaming; comments due 30 and 60 days after Federal Register publication, which had not happened when the article was written. — [DWT](https://www.dwt.com/blogs/broadband-advisor/2026/11/fcc-proposes-accessibility-rule-changes-cvaa-nprm)

### Inferences
Decide at the start:
- [inference] The server UI schema carries role, accessible label (a text key), value and state, and alternative text for pictures. Colours are theme tokens (or can always be overridden by a high-contrast theme), sizes are relative, and text is not baked into images. These are dear to add later because every third-party pack must be revised.
- [inference] With stable element ids the AccessKit tree can be derived from the same tree. A pixel-drawn UI exposes nothing to screen readers without it.
- [inference] Text size arithmetic for an 8 px cell: 2x = 16 px misses the 18 px PC minimum; 3x = 24 px passes PC but misses console (26 px, so 4x); 200% of the PC minimum is 36 px, so 5x = 40 px, where a 1920 px wide screen holds 48 columns. Layout must reflow and scroll in one direction.
- [inference] Text chat distributed in the US would likely bring the chat and the menus leading to it under CVAA, narration included. Whether a developer, a server operator or both counts as the provider for community-run servers is unresolved here.
- [inference] If voice chat is ever added, EU real-time text is a protocol shape (partial messages as typed), not a UI option. Leave room in the chat message design.
- [inference] Small developers may fall under the EU microenterprise exemption; this is not legal advice and national laws may differ.

### Gaps
- National implementations, penalties and the harmonised standard ([recalled] EN 301 549) not researched.
- No authoritative statement on non-commercial or open-source games, or self-hosted servers, under either law.
- IGDA mentions a later 2027 enforcement date for some countries that I could not corroborate.
- UK and other jurisdictions not covered.

## 5. Resolution and DPI scaling for a pixel-art look

### Takeaway
Lay out in virtual UI pixels with an integer factor to physical pixels, treat the virtual screen size as variable, and keep text size adjustable separately from overall UI scale if possible.

### Cited Findings
- [read] (old, winit 0.29 docs) Scale factors are floating point; Windows offers set values such as 1.25 and 1.5; X11 derives it from an environment variable, `Xft.dpi` or monitor dimensions; Wayland compositors suggest it per window; winit sends `ScaleFactorChanged`. — [dpi.rs](https://raw.githubusercontent.com/rust-windowing/winit/v0.29.x/src/dpi.rs)
- [read] Godot: integer scale mode rounds the factor down to avoid pixel-art distortion; `viewport` stretch is advised for pixel art, canvas-item stretch if sub-pixel motion or high-resolution 3D matters; projects are DPI-aware by default; the default theme scale is read only at startup; a player-facing scale setting is suggested. — [multiple resolutions](https://raw.githubusercontent.com/godotengine/godot-docs/master/tutorials/rendering/multiple_resolutions.rst)
- [read] Steam Deck: smallest character at least 9 px tall at 1280x800. — [compatibility](https://partner.steamgames.com/doc/steamdeck/compat)
- Minimum text sizes in the Xbox guideline: see section 4.

### Inferences
Decide at the start:
- [inference] Physical factor = an integer chosen from window size, OS scale and player preference. Never apply a raw 1.25 to pixel art (uneven pixel columns).
- [inference] State a minimum virtual canvas every screen must fit or scroll within (1920x1080 at 3x is 640x360; 1280x800 at 2x is 640x400). Pack authors need this number.
- [inference] Server UI describes flow, anchors and relative sizes, never physical pixels or absolute positions. [read] Luanti added a second coordinate system (`real_coordinates`, default from `formspec_version` 2), which suggests absolute layout semantics are a breaking change to fix. — [formspec](https://api.luanti.org/formspec/)
- [inference] A single global scale makes accessibility text scaling zoom everything and overflow. A separate text scale is better, but an 8 px font only steps in whole multiples; larger native sizes (12, 16) give finer steps.
- [inference] Images are referenced by id with a declared pixel density so higher-resolution variants can be added.
- [inference] Screenshot tests pin scale, locale and font set.

### Gaps
- Windows per-monitor DPI behaviour and the Wayland fractional-scale protocol were not researched.
- No primary source on filtering techniques for non-integer pixel-art scaling.

## 6. Security of server-sent UI

### Takeaway
Server descriptions, pack assets and recordings are hostile input. Decide early which asset formats are accepted at all (fonts above all), make limits part of the format, let external effects happen only through client-drawn, user-initiated actions, and reserve pixels and keys a server cannot imitate or capture.

### Cited Findings

Decoders
- [read] Minecraft2Shell (public proof of concept 22 November 2026): a crafted TrueType font in a resource pack, including one pushed by a server, causes an out-of-bounds write in FreeType's hinting code when text is drawn, giving code execution. Shown against 26.3 with FreeType 2.14.3; the vulnerable path shipped since 24w03a (1.20.5); older versions used stb_truetype and are not affected; fixed in FreeType 2.15.0. — [Cyber Kendra](https://www.cyberkendra.com/2026/11/minecraft2shell-minecraft-java-rce-resource-pack.html)
- [read] Patch status conflicts. That article (25 November) says no release shipped the fix and Mojang was silent; another says Mojang announced a library fix on 24 November delivered through the official launcher. I found no official Mojang statement. — [Penligent](https://www.penligent.ai/hackinglabs/minecraft2shell/)
- Re-checked 2026-12-07 [read, full text of both articles]: the proof of concept's own write-up says it is build-specific (26.3, Windows x64, FreeType 2.14.3), launches the calculator from one server-delivered resource pack, and does not get round the player accepting the pack — [bikini/minecraft2shell](https://github.com/bikini/minecraft2shell). A community wiki (26 November) says Mojang moved the launcher's manifests to FreeType 2.15.0 on 24 November for 26.1 and later, with 1.20.5 to 1.21.11 uncertain — [Wurst wiki](https://wurst.wiki/minecraft2shell). So the first article's "unpatched" is out of date. Mojang's own notice (a post on X) could not be read, and no CVE exists for the Minecraft exposure.
- [secondary] FreeType CVE-2025-27363: out-of-bounds write on TrueType GX and variable fonts, reported exploited in the wild, listed by CISA as known exploited. — [Red Hat](https://access.redhat.com/security/cve/CVE-2025-27363), [SecurityWeek](https://www.securityweek.com/freetype-zero-day-being-exploited-in-the-wild/)
- [read] Chrome replaced FreeType with the Rust library Skrifa: font files contain small programs that are hard to fuzz, and web fonts are treated as untrusted (sandbox, sanitiser, fuzzing). — [Chrome](https://developer.chrome.com/blog/memory-safety-fonts)
- [read] CVE-2023-4863 (old): heap overflow in libwebp from crafted content; Rust crates bundling libwebp were affected too. — [advisory](https://github.com/advisories/GHSA-j7hp-h8jx-5ppr)
- [read] The Rust `image` crate by default sets no width or height limit and a 512 MiB allocation limit that is best-effort (some decoders may ignore it); only the dimension limits are strict. — [limits.rs](https://raw.githubusercontent.com/image-rs/image/main/src/io/limits.rs)

Limits others impose
- [read] Minecraft: packet at most 2^21-1 bytes; the vanilla server will not encode a text component over 32,767 characters (decoding accepts 262,144); sign lines 384 characters; books 100 pages of 1,024. — [protocol](https://minecraft.wiki/w/Java_Edition_protocol/Packets)
- [secondary] Minecraft server resource packs are capped at 250 MiB (1.18+) and offered by prompt; a server may require them. — [forum](https://feedback.minecraft.net/hc/en-us/community/posts/39169301532301-Increase-the-250mb-server-side-resource-pack-limit-Java), [Aternos](https://support.aternos.org/hc/en-us/articles/5013255309085)
- [read] Discord (third-party, server-described UI): 40 components per message; `custom_id` 1-100 characters; text input up to 4,000; text displays 4,000 in total; 25 select options; button URL 512. — [component reference](https://docs.discord.com/developers/components/reference)
- [read] Hytale Update 6 hardening: stricter packet validation (non-canonical VarInts, malformed UTF-8, bad offset tables), a nesting cap on untrusted JSON to stop stack overflow, a malicious asset key fix, and crash fixes for a server resetting the interface during item previews and for incomplete menus. — [patch notes mirror](https://www.bisecthosting.com/blog/hytale-update-6-patch-notes-highlights-more)
- [read] Community docs: the Hytale server does not validate inline UI markup, and clients can send malformed event data. — [UI builders](https://hytale-docs.pages.dev/gui/builders)
- [read] Luanti: its form description is a string, so player-set text must be escaped before it is put in (injection risk). — [formspec](https://api.luanti.org/formspec/)

Links and external effects
- [read] Minecraft click actions include `open_url`, `run_command`, `suggest_command`, `copy_to_clipboard`, `show_dialog` and `custom`; `open_file` cannot be sent by servers. — [Text component format](https://minecraft.wiki/w/Text_component_format)
- [read] Minecraft added escaping of text-input values used in command templates during the 1.21.6 pre-releases. — [Dialog](https://minecraft.wiki/w/Dialog)
- [read] Browsers require a recent user gesture for clipboard access, opening windows and full screen. — [MDN](https://developer.mozilla.org/en-US/docs/Web/Security/Defenses/User_activation)

Imitating the client
- [read] (old, 2017) The browser line of death: pixels the content controls can imitate anything, including trusted chrome; full screen leaves no trustworthy pixels. — [text/plain](https://textslashplain.com/2017/01/14/the-line-of-death/)
- [secondary] Fake in-page login windows have been used against Steam accounts of Counter-Strike players. — [BleepingComputer](https://www.bleepingcomputer.com/news/security/browser-in-the-browser-attacks-target-cs2-players-steam-accounts/)
- [read] Minecraft dialogs have a warning button beside the title that leaves to the title screen, and a new dialog does not replace the warning screen. A dialog can disable Escape and can lack an exit button. — [Dialog](https://minecraft.wiki/w/Dialog)
- [read] Hytale: built-in client screens cannot be modified; custom pages capture all keyboard and mouse input, custom HUDs are display-only. — [docs mirror](https://hytalemodding.dev/en/docs/official-documentation/custom-ui). Community docs add a page lifetime that the player cannot close. — [UI builders](https://hytale-docs.pages.dev/gui/builders)
- [re-read] Bedrock server forms can be cancelled because the player is busy with another UI: the client arbitrates. — [FormCancelationReason](https://learn.microsoft.com/en-us/minecraft/creator/scriptapi/minecraft/server-ui/formcancelationreason?view=minecraft-bedrock-stable)

### Inferences
Decide at the start:
- [inference] Servers and packs send no TrueType or OpenType, at least at first; custom fonts are bitmap sheets. Accept few image formats, decoded by memory-safe code, with explicit dimension and allocation limits. Once packs ship vector fonts this cannot be withdrawn.
- [inference] Limits are part of the format and published: bytes, node count, depth, string lengths, expanded text length, image dimensions and count, open screens, update rate. Check before allocating. Raising a limit later is compatible; lowering one breaks content.
- [inference] The description is structured data with a closed set of elements and actions: no markup strings, no templated commands, no code.
- [inference] A server button returns an event; it never types a command or runs a script as the player.
- [inference] Opening a URL, writing the clipboard or touching files happens only on a fresh click, through a client-drawn confirmation showing the full address.
- [inference] Server screens carry client-drawn chrome naming their origin; one key always closes locally and cannot be overridden; the client's own screens use a look server UI cannot express. Offer no password field.
- [inference] Events never include locale, bindings, installed packs or resolved text unless the player entered it.
- [inference] A replay file is as hostile as a server: same limits, and playback never opens links or writes the clipboard.

### Gaps
- No CVE number for Minecraft2Shell; Mojang's own account not found.
- No documented incident of a game server phishing players through server-described UI (searched once).
- Minecraft's size limits for dialog click payloads and NBT depth not verified.
- [recalled] Minecraft asks for confirmation before opening a chat link; not confirmed online.

## 7. Versioning the description format, patching, and client-held state

### Takeaway
Stable element ids, a declared format version with inline fallbacks, patch operations by id, client-owned input state and acknowledged events are format decisions. Recorded sessions make them stricter than on the web, because an old recording is an old server talking to a new client.

### Cited Findings

Unknown elements and versions
- [re-read] Adaptive Cards renderer spec: unknown element types are dropped (ideally with a warning) and rendering continues; unknown properties are retained; a card version above the renderer's returns `fallbackText`; an unsupported input type falls back to a text box; the host may disable interactivity or remove element and action types. Which inputs a submit action collects differs between 1.x and 2.x renderers. — [renderer spec](https://learn.microsoft.com/en-us/adaptive-cards/rendering-cards/implement-a-renderer) (marked work in progress)
- [secondary] Elements can also declare `requires` and a per-element `fallback`, including `drop`. — [schema](https://adaptivecards.io/schemas/adaptive-card.json), [Go docs](https://pkg.go.dev/github.com/atc0005/go-teams-notify/v2/adaptivecard)
- [read] Luanti forms declare `formspec_version` (default 1); older clients cannot show newer elements or arguments correctly. — [formspec](https://api.luanti.org/formspec/)
- [secondary] Persona's server sends simpler components to clients that lack a newer one. — [Persona](https://withpersona.com/blog/designing-app-builder-server-driven-ui)
- [read] (old, 2021) Airbnb's system is built from sections, screens that place them, and actions. The summary article does not cover versioning. — [InfoQ](https://www.infoq.com/news/2021/07/airbnb-server-driven-ui/)

Patching and user input
- [read] Hytale: commands `Append`, `InsertBefore`, `Remove`, `Set`, `Clear` target elements by `#id`; events lock the UI until the server answers by default, with non-locking bindings for sliders and the like. — [community docs](https://hytale-docs.pages.dev/gui/builders)
- [secondary] A Hytale event can name a value to read at event time (an `@` key pointing at, say, `#SearchInput.Value`), so typed text travels with the event without client code. — [community builders page](https://hytale-docs-mcp.craftserve.com/ui/builders), [community guide](https://hytalemodding.dev/en/docs/guides/plugin/ui) (the latter returned 404 when fetched)
- [read] Phoenix LiveView: the client is the source of truth for input values and never overwrites a focused input; server changes to a pending element show once in-flight events are acknowledged; loading classes last until the acknowledgement; buttons can be disabled with replacement text; forms with ids recover values after reconnect; password values are not sent back. — [form bindings](https://raw.githubusercontent.com/phoenixframework/phoenix_live_view/main/guides/client/form-bindings.md), [syncing changes](https://raw.githubusercontent.com/phoenixframework/phoenix_live_view/main/guides/client/syncing-changes.md)
- [read] htmx `hx-preserve` keeps an element by id across swaps, but a text input still loses focus and caret; morphing is recommended instead. — [hx-preserve](https://raw.githubusercontent.com/bigskysoftware/htmx/master/www/content/attributes/hx-preserve.md)
- [read] Minecraft dialogs offer text, boolean, single-option and number-range inputs; after an action the dialog closes, stays, or shows a waiting-for-response screen; dynamic actions build the payload from the input values. — [Dialog](https://minecraft.wiki/w/Dialog)

How hard a format change is
- [read] Hytale's own server UI markup is to be deprecated in favour of NoesisGUI (XAML); both frameworks coexist in current patch notes. — [community summary](https://translations.hytalemodding.dev/en/docs/established-information/server/interface/ui-customization), [patch notes mirror](https://www.bisecthosting.com/blog/hytale-update-6-patch-notes-highlights-more)

### Inferences
Decide at the start:
- [inference] Do not tailor the stream to the viewer's capabilities. Server-side downgrading (the Persona pattern) records one client's variant; a replay watched by another version needs the fallbacks inside the description.
- [inference] Each element is skippable when unknown (tagged and length-prefixed or self-describing). [recalled] Compact serde formats such as bincode and postcard cannot skip an unknown enum variant.
- [inference] Unknown element: draw its declared fallback, else a visible placeholder. Silently dropping an interactive element (Adaptive Cards drops) can remove the only way out; the reserved close key covers that.
- [inference] Operations: open (screen instance id, tree), patch (instance, revision, operations by element id), close. Element ids are stable strings; list items are keyed by id, not position.
- [inference] Events carry instance id, revision seen, element id, action, named values and a sequence number; the server acknowledges, so stale events can be rejected and pending state cleared.
- [inference] Text, caret, scroll, focus and open/closed state are client-owned, keyed by element id, and survive patches. Setting an initial value and forcing a value are different operations.
- [inference] Local behaviour without code is a closed list chosen up front: pressed and pending states, disable on submit, tabs and show/hide, scrolling, steppers, perhaps local list filtering.
- [inference] A recording of the server stream alone cannot show typing, scrolling or hover. Decide whether UI events are also recorded or whether replays simply do not show them.
- [inference] Server values must be re-validated on every event; client-side input limits are a convenience only.
- [inference] Pack-defined UI templates are a file format with namespaced ids and a version.

### Gaps
- Airbnb's engineering article refused my fetch, so its versioning approach is unverified.
- No source says whether Hytale keeps typed text across a server update.
- No source on how any game records or replays UI input state.
