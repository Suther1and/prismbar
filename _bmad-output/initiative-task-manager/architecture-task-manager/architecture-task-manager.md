---
name: 'prismbar-2'
type: architecture-spine
purpose: build-substrate
altitude: initiative
paradigm: 'multi-window Tauri v2 desktop shell with isolated single-binary Elevated Helper, shared Rust OS services, and unified WebView2 renderer'
scope: 'PrismBar 2.0 Windows 11 desktop shell suite (Theme Profile & Style Studio, Obsidian Explorer, Obsidian Task Manager + Elevated Helper + Lock Inspector/Sensors/Startup, Alt+Tab / OSD / Win+V Overlays)'
status: final
created: '2026-11-24'
updated: '2026-11-24'
binds: [R1, R2, R3, R4, R5, R6, R7, R8, R9, R10, R11, AD-1, AD-2, AD-3, AD-4, AD-5, AD-6, AD-7]
sources:
  - ../initiative-task-manager.md
  - ../prd-task-manager/prd-task-manager.md
  - ../prd-task-manager/addendum.md
  - ../ux-task-manager/DESIGN.md
  - ../ux-task-manager/EXPERIENCE.md
  - ../../initiative-testbar/architecture-testbar/architecture-testbar.md
---

# Architecture Spine — PrismBar 2.0

## Design Paradigm

**Multi-Window Native Shell + Isolated Elevated Helper + Single-Source Reactive Renderer** built on **Tauri v2 (Rust + Win32/COM/WinRT/DWM/ETW)** and **React 19 / TypeScript / Vite (WebView2)** packaged as one standalone Windows 11 executable (`PrismBar.exe` / Cargo binary `prismbar`).

- **Medium-Integrity Rust Core (`src-tauri/src/`)** runs the desktop shell, owns the single `WindowCoordinator`, shared `ThemeService` (`%APPDATA%\ObsidianShell\theme.json`), `ConfigService` (`%APPDATA%\PrismBar\config.json`), shared `FileExplorer` engine + `IconCache`/thumbnail LRU, consolidated `TelemetryService` + `NetworkMonitor`, `ClipboardService`, `DwmThumbHost`, token-gated `prismql` Range protocol, and centralized non-blocking `WH_KEYBOARD_LL` / `WH_MOUSE_LL` hooks. All user applications and games launched from PrismBar Start or Obsidian Explorer remain strictly medium-integrity.
- **Isolated Elevated Helper (`--elevated-helper` / `--elevated-helper --once`)** runs from the exact same binary via a one-time UAC Task Scheduler logon task (`\PrismBar\ElevatedHelper`) or ephemeral single-session UAC elevation, exposing a Medium-IL-accessible User-SID-ACL Named Pipe with a closed allow-listed JSON-RPC protocol for privileged operations (elevated window soft-close, process/tree kill, suspend/priority, ETW per-process network, cancelable file-lock handle scan, NVMe/Tier-3 sensor reads, system-level Startup management, Tier-3 `PawnIO` lifecycle, graceful updater `Shutdown`, and elevated `Ctrl+Shift+Esc`/`Alt+Tab` hotkey relay).
- **Shared React WebView2 Renderer (`src/`)** serves all 9 WebView2 windows from one Vite bundle merged into one Chromium renderer process (`--process-per-site`, `CalculateNativeWinOcclusion` disabled in `main.rs`) routed by `?view=<label>` and synchronized live via `theme-updated` (`<= 150 ms`).

## Inherited Invariants

PrismBar 2.0 extends the completed PrismBar baseline spine (`_bmad-output/initiative-testbar/architecture-testbar/architecture-testbar.md`). Baseline IDs `AD-1`..`AD-7` remain binding and unrenumbered; explicit PrismBar 2.0 extensions or supersessions are documented alongside `AD-8`..`AD-15`.

| Inherited | From parent | Binds here |
| --- | --- | --- |
| `AD-1` (Three Pre-Warmed Non-Resizable Shell Windows) | `architecture-testbar.md` | Preserves `resizable: false`, `dragDropEnabled: false`, visibility-only `SW_SHOW`/`SW_HIDE` (never `1×1` shrink), `MA_NOACTIVATE` preview handling, and `180 ms` click-outside debounce on existing shell windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`). **Superseded clause:** `FlyoutKind::Osd` is migrated onto dedicated `osd` window in `AD-13` (preserving in-place `sound` flyout wheel updates). |
| `AD-2` (Zero `explorer.exe` Injection, Single-Instance, AppBar/Watchdog) | `architecture-testbar.md` | Prohibits DLL injection / `ReadProcessMemory` on `explorer.exe`; preserves single-instance mutex, hidden top-level `WS_OVERLAPPED` `TaskbarCreated`/AppBar window, HiDPI `SPI_GETWORKAREA` capture/restore, `--watchdog` process (supporting both live `%LOCALAPPDATA%\PrismBar\recovery-workarea.json` and legacy `TestBar` path fallback), and `Ctrl+Alt+Shift+Esc` full recovery (extended to release all `AD-11` hotkeys). |
| `AD-3` (Non-Blocking Global Hooks via Bounded Channel) | `architecture-testbar.md` | Prohibits Tauri IPC, `SetWindowPos`, or blocking I/O inside `WH_KEYBOARD_LL`/`WH_MOUSE_LL` callbacks; keeps `DeviceEventFilter::Always` and lone-Win `0xE8` swallow. **Explicit amendment (`AD-11`):** extends lone-Win handling to centralized interception of configured chords (`Win+E`, `Ctrl+Shift+Esc`, `Alt+Tab`/`Alt+Shift+Tab`, `Win+V`, `Ctrl+Alt+Shift+Esc`) with `0xE8` Start-suppression on consumed `Win+E`/`Win+V`, while forwarding all other `Win+*` chords unmodified. |
| `AD-4` (Single Persistent Config Authority & Command-Scoped Mutations) | `architecture-testbar.md` | Preserves atomic `tmp` + flush + retry `rename` and command-scoped IPC mutations for `%APPDATA%\PrismBar\config.json` (with one-time copy/fallback migration from legacy `%APPDATA%\TestBar\config.json` so pins/Spaces/autostart never vanish on upgrade). Visual theme state moves exclusively to `theme.json` (`AD-8`); pinned binary clipboard PNGs live outside `config.json` (`AD-14`). |
| `AD-5` (Dynamic Library & Graceful Hardware/COM Probing) | `architecture-testbar.md` | Preserves dynamic `LoadLibraryW("nvml.dll")`, RAII COM guards checking `CoInitializeEx` `HRESULT` (never calling `CoUninitialize` on `RPC_E_CHANGED_MODE`), dedicated MTA WinRT SMTC worker, 3-role `IPolicyConfig`, and structured error/fallback propagation. |
| `AD-6` (Unified `IconCache`, Diff-Only IPC, Hydration & Fullscreen Authority) | `architecture-testbar.md` | Preserves 256-LRU namespaced `IconCache` + `get_icons(keys)`, continuous collectors with hidden-window IPC suppression and show-time hydration, and single `classify_fullscreen()` authority. |
| `AD-7` (Win11 24H2-Compatible OS Integrations, Security & Pure-Core Testability) | `architecture-testbar.md` | Preserves Win32-independent pure logic modules (`cargo test` + Vitest), UWP `CoreWindow` AUMID icon resolution, 2-tier 6-column tray, portable `.exe` non-MSIX constraints, and strict local CSP (**extended strictly** in `AD-10` for local bundled `.woff2` fonts, `pdfjs-dist` worker, and `prismql` QuickLook streaming). |

## Invariants & Rules

```mermaid
flowchart LR
  subgraph Renderer["Shared WebView2 Renderer (--process-per-site)"]
    W_Shell["Shell Views: taskbar, taskbar-secondary, start (+ Style Studio), flyout"]
    W_Exp["Desktop View: explorer"]
    W_TM["Desktop View: task_manager"]
    W_Ov["Overlay Views: alttab, osd, clipboard"]
  end

  subgraph Core["Medium-Integrity Rust Core (PrismBar.exe)"]
    IPC["Typed Tauri IPC & Scoped Events"]
    QL["prismql Async Range Protocol (Token-Gated)"]
    Coord["WindowCoordinator (Lifecycle, Resize, Idle-Suspend, Pending Handoffs)"]
    Theme["ThemeService (%APPDATA%\\ObsidianShell\\theme.json)"]
    Cfg["ConfigService (%APPDATA%\\PrismBar\\config.json)"]
    Hooks["Centralized Hook Router (WH_KEYBOARD_LL / WH_MOUSE_LL)"]
    FS["Shared FileEngine + Thumbnail LRU + SHA-256 + Watcher"]
    Coll["Consolidated Collector (sysinfo/NVML/DXGI + GetIfTable2 + Sensors)"]
    Clip["ClipboardService (Text + 80MiB PNG Vault)"]
    DwmHost["Native DWM Backing HWND (alttab-thumbs)"]
    PipeClient["Helper Named Pipe Client"]
  end

  subgraph Helper["Isolated Elevated Helper (--elevated-helper / --once)"]
    PipeSrv["User-SID + Medium-IL SDDL Named Pipe Server (Allow-Listed RPC)"]
    PrivOps["SoftClose, Process/Tree Kill, Suspend, Priority, Locks, System Startup, Shutdown"]
    EtwSens["On-Demand ETW Net + NVMe IOCTL + Verified Tier-3 PawnIO"]
    ElevHook["Out-of-Band WinEvent + Elevated Hook Relay (Ctrl+Shift+Esc, Alt+Tab)"]
  end

  W_Shell & W_Exp & W_TM & W_Ov -->|invoke/listen| IPC
  W_Exp -->|HTTP 200/206 + HEAD| QL
  IPC --> Coord & Theme & Cfg & FS & Coll & Clip & DwmHost
  Hooks -->|bounded try_send| Coord
  Theme -->|atomic write & watch| ExtApps["External Ecosystem: Kapsula, Screenshotter"]
  Coord & Coll & FS --> PipeClient
  PipeClient <-->|SDDL User-SID + ML:ME Pipe| PipeSrv
  PipeSrv --> PrivOps & EtwSens & ElevHook
  ElevHook -->|async relay frame| PipeSrv
  PipeClient -.->|normalized state & handoffs| Coord
```

### AD-8 — Ecosystem Theme Profile (`theme.json`) Authority & Locked `52px` Taskbar [ADOPTED]
- **Binds:** R1, R2, R3, R11
- **Prevents:** Visual schema drift between PrismBar, `Kapsula`, and `Screenshotter`; dual-authority conflicts between `config.json` and `theme.json`; lost unknown keys on partial updates; silent corruption crashes; upgrade data loss from legacy `TestBar` paths; and taskbar height regressions (`58px` vs `52px`) under `density` or `fontScale` changes.
- **Rule:**
  1. **Single Theme Authority & Legacy Retirement:** `%APPDATA%\ObsidianShell\theme.json` is the sole persistence authority for visual theme state (`schemaVersion: 1`, monotonic `revision: u64`, RFC 3339 `updatedAt`, `activePresetId`, 5 parameter groups, precomputed `resolvedTokens`, `presets[]`, and `#[serde(flatten)] extra` preserving unknown keys on every read/write). Once migrated, legacy appearance writers/importers in `config.rs` are retired: `%APPDATA%\PrismBar\config.json` MUST NOT store or accept writes for active visual theme fields. For `accent.mode = "per_space"`, `theme.json` owns `accent.mode` + fallback `accent.hex` (`resolvedTokens.accentHex`), while PrismBar Space definitions in `config.json` supply optional per-Space tint overrides consumed strictly inside `StartView` without mutating `theme.json`.
  2. **Canonical Schema v1, Clamps & Architectural Obsidian Defaults:**
     ```json
     {
       "schemaVersion": 1,
       "revision": 1,
       "updatedAt": "2026-11-24T12:00:00Z",
       "activePresetId": "architectural-obsidian",
       "palette": {
         "basePreset": "obsidian",
         "baseFineTune": { "hueShift": 0.0, "tint": 0.0, "lightness": 0.0 },
         "surfaceContrast": 1.0,
         "borderStrength": 1.0,
         "surfaceGradients": false,
         "gradientStrength": 0.0
       },
       "glass": {
         "depthPreset": "matte",
         "opacity": 1.0,
         "backdropMode": "none",
         "specularBevel": 0.0
       },
       "accent": {
         "mode": "custom",
         "hex": "#d95826",
         "rgb": "217, 88, 38",
         "syncWindowsAccent": false,
         "glowStrength": 0.0,
         "semanticPalette": "standard"
       },
       "geometry": {
         "radiusProfile": "standard",
         "density": "comfortable",
         "fontScale": 1.0
       },
       "motion": {
         "preset": "fluid_spring",
         "speedScale": 1.0,
         "tactilePress": true
       },
       "resolvedTokens": {
         "bgCanvas": "#0e0e11",
         "bgRail": "#121216",
         "bgSurface1": "#17171c",
         "bgSurface2": "#1f1f26",
         "bgSurface3": "#282831",
         "bgElevated": "rgba(24, 24, 30, 0.97)",
         "surfaceScrim": "#09090c",
         "scrimAlpha": 0.76,
         "scrimActive": false,
         "surfaceRgbHi": "23, 23, 28",
         "surfaceRgbLo": "14, 14, 17",
         "borderHairline": "rgba(244, 244, 246, 0.075)",
         "borderStrong": "rgba(244, 244, 246, 0.155)",
         "inkPrimary": "#f4f4f6",
         "inkSecondary": "#a6a6b2",
         "inkMuted": "#9494a3",
         "inkDisabled": "#646473",
         "accentHex": "#d95826",
         "accentRgb": "217, 88, 38",
         "accentBtnHex": "#bd461a",
         "accentBtnHoverHex": "#a63a13",
         "accentHoverHex": "#e56c3c",
         "accentSoft": "rgba(217, 88, 38, 0.14)",
         "accentBorder": "rgba(217, 88, 38, 0.36)",
         "accentFocus": "rgba(217, 88, 38, 0.64)",
         "okHex": "#2ea06b",
         "okInk": "#5cd49b",
         "warnHex": "#d9912b",
         "warnInk": "#f3b558",
         "dangerHex": "#d95555",
         "dangerInk": "#fca5a5",
         "infoHex": "#38bdf8",
         "infoInk": "#7dd3fc",
         "radiusXsPx": 6,
         "radiusSmPx": 8,
         "radiusMdPx": 10,
         "radiusLgPx": 12,
         "radiusXlPx": 14,
         "radiusModalPx": 16,
         "radiusChassisPx": 20,
         "rowHeightPx": 36,
         "densityScale": 1.0,
         "fontScale": 1.0,
         "motionDurationScale": 1.0,
         "taskbarHeightPx": 52
       },
       "presets": []
     }
     ```
     Each item in `presets[]` has `{ id, name, updatedAt, palette, glass, accent, geometry, motion }` + `#[serde(flatten)] extra`. Allowed enums: `basePreset` ∈ `obsidian | midnight | espresso | pine | graphite | oled | basalt | amethyst`; `depthPreset` ∈ `matte | light | frosted | liquid`; `backdropMode` ∈ `none | blur | mica | acrylic`; `accent.mode` ∈ `custom | per_space`; `semanticPalette` ∈ `standard | muted | high_contrast`; `radiusProfile` ∈ `sharp | standard | soft`; `density` ∈ `compact | comfortable | spacious`; `motion.preset` ∈ `fluid_spring | snappy | none`. Rust clamps every numeric field on read/write (`glass.opacity` `0.55..=1.0`, `geometry.fontScale` `0.90..=1.15`, `motion.speedScale` `0.5..=2.0`, `palette.surfaceContrast` `0.8..=1.4`, `palette.borderStrength` `0.0..=2.0`, `palette.gradientStrength` / `glass.specularBevel` / `accent.glowStrength` `0.0..=1.0`, `baseFineTune.hueShift` `-180.0..=180.0`, `tint` `-1.0..=1.0`, `lightness` `-0.12..=0.12`). `scrimActive` is `true` iff `glass.opacity < 0.70`, engaging `surfaceScrim` at `scrimAlpha = 0.76` to guarantee `>= 4.5:1` WCAG AA contrast. Ambient background aura blobs and cursor radial hover spotlights MUST NOT be rendered.
  3. **Atomic Persistence, Migration, Watch & Sync:**
     - Every write computes `resolvedTokens` in Rust, increments `revision`, writes `theme.json.tmp`, flushes, and performs retry-safe atomic rename.
     - First run (when `theme.json` does not exist) reads `%APPDATA%\PrismBar\config.json` (fallback `%APPDATA%\TestBar\config.json`), maps `carbon`→`oled`, `emerald`→`pine`, `solid`/`matte`→`matte`, `obsidian`→`frosted`, `crystal`→`light`, upgrades untouched legacy Indigo defaults to Architectural Obsidian matte Terracotta, and preserves explicit custom choices. Behavioral `config.json` retains its existing one-time fallback migration from `%APPDATA%\TestBar\config.json` (`AD-4`).
     - Corrupt/unparseable `theme.json` is moved to `theme.corrupt.<YYYYMMDD-HHMMSS>.json`, defaults are written cleanly, and a single non-blocking toast is emitted.
     - One parent-directory watcher (`notify`, `40 ms` debounce, deduplicated by `revision`) detects external edits and broadcasts `theme-updated` to all open PrismBar windows within `<= 150 ms` while syncing `backdrop.rs` (`backdropMode`, `opacity`, `radiusProfile`).
  4. **Locked `52px` Taskbar Height:** Bottom PrismBar taskbar logical height is fixed globally at `52px` (`EDGE_APPBAR_LOGICAL_HEIGHT = 52`, `DOCK_BAR_LOGICAL_HEIGHT = 52.0`, `DOCK_BOTTOM_PAD_LOGICAL = 12.0`, `DOCK_APPBAR_LOGICAL_HEIGHT = 64`, `taskbar` / `taskbar-secondary` window logical `height = 80` = `16px` top pad + `52px` capsule + `12px` bottom float) across `coordinator.rs`, `lib.rs`, `tauri.conf.json`, and `tokens.css` (superseding legacy `58px`), invariant across all `density` and `fontScale` settings.

### AD-9 — Multi-Window Frameless Host, Own-Process Desktop Windows, Backdrop Banding, Resize, DnD & Idle Suspension [ADOPTED]
- **Binds:** R3, R4, R5, R7, R10, R11
- **Prevents:** `WS_THICKFRAME` border artifacts on transparent Win11 windows, own-process desktop windows vanishing from Taskbar/`Alt+Tab` or suiciding the shell on End Task, topmost `backdrop.rs` underlays floating above normal apps or occluding `alttab-thumbs`, WebView2 `dragDropEnabled` hijacking intra-window drags, clipped layouts under `TextScaleFactor`, and hidden modules exceeding `< 0.5%` idle CPU or `<= 140 MB` delta RAM.
- **Rule:**
  1. **Window Registry & Capabilities Matrix:** `tauri.conf.json` declares all 9 pre-warmed WebView2 windows with `visible: false` (sharing one Chromium renderer via `main.rs` `--process-per-site` and disabled `CalculateNativeWinOcclusion`), and `capabilities/default.json` grants `core:default`, `core:event:default`, `core:window:default`, `core:window:allow-start-dragging`, `core:window:allow-set-always-on-top`, `core:webview:default`, and `updater:default` across all 9 labels:
     - **Existing shell windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`):** `resizable: false`, `decorations: false`, `transparent: true`, `shadow: false`, `alwaysOnTop: true`, `skipTaskbar: true`, `dragDropEnabled: false` (`AD-1`).
     - **Desktop app windows (`explorer`, `task_manager`):** `resizable: false`, `decorations: false`, `transparent: true`, `shadow: false`, `alwaysOnTop: false`, `skipTaskbar: false`, `visible: false`, **`dragDropEnabled: true`** (`<= 80 ms` p95 show via `SW_SHOW`).
     - **System overlays (`alttab`, `osd`, `clipboard`):** `resizable: false`, `decorations: false`, `transparent: true`, `shadow: false`, `alwaysOnTop: true`, `skipTaskbar: true`, `visible: false`, `dragDropEnabled: false`.
  2. **Own-Process Desktop Window Safety (`explorer` & `task_manager`):**
     - `windows_tracker.rs` and `Alt+Tab` MUST allowlist visible own-process desktop HWNDs (`explorer`, `task_manager`) under distinct synthetic group keys (`prismbar:explorer`, `prismbar:task_manager`) while continuing to exclude shell/overlay/underlay windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`, `alttab`, `alttab-thumbs`, `osd`, `clipboard`, `backdrop` underlays).
     - `WindowEvent::CloseRequested` on `explorer` and `task_manager` MUST call `api.prevent_close()` and route to `WindowCoordinator::hide_window(label)` (never destroying the pre-warmed WebView2).
     - Taskbar "End Task" and `Alt+Tab` close (`×`/middle-click) MUST check whether the target `hwnd` belongs to `std::process::id()`: if so, invoke `WindowCoordinator::hide_window(label)` instead of `TerminateProcess(own_pid)` or raw `WM_CLOSE`.
  3. **Topmost-Matched Backdrop Banding & Custom Frameless Resize:**
     - `backdrop.rs` MUST create each underlay in the **same Z-order band** as its owner: `WS_EX_TOPMOST` only for topmost windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`, `clipboard`, `osd`), and **non-topmost** owned/sibling underlay for `explorer` and `task_manager` (switching topmost dynamically only when `task_manager` toggles Always-on-Top), synced continuously via `WM_WINDOWPOSCHANGED` subclassing during native `startDragging` (`WM_ENTERSIZEMOVE`) and custom resize. `alttab` is **explicitly excluded** from `backdrop.rs` window-level DWM blur so no blur underlay can sit between `alttab` and `alttab-thumbs` (`AD-12`).
     - Interactive resizing of `explorer` and `task_manager` (keeping `resizable: false` to avoid `WS_THICKFRAME` border artifacts) uses 8 edge/corner hit zones (`6px` edges / `10px` corners) invoking Rust-tracked `start_frameless_resize(label, edge)` calling `SetWindowPos` (throttled to monitor refresh, clamped to minimum `780×520` logical × `effective_scale = (dpi / 96.0) * (text_scale_factor / 100.0)`). Window move uses `startDragging` plus double-click maximize/restore to monitor work area.
  4. **Three-Path Drag-and-Drop Contract (`explorer` & `task_manager`):**
     - **Inbound OS drops** (external files into `explorer`, Lock Inspector, or Startup Manager) MUST be handled via Tauri `onDragDropEvent` (`tauri://drag-drop`, physical `(x, y)` divided by `effective_scale`).
     - **Intra-window drags** (files onto folders/tabs/panes/sidebar, tab/favorite reorder) MUST use **Pointer Events** (`pointerdown`/`pointermove`/`pointerup` custom drag controller), NEVER HTML5 `draggable` (which conflicts with WebView2 `dragDropEnabled: true`).
     - **Outbound OS drags** (dragging selected files out of `explorer` window bounds into Telegram, browsers, or Desktop) hand off to Rust Win32 OLE `DoDragDrop` (`CF_HDROP` `IDataObject` with `DROPEFFECT_COPY | DROPEFFECT_MOVE`).
  5. **Monitor Persistence, Idle Suspension & Show Re-Attach:** `WindowCoordinator` persists logical bounds + monitor ID for `explorer` and `task_manager` in `config.json`, falling back safely to the primary monitor work area if disconnected. On `SW_HIDE`, `WindowCoordinator` immediately emits `window-visibility(false)` (setting `data-window-hidden="true"` to pause CSS animations), tears down `explorer` `ReadDirectoryChangesW` watchers and cancels search/folder-size tasks, stops `task_manager` pollers and Helper ETW, and unregisters `alttab` DWM thumbnails. On `SW_SHOW`, `WindowCoordinator` pushes fresh hydration state and immediately re-attaches `explorer` active-tab/pane watchers with a 1-shot diff refresh.

### AD-10 — Token-Gated QuickLook Protocol, Bundled `pdfjs-dist` & Scoped Local CSP [ADOPTED]
- **Binds:** R3, R4, R6, R11
- **Prevents:** Multi-GB RAM spikes when previewing large media, arbitrary local filesystem reads or SVG script execution in WebView2, broken PDF rendering under `main.rs` `--disable-extensions`, file-locking conflicts during preview, and over-broad CSP openings.
- **Rule:**
  1. **Opaque CSPRNG Token-Gated URI Scheme:** Rust registers `register_asynchronous_uri_scheme_protocol("prismql", ...)` (resolved by Windows WebView2 as `http://prismql.localhost/<token>`). Raw filesystem paths MUST NEVER be accepted in URLs. `quicklook_open(path)` canonicalizes the target path, mints a 128-bit URL-safe token via OS CSPRNG (`getrandom`), stores it in a bounded Rust session table (`max = 8` active tokens, cleared on `quicklook_close` or `explorer` hide), and returns `{ token, url, kind, mime, sizeBytes }`.
  2. **Non-Locking `GET`/`HEAD` & Bounded `206` Range Streaming:** The async handler opens files with Windows share flags **`FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE`** (so QuickLook never blocks renames or deletes), supports `HEAD` (`Content-Length`, `Accept-Ranges: bytes`, `Content-Type`), Range `GET` (`206 Partial Content`, hard chunk cap **`<= 2 MiB`** per response even on open-ended `bytes=0-`), and non-Range `GET` (`200 OK`, for images/PDF chunks/bounded assets). Every response includes `X-Content-Type-Options: nosniff` and explicit `Access-Control-Allow-Origin` restricted to the local Tauri origin (`http://tauri.localhost` in release, `http://localhost:1420` in dev). Text/Code previews enforce a hard `2 MiB` truncation cap in Rust before UTF-8 decoding; `.svg` files MUST render exclusively via `<img>` (never `<iframe>`/`<object>`).
  3. **Bundled `pdfjs-dist` & Local Fonts (Preserving Lean WebView2):** Keep `--disable-extensions` and `msPdfOOUI` disabled in `main.rs` to protect the `<= 140 MB` RAM budget. Render PDFs in QuickLook via locally bundled **`pdfjs-dist`** onto `<canvas>` using a local module/blob worker reading bytes from `http://prismql.localhost/<token>`. Bundle local Cyrillic+Latin `.woff2` subsets (`Unbounded`, `Manrope`, `JetBrains Mono`) in `src/assets/fonts/`.
  4. **Scoped CSP (Extending `AD-7`):** `tauri.conf.json` enforces strictly:
     `default-src 'self'; font-src 'self'; img-src 'self' data: http://prismql.localhost prismql:; media-src 'self' http://prismql.localhost prismql:; connect-src 'self' http://prismql.localhost prismql:; worker-src 'self' blob:; style-src 'self' 'unsafe-inline'`
     Zero external web origins are permitted.

### AD-11 — Isolated Single-Binary Elevated Helper, Medium-IL User-SID Pipe & Centralized Hotkey Router [ADOPTED]
- **Binds:** R3, R7, R8, R9, R10, R11
- **Prevents:** UAC prompt spam, Medium-IL `ERROR_ACCESS_DENIED` on High-IL pipes, accidental elevation of user apps/games, arbitrary RCE over IPC, Helper locking `PrismBar.exe` during auto-updates, Helper killing the shell's own PID, UIPI-blocked `Alt+Tab` focus/navigation deadlocks over elevated games, and un-restored Windows hotkeys.
- **Rule:**
  1. **Single-Binary Subcommands & Updater Shutdown:** `main.rs` parses Helper CLI flags before WebView2 initialization and before acquiring the UI single-instance mutex:
     - `--register-helper` (1-time UAC `runas`): registers Task Scheduler logon task `\PrismBar\ElevatedHelper` (`TASK_TRIGGER_LOGON` for current user SID, `TASK_RUNLEVEL_HIGHEST`, `DisallowStartIfOnBatteries = false`, `ExecutionTimeLimit = PT0S`, 3 restart retries) and starts it immediately.
     - `--unregister-helper`: stops any running helper, deletes `\PrismBar\ElevatedHelper`, and exits.
     - `--elevated-helper`: acquires `Local\ObsidianShell_ElevatedHelper_<user_sid>` mutex and serves the Named Pipe persistently.
     - `--elevated-helper --once --parent-pid <pid>` (`FR-13` 1-time admin mode without logon task): serves the same Named Pipe for the current session and exits automatically when `<pid>` exits.
     - `updater.rs` `before_install()` MUST invoke Helper `Shutdown` over the pipe and wait up to `2 s` for Helper process exit before replacing the binary.
  2. **Channel Security (Mandatory Integrity Label + Canonical Exe + Closed Allow-List):**
     - Helper creates `\\.\pipe\ObsidianShell_ElevatedHelper_<user_sid>` with `PIPE_TYPE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS` and explicit SDDL **`D:(A;;GA;;;SY)(A;;GA;;;<user_sid>)S:(ML;;NW;;;ME)`** (allowing ONLY LocalSystem and the owning user SID at Medium integrity or above, preventing High-IL `NO_WRITE_UP` rejection of Medium-IL PrismBar).
     - On connect, Helper checks `GetNamedPipeClientProcessId`: verifies token user SID == owning user SID AND case-insensitive canonical `QueryFullProcessImageNameW` == Helper's own `GetModuleFileNameW` (never hardcoding literal filename).
     - Length-prefixed JSON frames (`u32 LE` + UTF-8, max `4 MiB`). First frame is `Handshake { protocolVersion: 1, appVersion, uiPid, watchdogPid }`. On `appVersion` mismatch, Helper returns `VersionMismatch` (triggering 1-click task refresh) while still permitting `Ping`, `Shutdown`, and `ManageTier3Sensor(status)` so updates never deadlock.
     - **Closed RPC Allow-List:** `Ping`, `Handshake`, `Shutdown`, `SoftCloseWindow(hwnd)`, `KillPid`, `KillTree`, `SuspendResume`, `SetPriority` (5 safe levels: Idle / BelowNormal / Normal / AboveNormal / High — `REALTIME_PRIORITY_CLASS` forbidden), `QueryProcessDetails`, `StartEtwNet`, `StopEtwNet`, `ScanFileLocks` (`8s` hard cap + scan ID + streaming partial frames), `CancelFileLockScan(scan_id)`, `ReadNvmeTemp`, `ReadTier3CpuTemp`, `ToggleSystemStartup`, `ManageSystemStartup` (`delete` | `edit_args` for system sources / `Битая запись`), `ManageTier3Sensor` (`status` | `install` | `uninstall`), `SetElevatedHookRelay(hotkey_mask, alttab_session_active)`. Arbitrary shell/process execution commands are strictly forbidden.
     - **Self-PID & Disconnect Guards:** Helper MUST reject `KillPid`/`KillTree`/`SuspendResume` targeting its own PID, `uiPid`, or `watchdogPid`. On `ERROR_BROKEN_PIPE`, Helper immediately stops active ETW sessions, cancels lock scans, and disables its elevated hook relay.
  3. **Centralized Hotkey Router (`AD-3` Amendment) & Full Elevated Relay:**
     - Medium-integrity `win_shell.rs` runs one non-blocking `WH_KEYBOARD_LL` router (`AD-3` bounded channel `capacity = 64`) intercepting enabled chords: lone `Win`, `Win+E`, `Ctrl+Shift+Esc`, `Alt+Tab`/`Alt+Shift+Tab`, `Win+V`, and `Ctrl+Alt+Shift+Esc`. Whenever `Win+E` or `Win+V` is consumed, `win_shell.rs` suppresses native Start on `Win` key-up via `0xE8` injection (forwarding all other `Win+*` chords unmodified).
     - Helper tracks foreground window elevation **out-of-band** via `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` into an `AtomicBool` (ZERO `OpenProcess`/token checks inside Helper's `WH_KEYBOARD_LL` callback). When foreground is elevated and `Ctrl+Shift+Esc` or `Alt+Tab` triggers, Helper calls `AllowSetForegroundWindow(uiPid)` before relaying the async frame over the pipe with a monotonic event ID deduplicated in `WindowCoordinator`. While `alttab_session_active` is true over an elevated window, Helper relays the full session keys (`Tab`, `Shift+Tab`, arrows, `Esc`, `Alt` key-up) so `alttab` never stalls open.
     - On PrismBar exit, crash/watchdog, or `Ctrl+Alt+Shift+Esc`, both medium-integrity hooks and Helper relay unhook immediately and synthesize clean release for any latched modifiers.

### AD-12 — Native DWM Backing HWND for `Alt+Tab` Live Thumbnails [ADOPTED]
- **Binds:** R10, R11
- **Prevents:** `DwmRegisterThumbnail` failing on `WS_EX_NOREDIRECTIONBITMAP` windows, `backdrop.rs` blur occluding live thumbnails, `> 40 ms` `Alt+Tab` open latency, and CPU-heavy GDI polling loops.
- **Rule:**
  1. **Dedicated Non-Redirectionless Backing HWND:** Rust maintains one lightweight native top-level backing window `alttab-thumbs` (`WS_POPUP`, `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST` — explicitly **WITHOUT** `WS_EX_NOREDIRECTIONBITMAP` and **WITHOUT** `WS_EX_LAYERED`), configured with `DwmExtendFrameIntoClientArea(hwnd, &MARGINS { -1, -1, -1, -1 })`, clearing client pixels to `ARGB(0,0,0,0)` on `WM_ERASEBKGND`/`WM_PAINT`, and returning `HTTRANSPARENT` on `WM_NCHITTEST`.
  2. **Deterministic Z-Order & Alpha Cutouts:** `WindowCoordinator` is the sole Z-order authority for the pair: `alttab` WebView2 (excluded from `backdrop.rs` window-level DWM blur per `AD-9`) sits strictly above `alttab-thumbs`. Each `alttab-card` preview slot paints transparent `rgba(0,0,0,0)` cutouts while card chrome, title, icon, and hover `×` sit above in WebView2. Frontend reports physical `{ hwnd, rect }` slots via `sync_alttab_thumbnails`; Rust binds `DwmRegisterThumbnail(alttab_thumbs_hwnd, target_hwnd)` with `DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY`.
  3. **Minimized Fallback & Immediate Teardown:** For iconic/minimized windows or failed `DwmRegisterThumbnail` calls, Rust flags `fallback: true` so WebView2 renders its last cached `PrintWindow(PW_RENDERFULLCONTENT)` bitmap or a clean matte native-icon card. On `alttab` hide or cancel, Rust immediately unregisters every thumbnail handle (`DwmUnregisterThumbnail`) and hides `alttab-thumbs` (`SW_HIDE`).

### AD-13 — Dedicated Non-Activating `osd` Overlay (Superseding `AD-1` `FlyoutKind::Osd`) [ADOPTED]
- **Binds:** R10, R11
- **Prevents:** OSD capsules stealing foreground focus from fullscreen DirectX/Vulkan games or text editors, and preemption races between Volume OSD and click-opened shell flyouts.
- **Rule:**
  1. **Supersession of `AD-1` `FlyoutKind::Osd`:** Remove `FlyoutKind::Osd` from `flyout` and route all transient HUD feedback to the dedicated pre-warmed `osd` WebView2 window (`248×48px` logical capsule + shadow padding scaled by `effective_scale`) configured with `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST` and `WM_MOUSEACTIVATE -> MA_NOACTIVATE`.
  2. **Five-Category Trigger Hub & Sound-Flyout Preservation:** `osd` displays `volume` (WASAPI endpoint callback + hardware keys + taskbar wheel), `brightness` (DXVA2/WMI where supported), `layout` (`RU`/`EN`), `lock_keys` (`CapsLock`/`NumLock`), and `media` (SMTC track change with mini cover art), governed by per-category toggles and placement (`bottom-center` default / `top-center` / `top-right` / `bottom-right`) in `config.json`, auto-hiding in `1.2–1.8 s` via coordinator timer. Preserves `AD-1`'s rule that taskbar wheel scroll updates an already-open `flyout(sound)` in place without spawning a duplicate `osd`.

### AD-14 — Single-Source Collectors, Zero-`WinRing0` 3-Tier Sensors, Signed `PawnIO` Staging & Clipboard Vault [ADOPTED]
- **Binds:** R4, R5, R7, R8, R9, R10, R11
- **Prevents:** Duplicate OS polling across PrismBar and Task Manager, Windows Defender / kernel anti-cheat blocks on default installs, Medium-IL TOCTOU installer tampering, missing `PawnIO.Modules` bytecode preventing CPU reads, accidental unconfirmed permanent deletes, `config.json` bloat from binary screenshots, and clipboard paste self-recapture loops.
- **Rule:**
  1. **Zero Duplicate OS Polling & Poll States:**
     - One consolidated `CollectorService` (merging `telemetry.rs` + `network_monitor.rs` `GetIfTable2`) serves taskbar/Start widgets and Obsidian Task Manager. Task Manager supports `0.5s | 1s | 2s | paused` (`Остановлено` halts periodic sampling while keeping manual actions responsive); per-process ETW `EVENT_TRACE_FLAG_NETWORK_TCPIP` runs strictly while `task_manager` is visible AND Helper is connected.
     - One shared `FileExplorer` service (`file_explorer.rs`), `IShellItemImageFactory` thumbnail LRU, and `sha2` SHA-256 service serve both Start and Obsidian Explorer. Permanent deletion (`Shift+Del`) MUST use a dedicated `fs_delete_permanent(paths, confirmed: bool)` command (never overloaded onto `fs_trash_items`), rejecting calls unless `confirmed == true` from the explicit confirmation modal.
     - One continuous `ClipboardService` (`system_widgets.rs`) captures text and PNG-compressed `CF_DIB`/`CF_BITMAP` images (preserving `should_skip_private_clipboard` exclusion) capped at configurable `50` entries / `80 MiB` RAM. Unpinned PNGs stay in RAM; pinned binary PNGs persist in `%LOCALAPPDATA%\PrismBar\clipboard-pins\<id>.png` referenced by metadata in `config.json` (never inline Base64 in `config.json`). `ClipboardView` fetches image thumbnails lazily via `get_clipboard_image(id)` IPC (never using `prismql`). Before showing `clipboard` (`Win+V`), Rust records `previous_foreground_hwnd`; on `Enter` / `Shift+Enter`, Rust writes the payload (or plain `CF_UNICODETEXT`), advances an internal `GetClipboardSequenceNumber()` ignore guard so the listener skips self-capture, hides `clipboard`, restores `previous_foreground_hwnd`, and injects `Ctrl+V` via `SendInput`.
  2. **Anti-Cheat-Safe 3-Tier Sensor Layer (`WinRing0` Banned) & Zero-TOCTOU `PawnIO` Delivery:**
     - `WinRing0` / `WinRing0x64.sys` binaries, drivers, or loaders are strictly forbidden across repository and build artifacts.
     - **Tier 1 (Zero third-party driver):** Dynamic `nvml.dll` GPU metrics + DXGI/PDH multi-GPU (iGPU + dGPU) + Helper `DeviceIoControl(IOCTL_STORAGE_QUERY_PROPERTY / StorageDeviceTemperatureProperty)` NVMe temperatures + validated non-dummy WMI/ACPI thermal zones.
     - **Tier 2 (Auto-bridge, read-only):** Auto-detect running `HWiNFO` (`Global\HWiNFO_SENS_SM2`) or `LibreHardwareMonitor` WMI (`root\LibreHardwareMonitor`) for CPU temps and fan RPMs.
     - **Tier 3 (Opt-in `PawnIO` + Signed `PawnIO.Modules`):** Base `PrismBar.exe` ships with **zero** kernel driver binaries. Tier 3 first probes existing `\\.\PawnIO`. If absent and the user explicitly opts in after reading the anti-cheat warning (FACEIT AC / Vanguard / EAC), Medium-IL PrismBar downloads the pinned official `PawnIO_setup.exe` and signed `IntelMSR`/`RyzenSMU` module binaries (`namazso/PawnIO.Modules`) via Win32 `WinHTTP` (`Win32_Networking_WinHttp`) to a temp path and calls Helper `ManageTier3Sensor(install, staged_paths)`. **Inside Helper (zero TOCTOU):** Helper copies the files into an admin-only directory (`%ProgramData%\PrismBar\staging\` with SYSTEM+Admins-only ACL), verifies both compiled-in pinned **SHA-256 digests** (`sha2`) AND **Authenticode signature** (`WinVerifyTrust`) on the locked copies, executes `PawnIO_setup.exe -silent`, and loads the verified signed module via `IOCTL_PIO_LOAD_BINARY`. **1-Click Uninstall:** Helper closes every open `\\.\PawnIO` handle first, runs `C:\Program Files\PawnIO\uninstall.exe -uninstall -silent` (fallback: staged setup `-uninstall -silent` or `winget uninstall namazso.PawnIO`), handles `ERROR_SUCCESS_REBOOT_REQUIRED` honestly in UI, and verifies the `PawnIO` service is absent. Unavailable metrics always show honest `—`.

### AD-15 — Race-Free Cross-Module Handoff Contracts & Safe Native Explorer Restart [ADOPTED]
- **Binds:** R2, R4, R7, R8, R9
- **Prevents:** Dead placeholder buttons across sequentially delivered epics, dropped handoff events before lazy/hidden views mount listeners, duplicated Style Studio instances, circular frontend coupling, and lost open Windows Explorer windows on Explorer restart.
- **Rule:**
  1. **Coordinator Pending-Handoff Queue & Four Typed Handoffs:** Cross-module navigation routes strictly through `WindowCoordinator`, which stores a `PendingHandoff` per target window before calling `SW_SHOW` AND emits the push event; every target view calls `consume_pending_handoff(label)` on mount/show hydration so handoffs never drop:
     - `open_location(path: String, select_file: Option<String>)` → shows/focuses `explorer`, activates or opens a tab at `path`, selects `select_file` (used by Start, Task Manager Details, Startup Manager).
     - `focus_process(pid: u32)` → shows/focuses `task_manager` on `Процессы`, clears incompatible filters if needed, scrolls/selects `pid` (used by Performance Top-3 and Lock Inspector).
     - `inspect_lock(target: LockTarget)` (`Path(String) | Port(u16)`) → shows/focuses `task_manager` on `Блокировки` and starts a cancelable scan (wired into Explorer context menu & File Inspector in Epic 3 Story 3.4).
     - `open_style_studio(origin: String)` → shows/focuses `start` directly in the focused 2-column **Студия стиля** view (single canonical Style Studio instance reachable from PrismBar Settings, Explorer `⋯` menu, and Task Manager header without duplicating a 10th WebView2).
  2. **Safe Native Explorer Restart:** Before restarting `explorer.exe`, Rust captures open native File Explorer folder URLs via COM `IShellWindows`, restarts `explorer.exe`, awaits `TaskbarCreated` (`AD-2`), re-applies PrismBar's safe taskbar hide + `52px` AppBar, and reopens the captured folders via `ShellExecuteW`.

## Consistency Conventions

| Concern | Convention |
| --- | --- |
| IPC commands | `snake_case` Rust `#[tauri::command]` exposed through typed `src/lib/ipc.ts` modules (with Vitest/browser mock fallback outside Tauri) |
| Push events | `kebab-case` targeted events (`theme-updated`, `config-updated`, `window-visibility`, `explorer-fs-changed`, `explorer-transfer-progress`, `explorer-open-location`, `tm-telemetry-tick`, `tm-focus-process`, `tm-inspect-lock`, `tm-lock-progress`, `alttab-show`, `alttab-hide`, `osd-show`, `clipboard-updated`, `clipboard-show`, `style-studio-open`) |
| Persistence paths | `%APPDATA%\ObsidianShell\theme.json` (shared theme profile); `%APPDATA%\PrismBar\config.json` (behavioral prefs, atomic `AD-4`, fallback-migrated from `TestBar`); `%LOCALAPPDATA%\PrismBar\recovery-workarea.json` (AppBar backup, `TestBar` fallback); `%LOCALAPPDATA%\PrismBar\clipboard-pins\<id>.png` (pinned image vault); `%ProgramData%\PrismBar\staging\` (Helper-only verified Tier-3 staging) |
| Helper IPC & errors | Length-prefixed JSON over `\\.\pipe\ObsidianShell_ElevatedHelper_<user_sid>` (`D:(A;;GA;;;SY)(A;;GA;;;<user_sid>)S:(ML;;NW;;;ME)`); structured Rust error variants (`AccessDenied`, `PplProtected`, `SelfProtected`, `HelperUnavailable`, `VersionMismatch`, `RebootRequired`, `Timeout`, `Canceled`, `IoError`) mapped to concise Russian UX strings from `EXPERIENCE.md` |
| Styling, fonts & a11y | Strictly dark-only Architectural Obsidian (`DESIGN.md`), bundled local `.woff2` (`Unbounded`, `Manrope`, `JetBrains Mono`), `tabular-nums` for live metrics/PIDs/sizes, `>= 4.5:1` WCAG AA contrast (`< 70%` scrim `0.76`), GPU `transform`/`opacity` motion honoring `prefers-reduced-motion`, `6px` dark scrollbars, zero emoji/slop |
| Operational envelope | Local single-user Windows 11 Build 26200+ standalone `PrismBar.exe` on OS WebView2 Runtime; single-instance UI & Helper mutexes; optional logon Task Scheduler daemon (`\PrismBar\ElevatedHelper`) or `--once` ephemeral elevation; zero cloud backend or telemetry; signed GitHub Releases updater (`tauri-plugin-updater` calling Helper `Shutdown` in `before_install`); WinHTTP on-demand Helper-verified `PawnIO` + `PawnIO.Modules` download; emergency recovery via `--watchdog`, `Ctrl+Alt+Shift+Esc`, and `--unregister-helper` |
| Verification | `pnpm build` (`tsc && vite build`), `pnpm test` (`vitest run`), `cargo test --manifest-path src-tauri/Cargo.toml`, rendered UI state & `impeccable`/Playwright anti-slop audit, and `pnpm tauri build` |

## Stack

| Name | Version |
| --- | --- |
| Rust / Cargo (MSVC) | 1.98.1 |
| Tauri (`tauri` / `@tauri-apps/api`) | 2.12.7 / ^2.2.0 |
| `tauri-plugin-updater` | 2.14.1 |
| `windows` crate | 0.58.0 (+ `Win32_System_Pipes`, `Win32_Security_Authorization`, `Win32_Security_WinTrust`, `Win32_Security_Cryptography`, `Win32_System_RestartManager`, `Win32_System_Diagnostics_Etw`, `Win32_Graphics_Dxgi`, `Win32_Graphics_Dxgi_Common`, `Win32_System_Ioctl`, `Win32_System_IO`, `Win32_Devices_Display`, `Win32_System_Performance`, `Win32_System_Wmi`, `Win32_System_Ole`, `Win32_Networking_WinHttp`) |
| `sysinfo` | 0.33.1 |
| `tokio` | 1.54.1 |
| `serde` / `serde_json` | 1.0.229 / 1.0.154 |
| `getrandom` (128-bit CSPRNG tokens for `prismql`) | 0.4.3 |
| `notify` (Explorer `ReadDirectoryChangesW` & `theme.json` watcher) | 9.0.0 |
| `zip` (Explorer 1-click ZIP compress/extract) | 9.8.2 |
| `sha2` (Shared on-demand SHA-256 & Helper staging verification) | 0.11.1 |
| `ignore` (Cancelable parallel recursive file search) | 0.4.35 |
| React / TypeScript | 19.0.0 / 5.7.3 |
| `pdfjs-dist` (Bundled local QuickLook PDF canvas renderer) | 6.5.438 |
| Vite / Vitest | 6.0.11 / 5.1.1 |
| Node / pnpm | 24.16.0 / 11.8.0 |
| Optional Tier-3 Driver & Modules (on-demand external) | `PawnIO` (`namazso.PawnIO`) + signed `PawnIO.Modules` (`IntelMSR`/`RyzenSMU`, Helper SHA-256 + Authenticode verified) |

## Structural Seed

```mermaid
flowchart TB
  subgraph OS["Windows 11 Build 26200+ (Single-User Desktop)"]
    Exe["PrismBar.exe (Standalone Local Binary)"]
    TaskSched["Task Scheduler: \\PrismBar\\ElevatedHelper (Optional, 1-Time UAC)"]
    AppDataTheme["%APPDATA%\\ObsidianShell\\theme.json"]
    AppDataCfg["%APPDATA%\\PrismBar\\config.json"]
    LocalCache["%LOCALAPPDATA%\\PrismBar\\ (recovery-workarea.json, clipboard-pins/)"]
    Staging["%ProgramData%\\PrismBar\\staging\\ (Helper Admin-ACL Staging)"]
    ExtSensors["Optional Read-Only Sensors: HWiNFO SM2 / LHM WMI / PawnIO + Modules"]
    ExtEco["External Ecosystem Consumers: Kapsula, Screenshotter"]
  end

  Exe -->|spawns| Watchdog["PrismBar.exe --watchdog"]
  TaskSched -->|logon launch| HelperProc["PrismBar.exe --elevated-helper"]
  Exe <-->|User-SID + ML:ME Pipe| HelperProc
  Exe <--> AppDataTheme
  ExtEco -->|reads live| AppDataTheme
  Exe <--> AppDataCfg & LocalCache
  HelperProc <--> Staging
  HelperProc -.->|Tier 1-3 read| ExtSensors
```

```text
c:\Users\loki2\Documents\testbar\
  src/
    assets/fonts/                   # Bundled Unbounded, Manrope, JetBrains Mono (.woff2)
    main.tsx                        # Routes ?view=taskbar|start|flyout|explorer|task_manager|alttab|osd|clipboard
    styles/
      tokens.css                    # Architectural Obsidian tokens + locked 52px taskbar + dark scrollbars
      themes.css                    # Opt-in glass / <70% scrim / motion & density hooks
    lib/
      theme.ts                      # theme.json client hydration + <=150ms :root CSS token applicator
      ipc.ts                        # Typed invoke/listen bridge + pending-handoff consumption
      fileExplorerLogic.ts          # Virtualized List/Grid/Miller state, filters, pointer DnD controller
    components/
      TaskbarView.tsx               # Locked 52px Architectural Obsidian taskbar (primary + secondary)
      StartView.tsx                 # Restyled Start + canonical Style Studio host surface
      FlyoutView.tsx                # Compact tray, sound/mixer (in-place wheel), calendar, previews, context
      studio/StyleStudio.tsx        # Progressive-disclosure 2-column Style Studio + live ecosystem preview
      explorer/ExplorerView.tsx     # Obsidian Explorer (tabs, F3 dual-pane, List/Grid/Columns, Inspector, Context, QuickLook + pdfjs-dist)
      taskmanager/TaskManagerView.tsx # Processes, Performance + 3-tier Sensors, Lock Inspector, Startup Manager
      overlays/
        AltTabView.tsx              # Matte window grid with alpha=0 DWM thumbnail cutouts
        OsdView.tsx                 # Non-activating 5-category OSD capsule
        ClipboardView.tsx           # Win+V Kapsula HUD (text + lazy PNG screenshots + plain paste)
  src-tauri/
    tauri.conf.json                 # 9 pre-warmed WebView2 windows + scoped prismql CSP
    capabilities/default.json       # Capabilities (+ allow-start-dragging, allow-set-always-on-top) across all 9 labels
    src/
      main.rs                       # CLI dispatch (--watchdog, --register-helper, --unregister-helper, --elevated-helper [--once]) + lean WebView2 args
      lib.rs                        # Setup, prismql async protocol, CloseRequested hide guard, IPC registration
      theme_profile.rs              # Atomic %APPDATA%\ObsidianShell\theme.json, migration, resolvedTokens, watcher
      config.rs                     # Atomic %APPDATA%\PrismBar\config.json (behavioral prefs, TestBar fallback, legacy theme retired)
      coordinator.rs                # Multi-window lifecycle, pending-handoff queue, custom resize, idle suspension & re-attach
      backdrop.rs                   # Topmost-matched Matte/blur/Mica/Acrylic underlays + WM_WINDOWPOSCHANGED sync (excluding alttab)
      win_shell.rs                  # 52px AppBar, centralized non-blocking hotkey router (+ 0xE8 Win+E/V suppression), watchdog, recovery
      elevated_helper.rs            # Task Scheduler registration, SDDL ML:ME Named Pipe, allow-listed RPC, WinEvent + elevated hook relay
      updater.rs                    # Signed updater calling Helper Shutdown in before_install()
      file_explorer.rs              # Shared file engine, notify watcher, IFileOperation/OLE DnD, ZIP, SHA-256, confirmed Shift+Del, Shell verbs, prismql tokens
      telemetry.rs                  # Consolidated telemetry + network collector, process groups, hung/kill/suspend/priority, Explorer restart
      sensors.rs                    # Zero-WinRing0 3-tier Sensor Layer (NVML/DXGI/NVMe/ACPI, HWiNFO/LHM, zero-TOCTOU PawnIO + Modules)
      locks_startup.rs              # Restart Manager + 8s cancelable handle scan + IP Helper ports + 4-source Startup Manager
      dwm_thumbs.rs                 # Non-redirectionless alttab-thumbs backing HWND + DwmRegisterThumbnail lifecycle + fallback
      system_widgets.rs             # Extended ClipboardService (80MiB PNG vault + pinned files + paste sequence guard), OSD trigger hub, tray
```

## Capability → Architecture Map

| Capability | Lives in | Governed by |
| --- | --- | --- |
| R1 (Atomic `theme.json`, `resolvedTokens`, migration, corrupt recovery, `<= 150 ms` sync) | `theme_profile.rs`, `src/lib/theme.ts` | AD-8, AD-4 |
| R2 (5-group Architectural Obsidian model, `< 70%` scrim, Style Studio, presets, import/export) | `theme_profile.rs`, `backdrop.rs`, `StyleStudio.tsx`, `tokens.css` | AD-8, AD-7, AD-15 |
| R3 (Restyled 4 PrismBar windows, `52px` lock, local fonts, centralized hotkeys, frameless host) | `win_shell.rs`, `coordinator.rs`, `backdrop.rs`, `TaskbarView.tsx`, `StartView.tsx`, `FlyoutView.tsx` | AD-1, AD-2, AD-3, AD-8, AD-9, AD-10, AD-11 |
| R4 (Obsidian Explorer `Win+E`, tabs, `F3` dual-pane, List/Grid/Columns, Inspector, watcher, search, `open-location`) | `file_explorer.rs`, `coordinator.rs`, `ExplorerView.tsx`, `fileExplorerLogic.ts` | AD-6, AD-9, AD-14, AD-15 |
| R5 (File ops, Cut/Copy/Paste, `Ctrl+Z`, confirmed `Shift+Del`, OLE/Pointer DnD, Batch Rename, Properties, Context Menu + ZIP + Shell fallback) | `file_explorer.rs`, `ExplorerView.tsx` | AD-7, AD-9, AD-14 |
| R6 (3D QuickLook `<= 60 ms`, 5 categories, Range media streaming, `pdfjs-dist`, scoped CSP) | `file_explorer.rs`, `lib.rs` (`prismql`), `ExplorerView.tsx`, `tauri.conf.json` | AD-10 |
| R7 (Elevated Helper, SDDL ML:ME Pipe, `--once`, `Shutdown`, elevated hotkeys, `Ctrl+Shift+Esc` Task Manager host, zero-poll hide, unified telemetry/network) | `elevated_helper.rs`, `updater.rs`, `coordinator.rs`, `telemetry.rs`, `TaskManagerView.tsx` | AD-2, AD-3, AD-5, AD-9, AD-11, AD-14 |
| R8 (Processes workspace, Groups, Freeze, search/`:port`, hung/Kill Tree, PPL/Critical/Self-PID guards, Details drawer, safe Explorer restart) | `telemetry.rs`, `elevated_helper.rs`, `TaskManagerView.tsx` | AD-5, AD-6, AD-11, AD-14, AD-15 |
| R9 (Lock & Port Inspector + Explorer wiring, Performance 60s charts + 3-tier Sensor Layer + PawnIO Modules, 4-source Startup Manager) | `locks_startup.rs`, `sensors.rs`, `elevated_helper.rs`, `TaskManagerView.tsx` | AD-5, AD-11, AD-14, AD-15 |
| R10 (`Alt+Tab` non-redirectionless DWM backing HWND, dedicated `osd` 5-category overlay, `Win+V` Clipboard HUD with PNG vault & paste guard) | `dwm_thumbs.rs`, `system_widgets.rs`, `coordinator.rs`, `AltTabView.tsx`, `OsdView.tsx`, `ClipboardView.tsx` | AD-1, AD-3, AD-6, AD-9, AD-11, AD-12, AD-13, AD-14 |
| R11 (Budgets, `100%–225%` DPI + `TextScaleFactor`, anti-slop audits, Rust/Vitest suites, standalone `.exe`) | All modules, `tauri.conf.json`, `Cargo.toml`, `package.json` | AD-7, AD-8..AD-15 |

## Deferred

- **External repo integration (`Kapsula` & `Screenshotter` theme consumers):** Deferred to short follow-up PRs in those external repositories once `theme.json` (`AD-8`) ships in Epic 1; external apps consume `resolvedTokens` read-only without PrismBar coupling.
- **MSIX Package Identity & WinRT `UserNotificationListener`:** Deferred beyond PrismBar 2.0; unpackaged standalone `.exe` remains the delivery format (`AD-7`).
- **Virtual archive mounting (browsable ZIP/RAR folders), FTP/SFTP, and cloud sync:** Explicitly out of scope for v1 (`PRD §7`, `§8.2`); Epic 2 ships 1-click ZIP compress/extract only.
- **Task Manager Services/Users/App History tabs, kernel thread-stack/dump debugging, in-game DX/Vulkan FPS overlay, fan curves, and overclocking:** Explicitly out of scope (`PRD §7`).
- **Floating Mini-HUD telemetry widget, 60-minute history recording, and auto-priority rules:** Deferred to post-2.0 (`PRD §8.2`).
- **Specific virtualization library choice (e.g., hand-rolled windowing vs `@tanstack/react-virtual`) and syntax-highlighter grammar packaging for QuickLook:** Deferred to Epic 2 / Epic 3 story plans; neither affects cross-epic data contracts or invariants.
