---
title: 'Win+E Obsidian Explorer window, tabs, F3 dual-pane, sidebar rail, unified 46px bar & open-location handoff'
type: 'feature'
ticket: '1'
created: '2026-11-24'
status: 'built'
baseline_revision: '4bf89bc306c442cb90ccf95f361ee39297c9d54e'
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
  - '_bmad-output/initiative-task-manager/tickets/epic-obsidian-explorer/epic-obsidian-explorer.md'
  - 'AGENTS.md'
warnings: ['oversized']
deferred: []
---

<intent-contract>

## Intent

**Problem:** PrismBar's pre-warmed `explorer` window currently renders a placeholder `DesktopHostView`, leaves `Win+E` interception off by default, routes `open_location` to native Windows `explorer.exe`, lacks persistent tabs, `F3` dual-pane workspaces, breadcrumb subfolder dropdowns, removable-drive safe eject, virtual Recent/Trash/Network views, and lacks the Architectural Obsidian standalone file explorer surface.

**Approach:** Enable `Win+E` default interception in the centralized non-blocking hotkey router (`AD-11`), upgrade `open_location(path, select_file)` into the race-free `WindowCoordinator` pending-handoff contract (`AD-15`), extend the shared `file_explorer.rs` engine and atomic `config.json` persistence (`AD-4`, `AD-14`), and replace `explorer`'s placeholder with a full Architectural Obsidian `ExplorerView` featuring collapsible sidebar rail, unlimited persistent tabs, `F3` dual-pane with independent tabs per pane, ONE unified `46–48px` header bar (breadcrumbs + per-segment subfolder dropdowns + `Ctrl+L`/`Alt+D` path edit, `Список`/`Сетка` segmented view toggle, `F3` dual-pane toggle, `⋯` overflow menu), and 10,000+-item virtualized List & Grid (`Ctrl+Wheel` zoom) views sharing the existing thumbnail LRU cache with PrismBar Start.

## Boundaries & Constraints

**Always:**
- Preserve every PrismBar baseline & 2.0 invariant (`AD-1`..`AD-9`, `AD-11`, `AD-14`, `AD-15`): keep `"resizable": false`, `"dragDropEnabled": true`, `"alwaysOnTop": false`, `"skipTaskbar": false` on `explorer`; keep all 8 borderless resize hit zones (`6px` edges / `10px` corners) and `SW_SHOW`/`SW_HIDE` visibility lifecycle; restore native `Win+E` immediately on exit or `Ctrl+Alt+Shift+Esc`.
- Share the single `file_explorer.rs` directory engine and `THUMBNAIL_CACHE` (`get_file_thumbnails`) with `StartFileExplorer` (zero duplicate file engine or thumbnail cache).
- Use command-scoped atomic `config.json` mutation (`save_explorer_session`) for persistent tabs/favorites/pane state (`AD-4`); never allow full-document `save_config` overwrites.
- Use Pointer Events (`pointerdown`/`pointermove`/`pointerup`) for all intra-window tab and favorite drag-reordering (`AD-9` §4) — NEVER HTML5 `draggable`.
- Use RAII COM (`ExplorerComGuard`) and Win32 `HANDLE` guards (`AD-5`), never calling `CoUninitialize` on `RPC_E_CHANGED_MODE`.
- Enforce Architectural Obsidian (`DESIGN.md`, `EXPERIENCE.md`): dark-only `#0e0e11`/`#121216`/`#17171c`/`#1f1f26` surfaces, Terracotta `#d95826`, bundled `Unbounded`/`Manrope`/`JetBrains Mono` (`tabular-nums`), ONE unified `46–48px` header bar below the slim tab strip (no stacked extra window titlebar), `< 70%` dark scrim (`--surface-scrim` `0.76`) on dense lists/grids, `@container` narrow column folding (`< 560px` pane / `< 1040px` window), custom `6px` dark scrollbars, zero emoji, zero tutorial banners, zero vertical hover jump.
- Keep `explorer` controls 100% live with ZERO dead placeholders: omit `Колонки`, `Инспектор`, `+ Создать`, QuickLook eye button, and search filter funnel until Stories `2.2`–`2.5` implement them (per Epic 2 Notes).

**Never:**
- Implement Story `2.2`–`2.5` features (Miller Columns, File Inspector, SHA-256, `ReadDirectoryChangesW` live watcher, streaming subfolder search, file copy/move/cut/paste/undo/Batch Rename/Properties, 1-level sliding-track Context Menu, QuickLook `prismql` protocol or CSP changes).
- Enable `Ctrl+Shift+Esc`, `Alt+Tab`, or `Win+V` by default (keep only `winStart`, `winX`, `winE` default `true`).
- Inject DLLs or read `explorer.exe` memory, add `WS_THICKFRAME`, use HTML5 `draggable`, or modify ticket tree files / push git commits.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| `Win+E` activation & recovery (`AD-11` §3) | Fresh default `HotkeySettings` + press `Win+E`; then disable `winE` or trigger `Ctrl+Alt+Shift+Esc` | Default `win_e` is `true` (`HOTKEY_MASK_DEFAULT` includes `HOTKEY_MASK_EXPLORER_WIN_E`); pressing `Win+E` swallows chord + `0xE8` suppresses native Start and shows pre-warmed `explorer`; disabling `winE` or emergency recovery passes `Win+E` natively | Saturated hook channel never blocks callback |
| Programmatic `open_location` handoff (`AD-15` §1) | Call `open_location(folderPath, Some(file))` or `open_location(filePath, None)` while `explorer` is hidden or already open | Resolves `(folder, selectFile)`, queues `PendingHandoff::OpenLocation` in `WindowCoordinator`, shows/focuses `explorer`, emits `explorer-open-location`; view activates matching tab or opens new tab, selects target file, scrolls it into view | Empty/control-char/non-existent path returns concise Russian error without crashing |
| Persistent tabs & `F3` dual-pane | Open/close/reopen (`Ctrl+T`/`W`/`Shift+T`/`Tab`), middle-click folder in new tab, pointer-drag reorder tabs, toggle `F3` dual-pane, switch panes with `Tab`, reload session | Left and right panes maintain independent tab lists, paths, history, sort, and view modes; `Ctrl+Shift+T` restores last closed tab; `save_explorer_session` persists atomically and restores cleanly on next launch | Closing last tab in right pane exits dual-pane; closing last tab in single pane hides window preserving that tab |
| Sidebar rail, Favorites, Drives & Virtual Roots | Collapse/expand rail, click `+` pin, pointer-drag reorder favorites, unpin custom favorite, click `Недавние`/`Корзина`/`Сеть`/user roots/drives, click safe-eject on removable vs fixed drive | Standard roots include Desktop, Downloads, Documents, Pictures, Videos, Home; `explorer://recent`, `explorer://trash`, `explorer://network` list live items without blocking; drives show tabular capacity bar (`>=80%` warn, `>=92%` danger); `eject_drive` ejects removable/optical drive | `eject_drive` rejects fixed/system drives (`C:\`) and reports locked drives with Russian error; broken Recent `.lnk` targets are skipped |
| Unified `46–48px` header & Breadcrumb dropdowns | Click Back/Forward/Refresh, `Alt+←`/`→`/`↑`, mouse XButton1/2, click breadcrumb segment, click segment `›` chevron dropdown, `Ctrl+L`/`Alt+D` path edit, `⋯` overflow actions | `list_subfolders(segmentPath)` populates subfolder dropdown popover for instant navigation; `Ctrl+L`/`Alt+D` focuses editable monospace path input (`Enter` navigates, `Esc` reverts); `⋯` toggles hidden files (`Ctrl+H`), opens Style Studio (`open_style_studio`), and opens current folder in stock Windows Explorer (`fs_open_in_explorer`) | Invalid typed path shows non-blocking Russian toast and preserves current listing |
| Virtualized List & Grid (`10,000+` items), `Ctrl+Wheel` zoom, narrow folding & `< 70%` scrim | 10,000+ entries in List and Grid; `Ctrl+Wheel` zoom in Grid; resize pane `< 560px` (window `< 1040px` dual-pane); theme glass opacity `< 70%` (`data-scrim-active="true"`) | Only visible slice + overscan renders in DOM; `Ctrl+Wheel` clamps tile size `92..=156px` and recomputes virtual grid columns/rows; `@container (max-width: 560px)` folds Date/Type columns cleanly; `< 70%` activates `--surface-scrim` (`0.76`) behind list/grid | Empty folder or inaccessible path renders clean empty/error state with retry/parent action |
| Hidden-window idle suspension (`AD-9` §5) | Hide `explorer` via `×` or idle `Esc`, then re-show via `Win+E` | On hide: cancels thumbnail debounce timers, flushes pending session save, closes popovers, sets `data-window-hidden="true"` pausing CSS animations; on show: refreshes visible pane(s) and consumes any pending handoff | Rapid hide/show cancels stale async directory/thumbnail responses via monotonic generation counter |

</intent-contract>

## Code Map

- `src-tauri/Cargo.toml` -- Add `Win32_System_IO` and `Win32_System_Ioctl` features to `windows` crate (`architecture-task-manager.md` Stack line 303) for safe removable-drive eject (`DeviceIoControl`).
- `src-tauri/src/file_explorer.rs` -- Extend `DriveEntry` (`drive_type`, `is_removable`), add `Videos` to `list_quick_roots()`, support virtual locations (`explorer://recent`, `explorer://trash`, `explorer://network`) inside `list_directory`, add `list_subfolders`, `resolve_open_location_target`, and `eject_drive` + `parse_ejectable_drive_letter` with RAII COM/HANDLE guards and unit tests.
- `src-tauri/src/config.rs` -- Set `HotkeySettings::default().win_e = true` (`#[serde(default = "default_hotkey_enabled_true")]`), add `ExplorerFavorite`, `ExplorerTabSession`, `ExplorerPaneSession`, `ExplorerSessionConfig`, `ExplorerSessionPatch`, `explorer` field on `TestBarConfig`, and atomic mutator `set_explorer_session` + unit tests.
- `src-tauri/src/win_shell.rs` -- Include `HOTKEY_MASK_EXPLORER_WIN_E` in `HOTKEY_MASK_DEFAULT` and update affected default-mask assertions in unit tests.
- `src-tauri/src/lib.rs` & `src-tauri/src/macos/app.rs` -- Upgrade `open_location(app, state, path, select_file)` to resolve target, queue `PendingHandoff::OpenLocation`, show/focus `explorer`, and emit `explorer-open-location`; register `list_subfolders`, `eject_drive`, and `save_explorer_session` commands; route `run_winx_action("explorer")` to Obsidian Explorer when `hotkeys.win_e` is enabled; keep macOS parity stubs aligned.
- `src/lib/ipc.ts` -- Extend `DriveEntry` (`driveType?`, `isRemovable?`), add `ExplorerFavorite`, `ExplorerTabSession`, `ExplorerPaneSession`, `ExplorerSessionConfig`, `ExplorerSessionPatch` types on `TestBarConfig`, and export typed wrappers `openLocation`, `listSubfolders`, `ejectDrive`, `saveExplorerSession`.
- `src/lib/shellHostLogic.ts` & `src/components/start/StartSettingsOverlay.tsx` -- Update `DEFAULT_HOTKEY_SETTINGS.winE = true` and Settings fallback.
- `src/lib/fileExplorerLogic.ts` -- Keep shared virtual list/grid/history/formatting helpers intact, extending `DriveEntry` with optional `driveType`/`isRemovable` and adding `computeScrollTopForListIndex` / `computeScrollTopForGridIndex`.
- `src/lib/explorerSessionLogic.ts` (new) -- Pure, Vitest-tested multi-pane tab state machine (`left`/`right` independent tabs, `Ctrl+T/W/Shift+T/Tab`, reorder, `open-location` tab/selection resolution), multi-select reducer, favorites pin/unpin/reorder reducer, Grid `Ctrl+Wheel` zoom math (`92..=156px`), and deterministic browser-preview mock listings (including a 10,000-file stress folder for live visual verification).
- `src/components/explorer/ExplorerView.tsx` & `src/styles/obsidian-explorer.css` (new) -- Full Architectural Obsidian standalone Explorer UI (8 frameless resize hit zones, collapsible `#121216` sidebar rail, slim tab strip with integrated drag/window controls & `⋯` overflow, ONE unified `46–48px` header bar with Back/Forward/Refresh, clickable breadcrumbs + per-segment subfolder dropdowns + `Ctrl+L`/`Alt+D` path edit, `SegmentedControl` `Список`/`Сетка`, `2 панели (F3)` toggle, dual-pane independent per-pane tab strips, virtualized List & Grid sharing `get_file_thumbnails`, status bar, and `open-location` / `window-visibility` hydration).
- `src/main.tsx` & `src/styles/themes.css` -- Route `?view=explorer` to `<ExplorerView />`; include `.exp-pane-viewport`, `.exp-list-surface`, and `.exp-grid-surface` in the `:root[data-scrim-active="true"]` `< 70%` WCAG AA dark scrim selector.
- `src/lib/explorerSessionLogic.test.ts` (new), `src/lib/shellHostLogic.test.ts`, `src/lib/fileExplorerLogic.test.ts` -- Comprehensive Vitest unit tests covering every I/O Matrix scenario, SSR render sanity, CSS token/anti-slop checks, and updated `winE` default.

## Tasks & Acceptance

**Execution:**
- [x] `src-tauri/Cargo.toml`, `src-tauri/src/file_explorer.rs`, `src-tauri/src/macos/file_explorer.rs` -- Enable `Win32_System_IO`/`Win32_System_Ioctl`, extend `DriveEntry` (`drive_type`, `is_removable`), add `Videos` quick root, implement virtual `explorer://recent` / `explorer://trash` / `explorer://network` listings, `list_subfolders`, `resolve_open_location_target`, and `eject_drive` with Rust unit tests -- Powers sidebar roots, breadcrumb subfolder dropdowns, removable safe eject, and `open-location` path resolution on the single shared file engine.
- [x] `src-tauri/src/config.rs`, `src-tauri/src/win_shell.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/macos/app.rs` -- Default `win_e` to `true` (`HOTKEY_MASK_DEFAULT` + `HotkeySettings`), add atomic `ExplorerSessionConfig` + `set_explorer_session`/`save_explorer_session`, upgrade `open_location(path, select_file)` to `AD-15` `PendingHandoff` + `explorer-open-location` emit + `show_shell_window_internal("explorer")`, wire `list_subfolders`/`eject_drive` commands and Win+X explorer routing, and add Rust unit tests -- Completes backend persistence, `Win+E` default interception, and race-free cross-module handoff.
- [x] `src/lib/ipc.ts`, `src/lib/shellHostLogic.ts`, `src/lib/fileExplorerLogic.ts`, `src/lib/explorerSessionLogic.ts`, `src/components/start/StartSettingsOverlay.tsx` -- Sync TypeScript types/IPC wrappers (`openLocation`, `listSubfolders`, `ejectDrive`, `saveExplorerSession`), update `winE` default, add scroll-to-index helpers, and build pure tested multi-pane tab/favorites/selection/zoom/mock state engine -- Keeps all complex Explorer behavior deterministic and unit-testable outside Tauri.
- [x] `src/components/explorer/ExplorerView.tsx`, `src/styles/obsidian-explorer.css`, `src/main.tsx`, `src/styles/themes.css` -- Build Architectural Obsidian `ExplorerView` (frameless 8-edge resize chassis, collapsible `#121216` sidebar rail, slim tab strip + window controls + `⋯` overflow, ONE unified `46–48px` header bar with breadcrumb subfolder dropdowns & path edit, `Список`/`Сетка` `SegmentedControl`, `F3` dual-pane with independent per-pane tabs, 10,000+-item virtualized List & Grid with `Ctrl+Wheel` zoom & shared thumbnails, `@container` folding, `< 70%` scrim, `open-location` consumption, idle-suspension cleanup) and mount on `?view=explorer` -- Delivers the full Story 2.1 user experience with zero placeholders.
- [x] `src/lib/explorerSessionLogic.test.ts`, `src/lib/shellHostLogic.test.ts`, `src/lib/fileExplorerLogic.test.ts` -- Add Vitest coverage for every I/O Matrix row (tabs, `Ctrl+T/W/Shift+T/Tab`, reorder, `F3` independent panes, `open-location` match/open/select/scroll, favorites pin/unpin/reorder, Grid zoom `92..=156`, 10,000-item virtualization math, `ExplorerView` SSR & anti-slop/CSS invariant checks) -- Locks down every Story 2.1 contract.

**Acceptance Criteria:**
- Given PrismBar running with default settings, when pressing `Win+E`, then the pre-warmed frameless `explorer` window shows without launching native Windows Explorer, syncs live `theme.json` tokens, exposes 8 borderless resize zones, and restores native `Win+E` immediately on exit or `Ctrl+Alt+Shift+Esc`.
- Given Obsidian Explorer open, when managing tabs (`Ctrl+T`, `Ctrl+W`, `Ctrl+Shift+T`, `Ctrl+Tab`, middle-click folder-in-new-tab, pointer-drag reorder) and toggling `F3` dual-pane (`Tab` switches active pane), then left and right panes hold independent tabs and paths and persist/restore cleanly across sessions via `config.json`.
- Given the collapsible `#121216` sidebar rail and unified `46–48px` header bar, when pinning/reordering favorites, opening `Недавние`/`Корзина`/`Сеть`/user roots/drives, clicking breadcrumb segment `›` subfolder dropdowns, editing paths via `Ctrl+L`/`Alt+D`, or invoking `⋯` actions (`Показывать скрытые файлы`, `Студия стиля`, `Открыть в штатном Проводнике Windows`), then every control works live with zero placeholder controls or stacked extra toolbars.
- Given a directory containing 10,000+ entries in List or Grid (`Ctrl+Wheel` zoom `92..=156px`), narrow `< 1040px` dual-pane width (`< 560px` pane), and `< 70%` opt-in glass opacity, then scrolling stays virtualized and smooth, Date/Type columns fold cleanly via `@container`, and the `< 70%` dark scrim protects text contrast.
- Given an external caller invoking `open_location(path, selectFile)` while `explorer` is hidden or visible, then `explorer` opens/focuses, activates or opens a tab at the target directory, selects the requested file, and scrolls it into view without dropping the handoff.

## Implementation Notes

- Delivered the complete Story 2.1 Obsidian Explorer vertical slice on the shared `file_explorer.rs` + `THUMBNAIL_CACHE` backend and Architectural Obsidian frontend (`ExplorerView.tsx` + `obsidian-explorer.css`), preserving all `AD-1`..`AD-15` invariants (`resizable: false`, `DeviceEventFilter::Always`, `SW_SHOW`/`SW_HIDE`, atomic `save_explorer_session`, Pointer-Event drag reorder, zero dead placeholder buttons).
- Visual anti-slop audit caught an inline tutorial hint (`Tab · переключить`) inside `.exp-dual-banner`, which was removed so the dual-pane top strip displays only the clean active-pane indicator pill (`Левая панель` / `Правая панель`).

## Plan Change Log

## Review Triage Log

### 2026-11-24 — Review pass
- verdicts: 12 findings — high 7, medium 5, low 0, false 0, maybe-false 0
- findings:
  - `[high]` `[patch]` `src/lib/explorerSessionLogic.ts:160-165, 217-223` & `src/components/explorer/ExplorerView.tsx:837-842, 1168, 2004-2013` — First-run Tauri launch coerced empty `defaultPath` to mock `D:\Projects\PrismBar`, trapping clean Windows setups on error with empty sidebar and no-op `Выше`. Patched `hydrateWorkspaceFromConfig`/`createExplorerTab` to preserve `''` so Rust `list_directory("")` resolves real Home, added Home metadata fallback on error, and enabled `handleGoUpOrHome` to recover via `listDirectory('')` plus regression unit test.
  - `[high]` `[patch]` `src/components/explorer/ExplorerView.tsx:1103-1134, 1210-1258, 1294-1320` — `open_location(path, selectFile)` dropped exact-case selection and scroll-into-view when reactive load effects or `window-visibility(true)` bumped `tabSeqRef`. Patched with `pendingSelectByTabRef` consumed only by the winning matching directory listing and deduped wake fallback reload in `window-visibility(true)`.
  - `[high]` `[patch]` `src/components/explorer/ExplorerView.tsx:1156-1258` — Startup listener registration gap in `boot()` could miss early `Win+E` / `open_location` events arriving before `onEvent` registration. Patched `boot()` to register `shell-window-state`, `explorer-open-location`, and `window-visibility` BEFORE querying `getShellWindowState('explorer')` and `checkPendingHandoff()`.
  - `[high]` `[patch]` `src/components/explorer/ExplorerView.tsx:1087-1096, 2263-2268` — Failed navigation from a loaded tab kept stale `listing` and cleared `error: null`, suppressing error UI and showing stale files/breadcrumbs. Patched `fetchListingForTab` catch block to preserve prior listing only on silent same-path refresh, updated `activeBreadcrumbs` to fall back to `activeTab` on mismatch/error, and added history-back fallback in `handleGoUpOrHome`.
  - `[high]` `[patch]` `src/lib/explorerSessionLogic.ts:145-150`, `src/components/explorer/ExplorerView.tsx:772-778`, & `src/styles/obsidian-explorer.css:1158-1235` — Grid tiles clipped `.exp-tile-size`/`.exp-tile-name` inside `overflow: hidden` when stretched `minmax(0, 1fr)` columns expanded `aspect-ratio: 16 / 10`. Patched `.exp-tile-thumb` to `flex: 1 1 0; min-height: 44px; width: 100%` and raised `computeGridRowHeightForTileSize` to `Math.round(clamped * 0.625) + 78`; visually verified zero clipping at `1000×720` dual-pane and `92px` minimum zoom.
  - `[high]` `[patch]` `src-tauri/src/file_explorer.rs:940-986` — `list_recycle_bin_entries()` exited early on `count < batch.len()`, truncating multi-volume Windows Recycle Bin enumerations when `IEnumShellItems::Next` returns partial batches. Patched line 983 to break only on `res.is_err()` (with `count == 0` and `MAX_TRASH_ITEMS` guards intact).
  - `[high]` `[patch]` `src/components/explorer/ExplorerView.tsx:176-181, 2158-2203` — Window `keydown` handler hijacked `Enter` on focused buttons/tabs/menu items and duplicated `Arrow`/`Home`/`End` from `SegmentedControl`. Patched keyboard list navigation to return early on `e.defaultPrevented` or interactive target roles/tags (`button, a, [role="tab"], [role="radio"], [role="radiogroup"], [role="menu"], [role="menuitem"], [role="menuitemcheckbox"]`).
  - `[medium]` `[patch]` `src/components/explorer/ExplorerView.tsx:2298-2326, 2539-2678` — Double-clicking tabs, `+`, tab `×`, sidebar toggle, or window controls triggered window maximize/restore. Patched `.exp-sidebar-brand` and `.exp-tab-strip` to use `handleChromeDoubleClick`, ignoring interactive descendants.
  - `[medium]` `[patch]` `src/components/explorer/ExplorerView.tsx:960-973, 1654-1682` — `handleEjectDrive` called `handleRefreshActive()` synchronously before deferred React state update refreshed `workspaceRef.current`, reloading the ejected drive path. Patched `handleEjectDrive` to compute and assign `workspaceRef.current = nextWs` synchronously before refreshing.
  - `[medium]` `[patch]` `src/components/explorer/ExplorerView.tsx:1798-1839, 1857-1898` — Pointer-event drag-reorder invoked side-effecting `updateWorkspace` inside `setTabDrag`/`setFavDrag` updaters and committed on `pointercancel`. Patched with `tabDragRef`/`favDragRef` mirrors, boolean effect gating, side-effect-free updaters, and non-committing `onPointerCancel` handlers.
  - `[medium]` `[patch]` `src-tauri/src/lib.rs:6812-6836` — `run_winx_action("explorer")` passed `close_flyout = false`, allowing the topmost Win+X flyout to stay floating over Explorer within the 160ms focus grace window. Patched `run_winx_action("explorer")` and `open_location` to call `close_start_and_flyout(&h, true, true)`.
  - `[medium]` `[patch]` `src-tauri/src/macos/app.rs:2236-2249` — macOS `open_location` dropped `path` when `select_file` was a relative filename. Patched to join relative `select_file` onto `Path::new(path.trim())` unless already absolute or `~`-prefixed.

## Auto Run Result

- **Summary of implemented change:** Implemented Story 2.1 (`Win+E Obsidian Explorer window, tabs, F3 dual-pane, sidebar rail, unified 46px bar & open-location handoff`), enabling default `Win+E` interception (`AD-11`), race-free `PendingHandoff::OpenLocation` handoff (`AD-15`), shared `file_explorer.rs` virtual roots (`explorer://recent`, `explorer://trash`, `explorer://network`), breadcrumb subfolder enumeration (`list_subfolders`), safe removable-drive ejection (`eject_drive`), atomic `ExplorerSessionConfig` persistence (`save_explorer_session`, `AD-4`), and the full Architectural Obsidian `ExplorerView` with collapsible `#121216` sidebar rail, unlimited persistent tabs, `F3` dual-pane with independent per-pane tabs, ONE unified `46px` header bar, 10,000+-item virtualized List & Grid (`Ctrl+Wheel` zoom `92..=156px`), `@container` `< 560px` column folding, `< 70%` dark scrim, and zero dead placeholders.
- **Files changed:**
  - `src-tauri/Cargo.toml` — Added `Win32_System_IO` and `Win32_System_Ioctl` features to `windows` crate for safe removable-drive eject.
  - `src-tauri/src/file_explorer.rs` — Added `drive_type`/`is_removable`, `Videos` quick root, `explorer://recent|trash|network` virtual listings, `list_subfolders`, `resolve_open_location_target`, `eject_drive` with RAII COM/HANDLE guards, and Rust unit tests.
  - `src-tauri/src/macos/file_explorer.rs` — Aligned macOS `DriveEntry`, `list_subfolders`, and `eject_drive` parity stubs.
  - `src-tauri/src/config.rs` — Defaulted `HotkeySettings::win_e = true` and added `ExplorerSessionConfig` + atomic `set_explorer_session` persistence and unit tests.
  - `src-tauri/src/win_shell.rs` — Added `HOTKEY_MASK_EXPLORER_WIN_E` to `HOTKEY_MASK_DEFAULT` and updated default hotkey mask unit tests.
  - `src-tauri/src/lib.rs` — Upgraded `open_location` to `AD-15` `PendingHandoff` + `explorer-open-location` emit, registered `list_subfolders`/`eject_drive`/`save_explorer_session`, and routed Win+X `"explorer"` to Obsidian Explorer with flyout dismissal.
  - `src-tauri/src/macos/app.rs` — Registered macOS parity commands and fixed relative `select_file` joining in `open_location`.
  - `src/lib/ipc.ts` — Extended `DriveEntry`, added `ExplorerSessionConfig`/`ExplorerSessionPatch` types, and exported `openLocation`, `listSubfolders`, `ejectDrive`, `saveExplorerSession`.
  - `src/lib/shellHostLogic.ts` & `src/components/start/StartSettingsOverlay.tsx` — Updated `DEFAULT_HOTKEY_SETTINGS.winE = true` and Settings fallback.
  - `src/lib/fileExplorerLogic.ts` & `src/lib/fileExplorerLogic.test.ts` — Extended `DriveEntry` and added `computeScrollTopForListIndex` / `computeScrollTopForGridIndex` + tests.
  - `src/lib/explorerSessionLogic.ts` & `src/lib/explorerSessionLogic.test.ts` — Added pure multi-pane tab, history, favorites, selection, Grid zoom, `open-location`, and deterministic 10k-item mock engine + comprehensive Vitest suite (including SSR & anti-slop CSS/token checks).
  - `src/components/explorer/ExplorerView.tsx` & `src/styles/obsidian-explorer.css` — Built frameless Architectural Obsidian Explorer UI with 8 resize edges, collapsible rail, slim tab strip, unified `46px` bar, breadcrumb subfolder dropdowns, `F3` dual-pane, virtualized List/Grid, Pointer-Event drag reorder, and idle-suspension lifecycle.
  - `src/main.tsx` & `src/styles/themes.css` — Mounted `<ExplorerView />` on `?view=explorer` and extended `:root[data-scrim-active="true"]` to `.exp-pane-viewport`, `.exp-list-surface`, and `.exp-grid-surface`.
  - `src/lib/shellHostLogic.test.ts` — Updated default `winE: true` assertion.
- **Review findings breakdown:** Patched 12 findings (`high: 7, medium: 5, low: 0`) plus removed the inline tutorial hint (`Tab · переключить`) flagged during visual audit; 0 deferred; 0 rejected.
- **Follow-up review recommendation:** `true` (first-pass patched counts: `high: 7, medium: 5, low: 0`). Specific unverified runtime risks remaining for live Windows manual/smoke testing: (1) multi-volume Windows `FOLDERID_RecycleBinFolder` `IEnumShellItems::Next` partial-batch iteration under real deleted files across drives, (2) live `Win+E` / `open_location` early-wake ordering and Win+X flyout 160ms focus-grace dismissal on Windows 11 Build 26200, and (3) real removable USB `DeviceIoControl` safe eject & locked-volume error reporting.
- **Verification performed:**
  - `pnpm build` — passed (`tsc && vite build`, 80 modules, bundled local `Unbounded`/`Manrope`/`JetBrains Mono` `.woff2`).
  - `pnpm test` — passed (`14/14` test files, `174/174` tests, 0 failures, 0 skips).
  - `cargo test --manifest-path src-tauri/Cargo.toml` — passed (`272 passed; 0 failed; 2 ignored` pre-existing live hardware diagnostics; note one transient parallel-run Win32 `backdrop::tests::desktop_banding_sync_bounds_topmost_toggle_and_alttab_exclusion` flake in untouched `src/backdrop.rs` passed cleanly on immediate re-run).
  - Live browser visual verification against production `dist/` (`vite preview` + headless Edge CDP screenshots + DOM probes): verified `1180×760` List view, Grid view + breadcrumb subfolder popover + `⋯` overflow menu, `1000×720` `F3` dual-pane with independent per-pane tabs and `@container (max-width: 560px)` Date/Type folding, `1000×720` dual-pane Grid down to `92px` min zoom (`clipped: false` on all tiles), `10,500`-item Stress10k bounded virtualization (`24–30` DOM rows), `EmptyFolder` state, `< 70%` scrim (`data-scrim-active="true"`), zero emoji, zero tutorial hints, zero white scrollbars, zero HTML5 `draggable`, and zero console errors.
- **Residual risks:** Live Windows 11 Build 26200 runtime interactions listed under follow-up review recommendation above cannot be fully exercised inside unit tests or browser preview and will be verified on the next standalone `.exe` release build.

## Design Notes

- **Zero Stacked Toolbars (`DESIGN.md`):** `ExplorerView` renders its own frameless window chassis (reusing `RESIZE_HANDLES`, `startFramelessResize`, `toggleMaximizeShellWindow`, `minimizeShellWindow`, `hideShellWindow`, `startDragging` directly instead of nesting inside `ShellHostFrame`'s separate 46px title bar). In single-pane mode, the top `40px` strip holds Left pane tabs + `+` + draggable space + `⋯` + window controls, directly above ONE unified `46–48px` header bar. In `F3` dual-pane mode, each pane owns its own independent `36px` tab bar right below its `2px` Terracotta `.exp-pane-indicator`, keeping tab ownership unmistakable and preventing narrow-width crowding.
- **Virtual Locations via Unified `list_directory`:** Routing `explorer://recent`, `explorer://trash`, and `explorer://network` inside `file_explorer::list_directory` lets tabs, history, sorting, virtualized List/Grid, and breadcrumbs handle virtual roots uniformly while keeping `list_subfolders` fast (`Ok(vec![])`).
- **Pointer-Event Drag Reorder (`AD-9` §4):** Because `explorer` enables `dragDropEnabled: true` for OS file drops, tab reordering and favorite reordering strictly use `pointerdown`/`pointermove`/`pointerup` with a 5px drag threshold and drop-insertion indicator — never HTML5 `draggable`.

## Verification

**Commands:**
- `pnpm build` -- expected: clean `tsc` + Vite production bundle, exit 0.
- `pnpm test` -- expected: all Vitest suites (including `explorerSessionLogic.test.ts`, `shellHostLogic.test.ts`, `fileExplorerLogic.test.ts`) pass with 0 failures and 0 skips.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust unit tests pass with 0 errors and 0 new warnings.

**Manual checks (if no CLI):**
- Live browser preview (`vite preview` serving production `dist/` via `preview_open`, `preview_resize`, `preview_act`, `preview_evaluate`, `preview_snapshot`) inspecting `/?view=explorer` across: (1) default desktop `1180×760` List view & sidebar rail (`Избранное`, `Диски` capacity bars, `Корзина`/`Сеть`), (2) Grid view (`Сетка`) + `Ctrl+Wheel` zoom, (3) breadcrumb per-segment subfolder dropdown & `Ctrl+L` path edit & `⋯` overflow menu, (4) `F3` dual-pane with independent tabs per side at `1000×720` verifying `@container` `< 560px` column folding & zero horizontal overflow, (5) 10,000-item stress folder virtualized scroll confirming bounded DOM node count, (6) empty folder state, (7) `< 70%` scrim state (`data-scrim-active="true"`), and (8) zero emoji, zero white scrollbars, bundled local WOFF2 fonts (`Unbounded`, `Manrope`, `JetBrains Mono`), and zero console errors.
