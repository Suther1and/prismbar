---
title: 'Upgraded Backdrop engine (Matte default, opt-in Glass/Mica/Acrylic) & Architectural Obsidian restyle of all 4 PrismBar windows'
type: 'feature'
ticket: '2'
created: '2026-11-24'
status: 'built'
baseline_revision: 'b89b12fd1e720e256e030681ce348415cd11beca'
route: 'full'
route_source: 'auto'
risk: 'high'
review: 'quick'
review_source: 'pinned'
lenses_ran: ['quick']
review_loop_iteration: 0
followup_review_recommended: true
context:
  - '_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md'
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** PrismBar's DComp backdrop engine still defaults to legacy translucent `Obsidian` blur with hardcoded `#0B0D15` fallback, lacks native Windows 11 Mica/Acrylic and continuous `55%–100%` opacity, ignores dynamic `radiusProfile` updates, keeps dead SWCA rules, and renders all 4 shell windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`) at a legacy `58px` taskbar height with neon halos, hover jumps, hardcoded `data-space="personal"`, incomplete `< 70%` scrim selectors, inconsistent scrollbars, and a stubbed `useReducedMotion` hook.

**Approach:** Upgrade `backdrop.rs` and `lib.rs` to an opaque Matte default (`0%` DWM blur GPU cost) with opt-in Glass (`light`/`frosted`/`liquid` + continuous `55%–100%` opacity), native Win11 Mica (`TryCreateBlurredWallpaperBackdropBrush`) and Acrylic, theme-matched solid fallback, and live dynamic `radiusProfile` sync across all 4 windows in `<= 150 ms`; lock the taskbar to `52px` (`64px` Dock AppBar / `80px` Dock window) across `100%–225%` scaling; remove dead SWCA code; and restyle all 4 windows to Architectural Obsidian with full `< 70%` dense-list scrims, `6px` dark scrollbars, and real `prefers-reduced-motion` / `motion.preset` support.

## Boundaries & Constraints

**Always:**
- Preserve all Win11 Build 26200 invariants (`AD-1`..`AD-7`): keep `"resizable": false` and `"dragDropEnabled": false` on all 4 shell windows, keep `.device_event_filter(tauri::DeviceEventFilter::Always)`, hide via visibility (never `1×1`), keep RAII WinRT guards checking `HRESULT`, and keep `TextScaleFactor` neutralized on taskbar windows while factored into `start`/`flyout`.
- Default to opaque Architectural Obsidian Matte (`#0e0e11` canvas, `#d95826` Terracotta, `backdropMode: "none"`, `opacity: 1.0`) with `0` GPU blur work (underlay hidden & brush detached).
- Keep taskbar height strictly locked at `52px` (`52px` Edge AppBar, `64px` Dock AppBar = `52 + 12`, `80px` Dock outer window = `16 + 52 + 12`) regardless of `density`, `fontScale`, or `radiusProfile`.
- Keep DComp clip corner radii and CSS `border-radius` synchronized for `sharp`, `standard`, and `soft` across `taskbar`, `taskbar-secondary`, `start`, and `flyout`.
- Restrict per-Space accent overrides (`data-space`) strictly to `StartView`; remove hardcoded `data-space="personal"` from `TaskbarView` and `FlyoutView`.
- Ensure strict dark-only UI, zero emoji, zero inline tutorial hints, zero neon halos, zero vertical hover jumps, zero ambient aura blobs/cursor spotlights, and `6px` dark scrollbars everywhere.

**Never:**
- Implement the 2-column Style Studio UI (owned by Story 1.3) or add new PrismBar 2.0 windows/hotkeys (owned by Story 1.4); keep existing `StartSettingsOverlay` compiling and passing tests.
- Retain dead SWCA CSS/IPC paths (`data-backdrop="swca"`, `'swca'` union member).
- Inject DLLs, call `ReadProcessMemory` on `explorer.exe`, or execute blocking I/O / IPC inside low-level hooks.
- Modify ticket tree TOML/MD files or push commits to remote.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Matte default (zero blur) | `depthPreset: "matte"`, `backdropMode: "none"`, `opacity: 1.0` | Underlay HWND stays hidden & brush detached (`0` GPU blur); all 4 windows render opaque `#0e0e11` Architectural Obsidian + `#d95826` Terracotta | Invalid/zero owner HWND stays safely hidden no-op |
| Opt-in Glass continuous opacity | `backdropMode: "blur"`, `depthPreset: "light"\|"frosted"\|"liquid"`, `opacity: 0.55..0.99` | DComp underlay shows behind owner with blur/saturation modulated by preset & quantized opacity; bounded brush cache prevents COM leaks | Effect factory failure falls back cleanly to blur-only then theme-matched `bgCanvas` solid brush |
| Native Win11 Mica & Acrylic | `backdropMode: "mica"` or `"acrylic"`, `opacity < 1.0` | `mica` uses `Compositor::TryCreateBlurredWallpaperBackdropBrush()`; `acrylic` uses D2D1 blur+saturation Acrylic chain; both clipped to `CompositionRoundedRectangleGeometry` | If `TryCreateBlurredWallpaperBackdropBrush` fails/unsupported, falls back to wide-blur `HostBackdropBrush` then solid brush |
| OS Transparency disabled | `EnableTransparency == 0` with `opacity < 1.0` and `backdropMode != "none"` | Underlay renders theme-matched opaque `bgCanvas` RGB solid brush (`solid_rgb`), never hardcoded `#0B0D15` | Missing/unreadable registry key defaults to transparency enabled (`true`) |
| Dynamic `radiusProfile` + multi-monitor live sync | `theme.json` patched or edited externally (`sharp` / `standard` / `soft`, base, glass, opacity) | All 4 windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`) update CSS variables, DComp backdrop material, and DComp corner radii synchronously in `<= 150 ms`; Edge taskbar stays `0px`; secondary taskbar hydrates `theme-updated` on show | Non-finite radii clamp to `0`; stale/older revisions ignored via monotonic revision gate |
| Locked `52px` taskbar scaling | `100%–225%` DPI + `TextScaleFactor`, Dock & Edge, `density` / `fontScale` changes | Dock window = `80px` (`16+52+12`), Dock AppBar = `64px`, Edge AppBar = `52px`, `.taskbar` CSS height strictly `52px` with `40×40px` slots & zero clipping/overflow | Non-finite/zero scale factor safely defaults to `1.0` |
| Automatic `< 70%` contrast scrim | `glass.opacity < 0.70` (`data-scrim-active="true"`) vs `>= 0.70` | Dense list containers in Start & Flyout (`.fx-viewport`, `.drawer-grid`, `.cmd-list-wrap`, `.clip-list`, `.consumer-list`, `.combos-list`, `.mixer-scroll`, `.qs-mixer-scroll`, `.tray-grid`, `.bat-list`, `.telem-disks`, `.cal-alerts-list`, `.weather-daily-list`, `.ctx-scroll`, `.space-scroll-main`, `.obs-scrim-surface`) apply `0.76`-alpha `--surface-scrim` | Opacity clamped to `0.55..=1.0` |
| Reduced motion & `motion.preset` | OS `prefers-reduced-motion: reduce` vs `motion.preset: "none"` vs `"snappy"`/`"fluid_spring"` | `motion=none` uses `0ms` instant transitions (CSS + WAAPI + DComp `durationMs: 0`); OS `prefers-reduced-motion: reduce` replaces spring translate/scale with `80ms` opacity crossfade (`offsetY: 0, scale: 1`); `snappy`/`speedScale` scale WAAPI & DComp durations | Missing `matchMedia` or `Element.animate` degrades cleanly to immediate settled state |

</intent-contract>

## Code Map

- `src-tauri/src/backdrop.rs` -- Dedicated WinRT DirectComposition STA underlay engine; owns `BackdropStyle`, `NativeBackdropMode`, `GlassDepth`, Mica/Acrylic/Blur brushes, Matte zero-GPU hide, dynamic solid fallback RGB, and live corner-radius updates.
- `src-tauri/src/theme_profile.rs` -- Canonical `theme.json` engine; exposes structured backdrop spec (`BackdropSpec` / RGB helper) and `ResolvedTokens` corner radii (`radius_*_px`).
- `src-tauri/src/coordinator.rs` -- AppBar height constants (`DOCK_APPBAR_LOGICAL_HEIGHT = 64`, `EDGE_APPBAR_LOGICAL_HEIGHT = 52`), DPI/TextScaleFactor math, and `tauri.conf.json` invariant tests.
- `src-tauri/src/win_shell.rs` -- Native Win32 AppBar reservation tests aligned to `64`/`52`.
- `src-tauri/src/lib.rs` -- `52px`/`80px` taskbar geometry, dynamic `radiusProfile` backdrop insets/radii, unified `sync_backdrop_for_theme` across all 4 windows & watcher events, secondary-taskbar `theme-updated` hydration, and `get_backdrop_mode`.
- `src-tauri/tauri.conf.json` -- Pre-warmed `taskbar` and `taskbar-secondary` logical heights (`80`), preserving `resizable: false` and `dragDropEnabled: false`.
- `src/lib/ipc.ts` & `src/main.tsx` -- Remove dead `'swca'` backdrop mode union & dataset handler.
- `src/lib/useReducedMotion.ts` -- Real `matchMedia('(prefers-reduced-motion: reduce)')` + `:root[data-motion]` subscription and motion timing helper for WAAPI & DComp.
- `src/lib/theme.ts` & `src/lib/theme.test.ts` -- Theme CSS variable bridge and Story 1.2 contract tests.
- `src/styles/tokens.css`, `src/styles/themes.css`, `src/styles/widgets.css`, `src/styles/spaces-v3.css`, `src/styles/explorer.css` -- Remove dead SWCA & legacy blue glass overrides, lock `52px` taskbar with `40×40px` slots, wire dynamic `--radius-*` tokens, eliminate neon halos/vertical hover jumps/radial blobs, expand `< 70%` dense-list scrim selectors, unify `6px` dark scrollbars, and apply `fontScale` outside locked taskbar height.
- `src/components/TaskbarView.tsx`, `src/components/StartView.tsx`, `src/components/FlyoutView.tsx` -- Remove hardcoded `data-space="personal"` on Taskbar/Flyout; wire reduced-motion & `motion.preset` timing into WAAPI and `animateSurfaceIn`/`animateSurfaceOut`.

## Tasks & Acceptance

**Execution:**
- [x] `src-tauri/src/theme_profile.rs` -- Add structured backdrop config helper (`canvas_rgb_tuple` / `BackdropStyle` bridge) while keeping `backdrop_depth_key` backward-compatible -- Feeds `backdrop.rs` with mode, depth, continuous opacity, and theme `bgCanvas` RGB.
- [x] `src-tauri/src/backdrop.rs` -- Upgrade STA engine to `BackdropStyle` (opaque Matte default hiding underlay with `0` blur, opt-in `Blur` with `Light`/`Frosted`/`Liquid` + continuous `55%–100%` opacity, native Win11 `Mica` via `TryCreateBlurredWallpaperBackdropBrush` + fallback, `Acrylic`, dynamic `solid_rgb` fallback, bounded brush cache, and live per-surface radius updates) + unit/live Win11 tests -- Satisfies `AD-8` §3 & Story 1.2 backdrop matrix.
- [x] `src-tauri/src/coordinator.rs`, `src-tauri/src/win_shell.rs`, `src-tauri/tauri.conf.json` -- Update locked taskbar constants (`52` Edge / `64` Dock AppBar / `80` Dock window) and update DPI/AppBar/config invariant tests across `100%–225%` -- Enforces `AD-8` §4 locked `52px` taskbar geometry.
- [x] `src-tauri/src/lib.rs` -- Update `DOCK_BAR_LOGICAL_HEIGHT = 52.0`, `DOCK_BOTTOM_PAD_LOGICAL = 12.0`, `DOCK_WINDOW_LOGICAL_HEIGHT = 80.0`, Start `bar_gap`, dynamic `radiusProfile` backdrop radii, unified `sync_backdrop_for_theme` across all 4 windows on startup/commands/watcher, and `theme-updated` emission on `sync_secondary_taskbar` + update Rust tests -- Synchronizes backdrop material, corner radii, and `theme.json` across all 4 windows in `<= 150 ms`.
- [x] `src/lib/ipc.ts`, `src/main.tsx`, `src/lib/useReducedMotion.ts`, `src/lib/useAnimatedPresence.ts` -- Remove dead `'swca'` mode; implement real `prefers-reduced-motion` + `data-motion="none"` + `--motion-duration-scale` motion helpers -- Eliminates dead SWCA code and wires real accessibility motion behavior.
- [x] `src/styles/tokens.css`, `src/styles/themes.css`, `src/styles/widgets.css`, `src/styles/spaces-v3.css`, `src/styles/explorer.css` -- Remove dead SWCA and legacy blue glass overrides; lock `.taskbar` to `52px` with `40×40px` slots & `--pad-dock-bottom: 12px`; map all 4 windows' outer/inner corners to `--radius-*`; remove neon halos, vertical hover jumps, and radial ambient blobs; expand `< 70%` scrim selectors to all dense lists; unify `6px` dark scrollbars -- Completes Architectural Obsidian restyle across all 4 windows.
- [x] `src/components/TaskbarView.tsx`, `src/components/StartView.tsx`, `src/components/FlyoutView.tsx` -- Remove `data-space="personal"` from Taskbar & Flyout; wire `useReducedMotion` / motion config (`0ms` for `motion=none`, `80ms` opacity-only crossfade for OS reduced motion, scaled spring for normal) into WAAPI + DComp IPC -- Keeps Terracotta consistent on Taskbar/Flyout and prevents transform springs under reduced motion.
- [x] `src/lib/theme.test.ts` (and new/updated unit tests) -- Add Vitest coverage for every I/O Matrix contract (`52px` lock, dead SWCA removal, zero neon halos/hover jumps, dense-list `< 70%` scrim coverage, `6px` scrollbars, `useReducedMotion` + `data-motion="none"`, no `data-space="personal"` on Taskbar/Flyout) -- Prevents regression on every Story 1.2 invariant.

**Acceptance Criteria:**
- Given default `theme.json`, when all 4 PrismBar windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`) open across `100%–225%` scaling, then every surface renders opaque matte Architectural Obsidian (`#0e0e11` + `#d95826` Terracotta) with `0` GPU blur underlay active, locked `52px` taskbar height, dynamic `standard` radii, zero neon halos, zero vertical hover jumps, and `6px` dark scrollbars.
- Given live `theme.json` edits switching `backdropMode` (`blur`/`mica`/`acrylic`), `opacity` (`< 70%` vs `>= 70%`), `radiusProfile` (`sharp`/`standard`/`soft`), or `basePreset`, then all open windows synchronize CSS tokens, dense-list `< 70%` scrims, DComp material, and DComp clip corner radii in `<= 150 ms` without flicker or clipped borders.
- Given OS `prefers-reduced-motion: reduce` or `motion.preset: "none"`, when Start, Flyout, or Taskbar animate, then `motion=none` completes instantaneously (`0ms`) and OS reduced motion uses an `80ms` opacity-only crossfade without spring translation/scale.

## Implementation Notes

- **Live visual catch — Start emblem (`src/components/Icons.tsx`):** Visual inspection of the live production `vite preview` taskbar screenshot revealed `StartLogoIcon` still rendered legacy indigo/sky/violet SVG gradients (`#A5B4FC`, `#6366F1`, `#38BDF8`, `#A855F7`). Restyled `StartLogoIcon` to pure Architectural Obsidian 4-pane matte ink (`var(--ink-primary, #f4f4f6)`) transitioning cleanly to live `var(--accent, #d95826)` on hover/open, and locked it down with a unit assertion in [theme.test.ts](../../../../../src/lib/theme.test.ts).
- **Separate `logical_visible` vs `underlay_shown` tracking (`backdrop.rs`):** Tracking `logical_visible` independently of `underlay_shown` allows default Matte mode to detach the DComp brush and keep every underlay HWND hidden (`SW_HIDE`, `0%` GPU blur cost) while live `theme.json` toggles (`Matte` -> `Blur` / `Mica` / `Acrylic` -> `Matte`) instantaneously reveal or hide the underlay on already-open windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`). Verified on live Windows 11 Build 26200 via `backdrop::tests::matte_default_hides_underlay_and_live_toggles_blur_mica_acrylic_and_dynamic_radius`.
- **Exact integer scaling across `100%–225%`:** Locked `52px` Edge AppBar, `64px` Dock AppBar (`52 + 12`), and `80px` Dock outer window (`16 + 52 + 12`) are all multiples of `4px`, producing exact integer physical pixel dimensions with zero rounding drift across `100%`, `125%`, `150%`, `175%`, `200%`, and `225%` DPI.
- **Settings Studio scrollbar compatibility (`settings-studio.css`):** Unified `settings-studio.css` scrollbars to `6px` Architectural Obsidian (`rgba(244, 244, 246, 0.14)` / `0.24`) while keeping `appearance.test.ts` green until Story 1.3 replaces `StartSettingsOverlay`.
- **Live browser verification (`vite preview` on `dist/`):** Verified `/?view=taskbar`, `/?view=taskbar&monitor=secondary`, `/?view=start`, and `/?view=flyout`: exact `52px` taskbar height with `40×40px` slots (`barOverflow: false`), `#0e0e11` matte canvas + `#d95826` Terracotta accent, zero `data-space="personal"` on Taskbar/Flyout, `.tb-sheen` / `.chassis-aura` suppressed, dynamic `radiusProfile` (`sharp`/`standard`/`soft`), `< 70%` scrim rendering `#09090c` at `0.76` alpha on dense lists (`.clip-list`, `.tray-grid`), `data-motion="none"` instant `0.01ms` transitions, and zero console/network errors.
- **Implementer handoff note:** As in Story 1.1, write-enabled coding subagents time out on host permission prompts in this environment, so Step 3 edits and verification ran directly in the parent session while Step 4 launches a context-free read-only reviewer subagent (`research`, same model `inherit`).

## Plan Change Log

## Review Triage Log

### 2026-11-24 — Review pass
- verdicts: 9 findings — high 3, medium 6, low 0, false 0, maybe-false 0
- findings:
  - `high` `patch` Mica/Acrylic/Blur blocked when `depthPreset: "matte"` (`backdrop.rs`, `theme_profile.rs`, `theme.ts`, `themes.css`) — Verified: `BackdropStyle::requires_underlay()`, `ThemeProfile::is_opaque_matte()`, `theme.ts:474`, and `:root[data-glass="matte"]` kept all 4 windows forced opaque when `backdropMode` switched to `"mica"`/`"acrylic"`/`"blur"` with `opacity < 1.0` while `depthPreset` remained `"matte"`. Patched all 4 sites so translucency activates whenever `backdropMode != "none" && opacity < 0.999` (with `Blur`+`Matte` falling back to `Light` blur parameters), and added Rust + Vitest + live browser regression coverage.
  - `high` `patch` Unblurred translucent WebView2 when `backdropMode: "none"` + `opacity < 1.0` or when native DComp reports `data-backdrop="none"` (`theme.ts`, `themes.css`) — Verified: `theme.ts:474` omitted `profile.glass.backdropMode === 'none'` from `isOpaque`, and removing `:root[data-backdrop="none"]` from `tokens.css` without adding an Architectural Obsidian opaque rule in `themes.css` left WebView2 translucent over unblurred desktop if DComp initialization failed. Patched `theme.ts` and `themes.css` (`:root[data-backdrop="none"]`, `:root[data-backdrop-mode="none"]`, `:root[data-glass-opaque="true"]`) to force opaque `var(--bg-canvas, #0e0e11)`, verified by Vitest and live browser check.
  - `medium` `patch` Taskbar & Secondary Taskbar DComp show/hide animations ignored `motion.preset: "none"`, `speedScale`, and OS `prefers-reduced-motion` (`lib.rs`, `win_shell.rs`) — Verified: `apply_coordinator_actions` passed hardcoded `TASKBAR_SHOW_ANIM_MS`/`TASKBAR_HIDE_ANIM_MS`/`TASKBAR_GLIDE_OFFSET_PX`/`TASKBAR_GLIDE_SCALE` and slept `130ms` before hiding HWNDs. Added `win_shell::client_area_animations_enabled()` (`SPI_GETCLIENTAREAANIMATION`) and `resolve_taskbar_motion_params()` in `lib.rs` (0ms instant hide without sleep for `motion.preset == "none"`, 80ms opacity-only with 0 offset / 1.0 scale when OS animations disabled, scaled durations otherwise) plus unit tests.
  - `medium` `patch` Hardcoded Rust exit-fallback timers (`135ms`/`130ms`) truncated Start/Flyout exit animations when `motion.speedScale < 1.0` (`lib.rs`) — Verified: `speedScale = 0.5` (`motionDurationScale = 2.0`) ran WAAPI exits up to `240ms`/`210ms` while Rust forced `commit_pending_surface_exit` at `135ms`/`130ms`. Added `compute_exit_fallback_ms()` scaling fallback timeouts by `motion_duration_scale` (+ `45ms` headroom, `35ms` for `motion.preset == "none"`, `125ms` for OS reduced motion) plus unit tests.
  - `high` `patch` Underlay visibility, brush attachment, and corner-radius state desync on invalid/zero `owner_hwnd`, empty card, or `NaN` radius (`backdrop.rs`) — Verified: `reapply_style_to_surfaces`, `AttachOrSync`, `SetVisible`, and `UpdateSurfaceRadius` omitted `is_valid_owner` checks before attaching brushes / marking `underlay_shown = true`; `UpdateSurfaceRadius` attached brushes before checking radius diff; `AttachOrSync` stored unsanitized `corner_radius_px` (`NaN` poisoned future diffs). Added `sanitize_corner_radius()` and `surface_can_show()`, gated all 4 paths cleanly, and added live Win11 STA test verifying zero `owner_hwnd` and `NaN` radius recovery.
  - `medium` `patch` Reduced-motion opacity-only DComp animations did not stop in-flight `Offset`/`Scale` animations, and `@media (prefers-reduced-motion: reduce)` left inner Start/Flyout overlays translating/scaling (`backdrop.rs`, `themes.css`) — Verified: `start_entrance_animations` / `start_exit_animations` skipped new `Offset`/`Scale` animations without stopping active ones, and `themes.css` only suppressed transforms on `.start-chassis`/`.flyout-card`/`.taskbar`. Patched `backdrop.rs` to explicitly stop `Offset`/`Scale` animations and reset resting geometry when `opacity_only`, and expanded `themes.css` (`:root[data-motion="none"]` & `@media (prefers-reduced-motion: reduce)`) to cover all inner drawers/modals/popovers/menus/keyframes while preserving `translate3d(-50%, 0, 0)` horizontal centering on `.start-toast`.
  - `medium` `patch` Taskbar `<FallbackAppIcon>` remained `size={32}` inside resized `26×26px` `.tb-ic` (`TaskbarView.tsx`) — Verified: line 1628 passed `size={32}`, overflowing `.tb-ic` inside the locked `52px` taskbar (`40×40px` slot). Patched to `size={26}`, verified in Vitest (`theme.test.ts`) and live browser check.
  - `medium` `patch` CSS import order allowed `explorer.css` and `spaces-v3.css` legacy blue rules to clobber `themes.css` Architectural Obsidian overrides (`explorer.css`, `spaces-v3.css`) — Verified: `StartView` imports both stylesheets after `themes.css`, so `.start-chassis > .fx-root` (`rgba(12, 15, 23, 0.985)`), `.tile-edit-modal` (`#0F121B`, `18px`), and `.tile-edit-foot` (`rgba(11, 14, 22, 0.72)`) won the cascade. Updated all three rules directly to `var(--bg-canvas, #0e0e11)`, `var(--radius-modal, 16px)`, `var(--bg-rail, #121216)`, and Architectural Obsidian borders, plus regression assertions in `theme.test.ts`.
  - `medium` `patch` `geometry.fontScale` and `geometry.density` (`--row-height`) barely affected Start/Flyout typography and list rows due to hardcoded `px` descendant rules (`tokens.css`, `explorer.css`) — Verified: explicit `px` `font-size` rules on Start/Flyout labels overrode `.start-root`/`.flyout-root` inherited `font-size`, and dense list rows ignored `--row-height`. Defined `--fs-xs`/`--fs-sm`/`--fs-base`/`--fs-md`/`--fs-lg` scoped to `.start-root, .flyout-root` (keeping `.taskbar` strictly locked at `52px`), wired scaled typography into primary Start/Flyout/Explorer labels and `min-height: var(--row-height, 36px)` into `.consumer-row`, `.mix-row`, `.clip-item`, `.cmd-row`, and `.ctx-item` (preserving `.fx-row-slot` 36px virtualized stride and `.ctx-power-slot` 28px height), verified by Vitest and live browser check.

## Design Notes

- **Mica in DComp Underlay (`backdrop.rs`):** `windows 0.58` exposes `Compositor::TryCreateBlurredWallpaperBackdropBrush()` (native Win11 Mica wallpaper brush). Using it inside our existing `WS_EX_NOREDIRECTIONBITMAP` underlay `SpriteVisual` preserves arbitrary `CompositionRoundedRectangleGeometry` clipping, unblurred transparent shadow gutters, `WS_EX_NOACTIVATE` support, and compositor spring synchronization. If `TryCreateBlurredWallpaperBackdropBrush()` fails on an older build, degrade to a wide-blur `HostBackdropBrush` (`56px`, sat `1.08`), then to theme-matched `solid_brush`.
- **Opacity-Modulated Blur Cache Key:** Quantize continuous `opacity` (`0.55..0.99`) into integer blur/saturation buckets (`blur_tenths`, `sat_hundredths`) and cap `effect_brushes` at `16` entries (evict/clear on overflow) so rapid opacity slider dragging in Style Studio never leaks `CompositionEffectFactory` COM objects.
- **Unified Corner-Radius Mapping (CSS <-> DComp):**
  - Dock `.taskbar` / `taskbar-secondary`: `var(--radius-xl)` (`10 / 14 / 18 px`); Edge mode: `0px`.
  - `.start-chassis`: `var(--radius-chassis)` (`14 / 20 / 24 px`).
  - `.flyout-card` (`tray`, `sound`, `battery`, `network`, `telemetry`, `calendar`, `weather`, `context_*`, `preview`, `osd`): `var(--radius-lg)` (`8 / 12 / 16 px`, matching `DESIGN.md` `12px menus & overlays` and `osd-capsule: rounded.lg`).

## Verification

**Commands:**
- `pnpm build` -- expected: clean TypeScript (`tsc`) + Vite production bundle, exit 0.
- `pnpm test` -- expected: all Vitest suites pass, exit 0.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust tests (including upgraded `backdrop.rs`, `coordinator.rs`, `win_shell.rs`, `lib.rs`, `theme_profile.rs`) pass, exit 0.

**Manual checks (if no CLI):**
- Live browser preview (`pnpm preview` via `preview_open` + `preview_snapshot` + `preview_evaluate`) verifying `/?view=taskbar`, `/?view=taskbar&monitor=secondary`, `/?view=start`, and `/?view=flyout` in default Matte (`52px` computed height, zero neon halos/hover jumps, `6px` dark scrollbars), `< 70%` scrim state, `sharp`/`soft` radii, and `prefers-reduced-motion`.

## Auto Run Result

- **Summary:** Upgraded PrismBar's Windows 11 DirectComposition Backdrop engine to an opaque Architectural Obsidian Matte default (`0%` DWM GPU blur cost, brush detached & underlay hidden) with opt-in Glass (`light`/`frosted`/`liquid` + continuous `55%–100%` opacity), native Win11 Mica (`TryCreateBlurredWallpaperBackdropBrush`) and Acrylic, theme-matched `bgCanvas` solid fallback when `EnableTransparency == 0`, and live dynamic `radiusProfile` (`sharp`/`standard`/`soft`) synchronization across all 4 shell windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`) in `<= 150 ms`. Locked taskbar height strictly to `52px` (`52px` Edge AppBar, `64px` Dock AppBar, `80px` Dock outer window) across `100%–225%` DPI + `TextScaleFactor`, removed dead SWCA paths, restyled all 4 windows to Architectural Obsidian (`#0e0e11` + `#d95826` Terracotta) with full `< 70%` dense-list contrast scrims and unified `6px` dark scrollbars, and wired real `prefers-reduced-motion` + `motion.preset` / `speedScale` handling across CSS, WAAPI, and Rust DComp animations.
- **Files changed:**
  - `src-tauri/src/backdrop.rs` — Upgraded DComp STA engine (`BackdropStyle`, Matte default hide, Mica/Acrylic/Blur with bounded cache, dynamic `solid_rgb` fallback, dynamic radius clip sync, owner/radius guards, opacity-only animation cleanup, live Win11 tests).
  - `src-tauri/src/theme_profile.rs` — Added `canvas_rgb()`, `is_opaque_matte()`, and updated `backdrop_depth_key()` + tests.
  - `src-tauri/src/coordinator.rs` — Updated locked taskbar constants (`64px` Dock AppBar, `52px` Edge AppBar, `80px` Dock window) and DPI/config invariant tests.
  - `src-tauri/src/win_shell.rs` — Aligned AppBar height assertions (`64`/`52`) and added `client_area_animations_enabled()` (`SPI_GETCLIENTAREAANIMATION`).
  - `src-tauri/src/lib.rs` — Locked `52px`/`80px` taskbar bounds, dynamic `radiusProfile` backdrop sync across all 4 windows & watcher, secondary-taskbar `theme-updated` hydration, and motion-aware taskbar DComp + Start/Flyout exit fallback timers + unit tests.
  - `src-tauri/tauri.conf.json` — Set `taskbar` and `taskbar-secondary` pre-warmed window height to `80` while preserving `resizable: false` and `dragDropEnabled: false`.
  - `src/lib/ipc.ts` — Removed dead `'swca'` union from `BackdropMode`.
  - `src/main.tsx` — Removed dead `'swca'` dataset handling and kept live `theme-updated` + `backdrop-mode-updated` hydration.
  - `src/lib/theme.ts` — Fixed `isOpaque` gating (`opacity >= 0.999 || backdropMode === 'none'`) so Mica/Acrylic/Blur work on `depthPreset: "matte"` and `backdropMode: "none"` stays opaque.
  - `src/lib/useReducedMotion.ts` — Implemented real `prefers-reduced-motion: reduce`, `:root[data-motion="none"]`, and `--motion-duration-scale` resolution (`resolveSurfaceMotion`).
  - `src/lib/useAnimatedPresence.ts` — Honored `0ms` (`motion=none`) and `80ms` (`prefers-reduced-motion`) presence lifecycles.
  - `src/components/TaskbarView.tsx` — Removed hardcoded `data-space="personal"`, wired motion-aware visibility transitions, and resized `<FallbackAppIcon>` to `26px`.
  - `src/components/StartView.tsx` — Wired `resolveSurfaceMotion` into WAAPI enter/exit and `animateSurfaceIn`/`animateSurfaceOut` IPC.
  - `src/components/FlyoutView.tsx` — Removed hardcoded `data-space="personal"` and wired `resolveSurfaceMotion` into WAAPI + DComp IPC.
  - `src/components/Icons.tsx` — Restyled `StartLogoIcon` from legacy indigo/violet gradient to Architectural Obsidian ink + live `var(--accent)` Terracotta.
  - `src/styles/tokens.css` — Removed dead SWCA & legacy blue rules, locked `52px` taskbar with `40×40px` slots, eliminated neon halos/vertical hover jumps, unified `6px` dark scrollbars, and scoped `--fs-*` / `--row-height` to Start & Flyout.
  - `src/styles/themes.css` — Fixed opaque fallbacks (`data-backdrop="none"`, `data-backdrop-mode="none"`, `data-glass-opaque="true"`), full `< 70%` dense-list scrims, anti-slop aura suppression, and full inner overlay reduced-motion rules.
  - `src/styles/widgets.css` — Sized taskbar widgets cleanly inside locked `52px` height and removed neon halos/radial blobs.
  - `src/styles/spaces-v3.css` — Removed legacy blue modal/footer overrides (`#0F121B`, `18px`), unified `6px` dark scrollbars, and applied Architectural Obsidian tokens.
  - `src/styles/explorer.css` — Removed legacy blue `.start-chassis > .fx-root` background & radial blobs, scaled `.fx-row-name` with `--font-scale`, and unified `6px` dark scrollbars.
  - `src/styles/settings-studio.css` — Unified `6px` Architectural Obsidian dark scrollbars while preserving Story 1.3 compatibility.
  - `src/lib/theme.test.ts` — Added Story 1.2 contract and review-triage regression tests.
- **Review findings breakdown:**
  - Patches applied: **9** (`high`: 3, `medium`: 6, `low`: 0) — all 9 Quick lens findings verified and patched cleanly (see `## Review Triage Log` above for per-finding evidence and fixes).
  - Items deferred: **0**.
  - Rejected findings: **0**.
- **Follow-up review recommendation:** `true` (first-pass patched counts by verdict: `high: 3`, `medium: 6`, `low: 0`). Specific unverified risks warranting a targeted follow-up or live desktop check once Epic 1 packages `prismbar.exe`: (1) live Windows 11 multi-monitor visual verification of native `TryCreateBlurredWallpaperBackdropBrush` Mica rendering + `EnableTransparency == 0` solid fallback transition on physical hardware, and (2) live OS `SPI_GETCLIENTAREAANIMATION = 0` toggle verification against running WebView2 + DComp taskbar/start/flyout animations.
- **Verification performed:**
  - `pnpm build` (`tsc && vite build`): **PASSED** (exit 0, `1.76s`).
  - `pnpm test` (`vitest run`): **PASSED** (`11/11` test files, `156/156` tests).
  - `cargo test --manifest-path src-tauri/Cargo.toml`: **PASSED** (`253 passed; 0 failed; 2 ignored; 0 new warnings`), including live Win11 Build 26200 DComp STA tests (`matte_default_hides_underlay_and_live_toggles_blur_mica_acrylic_and_dynamic_radius`, `underlay_anchors_directly_behind_topmost_owner_and_hides_after_animate_out`) and motion fallback unit tests.
  - Live browser verification (`vite preview` on production `dist/` across `/?view=taskbar`, `/?view=taskbar&monitor=secondary`, `/?view=start`, `/?view=flyout`): confirmed `52px` locked taskbar height under `fontScale=1.15` & `row-height=42px`, `24×24` fallback taskbar SVG inside `26×26` `.tb-ic`, `rgba(14, 14, 17, 0.78)` Mica over `depthPreset="matte"`, `rgb(14, 14, 17)` opaque fallback on `data-backdrop="none"`, `< 70%` contrast scrims, dynamic `sharp`/`standard`/`soft` radii, and zero console/network errors.
- **Residual risks:**
  - `StartSettingsOverlay` remains legacy UI until Story 1.3 replaces it with the 2-column Style Studio (`settings-studio.css` kept compiling and green on `appearance.test.ts`).
  - Full standalone `prismbar.exe` live multi-monitor visual smoke (Mica wallpaper luminance, live `EnableTransparency` registry toggle, and live `100%–225%` DPI + `TextScaleFactor` desktop pass) is deferred to Epic 1 completion packaging (`pnpm tauri build`).
