---
title: 'Clipboard HUD (Win+V) with PNG screenshot history, search, pinning & Shift+Enter plain-text paste'
type: 'feature'
ticket: '3'
created: '2026-11-25'
status: 'built'
baseline_revision: 'c97dc21'
route: 'full'
route_source: 'auto'
risk: 'medium'
review: 'quick'
review_source: 'pinned'
lenses_ran:
  - 'quick'
review_loop_iteration: 2
followup_review_recommended: false
context:
  - 'AGENTS.md'
  - '_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/mockups/04-overlays-alttab-osd-clipboard.html'
warnings: []
deferred: []
---

<intent-contract>

## Intent

**Problem:** The pre-warmed `clipboard` overlay currently renders a static placeholder (`OverlayHostView`), `Win+V` defaults to disabled in `HotkeySettings`, the continuous clipboard listener captures text only without PNG screenshot history or rich-vs-plain paste distinction, and there is no `364×488px` Kapsula-inspired Clipboard HUD with cursor/center anchoring, segmented filtering, lazy image thumbnails, or clipboard vault Settings.

**Approach:** Extend the single continuous `ClipboardService` (`src-tauri/src/system_widgets.rs`) with PNG-compressed `CF_DIB`/`CF_DIBV5`/`CF_BITMAP`/`PNG` image capture, optional bounded `CF_HTML`/`CF_RTF` capture for rich-vs-plain paste, a configurable `50`-entry / `80 MiB` RAM vault storing pinned PNGs atomically in `%LOCALAPPDATA%\PrismBar\clipboard-pins\<id>.png` (metadata-only in `config.json`, `AD-14` §1), a race-free `GetClipboardSequenceNumber()` self-recapture ignore guard, and `previous_foreground_hwnd` capture + restore with `Enter` / `Shift+Enter` plain-text paste. Enable `Win+V` by default on Epic 1's centralized hotkey router (`AD-11` §3), position the pre-warmed `396×520px` (`364×488px` card + `16px` gutter) `clipboard` window near the cursor or centered across `100%–225%` DPI + `TextScaleFactor`, dismiss cleanly on `Esc`/click-outside/focus-loss, build the Architectural Obsidian `ClipboardView` with live `theme.json` sync (`<= 150 ms`), instant search, `SegmentedControl` (`Всё / Закреплённые / Картинки`), rich URL/code/HEX/path/screenshot cards, lazy `get_clipboard_image(id)` previews, inner-SVG-pop pinning, 1-click «Очистить незакреплённые», Start clipboard widget sync, and Settings controls.

## Boundaries & Constraints

**Always:**
- Keep `clipboard` in `tauri.conf.json` with `resizable: false`, `transparent: true`, `alwaysOnTop: true`, `skipTaskbar: true`, `visible: false`, `dragDropEnabled: false`, and `396×520px` (`364×488px` HUD + `16px` gutter) scaled by `effective_scale = (dpi / 96.0) * (text_scale_factor / 100.0)` (`AD-9`).
- Capture `previous_foreground_hwnd` strictly BEFORE showing `clipboard` (`Win+V`); advance the `GetClipboardSequenceNumber()` ignore guard BEFORE `CloseClipboard()` on every self-write so pasting never self-recaptures (`AD-14` §1).
- Preserve private password-manager exclusion (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, and fail-closed `CanIncludeInClipboardHistory`) across BOTH text and image capture (`AD-14` §1, Epic 4 `R3`).
- Store pinned binary PNG screenshots strictly outside `config.json` in `%LOCALAPPDATA%\PrismBar\clipboard-pins\<id>.png` with sanitized IDs (zero path traversal) and metadata-only entries in `config.json` (`AD-4`, `AD-14` §1).
- Fetch image thumbnails lazily via `get_clipboard_image(id)` IPC only while visible (NEVER `prismql`, NEVER inline Base64 in `ClipboardEntry` / `clipboard-updated`) (`AD-14` §1).
- Gate `clipboard-updated` IPC emission strictly to visible `"start"` and/or visible `"clipboard"` windows (0% hidden-window IPC churn, `AD-6`).
- Enforce Architectural Obsidian UI (`DESIGN.md`, `EXPERIENCE.md`): `--bg-elevated` (`0.97` alpha) HUD frame, `--border-strong`, `SegmentedControl`, `< 70%` WCAG AA dark scrim on `.clip-list`, inner `<svg>` pop on Pin without squishing button frame, zero hover vertical jump, `>= 11px` floor, custom `6px` dark scrollbars, zero emoji, zero inline tutorial banners, motion profiles + `prefers-reduced-motion` + `data-window-hidden="true"` animation pause.
- Release `Win+V` immediately on exit or `Ctrl+Alt+Shift+Esc` (`AD-2`, `AD-11`).

**Never:**
- Never store inline Base64 image data inside `config.json` (`AD-4`, `AD-14`).
- Never use `prismql` for clipboard images (`AD-14` §1).
- Never allow `Shift+Enter` plain-text paste to leak `CF_HTML`/`CF_RTF` formats or trigger `Ctrl+Shift+V` due to still-held physical Shift.
- Never inject DLLs into `explorer.exe` or mutate `AD-1` invariants on `taskbar`, `start`, `flyout`, `alttab`, or `osd`.

</intent-contract>

## Code Map

- `src-tauri/src/config.rs` -- Enable `hotkeys.win_v` by default; add `ClipboardSettings`, `ClipboardSettingsPatch`, `PinnedClipboardImageMeta`, disk path helpers (`%LOCALAPPDATA%\PrismBar\clipboard-pins\`), atomic setters, normalization, and unit tests.
- `src-tauri/src/win_shell.rs` -- Include `HOTKEY_MASK_CLIPBOARD_WIN_V` in `HOTKEY_MASK_DEFAULT`; expose `current_foreground_hwnd()`; update router tests.
- `src-tauri/src/coordinator.rs` -- Add `ClipboardAnchorMode`, `CLIPBOARD_*` layout constants, `compute_clipboard_window_rect` (cursor flip + center + DPI/TextScale clamp), include `"clipboard"` in `has_open_overlay()`, and add unit tests.
- `src-tauri/src/system_widgets.rs` -- Build `ClipboardVault` (`50`-entry / `80 MiB` RAM cap, SHA-256 PNG dedup, validated `PNG` -> `CF_DIBV5` -> `CF_DIB` -> `CF_BITMAP` `GetDIBits` capture & write, `96 MiB` decoded pixel OOM guard, normalized NUL-terminated `CF_HTML`/`CF_RTF` capture + `Shift+Enter` plain-text paste with Shift release, lazy downscaled PNG thumbnails, atomic disk-backed pinned PNGs & safe unpinning, lock-held `GetClipboardSequenceNumber()` ignore guard, fail-closed private exclusion including `"Clipboard Viewer Ignore"`), with unit tests.
- `src-tauri/src/lib.rs` & `src-tauri/src/macos/app.rs` -- Wire `Win+V` open/close, `previous_foreground_hwnd` capture/restore, cursor/center rect + `16px` backdrop insets, click-outside & focus-loss dismissal, dual visible-window clipboard sync (`start` + `clipboard`), atomic pinned image persistence (`toggle_clip_pin` / `delete_clipboard_entry`), and IPC commands (`get_clipboard_hud_state`, `get_clipboard_image`, `paste_clipboard_item`, `copy_clipboard_item`, `close_clipboard_hud`, `set_clipboard_settings`).
- `src/lib/ipc.ts`, `src/lib/clipboardLogic.ts` & `src/lib/clipboardLogic.test.ts` (NEW) -- Typed Clipboard HUD models/IPC wrappers, pure filtering/search/keyboard-selection/relative-time/byte-format/demo-fixture logic, and Vitest + CSS anti-slop tests.
- `src/components/overlays/ClipboardView.tsx` & `src/styles/clipboard.css` (NEW) -- `364×488px` Kapsula-HUD Architectural Obsidian Clipboard overlay with instant search, `SegmentedControl` (`Всё / Закреплённые / Картинки`), rich HEX/code/URL/path/image cards, visibility-gated lazy `get_clipboard_image(id)` loader, inner-SVG-pop Pin, IME-safe `↑`/`↓`/`Enter`/`Shift+Enter`/`Ctrl+P` (`KeyP`)/`Delete`/`Esc` keyboard flow, WAAPI re-entry motion on repeat `Win+V`, empty states, pause toggle, and 1-click «Очистить».
- `src/main.tsx`, `src/components/ShellHostFrame.tsx`, `src/styles/themes.css`, `src/components/SegmentedControl.tsx`, `src/lib/searchLogic.ts`, `src/lib/searchLogic.test.ts`, `src/components/start/StartSpaces.tsx`, `src/lib/startLogic.ts`, `src/components/start/StartSettingsOverlay.tsx`, `src/components/StartView.tsx` -- Route `?view=clipboard` to `<ClipboardView />`, wire Start Search & Start clipboard widget to `pasteClipboardItem`/`copyClipboardItem` by vault ID (preserving PNG screenshots & rich formats without self-recapture), add «Буфер обмена (Win+V)» Settings group, and wire reduced-motion/hidden pause.

## Tasks & Acceptance

- [x] `src-tauri/src/config.rs`, `src-tauri/src/win_shell.rs`, `src-tauri/src/coordinator.rs` -- Clipboard settings/pin-image metadata, `Win+V` default hotkey mask, DPI+TextScale cursor/center window rect & click-outside overlay tracking.
- [x] `src-tauri/src/system_widgets.rs` -- PNG image + rich text vault (`50` entries / `80 MiB`), pinned disk storage, lock-held `GetClipboardSequenceNumber()` ignore guard, fail-closed private exclusion, OOM-safe PNG/DIB decoding, and `Enter` / `Shift+Enter` paste.
- [x] `src-tauri/src/lib.rs` & `src-tauri/src/macos/app.rs` -- `Win+V` lifecycle, `previous_foreground_hwnd` capture/restore, IPC commands, backdrop sync, atomic pin persistence, and visible-only Start+HUD sync.
- [x] `src/lib/ipc.ts`, `src/lib/clipboardLogic.ts`, `src/lib/clipboardLogic.test.ts`, `src/components/overlays/ClipboardView.tsx`, `src/styles/clipboard.css`, `src/main.tsx`, `src/components/ShellHostFrame.tsx`, `src/components/SegmentedControl.tsx`, `src/styles/themes.css` -- Architectural Obsidian `364×488px` Clipboard HUD & unit tests.
- [x] `src/lib/searchLogic.ts`, `src/lib/searchLogic.test.ts`, `src/components/start/StartSpaces.tsx`, `src/lib/startLogic.ts`, `src/components/start/StartSettingsOverlay.tsx`, `src/components/StartView.tsx` -- Start Search & Start clipboard widget PNG/rich sync + Settings «Буфер обмена (Win+V)» controls.
- [x] Run `pnpm build`, `pnpm test`, `cargo test`, visual browser inspection across all states, and independent code review loop (2 passes -> 0 high/medium remaining).

## Implementation Notes

- **Continuous Clipboard Vault & PNG Pipeline (`AD-4`, `AD-14` §1):** [`system_widgets.rs`](../../../../../../src-tauri/src/system_widgets.rs) runs a single continuous `WM_CLIPBOARDUPDATE` listener off the WndProc pump capturing text (+ NUL-normalized bounded `CF_HTML`/`CF_RTF`) and images via `PNG` -> `CF_DIBV5` -> `CF_DIB` -> `CF_BITMAP` (`GetDIBits`) with `parse_png_info`/`can_decode_dib_header` open-clipboard pre-validation so unsupported DIBs or corrupt PNGs fall through to GDI conversion. Decoded buffers enforce a hard `96 MiB` ceiling (`MAX_DECODED_IMAGE_BYTES`) prior to allocation. Pinned PNG files persist atomically under `%LOCALAPPDATA%\PrismBar\clipboard-pins\<id>.png` with metadata-only records in `config.json`.
- **Race-Free Self-Recapture Guard & Fail-Closed Privacy:** `write_clipboard_text_ex` and `write_clipboard_image_png` record `GetClipboardSequenceNumber()` into `IGNORED_CLIP_SEQ` (`Release`) right before `CloseClipboard()`, and `read_clipboard_payload_attempts` validates `GetClipboardSequenceNumber()` while holding `OpenClipboard()`, eliminating TOCTOU races. Private clipboard exclusion checks `ExcludeClipboardContentFromMonitorProcessing`, `"Clipboard Viewer Ignore"`, and fail-closed `CanIncludeInClipboardHistory` across both text and images.
- **`Win+V` Overlay Lifecycle & Architectural Obsidian HUD (`AD-8`, `AD-9`, `AD-11`):** Enabled `hotkeys.win_v` by default (`HOTKEY_MASK_DEFAULT == HOTKEY_MASK_ALL`). [`lib.rs`](../../../../../../src-tauri/src/lib.rs) captures `previous_foreground_hwnd` before showing `"clipboard"`, anchors at cursor (with smart edge flipping) or monitor center scaled by `(dpi / 96.0) * (text_scale_factor / 100.0)` with `16px` backdrop insets, and dismisses cleanly on `Esc`, click-outside (`has_open_overlay()`), or focus-loss. [`ClipboardView.tsx`](../../../../../../src/components/overlays/ClipboardView.tsx) and [`clipboard.css`](../../../../../../src/styles/clipboard.css) deliver the `364×488px` Architectural Obsidian HUD with lazy visibility-gated `get_clipboard_image(id)` loading, inner-SVG-pop Pin, IME-safe RU/EN keyboard navigation, and Start Search / Start widget parity.

## Review Triage Log

### 2026-11-25 — Review pass 1
- verdicts: 10 findings — high 4, medium 4, low 2, false 0, maybe-false 0
- findings:
  - `[high]` `[patch]` `src-tauri/src/lib.rs` & `src-tauri/src/system_widgets.rs` unpinning under entry/RAM caps could leave zombie pins, orphan `.png` files, or 0-byte unpinned image cards — verified real: drove disk + config mutations strictly from `before_entry`/`target_pinned`, added atomic `ClipboardVault::set_pin_state` / `set_clipboard_pin_atomic` clearing `persisted_pin_ids` and restoring PNG bytes before `enforce_limits()`, and deleted disk PNG unconditionally on unpin with unit tests.
  - `[high]` `[patch]` `src/components/overlays/ClipboardView.tsx` discarded in-flight thumbnail IPC on filter/search changes without clearing `requestedThumbsRef` (permanently locking cards on placeholders) and eagerly decoded pinned PNGs while hidden at startup — verified real: added `visible` on `ClipboardHudState` + `hudVisible` visibility gate + `validImageIdsRef` with `mountedRef` check so thumbnails fetch only when visible and never lock on placeholders.
  - `[high]` `[patch]` `src-tauri/src/system_widgets.rs` allocated `reader.output_buffer_size()` unconditionally in `decode_png_to_rgba` (allowing 1 GiB OOM spike from a tiny `16384×16384` IHDR) and left `rgba_to_dib_bytes` unchecked — verified real: enforced `MAX_DECODED_IMAGE_BYTES` (`96 MiB`) in `is_valid_image_dims`, `parse_png_info`, `decode_png_to_rgba` pre-allocation, `parse_dib_header`, and `rgba_to_dib_bytes -> Result<Vec<u8>, String>` with crafted OOM header test.
  - `[high]` `[patch]` `src-tauri/src/system_widgets.rs` exclusive `if/else if` image format chain skipped `CF_BITMAP` (`GetDIBits`) whenever Windows auto-synthesized an unsupported `CF_DIBV5`/`CF_DIB` or an app wrote corrupt `"PNG"` — verified real: added `can_decode_dib_header` and open-clipboard `parse_png_info`/`can_decode_dib_header` validation so unsupported/corrupt payloads fall through to `GetDIBits`, with unit tests.
  - `[medium]` `[patch]` `src-tauri/src/system_widgets.rs` `GetClipboardSequenceNumber()` ignore-guard checked pre-open and post-encode outside `OpenClipboard()` (TOCTOU dropping external screenshots or recapturing self-writes) — verified real: checked `open_seq` inside `read_clipboard_payload_attempts` while holding `OpenClipboard()` and removed racy `post_seq` re-check.
  - `[medium]` `[patch]` `src/lib/searchLogic.ts`, `src/components/StartView.tsx`, `src/components/start/StartSpaces.tsx` pasted/copied screenshot labels as plain text via `copy_to_clipboard` (`mark_ignore = false`), breaking PNGs and triggering self-recapture — verified real: carried `clipId`/`clipKind` on `SearchCorpusItem`, routed through `pasteClipboardItem`/`copyClipboardItem`, removed plain-text `.catch()` overwrite in `StartSpaces.tsx`, and added Vitest coverage in `searchLogic.test.ts`.
  - `[medium]` `[patch]` `src-tauri/src/system_widgets.rs` failed open on unreadable/1-byte `CanIncludeInClipboardHistory` and omitted legacy `"Clipboard Viewer Ignore"` — verified real: added `"Clipboard Viewer Ignore"` check and fail-closed `parse_can_include_history_bytes` with unit tests.
  - `[medium]` `[patch]` `src/components/overlays/ClipboardView.tsx` & `src/components/SegmentedControl.tsx` had keyboard edge cases (IME hijack, `Enter` repeat/double-click double-paste, broken `Ctrl+P` on RU layout, `SegmentedControl` Arrow bubble) — verified real: added IME guard, `defaultPrevented`, `repeat` + `pastingRef` guard, `e.code === 'KeyP'`, `e.stopPropagation()` in `SegmentedControl`, and `[role="radiogroup"]` guard.
  - `[low]` `[patch]` `src-tauri/src/system_widgets.rs` copied trailing `GlobalAlloc` heap slack past NUL in `CF_HTML`/`CF_RTF` — verified real: added `normalize_cstr_clipboard_bytes` with unit test.
  - `[low]` `[patch]` `src/components/overlays/ClipboardView.tsx` `clipHudEnter` animation did not replay on subsequent `Win+V` opens — verified real: added WAAPI re-entry animation on `openSeq > 1` honoring `data-motion="none"`, `prefers-reduced-motion`, and `--motion-duration-scale`.

### 2026-11-25 — Review pass 2
- verdicts: 2 findings — high 0, medium 0, low 2, false 0, maybe-false 0 (all 10 Pass 1 findings verified closed)
- findings:
  - `[low]` `[patch]` `src-tauri/src/lib.rs` emitted `clipboard-hide` twice inside `hide_shell_window_internal` — verified real: removed the duplicate emission block.
  - `[low]` `[patch]` `src/components/overlays/ClipboardView.tsx` late initial `getClipboardHudState()` resolution could overwrite an early `clipboard-show` event — verified real: added `receivedLiveEvent` guard inside the subscription effect so live events always win over stale initial hydration.

## Verification

**Commands (all passed after final edit):**
- `pnpm build` — TypeScript + Vite production bundle: 0 errors.
- `pnpm test` — Vitest: 22/22 test files passed, 256/256 tests passed (including `clipboardLogic.test.ts` and updated `searchLogic.test.ts`).
- `cargo test --manifest-path src-tauri/Cargo.toml` — Rust tests: 371 passed, 0 failed, 2 ignored, 0 compiler warnings.

**Visual browser verification:**
- Inspected live `?view=clipboard` at exact `396×520` viewport across populated (HEX, Code, Screenshot, scrolled Text/URL/Path), `search-empty`, and `paused` states; refined code line-clamp inner wrapper and screenshot timestamp metadata to avoid duplicate resolution labels or clipped 4th line peeks.
- **Not manually tested live on Windows 11 desktop:** physical `Win+V` interception over live Windows apps, hardware DPI `100%–225%`, and live password-manager clipboard formats remain for live desktop acceptance in Story 4.5.

## Auto Run Result

- **Summary:** Implemented Story 4.3 («Clipboard HUD (Win+V) with PNG screenshot history, search, pinning & Shift+Enter plain-text paste») per `AD-3`, `AD-4`, `AD-6`, `AD-8`, `AD-9`, `AD-11`, `AD-14` §1, `DESIGN.md`, and `EXPERIENCE.md`. Passed full frontend/Rust builds, 256 Vitest + 371 Rust tests, browser visual inspection across states, and 2 independent adversarial code review passes (0 high/medium remaining).
- **Files changed (22 code/test files + plan):**
  - `src-tauri/src/config.rs`, `src-tauri/src/win_shell.rs`, `src-tauri/src/coordinator.rs`, `src-tauri/src/system_widgets.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/macos/app.rs`
  - `src/lib/ipc.ts`, `src/lib/clipboardLogic.ts`, `src/lib/clipboardLogic.test.ts`, `src/lib/searchLogic.ts`, `src/lib/searchLogic.test.ts`, `src/lib/startLogic.ts`
  - `src/components/overlays/ClipboardView.tsx`, `src/styles/clipboard.css`, `src/components/SegmentedControl.tsx`, `src/components/ShellHostFrame.tsx`, `src/components/StartView.tsx`, `src/components/start/StartSettingsOverlay.tsx`, `src/components/start/StartSpaces.tsx`, `src/main.tsx`, `src/styles/themes.css`
