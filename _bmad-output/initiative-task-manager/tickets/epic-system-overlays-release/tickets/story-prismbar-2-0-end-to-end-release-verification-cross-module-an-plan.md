---
title: 'PrismBar 2.0 end-to-end release verification, cross-module anti-slop audit & standalone .exe delivery'
type: 'chore'
ticket: '5'
created: '2026-11-25'
status: done
baseline_revision: 'f0d3190784c19dd0aeb7609749706edd4e35d357'
route: 'full'
route_source: 'auto'
risk: 'high'
review: 'quick'
review_source: 'pinned'
lenses_ran:
  - 'quick'
  - 'quick'
review_loop_iteration: 0
context:
  - 'AGENTS.md'
  - '_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md'
---

<frozen-after-approval reason="human-owned intent — do not modify unless human renegotiates">

## Intent

**Problem:** End-to-end Story 4.5 release verification across all 4 PrismBar 2.0 epics uncovered two P0 visual/functional regressions (`src/styles/shell-host.css` was tree-shaken out of production `dist/` after Story 4.4 removed `OverlayHostView` from `src/main.tsx`, breaking Task Manager header `.shell-win-btn` controls and all 8 `.shell-resize-handle` hit zones in Explorer and Task Manager; embedded Style Studio inside Settings overlaps its header and crushes controls at narrow `<= 780px` containers), a P1 Explorer breadcrumb left-clip at default `1180px` width, a P1 `AD-2` recovery path gap (`win_shell::recovery_workarea_path` still points only to legacy `%LOCALAPPDATA%\TestBar\`), 76 legacy `< 11px` CSS rules across `tokens.css`/`spaces-v3.css`/`widgets.css`, 5 `transition: width` + overshoot `--elastic` rules flagged by `impeccable`, minor Flyout `< 70%` scrim omissions, and missing automated NFR release-gate tests (`SM-1..SM-3`, `SM-C1..SM-C3`, `verify_file_sha256` on disk).

**Approach:** Fix every verified visual, architectural, and anti-slop defect at its root cause, add whole-suite Vitest and Rust NFR/security/contract release gates, re-verify every PrismBar 2.0 surface via headless Edge PNG screenshots + independent code/visual review, build and live-launch the standalone Windows `prismbar.exe`, and pause at the HITL live Windows 11 acceptance checklist before closing Story 4.5 and committing.

## Boundaries & Constraints

**Always:**
- Preserve all `AD-1`..`AD-15` invariants (`resizable: false` on all 9 windows, `52px` taskbar height lock, `DeviceEventFilter::Always`, lone-Win `0xE8` swallow, zero `explorer.exe` injection, zero `WinRing0`, Medium-IL child app launches, User-SID + `ML:ME` Helper pipe, `Ctrl+Alt+Shift+Esc` full recovery).
- Keep `src/main.tsx` as the canonical root importing `fonts.css -> tokens.css -> themes.css -> shell-host.css -> view stylesheets`.
- Enforce `DESIGN.md` / `EXPERIENCE.md` Architectural Obsidian discipline (`>= 11px` font floor, `>= 4.5:1` WCAG AA contrast, `< 70%` dark scrim, `6px` dark scrollbars, zero emoji, zero hover jumps, zero aura/spotlight slop).
- Follow `AGENTS.md` Live Launch Hygiene when deploying the fresh standalone `prismbar.exe` (and sync installed `%LOCALAPPDATA%\PrismBar\prismbar.exe` only if explicitly appropriate, without breaking user config or leaving stale instances).

**Never:**
- Never add new product features outside fixing verified Story 4.5 audit defects and release-gate tests.
- Never self-approve HITL live Windows 11 acceptance (UAC registration, fullscreen DirectX/Vulkan game focus, Defender/anti-cheat check) without explicit user confirmation.
- Never commit or close Story 4.5 before the user confirms live Windows acceptance.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| Production CSS host bundling | `pnpm build` -> `?view=task_manager` & `?view=explorer` | `shell-host.css` bundled via `src/main.tsx`; `.shell-win-btn`, `.shell-win-divider`, and all 8 `.shell-resize-handle` zones styled cleanly | Missing import fails Vitest release-gate test |
| Narrow Settings Style Studio | `?view=start&settings=1` at `760×728` | Header wraps/compacts without overlapping `.ss-title`; controls + preview stack in one clean scrollable vertical flow (`0px` overlap/overflow) | `@container` layout adapts to pane width, not viewport only |
| Explorer default & narrow header | `?view=explorer` at `1180×760` and `980×680` | Current folder crumb (`PrismBar`) never left-clips (`scrollLeft == 0` / full text visible) | Ancestor crumbs & collapsible labels fold before clipping |
| `AD-2` recovery workarea path | Primary `%LOCALAPPDATA%\PrismBar\recovery-workarea.json` missing; legacy `%LOCALAPPDATA%\TestBar\recovery-workarea.json` present | `save_workarea_snapshot` writes `PrismBar`; `load_workarea_snapshot` reads `PrismBar` first, falls back to legacy `TestBar` | Invalid/corrupt JSON returns `None` cleanly without panic |
| `impeccable` & `< 11px` / scrim gates | All 19 rendered scenes + `detect.mjs` | `0` sub-`11px` rules in `src/styles/*.css`, `0` overshoot `--elastic`, GPU `scaleX` progress bars, `.net-info-list`/`.qs-dev-list-inflow` scrimmed `< 70%`, `0` contrast/overflow/emoji issues | Automated Vitest & headless Edge audit fail on regression |
| `SM-1` / `SM-2` / `SM-C2` gates | 10,000 files, 300 processes, 8 dark bases, disk SHA-256 | Filter/virtualize `<= 16 ms`, theme apply `< 10 ms`, WCAG AA `>= 4.5:1`, `verify_file_sha256` passes matching / rejects tampered files, zero `WinRing0`, 9 windows + CSP exact | Any threshold or invariant failure fails CI tests |

</frozen-after-approval>

## Code Map

- `src/main.tsx` -- Import `'./styles/shell-host.css'` right after `'./styles/themes.css'` so `.shell-win-btn`, `.shell-win-divider`, and `.shell-resize-handle` are always bundled in production `dist/` for Explorer and Task Manager.
- `src/styles/style-studio.css` -- Add `container-type: inline-size` on `.ss-root`; wrap/compact `.ss-header` under `@container (max-width: 720px)` to prevent button/title collision; replace crushed `@media (max-width: 860px)` split with `@container (max-width: 780px)` unified vertical scroll flow.
- `src/styles/obsidian-explorer.css` -- Raise `.exp-topbar` `@container` ancestor-crumb & collapsible-label fold thresholds (`1040px` / `900px`) and tighten `.exp-search-wrap` so default `1180px` breadcrumb never clips the current folder name on the left.
- `src/styles/task-manager.css` -- Ensure `.tm-details-drawer` uses solid-backed elevated surface / `backdrop-filter: blur(12px)` so underlying table rows do not ghost sharply through the floating drawer.
- `src/styles/tokens.css`, `src/styles/spaces-v3.css`, `src/styles/widgets.css`, `src/styles/settings-studio.css`, `src/components/start/StartSettingsOverlay.tsx`, `src/components/start/NewWidgetCards.tsx` -- Raise all 76 sub-`11px` font-size rules (`9px`–`10.5px`) to `11px` floor; replace overshoot `--elastic: cubic-bezier(0.32, 1.28, 0.56, 1)` with `cubic-bezier(0.16, 1, 0.3, 1)`; switch `.studio-update-bar-fill`, `.nw-timer-bar-fill`, and `.tb-pill` width transitions to GPU `transform: scaleX(...)` where applicable.
- `src/styles/themes.css` -- Add `.net-info-list` and `.qs-dev-list-inflow` to `:root[data-scrim-active="true"]` `< 70%` scrim list.
- `src-tauri/src/win_shell.rs` -- Migrate `recovery_workarea_path()` to `%LOCALAPPDATA%\PrismBar\recovery-workarea.json` with `legacy_recovery_workarea_path()` (`TestBar`) read fallback (`AD-2`) + unit tests.
- `src-tauri/src/sensors.rs` & `src-tauri/src/lib.rs` -- Add disk unit tests for `verify_file_sha256` (valid + tampered) and Story 4.5 whole-suite Rust release-gate test (`tauri.conf.json` 9 windows + CSP, `capabilities/default.json`, zero `WinRing0`, `DeviceEventFilter::Always`).
- `src/lib/releaseVerification.test.ts` -- Add Vitest `SM-1`/`SM-2`/`SM-C3` suite (`10,000` files & `300+` processes `<= 16 ms` filtering/virtualization, 8-base WCAG AA `>= 4.5:1` contrast, locked `52px` taskbar, `<= 6` Studio controls, `shell-host.css` import, zero `< 11px` CSS rules).

## Tasks & Acceptance

**Execution:**
- [x] `src/main.tsx`, `src/styles/style-studio.css`, `src/styles/obsidian-explorer.css`, `src/styles/task-manager.css` -- Restore `shell-host.css` bundle import; fix narrow Style Studio header/pane overlap via `@container`; fix Explorer `1180px` breadcrumb left-clipping; eliminate `.tm-details-drawer` text ghosting -- Resolves all P0/P1 visual and resize regressions found in headless Edge screenshots.
- [x] `src/styles/tokens.css`, `src/styles/spaces-v3.css`, `src/styles/widgets.css`, `src/styles/settings-studio.css`, `src/styles/themes.css`, `src/components/start/StartSettingsOverlay.tsx`, `src/components/start/NewWidgetCards.tsx` -- Raise all `< 11px` CSS declarations to `11px`, eliminate `--elastic` overshoot and GPU-convert progress/indicator width transitions, and close the 2-selector Flyout scrim gap -- Enforces `DESIGN.md` floor and clears `impeccable` detector findings.
- [x] `src-tauri/src/win_shell.rs`, `src-tauri/src/sensors.rs`, `src-tauri/src/lib.rs` -- Migrate `AD-2` recovery workarea path to `PrismBar` with legacy `TestBar` fallback, test `verify_file_sha256` on disk, and add Story 4.5 whole-suite contract/security tests -- Closes all Rust `AD-2`/test audit gaps.
- [x] `src/lib/releaseVerification.test.ts` -- Add automated Vitest `SM-1`..`SM-3` & `SM-C3` benchmark and cross-module invariant release-gate tests -- Locks speed, contrast, taskbar-height, font-floor, and bundle invariants.
- [x] Run `pnpm build`, `pnpm exec tsc --noEmit --noUnusedLocals --noUnusedParameters`, `pnpm test`, `cargo test --manifest-path src-tauri/Cargo.toml`, and `node C:\Users\loki2\.claude\skills\impeccable\scripts\detect.mjs --json src` to verify every fix cleanly (do not build `.exe`, kill running `prismbar.exe`, or git commit — the coordinator handles independent review, `.exe` delivery, Live Launch Hygiene, and HITL acceptance).

**Acceptance Criteria:**
- Given all fixes applied, when running `pnpm build`, `pnpm exec tsc --noEmit --noUnusedLocals --noUnusedParameters`, `pnpm test`, `cargo test --manifest-path src-tauri/Cargo.toml`, and `impeccable` `detect.mjs`, then every build and test passes with zero errors, zero new warnings, and zero unaddressed P0/P1/P2 visual or anti-slop defects.
- Given fresh headless Edge renders of all PrismBar 2.0 surfaces inspected visually by an independent fresh reviewer, then Task Manager header buttons & resize handles, narrow Settings Style Studio, Explorer `1180px` breadcrumb, Start, Flyout, Alt+Tab, OSD, and Clipboard all render cleanly with `0` console errors, `0` horizontal overflow, `0` `< 11px` text, `0` contrast failures, `52px` taskbar height, and custom `6px` dark scrollbars.
- Given `pnpm tauri build --no-bundle` completes, then the freshly built standalone `prismbar.exe` is launched cleanly (old process stopped) and a concise live Windows 11 HITL checklist is delivered to the user; closing Story 4.5 and committing wait on user confirmation.

## Implementation Notes

- Restored `import './styles/shell-host.css';` right after `themes.css` in [main.tsx](../../../../src/main.tsx) so Task Manager `.shell-win-btn`/`.shell-win-divider` controls and Explorer/Task Manager 8-edge `.shell-resize-handle` zones bundle cleanly into production CSS.
- Converted narrow embedded Style Studio stacking in [style-studio.css](../../../../src/styles/style-studio.css) to `container-type: inline-size` with `@container (max-width: 780px)` flex-column vertical scroll (`flex: 0 0 auto; min-height: auto`) and `@container (max-width: 720px)` compact single-row action wrapping so header buttons and preview pane never overlap controls.
- Raised Explorer header container fold thresholds (`1040px`/`900px`) and ellipsis rules in [obsidian-explorer.css](../../../../src/styles/obsidian-explorer.css) so default `1180px` folder breadcrumbs never clip on the left; moved `.tm-style-btn-label` hide to `@media (max-width: 960px)` and switched `.tm-details-drawer` to an opaque elevated surface + `backdrop-filter: blur(12px)` in [task-manager.css](../../../../src/styles/task-manager.css) & [themes.css](../../../../src/styles/themes.css).
- Raised all 76 sub-`11px` font-size rules (`9px`–`10.5px`) to `11px` across [tokens.css](../../../../src/styles/tokens.css), [spaces-v3.css](../../../../src/styles/spaces-v3.css), and [widgets.css](../../../../src/styles/widgets.css); replaced overshoot `--elastic` and `transition: width` with GPU `transform` (`scaleX` on progress/indicator bars; `SegmentedControl`-style `translate3d` without `scaleX` distortion on `.space-indicator`/`.space-ghost` in [StartHeader.tsx](../../../../src/components/start/StartHeader.tsx) & [tokens.css](../../../../src/styles/tokens.css)); added `.net-info-list`/`.qs-dev-list-inflow` to `< 70%` scrim rules in [themes.css](../../../../src/styles/themes.css).
- Migrated `AD-2` recovery workarea path in [win_shell.rs](../../../../src-tauri/src/win_shell.rs) to `%LOCALAPPDATA%\PrismBar\recovery-workarea.json` with `%LOCALAPPDATA%\TestBar\recovery-workarea.json` fallback + unit tests; added disk `verify_file_sha256` tests in [sensors.rs](../../../../src-tauri/src/sensors.rs) and whole-suite release-gate contract tests in [lib.rs](../../../../src-tauri/src/lib.rs) and [releaseVerification.test.ts](../../../../src/lib/releaseVerification.test.ts).
- Pass 1 review patches: fixed `@container` cascade ordering, Manrope breadcrumb font, quiet chevron, and narrow search placeholder in [obsidian-explorer.css](../../../../src/styles/obsidian-explorer.css) & [ExplorerView.tsx](../../../../src/components/explorer/ExplorerView.tsx); raised Style Studio header wrap to `@container (max-width: 880px)` in [style-studio.css](../../../../src/styles/style-studio.css); fixed narrow `115%` Task Manager heading/GPU/placeholder clipping in [task-manager.css](../../../../src/styles/task-manager.css) & [TaskManagerView.tsx](../../../../src/components/taskmanager/TaskManagerView.tsx); cleared `[×]` overlap in [alttab.css](../../../../src/styles/alttab.css); removed empty audio box in [StartSpaces.tsx](../../../../src/components/start/StartSpaces.tsx); renamed 3rd glass segment to `Стекло` and added adaptive `>= 4.5:1` WCAG AA `inkMuted` contrast guard across all 8 bases (`bgSurface3` included) in [studioLogic.ts](../../../../src/lib/studioLogic.ts) & [theme_profile.rs](../../../../src-tauri/src/theme_profile.rs); hardened [releaseVerification.test.ts](../../../../src/lib/releaseVerification.test.ts) (all 14 CSS files + `< 10 ms` single-apply) and `tauri::generate_handler![...]` parsing in [lib.rs](../../../../src-tauri/src/lib.rs).
- Pass 2 review patches: moved `@media (max-width: 960px)` telemetry rules above `@container (max-width: 748px)`/`600px`, restored `.tm-topbar-drag`/`.tm-heading` ellipsis at narrow widths so long headings (`Инспектор блокировок`, `Производительность`) never push window controls off-screen, widened narrow process name column, and added `.tm-drawer-scroll` right gutter (`10px`) + drawer shadow in [task-manager.css](../../../../src/styles/task-manager.css); shortened Startup/Processes search placeholders in [TaskManagerView.tsx](../../../../src/components/taskmanager/TaskManagerView.tsx); pinned narrow Style Studio `×` close button to row 1 top-right in [style-studio.css](../../../../src/styles/style-studio.css) and aligned Settings rail active indicator to `2.5px × 14px` left Terracotta pill in [settings-studio.css](../../../../src/styles/settings-studio.css); clamped `--fs-xs`/`--fs-sm` & `.ss-pv-*` `calc(...)` font sizes with `max(11px, ...)` at `0.90×` in [tokens.css](../../../../src/styles/tokens.css), [style-studio.css](../../../../src/styles/style-studio.css), and [releaseVerification.test.ts](../../../../src/lib/releaseVerification.test.ts); formatted compact drive capacity (`121/128 ГБ`) in [ExplorerView.tsx](../../../../src/components/explorer/ExplorerView.tsx) & [obsidian-explorer.css](../../../../src/styles/obsidian-explorer.css) so `E: Flash USB` never truncates; switched Alt+Tab preview wireframe title font to `var(--font-ui)` + right foot padding in [alttab.css](../../../../src/styles/alttab.css). Verified via full `pnpm build`, strict `tsc`, `pnpm test` (`261/261`), `cargo test` (`374/374`), `impeccable detect.mjs` (`[]`), and 20-scene headless Edge v5 audit (`20/20` clean).

## Plan Change Log

## Review Triage Log

### 2026-11-25 — Review pass 1 (Code `quick` + Independent Visual Anti-Slop Critic)
- verdicts: 12 findings — high 3, medium 7, low 2, false 0, maybe-false 0
- findings:
  - `[high]` `[patch]` `src/styles/obsidian-explorer.css:710-742` vs `790-792, 814-823, 868-870` — `@container (max-width: 1040px)` and `@container (max-width: 900px)` appeared before equal-specificity base declarations (`.exp-crumb-unit.is-current`, `.exp-crumb-btn.is-current`, `.exp-seg-view`), so base rules overrode them. Verified by reading source lines; patch moves those `@container` blocks after the base declarations.
  - `[high]` `[patch]` `src/lib/releaseVerification.test.ts:224-233` (`src/lib/studioLogic.ts` & `src-tauri/src/theme_profile.rs`) — `inkMuted` (`#9494a3`) on `bgSurface3` dropped below `4.5:1` on `graphite`/`basalt`/`pine`/`midnight` (`4.17–4.40:1`), and the test weakened the threshold to `>= 4.1`. Verified by exact WCAG calculation; patch adaptively lifts `inkMuted` above `4.5:1` on any base whose `bgSurface3` is lighter (preserving `#9494a3` on `obsidian`) in both Rust and TS, and restores strict `>= 4.5` assertion in `releaseVerification.test.ts` + `theme_profile.rs`.
  - `[high]` `[patch]` `05b-tm-processes-narrow-115.png` (`src/styles/task-manager.css`, `src/components/taskmanager/TaskManagerView.tsx`) — At `880px` + `115%` font scale, header title clipped to `Проце...`, GPU telemetry truncated mid-temperature (`5...`), and search placeholder clipped mid-token. Verified in PNG; patch locks `.tm-topbar-drag`/`.tm-heading` `flex-shrink: 0` below `960px`, widens GPU strip column + tightens narrow cell padding/font size so `52°C` never clips, and tightens placeholder to `Поиск: имя, PID, :порт…`.
  - `[medium]` `[patch]` `src/styles/style-studio.css:68-162, 1321-1352` — `.ss-header` wrapping only triggered at `<= 720px`, leaving a `721px–860px` collision dead zone. Verified by width math; patch raises header wrap threshold to `@container (max-width: 880px)` and adds `overflow: hidden` / ellipsis protection on `.ss-header-left` / `.ss-title`.
  - `[medium]` `[patch]` `src/lib/releaseVerification.test.ts:62, 119-126, 206-251` — GPU transition and overshoot `cubic-bezier` check only scanned 3/14 stylesheets, and single-apply `< 10 ms` budget was omitted. Verified; patch scans all 14 stylesheets for `transition: ... width` and overshoot `cubic-bezier` (`y1 > 1` or `y2 > 1`) and asserts single-apply `< 10 ms`.
  - `[medium]` `[patch]` `src-tauri/src/lib.rs:14912-14936` — Story 4.5 release gate checked commands via `prod_src.contains(cmd)` instead of extracting `tauri::generate_handler![...]`. Verified; patch parses the exact `tauri::generate_handler![...]` block.
  - `[medium]` `[patch]` `06-alttab-grid.png` (`src/styles/alttab.css:350-374`) — `[×]` close button overlapped `.alttab-preview-wire-pill` on active preview card (Row 2 clipping was harness `380px` viewport vs Rust `compute_alttab_overlay_rect` `416px+`). Verified in PNG & `coordinator.rs`; patch adds right clearance on `.alttab-preview-wire-top` and updates harness viewport to `432px`.
  - `[medium]` `[patch]` `04b-explorer-dualpane-narrow.png` (`src/components/explorer/ExplorerView.tsx:7841`, `src/styles/obsidian-explorer.css:796-805`) — Search placeholder clipped through `F` at narrow width and `.exp-crumb-btn.is-current` used wide `Unbounded` display font instead of `Manrope` (`DESIGN.md`); dual-pane selector in audit harness also missed `Двухпанельный`. Verified in PNG; patch switches `.exp-crumb-btn.is-current` to `var(--font-ui)`, quiets `.exp-crumb-chevron` default opacity, shortens placeholder to `Поиск…` (keeping `(Ctrl+F)` in `title`/`aria-label`), and fixes harness dual-pane click.
  - `[medium]` `[patch]` `08b-clipboard-scrim.png` — Footer sliced off + stray container border at bottom due to headless CDP same-URL reload artifact (identical URL to `08-clipboard-populated`); harness updated to `/?view=clipboard&scrim=1` for fresh load verification in Pass 2.
  - `[medium]` `[patch]` `02-start.png` (`src/components/start/StartSpaces.tsx:858-860`) — Empty bordered `.qs-dev-placeholder` box rendered under `ЗВУК И МИКШЕР` when audio devices are unpopulated. Verified in PNG; patch returns `null` when `!audio` (matching `allDevices.length === 0`).
  - `[low]` `[patch]` `03-style-studio-desktop.png` (`src/lib/studioLogic.ts:91`) — 1st and 3rd glass segments read `Матовый` vs `Матовое` (nearly identical at a glance). Verified in PNG; patch changes 3rd segment label to `Стекло` (`Матовый` / `Лёгкое` / `Стекло` / `Жидкое`).
  - `[low]` `[patch]` `04-explorer-list.png` (`src/styles/obsidian-explorer.css:807-820`) — Trailing subfolder dropdown chevron `>` after active folder read visually like an orphan separator; patch dims default opacity to `0.48` (full `1` on hover/open).

### 2026-11-25 — Review pass 2 (Code `quick` + Independent Visual Anti-Slop Critic)
- verdicts: 9 findings (split into 12 atomic checks) — high 1, medium 6, low 3, false 3 (sub-claims), maybe-false 0
- findings:
  - `[high]` `[patch]` `src/styles/task-manager.css:3617-3629, 3659-3685` & `src/components/taskmanager/TaskManagerView.tsx:3885-4010` — Locking `.tm-topbar-drag` and `.tm-heading` to `flex-shrink: 0` at `<= 960px` overflows the header and clips Maximize/Close (`×`) controls on longer section titles (`Производительность`, `Инспектор блокировок`) at `780–960px`. Verified via layout math & CSS inspection; patch restores `flex: 0 1 auto; min-width: 0` on `.tm-topbar-drag` / ellipsis on `.tm-heading`, reduces `.tm-heading` to `14px` at `<= 960px` (`13.5px` at `<= 860px`) and compacts `.tm-role-pill` + `.tm-search-wrap` so short `Процессы` stays intact while long headings ellipsize without pushing `.tm-topbar-right` off-screen.
  - `[medium]` `[patch]` `src/styles/task-manager.css:3617-3641` vs `3567-3579` — `@media (max-width: 960px)` sits after `@container (max-width: 600px)` and overrides tighter `.tm-tel-cell` (`7px 7px`) / `.tm-tel-val` (`11px`) rules back to `8px 8px` / `11.5px`. Verified by reading source order; patch moves `@media (max-width: 960px)` telemetry rules above `@container (max-width: 748px)` / `@container (max-width: 600px)`.
  - `[medium]` `[patch]` `src/lib/releaseVerification.test.ts:82-88`, `src/styles/tokens.css:450-451`, `src/styles/style-studio.css:845, 889, 934, 985` — Unguarded `calc(11px|11.5px|12px * var(--*font-scale, 1))` drops below `11px` at `fontScale = 0.90` (`9.9px`–`10.8px`) and was missed by literal-only regex. Verified by inspection; patch clamps all such declarations with `max(11px, calc(...))` and extends `releaseVerification.test.ts` to assert scaled-font `max(11px, ...)` floor across all 14 stylesheets.
  - `[medium]` `[patch]` `03b-settings-studio-narrow.png` (`src/styles/style-studio.css:1290-1316`, `src/styles/settings-studio.css:129-135`, `src/styles/tokens.css:1499-1512`) — Wrapping `.ss-header-actions` at `<= 880px` dropped the `×` close button onto row 2 leaving top-right blank; Settings rail active item used a full terracotta border instead of `DESIGN.md` `2.5px × 14px` left Terracotta pill. Verified in PNG & CSS; patch anchors `.ss-btn-icon` (`×`) at top-right on row 1 inside `@container (max-width: 880px)` with right clearance on `.ss-header-left`, and aligns `.studio-modal .set-nav-item.active` to the `2.5px × 14px` left Terracotta pill pattern.
  - `[medium]` `[patch]` `04-explorer-list.png`, `04b-explorer-dualpane-narrow.png` (`src/components/explorer/ExplorerView.tsx:7511-7513`, `src/styles/obsidian-explorer.css:377-400`) — Drive row capacity `121 ГБ / 128 ГБ` + eject button truncated `E: Flash` mid-word to `E: Flas...` (`ExplorerView.tsx:7809-7818` trailing `>` chevron sub-claim is `false`: verified intentional subfolder dropdown trigger button). Verified in PNG; patch formats compact capacity (`121/128 ГБ`) and tightens `.exp-drive-btn.has-eject` right padding slightly so `E: Flash` renders untruncated.
  - `[medium]` `[patch]` `05-tm-processes.png` & missing `05c-tm-details-drawer.png` (`src/styles/task-manager.css:2152-2160`) — `.tm-drawer-scroll` had `padding-right: 2px`, placing the `6px` scrollbar flush against card borders, and `audit_views.mjs` lacked a clean no-drawer Processes capture alongside the drawer capture. Verified in PNG & CSS; patch increases `.tm-drawer-scroll` right padding (`10px`) + drawer drop shadow separation, and splits harness into `05-tm-processes.png` (clean) + `05c-tm-details-drawer.png`.
  - `[medium]` `[patch]` `src/components/taskmanager/TaskManagerView.tsx:3911-3915` & `05b-tm-processes-narrow-115.png` (`src/styles/task-manager.css:3643-3646`) — Search placeholders clipped (`:порт..` on Processes at `880px` + `115%`, and unshortened 44-char Startup placeholder), and narrow Processes name column truncated `Adobe Premiere Pro` to `Adobe Premi...` (non-admin CTA sub-claim is `false`: verified `.tm-helper-card` and `.tm-role-pill` are clickable buttons opening the Helper panel with explicit `Включить режим администратора (один раз)` CTA). Verified in PNG & source; patch shortens placeholders (`Поиск: имя, PID…` / `Поиск автозагрузки…` keeping full `title`/`aria-label`) and tightens `<= 960px` numeric columns (`52px 58px 68px 50px`) to return `+28px` to the process name column.
  - `[low]` `[patch]` `06-alttab-grid.png` (`src/styles/alttab.css:358-366, 409-416`) — Browser-preview wireframe app title `.alttab-preview-wire-app` used `--font-mono` on Russian `Терминал` and Card #2 title hugged right edge (identical wireframe sub-claim is `false`: browser-only fallback; live Windows 11 renders DWM thumbnails). Verified in CSS & PNG; patch switches `.alttab-preview-wire-app` to `var(--font-ui)` and adds `padding-right: 4px` on `.alttab-card-foot`.

## Verification

**Commands:**
- `pnpm build` -- expected: exit 0 with `shell-host.css` included in production CSS bundle.
- `pnpm exec tsc --noEmit --noUnusedLocals --noUnusedParameters` -- expected: exit 0.
- `pnpm test` -- expected: all Vitest files pass including `releaseVerification.test.ts`.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust tests pass with zero warnings.
- `node C:\Users\loki2\.claude\skills\impeccable\scripts\detect.mjs --json src` -- expected: zero layout-transition / overshoot-easing defects.
- `pnpm tauri build --no-bundle` -- expected: fresh standalone `src-tauri/target/release/prismbar.exe`.

**Manual checks (if no CLI):**
- Inspect fresh headless Edge PNG captures of every surface + live Windows 11 HITL acceptance checklist confirmed by the user (1-time UAC Helper registration, fullscreen DirectX/Vulkan game focus, OSD/Alt+Tab/Win+V/Explorer/Task Manager, Defender/anti-cheat check, `Ctrl+Alt+Shift+Esc` recovery).
