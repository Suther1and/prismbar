---
type: epic
title: "Obsidian Explorer — Быстрый многовкладочный Проводник (Win+E)"
parent: initiative-task-manager
covers: [R4, R5, R6, R11]
sources: [_bmad-output/initiative-task-manager/initiative-task-manager.md]
companions: [_bmad-output/initiative-task-manager/prd-task-manager/addendum.md, _bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md, _bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md, _bmad-output/initiative-testbar/architecture-testbar/architecture-testbar.md, _bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md]
after: []
refined: true
risk: high
---

# Obsidian Explorer — Быстрый многовкладочный Проводник (Win+E)

## Description

Deliver **Obsidian Explorer** — the top-priority daily file manager for **PrismBar 2.0**, replacing stock Windows File Explorer on `Win+E` (`<= 80 ms` p95) in Kapsula's **Architectural Obsidian** visual language. Built on the shared file explorer engine and thumbnail cache with PrismBar Start (`FR-10`), it provides unlimited persistent tabs, `F3` dual-pane navigation with independent tabs per pane, 3 virtualized view modes (**Список**, **Сетка** with `Ctrl+Wheel` zoom, **Колонки** Miller Columns), a collapsible `#121216` sidebar rail and `292px` **Инспектор**, ONE unified `46–48px` header bar with clickable breadcrumbs (including per-segment subfolder dropdowns) and editable path input, live `<= 300 ms` folder watching, instant local filter + streaming subfolder search with Type/Size/Date popover, complete Windows-interoperable file operations + Drag-and-Drop + Batch Rename + Properties, a `<= 30 ms` 1-level sliding-track context menu with `Shift+ПКМ` native Shell fallback, `<= 60 ms` 3D spring **Быстрый просмотр (QuickLook)** across all 5 v1 categories, and an `open-location` handoff contract for sibling modules.

## Outcome

Artyom handles 95%+ of daily file browsing, media review, and folder organization directly in **Obsidian Explorer** via `Win+E`, `F3` dual-pane, clean right-click, and `Space` QuickLook without stock Explorer stutter, two-stage menus, or memory duplication (`SM-1`, `SM-3`, `SM-4`).

## Requirements

- **R1 (parent R4):** Intercept `Win+E` to open or focus the pre-warmed frameless `explorer` window in `<= 80 ms` p95 (restoring native `Win+E` on PrismBar exit or `Ctrl+Alt+Shift+Esc`), subscribed to live `theme.json` (`<= 150 ms`), sharing the file engine and thumbnail LRU cache with PrismBar Start (`FR-10`), and exposing an `open-location` (open folder + optional select-file) handoff contract for sibling modules; deliver unlimited persistent tabs (`Ctrl+T/W/Shift+T/Tab`, drag reorder, middle-click open folder in new tab, session/window-bounds restore), `F3` dual-pane where left and right panes each own independent tabs and paths (`Tab` switch), collapsible `#121216` sidebar rail (`Избранное` with `+` quick-pin and drag-pin/reorder, `Недавние`, Desktop/Downloads/Documents/Pictures/Videos/Home/Recycle Bin/Network, drives with capacity bar & safe eject), ONE unified `46–48px` header bar (Back/Forward/Refresh, mouse side buttons, `Alt+↑`, clickable breadcrumbs with per-segment subfolder dropdowns + `Ctrl+L`/`Alt+D` path editing, `⋯` overflow with 1-click «Открыть текущую папку в штатном Проводнике Windows», hidden-files toggle, and **Студия стиля**), clean status bar, and virtualized **Список** & **Сетка** (`Ctrl+Wheel` zoom) smooth on `10,000+` files (`< 1%` dropped frames, `@container` narrow column folding, `< 70%` dark scrim).
- **R2 (parent R4):** Add **Колонки** (macOS Finder-style horizontal Miller Columns drill-down with rightmost inline preview + metadata) and collapsible `292px` right **Инспектор** (preview, metadata KV, and shared on-demand **SHA-256** hash service reused by Properties and QuickLook, plus an extension slot for Epic 3's lock check); implement live directory watching strictly scoped to visible tab/pane folders (`<= 300 ms` updates preserving selection and scroll, torn down on hide for `< 0.5%` idle CPU); implement `<= 16 ms` in-folder search filtering (`Ctrl+F`) plus inline filter funnel popover (`Тип / Размер / Дата`) and cancelable parallel async subfolder search; add optional cancelable cached background folder-size calculation.
- **R3 (parent R5):** Implement full Windows-interoperable file operations: Cut/Copy/Paste (with `0.48` cut dimming), header `+ Создать` for New Folder (`Ctrl+Shift+N`) & New File, `Del` Recycle Bin, confirmed `Shift+Del` permanent delete modal, `Ctrl+Z` undo stack (move/rename/trash), multi-select (`Ctrl`/`Shift`), intra-window and inbound/outbound external OLE Drag-and-Drop (`Move`/`Copy` `Ctrl` visual cue across folders, tabs, panes, sidebar, and external Windows apps), compact progress card for transfers `> 400 ms` (speed `МБ/с`, ETA, Pause/Cancel, and `Заменить / Пропустить / Сохранить оба / Для всех` conflict prompt), `F2` single inline rename (auto-selecting stem without extension) & multi-file **Пакетное переименование** modal (find/replace, prefix/suffix, numbering, live preview), and `Alt+Enter` **Свойства** modal (size, path, timestamps, attributes, reused on-demand SHA-256, Windows Properties link).
- **R4 (parent R5):** Deliver the `<= 30 ms` viewport-clamped 1-level Architectural Obsidian context menu with integer-snapped sliding highlight track (`translate3d`, `110ms`) for items and empty canvas: core daily actions (`Открыть`, live OS `Открыть с помощью…`, Cut/Copy/Paste, `Переименовать`, `Сжать в ZIP` / `Распаковать архив сюда`, `Копировать путь`, `Открыть терминал здесь`, `Закрепить в избранном` / `Копировать во вторую панель`, `Свойства`, `Удалить в корзину`, plus an extension slot for live QuickLook in `2.5` and lock check in `3.4`; empty canvas: create folder/file, paste, sort/view, hidden files, open terminal, open in stock Explorer), file-type Windows verbs (`Запустить от имени администратора` on `.exe`/`.bat`/`.msi`/`.ps1`, editor verbs), non-blocking async hydration of per-extension Windows Shell handlers without stalling open latency, and `Shift+ПКМ` / `Другие расширения Windows…` invoking native Windows Shell extensions.
- **R5 (parent R6):** Deliver **Быстрый просмотр (QuickLook)** on `Space` (`<= 60 ms`) with Kapsula 3D perspective spring entrance, outer circular Prev/Next chevron controls and arrow-key neighbor cycling (`↑`/`↓`/`←`/`→`) without closing, wired live into the Explorer header (eye toggle), File Inspector, and Context Menu (`Быстрый просмотр`), backed by a secure local Range-capable media streaming protocol and scoped CSP update across all 5 v1 categories: Images (`PNG`/`JPG`/`WEBP`/`GIF`/`SVG`/`BMP`/`ICO`/`AVIF` with wheel zoom, pan, resolution/size), Video/Audio (`MP4`/`WEBM`/`MKV`/`MOV`/`MP3`/`WAV`/`FLAC`/`OGG` with minimal scrub/volume/pause player without buffering whole multi-GB files), PDF (page scroll/paging/zoom), Text/Code/Config (`<= 2 MB` cap with truncation indicator, syntax highlighting, Copy button), and Folder/Unsupported Binary summary card (metadata, reused SHA-256, Open).
- **R6 (parent R11):** Verify Obsidian Explorer's `<= 80 ms` open, `<= 60 ms` QuickLook, `<= 30 ms` context menu, `<= 300 ms` live watcher, `<= 16 ms` local filter, `< 0.5%` idle CPU, `10,000+`-item virtualization (`< 1%` dropped frames), `100%–225%` DPI + `TextScaleFactor` scaling, rendered UI state & anti-slop compliance (`impeccable` / Playwright), automated Rust + Vitest suites, and working standalone `PrismBar` `.exe`.

## Constraints

- **C1 (parent C1, C4):** Zero DLL injections into `explorer.exe`; applications launched from Obsidian Explorer stay medium-integrity; `explorer` window enables native drag-and-drop and custom frameless resize without touching `AD-1` invariants on the 4 existing shell windows; `Win+E` restores instantly to Windows on exit or `Ctrl+Alt+Shift+Esc`.
- **C2 (parent C2):** Strict Architectural Obsidian (`DESIGN.md`, `EXPERIENCE.md`) — ONE `46–48px` header bar (zero stacked toolbars), zero emoji, zero tutorial banners, zero white scrollbars, `< 70%` dark scrim on dense lists, clean `@container` responsive folding in dual-pane.
- **C3 (parent C3, C5):** Single shared file engine and thumbnail LRU cache with PrismBar Start; live directory watchers and background folder-size tasks tear down immediately on window hide (`< 0.5%` idle CPU); CSP expands strictly for the local Range-capable QuickLook protocol without opening arbitrary external web origins.

## Done when

1. `pnpm build`, `pnpm test`, `cargo test --manifest-path src-tauri/Cargo.toml`, and `pnpm tauri build` pass with zero errors.
2. Pressing `Win+E` opens Obsidian Explorer in `<= 80 ms` with persistent tabs, `F3` dual-pane (independent tabs per pane), virtualized List/Grid/Miller Columns (`10,000+` items), collapsible File Inspector, live `<= 300 ms` folder updates, instant filtering + streaming subfolder search, `open-location` handoff contract, and zero memory duplication with Start's mini-explorer.
3. Full file lifecycle works reliably across Obsidian Explorer and external Windows apps: Copy/Cut/Paste, `Ctrl+Z` undo, `Del` Trash, confirmed `Shift+Del` permanent delete, inbound/outbound Drag-and-Drop, `> 400 ms` progress & conflict resolution, `F2` inline & Batch Rename, and `Alt+Enter` Properties + SHA-256.
4. Right-clicking opens the 1-level sliding-track menu in `<= 30 ms` with daily actions, ZIP compress/extract, async Shell verbs, and `Shift+ПКМ` native Windows fallback; `Space` opens 3D QuickLook in `<= 60 ms` across all 5 file categories with arrow cycling and live triggers in header, Inspector, and context menu.
5. Rendered UI audit (`impeccable` / Playwright) confirms clean layouts across List, Grid, Miller Columns, Dual-Pane (`< 1040px`), File Inspector, Context Menu, QuickLook, Empty Folder, and `< 70%` scrim states.

## Boundaries

- **Owns:** `explorer` desktop window, `Win+E` hook activation, `open-location` (open folder + select file) contract, shared file-engine extensions (live watcher, copy/cut/paste/undo/permanent-delete, OLE DnD, batch rename, shared SHA-256 service, recursive search, folder sizes, ZIP compress/extract, native Shell extensions/verbs, Range-capable QuickLook protocol), and Obsidian Explorer UI.
- **Belongs to siblings:** **Профиль темы экосистемы** / **Студия стиля** / multi-window host (`epic-theme-studio-foundation`); **Инспектор блокировок** (`FR-18`) and wiring the live «Кто держит файл?» trigger into Obsidian Explorer's context menu & File Inspector (`epic-obsidian-task-manager`, Story `3.4`); `Alt+Tab` / `OSD` / `Win+V` overlays (`epic-system-overlays-release`).
- **Out of scope (v1):** Mounting ZIP/RAR archives as browsable virtual folders, FTP/SFTP client, and OneDrive/Google Drive cloud sync (`prd §7`, `§8.2`).

## References

- parent — `_bmad-output/initiative-task-manager/initiative-task-manager.md`, sections Requirements (`R4`, `R5`, `R6`, `R11`), Constraints (`C1`–`C5`), Notes
- companion — `_bmad-output/initiative-task-manager/prd-task-manager/addendum.md`, sections 2 (Obsidian Explorer Technical Notes) and 5 (Windowing)
- design — `_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md`, Components (`sidebar-rail`, `miller-column`, `file-inspector`, `explorer-tab`, `breadcrumb-bar`, `file-row`, `thumbnail-tile`, `context-menu`, `quicklook-panel`, `copy-progress-card`, `file-dialog-modal`)
- design — `_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md`, IA (`Obsidian Explorer`), Component Patterns, Shortcuts, Responsive Breakpoints
- design — `_bmad-output/initiative-task-manager/ux-task-manager/mockups/02-obsidian-explorer.html`, interactive visual reference (spines win on conflict)
- architecture — `_bmad-output/initiative-testbar/architecture-testbar/architecture-testbar.md`, invariants `AD-1`, `AD-4`, `AD-6`, `AD-7`
- architecture — `_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md`, invariants `AD-8`, `AD-9`, `AD-10`, `AD-14`, `AD-15`

## Notes

- Decision: 2026-11-24 — Tracer bullet is entry `1` ("Win+E Obsidian Explorer window, tabs, F3 dual-pane, sidebar rail, unified 46px bar & open-location handoff"): proves `Win+E` -> frameless window -> shared file engine -> virtualized List/Grid end-to-end immediately.
- Decision: 2026-11-24 — Stories `2.1 -> 2.2 -> 2.3 -> 2.4 -> 2.5 -> 2.6` run sequentially because they evolve the same file engine, Explorer frontend state, and shell/CSP config.
- Decision: 2026-11-24 — Header/Inspector/Context Menu controls are added strictly when live (zero placeholders): `2.2` adds `Колонки`, `Инспектор` (with shared SHA-256), and filter funnel; `2.3` adds `+ Создать`; `2.5` adds QuickLook triggers across header, Inspector, and context menu; Epic 3 `3.4` populates the «Кто держит файл?» slot in Inspector and context menu.
- Decision: 2026-11-24 — Includes closing pure-cleanup `Refactor sweep` (entry `6`) with `covers = []`; each feature story (`2.1`–`2.5`) carries its own unit and rendered UI verification.
- Brownfield paths for builders (informational): `src-tauri/src/file_explorer.rs`, `src/components/start/StartFileExplorer.tsx`, `src/lib/fileExplorerLogic.ts`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `src-tauri/src/lib.rs`.
- High-risk check: Verify confirmed `Shift+Del` permanent delete never deletes without explicit user confirmation, verify `Ctrl+Z` accurately undoes recent move/rename/trash operations without data loss, and verify multi-GB video preview in QuickLook streams via HTTP Range without spiking process RAM.
