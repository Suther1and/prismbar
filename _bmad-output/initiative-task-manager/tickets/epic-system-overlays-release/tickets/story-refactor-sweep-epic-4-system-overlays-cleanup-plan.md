---
title: 'Refactor sweep — Epic 4 system overlays cleanup'
type: 'refactor'
ticket: '4'
created: '2026-11-25'
status: 'built'
baseline_revision: '748fc2b37a9f42a63b1647a517ebfce630e54695'
route: 'full'
route_source: 'auto'
risk: 'medium'
review: 'quick'
review_source: 'pinned'
lenses_ran:
  - 'quick'
  - 'quick'
review_loop_iteration: 0
followup_review_recommended: false
context:
  - 'AGENTS.md'
  - '_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md'
warnings:
  - 'oversized'
deferred: []
---

<intent-contract>

## Intent

**Problem:** Across Stories 4.1–4.3 (`Alt+Tab`, System OSD, Clipboard HUD `Win+V`), dead placeholder code (`OverlayHostView`, `.shell-alttab-*`/`.shell-osd-*`/`.shell-clipboard-*`, unused Rust helpers/aliases), a `tsc --noUnusedLocals` error in `src/main.tsx`, stale `DEFAULT_HOTKEY_SETTINGS.winV: false`, inverted/duplicated CSS imports and `.studio-seg-4` cascade breakage, unscaled `11px` / double focus-ring styles, and duplicated Rust/React overlay lifecycle, SVG, COM, and teardown logic accumulated.

**Approach:** Perform a pure refactor sweep across Epic 4 overlay modules with zero new feature scope: eliminate dead code, stale defaults, and compiler/strict-TS lint issues; restore single-root CSS cascade and Architectural Obsidian token/focus/scale parity; deduplicate shared Rust and React overlay helpers, SVGs, and unified shell teardown; tighten `Win+V` open/close focus hygiene; and verify with full automated tests, visual inspection, independent review, and a standalone Windows `.exe` build (`pnpm tauri build`).

## Boundaries & Constraints

**Always:**
- Preserve all `AD-1`..`AD-15` invariants (`resizable: false`, non-activating `osd` `WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST`, matte zero-blur `alttab` + non-redirectionless `alttab-thumbs`, atomic `config.json` with external pinned PNGs, `DeviceEventFilter::Always`, `Ctrl+Alt+Shift+Esc` full recovery).
- Keep `src/main.tsx` as the sole CSS entry point for Epic 4 overlay views (`fonts.css` -> `tokens.css` -> `themes.css` -> view stylesheets) so responsive and theme cascades never invert.
- Keep `DESIGN.md` / `EXPERIENCE.md` Architectural Obsidian discipline across all 3 overlays (`>= 11px` floor scaled by `var(--font-scale, 1)`, single crisp focus ring, custom `6px` dark scrollbars, zero vertical hover lift, zero emoji, zero inline tutorial hints).
- Keep `pnpm build`, `tsc --noEmit --noUnusedLocals --noUnusedParameters`, `pnpm test`, `cargo test --manifest-path src-tauri/Cargo.toml`, and `pnpm tauri build` passing with zero errors and zero new warnings.

**Never:**
- Do not add new user-facing features, settings, or Helper RPC methods outside Epic 4 cleanup scope.
- Do not alter `AD-1` behavior on `taskbar`, `taskbar-secondary`, `start`, or non-OSD `flyout` windows, nor break Epic 2 (`explorer`) or Epic 3 (`task_manager`) workflows.
- Do not inject DLLs into `explorer.exe` or store binary clipboard PNGs inline in `config.json`.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Strict TypeScript unused check | `pnpm exec tsc --noEmit --noUnusedLocals --noUnusedParameters` | Exits `0` with zero unused imports/locals/params (`OverlayHostView` removed) | Non-zero exit blocks completion |
| Hotkey default parity (`Win+V`) | `DEFAULT_HOTKEY_SETTINGS`, `normalizeHotkeySettings(undefined)`, `HotkeySettings::default()` | All 6 hotkeys (`winStart`, `winX`, `winE`, `ctrlShiftEsc`, `altTab`, `winV`) default to `true` across Rust and TS | Partial patches override cleanly without mutating defaults |
| Responsive Settings grid + CSS cascade | Settings Studio at `<= 780px` width with `clipboard.css` loaded | `.studio-seg-4` wraps cleanly to 2 columns via `settings-studio.css`; zero duplicate override in `clipboard.css`; `.k-seg-control` styles available in standalone `ClipboardView` | View CSS never imported directly from `overlays/*.tsx` |
| Clipboard HUD open/close & outer-gutter cancel | `Win+V` while Start/Flyout open; click `16px` outer `.clip-hud-root` gutter; `Esc` close | Open captures `previous_foreground_hwnd` then immediately hides Start/Flyout; outer-gutter click closes HUD; close grants foreground permission before restoring `prev_fg` | Missing/excluded `prev_fg` degrades cleanly without panic |
| Unified shell teardown parity | `restore_windows_taskbar_and_exit`, `install_update`, AppBar init error, `EmergencyRestore`, `RunEvent::Exit` | Every path invokes single `shutdown_shell_subsystems` tearing down `tm_poller`, Helper relay/shutdown, `quick_toggles`, `stop_brightness_watcher`, `dwm_thumbs`, `backdrop`, shell hooks, and native taskbar | Idempotent if invoked twice (e.g. `EmergencyRestore` -> `RunEvent::Exit`) |
| `Alt+Tab` fallback cache pruning & `dwm_thumbs` sync | Full-monitor `Alt+Tab` open with closed windows in cache; `sync_slots` with valid/invalid/clipped/stale-epoch slots | Closed HWNDs pruned from `FallbackThumbCache` on all-monitors open; refactored `sync_slots` helpers preserve exact `AD-12` epoch, crop/reset, and visibility invariants | Stale epoch or hidden owner immediately clears and returns empty |

</intent-contract>

## Code Map

- `src/main.tsx` -- Remove unused `OverlayHostView` import (`line 10`); remain sole CSS entry for `alttab.css`, `osd.css`, `clipboard.css`.
- `src/components/ShellHostFrame.tsx` & `src/styles/shell-host.css` -- Remove dead `OverlayHostView` (`357-367`), unused overlay imports (`15, 21-23`), and dead `.shell-overlay-root`/`.shell-alttab-*`/`.shell-osd-*`/`.shell-clipboard-*` CSS (`320-502`).
- `src/lib/shellHostLogic.ts` & `src/lib/shellHostLogic.test.ts` -- Flip `DEFAULT_HOTKEY_SETTINGS.winV` (`line 34`) to `true`; update tests to render `AltTabView`/`OsdView`/`ClipboardView` directly and assert `alttab.css` matte/zero-blur invariants.
- `src/lib/ipc.ts` -- Add reusable `subscribeWindowEvents` helper wrapping `onEvent` with `active` cancellation + cleanup.
- `src/components/Icons.tsx` -- Add optional `size?: number` to `VolIcon`, `MusicNoteIcon`, `PinIcon`, `PasteIcon` and optional `filled?: boolean` to `PinIcon` for zero-regression reuse in overlays.
- `src/components/overlays/AltTabView.tsx`, `OsdView.tsx`, `ClipboardView.tsx` -- Drop duplicate direct `.css` imports (`line 2`); switch event subscriptions to `subscribeWindowEvents`; reuse `Icons.tsx` glyphs (`OsdView`, `ClipboardView`), `isBarOsdCategory` (`OsdView`), `resolveSurfaceMotion` + `shouldApplyWindowVisibility` + outer-gutter `onMouseDown` close + focus-rAF cleanup + clean `hudVisible` init (`ClipboardView`); remove redundant `shell-osd-root` class (`OsdView`).
- `src/components/start/StartSettingsOverlay.tsx` -- Reuse `normalizeHotkeySettings(config?.hotkeys)` (`1617`) and `normalizeAltTabSettings(config?.alttab)` (`1719`).
- `src/styles/clipboard.css`, `src/styles/tokens.css`, `src/styles/style-studio.css` -- Delete duplicate `.studio-seg-4` (`clipboard.css:677-681`); move `.clip-kind-tag.k-image` (`clipboard.css:670-674`) into `tokens.css` and bump `.clip-tag, .clip-kind-tag` to `max(11px, calc(11px * var(--font-scale, 1)))`; move shared `.k-seg-control`/`.k-seg-thumb`/`.k-seg-btn` from `style-studio.css:7-80` into `tokens.css` with `--font-scale`; apply `max(11px, calc(11px * var(--font-scale, 1)))` on `.clip-hud-rich-pill`/`.clip-hud-img-badge`/`.clip-hud-clear-btn`; fix double `:focus-visible` ring and add `scrollbar-width`/`scrollbar-color` + drop redundant `::-webkit-scrollbar*` in `clipboard.css`.
- `src/lib/altTabLogic.test.ts`, `src/lib/osdLogic.test.ts`, `src/lib/clipboardLogic.test.ts` -- Add `ClipboardView` SSR tests, `main.tsx` CSS cascade & zero direct overlay `.css` import checks, per-line `>= 11px` + `--font-scale` assertions across all 3 overlay CSS files, and edge-case tests.
- `src-tauri/src/config.rs` -- Export shared `pub(crate) fn lock_unpoisoned`; remove obsolete `#[allow(dead_code)]` on `local_appdata` (`line 1866`).
- `src-tauri/src/coordinator.rs` -- Add `MonitorWorkArea::effective_work_area(fallback_height)` deduplicating 5 work-area fallback blocks; rename stale `preview_and_osd_*` test (`2639`) and remove stale `Osd` flyout comment (`3153`).
- `src-tauri/src/dwm_thumbs.rs` -- Reuse `config::lock_unpoisoned` & `win_shell::wide`; add `css_slot_to_physical_rect_unclamped` and `fallback_sync_result`; delegate `hide_and_clear` -> `hide_and_clear_thumbs_only`; split `ThumbsWorkerState::sync_slots` into focused private helpers.
- `src-tauri/src/audio.rs`, `media.rs`, `windows_tracker.rs`, `system_widgets.rs`, `win_shell.rs`, `elevated_helper.rs` -- Reuse `config::lock_unpoisoned`, `windows_tracker::ComGuard` (`audio.rs`), `win_shell::{is_alt_vk, is_shift_vk}` (`elevated_helper.rs`); remove unused `MediaInfo` (`media.rs:98`), `list_alttab_windows_mru` (`windows_tracker.rs:2757`), `mark_clipboard_image_persisted` (`system_widgets.rs:2187`); move pre-vault standalone clipboard helpers into `#[cfg(test)]` & replace `MAX_CLIPBOARD_ENTRIES` with `DEFAULT_CLIPBOARD_MAX_ENTRIES`; use `lock_unpoisoned` on `CLIPBOARD_VAULT`; clean up stale `testbar-*` thread names and `osd` flyout doc comments.
- `src-tauri/src/lib.rs` -- Extract `shutdown_shell_subsystems(app, wait_helper)` across all 5 teardown paths; extract `teardown_alttab_helper_and_thumbs`, `is_overlay_still_foreground`, `close_target_hwnd_with_helper_fallback`, `toggle_image_clip_pin`, `toggle_text_clip_pin`; dismiss Start/Flyout immediately on `Win+V` open and restore foreground cleanly on `Win+V` close; route `"clipboard"` in `show_shell_window_internal` -> `open_clipboard_hud_internal` and `"alttab"` in `compute_overlay_window_rect` -> `compute_alttab_overlay_rect`; use `coordinator::compute_effective_scale`; merge `"osd" | "clipboard"` backdrop inset arm; drop dead `position` arg on OSD payload builders; prune fallback thumbnails on all-monitors `Alt+Tab` open; update `"error building TestBar"` -> `"error building PrismBar"` and update `story41`/`story42` teardown invariant tests.

## Tasks & Acceptance

**Execution:**
- [x] `src/main.tsx`, `src/components/ShellHostFrame.tsx`, `src/styles/shell-host.css`, `src/lib/shellHostLogic.ts`, `src/components/start/StartSettingsOverlay.tsx` -- Remove unused `OverlayHostView` & dead overlay placeholder CSS, flip `DEFAULT_HOTKEY_SETTINGS.winV` to `true`, and reuse `normalizeHotkeySettings` / `normalizeAltTabSettings` -- Fixes `TS6133`, removes dead Story 1.1 stubs, and aligns TS/Rust hotkey defaults.
- [x] `src/styles/clipboard.css`, `src/styles/tokens.css`, `src/styles/style-studio.css` -- Delete duplicate `.studio-seg-4`, move `.clip-kind-tag.k-image` and `.k-seg-control` into `tokens.css`, fix `--font-scale` on `11px` badges/buttons, eliminate double `:focus-visible` ring, and clean scrollbar rules -- Restores CSS cascade, responsive Settings grid, and `DESIGN.md` parity.
- [x] `src/lib/ipc.ts`, `src/components/Icons.tsx`, `src/components/overlays/AltTabView.tsx`, `src/components/overlays/OsdView.tsx`, `src/components/overlays/ClipboardView.tsx` -- Extract `subscribeWindowEvents`, remove direct `.css` imports from overlay TSX files, deduplicate overlay SVG icons via `Icons.tsx`, wire `isBarOsdCategory`, `resolveSurfaceMotion`, `shouldApplyWindowVisibility`, and outer-gutter cancel on `ClipboardView` -- Eliminates Epic 4 frontend duplication and aligns overlay UX.
- [x] `src-tauri/src/config.rs`, `src-tauri/src/coordinator.rs`, `src-tauri/src/dwm_thumbs.rs` -- Export shared `lock_unpoisoned`, remove obsolete `#[allow(dead_code)]`, deduplicate `MonitorWorkArea::effective_work_area`, refactor `dwm_thumbs.rs` slot/fallback/teardown helpers, and clean stale `Osd` flyout test/comment -- Shrinks boilerplate and clarifies `AD-12` DWM engine.
- [x] `src-tauri/src/audio.rs`, `src-tauri/src/media.rs`, `src-tauri/src/windows_tracker.rs`, `src-tauri/src/system_widgets.rs`, `src-tauri/src/win_shell.rs`, `src-tauri/src/elevated_helper.rs` -- Remove unused aliases/wrappers, gate legacy pre-vault clipboard helpers to tests, reuse shared `ComGuard`/`lock_unpoisoned`/`is_alt_vk`/`is_shift_vk`, and clean legacy `testbar-*`/`osd` comments -- Eliminates dead code and cross-module Rust duplication.
- [x] `src-tauri/src/lib.rs` -- Consolidate all 5 teardown paths into `shutdown_shell_subsystems`, extract Epic 4 overlay helpers (`teardown_alttab_helper_and_thumbs`, `is_overlay_still_foreground`, `close_target_hwnd_with_helper_fallback`, `toggle_image_clip_pin`/`toggle_text_clip_pin`), harden `Win+V` open/close focus hygiene, drop dead OSD builder `position` param, wire `prune_fallback_thumbnails`, use `compute_effective_scale`, and update teardown invariant tests -- Eliminates Rust overlay duplication and tightens `AD-11`..`AD-14` lifecycle safety.
- [x] `src/lib/shellHostLogic.test.ts`, `src/lib/altTabLogic.test.ts`, `src/lib/osdLogic.test.ts`, `src/lib/clipboardLogic.test.ts` -- Update superseded stub tests and add `ClipboardView` SSR, CSS cascade, font-floor/scale, and edge-case tests covering every I/O matrix row -- Proves zero regressions and locks Epic 4 cleanup invariants.

**Acceptance Criteria:**
- Given the cleaned PrismBar codebase, when running `pnpm build`, `pnpm exec tsc --noEmit --noUnusedLocals --noUnusedParameters`, `pnpm test`, and `cargo test --manifest-path src-tauri/Cargo.toml`, then all builds, strict unused-symbol checks, frontend tests, and Rust tests pass with zero errors and zero new warnings.
- Given live browser renders of `?view=alttab` (grid/compact/empty), `?view=osd` (volume/muted/brightness/layout/lock_keys/media), `?view=clipboard` (populated/empty/paused/search-empty), and Settings Studio (`<= 780px` & desktop), when visually inspected, then Architectural Obsidian contrast, `--font-scale` typography (`>= 11px`), single focus ring, responsive `.studio-seg-4` wrapping, zero emoji, zero tutorial hints, and dark scrollbars hold across every state.
- Given all automated tests, visual verification, and independent review pass, when running `pnpm tauri build`, then a working standalone Windows executable is produced cleanly under `src-tauri/target/release/`.

## Implementation Notes

- Removed unused `OverlayHostView` import and stub component plus dead `.shell-overlay-root`/`.shell-alttab-*`/`.shell-osd-*`/`.shell-clipboard-*` rules in [main.tsx](../../../../src/main.tsx), [ShellHostFrame.tsx](../../../../src/components/ShellHostFrame.tsx), and [shell-host.css](../../../../src/styles/shell-host.css), clearing `tsc --noUnusedLocals --noUnusedParameters`.
- Aligned `DEFAULT_HOTKEY_SETTINGS.winV` to `true` in [shellHostLogic.ts](../../../../src/lib/shellHostLogic.ts) and reused `normalizeHotkeySettings`/`normalizeAltTabSettings` in [StartSettingsOverlay.tsx](../../../../src/components/start/StartSettingsOverlay.tsx).
- Restored single-root CSS cascade by removing direct `.css` imports from [AltTabView.tsx](../../../../src/components/overlays/AltTabView.tsx), [OsdView.tsx](../../../../src/components/overlays/OsdView.tsx), and [ClipboardView.tsx](../../../../src/components/overlays/ClipboardView.tsx); moved shared `.k-seg-control*` and `.clip-kind-tag.k-image` into [tokens.css](../../../../src/styles/tokens.css), dropped duplicate `.studio-seg-4` from [clipboard.css](../../../../src/styles/clipboard.css), scaled `11px` tokens via `--font-scale`, and suppressed duplicate focus rings.
- Extracted `subscribeWindowEvents` in [ipc.ts](../../../../src/lib/ipc.ts) and parameterized `VolIcon`, `MusicNoteIcon`, `PinIcon`, and `PasteIcon` in [Icons.tsx](../../../../src/components/Icons.tsx) for zero-duplication reuse across `OsdView` and `ClipboardView`; added outer-gutter `onMouseDown` dismissal and `resolveSurfaceMotion`/`shouldApplyWindowVisibility` wiring in [ClipboardView.tsx](../../../../src/components/overlays/ClipboardView.tsx).
- Exported `config::lock_unpoisoned`, deduplicated `MonitorWorkArea::effective_work_area` in [coordinator.rs](../../../../src-tauri/src/coordinator.rs), decomposed `sync_slots` and added `css_slot_to_physical_rect_unclamped` + `fallback_sync_result` in [dwm_thumbs.rs](../../../../src-tauri/src/dwm_thumbs.rs), reused shared `ComGuard`/`is_alt_vk`/`is_shift_vk`, gated legacy pre-vault clipboard helpers to tests in [system_widgets.rs](../../../../src-tauri/src/system_widgets.rs), and consolidated all 5 shell teardown paths into idempotent `shutdown_shell_subsystems` in [lib.rs](../../../../src-tauri/src/lib.rs).
- Hardened `Win+V` open/close focus hygiene in [lib.rs](../../../../src-tauri/src/lib.rs): `open_clipboard_hud_internal` captures `clipboard_prev_fg` before dismissing Start/Flyout, and `close_clipboard_hud_internal` calls `allow_set_foreground_any()` + `focus_or_toggle_window` before hiding `clipboard`.
- Expanded frontend and Rust invariant test suites across [shellHostLogic.test.ts](../../../../src/lib/shellHostLogic.test.ts), [altTabLogic.test.ts](../../../../src/lib/altTabLogic.test.ts), [osdLogic.test.ts](../../../../src/lib/osdLogic.test.ts), [clipboardLogic.test.ts](../../../../src/lib/clipboardLogic.test.ts), [dwm_thumbs.rs](../../../../src-tauri/src/dwm_thumbs.rs), and [lib.rs](../../../../src-tauri/src/lib.rs).

## Plan Change Log

## Review Triage Log

### 2026-11-25 — Review pass
- verdicts: 5 findings — high 1, medium 2, low 2, false 0, maybe-false 0
- findings:
  - `[high]` `[patch]` `teardown_alttab_helper_and_thumbs` double-incremented `alttab_relay_gen` on non-Helper `Alt+Tab` commits, cancelling its own `SetElevatedHookRelay(false)` teardown RPC — Verified at `src-tauri/src/lib.rs:1293-1306`, `3966-3968`, `4775-4801` and `elevated_helper.rs:5244-5286`. Patched by moving `st.helper.mark_alttab_relay_active(false)` inside `if was_helper_owned` so only the single call consuming Helper ownership advances `alttab_relay_gen`, plus added a Rust invariant assertion in `story41_*`.
  - `[medium]` `[patch]` `scrollbar-width: thin` / `scrollbar-color` on `.clip-hud-list` suppressed `tokens.css` `6px` `::-webkit-scrollbar` in Chromium 121+ WebView2 — Verified at `src/styles/clipboard.css:189-190` and `src/styles/tokens.css:137-141`. Patched by removing `scrollbar-width` and `scrollbar-color` from `.clip-hud-list` and updating `src/lib/clipboardLogic.test.ts` to enforce their absence while asserting global `::-webkit-scrollbar`.
  - `[medium]` `[patch]` `close_clipboard_hud_internal` restored `clipboard_prev_fg` without guarding on HUD visibility or consuming the HWND, allowing racing closes to yank focus back to a stale window — Verified at `src-tauri/src/lib.rs:3972-3975`, `4143-4157`, `9881-9888`, `11652-11670`. Patched by clearing `clipboard_prev_fg` in `hide_shell_window_internal("clipboard")` and guarding `close_clipboard_hud_internal` with `is_window_visible("clipboard")` + `clipboard_prev_fg.swap(0, Ordering::AcqRel)`, plus added assertions in `story43_*`.
  - `[low]` `[patch]` Reusing `VolIcon` in `OsdView` rendered the muted `X` icon for unmuted `0%` volume and shifted outer-wave threshold from `>= 50` to `> 50` — Verified at `src/components/Icons.tsx:179-200` and `src/components/overlays/OsdView.tsx:198`. Patched by adding optional `distinctZero?: boolean` to `VolIcon` (default `false`), passing it from `OsdView.tsx` to preserve dimmed unmuted `0%` wave and `>= 50` outer wave, and adding SSR assertions in `src/lib/osdLogic.test.ts`.
  - `[low]` `[patch]` `src/lib/altTabLogic.test.ts` omitted per-line `var(--font-scale, 1)` assertion on `alttab.css` `font-size` declarations — Verified at `src/lib/altTabLogic.test.ts:244-253`. Patched by adding `expect(line).toContain('var(--font-scale, 1)')` inside the `fontSizeLines` loop.

### 2026-11-25 — Follow-up review pass
- verdicts: 1 finding — high 0, medium 1, low 0, false 0, maybe-false 0
- findings:
  - `[medium]` `[patch]` `src/styles/alttab.css:159-160` still declared `scrollbar-width: thin` / `scrollbar-color`, disabling `.alttab-scroll::-webkit-scrollbar*` (`6px` rounded Obsidian scrollbar) in Chromium 121+ WebView2 — Verified at `src/styles/alttab.css:154-179` and `src/lib/altTabLogic.test.ts:241`. Patched by deleting `scrollbar-width` and `scrollbar-color` from `.alttab-scroll` and adding negative assertions in `src/lib/altTabLogic.test.ts`. Zero new findings across the entire 28-file sweep diff; converged.

## Verification

**Commands:**
- `pnpm build` -- expected: zero TypeScript or Vite bundle errors.
- `pnpm exec tsc --noEmit --noUnusedLocals --noUnusedParameters` -- expected: exit 0 with zero unused-symbol warnings.
- `pnpm test` -- expected: all Vitest suites pass including expanded Epic 4 overlay & cascade tests.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust tests pass with zero compiler warnings.
- `pnpm tauri build` -- expected: standalone Windows release `.exe` builds cleanly after all checks and review pass.

**Manual checks (if no CLI):**
- Inspect rendered `?view=alttab`, `?view=osd`, `?view=clipboard`, and Settings Studio (`<= 780px` & desktop) via headless browser captures verifying Architectural Obsidian craft, zero clipping, single focus ring, dark scrollbars, and responsive 2-col `.studio-seg-4` wrap.

## Auto Run Result

### Summary of Implemented Change
Completed the Epic 4 (`epic-system-overlays-release`, Story 4.4) pure refactor and cleanup sweep across all three PrismBar 2.0 system overlays (**Alt+Tab**, **System OSD**, **Clipboard HUD `Win+V`**) with zero new functional scope. Removed dead Story 1.1 overlay stubs (`OverlayHostView`, `.shell-overlay-root`/`.shell-alttab-*`/`.shell-osd-*`/`.shell-clipboard-*`) clearing `tsc --noUnusedLocals --noUnusedParameters`, aligned `DEFAULT_HOTKEY_SETTINGS.winV` to `true`, restored `src/main.tsx` as the sole CSS cascade root and fixed responsive `.studio-seg-4` 2-column wrapping, eliminated Chromium 121+ WebView2 `scrollbar-width`/`scrollbar-color` conflicts across both Clipboard HUD and Alt+Tab so custom `6px` dark scrollbars render everywhere, deduplicated React event subscriptions and SVG icons (`subscribeWindowEvents`, `Icons.tsx`), consolidated all 5 Rust shell teardown sites into idempotent `shutdown_shell_subsystems`, decomposed `dwm_thumbs.rs` slot sync and wired `prune_fallback_thumbnails`, hardened `Win+V` open/close focus hygiene, and verified everything across automated suites, headless browser captures, two independent Quick review passes, and a clean standalone Windows release executable (`src-tauri/target/release/prismbar.exe`).

### Files Changed (28 source/test/style files + plan)
- `src/main.tsx` — Removed unused `OverlayHostView` import (`TS6133`); sole CSS cascade root for overlay styles.
- `src/components/ShellHostFrame.tsx` — Removed dead `OverlayHostView` stub and unused overlay imports.
- `src/styles/shell-host.css` — Deleted dead `.shell-overlay-root`/`.shell-alttab-*`/`.shell-osd-*`/`.shell-clipboard-*` rules.
- `src/lib/shellHostLogic.ts` — Flipped `DEFAULT_HOTKEY_SETTINGS.winV` to `true` matching Rust defaults.
- `src/components/start/StartSettingsOverlay.tsx` — Reused `normalizeHotkeySettings` and `normalizeAltTabSettings`.
- `src/lib/ipc.ts` — Added shared `subscribeWindowEvents` subscription helper with cancellation cleanup.
- `src/components/Icons.tsx` — Parameterized `VolIcon` (`size`, `distinctZero`), `MusicNoteIcon`, `PinIcon` (`size`, `filled`), and `PasteIcon` for zero-regression reuse in overlays.
- `src/components/overlays/AltTabView.tsx` — Dropped duplicate direct `.css` import and switched to `subscribeWindowEvents`.
- `src/components/overlays/OsdView.tsx` — Dropped direct `.css` import and redundant `shell-osd-root` class; reused `VolIcon` (`distinctZero`), `MusicNoteIcon`, `isBarOsdCategory`, and `subscribeWindowEvents`.
- `src/components/overlays/ClipboardView.tsx` — Dropped direct `.css` import; reused `PinIcon`/`PasteIcon`, `subscribeWindowEvents`, `resolveSurfaceMotion`, `shouldApplyWindowVisibility`, clean `hudVisible` init, rAF cleanup, and outer-gutter `onMouseDown` dismiss.
- `src/styles/clipboard.css` — Deleted duplicate `.studio-seg-4`, removed `scrollbar-width`/`scrollbar-color` and redundant `::-webkit-scrollbar*` so global `6px` dark scrollbar applies, scaled `11px` badges/buttons with `--font-scale`, and suppressed duplicate `:focus-visible` shadow.
- `src/styles/alttab.css` — Removed `scrollbar-width: thin` and `scrollbar-color` from `.alttab-scroll` so `.alttab-scroll::-webkit-scrollbar*` (`6px` rounded dark scrollbar) renders in Chromium 121+ WebView2.
- `src/styles/style-studio.css` — Extracted reusable `.k-seg-control*` styles into `tokens.css`.
- `src/styles/tokens.css` — Added shared `.k-seg-control*` and `.clip-kind-tag.k-image` tokens with `--font-scale` floor.
- `src/lib/shellHostLogic.test.ts` — Updated overlay tests to render `AltTabView`/`OsdView`/`ClipboardView` directly and assert dead CSS removal + `alttab.css` matte/zero-blur invariants.
- `src/lib/altTabLogic.test.ts` — Added per-line `--font-scale`, zero direct `.css` import, `main.tsx` cascade, and no `scrollbar-width`/`scrollbar-color` assertions.
- `src/lib/osdLogic.test.ts` — Added unmuted `0%` vs muted SSR assertions, per-line `--font-scale`, `isBarOsdCategory`, and `main.tsx` cascade checks.
- `src/lib/clipboardLogic.test.ts` — Added `ClipboardView` SSR suite across all 5 states, outer-gutter dismiss, per-line `--font-scale`, global `::-webkit-scrollbar` inheritance, and `.studio-seg-4` isolation assertions.
- `src-tauri/src/config.rs` — Exported shared `pub(crate) fn lock_unpoisoned`; dropped obsolete `#[allow(dead_code)]` on `local_appdata`.
- `src-tauri/src/coordinator.rs` — Added `MonitorWorkArea::effective_work_area` deduplicating 5 fallback blocks; cleaned stale `Osd` flyout test/comment.
- `src-tauri/src/dwm_thumbs.rs` — Reused `config::lock_unpoisoned` and `win_shell::wide`; added `css_slot_to_physical_rect_unclamped` (with overhang unit test) and `fallback_sync_result`; decomposed `ThumbsWorkerState::sync_slots`.
- `src-tauri/src/audio.rs` — Reused `config::lock_unpoisoned` and `windows_tracker::ComGuard`.
- `src-tauri/src/media.rs` — Removed unused `MediaInfo` alias and reused `config::lock_unpoisoned`.
- `src-tauri/src/windows_tracker.rs` — Removed unused `list_alttab_windows_mru` wrapper and reused `config::lock_unpoisoned`.
- `src-tauri/src/system_widgets.rs` — Removed unused `mark_clipboard_image_persisted`, gated legacy pre-vault clipboard helpers to `#[cfg(test)]`, replaced `MAX_CLIPBOARD_ENTRIES` with `DEFAULT_CLIPBOARD_MAX_ENTRIES`, and reused `config::lock_unpoisoned`.
- `src-tauri/src/win_shell.rs` — Cleaned legacy `testbar-*` thread names and stale `osd` flyout doc comments.
- `src-tauri/src/elevated_helper.rs` — Reused `win_shell::{is_alt_vk, is_shift_vk}` and `config::lock_unpoisoned`.
- `src-tauri/src/lib.rs` — Consolidated all 5 teardown paths into idempotent `shutdown_shell_subsystems`, extracted `teardown_alttab_helper_and_thumbs` (guarded so only Helper-owning teardown advances `alttab_relay_gen`), `is_overlay_still_foreground`, `close_target_hwnd_with_helper_fallback`, `toggle_image_clip_pin`/`toggle_text_clip_pin`, hardened `Win+V` open/close focus hygiene (visibility guard + atomic `clipboard_prev_fg.swap(0)` before hide), wired `prune_fallback_thumbnails`, used `compute_effective_scale`, dropped dead OSD builder `position` param, and expanded `story41`/`story42`/`story43` invariant tests.

### Review Findings Breakdown
- **Pass 1 (`quick`, independent context-free reviewer):** 5 findings — all 5 verified real and patched:
  - Patched (`high`: 1): `teardown_alttab_helper_and_thumbs` double-incrementing `alttab_relay_gen` on non-Helper `Alt+Tab` commits -> guarded `mark_alttab_relay_active(false)` inside `if was_helper_owned`.
  - Patched (`medium`: 2): `scrollbar-width`/`scrollbar-color` disabling `::-webkit-scrollbar` on `.clip-hud-list` -> removed standard overrides; `close_clipboard_hud_internal` restoring stale `prev_fg` on racing closes -> added `is_window_visible("clipboard")` + `clipboard_prev_fg.swap(0)` guard and cleared `clipboard_prev_fg` on hide.
  - Patched (`low`: 2): `VolIcon` muted `X` on unmuted `0%` volume -> added `distinctZero` prop for `OsdView`; missing per-line `--font-scale` assertion in `altTabLogic.test.ts` -> added assertion.
  - Deferred: 0. Rejected: 0.
- **Follow-up Pass 2 (`quick`, fresh independent context-free reviewer):** 1 finding — verified real and patched:
  - Patched (`medium`: 1): `src/styles/alttab.css:159-160` remaining `scrollbar-width: thin` / `scrollbar-color` disabling `.alttab-scroll::-webkit-scrollbar*` -> removed and locked with negative assertions in `altTabLogic.test.ts`.
  - Patched (`high`: 0, `medium`: 1, `low`: 0). Deferred: 0. Rejected: 0.
- **Follow-up review recommendation:** `false` (follow-up pass patched 0 `high` entries and 1 trivial `medium` CSS deletion; converged cleanly).

### Verification Performed
- `pnpm exec tsc --noEmit --noUnusedLocals --noUnusedParameters` — PASS (exit 0, zero unused symbols).
- `pnpm build` — PASS (`tsc && vite build`, 115 modules).
- `pnpm test` — PASS (22/22 test files, 257/257 tests).
- `cargo test --manifest-path src-tauri/Cargo.toml` — PASS (371 passed, 0 failed, 2 ignored, zero Rust compiler warnings).
- Headless Edge visual & DOM verification across 15 fresh renders (`?view=alttab` grid/compact/empty, `?view=osd` volume/muted/brightness/layout/caps_on/media, `?view=clipboard` populated/empty/paused/search-empty, and Settings Studio desktop `1020px` vs narrow `720px`) — PASS (0 exceptions, 0 horizontal overflow, 0 sub-11px text nodes, `.studio-seg-4` wraps cleanly 4 -> 2 cols, custom `6px` dark scrollbar visually confirmed in PNG captures).
- `pnpm tauri build --no-bundle` — PASS (standalone Windows release executable built cleanly at `src-tauri/target/release/prismbar.exe`, 27,911,680 bytes; bare `pnpm tauri build` requires `TAURI_SIGNING_PRIVATE_KEY` only for updater `.sig` packaging).

### Residual Risks
- Live desktop runtime verification on physical Windows 11 (`Alt+Tab` DWM thumbnail live compositing over elevated/standard windows, physical `Win+V` paste into external apps, hardware volume/brightness OSD triggers) was not executed interactively to avoid disrupting the user's running installed `PrismBar` desktop session; full live end-to-end verification is scheduled in HITL Story 4.5.
- `cargo-clippy` is not installed on the local Rust toolchain (`stable-x86_64-pc-windows-msvc`); static inspection and `cargo test` confirmed zero compiler warnings.
