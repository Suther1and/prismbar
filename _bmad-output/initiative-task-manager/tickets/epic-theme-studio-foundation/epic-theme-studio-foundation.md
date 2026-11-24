---
type: epic
title: "Профиль темы экосистемы, Студия стиля и фундамент PrismBar 2.0"
parent: initiative-task-manager
covers: [R1, R2, R3, R11]
sources: [_bmad-output/initiative-task-manager/initiative-task-manager.md]
companions: [_bmad-output/initiative-task-manager/prd-task-manager/addendum.md, _bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md, _bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md, _bmad-output/initiative-testbar/architecture-testbar/architecture-testbar.md, _bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md]
after: []
refined: true
risk: high
---

# Профиль темы экосистемы, Студия стиля и фундамент PrismBar 2.0

## Description

Establish the unified **Architectural Obsidian** visual and shell foundation for **PrismBar 2.0**: deliver the atomic, versioned, forward-compatible **Профиль темы экосистемы** (`%APPDATA%\ObsidianShell\theme.json`) with automatic migration from live PrismBar/legacy config and live `<= 150 ms` cross-window sync; bundle local `Unbounded`, `Manrope`, and `JetBrains Mono` typography; upgrade the backdrop engine to default opaque **Матовый** with opt-in glassmorphism (`55%–100%` + Windows `Mica`/`Acrylic` + `< 70%` automatic dark scrim); restyle all 4 existing PrismBar windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`) while locking the taskbar capsule at `52px`; replace legacy Appearance controls with the progressive-disclosure **Студия стиля**; and establish the reusable frameless multi-window shell host and centralized non-blocking global hotkey router (`Win`, `Win+E`, `Ctrl+Shift+Esc`, `Alt+Tab`, `Win+V`, emergency `Ctrl+Alt+Shift+Esc`).

## Outcome

Artyom customizes dark bases, materials, Terracotta/custom accents, geometry, and motion once in **Студия стиля**, watches all 4 PrismBar windows update synchronously within `<= 150 ms` in Kapsula's Architectural Obsidian aesthetic with a self-sufficient `theme.json` ready for `Kapsula` and `Screenshotter`, and has a verified multi-window/hotkey foundation ready for Epics 2–4.

## Requirements

- **R1 (parent R1):** Persist one atomic, versioned, forward-compatible **Профиль темы экосистемы** (`%APPDATA%\ObsidianShell\theme.json` with `schemaVersion`, monotonic `revision`, complete `resolvedTokens` sufficient for external **Экосистема** apps, unknown-key preservation, automatic first-run migration from live PrismBar/legacy config aliasing `carbon`→`oled` and `emerald`→`pine`, timestamped corrupt-file backup with single-toast default recovery, and debounced disk watching) broadcasting live updates across all open PrismBar windows in `<= 150 ms`.
- **R2 (parent R2):** Support the complete 5-group dark-only **Architectural Obsidian** parameter model: 8 curated 2-tone dark bases (`Обсидиан`, `Полночь`, `Эспрессо`, `Хвоя`, `Графит`, `OLED`, `Базальт`, `Аметист`) with collapsible base fine-tuning (`Тон / Оттенок / Яркость`), opt-in glassmorphism (opaque **Матовый** `100%` default; **Лёгкое** / **Матовое стекло** / **Жидкое** + native Windows `Mica`/`Acrylic`, continuous `55%–100%` opacity, automatic `< 70%` dark scrim enforcing `>= 4.5:1` WCAG AA contrast), opt-in surface contrast/border/gradient/bevel/accent-glow fine-tuning with clean matte defaults (zero ambient aura blobs or cursor radial hover spotlights), accent system (**Терракота** `#d95826` default + 5 other curated Kapsula swatches, continuous rainbow Hue slider, `#HEX` input, PrismBar per-space mode, Windows OS accent sync, 3 semantic metric palettes), geometry/density (`Чёткий`/`Стандарт`/`Мягкий`, `Компактная`/`Комфортная`/`Просторная`, `fontScale` `90%–115%`), and motion profiles (`Плавная пружина`/`Быстрый отклик`/`Без анимаций`, `speedScale`, tactile press toggle, automatic `prefers-reduced-motion`).
- **R3 (parent R2):** Deliver the focused 2-column **Студия стиля** (`<= 6` top-level controls by default + collapsible «Тонкая настройка» and «Тонкая настройка базы», instant live multi-module preview of `52px` PrismBar dock, Explorer, Task strip, and OSD with zero drag lag plus explicit ecosystem snapshot sync, custom **Пресеты стиля** create/rename/delete/switch, JSON file export/import, and 1-click undoable reset) replacing legacy Appearance settings in PrismBar Settings and callable as a shared surface from **Obsidian Explorer** and **Obsidian Task Manager**.
- **R4 (parent R3):** Bundle local Cyrillic+Latin `.woff2` subsets for `Unbounded`, `Manrope`, and `JetBrains Mono` under strict local CSP, upgrade the backdrop service for opaque Matte default, opt-in glass/`Mica`/`Acrylic`, continuous opacity, and dynamic `radiusProfile` corners (removing dead SWCA fallback rules), and restyle all 4 existing PrismBar windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`) to **Architectural Obsidian** while enforcing the locked `52px` taskbar capsule height, 6-column tray overflow, and custom `6px` dark scrollbars.
- **R5 (parent R3):** Extend the window coordinator, shell capabilities, and global hook infrastructure with reusable frameless multi-window lifecycle support (custom borderless resize hit-testing without `WS_THICKFRAME` artifacts, multi-monitor + `dpi * TextScaleFactor` sizing/persistence with primary-monitor disconnect fallback, hidden-window idle suspension pausing polling and CSS animations) and a centralized non-blocking global hotkey router (`Win`, `Win+E`, `Ctrl+Shift+Esc`, `Alt+Tab`, `Win+V`) preserving `AD-3` hook safety and guaranteed `Ctrl+Alt+Shift+Esc` / process-exit release.
- **R6 (parent R11):** Verify Epic 1's theme sync latency (`<= 150 ms`), WCAG AA contrast (`>= 4.5:1` across all 8 bases and `< 70%` scrim), `100%–225%` DPI + `TextScaleFactor` scaling, rendered UI state & anti-slop compliance (`impeccable` / Playwright) across all 4 PrismBar windows and **Студия стиля**, automated Rust + Vitest coverage, and standalone `PrismBar` `.exe` build.

## Constraints

- **C1 (parent C1):** Zero DLL injections or `explorer.exe` memory reads; zero blocking I/O or IPC on low-level hook threads (`AD-3`); keep `DeviceEventFilter::Always`; release all hotkeys immediately on exit or `Ctrl+Alt+Shift+Esc`.
- **C2 (parent C2):** Strictly dark-only **Architectural Obsidian** (`DESIGN.md`, `EXPERIENCE.md`) — zero light theme, zero emoji, zero tutorial banners, zero white scrollbars, zero ambient aura blobs, cursor radial hover spotlights, neon halos, or vertical hover jumps; taskbar height strictly `52px`.
- **C3 (parent C4, C5):** Keep `"resizable": false` and `"dragDropEnabled": false` on the 4 existing shell windows (`AD-1`); keep strict local CSP (`default-src 'self'`) with bundled offline `.woff2` fonts; zero full-document config overwrites (`AD-4`).

## Done when

1. `pnpm build`, `pnpm test`, `cargo test --manifest-path src-tauri/Cargo.toml`, and `pnpm tauri build` pass with zero errors and produce a working standalone `PrismBar` `.exe`.
2. `%APPDATA%\ObsidianShell\theme.json` migrates live PrismBar/legacy config cleanly (including `carbon`→`oled` and `emerald`→`pine`), writes atomically with `resolvedTokens` and unknown-key preservation, recovers safely from corrupted JSON with backup + single toast, and propagates external edits or **Студия стиля** drags to all open PrismBar windows in `<= 150 ms`.
3. **Студия стиля** replaces legacy Appearance controls in PrismBar Settings with `<= 6` top-level controls, collapsible «Тонкая настройка» / «Тонкая настройка базы», live multi-module preview, working custom **Пресеты стиля**, JSON import/export, and undoable reset.
4. All 4 existing PrismBar windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`) render in Architectural Obsidian with bundled `Unbounded`/`Manrope`/`JetBrains Mono`, locked `52px` taskbar height, `< 70%` scrim guard, dark scrollbars, and zero visual regressions verified via rendered UI audit (`impeccable` / Playwright).
5. Centralized non-blocking hotkey router and frameless multi-window shell host are verified by automated tests and cleanly release every hotkey on exit or `Ctrl+Alt+Shift+Esc`.

## Boundaries

- **Owns:** Shared Ecosystem Theme Profile (`theme.json`) service & watcher, legacy appearance migration, bundled local typography, Architectural Obsidian shared CSS token layer, upgraded backdrop engine, Architectural Obsidian restyle of the 4 existing PrismBar windows, **Студия стиля** UI, PrismBar Settings appearance replacement, centralized global hotkey router, and reusable frameless multi-window shell host.
- **Belongs to siblings:** **Obsidian Explorer** (`epic-obsidian-explorer`), **Привилегированный помощник** / **Obsidian Task Manager** / telemetry-network consolidation (`epic-obsidian-task-manager`), `Alt+Tab` / `OSD` / `Win+V` Clipboard overlays and final full-suite release sign-off (`epic-system-overlays-release`), and external repo consumers (`Kapsula`, `Screenshotter`).

## References

- parent — `_bmad-output/initiative-task-manager/initiative-task-manager.md`, sections Requirements (`R1`, `R2`, `R3`, `R11`), Constraints (`C1`–`C5`), Notes
- companion — `_bmad-output/initiative-task-manager/prd-task-manager/addendum.md`, sections 1 (Theme Profile Contract) and 5 (Windowing & Backdrop)
- design — `_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md`, Colors, Typography, Layout & Spacing, Elevation & Motion, Shapes, Components (`shell-window`, `segmented-control`, `obsidian-slider`, `base-swatch-tile`)
- design — `_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md`, Foundation, IA (`Студия стиля`), Component Patterns, State Patterns
- design — `_bmad-output/initiative-task-manager/ux-task-manager/mockups/01-style-studio.html`, interactive visual reference (spines win on conflict)
- architecture — `_bmad-output/initiative-testbar/architecture-testbar/architecture-testbar.md`, invariants `AD-1`, `AD-3`, `AD-4`, `AD-6`, `AD-7`
- architecture — `_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md`, invariants `AD-8`, `AD-9`, `AD-10`, `AD-11`, `AD-15`

## Notes

- Decision: 2026-11-24 — Tracer bullet is entry `1` ("Ecosystem Theme Profile (theme.json) core, migration, live watcher & bundled Architectural Obsidian typography"): proves atomic `theme.json` persistence, migration, `resolvedTokens`, bundled typography, and live `:root` token application end-to-end first.
- Decision: 2026-11-24 — Stories `1.1 -> 1.2 -> 1.3 -> 1.4 -> 1.5` run sequentially because they share theme tokens, backdrop/window orchestration, and PrismBar Settings surfaces.
- Decision: 2026-11-24 — Taskbar height is locked at `52px` per `PRD FR-25`, `DESIGN.md`, `EXPERIENCE.md`, and `AGENTS.md` (Story `1.2` aligns legacy `58px` code to `52px`).
- Decision: 2026-11-24 — `DESIGN.md` supersedes PRD v1 defaults: 6 curated Kapsula accent swatches (plus rainbow Hue, `#HEX`, per-space, Windows OS sync) replace the legacy 10-swatch set; ambient aura blobs and cursor radial hover spotlights are dropped; `Тон / Оттенок / Яркость` base fine-tuning is added under collapsible «Тонкая настройка базы».
- Decision: 2026-11-24 — Includes closing pure-cleanup `Refactor sweep` (entry `5`) with `covers = []`; each feature story (`1.1`–`1.4`) carries its own functional and rendered UI verification.
- Brownfield paths for builders (informational): `src-tauri/src/config.rs`, `src-tauri/src/backdrop.rs`, `src-tauri/src/coordinator.rs`, `src-tauri/src/win_shell.rs`, `src-tauri/src/lib.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src/lib/appearance.ts`, `src/components/ObsidianSlider.tsx`, `src/components/start/StartSettingsOverlay.tsx`, `src/styles/tokens.css`, `src/styles/themes.css`.
- High-risk check: Verify `theme.json` atomic replacement under concurrent external edits produces zero partial reads, and verify `Ctrl+Alt+Shift+Esc` immediately releases every centralized hotkey arm back to Windows without stuck modifiers.
