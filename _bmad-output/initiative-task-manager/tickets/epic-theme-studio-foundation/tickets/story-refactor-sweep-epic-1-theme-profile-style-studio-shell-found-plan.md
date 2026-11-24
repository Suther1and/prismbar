---
title: 'Refactor sweep — Epic 1 theme profile, Style Studio & shell foundation cleanup'
type: 'refactor'
ticket: '5'
created: '2026-11-24'
status: 'built'
baseline_revision: '204243bc885f283f24dac29392b84abc40623927'
route: 'full'
route_source: 'auto'
risk: 'low'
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
deferred:
  - summary: >-
      Local `pnpm tauri build` exits non-zero during updater `.sig` signing when `TAURI_SIGNING_PRIVATE_KEY` is absent because `tauri.conf.json` enables `createUpdaterArtifacts: true` for CI releases.
    evidence: |-
      `src-tauri/tauri.conf.json:167` sets `"createUpdaterArtifacts": true` (consumed by `.github/workflows/build-release.yml:204-207` with `secrets.TAURI_SIGNING_PRIVATE_KEY`). Running bare `pnpm tauri build` locally compiles `prismbar.exe`, `.msi`, and `-setup.exe` cleanly before failing only on missing `TAURI_SIGNING_PRIVATE_KEY`; `pnpm tauri build --no-bundle` exits 0 and emits standalone `src-tauri/target/release/prismbar.exe`. Pre-existing CI packaging config outside this refactor diff.
    location: >-
      src-tauri/tauri.conf.json:167
    severity: medium
---

<intent-contract>

## Intent

**Problem:** Across Stories 1.1–1.4, Epic 1 accumulated compiler/build warnings (`#[warn(private_interfaces)]` in `src-tauri/src/lib.rs`, Vite `> 500 kB` single-chunk warning), dead pre-Story-1.3 Appearance code and stylesheets (`src/lib/appearance.ts` and ~370 lines of unused `.studio-live-preview`/`.studio-theme-*`/`.studio-glass-*`/`.studio-accent-swatch*` CSS in `src/styles/settings-studio.css`), repeated persistence boilerplate and a redundant branch in `src-tauri/src/theme_profile.rs`, an unnecessary `#[allow(dead_code)]` and stale `67px/58px` comment in `src-tauri/src/win_shell.rs`, sub-`11px` font sizes in `settings-studio.css`, and drifted fallback CSS tokens in `shell-host.css`.

**Approach:** Perform a pure cleanup refactor sweep across Epic 1 files without adding new feature scope: eliminate all Rust and Vite build warnings, deduplicate `ThemeService` commit persistence, delete dead legacy Appearance code/CSS, align `settings-studio.css` and `shell-host.css` fallbacks and typography floor (`>= 11px`) to Architectural Obsidian (`DESIGN.md`), and verify all builds, Rust/Vitest suites, live rendered UI, and standalone `PrismBar` executable packaging (`pnpm tauri build`).

## Boundaries & Constraints

**Always:**
- Preserve every Epic 1 & Windows 11 Build 26200 invariant (`AD-1`..`AD-15`): `"resizable": false` on all 9 windows, `"dragDropEnabled": false` on the 4 shell + 3 overlay windows and `true` on `explorer`/`task_manager`, `.device_event_filter(tauri::DeviceEventFilter::Always)`, locked `52px` taskbar height, strict local CSP (`default-src 'self'; font-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'`), zero external origins, and zero `config.json` visual theme writes.
- Preserve strict dark-only Architectural Obsidian (`DESIGN.md`, `EXPERIENCE.md`): `#0e0e11` canvas, `#121216` rail, `#f4f4f6` primary ink, `#a6a6b2` secondary ink, `>= 11px` minimum font floor, `6px` dark scrollbars, zero emoji, zero tutorial banners, zero ambient aura blobs or cursor spotlights.
- Preserve all active `StartSettingsOverlay` classes (`.studio-seg-2..5`, `.studio-accent-name`, `.studio-widget-*`, `.studio-space-*`, `.studio-update-*`, `.mac-ax-*`) and all behavioral `set_appearance_settings` IPC paths (`clock_*`, `start_remember_space`, `default_tile_size`).
- Keep `src-tauri/src/lib.rs`, `src-tauri/src/theme_profile.rs`, and `src-tauri/src/win_shell.rs` behaviorally identical with zero regressions across Rust and Vitest suites.

**Never:**
- Add new feature scope (no Epic 2 Explorer browser, no Epic 3 Elevated Helper / Task Manager views, no Epic 4 DWM thumbnails / OSD / Clipboard HUD features).
- Change `compute_start_bounds` geometry (`58.0` Start HWND bottom gap), rename `"TestBarDCompBackdrop"` Win32 class names, or introduce `React.lazy` Suspense boundaries that break synchronous SSR tests (`renderToStaticMarkup`) or pre-warmed window frame-0 hydration.
- Modify ticket tree TOML/epic files or push commits to remote.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Zero Rust compiler warnings | `cargo check --manifest-path src-tauri/Cargo.toml --all-targets` & `cargo test` | Zero `private_interfaces`, `dead_code`, or unused warnings across `lib`, `bin`, and `tests` | Any warning fails verification |
| Zero Vite bundle warnings & CSP parity | `pnpm build` (`tsc && vite build`) + live preview of production `dist/` | All JS chunks stay `< 500 kB` (zero Vite chunk-size warning), all 9 view routes hydrate synchronously offline under `default-src 'self'`, zero console/network errors | Any chunk warning or failed module load fails build/preview check |
| `ThemeService` unified commit path | `apply_patch`, `reset_to_defaults`, `sync_ecosystem_snapshot`, `save_preset`, `apply_preset`, `rename_preset`, `delete_preset`, `import_json_str` | Every mutation normalizes/resolves tokens, increments `revision` monotonically, updates `updatedAt`, writes atomically, and updates `last_written_hash` / `last_written_revision` identically | Write failure preserves prior in-memory `self.profile` without corrupting state |
| Dead Appearance cleanup & CSS floor | `src/lib/appearance.ts` deleted; `settings-studio.css` & `shell-host.css` audited | Zero references to `src/lib/appearance.ts`; zero dead `.studio-live-preview`/`.studio-pv-*`/`.studio-theme-*`/`.studio-glass-*`/`.studio-accent-swatch*` rules; zero sub-`11px` font sizes in `settings-studio.css`; `shell-host.css` fallbacks match `#f4f4f6`, `#a6a6b2`, `8px`/`12px`/`20px`, `var(--danger-rgb)` / `var(--danger-ink)` | Contract tests in `appearance.test.ts` & `shellHostLogic.test.ts` fail on regression |
| Standalone executable packaging | `pnpm tauri build` | Produces standalone `src-tauri/target/release/prismbar.exe` cleanly with zero errors and zero new warnings | Non-zero exit blocks completion |

</intent-contract>

## Code Map

- `src-tauri/src/lib.rs` (lines 213–219, 912–933) -- `StartSentSnapshot::windows_fp` is `pub(crate)` while `WindowItemDigest`, `WindowGroupDigest`, and `WindowsFingerprint` are `pub(self)`, causing `#[warn(private_interfaces)]`. Promote those three items to `pub(crate)`. Do not alter `compute_start_bounds` (`58.0` gap) or IPC signatures.
- `src-tauri/src/theme_profile.rs` (lines 901–1147, 1808–1820) -- Deduplicate the 8× repeated normalize/revision/timestamp/save/hash-bookkeeping tail in `ThemeService` via private `fn commit_profile(&mut self, next: ThemeProfile, updated_at: Option<String>) -> Result<ThemeProfile, String>`; simplify `format_alpha_3` by removing its dead identical `else if trimmed.len() == 3` branch.
- `src-tauri/src/win_shell.rs` (lines 2182, 5292–5325) -- Replace `#[allow(dead_code)]` on test-only `dispatch_ll_keyboard_event_ex` with `#[cfg(test)]`; update stale AppBar comment `67px Dock / 58px Edge` to `64px Dock / 52px Edge`.
- `vite.config.ts` (lines 14–19) -- Add deterministic `build.rollupOptions.output.manualChunks` grouping `vendor-react`, `view-start`, `view-studio`, `view-flyout`, and `view-shell` so all chunks remain `< 500 kB` with zero Vite chunk warnings and zero synchronous-import changes.
- `src/lib/appearance.ts` (delete) -- 287 lines of retired v3 Appearance code with zero non-test imports (`#818CF8` defaults, 6 old themes, 10 old swatches). Delete cleanly.
- `src/lib/appearance.test.ts` -- Remove tests for deleted `appearance.ts`; preserve and strengthen live Settings Studio / `main.tsx` / `SpotCard.tsx` / `themes.css` / `settings-studio.css` / `StartSettingsOverlay` contract tests (asserting dead legacy `.studio-live-preview`/`.studio-pv-aura`/`#818CF8` selectors and sub-`11px` font sizes are absent from `settings-studio.css`).
- `src/styles/settings-studio.css` -- Remove dead pre-Story-1.3 Appearance CSS (`.studio-live-preview`, `.studio-pv-*`, `.studio-theme-*`, `.studio-glass-*`, `.studio-swatch-*`, `.studio-accent-swatch*`, `.studio-accent-fill`, `.studio-reset-btn`, and dead `@media` selectors lines 887–889); preserve `.studio-seg-2..5` and `.studio-accent-name`; align `.studio-modal .set-sidebar` to `var(--bg-rail, #121216)` and `var(--border-hairline, rgba(244, 244, 246, 0.075))`; raise all 5 sub-`11px` font sizes (`10px`/`10.5px`) to `11px`; update header comment to `PrismBar 2.0`.
- `src/styles/shell-host.css` & `src/lib/shellHostLogic.test.ts` -- Align fallback values to canonical `DESIGN.md` tokens (`#f4f4f6`, `#a6a6b2`, `8px`, `12px`, `20px`, `var(--danger-rgb)` / `var(--danger-ink)` on `.shell-win-btn.is-close:hover`) and add contract assertions in `shellHostLogic.test.ts`.
- `src/styles/tokens.css` (lines 1–6) -- Update stale header comment from `TestBar` to `PrismBar 2.0 — Architectural Obsidian Design System`.

## Tasks & Acceptance

**Execution:**
- [x] `src-tauri/src/lib.rs` -- Promote `WindowItemDigest`, `WindowGroupDigest`, and `WindowsFingerprint` to `pub(crate)` -- Eliminates the `#[warn(private_interfaces)]` compiler warning on `StartSentSnapshot::windows_fp`.
- [x] `src-tauri/src/theme_profile.rs` -- Extract private `ThemeService::commit_profile` helper across all 8 mutation methods and simplify redundant branch in `format_alpha_3` -- Removes persistence boilerplate duplication and dead branch without altering behavior.
- [x] `src-tauri/src/win_shell.rs` -- Gate `dispatch_ll_keyboard_event_ex` with `#[cfg(test)]` instead of `#[allow(dead_code)]` and update stale `67px/58px` comment to `64px/52px` -- Removes dead-code suppression and aligns comment with locked `52px`/`64px` AppBar geometry.
- [x] `vite.config.ts` -- Configure `build.rollupOptions.output.manualChunks` so all production JS chunks stay under `500 kB` -- Eliminates Vite production chunk-size warning without altering runtime hydration or SSR tests.
- [x] `src/lib/appearance.ts` & `src/lib/appearance.test.ts` -- Delete dead legacy `src/lib/appearance.ts` and refactor `appearance.test.ts` to assert live Settings Studio, `main.tsx`, `SpotCard.tsx`, `themes.css`, and cleaned `settings-studio.css` contracts (no dead preview/aura/indigo rules, no sub-`11px` fonts) -- Retires dead v3 Appearance module and locks down cleanup invariants.
- [x] `src/styles/settings-studio.css`, `src/styles/shell-host.css`, `src/styles/tokens.css`, `src/lib/shellHostLogic.test.ts` -- Delete ~370 lines of dead pre-Story-1.3 Appearance CSS, align `.set-sidebar` and `shell-host.css` fallbacks to Architectural Obsidian tokens, enforce `>= 11px` floor in `settings-studio.css`, update stale header comments, and lock down `shell-host.css` token contracts in `shellHostLogic.test.ts` -- Completes Epic 1 CSS/token hygiene.

**Acceptance Criteria:**
- Given the cleaned Epic 1 workspace, when running `cargo check --manifest-path src-tauri/Cargo.toml --all-targets`, `cargo test --manifest-path src-tauri/Cargo.toml`, `pnpm build`, and `pnpm test`, then every command succeeds with zero errors, zero Rust compiler warnings, and zero Vite chunk-size warnings.
- Given the production `dist/` bundle rendered offline in Chromium across `/?view=taskbar`, `/?view=start` (Settings `Внешний вид` & `Система`), `/?view=flyout`, `/?view=explorer`, and `/?view=task_manager`, when inspected visually and via DOM checks, then all chunks load cleanly under strict local CSP, bundled fonts render, taskbar height stays `52px`, Settings text stays `>= 11px`, and zero console/network/overflow defects appear.
- Given the verified workspace, when running `pnpm tauri build`, then packaging succeeds cleanly and emits the standalone `src-tauri/target/release/prismbar.exe` binary.

## Implementation Notes

- **CSS cascade preservation during Vite chunk splitting (`vite.config.ts`):** Initial view-based `manualChunks` caused Rollup to emit component stylesheets (`settings-studio.css`, `style-studio.css`, `spaces-v3.css`, `shell-host.css`) ahead of entry `fonts.css`/`tokens.css`/`themes.css`. Caught during live production `dist/` audit and fixed by setting `cssCodeSplit: false` and splitting only zero-CSS dependency chunks (`vendor-react` for `react`/`react-dom`/`scheduler`/`@tauri-apps`, `app-logic` for `src/lib/` + `src/components/Icons.tsx`) while keeping all view components and stylesheets in `index` (`410.21 kB` max chunk, zero Vite warnings, exact `fonts.css -> tokens.css -> themes.css -> view CSS` cascade verified in `dist/assets/style-*.css`, locked in [appearance.test.ts](../../../../../src/lib/appearance.test.ts)).
- **Matrix Row 3 write-failure coverage ([theme_profile.rs](../../../../../src-tauri/src/theme_profile.rs)):** Added `commit_profile_preserves_in_memory_state_on_write_failure` verifying that when `save_theme_to` fails (target replaced with a directory), `apply_patch`, `reset_to_defaults`, and `sync_ecosystem_snapshot` return `Err` and preserve prior `self.profile`, `last_written_hash`, and `last_written_revision` verbatim.
- **Settings Studio typography floor ([settings-studio.css](../../../../../src/styles/settings-studio.css)):** Removed ~435 lines of dead pre-Story-1.3 Appearance CSS, aligned `.studio-modal .set-sidebar` to `var(--bg-rail, #121216)` + `var(--border-hairline)`, raised all sub-`11px` font sizes (including `.studio-modal .set-brand-sub`, `.set-seg-hint`, and `.kbd` inherited from `tokens.css`) to `11px`, and verified `minFs: 11` + `overflowX: false` across all 5 Settings tabs in live Chromium preview.
- **Release executable packaging:** Full `pnpm tauri build` builds `prismbar.exe` and both MSI/NSIS installers cleanly before failing only on missing local `TAURI_SIGNING_PRIVATE_KEY` for signed `.sig` updater artifacts; `pnpm tauri build --no-bundle` exits `0` and produces standalone `src-tauri/target/release/prismbar.exe`.

## Plan Change Log

## Review Triage Log

### 2026-11-24 — Review pass
- verdicts: 5 findings — high 1, medium 4, low 0, false 0, maybe-false 0
- findings:
  - `[medium]` `[defer]` `src-tauri/tauri.conf.json:164-167` bare `pnpm tauri build` fails locally without `TAURI_SIGNING_PRIVATE_KEY` due to `"createUpdaterArtifacts": true` — verified pre-existing CI signing configuration (`.github/workflows/build-release.yml:204-207`); bare `pnpm tauri build` builds `prismbar.exe`, `.msi`, and `-setup.exe` cleanly before `.sig` signing, and `pnpm tauri build --no-bundle` exits `0` producing standalone `src-tauri/target/release/prismbar.exe`. Recorded in frontmatter `deferred`.
  - `[medium]` `[patch]` `src/styles/widgets.css:462-468` `.weather-city-opt-sub` rendered at `10.5px` inside Settings Studio weather search results — verified real against `StartSettingsOverlay.tsx:861` and `DESIGN.md` `11px` floor; raised to `font-size: 11px;` in [widgets.css](../../../../../src/styles/widgets.css) and locked with regression test in [appearance.test.ts](../../../../../src/lib/appearance.test.ts).
  - `[medium]` `[patch]` `src/styles/settings-studio.css:156-166` `.studio-sidebar-foot` rendered live theme summary text with `color: var(--t4)` (`#646473`, ~`3.21:1` contrast on `#121216`) — verified real WCAG AA and disabled-ink violation (`DESIGN.md:368`); switched to `color: var(--t3)` (`#9494a3`, `6.25:1` contrast) in [settings-studio.css](../../../../../src/styles/settings-studio.css), locked in [appearance.test.ts](../../../../../src/lib/appearance.test.ts), and verified `rgb(148, 148, 163)` in live Chromium preview.
  - `[medium]` `[patch]` `src/styles/tokens.css:1535-1563` orphaned 29-line pre-Story-1.3 `.set-glass-*` Appearance CSS block (legacy Indigo radial gradients & `10px` hint, 0 runtime references) remained bundled — verified real; deleted lines 1535–1563 from [tokens.css](../../../../../src/styles/tokens.css) and locked `.set-glass-grid`/`.set-glass-swatch` exclusion in [appearance.test.ts](../../../../../src/lib/appearance.test.ts).
  - `[high]` `[patch]` `src/components/start/StartSettingsOverlay.tsx:1651-1660` `system-hotkeys` (`Горячие клавиши PrismBar 2.0`) on `Система` tab used undefined `.set-card`/`.set-rows` CSS classes — verified real visual regression from Story 1.4; migrated `system-hotkeys` to canonical `.set-group`/`.set-group-title`/`.set-row-desc`/`.set-toggle-list` in [StartSettingsOverlay.tsx](../../../../../src/components/start/StartSettingsOverlay.tsx), locked in [appearance.test.ts](../../../../../src/lib/appearance.test.ts), and verified styled card layout (`13px 15px` padding, `rgba(255, 255, 255, 0.075)` border, `10px` row gap) in live Chromium preview.

## Auto Run Result

- **Summary:** Completed Epic 1 Story 1.5 (`Refactor sweep — Epic 1 theme profile, Style Studio & shell foundation cleanup`) with zero added feature scope: eliminated the `#[warn(private_interfaces)]` Rust compiler warning in `lib.rs`, deduplicated `ThemeService` atomic persistence via `commit_profile` and simplified `format_alpha_3` in `theme_profile.rs`, gated test-only `dispatch_ll_keyboard_event_ex` with `#[cfg(test)]` and updated stale `67px/58px` AppBar comments in `win_shell.rs`, eliminated Vite's `> 500 kB` chunk-size warning in `vite.config.ts` while preserving exact `fonts.css -> tokens.css -> themes.css -> view CSS` cascade order (`cssCodeSplit: false` + zero-CSS `vendor-react` / `app-logic` chunks), deleted retired v3 `src/lib/appearance.ts` and ~465 lines of dead Appearance CSS across `settings-studio.css` and `tokens.css`, aligned `settings-studio.css` / `shell-host.css` / `widgets.css` to Architectural Obsidian tokens (`#f4f4f6`, `#a6a6b2`, `#9494a3`, `>= 11px` floor), and fixed the unstyled `Горячие клавиши PrismBar 2.0` card on Settings `Система`.
- **Files Changed:**
  - [src-tauri/src/lib.rs](../../../../../src-tauri/src/lib.rs) — Promoted `WindowItemDigest`, `WindowGroupDigest`, and `WindowsFingerprint` to `pub(crate)`, eliminating `#[warn(private_interfaces)]`.
  - [src-tauri/src/theme_profile.rs](../../../../../src-tauri/src/theme_profile.rs) — Extracted `ThemeService::commit_profile` across all 8 mutation methods, removed redundant `format_alpha_3` branch, and added `commit_profile_preserves_in_memory_state_on_write_failure` unit test.
  - [src-tauri/src/win_shell.rs](../../../../../src-tauri/src/win_shell.rs) — Replaced `#[allow(dead_code)]` with `#[cfg(test)]` on `dispatch_ll_keyboard_event_ex` and updated stale AppBar comment to `64px Dock / 52px Edge`.
  - [vite.config.ts](../../../../../vite.config.ts) — Added `cssCodeSplit: false` and zero-CSS `manualChunks` (`vendor-react`, `app-logic`) keeping all JS chunks `< 500 kB` with exact original CSS cascade order.
  - `src/lib/appearance.ts` (deleted) — Removed retired 287-line v3 Appearance module with zero production imports.
  - [src/lib/appearance.test.ts](../../../../../src/lib/appearance.test.ts) — Refactored into live Settings Studio, `vite.config.ts`, `tokens.css`, `widgets.css`, `settings-studio.css`, and `StartSettingsOverlay` contract & typography-floor tests.
  - [src/styles/settings-studio.css](../../../../../src/styles/settings-studio.css) — Deleted ~435 lines of dead pre-Story-1.3 Appearance CSS, aligned sidebar rail to `var(--bg-rail, #121216)` / `var(--border-hairline)`, raised `.studio-sidebar-foot` to WCAG AA `var(--t3)` (`#9494a3`), and enforced `>= 11px` floor across all Settings controls.
  - [src/styles/tokens.css](../../../../../src/styles/tokens.css) — Updated header comment to `PrismBar 2.0 — Architectural Obsidian Design System` and deleted orphaned 29-line `.set-glass-*` Appearance CSS block.
  - [src/styles/widgets.css](../../../../../src/styles/widgets.css) — Raised `.weather-city-opt-sub` from `10.5px` to `11px` (`DESIGN.md` floor).
  - [src/styles/shell-host.css](../../../../../src/styles/shell-host.css) & [src/lib/shellHostLogic.test.ts](../../../../../src/lib/shellHostLogic.test.ts) — Aligned fallback ink/radius/close-hover tokens to canonical `DESIGN.md` values (`#f4f4f6`, `#a6a6b2`, `8px`, `12px`, `20px`, `var(--danger-rgb)`, `var(--danger-ink)`) and locked them in Vitest.
  - [src/components/start/StartSettingsOverlay.tsx](../../../../../src/components/start/StartSettingsOverlay.tsx) — Migrated `system-hotkeys` (`Горячие клавиши PrismBar 2.0`) from undefined `.set-card`/`.set-rows` classes to canonical `.set-group`/`.set-group-title`/`.set-row-desc`/`.set-toggle-list`.
- **Review Findings Breakdown:** 5 findings reported by `quick` lens — **4 patched** (`high: 1`, `medium: 3`, `low: 0`), **1 deferred** (`medium`: pre-existing `src-tauri/tauri.conf.json:167` `"createUpdaterArtifacts": true` requiring `TAURI_SIGNING_PRIVATE_KEY` for updater `.sig` signing during bare `pnpm tauri build`), **0 rejected**.
- **Follow-up Review Recommendation:** `true` (first-pass patched counts by verdict: `high: 1, medium: 3, low: 0`). Specific unverified risk: live desktop WebView2 execution of the packaged release `prismbar.exe` (specifically live weather-search city dropdown `.weather-city-opt-sub` rendering in Flyout/Settings and full Epic 1 multi-monitor Windows 11 Build 26200 visual smoke across `100%–225%` DPI + `TextScaleFactor`).
- **Verification Performed:**
  - `cargo check --manifest-path src-tauri/Cargo.toml --all-targets`: **PASSED** (exit `0`, **0 Rust compiler warnings**).
  - `pnpm build` (`tsc && vite build`): **PASSED** (exit `0`, **0 TS errors**, **0 Vite chunk-size warnings**; largest chunk `index` `410.17 kB`, single `style-DBs4stJ3.css` `253.82 kB` preserving `fonts.css -> tokens.css -> themes.css -> view CSS` order).
  - `pnpm test` (`vitest run`): **PASSED** (`13/13` files, `163/163` tests).
  - `cargo test --manifest-path src-tauri/Cargo.toml`: **PASSED** (`267 passed; 0 failed; 2 ignored`, 0 Rust compiler warnings).
  - `pnpm tauri build --no-bundle`: **PASSED** (exit `0`, emitted standalone `src-tauri/target/release/prismbar.exe`, `19,338,752` bytes; full `pnpm tauri build` also compiled `prismbar.exe`, `.msi`, and `-setup.exe` cleanly before failing solely on missing local `TAURI_SIGNING_PRIVATE_KEY` for updater `.sig` signing).
  - Live Chromium production `dist/` audit (`vite preview`): verified `/?view=taskbar` (`52px` locked height, `#0e0e11`), `/?view=start` (all 5 Settings tabs `minFs: 11`, `overflowX: false`, `#121216` sidebar rail, `.studio-sidebar-foot` `rgb(148, 148, 163)`, Settings `Система` `Горячие клавиши PrismBar 2.0` card styled via `.set-group` with `13px 15px` padding / hairline border / `10px` row gap and `0` undefined `.set-card`/`.set-rows` elements), `/?view=flyout`, `/?view=explorer`, and `/?view=task_manager` (bundled `Unbounded`/`Manrope`/`JetBrains Mono`, `0` external requests, `0` console errors).
- **Residual Risks:**
  - Local bare `pnpm tauri build` requires `TAURI_SIGNING_PRIVATE_KEY` for `.sig` updater artifact signing (CI-injected in `.github/workflows/build-release.yml`); local standalone executable builds use `pnpm tauri build --no-bundle`.
  - Physical Windows 11 multi-monitor desktop smoke testing of packaged `prismbar.exe` across `100%–225%` DPI + `TextScaleFactor` remains recommended when running the binary interactively.

## Verification

**Commands:**
- `cargo check --manifest-path src-tauri/Cargo.toml --all-targets` -- expected: exit 0 with zero Rust compiler warnings.
- `pnpm build` -- expected: exit 0 (`tsc && vite build`) with zero TypeScript errors and zero Vite chunk-size warnings.
- `pnpm test` -- expected: all Vitest suites pass with 0 failures/skips.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust tests pass with 0 failures and 0 new warnings.
- `pnpm tauri build` -- expected: exit 0, standalone `src-tauri/target/release/prismbar.exe` produced cleanly.

**Manual checks (if no CLI):**
- Live browser preview (`vite preview` serving production `dist/` via `preview_open`, `preview_snapshot`, `preview_evaluate`) verifying chunked ESM bundle loads cleanly offline across `/?view=taskbar`, `/?view=start` (Settings Studio + Style Studio), `/?view=flyout`, `/?view=explorer`, and `/?view=task_manager` with zero console errors, locked `52px` taskbar height, Architectural Obsidian surfaces, `>= 11px` font floor, and `6px` dark scrollbars.
