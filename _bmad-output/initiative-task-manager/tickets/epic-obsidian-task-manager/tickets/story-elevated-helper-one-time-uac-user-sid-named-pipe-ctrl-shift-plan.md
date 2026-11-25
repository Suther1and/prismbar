---
title: 'Elevated Helper (one-time UAC, User-SID Named Pipe), Ctrl+Shift+Esc Task Manager shell & unified telemetry/network collector'
type: 'feature'
ticket: '1'
created: '2026-11-25'
status: 'built'
baseline_revision: '0d5b60d8cf0a9a3467bcce25aaddfde712323ac2'
route: 'full'
route_source: 'auto'
risk: 'high'
review: 'quick'
review_source: 'pinned'
lenses_ran: ['quick']
review_loop_iteration: 0
followup_review_recommended: true
context:
  - 'C:/Users/loki2/Documents/testbar/_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md'
  - 'C:/Users/loki2/Documents/testbar/_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md'
  - 'C:/Users/loki2/Documents/testbar/_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md'
  - 'C:/Users/loki2/Documents/testbar/_bmad-output/initiative-task-manager/ux-task-manager/mockups/03-obsidian-task-manager.html'
warnings: ['oversized']
deferred: []
---

<intent-contract>

## Intent

**Problem:** PrismBar 2.0 currently renders a placeholder host for `task_manager`, polls telemetry and network stats separately, defaults `Ctrl+Shift+Esc` off, and lacks an isolated Elevated Helper to handle privileged operations or intercept `Ctrl+Shift+Esc`/`Alt+Tab` over elevated fullscreen apps without UAC spam or elevating launched user applications.

**Approach:** Build the single-binary isolated Elevated Helper (`--register-helper`, `--unregister-helper`, `--elevated-helper`, `--elevated-helper --once --parent-pid <pid>`) with a User-SID + Medium-IL SDDL Named Pipe, closed allow-listed JSON-RPC, out-of-band WinEvent elevated hotkey relay, and updater shutdown; consolidate telemetry and network polling into one shared collector with zero-poll idle suspension on hide; and deliver the Architectural Obsidian frameless `TaskManagerView` wired to `Ctrl+Shift+Esc` and all shell entry points.

## Boundaries & Constraints

**Always:**
- Enforce `AD-11`: pipe `\\.\pipe\ObsidianShell_ElevatedHelper_<user_sid>` with `PIPE_TYPE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS` and SDDL `D:(A;;GA;;;SY)(A;;GA;;;<user_sid>)S:(ML;;NW;;;ME)`, verifying client token SID and canonical `QueryFullProcessImageNameW` against Helper's own `GetModuleFileNameW`, length-prefixed JSON (`u32 LE`, `<= 4 MiB`), closed allow-listed RPC enum, Self-PID/uiPid/watchdogPid protection, version-mismatch restricted mode (`Ping`/`Shutdown`/`ManageTier3Sensor(status)`), and immediate ETW/scan/relay cleanup on `ERROR_BROKEN_PIPE`.
- Track foreground elevation inside Helper out-of-band via `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` into an `AtomicBool` (zero `OpenProcess`/IPC inside `WH_KEYBOARD_LL`), calling `AllowSetForegroundWindow(uiPid)` off-hook before relaying `Ctrl+Shift+Esc` or `Alt+Tab` session keys, with deduplication in Medium-IL core.
- Keep PrismBar UI and every app/game launched from Start or Obsidian Explorer strictly medium-integrity; keep `resizable: false` on all 9 windows (`AD-1`/`AD-9`) and `effective_scale = (dpi/96.0) * (TextScaleFactor/100.0)`.
- Suspend Task Manager polling, Helper ETW, and CSS animations (`data-window-hidden="true"`, `set_webview_memory_low(true)`) immediately on hide (`< 0.5%` hidden CPU).
- Follow Architectural Obsidian (`DESIGN.md`, `EXPERIENCE.md`): dark-only, flat 5-metric tonal strip, collapsible `#121216` sidebar rail, honest `—` non-admin degradation, `tabular-nums`, `6px` dark scrollbars, `< 70%` `.obs-scrim-surface`, zero emoji, zero inline tutorial hints, zero WinRing0.
- Use command-scoped atomic config mutations (`AD-4`) and `PendingHandoff` (`AD-15`) for race-free navigation.

**Never:**
- Never add arbitrary shell/command execution RPC to Elevated Helper, inject DLLs into `explorer.exe`, or reference `WinRing0`.
- Never implement full Story 3.2–3.5 workspaces (300+ Process Groups/Kill Tree/Details drawer, 60s crosshair charts/Tier 2–3 sensors, Restart Manager/handle lock scan, 4-source Startup Manager) beyond clean Epic 3.1 live shell surfaces and RPC/handoff contracts.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
| --- | --- | --- | --- |
| Helper CLI parsing | `--register-helper`, `--unregister-helper`, `--elevated-helper`, `--elevated-helper --once --parent-pid 4242` | Dispatches before WebView2 init and UI single-instance mutex; invalid/missing PID exits code 2 | Prints concise error and exits non-zero |
| SDDL & client auth | Non-owner SID or different executable connects to pipe | Pipe rejects via SDDL or `verify_client_identity` disconnects immediately before reading RPC | Returns `AccessDenied` / closes handle |
| Closed RPC & self-PID | Unknown JSON method, `Realtime` priority, or `KillPid` targeting helper/ui/watchdog PID | Unknown method rejected at deserialization; self/UI/watchdog PID returns `SelfProtected` | Structured `HelperError` mapped to Russian UX text |
| Version mismatch | Handshake `appVersion != helperVersion` | Responds `VersionMismatch`; allows only `Ping`, `Shutdown`, `ManageTier3Sensor(status)` | UI shows 1-click task refresh banner |
| Elevated hotkey relay | Foreground is elevated game; user presses `Ctrl+Shift+Esc` | Helper sets `AllowSetForegroundWindow(uiPid)` off-hook, sends monotonic relay frame; UI deduplicates and toggles/focuses `task_manager` | Broken pipe disables relay & releases latched modifiers |
| Repeat-press toggle | `task_manager` already visible, `Ctrl+Shift+Esc` pressed | Hides window when `repeatPressHides=true` (default), else focuses foreground | Restores cleanly on next press |
| Non-admin degradation | Helper not installed or disconnected | Role pill shows `Обычный`, elevated metrics show honest `—`, sidebar exposes 1-click enable (1-time UAC) and run-once | UAC cancel leaves UI responsive in non-admin mode |
| Hide idle suspension | User presses `Esc` or `×` on `task_manager` | `SW_HIDE`, `data-window-hidden="true"`, poller parked on condvar, `StopEtwNet` sent if active, WebView memory `LOW` | Next show resumes & pushes fresh tick immediately |
| Updater shutdown | `install_update` triggers `before_install()` | Calls Helper `Shutdown` over pipe and waits up to `2 s` for exit before binary replacement | Proceeds cleanly if helper absent or already exited |

</intent-contract>

## Code Map

- `src-tauri/Cargo.toml` -- Add Windows features `Win32_System_Pipes`, `Win32_Security_Authorization` for Named Pipe SDDL and client PID/SID verification.
- `src-tauri/src/elevated_helper.rs` -- NEW module: CLI parser (`HelperCli`), Task Scheduler `\PrismBar\ElevatedHelper` register/unregister/query (reusing `ComGuard` pattern from `config.rs:5202`), SDDL builder, full-duplex overlapped Named Pipe server + client with auto-reconnect, closed RPC schema, self-PID & disconnect guards, out-of-band `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` + elevated `WH_KEYBOARD_LL` relay, `shutdown_helper_and_wait`, and pure unit + local-pipe tests.
- `src-tauri/src/main.rs` -- Parse `elevated_helper::parse_helper_cli_args(&args)` right beside `parse_watchdog_args` before WebView2 env/init.
- `src-tauri/src/win_shell.rs` -- Return spawned watchdog PID (`AtomicU32` accessor `watchdog_pid()`), add `HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC` to `HOTKEY_MASK_DEFAULT`, expose `bring_desktop_window_over_fullscreen` helper if needed.
- `src-tauri/src/telemetry.rs` & `src-tauri/src/network_monitor.rs` -- Consolidate into single `CollectorService` (`FR-25`) exposing shared `UnifiedTelemetrySnapshot` (CPU, RAM, GPU/VRAM, Disk headroom + throughput + optional NVMe temp, shared `NetworkSnapshot`, uptime, process count, top process groups) while keeping `get_telemetry` and `get_network_snapshot` served from the same cache without duplicate polling.
- `src-tauri/src/config.rs` -- Enable `HotkeySettings::default().ctrl_shift_esc = true`; add `TaskManagerSettings` (`repeat_press_hides: bool` default `true`, `poll_interval_ms: u32` default `1000`, `sidebar_collapsed: bool` default `false`) and atomic `set_task_manager_settings` mutation.
- `src-tauri/src/coordinator.rs` -- Add `PendingHandoff::OpenTaskManagerSection { section, subsystem }` (`AD-15`) and helper hotkey relay deduplication state.
- `src-tauri/src/lib.rs` -- Register `elevated_helper` module, `HelperRuntime` + `task_manager` condvar-parked telemetry emitter (zero poll when hidden), relay dispatch into `WindowCoordinator`, `open_task_manager` / `open_native_task_manager` / `set_task_manager_settings` / `get_unified_telemetry` / Helper IPC commands, `install_update` `before_install` Helper `Shutdown` (`<= 2 s`), clean exit/emergency hook relay stop, and `run_winx_action("task_manager")` routing.
- `src-tauri/src/macos/app.rs` -- Add cross-platform stub commands so macOS builds stay green.
- `src/lib/ipc.ts` & `src/lib/shellHostLogic.ts` -- Typed Task Manager, Unified Telemetry, Helper status, and `OpenTaskManagerSection` handoff APIs + browser mock fallbacks; update `DEFAULT_HOTKEY_SETTINGS.ctrlShiftEsc = true`.
- `src/lib/taskManagerLogic.ts` & `src/lib/taskManagerLogic.test.ts` -- NEW pure logic & Vitest unit suite (sidebar tabs, keyboard shortcuts `1–3`/`Ctrl+Tab`/`Ctrl+L`/`Esc`, helper status view-model & Russian copy, honest `—` metric formatting, poll-rate normalization, handoff reduction).
- `src/components/taskmanager/TaskManagerView.tsx` & `src/styles/task-manager.css` -- NEW Architectural Obsidian frameless Task Manager shell (8 resize handles, 46px header, collapsible `#121216` sidebar rail, flat 5-metric tonal strip, live Processes/Performance/Startup/Locks shell views, Helper admin panel with 1-click enable/run-once/disable/update, stock Task Manager fallback, Style Studio button).
- `src/main.tsx`, `src/components/TaskbarView.tsx`, `src/components/FlyoutView.tsx`, `src/components/StartView.tsx`, `src/components/start/StartSpaces.tsx`, `src/components/start/StartSettingsOverlay.tsx`, `src/lib/searchLogic.ts` -- Mount `TaskManagerView` on `?view=task_manager`; wire PrismBar telemetry pill click → `openTaskManager('performance')`, taskbar context menu, Start search (`cmd:task_manager` → Obsidian Task Manager on Windows, keeping pin target compatibility), and Settings hotkey default.

## Tasks & Acceptance

**Execution:**
- [x] `src-tauri/Cargo.toml` -- Add `Win32_System_Pipes` and `Win32_Security_Authorization` features -- Enables Win32 SDDL Named Pipe and client SID verification (`AD-11`).
- [x] `src-tauri/src/elevated_helper.rs` -- Create isolated Elevated Helper engine (CLI parsing, Task Scheduler `\PrismBar\ElevatedHelper` register/unregister/status, SDDL `D:(A;;GA;;;SY)(A;;GA;;;<sid>)S:(ML;;NW;;;ME)` overlapped duplex Named Pipe server & client, closed allow-listed RPC enum, Self-PID/UI/Watchdog guard, version-mismatch restricted mode, out-of-band `SetWinEventHook` + elevated `Ctrl+Shift+Esc`/`Alt+Tab` hook relay, `shutdown_helper_and_wait`, unit + pipe tests) -- Delivers `AD-11` security boundary and zero-UAC-spam elevation.
- [x] `src-tauri/src/main.rs` -- Dispatch `elevated_helper` CLI subcommands prior to WebView2 args and UI mutex -- Satisfies single-binary helper entrypoint (`AD-11` §1).
- [x] `src-tauri/src/win_shell.rs` -- Record spawned watchdog PID (`watchdog_pid()`) and enable `HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC` in `HOTKEY_MASK_DEFAULT` -- Provides watchdog PID for Helper handshake and enables `Ctrl+Shift+Esc` out of the box.
- [x] `src-tauri/src/telemetry.rs` & `src-tauri/src/network_monitor.rs` -- Consolidate into single `CollectorService` returning `UnifiedTelemetrySnapshot` while keeping `get_telemetry` and `get_network_snapshot` sharing one cached sampler (`FR-25`, `AD-14`) -- Eliminates duplicate OS polling across PrismBar and Task Manager.
- [x] `src-tauri/src/config.rs` & `src-tauri/src/coordinator.rs` -- Enable `HotkeySettings.ctrl_shift_esc = true`, add `TaskManagerSettings` + command-scoped `set_task_manager_settings`, add `PendingHandoff::OpenTaskManagerSection` and relay event deduplicator -- Persists repeat-press/poll/rail prefs atomically (`AD-4`) and guarantees race-free handoffs (`AD-15`).
- [x] `src-tauri/src/lib.rs` & `src-tauri/src/macos/app.rs` -- Wire Helper client/reconnect & relay events, condvar-parked `task_manager` telemetry loop (zero poll/ETW on hide), fullscreen-safe show/repeat-press toggle, `install_update` `before_install` Helper `Shutdown`, exit/emergency relay teardown, `run_winx_action("task_manager")`, and all new Tauri commands (plus macOS stubs) -- Connects backend services to WebView2 and lifecycle guards.
- [x] `src/lib/ipc.ts`, `src/lib/shellHostLogic.ts`, `src/lib/taskManagerLogic.ts`, `src/lib/taskManagerLogic.test.ts` -- Add typed IPC contracts, mock fallbacks, `ctrlShiftEsc: true` default, pure Task Manager state/shortcut/helper-UX logic, and comprehensive Vitest unit tests -- Guarantees pure-core testability (`AD-7`) and browser previewability.
- [x] `src/components/taskmanager/TaskManagerView.tsx`, `src/styles/task-manager.css`, `src/main.tsx` -- Build and mount the Architectural Obsidian frameless `TaskManagerView` (collapsible `#121216` rail, 46px header, flat 5-metric tonal strip, live section views, Helper admin controls, `1–3`/`Ctrl+Tab`/`Ctrl+L`/`Esc`, Always-on-Top, resize handles, `< 70%` scrim, dark scrollbars) -- Delivers the Epic 3.1 user surface matching `DESIGN.md`/`EXPERIENCE.md`.
- [x] `src/components/TaskbarView.tsx`, `src/components/FlyoutView.tsx`, `src/components/StartView.tsx`, `src/components/start/StartSpaces.tsx`, `src/components/start/StartSettingsOverlay.tsx`, `src/lib/searchLogic.ts` -- Wire all shell entry points (taskbar telemetry widget → Performance, taskbar context menu, Start search & PC health card, Style Studio, stock `Taskmgr.exe` fallback) and update affected unit tests -- Completes `R1` ecosystem integration.

**Acceptance Criteria:**
- Given PrismBar is running with default settings, when the user presses `Ctrl+Shift+Esc` (or clicks the PrismBar telemetry pill, taskbar context menu, or Start search), then Obsidian Task Manager appears in Architectural Obsidian with its collapsible sidebar rail, flat 5-metric tonal telemetry strip, and live `theme.json` sync (jumping straight to `Производительность` from the taskbar telemetry pill).
- Given the Elevated Helper is not registered yet, when Obsidian Task Manager opens, then the header and sidebar honestly show `Обычный`, elevated-only metrics display `—`, and 1-click actions exist to register the logon helper (one-time UAC), run once (UAC), open stock Windows Task Manager, or open Style Studio.
- Given the Elevated Helper Named Pipe server is running, when a client connects with an invalid identity, sends an unknown RPC method, requests `Realtime` priority, targets helper/UI/watchdog PID, or mismatches `appVersion`, then the server enforces SDDL/identity verification, closed allow-list rejection, `SelfProtected`, and restricted `VersionMismatch` mode cleanly.
- Given Obsidian Task Manager is hidden via `×`, `Esc`, or repeat `Ctrl+Shift+Esc` (with repeat-press toggle enabled), then `window-visibility(false)` sets `data-window-hidden="true"`, the Task Manager telemetry emitter parks completely idle, ETW stop is requested if active, and hidden WebView memory drops to `LOW`.
- Given all code changes are complete, when rendered UI states (Processes, Performance, Startup, Locks, non-admin vs admin vs version-mismatch, collapsed rail, narrow `< 960px` width) are inspected in a live browser via Playwright/preview, then zero clipping, white scrollbars, emoji, or visual slop appear, and `pnpm build`, `pnpm test`, and `cargo test --manifest-path src-tauri/Cargo.toml` all pass with zero errors.

## Implementation Notes

- Implemented `src-tauri/src/elevated_helper.rs` with single-instance overlapped `CreateNamedPipeW` reuse across client reconnects, User-SID + Medium-IL SDDL (`D:(A;;GA;;;SY)(A;;GA;;;<sid>)S:(ML;;NW;;;ME)`), client PID/SID + canonical `QueryFullProcessImageNameW == GetModuleFileNameW` authentication, closed JSON-RPC allow-list (`<= 4 MiB`), Self-PID/UI/Watchdog protection, version-mismatch restricted mode, out-of-band `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` + lock-free `WH_KEYBOARD_LL` elevated relay, Task Scheduler `\PrismBar\ElevatedHelper` registration with `GetExitCodeProcess` verification, and zero-poll `Condvar` reconnect parking when uninstalled or connected (exponential backoff only when task is registered & disconnected).
- Consolidated `telemetry.rs` and `network_monitor.rs` under `CollectorService` (`FR-25`) so taskbar telemetry, network monitor, and `TaskManagerView` share one cache with zero duplicate OS polling, backed by condvar-parked `TaskManagerPollerControl` (zero poll + `StopEtwNet` on hide).
- Mounted Architectural Obsidian `TaskManagerView` (`?view=task_manager`) with collapsible `#121216` sidebar rail, 46px frameless header, flat 5-metric tonal strip, honest `—` fallbacks (including startup badge), responsive `@container` narrow fold, Helper control popover, stock Windows Task Manager fallback, Style Studio link, and full PrismBar entry-point wiring (taskbar telemetry pill -> Performance, context menu, Start search/widget, `Win+X`).
- Verified visually via 5 rendered headless Chromium screenshots (`1120×720` Processes non-admin, `1120×720` Performance admin, `780×520` version mismatch + Helper popover, `1120×720` Startup shell, `780×520` Locks + collapsed 58px rail) plus live DOM clipping/overflow assertions: zero clipping, zero horizontal overflow, dark color-scheme, custom scrollbars, zero emoji.

## Plan Change Log

## Review Triage Log

### 2026-11-25 — Review pass
- verdicts: 12 findings — high 6, medium 5, low 1, false 0, maybe-false 0
- findings:
  - `[high]` `[patch]` `elevated_helper.rs:980-986` `create_manual_event` swapped `bManualReset` and `bInitialState` (`CreateEventW(None, initial, false, ...)`), creating auto-reset events for overlapped pipe I/O and `cancel_event` — Patched to `CreateEventW(None, true, initial, PCWSTR::null())` and added `create_manual_event_produces_true_manual_reset_events` unit test.
  - `[high]` `[patch]` `elevated_helper.rs:1127` `overlapped_write_all` called synchronous `FlushFileBuffers(pipe)` on an overlapped pipe handle, bypassing timeouts and risking push/call deadlock — Removed `FlushFileBuffers` from `overlapped_write_all` and added a bounded `<= 150 ms` overlapped drain read solely on `Shutdown` before `DisconnectNamedPipe`.
  - `[high]` `[patch]` `elevated_helper.rs:1288-1400, 1519-1544, 2446-2449` Helper `WH_KEYBOARD_LL` relay lacked masked `Alt UP` injection, `Ctrl+Alt+Shift+Esc` exclusion during `alttab_session_active`, `Ctrl+Shift+Esc` hold repeat/keyup suppression, `!alt_down` safety valve, and latched-modifier release on disable/disconnect/shutdown — Mirrored `win_shell.rs` hook safety invariants (`HELPER_CTRL_SHIFT_ESC_HELD`, `HELPER_LATCHED_MODS`, `[0xE8 DOWN, 0xE8 UP, Alt UP]` `SendInput`, emergency-recovery exclusion, `!alt_down` auto-cancel, and modifier release in `disable_relay()`) with `helper_ll_key_evaluator_mirrors_win_shell_hook_safety_invariants`.
  - `[high]` `[patch]` `elevated_helper.rs:3276-3332` & `lib.rs:7775-7777` `shutdown_helper_and_wait` relied solely on `OpenProcess(PROCESS_SYNCHRONIZE)` from Medium-IL against a High-IL helper and silently returned `true` on `ERROR_ACCESS_DENIED`, defeating updater `<= 2 s` exit wait — Added `wait_for_helper_exit(pipe_name, helper_pid, timeout)` with `WaitNamedPipeW` `ERROR_FILE_NOT_FOUND` cross-IL polling fallback and bounded settle window, plus `wait_for_helper_exit_cross_il_pipe_poll_handles_absent_and_still_alive_pipes`.
  - `[high]` `[patch]` `elevated_helper.rs:3050-3061` `HelperRuntime::try_connect_with_task_flag` was unserialized and tore down healthy connections (`g.client = None`) on concurrent `ERROR_PIPE_BUSY` — Added `connect_lock: Mutex<()>` across connect/UAC methods and preserved live healthy `g.client` without reconnecting.
  - `[high]` `[patch]` `lib.rs:3522-3527, 3637-3642, 8747-8762` & `elevated_helper.rs:3179-3235` Unordered ETW tasks could leave `StartEtwNet` active after show→hide, whole-snapshot status overwrites risked clobbering concurrent state, and `on_status_change` reset `last_relay_event_id` on every connected status flip — Added `rpc_ctrl_lock` + `desired_etw_active` reconciliation (`set_desired_etw_active` / `reconcile_etw_active`), targeted field mutation (`update_status_if_connected`), and `(connected, helper_pid)` transition guard in `lib.rs` `on_status_change`.
  - `[medium]` `[patch]` `elevated_helper.rs:3335-3342, 3375-3386, 1991, 2008` `register_via_uac` terminated `--once` helper prior to UAC confirmation and `unregister_via_uac` kept the pipe busy during `--unregister-helper` — Added `detach_client_without_shutdown` under `connect_lock` in UAC flows so the pipe is freed for graceful child shutdown while UAC cancellation reconnects seamlessly without killing the active helper.
  - `[medium]` `[patch]` `elevated_helper.rs:1131-1147, 2423-2438, 291-299` Oversized/zero `frame_len` left unread bytes in stream causing desync, and `normalize_canonical_exe_path` used `.to_ascii_lowercase()` failing on Cyrillic user-profile path casing — Returned fatal `HelperError::IoError` on invalid frame sizes for immediate disconnect, switched path normalization to Unicode `.to_lowercase()`, and added Cyrillic casing test coverage.
  - `[medium]` `[patch]` `lib.rs:4065-4093` Pressing `Ctrl+Shift+Esc` while `task_manager` was minimized hid it instead of restoring — Checked `win_shell::is_window_iconic(hwnd)` in `handle_task_manager_hotkey_trigger` to route minimized `task_manager` to `TaskManagerHotkeyAction::Show`.
  - `[medium]` `[patch]` `TaskManagerView.tsx:661-664, 749-753` Unfiltered `onDoubleClick` on `.tm-sidebar-brand` and `.tm-topbar` toggled maximize when double-clicking `.tm-search-input` or header buttons — Added `handleChromeDoubleClick` filtering interactive elements (`button, input, select, textarea, a, [data-no-drag="true"]`).
  - `[low]` `[patch]` `task-manager.css:1060-1062` `.tm-tel-label` dropped to `10px` under `@container (max-width: 600px)`, below `DESIGN.md`'s `11px` floor — Updated `.tm-tel-label` to `font-size: 11px`.
  - `[medium]` `[patch]` `TaskManagerView.tsx:1094` Sensors card displayed `"Без WinRing0"`, violating the zero-`WinRing0`-reference constraint — Replaced with `"Без сторонних драйверов"` and asserted absence of `winring0` in `taskManagerLogic.test.ts`.

## Auto Run Result

- **Summary of implemented change:** Delivered Story 3.1 (`epic-obsidian-task-manager`) for PrismBar 2.0: single-binary isolated Elevated Helper (`--register-helper`, `--unregister-helper`, `--elevated-helper`, `--elevated-helper --once --parent-pid <pid>`) with User-SID + Medium-IL SDDL overlapped duplex Named Pipe, client SID & canonical Unicode executable path verification, closed JSON-RPC allow-list with Self-PID/UI/Watchdog guard and version-mismatch restricted mode, out-of-band `SetWinEventHook` + lock-free elevated `WH_KEYBOARD_LL` hotkey relay (`Ctrl+Shift+Esc` & `Alt+Tab`), updater `before_install()` cross-IL `Shutdown` wait (`<= 2 s`); consolidated `CollectorService` (`FR-25`) sharing one telemetry+network cache with zero-poll condvar-parked `TaskManagerPollerControl`; and the Architectural Obsidian frameless `TaskManagerView` wired to `Ctrl+Shift+Esc` (default on) and all shell entry points.
- **Files changed:**
  - `src-tauri/Cargo.toml` — Added `Win32_System_Pipes` and `Win32_Security_Authorization` Win32 features.
  - `src-tauri/src/elevated_helper.rs` — New isolated Elevated Helper engine, SDDL duplex Named Pipe server/client, Task Scheduler registration, elevated hotkey relay, `HelperRuntime`, and 9 Rust unit/pipe tests.
  - `src-tauri/src/main.rs` — Early CLI dispatch for helper subcommands before WebView2 init and UI mutex.
  - `src-tauri/src/win_shell.rs` — Added `watchdog_pid()`, enabled `HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC` in `HOTKEY_MASK_DEFAULT`, and added `bring_desktop_window_over_fullscreen`.
  - `src-tauri/src/telemetry.rs` & `src-tauri/src/network_monitor.rs` — Consolidated shared single-source `CollectorService` + `UnifiedTelemetrySnapshot` with cached TTL network sampling.
  - `src-tauri/src/config.rs` & `src-tauri/src/coordinator.rs` — Enabled default `ctrl_shift_esc`, added `TaskManagerSettings` + atomic `set_task_manager_settings`, added `PendingHandoff::OpenTaskManagerSection` and relay deduplication.
  - `src-tauri/src/lib.rs` & `src-tauri/src/macos/app.rs` — Wired `HelperRuntime`, condvar-parked `TaskManagerPollerControl`, fullscreen-safe show/repeat-press toggle/minimize restore, `install_update` Helper `Shutdown`, `Win+X` routing, IPC commands, and macOS stubs.
  - `src/lib/ipc.ts`, `src/lib/shellHostLogic.ts`, `src/lib/shellHostLogic.test.ts` — Typed Task Manager / Helper / unified telemetry IPC & mocks, default `ctrlShiftEsc: true`.
  - `src/lib/taskManagerLogic.ts` & `src/lib/taskManagerLogic.test.ts` — Pure section/shortcut/helper-UX/honest-metric logic and Vitest unit suite.
  - `src/components/taskmanager/TaskManagerView.tsx`, `src/styles/task-manager.css`, `src/main.tsx` — Architectural Obsidian frameless `TaskManagerView` shell and styling.
  - `src/components/TaskbarView.tsx`, `src/components/FlyoutView.tsx`, `src/components/StartView.tsx`, `src/components/start/StartSpaces.tsx`, `src/components/start/StartSettingsOverlay.tsx`, `src/lib/searchLogic.ts`, `src/lib/searchLogic.test.ts` — Shell entry points wired to Obsidian Task Manager (`Performance` from taskbar telemetry pill, `Processes` from context menu / Start search / PC card).
- **Review findings breakdown:**
  - Patched: **12** total (`high: 6`, `medium: 5`, `low: 1`) — all fixed cleanly by the step-03 implementation subagent and verified via full build + test suites.
  - Deferred: **0**.
  - Rejected: **0**.
- **Follow-up review recommendation:** `true` (first pass patched `high: 6`, `medium: 5`, `low: 1`). Specific unverified risk: the newly patched Windows concurrency and low-level hook paths in `src-tauri/src/elevated_helper.rs` and `src-tauri/src/lib.rs` (manual-reset overlapped event lifecycles, `WH_KEYBOARD_LL` masked `Alt UP` + latched-modifier release, cross-IL `WaitNamedPipeW` exit wait, `connect_lock`/`rpc_ctrl_lock` serialization, and non-destructive UAC pipe detach/reconnect) have passed unit/pipe tests and build, but have not yet undergone a second independent code-review inspection or live UAC elevation pass on Windows 11 desktop.
- **Verification performed:**
  - `pnpm build` — exit 0 (`tsc && vite build`, 1.83 s, zero errors or warnings).
  - `pnpm test` — 19/19 test files, 218/218 tests passed (`446 ms`).
  - `cargo test --manifest-path src-tauri/Cargo.toml` — 310 passed, 0 failed, 2 pre-existing ignored hardware diag tests (`1.05 s`), including all 9 `elevated_helper::tests`, `telemetry::tests`, `coordinator::tests`, and `task_manager_poller_control_parks_when_hidden_or_paused_and_wakes_immediately_on_show`.
  - Live rendered UI verification — inspected 5 headless Chromium screenshots (`1120×720` Processes non-admin, `1120×720` Performance admin, `780×520` version mismatch + Helper popover, `1120×720` Startup shell, `780×520` Locks collapsed rail) + DOM overflow/clipping audit: zero clipping, zero horizontal overflow, dark color-scheme, 11px caption floor enforced, zero emoji, zero `WinRing0` copy.
- **Residual risks:** Live UAC prompt, Windows Task Scheduler `\PrismBar\ElevatedHelper` registration under a real elevated token, and `Ctrl+Shift+Esc` relay over an elevated fullscreen game should be smoke-tested interactively on Windows 11 when the Epic 3 standalone `.exe` is built at Epic 3 completion.

## Design Notes

- **Duplex Overlapped Single Pipe (`AD-11`):** Because `AD-11` mandates a single Named Pipe path (`\\.\pipe\ObsidianShell_ElevatedHelper_<user_sid>`) that carries both request/response RPC and asynchronous elevated hotkey relay frames, open server (`CreateNamedPipeW`) and client (`CreateFileW`) handles with `FILE_FLAG_OVERLAPPED`. Wrap every frame in `HelperWireFrame::{ Request { id, req }, Response { id, resp }, Push { event } }` so a dedicated reader thread decodes `Response` (resolving pending oneshot map entries by `id`) and `Push` (forwarding to the coordinator callback) concurrently while writers hold a write mutex with an independent `OVERLAPPED` event — preventing any Windows synchronous read/write serialization deadlock.
- **Taskbar Telemetry Widget Click:** Clicking the taskbar telemetry pill opens Obsidian Task Manager directly on `Производительность` (`open_task_manager("performance", None)`). Right-clicking the telemetry pill (or existing flyout button) remains safe, while taskbar context menu `Диспетчер задач` and Start search open `Процессы`, and Task Manager always provides `Открыть штатный Диспетчер Windows` as an escape hatch.

## Verification

**Commands:**
- `pnpm build` -- expected: exit 0, zero TypeScript or Vite errors
- `pnpm test` -- expected: all Vitest suites pass including `taskManagerLogic.test.ts` and updated `shellHostLogic.test.ts` / `searchLogic.test.ts`
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust unit & integration tests pass including `elevated_helper` SDDL/RPC/self-PID/pipe/version-mismatch tests, consolidated `telemetry` + `network_monitor` tests, and `coordinator` handoff/dedup tests

**Manual checks (if no CLI):**
- Render `index.html?view=task_manager` via Vite dev server in browser/Playwright across default (`1120×720`), narrow (`780×520`), collapsed sidebar, all 4 tabs (`Процессы`, `Производительность`, `Автозагрузка`, `Блокировки`), and non-admin / admin / version-mismatch states; visually verify Architectural Obsidian contrast, flat 5-metric tonal strip, custom dark scrollbars, and zero clipping/slop.
