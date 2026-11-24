---
title: 'Frameless multi-window shell host & centralized non-blocking global hotkey router'
type: 'feature'
ticket: '4'
created: '2026-11-24'
status: 'built'
baseline_revision: '63deb0064cf0d3282f1c40697655718ae86ea3f7'
route: 'full'
route_source: 'auto'
risk: 'high'
review: 'quick'
review_source: 'pinned'
lenses_ran: ['quick']
review_loop_iteration: 1
followup_review_recommended: true
context:
  - '_bmad-output/initiative-task-manager/architecture-task-manager/architecture-task-manager.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/DESIGN.md'
  - '_bmad-output/initiative-task-manager/ux-task-manager/EXPERIENCE.md'
  - 'AGENTS.md'
warnings: ['oversized']
deferred: []
---

<intent-contract>

## Intent

**Problem:** PrismBar currently declares only 4 pre-warmed topmost shell windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`) with `dragDropEnabled: false`, hardcodes `WS_EX_TOPMOST` for all DComp backdrop underlays, lacks borderless frameless resize hit-testing, multi-monitor + `dpi * TextScaleFactor` desktop window bounds persistence with disconnect fallback, hidden-window idle suspension (`window-visibility` / `data-window-hidden`), own-process desktop window safety (`CloseRequested` hide + taskbar allowlist/self-kill protection), and only routes lone `Win` / `Win+X` / `Win+L` rather than a centralized non-blocking router for `Win`, `Win+E`, `Ctrl+Shift+Esc`, `Alt+Tab`, `Win+V`, and guaranteed `Ctrl+Alt+Shift+Esc` / process-exit restoration with clean latched-modifier release.

**Approach:** Register all 9 pre-warmed PrismBar 2.0 windows in `tauri.conf.json` and `capabilities/default.json` preserving `AD-1` invariants on the 4 existing windows while enabling `dragDropEnabled: true` on desktop windows (`explorer`, `task_manager`); upgrade `backdrop.rs` for topmost-matched banding, `WM_WINDOWPOSCHANGED` move/resize sync, and explicit `alttab` blur exclusion (`AD-9`/`AD-12`); build reusable frameless desktop window host lifecycle in `coordinator.rs`, `config.rs`, `win_shell.rs`, `windows_tracker.rs`, `lib.rs`, and `ShellHostFrame.tsx` (8-edge borderless resize without `WS_THICKFRAME`, monitor + `dpi * TextScaleFactor` persistence with primary-monitor disconnect fallback, hidden-window idle suspension pausing animations/polling, own-process desktop safety); and upgrade `win_shell.rs`'s `WH_KEYBOARD_LL` state machine into a centralized lock-free non-blocking hotkey router (`Win`, `Win+E`, `Ctrl+Shift+Esc`, `Alt+Tab`/`Alt+Shift+Tab`, `Win+V`, `Ctrl+Alt+Shift+Esc`) with `0xE8` Start-suppression on consumed `Win+E`/`Win+V` and guaranteed latched-modifier release on emergency recovery or exit.

## Boundaries & Constraints

**Always:**
- Preserve every Win11 Build 26200 & PrismBar baseline invariant (`AD-1`..`AD-9`, `AD-11`, `AD-12`, `AD-15`): keep `"resizable": false`, `"decorations": false`, `"transparent": true`, `"shadow": false`, `"visible": false` across all 9 windows; keep `"dragDropEnabled": false`, `"alwaysOnTop": true`, `"skipTaskbar": true` on the 4 existing shell windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`) and 3 overlays (`alttab`, `osd`, `clipboard`); set `"dragDropEnabled": true`, `"alwaysOnTop": false`, `"skipTaskbar": false` on `explorer` and `task_manager`.
- Keep `.device_event_filter(tauri::DeviceEventFilter::Always)`; keep `WH_KEYBOARD_LL` / `WH_MOUSE_LL` strictly non-blocking (bounded channel `capacity = 64` `try_send`, zero Tauri IPC, zero `SetWindowPos`, zero mutex locks, zero blocking I/O on hook threads).
- Keep `osd` strictly `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST` with `WM_MOUSEACTIVATE -> MA_NOACTIVATE` and exclude `alttab` from `backdrop.rs` window-level DWM blur (`AD-9`/`AD-12`/`AD-13`).
- Use `SW_SHOW`/`SW_SHOWNOACTIVATE`/`SW_HIDE` visibility lifecycle (never `1×1` shrink); prevent `CloseRequested` destruction on pre-warmed desktop windows and never call `TerminateProcess` on own PID.
- Enforce Architectural Obsidian dark-only UI (`#0e0e11` canvas, `#121216` rail, `#d95826` Terracotta, bundled `Unbounded`/`Manrope`/`JetBrains Mono`, `6px` dark scrollbars, zero emoji, zero tutorial banners, zero white scrollbars).

**Never:**
- Implement Epic 2 file browser views, Epic 3 Elevated Helper / Named Pipe / Task Manager telemetry views, Epic 4 DWM thumbnail / OSD / Clipboard HUD features, or `prismql` CSP additions (keep CSP strictly local `default-src 'self'`).
- Enable `Win+E`, `Ctrl+Shift+Esc`, `Alt+Tab`, or `Win+V` interception by default before Epics 2–4 populate those modules (persist configurable `hotkeys` in `config.json` with `winStart: true`, `winX: true`, and `winE`/`ctrlShiftEsc`/`altTab`/`winV` defaulting `false` and toggleable at runtime in Settings -> `Система`).
- Inject DLLs, read `explorer.exe` memory, add `WS_THICKFRAME` to transparent windows, leave stuck modifier keys on exit/emergency recovery, or modify ticket tree files / push commits.

## I/O & Edge-Case Matrix

| Scenario | Input / State | Expected Output / Behavior | Error Handling |
|----------|--------------|---------------------------|----------------|
| 9-window manifest & capabilities (`AD-9` §1) | `tauri.conf.json` + `capabilities/default.json` | All 9 pre-warmed windows (`visible: false`, `resizable: false`, `decorations: false`, `transparent: true`, `shadow: false`); `dragDropEnabled: false` on 4 shell + 3 overlay windows, `true` on `explorer`/`task_manager`; all 7 permissions granted across all 9 labels | Unit test fails on any drift |
| Custom borderless resize (`AD-9` §3) | Drag any of 8 edges/corners (`6px` edges, `10px` corners) on `explorer`/`task_manager` across `100%–225%` DPI × `TextScaleFactor` | Clamps to `>= (780, 520) * effective_scale`, anchors opposite edges cleanly, syncs DComp underlay via `WM_WINDOWPOSCHANGED` without `WS_THICKFRAME` | Invalid label/edge or non-finite scale safely clamps or returns Russian error |
| Multi-monitor persistence & disconnect fallback (`AD-9` §5) | Saved bounds on `\\.\DISPLAY2` when `\\.\DISPLAY2` is present vs disconnected, or `dpi * TextScaleFactor` increases (`100%–225%`) | Restores exact scaled bounds on `\\.\DISPLAY2` when connected; falls back centered inside primary monitor work area when disconnected; clamps inside work area when scaled size exceeds display | Empty monitor list falls back to safe default rect without panic |
| Hidden-window idle suspension (`AD-9` §5) | Show then hide `explorer`, `task_manager`, `start`, `flyout`, `alttab`, `osd`, or `clipboard` | On hide: `SW_HIDE`, `window-visibility(false)` sets `data-window-hidden="true"` pausing CSS animations/transitions, underlay hidden, WebView2 memory target `LOW`; on show: `NORMAL` memory, `SW_SHOW`, `window-visibility(true)` | Unknown window label returns explicit error |
| Own-process desktop safety (`AD-9` §2) | `explorer`/`task_manager` visible in `windows_tracker` + `CloseRequested` / `close_window_hwnd` / `terminate_process_by_pid(own_pid)` | Visible `explorer`/`task_manager` appear under `prismbar:explorer`/`prismbar:task_manager` while shell/overlay/underlay HWNDs stay excluded; close/End-Task hides window instead of destroying or calling `TerminateProcess(own_pid)` | `terminate_process_by_pid(own_pid)` returns safe error without killing shell |
| Backdrop banding & `alttab` exclusion (`AD-9` §3, `AD-12`) | Attach/sync `explorer`, `task_manager` (normal vs Always-on-Top), `taskbar`, and `alttab` | `explorer`/`task_manager` create non-topmost underlays (toggling topmost only on Always-on-Top); topmost shell/overlays keep `WS_EX_TOPMOST`; `alttab` is hard-rejected with zero underlay created | Invalid/zero owner HWND remains safely hidden |
| Centralized non-blocking hotkey router (`AD-11` §3, `AD-3`) | Lone `Win`, `Win+R`/`Win+D`/`Win+Shift+S`, enabled/disabled `Win+E`/`Win+V` (fresh & chained `win_forwarded`), `Ctrl+Shift+Esc`, `Alt+Tab`/`Alt+Shift+Tab` session (`Tab`/arrows/`Esc`/`Alt` up) | Lone `Win` toggles Start; `Win+R`/`Win+D`/`Win+Shift+S` forward cleanly; disabled PrismBar 2.0 chords pass natively; enabled `Win+E`/`Win+V` consume chord + `0xE8` suppress native Start; `Ctrl+Shift+Esc` fires once without shadowing `Ctrl+Alt+Shift+Esc`; `Alt+Tab` routes session keys and auto-cancels if `Alt` drops | Saturated channel (`capacity = 64`) never blocks hook callback and increments `dropped_count` |
| Emergency `Ctrl+Alt+Shift+Esc` & exit modifier release (`AD-2`, `AD-11` §3) | Trigger `Ctrl+Alt+Shift+Esc` (via `RegisterHotKey` or `WH_KEYBOARD_LL`) or close PrismBar while Win/Alt/Ctrl/Shift latched | Immediately unhooks `WH_KEYBOARD_LL`/`WH_MOUSE_LL`/WinEvent/`RegisterHotKey`, injects clean tagged `KEYEVENTF_KEYUP` (+ `0xE8` before Win up) for latched modifiers, restores native taskbars/work area | Never blocks panic/emergency path; zero stuck modifiers |

</intent-contract>

## Code Map

- `src-tauri/tauri.conf.json` & `src-tauri/capabilities/default.json` -- Declare all 9 pre-warmed windows (`AD-9` §1) and grant all 7 capabilities (`allow-start-dragging`, `allow-set-always-on-top`, etc.) across all 9 labels.
- `src-tauri/src/config.rs` -- Add `SavedWindowBounds` (`shell_windows: HashMap<String, SavedWindowBounds>`) and `HotkeySettings` (`hotkeys`) with `#[serde(default)]`, atomic command-scoped mutators (`set_shell_window_bounds`, `set_hotkey_settings`), and unit tests.
- `src-tauri/src/coordinator.rs` -- Add `ResizeEdge`, `MonitorWorkArea`, `ResolvedWindowBounds`, `ShellWindowState`, `compute_frameless_resize_rect`, `resolve_desktop_window_bounds` (multi-monitor + `dpi * TextScaleFactor` + primary disconnect fallback), managed window lifecycle/idle-suspension state (`show_shell_window`, `hide_shell_window`, `is_window_visible`, `is_window_idle_suspended`), extended `PendingHandoff` (`AD-15` variants), and updated 9-window `tauri.conf.json` + `capabilities/default.json` invariant tests.
- `src-tauri/src/backdrop.rs` -- Add `is_backdrop_excluded_label("alttab")`, topmost-matched underlay creation (`topmost: bool`, non-topmost for `explorer`/`task_manager`), `BackdropCmd::SyncBounds`, and `BackdropCmd::SetTopmost` + live Win11 STA tests.
- `src-tauri/src/win_shell.rs` -- Add `enumerate_monitors_with_work_area` (`MONITORINFOEXW` stable device IDs), `style_desktop_window`, `install_desktop_window_subclass` (`WM_WINDOWPOSCHANGED` -> `backdrop::sync_bounds`, `WM_EXITSIZEMOVE` callback, `WM_NCPAINT`/`WM_NCACTIVATE`), `style_osd_window` (`WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST` + `MA_NOACTIVATE`), centralized `HotkeyRouterMask` + extended `WinKeyStateMachine` routing (`Win`, `Win+X`, `Win+L`, `Win+E`, `Win+V` with `0xE8` suppression, `Ctrl+Shift+Esc`, `Alt+Tab`/`Alt+Shift+Tab` session keys, `Ctrl+Alt+Shift+Esc` LL fallback), `build_modifier_release_inputs` / `release_latched_modifiers` on unhook/emergency/exit, and comprehensive unit tests (including zero-blocking full-channel saturation test).
- `src-tauri/src/windows_tracker.rs` -- Add own-process desktop window allowlist (`register_own_desktop_window`, `lookup_own_desktop_window`, `is_own_process_hwnd`) emitting synthetic groups (`prismbar:explorer`, `prismbar:task_manager`) while excluding shell/overlay/underlay HWNDs, plus own-PID guard in `terminate_process_by_pid` + unit tests.
- `src-tauri/src/lib.rs` & `src-tauri/src/macos/app.rs` -- Wire startup styling/subclassing/CloseRequested-hide for all 5 new pre-warmed windows, desktop resize tracking thread (`start_frameless_resize`), maximize/restore/minimize/always-on-top/show/hide/hotkey-settings IPC commands, `window-visibility` emissions (`start`, `flyout`, `explorer`, `task_manager`, `alttab`, `osd`, `clipboard`), display-change live monitor disconnect relocation, own-window safe `close_window_hwnd` / `kill_process_*`, centralized `ShellHookEvent` routing, and macOS stub command parity.
- `src/lib/ipc.ts`, `src/lib/shellHostLogic.ts` (new), `src/main.tsx`, `src/styles/themes.css` -- Add typed IPC wrappers, pure hit-zone/view routing logic, 9-window view routing + global `window-visibility` -> `data-window-hidden` idle-suspension hook, and CSS animation pause rule.
- `src/components/ShellHostFrame.tsx` & `src/styles/shell-host.css` (new) -- Reusable Architectural Obsidian frameless desktop window chrome (8 borderless resize hit zones, drag header, double-click maximize/restore, Always-on-Top toggle, `Студия стиля` handoff trigger, minimize/hide controls) and dormant overlay hosts for `alttab`/`osd`/`clipboard`.
- `src/components/start/StartSettingsOverlay.tsx` & `src/components/StartView.tsx` -- Add compact «Горячие клавиши PrismBar 2.0» toggle section in Settings -> `Система`.
- `src/lib/shellHostLogic.test.ts` (new) & `src/lib/theme.test.ts` -- Cover all I/O Matrix rows (9-window manifest/capabilities, 8-edge hit-zone math, idle suspension CSS/DOM, `ShellHostFrame` SSR render, zero banned slop/emoji).

## Tasks & Acceptance

**Execution:**
- [x] `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json` -- Register all 9 pre-warmed windows (`AD-9` §1) and grant all 7 capabilities across all 9 labels -- Establishes the PrismBar 2.0 multi-window host contract while preserving `AD-1` on the 4 existing windows.
- [x] `src-tauri/src/config.rs`, `src-tauri/src/coordinator.rs` -- Add `SavedWindowBounds`, `HotkeySettings`, `ResizeEdge`, `MonitorWorkArea`, `compute_frameless_resize_rect`, `resolve_desktop_window_bounds`, managed window lifecycle/idle-suspension state, `PendingHandoff` variants, and Rust unit tests -- Delivers pure testable multi-monitor/DPI/resize/idle-suspension state and config persistence.
- [x] `src-tauri/src/backdrop.rs`, `src-tauri/src/windows_tracker.rs` -- Implement topmost-matched backdrop banding, `SyncBounds`/`SetTopmost`, `alttab` blur exclusion, own-process desktop allowlist (`prismbar:explorer`/`prismbar:task_manager`), and own-PID kill protection + unit tests -- Enforces `AD-9` §2–3 and `AD-12`.
- [x] `src-tauri/src/win_shell.rs` -- Add `MONITORINFOEXW` enumeration, desktop/OSD styling & `WM_WINDOWPOSCHANGED` subclassing, centralized non-blocking `WH_KEYBOARD_LL` hotkey router (`Win`, `Win+E`, `Ctrl+Shift+Esc`, `Alt+Tab`/`Alt+Shift+Tab`, `Win+V`, `Ctrl+Alt+Shift+Esc` with `0xE8` suppression), latched-modifier release on unhook/emergency/exit, and full Rust unit tests (including non-blocking saturation test) -- Enforces `AD-3`, `AD-9`, `AD-11` §3.
- [x] `src-tauri/src/lib.rs`, `src-tauri/src/macos/app.rs` -- Wire all 5 new pre-warmed windows (`CloseRequested` prevent_close -> hide, `LOW` memory target on hide, `window-visibility` emissions, `DisplayChanged` relocation, `start_frameless_resize`, `toggle_maximize_shell_window`, `minimize_shell_window`, `set_shell_window_always_on_top`, `show_shell_window`, `hide_shell_window`, `get_shell_window_state`, `set_hotkey_settings`, safe own-window `close_window_hwnd`/`kill_process_*`, centralized hook dispatch) + macOS parity -- Connects Rust host end-to-end.
- [x] `src/lib/ipc.ts`, `src/lib/shellHostLogic.ts`, `src/main.tsx`, `src/styles/themes.css`, `src/components/ShellHostFrame.tsx`, `src/styles/shell-host.css`, `src/components/start/StartSettingsOverlay.tsx`, `src/components/StartView.tsx` -- Wire 9-window routing, `window-visibility` -> `data-window-hidden` idle pause, reusable frameless `ShellHostFrame` (8 resize edges, drag/maximize/Always-on-Top/Style Studio/hide), dormant overlay hosts, and Settings -> `Система` hotkey toggles -- Delivers frontend frameless host and live user controls.
- [x] `src/lib/shellHostLogic.test.ts`, `src/lib/theme.test.ts` -- Add comprehensive Vitest coverage for all I/O Matrix rows and regression invariants -- Locks down every Story 1.4 contract.

**Acceptance Criteria:**
- Given `tauri.conf.json` and `capabilities/default.json`, when PrismBar starts, then all 9 pre-warmed windows exist with `resizable: false` and `visible: false`, the 4 existing shell windows keep `AD-1` invariants (`dragDropEnabled: false`, `52px` locked taskbar), `explorer`/`task_manager` have `dragDropEnabled: true` and non-topmost backdrop underlays, `osd` is `WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST`, and `alttab` is excluded from DComp blur.
- Given a visible desktop window (`explorer` or `task_manager`) dragged, resized via any of the 8 borderless edges, maximized, closed via `×`/End-Task, or relocated after its monitor disconnects across `100%–225%` DPI × `TextScaleFactor`, then bounds stay `>= (780, 520) * effective_scale`, snap safely to primary monitor on disconnect, hide instead of destroying/suiciding the shell, and emit `window-visibility(false)` setting `data-window-hidden="true"` to pause animations.
- Given PrismBar's centralized non-blocking `WH_KEYBOARD_LL` router, when pressing lone `Win`, `Win+R`/`Win+D`/`Win+Shift+S`, enabled/disabled `Win+E`/`Win+V`/`Ctrl+Shift+Esc`/`Alt+Tab`, or emergency `Ctrl+Alt+Shift+Esc` / process exit, then lone `Win` toggles Start, unhandled `Win+*` chords reach Windows cleanly, enabled PrismBar 2.0 chords route off-hook over the bounded channel without blocking, and emergency recovery or exit immediately unhooks and releases latched modifiers without stuck keys.

## Implementation Notes

- Registered all 9 pre-warmed transparent borderless windows (`taskbar`, `taskbar-secondary`, `start`, `flyout`, `explorer`, `task_manager`, `alttab`, `osd`, `clipboard`) in `src-tauri/tauri.conf.json` and granted all 7 permissions (including `core:window:allow-start-dragging` and `core:window:allow-set-always-on-top`) in `src-tauri/capabilities/default.json` while keeping strict local CSP (`default-src 'self'`).
- Upgraded `backdrop.rs` with topmost-matched banding (non-topmost underlays for `explorer`/`task_manager`, dynamic `SetTopmost`, `SyncBounds`), explicit `"alttab"` hard exclusion (`AD-12`), and `6px` DComp backdrop insets on `"osd"`/`"clipboard"` matching `.shell-osd-pill` / `.shell-clipboard-card`.
- Implemented multi-monitor `MONITORINFOEXW` enumeration, `dpi * TextScaleFactor` desktop window bounds resolution with primary disconnect fallback, 8-edge borderless DWM-vblank-synced frameless resize (`start_frameless_resize`), own-process desktop allowlisting (`prismbar:explorer`/`prismbar:task_manager`), `CloseRequested -> prevent_close() + hide`, and own-PID termination protection (`AD-9`).
- Built the centralized lock-free non-blocking `WH_KEYBOARD_LL` router (`HOTKEY_ROUTER_MASK: AtomicU32`) with Settings -> `Система` toggles (defaulting `winStart`/`winX` on and Epic 2–4 chords opt-in), strict `[0xE8 DOWN, 0xE8 UP, vk UP]` + `LRESULT(1)` ordering on masked `Alt UP`/`Win UP`, stale-Win physical reconciliation prior to `Win+E`/`Win+V`, and guaranteed latched-modifier release on emergency `Ctrl+Alt+Shift+Esc` or hook teardown (`AD-11` §3).
- Built reusable Architectural Obsidian `ShellHostFrame.tsx` + `shell-host.css` (8 resize hit zones, `46px` draggable title bar, double-click maximize/restore, Always-on-Top toggle, `Студия стиля` handoff trigger) and global `window-visibility` -> `data-window-hidden="true"` CSS animation/transition pause (`AD-9` §5).
- Self-review fix prior to Step 4: aligned `SavedWindowBounds` TypeScript fields in `src/lib/ipc.ts` (`offsetXLogical`, `offsetYLogical`) with `config.rs`'s camelCase serde schema.

## Plan Change Log

- None — implemented directly per approved plan and patched all Step 4 review findings in-scope.

## Review Triage Log

### Pass 1 (`quick` lens — fresh context-free `research` reviewer)

| ID | Verdict | Action | Location | Summary & Patch Applied |
|----|---------|--------|----------|-------------------------|
| F1 | `high` | `patch` | `src-tauri/src/win_shell.rs` | Disabling `winStart` left the Win key dead and `win_event_start_guard_proc` still suppressed native Start. **Patch:** Added `HOTKEY_MASK_ANY_WIN_CHORD` passthrough when all Win chords are off, tagged `[vk DOWN, vk UP]` native Win tap replay (`forward_native_win_tap_vk`) when `winStart` is off while another Win chord is on, and gated `win_event_start_guard_proc` on `HOTKEY_MASK_START_WIN`. |
| F2 | `high` | `patch` | `src-tauri/src/win_shell.rs` | `Alt+Tab` commit and chained `Win UP` called `send_mask_tap()` with `swallow: false` (`CallNextHookEx`), queueing `0xE8` after physical `KEYUP` (`AGENTS.md` ordering violation). **Patch:** Added `masked_keyup_vk` + `build_masked_keyup_inputs` injecting atomic `[0xE8 DOWN, 0xE8 UP, vk UP]` tagged `TESTBAR_INJECTED_EXTRA_INFO` with `swallow: true` (`LRESULT(1)`), and masked `Alt+Tab` session start on `Tab DOWN`. |
| F3 | `high` | `patch` | `src-tauri/src/win_shell.rs` | `reconcile_physical_win_keys` ran after `Win+E`/`Win+V`, letting a UAC-dropped physical `Win UP` hijack normal `'e'`/`'v'` typing. **Patch:** Moved `win_forwarded` physical Win reconciliation ahead of `Win+E`/`Win+V` and added regression test `3b`. |
| F4 | `high` | `patch` | `src-tauri/src/win_shell.rs` | Emergency `Ctrl+Alt+Shift+Esc` cleared state before `LATCHED_MODIFIERS_MASK.store(...)`, wiping latched modifiers prior to teardown `release_latched_modifiers()`; `WM_APP_REINSTALL_KB_HOOK` also skipped resetting `ALTTAB_SESSION_ACTIVE`/`LATCHED_MODIFIERS_MASK`. **Patch:** OR-preserved `pre_latched` + active `Ctrl/Shift/Alt/Win` into `LATCHED_MODIFIERS_MASK` on `EmergencyRestore` and cleared both atomics on hook reinstall, with unit test coverage. |
| F5 | `high` | `patch` | `src-tauri/src/win_shell.rs` | `clear_alttab_session_active()` only cleared the atomic, never syncing into hook-thread TLS `WinKeyStateMachine`. **Patch:** Added `clear_alttab_session()` and synchronized `!ALTTAB_SESSION_ACTIVE` at the top of `dispatch_ll_keyboard_event_routed` with unit test coverage. |
| F6 | `high` | `patch` | `src-tauri/src/coordinator.rs`, `src-tauri/src/macos/app.rs`, `src/lib/ipc.ts` | Three-way `PendingHandoff`/`LockTarget` serde mismatch (`select_file` vs `selectFile` vs `selectItem`; `Path`/`Port` vs `file`/`directory`). **Patch:** Unified all three onto `AD-15` §1 canonical JSON (`LockTarget` `targetKind: "path" | "port"` + `value`, `OpenLocation.selectFile`) and added serde round-trip assertions in `coordinator.rs`. |
| F7 | `high` | `patch` | `src-tauri/src/win_shell.rs`, `src-tauri/src/lib.rs` | Desktop backdrop Z-order stayed stranded on click/focus, minimize/restore desynced underlay visibility, and `get_window_pixel_rect` returned `(-32000, -32000)` when iconic. **Patch:** Synced `backdrop::sync_z_order` on `WM_WINDOWPOSCHANGED` Z-order changes, hid underlay when iconic/invisible, guarded `get_window_pixel_rect` with `!IsIconic`, and synced own-desktop backdrop visibility in `focus_window`. |
| F8 | `medium` | `patch` | `src-tauri/src/lib.rs`, `src-tauri/src/win_shell.rs` | `show_shell_window_internal` hardcoded `false` for `set_desktop_window_visible`'s `always_on_top`, omitted `backdrop::set_topmost` & `force_focus_window`, and taskbar `toggle_window_topmost` / `snap_window` bypassed desktop coordinator/backdrop state. **Patch:** Passed `saved_aot`, called `backdrop::set_topmost` and `force_focus_window`, and routed own-desktop `toggle_window_topmost` and `snap_window` through `apply_desktop_always_on_top` / `apply_desktop_maximize_state`. |
| F9 | `medium` | `patch` | `src-tauri/src/lib.rs`, `src-tauri/src/coordinator.rs` | Disconnecting a monitor while maximized left stale off-screen `restore_rect`. **Patch:** Recomputed safe unmaximized `restore_rect` during `relocate_visible_desktop_windows_on_display_change`, allowed `set_shell_window_maximized` to update `restore_rect` whenever provided, and validated `saved_restore` against live monitors (`rect_intersects_any_monitor`) before restoring. |
| F10 | `medium` | `patch` | `src/styles/shell-host.css`, `src-tauri/src/lib.rs` | `shell-host.css` referenced undefined `--font-sans` and `--border-subtle`, and `"osd"`/`"clipboard"` underlays used `BackdropInsets::ZERO` despite `6px` CSS card insets. **Patch:** Switched `shell-host.css` to canonical `var(--font-ui)` and `var(--border-hairline)`, added `6px * sf` uniform backdrop insets for `"osd"`/`"clipboard"`, and locked token assertions in `shellHostLogic.test.ts`. |
| F11 | `low` | `patch` | `src/components/ShellHostFrame.tsx` | Dragging header of a maximized desktop window still invoked `startDragging()`. **Patch:** Guarded `handleHeaderMouseDown` on `winState.maximized` (with `winState.maximized` in dependency array). |

## Auto Run Result

- **Summary:** Implemented Story 1.4 (`Frameless multi-window shell host & centralized non-blocking global hotkey router`) across all 9 pre-warmed PrismBar 2.0 windows, DComp backdrop banding & `alttab` blur exclusion, multi-monitor + `dpi * TextScaleFactor` desktop geometry persistence with disconnect fallback, 8-edge borderless frameless resize, hidden-window idle suspension, own-process desktop window safety, centralized lock-free non-blocking `WH_KEYBOARD_LL` hotkey routing with Settings -> `Система` toggles, and reusable Architectural Obsidian `ShellHostFrame` + overlay hosts.
- **Files Changed:**
  - `src-tauri/tauri.conf.json` — Declared all 9 pre-warmed PrismBar 2.0 windows preserving `AD-1`/`AD-9` invariants.
  - `src-tauri/capabilities/default.json` — Granted all 7 capabilities across all 9 window labels.
  - `src-tauri/src/config.rs` — Added `SavedWindowBounds`, `HotkeySettings`, atomic mutators, and unit tests.
  - `src-tauri/src/coordinator.rs` — Added frameless resize math, multi-monitor/DPI bounds resolver, managed window lifecycle/idle-suspension state, canonical `AD-15` `PendingHandoff`/`LockTarget`, and unit tests.
  - `src-tauri/src/backdrop.rs` — Added topmost-matched underlay banding, `SyncBounds`, `SetTopmost`, `"alttab"` blur exclusion, and live Win11 STA test.
  - `src-tauri/src/win_shell.rs` — Added `MONITORINFOEXW` enumeration, desktop/OSD styling & `WM_WINDOWPOSCHANGED` subclassing, centralized lock-free `WH_KEYBOARD_LL` hotkey router with atomic masked keyups & latched-modifier release, and unit tests.
  - `src-tauri/src/windows_tracker.rs` — Added own-process desktop window allowlist (`prismbar:explorer`/`prismbar:task_manager`), own-PID kill protection, and unit tests.
  - `src-tauri/src/lib.rs` — Wired all 5 new pre-warmed windows, 8 shell-host IPC commands, safe own-window close/focus/snap/topmost/End-Task routing, display-change relocation, `window-visibility` idle emissions, and integration tests.
  - `src-tauri/src/macos/app.rs` — Added macOS parity stubs & aligned `AD-15` `PendingHandoff`/`LockTarget`.
  - `src/lib/ipc.ts` — Added typed shell-host, hotkey, and `AD-15` handoff types & IPC wrappers.
  - `src/lib/shellHostLogic.ts` — Pure borderless hit-zone classification (`6px`/`10px`), view resolution, idle-hidden defaults, and hotkey helpers.
  - `src/components/ShellHostFrame.tsx` & `src/styles/shell-host.css` — Reusable Architectural Obsidian frameless desktop window chrome and overlay hosts (`alttab`, `osd`, `clipboard`).
  - `src/main.tsx` & `src/styles/themes.css` — Wired 8-view routing and global `window-visibility` -> `data-window-hidden="true"` animation/transition pause.
  - `src/components/start/StartSettingsOverlay.tsx` & `src/components/StartView.tsx` — Added «Горячие клавиши PrismBar 2.0» toggles in Settings -> `Система`.
  - `src/lib/shellHostLogic.test.ts` — Added Vitest coverage for all Story 1.4 frontend & manifest/CSS invariants.
- **Review Findings Breakdown:** 11 findings reported (`7 high`, `3 medium`, `1 low`), **11 patched**, **0 deferred**, **0 rejected**.
- **Follow-up Review Recommendation:** `true` (patched counts by verdict: `7 high`, `3 medium`, `1 low` on first pass). Specific unverified risk: live interactive multi-monitor Win11 desktop testing of physical `WH_KEYBOARD_LL` chord timing (`Alt+Tab` commit/cancel, `Win` native tap replay when `winStart` is disabled, UAC-dropped Win recovery) and desktop DComp underlay Z-order tracking across minimize/restore/snap transitions cannot be exercised by headless unit tests alone; verify during Epic 1 Story 1.5 sweep / packaged `.exe` smoke test.
- **Verification Performed:**
  - `pnpm build`: PASSED (`tsc` + Vite production bundle, exit 0).
  - `pnpm test`: PASSED (`13/13` suites, `168/168` tests, exit 0).
  - `cargo test --manifest-path src-tauri/Cargo.toml`: PASSED (`266/266` passed, 2 pre-existing live hardware diagnostics ignored, 0 errors, 0 new warnings).
  - Live browser visual verification (`vite preview` serving production `dist/` in Chromium): verified `explorer` (`1180x760`), `task_manager` (`1180x760`), `alttab` (`920x380`), `osd` (`280x80`), `clipboard` (`396x520`), `taskbar` (`1280x80`, locked `52px`), and `start` (`1188x728`, Settings -> `Система` hotkeys section) — confirmed Architectural Obsidian `#0e0e11`/`#121216`, all 3 bundled WOFF2 fonts (`Unbounded`, `Manrope`, `JetBrains Mono`), 0 external requests, 8 resize handles (`6px`/`10px`), `data-window-hidden="true"` pausing animations/transitions, `alttab` zero blur, `osd` `pointer-events: none`, 0 emoji, and 0 overflow.
- **Residual Risks:** Interactive physical keyboard hook timing (`SendInput` replay when `winStart` is toggled off mid-session) and real multi-monitor hot-unplug DComp Z-order behavior should be smoke-tested on a packaged `prismbar.exe` at Epic 1 closeout.

## Design Notes

- **Lock-Free Hook Configuration (`HOTKEY_ROUTER_MASK: AtomicU32`):** Updating Settings -> `Система` hotkeys persists atomically in `config.json` (`AD-4`) and updates `HOTKEY_ROUTER_MASK` with `Ordering::Release`, so `WH_KEYBOARD_LL` reads enabled chords in a single relaxed/acquire atomic load with zero lock contention.
- **Monitor-Relative Logical Bounds Persistence:** `SavedWindowBounds` stores `{ monitorId, offsetXLogical, offsetYLogical, widthLogical, heightLogical, maximized, alwaysOnTop }` relative to the owning monitor's work area (`MONITORINFOEXW::szDevice`), avoiding mixed-DPI virtual coordinate skew when switching between 100% and 150%+ displays or scaling Windows `TextScaleFactor`.
- **Clean Latched-Modifier Release:** Both `WinKeyStateMachine` and `WH_KEYBOARD_LL` track latched Win/Alt/Ctrl/Shift interception state into an `AtomicU8` (`LATCHED_MODIFIERS_MASK`); on emergency `Ctrl+Alt+Shift+Esc` or hook teardown, after unhooking `WH_KEYBOARD_LL`, `release_latched_modifiers()` injects tagged `KEYEVENTF_KEYUP` events (preceded by `0xE8` if Win was latched) so Windows never inherits stuck modifiers.

## Verification

**Commands:**
- `pnpm build` -- expected: clean `tsc` + Vite production bundle, exit 0.
- `pnpm test` -- expected: all Vitest suites (including `shellHostLogic.test.ts` and updated `theme.test.ts`) pass with 0 failures/skips.
- `cargo test --manifest-path src-tauri/Cargo.toml` -- expected: all Rust tests (including 9-window manifest/capability invariants, multi-monitor disconnect fallback, `DPI * TextScaleFactor` resize/bounds clamping, topmost/non-topmost backdrop banding + `alttab` exclusion, own-process desktop window safety, centralized hotkey router, modifier release, and saturated-channel non-blocking test) pass with 0 errors and 0 new warnings.

**Manual checks (if no CLI):**
- Live browser preview (`vite preview` serving production `dist/` via `preview_open`, `preview_snapshot`, `preview_act`, `preview_evaluate`) inspecting `/?view=explorer`, `/?view=task_manager`, `/?view=alttab`, `/?view=osd`, `/?view=clipboard`, and `/?view=start` (Settings -> `Система` hotkeys section) to verify Architectural Obsidian surfaces, 8 borderless resize hit zones (`6px` edges / `10px` corners), `data-window-hidden="true"` animation pause, locked `52px` taskbar (`/?view=taskbar`), custom `6px` dark scrollbars, bundled local fonts, zero emoji/slop, and zero console/overflow errors.
