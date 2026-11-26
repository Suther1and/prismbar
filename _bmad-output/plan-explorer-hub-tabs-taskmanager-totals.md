---
title: 'Explorer Smart New Tab Hub, Tab Icons/Names/Tag Colors & Task Manager Column Load Totals'
type: 'feature'
ticket: ''
created: '2026-11-26'
status: 'built'
baseline_revision: '760c718bb85c95fc5529096537b2a788627e1174'
route: 'full'
route_source: 'auto'
risk: 'medium'
review: 'quick'
review_source: 'pinned'
lenses_ran:
  - 'quick'
  - 'quick'
review_loop_iteration: 0
followup_review_recommended: true
context:
  - '_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md'
  - 'AGENTS.md'
warnings:
  - 'multiple-goals'
deferred: []
---

<intent-contract>

## Intent

**Problem:** In Obsidian Explorer, clicking `+` duplicates the active folder and flashes blank during async listing fetch, while tabs lack location icons, show raw English/system folder names (`Desktop`, `loki2`, `Documents`), and ignore folder tag colors. In Obsidian Task Manager, process table headers lack live system load totals below column names, the `ГП %` column mixes `%` and `МБ` VRAM values, and the disconnected helper sidebar card instructs the user to click «Переподключить» without showing an accessible button or attempting to launch the registered scheduled task.

**Approach:** Add a synchronous, flicker-free Smart New Tab Hub (`explorer://newtab`) backed by real navigation frecency, cached recent files, drive capacity bars, quick path/command jump, and active tag collections; enrich Explorer tabs with location icons, localized Russian names, tag color accents, and fixed `+` ergonomics; add live two-line system load totals under Task Manager resource headers, normalize `ГП` cells strictly to percentages with VRAM in tooltip/details, and surface a direct 1-click «Переподключить» action that also triggers the registered scheduled task on reconnect.

## Boundaries & Constraints

**Always:** Follow Architectural Obsidian (`DESIGN.md`: strictly dark-only matte tokens, zero emoji, zero inline tutorial banners, zero vertical hover lift, custom `6px` dark scrollbars, `Unbounded`/`Manrope`/`JetBrains Mono` with `tabular-nums`, WCAG AA contrast). Preserve dual-pane (`F3`), Miller Columns, QuickLook, context menus, keyboard shortcuts (`Ctrl+T`, `Ctrl+W`, `Ctrl+L`), and all existing unit tests.

**Never:** Touch `StartView.tsx`, `src/components/start/*`, `FlyoutView.tsx`, `TaskbarView.tsx`, `win_shell.rs`, `system_widgets.rs`, or `apps_indexer.rs`. Never merge into `main`, kill/restart live `prismbar.exe`, inject DLLs, or regress column resize / context menu stability.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| New tab (`+` / `Ctrl+T`) | Active pane in single or dual-pane, any view mode | Opens `explorer://newtab` immediately with zero blank flash; focuses hub jump input cleanly | Empty history shows clean quick-start drives/folders without broken empty widgets |
| Open folder in new tab | Middle-click / `Ctrl+Click` / context menu | Seeds listing from path cache synchronously (zero flash) and refreshes silently | Missing/inaccessible path shows inline error box with retry/home actions |
| Localized tab display | `Desktop`, `Documents`, `Downloads`, `Pictures`, `Music`, `Videos`, `C:\Users\<user>`, `C:\`, `D:\`, `explorer://newtab`, `tag:red`, tagged folder | Renders matching vector icon, Russian human name (`Рабочий стол`, `Профиль`, `Диск C:` / volume label, `Новая вкладка`), and tag color tint/accent bar on active & inactive tabs | Unknown folder falls back to folder basename + folder icon; long names ellipsis with full path `title` |
| Many open tabs | 10+ tabs in single or dual pane | Horizontal tab list scrolls smoothly; `+` button stays pinned outside scroll area | Never clips or hides `+` button |
| Task Manager column totals | Live `UnifiedTelemetrySnapshot` (loaded, high load >=70%/88%, offline net, no GPU, null telemetry) | Two-line header shows live totals under `ЦП`, `ОЗУ`, `ГП`, `Диск`, `Сеть` with semantic `warn`/`danger` tone and 0px header/row drift | Null telemetry / unavailable GPU / offline net renders honest `—` |
| Task Manager GPU cell | Process with `usesGpu=true, gpuPct=0, vramBytes=301MB` vs `gpuPct=3.0` | Always displays `%` (`0.0%`, `3.0%`); tooltip & Details show `VRAM: 301 МБ` | Never mixes `МБ` into `%` column |
| Helper disconnected + task registered | `connected=false, taskRegistered=true` | Sidebar card shows inline `Переподключить` button; clicking runs reconnect + attempts Task Scheduler `Run()` before pipe connect | If Task Scheduler rejects or pipe times out, reports clear Russian error toast/status |

</intent-contract>

## Code Map

- `src/lib/explorerSessionLogic.ts` -- Add `VIRTUAL_NEWTAB_URI`, `isNewTabLocation`, `resolveExplorerTabDisplay` (localized names, icons, tag/favorite color), folder visit frecency history store (`recordFolderVisit`, `getSmartFolderSuggestions`, `dismissVisitedFolder`, localStorage persistence), and mock hub/recent fixtures. Keep `deriveTabLabel` backward-compatible with existing tests.
- `src/components/explorer/ExplorerNewTabHub.tsx` -- New Smart New Tab Hub view: quick path/search/command bar with keyboard navigation, «Продолжить работу» frecency cards, «Недавние файлы» with open & reveal-folder actions, compact drives with capacity bars, conditional «Теги и коллекции», dual-pane `@container` responsiveness.
- `src/components/explorer/ExplorerView.tsx` -- Default `handleNewTabAction` to `VIRTUAL_NEWTAB_URI`, add path-level listing cache (`dirListingCacheRef`) + cached recent files for zero-flicker tabs, record visits on navigation, render `ExplorerNewTabHub` when tab is `explorer://newtab` (bypassing Miller Columns & async fetch flash), render enriched tab icon/label/tag-color in single & dual-pane strips, move `+` outside `.exp-tab-list` scroll box, auto-scroll active tab into view.
- `src/components/explorer/explorerIcons.tsx` -- Add `renderExplorerTabIcon` supporting all tab location kinds (`newtab`, `desktop`, `downloads`, `documents`, `pictures`, `music`, `videos`, `home`, `drive`, `recent`, `trash`, `network`, `tag`, `folder`) with tag color tinting.
- `src/styles/obsidian-explorer.css` -- Styles for `.exp-hub-*` (responsive `@container` layout), `.exp-tab-bar-group` (pinned `+`), `.exp-tab` icon + tag color tint/accent bar (active & inactive), and scrollbar stability on `.exp-ctx-menu`.
- `src-tauri/src/file_explorer.rs` -- Recognize `VIRTUAL_NEWTAB_URI` (`explorer://newtab`) safely in `normalize_virtual_location` / `list_virtual_directory` so backend never errors if queried.
- `src/lib/taskManagerLogic.ts` -- Add `buildProcessColumnTotals(telemetry)` computing formatted live totals + tones + tooltips for `cpu`/`ram`/`gpu`/`disk`/`net`, add `formatProcessGpuPctRu(gpuPct)` and `disconnected_registered` mock helper preset, align helper copy (`Нажмите «Переподключить»`).
- `src/components/taskmanager/TaskManagerView.tsx` -- Render two-line resource column headers with live totals and scrollbar-width alignment (`--tm-sb-w`), fix GPU cell display to uniform `%` + VRAM tooltip, upgrade sidebar helper card with inline `Переподключить` button when `taskRegistered && !connected`, align popover label to `Переподключить`, wire `?mockHelper=disconnected_registered` preview param.
- `src/components/taskmanager/ProcessContextMenu.tsx` -- Wrap menu item icons in fixed `16px` `.tm-ctx-icon` containers for rock-solid alignment and zero hover shift.
- `src/styles/task-manager.css` -- Two-line `.tm-proc-head` / `.tm-col-sort` / `.tm-col-total` styles + scrollbar alignment (`--tm-sb-w`) + responsive rules, `.tm-helper-card-shell` + inline reconnect action button, `.tm-ctx-icon` stability.
- `src-tauri/src/elevated_helper.rs` & `src-tauri/src/lib.rs` -- Add `trigger_helper_scheduled_task()` and `reconnect_or_start_task()` so `reconnect_elevated_helper` starts a stopped registered task and waits briefly for pipe handshake instead of only failing on a dead pipe.

## Tasks & Acceptance

**Execution:**
- [x] `src/lib/explorerSessionLogic.ts` -- Add `VIRTUAL_NEWTAB_URI`, tab display resolver (localized names, icon kind, tag/favorite color), and persisted frecency visit tracker -- Enables smart hub data and consistent tab presentation across single/dual pane.
- [x] `src/components/explorer/explorerIcons.tsx` -- Add `renderExplorerTabIcon` for all Explorer location/tab kinds -- Gives every tab a crisp outline vector icon matching Obsidian design.
- [x] `src/components/explorer/ExplorerNewTabHub.tsx` -- Build Smart New Tab Hub component with quick jump/search bar, frecency folders, recent files, drive capacity cards, and active tag collections -- Replaces folder duplication on `+` with high-utility Chrome-like file hub.
- [x] `src/components/explorer/ExplorerView.tsx` & `src/styles/obsidian-explorer.css` & `src-tauri/src/file_explorer.rs` -- Wire Smart Hub, eliminate new-tab flicker via synchronous hub + path listing cache, upgrade single/dual-pane tabs with icons/Russian names/tag color accents, pin `+` outside tab scroll, harden context menu stability -- Closes Explorer requirements 1 & 2 and audit items.
- [x] `src/lib/taskManagerLogic.ts` & `src/components/taskmanager/TaskManagerView.tsx` & `src/components/taskmanager/ProcessContextMenu.tsx` & `src/styles/task-manager.css` -- Add two-line system load totals under resource headers with scrollbar-aligned columns, standardize `ГП` column strictly to `%` with VRAM tooltip, add inline `Переподключить` action on disconnected-registered helper card, stabilize context menu icons -- Closes Task Manager requirement 3 and audit defects.
- [x] `src-tauri/src/elevated_helper.rs` & `src-tauri/src/lib.rs` -- Trigger registered scheduled task on `reconnect_elevated_helper` before short pipe retry loop with clear error feedback -- Ensures «Переподключить» genuinely wakes a stopped helper.
- [x] `src/lib/explorerSessionLogic.test.ts` & `src/lib/taskManagerLogic.test.ts` -- Add comprehensive unit tests covering all I/O matrix scenarios (hub URI, frecency ranking, localized tab names/icons/tag colors, column header totals, GPU `%` formatting, helper reconnect view model) -- Verifies pure domain logic deterministically.

**Acceptance Criteria:**
- Given Obsidian Explorer is open in single-pane or dual-pane mode, when the user clicks `+` or presses `Ctrl+T`, then a Smart New Tab Hub renders immediately with zero blank flash, displaying quick jump/search, visited-folder suggestions (or clean first-run fallback), recent files, drive capacity bars, and active tag collections, and clicking/Ctrl-clicking any item opens it in the active/new tab.
- Given Explorer has tabs open for system folders (`Desktop`, `Documents`, `Downloads`, `Pictures`, `Music`, `Videos`, user profile), drives, virtual locations, `explorer://newtab`, and a tag-colored folder, when viewing the tab bar (single or dual pane, including 10+ tabs), then each tab displays the matching icon, localized Russian name, and folder tag color accent, while `+` remains visible and clickable.
- Given Obsidian Task Manager is on `Процессы`, when live telemetry updates, then `ЦП`, `ОЗУ`, `ГП`, `Диск`, `Сеть` headers show live system totals directly beneath each column label with `tabular-nums`, load tone coloring, preserved sort toggle, and 0px column drift; all `ГП` process cells show uniform `%` (never `МБ`), with VRAM in tooltip/details.
- Given the Elevated Helper task is registered but disconnected, when viewing Task Manager, then the sidebar helper card displays an immediately clickable `Переподключить` button that invokes backend task launch + pipe reconnect and reports clear status.

## Implementation Notes
- **Explorer Smart Hub & Zero-Flicker Tabs:** Added `VIRTUAL_NEWTAB_URI` (`explorer://newtab`), frecency persistence (`recordFolderVisit`, `dismissVisitedFolder`, `getSmartFolderSuggestions`), localized tab display resolver (`resolveExplorerTabDisplay`), `renderExplorerTabIcon`, `ExplorerNewTabHub`, synchronous `dirListingCacheRef` path cache, pinned `+` outside `.exp-tab-list` inside `.exp-tab-bar-group`, horizontal wheel + active-tab auto-scroll, tab shortcut dispatch above the focused-input guard so `Ctrl+T`/`Ctrl+Shift+T`/`Ctrl+W`/`Ctrl+Tab` work while the Hub jump bar has focus, and `scrollbar-gutter: stable` on `.exp-ctx-menu`.
- **Task Manager Totals, Uniform GPU `%` & Helper Reconnect:** Added `buildProcessColumnTotals` and `formatProcessGpuPctRu`, two-line resource headers with `--tm-sb-w` scrollbar width compensation and matching transparent left/right borders for `0px` column drift, VRAM moved to GPU tooltip & Details drawer, inline `Переподключить` button inside `.tm-helper-card-shell` when `taskRegistered && !connected`, fixed `16px` `.tm-ctx-icon` containers, and Rust `trigger_helper_scheduled_task()` + `reconnect_or_start_task()` wired into `reconnect_elevated_helper`.
- **Verification:** `pnpm build` (exit 0), `pnpm test` (24/24 files, 277/277 tests), `cargo test --manifest-path src-tauri/Cargo.toml` (383 passed, 0 failed, 2 ignored), and Headless Chrome visual inspection of 9 real-DOM screenshots covering empty/populated hub, dual-pane, 15+ tabs with tag colors & pinned `+`, Explorer context menu, Task Manager totals (0px drift at desktop & 880px narrow widths, uniform GPU `%`), disconnected-registered helper reconnect card, and Task Manager context menu.

## Plan Change Log

## Review Triage Log

### 2026-11-26 — Review pass
- verdicts: 13 findings — high 4, medium 8, low 1, false 0, maybe-false 0
- findings:
  - `medium` `patch` `handleHubRevealFileFolder` clears pending file selection (`ExplorerView.tsx:5055`) — Verified: `navigatePaneTab` deleted `pendingSelectByTabRef` right after `handleHubRevealFileFolder` set it; fixed by passing `opts?: { selectPath?: string | null }` to `navigatePaneTab` so the target file selection is registered after clearing stale state.
  - `high` `patch` Clicking a tag collection from a new tab in Columns view routes `tag:*` into Miller Columns and fails (`ExplorerView.tsx:2141`) — Verified: `isMillerView` excluded only `!isLeftNewTab`, causing `fetchMillerColumn` to call `listDirectory("tag:red")` instead of `listTaggedEntries`; fixed by adding `!isTagLocation(leftActiveTab.path)` to `isMillerView`.
  - `medium` `patch` `Ctrl+Click` on a recent file row launches the external app instead of revealing its folder in a new tab (`ExplorerNewTabHub.tsx:507`) — Verified: `.exp-hub-recent-main` ignored `ctrlKey`/`metaKey` and middle-click unlike quick-jump file results; fixed by handling `Ctrl/Cmd+Click` and middle-click via `onRevealFileFolder(file, true)`.
  - `high` `patch` Directories from Windows Recent slip into «Недавние файлы» (`ExplorerView.tsx:2242`, `:2306`) — Verified: `list_recent_entries` returns folder `.lnk` targets with `isDir: true` and `ExplorerView` sliced without filtering; fixed by filtering `entries.filter((e) => !e.isDir).slice(0, 8)` in both `cacheDirectoryListing` and `refreshHubRecentFiles`.
  - `medium` `patch` Pasting a full path to a recent file into «Быстрый переход» fails with «Указанный путь не является папкой» (`ExplorerNewTabHub.tsx:173`) — Verified: synthetic `direct` location candidate claimed the normalized key in `seen`, dropping the matching `recentFiles` entry; fixed by checking `recentFiles` for an exact normalized match first and emitting a `kind: 'file'` candidate.
  - `medium` `patch` Enter on «Ничего не найдено» opens a broken path and pollutes «Продолжить работу» before verification (`ExplorerNewTabHub.tsx:321`, `ExplorerView.tsx:4206`) — Verified: fallback `Enter` navigated to non-path text and `navigatePaneTab`/`handleNewTabAction`/`handleHubRevealFileFolder` called `trackFolderVisit` pre-load; fixed by gating fallback `Enter` on `isDirectNavigableInput` and recording visits only after `fetchListingForTab` succeeds (`recordVisit?: boolean`).
  - `medium` `patch` Opening an uncached folder in a new tab shows an empty blank surface while loading (`ExplorerView.tsx:4446`) — Verified: `ExplorerPaneSurface` rendered an empty list container when `loading === true && entries.length === 0`; fixed by seeding uncached new tabs with `loading: true` and rendering a matte Obsidian `.exp-loading-skeleton` (`aria-busy="true"`).
  - `medium` `patch` Directory listing cache ignores `showHidden` and sort settings (`ExplorerView.tsx:2238`) — Verified: `dirListingCacheRef` keyed only by normalized path, briefly surfacing hidden items or stale sort order; fixed by keying with `makeListingCacheKey(path, showHidden, sortBy, sortDir)` across all writes and lookups.
  - `medium` `patch` `F3` fails after opening a new tab and `Ctrl+T` from top search traps focus in the old input (`ExplorerNewTabHub.tsx:123`, `ExplorerView.tsx:8058`) — Verified: Hub auto-focused its jump input before `if (editing) return` blocked `F3`, while `ExplorerNewTabHub` skipped focus when toolbar inputs held focus; fixed by hoisting `F3` above `if (editing) return` and blurring active toolbar/search/path inputs on `VIRTUAL_NEWTAB_URI` creation.
  - `high` `patch` Hoisted tab shortcuts (`Ctrl+T`, `Ctrl+Shift+T`, `Ctrl+W`, `Ctrl+Tab`) fire beneath an open context menu (`ExplorerView.tsx:8024`) — Verified: hoisted shortcut block ran before `if (contextMenuRef.current) return`, leaving stale menu targets from a previous tab; fixed by guarding the hoisted block with `!contextMenuRef.current && !favCtxMenu && !favStylePopover && !favPlusMenuPos` and calling `closeContextMenu()` on tab transitions.
  - `low` `patch` Collapsed Task Manager sidebar requires two clicks to reconnect a disconnected registered helper (`TaskManagerView.tsx:3851`) — Verified: inline reconnect button rendered only when sidebar was expanded; fixed by adding a compact 1-click `.tm-helper-collapsed-reconnect` icon button (`RefreshGlyph`, `data-helper-inline-reconnect="true"`) in collapsed mode.
  - `high` `patch` Disabled or access-denied Task Scheduler helper tasks are misreported as unregistered (`elevated_helper.rs:5595`) — Verified: `reconnect_or_start_task()` returned early on `!initial.task_registered` before `trigger_helper_scheduled_task()`, but `query_helper_task_registered()` returns `false` for both `VARIANT_FALSE` and `ACCESS_DENIED`; fixed by removing the premature early return so `trigger_helper_scheduled_task()` runs directly and surfaces exact diagnostics.
  - `medium` `patch` Network column total overstates full-duplex load by summing `rx + tx` against `linkSpeedBps` (`taskManagerLogic.ts:647`) — Verified: symmetric 450+450 Mbps on 1 Gbps full-duplex Ethernet hit 90% `danger` tone; fixed by computing peak per-direction rate `Math.max(rx, tx) * 8 / linkSpeedBps` (pre-existing multi-adapter byte aggregation in `network_monitor.rs` vs single primary `link_speed_bps` remains a known telemetry schema constraint noted in residual risks).

### 2026-11-26 — Review pass (follow-up via Neon after Astra HTTP 400 error)
- verdicts: 7 findings — high 2, medium 5, low 0, false 0, maybe-false 0
- findings:
  - `high` `patch` Remaining inline Miller Columns checks still treat `tag:*` tabs as Miller Columns (`ExplorerView.tsx:4340`, `:4368`, `:5411`, `:7926`, `:8095`, `:8356`, `:8389`) — Verified: Arrow/Enter/Ctrl+A, QuickLook stepping, `F5`, and mutation refreshes still checked `!ws.dualPane && tab.viewMode === 'columns'` without excluding `tag:*` / `explorer://newtab`; fixed by unifying all sites behind `isTabInMillerMode(ws, tab)` and guarding `syncMillerTrailToPath` on `isMillerView`.
  - `medium` `patch` Navigating active tab off `explorer://newtab` or an errored state to an uncached/tag path flashes "Папка пуста" for 1 frame before `.exp-loading-skeleton` (`ExplorerView.tsx:4280`, `:4308`) — Verified: `navigatePaneTab` skipped `setTabRecords` on cache miss and `handleGoBack`/`handleGoForward` neither seeded cache nor marked `loading: true`; fixed by updating `navigatePaneTab` and adding `seedHistoryTabRecord` for Back/Forward.
  - `high` `patch` Disabled or access-denied Task Scheduler helper tasks still return `task_registered: false`, hiding both `Переподключить` and `«Обновить задачу помощника (UAC)»` (`elevated_helper.rs:4044`, `:5631`) — Verified: `query_helper_task_registered()` returned `false` on `VARIANT_FALSE` and `ACCESS_DENIED`, causing `deriveHelperViewModel` to hide both buttons referenced by error diagnostics; fixed by returning `true` when the task exists (even disabled) or returns `ERROR_ACCESS_DENIED`, and `false` when genuinely missing.
  - `medium` `patch` Hoisted tab/dual-pane shortcuts fire beneath open toolbar/breadcrumb popovers and leave them orphaned (`ExplorerView.tsx:8143`) — Verified: hoisted shortcut guard omitted `createMenuPos`, `crumbDropdown`, `moreMenuPos`, and `filterPopoverPos`; fixed by including all four in the guard and clearing them on tab open/close/activate/cycle and dual-pane toggle.
  - `medium` `patch` Opt-in translucent glass mode (`data-glass-opaque="false"`) overrides `.exp-tab.has-tag-color` tints and borders (`themes.css:522`, `:577`, `:583`) — Verified: `(0,4,0)` glass selectors lacked `:not(.has-tag-color)`; fixed by adding `:not(.has-tag-color)` to all three `.exp-tab` glass rules and locking via unit test in `explorerSessionLogic.test.ts`.
  - `medium` `patch` Non-navigation reloads (`winState.visible`, sort changes, `showHidden` toggles) record spurious folder visits and resurrect dismissed folders (`ExplorerView.tsx:2956`) — Verified: `leftLoadKey`/`rightLoadKey` effects unconditionally passed `recordVisit: true`; fixed with `lastRecordedNavRef` keyed by `tab.id|normalizedPath` so only actual tab/path navigations record visits.
  - `medium` `patch` Bare or unknown virtual URIs (`tag:`, `explorer://`, `explorer://foo`) pass `isDirectNavigableInput` as top `Enter` candidate (`ExplorerNewTabHub.tsx:83`, `:160`) — Verified: permissive regex emitted broken direct targets; fixed by restricting `isDirectNavigableInput` to known `explorer://` virtual URIs and valid `tagDefsMap` tag IDs.

## Verification

**Commands:**
- `pnpm build` -- expected: exit 0, clean TypeScript + Vite production bundle.
- `pnpm test` -- expected: exit 0, all Vitest suites including new Explorer & Task Manager tests pass.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: exit 0, all Rust tests pass.
- Headless Chrome / Playwright visual screenshot sweep against Vite dev server (`?view=explorer` and `?view=task_manager` across all required states: empty hub, populated hub, dual-pane, 12+ tabs with tag colors, Task Manager processes with totals + GPU %, disconnected-registered helper card, narrow width, context menus) -- expected: every captured screenshot inspected via `read_file` with zero clipping, zero white scrollbars, zero broken alignment.

## Auto Run Result

### Summary
Implemented all requested Obsidian Explorer and Obsidian Task Manager fixes in full Architectural Obsidian aesthetic:
1. **Obsidian Explorer Smart New Tab Hub (`+` / `Ctrl+T`):** Replaced folder duplication & blank async flash with a synchronous `explorer://newtab` Smart Hub featuring quick path/file/tag jump, frecency-ranked «Продолжить работу» folders with first-run fallback, filtered «Недавние файлы» (excluding folder shortcuts, supporting `Ctrl+Click`/middle-click reveal and selection preservation), drive capacity bars, conditional active «Теги и коллекции», responsive dual-pane (`F3`) support, and matte loading skeleton for uncached folders.
2. **Obsidian Explorer Tabs:** Added crisp vector icons across all 14 location kinds, localized Russian folder/drive names (`Рабочий стол`, `Документы`, `Загрузки`, `Изображения`, `Музыка`, `Видео`, `Профиль`, volume-labeled drives, `Новая вкладка`), folder tag color tints & accent bars preserved in both matte and translucent glass modes, full-path tooltips, and pinned `+` button outside horizontal tab scroll for 10+ tabs.
3. **Obsidian Task Manager Totals, Uniform GPU `%` & Helper Reconnect:** Added live two-line system totals under `ЦП`, `ОЗУ`, `ГП`, `Диск`, `Сеть` headers with `tabular-nums`, load-tone coloring (full-duplex peak network rate), preserved sorting, and `0px` header/row alignment; standardized `ГП` cells strictly to `%` with VRAM in tooltip/details; surfaced 1-click inline `Переподключить` in both expanded and collapsed sidebar states backed by Task Scheduler `Run()` and accurate disabled/access-denied task diagnostics; stabilized context menu icon geometry.

### Files Changed
- `../src/lib/explorerSessionLogic.ts` -- Added `VIRTUAL_NEWTAB_URI`, `isNewTabLocation`, `resolveExplorerTabDisplay`, persisted frecency visit tracking, and mock hub fixtures.
- `../src/components/explorer/explorerIcons.tsx` -- Added `renderExplorerTabIcon` across all 14 Explorer tab/location icon kinds with tag color tinting.
- `../src/components/explorer/ExplorerNewTabHub.tsx` -- Created Chrome-like Architectural Obsidian Smart New Tab Hub component.
- `../src/components/explorer/ExplorerView.tsx` -- Wired Smart Hub, composite listing cache `(path, showHidden, sortBy, sortDir)`, matte loading skeleton, localized icon/tag-colored tabs, pinned `+`, unified `isTabInMillerMode`, popover/menu shortcut guards, and navigation-only visit tracking.
- `../src/styles/obsidian-explorer.css` -- Added responsive `@container` Hub layout, pinned `+` tab strip, tag-colored tab styling, matte loading skeleton, and context menu scrollbar stability.
- `../src/styles/themes.css` -- Excluded `.has-tag-color` from translucent glass `.exp-tab` background/border overrides.
- `../src-tauri/src/file_explorer.rs` -- Safely handled `explorer://newtab` in `normalize_virtual_location` and `list_virtual_directory`.
- `../src/lib/taskManagerLogic.ts` -- Added `buildProcessColumnTotals` (with full-duplex peak network rate), `formatProcessGpuPctRu`, and `disconnected_registered` helper mock preset.
- `../src/components/taskmanager/TaskManagerView.tsx` -- Rendered two-line resource totals with `--tm-sb-w` scrollbar alignment, uniform `%` GPU cells with VRAM tooltip, and 1-click reconnect buttons in both expanded and collapsed sidebar modes.
- `../src/components/taskmanager/ProcessContextMenu.tsx` -- Stabilized context menu icons inside fixed `16px` containers.
- `../src/styles/task-manager.css` -- Styled two-line column totals, expanded/collapsed helper reconnect controls, and `.tm-ctx-icon`.
- `../src-tauri/src/elevated_helper.rs` -- Added `trigger_helper_scheduled_task()` and `reconnect_or_start_task()`, and fixed `query_helper_task_registered()` so disabled/access-denied tasks stay discoverable for diagnostics and UAC repair.
- `../src-tauri/src/lib.rs` -- Wired `reconnect_elevated_helper` to `reconnect_or_start_task()`.
- `../src/lib/explorerSessionLogic.test.ts` -- Added unit & SSR tests for Hub URI, frecency, localized tab display, pinned `+`, loading skeleton, and glass-mode tag tab guard.
- `../src/lib/taskManagerLogic.test.ts` -- Added unit & SSR tests for column totals, full-duplex network tones, uniform GPU `%`, and expanded/collapsed helper reconnect.

### Review Findings Breakdown
- **Pass 1 (Codex `gpt-6.2-astra`, `reasoningEffort: xhigh`):** 13 findings — `high` 4, `medium` 8, `low` 1, `false` 0, `maybe-false` 0. All 13 patched; 0 deferred; 0 rejected.
- **Pass 2 follow-up (Antigravity `gemini-4-neon`, `thought_level: xhigh`, switched after Codex `gpt-6.2-astra` returned HTTP 400 Bad Request):** 7 findings — `high` 2, `medium` 5, `low` 0, `false` 0, `maybe-false` 0. All 7 patched; 0 deferred; 0 rejected.
- **Follow-up review recommendation:** `true` (Pass 2 patched `high: 2`, `medium: 5`, `low: 0` — specifically `isTabInMillerMode` across remaining inline Miller branches and `query_helper_task_registered()` disabled/access-denied handling, whose live Windows Task Scheduler ACL/disabled interaction cannot be executed inside this parallel worktree).

### Verification Performed
- `pnpm build` (`tsc && vite build`): **PASS** (exit 0, clean production bundle).
- `pnpm test` (`vitest run`): **PASS** (exit 0, 24/24 test files, 277/277 tests).
- `cargo test --manifest-path src-tauri/Cargo.toml`: **PASS** (exit 0, 383 passed, 0 failed, 2 ignored).
- **Visual verification (Headless Chrome against Vite preview/dev):** Captured and inspected via `read_file` across 15 real screenshots covering empty & populated Explorer Hub, empty jump (`Ничего не найдено`), `F3` dual-pane from focused Hub, 15+ tabs with localized Russian names/icons/tag colors & pinned `+`, translucent glass tag tab (`data-glass-opaque="false"`), Explorer context menu, Task Manager live totals (`0px` column drift at desktop & narrow `880px`), uniform `%` GPU cells, expanded & collapsed (`58px`) disconnected-registered helper 1-click reconnect, and Task Manager context menu.

### Residual Risks
- **Not verified in live packaged Windows `.exe` / WebView2 runtime:** Building, killing, or restarting live `prismbar.exe` was strictly prohibited in this parallel worktree; real Windows Task Scheduler `ITaskService::Run()` / disabled / `ERROR_ACCESS_DENIED` behavior and WebView2 live `explorer://recent` shell `.lnk` resolution should be smoke-tested after merging into `main` and packaging the release `.exe`.
- **Pre-existing multi-adapter network telemetry schema (`network_monitor.rs`):** `network_monitor.rs` aggregates byte counters across all active hardware adapters while exporting only the primary adapter's `link_speed_bps`; `buildProcessColumnTotals` now uses full-duplex per-direction peak `Math.max(rx, tx)` but multi-NIC systems saturating two adapters simultaneously remain bounded by that pre-existing single-`link_speed_bps` snapshot field.
