# UI libraries and middleware for a custom Rust + wgpu game engine (as of 2026-12-07)

Tags: **[re-read]** I saw the source's own text (gh api, crates.io API, raw page), paraphrased here; **[read]** through a fetch tool's summary;
**[secondary]** through a web-search summary; **[inference]** mine; **[recalled]** from my training, not checked online.
Nothing was built or run, so every behaviour claim is from documents and source text, not from a test.
Version and download facts come from the crates.io API (`https://crates.io/api/v1/crates/NAME`), queried 2026-12-07.

## 1. Licences and compatibility with GPL-3.0-or-later / AGPL-3.0

### Takeaway
Every serious Rust candidate is usable (MIT, Apache-2.0, BSD, Zlib, MPL-2.0, or, for Slint, GPL-3.0-only).
NoesisGUI, Coherent Gameface and Ultralight are proprietary and **cannot ship in a GPL program**.

### Cited Findings
GNU's position on the permissive families:
- Apache-2.0 is compatible with GPLv3 (not GPLv2); Expat/MIT, 3-clause BSD and zlib are GPL-compatible; MPL-2.0 is compatible through its section 3.3, which also names AGPL-3.0, and MPL files stay under MPL [read] — [GNU licence list](https://www.gnu.org/licenses/license-list.en.html)
- GPLv3 section 13 permits combining GPLv3 work with AGPLv3 work; the AGPL network clause then applies to the combination [re-read] — [GPL-3.0 text as shipped in Slint](https://github.com/slint-ui/slint/blob/master/LICENSES/GPL-3.0-only.txt)

Per candidate:
| Candidate | Licence | Source |
|---|---|---|
| egui, epaint, egui-wgpu | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/egui) [re-read] |
| egui default fonts | (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 | [crates.io](https://crates.io/crates/epaint_default_fonts) [re-read] |
| iced | MIT | [crates.io](https://crates.io/crates/iced) [re-read] |
| Slint | GPL-3.0-only OR royalty-free (proprietary) OR commercial | [LICENSE.md](https://github.com/slint-ui/slint/blob/master/LICENSE.md) [re-read] |
| Xilem, Masonry | Apache-2.0 | [crates.io](https://crates.io/crates/masonry) [re-read] |
| Parley, Fontique, Vello, vello_cpu, vello_gpu, Swash | Apache-2.0 OR MIT | [parley](https://crates.io/crates/parley), [vello_cpu](https://crates.io/crates/vello_cpu), [swash](https://crates.io/crates/swash) [re-read] |
| Taffy | MIT | [crates.io](https://crates.io/crates/taffy) [re-read] |
| cosmic-text | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/cosmic-text) [re-read] |
| fontdue, glyphon | MIT OR Apache-2.0 OR Zlib | [fontdue](https://crates.io/crates/fontdue), [glyphon](https://crates.io/crates/glyphon) [re-read] |
| harfrust | MIT | [crates.io](https://crates.io/crates/harfrust) [re-read] |
| Blitz | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/blitz-dom) [re-read] |
| Stylo (Blitz depends on it) | MPL-2.0 | [Cargo.toml](https://github.com/servo/stylo/blob/main/style/Cargo.toml) [re-read] |
| AccessKit | MIT OR Apache-2.0; parts derived from Chromium under a BSD-style licence | [README](https://github.com/AccessKit/accesskit) [re-read] |
| bevy_ui | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/bevy_ui) [re-read] |
| yakui | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/yakui) [re-read] |
| Dear ImGui, RmlUi, Yoga | MIT | [imgui](https://github.com/ocornut/imgui), [RmlUi](https://github.com/mikke89/RmlUi), [Yoga](https://github.com/facebook/yoga) [re-read] |
| Clay (C layout library) | Zlib | [repo](https://github.com/nicbarker/clay) [re-read] |
| CEF | BSD-style | [LICENSE.txt](https://github.com/chromiumembedded/cef/blob/master/LICENSE.txt) [re-read] |
| cef (Rust bindings) | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/cef) [re-read] |
| NoesisGUI | Proprietary EULA: distribution in object code only, embedded in the licensed project; no reverse engineering; no source distribution | [EULA](https://www.noesisengine.com/legal/eula.php) [read] |
| Coherent Gameface | Proprietary, per title and per platform; source access only as a paid add-on | [pricing](https://assets.coherent-labs.com/pricing) [read] |
| Ultralight | Core and compositor proprietary; WebCore LGPL/BSD; AppCore LGPL | [README](https://github.com/ultralight-ux/Ultralight) [re-read] |

Slint details:
- Slint's repository says an open-source application may use it free under GPLv3 and that the application's own files may stay MIT or Apache-2.0 [re-read] — [LICENSE.md](https://github.com/slint-ui/slint/blob/master/LICENSE.md)
- The royalty-free alternative requires attribution, excludes embedded systems and forbids distributing an application that exposes Slint's APIs [re-read] — [Royalty-free 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md)

Proprietary prices (they matter only if the licence decision ever changed):
- NoesisGUI: Indie EUR 195 per project (revenue or funding up to EUR 100K, budget under EUR 250K); Pro EUR 9,000 first platform; Premium EUR 18,000 [read] — [licensing](https://www.noesisengine.com/licensing.php)
- Ultralight: free under USD 200K (60 FPS cap, no JS JIT), Indie USD 395 per title, Pro USD 4,500 [read] — [pricing](https://ultralig.ht/pricing). The older GitHub README says the free threshold is under USD 100K; the two disagree [re-read] — [README](https://github.com/ultralight-ux/Ultralight)
- Ultralight's terms forbid redistributing the SDK itself and exclude its libraries' source; open-source components keep their own licences [read] — [terms](https://ultralig.ht/terms)
- Gameface publishes no price [read] — [pricing](https://assets.coherent-labs.com/pricing)

### Inferences
- GPL requires the corresponding source of the whole program, which none of the three proprietary products supplies, so they are out. A GPL section 7 linking exception could in theory allow one, but needs every copyright holder's agreement and cannot cover third-party GPL code taken in. Confidence high. [inference]
- Slint is GPL-3.0-**only**. Linking it into a "GPL-3.0-or-later" game means the shipped binary can only be conveyed under version 3; the "or later" option is lost for the combination while Slint is in it. Into an AGPL-3.0 game it combines through section 13. Not legal advice. [inference]
- egui's bundled fonts are data under their own licences; a game with its own fonts can leave them out (egui has a `default_fonts` feature [recalled]).
- MPL-2.0 (Stylo) is file-level copyleft: usable, but changes to Stylo's files stay MPL. [inference]

### Gaps
- I did not audit CEF's bundled Chromium third-party licences for GPL compatibility (a large list; codec options matter).
- I did not check the FSF's view of the Ubuntu Font Licence.

## 2. Maintenance: latest release, cadence, churn, wgpu version

### Takeaway
The wgpu 30 users the engine could plug in today are egui 0.38, glyphon 0.12, Masonry 0.5, Vello, Blitz, Bevy 0.20 and Slint (behind an "unstable" feature); iced's released version is on wgpu 27.
wgpu 31 came out on 2026-12-04, so every renderer-coupled dependency is about to move again, each on its own schedule.

### Cited Findings
- wgpu releases: 30.0.2 (2026-11-12), 31.0.0 (2026-12-04), 31.0.1 (2026-12-05) [re-read] — [releases](https://github.com/gfx-rs/wgpu/releases)

| Candidate | Latest (date) | Releases in 12 months | wgpu / winit | Source [re-read] |
|---|---|---|---|---|
| egui | 0.38.0 (2026-12-01) | 11 (a minor about every 6-10 weeks) | 30 / 0.30.13 | [releases](https://github.com/emilk/egui/releases), [Cargo.toml](https://github.com/emilk/egui/blob/main/Cargo.toml) |
| iced | 0.14.0 (2025-12-07) | 1 | 27 / 0.30; master 0.15-dev: 30, with git forks of winit and cosmic-text | [Cargo 0.14.0](https://github.com/iced-rs/iced/blob/0.14.0/Cargo.toml), [master](https://github.com/iced-rs/iced/blob/master/Cargo.toml) |
| Slint | 1.19.1 (2026-11-24) | 10 | 29 or 30 (1.19); master also 31 | [Cargo v1.19.1](https://github.com/slint-ui/slint/blob/v1.19.1/Cargo.toml), [features](https://github.com/slint-ui/slint/blob/master/api/rs/slint/Cargo.toml) |
| Xilem / Masonry | 0.5.0 (2026-12-03), MSRV 1.100 | 1 | 30 / 0.30.13 | [release](https://github.com/linebender/xilem/releases/tag/v0.5.0), [Cargo.toml](https://github.com/linebender/xilem/blob/v0.5.0/Cargo.toml) |
| Taffy | 0.16.1 (2026-11-30) | 15 | none | [releases](https://github.com/DioxusLabs/taffy/releases) |
| cosmic-text | 0.19.0 (2026-04-22); repo pushed 2026-10-27 | 8 | none | [releases](https://github.com/pop-os/cosmic-text/releases) |
| Parley / Fontique | 0.14.0 (2026-12-02), MSRV 1.96 | 8 | none | [releases](https://github.com/linebender/parley/releases) |
| Swash | 0.2.10 (2026-07-17); last commits are dependency bumps | 3 | none | [commits](https://github.com/dfrg/swash/commits/main) |
| fontdue | 0.9.5 (2026-10-19) | 2 | none | [commits](https://github.com/mooman219/fontdue/commits/master) |
| glyphon | 0.12.0 (2026-07-09) | 3 | released: ^30; main: 31.0.1 (2026-12-07) | [0.12.0 deps](https://crates.io/crates/glyphon/0.12.0/dependencies), [Cargo.toml](https://github.com/grovesNL/glyphon/blob/main/Cargo.toml) |
| Vello (cpu / gpu) | 0.5.0 of vello_cpu and vello_gpu (2026-12-07) | 10 / 4 | 30 / 0.30.13 | [releases](https://github.com/linebender/vello/releases), [Cargo.toml](https://github.com/linebender/vello/blob/main/Cargo.toml) |
| Blitz | 0.3.0-beta.6 (2026-11-27); stable line 0.2.x | 12 | 30 / winit 0.31.0-beta.4 | [Cargo.toml](https://github.com/DioxusLabs/blitz/blob/main/Cargo.toml) |
| Stylo | 0.25.0 (2026-11-30), about monthly | 17 | none | [releases](https://github.com/servo/stylo/releases) |
| AccessKit | accesskit 0.25.2 (2026-10-25); adapters 2026-12-06 | 7 (schema), 13 (winit adapter) | none | [releases](https://github.com/AccessKit/accesskit/releases) |
| bevy_ui | 0.20.1 (2026-10-28); Bevy a minor about every 4 months | 13 | 30 (bevy_render) | [releases](https://github.com/bevyengine/bevy/releases), [Cargo.toml](https://github.com/bevyengine/bevy/blob/v0.20.1/crates/bevy_render/Cargo.toml) |
| yakui | crates.io 0.3.0 (2024-10-21); repo active (pushed 2026-12-07) | 0 | main: 30 / 0.30.13 | [Cargo.toml](https://github.com/SecondHalfGames/yakui/blob/main/Cargo.toml) |
| Dear ImGui | 1.93.1 (2026-11-26) | about 7 | C WebGPU backend (Dawn or wgpu-native) | [releases](https://github.com/ocornut/imgui/releases), [backend](https://github.com/ocornut/imgui/blob/master/backends/imgui_impl_wgpu.cpp) |
| imgui-rs / imgui-wgpu | imgui 0.12.0 (2024-05-05) / imgui-wgpu 0.28.0 (2026-03-19) | 0 / 3 | imgui-wgpu master: 30 | [imgui](https://crates.io/crates/imgui), [imgui-wgpu](https://github.com/Yatekii/imgui-wgpu-rs/blob/master/Cargo.toml) |
| dear-imgui-rs (newer bindings) | 0.23.0 (2026-11-22) | 27 | not checked | [crates.io](https://crates.io/crates/dear-imgui-rs) |
| RmlUi | 6.3 (2026-08-22), about twice a year | 2 | no wgpu renderer | [releases](https://github.com/mikke89/RmlUi/releases) |
| Yoga | 3.2.1 (2024-12-13); repo active, no release for two years | 0 | none | [releases](https://github.com/facebook/yoga/releases) |
| Clay | 0.14 (2025-06-06) | 0 | none | [releases](https://github.com/nicbarker/clay/releases) |
| NoesisGUI | 4.0.1 (2026-10-21); 4.0.0 (2026-08-20) | n/a | own render devices (D3D, Metal...) | [changelog](https://www.noesisengine.com/docs/Gui.Core.Changelog.html) [read] |
| Ultralight | site advertises v2.0 (no date); GitHub repo last commit 2023-07 | n/a | n/a | [site](https://ultralig.ht/) [read], [repo](https://github.com/ultralight-ux/Ultralight) |
| cef (Rust bindings) | 158.1.0+158.0.7 (2026-12-06) | 80 (tracks Chromium) | n/a | [crates.io](https://crates.io/crates/cef) |

Churn notes:
- egui's README says its interfaces are still in flux and new releases will have breaking changes [re-read] — [README](https://github.com/emilk/egui)
- iced's README calls it experimental software [re-read] — [README](https://github.com/iced-rs/iced)
- Xilem and Masonry call themselves experimental; the 0.5 notes call it a transitory release with a bigger one expected [re-read] — [README](https://github.com/linebender/xilem), [0.5.0](https://github.com/linebender/xilem/releases/tag/v0.5.0)
- Taffy 0.15 changed the default `position` to `Static` and removed `Option` from alignment styles; 0.16 changed `calc()` storage [re-read] — [0.15.0](https://github.com/DioxusLabs/taffy/releases/tag/v0.15.0), [0.16.0](https://github.com/DioxusLabs/taffy/releases/tag/v0.16.0)
- Vello reorganised: three renderers now, `vello_cpu` described as the most mature, `vello_gpu` (no compute shaders needed) meant to become the main GPU one, and the original compute `vello` crate moved under `research/` as experimental [re-read] — [README](https://github.com/linebender/vello)
- Slint's wgpu integration modules may be removed or changed in minor releases as new wgpu majors appear [re-read] — [lib.rs](https://github.com/slint-ui/slint/blob/master/api/rs/slint/lib.rs)
- RmlUi's maintainer wrote in the 6.3 notes that the backlog is growing and that his time is limited (it reads as largely one-maintainer) [re-read] — [6.3](https://github.com/mikke89/RmlUi/releases/tag/6.3)
- conrod's original maintainer stepped down; the README recommends egui instead; last push 2022-01 [re-read] — [conrod](https://github.com/PistonDevelopers/conrod)

Other Rust crates seen, mostly lower priority: vizia 0.4.0 (2026-04, draws with Skia, lays out with morphorm) [re-read] [Cargo.toml](https://github.com/vizia/vizia/blob/main/Cargo.toml); freya 0.6.0-alpha (Skia, own layout `torin`) [re-read] [Cargo.toml](https://github.com/marc2332/freya/blob/main/Cargo.toml); fyrox-ui 1.0.1 (2026-03; depends on six fyrox crates plus fontdue) [re-read] [Cargo.toml](https://github.com/FyroxEngine/Fyrox/blob/master/fyrox-ui/Cargo.toml); morphorm 0.10.0 (2026-12, MIT layout) [re-read] [crates.io](https://crates.io/crates/morphorm); no release in 12 months: floem, cushy, makepad-widgets, gpui on crates.io [re-read] [floem](https://crates.io/crates/floem), [cushy](https://crates.io/crates/cushy), [makepad-widgets](https://crates.io/crates/makepad-widgets), [gpui](https://crates.io/crates/gpui); kayak_ui last pushed 2024-07 [re-read] [repo](https://github.com/StarArawn/kayak_ui).

### Inferences
- Anything that draws with wgpu must be on exactly the engine's wgpu major, so adopting it hands that project a veto over the engine's wgpu upgrades. Layout, text shaping/layout and AccessKit have no wgpu dependency and avoid this. Confidence high. [inference]
- MSRVs are very recent (Masonry 1.100, Parley 1.96, egui and Slint 1.95): adopting these means tracking stable Rust closely. [inference]

### Gaps
- I did not read changelogs deeply enough to rank breaking-change churn numerically.
- No version number or release date for Gameface.

## 3. Fit: own render pass, run-time data, text, input, focus, accessibility, headless determinism

### Takeaway
Of those checked, egui and glyphon record into a render pass you own, Dear ImGui and RmlUi hand you draw data (you or a backend draw it); iced, Slint and the browser engines want their own passes, surface or texture.
Text is where candidates differ most: egui and Dear ImGui lack bidirectional text; cosmic-text and Parley have it. No candidate documents a promise of pixel-identical output across Windows and Linux through the GPU.

### Cited Findings

Summary (cells are backed by the bullets below; "?" = not established):
| | into your pass | UI from run-time data | bidi | IME | keyboard / gamepad focus | accessibility | headless |
|---|---|---|---|---|---|---|---|
| egui | yes | yes (immediate) | no | yes, with open bugs | arrows/Tab / none found | AccessKit | test harness |
| iced 0.14 | no (own encoder) | yes | partial, open issues | yes (new in 0.14) | text inputs mainly / open issue | none | yes |
| Slint | no | yes (interpreter) | text yes, mirrored layout open | yes | yes / open issue | yes | software renderer |
| Masonry | ? | yes (retained tree) | via Parley | yes | Tab / ? | AccessKit | test harness |
| Dear ImGui | yes (C API) | yes (immediate) | no | hook | yes / yes | none | ? |
| RmlUi | you draw its geometry | yes (RML string) | with a HarfBuzz font engine | SDL, Win32 backends | yes / spatial navigation | ? | geometry only |

**egui**
- `egui_wgpu::Renderer::render(&self, render_pass: &mut wgpu::RenderPass<'static>, ...)`: it records into a pass you own (the `'static` form of a pass; wgpu offers `forget_lifetime()` [recalled]) [re-read] — [renderer.rs](https://github.com/emilk/egui/blob/main/crates/egui-wgpu/src/renderer.rs)
- Text now shapes with harfrust and rasterises with skrifa and vello_cpu on the CPU [re-read] — [epaint Cargo.toml](https://github.com/emilk/egui/blob/main/crates/epaint/Cargo.toml)
- 0.37 added run-time font providers and glyph rasterisers, so any system glyph including colour emoji and non-Latin scripts can be shown [re-read] — [0.37.0](https://github.com/emilk/egui/releases/tag/0.37.0)
- Bidirectional text is **not** supported: issue open since 2021 ([#1016](https://github.com/emilk/egui/issues/1016)), pull requests [#8577](https://github.com/emilk/egui/pull/8577), [#8822](https://github.com/emilk/egui/pull/8822), [#8836](https://github.com/emilk/egui/pull/8836) open; the text editor loses the caret in Arabic/Hebrew since 0.35 ([#8576](https://github.com/emilk/egui/issues/8576)) [re-read]
- IME improved in 0.35 and 0.36; nine open issues have "IME" in the title, e.g. [#3532](https://github.com/emilk/egui/issues/3532), [#8813](https://github.com/emilk/egui/issues/8813) [re-read] — [0.35.0](https://github.com/emilk/egui/releases/tag/0.35.0), [0.36.0](https://github.com/emilk/egui/releases/tag/0.36.0)
- Focus moves with Tab and arrow keys (`FocusDirection`) [re-read] — [memory](https://github.com/emilk/egui/blob/main/crates/egui/src/memory/mod.rs). I found no built-in gamepad input; the host would translate pad input into key events [inference]
- Pixel fonts: a report of blurry rendering with pixel-style fonts is open since 2022, quiet since 2023 (not re-tested against 0.38) [re-read] — [#1790](https://github.com/emilk/egui/issues/1790)
- Testing: `egui_kittest` drives the UI through AccessKit and can snapshot with wgpu; default per-pixel tolerance 0.6; its README says images can differ between GPUs, OSes, backends and driver versions (MSAA, texture filtering, float rounding) [re-read] — [egui_kittest](https://github.com/emilk/egui/blob/main/crates/egui_kittest/README.md)
- Run-time data: being immediate mode, client code walks the server's description each frame; widget identity must come from stable ids in the data, not call order [inference]
- Time comes from the host in egui's raw input, so game time could drive animations [recalled]

**iced**
- `Renderer::draw` creates its own command encoder for a `TextureView`; `present` submits it. It composites over your frame but cannot join your render pass [re-read] — [wgpu/src/lib.rs](https://github.com/iced-rs/iced/blob/master/wgpu/src/lib.rs) (master). An [integration example](https://github.com/iced-rs/iced/tree/master/examples/integration) exists
- The view function builds the widget tree from state, so a server description can be turned into widgets at run time [inference from the Elm-style design in the [README](https://github.com/iced-rs/iced)]
- Text via cosmic-text; shaping `Auto` (default) uses basic shaping with no fallback for pure ASCII and advanced shaping otherwise [re-read] — [core/src/text.rs](https://github.com/iced-rs/iced/blob/master/core/src/text.rs)
- Right-to-left: [#250](https://github.com/iced-rs/iced/issues/250) open; a fix for mixed bidi in the text editor and input is an open PR ([#3294](https://github.com/iced-rs/iced/pull/3294)) [re-read]
- 0.14 added IME, reactive rendering, headless mode and end-to-end testing [re-read] — [0.14.0](https://github.com/iced-rs/iced/releases/tag/0.14.0); `iced_test` has a headless `Simulator` [re-read] — [test](https://github.com/iced-rs/iced/blob/master/test/src/lib.rs); a tiny-skia software renderer exists [re-read] — [README](https://github.com/iced-rs/iced)
- No accessibility: [#552](https://github.com/iced-rs/iced/issues/552) open since 2020, AccessKit draft PR [#3111](https://github.com/iced-rs/iced/pull/3111) [re-read]
- The button widget's source never mentions focus (text inputs do; `focus_next`/`focus_previous` operations exist) [re-read, searched] — [button.rs](https://github.com/iced-rs/iced/blob/master/widget/src/button.rs). Gamepad support is open [#3477](https://github.com/iced-rs/iced/issues/3477)

**Slint**
- Slint owns the rendering. Integration is: give it your wgpu device and queue, draw an underlay or overlay from its rendering notifier, or hand it textures as images; only its Skia and Vello renderers support wgpu 30 [re-read] — [lib.rs](https://github.com/slint-ui/slint/blob/master/api/rs/slint/lib.rs)
- `slint-interpreter` compiles `.slint` source at run time (`Compiler::build_from_source`) [re-read] — [api.rs](https://github.com/slint-ui/slint/blob/master/internal/interpreter/api.rs)
- `.slint` is a language with expressions, functions and callbacks, not inert data [recalled]
- 1.x changelog shows fixes for eliding right-to-left and mixed-direction text [re-read] — [CHANGELOG](https://github.com/slint-ui/slint/blob/master/CHANGELOG.md); right-to-left layout and alignment is open ([#2294](https://github.com/slint-ui/slint/issues/2294)) [re-read]
- Tab focus works (the changelog fixes details of it) [re-read] — [CHANGELOG](https://github.com/slint-ui/slint/blob/master/CHANGELOG.md); gamepad input events are an open request ([#12854](https://github.com/slint-ui/slint/issues/12854), 2026-08) [re-read]
- A CPU software renderer is included and enabled by default [re-read] — [software renderer](https://github.com/slint-ui/slint/blob/master/internal/renderers/software/README.md)
- April 2025 survey (Windows only): Narrator and IME both worked [read] — [boringcactus](https://www.boringcactus.com/2025/04/13/2025-survey-of-rust-gui-libraries.html)

**Xilem / Masonry**
- Masonry is a retained widget tree that does not dictate the layer above it (immediate, Elm-like, reactive), draws through "Imaging" (Vello + wgpu by default), uses Parley and AccessKit, and works with any windowing library that can render with wgpu [re-read] — [masonry README](https://github.com/linebender/xilem/tree/main/masonry)
- `masonry_core` is the headless engine without the widget set (events, layout, compositing, accessibility tree) [re-read] — [masonry_core](https://github.com/linebender/xilem/tree/main/masonry_core)
- `masonry_testing` simulates input, controls time and takes screenshots headlessly [re-read] — [masonry_testing](https://github.com/linebender/xilem/tree/main/masonry_testing)
- Tab focus is handled centrally [re-read] — [event.rs](https://github.com/linebender/xilem/blob/main/masonry_core/src/passes/event.rs). Widget set includes `text_area`, `text_input`, `virtual_scroll`, `grid`, `selector` [re-read] — [widgets](https://github.com/linebender/xilem/tree/main/masonry/src/widgets)
- April 2025 survey: Narrator read the text but placed it wrongly; IME worked [read] — [boringcactus](https://www.boringcactus.com/2025/04/13/2025-survey-of-rust-gui-libraries.html)

**Taffy (layout only)**
- CSS Block, Flexbox and Grid; the tree is built node by node at run time [re-read] — [README](https://github.com/DioxusLabs/taffy); optional `serde` feature for styles [re-read] — [Cargo.toml](https://github.com/DioxusLabs/taffy/blob/main/Cargo.toml)
- A rounding pass snaps results to whole pixels, rounding cumulative edges so no gaps appear [re-read] — [compute/mod.rs](https://github.com/DioxusLabs/taffy/blob/main/src/compute/mod.rs)
- Cross-platform identity: layout is `f32`; I did not audit it for non-IEEE-exact maths, and found no project statement either way [inference]. Computing in unscaled UI pixels, rounding, then multiplying by the whole-number scale keeps today's screenshot model [inference]

**cosmic-text (shaping, layout, rasterising, editing)**
- HarfRust shaping, own bidirectional layout and font fallback (lists borrowed from Chromium and Firefox), swash rasterising with colour emoji; fallback is complete on Linux, macOS, Windows [re-read] — [README](https://github.com/pop-os/cosmic-text)
- Has an editor module, with optional vi mode and syntect highlighting [re-read] — [Cargo.toml](https://github.com/pop-os/cosmic-text/blob/main/Cargo.toml), [src/edit](https://github.com/pop-os/cosmic-text/tree/main/src/edit). I saw no IME preedit/composition method in `editor.rs` [re-read, searched]
- Fonts can come from a database you supply (`FontSystem::new_with_locale_and_db`, `new_with_fonts`), so system fonts need not be read [re-read] — [system.rs](https://github.com/pop-os/cosmic-text/blob/main/src/font/system.rs)
- Open bug: pixel fonts render 1 px to the right ([#493](https://github.com/pop-os/cosmic-text/issues/493), 2026-03) [re-read]

**Parley + Fontique (shaping, layout, editing; no renderer)**
- Fontique enumerates and picks fallback fonts, HarfRust shapes, Skrifa reads fonts, ICU4X does bidi and segmentation; includes selection and editing utilities [re-read] — [README](https://github.com/linebender/parley)
- `PlainEditor` has IME composition methods (`set_compose`, `clear_compose`, `finish_compose`) [re-read] — [editor.rs](https://github.com/linebender/parley/blob/main/parley/src/editing/editor.rs)
- 0.14 reshapes lines after breaking and applies the UAX #9 L1 bidi rule; no hyphenation yet [re-read] — [0.14.0](https://github.com/linebender/parley/releases/tag/v0.14.0)
- `system_fonts` is a collection option, default on, so it can be turned off [re-read] — [collection](https://github.com/linebender/parley/blob/main/fontique/src/collection/mod.rs)
- Bitmap-only fonts depend on the renderer paired with it (Terminus did not show with the vello_cpu/glifo example) [re-read] — [#925](https://github.com/linebender/parley/issues/925)

**Swash, fontdue, glyphon**
- Swash: font introspection, shaping and glyph rendering; deliberately no text layout [re-read] — [README](https://github.com/dfrg/swash)
- fontdue: rasteriser plus naive layout, **no shaping**; its author points people needing more to cosmic-text [re-read] — [README](https://github.com/mooman219/fontdue)
- glyphon: cosmic-text layout, a glyph atlas, and drawing **inside your existing render pass** [re-read] — [README](https://github.com/grovesNL/glyphon)

**Vello**
- vello_cpu renders headlessly on the CPU with a `u8` speed pipeline (default) and an optional `f32` one [re-read] — [vello_cpu](https://github.com/linebender/vello/tree/main/vello_cpu); vello_gpu supports windowed and headless rendering on wgpu or WebGL2 [re-read] — [vello_gpu](https://github.com/linebender/vello/tree/main/vello_gpu)

**Blitz (+ Stylo)**
- A modular HTML/CSS engine in **beta**: renders many no-JavaScript sites, still has many bugs and gaps; `blitz-dom` (style, layout, events) is separate from parsing, painting and windowing; aims at AccessKit and custom widgets; has a wgpu texture integration example [re-read] — [README](https://github.com/DioxusLabs/blitz)
- Input is an HTML string or a mutable DOM, so UI arrives at run time with no script engine required [inference from the README]

**AccessKit**
- A node tree (id, role, attributes, actions) you push, with incremental updates; adapters for Windows UI Automation, macOS, Linux AT-SPI, Android, iOS, plus a winit adapter; suits immediate mode if ids are stable; handles single and multi-line text input, not yet rich text or hypertext; the schema supports serde [re-read] — [README](https://github.com/AccessKit/accesskit)
- It has a consumer library that could back an in-application screen reader where the platform has none [re-read] — [README](https://github.com/AccessKit/accesskit)

**bevy_ui outside Bevy**
- Its dependencies include `bevy_ecs`, `bevy_app`, `bevy_asset`, `bevy_camera`, `bevy_input`, `bevy_picking`, `bevy_transform`, `bevy_window` and more, besides Taffy, Parley, Swash and AccessKit [re-read] — [Cargo.toml](https://github.com/bevyengine/bevy/blob/v0.20.1/crates/bevy_ui/Cargo.toml)
- Has tab and directional navigation (`bevy_input_focus`) [re-read] — [src](https://github.com/bevyengine/bevy/tree/v0.20.1/crates/bevy_input_focus/src)
- 0.19 added text input (`EditableText`) and the BSN scene notation, without a `.bsn` file loader at that release [re-read] — [Bevy 0.19](https://bevy.org/news/bevy-0-19/)

**yakui**
- Game-focused, Flutter-style layout with an immediate-mode-like API; `yakui-core` (DOM, layout, painting, input) is separate from widgets; text via cosmic-text; has winit, SDL3, wgpu and Vulkan crates; calls itself work in progress [re-read] — [README](https://github.com/SecondHalfGames/yakui), [crates](https://github.com/SecondHalfGames/yakui/tree/main/crates)
- Tab and gamepad navigation is an open issue ([#7](https://github.com/SecondHalfGames/yakui/issues/7)); IME issues were closed in 2023 ([#124](https://github.com/SecondHalfGames/yakui/issues/124)) [re-read]

**Dear ImGui**
- Its README says it is for tools and debug UI, not end-user UI, and that right-to-left, bidirectional text, shaping and accessibility are not supported [re-read] — [README](https://github.com/ocornut/imgui/blob/master/docs/README%2Emd)
- Its WebGPU backend draws into a render pass encoder you pass in [recalled]; it targets the C API, so Rust wgpu needs the Rust backend crates
- Keyboard and gamepad navigation work [re-read] — [FAQ](https://github.com/ocornut/imgui/blob/master/docs/FAQ%2Emd); IME is a platform callback [re-read] — [imgui.h](https://github.com/ocornut/imgui/blob/master/imgui.h); 1.92 added dynamic glyph loading [re-read] — [fonts guide](https://github.com/ocornut/imgui/blob/master/docs/FONTS%2Emd)

**RmlUi**
- C++17 HTML/CSS-like library that outputs vertices, indices and draw commands for your renderer; the font engine and file handling are replaceable; data bindings, templates, localisation, spatial navigation for controllers; optional Lua plugin; listed renderers do not include wgpu [re-read] — [readme](https://github.com/mikke89/RmlUi)
- Documents load from a string (`LoadDocumentFromMemory`) [re-read] — [Context.h](https://github.com/mikke89/RmlUi/blob/master/Include/RmlUi/Core/Context.h)
- Shaping and right-to-left come through a replaceable font engine; HarfBuzz is a **sample**, with `lang`/`dir` attributes in core [re-read] — [changelog](https://github.com/mikke89/RmlUi/blob/master/changelog.md)
- IME in the SDL and Win32 backends only [re-read] — [readme](https://github.com/mikke89/RmlUi)
- No Rust bindings turned up in a GitHub repository search [re-read, searched]

**Yoga, Clay**
- Yoga is a C++20 flexbox-only engine, tested against Chrome-generated fixtures [re-read] — [README](https://github.com/facebook/yoga). Taffy covers the same ground in Rust and more [inference]
- A Rust `clay-layout` crate exists, last released 2025-06 [re-read] — [crates.io](https://crates.io/crates/clay-layout)

**NoesisGUI, Gameface, Ultralight, CEF** (first three excluded by licence)
- NoesisGUI: XAML; 3.2 moved to HarfBuzz with right-to-left and complex scripts, mirrored layout through `FlowDirection`, and directional focus overrides (`XYFocus...`) [secondary] — [3.2 notes](https://www.noesisengine.com/docs/Gui.Core.Changelog_v32.html), [bidi](https://www.noesisengine.com/docs/Gui.Core.BidiTutorial.html)
- Gameface: own HTML engine (Cohtml) and renderer (Renoir), not a WebView; runs JavaScript; has data binding and complex text layout pages [read] — [overview](https://docs.coherent-labs.com/cpp-gameface/what_is_gfp/overview/)
- Ultralight: a WebKit-derived engine; any engine able to show a dynamic texture can host it [read] — [site](https://ultralig.ht/)
- CEF: off-screen rendering hands the host a pixel buffer and takes input events [re-read] — [general usage](https://github.com/chromiumembedded/cef/blob/master/docs/general_usage%2Emd). That page says off-screen mode lacks accelerated compositing, while the current header declares `OnAcceleratedPaint`; the page is probably stale [re-read both] — [cef_render_handler.h](https://github.com/chromiumembedded/cef/blob/master/include/cef_render_handler.h). Rust bindings have an `osr` example [re-read] — [cef-rs](https://github.com/tauri-apps/cef-rs/tree/dev/examples)

### Inferences
- "Server sends data, never code": egui, iced, Masonry, Taffy, bevy_ui, yakui and ImGui are code APIs, so the engine's own schema is what travels and nothing executable can arrive. Sending `.slint`, RML (data expressions), XAML or HTML+JavaScript instead means the wire format is a language, some of them able to run logic; HTML with JavaScript breaks the rule outright. Confidence high for JavaScript, medium for the others (I did not study their sandboxing). [inference]
- Pixel-exact screenshots: the safest design is CPU glyph rasterising with **bundled** fonts only (never system fonts), whole-pixel textured quads, nearest sampling. System font fallback is inherently different between Windows and Linux. Anti-aliased coverage blended on the GPU, and any SIMD-level-dependent CPU rasteriser, still need measuring on both OSes before being trusted. Confidence medium-high. [inference]
- Libraries that animate from wall-clock time would conflict with the "game tick, not wall clock" rule in tests and replays; check each adopted piece for an injectable clock. [inference]
- For the code editor: ready-made multi-line editors exist inside toolkits (egui `TextEdit`, iced `text_editor`, Slint `TextEdit` [recalled]; Masonry `text_area`), but using one means adopting that toolkit. As separable parts, cosmic-text's editor and Parley's `PlainEditor` are the cores for cursor, selection and bidi movement, leaving the hand-written widget's behaviour on top. [inference]

### Gaps
- Whether Masonry, vello_gpu or yakui-wgpu can record into a foreign render pass: not established (I expect render-to-texture then composite for the first two).
- No source states cross-platform bit-identical output for Taffy, Parley, cosmic-text, swash or vello_cpu. This needs an experiment.
- RmlUi, Gameface and Ultralight accessibility; Gameface and NoesisGUI Rust bindings: nothing found.
- The accessibility/IME survey predates iced 0.14 (it found neither working in iced then) and was Windows-only.

## 4. Who uses them, and what they report (Veloren and other games)

### Takeaway
Veloren started on conrod, began moving to iced in 2020, and six years later still runs conrod (HUD), an old iced fork (menus) and egui (developer window) side by side: the migration of the large HUD never finished.
The clearest lesson is the cost of switching a game's UI library, and of depending on one that stops moving.

### Cited Findings

**Veloren, in order**
- Early UI was conrod [re-read] — [devblog 89](https://veloren.net/blog/devblog-89/)
- 2020: iced work starts; lead developer imbris finds that "iced is a lot easier to work with" than conrod, with better layout-aware scaling, but needs a custom widget for size-fitting text and finds text rendering painful (not iced's fault) [re-read] — [devblog 69](https://veloren.net/blog/devblog-69/)
- imgui-rs was trialled for debug UI [re-read] — [devblog 78](https://veloren.net/blog/devblog-78/)
- The switch was held up because iced lacked features Veloren needed [re-read] — [devblog 89](https://veloren.net/blog/devblog-89/)
- Late 2020: main menu and character selection move to iced with a **custom renderer on Veloren's own rendering abstraction**, chosen for control and so that a renderer change (to wgpu) would not force a UI crate change; the HUD stays on conrod, to be converted piece by piece [re-read] — [devblog 94](https://veloren.net/blog/devblog-94/), [MR 1467](https://gitlab.com/veloren/veloren/-/merge_requests/1467) (ten months after the first commit)
- Stated motive: move to more actively developed crates; conrod was more mature than iced but updated rarely with no drive to fix gaps. Concern: conrod's widget ids keyed Veloren's text caching, and iced has none [re-read] — [devblog 100](https://veloren.net/blog/devblog-100/)
- 2021: an egui debug window (F7) [re-read] — [devblog 132](https://veloren.net/blog/devblog-132/)
- Today (master): conrod_core from Veloren's own fork; `iced_native` 0.4 from a fork last committed 2023-08; egui 0.33 as an optional feature left out of published release builds; glyph_brush for text; gilrs for gamepads; wgpu 27 [re-read] — [voxygen/Cargo.toml](https://gitlab.com/veloren/veloren/-/blob/master/voxygen/Cargo.toml), [iced fork](https://github.com/Imberflur/iced/tree/veloren-winit-0.28)
- "Convert hud chat to use iced" is open since 2020-12 [re-read] — [#897](https://gitlab.com/veloren/veloren/-/issues/897)
- 2026: a hand-made rich text layer for conrod (inline images, mainly controller button prompts) was merged [re-read] — [MR 5305](https://gitlab.com/veloren/veloren/-/merge_requests/5305); "migrate to iced 0.14" is an untouched draft since April [re-read] — [MR 5298](https://gitlab.com/veloren/veloren/-/merge_requests/5298)
- Open: full controller support since 2022 [re-read] — [#1730](https://gitlab.com/veloren/veloren/-/issues/1730); a 2026-08 request notes Persian/Arabic need right-to-left and shaping the game lacks [re-read] — [#2204](https://gitlab.com/veloren/veloren/-/issues/2204)

**Other games and programs**
- A Rust game studio's retrospective (2024 [recalled date]): they built most UI in egui, found it suboptimal and confusing but with a good painter for custom drawing; found Bevy UI painful; wanted animation, sprites, shaders and effects, and saw no Rust library aiming to be good at game UI [re-read] — [LogLog Games](https://loglog.games/blog/leaving-rust-gamedev/)
- yakui lists MEANWHILE IN SECTOR 80, a zombie demo and CyberGate [re-read] — [README](https://github.com/SecondHalfGames/yakui)
- egui: development sponsored by Rerun, whose viewer is its showcase app [re-read] — [README](https://github.com/emilk/egui)
- iced: the COSMIC desktop's toolkit `libcosmic` (MPL-2.0) is built on it [re-read] — [libcosmic](https://github.com/pop-os/libcosmic)
- Taffy: used by Servo, Blitz, Bevy, Slint, Zed (GPUI) and Lapce (Floem) [re-read] — [README](https://github.com/DioxusLabs/taffy)
- Bevy moved its text from cosmic-text to Parley in 0.19, calling both solid and Parley better documented and somewhat nicer to use [re-read] — [Bevy 0.19](https://bevy.org/news/bevy-0-19/)
- AccessKit: used by egui, Bevy, Masonry, Vizia, Blitz, and the Godot engine [re-read] — [egui Cargo.toml](https://github.com/emilk/egui/blob/main/Cargo.toml), [bevy_ui](https://github.com/bevyengine/bevy/blob/v0.20.1/crates/bevy_ui/Cargo.toml), [Masonry](https://github.com/linebender/xilem/tree/main/masonry), [Vizia](https://github.com/vizia/vizia/blob/main/Cargo.toml), [Blitz](https://github.com/DioxusLabs/blitz/blob/main/Cargo.toml), [Godot driver](https://github.com/godotengine/godot/tree/master/drivers/accesskit)
- RmlUi lists The Thing: Remastered and Killing Time: Resurrected (Nightdive), ROSE Online, Unvanquished, TruckersMP and others [re-read] — [readme gallery](https://github.com/mikke89/RmlUi)
- NoesisGUI: its site carries a Larian testimonial about Baldur's Gate 3 and lists Tomb Raider: Legacy of Atlantis [re-read] — [noesisengine.com](https://noesisengine.com)
- Gameface: Firaxis used it in Civilization VII for one UI across PC, consoles and handhelds, reporting quick onboarding thanks to HTML/CSS, integration into their own engine, Chrome Inspector profiling, and hopes for UI modding (a vendor-published case study) [read] — [case study](https://coherent-labs.com/blog/casestudies/firaxis-case-study/)

### Inferences
- Veloren's one durable good decision was putting its own renderer under the UI library: the gfx-to-wgpu move did not force a UI change. [inference]
- A big hand-written HUD in a library's widget API is the part that cannot be migrated cheaply. An engine-owned UI description between game content and any library protects exactly this. Confidence medium-high. [inference]
- Commercial game middleware that wins on modding (Gameface, Noesis, RmlUi) does so with markup plus styles that content authors edit; that is the design idea to copy even where the code cannot be used. [inference]

### Gaps
- No developer statement found from 2022-2026 on why the Veloren HUD migration stopped, or on any plan beyond the draft MR. GitLab discussion threads need authentication and Discord was not searched.
- No 2025-2026 postmortem of a shipped Rust game about its UI library was found (searched; also nothing on Tiny Glade's UI).

## 5. Using one part only, and the write-versus-adopt picture

### Takeaway
Layout (Taffy), text (Parley or cosmic-text, with parts below them) and accessibility (AccessKit) are cleanly separable; widgets mostly are not. The evidence favours the engine owning the UI schema, widgets, focus and drawing, and adopting those three underneath.

### Cited Findings
| Part | Usable alone | Notes | Source [re-read] |
|---|---|---|---|
| Layout | Taffy; Yoga (C++); Clay (C); morphorm | Taffy is designed as a dependency of other UI libraries | [Taffy](https://github.com/DioxusLabs/taffy) |
| Font reading, outlines | skrifa (MIT OR Apache-2.0, 0.50.0, 2026-11) | | [crates.io](https://crates.io/crates/skrifa) |
| Shaping only | harfrust (0.16.2, 2026-11), a HarfBuzz port | | [crates.io](https://crates.io/crates/harfrust), [Parley README](https://github.com/linebender/parley) |
| Shaping + raster | swash | no layout | [swash](https://github.com/dfrg/swash) |
| Shaping + layout + fallback + editing | Parley + Fontique | bring a rasteriser | [Parley](https://github.com/linebender/parley) |
| All text, including raster | cosmic-text | | [cosmic-text](https://github.com/pop-os/cosmic-text) |
| Raster + naive layout | fontdue | no shaping | [fontdue](https://github.com/mooman219/fontdue) |
| Text into a wgpu pass | glyphon | tied to a wgpu major | [glyphon](https://github.com/grovesNL/glyphon) |
| 2D vector drawing | vello_cpu, vello_gpu | | [Vello](https://github.com/linebender/vello) |
| Accessibility | AccessKit | any toolkit drawing its own UI | [AccessKit](https://github.com/AccessKit/accesskit) |
| Widget engine without widgets | masonry_core; yakui-core | | [masonry_core](https://github.com/linebender/xilem/tree/main/masonry_core), [yakui](https://github.com/SecondHalfGames/yakui) |
| Style + layout without windowing | blitz-dom | beta | [Blitz](https://github.com/DioxusLabs/blitz) |

- egui states modularity (using small parts) as a goal, while saying it has not reached all its goals [re-read] — [README](https://github.com/emilk/egui)
- egui 0.38 uses accesskit 0.25.2 with accesskit_winit 0.34.2 on winit 0.30.13, so that adapter line works with the engine's winit 0.30 [re-read] — [egui Cargo.toml](https://github.com/emilk/egui/blob/main/Cargo.toml)

### Inferences
My opinion, with confidence levels:
- **Own** (confidence high): the data schema the server sends and data packs author, events back, the widget set, focus and gamepad navigation, theming, and drawing. Reasons: a third-party format must stay stable for years while every library above ships breaking changes; a library's markup would become the mod API; gamepad focus is missing or weak in most candidates anyway; and the engine already draws its own rectangles.
- **Adopt a text stack** (high that something should be adopted, since shaping, bidi, fallback and IME are not worth writing; medium on which). Parley + Fontique + skrifa with an own atlas: best documented per Bevy, has composition methods, active, but pre-1.0 with monthly releases and no rasteriser. cosmic-text: more complete in one crate with an editor, slower recent release pace, no composition API seen. Prototype both against the whole-pixel screenshot test with a bundled pixel font before choosing; both have bitmap-font rough edges.
- **Adopt AccessKit** (high): small, separable, the de facto standard, and cheapest if widget ids are stable from the start. Design the schema with roles and labels now so packs cannot omit them later.
- **Taffy: adopt only if** packs need flex or grid (medium). It gives modders web-familiar layout, but its style model changes between releases, so map the engine's own layout fields onto it rather than exposing `taffy::Style` on the wire. The current tiny tree does not need it yet.
- **egui: reasonable for developer tools only** (medium-high), feature-gated like Veloren's, not for player-facing or pack-defined UI: no bidi, pixel-font blur, snapshot tolerance, frequent breaking releases, and it brings its own fonts and look.
- **Slint** is the strongest "whole solution" on licence-permitted paper (run-time interpreter, accessibility, IME, CPU renderer), but it owns rendering, locks the combination to GPL-3.0-only, has no gamepad input, and would make `.slint` the mod format (medium).
- **Do not adopt** iced (released version on old wgpu, no accessibility, weak button focus), bevy_ui (drags in Bevy), Blitz as yet (beta; the one to watch if an HTML/CSS mod format ever appeals), or any browser engine (size, JavaScript, GPU interop) (medium-high).
- **Copy ideas from**: RmlUi (data binding, spatial navigation, replaceable font engine, styles apart from structure), Masonry (central handling of focus and accessibility events, headless harness with controlled time), AccessKit (tree-with-ids and incremental updates, which resembles a server-message-driven UI).

### Gaps
- No measurements: compile time, binary size, dependency count and run-time cost of any option are unmeasured here.
- IME on winit 0.30 itself (preedit and commit events) was not researched; whichever text stack is chosen relies on it [recalled].
