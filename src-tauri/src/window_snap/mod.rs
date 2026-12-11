//! Module A — Window Snap («Привязка окон»): ground-up Rust implementation.
//!
//! File ownership after W0:
//! - `geometry.rs`, `identity.rs`, `presets.rs`, `ini_import.rs`: Wave-1 `snap-core` (A2)
//! - `mod.rs`, `engine.rs`, `platform.rs`, `overlay.rs`, `recovery.rs`: Wave-2 `snap-engine` (B1)

pub mod engine;
pub mod geometry;
pub mod identity;
pub mod ini_import;
pub mod overlay;
pub mod platform;
pub mod presets;
pub mod recovery;

use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[cfg(target_os = "windows")]
use std::cell::{Cell, RefCell};
#[cfg(target_os = "windows")]
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::SystemInformation::GetTickCount64;
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{
    CancelWaitableTimer, CreateWaitableTimerExW, GetCurrentThreadId, SetWaitableTimer,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetForegroundWindow, KillTimer, MsgWaitForMultipleObjectsEx, PeekMessageW,
    PostMessageW, PostThreadMessageW, SetTimer, TranslateMessage, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE,
    QS_ALLINPUT, WINEVENT_OUTOFCONTEXT, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_QUIT,
    WM_SETTINGCHANGE, WM_TIMER, WM_WTSSESSION_CHANGE,
};

use crate::elevated_snap::SnapHelperClient;
#[cfg(target_os = "windows")]
use crate::native_gfx::overlay_window::ToolsMsgWindow;
#[cfg(target_os = "windows")]
use crate::native_gfx::theme_bridge::{self, WM_APP_THEME};
#[cfg(target_os = "windows")]
use crate::native_input::{NativeInputEvent, NativeInputKind, WM_NATIVE_INPUT};
use crate::native_input::{
    set_overlay_active_bit, OVERLAY_BIT_SNAP, SNAP_MODE, SNAP_MODE_OFF, SNAP_SINK,
};
use crate::tools_config::{
    LastWindowSummary, SnapPreset, WindowSnapServiceState, WindowSnapSettings, WindowSnapStatus,
};

#[cfg(target_os = "windows")]
use self::engine::{
    SnapEngine, SnapEngineState, SAFETY_TIMER_INTERVAL_MS, VERIFY_INTERVAL_MS,
};
#[cfg(target_os = "windows")]
use self::platform::{HelperCompletion, Win32SnapPlatform, WM_APP_HELPER_RESULT};
pub use self::platform::{
    LearnSizeCallback, NoticeCallback, OwnDesktopBoundsCallback, PresetSavedCallback,
};

#[cfg(target_os = "windows")]
const WM_APP_MOVESIZESTART: u32 = 0x8000 + 0x250;
#[cfg(target_os = "windows")]
const WM_APP_MOVESIZEEND: u32 = 0x8000 + 0x251;
#[cfg(target_os = "windows")]
const WM_APP_FOREGROUND: u32 = 0x8000 + 0x252;
#[cfg(target_os = "windows")]
const WM_APP_CMD: u32 = 0x8000 + 0x254;

#[cfg(target_os = "windows")]
const TIMER_SAFETY_ID: usize = 10;
#[cfg(target_os = "windows")]
const TIMER_APPLY_ID: usize = 12;
#[cfg(target_os = "windows")]
const TIMER_VERIFY_ID: usize = 13;
#[cfg(target_os = "windows")]
const TIMER_IDLE_TRIM_ID: usize = 14;
#[cfg(target_os = "windows")]
const IDLE_TRIM_POLL_MS: u32 = 60_000;
#[cfg(target_os = "windows")]
const WTS_SESSION_LOCK_EVENT: usize = 0x7;

const CMD_REPLY_TIMEOUT: Duration = Duration::from_millis(1_500);
const STARTUP_HANDSHAKE_TIMEOUT: Duration = Duration::from_millis(1_000);

enum SnapCommand {
    Reconfigure {
        cfg: WindowSnapSettings,
        standalone_conflict: bool,
    },
    SetConflict(bool),
    UpdateRuntime {
        helper: Option<SnapHelperClient>,
        on_own_bounds: Option<OwnDesktopBoundsCallback>,
        on_learn: Option<LearnSizeCallback>,
        on_preset_saved: Option<PresetSavedCallback>,
        on_notice: Option<NoticeCallback>,
    },
    EmergencyDismiss,
    SavePresetForLast {
        reply: mpsc::SyncSender<Result<(String, SnapPreset), String>>,
    },
    SavePresetForHwnd {
        hwnd: isize,
        reply: mpsc::SyncSender<Result<(String, SnapPreset), String>>,
    },
    CenterLast {
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    UndoLast {
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    ExcludeLast {
        reply: mpsc::SyncSender<Result<(String, String), String>>,
    },
    ResetLearned,
    Stop,
}

#[derive(Debug, Clone, Default)]
struct SnapLiveSnapshot {
    service_state: WindowSnapServiceState,
    last_window: Option<LastWindowSummary>,
    can_undo: bool,
    error: Option<String>,
}

struct RunningThread {
    cmd_tx: mpsc::Sender<SnapCommand>,
    sink_hwnd: isize,
    thread_id: Arc<AtomicU32>,
    cancel_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl RunningThread {
    fn is_alive(&self) -> bool {
        self.join.as_ref().is_none_or(|h| !h.is_finished())
    }

    fn send(&self, cmd: SnapCommand) -> bool {
        if self.cmd_tx.send(cmd).is_err() {
            return false;
        }
        #[cfg(target_os = "windows")]
        if self.sink_hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(self.sink_hwnd as *mut c_void),
                    WM_APP_CMD,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        true
    }

    fn stop_and_join(mut self) {
        self.cancel_flag.store(true, Ordering::Release);
        let _ = self.send(SnapCommand::Stop);
        #[cfg(target_os = "windows")]
        {
            let tid = self.thread_id.load(Ordering::Acquire);
            if tid != 0 {
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Default)]
struct ServiceRuntimeHooks {
    helper: Option<SnapHelperClient>,
    on_own_bounds: Option<OwnDesktopBoundsCallback>,
    on_learn: Option<LearnSizeCallback>,
    on_preset_saved: Option<PresetSavedCallback>,
    on_notice: Option<NoticeCallback>,
    standalone_conflict: bool,
    last_cfg: WindowSnapSettings,
}

struct ServiceController {
    running: Option<RunningThread>,
    hooks: ServiceRuntimeHooks,
    live: Arc<Mutex<SnapLiveSnapshot>>,
}

impl Default for ServiceController {
    fn default() -> Self {
        Self {
            running: None,
            hooks: ServiceRuntimeHooks::default(),
            live: Arc::new(Mutex::new(SnapLiveSnapshot::default())),
        }
    }
}

static CONTROLLER: OnceLock<Mutex<ServiceController>> = OnceLock::new();
static JOURNAL_RECOVERED_ONCE: AtomicBool = AtomicBool::new(false);

fn controller() -> &'static Mutex<ServiceController> {
    CONTROLLER.get_or_init(|| Mutex::new(ServiceController::default()))
}

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(target_os = "windows")]
fn tick_ms() -> u64 {
    unsafe { GetTickCount64() }
}

/// Service facade managing the `prismbar-snap` thread lifecycle, WinEvents, DirectComposition
/// overlay, Elevated Helper routing, and quick actions (Blueprint §2.1, §2.7).
pub struct WindowSnapService;

impl WindowSnapService {
    /// Attaches the Elevated Helper client used for High-IL target windows (`AD-11`).
    pub fn set_helper_client(helper: Option<SnapHelperClient>) {
        let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        ctrl.hooks.helper = helper;
        Self::push_runtime_hooks_locked(&ctrl);
    }

    /// Attaches a main-thread callback routing snapped bounds for own PrismBar desktop windows
    /// (`explorer*`, `task_manager`, `screenshot_editor`) to `crate::apply_external_desktop_bounds`.
    pub fn set_own_desktop_bounds_callback(cb: Option<OwnDesktopBoundsCallback>) {
        let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        ctrl.hooks.on_own_bounds = cb;
        Self::push_runtime_hooks_locked(&ctrl);
    }

    /// Convenience helper binding a live `tauri::AppHandle` so own PrismBar desktop windows
    /// route cleanly through `crate::apply_external_desktop_bounds` on the main thread.
    #[cfg(not(test))]
    pub fn set_app_handle(app_handle: Option<tauri::AppHandle>) {
        let cb = app_handle.map(platform::own_desktop_bounds_from_app);
        Self::set_own_desktop_bounds_callback(cb);
    }

    /// Registers a callback invoked whenever a landscape window size is learned after verified snap.
    pub fn set_on_learn_callback(cb: Option<LearnSizeCallback>) {
        let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        ctrl.hooks.on_learn = cb;
        Self::push_runtime_hooks_locked(&ctrl);
    }

    /// Registers a callback invoked whenever the user saves/updates a per-app preset directly
    /// from the Window Snap Preview HUD pill or `S` hotkey.
    pub fn set_on_preset_saved_callback(cb: Option<PresetSavedCallback>) {
        let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        ctrl.hooks.on_preset_saved = cb;
        Self::push_runtime_hooks_locked(&ctrl);
    }

    /// Registers an optional callback for user-facing diagnostic notices.
    pub fn set_on_notice_callback(cb: Option<NoticeCallback>) {
        let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        ctrl.hooks.on_notice = cb;
        Self::push_runtime_hooks_locked(&ctrl);
    }

    /// Updates standalone WinDropper conflict state (`Conflict` disarms Window Snap immediately).
    pub fn set_standalone_conflict(conflict: bool) {
        let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        ctrl.hooks.standalone_conflict = conflict;
        if let Some(ref run) = ctrl.running {
            let _ = run.send(SnapCommand::SetConflict(conflict));
        } else {
            let mut live = ctrl.live.lock().unwrap_or_else(|e| e.into_inner());
            live.service_state = if !ctrl.hooks.last_cfg.enabled {
                WindowSnapServiceState::Disabled
            } else if conflict {
                WindowSnapServiceState::Conflict
            } else {
                WindowSnapServiceState::Active
            };
        }
    }

    /// Starts Window Snap using previously attached runtime hooks (W0 compatible entrypoint).
    /// When `cfg.enabled == false`: spawns ZERO threads, ZERO GPU leases, and ZERO WinEvents.
    pub fn start(cfg: &WindowSnapSettings) {
        let conflict = {
            let ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
            ctrl.hooks.standalone_conflict
        };
        Self::apply_config(cfg, conflict);
    }

    /// Full W3 startup entrypoint attaching Helper, standalone conflict state, learn callback,
    /// and optional own-desktop-bounds callback atomically before starting `prismbar-snap`.
    /// When `cfg.enabled == false`: spawns ZERO threads, ZERO GPU leases, and ZERO WinEvents.
    pub fn start_with_runtime(
        cfg: &WindowSnapSettings,
        helper_client: Option<SnapHelperClient>,
        standalone_conflict: bool,
        on_learn_callback: Option<LearnSizeCallback>,
        on_own_bounds: Option<OwnDesktopBoundsCallback>,
    ) {
        {
            let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
            ctrl.hooks.helper = helper_client;
            ctrl.hooks.standalone_conflict = standalone_conflict;
            ctrl.hooks.on_learn = on_learn_callback;
            ctrl.hooks.on_own_bounds = on_own_bounds;
        }
        Self::apply_config(cfg, standalone_conflict);
    }

    /// Reconfigures settings dynamically (starts `prismbar-snap` if transitioning OFF -> ON,
    /// stops cleanly if transitioning ON -> OFF).
    pub fn reconfigure(cfg: &WindowSnapSettings) {
        let conflict = {
            let ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
            ctrl.hooks.standalone_conflict
        };
        Self::apply_config(cfg, conflict);
    }

    /// Reconfigures settings together with refreshed standalone conflict detection.
    pub fn reconfigure_with_conflict(cfg: &WindowSnapSettings, standalone_conflict: bool) {
        {
            let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
            ctrl.hooks.standalone_conflict = standalone_conflict;
        }
        Self::apply_config(cfg, standalone_conflict);
    }

    /// Stops `prismbar-snap`, disarms medium & helper hooks, restores all squared corners,
    /// releases GPU leases, and joins the thread cleanly (`<= 200ms`).
    pub fn stop() {
        SNAP_MODE.store(SNAP_MODE_OFF, Ordering::Release);
        set_overlay_active_bit(OVERLAY_BIT_SNAP, false);

        let (running, helper_for_fallback) = {
            let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
            ctrl.hooks.last_cfg.enabled = false;
            {
                let mut live = ctrl.live.lock().unwrap_or_else(|e| e.into_inner());
                live.service_state = WindowSnapServiceState::Disabled;
                live.can_undo = false;
                live.last_window = None;
                live.error = None;
            }
            (ctrl.running.take(), ctrl.hooks.helper.clone())
        };

        if let Some(run) = running {
            run.stop_and_join();
        } else if let Some(helper) = helper_for_fallback {
            if helper.is_ready() {
                helper.sync_elevated_snap_mode(SNAP_MODE_OFF);
            }
        }

        SNAP_SINK.store(0, Ordering::Release);
        SNAP_MODE.store(SNAP_MODE_OFF, Ordering::Release);
        set_overlay_active_bit(OVERLAY_BIT_SNAP, false);
    }

    /// Returns `true` when the dedicated `prismbar-snap` thread is currently running.
    pub fn is_running() -> bool {
        let ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        ctrl.running.as_ref().is_some_and(RunningThread::is_alive)
    }

    /// Returns current Window Snap runtime status for Settings UI.
    pub fn status(cfg: &WindowSnapSettings, helper_ready: bool) -> WindowSnapStatus {
        let ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        let live = ctrl.live.lock().unwrap_or_else(|e| e.into_inner());
        let running_alive = ctrl.running.as_ref().is_some_and(RunningThread::is_alive);

        let state = if !cfg.enabled {
            WindowSnapServiceState::Disabled
        } else if ctrl.hooks.standalone_conflict {
            WindowSnapServiceState::Conflict
        } else if live.error.is_some() {
            WindowSnapServiceState::Error
        } else if running_alive {
            live.service_state
        } else {
            WindowSnapServiceState::Active
        };

        let mut st = WindowSnapStatus::default();
        st.enabled = cfg.enabled;
        st.helper_ready = helper_ready;
        st.state = state;
        st.last_window = live.last_window.clone();
        st.can_undo = live.can_undo;
        st.error = live.error.clone();
        st
    }

    /// Returns a summary of the last tracked eligible foreground window (ignoring PrismBar chrome).
    pub fn last_window() -> Option<LastWindowSummary> {
        let ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        let live = ctrl.live.lock().unwrap_or_else(|e| e.into_inner());
        live.last_window.clone()
    }

    /// Returns `true` when at least one undo entry is available.
    pub fn can_undo() -> bool {
        let ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        let live = ctrl.live.lock().unwrap_or_else(|e| e.into_inner());
        live.can_undo
    }

    /// Saves the current frame & position of the last tracked eligible window as a per-app preset.
    pub fn save_preset_for_last_window() -> Result<(String, SnapPreset), String> {
        let (tx, rx) = mpsc::sync_channel(1);
        if !Self::dispatch_command(SnapCommand::SavePresetForLast { reply: tx }) {
            return Err("Привязка окон выключена".to_string());
        }
        rx.recv_timeout(CMD_REPLY_TIMEOUT)
            .map_err(|_| "Превышено время ожидания ответа службы привязки окон".to_string())?
    }

    /// Saves the current frame & position of an explicit `hwnd` as a per-app preset
    /// (used by taskbar context menu actions in W3).
    pub fn save_preset_for_hwnd(hwnd: isize) -> Result<(String, SnapPreset), String> {
        let (tx, rx) = mpsc::sync_channel(1);
        if !Self::dispatch_command(SnapCommand::SavePresetForHwnd { hwnd, reply: tx }) {
            return Err("Привязка окон выключена".to_string());
        }
        rx.recv_timeout(CMD_REPLY_TIMEOUT)
            .map_err(|_| "Превышено время ожидания ответа службы привязки окон".to_string())?
    }

    /// Undoes the last verified placement from the 12-item identity-checked undo stack.
    pub fn undo_last() -> Result<(), String> {
        let (tx, rx) = mpsc::sync_channel(1);
        if !Self::dispatch_command(SnapCommand::UndoLast { reply: tx }) {
            return Err("Нет действия размещения для отмены".to_string());
        }
        rx.recv_timeout(CMD_REPLY_TIMEOUT)
            .map_err(|_| "Превышено время ожидания ответа службы привязки окон".to_string())?
    }

    /// Places the last tracked eligible window at the center (or its saved preset) on its monitor.
    pub fn center_last_window() -> Result<(), String> {
        let (tx, rx) = mpsc::sync_channel(1);
        if !Self::dispatch_command(SnapCommand::CenterLast { reply: tx }) {
            return Err("Привязка окон выключена".to_string());
        }
        rx.recv_timeout(CMD_REPLY_TIMEOUT)
            .map_err(|_| "Превышено время ожидания ответа службы привязки окон".to_string())?
    }

    /// Excludes the last tracked eligible window and returns `(canonical_key, display_name)`.
    pub fn exclude_last_window() -> Result<(String, String), String> {
        let (tx, rx) = mpsc::sync_channel(1);
        if !Self::dispatch_command(SnapCommand::ExcludeLast { reply: tx }) {
            return Err("Привязка окон выключена".to_string());
        }
        rx.recv_timeout(CMD_REPLY_TIMEOUT)
            .map_err(|_| "Превышено время ожидания ответа службы привязки окон".to_string())?
    }

    /// Clears learned per-app sizes in the live engine.
    pub fn reset_learned() {
        let _ = Self::dispatch_command(SnapCommand::ResetLearned);
    }

    /// Immediately disarms active hooks, hides preview overlay, and cancels active drag/placement.
    pub fn emergency_dismiss() {
        SNAP_MODE.store(SNAP_MODE_OFF, Ordering::Release);
        set_overlay_active_bit(OVERLAY_BIT_SNAP, false);
        let _ = Self::dispatch_command(SnapCommand::EmergencyDismiss);
    }

    fn dispatch_command(cmd: SnapCommand) -> bool {
        let ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
        let Some(ref run) = ctrl.running else {
            return false;
        };
        if !run.is_alive() {
            return false;
        }
        run.send(cmd)
    }

    fn push_runtime_hooks_locked(ctrl: &ServiceController) {
        if let Some(ref run) = ctrl.running {
            if run.is_alive() {
                let _ = run.send(SnapCommand::UpdateRuntime {
                    helper: ctrl.hooks.helper.clone(),
                    on_own_bounds: ctrl.hooks.on_own_bounds.clone(),
                    on_learn: ctrl.hooks.on_learn.clone(),
                    on_preset_saved: ctrl.hooks.on_preset_saved.clone(),
                    on_notice: ctrl.hooks.on_notice.clone(),
                });
            }
        }
    }

    /// Applies configuration without EVER holding `controller()` mutex across `handle.join()`
    /// or startup handshakes (`H3`, `M3`, `L10`), and automatically respawns `prismbar-snap`
    /// if a previous thread exited unexpectedly (`M3`).
    fn apply_config(cfg: &WindowSnapSettings, standalone_conflict: bool) {
        let mut norm = cfg.clone();
        norm.normalize();

        // Idempotent startup recovery of any corners left squared by an earlier crash.
        if !JOURNAL_RECOVERED_ONCE.swap(true, Ordering::AcqRel) {
            recovery::restore_from_journal();
        }

        let dead_or_stopped_run: Option<RunningThread>;
        let spawn_snapshot;

        {
            let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
            ctrl.hooks.last_cfg = norm.clone();
            ctrl.hooks.standalone_conflict = standalone_conflict;

            if !norm.enabled {
                // Zero threads, zero leases, zero WinEvents when disabled.
                SNAP_MODE.store(SNAP_MODE_OFF, Ordering::Release);
                set_overlay_active_bit(OVERLAY_BIT_SNAP, false);
                dead_or_stopped_run = ctrl.running.take();
                {
                    let mut live = ctrl.live.lock().unwrap_or_else(|e| e.into_inner());
                    live.service_state = WindowSnapServiceState::Disabled;
                    live.can_undo = false;
                    live.last_window = None;
                    live.error = None;
                }
                drop(ctrl);
                if let Some(run) = dead_or_stopped_run {
                    run.stop_and_join();
                }
                return;
            }

            if let Some(ref run) = ctrl.running {
                if run.is_alive()
                    && run.send(SnapCommand::Reconfigure {
                        cfg: norm.clone(),
                        standalone_conflict,
                    })
                {
                    return;
                }
            }
            // Previous thread finished/panicked or channel disconnected -> take and reap outside lock (`M3`).
            dead_or_stopped_run = ctrl.running.take();
            spawn_snapshot = (
                ctrl.hooks.helper.clone(),
                ctrl.hooks.on_own_bounds.clone(),
                ctrl.hooks.on_learn.clone(),
                ctrl.hooks.on_preset_saved.clone(),
                ctrl.hooks.on_notice.clone(),
                Arc::clone(&ctrl.live),
            );
        }

        if let Some(dead) = dead_or_stopped_run {
            dead.stop_and_join();
        }

        #[cfg(target_os = "windows")]
        {
            let (helper, on_own_bounds, on_learn, on_preset_saved, on_notice, live) =
                spawn_snapshot;
            Self::spawn_snap_thread(
                norm,
                standalone_conflict,
                helper,
                on_own_bounds,
                on_learn,
                on_preset_saved,
                on_notice,
                live,
            );
        }
        #[cfg(not(target_os = "windows"))]
        {
            let (_, _, _, _, _, live) = spawn_snapshot;
            let mut live_guard = live.lock().unwrap_or_else(|e| e.into_inner());
            live_guard.service_state = if standalone_conflict {
                WindowSnapServiceState::Conflict
            } else {
                WindowSnapServiceState::Active
            };
        }
    }

    #[cfg(target_os = "windows")]
    #[allow(clippy::too_many_arguments)]
    fn spawn_snap_thread(
        cfg: WindowSnapSettings,
        standalone_conflict: bool,
        helper: Option<SnapHelperClient>,
        on_own_bounds: Option<OwnDesktopBoundsCallback>,
        on_learn: Option<LearnSizeCallback>,
        on_preset_saved: Option<PresetSavedCallback>,
        on_notice: Option<NoticeCallback>,
        live: Arc<Mutex<SnapLiveSnapshot>>,
    ) {
        let (cmd_tx, cmd_rx) = mpsc::channel::<SnapCommand>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<isize, String>>(1);
        let thread_id = Arc::new(AtomicU32::new(0));
        let cancel_flag = Arc::new(AtomicBool::new(false));

        let tid_for_thread = Arc::clone(&thread_id);
        let cancel_for_thread = Arc::clone(&cancel_flag);
        let live_for_thread = Arc::clone(&live);

        match thread::Builder::new()
            .name("prismbar-snap".to_string())
            .spawn(move || {
                run_snap_thread(
                    cfg,
                    standalone_conflict,
                    helper,
                    on_own_bounds,
                    on_learn,
                    on_preset_saved,
                    on_notice,
                    cmd_rx,
                    ready_tx,
                    live_for_thread,
                    tid_for_thread,
                    cancel_for_thread,
                );
            }) {
            Ok(join) => match ready_rx.recv_timeout(STARTUP_HANDSHAKE_TIMEOUT) {
                Ok(Ok(sink_hwnd)) => {
                    let new_run = RunningThread {
                        cmd_tx,
                        sink_hwnd,
                        thread_id,
                        cancel_flag,
                        join: Some(join),
                    };
                    let orphan = {
                        let mut ctrl = controller().lock().unwrap_or_else(|e| e.into_inner());
                        if !ctrl.hooks.last_cfg.enabled || ctrl.running.is_some() {
                            Some(new_run)
                        } else {
                            ctrl.running = Some(new_run);
                            let mut lg = ctrl.live.lock().unwrap_or_else(|e| e.into_inner());
                            lg.error = None;
                            lg.service_state = if ctrl.hooks.standalone_conflict {
                                WindowSnapServiceState::Conflict
                            } else {
                                WindowSnapServiceState::Active
                            };
                            None
                        }
                    };
                    if let Some(run) = orphan {
                        run.stop_and_join();
                    }
                }
                Ok(Err(err)) => {
                    cancel_flag.store(true, Ordering::Release);
                    let _ = join.join();
                    let mut lg = live.lock().unwrap_or_else(|e| e.into_inner());
                    lg.service_state = WindowSnapServiceState::Error;
                    lg.error = Some(err);
                }
                Err(_) => {
                    // Signal cancellation + wake message queue BEFORE joining (`H3`) so startup
                    // timeout can never hang indefinitely.
                    cancel_flag.store(true, Ordering::Release);
                    let _ = cmd_tx.send(SnapCommand::Stop);
                    let sink = SNAP_SINK.load(Ordering::Acquire);
                    if sink != 0 {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(sink as *mut c_void),
                                WM_APP_CMD,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                    let tid = thread_id.load(Ordering::Acquire);
                    if tid != 0 {
                        unsafe {
                            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                        }
                    }
                    let _ = join.join();
                    let mut lg = live.lock().unwrap_or_else(|e| e.into_inner());
                    lg.service_state = WindowSnapServiceState::Error;
                    lg.error = Some("Таймаут запуска потока привязки окон".to_string());
                }
            },
            Err(err) => {
                let mut lg = live.lock().unwrap_or_else(|e| e.into_inner());
                lg.service_state = WindowSnapServiceState::Error;
                lg.error = Some(format!("Не удалось запустить поток prismbar-snap: {err}"));
            }
        }
    }
}

// ======================= DEDICATED `prismbar-snap` THREAD (WIN32) =======================

#[cfg(target_os = "windows")]
thread_local! {
    static SNAP_THREAD_SINK: Cell<isize> = const { Cell::new(0) };
    static PENDING_REENTRANT_MSGS: RefCell<Vec<(u32, usize, isize)>> = const { RefCell::new(Vec::new()) };
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn snap_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    let sink = SNAP_THREAD_SINK.with(Cell::get);
    if sink == 0 || hwnd.0.is_null() {
        return;
    }
    let msg = match event {
        EVENT_SYSTEM_MOVESIZESTART => WM_APP_MOVESIZESTART,
        EVENT_SYSTEM_MOVESIZEEND => WM_APP_MOVESIZEEND,
        EVENT_SYSTEM_FOREGROUND => WM_APP_FOREGROUND,
        _ => return,
    };
    let _ = PostMessageW(
        HWND(sink as *mut c_void),
        msg,
        WPARAM(hwnd.0 as usize),
        LPARAM(0),
    );
}

#[cfg(target_os = "windows")]
struct SnapThreadRuntime {
    msg_hwnd: HWND,
    engine: SnapEngine<Win32SnapPlatform>,
    cmd_rx: mpsc::Receiver<SnapCommand>,
    live: Arc<Mutex<SnapLiveSnapshot>>,
    frame_timer: Option<HANDLE>,
    frame_timer_armed: bool,
    safety_timer_armed: bool,
    verify_timer_armed: bool,
    idle_trim_timer_armed: bool,
    stop_requested: bool,
}

#[cfg(target_os = "windows")]
impl SnapThreadRuntime {
    fn sync_timers_and_live(&mut self) {
        // 1. High-resolution waitable frame timer during Preview.
        if let Some(hz) = self.engine.needs_frame_timer_hz() {
            if !self.frame_timer_armed {
                self.arm_frame_timer_once(hz);
            }
        } else if self.frame_timer_armed {
            self.cancel_frame_timer();
        }

        // 2. 250ms safety timer while Armed / Preview / async elevated query in flight.
        let want_safety = self.engine.needs_safety_timer();
        if want_safety && !self.safety_timer_armed {
            unsafe {
                let _ = SetTimer(self.msg_hwnd, TIMER_SAFETY_ID, SAFETY_TIMER_INTERVAL_MS as u32, None);
            }
            self.safety_timer_armed = true;
        } else if !want_safety && self.safety_timer_armed {
            unsafe {
                let _ = KillTimer(self.msg_hwnd, TIMER_SAFETY_ID);
            }
            self.safety_timer_armed = false;
        }

        // 3. One-shot Placing settle/restore timer.
        if let Some(delay_ms) = self.engine.take_apply_timer_request() {
            unsafe {
                let _ = SetTimer(self.msg_hwnd, TIMER_APPLY_ID, delay_ms.max(10) as u32, None);
            }
        }

        // 4. 35ms verification polling timer during Placing::Verifying.
        let want_verify = self.engine.needs_verify_timer();
        if want_verify && !self.verify_timer_armed {
            unsafe {
                let _ = SetTimer(self.msg_hwnd, TIMER_VERIFY_ID, VERIFY_INTERVAL_MS as u32, None);
            }
            self.verify_timer_armed = true;
        } else if !want_verify && self.verify_timer_armed {
            unsafe {
                let _ = KillTimer(self.msg_hwnd, TIMER_VERIFY_ID);
            }
            self.verify_timer_armed = false;
        }

        // 5. 15-min idle GPU lease trim checker (armed ONLY while a GPU lease is held in Idle).
        let want_idle_trim = self.engine.state() == SnapEngineState::Idle
            && self.engine.platform.has_active_gpu_lease();
        if want_idle_trim && !self.idle_trim_timer_armed {
            unsafe {
                let _ = SetTimer(self.msg_hwnd, TIMER_IDLE_TRIM_ID, IDLE_TRIM_POLL_MS, None);
            }
            self.idle_trim_timer_armed = true;
        } else if !want_idle_trim && self.idle_trim_timer_armed {
            unsafe {
                let _ = KillTimer(self.msg_hwnd, TIMER_IDLE_TRIM_ID);
            }
            self.idle_trim_timer_armed = false;
        }

        // 6. Publish lock-free-friendly live snapshot for UI status queries.
        let next_state = match self.engine.state() {
            SnapEngineState::Disabled => WindowSnapServiceState::Disabled,
            SnapEngineState::Conflict => WindowSnapServiceState::Conflict,
            SnapEngineState::Idle
            | SnapEngineState::Armed
            | SnapEngineState::Preview
            | SnapEngineState::Placing => WindowSnapServiceState::Active,
        };
        let next_last = self.engine.last_window_summary();
        let next_undo = self.engine.can_undo();

        if let Ok(mut guard) = self.live.lock() {
            guard.service_state = next_state;
            guard.last_window = next_last;
            guard.can_undo = next_undo;
        }
    }

    fn arm_frame_timer_once(&mut self, refresh_hz: f32) {
        let Some(handle) = self.frame_timer else {
            return;
        };
        let hz = refresh_hz.clamp(30.0, 240.0);
        // Relative negative 100-nanosecond intervals.
        let due_100ns = -((10_000_000.0 / hz).round().max(40_000.0) as i64);
        unsafe {
            if SetWaitableTimer(handle, &due_100ns, 0, None, None, false).is_ok() {
                self.frame_timer_armed = true;
            }
        }
    }

    fn cancel_frame_timer(&mut self) {
        if let Some(handle) = self.frame_timer {
            unsafe {
                let _ = CancelWaitableTimer(handle);
            }
        }
        self.frame_timer_armed = false;
    }

    fn on_frame_timer_fired(&mut self) {
        self.frame_timer_armed = false;
        self.engine.on_frame_tick();
        if let Some(hz) = self.engine.needs_frame_timer_hz() {
            self.arm_frame_timer_once(hz);
        }
        self.sync_timers_and_live();
    }

    fn drain_commands(&mut self) {
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                SnapCommand::Reconfigure {
                    cfg,
                    standalone_conflict,
                } => {
                    self.engine.configure(cfg, standalone_conflict);
                }
                SnapCommand::SetConflict(conflict) => {
                    let cfg = self.engine.settings().clone();
                    self.engine.configure(cfg, conflict);
                }
                SnapCommand::UpdateRuntime {
                    helper,
                    on_own_bounds,
                    on_learn,
                    on_preset_saved,
                    on_notice,
                } => {
                    self.engine.platform.set_helper(helper);
                    self.engine
                        .platform
                        .set_own_desktop_bounds_callback(on_own_bounds);
                    self.engine.platform.set_on_learn(on_learn);
                    self.engine.platform.set_on_preset_saved(on_preset_saved);
                    self.engine.platform.set_on_notice(on_notice);
                }
                SnapCommand::EmergencyDismiss => {
                    self.engine.emergency_dismiss();
                }
                SnapCommand::SavePresetForLast { reply } => {
                    let res = self.engine.save_preset_for_last_window(now_unix_secs());
                    let _ = reply.send(res);
                }
                SnapCommand::SavePresetForHwnd { hwnd, reply } => {
                    let res = self.engine.save_preset_for_hwnd(hwnd, now_unix_secs());
                    let _ = reply.send(res);
                }
                SnapCommand::CenterLast { reply } => {
                    let res = self.engine.center_last_window(tick_ms());
                    let _ = reply.send(res);
                }
                SnapCommand::UndoLast { reply } => {
                    let res = self.engine.undo_last();
                    let _ = reply.send(res);
                }
                SnapCommand::ExcludeLast { reply } => {
                    let res = self.engine.exclude_last_window();
                    let _ = reply.send(res);
                }
                SnapCommand::ResetLearned => {
                    self.engine.reset_learned();
                }
                SnapCommand::Stop => {
                    self.stop_requested = true;
                    break;
                }
            }
        }
    }

    fn drain_helper_completions(&mut self) {
        let items = self.engine.platform.drain_helper_completions();
        for item in items {
            match item {
                HelperCompletion::QueryTarget {
                    request_id,
                    hwnd,
                    probe,
                } => {
                    self.engine.on_elevated_query_complete(request_id, hwnd, probe);
                }
                HelperCompletion::SnapFailed { hwnd, message } => {
                    self.engine.on_elevated_apply_failed(hwnd, message);
                }
            }
        }
    }

    fn handle_message(&mut self, msg: u32, wparam: usize, lparam: isize) -> Option<isize> {
        match msg {
            WM_NATIVE_INPUT => {
                if let Some(evt) = NativeInputEvent::unpack_message(wparam, lparam) {
                    match evt.kind {
                        NativeInputKind::SnapRightDown => self.engine.on_right_down(),
                        NativeInputKind::SnapMiddleDown => self.engine.on_middle_down(),
                        NativeInputKind::SnapWheel => self.engine.on_wheel(evt.delta),
                        NativeInputKind::SnapLeftUp => self.engine.on_left_up(tick_ms()),
                        NativeInputKind::SnapEsc => self.engine.on_esc(),
                        NativeInputKind::SnapSavePreset => self.engine.on_save_preset(),
                        _ => {}
                    }
                }
                self.sync_timers_and_live();
                Some(0)
            }
            WM_APP_MOVESIZESTART => {
                self.engine.on_movesize_start(wparam as isize, tick_ms());
                self.sync_timers_and_live();
                Some(0)
            }
            WM_APP_MOVESIZEEND => {
                self.engine.on_movesize_end(wparam as isize, tick_ms());
                self.sync_timers_and_live();
                Some(0)
            }
            WM_APP_FOREGROUND => {
                self.engine.on_foreground_changed(wparam as isize);
                self.sync_timers_and_live();
                Some(0)
            }
            WM_APP_CMD => {
                self.drain_commands();
                self.sync_timers_and_live();
                Some(0)
            }
            WM_APP_HELPER_RESULT => {
                self.drain_helper_completions();
                self.sync_timers_and_live();
                Some(0)
            }
            WM_APP_THEME => {
                self.engine.on_theme_changed(wparam as u64);
                self.sync_timers_and_live();
                Some(0)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                self.engine.platform.on_display_change();
                self.engine.on_display_changed();
                self.sync_timers_and_live();
                Some(0)
            }
            WM_SETTINGCHANGE => {
                self.engine.platform.refresh_displays();
                if self.engine.state() == SnapEngineState::Preview {
                    self.engine.on_theme_changed(theme_bridge::current().revision);
                }
                self.sync_timers_and_live();
                None
            }
            WM_WTSSESSION_CHANGE => {
                if wparam == WTS_SESSION_LOCK_EVENT {
                    self.engine.emergency_dismiss();
                    self.sync_timers_and_live();
                }
                Some(0)
            }
            WM_TIMER => {
                match wparam {
                    TIMER_SAFETY_ID => {
                        self.engine.on_safety_timer(tick_ms());
                    }
                    TIMER_APPLY_ID => {
                        unsafe {
                            let _ = KillTimer(self.msg_hwnd, TIMER_APPLY_ID);
                        }
                        self.engine.on_apply_timer(tick_ms());
                    }
                    TIMER_VERIFY_ID => {
                        self.engine.on_verify_timer(tick_ms());
                    }
                    TIMER_IDLE_TRIM_ID => {
                        let _ = self.engine.platform.trim_overlay_if_idle();
                    }
                    _ => {}
                }
                self.sync_timers_and_live();
                Some(0)
            }
            _ => None,
        }
    }
}

#[cfg(target_os = "windows")]
fn snap_msg_proc(
    _hwnd: isize,
    msg: u32,
    wparam: usize,
    lparam: isize,
    userdata: isize,
) -> Option<isize> {
    if userdata == 0 {
        return None;
    }
    std::panic::catch_unwind(AssertUnwindSafe(move || {
        let cell = unsafe { &*(userdata as *const RefCell<SnapThreadRuntime>) };
        let Ok(mut rt) = cell.try_borrow_mut() else {
            // Queue reentrant sent messages instead of silently dropping them (`L9`).
            PENDING_REENTRANT_MSGS.with(|q| {
                if let Ok(mut list) = q.try_borrow_mut() {
                    if list.len() < 64 {
                        list.push((msg, wparam, lparam));
                    }
                }
            });
            return None;
        };
        let res = rt.handle_message(msg, wparam, lparam);
        drop(rt);
        drain_reentrant_msgs(cell);
        res
    }))
    .unwrap_or(None)
}

#[cfg(target_os = "windows")]
fn drain_reentrant_msgs(cell: &RefCell<SnapThreadRuntime>) {
    loop {
        let queued: Vec<(u32, usize, isize)> = PENDING_REENTRANT_MSGS.with(|q| {
            q.try_borrow_mut()
                .map(|mut list| std::mem::take(&mut *list))
                .unwrap_or_default()
        });
        if queued.is_empty() {
            break;
        }
        let Ok(mut rt) = cell.try_borrow_mut() else {
            break;
        };
        for (m, wp, lp) in queued {
            let _ = rt.handle_message(m, wp, lp);
        }
    }
}

#[cfg(target_os = "windows")]
fn create_high_res_waitable_timer() -> Option<HANDLE> {
    unsafe {
        if let Ok(h) = CreateWaitableTimerExW(
            None,
            None,
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS.0,
        ) {
            if !h.is_invalid() && !h.0.is_null() {
                return Some(h);
            }
        }
        // Fallback if OS build refuses high-res flag.
        if let Ok(h) = CreateWaitableTimerExW(None, None, 0, TIMER_ALL_ACCESS.0) {
            if !h.is_invalid() && !h.0.is_null() {
                return Some(h);
            }
        }
        None
    }
}

#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
fn run_snap_thread(
    cfg: WindowSnapSettings,
    standalone_conflict: bool,
    helper: Option<SnapHelperClient>,
    on_own_bounds: Option<OwnDesktopBoundsCallback>,
    on_learn: Option<LearnSizeCallback>,
    on_preset_saved: Option<PresetSavedCallback>,
    on_notice: Option<NoticeCallback>,
    cmd_rx: mpsc::Receiver<SnapCommand>,
    ready_tx: mpsc::SyncSender<Result<isize, String>>,
    live: Arc<Mutex<SnapLiveSnapshot>>,
    thread_id: Arc<AtomicU32>,
    cancel_flag: Arc<AtomicBool>,
) {
    thread_id.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    PENDING_REENTRANT_MSGS.with(|q| q.borrow_mut().clear());
    if cancel_flag.load(Ordering::Acquire) {
        return;
    }

    // Hidden top-level WS_OVERLAPPED sink (NEVER HWND_MESSAGE — receives display/DPI/WTS broadcasts).
    let msg_win = match ToolsMsgWindow::create("PrismBar.SnapMsg") {
        Ok(w) => w,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("Не удалось создать окно сообщений Snap: {err}")));
            return;
        }
    };
    let msg_hwnd_raw = msg_win.hwnd_raw();
    let msg_hwnd = msg_win.hwnd();

    // Register out-of-context WinEvents WITHOUT WINEVENT_SKIPOWNPROCESS so own PrismBar desktop
    // windows (`explorer*`, `task_manager`, `screenshot_editor`) also qualify (Blueprint §1.5).
    SNAP_THREAD_SINK.with(|cell| cell.set(msg_hwnd_raw));
    let movesize_hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_MOVESIZESTART,
            EVENT_SYSTEM_MOVESIZEEND,
            None,
            Some(snap_win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    let fg_hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(snap_win_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };

    if movesize_hook.is_invalid() || fg_hook.is_invalid() {
        unsafe {
            if !movesize_hook.is_invalid() {
                let _ = UnhookWinEvent(movesize_hook);
            }
            if !fg_hook.is_invalid() {
                let _ = UnhookWinEvent(fg_hook);
            }
        }
        SNAP_THREAD_SINK.with(|cell| cell.set(0));
        let _ = ready_tx.send(Err("Не удалось зарегистрировать WinEvent-перехватчики Window Snap".to_string()));
        return;
    }

    let wts_registered =
        unsafe { WTSRegisterSessionNotification(msg_hwnd, NOTIFY_FOR_THIS_SESSION).is_ok() };
    let frame_timer = create_high_res_waitable_timer();

    let platform = Win32SnapPlatform::new(
        msg_hwnd_raw,
        helper,
        on_own_bounds,
        on_learn,
        on_preset_saved,
        on_notice,
    );
    let mut engine = SnapEngine::new(platform);
    engine.configure(cfg, standalone_conflict);
    engine.on_theme_changed(theme_bridge::current().revision);

    // Seed read-only last_window from current foreground window (zero window mutations!).
    let cur_fg = unsafe { GetForegroundWindow().0 as isize };
    if cur_fg != 0 {
        engine.on_foreground_changed(cur_fg);
    }

    let runtime = RefCell::new(SnapThreadRuntime {
        msg_hwnd,
        engine,
        cmd_rx,
        live,
        frame_timer,
        frame_timer_armed: false,
        safety_timer_armed: false,
        verify_timer_armed: false,
        idle_trim_timer_armed: false,
        stop_requested: false,
    });
    runtime.borrow_mut().sync_timers_and_live();

    msg_win.set_message_handler(
        Some(snap_msg_proc),
        &runtime as *const RefCell<SnapThreadRuntime> as isize,
    );
    SNAP_SINK.store(msg_hwnd_raw, Ordering::Release);
    theme_bridge::subscribe_sink(msg_hwnd_raw);

    let _ = ready_tx.send(Ok(msg_hwnd_raw));

    // Dedicated Win32 message loop driven by MsgWaitForMultipleObjectsEx (0% CPU when idle,
    // monitor-refresh waitable timer pacing during active Preview).
    loop {
        if cancel_flag.load(Ordering::Acquire) || runtime.borrow().stop_requested {
            break;
        }

        let wait_handles: Vec<HANDLE> = match runtime.borrow().frame_timer {
            Some(h) if runtime.borrow().frame_timer_armed => vec![h],
            _ => Vec::new(),
        };

        let wait_slice = (!wait_handles.is_empty()).then_some(wait_handles.as_slice());
        let wait_res = unsafe {
            MsgWaitForMultipleObjectsEx(
                wait_slice,
                5_000,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            )
        };

        if cancel_flag.load(Ordering::Acquire) {
            break;
        }

        let tick_ok = std::panic::catch_unwind(AssertUnwindSafe(|| {
            if !wait_handles.is_empty() && wait_res == WAIT_OBJECT_0 {
                runtime.borrow_mut().on_frame_timer_fired();
            }
            runtime.borrow_mut().drain_commands();
            drain_reentrant_msgs(&runtime);
        }))
        .is_ok();
        if !tick_ok {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
                runtime.borrow_mut().engine.emergency_dismiss();
                runtime.borrow_mut().stop_requested = true;
            }));
            break;
        }

        // Drain all queued Win32 messages.
        let mut msg = MSG::default();
        let mut saw_quit = false;
        while unsafe { PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() } {
            if msg.message == WM_QUIT {
                saw_quit = true;
                break;
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if cancel_flag.load(Ordering::Acquire) || runtime.borrow().stop_requested {
                break;
            }
        }
        let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
            runtime.borrow_mut().drain_commands();
            drain_reentrant_msgs(&runtime);
        }));
        if saw_quit || cancel_flag.load(Ordering::Acquire) || runtime.borrow().stop_requested {
            break;
        }
    }

    // Deterministic clean teardown (<= 200ms): unhook, detach sinks, disarm, restore corners, trim GPU.
    SNAP_SINK.store(0, Ordering::Release);
    theme_bridge::unsubscribe_sink(msg_hwnd_raw);
    msg_win.set_message_handler(None, 0);

    unsafe {
        let _ = UnhookWinEvent(movesize_hook);
        let _ = UnhookWinEvent(fg_hook);
        if wts_registered {
            let _ = WTSUnRegisterSessionNotification(msg_hwnd);
        }
        let _ = KillTimer(msg_hwnd, TIMER_SAFETY_ID);
        let _ = KillTimer(msg_hwnd, TIMER_APPLY_ID);
        let _ = KillTimer(msg_hwnd, TIMER_VERIFY_ID);
        let _ = KillTimer(msg_hwnd, TIMER_IDLE_TRIM_ID);
    }
    SNAP_THREAD_SINK.with(|cell| cell.set(0));
    PENDING_REENTRANT_MSGS.with(|q| q.borrow_mut().clear());

    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let mut rt = runtime.borrow_mut();
        rt.cancel_frame_timer();
        rt.engine.disable();
        rt.engine.platform.shutdown();
        if let Some(h) = rt.frame_timer.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
        if let Ok(mut guard) = rt.live.lock() {
            guard.service_state = WindowSnapServiceState::Disabled;
            guard.can_undo = false;
            guard.last_window = None;
        };
    }));

    SNAP_MODE.store(SNAP_MODE_OFF, Ordering::Release);
    set_overlay_active_bit(OVERLAY_BIT_SNAP, false);
    thread_id.store(0, Ordering::Release);
    drop(msg_win);
}

#[cfg(test)]
mod tests {
    use super::*;

    static SNAP_SERVICE_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn disabled_config_spawns_zero_threads_and_zero_leases() {
        let _guard = SNAP_SERVICE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        WindowSnapService::stop();
        let cfg = WindowSnapSettings::default();
        assert!(!cfg.enabled);

        WindowSnapService::start(&cfg);
        assert!(!WindowSnapService::is_running());
        assert_eq!(SNAP_SINK.load(Ordering::Acquire), 0);
        assert_eq!(SNAP_MODE.load(Ordering::Acquire), SNAP_MODE_OFF);
        let st = WindowSnapService::status(&cfg, false);
        assert_eq!(st.state, WindowSnapServiceState::Disabled);
        assert!(!st.enabled);
    }

    #[test]
    fn start_reconfigure_emergency_and_stop_lifecycle_clean_and_fast() {
        let _guard = SNAP_SERVICE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        WindowSnapService::stop();
        let mut cfg = WindowSnapSettings::default();
        cfg.enabled = true;

        WindowSnapService::start(&cfg);
        assert!(WindowSnapService::is_running());
        assert_ne!(SNAP_SINK.load(Ordering::Acquire), 0);
        let st = WindowSnapService::status(&cfg, true);
        assert_eq!(st.state, WindowSnapServiceState::Active);
        assert!(st.helper_ready);

        // Conflict state disarms without crashing.
        WindowSnapService::set_standalone_conflict(true);
        std::thread::sleep(Duration::from_millis(25));
        let st_conflict = WindowSnapService::status(&cfg, true);
        assert_eq!(st_conflict.state, WindowSnapServiceState::Conflict);

        WindowSnapService::set_standalone_conflict(false);
        WindowSnapService::emergency_dismiss();

        // Clean teardown completes well within 200ms budget.
        let t0 = std::time::Instant::now();
        WindowSnapService::stop();
        let elapsed = t0.elapsed();
        assert!(!WindowSnapService::is_running());
        assert_eq!(SNAP_SINK.load(Ordering::Acquire), 0);
        assert_eq!(SNAP_MODE.load(Ordering::Acquire), SNAP_MODE_OFF);
        assert!(
            elapsed < Duration::from_millis(200),
            "teardown exceeded 200ms budget: {elapsed:?}"
        );
    }
}
