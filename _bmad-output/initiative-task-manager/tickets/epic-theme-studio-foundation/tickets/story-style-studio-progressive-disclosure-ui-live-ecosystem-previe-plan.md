---
title: 'Style Studio (Студия стиля) progressive-disclosure UI, live ecosystem preview & Style Presets'
type: 'feature'
ticket: '3'
created: '2026-11-24'
status: 'built'
baseline_revision: 'e81afd9e3b1dad8cd24a0594b2d8790ec33dd040'
route: 'full'
route_source: 'auto'
risk: 'medium'
review: 'quick'
review_source: 'pinned'
lenses_ran:
  - 'quick'
review_loop_iteration: 0
followup_review_recommended: true
context:
  - '_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md'
  - 'AGENTS.md'
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** PrismBar Settings still renders legacy v3 Appearance controls (6 old theme cards, 4 old glass cards, 10 legacy swatches, and retired aura/hover-glow toggles) instead of the Architectural Obsidian 2-column **Студия стиля**, leaving users unable to edit the full 5-group `theme.json` model, preview ecosystem surfaces live while dragging sliders, manage custom **Пресеты стиля**, export/import theme JSON, or undo a 1-click reset.

**Approach:** Extend `theme_profile.rs`, `coordinator.rs`, `lib.rs`, and `macos/app.rs` with atomic preset CRUD (built-in + custom `presets[]`), theme JSON string/file-dialog export & import, explicit ecosystem snapshot sync, and `AD-15` `open_style_studio` / `consume_pending_handoff` routing; build the reusable `SegmentedControl` and progressive-disclosure 2-column `StyleStudio` component (`<= 6` top-level controls, collapsible «Тонкая настройка базы» and «Тонкая настройка», `< 16 ms` local slider preview + coalesced `<= 150 ms` `theme.json` writes, multi-module live preview with `< 70%` contrast-guard badge, custom presets CRUD, JSON export/import modal + OS file dialogs, and undoable 1-click reset) replacing legacy Appearance controls in `StartSettingsOverlay` and callable standalone from `StartView` via `open_style_studio`.

## Boundaries & Constraints

**Always:**
- Preserve all Win11 Build 26200 & PrismBar 2.0 invariants (`AD-1`..`AD-8`, `AD-15`): keep `"resizable": false` and `"dragDropEnabled": false` on all 4 shell windows, keep `theme.json` as the sole visual authority (never writing visual fields to `config.json`), preserve unknown keys on every preset/import/patch save, and keep bottom taskbar height locked at `52px` in both live shell and Style Studio dock preview.
- Keep strictly dark-only Architectural Obsidian (`#0e0e11` canvas, `#121216` rail, `#17171c` surface-1, `#1f1f26` surface-2, `#d95826` Terracotta default, `Unbounded` / `Manrope` / `JetBrains Mono` bundled fonts, `>= 11px` floor, `>= 4.5:1` WCAG AA contrast, `6px` dark scrollbars, zero emoji, zero tutorial banners, zero ambient aura blobs/cursor spotlights, zero vertical hover jumps).
- Keep at most 6 top-level control groups visible when Style Studio opens with both «Тонкая настройка базы» and «Тонкая настройка» collapsed by default.
- Update live preview and `:root` CSS tokens synchronously (`<= 16 ms`) while dragging any slider without clicking Apply, coalescing atomic `theme.json` writes within `<= 150 ms` and suppressing stale `theme-updated` echoes mid-drag.
- Support keyboard (`Tab`, `←`/`→`, `Enter`, `Esc`) and double-click slider reset to defaults, and ensure `Esc` inside Style Studio modals/inline editors never closes Settings or hides Start.

**Never:**
- Add a 10th WebView2 window for Style Studio (`AD-15` hosts the single canonical Style Studio inside `start`), implement Explorer/Task Manager windows or new global hotkeys (owned by Story 1.4 / Epics 2–3), or retain legacy aura/hover-glow toggles in `StartSettingsOverlay`.
- Accept invalid JSON, oversized (`> 2 MiB`) payloads, or empty preset names without a concise Russian validation error leaving `theme.json` untouched.
- Modify ticket tree TOML/MD files or push commits to remote.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Progressive disclosure default | Open Style Studio (in Settings `Внешний вид` or standalone via `open_style_studio`) | Renders `<= 6` top-level control groups (Presets, 8 split-swatch dark bases, Glass & Opacity, 6 Kapsula accents + Hue + `#HEX` + mode/OS sync, Radius/Density, Motion) beside live 4-module preview; both «Тонкая настройка базы» and «Тонкая настройка» start collapsed (`aria-expanded="false"`) | Missing `themeProfile` prop gracefully falls back to `DEFAULT_THEME_PROFILE` |
| Live slider drag & double-click reset | Drag Opacity (`55%–100%`), Accent Hue (`0°–360°`), Base Hue/Tint/Lightness, Contrast/Borders/Gradient/Bevel/Glow, FontScale (`90%–115%`), or SpeedScale (`0.5×–2.0×`); double-click slider | Preview + `:root` tokens update instantaneously (`<= 16 ms`) without clicking Apply; dragging Opacity `< 100%` from `Матовый` enables `Лёгкое` (`blur`); Opacity `< 70%` activates preview scrim + `Защита контраста активна` badge; double-click resets slider default; IPC writes coalesce & broadcast `theme-updated` within `<= 150 ms` | Mid-drag echo updates suppressed; non-finite values clamped to `AD-8` bounds |
| Custom Style Presets CRUD | Save current style as named preset, switch built-in/custom presets, rename custom preset, delete active or inactive custom preset | Persists in `theme.json` `presets[]` atomically with bumped `revision`, preserving `extra` unknown keys; deleting active preset clears `activePresetId: null` without losing active styling; built-in presets (`architectural-obsidian`, `night-oled`, `frosted-basalt`) apply cleanly and cannot be deleted | Empty/whitespace name, unknown preset ID, or `> 64` presets return concise Russian error without mutating `theme.json` |
| Theme JSON export & import | Open `Экспорт / Импорт` modal, copy JSON, export/import via OS dialog, or paste edited/invalid JSON and click `Применить JSON` | Valid JSON imports atomically with strictly monotonic `revision = prev + 1`, clamped fields, preserved unknown keys, recomputed 45 `resolvedTokens`, backdrop sync, and `theme-updated` broadcast | Malformed JSON, non-object root (`[]`), or `> 2 MiB` shows inline Russian error in modal without closing modal or corrupting `theme.json` |
| Undoable 1-click Reset | Modify style, click `Сбросить`, then click `Отменить` in the undo toast | Reset restores Architectural Obsidian defaults (keeping custom `presets[]`) and shows toast with `Отменить`; clicking `Отменить` atomically restores the captured pre-reset 5-group snapshot and `activePresetId` | If Undo expires or another edit occurs, undo bar clears cleanly without stale rollback |
| Accent `#HEX`, per-space & Windows OS sync | Type valid `#34d399` / `#38b` or invalid `#xyz` in `#HEX`; toggle `По вкладке` vs `Единый`; toggle `Синхронизация с акцентом Windows` | Valid `#HEX` updates swatch/hue/contrast chip (`AA X.X:1` / `Низкий X.X:1`) & `theme.json`; invalid `#HEX` reverts cleanly on blur; `per_space` sets `accent.mode = "per_space"`; Windows sync resolves OS accent in `resolvedTokens` | Missing OS accent registry key falls back to `accent.hex` without error |
| Reusable `open_style_studio` handoff | Call `open_style_studio("explorer")` while `start` is hidden or visible | `WindowCoordinator` queues `PendingHandoff::OpenStyleStudio { origin }` before showing `start` AND emits `style-studio-open`; `StartView` consumes pending handoff on mount/open and opens sidebar-free focused 2-column Style Studio | Consuming handoff clears queue atomically so it never fires twice |

</intent-contract>

## Code Map

- `src-tauri/src/theme_profile.rs` -- Add built-in preset catalog (`architectural-obsidian`, `night-oled`, `frosted-basalt`) and `ThemeService` methods: `save_preset`, `apply_preset`, `rename_preset`, `delete_preset`, `import_json_str`, `sync_ecosystem_snapshot`, plus unit tests covering every CRUD/import/unknown-key/error edge case.
- `src-tauri/src/coordinator.rs` -- Add `PendingHandoff` enum (`OpenStyleStudio { origin: String }`), `queue_pending_handoff`, and `consume_pending_handoff` on `WindowCoordinator` (`AD-15` §1) + unit tests.
- `src-tauri/src/lib.rs` & `src-tauri/src/macos/app.rs` -- Expose & register IPC commands: `save_theme_preset`, `apply_theme_preset`, `rename_theme_preset`, `delete_theme_preset`, `sync_theme_profile`, `import_theme_profile_json`, `export_theme_profile_dialog`, `import_theme_profile_dialog`, `open_style_studio`, `consume_pending_handoff` (mirroring macOS parity).
- `src/lib/ipc.ts` -- Add typed wrappers and `PendingHandoff` type for all new Style Studio & handoff IPC commands, plus clean browser-preview fallback state outside Tauri.
- `src/lib/studioLogic.ts` (new) -- Pure TypeScript Style Studio engine: built-in presets metadata, HSL/HEX/WCAG contrast math, synchronous `computeClientResolvedTokens(profile)` mirroring `theme_profile.rs` for `<= 16 ms` drag preview, `profileToPatch` for Undo restoration, and JSON import/export helpers.
- `src/components/ObsidianSlider.tsx` -- Add backward-compatible `defaultValue?: number` double-click reset support and rainbow track styling support.
- `src/components/SegmentedControl.tsx` (new) -- Reusable Architectural Obsidian sliding-thumb segmented control (`translate3d` `170ms` `--k-ease-out` on click, `ResizeObserver` instant snap without flying on resize, full keyboard `←`/`→` radiogroup support).
- `src/components/studio/StyleStudio.tsx` & `src/styles/style-studio.css` (new) -- Focused 2-column Style Studio (standalone sidebar-free & Settings-embedded modes), `<= 6` top-level groups, 8 split-swatch dark bases, collapsible «Тонкая настройка базы» & «Тонкая настройка», live 4-module preview (Obsidian Explorer, flat 4-metric Task strip, Alert + OSD, locked `52px` PrismBar dock) with `< 70%` `Защита контраста активна` badge, custom presets CRUD, `file-dialog-modal` JSON export/import, and undoable 1-click reset toast.
- `src/components/start/StartSettingsOverlay.tsx` & `src/styles/settings-studio.css` -- Replace legacy Appearance blocks with `<StyleStudio mode="embedded" />`, expand modal cleanly on `Внешний вид` tab (`.is-style-studio`), keep `bar`/`start`/`devices`/`system` tabs and Settings search intact (adding an `Открыть Студию стиля` jump card in search results).
- `src/components/StartView.tsx` -- Wire `themeProfile` state updates from Style Studio, subscribe to `style-studio-open` + `consumePendingHandoff('start')` for standalone focused Style Studio overlay, and ensure `Esc` respects `e.defaultPrevented` for inner dialogs.
- `src/styles/themes.css` -- Wire subtle opt-in fine-tuning CSS variables (`--specular-bevel`, `--accent-glow-strength`, `--gradient-strength`) while preserving clean `0.0` matte defaults and zero aura/spotlight slop.
- `src/lib/studioLogic.test.ts` (new), `src/lib/appearance.test.ts`, `src/lib/theme.test.ts`, `src/lib/ipc.test.ts` -- Comprehensive Vitest unit & SSR/DOM interaction coverage for every I/O Matrix scenario and updated Settings Studio assertions.

## Tasks & Acceptance

**Execution:**
- [x] `src-tauri/src/theme_profile.rs` -- Add built-in presets, `save_preset`, `apply_preset`, `rename_preset`, `delete_preset`, `import_json_str`, `sync_ecosystem_snapshot`, and Rust unit tests -- Enables atomic preset CRUD, JSON import/export, and ecosystem snapshot sync in `theme.json`.
- [x] `src-tauri/src/coordinator.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/macos/app.rs` -- Add `PendingHandoff` queue (`open_style_studio`, `consume_pending_handoff`) and register all new theme preset/import/export/sync IPC commands on Windows & macOS + unit tests -- Satisfies `AD-15` reusable Style Studio entry and full Rust IPC contract.
- [x] `src/lib/ipc.ts`, `src/lib/studioLogic.ts` -- Add typed IPC wrappers and pure TypeScript preview token/contrast/HSL/preset/undo engine -- Guarantees `< 16 ms` zero-lag slider preview and clean testable pure logic.
- [x] `src/components/ObsidianSlider.tsx`, `src/components/SegmentedControl.tsx`, `src/styles/themes.css` -- Add double-click slider reset, build reusable Architectural Obsidian `SegmentedControl`, and wire subtle opt-in fine-tuning CSS hooks -- Delivers `DESIGN.md` / `EXPERIENCE.md` component primitives.
- [x] `src/components/studio/StyleStudio.tsx`, `src/styles/style-studio.css` -- Implement focused 2-column progressive-disclosure Style Studio, 4-module live ecosystem preview, presets CRUD, JSON export/import modal + file dialogs, and undoable 1-click reset -- Delivers Story 1.3 core UI.
- [x] `src/components/start/StartSettingsOverlay.tsx`, `src/styles/settings-studio.css`, `src/components/StartView.tsx` -- Replace legacy Appearance settings with `<StyleStudio />`, wire standalone `open_style_studio` handoff overlay, and preserve `Esc` cascade and existing Settings tabs -- Integrates Style Studio seamlessly across Settings and external callers.
- [x] `src/lib/studioLogic.test.ts`, `src/lib/appearance.test.ts`, `src/lib/ipc.test.ts`, `src/lib/theme.test.ts` -- Cover all I/O Matrix rows (progressive disclosure, live tokens/scrim/contrast, presets CRUD, JSON export/import validation, undoable reset, `#HEX`/OS sync, `open_style_studio` handoff, zero banned slop/emoji) -- Proves Matrix compliance and regression safety.

**Acceptance Criteria:**
- Given PrismBar Settings opened on `Внешний вид` or standalone `open_style_studio("explorer")`, when Style Studio renders, then at most 6 top-level control groups appear beside the live 4-module ecosystem preview (Explorer, flat 4-metric Task strip, Alert + OSD, locked `52px` PrismBar dock), with «Тонкая настройка базы» and «Тонкая настройка» collapsed by default.
- Given any slider dragged in Style Studio (Opacity, Accent Hue, Base Fine-Tuning, or Fine-Tuning), when dragging continuously or double-clicking to reset, then the live preview and shell CSS tokens respond smoothly without clicking Apply, Opacity `< 70%` shows `Защита контраста активна` and activates the preview scrim, and `theme.json` syncs atomically within `<= 150 ms`.
- Given custom Style Presets, JSON Export/Import, and 1-click Reset, when the user creates/switches/renames/deletes a custom preset, imports/exports valid JSON (or submits malformed JSON), or clicks `Сбросить` followed by `Отменить`, then every flow completes cleanly with exact Russian feedback and zero corruption of `theme.json`.

## Implementation Notes

- **Execution context:** Implemented directly in the parent session (write-enabled coding subagents time out on host permission prompts in this environment, matching Stories 1.1–1.2); independent code review runs via a context-free read-only `research` subagent in Step 4.
- **Rust backend:** Extended [theme_profile.rs](../../../../../src-tauri/src/theme_profile.rs) with built-in preset catalog (`architectural-obsidian`, `night-oled`, `frosted-basalt`) and atomic `save_preset`, `apply_preset`, `rename_preset`, `delete_preset`, `import_json_str`, and `sync_ecosystem_snapshot` methods plus Russian validation messages; added `PendingHandoff` queue (`queue_pending_handoff`, `consume_pending_handoff`, `peek_pending_handoff`) to [coordinator.rs](../../../../../src-tauri/src/coordinator.rs) and registered all 10 IPC commands in [lib.rs](../../../../../src-tauri/src/lib.rs) and [app.rs](../../../../../src-tauri/src/macos/app.rs).
- **Frontend & Style Studio:** Built pure TypeScript live token/contrast/HSL/preset/JSON engine in [studioLogic.ts](../../../../../src/lib/studioLogic.ts), sliding-thumb [SegmentedControl.tsx](../../../../../src/components/SegmentedControl.tsx), double-click slider reset in [ObsidianSlider.tsx](../../../../../src/components/ObsidianSlider.tsx), and 2-column progressive-disclosure [StyleStudio.tsx](../../../../../src/components/studio/StyleStudio.tsx) + [style-studio.css](../../../../../src/styles/style-studio.css); replaced legacy Appearance controls in [StartSettingsOverlay.tsx](../../../../../src/components/start/StartSettingsOverlay.tsx) and wired standalone `open_style_studio` handoff + `Escape` precedence in [StartView.tsx](../../../../../src/components/StartView.tsx).
- **Verification & Visual Self-Check:** `pnpm build` passed (exit 0), `pnpm test` passed (`12/12` files, `162/162` tests), `cargo test --manifest-path src-tauri/Cargo.toml` passed (`256 passed; 0 failed; 2 ignored; 0 new warnings`), and live Edge Chromium Playwright inspection against production `dist/` confirmed embedded (`1108x656`) and standalone modes, `<= 6` groups, collapsed accordions, `< 70%` scrim + badge, custom presets CRUD, JSON modal validation/import, Reset + Undo, locked `52px` dock preview, bundled fonts (`Unbounded`, `Manrope`, `JetBrains Mono`), zero external requests, and zero horizontal overflow (fixed `.obs-slider-thumb-rail` `overflow-x: clip` and widened `.ss-pv-explorer` rail to `156px` so `Obsidian Explorer` never truncates).

## Plan Change Log

## Review Triage Log

### 2026-11-24 — Review pass
- verdicts: 8 findings — high 2, medium 6, low 0, false 0, maybe-false 0
- findings:
  - `[medium]` `[patch]` `src-tauri/src/theme_profile.rs` (`apply_preset`, `save_preset` overwrite) dropped nested group `extra` unknown keys — added `merge_extra_maps` preserving unknown nested group keys (`palette`, `baseFineTune`, `glass`, `accent`, `geometry`, `motion`) on custom preset apply and preset overwrite, plus Rust unit test coverage.
  - `[medium]` `[patch]` `src/components/SegmentedControl.tsx` recreated `ResizeObserver` on `activeIdx` change (cancelling `170ms` `.is-animated` slide) and omitted `track.clientLeft` (`+1px` thumb drift) — stabilized `measure` via `activeIdxRef`, observed track width changes once on mount, subtracted `track.clientLeft`, and verified `translate3d(0px, 0px, 0px)` + `.is-animated` in live Edge preview.
  - `[high]` `[patch]` Mid-drag `theme-updated` echo clobbered `:root` via `src/main.tsx` / `StartView.tsx`, slider release double-wrote `theme.json`, and out-of-order in-flight responses could snap state backwards — added `document.documentElement.dataset.themeDragging` suppression across `main.tsx` / `StartView.tsx` / `StyleStudio.tsx`, monotonic `patchSeqRef` + `inFlightCountRef` gating in `StyleStudio.tsx`, `onCommit`-before-`onDragStateChange(false)` ordering in `ObsidianSlider.tsx`, and `shouldApplyThemeUpdate` gating in `StartView.tsx`.
  - `[medium]` `[patch]` `src/lib/studioLogic.ts` (`applyPatchToProfileClient`) dropped active Windows OS accent while dragging non-accent controls — preserved `prev.resolvedTokens.accentHex` when `syncWindowsAccent` remains enabled and added Vitest regression test.
  - `[medium]` `[patch]` Accent Hue slider (`0..360` vs `0..359` hue) snapped `360° -> 0°` and double-click fired both `defaultValue` and `onReset` writes — set Hue slider `max={359}` and made `ObsidianSlider.handleDoubleClick` invoke `onReset()` exclusively when provided.
  - `[high]` `[patch]` Standalone `open_style_studio` leaked printable keys to Command Palette, collided with Start overlays (`open-start-settings` / higher-z modals), lacked focus on open, and no-oped refocus on Windows when `start` was already open — added `styleStudioOrigin === null` guard, `openStandaloneStyleStudioRef` overlay dismissal, `setStyleStudioOrigin(null)` in `open-start-settings`, modal focus on open, and Windows main-thread `refocus_start_if_open` in `src-tauri/src/lib.rs`.
  - `[medium]` `[patch]` Long custom preset names (`<= 48` chars) could clip trailing Rename/Delete buttons inside `.ss-card` — constrained `.ss-preset-chip-wrap` / `.ss-preset-chip` with `min-width: 0; max-width: 100%`, added `.ss-preset-label` ellipsis truncation and `flex-shrink: 0` on `.ss-preset-tools`, and verified 48-char preset layout in live Edge preview.
  - `[medium]` `[patch]` `import_theme_profile_dialog` read unbounded files before `2 MiB` enforcement and imported `presets[]` IDs were not sanitized against empty/duplicate/built-in collisions — added bounded `read_theme_import_file` (enforcing `MAX_THEME_IMPORT_BYTES` before full allocation/UTF-8 decode) used by `lib.rs` & `macos/app.rs`, sanitized/deduplicated imported `presets[]` IDs in `normalize_and_resolve_with_os_accent`, and added Rust unit tests.

## Auto Run Result

- **Summary of implemented change:** Replaced PrismBar's legacy v3 Appearance settings with the Architectural Obsidian 2-column **Студия стиля** (`StyleStudio`), delivering progressive disclosure (`<= 6` top-level control groups with both «Тонкая настройка базы» and «Тонкая настройка» collapsed by default), synchronous `< 16 ms` local slider preview with coalesced atomic `theme.json` persistence (`<= 150 ms`), live 4-module ecosystem preview (Obsidian Explorer, flat 4-metric Task telemetry strip, Alert + OSD, locked `52px` PrismBar dock) with `< 70%` `Защита контраста активна` scrim guard, built-in & custom Style Presets CRUD, JSON Export/Import (`file-dialog-modal` + OS file dialogs), undoable 1-click reset toast, and reusable standalone `open_style_studio` / `consume_pending_handoff` routing (`AD-15`).
- **Files changed:**
  - [theme_profile.rs](../../../../../src-tauri/src/theme_profile.rs) — Built-in preset catalog, atomic preset CRUD, bounded `2 MiB` file import, preset ID sanitization, nested `extra` preservation, and Rust unit tests.
  - [coordinator.rs](../../../../../src-tauri/src/coordinator.rs) — `PendingHandoff::OpenStyleStudio` queue (`queue_pending_handoff`, `consume_pending_handoff`, `peek_pending_handoff`) + unit test.
  - [lib.rs](../../../../../src-tauri/src/lib.rs) — Registered all 10 Windows Style Studio preset/import/export/sync/handoff IPC commands with `ModalPickerGuard` and `refocus_start_if_open`.
  - [app.rs](../../../../../src-tauri/src/macos/app.rs) — Registered matching macOS parity commands and `PendingHandoff` state.
  - [ipc.ts](../../../../../src/lib/ipc.ts) — Typed IPC wrappers and `PendingHandoff` types for all 10 new commands.
  - [studioLogic.ts](../../../../../src/lib/studioLogic.ts) — Pure TypeScript live `computeClientResolvedTokens`, WCAG contrast/HSL math, OS accent preservation, preset fallbacks, Undo patch builder, and JSON validator.
  - [ObsidianSlider.tsx](../../../../../src/components/ObsidianSlider.tsx) — Double-click default/reset support and commit-before-drag-end ordering.
  - [SegmentedControl.tsx](../../../../../src/components/SegmentedControl.tsx) — Reusable Architectural Obsidian sliding-thumb segmented control (`170ms` glide on selection, instant snap on container resize, keyboard radiogroup).
  - [StyleStudio.tsx](../../../../../src/components/studio/StyleStudio.tsx) — Progressive-disclosure 2-column Style Studio, live 4-module preview, presets CRUD, JSON modal, undoable reset, and drag echo/in-flight gating.
  - [style-studio.css](../../../../../src/styles/style-studio.css) — Strictly dark-only Architectural Obsidian styles, `6px` scrollbars, locked `52px` dock preview, and overflow-safe preset chips.
  - [StartSettingsOverlay.tsx](../../../../../src/components/start/StartSettingsOverlay.tsx) & [settings-studio.css](../../../../../src/styles/settings-studio.css) — Replaced legacy Appearance UI with embedded `<StyleStudio />`, `.is-style-studio` layout, and Settings search jump card.
  - [StartView.tsx](../../../../../src/components/StartView.tsx) — Wired `style-studio-open` / `consumePendingHandoff` standalone overlay, overlay/keyboard isolation, and `Escape` precedence.
  - [main.tsx](../../../../../src/main.tsx) — Added mid-drag `:root` echo suppression (`dataset.themeDragging`).
  - [themes.css](../../../../../src/styles/themes.css) — Wired opt-in fine-tuning variables (`--gradient-strength`, `--bevel-inset-highlight`, `--accent-optin-glow`) keeping clean `0.0` matte defaults.
  - [studioLogic.test.ts](../../../../../src/lib/studioLogic.test.ts), [appearance.test.ts](../../../../../src/lib/appearance.test.ts), [ipc.test.ts](../../../../../src/lib/ipc.test.ts) — Unit, SSR, and source-contract coverage for all I/O Matrix scenarios and review patches.
- **Review findings breakdown:** 8 findings from `quick` lens — 8 patched (`high: 2`, `medium: 6`, `low: 0`), 0 deferred, 0 rejected.
- **Follow-up review recommendation:** `true` (patched counts by verdict: `high: 2, medium: 6, low: 0`). Specific unverified risk: live multi-window Windows Tauri runtime timing of rapid `theme-updated` IPC broadcasts during continuous slider dragging and Win32 `refocus_start_if_open` foreground elevation when `start` is already open behind another window, which require interactive verification in the compiled desktop executable.
- **Verification performed:**
  - `pnpm build` — exit 0 (`tsc` + Vite production bundle, offline bundled `Unbounded`, `Manrope`, `JetBrains Mono`).
  - `pnpm test` — exit 0 (`12/12` files, `162/162` tests passed).
  - `cargo test --manifest-path src-tauri/Cargo.toml` — exit 0 (`256 passed; 0 failed; 2 ignored; 0 new warnings`).
  - Live Edge Chromium Playwright verification against production `dist/`: verified embedded (`1108×656`) and standalone Style Studio screenshots, `<= 6` top-level groups, collapsed accordions, `< 70%` scrim + `Защита контраста активна` badge, `SegmentedControl` `translate3d(0px)` + `.is-animated` glide, 48-char long custom preset layout without button clipping, presets CRUD, JSON modal error & valid import, Reset + Undo, standalone printable-key isolation, locked `52px` dock preview, zero external network requests, and zero horizontal overflow.
- **Residual risks:** End-to-end Windows desktop verification (multi-window DComp backdrop switching between Blur/Mica/Acrylic and live OS accent registry sync) remains to be spot-checked in the live `.exe` at Epic 1 completion.

## Design Notes

- **Built-in Style Presets (read-only IDs):**
  - `architectural-obsidian` («Обсидиан»): `obsidian`, `matte` (`1.0`, `none`), Terracotta `#d95826`, `standard` radius, `comfortable` density, `fluid_spring`.
  - `night-oled` («Ночной OLED»): `oled`, `matte` (`1.0`, `none`), Cobalt `#4f86f7`, `standard` radius, `comfortable` density, `snappy`.
  - `frosted-basalt` («Матовое стекло»): `basalt`, `frosted` (`0.76`, `blur`), Emerald `#2db57d`, `standard` radius, `comfortable` density, `fluid_spring`.
- **Coalesced Live Sync Pipeline:** Slider `onChange` updates local `draft` + computes `ResolvedTokens` in JS (`< 0.5 ms`) and applies `:root` tokens immediately while scheduling a `45 ms` coalesced `updateThemeProfile(patch)` IPC write; `onCommit` / discrete button clicks flush immediately. While `draggingRef.current` is active, incoming `theme-updated` events are deferred until drag end so sliders never snap back.

## Verification

**Commands:**
- `pnpm build` -- expected: clean TypeScript (`tsc`) + Vite production bundle, exit 0.
- `pnpm test` -- expected: all Vitest suites (including `studioLogic.test.ts`, `appearance.test.ts`, `theme.test.ts`, `ipc.test.ts`, `flyoutLogic.test.ts`, `startLogic.test.ts`) pass with 0 failures/skips.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust unit tests (including `theme_profile::tests::*` preset CRUD/import/sync and `coordinator::tests::*` pending-handoff tests) pass with 0 errors and 0 new warnings.

**Manual checks (if no CLI):**
- Live browser preview (`vite preview` serving production `dist/` via `preview_open`, `preview_snapshot`, `preview_act`, `preview_evaluate`) inspecting `/?view=start` with Settings -> `Внешний вид` (Style Studio embedded) AND standalone focused Style Studio mode across default Matte state, expanded «Тонкая настройка базы» & «Тонкая настройка», `< 70%` opacity scrim + `Защита контраста активна` badge, custom preset creation/rename/delete, JSON Export/Import modal (valid + invalid JSON), Reset + Undo flow, locked `52px` dock preview, custom `6px` dark scrollbars, and zero console/overflow errors.
