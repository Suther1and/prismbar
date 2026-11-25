# AGENTS.md — TestBar Repository Guide

<!-- bmad-project-context: managed block (refreshed 2026-11-23) -->

## Stack & Architecture
- **Stack:** Tauri v2 (`tauri` 2.x, Rust `windows` 0.58, `sysinfo` 0.33, dynamic `nvml.dll`) + React 19 + TypeScript + Vite 6 + Vitest.
- **Architecture authority:** `_bmad-output/initiative-testbar/architecture-testbar/architecture-testbar.md` (`AD-1`..`AD-7`) as the Win11 shell baseline, plus each active initiative's own architecture doc.
- **UX authority:** `_bmad-output/initiative-testbar/ux-testbar/DESIGN.md`, `EXPERIENCE.md`, and `mockups/complete-ux.html` as the shared visual baseline ("Obsidian Layered Glass") for the whole Windows 11 shell ecosystem, extended by each active initiative's own `DESIGN.md` / `EXPERIENCE.md`. Strictly dark mode only ("Obsidian Layered Glass"), zero emoji, zero inline tutorial hints, taskbar hover strictly inside `52px` capsule bounds, compact 6-column icon-only tray overflow (`^`).
- **BMAD ticket tree:** `_bmad-output/<active_initiative>/tickets/`. Check active initiative via `uv run _bmad/scripts/resolve_config.py --project-root . --key core.active_initiative` and next ready work with `uv run _bmad/method/scripts/tickets.py next`.

## Verified Commands
- `pnpm build` — TypeScript check (`tsc`) + Vite production bundle.
- `pnpm test` — Vitest non-interactive frontend unit tests (`vitest run`, wired in Story 1.1).
- `cargo test --manifest-path src-tauri/Cargo.toml` — Rust unit tests.
- `pnpm tauri build` — Builds standalone local `src-tauri/target/release/testbar.exe`.

## Critical Pitfalls & Invariants (Windows 11 Build 26200 + WebView2)
- **Never inject DLLs or call `ReadProcessMemory` on `explorer.exe`.** Always preserve watchdog restoration and `Ctrl+Alt+Shift+Esc` native taskbar recovery (`AD-2`).
- **All 3 pre-warmed WebView2 windows (`taskbar`, `start`, `flyout`) MUST keep `"resizable": false` in `tauri.conf.json`** — `resizable: true` adds `WS_THICKFRAME` border artifacts on transparent Win11 windows (`AD-1`).
- **Never hide `start` or `flyout` by shrinking to `1×1` at `(0,0)`.** Use visibility (`SW_SHOW` / `SW_SHOWNOACTIVATE` / `SW_HIDE`) through `WindowCoordinator`; never flip `GWL_EXSTYLE` + `SWP_FRAMECHANGED` on every flyout open (`AD-1`).
- **Never do Tauri IPC, `SetWindowPos`, or blocking I/O inside `WH_KEYBOARD_LL` / `WH_MOUSE_LL` callbacks** — Windows silently unhooks slow low-level hooks (`AD-3`).
- **Never use `HWND_MESSAGE` for `TaskbarCreated`** — message-only windows never receive broadcasts; use a hidden top-level `WS_OVERLAPPED` window (`AD-2`).
- **Never hardcode `mon.bottom - 48` on work-area restore** — capture and restore DPI-aware `SPI_GETWORKAREA` (`AD-2`).
- **Never use WinRT `UserNotificationListener` in an unpackaged `.exe`** — requires MSIX Package Identity and deterministically fails (`AD-7`).
- **Never allow full-document `save_config` overwrites from frontend views** — use command-scoped atomic Rust mutations (`AD-4`).
- **Always use an RAII COM guard checking `CoInitializeEx` result** — never call `CoUninitialize` when `RPC_E_CHANGED_MODE` was returned (`AD-5`).
- **Always factor in Windows `HKCU\Software\Microsoft\Accessibility\TextScaleFactor` (`effective_scale = (dpi / 96.0) * (text_scale_factor / 100.0)`) when computing WebView2 window pixel dimensions** — WebView2 `RasterizationScale` scales by `dpi * TextScaleFactor` even when `LogPixels = 96`, causing severe clipping if Rust sizes windows at `1.0×`.
- **Never inject `0xE8` and return `CallNextHookEx` on physical lone-Win `WM_KEYUP`** — `SendInput` queues after the current `KEYUP`; always inject `[0xE8 down, 0xE8 up, Win up]` and return `LRESULT(1)` to swallow the physical `KEYUP` so native Windows Start never pops over TestBar.
- **Always keep `.device_event_filter(tauri::DeviceEventFilter::Always)` on `tauri::Builder::default()`** — `tao`'s default `DeviceEventFilter::Unfocused` calls `RegisterRawInputDevices` on focused windows, causing Windows 11 Build 26200 to skip our process's own `WH_KEYBOARD_LL` hook whenever `start` or `flyout` holds focus (`tauri-apps/wry#1761`).
- **Always style custom dark scrollbars (`color-scheme: dark` + `::-webkit-scrollbar`) globally** — never let white Chromium scrollbars appear.

## Ecosystem Roadmap (Single Monorepo)
- Work lives in this single repository under one unified active BMAD initiative for **PrismBar 2.0** (never force repeated PRD/Architecture cycles for separate PrismBar modules):
  1. `initiative-testbar` — PrismBar Taskbar & Start Menu replacement (**done**, 23/23).
  2. `initiative-task-manager` (**active — PrismBar 2.0 Suite**) — Single unified PRD/UX/Architecture/Epic tree covering: (a) Unified Visual Theme Profile (`theme.json`) + Style Studio, (b) **Obsidian Explorer** (`Win+E`, tabs, dual-pane, clean context menu, QuickLook), (c) **Obsidian Task Manager** (`Ctrl+Shift+Esc`, elevated helper, processes, performance, sensors, Lock Inspector, Startup Manager), and (d) Fast **Alt+Tab**, **System OSD overlays**, and **`Win+V` Clipboard**. Delivered epic-by-epic with working `.exe` releases.
  3. External theme sync (short follow-up in external repos once `theme.json` ships) — Connect `Kapsula` and `Screenshotter` to the shared visual theme profile and polish `Screenshotter` to match Obsidian Layered Glass.

## Autonomous Quality & Anti-Slop Gates (Mandatory)
The user does not inspect raw code, tune animations, or manually chase visual bugs. Every chat/agent MUST enforce these gates before handing work back:
- **Anti-Slop Design Gate:** During `bmad-ux` and before sign-off on any UI module, audit the design and implementation with the `impeccable` skill against the Obsidian Layered Glass system (strict dark mode, zero emoji, zero inline tutorial hints, zero generic AI-slop cards/gradients/clutter).
- **Visual & State Self-Verification Gate:** Never consider a UI story done after build/unit tests alone. Render and inspect real UI states (empty, high-density/populated, hover, focus, context menu, error/edge states) via automated browser/Playwright checks or screenshots to catch clipping, overflow, white scrollbars, or broken layout before reporting done.
- **Automated Review & Delivery Gate:** Every story must pass `pnpm build`, `pnpm test`, `cargo test --manifest-path src-tauri/Cargo.toml`, and independent code review (`bmad-code-review` / `bmad-build-auto` review loop). Package a working standalone release (`pnpm tauri build`) at epic/initiative completion before asking the user to test in live Windows.
- **Guided Next Step:** At the end of every BMAD phase chat, explicitly tell the user the exact next step and give a ready-to-copy prompt for the next fresh chat.
- **Decisive Lead Gate (No Process Churn):** Refer to the app as `PrismBar` in user-facing conversation (not legacy `TestBar`). Never ask the user process, wave-splitting, or minor UX-detail questions (such as default focus behavior) — make the strongest product call autonomously. Hold the sequential Ecosystem Roadmap steady without flip-flopping unless the user explicitly orders a change.
- **Live Launch & Preview Hygiene:** After building a Windows `.exe`, always terminate any stale running `testbar.exe`/`prismbar.exe` process and launch the freshly built executable detached (e.g., via Windows Task Scheduler) so it survives terminal exit and the user never tests a stale binary. When showing local HTML mockups/stands, bind on `0.0.0.0` (sharing LAN IP for Mac Remote Control) and keep the server alive after replying.

<!-- /bmad-project-context -->
