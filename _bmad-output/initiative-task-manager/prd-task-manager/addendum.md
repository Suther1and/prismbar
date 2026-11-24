---
title: "Addendum — Technical & Downstream Notes (PrismBar 2.0)"
created: 2026-11-23
updated: 2026-11-23
---

# Technical Addendum for Downstream UX & Architecture (PrismBar 2.0)

This addendum preserves Windows 11 Build 26200 constraints, concrete contract proposals, brownfield repository ground truth, and rejected alternatives so `prd-task-manager.md` stays capability-focused while `bmad-ux` and `bmad-architecture` build on verified facts.

---

## 1. Proposed Ecosystem Theme Profile Contract (`theme.json`)
*Covers: `FR-1`, `FR-2`, `FR-3`, `FR-4`, `FR-25`, `NFR-1`, `SM-2`. Glossary anchors: «Профиль темы экосистемы», «Пресет стиля», «Студия стиля».*

### Location & Brownfield Migration
- **Recommended path (for Architecture to finalize):** `%APPDATA%\ObsidianShell\theme.json` — neutral shared ecosystem directory inside the user profile, discoverable by `PrismBar`, `Kapsula`, `Screenshotter`, and future modules regardless of stack.
- **Live brownfield config path:** Current repository builds use `productName: "PrismBar"` (`src-tauri/tauri.conf.json`) and store active config at `%APPDATA%\PrismBar\config.json` (`src-tauri/src/config.rs`, `config_path()`), with `%APPDATA%\TestBar\config.json` as `legacy_config_path()`. First-run migration reads `%APPDATA%\PrismBar\config.json` first (falling back to `%APPDATA%\TestBar\config.json`) and imports `theme_preset`, `glass_depth`, `accent_mode`, `accent_hex`, `accent_rgb`, `surface_gradients`, and `hover_glow`.
- **Atomic writes & watching:** Temp file + flush + retry-safe atomic rename (`SAVE_RENAME_RETRIES`). Watch parent directory with ~30–50 ms debounce and deduplicate by `revision`.

### Proposed Schema Shape (v1)
```json
{
  "schemaVersion": 1,
  "revision": 1,
  "updatedAt": "2026-11-23T19:22:00Z",
  "activePresetId": "default-obsidian",
  "palette": {
    "basePreset": "obsidian",
    "surfaceContrast": 1.0,
    "borderStrength": 1.0,
    "surfaceGradients": true,
    "gradientStrength": 1.0,
    "auraStrength": 0.85
  },
  "glass": {
    "depthPreset": "obsidian",
    "opacity": 0.74,
    "backdropMode": "blur",
    "specularBevel": 1.0
  },
  "accent": {
    "mode": "per_space",
    "hex": "#818CF8",
    "rgb": "129, 140, 248",
    "syncWindowsAccent": false,
    "glowStrength": 1.0,
    "semanticPalette": "standard"
  },
  "geometry": {
    "radiusProfile": "balanced",
    "density": "standard",
    "fontScale": 1.0
  },
  "motion": {
    "preset": "fluid_spring",
    "speedScale": 1.0,
    "hoverGlow": true,
    "spotlightStrength": 1.0,
    "tactilePress": true
  },
  "resolvedTokens": {
    "bgSolid": "#0D1017",
    "bgElevated": "#151A26",
    "surfaceRgbHi": "16, 19, 28",
    "surfaceRgbLo": "11, 13, 19",
    "textPrimary": "#F3F5FA",
    "textSecondary": "#A0AABF",
    "textMuted": "#7A869E",
    "okHex": "#34D399",
    "warnHex": "#FBBF24",
    "dangerHex": "#FB7185",
    "radiusSmPx": 8,
    "radiusMdPx": 12,
    "radiusLgPx": 18,
    "densityScale": 1.0,
    "fontScale": 1.0,
    "motionDurationScale": 1.0
  },
  "presets": []
}
```
- **Forward compatibility:** Readers ignore unknown keys and preserve unknown keys on partial writes.

---

## 2. Obsidian Explorer Technical Notes (Brownfield Foundation)
*Covers: `FR-5`, `FR-6`, `FR-7`, `FR-8`, `FR-9`, `FR-10`, `NFR-1`, `NFR-3`, `SM-1`, `SM-3`. Glossary anchors: «Obsidian Explorer», «Быстрый просмотр (QuickLook)».*

- **Existing repository assets to reuse and extend:**
  - `src-tauri/src/file_explorer.rs` (1,761 lines) already implements directory listing, drives/quick roots, breadcrumbs, `IShellItemImageFactory` thumbnails with LRU cache, `SHFileOperationW` trash/undo, `CF_HDROP` clipboard copy, folder creation, rename, and ShellExecute open.
  - `src/components/start/StartFileExplorer.tsx` (2,167 lines) and `src/lib/fileExplorerLogic.ts` already implement virtualized list & grid views, history navigation, sorting, and batched thumbnail loading.
- **New capabilities to layer onto `file_explorer.rs`:**
  - **Live directory watcher (`FR-6`):** `ReadDirectoryChangesW` (or Rust `notify` crate using `ReadDirectoryChangesW` on Windows) scoped strictly to currently visible active tab directory (and second pane if open), debounced ~150 ms, torn down immediately on window hide so idle CPU stays `< 0.5%`.
  - **Copy/Cut/Paste & Progress (`FR-7`):** Native `IFileOperation` COM interface (with `IFileOperationProgressSink`) or chunked Rust copy/move with progress events + native `CF_HDROP` + `Preferred DropEffect` clipboard format so copy/cut/paste interoperates seamlessly with native Explorer and third-party apps. Support `Ctrl+Z` undo stack for recent moves/renames/trash operations.
  - **External & Intra-Window Drag-and-Drop (`FR-7`):** Must enable native file drop on the `explorer` WebView2 window (unlike `taskbar`/`start` which set `"dragDropEnabled": false`) AND support OLE `DoDragDrop` outbound drags for dropping files into Telegram/browsers/desktop.
  - **QuickLook (`FR-9`):** Render images/video/audio/PDF/text inside the WebView2 surface via Tauri custom asset protocol (`asset://` / custom streaming protocol supporting HTTP Range requests for instant video seek without buffering entire GB files into memory) + lightweight syntax highlighter for code files (`<= 2 MB` cap).
  - **Native `Shift+ПКМ` Shell Context Menu fallback (`FR-8`):** Invoke `IContextMenu` (`IShellFolder::GetUIObjectOf`) + `TrackPopupMenuEx` on demand only when the user explicitly requests «Системное меню Windows…» or holds `Shift+ПКМ`, keeping daily right-click 100% pure Obsidian Layered Glass and `< 30 ms`.
  - **Fast Recursive Search (`FR-6`):** Parallel streaming directory walk (e.g. `ignore`/`walkdir` with cancellation token and batch streaming to UI) — zero dependency on lagging Windows Search Indexer.

---

## 3. Admin Elevation Without UAC Spam & Centralized Keyboard Hooks
*Covers: `FR-5`, `FR-11`, `FR-13`, `FR-22`, `FR-24`, `FR-25`, `NFR-1`, `NFR-4`, `SM-4`. Glossary anchor: Elevated Helper («Привилегированный помощник»).*

- **Isolated Logon Elevated Helper + User-SID Named Pipe:** One-time `ShellExecuteW(..., "runas", ...)` registration creates a Task Scheduler logon task (`TASK_RUNLEVEL_HIGHEST`, `TASK_TRIGGER_LOGON`). At runtime, it exposes a user-SID-ACL Named Pipe (`\\.\pipe\ObsidianShell_ElevatedHelper_<user_sid>`) with a strict allow-listed RPC surface. `PrismBar` UI remains medium-integrity so Drag-and-Drop from Explorer works under UIPI and apps/games launched from Start or Obsidian Explorer never accidentally inherit admin privileges.
- **Centralized Hotkey Hook (`Win`, `Win+E`, `Ctrl+Shift+Esc`, `Alt+Tab`, `Win+V`, `Ctrl+Alt+Shift+Esc`):**
  - Strictly obeys `AD-3` (zero blocking I/O or Tauri IPC inside `WH_KEYBOARD_LL` callback — signal coordinator asynchronously) and `.device_event_filter(tauri::DeviceEventFilter::Always)`.
  - When the Elevated Helper is active, it intercepts `Ctrl+Shift+Esc` and `Alt+Tab` cleanly even when an elevated game holds foreground focus (overcoming Windows UIPI). On exit or `Ctrl+Alt+Shift+Esc`, all hooks release immediately and native Windows shortcuts resume.
- **Rejected alternatives:** Running all of PrismBar as Admin (breaks UIPI Drag-and-Drop and elevates child apps/games); UAC prompt per launch (violates `<= 80 ms` and zero-UAC-spam); `IFEO\taskmgr.exe` cold-start hijack (adds 400–800 ms latency).

---

## 4. Windows 11 Hardware Temperatures, Per-Process Network & Anti-Cheat Safety
*Covers: `FR-14`, `FR-19`, `FR-20`, `NFR-2`, `SM-3`, `SM-C1`, `SM-C2`. Glossary anchor: Sensor Layer («Слой датчиков»).*

- **Strictly banned:** Legacy `WinRing0` / `WinRing0x64.sys` (blocked by Windows Defender and kernel anti-cheats).
- **Tier 1 (Zero third-party driver):** GPU via NVIDIA NVML (`src-tauri/src/telemetry.rs`) + DXGI/PDH GPU engine & VRAM counters (including iGPU + dGPU); NVMe/SSD temperatures via `DeviceIoControl` (`IOCTL_STORAGE_QUERY_PROPERTY` / `StorageDeviceTemperatureProperty`) in Elevated Helper; validated non-dummy WMI/ACPI thermal zones.
- **Tier 2 (External shared-memory bridge):** Auto-detect read-only shared memory from running `HWiNFO` (`Global\HWiNFO_SENS_SM2`) or `LibreHardwareMonitor` WMI (`root\LibreHardwareMonitor`).
- **Tier 3 (Opt-in CPU sensor module):** Signed **PawnIO**-based collector behind an explicit opt-in toggle with anti-cheat conflict notice and 1-click uninstall.
- **Per-process Network (`FR-14`):** Kernel ETW (`EVENT_TRACE_FLAG_NETWORK_TCPIP`) inside Elevated Helper started ONLY while Obsidian Task Manager is visible and stopped immediately on hide. Total adapter throughput reuses existing `src-tauri/src/network_monitor.rs` (`GetIfTable2`).

---

## 5. Windowing, Backdrop & Shared Shell Services (Brownfield Invariants)
*Covers: `FR-5`, `FR-12`, `FR-22`, `FR-23`, `FR-24`, `FR-25`, `NFR-1`, `NFR-2`, `NFR-5`.*

- **All 4 existing windows preserved:** `taskbar`, `taskbar-secondary`, `start`, and `flyout` (`src-tauri/tauri.conf.json`) keep `"resizable": false` (`AD-1`) and subscribe to live `Профиль темы экосистемы` updates.
- **New windows & overlays:**
  - `explorer` and `task_manager`: pre-warmed (or lazy-warmed after boot) frameless dark-glass windows building on `src-tauri/src/backdrop.rs` (DirectComposition Gaussian blur + configurable border radius for `radiusProfile` + SWCA/solid fallback), custom frameless resize hit-testing (no `WS_THICKFRAME` border artifacts), `TextScaleFactor` DPI compensation, and `SW_SHOW`/`SW_HIDE` visibility lifecycle.
  - `alttab`, `osd`, and `clipboard`: lightweight pre-warmed transparent overlays (`osd` strictly `WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST`). For `alttab`, leverage native DWM Thumbnail API (`DwmRegisterThumbnail` / live capture) for crisp 60–240 FPS live previews without CPU-heavy GDI polling.
  - `clipboard` (`Win+V`): extends existing `src-tauri/src/system_widgets.rs` (`ClipboardEntry`, `should_skip_private_clipboard`, pin/delete/clear) with `CF_DIB`/`CF_BITMAP` PNG-compressed image history and `SendInput` `Ctrl+V` / plain-text paste.
- **UX Modularization Guideline (Anti-Slop):** Because PrismBar 2.0 spans 4 modules, `bmad-ux` should establish the unified visual tokens & Studio of Style first and verify each module's interactive mockup cleanly (Explorer, Task Manager, Alt+Tab/OSD/Clipboard) through `impeccable` rather than cramming unreviewed screens together.

---

## 6. Lock & Port Inspector + Startup Sources Technical Notes
*Covers: `FR-17`, `FR-18`, `FR-21`, `UJ-1`, `UJ-3`, `UJ-4`, `SM-3`, `SM-4`.*

- **File/Folder Locks:** Windows Restart Manager (`RmStartSession`, `RmRegisterResources`, `RmGetList`) + timeout-guarded elevated handle inspection (`8 s` hard cap + cancel + partial results for large trees like `node_modules`).
- **Network Ports:** Win32 IP Helper API (`GetExtendedTcpTable` `TCP_TABLE_OWNER_PID_ALL` + `GetExtendedUdpTable` `UDP_TABLE_OWNER_PID`).
- **Explorer folder restoration (`FR-17`):** Capture open native Explorer paths via COM `IShellWindows` before restarting `explorer.exe` and reopen them after `TaskbarCreated`.
- **Startup Sources (`FR-21`):**
  1. User & Common Startup Folders (`%APPDATA%\...\Startup`, `%ProgramData%\...\StartUp`) — reversible toggle via native `StartupApproved\StartupFolder` registry bitmask; «Добавить программу» writes `.lnk` to user Startup folder by default.
  2. User & Machine Registry `Run` (`HKCU`/`HKLM`, including `WOW6432Node`) — reversible toggle via native `StartupApproved\Run` / `Run32`.
  3. Logon Scheduled Tasks (`ITaskService`, `TASK_TRIGGER_LOGON`) — reversible toggle via `IRegisteredTask::put_Enabled`.
