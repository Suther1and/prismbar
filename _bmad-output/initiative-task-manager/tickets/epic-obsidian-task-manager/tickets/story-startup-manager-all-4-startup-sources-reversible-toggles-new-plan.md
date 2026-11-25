---
title: 'Startup Manager — all 4 Startup Sources, reversible toggles, New/Broken badges & Explorer folder/drag-drop integration'
type: 'feature'
ticket: '5'
created: '2026-11-25'
status: 'built'
baseline_revision: '5743c40fc881428b5f5aec11314333443ad64d9d'
route: 'full'
route_source: 'auto'
risk: 'medium'
review: 'quick'
review_source: 'pinned'
lenses_ran: ['quick']
review_loop_iteration: 0
followup_review_recommended: true
context:
  - 'C:/Users/loki2/Documents/testbar/_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md'
  - 'C:/Users/loki2/Documents/testbar/_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md'
  - 'C:/Users/loki2/Documents/testbar/_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md'
  - 'C:/Users/loki2/Documents/testbar/_bmad-output/initiative-task-manager/ux-task-manager/mockups/03-obsidian-task-manager.html'
warnings: ['oversized']
deferred: []
---

<intent-contract>

## Intent

**Problem:** Obsidian Task Manager's `Автозагрузка` tab is currently a static placeholder without enumeration, reversible toggling, New/Broken entry detection, program addition, or Explorer integration across Windows' 4 Startup Sources.

**Approach:** Extend `src-tauri/src/locks_startup.rs` with the unified 4-source Startup Manager backend (User/Common Startup Folders via `FOLDERID_Startup`/`FOLDERID_CommonStartup` + `IShellLinkW`, User/Machine Registry `Run` including 32-bit `WOW6432Node`, and `ITaskService` Logon Scheduled Tasks), persist the first-run baseline snapshot atomically in `config.rs` (`AD-4`), wire real system-level `ToggleSystemStartup` and `ManageSystemStartup` (`Delete` / `EditArgs`) handlers inside `elevated_helper.rs` (`AD-11`), expose typed Tauri commands with macOS parity stubs, and build the Architectural Obsidian `StartupWorkspace` (plus sliding-track context menu and Edit Args / Delete modals) inside `TaskManagerView` with `SegmentedControl` filtering, reversible OS-synced toggles, `Новая запись`/`Битая запись` badges + 1-click cleanup, `FR-13` elevation fallback, `open_location` Explorer handoff, and `.exe`/`.lnk` picker & OS drag-and-drop.

## Boundaries & Constraints

**Always:**
- Preserve `AD-4`, `AD-5`, `AD-6`, `AD-7`, `AD-8`, `AD-9`, `AD-11`, `AD-14`, `AD-15`: keep Elevated Helper RPC strictly inside `AD-11`'s closed allow-list (`ToggleSystemStartup`, `ManageSystemStartup` with `Delete` | `EditArgs`), validate canonical startup entry IDs strictly against path traversal (`..`, `/`, `\`, `\0`) inside both core and Helper, use RAII `ComGuard::init_sta()` for `IShellLinkW`/`ITaskService` (never calling `CoUninitialize` on `RPC_E_CHANGED_MODE`), persist baseline atomically through `config.rs` (`tmp` + flush + retry rename), never run background polling/watchers while hidden (`< 0.5%` idle CPU), register executable icon sources in `IconCache`, and mirror every new `#[tauri::command]` in `src-tauri/src/macos/app.rs`.
- Synchronize reversible On/Off toggles natively with Windows so disabling NEVER deletes or loses entries: `StartupApproved\StartupFolder` (User HKCU / Common HKLM, 12-byte `REG_BINARY`: `0x02` enabled, `0x03` + FILETIME disabled), `StartupApproved\Run` (HKCU & HKLM 64-bit) and `StartupApproved\Run32` (HKLM 32-bit `WOW6432Node`), and `IRegisteredTask::SetEnabled(VARIANT_TRUE/VARIANT_FALSE)` for Logon tasks.
- Route system-level mutations (Common Startup Folder, `HKLM` 64-bit/32-bit Registry, elevated/system Scheduled Tasks) through Elevated Helper; when Helper is disconnected or returns `AccessDenied`, surface the `FR-13` elevation modal (`Включить режим администратора (один раз)` / `Выполнить разово от имени администратора`) and automatically retry the pending Startup action upon elevation.
- Follow Architectural Obsidian (`DESIGN.md`, `EXPERIENCE.md`): dark-only, `SegmentedControl` filter, `startup-row` grammar, `tabular-nums`, `>= 11px` floor, `< 70%` `.obs-scrim-surface`, `6px` dark scrollbars, 1-level sliding-track context menu, honest impact/delay readout (real task `ILogonTrigger::Delay` or honest `—`, never fake numbers), concise verbatim Russian labels (`Папка · Пользователь`, `Папка · Система`, `Реестр · Пользователь`, `Реестр · Система`, `Планировщик`, `Новая запись`, `Битая запись`, `Открыть папку автозагрузки`, `Добавить программу`), zero emoji, zero inline tutorial banners, and zero `WinRing0`.

**Never:**
- Never delete or move original Startup files/registry entries when toggling Off; toggling MUST be strictly reversible via native Windows mechanisms.
- Never produce false `Новая запись` badges on first run before the baseline snapshot is captured, and never misclassify valid bare Windows system binaries (`cmd.exe`, `rundll32.exe`, `ctfmon.exe`, `SecurityHealthSystray.exe`, `%SystemRoot%` paths) as `Битая запись`.
- Never allow Startup `onDragDropEvent` to hijack Lock Inspector drops or fire while a modal is open, and never add arbitrary shell execution commands to Elevated Helper RPC.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
| --- | --- | --- | --- |
| First-run baseline capture | `startupBaseline.initialized == false`; entries exist across all 4 sources | Enumerates User/Common Folders, HKCU/HKLM/HKLM32 `Run`, and Logon Scheduled Tasks; saves lowercase canonical IDs to `config.json` with `initialized = true`; returns `isNew = false` for every initial item | Missing folder/registry key or inaccessible task folder degrades cleanly without failing enumeration |
| Subsequent New Entry & dismissal | External app adds a Registry/Folder/Task entry after baseline | Subsequent visit marks that entry `isNew = true` (`Новая запись` info pill); clicking `Сбросить метки` or leaving Startup / hiding window calls `tm_acknowledge_startup_new` so next visit clears the badge | Deleting an entry prunes its ID from `knownIds` so a later external re-addition flags `Новая запись` again |
| Broken Entry detection & 1-click cleanup | Shortcut/Registry/Task points to deleted `.exe` | Marks `isBroken = true` (`Битая запись` danger pill + inline `Очистить` + header `Очистить битые (N)`); clicking cleans entry in 1 click (and `StartupApproved` residue) | If broken entry is system-level and Helper is disconnected, cleans accessible user entries and opens `FR-13` elevation modal to clean remaining system ones |
| Reversible toggle (user & system) | User flips toggle switch Off then On for Folder, Registry (64/32-bit), or Logon Task | Writes native `StartupApproved` 12-byte binary (`0x03`+FILETIME / `0x02`+zeros) or `IRegisteredTask::SetEnabled`; entry stays visible and reverses cleanly without losing path/args | System-level toggle with Helper offline returns `elevationRequired: true` and triggers `FR-13` modal + automatic retry after elevation |
| Open startup folder & app location | User clicks `Открыть папку автозагрузки` (user/common) or context menu `Открыть расположение файла` | Routes through Epic 2 `open_location` handoff opening directly inside Obsidian Explorer (selecting target file when opening app location or folder source) | Missing target disables `Открыть расположение файла`; missing common folder surfaces concise Russian error toast |
| Add program via picker or Drag-and-Drop | User picks `.exe`/`.lnk` via `Добавить программу` or drops `.exe`/`.lnk` onto Startup tab | Creates valid `.lnk` shortcut in user Startup folder (`IShellLinkW`+`IPersistFile`, unique filename on collision), registers ID in baseline, refreshes list, shows toast | Dropping unsupported extension or folder shows Russian validation toast without mutating Startup; drops ignored when tab != `startup` or modal open |
| Context menu: Edit args, Open source, Delete | Right-click any `startup-row` | Sliding-track 1-level menu offers toggle, `Открыть расположение файла`, `Открыть источник`, `Изменить аргументы…` (single-layer `file-dialog-modal`), `Копировать путь`, and `Удалить запись` (confirm modal for healthy entries; 1-click for broken) | System Edit/Delete routes through Helper `ManageSystemStartup`; non-admin opens `FR-13` modal + auto-retry |

</intent-contract>

## Code Map

- `src-tauri/src/config.rs` -- Add `StartupBaselineState` (`initialized`, `known_ids`, `pending_new_ids`) onto `TaskManagerSettings` (persisted atomically via `AD-4`) with pure helpers (`reconcile_startup_baseline`, `acknowledge_startup_new_ids`, `record_known_startup_id`, `remove_known_startup_id`) and unit tests.
- `src-tauri/src/locks_startup.rs` -- Extend module with complete 4-source Startup Manager backend: canonical `StartupEntryId` parser/validator (`folder:user:*`, `folder:system:*`, `reg:hkcu:*`, `reg:hklm:*`, `reg:hklm32:*`, `task:\*`), `StartupEntry` / `StartupListSnapshot` / `StartupActionResult` / `StartupCleanBrokenResult` DTOs, pure `StartupApproved` 12-byte decoder/encoder (`is_startup_approved_enabled`, `encode_startup_approved_bytes`), pure Windows command-line parser & env-var expander (`split_windows_command_line`, `expand_windows_env_vars`, `format_windows_command_line`), ISO-8601 task delay formatter (`parse_iso_duration_delay_ru`), known-folder resolution (`FOLDERID_Startup`, `FOLDERID_CommonStartup`), `.lnk` reader/writer (`IShellLinkW`+`IPersistFile` under `ComGuard::init_sta()`), Registry `Run` (`HKCU`, `HKLM` 64-bit, `HKLM` 32-bit `WOW6432Node`) + `StartupApproved` (`Run`/`Run32`/`StartupFolder`) enumeration & mutation, `ITaskService` Logon Scheduled Task enumeration & mutation (skipping internal `\Microsoft\Windows\*`), broken-target validator (`SearchPathW`/env-expanded existence check), `add_startup_program_to_user_folder`, `pick_startup_program_dialog` (`rfd`), `open_registry_key_in_regedit` / `open_task_scheduler_mmc`, plus comprehensive Rust unit & temp-folder integration tests.
- `src-tauri/src/elevated_helper.rs` -- Replace stub `ToggleSystemStartup` / `ManageSystemStartup` handlers (lines 4045-4048) with real validated execution delegating to `locks_startup::exec_system_startup_toggle` and `locks_startup::exec_system_startup_manage` (strictly rejecting non-system/malformed/traversal IDs), add `HelperRuntime::toggle_system_startup` and `HelperRuntime::manage_system_startup` RPC wrappers, and add Named Pipe RPC tests verifying validation & dispatch.
- `src-tauri/src/lib.rs` & `src-tauri/src/macos/app.rs` -- Add `tm_list_startup_entries`, `tm_toggle_startup_entry`, `tm_add_startup_program`, `tm_pick_startup_program`, `tm_edit_startup_args`, `tm_delete_startup_entry`, `tm_clean_broken_startup_entries`, `tm_acknowledge_startup_new`, `tm_open_startup_source`, `tm_open_startup_folder` (`open_location` into Obsidian Explorer, `ModalPickerGuard` on picker, `register_icon_sources` for icons, atomic baseline save via `config::save_config`), register all 10 commands in `generate_handler!`, add Story 3.5 invariant tests, and mirror all 10 commands in `src-tauri/src/macos/app.rs`.
- `src/lib/ipc.ts` -- Add `StartupSourceKind`, `StartupScope`, `StartupImpactLevel`, `StartupEntry`, `StartupListSnapshot`, `StartupActionResult`, `StartupCleanBrokenResult`, and typed invoke wrappers for all 10 `tm_*startup*` commands.
- `src/lib/taskManagerLogic.ts` & `src/lib/taskManagerLogic.test.ts` -- Add pure Startup Manager helpers (`STARTUP_FILTER_OPTIONS`, `StartupFilterTab`, `filterAndSortStartupEntries`, `computeStartupFilterCounts`, `formatStartupSourceBadgeRu`, `formatStartupImpactRu`, `validateDroppedStartupPaths`, `createMockStartupSnapshot` with realistic all-4-source + New + Broken + Disabled + Delay presets) and Vitest tests covering every I/O matrix scenario.
- `src/components/taskmanager/ProcessConfirmModal.tsx` -- Generalize `elevation_required` modal variant cleanly (`pid?: number | null`, `subjectSub?: string`) so both Process/Lock and Startup system-level actions reuse the identical `FR-13` elevation modal.
- `src/components/taskmanager/StartupWorkspace.tsx` -- NEW Architectural Obsidian `startup` workspace: `SegmentedControl` filter (`Все / Папки / Реестр / Планировщик / Система`), header controls (`Очистить битые`, `Сбросить метки новых` when new > 0, `Открыть папку автозагрузки` 1-click user + compact chevron dropdown for Common folder, `Добавить программу`, `Обновить`), inbound OS drag-and-drop highlight overlay, `startup-row` list with native icons, `Новая запись` / `Битая запись` / source / delay badges, inline 1-click `Очистить` for broken entries, reversible OS-synced toggle switch, sliding-track 1-level `StartupContextMenu`, and single-layer `file-dialog-modal` dialogs for `Изменить аргументы…` and healthy-entry `Удалить запись` confirmation.
- `src/components/taskmanager/TaskManagerView.tsx` & `src/styles/task-manager.css` -- Wire `StartupWorkspace` into the `startup` tab, load entries on-demand when entering/showing `startup` (zero hidden polling), acknowledge `Новая запись` badges when leaving `startup` or hiding `task_manager`, update sidebar badge count & dynamic topbar search placeholder, scope `onDragDropEvent` cleanly between `locks` and `startup` (disabled during any modal), wire `FR-13` pending-action retry for Startup system mutations, add browser preview params (`?mockStartupState=`), and add Architectural Obsidian `.tm-startup-*` styles (`< 70%` scrim, responsive `@container (max-width: 748px)` layout, `prefers-reduced-motion`).

## Tasks & Acceptance

**Execution:**
- [x] `src-tauri/src/config.rs` -- Add `StartupBaselineState` on `TaskManagerSettings` + atomic baseline reconciliation/acknowledge/prune pure helpers & unit tests -- Guarantees zero false first-run `Новая запись` flood and atomic `AD-4` persistence.
- [x] `src-tauri/src/locks_startup.rs` -- Implement all 4 Windows Startup Sources (User/Common Folders + `.lnk` read/create/edit, HKCU/HKLM/HKLM32 `Run` + `StartupApproved` binary toggle, `ITaskService` Logon Tasks + delay/toggle/edit/delete), broken-target validation, `rfd` picker, source-open helpers, and Rust unit + temp-folder tests -- Delivers complete, reversible, OS-synced 4-source Startup Manager backend (`R5`, `AD-5`, `AD-7`).
- [x] `src-tauri/src/elevated_helper.rs` -- Implement validated `ToggleSystemStartup` and `ManageSystemStartup` (`Delete` / `EditArgs`) RPC execution + `HelperRuntime` wrappers + Named Pipe tests -- Routes system-level Startup changes safely within `AD-11`'s closed allow-list.
- [x] `src-tauri/src/lib.rs` & `src-tauri/src/macos/app.rs` -- Wire all 10 `tm_*startup*` Tauri commands (with `IconCache` registration, `open_location` Explorer handoff, `ModalPickerGuard`, atomic baseline saves, Story 3.5 tests) and macOS parity stubs -- Connects backend cleanly to `task_manager` without hidden polling.
- [x] `src/lib/ipc.ts`, `src/lib/taskManagerLogic.ts`, `src/lib/taskManagerLogic.test.ts` -- Add typed Startup IPC contracts, pure filter/sort/badge/drop-validation helpers, browser mock presets, and comprehensive Vitest tests -- Enforces `AD-7` pure-core testability across all I/O edge cases.
- [x] `src/components/taskmanager/ProcessConfirmModal.tsx`, `StartupWorkspace.tsx`, `TaskManagerView.tsx`, `src/styles/task-manager.css` -- Build Architectural Obsidian `StartupWorkspace` (SegmentedControl filter, 4-source rows, reversible switches, `Новая запись`/`Битая запись` + 1-click cleanup, Explorer folder/location handoff, picker & scoped OS drag-and-drop, sliding-track context menu, Edit Args / Delete / `FR-13` elevation modals, responsive styling) -- Completes Story 3.5 UX (`DESIGN.md`, `EXPERIENCE.md`, `R5`, `R6`).

**Acceptance Criteria:**
- Given Obsidian Task Manager opens the `Автозагрузка` tab for the first time, when all 4 Windows Startup Sources (User/Common Startup Folders, User/Machine 64-bit & 32-bit Registry `Run`, Logon Scheduled Tasks) are listed, then every source displays with its source/scope badge, path/args, impact/delay readout, and zero false `Новая запись` badges; subsequent external additions show `Новая запись` (dismissible / cleared on next visit).
- Given any user-level or system-level Startup entry, when the user toggles it Off and back On, then Windows' native state (`StartupApproved` / `IRegisteredTask::SetEnabled`) updates reversibly without losing the entry (routing system entries via Elevated Helper or prompting `FR-13` elevation in non-admin mode with automatic retry).
- Given a `Битая запись` entry, when the user clicks inline `Очистить` or header `Очистить битые`, then it is removed cleanly in 1 click; given the user clicks `Открыть папку автозагрузки` (user or common) or context menu `Открыть расположение файла`, then Obsidian Explorer opens directly at that path via `open_location`; given the user picks or drags-and-drops an `.exe` or `.lnk`, then a shortcut is created in the user Startup folder and immediately listed.
- Given all code changes are complete, when rendered UI states are inspected in a live headless browser (`1120×720` populated all-4-sources with `Новая запись` & `Битая запись` & disabled toggle, filtered `SegmentedControl` tabs, sliding-track context menu, Edit Args modal, non-admin `FR-13` elevation modal, drag-over highlight, empty search state, and `780×520 @ 115%` font scale), then zero clipping, horizontal overflow, white scrollbars, emoji, or visual slop appear, and `pnpm build`, `pnpm test`, and `cargo test --manifest-path src-tauri/Cargo.toml` all pass with zero errors.

## Implementation Notes

- Implemented the unified 4-source Windows Startup Manager (`folder:user:*`, `folder:system:*`, `reg:hkcu:*`, `reg:hklm:*`, `reg:hklm32:*`, `task:\*`) in `src-tauri/src/locks_startup.rs` with native reversible toggling (`StartupApproved\StartupFolder|Run|Run32` 12-byte bitmask + `IRegisteredTask::SetEnabled`), honest broken-target resolution (`%ENV%` expansion + `SearchPathW` + `System32`/`PATH`), `.lnk` creation/editing via `IShellLinkW`/`IPersistFile` under RAII `ComGuard::init_sta()`, `rfd` picker, and Regedit/MMC source openers.
- Persisted first-run baseline reconciliation (`StartupBaselineState` on `TaskManagerSettings`) atomically in `src-tauri/src/config.rs` (`AD-4`), eliminating false first-run `Новая запись` badges and pruning deleted IDs.
- Replaced stub `ToggleSystemStartup` and `ManageSystemStartup` (`Delete` / `EditArgs`) handlers in `src-tauri/src/elevated_helper.rs` with validated system-scope execution strictly inside `AD-11`'s closed allow-list and added `HelperRuntime` RPC wrappers.
- Exposed all 10 `tm_*startup*` Tauri commands in `src-tauri/src/lib.rs` (with `open_location` Explorer handoff, `ModalPickerGuard`, `IconCache` registration, and on-demand loading with zero hidden background polling) and mirrored all 10 commands in `src-tauri/src/macos/app.rs`.
- Built Architectural Obsidian `StartupWorkspace.tsx` + `ProcessConfirmModal.tsx` generalization + `TaskManagerView.tsx` wiring + `task-manager.css` styling (`SegmentedControl`, `152px`-aligned 4th column, `position: fixed` viewport-clamped folder popover, sliding-track 1-level context menu, single-layer Edit Args / Delete / `FR-13` modals, scoped OS drag-and-drop, and responsive `780×520 @ 115%` 2-line layout).

## Plan Change Log

- None; implementation matched the gated plan and `<intent-contract>` without scope changes.

## Review Triage Log

### 2026-11-25 — Review pass

verdicts: 7 findings — high 4, medium 3, low 0, false 0, maybe-false 0

| # | Severity | Verdict | Disposition | Location | Summary & Fix Applied |
| --- | --- | --- | --- | --- | --- |
| 1 | high | valid | `[patch]` | `src/components/taskmanager/TaskManagerView.tsx`, `src/components/taskmanager/StartupWorkspace.tsx` | `startupModalOpen` was omitted from `onKeyDown` deps, `StartupWorkspace` lacked unmount cleanup, and `clearTransientOverlays()` / `case 'close_modal'` never reset Startup local overlays. Added `startupModalOpen` and `startupContextMenuOpen` to `onKeyDown` deps, added unmount cleanup via refs, and added `resetOverlaySignal` + `forceResetOverlaySignal` to dismiss Startup overlays cleanly on `Escape` and window hide. |
| 2 | high | valid | `[patch]` | `src/components/taskmanager/StartupWorkspace.tsx`, `src/components/taskmanager/TaskManagerView.tsx` | Pressing `Escape` while the folder dropdown was open did not call `preventDefault()` / `stopPropagation()`, allowing `Escape` to leak into `TaskManagerView`'s global cascade. Updated capture-phase `Escape` handler in `StartupWorkspace` to prevent default and stop propagation before closing the dropdown. |
| 3 | high | valid | `[patch]` | `src/components/taskmanager/StartupWorkspace.tsx`, `src/components/taskmanager/TaskManagerView.tsx` | `StartupContextMenu` stayed invisible to `TaskManagerView`'s `hasOpenContextMenu` guard (leaving `1`/`2`/`Ctrl+Tab`/`Ctrl+L`/`Ctrl+F` active) and lacked a window-level capture `Escape` listener when focus left the menu. Added `onContextMenuStateChange` wired into `hasOpenContextMenu` + `onKeyDown` deps, and added a capture-phase window `Escape` listener inside `StartupContextMenu`. |
| 4 | high | valid | `[patch]` | `src/components/taskmanager/TaskManagerView.tsx` | `loadStartupEntries` depended on `helperVm.elevatedReady` causing a concurrent reload race against `FR-13` pending-operation retry without a generation guard, and `window-visibility(true)` + `winState.visible` fired duplicate reloads on show. Removed `helperVm.elevatedReady` from deps (reading `helperElevatedRef.current`), added monotonic `startupLoadGenRef` + `startupInFlightLoadsRef` across all loads and mutations, and unified show-time loading via `winState.visible`. |
| 5 | medium | valid | `[patch]` | `src-tauri/src/lib.rs`, `src/components/taskmanager/TaskManagerView.tsx` | `AccessDenied` while already elevated (or returned by the elevated Helper) still returned `elevation_required: true` and frontend handlers lacked `&& !isElevatedNow`, risking an infinite `FR-13` elevation modal loop on SYSTEM/TrustedInstaller entries. Updated `map_helper_err_to_startup_result` and added `map_local_startup_err(..., is_elevated)` to set `elevation_required: false` with a clear SYSTEM/TrustedInstaller message, guarded all 4 frontend handlers with `!isElevatedNow`, and added unit test `story35_map_helper_err_access_denied_does_not_loop_elevation`. |
| 6 | medium | valid | `[patch]` | `src-tauri/src/lib.rs` | `tm_clean_broken_startup_entries` dropped non-elevation deletion failures and returned misleading `ok: true` empty-cleanup messages. Tracked `failed_count` and `first_error`, extracted `summarize_clean_broken_startup_results` returning `ok: false` on pure failures and reporting partial failures, and added unit test `story35_summarize_clean_broken_startup_results_reports_failures`. |
| 7 | medium | valid | `[patch]` | `src/components/taskmanager/StartupWorkspace.tsx`, `src/styles/task-manager.css` | At `780×520` when `brokenCount === 0 && newCount === 0`, `.tm-startup-folder-popover` (`right: 0; min-width: 268px`) clipped off the left edge of `.tm-body`. Switched `.tm-startup-folder-popover` to `position: fixed; z-index: 95` positioned from `folderSplitRef` via `clampContextMenuPosition` with resize repositioning and scroll dismissal; verified zero clipping in headless Edge (`780×520 @ 115%`, `clean` preset). |

## Auto Run Result

- **Summary:** Implemented Story 3.5 (4-source Startup Manager, reversible Windows-native toggling, atomic first-run baseline + `Новая запись`/`Битая запись` badges with 1-click cleanup, `FR-13` Helper elevation + retry, Obsidian Explorer `open_location` integration, `.exe`/`.lnk` picker & scoped drag-and-drop), verified visually across desktop & narrow `780×520 @ 115%` states, completed independent review & patched all 7 verified findings, and re-verified full build + test + headless Edge suites cleanly.
- **Files changed:**
  - `src-tauri/src/config.rs` — Added `StartupBaselineState` on `TaskManagerSettings` plus atomic baseline reconciliation, acknowledge, record, and prune helpers and unit tests.
  - `src-tauri/src/locks_startup.rs` — Added 4-source Startup Manager enumeration, reversible `StartupApproved` / `ITaskService` toggling, `.lnk` create/read/edit, honest broken-target validation, `rfd` picker, source openers, Helper execution entrypoints, and Rust unit + temp-dir `.lnk` tests.
  - `src-tauri/src/elevated_helper.rs` — Replaced `ToggleSystemStartup` and `ManageSystemStartup` stubs with validated system-scope dispatch, added `HelperRuntime` RPC wrappers, and added Named Pipe validation tests.
  - `src-tauri/src/lib.rs` — Registered 10 `tm_*startup*` Tauri commands, `open_location` Explorer handoff, `ModalPickerGuard`, `IconCache` registration, elevated `AccessDenied` loop guard, broken-cleanup failure summarization, and Story 3.5 unit/invariant tests.
  - `src-tauri/src/macos/app.rs` — Added macOS compile-parity command stubs for all 10 `tm_*startup*` commands.
  - `src/lib/ipc.ts` — Added typed Startup Manager DTOs and `invoke` wrappers for all 10 `tm_*startup*` commands.
  - `src/lib/taskManagerLogic.ts` — Added pure Startup filter/sort/count/badge/impact/drop-validation helpers and browser mock presets.
  - `src/lib/taskManagerLogic.test.ts` — Added Vitest coverage for Startup filtering, sorting, badge counts, drop validation, and mock presets.
  - `src/components/taskmanager/ProcessConfirmModal.tsx` — Generalized `elevation_required` modal (`pid?: number | null`, `subjectSub?: string`) for Startup and Process/Lock system mutations.
  - `src/components/taskmanager/StartupWorkspace.tsx` — New Architectural Obsidian Startup Manager workspace with `SegmentedControl`, 4-source rows, reversible switches, `Новая запись`/`Битая запись` cleanup, fixed viewport-clamped folder popover, sliding-track context menu, and single-layer Edit Args / Delete modals.
  - `src/components/taskmanager/TaskManagerView.tsx` — Wired `StartupWorkspace`, on-demand loading with monotonic generation guard, overlay/keyboard/focus lifecycle sync, `FR-13` elevation retry, and scoped OS drag-and-drop.
  - `src/styles/task-manager.css` — Added Architectural Obsidian `.tm-startup-*` layout, responsive `@container` breakpoints, fixed folder popover, and dropzone styles.
- **Review breakdown:** Patched `7` (`high: 4, medium: 3, low: 0`), Deferred `0`, Rejected `0`.
- **Follow-up review recommended:** `true` — Live elevated Windows 11 desktop smoke verification is still recommended on the standalone `.exe` delivered at Epic 3 completion (Story 3.6) for real UAC/Helper `HKLM`/`HKLM32`/`Common Startup`/`ITaskService` mutations and the 7 patched modal/focus/race flows, since automated verification ran in Rust unit/temp-dir tests and browser preview mode.
- **Verification outcomes:**
  - `pnpm build` — passed (`tsc && vite build`, 1.91s, zero errors/warnings).
  - `pnpm test` — passed (`19/19` test files, `236/236` tests).
  - `cargo test --manifest-path src-tauri/Cargo.toml` — passed (`347 passed; 0 failed; 2 ignored`, zero crate warnings).
  - Headless Edge visual & interactive audit — verified 8 full screenshots (`1120×720` populated/filtered/ctx/edit/elevation/drag/empty + `780×520 @ 115%`) plus post-patch narrow `780×520 @ 115%` clean-state folder popover alignment (`left: 209px`, zero clipping) and `Escape` / context-menu shortcut isolation.
- **Residual risks:** Live UAC/Helper interactions on protected `SYSTEM`/`TrustedInstaller` tasks and `HKLM` keys should be smoke-tested in the packaged Story 3.6 `.exe`.

## Design Notes

- **Canonical Startup Entry IDs (Zero Arbitrary Execution in Helper):** Every entry uses a deterministic prefix parsed by `parse_startup_entry_id`: `folder:user:<file>`, `folder:system:<file>`, `reg:hkcu:<value>`, `reg:hklm:<value>`, `reg:hklm32:<value>`, `task:<full_path>`. Helper RPC (`ToggleSystemStartup`, `ManageSystemStartup`) accepts ONLY validated `folder:system:*`, `reg:hklm:*`, `reg:hklm32:*`, and `task:\*` IDs (rejecting `/`, `\`, `..`, `\0` in folder names and non-`\` or `..` task paths), keeping `AD-11` §2 strictly intact.
- **Native Windows `StartupApproved` Reversible Bitmask:** Value absent -> enabled; 12-byte `REG_BINARY` with `(bytes[0] & 1) == 0` -> enabled (`[0x02, 0..0]`); `(bytes[0] & 1) == 1` -> disabled (`[0x03, 0, 0, 0, <8-byte FILETIME>]`). Uses `KEY_WOW64_64KEY` for `HKLM\...\Run` + `StartupApproved\Run` and `StartupApproved\Run32`, and `KEY_WOW64_32KEY` for `HKLM\SOFTWARE\WOW6432Node\...\Run` so 32-bit compatibility entries are fully read, toggled, edited, and cleaned in sync with Windows Task Manager.
- **Honest Broken-Target Validation:** Expands `%ENV%` tokens, extracts the executable from quoted or unquoted command lines (handling paths with spaces cleanly by checking `.exe`/`.bat`/`.cmd`/`.vbs`/`.msc`/`.lnk`/`.ps1` prefixes), and resolves bare binary names (e.g., `ctfmon.exe`, `rundll32.exe`, `SecurityHealthSystray.exe`) via `SearchPathW` / `System32` / `PATH` so valid OS entries never falsely show `Битая запись`.

## Verification

**Commands:**
- `pnpm build` -- expected: exit 0, zero TypeScript or Vite errors/warnings
- `pnpm test` -- expected: all Vitest suites pass including expanded `taskManagerLogic.test.ts` covering Startup filtering, sorting, badges, drop validation, and mock presets
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust unit & integration tests pass including `config` baseline tests, `locks_startup` 4-source parser / `StartupApproved` bitmask / command-line parser / `.lnk` create+read+edit / broken-target tests, `elevated_helper` `ToggleSystemStartup`/`ManageSystemStartup` validation & pipe tests, and `lib` Story 3.5 invariants

**Manual checks (if no CLI):**
- Render via Vite dev server in headless Edge/Chromium and inspect PNG screenshots across: (1) `index.html?view=task_manager&mockTab=startup` (`1120×720`, all 4 sources, `Новая запись`, `Битая запись`, disabled entry, task delay, `SegmentedControl`, `Открыть папку автозагрузки`, `Добавить программу`, `Очистить битые`), (2) `SegmentedControl` filter switching (`Реестр`, `Папки`, `Планировщик`, `Система`) + topbar search filtering, (3) sliding-track `StartupContextMenu`, (4) `Изменить аргументы…` modal, (5) `mockTab=startup&mockHelper=non_admin` toggling a system entry triggering `FR-13` elevation modal, (6) `mockTab=startup&mockStartupState=drag` dropzone highlight & `mockStartupState=empty` empty state, and (7) `780×520 @ 115%` font scale confirming zero horizontal overflow, zero clipping, dark scrollbars, and zero emoji.
