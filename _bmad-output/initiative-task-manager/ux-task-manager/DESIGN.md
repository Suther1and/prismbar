---
name: "PrismBar 2.0 — Architectural Obsidian (Kapsula System)"
description: "Unified dark-only visual design system for PrismBar 2.0 (Студия стиля, Obsidian Explorer, Obsidian Task Manager, Переключатель окон, Системные плашки (OSD), Буфер обмена) anchored to Kapsula's Architectural Obsidian language."
status: final
created: 2026-11-23
updated: 2026-11-24
sources:
  - ../prd-task-manager/prd-task-manager.md
  - ../prd-task-manager/addendum.md
  - ../../initiative-testbar/ux-testbar/DESIGN.md
colors:
  # Default Architectural Obsidian surface hierarchy (Kapsula tokens)
  bg-canvas: "#0e0e11"
  bg-rail: "#121216"
  bg-surface-1: "#17171c"
  bg-surface-2: "#1f1f26"
  bg-surface-3: "#282831"
  bg-elevated: "rgba(24, 24, 30, 0.97)"
  surface-scrim: "#09090c"
  border-hairline: "rgba(244, 244, 246, 0.075)"
  border-strong: "rgba(244, 244, 246, 0.155)"
  # 8 curated dark bases (canvas + surface-1 split-swatch pairs, compatible with Kapsula & PrismBar PRD)
  base-obsidian: "#0e0e11"
  base-obsidian-elevated: "#17171c"
  base-midnight: "#0b101b"
  base-midnight-elevated: "#131a29"
  base-espresso: "#130f0d"
  base-espresso-elevated: "#1d1714"
  base-pine: "#0b1310"
  base-pine-elevated: "#131e19"
  base-graphite: "#16161a"
  base-graphite-elevated: "#202026"
  base-oled: "#050507"
  base-oled-elevated: "#101014"
  base-basalt: "#111318"
  base-basalt-elevated: "#1a1d24"
  base-amethyst: "#13101a"
  base-amethyst-elevated: "#1d1827"
  # 4-tier WCAG AA text ramp (ink-muted >= 4.5:1 even against #1f1f26 and #282831)
  ink-primary: "#f4f4f6"
  ink-secondary: "#a6a6b2"
  ink-muted: "#9494a3"
  ink-disabled: "#646473"
  # Signature Terracotta default + accessible button fill + curated Kapsula accents
  accent-terracotta: "#d95826"
  accent-terracotta-btn: "#bd461a"
  accent-terracotta-btn-hover: "#a63a13"
  accent-terracotta-hover: "#e56c3c"
  accent-terracotta-soft: "rgba(217, 88, 38, 0.14)"
  accent-terracotta-border: "rgba(217, 88, 38, 0.36)"
  accent-terracotta-focus: "rgba(217, 88, 38, 0.64)"
  accent-cobalt: "#4f86f7"
  accent-emerald: "#2db57d"
  accent-amethyst: "#9a75f5"
  accent-amber: "#e59f30"
  accent-garnet: "#e65d78"
  # 3 semantic metric palettes (Standard default / Muted / High Contrast) + accessible ink variants
  ok-standard: "#2ea06b"
  ok-ink: "#5cd49b"
  warn-standard: "#d9912b"
  warn-ink: "#f3b558"
  danger-standard: "#d95555"
  danger-ink: "#fca5a5"
  info-standard: "#38bdf8"
  info-ink: "#7dd3fc"
  ok-muted: "#429972"
  warn-muted: "#bf8c40"
  danger-muted: "#c46268"
  ok-high-contrast: "#4ade80"
  warn-high-contrast: "#fbbf24"
  danger-high-contrast: "#f87171"
typography:
  window-title:
    fontFamily: "'Unbounded', 'Manrope', 'Segoe UI Variable Text', system-ui, sans-serif"
    fontSize: "18px"
    fontWeight: "600"
    lineHeight: "1.22"
    letterSpacing: "-0.02em"
  section-heading:
    fontFamily: "'Unbounded', 'Manrope', 'Segoe UI Variable Text', system-ui, sans-serif"
    fontSize: "15px"
    fontWeight: "600"
    lineHeight: "1.28"
    letterSpacing: "-0.015em"
  brand-header:
    fontFamily: "'Unbounded', 'Manrope', system-ui, sans-serif"
    fontSize: "14px"
    fontWeight: "600"
    lineHeight: "1.2"
    letterSpacing: "-0.02em"
  body:
    fontFamily: "'Manrope', 'Segoe UI Variable Text', system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: "400"
    lineHeight: "1.42"
    letterSpacing: "0em"
  label:
    fontFamily: "'Manrope', 'Segoe UI Variable Text', system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: "500"
    lineHeight: "1.32"
    letterSpacing: "0em"
  caption:
    fontFamily: "'Manrope', 'Segoe UI Variable Text', system-ui, sans-serif"
    fontSize: "11px"
    fontWeight: "500"
    lineHeight: "1.32"
    letterSpacing: "0.01em"
  mono-metric:
    fontFamily: "'JetBrains Mono', 'Cascadia Mono', ui-monospace, monospace"
    fontSize: "12px"
    fontWeight: "500"
    lineHeight: "1.25"
    letterSpacing: "-0.01em"
  mono-code:
    fontFamily: "'JetBrains Mono', 'Cascadia Code', ui-monospace, monospace"
    fontSize: "12px"
    fontWeight: "400"
    lineHeight: "1.5"
    letterSpacing: "0em"
rounded:
  # Controlled by Studio geometry profile: Чёткий (6px), Стандарт (10px), Мягкий (14px) for primary cards/controls
  xs: "6px"
  sm: "8px"
  md: "10px"
  lg: "12px"
  xl: "14px"
  modal: "16px"
  chassis: "20px"
  full: "9999px"
spacing:
  "1": "4px"
  "2": "8px"
  "3": "12px"
  "4": "16px"
  "5": "20px"
  "6": "24px"
  "8": "32px"
  topbar-height: "46px"
  row-compact: "30px"
  row-comfortable: "36px"
  taskbar-height: "52px"
  sidebar-width: "216px"
  details-width: "340px"
components:
  shell-window:
    background: "{colors.bg-canvas}"
    rail: "{colors.bg-rail}"
    border: "{colors.border-hairline}"
    radius: "{rounded.chassis}"
    padding: "0px"
  sidebar-rail:
    background: "{colors.bg-rail}"
    border: "{colors.border-hairline}"
    active-fill: "{colors.accent-terracotta-soft}"
    active-bar: "{colors.accent-terracotta}"
    hover-fill: "{colors.bg-surface-2}"
    width: "{spacing.sidebar-width}"
  miller-column:
    background: "{colors.bg-canvas}"
    border: "{colors.border-hairline}"
    active-fill: "{colors.accent-terracotta-soft}"
    active-border: "{colors.accent-terracotta-border}"
    width: "248px"
    radius: "{rounded.sm}"
  file-inspector:
    background: "{colors.bg-rail}"
    card-background: "{colors.bg-surface-1}"
    border: "{colors.border-hairline}"
    width: "292px"
    radius: "{rounded.md}"
  segmented-control:
    background: "{colors.bg-surface-2}"
    thumb-background: "{colors.bg-surface-1}"
    thumb-border: "{colors.border-hairline}"
    text: "{colors.ink-secondary}"
    text-active: "{colors.ink-primary}"
    radius: "{rounded.md}"
  obsidian-slider:
    track: "{colors.bg-surface-3}"
    fill: "{colors.accent-terracotta}"
    thumb: "{colors.ink-primary}"
    radius: "{rounded.full}"
  base-swatch-tile:
    background: "{colors.bg-surface-1}"
    border: "{colors.border-hairline}"
    active-border: "{colors.accent-terracotta}"
    text: "{colors.ink-primary}"
    radius: "{rounded.md}"
  explorer-tab:
    background: "{colors.bg-surface-1}"
    active-background: "{colors.bg-surface-2}"
    border: "{colors.border-hairline}"
    active-border: "{colors.border-strong}"
    text: "{colors.ink-secondary}"
    text-active: "{colors.ink-primary}"
    radius: "{rounded.sm}"
  breadcrumb-bar:
    background: "transparent"
    hover-background: "{colors.bg-surface-2}"
    input-background: "{colors.bg-surface-1}"
    focus-border: "{colors.accent-terracotta-focus}"
    text: "{colors.ink-primary}"
    separator: "{colors.ink-muted}"
    radius: "{rounded.sm}"
  file-row:
    height: "{spacing.row-comfortable}"
    hover-background: "{colors.bg-surface-2}"
    selected-background: "{colors.accent-terracotta-soft}"
    selected-border: "{colors.accent-terracotta-border}"
    scrim-below-70: "{colors.surface-scrim}"
    text: "{colors.ink-primary}"
    meta: "{colors.ink-secondary}"
    radius: "{rounded.sm}"
  thumbnail-tile:
    background: "{colors.bg-surface-1}"
    hover-background: "{colors.bg-surface-2}"
    border: "{colors.border-hairline}"
    selected-border: "{colors.accent-terracotta}"
    label: "{colors.ink-primary}"
    meta: "{colors.ink-muted}"
    radius: "{rounded.md}"
  context-menu:
    background: "{colors.bg-elevated}"
    border: "{colors.border-strong}"
    track-highlight: "{colors.bg-surface-3}"
    danger-text: "{colors.danger-standard}"
    text: "{colors.ink-primary}"
    shortcut: "{colors.ink-muted}"
    radius: "{rounded.lg}"
  quicklook-panel:
    background: "{colors.bg-elevated}"
    border: "{colors.border-strong}"
    code-background: "{colors.bg-rail}"
    text: "{colors.ink-primary}"
    radius: "{rounded.modal}"
  copy-progress-card:
    background: "{colors.bg-elevated}"
    border: "{colors.border-strong}"
    track: "{colors.bg-surface-2}"
    fill: "{colors.accent-terracotta}"
    text: "{colors.ink-primary}"
    radius: "{rounded.lg}"
  file-dialog-modal:
    background: "{colors.bg-elevated}"
    border: "{colors.border-strong}"
    input-background: "{colors.bg-surface-1}"
    text: "{colors.ink-primary}"
    meta: "{colors.ink-muted}"
    radius: "{rounded.modal}"
  telemetry-strip:
    background: "{colors.bg-surface-1}"
    divider: "{colors.border-hairline}"
    label: "{colors.ink-muted}"
    value: "{colors.ink-primary}"
    accent: "{colors.accent-terracotta}"
    radius: "{rounded.md}"
  process-row:
    height: "{spacing.row-comfortable}"
    hover-background: "{colors.bg-surface-2}"
    selected-background: "{colors.accent-terracotta-soft}"
    hung-accent: "{colors.danger-standard}"
    scrim-below-70: "{colors.surface-scrim}"
    text: "{colors.ink-primary}"
    metric: "{colors.ink-primary}"
    radius: "{rounded.sm}"
  process-group-header:
    background: "{colors.bg-surface-1}"
    border: "{colors.border-hairline}"
    count-text: "{colors.ink-secondary}"
    text: "{colors.ink-primary}"
    radius: "{rounded.sm}"
  details-inspector:
    width: "{spacing.details-width}"
    background: "{colors.bg-elevated}"
    border: "{colors.border-strong}"
    label: "{colors.ink-muted}"
    value: "{colors.ink-primary}"
    radius: "{rounded.lg}"
  lock-inspector-panel:
    background: "{colors.bg-surface-1}"
    border: "{colors.border-hairline}"
    input-background: "{colors.bg-surface-2}"
    danger-action: "{colors.danger-standard}"
    ok-text: "{colors.ok-standard}"
    radius: "{rounded.lg}"
  perf-chart-card:
    background: "{colors.bg-surface-1}"
    border: "{colors.border-hairline}"
    grid-stroke: "rgba(244, 244, 246, 0.06)"
    series-primary: "{colors.accent-terracotta}"
    series-warn: "{colors.warn-standard}"
    text: "{colors.ink-primary}"
    radius: "{rounded.lg}"
  startup-row:
    height: "{spacing.row-comfortable}"
    background: "transparent"
    hover-background: "{colors.bg-surface-2}"
    border: "{colors.border-hairline}"
    new-badge: "{colors.info-standard}"
    broken-badge: "{colors.danger-standard}"
    text: "{colors.ink-primary}"
    radius: "{rounded.sm}"
  alttab-card:
    background: "{colors.bg-surface-1}"
    hover-background: "{colors.bg-surface-2}"
    border: "{colors.border-hairline}"
    active-border: "{colors.accent-terracotta}"
    close-danger: "{colors.danger-standard}"
    text: "{colors.ink-primary}"
    radius: "{rounded.lg}"
  osd-capsule:
    background: "{colors.bg-elevated}"
    border: "{colors.border-strong}"
    track: "{colors.bg-surface-3}"
    fill: "{colors.accent-terracotta}"
    muted-fill: "{colors.danger-standard}"
    text: "{colors.ink-primary}"
    radius: "{rounded.lg}"
  clipboard-card:
    background: "{colors.bg-surface-1}"
    hover-background: "{colors.bg-surface-2}"
    border: "{colors.border-hairline}"
    pinned-border: "{colors.accent-terracotta-border}"
    text: "{colors.ink-primary}"
    meta: "{colors.ink-muted}"
    radius: "{rounded.md}"
  status-badge:
    ok: "{colors.ok-standard}"
    warn: "{colors.warn-standard}"
    danger: "{colors.danger-standard}"
    neutral: "{colors.ink-secondary}"
    radius: "{rounded.xs}"
---

# PrismBar 2.0 — Visual Design System (`DESIGN.md`)

> Spines (`DESIGN.md` + [EXPERIENCE.md](EXPERIENCE.md)) win on any conflict with HTML mockups.

## Brand & Style

**PrismBar 2.0** adopts **Kapsula's Architectural Obsidian** visual language across every surface — the `52px` **PrismBar** taskbar, Start Menu, **Студия стиля**, **Obsidian Explorer**, **Obsidian Task Manager**, **Переключатель окон**, **Системные плашки (OSD)**, and **Буфер обмена** — making PrismBar 2.0 and Kapsula genuine visual siblings inside one **Экосистема**.

The visual posture is **Architectural Calm in Operate Mode**: matte, neutral-dark obsidian surfaces (`#0e0e11` canvas, `#121216` rail, `#17171c` surface-1, `#1f1f26` surface-2, `#282831` surface-3) separated by crisp `rgba(244, 244, 246, 0.075)` hairlines rather than nested neon-rimmed boxes, paired with warm **Терракота (`#d95826`)** accents and tactile zero-jump motion. Glassmorphism is strictly opt-in (default **Матовый**, expandable to **Лёгкое**, **Матовое стекло**, or **Жидкое** + native Windows `Mica` / `Acrylic` and `55%–100%` opacity with zero colored background fog or AI-slop radial spotlights). Every token writes atomically into **Профиль темы экосистемы** (`theme.json`) and synchronizes across the **Экосистема** within `<= 150 ms`.

## Colors

### Architectural Matte Surfaces (Default)
All surfaces stay strictly dark-mode only (`color-scheme: dark`). Separation relies on tonal elevation (`bg-canvas` → `bg-rail` → `bg-surface-1` → `bg-surface-2` → `bg-surface-3`) and subtle hairlines (`border-hairline`), reserving shadows strictly for true floating overlays (`bg-elevated`).

### 8 Curated Dark Bases (`Профиль темы экосистемы`)
Each dark base defines a paired `canvas` and `surface-1` tone (displayed in **Студия стиля** as Kapsula-style 2-tone split swatches), plus collapsible fine-tuning (`Тон / Оттенок / Яркость`):

| Base ID | Russian Name | Canvas (`bg-canvas`) | Surface 1 (`bg-surface-1`) | Character |
|---|---|---|---|---|
| `obsidian` | Обсидиан | `{colors.base-obsidian}` | `{colors.base-obsidian-elevated}` | Default Kapsula neutral obsidian |
| `midnight` | Полночь | `{colors.base-midnight}` | `{colors.base-midnight-elevated}` | Deep cool midnight slate |
| `espresso` | Эспрессо | `{colors.base-espresso}` | `{colors.base-espresso-elevated}` | Warm roasted mineral brown |
| `pine` | Хвоя | `{colors.base-pine}` | `{colors.base-pine-elevated}` | Quiet deep conifer charcoal |
| `graphite` | Графит | `{colors.base-graphite}` | `{colors.base-graphite-elevated}` | Balanced architectural graphite |
| `oled` | OLED | `{colors.base-oled}` | `{colors.base-oled-elevated}` | Pure near-black OLED contrast |
| `basalt` | Базальт | `{colors.base-basalt}` | `{colors.base-basalt-elevated}` | Cool volcanic slate |
| `amethyst` | Аметист | `{colors.base-amethyst}` | `{colors.base-amethyst-elevated}` | Muted dusk slate-violet |

### Signature Accents, Contrast Guard & Semantics
- **Primary Accent:** **Терракота (`#d95826`)** by default, selectable alongside 5 other curated Kapsula swatches — Кобальт (`#4f86f7`), Изумруд (`#2db57d`), Аметист (`#9a75f5`), Янтарь (`#e59f30`), Гранат (`#e65d78`) — plus a continuous rainbow Hue slider, `#HEX` field, Space-based accent option in PrismBar, or Windows OS accent sync.
- **Usage Restraint:** Accent is strictly reserved for active sidebar indicators (`2.5px × 14px` left pill + soft fill), primary action buttons, active focus borders, live chart strokes, and OSD/progress fills. Segmented controls remain calm matte neutral (`bg-surface-1` inside `bg-surface-2`) without colored borders or glows.
- **4-Tier WCAG AA Inks:** `{colors.ink-primary}` (`#f4f4f6`), `{colors.ink-secondary}` (`#a6a6b2`), `{colors.ink-muted}` (`#9494a3` — calibrated `>= 4.5:1` WCAG AA even on `#1f1f26` and `#282831`), `{colors.ink-disabled}` (`#646473` strictly disabled controls).
- **Automatic `< 70%` Scrim Guard:** When opt-in glass opacity falls below `70%` (`55%–69%`), dense file lists, process tables, startup lists, details overlays, and clipboard feeds automatically enable a localized dark scrim (`{colors.surface-scrim}` at `0.76` opacity) to maintain `>= 4.5:1` readability over bright wallpapers.
- **Semantic Status Tokens:** `ok` (`#2ea06b`), `warn` (`#d9912b`), `danger` (`#d95555`), `info` (`#38bdf8`) across **Стандартная** / **Приглушённая** / **Высокий контраст** metric modes. Always paired with explicit text/iconography.

## Typography

- **Display (`Unbounded`, `600`):** Used strictly for top-level window/section brand headers (`18px` window titles, `15px` section headings, `14px` rail/top-bar titles) at `-0.015em`..`-0.02em` tight tracking (`18 / 11 = 1.64x` display-to-caption hierarchy).
- **UI Sans (`Manrope`, `400/500/600`):** Used across every menu, tab, button, table name, breadcrumb, and prose label (`13px` body, `12px` labels, `11px` strict minimum floor caption — zero sub-`11px` text).
- **Mono Telemetry (`JetBrains Mono`, `tabular-nums`):** Strictly reserved for dynamic percentages, CPU/GPU/RAM/Disk/Net readouts, temperatures `°C`, PIDs, file sizes, timestamps, `#HEX` values, file paths, keyboard badges, and code previews in **Быстрый просмотр (QuickLook)**.
- **Font Scale:** Clean `fontScale` (`90%–115%`, step `5%`) across all modules while locking bottom taskbar height strictly at `52px`.

## Layout & Spacing

- **Shell Topologies:**
  - **Navigation-Rail Split Shell (**Obsidian Explorer**, **Obsidian Task Manager**):** Full-height `{colors.bg-rail}` (`216px` collapsible) left sidebar rail + `{colors.bg-canvas}` main workspace topped by ONE clean `{spacing.topbar-height}` (`46px`–`48px`) header bar (`border-bottom: 1px solid {colors.border-hairline}`).
  - **Focused Two-Column Studio (**Студия стиля**):** Sidebar-free header + balanced left settings stack paired with right live ecosystem preview (`PrismBar`, Explorer, Task telemetry, OSD).
- **Anti-Clutter Rule (Zero Stacked Toolbars):** **Obsidian Explorer** eliminates multi-row toolbars; Back/Forward/Refresh navigation (omitting redundant visual Up button, keeping `Alt+↑` and clickable breadcrumbs), center search (`Ctrl+F`) with inline filter funnel popover, `+ Создать`, 3-mode view toggle (`Список` / `Сетка` / `Колонки` Miller Columns), `F3` dual-pane toggle, QuickLook icon button, and right **Инспектор** toggle live cleanly on one balanced bar beneath the slim tab strip (`⋯` overflow holds `Открыть в штатном Проводнике`, hidden files toggle, and `Студия стиля`).
- **Flat Tonal Telemetry (Zero Box-Inside-Box Noise):** In **Obsidian Task Manager**, the 5-subsystem header strip renders as a single flat `{colors.bg-surface-1}` container divided cleanly by `1px` vertical hairlines instead of 5 competing glowing cards.
- **Density Scale & Taskbar Lock:** Supports **Комфортная** (`36px` rows) and **Компактная** (`30px` rows), plus spacious studio rhythm, while locking the bottom **PrismBar** dock at **`{spacing.taskbar-height}` (`52px`)** with `0px` hover bleed.
- **Custom Dark Scrollbars:** Global `color-scheme: dark` and `6px` subtle translucent thumbs (`rgba(244, 244, 246, 0.14)`) across every surface.

## Elevation & Motion (Kapsula Discipline)

- **Opt-In Glassmorphism:** Default **Матовый** (`opacity: 100%`, crisp opaque obsidian). Opt-in glass modes (**Лёгкое**, **Матовое стекло**, **Жидкое** + native Windows `Mica` / `Acrylic`, `55%–100%` opacity) apply neutral smoky translucency (`backdrop-filter: blur(...)`) and zero accent-tinted aura blobs.
- **Floating High-Opacity Overlays (`0px` Reflow):** **Панель деталей** (`340px`), `context-menu`, `quicklook-panel`, `lock-inspector-panel` overlays, `file-dialog-modal`, and **Буфер обмена** sit on `{colors.bg-elevated}` (`0.97` alpha) with `{colors.border-strong}` and soft depth shadow (`0 18px 46px rgba(0, 0, 0, 0.62)`), sliding in via GPU `translate3d` with `0px` reflow on underlying tables.
- **Motion Grammar (`transform` / `opacity` / color only):**
  - `--k-ease-out`: `cubic-bezier(0.23, 1, 0.32, 1)` (`135–170ms`) for crisp row, segmented thumb, and popover transitions.
  - `--k-ease-spring`: `cubic-bezier(0.16, 1, 0.3, 1)` (`220–260ms`) for QuickLook 3D spring (`perspective(1100px) rotateX(-5deg) translate3d(0, 12px, 0) scale(0.96) → flat`), icon SVG pops (`scale(0.88)` inner `<svg>` without squishing button frame), and card entrances.
  - `--k-ease-drawer`: `cubic-bezier(0.32, 0.72, 0, 1)` (`220ms`) for sliding **Панель деталей**.
  - **Integer-Snapped Sliding Track:** Context menus animate a single `{colors.bg-surface-3}` highlight layer (`translate3d(0, Ypx, 0)`, `110ms`) behind static rows rather than flashing disconnected row fills.
  - **Zero Hover Geometry Jump:** Cards and rows NEVER translate vertically (`translateY(-2px)`) or cast cursor radial spotlights on hover. Motion stays restrained and honest, honoring **Быстрый отклик**, **Без анимаций**, and `prefers-reduced-motion`.

## Shapes

Controlled cleanly across the **Экосистема** via three geometry presets (applying to cards, controls, tabs, and overlays):
- **Чёткий (`6px`):** Crisp `6px` cards / `4px` inner controls / `10px` modals.
- **Стандарт (`10px`, Default):** Kapsula signature `10px` cards / `8px` rows & segments / `12px` menus & overlays / `16px` modals.
- **Мягкий (`14px`):** Softer `14px` cards / `10px` rows / `14px` menus / `20px` outer frames.
- **Pills (`{rounded.full}`):** Sliders, status dots, sidebar active `2.5px` indicator bars, and inline filter pills.

## Components

Interactive visual references (spines win on conflict):
- **Студия стиля:** [01-style-studio.html](mockups/01-style-studio.html)
- **Obsidian Explorer:** [02-obsidian-explorer.html](mockups/02-obsidian-explorer.html)
- **Obsidian Task Manager:** [03-obsidian-task-manager.html](mockups/03-obsidian-task-manager.html)
- **Переключатель окон, Системные плашки (OSD) и Буфер обмена:** [04-overlays-alttab-osd-clipboard.html](mockups/04-overlays-alttab-osd-clipboard.html)

| Component | Module(s) | Visual Spec & Tokens | States |
|---|---|---|---|
| `shell-window` | All windows | `{components.shell-window.background}`, hairline border, `{colors.border-hairline}` + `46–48px` header (with optional `{components.shell-window.rail}` on Explorer & Task Manager). | Focused, Unfocused, Always-on-top, Resized (`>=780×520`), Hidden (paused). |
| `sidebar-rail` | **Obsidian Explorer**, **Obsidian Task Manager** | `216px` collapsible `{components.sidebar-rail.background}`, `32px` items with `2.5px × 14px` active `{components.sidebar-rail.active-bar}` pill + soft tint + tabular counter. | Expanded, Icon-rail / Collapsed, Hover, Active, Drop target. |
| `miller-column` | **Obsidian Explorer** (`Колонки`) | Multi-column `248px` horizontal drill-down panes separated by `{components.miller-column.border}` with inline live preview + metadata column on the far right. | Folder drill-down, Multi-column overflow scroll, File preview leaf, Context menu. |
| `file-inspector` | **Obsidian Explorer** | Collapsible right `292px` `{components.file-inspector.background}` side panel with preview card, metadata KV table, SHA-256 hash, QuickLook trigger, and `Кто держит файл?`. | Collapsed, Open, Image/Code/Binary preview. |
| `segmented-control` | **Студия стиля**, **Obsidian Task Manager**, **Буфер обмена** | Matte `{components.segmented-control.background}` track with crisp `{components.segmented-control.thumb-background}` hairline-bordered sliding thumb (`translate3d`), zero neon outline. | Option switch, Resize-snap (no fly), Focus-visible. |
| `obsidian-slider` | **Студия стиля**, QuickLook video | Slim track with rainbow hue or tonal fill gradient, crisp `14px` thumb with dark hairline ring and tabular numeric readout. | Default, Hover, Dragging, Disabled (opaque lock). |
| `base-swatch-tile` | **Студия стиля** | Compact `4×2` tile with diagonal/vertical split canvas+surface preview and Russian label. | Inactive, Hover, Selected (`{components.base-swatch-tile.active-border}`). |
| `explorer-tab` | **Obsidian Explorer** | Top tab pills (`30px` height); inactive tabs carry a quiet surface background (`{components.explorer-tab.background}`) + subtle hairline border; active tab lifts cleanly (`{components.explorer-tab.active-background}` + `{components.explorer-tab.active-border}`) with a crisp `12×12px` SVG `×` close button (`22×22px` hit area). | Inactive, Hover, Active, Reordering. |
| `breadcrumb-bar` | **Obsidian Explorer** | Lives inside the single `46px` header bar: clickable path segments + inline search well (`32px`) with embedded filter funnel button (`Тип / Размер / Дата` popover). | Breadcrumb, Path-edit input (`Ctrl+L`), Search active, Filter popover open. |
| `file-row` | **Obsidian Explorer** | Virtualized `36px` / `30px` row with crisp `16px` outline SVG icon, filename, tabular size & modified date (`Тип` hides below `540px` pane width / `F3`), `<70%` scrim guard. | Default, Hover, Selected, Cut (`0.48`), Inline Rename (`F2`), Drop-target. |
| `thumbnail-tile` | **Obsidian Explorer** | Calm `{components.thumbnail-tile.background}` card with `16:10` crisp miniature preview and `2-line` name + tabular size. | Default, Hover, Selected, Cut. |
| `context-menu` | **Obsidian Explorer**, **Obsidian Task Manager** | One-level `{components.context-menu.background}` popover (`min 268px`) with single integer-snapped `{components.context-menu.track-highlight}` gliding track behind static rows, covering all daily actions (`Открыть`, `Открыть с помощью…`, `Быстрый просмотр`, Cut/Copy/Paste, `Переименовать`, `Сжать в ZIP` / `Распаковать`, `Копировать путь`, `Открыть терминал здесь`, `Закрепить` / `Вторая панель`, `Кто держит файл?`, `Свойства`, `Удалить`) plus muted `Другие расширения Windows…`. | Open (item or empty space), Track gliding, Disabled item, Danger hover, Viewport edge-flipped. |
| `quicklook-panel` | **Obsidian Explorer** | Centered `{components.quicklook-panel.background}` frame (`680×480px`) with 3D perspective spring entrance (`rotateX(-5deg) -> 0`) + floating circular Prev/Next chevron buttons outside left/right frame edges. | Image zoom/pan, Video/Audio scrub, Code (`<=2 МБ` + Копировать), PDF, Folder/Binary SHA-256. |
| `copy-progress-card` | **Obsidian Explorer** | Compact bottom-right `{components.copy-progress-card.background}` status card (`>400ms` transfers) with `scaleX` bar, tabular `МБ/с`, ETA, and conflict actions. | Transferring, Paused, Conflict (`Заменить / Пропустить / Сохранить оба`). |
| `file-dialog-modal` | All desktop modules | Centered single-layer `{components.file-dialog-modal.background}` dialog for Batch Rename (`F2`), Properties (`Alt+Enter`), Theme JSON Import, Critical OS Process confirmation. | Default, Validation error, Action pending. |
| `telemetry-strip` | **Obsidian Task Manager** | Single unified `{components.telemetry-strip.background}` horizontal bar with hairline vertical dividers between CPU, RAM, GPU, Disk, Network (`tabular-nums`); click jumps to subsystem chart. | Live ticking, Cell hover, Narrow `<960px` wrap-free layout, Degraded (`—`). |
| `process-row` | **Obsidian Task Manager** | High-density sortable row with expandable **Группа процессов**, subtle `scaleX` cell heat bar, `Не отвечает` + inline `Снять`, and auto-pause sorting on hover. | Default, Hung, Suspended, Frozen order (`Заморозка списка`), Selected. |
| `details-inspector` | **Obsidian Task Manager** | Floating `{components.details-inspector.background}` right drawer (`340px`, `0.97` opacity) sliding over workspace via `translate3d` with `0px` table reflow. | Closed, Open overlay (`0px` reflow), Suspended, PPL Protected. |
| `lock-inspector-panel` | **Obsidian Task Manager**, **Obsidian Explorer** | Dedicated sidebar view / `Ctrl+L` surface: path/port selector (`:3000` or file path), progress bar with `Отмена` (`8s` cap), locking PID list + `Снять и освободить`. | Idle, Scanning, Locks found, Free («Ресурс никем не занят»). |
| `perf-chart-card` | **Obsidian Task Manager** | Clean `{components.perf-chart-card.background}` 60s SVG area chart with `1.5px` stroke, interactive hover crosshair tooltip, core grid, **Топ-3 потребителя**, and 3-tier **Слой датчиков** segmented control. | Live 60s stream, Crosshair hover, dGPU/iGPU, Tier 1/2/3 sensors (`—` honest fallback). |
| `startup-row` | **Obsidian Task Manager** | Unified list across all 4 **Источники автозагрузки** filtered by `SegmentedControl`, impact label, delay time, `Новая запись` / `Битая запись` pills, and clean toggle switch. | Enabled, Disabled (reversible), New, Broken. |
| `alttab-card` | **Переключатель окон** | Matte `{components.alttab-card.background}` window frame (`218×148px`) with crisp miniature dark desktop UI preview, hover/focus `×` close, middle-click close, `{components.alttab-card.active-border}` active frame. | Default, Hover, Active, Keyboard focus, Closing. |
| `osd-capsule` | **Системные плашки (OSD)** | Non-activating (`WS_EX_NOACTIVATE`) `{components.osd-capsule.background}` capsule (`248×48px`), `18px` geometric icon, `scaleX` Terracotta bar (danger when muted), tabular readout. | Volume/Mute, Brightness, Layout `RU/EN`, Caps/Num, Media track. |
| `clipboard-card` | **Буфер обмена** | Compact `{components.clipboard-card.background}` card inside `364×488px` HUD inspired by Kapsula `CommandHudSurface`, previews text/code/HEX swatch/screenshot, inner-SVG-pop Pin control. | Default, Hover, Selected (`↑`/`↓`), Pinned (`{components.clipboard-card.pinned-border}`). |
| `status-badge` | All modules | Hairline `{components.status-badge.radius}` pill pairing semantic tone and explicit Russian label. | `ok`, `warn`, `danger`, `neutral`. |

## Do's and Don'ts

| Do | Don't |
|---|---|
| Ground every screen in Kapsula's Architectural Obsidian hierarchy (`#0e0e11` / `#121216` / `#17171c` / `#1f1f26` / `#282831`) with quiet `0.075` hairlines and `#d95826` Terracotta accents. | Use AI-slop indigo glow halos, radial cursor spotlights, rainbow borders, or nested boxes inside boxes. |
| Keep ONE `46px` header bar per window, hiding secondary filters inside clean popovers or `SegmentedControl` tracks. | Stack 3 competing toolbars above file lists or cram 40 pill buttons onto one screen. |
| Use `Unbounded` (`14–18px`) strictly for window/section titles, `Manrope` (`11–14px`) for UI chrome, and `JetBrains Mono` (`tabular-nums`) for telemetry/paths/codes. | Let any readable caption drop below `11px`, use `--font-mono` for Russian prose, or let muted ink fall below `4.5:1` contrast. |
| Animate sliding menu tracks (`translate3d`), QuickLook 3D spring, floating drawers (`0px` reflow), and inner SVG pops via `transform` and `opacity`. | Animate `width`, `height`, `border-radius`, `all`, or bounce/lift cards vertically on hover. |
| Pair crisp geometric `1.5px` outline SVGs with authentic miniature UI previews and custom dark scrollbars everywhere. | Use emoji, inline tutorial banners, light themes, or white system scrollbars. |
