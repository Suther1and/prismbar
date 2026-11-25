---
title: 'Refactor sweep — Epic 2 Obsidian Explorer cleanup'
type: 'refactor'
ticket: '6'
created: '2026-11-25'
status: 'built'
baseline_revision: '6bf5059154a64166e3ab2094478d891225aa5fd9'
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

**Problem:** Across Stories 2.1–2.5, Epic 2 accumulated a Vite `> 500 kB` production chunk-size warning (`dist/assets/index-*.js` grew to `612.01 kB`), 5 repeated STA main-thread dispatch blocks and 3 `tauri::WebviewWindow` unnecessary-qualification lints in `src-tauri/src/lib.rs`, 3 `#[allow(clippy::too_many_arguments)]` suppressions, 13 unnecessary-qualification lints, and duplicated speed/ETA calculations in `src-tauri/src/file_explorer.rs`, 4 copy-pasted file-category icon switches and 4 divergent Russian item-count/folder-size formatters across Explorer UI components (plus stale Story 2.2 comments in `FileInspector.tsx`), drifted CSS token fallbacks, `!important` drop-target rules, and sub-AA accent back-link contrast (`3.67:1`) in `src/styles/obsidian-explorer.css`, plus 4 sub-`11px` font sizes and disabled ink (`var(--t4)`) on breadcrumb separators in shared `src/styles/explorer.css`.

**Approach:** Execute a pure cleanup refactor sweep across Epic 2 files without adding feature scope: eliminate Vite's `> 500 kB` chunk-size warning while preserving exact `fonts.css -> tokens.css -> themes.css -> view CSS` cascade order, deduplicate Rust STA main-thread IPC dispatch and transfer/ZIP job parameter/speed helpers while eliminating compiler/lint suppressions, consolidate shared Explorer file-icon and Russian count/folder-size helpers, align `obsidian-explorer.css` and `explorer.css` to canonical `DESIGN.md` tokens, WCAG AA contrast, and `>= 11px` typography floor, and verify all builds, Rust/Vitest suites, live rendered UI across Epic 2 states, and standalone `prismbar.exe` packaging.

## Boundaries & Constraints

**Always:**
- Preserve every `AD-1`..`AD-15` invariant: `"resizable": false` on all 9 windows, `"dragDropEnabled": true` on `explorer`/`task_manager` and `false` on shell/overlay windows, `.device_event_filter(tauri::DeviceEventFilter::Always)`, `SW_SHOW`/`SW_HIDE` visibility lifecycle, exact `AD-10 §4` CSP in `tauri.conf.json`, token-gated `prismql` Range streaming (`<= 2 MiB` chunks), non-locking `WIN_FILE_SHARE_ALL`, confirmed-only `fs_delete_permanent`, Pointer-Event intra-window DnD (zero HTML5 `draggable="true"`), and `StartFileExplorer` IPC backward compatibility.
- Keep `cssCodeSplit: false` and `if (normalized.endsWith('.css')) return undefined;` in `vite.config.ts` so `dist/assets/style-*.css` preserves exact `fonts.css -> tokens.css -> themes.css -> view CSS` order and synchronous hydration (no `React.lazy` breaking SSR tests).
- Keep all Epic 2 runtime behavior identical: `ModalPickerGuard` stays acquired on `fs_open_with_dialog` and `fs_show_native_context_menu` and omitted on modeless `fs_open_native_properties`, `fs_start_outbound_drag`, and `fs_invoke_shell_verb`; `TransferProgressEvent` payloads, error strings, and macOS parity stay intact.
- Preserve strict dark-only Architectural Obsidian (`DESIGN.md`, `EXPERIENCE.md`): `#0e0e11`/`#121216`/`#17171c`/`#1f1f26`/`#282831`, `>= 11px` floor, `>= 4.5:1` WCAG AA text contrast, custom `6px` dark scrollbars, zero `translateY(-` in `obsidian-explorer.css`, zero emoji, zero tutorial hints, and zero Story 3.4 Lock Inspector placeholders (`Кто держит файл?`).

**Never:**
- Add new feature scope (no Epic 3 Task Manager / Elevated Helper / Lock Inspector / Startup Manager work, no Epic 4 Alt+Tab / OSD / Clipboard work).
- Modify `tauri.conf.json` CSP/window flags, `Cargo.toml` dependencies, ticket tree TOML/epic files, or push commits to remote.
- Introduce new `#[allow(dead_code)]`, `#[allow(clippy::too_many_arguments)]`, `!important` CSS hacks, or dynamic CSS class removals (keep dynamic `.exp-ql-tok-*` classes intact).

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Zero Vite chunk warnings & preserved CSS cascade | `pnpm build` (`tsc && vite build`) | All JS chunks `< 500 kB` (`view-explorer` split cleanly out of `index`, `vendor-pdfjs` lazy), zero Vite chunk-size warnings, single `dist/assets/style-*.css` preserves `fonts.css -> tokens.css -> themes.css -> view CSS` order | Build warning or CSS order inversion fails contract test |
| Clean Rust compile & deduplicated STA/transfer helpers | `cargo check --all-targets`, `cargo test`, `cargo rustc --lib -- -W unused -W unreachable-code -W dead-code -W private-interfaces -W redundant-imports -W unused-qualifications` | Zero warnings in `file_explorer.rs` and Explorer commands in `lib.rs`; zero `#[allow(clippy::too_many_arguments)]` in `file_explorer.rs`; `compute_transfer_speed_eta` matches transfer/ZIP progress behavior across zero/tiny/normal durations | Any Rust warning or test failure blocks completion |
| Unified Russian count/folder-size & file-icon helpers | `formatRussianCount` / `formatItemCountRu` / `formatObjectCountRu` / `formatFolderSizeLabel` on `0, 1, 2, 4, 5, 11, 14, 21, 22, 25, 111, truncated=true/false` and `renderFileCategoryIcon` across all 9 categories | Identical Russian pluralization across `FileInspector`, `QuickLookModal`, `PropertiesModal`, and `ExplorerView`, plus one shared icon renderer across all 4 Explorer components | NaN/negative inputs sanitize safely to non-negative integer counts |
| Canonical `DESIGN.md` CSS tokens, AA contrast & `>= 11px` floor | Audit `src/styles/obsidian-explorer.css` and `src/styles/explorer.css` | Zero drifted token fallbacks vs `DESIGN.md`; `.exp-ctx-subhead-back` uses `var(--accent-hover, #e56c3c)` (`>= 4.5:1` AA on `--bg-elevated`); zero `!important` on drop-target rules; `explorer.css` has zero sub-`11px` fonts and uses `var(--t3)` on `.fx-crumb-sep` | Contract tests in `explorerSessionLogic.test.ts` & `fileExplorerLogic.test.ts` fail on regression |
| Standalone executable packaging | `pnpm tauri build --no-bundle` (and `pnpm tauri build` diagnostic check) | Emits standalone `src-tauri/target/release/prismbar.exe` cleanly with zero compile/link errors and zero new warnings | Any build/compile error blocks completion |

</intent-contract>

## Code Map

- `vite.config.ts` (L21–46) -- Add `if (normalized.includes('/src/components/explorer/')) return 'view-explorer';` after the `.css` guard inside `manualChunks`, keeping `cssCodeSplit: false` and `vendor-pdfjs` / `vendor-react` / `app-logic` intact so every JS chunk stays `< 500 kB`.
- `src-tauri/src/lib.rs` (L6771–6918) -- Extract private `async fn run_on_sta_main_thread<T, F>(app: &AppHandle, modal_guard: bool, interrupted_msg: &'static str, work: F) -> Result<T, String>` (using `ModalPickerGuard::acquire(&st.coordinator)` iff `modal_guard`); refactor `fs_open_native_properties`, `fs_start_outbound_drag`, `fs_open_with_dialog`, `fs_invoke_shell_verb`, and `fs_show_native_context_menu` to use it; simplify `window: tauri::WebviewWindow` to `window: WebviewWindow` (L6858, L6878, L6903).
- `src-tauri/src/file_explorer.rs` (L1437–2082, L5855–5935, L7870–8365, L9443–10344) -- Replace the 3 `#[allow(clippy::too_many_arguments)]` on `run_transfer_job` (L5855), `run_zip_compress_job` (L7882), and `run_zip_extract_job` (L8256) with private structs `TransferJobParams`, `ZipCompressJobParams`, and `ZipExtractJobParams`; extract private pure helper `compute_transfer_speed_eta(transferred, total_bytes, active_dur)` shared by all 3 jobs (plus a unit test in `mod tests`); clean all 13 `unused-qualifications` (`std::mem::size_of` -> `size_of`, `std::thread::sleep` -> `thread::sleep`).
- `src/lib/fileExplorerLogic.ts` & `src/lib/fileExplorerLogic.test.ts` -- Export `formatRussianCount`, `formatItemCountRu`, `formatObjectCountRu`, and `formatFolderSizeLabel` (`{ sizeBytes, itemCount, truncated }` structural shape); add Vitest unit tests covering pluralization edge cases (`0, 1, 2, 4, 5, 11, 14, 21, 22, 111`, truncated/non-truncated) plus `explorer.css` `>= 11px` floor & `var(--t3)` separator assertions.
- `src/components/explorer/explorerIcons.tsx` (new) -- Export shared `renderFileCategoryIcon(category: string, isDir: boolean, className?: string): React.ReactNode` consolidating the 4 identical icon switches.
- `src/components/explorer/ExplorerView.tsx`, `FileInspector.tsx`, `MillerColumnsView.tsx`, `QuickLookModal.tsx`, `PropertiesModal.tsx` -- Replace duplicated icon switches with `renderFileCategoryIcon`, replace duplicated Russian count/folder-size helpers (`formatCountRu`, `formatItemCountShort`, `formatFolderSizeLabel`, and `PropertiesModal.tsx:178` inline `элем.`) with shared `fileExplorerLogic.ts` helpers, clean unused icon imports, and update stale Story 2.2 comments in `FileInspector.tsx:44–47`.
- `src/styles/obsidian-explorer.css` & `src/styles/explorer.css` -- Canonicalize drifted `DESIGN.md` fallback tokens (`--border-hairline` `0.075`, `--border-strong` `0.155`, `--accent-soft` `0.14`, `--accent-border` `0.36`, `--accent-focus` `0.64`, `--bg-elevated` `0.97`, `--bg-surface-2` `#1f1f26`, `--radius-xs` `6px`, `--radius-sm` `8px`, `--k-ease-out` `cubic-bezier(0.23, 1, 0.32, 1)`), upgrade `.exp-ctx-subhead-back` (L3148) to `var(--accent-hover, #e56c3c)` for WCAG AA `>= 4.5:1`, replace `!important` on drop-target rules (L2346–2355) with `.exp-chassis`-scoped specificity, and in `explorer.css` raise lines 586/703/741/766 to `11px` and change `.fx-crumb-sep` (L210) from `var(--t4)` to `var(--t3)`.
- `src/lib/explorerSessionLogic.test.ts` -- Lock `vite.config.ts` `'view-explorer'` chunk rule, `obsidian-explorer.css` `>= 11px` floor, canonical fallback tokens, zero `!important` on drop targets, and WCAG AA `.exp-ctx-subhead-back`.

## Tasks & Acceptance

**Execution:**
- [x] `vite.config.ts` -- Split `src/components/explorer/` into `'view-explorer'` inside `manualChunks` while preserving `cssCodeSplit: false` and the `.css` guard -- Eliminates Vite's `> 500 kB` chunk-size warning without altering CSS cascade order or synchronous hydration.
- [x] `src-tauri/src/lib.rs` -- Extract private `run_on_sta_main_thread` helper for the 5 Explorer STA commands and simplify `tauri::WebviewWindow` to `WebviewWindow` -- Removes repeated `oneshot`/`run_on_main_thread`/`ModalPickerGuard` boilerplate and all 3 Explorer unnecessary-qualification lints.
- [x] `src-tauri/src/file_explorer.rs` -- Introduce `TransferJobParams`, `ZipCompressJobParams`, `ZipExtractJobParams` removing all 3 `#[allow(clippy::too_many_arguments)]`, extract shared `compute_transfer_speed_eta` with unit tests, and clean all 13 `unused-qualifications` (`size_of`, `thread::sleep`) -- Eliminates lint suppressions, compiler noise, and duplicated transfer math with zero behavior change.
- [x] `src/lib/fileExplorerLogic.ts`, `src/components/explorer/explorerIcons.tsx`, `src/components/explorer/ExplorerView.tsx`, `FileInspector.tsx`, `MillerColumnsView.tsx`, `QuickLookModal.tsx`, `PropertiesModal.tsx` -- Consolidate shared Russian count/folder-size formatters and `renderFileCategoryIcon`, remove dead imports/duplicates, and update stale `FileInspector.tsx` Story 2.2 comments -- Single source of truth for Explorer formatting and category icons across all 5 components.
- [x] `src/styles/obsidian-explorer.css`, `src/styles/explorer.css` -- Canonicalize drifted `DESIGN.md` fallback tokens, upgrade `.exp-ctx-subhead-back` to WCAG AA `var(--accent-hover, #e56c3c)`, replace drop-target `!important` with clean `.exp-chassis` specificity, and fix `explorer.css` `11px` floor and `.fx-crumb-sep` contrast -- Enforces full Architectural Obsidian CSS hygiene across both standalone and Start file explorers.
- [x] `src/lib/fileExplorerLogic.test.ts`, `src/lib/explorerSessionLogic.test.ts` -- Add unit tests for `formatRussianCount`/`formatItemCountRu`/`formatObjectCountRu`/`formatFolderSizeLabel`, `explorer.css` `>= 11px`/`var(--t3)` invariants, `vite.config.ts` `'view-explorer'` chunking, and `obsidian-explorer.css` token/contrast/specificity invariants -- Locks down every Story 2.6 I/O Matrix contract against regressions.

**Acceptance Criteria:**
- Given the cleaned Epic 2 workspace, when running `cargo check --manifest-path src-tauri/Cargo.toml --all-targets`, `cargo test --manifest-path src-tauri/Cargo.toml`, `pnpm build`, and `pnpm test`, then every command exits `0` with zero TypeScript errors, zero Vite chunk-size warnings, zero Rust compiler warnings, and zero skipped tests.
- Given production `dist/` rendered offline in Chromium (`vite preview`), when inspecting `/?view=explorer` across List, Grid, Miller Columns, `F3` Dual-Pane (`1000×720`), File Inspector (SHA-256 + folder size), 1-level Context Menu + in-place `← Назад` sub-panel, QuickLook (Code/Image/PDF/Audio/Folder/Binary), Properties modal, Empty Folder, `< 70%` scrim, and `780×520` minimum width (plus `/?view=start` Files space), then all chunks load cleanly under strict local CSP, CSS cascade stays exact, every readable caption is `>= 11px`, `.exp-ctx-subhead-back` meets WCAG AA, and zero clipping/white-scrollbar/console errors appear.
- Given the verified Epic 2 workspace, when running standalone release packaging (`pnpm tauri build --no-bundle`, plus verifying bare `pnpm tauri build`), then `src-tauri/target/release/prismbar.exe` builds cleanly with zero errors and zero new warnings.

## Implementation Notes

- **Vite chunk split + CSS cascade safeguard ([vite.config.ts](../../../../../vite.config.ts), [main.tsx](../../../../../src/main.tsx), [ExplorerView.tsx](../../../../../src/components/explorer/ExplorerView.tsx)):** Moving `src/components/explorer/` into `'view-explorer'` initially caused Rollup to emit Explorer stylesheets imported by `ExplorerView.tsx` ahead of entry `fonts.css -> tokens.css -> themes.css`. Removed those 3 CSS imports from `ExplorerView.tsx` (`shell-host.css` and `style-studio.css` already live in entry chunk via `ShellHostFrame.tsx` / `StyleStudio.tsx`) and imported `./styles/obsidian-explorer.css` directly in `src/main.tsx` after `ExplorerView`, restoring exact byte order in `dist/assets/style-DTonjlSR.css` (`Unbounded`: 23 < `--bg-canvas`: 2011 < `data-scrim-active`: 117063 < `.fx-shell`: 146961 < `.exp-chassis`: 254525) and eliminating Vite's `> 500 kB` chunk warning (`index`: `403.50 kB`, `view-explorer`: `204.34 kB`).
- **Rust STA & transfer deduplication ([lib.rs](../../../../../src-tauri/src/lib.rs), [file_explorer.rs](../../../../../src-tauri/src/file_explorer.rs)):** Extracted `run_on_sta_main_thread` across all 5 Explorer STA commands (preserving exact `ModalPickerGuard` acquisition on `fs_open_with_dialog` & `fs_show_native_context_menu` and modeless execution on the other 3), simplified 3 `tauri::WebviewWindow` annotations, replaced all 3 `#[allow(clippy::too_many_arguments)]` in `file_explorer.rs` with `TransferJobParams` / `ZipCompressJobParams` / `ZipExtractJobParams`, extracted shared `compute_transfer_speed_eta` with unit test `story26_compute_transfer_speed_eta_handles_zero_tiny_normal_and_done`, and cleaned all 13+1 `unused-qualifications`.
- **Unified Explorer icons, formatters & CSS hygiene ([fileExplorerLogic.ts](../../../../../src/lib/fileExplorerLogic.ts), [explorerIcons.tsx](../../../../../src/components/explorer/explorerIcons.tsx), [obsidian-explorer.css](../../../../../src/styles/obsidian-explorer.css), [explorer.css](../../../../../src/styles/explorer.css)):** Consolidated 4 duplicated category-icon switches and 4 divergent Russian count/folder-size formatters (including `PropertiesModal.tsx`'s inline `элем.`), updated stale Story 2.2 comments in `FileInspector.tsx`, canonicalized all drifted `DESIGN.md` fallback tokens, upgraded `.exp-ctx-subhead-back` to `var(--accent-hover, #e56c3c)` (`5.51:1` WCAG AA on `--bg-elevated`), replaced drop-target `!important` rules with `.exp-chassis`-scoped selectors, and enforced `>= 11px` floor + `var(--t3)` breadcrumb separator in `explorer.css`.

## Plan Change Log

## Review Triage Log

### 2026-11-25 — Review pass
- verdicts: 0 findings — high 0, medium 0, low 0, false 0, maybe-false 0
- findings:
  - None — independent `quick` review inspected the full diff against the plan, `architecture-task-manager.md`, `DESIGN.md`, `EXPERIENCE.md`, and `AGENTS.md` and reported zero unmet acceptance criteria, broken rules, or bugs.

## Auto Run Result

- **Summary:** Completed Story 2.6 (`Refactor sweep — Epic 2 Obsidian Explorer cleanup`) with zero added feature scope, resolving Vite's `> 500 kB` chunk-size warning while preserving exact CSS cascade order, deduplicating Rust STA main-thread IPC dispatch and transfer/ZIP job parameter & speed/ETA helpers while eliminating lint suppressions and `unused-qualifications` across Explorer Rust code, unifying Explorer file-category icon rendering and Russian count/folder-size formatters across all 5 components, aligning `obsidian-explorer.css` and `explorer.css` to canonical `DESIGN.md` tokens, WCAG AA contrast, and `>= 11px` floor, and verifying standalone `prismbar.exe` packaging at Epic 2 completion.
- **Files Changed:**
  - [vite.config.ts](../../../../../vite.config.ts) — Added `'view-explorer'` chunk rule for `src/components/explorer/` preserving `cssCodeSplit: false` and the `.css` guard.
  - [src/main.tsx](../../../../../src/main.tsx) — Imported `./styles/obsidian-explorer.css` after `ExplorerView` so entry-chunk stylesheet ordering preserves `fonts -> tokens -> themes -> explorer.css -> obsidian-explorer.css`.
  - [src-tauri/src/lib.rs](../../../../../src-tauri/src/lib.rs) — Extracted private `run_on_sta_main_thread` helper for all 5 Explorer STA commands and simplified 3 `tauri::WebviewWindow` annotations to `WebviewWindow`.
  - [src-tauri/src/file_explorer.rs](../../../../../src-tauri/src/file_explorer.rs) — Introduced `TransferJobParams`/`ZipCompressJobParams`/`ZipExtractJobParams` removing all 3 `#[allow(clippy::too_many_arguments)]`, extracted shared `compute_transfer_speed_eta` with unit test coverage, and cleaned all `unused-qualifications`.
  - [src/lib/fileExplorerLogic.ts](../../../../../src/lib/fileExplorerLogic.ts) & [src/lib/fileExplorerLogic.test.ts](../../../../../src/lib/fileExplorerLogic.test.ts) — Added `FolderSizeSummary`, `formatRussianCount`, `formatItemCountRu`, `formatObjectCountRu`, `formatFolderSizeLabel`, pluralization/edge-case tests, and `explorer.css` `>= 11px`/`var(--t3)` contract tests.
  - [src/components/explorer/explorerIcons.tsx](../../../../../src/components/explorer/explorerIcons.tsx) (new) — Shared `renderFileCategoryIcon` helper replacing 4 copy-pasted icon switches.
  - [src/components/explorer/ExplorerView.tsx](../../../../../src/components/explorer/ExplorerView.tsx), [FileInspector.tsx](../../../../../src/components/explorer/FileInspector.tsx), [MillerColumnsView.tsx](../../../../../src/components/explorer/MillerColumnsView.tsx), [QuickLookModal.tsx](../../../../../src/components/explorer/QuickLookModal.tsx), [PropertiesModal.tsx](../../../../../src/components/explorer/PropertiesModal.tsx) — Switched to shared `renderFileCategoryIcon` and `formatObjectCountRu`/`formatItemCountRu`/`formatFolderSizeLabel`, removed unused imports/CSS imports, and updated stale Story 2.2 comments in `FileInspector.tsx`.
  - [src/styles/obsidian-explorer.css](../../../../../src/styles/obsidian-explorer.css) & [src/styles/explorer.css](../../../../../src/styles/explorer.css) — Canonicalized drifted `DESIGN.md` fallback tokens, upgraded `.exp-ctx-subhead-back` to WCAG AA `var(--accent-hover, #e56c3c)`, replaced drop-target `!important` with `.exp-chassis` specificity, and enforced `>= 11px` + `var(--t3)` separator in `explorer.css`.
  - [src/lib/explorerSessionLogic.test.ts](../../../../../src/lib/explorerSessionLogic.test.ts) — Locked `vite.config.ts` `'view-explorer'` chunking, `main.tsx` CSS cascade, `renderFileCategoryIcon` across all 9 categories, and `obsidian-explorer.css` `>= 11px` / canonical token / AA / specificity invariants.
- **Review Findings Breakdown:** `quick` lens reported **0 findings** (`high: 0`, `medium: 0`, `low: 0`, `false: 0`, `maybe-false: 0`); 0 patches applied, 0 deferred, 0 rejected.
- **Follow-up Review Recommendation:** `false` (first-pass patched counts by verdict: `high: 0, medium: 0, low: 0`).
- **Verification Performed:**
  - `cargo check --manifest-path src-tauri/Cargo.toml --all-targets`: **PASSED** (exit `0`, 0 Rust compiler warnings).
  - Strict `cargo rustc --manifest-path src-tauri/Cargo.toml --lib -- -W unused -W unreachable-code -W dead-code -W private-interfaces -W redundant-imports -W unused-qualifications`: **0 warnings** in `file_explorer.rs` and Explorer commands in `lib.rs`.
  - `pnpm build` (`tsc && vite build`): **PASSED** (exit `0`, 0 TS errors, **0 Vite chunk-size warnings**; `view-explorer` `204.34 kB`, `vendor-react` `243.43 kB`, `app-logic` `284.03 kB`, `index` `403.50 kB`, `vendor-pdfjs` `450.95 kB`; single `dist/assets/style-DTonjlSR.css` `321.51 kB` verified in exact `fonts (23) -> tokens (2011) -> themes (117063) -> explorer.css (146961) -> obsidian-explorer.css (254525)` byte order).
  - `pnpm test` (`vitest run`): **PASSED** (`18/18` files, `212/212` tests, 0 failures, 0 skips).
  - `cargo test --manifest-path src-tauri/Cargo.toml`: **PASSED** (`297 passed; 0 failed; 2 ignored` pre-existing live hardware diags, 0 new warnings).
  - `pnpm tauri build --no-bundle`: **PASSED** (exit `0`, emitted standalone `src-tauri/target/release/prismbar.exe`, `23,916,032` bytes; bare `pnpm tauri build` also compiled `prismbar.exe`, `.msi`, and `-setup.exe` cleanly before exiting only on missing local `TAURI_SIGNING_PRIVATE_KEY` for `.sig` updater signing per pre-existing `tauri.conf.json:167` CI config).
  - Live headless Chromium CDP visual & PNG screenshot verification against production `dist/` (`1280×800`, `1000×720`, `780×520`): inspected real PNG captures across List + File Inspector, 1-level Context Menu (and in-place sub-panel `rgb(229, 108, 60)` = `5.51:1` WCAG AA), QuickLook PDF `<canvas>` (`642×908`, `Стр. 1 из 2`), `F3` Dual-Pane at `1000×720` with `< 70%` scrim & `@container` Date/Type column folding, and `780×520` minimum width (`46px` topbar, `minFs: 11`, `overflowX: false`, bundled `Unbounded`/`Manrope`/`JetBrains Mono`, `0` `draggable="true"`, `0` emoji, `0` `Кто держит файл?`, `0` console/page errors), plus live CSSOM check on `/?view=start` confirming `explorer.css` `11px` floor and `var(--t3)` separator.
- **Residual Risks:**
  - Local bare `pnpm tauri build` requires `TAURI_SIGNING_PRIVATE_KEY` for `.sig` updater signing (CI-injected); local standalone executable packaging uses `pnpm tauri build --no-bundle` (pre-existing from Story 1.5).
  - `src-tauri/src/macos/*` parity files are `#[cfg(target_os = "macos")]` and require macOS CI/host for compile verification.
  - Pre-existing breadcrumb horizontal scroll positioning (`scrollLeft = scrollWidth`) can visually clip the leading characters of earlier breadcrumb segments at `1280×800` / `780×520` when the path is long; good polish candidate for the Epic 4 Story 4.5 end-to-end release sweep alongside live Windows 11 desktop smoke testing of packaged `prismbar.exe` (Win+E, OLE DnD, `IContextMenu`, and `http://prismql.localhost` multi-GB media seeking).

## Verification

**Commands:**
- `cargo check --manifest-path src-tauri/Cargo.toml --all-targets` -- expected: exit 0 with zero Rust compiler warnings.
- `pnpm build` -- expected: exit 0 (`tsc && vite build`), zero TS errors, zero Vite `> 500 kB` chunk-size warnings, single `dist/assets/style-*.css` preserving `fonts.css -> tokens.css -> themes.css -> view CSS` order.
- `pnpm test` -- expected: all Vitest suites pass with 0 failures and 0 skips.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust tests pass with 0 failures and 0 new warnings.
- `pnpm tauri build --no-bundle` -- expected: exit 0, emits standalone `src-tauri/target/release/prismbar.exe` cleanly (also verify bare `pnpm tauri build` behavior if `TAURI_SIGNING_PRIVATE_KEY` is absent).

**Manual checks (if no CLI):**
- Live Chromium visual & DOM verification of built `dist/` (`vite preview` via preview tools / headless Chromium) inspecting `/?view=explorer` at `1280×800`, `1000×720` (`F3` dual-pane & `< 70%` scrim), and `780×520` across List, Grid, Miller Columns, File Inspector, Context Menu + `← Назад` sub-panel, Properties modal, QuickLook, Empty Folder, plus `/?view=start` Files space — confirming zero clipping, `>= 11px` floor, AA contrast, zero emoji, zero white scrollbars, bundled local fonts, and zero console/network errors.
