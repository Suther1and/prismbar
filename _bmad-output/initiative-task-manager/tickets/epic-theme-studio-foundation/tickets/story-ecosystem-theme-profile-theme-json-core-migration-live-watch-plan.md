---
title: 'Ecosystem Theme Profile (theme.json) core, migration, live watcher & bundled Architectural Obsidian typography'
type: 'feature'
ticket: '1'
created: '2026-11-24'
status: 'built'
baseline_revision: 'b064681cfcd1ac14fdb4032cd72af5a771f5a0ac'
route: 'full'
route_source: 'auto'
risk: 'high'
review: 'quick'
review_source: 'pinned'
lenses_ran:
  - quick
review_loop_iteration: 0
followup_review_recommended: true
context:
  - _bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md
  - _bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md
  - _bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md
  - AGENTS.md
warnings:
  - oversized
deferred: []
---

<intent-contract>

## Intent

**Problem:** PrismBar currently persists legacy visual settings inside `config.json` with Indigo glass defaults and system fonts, leaving no shared atomic theme profile for the PrismBar 2.0 ecosystem (`Kapsula`, `Screenshotter`), no live external file sync, and no offline Architectural Obsidian typography.

**Approach:** Stand up the cross-platform Rust `theme_profile` service managing `%APPDATA%\ObsidianShell\theme.json` (atomic writes, schema v1 + 5-group clamping, complete 44-field `resolvedTokens`, unknown-key preservation, automatic first-run legacy migration, corrupt backup + single-toast recovery, and `40 ms`-debounced `notify` 9.0.0 directory watching), retire legacy visual persistence from `config.json`, bundle offline Cyrillic+Latin `Unbounded`, `Manrope`, and `JetBrains Mono` `.woff2` fonts under strict local CSP, and wire live `<= 150 ms` `theme-updated` broadcasts into the frontend Architectural Obsidian CSS token layer.

## Boundaries & Constraints

**Always:**
- `%APPDATA%\ObsidianShell\theme.json` is the sole visual theme persistence authority (`AD-8`); run `theme_profile` startup load/migration *before* `config::load_config()` so legacy visual fields are read before `config.json` can rewrite.
- Persist atomically (`tmp` + `sync_all` + retry-safe `rename`) and preserve unknown keys via `#[serde(flatten)] extra` on root, all 5 groups, `baseFineTune`, and `presets[]`.
- Clamp all numeric fields on read/write to `AD-8` §2 bounds, compute all 44 `resolvedTokens` in Rust with `scrimActive = glass.opacity < 0.70`, `scrimAlpha = 0.76`, `taskbarHeightPx = 52`, and WCAG AA `>= 4.5:1` contrast across all 8 dark bases.
- Keep `src-tauri/src/theme_profile.rs` cross-platform (pure Rust core testable on Windows and macOS CI) and preserve `DeviceEventFilter::Always`, `"resizable": false`, `"dragDropEnabled": false` on all 4 existing windows (`AD-1`, `AD-3`).
- Bundle offline `.woff2` fonts + SIL OFL 1.1 notices locally under strict `default-src 'self'; font-src 'self'` CSP with zero external font URLs (`AD-7`, `AD-10`).
- Disable ambient aura blobs and cursor radial hover spotlights (`AD-8` §2, `DESIGN.md`); keep strictly dark mode and custom `6px` dark scrollbars.

**Never:**
- Store or serialize active visual theme fields in `%APPDATA%\PrismBar\config.json` after migration (`AD-8` §1); keep per-Space tint definitions in `config.json` read-only inside `StartView` without mutating `theme.json`.
- Upgrade `backdrop.rs` to Mica/Acrylic or resize taskbar windows from `58px` to `52px` in `coordinator.rs`/`tauri.conf.json` (owned by Story 1.2) or replace `StartSettingsOverlay` with Style Studio UI (owned by Story 1.3).
- Block low-level hook threads, emit duplicate recovery toasts, or create watcher self-write echo loops.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| First-run defaults | No `theme.json`, no legacy `config.json` | Creates valid `theme.json` atomically: `schemaVersion: 1`, `revision: 1`, `activePresetId: "architectural-obsidian"`, `obsidian` matte `1.0`, Terracotta `#d95826`, exact `AD-8` §2 44 `resolvedTokens`, `scrimActive: false`, `taskbarHeightPx: 52` | Parent dir auto-created; tmp cleaned on IO failure |
| Untouched legacy migration | No `theme.json`; legacy `config.json` has untouched v3 defaults (`obsidian`/`obsidian`/`per_space`/`#818CF8`/`surfaceGradients: true`) | Upgrades cleanly to Architectural Obsidian matte Terracotta defaults and writes `theme.json` | Falls back to `TestBar/config.json` if `PrismBar/config.json` absent |
| Custom legacy migration | No `theme.json`; legacy `config.json` has `carbon`->`oled`, `emerald`->`pine`, `crystal`->`light` (`0.64`/`blur`), `solid`/`matte`->`matte` (`1.0`/`none`), `obsidian`->`frosted` (`0.74`/`blur`), custom accent | Migrates mapped presets and custom accent/gradients into `theme.json` with recomputed `resolvedTokens` | Invalid legacy values fall back safely to valid enums/defaults |
| Clamping & scrim guard | Out-of-range numbers (`opacity: 0.1` / `1.5`, `NaN`, `fontScale: 2.0`, `hueShift: 999`), unknown enums, opacity `0.69` vs `0.70` | Clamps to exact `AD-8` §2 bounds (`0.55..=1.0`, `0.90..=1.15`, etc.); `scrimActive: true` at `0.69`, `false` at `0.70`; `taskbarHeightPx: 52` | Invalid hex falls back to `#d95826` |
| WCAG AA 8-base contrast | All 8 dark bases (`obsidian`, `midnight`, `espresso`, `pine`, `graphite`, `oled`, `basalt`, `amethyst`) + `surfaceScrim` | `inkPrimary`, `inkSecondary`, `inkMuted` (`#9494a3`) achieve `>= 4.5:1` contrast against `bgCanvas`..`bgSurface2` and `surfaceScrim` | Fine-tune lightness clamped to `-0.12..=0.12` dark floor |
| Unknown-key preservation | `theme.json` contains extra keys on root, 5 groups, `baseFineTune`, and `presets[]` | Read -> patch -> atomic save -> reload preserves all unknown keys verbatim | Never strips forward-compatible keys |
| Corrupt `theme.json` recovery | Malformed JSON, empty file, or non-object JSON (`[]`) | Moves/copies corrupt file to `theme.corrupt.<YYYYMMDD-HHMMSS>.json`, writes valid defaults, surfaces one `ThemeRecoveryNotice` consumed once | Appends collision suffix if same-second backup exists |
| External watch & dedupe | External atomic edit to `theme.json` (with or without `revision` bump) vs PrismBar self-write | External change emits normalized `ThemeProfile` within `<= 150 ms` (`40 ms` debounce); self-writes ignored with zero echo loop | Temporary read/sharing error retried cleanly; corrupt external edit triggers backup+recovery |
| Legacy `config.json` retirement | `save_config_to`, `import_config_json`, `set_appearance_settings_ext` | Serialized `config.json` omits all 7 legacy visual keys; visual mutations via `set_appearance_settings` route to `ThemeService` while behavioral clock/start settings stay in `config.json` | Invalid behavioral inputs return Russian error without corrupting config |
| Frontend token & font layer | `applyThemeProfileToDocument`, stale revision event, offline font bundle | Sets all Architectural Obsidian CSS vars + legacy bridge vars + `data-scrim-active` + `data-hover-glow="off"` + `--taskbar-height: 52px`; drops `next.revision < prev.revision`; local `.woff2` fonts load under `font-src 'self'` | SSR/null-document safe; zero external network requests |

</intent-contract>

## Code Map

- `src-tauri/Cargo.toml` -- Add `notify = "9.0.0"` dependency (`architecture-task-manager.md` Stack).
- `src-tauri/tauri.conf.json` -- Extend CSP `app.security.csp` with `font-src 'self'` (`default-src 'self'; font-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'`). Do not change window dimensions/flags (Story 1.2/1.4).
- `src-tauri/src/theme_profile.rs` (new) -- Cross-platform Ecosystem Theme Profile engine: schema v1 structs with `#[serde(flatten)] extra`, 8 bases + 44 `resolvedTokens` computation, clamping, legacy migration, atomic persistence (`SAVE_RENAME_RETRIES`), timestamped corrupt backup + single recovery notice, Windows OS accent registry reader (`parse_windows_accent_abgr`), preset CRUD/import/export helpers, and `notify` `40 ms`-debounced directory watcher with self-write digest deduplication.
- `src-tauri/src/config.rs` -- Retire serialization & mutation of the 7 legacy visual fields (`glass_depth`, `theme_preset`, `accent_mode`, `accent_hex`, `accent_rgb`, `surface_gradients`, `hover_glow`) while keeping behavioral `clock_*`, `start_remember_space`, `default_tile_size`, and Space definitions intact; update legacy appearance unit tests (`config.rs:6835,8292,8410`).
- `src-tauri/src/lib.rs` -- Export `pub mod theme_profile;`; hold `theme: Mutex<ThemeService>` in `AppState`; initialize `ThemeService` *before* `config::load_config()`; start debounced watcher broadcasting `theme-updated` (+ single `theme-recovery-notice` / `SessionAlert` on recovery) to all open windows and syncing `backdrop::set_glass_depth(...)`; add IPC commands `get_theme_profile`, `update_theme_profile`, `reset_theme_profile`, `consume_theme_recovery_notice`; route legacy `set_appearance_settings` visual params to `ThemeService` instead of `config.json`.
- `src-tauri/src/macos/app.rs` -- Mirror `ThemeService` startup init, `get_theme_profile` / `update_theme_profile` / `reset_theme_profile` / `consume_theme_recovery_notice` registration, and `set_appearance_settings` routing so macOS builds remain green.
- `src/assets/fonts/` (new) -- Copy 9 variable `.woff2` subsets (`unbounded-{cyrillic,digits,latin}.woff2`, `manrope-{cyrillic,digits,latin}.woff2`, `jetbrains-mono-{cyrillic,digits,latin}.woff2`) + 3 SIL OFL 1.1 texts (`OFL-Unbounded.txt`, `OFL-Manrope.txt`, `OFL-JetBrainsMono.txt`) from `C:\Users\loki2\Documents\Codex\2026-09-10\email-smtp-check\apps\links\public\fonts\`.
- `src/styles/fonts.css` (new) -- Local `@font-face` declarations for `Unbounded` (`200 900`), `Manrope` (`200 800`), and `JetBrains Mono` (`100 800`) with exact Cyrillic/Digits/Latin `unicode-range` subsets referencing `../assets/fonts/*.woff2`.
- `src/styles/tokens.css` & `src/styles/themes.css` -- Wire Architectural Obsidian `--font-display`/`--font-ui`/`--font-mono`, default `#0e0e11`..`#282831` surface/ink/Terracotta `#d95826` tokens, `--taskbar-height: 52px`, `6px` dark scrollbar (`rgba(244, 244, 246, 0.14)`), all 8 dark bases, `<70%` scrim hooks (`[data-scrim-active="true"]`), motion/reduced-motion/density/radius hooks, and disable ambient aura/hover-glow spotlight rules.
- `src/lib/theme.ts` & `src/lib/theme.test.ts` (new) -- Canonical TypeScript types (`ThemeProfile`, `ResolvedTokens`, `ThemePatch`, `ThemeRecoveryNotice`), 8 curated bases & 6 Kapsula accents, `DEFAULT_THEME_PROFILE`, `shouldApplyThemeUpdate`, `applyThemeProfileToDocument` (setting both Architectural Obsidian `--k-*`/`--bg-*`/`--ink-*` vars and legacy bridge vars), plus comprehensive unit tests.
- `src/lib/ipc.ts` -- Add typed IPC wrappers (`getThemeProfile`, `updateThemeProfile`, `resetThemeProfile`, `consumeThemeRecoveryNotice`).
- `src/main.tsx` -- Import `./styles/fonts.css` before `tokens.css` and `themes.css`; synchronously apply `DEFAULT_THEME_PROFILE`; hydrate via `getThemeProfile()` and subscribe to `theme-updated`; remove legacy `config-updated` -> `applyAppearanceToDocument` call.
- `src/components/StartView.tsx` & `src/components/start/StartSettingsOverlay.tsx` -- Remove `applyAppearanceToDocument(config)` calls that would overwrite `theme.json` tokens; subscribe `StartView` to `theme-recovery-notice` + one-shot `consumeThemeRecoveryNotice()` to show a single Russian recovery toast; keep existing `StartSettingsOverlay` functional via live `ThemeProfile` bridge until Story 1.3 replaces it.
- `src/lib/appearance.ts` & `src/lib/appearance.test.ts` -- Keep legacy helper exports compiling cleanly for `StartSettingsOverlay` and update source-contract assertions for `main.tsx` / `themes.css` / Architectural Obsidian.

## Tasks & Acceptance

**Execution:**
- [x] `src-tauri/Cargo.toml` -- Add `notify = "9.0.0"` -- Enables `ReadDirectoryChangesW` parent-directory watching per `AD-8` and Stack.
- [x] `src-tauri/src/theme_profile.rs` -- Implement canonical `ThemeProfile` v1 schema, clamping, 8-base & 44-field `resolvedTokens` math, WCAG AA helpers, unknown-key preservation, first-run legacy migration, atomic persistence, corrupt backup + single-notice recovery, Windows accent reader, and `40 ms`-debounced `notify` watcher with self-write dedupe + unit tests covering every Rust row of the I/O Matrix -- Delivers single theme authority (`AD-8`).
- [x] `src-tauri/src/config.rs` -- Retire serialization and writes of legacy visual theme fields while preserving behavioral settings and update affected config unit tests -- Prevents dual-authority conflict (`AD-8` §1).
- [x] `src-tauri/src/lib.rs`, `src-tauri/src/macos/app.rs` -- Register `ThemeService` before `config::load_config()`, start watcher broadcasting `theme-updated` + single `theme-recovery-notice`/`SessionAlert` + `backdrop::set_glass_depth`, expose theme IPC commands, and route legacy `set_appearance_settings` visual fields to `ThemeService` -- Connects live `<= 150 ms` sync across all open windows.
- [x] `src/assets/fonts/*`, `src/styles/fonts.css`, `src-tauri/tauri.conf.json` -- Bundle 9 `.woff2` subsets + 3 `OFL-*.txt` notices, declare local `@font-face` rules, and add `font-src 'self'` to CSP -- Guarantees crisp offline `Unbounded`/`Manrope`/`JetBrains Mono` typography (`AD-10`).
- [x] `src/lib/theme.ts`, `src/lib/ipc.ts`, `src/styles/tokens.css`, `src/styles/themes.css` -- Implement live `:root` Architectural Obsidian token applicator, revision guard, IPC wrappers, 8-base + `<70%` scrim + motion/reduced-motion + `6px` dark scrollbar CSS hooks, and suppress aura/spotlight slop -- Binds live `theme.json` updates to the shared renderer.
- [x] `src/main.tsx`, `src/components/StartView.tsx`, `src/components/start/StartSettingsOverlay.tsx`, `src/lib/appearance.ts` -- Hydrate theme from `getThemeProfile()` + `theme-updated`, consume single recovery toast once in `StartView`, remove `config-updated` visual overwrites, and bridge existing Settings until Story 1.3 -- Ensures zero visual authority drift.
- [x] `src/lib/theme.test.ts`, `src/lib/appearance.test.ts` -- Add Vitest unit tests covering all frontend rows of the I/O Matrix, font bundle/CSP contracts, and update legacy assertions -- Proves Matrix compliance.

**Acceptance Criteria:**
- Given a clean environment without `theme.json` or with a legacy PrismBar/`TestBar` `config.json`, when PrismBar initializes `ThemeService`, then `%APPDATA%\ObsidianShell\theme.json` is written atomically with valid `schemaVersion: 1`, `revision: 1`, migrated custom presets (`carbon`->`oled`, `emerald`->`pine`) or upgraded Architectural Obsidian matte Terracotta defaults, all 44 `resolvedTokens`, preserved unknown keys, and `config.json` no longer stores active visual theme fields.
- Given a corrupted `theme.json` on disk, when PrismBar initializes or watches `theme.json`, then the broken file is preserved as `theme.corrupt.<YYYYMMDD-HHMMSS>.json`, defaults are atomically restored, and exactly one non-blocking Russian recovery toast is delivered without repeating.
- Given open PrismBar webviews, when `theme.json` is modified externally on disk, then the debounced directory watcher broadcasts `theme-updated` within `<= 150 ms` and `:root` Architectural Obsidian CSS tokens (including `data-scrim-active="true"` when `opacity < 0.70`) update without self-write loops.
- Given PrismBar rendered completely offline under strict CSP (`font-src 'self'`), when inspected in the live browser preview, then Cyrillic and Latin text render cleanly in bundled `Unbounded`, `Manrope`, and `JetBrains Mono` with Architectural Obsidian matte dark tokens, `6px` dark scrollbars, and zero console/CSP errors.

## Implementation Notes

- **Complete `AD-8` §2 `resolvedTokens` alignment (45 fields):** `architecture-task-manager.md` §2 defines 45 concrete `ResolvedTokens` fields (`bgCanvas`, `bgRail`, `bgSurface1`, `bgSurface2`, `bgSurface3`, `bgElevated`, `surfaceScrim`, `scrimAlpha`, `scrimActive`, `surfaceRgbHi`, `surfaceRgbLo`, `borderHairline`, `borderStrong`, `inkPrimary`, `inkSecondary`, `inkMuted`, `inkDisabled`, `accentHex`, `accentRgb`, `accentBtnHex`, `accentBtnHoverHex`, `accentHoverHex`, `accentSoft`, `accentBorder`, `accentFocus`, `okHex`, `okInk`, `warnHex`, `warnInk`, `dangerHex`, `dangerInk`, `infoHex`, `infoInk`, `radiusXsPx`, `radiusSmPx`, `radiusMdPx`, `radiusLgPx`, `radiusXlPx`, `radiusModalPx`, `radiusChassisPx`, `rowHeightPx`, `densityScale`, `fontScale`, `motionDurationScale`, `taskbarHeightPx`). Both [theme_profile.rs](../../../../../src-tauri/src/theme_profile.rs) and [theme.ts](../../../../../src/lib/theme.ts) implement all 45 fields verbatim with exact camelCase serde keys (explicitly naming `bgSurface1`/`bgSurface2`/`bgSurface3`).
- **Offline font bundle sourcing (`@fontsource-variable/*`):** Instead of copying from an external directory outside the repository, the official SIL OFL 1.1 variable font subsets for `Unbounded`, `Manrope`, and `JetBrains Mono` were obtained via temporary installation of `@fontsource-variable/unbounded`, `@fontsource-variable/manrope`, and `@fontsource-variable/jetbrains-mono` (removed afterwards so `package.json` stays clean). Each package bundles full Latin + digits + ASCII symbols inside its `latin` subset and full Cyrillic inside its `cyrillic` subset (`6` `.woff2` files + `3` `OFL-*.txt` notices in [src/assets/fonts/](../../../../../src/assets/fonts/)), declared in [fonts.css](../../../../../src/styles/fonts.css).
- **Coordinator CSP invariant update:** Updated `tauri_conf_json_hardening_invariants` in [coordinator.rs](../../../../../src-tauri/src/coordinator.rs) to assert the extended offline font CSP (`default-src 'self'; font-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'`).
- **Live browser visual check:** Served production `dist/` via `vite preview` and verified `/?view=start` and `/?view=taskbar`: all 6 `.woff2` font faces loaded locally with `externalResources: []`, Architectural Obsidian `#0e0e11` canvas + `#d95826` Terracotta accent, `--taskbar-height: 52px`, `data-hover-glow="off"`, `.start-aura`/`.tb-sheen` hidden (`display: none`), custom `6px` dark scrollbar CSS active, and `< 70%` scrim live toggle setting `obs-scrim-surface` to `0.76` alpha.
- **Implementer handoff note:** The full-route subagent timed out on write/command permission prompts in this host environment, so implementation edits and verification commands were completed directly in the parent session per Step 3 ("finish any unfinished work reported by the implementing subagent before proceeding").

## Plan Change Log

## Review Triage Log

### 2026-11-24 — Review pass
- verdicts: 4 findings — high 2, medium 2, low 0, false 0, maybe-false 0
- findings:
  - `[high]` `[patch]` `StartView.tsx` dropped initial `getThemeProfile()` hydration whenever disk `theme.json` had `revision: 1` (e.g. first-run custom legacy migration) — verified real (`themeProfile` state started at `DEFAULT_THEME_PROFILE` with `revision: 1`, so `shouldApplyThemeUpdate(prev, profile)` rejected `1 > 1`); patched with `hydratedThemeRef = useRef<ThemeProfile | null>(null)` and `applyIncomingTheme` helper mirroring `main.tsx`.
  - `[high]` `[patch]` `StartView.tsx` consumed and expired the corrupt `theme.json` recovery toast unseen while the pre-warmed `start` window was hidden (`visible: false`) — verified real (mount `useEffect` immediately called `consumeThemeRecoveryNotice()` and expired `.start-toast` in `2600 ms` inside the hidden chassis); patched to defer `consumeThemeRecoveryNotice()` and queue `theme-recovery-notice` while `!startActiveRef.current`, flushing visibly once when `anim.phase === 'open'`.
  - `[medium]` `[patch]` `ThemePatch.active_preset_id: Option<Option<String>>` in `theme_profile.rs` could not deserialize JSON `{"activePresetId": null}` over IPC — verified real (derived `Deserialize` mapped JSON `null` to outer `None`); patched with `#[serde(default, deserialize_with = "deserialize_double_option")]` and added unit test `theme_patch_json_deserializes_explicit_null_active_preset_id`.
  - `[medium]` `[patch]` `applyThemeProfileToDocument` in `theme.ts` left stale inline `--accent` / `--accent-rgb` on `:root` after switching `accent.mode` from `custom` to `per_space` — verified real (`if (profile.accent.mode === 'custom')` skipped updating `:root` fallback properties); patched to write `--accent` and `--accent-rgb` unconditionally on `:root` (letting `.start-root[data-space]` override locally in `per_space` mode) and added Vitest regression check in `theme.test.ts`.

## Auto Run Result

- **Summary:** Implemented Story 1.1 (`Ecosystem Theme Profile (theme.json) core, migration, live watcher & bundled Architectural Obsidian typography`) per `AD-8`..`AD-10`, `DESIGN.md`, and `EXPERIENCE.md`. Added the cross-platform Rust `theme_profile` engine managing `%APPDATA%\ObsidianShell\theme.json` atomically with Schema v1 clamping, all 45 `resolvedTokens`, unknown-key preservation, automatic first-run legacy migration (`PrismBar` → `TestBar` fallback), timestamped corrupt backups (`theme.corrupt.<YYYYMMDD-HHMMSS>.json`) + single visible recovery toast, and a `40 ms`-debounced `notify` 9.0.0 directory watcher with self-write deduplication; retired the 7 legacy visual fields from `config.json`; bundled offline Cyrillic+Latin variable `.woff2` subsets + SIL OFL 1.1 notices for `Unbounded`, `Manrope`, and `JetBrains Mono` under strict `font-src 'self'` CSP; and wired live `theme-updated` hydration into the Architectural Obsidian CSS token layer across all shell views.
- **Files Changed:**
  - [src-tauri/Cargo.toml](../../../../../src-tauri/Cargo.toml) & [src-tauri/Cargo.lock](../../../../../src-tauri/Cargo.lock) — Added `notify = "9.0.0"` dependency.
  - [src-tauri/tauri.conf.json](../../../../../src-tauri/tauri.conf.json) — Extended CSP with `font-src 'self'` (zero external origins).
  - [src-tauri/src/theme_profile.rs](../../../../../src-tauri/src/theme_profile.rs) — New cross-platform Ecosystem Theme Profile core, 45 `resolvedTokens`, clamping, WCAG AA 8-base contrast, legacy migration, atomic persistence, corrupt backup + single recovery notice, `deserialize_double_option` for `activePresetId: null`, Windows accent helper, `40 ms`-debounced watcher with self-write dedupe, and 8 unit tests.
  - [src-tauri/src/config.rs](../../../../../src-tauri/src/config.rs) — Retired the 7 legacy visual theme fields from `TestBarConfig` and updated unit tests to assert `config.json` never serializes them.
  - [src-tauri/src/lib.rs](../../../../../src-tauri/src/lib.rs) & [src-tauri/src/macos/app.rs](../../../../../src-tauri/src/macos/app.rs) — Initialized `ThemeService::load_or_init()` before `config::load_config()`, started live theme watcher broadcasting `theme-updated` / `theme-recovery-notice` and syncing backdrop depth, added 4 theme IPC commands, and routed legacy `set_appearance_settings` visual parameters to `ThemeService`.
  - [src-tauri/src/coordinator.rs](../../../../../src-tauri/src/coordinator.rs) — Updated `tauri_conf_json_hardening_invariants` CSP assertion to include `font-src 'self'`.
  - [src/assets/fonts/](../../../../../src/assets/fonts/) — Bundled 6 offline Cyrillic+Latin variable `.woff2` font files (`unbounded`, `manrope`, `jetbrains-mono`) + 3 `OFL-*.txt` SIL OFL 1.1 license notices.
  - [src/styles/fonts.css](../../../../../src/styles/fonts.css) — Local `@font-face` declarations with Cyrillic and Latin+Digits+Symbols `unicode-range` subsets.
  - [src/styles/tokens.css](../../../../../src/styles/tokens.css) & [src/styles/themes.css](../../../../../src/styles/themes.css) — Architectural Obsidian default dark palette (`#0e0e11` + `#d95826` Terracotta), bundled font variables, 8 dark bases (+ legacy aliases), opt-in glass modes, `< 70%` WCAG AA scrim rule, `6px` dark scrollbar, motion/reduced-motion rules, and permanent suppression of ambient aura blobs & cursor hover spotlights.
  - [src/lib/theme.ts](../../../../../src/lib/theme.ts) & [src/lib/ipc.ts](../../../../../src/lib/ipc.ts) — Typed `ThemeProfile`/`ResolvedTokens`/`ThemePatch`/`ThemeRecoveryNotice`, monotonic revision guard, `:root` Architectural Obsidian + legacy bridge token applicator, and 4 typed IPC wrappers.
  - [src/main.tsx](../../../../../src/main.tsx), [src/components/StartView.tsx](../../../../../src/components/StartView.tsx), [src/components/start/StartSettingsOverlay.tsx](../../../../../src/components/start/StartSettingsOverlay.tsx) — Switched startup hydration to `getThemeProfile()` + `theme-updated`, removed `config-updated` visual overwrites, fixed initial `revision: 1` hydration and visible-on-open single recovery toast delivery, and bridged Settings display to live `themeProfile` until Story 1.3.
  - [src/lib/theme.test.ts](../../../../../src/lib/theme.test.ts) & [src/lib/appearance.test.ts](../../../../../src/lib/appearance.test.ts) — Added comprehensive Vitest suite covering all frontend I/O Matrix rows, font/CSP contracts, and updated legacy appearance assertions.
- **Review Findings Breakdown:**
  - Patched by verdict: `high: 2`, `medium: 2`, `low: 0` (4 total patches applied: initial `revision: 1` hydration in `StartView.tsx`, deferred visible-on-open recovery toast delivery in `StartView.tsx`, explicit JSON `null` deserialization for `ThemePatch.active_preset_id` in `theme_profile.rs`, and unconditional `:root` fallback `--accent`/`--accent-rgb` sync in `theme.ts`).
  - Deferred: none (`0`).
  - Rejected: none (`0`).
- **Follow-up Review Recommendation:** `true` (first pass patched `high: 2`, `medium: 2`, `low: 0`; specific unverified risk: real Windows desktop WebView2 hidden-to-open transition timing for the patched `StartView.tsx` recovery toast `anim.phase === 'open'` hook has not been exercised in a packaged Win32 `.exe` run yet — verify live on Windows during Story 1.2/Epic 1 release testing).
- **Verification Performed:**
  - `pnpm build` — PASS (`tsc && vite build`, 0 errors, emitted all 6 `.woff2` bundles in `dist/assets/`).
  - `pnpm test` — PASS (`11/11` test files, `154/154` tests passed).
  - `cargo test --manifest-path src-tauri/Cargo.toml` — PASS (`251` passed, `0` failed, `2` ignored, 0 new warnings).
  - Live browser visual inspection (`vite preview` serving production `dist/` on `/?view=start` and `/?view=taskbar`) — PASS: all bundled `.woff2` subsets loaded locally (`externalResources: []`), Architectural Obsidian matte `#0e0e11` + `#d95826` tokens active, `--taskbar-height: 52px`, `.start-aura` / `.tb-sheen` hidden (`display: none`), `< 70%` scrim live toggle verified (`0.76` alpha).
  - Matrix Test Audit — PASS: all 10 rows of `<intent-contract>` I/O & Edge-Case Matrix covered by passing Rust and Vitest tests.
- **Residual Risks:**
  - Native Windows `backdrop.rs` still maps Architectural Obsidian glass modes through the legacy `set_glass_depth` bridge until Story 1.2 upgrades `backdrop.rs` to full Mica/Acrylic/dynamic corner radius and resizes taskbar windows to `52px`.
  - macOS runtime compilation (`src-tauri/src/macos/app.rs`) mirrors `lib.rs` structurally and should be verified on a macOS CI runner when shipping macOS artifacts.

## Design Notes

- **8 Curated Dark Bases (`canvas`, `rail`, `s1`, `s2`, `s3`):**
  - `obsidian`: `#0e0e11`, `#121216`, `#17171c`, `#1f1f26`, `#282831`
  - `midnight`: `#0b101b`, `#0e1422`, `#131a29`, `#1b2438`, `#24304a`
  - `espresso`: `#130f0d`, `#171210`, `#1d1714`, `#271f1b`, `#332924`
  - `pine`: `#0b1310`, `#0e1714`, `#131e19`, `#1a2822`, `#23342c`
  - `graphite`: `#16161a`, `#1a1a20`, `#202026`, `#292932`, `#33333e`
  - `oled`: `#050507`, `#0a0a0d`, `#101014`, `#18181f`, `#21212b`
  - `basalt`: `#111318`, `#14171d`, `#1a1d24`, `#222630`, `#2c313d`
  - `amethyst`: `#13101a`, `#16131f`, `#1d1827`, `#272034`, `#322942`
- **Glass Preset Default Opacities:** `matte` -> `1.0` (`none`), `light` -> `0.88` (`blur`), `frosted` -> `0.74` (`blur`), `liquid` -> `0.62` (`blur`). Legacy `crystal` migrates to `light` (`0.64`, `blur`), `obsidian` -> `frosted` (`0.74`, `blur`), `solid`/`matte` -> `matte` (`1.0`, `none`).
- **Watcher Self-Write Dedupe:** Track `(last_written_revision, last_written_hash)` in `ThemeService`. When the `40 ms`-debounced `notify` watcher reads `theme.json`, skip if bytes hash matches `last_written_hash`; otherwise parse/clamp/recompute `resolvedTokens`, bump `revision = parsed.revision.max(current.revision + 1)` if external edit didn't bump revision, and broadcast `theme-updated`.
- **Single Recovery Toast:** Store `pending_recovery: Option<ThemeRecoveryNotice>` in `ThemeService`; emit `theme-recovery-notice` on runtime watcher corruption and allow `StartView` to call `consume_theme_recovery_notice()` once at mount (returning `Option` and clearing atomically) so startup corruption always yields exactly 1 toast.

## Verification

**Commands:**
- `pnpm build` -- expected: TypeScript check (`tsc`) and Vite production bundle succeed with 0 errors and emit bundled `.woff2` assets in `dist/assets/`.
- `pnpm test` -- expected: All Vitest suites (including new `src/lib/theme.test.ts` and updated `src/lib/appearance.test.ts`) pass with 0 skipped/failed tests.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: All Rust unit tests (including `theme_profile::tests::*` and updated `config::tests::*`) pass with 0 errors and 0 new warnings.

**Manual checks (if no CLI):**
- Live browser preview (`pnpm dev` via `preview_open` + `preview_snapshot` + `preview_evaluate`) verifying bundled `Unbounded`/`Manrope`/`JetBrains Mono` loaded via `document.fonts`, Architectural Obsidian default matte `#0e0e11` + Terracotta `#d95826` tokens, `<70%` scrim attribute toggle, dark scrollbars, and zero console/network/CSP errors.
