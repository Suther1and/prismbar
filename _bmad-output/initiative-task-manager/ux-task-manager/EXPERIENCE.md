---
name: "PrismBar 2.0"
status: final
sources:
  - ../prd-task-manager/prd-task-manager.md
  - ../prd-task-manager/addendum.md
  - ../../initiative-testbar/ux-testbar/EXPERIENCE.md
created: 2026-11-23
updated: 2026-11-24
---

# PrismBar 2.0 — Experience & Behavior (`EXPERIENCE.md`)

> Spines ([DESIGN.md](DESIGN.md) + `EXPERIENCE.md`) win on any conflict with HTML mockups. All visual tokens resolve against [DESIGN.md](DESIGN.md).

## Foundation

**PrismBar 2.0** unifies the Windows 11 desktop shell (`Operate` mode) with **Kapsula's Architectural Obsidian** UX restraint: calm matte surfaces, a single uncluttered top bar per workspace, collapsible left rail navigation, keyboard-first flows, and honest zero-jitter feedback across four tightly integrated modules inside one background process:

1. **Профиль темы экосистемы и Студия стиля** — unified theme configuration (`theme.json`) and progressive visual editor synchronizing **PrismBar** windows and sibling **Экосистема** apps (`Kapsula`, `Screenshotter`) within `<= 150 ms`.
2. **Obsidian Explorer** (`Win+E`) — multi-tabbed, optional dual-pane (`F3`) file manager sharing `file_explorer.rs` and thumbnail cache with **PrismBar** Start, reduced to ONE unified `46px` header bar with on-demand search filter popover.
3. **Obsidian Task Manager** (`Ctrl+Shift+Esc`) — process manager, 60-second telemetry + 3-tier **Слой датчиков**, **Инспектор блокировок** (`Ctrl+L`), and 4-source **Автозагрузка** powered by an isolated **Привилегированный помощник** (zero UAC spam after single registration; user apps always launch un-elevated).
4. **Лёгкие системные оверлеи** — **Переключатель окон** (`Alt+Tab`), **Системные плашки (OSD)**, and Kapsula HUD-inspired **Буфер обмена** (`Win+V`).

### Performance & Security Invariants (`NFR-1`..`NFR-4`)
- **Latency Budgets:** **Переключатель окон** `<= 40 ms`; **Буфер обмена** `<= 50 ms`; **Быстрый просмотр (QuickLook)** `<= 60 ms`; **Obsidian Explorer** (`Win+E`) and **Obsidian Task Manager** (`Ctrl+Shift+Esc`) `<= 80 ms` (p95); live filtering `<= 16 ms`; live **Профиль темы экосистемы** sync `<= 150 ms`.
- **Resource & Render Discipline:** Hidden modules hold `< 0.5%` idle CPU and `<= 140 MB` additional RAM (zero polling, zero ETW, zero hidden CSS animations). Open **Obsidian Task Manager** at `1 s` poll runs `<= 3%` CPU and `<= 15 MB`/24h RSS drift. Virtualized lists (`10,000+` files, `300+` processes) hold `< 1%` dropped frames across `60–240 Hz`.
- **OS Safety:** Zero DLL injections or `ReadProcessMemory` into `explorer.exe`. **Привилегированный помощник** Named Pipe enforces user-SID ACL and allow-listed RPC commands. All intercepted OS hotkeys (`Win`, `Win+E`, `Ctrl+Shift+Esc`, `Alt+Tab`, `Win+V`) release cleanly back to Windows on exit or emergency `Ctrl+Alt+Shift+Esc`.

## Information Architecture

| Surface | Reached from | Architecture & Purpose | Mockup Reference |
|---|---|---|---|
| **Студия стиля** | **PrismBar** Settings, **Obsidian Explorer** `⋯` menu, **Obsidian Task Manager** header | Focused sidebar-free 2-column layout: grouped quiet appearance cards (`<= 6` top-level controls + collapsible fine-tuning) paired with an uncluttered live preview of Explorer, Task telemetry, alerts/OSD, and the `52px` **PrismBar** dock. | [01-style-studio.html](mockups/01-style-studio.html) |
| **Obsidian Explorer** | `Win+E`, **PrismBar** dock/Start, «Открыть расположение файла» | `#121216` left sidebar rail (`Избранное` with `+` custom pins & `Недавние`, `Диски`, bottom `Корзина` & `Сеть`) + slim tab bar (tinted inactive tabs, clear `12px` SVG close crosses, `⋯` overflow) + **ONE unified `48px` header bar** (`Назад / Вперёд / Обновить`, no visual Up button, clickable breadcrumbs, search with filter funnel popover, `+ Создать`, 3-mode `Список / Сетка / Колонки`, `F3` Dual-Pane, QuickLook eye toggle, collapsible **Инспектор**) + clean status bar (item/selection readout + free space, zero shortcut slop) + comprehensive 1-level sliding-track Context Menu + 3D spring QuickLook (`Пробел`). | [02-obsidian-explorer.html](mockups/02-obsidian-explorer.html) |
| **Obsidian Task Manager** | `Ctrl+Shift+Esc`, **PrismBar** telemetry widget click | `#121216` left sidebar rail (`Процессы`, `Производительность`, `Автозагрузка`, `Блокировки`) + single `46px` header (`Заморозка списка`, search) + flat 5-metric tonal telemetry strip + sortable/grouped table + `0px`-reflow floating **Панель деталей**. | [03-obsidian-task-manager.html](mockups/03-obsidian-task-manager.html) |
| **Переключатель окон** | `Alt+Tab` / `Alt+Shift+Tab` | Matte obsidian window grid with realistic miniature app UI previews, hover/focus `×` and middle-click close, zero hover bounce. | [04-overlays-alttab-osd-clipboard.html](mockups/04-overlays-alttab-osd-clipboard.html) |
| **Системные плашки (OSD)** | Hardware volume/brightness keys, layout switch (`RU`/`EN`), `CapsLock`/`NumLock`, SMTC media track | Minimal non-focus-stealing (`WS_EX_NOACTIVATE`) capsule with smooth `scaleX` progress bar and tabular percentage. | [04-overlays-alttab-osd-clipboard.html](mockups/04-overlays-alttab-osd-clipboard.html) |
| **Буфер обмена** | `Win+V` | Compact `364×488px` HUD (`CommandHudSurface` DNA) with search, segmented filter (`Всё / Закреплённые / Картинки`), `↑`/`↓` navigation, `Enter` paste, `Shift+Enter` plain paste, and inner-SVG-pop pinning. | [04-overlays-alttab-osd-clipboard.html](mockups/04-overlays-alttab-osd-clipboard.html) |

## Voice and Tone

All user-facing UI labels are concise, direct Russian matching PRD Glossary §3 verbatim. Zero marketing fluff, zero tutorial banners, zero apologies, zero emoji.

| Do | Don't |
|---|---|
| `Кто держит файл?` | `Давайте проверим, какое приложение заблокировало ваш файл!` |
| `Ресурс никем не занят` | `Ура! Блокировок не обнаружено` |
| `Не отвечает · Снять` | `Программа перестала отвечать. Нажмите здесь, чтобы закрыть её.` |
| `Включить режим администратора (один раз)` | `Ошибка доступа 0x80070005. Недостаточно прав.` |
| `Защищено ядром Windows / античитом` | `Невозможно завершить процесс (Access Denied).` |
| `Открыть в штатном Проводнике Windows` | `Вернуться к стандартной оболочке` |

## Component Patterns

Every component declared in [DESIGN.md](DESIGN.md) enforces explicit Kapsula-grade behavioral rules:

| Component | Surfaces | Behavioral Rules |
|---|---|---|
| `shell-window` | **Студия стиля**, **Obsidian Explorer**, **Obsidian Task Manager** | Pre-warmed frameless window restores last monitor, coordinates, and dimensions (`>= 780×520`); falls back safely to primary monitor on disconnect. Hiding (`×` or idle `Esc`) suspends polling, ETW, file watchers, and animations immediately. |
| `sidebar-rail` | **Obsidian Explorer**, **Obsidian Task Manager** | Collapses cleanly (`216px -> 62px / 0px`), shows active state via `2.5px × 14px` left Terracotta pill + subtle fill + tabular count; never uses floating rainbow outlines. Supports folder pins and drag-and-drop in Explorer. |
| `miller-column` | **Obsidian Explorer** | `Колонки` view mode enables macOS Finder-style horizontal folder drill-down: clicking subfolders appends child columns cleanly while the rightmost column renders instant file preview + metadata without leaving the folder hierarchy. |
| `file-inspector` | **Obsidian Explorer** | Collapsible right `292px` side pane displaying thumbnail/code preview, size, timestamps, SHA-256 hash, QuickLook button, and `Кто держит файл?` without obscuring the file list. |
| `segmented-control` | **Студия стиля**, **Obsidian Explorer**, **Obsidian Task Manager**, **Буфер обмена** | Matte `{colors.bg-surface-2}` track with crisp `{colors.bg-surface-1}` hairline-bordered sliding thumb (`translate3d`). Glides smoothly only on selection change (`170ms` `--k-ease-out`); snaps cleanly without flying when container resizes. |
| `obsidian-slider` | **Студия стиля**, QuickLook video/audio | Pointer down jumps smoothly to track value and drags at `<= 16 ms` live CSS token updates (zero «Применить» button needed, though explicit «Применить ко всей экосистеме» sync action confirms snapshot write). Keyboard `←`/`→` steps cleanly; double-click resets default. |
| `base-swatch-tile` | **Студия стиля** | Single click updates all surface tokens across preview and ecosystem (`<= 150 ms`). Shows clean 2-tone split swatch (`canvas` | `surface-1`) and Russian name; collapses Hue/Tint/Lightness under `Тонкая настройка базы`. |
| `explorer-tab` | **Obsidian Explorer** | Slim `36px` bar supports unlimited tabs (`Ctrl+T`, `Ctrl+W`, `Ctrl+Shift+T`, `Ctrl+Tab`), drag reorder, middle-click folder-in-new-tab, and drop-onto-tab moves/copies. |
| `breadcrumb-bar` | **Obsidian Explorer** | Lives directly inside the single `46px` top bar (no extra stacked toolbar rows). Clicking segments navigates immediately; clicking empty space or `Ctrl+L` / `Alt+D` turns path into editable input. Search input contains inline filter funnel icon opening a clean floating popover (`Тип / Размер / Дата`) only when clicked. |
| `file-row` | **Obsidian Explorer** | Virtualized `10,000+`-safe list (`<= 300 ms` live FS update without scroll reset). Single click / `↑`/`↓` selects; `Ctrl+click` / `Shift+click` multi-select; double click / `Enter` opens; `Space` toggles QuickLook; `F2` inline rename / Batch Rename (`2+` items). |
| `thumbnail-tile` | **Obsidian Explorer** | Virtualized grid sharing selection, cut dimming (`opacity: 0.48`), drag-and-drop, and QuickLook with `file-row`. `Ctrl+Wheel` zooms `92px–156px`. |
| `context-menu` | **Obsidian Explorer**, **Obsidian Task Manager** | Opens `<= 30 ms` inside viewport bounds. Features ONE integer-snapped `{colors.bg-surface-3}` sliding highlight track gliding behind static rows (`110ms`). Flat 1-level Explorer menu dynamically adapts to the clicked item: core actions (`Открыть`, live OS `Открыть с помощью…` list, `Быстрый просмотр`, Cut/Copy/Paste, `Переименовать`, `Сжать в ZIP` / `Распаковать архив сюда`, `Копировать путь`, `Открыть терминал здесь`, `Закрепить в избранном` / `Копировать во вторую панель`, `Кто держит файл?`, `Свойства`, `Удалить в корзину`), file-type Windows verbs (`Запустить от имени администратора` on `.exe`/`.bat`/`.msi`/`.ps1`, `Открыть в Блокноте / VS Code`), and asynchronously hydrated per-extension Windows Shell handlers (e.g., `Wondershare PDFelement`, `7-Zip`, `Git`) appended seamlessly without blocking the `<= 30 ms` render, plus `Shift+ПКМ` / `Другие расширения Windows…` for full native `IContextMenu`. Empty-area menu offers `Создать папку`, `Вставить сюда`, `Открыть терминал здесь`, `Системное меню Windows…`. |
| `quicklook-panel` | **Obsidian Explorer** | `Space` toggles floating preview (`<= 60 ms`) with Kapsula 3D perspective spring entrance (`perspective(1100px) rotateX(-5deg) translate3d(0,12px,0) scale(0.96) -> flat`). Floating outer circular Prev/Next chevron buttons sit cleanly outside left/right edges; arrows cycle folder items without closing. |
| `copy-progress-card` | **Obsidian Explorer** | Appears on transfers `> 400 ms`, displaying `МБ/с`, ETA, Pause/Cancel, and inline collision prompt (`Заменить / Пропустить / Сохранить оба`). |
| `file-dialog-modal` | All desktop modules | Single-layer overlay modal (`Esc` closes and restores focus) for Properties (`Alt+Enter` + SHA-256), Batch Rename (`F2`), Theme Profile Import/Export, and Critical OS Process guard. |
| `telemetry-strip` | **Obsidian Task Manager** | Single unified `{colors.bg-surface-1}` strip below header separated cleanly by hairline dividers. Clicking any of the 5 metrics jumps straight to that chart on **Производительность**. |
| `process-row` | **Obsidian Task Manager** | Grouped `Приложения` + `Фоновые процессы` (or `Плоский список`). Hovering rows or opening context menu auto-pauses re-sorting; manual **Заморозка списка** (`Space`) holds order cleanly while tabular values update in place. Hung processes show `Не отвечает` + inline `Снять`. |
| `details-inspector` | **Obsidian Task Manager** | Selecting a process opens **Панель деталей** as a floating right-edge `0.97`-opacity overlay (`translate3d(100%, 0, 0) -> 0`, `--k-ease-drawer`) with **`0px` table reflow**, exposing path, command line, threads/handles, live sparkline, priority (5 safe levels), and `Открыть расположение файла` (into **Obsidian Explorer**). |
| `lock-inspector-panel` | **Obsidian Task Manager**, **Obsidian Explorer** | Reached via sidebar `Блокировки`, `Ctrl+L`, or Explorer's `Кто держит файл?`. Accepts path, `:порт` (`:3000`), or drag-and-drop; streams partial results up to an explicit `8 s` cancelable cap and offers `Снять и освободить`. |
| `perf-chart-card` | **Obsidian Task Manager** | Subsystem `SegmentedControl` switches 60s interactive SVG area charts with cursor vertical crosshair tooltip, core grid, **Топ-3 потребителя** (click jumps to tab `Процессы`), and 3-tier **Слой датчиков** (`Штатные / Расширенные / Полные (Elevated)`) displaying honest `—` when unavailable. |
| `startup-row` | **Obsidian Task Manager** | Unified view across all 4 **Источники автозагрузки** filtered by `SegmentedControl`, showing `Новая запись` / `Битая запись` pills, delay impact, reversible toggle, `Открыть папку автозагрузки`, and `Добавить программу`. |
| `alttab-card` | **Переключатель окон** | `Alt+Tab` opens matte grid of crisp window miniature previews (`<= 40 ms`). `Tab`/`←`/`→`/hover highlights cleanly via hairline Terracotta ring with zero vertical lift; middle-click or `×` closes window in place. |
| `osd-capsule` | **Системные плашки (OSD)** | Non-activating (`WS_EX_NOACTIVATE`) bottom-center capsule (`248×48px`) auto-hides in `1.2–1.8 s`, animating fill cleanly via `scaleX`. |
| `clipboard-card` | **Буфер обмена** | Clicking or `Enter` pastes into prior active app; `Shift+Enter` strips formatting to plain text. `↑`/`↓` navigates; pin button pops inner `<svg>` (`scale(0.88)`) while guarding entry from `Очистить незакреплённые`. |

## State Patterns

| State | Surface | Treatment |
|---|---|---|
| First-run theme migration | **Профиль темы экосистемы** | Automatically migrates legacy **PrismBar** config into `theme.json` cleanly with Kapsula Architectural Obsidian defaults where unset. |
| Corrupted `theme.json` | **Профиль темы экосистемы** | Writes timestamped backup of broken file, restores Obsidian defaults safely, surfaces single unobtrusive toast. |
| Glass opacity `< 70%` | All modules | Enables localized dark scrim (`{colors.surface-scrim}` `0.76`) behind dense lists/tables; **Студия стиля** shows `Защита контраста активна`. |
| **Заморозка списка** active | **Obsidian Task Manager** | `Space` or header pill freezes row order with clear amber `Заморозка списка` pill; numeric columns update silently without jumping. |
| Hung application / `1.5 s` fallback | **Obsidian Task Manager** | Hung apps display `Не отвечает` + inline `Снять`; `Del` tries soft `WM_CLOSE` then offers `Принудительно снять` after `1.5 s`; `Shift+Del` kills process tree immediately. |
| Degraded non-admin / PPL / Critical OS | **Obsidian Task Manager**, **Инспектор блокировок** | Non-admin displays `Обычный` + honest `—` for elevated metrics + 1-time `Включить режим администратора (один раз)`. PPL blocks report `Защищено ядром Windows / античитом`; OS critical processes require `file-dialog-modal` confirmation. |
| Missing/Unavailable sensor | **Obsidian Task Manager** (**Производительность**) | Tier 1 (NVML + NVMe) active; without Tier 2 (HWiNFO/LHM) or opt-in Tier 3 (`PawnIO` anti-cheat notice), CPU °C honestly shows `—`. |
| Empty folder / no search results | **Obsidian Explorer**, **Obsidian Task Manager**, **Буфер обмена** | Centered quiet outline icon, concise Russian label, and 1-click `Создать папку` or `Сбросить поиск`. |
| `prefers-reduced-motion` / `Без анимаций` | Global | Replaces spring transforms with `80ms` opacity crossfade (or instant transition in `Без анимаций`). |

## Interaction Primitives

- **Global Hotkeys:** `Win+E` (**Obsidian Explorer** `<= 80 ms`), `Ctrl+Shift+Esc` (**Obsidian Task Manager** `<= 80 ms`), `Alt+Tab` / `Alt+Shift+Tab` (**Переключатель окон** `<= 40 ms`), `Win+V` (**Буфер обмена** `<= 50 ms`), `Ctrl+Alt+Shift+Esc` (emergency native hotkey & shell recovery).
- **Obsidian Explorer Shortcuts:** `Ctrl+T` / `Ctrl+W` / `Ctrl+Shift+T` / `Ctrl+Tab` (tabs); `F3` / `Tab` (dual-pane / switch active pane); `Space` (QuickLook `<= 60 ms`, arrows cycle); `F2` (rename / batch rename); `Ctrl+C`/`X`/`V`/`Z`; `Del` / `Shift+Del`; `Ctrl+F` (search + filter popover); `Ctrl+L` / `Alt+D` (edit path); `Alt+↑`/`←`/`→`; `Alt+Enter` (properties); `Shift+ПКМ` (native Windows shell extensions).
- **Obsidian Task Manager Shortcuts:** `1`–`3` / `Ctrl+Tab` (views); `↑`/`↓`/`←`/`→` (navigate & expand **Группы процессов**); typing any char/`:`/`/`/`Ctrl+F` (search processes or `:port`); `Space` (**Заморозка списка**); `Ctrl+L` (**Инспектор блокировок**); `Del` / `Shift+Del` (**Снять задачу** / **Снять дерево процессов**); `Esc` (cascade close menu/modal -> clear search -> close floating **Панель деталей** -> hide window).
- **Banned Everywhere:** Light theme surfaces, emoji glyphs, inline tutorial banners, multi-row toolbar clutter in Explorer, glowing indigo/neon AI-slop halos, white Chromium scrollbars, fake sensor values.

## Accessibility Floor & Responsive Breakpoints

- WCAG 2.2 AA contrast (`>= 4.5:1` including `{colors.ink-muted}` `#9494a3` across all dark bases and translucent modes protected by `< 70%` dark scrim).
- Complete keyboard navigation (`Tab`, `↑`/`↓`, `Enter`, `Space`, `Esc`) with crisp `{colors.accent-terracotta-focus}` focus rings and accessible `×` close targets (`>= 24×24px` interactive hit area).
- **Taskbar Lock:** Bottom **PrismBar** height stays strictly `52px` across all `density` and `fontScale` presets.
- **Obsidian Explorer Responsive (`@container`):** In `F3` dual-pane or `< 540px` pane width (`< 1040px` window), `Дата` and `Тип` columns fold cleanly so filenames and tabular sizes never clip.
- **Obsidian Task Manager Responsive (`< 960px`):** `Диск` and `Сеть` columns fold cleanly; **Панель деталей** opens strictly as a floating `0.97`-opacity overlay drawer (`0px` table reflow) at every desktop width.

## Inspiration & Anti-patterns

- **Adopted:** Kapsula (`Notes+`) Architectural Obsidian surface grammar, calm single-bar workspace, progressive disclosure, integer-snapped context track, and 3D QuickLook spring; Raycast speed; Total Commander `F3` dual-pane ergonomics; System Informer clarity.
- **Rejected:** Generic dark-indigo glass AI slop, multi-row ribbon/chip toolbars, noisy neon borders around every metric cell, vertical hover jumps, Windows 11 two-stage context menu, un-frozen jumping Task Manager rows, `WinRing0` kernel drivers.

## Key Flows

- **UJ-1:** `Win+E` → `Obsidian Explorer` opens on unified top bar -> `F3` toggles dual-pane -> `Пробел` opens 3D QuickLook and cycles neighbors -> single-level sliding-track context menu deletes or checks `Кто держит файл?` in `Инспектор блокировок`.
- **UJ-2:** **Студия стиля** → select 2-tone dark base (default `Обсидиан`) / adjust Terracotta or rainbow Hue accent + opt-in glass/opacity + density/radius → live preview updates Explorer, Task strip, and `52px` **PrismBar** dock simultaneously → click `Применить ко всей экосистеме` (`<= 150 ms` sync to `theme.json` for `Kapsula` & `Screenshotter`).
- **UJ-3:** `Ctrl+Shift+Esc` → `Obsidian Task Manager` over hung fullscreen game without UAC -> `Space` (**Заморозка списка**) -> inline `Снять` or `Shift+Del` (**Снять дерево процессов**) -> `Esc` stops telemetry cleanly (`< 0.5%` background CPU).
- **UJ-4:** **PrismBar** telemetry click → **Производительность** 60s chart with hover crosshair + 3-tier **Слой датчиков** -> click **Топ-3 потребителя** to jump to process group -> **Автозагрузка** filters all 4 **Источники автозагрузки**, cleans `Битая запись`, opens startup folder in **Obsidian Explorer**.
- **UJ-5:** `Alt+Tab` matte preview switcher (close via `×` / middle-click) + `WS_EX_NOACTIVATE` **Системная плашка (OSD)** + `Win+V` Kapsula-style **Буфер обмена** HUD (`Enter` / `Shift+Enter`).
