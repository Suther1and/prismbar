---
type: epic
title: "Переключатель окон (Alt+Tab), Системные плашки (OSD), Буфер обмена (Win+V) и релиз PrismBar 2.0"
parent: initiative-task-manager
covers: [R10, R11]
sources: [_bmad-output/initiative-task-manager/initiative-task-manager.md]
companions: [_bmad-output/initiative-task-manager/prd-task-manager/addendum.md, _bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md, _bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md, _bmad-output/initiative-testbar/architecture-testbar/architecture-testbar.md, _bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md]
after: []
refined: true
risk: high
---

# Переключатель окон (Alt+Tab), Системные плашки (OSD), Буфер обмена (Win+V) и релиз PrismBar 2.0

## Description

Complete the **PrismBar 2.0** daily Windows 11 shell by delivering the three lightweight, instant **Architectural Obsidian** system overlays subscribed to live `theme.json` sync (`<= 150 ms`) and scaled across `100%–225%` DPI + `TextScaleFactor` inside the shared PrismBar host — **Переключатель окон** (`Alt+Tab` `<= 40 ms` with live DWM thumbnails and elevated-window support), dedicated non-focus-stealing **Системные плашки (OSD)** (`WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST` across Volume, Brightness, Layout, Caps/NumLock, and SMTC Media), and Kapsula-HUD **Буфер обмена** (`Win+V` `<= 50 ms` with PNG screenshot history up to 50 items / 80 MB and `Shift+Enter` plain-text paste) — followed by Epic 4 cleanup and the final cross-suite **PrismBar 2.0** NFR/anti-slop release verification and standalone `.exe` delivery.

## Outcome

Every micro-interaction of the Windows 11 day (`Alt+Tab`, volume/brightness/layout/media OSD, and `Win+V` text/screenshot paste) responds instantaneously in **Architectural Obsidian** without stealing game focus, while the complete **PrismBar 2.0** suite ships as one verified standalone Windows 11 `PrismBar` `.exe` meeting every `SM-1`–`SM-4` and `SM-C1`–`SM-C3` gate.

## Requirements

- **R1 (parent R10):** Deliver **Переключатель окон** on `Alt+Tab` and `Alt+Shift+Tab` (`<= 40 ms` via pre-warmed `alttab` overlay, Epic 1 centralized hotkey router, live `theme.json` sync `<= 150 ms`, `100%–225%` DPI + `TextScaleFactor` layout, and Epic 3 Elevated Helper relay for admin windows; instant fallback to native Windows `Alt+Tab` on exit or `Ctrl+Alt+Shift+Esc`): MRU window Z-order tracking, live DWM thumbnail previews (with graceful minimized fallback), native icons and titles in a matte Architectural Obsidian grid (`alttab-card`, zero vertical hover lift), keyboard (`Tab`/`Shift+Tab`/arrows), mouse, and scroll-wheel selection, immediate activation on `Alt` release, cancel on `Esc`, in-place window closing via middle-click or hover/focus `×`, and Settings options for «Только текущий монитор / Все мониторы» and compact list mode.
- **R2 (parent R10):** Deliver dedicated non-focus-stealing **Системные плашки (OSD)** via a pre-warmed `osd` overlay (`WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST`, `248×48px` Architectural Obsidian capsule subscribed to live `theme.json` `<= 150 ms` and scaled across `100%–225%` DPI + `TextScaleFactor`, migrating volume OSD off the shared `flyout` to eliminate preemption conflicts while preserving in-place `sound` flyout scroll updates): wire OS triggers for Volume/Mute (WASAPI push callback, hardware volume keys, and taskbar scroll wheel), Hardware Brightness (where supported), Keyboard Layout (`RU`/`EN`), `CapsLock` / `NumLock` state changes, and SMTC Media track changes (mini cover art + title); add per-category enable/disable toggles and screen placement (bottom-center above taskbar default / top-center / corner) in Settings, with smooth `scaleX` progress bar and `1.2–1.8s` auto-hide honoring motion profiles and `prefers-reduced-motion`.
- **R3 (parent R10):** Deliver the Kapsula-HUD **Буфер обмена** on `Win+V` (`<= 50 ms`, pre-warmed `364×488px` `clipboard` overlay wired via Epic 1's centralized `Win+V` router, subscribed to live `theme.json` `<= 150 ms`, anchored near cursor or centered on active monitor across `100%–225%` DPI + `TextScaleFactor`, instant native Windows fallback on exit or `Ctrl+Alt+Shift+Esc`): extend the continuous clipboard listener with PNG-compressed image/screenshot capture (configurable history ceiling, default `50` entries / `80 MB` memory cap, storing pinned binary screenshots outside main config), preserve private password-manager filtering, support instant text search, `SegmentedControl` filter (`Всё / Закреплённые / Картинки`), rich previews (URL, code, `#HEX` color swatch, screenshot thumbnail), `↑`/`↓` keyboard navigation, `Enter`/click paste into prior active window, `Shift+Enter` plain-text paste without formatting, inner-SVG-pop Pin toggle protecting snippets from 1-click «Очистить незакреплённые», and seamless history sync with PrismBar Start's clipboard widget.
- **R4 (parent R11):** Execute final whole-suite **PrismBar 2.0** end-to-end verification and standalone Windows 11 `.exe` release packaging: confirm all `SM-1`–`SM-3` and `SM-C1`–`SM-C3` latency/CPU/RAM/FPS/contrast/DPI gates (`Alt+Tab <= 40 ms`, `Win+V <= 50 ms`, QuickLook `<= 60 ms`, `Win+E` & `Ctrl+Shift+Esc <= 80 ms`, live `theme.json` sync `<= 150 ms`, `< 0.5%` hidden CPU, `<= 140 MB` delta RAM, `<= 3%` open Task Manager CPU, `<= 15 MB`/24h RSS soak, `< 1%` dropped frames on `10,000+` files & `300+` processes, `100%–225%` DPI + `TextScaleFactor`, forced-kill watchdog recovery, `Ctrl+Alt+Shift+Esc` full recovery, un-elevated child app launches under Helper, zero `WinRing0`, and live Windows UAC/fullscreen-game/Defender acceptance), run final cross-module `impeccable` visual/anti-slop audit across all surfaces, pass `pnpm build`, `pnpm test`, `cargo test`, and deliver the verified standalone `PrismBar` `.exe` (`pnpm tauri build`).

## Constraints

- **C1 (parent C1, C4):** `osd` window MUST remain strictly `WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST` so fullscreen games and text editors never lose focus; `alttab`, `osd`, and `clipboard` are registered in window capabilities without mutating `AD-1` invariants on the 4 existing shell windows; all hotkeys (`Alt+Tab`, `Win+V`, etc.) release immediately on exit or `Ctrl+Alt+Shift+Esc`.
- **C2 (parent C2):** Strict Architectural Obsidian (`DESIGN.md`, `EXPERIENCE.md`, `04-overlays-alttab-osd-clipboard.html`) — zero hover vertical lift on `alttab-card`, GPU `scaleX` bar on `osd-capsule`, inner `<svg>` pop on `clipboard-card` pin, zero emoji/slop/white scrollbars, `< 70%` dark scrim where needed.
- **C3 (parent C3, C5):** Hard latency, resource & single-source ceilings — `Alt+Tab <= 40 ms`, `Win+V <= 50 ms`, hidden overlays `0%` polling/animations (contributing to `< 0.5%` suite idle CPU and `<= 140 MB` delta RAM; clipboard image vault strictly capped at configurable `80 MB` ceiling; single shared clipboard listener feeding both Start and `Win+V` HUD without bloating `config.json`).

## Done when

1. `Alt+Tab` / `Alt+Shift+Tab` opens the Architectural Obsidian Window Switcher in `<= 40 ms` with live DWM previews in MRU order (including over admin windows when Elevated Helper is active), activates on `Alt` release, closes windows via middle-click / `×`, and supports monitor filter and compact list mode.
2. Dedicated `osd` overlay displays non-focus-stealing capsules for Volume/Mute, Brightness (when supported), `RU`/`EN` layout, `CapsLock`/`NumLock`, and SMTC media track changes with per-category toggles, position settings, and `1.2–1.8s` auto-hide without breaking fullscreen games.
3. `Win+V` opens the `364×488px` Clipboard HUD in `<= 50 ms` with text (URL/code/HEX) and PNG screenshot history (up to `50` entries / `80 MB`), instant search, `SegmentedControl` filter, pinning, `Enter` paste, `Shift+Enter` plain-text paste, private-clipboard protection, and 1-click clear unpinned.
4. Whole-suite **PrismBar 2.0** passes `pnpm build`, `pnpm test`, `cargo test --manifest-path src-tauri/Cargo.toml`, cross-module rendered UI anti-slop audit (`impeccable` / Playwright), NFR/soak/watchdog/recovery verification (`Ctrl+Alt+Shift+Esc`), live Windows acceptance checks, and produces a working standalone Windows 11 `PrismBar` `.exe` via `pnpm tauri build`.

## Boundaries

- **Owns:** `alttab`, `osd`, and `clipboard` overlay windows, MRU window ordering & DWM Thumbnail preview engine, WASAPI push volume + brightness + Caps/NumLock + layout + SMTC OSD trigger hub, PNG image clipboard history + plain-text paste extension, overlay settings UI, and whole-suite PrismBar 2.0 final E2E/visual/release verification.
- **Belongs to siblings:** Theme Profile / Style Studio / base hotkey router (`epic-theme-studio-foundation`); Obsidian Explorer (`epic-obsidian-explorer`); Elevated Helper hook relay & Obsidian Task Manager (`epic-obsidian-task-manager`); external repo theme sync in `Kapsula` & `Screenshotter` (out of scope for this repo).

## References

- parent — `_bmad-output/initiative-task-manager/initiative-task-manager.md`, sections Requirements (`R10`, `R11`), Constraints (`C1`–`C5`), Notes
- companion — `_bmad-output/initiative-task-manager/prd-task-manager/addendum.md`, sections 3 (Hotkeys & Helper) and 5 (Overlays, DWM Thumbnails, Image Clipboard)
- design — `_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md`, Components (`alttab-card`, `osd-capsule`, `clipboard-card`, `segmented-control`)
- design — `_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md`, IA (`Переключатель окон`, `Системные плашки (OSD)`, `Буфер обмена`), Component Patterns, Shortcuts
- design — `_bmad-output/initiative-task-manager/ux-task-manager/mockups/04-overlays-alttab-osd-clipboard.html`, interactive visual reference (spines win on conflict)
- architecture — `_bmad-output/initiative-testbar/architecture-testbar/architecture-testbar.md`, invariants `AD-1`, `AD-3`, `AD-4`, `AD-5`, `AD-6`, `AD-7`
- architecture — `_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md`, invariants `AD-8`, `AD-9`, `AD-11`, `AD-12`, `AD-13`, `AD-14`

## Notes

- Decision: 2026-11-24 — Tracer bullet is entry `1` ("Window Switcher (Alt+Tab / Alt+Shift+Tab) with live DWM thumbnails, MRU order & elevated-window support"): proves the tightest latency path (`<= 40 ms`), dedicated overlay window registration, MRU tracking, and DWM live preview integration first.
- Decision: 2026-11-24 — Stories `4.1 -> 4.2 -> 4.3 -> 4.4 -> 4.5` run sequentially because they share window/capability registration, shared shell hooks, clipboard/audio listeners, and Settings panels.
- Decision: 2026-11-24 — Story `4.2` supersedes `AD-1`'s `FlyoutKind::Osd` by migrating Volume OSD onto the dedicated non-activating `osd` overlay while preserving `AD-1`'s rule that volume wheel scroll updates an already-open `sound` flyout in place without spawning a duplicate OSD.
- Decision: 2026-11-24 — Pinned binary PNG screenshots in Story `4.3` persist as separate cache files referenced by metadata rather than inline Base64 inside `config.json`, preserving fast atomic `AD-4` config writes.
- Decision: 2026-11-24 — Includes pure-cleanup `Refactor sweep` (entry `4`, `covers = []`) followed by the closing end-to-end **PrismBar 2.0** release verification & `.exe` delivery story (entry `5`, `hitl = true` for live Windows UAC / fullscreen DirectX-Vulkan game / Defender acceptance) waiting on all epic sweeps (`1.5`, `2.6`, `3.6`, `4.4`).
- Brownfield paths for builders (informational): `src-tauri/src/windows_tracker.rs`, `src-tauri/src/system_widgets.rs`, `src-tauri/src/audio.rs`, `src-tauri/src/media.rs`, `src-tauri/src/lib.rs`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src/components/FlyoutView.tsx`, `src/components/start/StartSettingsOverlay.tsx`.
- High-risk check: Verify `Alt+Tab` never leaves a stuck `Alt` modifier or deadlocked overlay on crash/cancel, verify `osd` never steals foreground focus from a running DirectX/Vulkan fullscreen game, and verify `Win+V` never captures passwords flagged as private clipboard content.
