---
title: 'Refactor sweep — Epic 3 Obsidian Task Manager & Helper cleanup'
type: 'refactor'
ticket: '6'
created: '2026-11-25'
status: 'built'
baseline_revision: 'a6f2e543eb289beb186b39ba762f5d7eeec56fb4'
route: 'full'
route_source: 'auto'
risk: 'low'
review: 'quick'
review_source: 'pinned'
lenses_ran:
  - 'quick'
review_loop_iteration: 0
followup_review_recommended: false
context:
  - '_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md'
  - 'AGENTS.md'
warnings: ['oversized']
deferred: []
---

<intent-contract>

## Intent

**Problem:** Across Stories 3.1–3.5, Epic 3 accumulated a production CSS cascade regression (`TaskManagerView.tsx` inside the `'view-task-manager'` manual chunk imports `shell-host.css` and `task-manager.css`, causing Rollup to emit `.tm-chassis` ahead of `fonts.css`, `tokens.css`, and `themes.css` in `dist/assets/style-*.css`), 86 strict Rust `unused-qualifications` lints across Epic 3 files (`elevated_helper.rs`, `telemetry.rs`, `locks_startup.rs`, `sensors.rs`, `win_shell.rs` Explorer restart, and Epic 3/updater sections of `lib.rs`), 3 `#[allow(clippy::too_many_arguments)]` suppressions in `elevated_helper.rs` and `telemetry.rs`, duplicated `ModalPickerGuard` + refocus picker dispatch in `lib.rs` (`tm_pick_lock_target` / `tm_pick_startup_program`), an unused `LockHolder` TypeScript import (`TS6196`) in `src/lib/taskManagerLogic.ts`, 6 duplicated inline SVG glyph components across Task Manager TSX views, 7 drifted `DESIGN.md` fallback tokens, 2 sub-AA / borderline accent text contrast rules (`.tm-inline-link` at `4.16:1` on `--bg-surface-2` and `.tm-perf-legend-v.is-primary`), and 7 orphaned Story 3.1 placeholder CSS selectors in `src/styles/task-manager.css`.

**Approach:** Execute a pure cleanup refactor sweep across Epic 3 files without adding new feature scope: restore exact `fonts.css -> tokens.css -> themes.css -> view CSS` cascade order in the production bundle, remove all 3 Epic 3 `#[allow(clippy::too_many_arguments)]` suppressions via typed input structs and eliminate all 86 Epic 3 Rust `unused-qualifications` lints plus duplicated modal-picker dispatch, remove the unused TypeScript import and consolidate duplicated Task Manager SVG glyphs into `taskManagerIcons.tsx`, align `task-manager.css` to canonical `DESIGN.md` fallback tokens, WCAG 2.2 AA contrast (`var(--accent-hover, #e56c3c)`), and zero orphaned placeholder CSS, lock every invariant in unit tests, and verify full builds, frontend/Rust test suites, live rendered UI, and standalone `prismbar.exe` packaging.

## Boundaries & Constraints

**Always:**
- Preserve every `AD-1`..`AD-15` invariant: `"resizable": false` on all 9 windows, `"dragDropEnabled": true` on `explorer`/`task_manager` and `false` on shell/overlay windows, `.device_event_filter(tauri::DeviceEventFilter::Always)`, `SW_SHOW`/`SW_HIDE` visibility lifecycle, exact `AD-10 §4` CSP, closed Elevated Helper RPC allow-list (`AD-11`), User-SID + Medium-IL SDDL Named Pipe, Self-PID/UI/Watchdog protection, zero `WinRing0` references/drivers anywhere (`AD-14`), zero-TOCTOU `PawnIO` staging, single consolidated `CollectorService`, zero hidden polling/ETW/animation (`< 0.5%` CPU), and `open_location` / `focus_process` / `inspect_lock` / `open_style_studio` handoffs (`AD-15`).
- Keep `cssCodeSplit: false` and the `.css` guard in `vite.config.ts` so `dist/assets/style-*.css` preserves exact `fonts.css -> tokens.css -> themes.css -> explorer.css -> obsidian-explorer.css -> task-manager.css` byte order and synchronous hydration.
- Keep all Epic 3 runtime behavior, IPC signatures, JSON payload schemas, and macOS parity stubs in `src-tauri/src/macos/app.rs` 100% identical.
- Preserve strict dark-only Architectural Obsidian (`DESIGN.md`, `EXPERIENCE.md`): `#0e0e11`/`#121216`/`#17171c`/`#1f1f26`/`#282831`, `>= 11px` floor, `>= 4.5:1` WCAG 2.2 AA contrast, GPU-only `transform`/`opacity` motion, custom `6px` dark scrollbars, zero emoji, and zero tutorial hints.

**Never:**
- Add new feature scope (no Epic 4 Alt+Tab / OSD / Clipboard work, no new Task Manager features or RPC methods).
- Modify `tauri.conf.json`, `Cargo.toml` dependencies, `tickets.toml`, or other epic files, or push commits to remote.
- Introduce new `#[allow(dead_code)]`, `#[allow(clippy::too_many_arguments)]`, `!important` CSS hacks, or break existing tests.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
| --- | --- | --- | --- |
| Exact CSS cascade & zero Vite warnings | `pnpm build` (`tsc && vite build`) | All JS chunks `< 500 kB`, zero Vite chunk-size warnings, and `dist/assets/style-*.css` orders `Unbounded` (`fonts.css`) < `--bg-canvas` (`tokens.css`) < `data-scrim-active` (`themes.css`) < `.fx-shell` (`explorer.css`) < `.exp-chassis` (`obsidian-explorer.css`) < `.tm-chassis` (`task-manager.css`) | Any cascade inversion or chunk warning fails contract test / build |
| Zero TS unused warnings & shared Task Manager icons | `npx tsc --noEmit --noUnusedLocals --noUnusedParameters` + SSR render of all `taskManagerIcons.tsx` glyphs | Exits `0` with zero unused locals/parameters across `src/`; every shared glyph renders valid `<svg>` with exact `aria-hidden="true"` and custom size/className props | Missing prop forwarding or unused import fails TypeScript/Vitest check |
| Clean Epic 3 Rust lints & zero `too_many_arguments` | `cargo check --all-targets`, `cargo test`, `cargo rustc --lib -- -W unused -W unreachable-code -W dead-code -W private-interfaces -W redundant-imports -W unused-qualifications` | Zero warnings in `elevated_helper.rs`, `telemetry.rs`, `locks_startup.rs`, `sensors.rs`, `network_monitor.rs`, `win_shell.rs::list_current_session_explorer_pids`, and Epic 3 / updater sections of `lib.rs`; zero `#[allow(clippy::too_many_arguments)]` in Epic 3 Rust modules | Any warning or behavior divergence fails build/tests |
| Canonical `DESIGN.md` tokens, WCAG AA & dead CSS cleanup | Audit `src/styles/task-manager.css` | Zero drifted `--accent-border`/`--accent-soft` fallbacks; `.tm-inline-link` (`>= 5.07:1` on `--bg-surface-2`) and `.tm-perf-legend-v.is-primary` (`>= 5.56:1` on `--bg-surface-1`) use `var(--accent-hover, #e56c3c)`; zero dead Story 3.1 placeholder classes; `>= 11px` floor and GPU-only transitions preserved | Contract tests in `taskManagerLogic.test.ts` fail on regression |
| Standalone executable packaging | `pnpm tauri build --no-bundle` (and bare `pnpm tauri build` diagnostic check) | Emits standalone `src-tauri/target/release/prismbar.exe` cleanly with zero compile/link errors and zero new warnings | Any compile/link error blocks completion |

</intent-contract>

## Code Map

- `src/main.tsx` (L1–15) -- Add `import './styles/task-manager.css';` right after `import './styles/obsidian-explorer.css';` so entry-chunk stylesheet emission preserves `fonts.css -> tokens.css -> themes.css -> explorer.css -> obsidian-explorer.css -> task-manager.css`.
- `src/components/taskmanager/TaskManagerView.tsx` (L1–5, L305–415) -- Remove `import '../../styles/shell-host.css';` (already loaded in entry chunk via `ShellHostFrame.tsx`) and `import '../../styles/task-manager.css';` so the `'view-task-manager'` Rollup chunk never hoists CSS ahead of base sheets; replace local `ShieldGlyph`, `GenericProcessGlyph`, and `PowerGlyph` (inside `SectionGlyph` `'startup'`) with imports from `./taskManagerIcons`.
- `src/components/taskmanager/taskManagerIcons.tsx` (new) -- Export shared geometric outline SVG glyphs consolidated from Epic 3 views: `GenericProcessGlyph`, `ShieldGlyph`, `RefreshGlyph`, `FolderGlyph`, `CopyGlyph`, `PowerGlyph` (each accepting optional `size?: number` and `className?: string` so every consumer keeps exact pixel sizing and styling).
- `src/components/taskmanager/LockInspectorWorkspace.tsx` (L41–92), `src/components/taskmanager/ProcessContextMenu.tsx` (L48–116), `src/components/taskmanager/StartupWorkspace.tsx` (L60–156) -- Replace duplicated local `FolderPickGlyph`/`FolderOpenGlyph`/`FolderGlyph`, `RefreshGlyph`, `GenericProcessGlyph`, `ShieldWarnGlyph`, `CopyGlyph`, and `PowerGlyph` declarations with shared imports from `./taskManagerIcons`.
- `src/lib/taskManagerLogic.ts` (L1–10) -- Remove unused `LockHolder` type import (`TS6196`).
- `src/styles/task-manager.css` (L712–718, L1121–1128, L1174–1185, L1343, L1432–1434, L1628, L1700, L1873–1885, L1936–1950, L2290–2295, L2341–2342, L2450–2451, L3544–3547) -- Canonicalize all 7 drifted fallback tokens (`--accent-border` `0.42`/`0.44` -> `0.36`, `--accent-soft` `0.16` -> `0.14`); upgrade `.tm-inline-link` (L1877) and `.tm-perf-legend-v.is-primary` (L1433) to `var(--accent-hover, #e56c3c)` for WCAG 2.2 AA contrast; remove the 7 unused Story 3.1 placeholder selectors (`.tm-subbar-meta`, `.tm-chart-box`, `.tm-disk-row`, `.tm-disk-head`, `.tm-source-grid` including L3545 media query selector, `.tm-source-item`, `.tm-kv-wrap`).
- `src/lib/taskManagerLogic.test.ts` -- Add Story 3.6 contract test locking `vite.config.ts` `'view-task-manager'` chunking, `src/main.tsx` exact CSS cascade order, zero `.css` imports in `src/components/taskmanager/*.tsx`, shared `taskManagerIcons.tsx` SSR output, `task-manager.css` `>= 11px` floor / canonical fallback tokens / WCAG AA `.tm-inline-link` & `.tm-perf-legend-v.is-primary` / zero layout transitions / zero dead placeholder classes, and zero `#[allow(clippy::too_many_arguments)]` across `elevated_helper.rs`, `telemetry.rs`, `sensors.rs`, `locks_startup.rs`.
- `src-tauri/src/elevated_helper.rs` (L1288–4099, L1369–1385, L1563–1575, L5978–6090) -- Introduce `pub struct HelperLlKeyEventInput` replacing the 11-parameter `#[allow(clippy::too_many_arguments)]` signature on `evaluate_helper_ll_key_event(&HelperLlKeyEventInput, &mut bool, &mut bool)`, update hook caller (L1563) and test (L5978–6090); remove all 26 `unused-qualifications` (`std::mem::size_of` -> `size_of`, `std::mem::align_of` -> `align_of`).
- `src-tauri/src/telemetry.rs` (L372–4075, L2349–2372, L2513–2533, L2605–2617, L3394–3407, L4648–4681, L4837–4869) -- Introduce `pub struct UnifiedTelemetryAssemblyInput<'a>` and `pub struct ProcessesSnapshotAssemblyInput<'a>` removing both `#[allow(clippy::too_many_arguments)]` suppressions on `build_unified_telemetry_snapshot` and `build_task_manager_processes_snapshot`, updating internal callers and unit tests; remove all 22 `unused-qualifications` (`std::ffi::c_void` -> `c_void`, `std::mem::size_of` -> `size_of`, `std::mem::align_of` -> `align_of`).
- `src-tauri/src/locks_startup.rs` (L675–1858) -- Remove all 18 `unused-qualifications` (`std::mem::size_of` -> `size_of`).
- `src-tauri/src/sensors.rs` (L799, L1263, L1318) -- Remove all 3 `unused-qualifications` (`std::mem::size_of` -> `size_of`).
- `src-tauri/src/win_shell.rs` (L2859) -- Remove `unused-qualifications` in Story 3.2's `list_current_session_explorer_pids` (`std::mem::size_of` -> `size_of`).
- `src-tauri/src/lib.rs` (L4436, L4483, L4515, L5268–5315, L5399, L5498, L5703–5722, L9386–9397) -- Extract private helper `async fn run_task_manager_modal_picker<F>(app: AppHandle, pick: F) -> Result<Option<String>, String>` deduplicating `tm_pick_lock_target` and `tm_pick_startup_program` (preserving `ModalPickerGuard::acquire` and visible `task_manager` refocus); remove all 16 Epic 3 / updater `unused-qualifications` (`NetworkSnapshot`, `TaskManagerSettingsPatch`, `HelperError`, `HelperRuntime`, `updater::*`).

## Tasks & Acceptance

**Execution:**
- [x] `src/main.tsx` & `src/components/taskmanager/TaskManagerView.tsx` -- Move `./styles/task-manager.css` into `src/main.tsx` after `./styles/obsidian-explorer.css` and remove the two `.css` imports from `TaskManagerView.tsx` -- Restores exact `fonts -> tokens -> themes -> explorer -> obsidian-explorer -> task-manager` CSS cascade order in production `dist/`.
- [x] `src/lib/taskManagerLogic.ts`, `src/components/taskmanager/taskManagerIcons.tsx`, `TaskManagerView.tsx`, `LockInspectorWorkspace.tsx`, `ProcessContextMenu.tsx`, `StartupWorkspace.tsx` -- Remove unused `LockHolder` import (`TS6196`) and consolidate duplicated SVG glyphs (`GenericProcessGlyph`, `ShieldGlyph`, `RefreshGlyph`, `FolderGlyph`, `CopyGlyph`, `PowerGlyph`) into shared `taskManagerIcons.tsx` -- Eliminates TypeScript unused-symbol lint and removes 6 duplicated inline icon definitions across Task Manager components.
- [x] `src/styles/task-manager.css` -- Canonicalize all 7 drifted `--accent-border`/`--accent-soft` fallback tokens, upgrade `.tm-inline-link` and `.tm-perf-legend-v.is-primary` to WCAG 2.2 AA `var(--accent-hover, #e56c3c)`, and delete the 7 orphaned Story 3.1 placeholder selectors -- Aligns Task Manager styles strictly with `DESIGN.md` tokens and WCAG 2.2 AA contrast.
- [x] `src-tauri/src/elevated_helper.rs`, `src-tauri/src/telemetry.rs`, `src-tauri/src/locks_startup.rs`, `src-tauri/src/sensors.rs`, `src-tauri/src/win_shell.rs`, `src-tauri/src/lib.rs` -- Replace all 3 Epic 3 `#[allow(clippy::too_many_arguments)]` with typed input structs (`HelperLlKeyEventInput`, `UnifiedTelemetryAssemblyInput`, `ProcessesSnapshotAssemblyInput`), extract `run_task_manager_modal_picker` for `tm_pick_lock_target` & `tm_pick_startup_program`, and clean all 86 Epic 3/updater `unused-qualifications` -- Eliminates compiler/lint suppressions, strict Rust lint noise, and duplicated modal-picker dispatch with zero behavioral change.
- [x] `src/lib/taskManagerLogic.test.ts` -- Add Story 3.6 regression contract tests covering CSS cascade order, `vite.config.ts` `'view-task-manager'` chunking, zero `.css` imports in `src/components/taskmanager/*.tsx`, shared `taskManagerIcons.tsx` rendering, `task-manager.css` `>= 11px`/canonical tokens/WCAG AA/zero-dead-selectors invariants, and zero `#[allow(clippy::too_many_arguments)]` in Epic 3 Rust modules -- Locks every I/O Matrix contract against regression.

**Acceptance Criteria:**
- Given the cleaned Epic 3 workspace, when running `cargo check --manifest-path src-tauri/Cargo.toml --all-targets`, `cargo test --manifest-path src-tauri/Cargo.toml`, `npx tsc --noEmit --noUnusedLocals --noUnusedParameters`, `pnpm build`, and `pnpm test`, then every command exits `0` with zero TypeScript errors, zero Vite chunk-size warnings, zero Rust compiler warnings, zero Epic 3 strict `unused-qualifications` warnings, and zero skipped tests.
- Given production `dist/` rendered offline in Chromium (`vite preview`), when inspecting `/?view=task_manager` across Processes (grouped + Details drawer + Context menu), Performance (CPU crosshair + multi-GPU + 3-tier Sensors verifying WCAG AA `.tm-inline-link` & `.tm-perf-legend-v.is-primary`), Lock Inspector, Startup Manager, `< 70%` scrim, and `780×520 @ 115%` narrow layout, then CSS cascade order is strictly `fonts -> tokens -> themes -> view CSS`, every caption is `>= 11px`, contrast meets WCAG 2.2 AA, and zero clipping, horizontal overflow, white scrollbars, emoji, or console errors appear.
- Given the verified Epic 3 workspace, when packaging standalone `PrismBar` via `pnpm tauri build --no-bundle` (and checking bare `pnpm tauri build`), then `src-tauri/target/release/prismbar.exe` compiles and links cleanly with zero errors and zero new warnings.

## Implementation Notes

- **Production CSS cascade restoration ([main.tsx](../../../../../src/main.tsx), [TaskManagerView.tsx](../../../../../src/components/taskmanager/TaskManagerView.tsx)):** Moved `./styles/task-manager.css` into `src/main.tsx` right after `./styles/obsidian-explorer.css` and removed both `.css` imports (`shell-host.css`, `task-manager.css`) from `TaskManagerView.tsx` so the `'view-task-manager'` Rollup chunk no longer hoists stylesheets ahead of base sheets. Verified exact byte order in `dist/assets/style-CymFBNjL.css`: `Unbounded (23) < --bg-canvas (2011) < data-scrim-active (117105) < .fx-shell (147003) < .exp-chassis (254567) < .tm-chassis (321795)`.
- **TypeScript unused cleanup & shared Task Manager icons ([taskManagerLogic.ts](../../../../../src/lib/taskManagerLogic.ts), [taskManagerIcons.tsx](../../../../../src/components/taskmanager/taskManagerIcons.tsx), [LockInspectorWorkspace.tsx](../../../../../src/components/taskmanager/LockInspectorWorkspace.tsx), [ProcessContextMenu.tsx](../../../../../src/components/taskmanager/ProcessContextMenu.tsx), [StartupWorkspace.tsx](../../../../../src/components/taskmanager/StartupWorkspace.tsx), [TaskManagerView.tsx](../../../../../src/components/taskmanager/TaskManagerView.tsx)):** Removed unused `LockHolder` import (`TS6196`) so `tsc --noEmit --noUnusedLocals --noUnusedParameters` passes with 0 errors; consolidated 6 duplicated SVG glyphs (`GenericProcessGlyph`, `ShieldGlyph`, `RefreshGlyph`, `FolderGlyph`, `CopyGlyph`, `PowerGlyph`) into `taskManagerIcons.tsx`.
- **Architectural Obsidian CSS alignment ([task-manager.css](../../../../../src/styles/task-manager.css)):** Canonicalized all 7 drifted fallback tokens (`--accent-border` `0.42`/`0.44` -> `0.36`, `--accent-soft` `0.16` -> `0.14`), upgraded `.tm-inline-link` (`4.16:1` -> `5.07:1` on `--bg-surface-2`) and `.tm-perf-legend-v.is-primary` (`5.56:1` on `--bg-surface-1`) to WCAG 2.2 AA `var(--accent-hover, #e56c3c)`, and removed 7 orphaned Story 3.1 placeholder selectors.
- **Epic 3 Rust lint & duplication cleanup ([elevated_helper.rs](../../../../../src-tauri/src/elevated_helper.rs), [telemetry.rs](../../../../../src-tauri/src/telemetry.rs), [locks_startup.rs](../../../../../src-tauri/src/locks_startup.rs), [sensors.rs](../../../../../src-tauri/src/sensors.rs), [win_shell.rs](../../../../../src-tauri/src/win_shell.rs), [lib.rs](../../../../../src-tauri/src/lib.rs)):** Replaced all 3 Epic 3 `#[allow(clippy::too_many_arguments)]` suppressions with `HelperLlKeyEventInput`, `UnifiedTelemetryAssemblyInput<'a>`, and `ProcessesSnapshotAssemblyInput<'a>`, extracted `run_task_manager_modal_picker` deduplicating `tm_pick_lock_target` and `tm_pick_startup_program`, and cleaned all Epic 3 / updater `unused-qualifications` (plus `SENSOR_POLL_CACHE`'s `OnceLock` and 2 test-only `unused-qualifications`), achieving 0 strict lint warnings across all Epic 3 Rust files.
- **Regression contract tests ([taskManagerLogic.test.ts](../../../../../src/lib/taskManagerLogic.test.ts)):** Locked `vite.config.ts` chunking, `main.tsx` cascade order, zero `.css` imports under `src/components/taskmanager/`, `taskManagerIcons.tsx` SSR props, `task-manager.css` `>= 11px` / canonical tokens / WCAG AA / GPU-only transitions / zero dead CSS, zero `clippy::too_many_arguments` across Epic 3 Rust modules, and `run_task_manager_modal_picker` deduplication.

## Plan Change Log

## Review Triage Log

### 2026-11-25 — Review pass
- verdicts: 2 findings — high 0, medium 0, low 2, false 0, maybe-false 0
- findings:
  - `[low]` `[patch]` `src-tauri/src/locks_startup.rs:4622-4623` Two test-only `unused-qualifications` warnings (`std::time::SystemTime::now()` and `std::time::UNIX_EPOCH`) remained in `live_windows_file_lock_scan_detects_open_temp_file_and_supports_cancel` under `--profile test` despite `SystemTime`/`UNIX_EPOCH` already being imported at line 36 via `use super::*;` — Verified via `cargo rustc --lib --profile test -- -W unused-qualifications`; re-engaged step-03 implementer to replace them with `SystemTime::now()` and `UNIX_EPOCH`, reducing Epic 3 test-profile strict warnings to 0.
  - `[low]` `[patch]` `src-tauri/src/lib.rs:12812,12821,12829` Three Story 3.5 test-only `unused-qualifications` warnings (`elevated_helper::HelperError::AccessDenied`, `HelperUnavailable`, `VersionMismatch`) remained in `story35_map_helper_err_access_denied_does_not_loop_elevation` under `--profile test` despite `HelperError` being imported at line 79 via `use super::*;` — Verified via `cargo rustc --lib --profile test -- -W unused-qualifications`; re-engaged step-03 implementer to drop the redundant `elevated_helper::` prefixes, reducing Epic 3 test-profile strict warnings to 0.

## Auto Run Result

- **Summary:** Completed Story 3.6 (`Refactor sweep — Epic 3 Obsidian Task Manager & Helper cleanup`) with zero added feature scope: restored exact `fonts.css -> tokens.css -> themes.css -> explorer.css -> obsidian-explorer.css -> task-manager.css` production CSS cascade order after Story 3.3's `'view-task-manager'` split, removed all 3 Epic 3 `#[allow(clippy::too_many_arguments)]` suppressions via typed input structs (`HelperLlKeyEventInput`, `UnifiedTelemetryAssemblyInput`, `ProcessesSnapshotAssemblyInput`), eliminated all strict Rust `unused-qualifications` across both `lib` and `test` profiles for Epic 3 modules, deduplicated `tm_pick_lock_target` and `tm_pick_startup_program` via `run_task_manager_modal_picker`, removed the unused `LockHolder` TypeScript import (`TS6196`), consolidated 6 duplicated SVG glyphs into `taskManagerIcons.tsx`, canonicalized 7 drifted `DESIGN.md` CSS fallback tokens, upgraded `.tm-inline-link` and `.tm-perf-legend-v.is-primary` to WCAG 2.2 AA `var(--accent-hover, #e56c3c)`, deleted 7 orphaned Story 3.1 placeholder CSS rules, locked every invariant in Vitest contract tests, and packaged standalone `prismbar.exe` cleanly at Epic 3 completion.
- **Files Changed:**
  - [src/main.tsx](../../../../../src/main.tsx) — Imported `./styles/task-manager.css` right after `./styles/obsidian-explorer.css` to lock production stylesheet cascade order.
  - [src/components/taskmanager/TaskManagerView.tsx](../../../../../src/components/taskmanager/TaskManagerView.tsx) — Removed direct `.css` imports (`shell-host.css`, `task-manager.css`) from the split `'view-task-manager'` chunk and switched local `ShieldGlyph`, `GenericProcessGlyph`, and `PowerGlyph` to `taskManagerIcons.tsx`.
  - [src/components/taskmanager/taskManagerIcons.tsx](../../../../../src/components/taskmanager/taskManagerIcons.tsx) (new) — Consolidated shared geometric outline SVG glyphs (`GenericProcessGlyph`, `ShieldGlyph`, `RefreshGlyph`, `FolderGlyph`, `CopyGlyph`, `PowerGlyph`) supporting optional `size` and `className`.
  - [src/components/taskmanager/LockInspectorWorkspace.tsx](../../../../../src/components/taskmanager/LockInspectorWorkspace.tsx), [ProcessContextMenu.tsx](../../../../../src/components/taskmanager/ProcessContextMenu.tsx), [StartupWorkspace.tsx](../../../../../src/components/taskmanager/StartupWorkspace.tsx) — Replaced duplicated local SVG glyph declarations with imports from `./taskManagerIcons`.
  - [src/lib/taskManagerLogic.ts](../../../../../src/lib/taskManagerLogic.ts) — Removed unused `LockHolder` type import (`TS6196`).
  - [src/styles/task-manager.css](../../../../../src/styles/task-manager.css) — Canonicalized 7 drifted `--accent-border`/`--accent-soft` fallback tokens, upgraded `.tm-inline-link` and `.tm-perf-legend-v.is-primary` to WCAG 2.2 AA `var(--accent-hover, #e56c3c)`, and removed 7 orphaned Story 3.1 placeholder selectors.
  - [src/lib/taskManagerLogic.test.ts](../../../../../src/lib/taskManagerLogic.test.ts) — Added Story 3.6 regression contract tests covering Vite chunking, CSS cascade order, zero `.css` imports under `src/components/taskmanager/`, shared `taskManagerIcons.tsx` SSR props, `task-manager.css` `>= 11px` / canonical tokens / WCAG AA / GPU-only transitions / zero dead CSS, zero `clippy::too_many_arguments` in Epic 3 Rust files, and `run_task_manager_modal_picker` deduplication.
  - [src-tauri/src/elevated_helper.rs](../../../../../src-tauri/src/elevated_helper.rs) — Introduced `HelperLlKeyEventInput` removing `#[allow(clippy::too_many_arguments)]` on `evaluate_helper_ll_key_event` and removed 28 `unused-qualifications` (26 lib + 2 test).
  - [src-tauri/src/telemetry.rs](../../../../../src-tauri/src/telemetry.rs) — Introduced `UnifiedTelemetryAssemblyInput<'a>` and `ProcessesSnapshotAssemblyInput<'a>` removing both `#[allow(clippy::too_many_arguments)]` suppressions and removed 22 `unused-qualifications`.
  - [src-tauri/src/locks_startup.rs](../../../../../src-tauri/src/locks_startup.rs) — Removed 20 `unused-qualifications` (18 lib + 2 test).
  - [src-tauri/src/sensors.rs](../../../../../src-tauri/src/sensors.rs) — Removed 3 `unused-qualifications`.
  - [src-tauri/src/win_shell.rs](../../../../../src-tauri/src/win_shell.rs) — Removed 1 `unused-qualifications` in `list_current_session_explorer_pids`.
  - [src-tauri/src/lib.rs](../../../../../src-tauri/src/lib.rs) — Extracted `run_task_manager_modal_picker` deduplicating `tm_pick_lock_target` and `tm_pick_startup_program` and removed 21 Epic 3 / updater `unused-qualifications` (18 lib + 3 test).
- **Review Findings Breakdown:** `quick` lens reported **2 findings** (`high: 0, medium: 0, low: 2, false: 0, maybe-false: 0`); **2 patched** (`low: 2` — test-only `unused-qualifications` in `locks_startup.rs:4622-4623` and `lib.rs:12812,12821,12829`), 0 deferred, 0 rejected.
- **Follow-up Review Recommendation:** `false` (first-pass patched counts by verdict: `high: 0, medium: 0, low: 2`).
- **Verification Performed:**
  - `npx tsc --noEmit --noUnusedLocals --noUnusedParameters`: **PASSED** (exit `0`, 0 unused locals/parameters across `src/`).
  - `pnpm build` (`tsc && vite build`): **PASSED** (exit `0`, 0 TS errors, **0 Vite chunk-size warnings**; `view-task-manager` `155.73 kB`, `view-explorer` `204.68 kB`, `vendor-react` `243.43 kB`, `app-logic` `351.03 kB`, `index` `397.05 kB`, `vendor-pdfjs` `450.95 kB`; single `dist/assets/style-CymFBNjL.css` `382.10 kB` verified in exact byte order `Unbounded (23) < --bg-canvas (2011) < data-scrim-active (117105) < .fx-shell (147003) < .exp-chassis (254567) < .tm-chassis (321795)`).
  - `pnpm test` (`vitest run`): **PASSED** (`19/19` files, `240/240` tests, 0 failures, 0 skips).
  - `cargo check --manifest-path src-tauri/Cargo.toml --all-targets`: **PASSED** (exit `0`, 0 Rust compiler warnings).
  - Strict `cargo rustc --lib` and `cargo rustc --lib --profile test` (`-W unused -W unreachable-code -W dead-code -W private-interfaces -W redundant-imports -W unused-qualifications`): **0 warnings** across all Epic 3 modules (`elevated_helper.rs`, `telemetry.rs`, `locks_startup.rs`, `sensors.rs`, `network_monitor.rs`, `win_shell.rs::list_current_session_explorer_pids`, and Epic 3 / updater sections of `lib.rs`).
  - `cargo test --manifest-path src-tauri/Cargo.toml`: **PASSED** (`347 passed; 0 failed; 2 ignored` pre-existing hardware diag tests, 0 new warnings).
  - `pnpm tauri build --no-bundle`: **PASSED** (exit `0`, emitted standalone `src-tauri/target/release/prismbar.exe`, `26,906,624` bytes, 0 Rust code warnings; diagnostic bare `pnpm tauri build` also built `prismbar.exe`, MSI, and NSIS bundles cleanly before exiting strictly on missing local `TAURI_SIGNING_PRIVATE_KEY` for `.sig` updater signing per pre-existing CI config).
  - Live headless Chromium visual & PNG screenshot verification against production `dist/` (`1120×720` and `780×520 @ 115%`): inspected 7 PNG captures across Processes + Details drawer, Processes sliding-track Context menu, Performance CPU + 3-tier Sensors (confirming WCAG AA `rgb(229, 108, 60)` on `.tm-inline-link` & `.tm-perf-legend-v.is-primary`), Performance multi-GPU + HWiNFO, Lock Inspector, Startup Manager, `< 70%` scrim (`0.76` opacity), and narrow `780×520 @ 115%` (`0px` overflow, Disk & Net folded, `>= 11px` floor, custom 6px dark scrollbars, zero emoji, zero `WinRing0`, zero console errors).
- **Residual Risks:**
  - Local bare `pnpm tauri build` requires `TAURI_SIGNING_PRIVATE_KEY` for `.sig` updater signing (CI-injected); local standalone executable packaging uses `pnpm tauri build --no-bundle` (pre-existing from Stories 1.5 / 2.6).
  - Live interactive Windows 11 desktop UAT of the freshly packaged `src-tauri/target/release/prismbar.exe` (one-time UAC `\PrismBar\ElevatedHelper` logon task registration, elevated `Ctrl+Shift+Esc` over fullscreen games, live `"PrismBarEtwNet"` kernel trace, real `PawnIO` Tier 3 install/uninstall, `SeDebugPrivilege` handle inspection, and `HKLM`/`ITaskService` Startup toggles) remains ready for user smoke testing alongside Epic 4's final end-to-end release sweep.

## Verification

**Commands:**
- `npx tsc --noEmit --noUnusedLocals --noUnusedParameters` -- expected: exit 0 with zero unused locals/parameters
- `pnpm build` -- expected: exit 0 (`tsc && vite build`), zero Vite `> 500 kB` chunk warnings, and `dist/assets/style-*.css` preserves exact `Unbounded < --bg-canvas < data-scrim-active < .fx-shell < .exp-chassis < .tm-chassis` byte order
- `pnpm test` -- expected: all Vitest suites pass with 0 failures and 0 skips
- `cargo check --manifest-path src-tauri/Cargo.toml --all-targets` -- expected: exit 0 with zero Rust compiler warnings
- `cargo rustc --manifest-path src-tauri/Cargo.toml --lib -- -W unused -W unreachable-code -W dead-code -W private-interfaces -W redundant-imports -W unused-qualifications` -- expected: 0 warnings in `elevated_helper.rs`, `telemetry.rs`, `locks_startup.rs`, `sensors.rs`, `network_monitor.rs`, `win_shell.rs:2859`, and Epic 3 / updater sections of `lib.rs`
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust tests pass with 0 failures and 0 new warnings
- `pnpm tauri build --no-bundle` (plus bare `pnpm tauri build` diagnostic check) -- expected: emits standalone `src-tauri/target/release/prismbar.exe` cleanly with zero compile/link errors and zero new warnings

**Manual checks (if no CLI):**
- Live Chromium visual & DOM verification of built `dist/` (`vite preview`) inspecting `/?view=task_manager` across Processes (`1120×720` grouped + Details drawer + Context menu), Performance (`1120×720` CPU crosshair + Sensors checking WCAG AA `rgb(229, 108, 60)` on `.tm-inline-link` & `.tm-perf-legend-v.is-primary`), Lock Inspector (`1120×720`), Startup Manager (`1120×720`), `< 70%` scrim, and `780×520 @ 115%` narrow width — confirming exact CSS cascade, zero clipping, zero horizontal overflow, dark scrollbars, zero emoji, zero `WinRing0`, and zero console errors.
