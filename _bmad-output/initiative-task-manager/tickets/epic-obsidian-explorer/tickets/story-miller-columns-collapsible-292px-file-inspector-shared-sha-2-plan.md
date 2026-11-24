---
title: 'Miller Columns (Колонки), collapsible 292px File Inspector, shared SHA-256, live folder watcher & streaming search'
type: 'feature'
ticket: '2'
created: '2026-11-24'
status: 'built'
baseline_revision: '2dea185ef5c93e40cc71e6c4f91df076b9adb51e'
route: 'full'
route_source: 'auto'
risk: 'medium'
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

**Problem:** Obsidian Explorer (Story 2.1) currently supports only List and Grid views, requires manual F5 refresh to reflect external filesystem edits, lacks a right-side File Inspector with on-demand SHA-256 hashing, lacks instant in-folder filtering (`Ctrl+F`), Type/Size/Date filters, and cancelable recursive subfolder search, and cannot calculate folder sizes on demand.

**Approach:** Extend the shared `file_explorer.rs` engine with a reusable cancelable LRU-cached SHA-256 service (`sha2`), non-locking item inspector metadata/preview reader, visible-path-scoped `notify` (`ReadDirectoryChangesW`) live directory watcher, parallel cancelable streaming subfolder search (`ignore`), and optional cancelable cached folder-size worker — all torn down deterministically in Rust on `explorer` `SW_HIDE` (`AD-9` §5). Wire **Колонки** (Miller Columns), collapsible `292px` **Инспектор** (with clean optional extension slots for QuickLook in 2.5 and lock inspection in 3.4, zero dead placeholders), and the single-header `Ctrl+F` search well + filter funnel popover (`Тип / Размер / Дата`) directly into `ExplorerView`.

## Boundaries & Constraints

**Always:**
- Preserve every `AD-1`..`AD-15` invariant: keep `resizable: false`, `dragDropEnabled: true`, `SW_SHOW`/`SW_HIDE` visibility lifecycle, Pointer-Event drag-reorder (never HTML5 `draggable`), and single shared `file_explorer.rs` + `THUMBNAIL_CACHE` without duplicating engines.
- Open every previewed/hashed file with Windows share flags `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` so Inspector previews and SHA-256 hashing never lock files against external renames or deletes.
- Tear down every `ReadDirectoryChangesW` watcher and cancel every active recursive search, folder-size calculation, and SHA-256 stream inside Rust `hide_shell_window_internal` when `label == "explorer"` (`AD-9` §5, `< 0.5%` idle CPU), and re-attach active visible watchers on `SW_SHOW`.
- Keep ONE unified `46px` header bar (`DESIGN.md`): place `Ctrl+F` search well + embedded filter funnel popover, 3-mode `Список / Сетка / Колонки` `SegmentedControl`, `2 панели (F3)`, and `Инспектор` cleanly on the single header bar with zero stacked toolbars, zero dead placeholder buttons (`+ Создать`, QuickLook eye, and `Кто держит файл?` stay absent until Stories 2.3/2.5/3.4 wire them live), zero emoji, zero inline tutorial hints, custom `6px` dark scrollbars, and `< 70%` dark scrim protection.
- Compute SHA-256 strictly on demand (never automatically on selection change), caching results by `(normalized_path, size_bytes, modified_ms)` in Rust so Stories 2.3 (Properties) and 2.5 (QuickLook) reuse the same command and cache.
- Maintain macOS compile parity in `src-tauri/src/macos/file_explorer.rs` and `src-tauri/src/macos/app.rs`.

**Never:**
- Implement Story 2.3–2.5 features (file copy/move/cut/paste/undo, `+ Создать` creation popover, Batch Rename, Properties modal, 1-level sliding-track Context Menu, QuickLook `prismql` URI protocol, or CSP changes).
- Watch closed/background tabs or entire drives recursively with `notify`, or allow uncancelled search/folder-size workers to survive window hide.
- Block `StartFileExplorer` (`'list' | 'grid'`) or overwrite `config.json` via full-document saves (`AD-4`).

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Miller Columns (`Колонки`) drill-down | Switch view to `Колонки`, click nested folder(s), click file leaf, press `↑`/`↓`/`←`/`→` | Renders horizontal `248px` virtualized columns per depth; clicking subfolder appends child column and auto-scrolls right; clicking leaf shows rightmost live preview + KV metadata + on-demand SHA-256; switching to `Колонки` cleanly exits `F3` dual-pane and vice versa | Virtual URIs (`explorer://...`) show single column + preview; inaccessible child folder renders inline retry/error inside that column |
| Collapsible `292px` File Inspector & shared SHA-256 | Click `Инспектор`, select image/code/folder/multi-selection, click `Вычислить` SHA-256, repeat on same file, edit file & re-hash | Opens `292px` right `#121216` panel without blocking list; renders thumbnail or bounded `<= 4 KiB` non-locking UTF-8 preview (rejecting binary NULs), metadata KV, and on-demand SHA-256 with 1-click copy; second call returns `cached: true`; file modification invalidates cache entry | Directories & virtual URIs reject SHA-256 cleanly; canceling or switching selection aborts active hash without stale writeback |
| Live folder watcher (`<= 300 ms`) & `SW_HIDE` teardown | Externally create, rename, or delete a file in active visible directory; then hide `explorer` (`SW_HIDE`) | `notify` watcher coalesces (`~110 ms`) and emits `explorer-fs-changed` to `explorer`; UI silently refreshes within `<= 300 ms`, keeping `scrollTop` and surviving `selectedPaths` intact; `SW_HIDE` drops all watchers and cancels background tasks immediately in Rust | Virtual URIs and deleted/inaccessible watched folders are skipped safely without watcher panics |
| `<= 16 ms` in-folder filter (`Ctrl+F`) & Filter Funnel | Focus search via `Ctrl+F`, type RU/EN/wrong-layout text over 10,500 entries, open funnel popover & set Type/Size/Date filters | Filters 10,500 items locally in `<= 16 ms` honoring `layoutMap` RU↔EN matching plus Type/Size/Date predicates; funnel trigger highlights when active; empty result shows clean state with `Сбросить поиск` and `Искать в подпапках` | `Esc` closes popover -> clears query/filters -> blurs input without unexpectedly hiding window |
| Cancelable streaming subfolder search | Toggle scope to `Включая подпапки` (or click inline CTA) with query/filters; type new query or click `Отмена` or navigate away | Parallel `ignore` walk streams batched `explorer-search-batch` matches with relative subpath, live count, and `Отмена` button; stops immediately (`WalkState::Quit`) on cancel, new query, directory change, or `SW_HIDE` | Hard cap (5,000 hits) reports `truncated: true`; unreadable subdirectories are skipped without aborting search |
| Optional cancelable cached folder-size calculation | Enable `Показывать размер папок` in `⋯` menu OR click `Подсчитать` on a folder in Inspector / Miller preview | Computes folder byte totals + item counts off-thread, streams `explorer-folder-size`, populates tabular mono sizes, caches by `(norm_path, modified_ms)`, invalidates on `explorer-fs-changed`, and cancels on nav/`SW_HIDE` | Caps walk at 250,000 entries (`truncated: true`) and reports inaccessible folders cleanly |

</intent-contract>

## Code Map

- `src-tauri/Cargo.toml` -- Add `sha2 = "0.11"` (present in `Cargo.lock` 0.11.1) and `ignore = "0.4"` (`architecture-task-manager.md` lines 310–311).
- `src-tauri/src/file_explorer.rs` -- Extend shared file engine with `ExplorerRuntimeServices`, `Sha256Result` + `compute_file_sha256` / `cancel_sha256_request` / `get_cached_sha256` (128-entry LRU, non-locking share flags), `ItemInspectorDetails` + `get_item_inspector_details`, `ExplorerWatcherManager` (`notify` `9.0.0`, `NonRecursive`, `110 ms` debounce, `.clear()` on hide), `ExplorerSearchManager` (`ignore::WalkBuilder`, parallel streaming, RU↔EN + Type/Size/Date filters, `AtomicBool` cancel), `ExplorerFolderSizeManager` (512-entry LRU, cancelable streaming), and Rust unit tests.
- `src-tauri/src/config.rs` -- Allow `"columns"` in `normalize_explorer_pane` (lines 913–916); add `inspector_open` and `show_folder_sizes` booleans to `ExplorerSessionConfig`, `ExplorerSessionPatch`, and `set_explorer_session` + unit test.
- `src-tauri/src/lib.rs` -- Add `explorer_services: Arc<file_explorer::ExplorerRuntimeServices>` to `AppState`; call `st.explorer_services.suspend_all()` in `hide_shell_window_internal` (lines 3474–3512) when `label == "explorer"`; register 8 new commands (`fs_compute_sha256`, `fs_cancel_sha256`, `fs_get_item_inspector`, `explorer_set_watched_paths`, `explorer_start_search`, `explorer_cancel_search`, `explorer_compute_folder_sizes`, `explorer_cancel_folder_sizes`) and update handler verification test.
- `src-tauri/src/macos/file_explorer.rs` & `src-tauri/src/macos/app.rs` -- Mirror types, runtime services, and Tauri command handlers for macOS compile parity.
- `src/lib/ipc.ts` -- Extend `ExplorerTabSession.viewMode` (`'list' | 'grid' | 'columns'`), `ExplorerSessionConfig`/`Patch` (`inspectorOpen`, `showFolderSizes`), add Story 2.2 DTOs and typed IPC wrappers.
- `src/lib/fileExplorerLogic.ts` -- Export `ExplorerStandaloneViewMode = 'list' | 'grid' | 'columns'` while keeping `ExplorerViewMode = 'grid' | 'list'` untouched for `StartFileExplorer`.
- `src/lib/explorerSessionLogic.ts` -- Upgrade `ExplorerTabState.viewMode` to `ExplorerStandaloneViewMode`, add `inspectorOpen` & `showFolderSizes` on `ExplorerWorkspaceState`, handle `columns` <-> `dualPane` coordination, and enrich browser-preview mock tree (deep folders, text previews, deterministic SHA-256, mock folder sizes, recursive search).
- `src/lib/explorerSearchLogic.ts` (new) -- Pure Vitest-tested fast local filter (`<= 16 ms` on 10,500 entries with RU↔EN layout + Type/Size/Date predicates), Miller Columns trail/watch-path reducers, watcher path matching & selection pruning, and relative subpath formatter.
- `src/components/explorer/MillerColumnsView.tsx` (new) -- Virtualized `248px` horizontal Miller Columns component with live rightmost preview + metadata + on-demand SHA-256 & folder size.
- `src/components/explorer/FileInspector.tsx` (new) -- Collapsible `292px` right-side Inspector with thumbnail/text preview, KV metadata, optional folder size trigger, on-demand SHA-256 + Copy, and strictly optional `onOpenQuickLook` / `onInspectLock` slots.
- `src/components/explorer/SearchFilterPopover.tsx` (new) -- Floating popover (`Область`, `Тип файла`, `Размер`, `Изменён`, `Сбросить фильтры`).
- `src/components/explorer/ExplorerView.tsx` -- Integrate single-header `Ctrl+F` search + filter funnel, 3-mode `Список / Сетка / Колонки` toggle, `Инспектор` toggle, `⋯` `Показывать размер папок` toggle, live `explorer-fs-changed` watcher sync & silent selection/scroll-preserving refresh, streaming `explorer-search-batch` & `explorer-folder-size` subscriptions, and hide cleanup.
- `src/styles/obsidian-explorer.css` & `src/styles/themes.css` -- Architectural Obsidian styles for search well, filter popover, Miller Columns (`248px`), File Inspector (`292px`), streaming banner, and `< 70%` scrim coverage on `.exp-miller-wrap` / `.exp-inspector`.
- `src/lib/explorerSearchLogic.test.ts` (new) & `src/lib/explorerSessionLogic.test.ts` -- Comprehensive Vitest unit tests, 10,500-item `<= 16 ms` filter timing check, SSR render tests, and CSS/anti-slop checks.

## Tasks & Acceptance

**Execution:**
- [x] `src-tauri/Cargo.toml`, `src-tauri/src/file_explorer.rs`, `src-tauri/src/macos/file_explorer.rs` -- Add `sha2` and `ignore` dependencies and implement `ExplorerRuntimeServices`: shared LRU-cached cancelable non-locking SHA-256 (`compute_file_sha256` / `cancel_sha256_request` / `get_cached_sha256`), non-locking `get_item_inspector_details`, visible-path `notify` `ExplorerWatcherManager` (`110 ms` debounce, `.clear()` teardown), parallel cancelable `ExplorerSearchManager` (`ignore::WalkBuilder`, RU↔EN + Type/Size/Date filters), cancelable cached `ExplorerFolderSizeManager`, and Rust unit tests (plus macOS parity) -- Provides all Story 2.2 backend services on the single shared file engine with deterministic `SW_HIDE` resource teardown.
- [x] `src-tauri/src/config.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/macos/app.rs` -- Allow `"columns"` view mode and persist `inspector_open` / `show_folder_sizes` atomically; store `ExplorerRuntimeServices` in `AppState`; invoke `suspend_all()` in `hide_shell_window_internal` for `"explorer"`; register all 8 new Tauri commands and extend command/config unit tests -- Connects backend persistence, `AD-9` §5 idle suspension, and IPC surface cleanly.
- [x] `src/lib/ipc.ts`, `src/lib/fileExplorerLogic.ts`, `src/lib/explorerSessionLogic.ts`, `src/lib/explorerSearchLogic.ts` -- Update TypeScript IPC types/wrappers, support `'columns'` + `inspectorOpen` + `showFolderSizes` in session state and browser mock engine, and build pure tested `explorerSearchLogic.ts` (fast 10k-safe filtering, Type/Size/Date predicates, Miller Columns trail reducers, watcher refresh pruning) -- Keeps all filtering, drill-down, and watcher reconciliation logic pure and unit-testable.
- [x] `src/components/explorer/MillerColumnsView.tsx`, `src/components/explorer/FileInspector.tsx`, `src/components/explorer/SearchFilterPopover.tsx`, `src/components/explorer/ExplorerView.tsx`, `src/styles/obsidian-explorer.css`, `src/styles/themes.css` -- Build Miller Columns, collapsible `292px` File Inspector (with on-demand SHA-256, folder size, and clean zero-placeholder extension slots), single-header `Ctrl+F` search + filter funnel popover, streaming subfolder search UI with `Отмена`, live `explorer-fs-changed` watcher sync, optional folder-size display, and `< 70%` scrim CSS -- Delivers the full Story 2.2 Architectural Obsidian user experience inside the single `46px` header bar.
- [x] `src/lib/explorerSearchLogic.test.ts`, `src/lib/explorerSessionLogic.test.ts` -- Add Vitest coverage for every I/O Matrix scenario (Miller Columns drill-down, Inspector/SHA-256 state, watcher selection preservation, `<= 16 ms` 10,500-item filtering + RU↔EN + Type/Size/Date filters, recursive search & cancellation, folder-size caching, session persistence, SSR & anti-slop CSS checks) -- Verifies every Story 2.2 contract deterministically.

**Acceptance Criteria:**
- Given Obsidian Explorer open, when switching to `Колонки` in the header `SegmentedControl`, then nested folders drill horizontally in virtualized `248px` columns with keyboard navigation and live rightmost preview + metadata + on-demand SHA-256.
- Given any file or folder selected in List, Grid, or Columns, when opening the collapsible `292px` `Инспектор`, then preview and metadata render cleanly, clicking `Вычислить` computes and caches SHA-256 via the shared Rust service with 1-click copy, and clicking `Подсчитать` on a folder computes and caches its size cancelably.
- Given an open visible directory in Obsidian Explorer, when a file is created, renamed, or deleted externally, then the listing updates automatically within `<= 300 ms` without resetting scroll position or clearing surviving selection; when `explorer` hides (`SW_HIDE`), all Rust watchers and background workers terminate immediately.
- Given `Ctrl+F` search in the single `46px` header bar, when typing over 10,500 entries or applying Type/Size/Date filters via the funnel popover, then local filtering completes in `<= 16 ms`; switching scope to `Включая подпапки` streams recursive matches with live count and cancels cleanly on `Отмена`, query change, navigation, or window hide.
- Given rendered live UI inspection across Miller Columns, File Inspector (file/folder/SHA-256), Filter Funnel popover, streaming/empty search states, and `< 70%` glass scrim, then zero clipping, zero stacked toolbars, zero dead placeholder buttons, zero emoji, zero white scrollbars, and zero console errors occur.

## Implementation Notes

- Implemented `ExplorerRuntimeServices` in `src-tauri/src/file_explorer.rs` (with macOS parity in `src-tauri/src/macos/file_explorer.rs` and `src-tauri/src/macos/app.rs`):
  - Shared cancelable non-locking (`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`) SHA-256 with 128-entry LRU cache keyed by `(norm_path_lower, size_bytes, modified_ms)`.
  - Non-locking bounded `<= 4 KiB` UTF-8 text preview + metadata inspector (`get_item_inspector_details`) rejecting binary NULs and hydrating cached SHA-256 / folder size.
  - Visible-path-scoped `notify` (`NonRecursive`, `110 ms` debounce) `ExplorerWatcherManager` emitting `explorer-fs-changed` to `"explorer"`, plus synchronous `.clear()` and background task cancellation inside `hide_shell_window_internal("explorer")` (`AD-9` §5).
  - Parallel cancelable streaming subfolder search (`ignore::WalkBuilder`, 5,000-hit cap, RU↔EN layout + Type/Size/Date predicates, batched `explorer-search-batch`) and cancelable cached folder-size calculation (`explorer-folder-size`, 512-entry LRU, ancestor invalidation).
- Wired `MillerColumnsView` (`248px` virtualized columns + live rightmost preview), collapsible `292px` `FileInspector` (with optional unpassed `onOpenQuickLook`/`onInspectLock` slots and zero dead placeholders), `SearchFilterPopover`, single-header `Ctrl+F` search well, live watcher refresh preserving `scrollTop` & selection, and `< 70%` glass scrim protection.
- Caught and fixed during Step 3 diff & live visual screenshot audit:
  - Fixed header search/funnel CSS class names in `ExplorerView.tsx`, breadcrumb collapse & `ArrowLeft`/`Alt+↑` Miller Columns sync, and `FileInspector` double-prefix copy toast & Russian pluralization.
  - Hardened `compute_relative_parent_dir` in `src-tauri/src/file_explorer.rs` against Unicode case-fold byte-slice panics.
  - Fixed `.exp-popover.exp-filter-popover` specificity so Filter Funnel popover renders all 4 sections + reset button with `0px` scroll clipping, and fixed `.exp-crumb-unit.is-current` flex-shrink + breadcrumb auto-scroll so deep Miller Columns always display the full active folder name.
- Verification passed: `pnpm build` (exit 0), `pnpm test` (15/15 files, 180/180 tests), `cargo test --manifest-path src-tauri/Cargo.toml` (279 passed, 0 failed, 2 pre-existing ignored hardware diags), and headless Chrome CDP visual verification across all 6 interactive states (0 console errors, 0 page errors).

## Plan Change Log

## Review Triage Log

### 2026-11-25 — Review pass
- verdicts: 15 findings — high 5, medium 9, low 1, false 0, maybe-false 0
- findings:
  - `[high]` `[patch]` `ExplorerView.tsx:3718-3747` & `MillerColumnsView.tsx:233-262`: Miller Columns keyboard navigation blocked when focus is on `<button class="exp-miller-item">` — Verified true; excluded `.exp-miller-item` from the early interactive-button return in `ExplorerView.tsx` and verified `ArrowDown` moves selection while button focus is active via headless Chrome CDP.
  - `[high]` `[patch]` `lib.rs:3486-3492, 6628-6728`: TOCTOU race during `SW_HIDE` allowed watcher/workers to attach after `suspend_all()` — Verified true; reordered `coord.hide_shell_window(label)` before `suspend_all()`, added `suspended: Arc<AtomicBool>` inside `ExplorerRuntimeServices` (toggled in `suspend_all()` / `resume()` on `show_shell_window_internal` and mirrored in `macos/app.rs` & `macos/file_explorer.rs`), and enforced it under locks in `set_watched_paths`, `start_search`, `start_compute`, and `compute_file_sha256` with Rust unit tests.
  - `[high]` `[patch]` `ExplorerView.tsx:2514-2526` & `FileInspector.tsx:220-232, 377-383, 458-464`: Stale `ItemInspectorDetails` remained rendered and clickable during selection load — Verified true; reset `setInspectorDetails(null)` on selection change and gated all `FileInspector` fields via `matchedDetails` matching `normalizeLocationKey(details.path) === normalizeLocationKey(targetEntry.path)`.
  - `[medium]` `[patch]` `ExplorerView.tsx:2510, 2605, 2628` & `FileInspector.tsx:223, 461`: Raw string equality dropped SHA-256 results when path casing or normalization differed — Verified true; normalized comparisons with `normalizeLocationKey(...)` and cleared `activeShaReqIdRef` / `sha256Computing` unconditionally for matching `reqId` before guarding stale writeback.
  - `[high]` `[patch]` `ExplorerView.tsx:2141-2255, 2275-2303, 2793, 2812-2836, 2986-2993, 3191-3228`: Recursive subfolder search did not cancel immediately on query/filter change or navigation and leaked prior-directory results — Verified true; aborted active Rust search at start and cleanup of subfolder-search effect, added `cancelSearchAndFolderWorkForNav()` resetting `filter.scope` to `'folder'` across all navigation/tab/pane switches, and guarded displayed matches/banners against `subSearch.rootPath`.
  - `[medium]` `[patch]` `ExplorerView.tsx:2043, 2094`: Watcher `folderSizeMap` invalidation and Inspector refresh used `` `${ck}\\` `` failing for Windows drive roots (`C:\`) and POSIX `/` — Verified true; extracted `isPathWithinDir(childKey, dirKey)` in `explorerSearchLogic.ts` with unit tests and replaced inline `startsWith` checks.
  - `[medium]` `[patch]` `MillerColumnsView.tsx:146-161`: Silent watcher refreshes reset user `scrollTop` in Miller Columns — Verified true; moved `entries` into `entriesRef` so scroll-into-view only triggers on `selectedKey` or `millerRowHeight` changes.
  - `[medium]` `[patch]` `ExplorerView.tsx:1383-1393, 1956-1961, 2079-2090`: Silent watcher refresh swallowed deleted-folder errors and left dangling Miller columns — Verified true; surfaced error state when `listDirectory` fails during silent refresh and pruned deleted child columns / focused leaves from `millerTrail` on column refresh.
  - `[high]` `[patch]` `ExplorerView.tsx:2156, 2319-2346, 2705-2718, 3049, 3067, 3179` & `MillerColumnsView.tsx:217-220`: Miller Columns drilled-down folder diverged from filtering, empty-search state, subfolder search root, path-scoped actions, and left phantom selection when exiting Columns — Verified true; filtered deepest column and wired empty-search CTAs into `MillerColumnsView`, routed subfolder search / `Ctrl+L` / pin / native Explorer through `getEffectiveCurrentPath()`, and restricted `leftActiveTab.selectedPaths` sync to `colIndex === 0`.
  - `[medium]` `[patch]` `ExplorerView.tsx:2385-2417`: Automatic `list:*` folder-size jobs were not canceled when navigating to a folder with no uncached subfolders — Verified true; added `cancelActiveListFolderSizes()` invoked when `missing.length === 0` and on navigation.
  - `[medium]` `[patch]` `ExplorerView.tsx:3580-3621` & `explorerSearchLogic.ts:56-74`: `Esc` did not reset `scope: 'subfolders'` without query/filters or clear Miller Columns selection before hiding — Verified true; extended `Esc` cascade to check `filter.scope !== 'folder'` and clear Miller selection/focus before `handleHideWindow()`.
  - `[medium]` `[patch]` `obsidian-explorer.css:685-725, 836-852`: Header bar collapsed breadcrumbs and overflowed at minimum `780×520` window width — Verified true; added properly ordered `@container (max-width: 660px)` compact topbar rules and adjusted list grid column minimums so `780×520` renders `80px` breadcrumb + all controls + all 4 columns with `0px` overflow (confirmed via headless Chrome screenshot).
  - `[medium]` `[patch]` `obsidian-explorer.css:943-946, 2060-2063`: Accent pills `.exp-filter-trigger.is-active` and `.exp-inline-link.is-accent` fell below WCAG AA 4.5:1 contrast — Verified true; updated both to `color: var(--ink-primary, #f4f4f6)` with `1px solid var(--accent-border)` (`> 13:1` contrast, visually verified).
  - `[medium]` `[patch]` `macos/file_explorer.rs:1446-1461, 1491-1493, 1776-1830, 1961-1970, 2156-2160` & `file_explorer.rs:2774-2786`: Invalid/non-dir folder-size targets skipped terminal updates (stalling UI spinner) and macOS diverged on search cancel, virtual inspector URIs, and thumbnail cache invalidation — Verified true; patched terminal error updates in both Windows and macOS plus macOS search cancellation, virtual inspector, and watcher thumbnail invalidation.
  - `[low]` `[patch]` `MillerColumnsView.tsx:255-259`: Truncated folder sizes omitted `> ` indicator in Miller Columns — Verified true; added `fSize.truncated ? '> ' : ''` prefix with unit test coverage.

## Auto Run Result

- **Summary:** Implemented Story 2.2 (`Miller Columns (Колонки)`, collapsible `292px` `FileInspector`, shared cancelable LRU-cached non-locking SHA-256, visible-path-scoped `notify` live folder watcher with synchronous `SW_HIDE` teardown, `<= 16 ms` in-folder `Ctrl+F` search + Filter Funnel popover, cancelable parallel `ignore` streaming subfolder search, and optional cancelable cached folder-size calculation) across Windows Rust backend, macOS compile-parity backend, TypeScript logic/IPC, React UI, and Architectural Obsidian CSS.
- **Files changed:**
  - `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` — Added `sha2 = "0.11"` and `ignore = "0.4"`.
  - `src-tauri/src/file_explorer.rs` — Added `ExplorerRuntimeServices` (shared LRU non-locking SHA-256, non-locking item inspector, debounced `notify` watcher, parallel cancelable `ignore` search, cached cancelable folder sizes, atomic `suspended` gate) and comprehensive Rust unit tests.
  - `src-tauri/src/config.rs` — Added `"columns"` view mode and atomic `inspector_open` / `show_folder_sizes` persistence + unit test.
  - `src-tauri/src/lib.rs` — Stored `ExplorerRuntimeServices` in `AppState`, wired synchronous `suspend_all()` on `SW_HIDE` and `resume()` on `SW_SHOW`, registered all 8 new Tauri commands and handler tests.
  - `src-tauri/src/macos/file_explorer.rs`, `src-tauri/src/macos/app.rs` — Mirrored Story 2.2 types, runtime services, `suspended` lifecycle gate, and 8 IPC commands for macOS compile parity.
  - `src/lib/ipc.ts` — Extended session DTOs and added typed IPC wrappers for all 8 Story 2.2 commands.
  - `src/lib/fileExplorerLogic.ts` — Exported `ExplorerStandaloneViewMode` while preserving `StartFileExplorer`'s `ExplorerViewMode`.
  - `src/lib/explorerSessionLogic.ts` — Added `'columns'`, `inspectorOpen`, `showFolderSizes`, `columns <-> dualPane` exclusivity, and rich browser preview mock engine.
  - `src/lib/explorerSearchLogic.ts`, `src/lib/explorerSearchLogic.test.ts` — Added pure tested filtering (`<= 16 ms` on 10,500 items with RU↔EN + Type/Size/Date), Miller Columns trail reducers, watcher path matching, `isPathWithinDir`, and SSR/anti-slop tests.
  - `src/lib/explorerSessionLogic.test.ts` — Added Story 2.2 session persistence and UI invariant tests.
  - `src/components/explorer/MillerColumnsView.tsx` — Added virtualized `248px` horizontal Miller Columns with live preview, scroll preservation, truncated folder-size `> ` indicator, and empty-search CTAs.
  - `src/components/explorer/FileInspector.tsx` — Added collapsible `292px` right-side File Inspector with stale-detail path matching, non-locking preview, metadata KV, folder size, on-demand SHA-256 + copy, and zero-placeholder optional slots.
  - `src/components/explorer/SearchFilterPopover.tsx` — Added floating Filter Funnel popover (`Область`, `Тип файла`, `Размер`, `Изменён`, `Сбросить фильтры`).
  - `src/components/explorer/ExplorerView.tsx` — Integrated single-header `Ctrl+F` search + funnel, 3-mode `Список / Сетка / Колонки` toggle, `Инспектор`, `Показывать размер папок`, live watcher sync, streaming subfolder search & cancellation, and full keyboard/Esc cascade.
  - `src/styles/obsidian-explorer.css`, `src/styles/themes.css` — Styled Story 2.2 surfaces, `< 70%` dark scrim, WCAG AA accent chips, `780×520` minimum width responsiveness, and popover layout.
- **Review findings breakdown:**
  - Patches applied: `15` total (`high: 5`, `medium: 9`, `low: 1`) — all 15 confirmed findings from `quick` review pass fixed via re-engaged Step 3 implementer + final CSS cascade fix, and re-verified across build, unit tests, and live headless Chrome screenshots.
  - Items deferred: `0`.
  - Items rejected: `0`.
- **Follow-up review recommendation:** `true` (first pass patched `high: 5`, `medium: 9`, `low: 1`). Named unverified residual risk: `src-tauri/src/macos/*` compile parity cannot be compiled on this Windows host (`cfg(target_os = "macos")`), and live packaged Win32 `SW_HIDE` + `ReadDirectoryChangesW` concurrency under heavy filesystem bursts should be spot-checked during live `.exe` smoke testing at Epic 2 release.
- **Verification performed:**
  - `pnpm build` — PASS (`tsc` + Vite production bundle, exit 0).
  - `pnpm test` — PASS (`15/15` test files, `180/180` tests, `0` skipped, including `<= 16 ms` 10,500-item filter benchmark and SSR/anti-slop checks).
  - `cargo test --manifest-path src-tauri/Cargo.toml` — PASS (`279` passed, `0` failed, `2` pre-existing ignored hardware diags, `0` new warnings).
  - Headless Chrome CDP visual & interactive verification (`1280×800`, `1000×720` `< 70%` scrim, `780×520` minimum width): inspected PNG screenshots across default List, `292px` Inspector (code preview, SHA-256 compute, folder size, WCAG AA contrast), 4-column Miller Columns drill-down + focused-button `ArrowDown` keyboard nav + bold breadcrumb visibility, Filter Funnel popover (`0px` vertical scroll clipping), streaming subfolder search with relative subpaths, empty search state, and `780×520` header/table (`0px` overflow, `80px` breadcrumb); `0` console errors, `0` page errors, `0` dead placeholders, `0` emoji.
- **Residual risks:** macOS `cfg(target_os = "macos")` code compiles only on macOS CI/host; live native `testbar.exe` packaging (`pnpm tauri build`) is scheduled at Epic 2 completion per roadmap.

## Design Notes

- **Shared `ExplorerRuntimeServices` Teardown (`AD-9` §5):** Centralizing watcher, search, folder-size, and SHA-256 cancellation handles under one `ExplorerRuntimeServices` struct in `AppState` guarantees that `hide_shell_window_internal("explorer")` terminates all background filesystem work synchronously on `SW_HIDE` without relying on frontend IPC round-trips.
- **Zero-Locking File Access (`AD-10` / `AD-14`):** Both `compute_file_sha256` and `get_item_inspector_details` open Windows files via `OpenOptionsExt::share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)` (7) so active hashing or snippet reads never block concurrent renames or deletes.
- **Fast Precomputed Local Filtering (`<= 16 ms`):** `applyExplorerFilters` normalizes the search query and builds RU↔EN keyboard-layout variants once per filter call before scanning the array, avoiding per-entry allocations across 10,500+ items.

## Verification

**Commands:**
- `pnpm build` -- expected: clean `tsc` + Vite production bundle, exit 0.
- `pnpm test` -- expected: all Vitest suites pass with 0 failures and 0 skips.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust tests (including new watcher `<= 300 ms`, SHA-256 LRU/invalidation, streaming search + cancel, folder-size cache/cancel, and config tests) pass with 0 errors and 0 new warnings.

**Manual checks (if no CLI):**
- Live browser preview (`vite preview` serving production `dist/` via `preview_open`, `preview_resize`, `preview_act`, `preview_evaluate`, `preview_snapshot`) inspecting `/?view=explorer` across: (1) `Колонки` Miller Columns 3-level drill-down with rightmost live code/image preview & metadata, (2) collapsible `292px` `Инспектор` open alongside List/Grid showing preview, KV metadata, on-demand SHA-256 hash + copy, and folder-size computation, (3) `Ctrl+F` local search + Filter Funnel popover (`Тип / Размер / Дата` + `Включая подпапки` streaming results + `Отмена` + empty-search `Сбросить поиск`), (4) narrow `1000×720` layout & `< 70%` dark scrim (`data-scrim-active="true"`), verifying zero clipping, zero stacked toolbars, zero dead placeholder buttons, zero emoji, zero white scrollbars, and zero console errors.
