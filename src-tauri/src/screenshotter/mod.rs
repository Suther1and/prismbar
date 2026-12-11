//! Module B — Screenshots («Скриншоты»): hybrid native DirectComposition zero-copy GPU capture
//! + lazy React editor (Blueprint §3.1–3.10, D4/D5/D7).
//!
//! File ownership:
//! - `blocks.rs`, `imagefmt.rs`, `clipboard.rs`, `ocr.rs`, `upload.rs`, `history.rs`,
//!   `winlist.rs`, `settings_import.rs`: Wave-1 `shot-core` (A3)
//! - `mod.rs`, `gpucap.rs`, `capture.rs`, `session.rs`, `overlay.rs`, `render.rs`,
//!   `commit.rs`, `store.rs`: Wave-2 `shot-engine` (B2)

pub mod blocks;
pub mod capture;
pub mod clipboard;
pub mod commit;
pub mod gpucap;
pub mod history;
pub mod imagefmt;
pub mod ocr;
pub mod overlay;
pub mod render;
pub mod session;
pub mod settings_import;
pub mod store;
pub mod upload;
pub mod winlist;

use std::cell::RefCell;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetForegroundWindow, MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW,
    PostThreadMessageW, TranslateMessage, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT,
    WM_DESTROYCLIPBOARD, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_QUIT, WM_RENDERALLFORMATS,
    WM_RENDERFORMAT, WM_SETTINGCHANGE, WM_WTSSESSION_CHANGE, WTS_CONSOLE_DISCONNECT,
    WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK,
};

use crate::coordinator::PixelRect;
use crate::elevated_snap::SnapHelperClient;
use crate::native_gfx::device_pool::{invalidate_all, AdapterKey};
use crate::native_gfx::display_map::{primary_display, snapshot_displays, DisplayInfo, Rotation};
use crate::native_gfx::overlay_window::ToolsMsgWindow;
use crate::native_gfx::theme_bridge::{self, WM_APP_THEME};
use crate::native_gfx::InvalidateReason;
use crate::native_input::{
    set_overlay_active_bit, set_shot_session_active, NativeInputEvent, NativeInputKind,
    OVERLAY_BIT_SHOT, SHOT_HOTKEY, SHOT_SESSION, SHOT_SINK, SHOT_SKIP_FULLSCREEN, WM_NATIVE_INPUT,
};
use crate::screenshotter::gpucap::GpuCapKit;
use crate::screenshotter::overlay::{OverlayOutcome, ShotOverlayHost};
use crate::screenshotter::render::ShotChipTone;
use crate::screenshotter::session::{CommitAction, Modifiers};
use crate::screenshotter::store::{ClipboardIngestCallback, PostCopyJob, ShotStore};
use crate::tools_config::{
    CaptureMode, ScreenshotServiceState, ScreenshotSettings, ScreenshotStatus,
};

/// Internal service control messages posted to `prismbar-shot`'s `ToolsMsgWindow`.
const WM_SHOT_TRIGGER: u32 = 0x8000 + 0x260;
const WM_SHOT_RECONFIGURE: u32 = 0x8000 + 0x261;
const WM_SHOT_EMERGENCY_DISMISS: u32 = 0x8000 + 0x262;
const WM_SHOT_SHUTDOWN: u32 = 0x8000 + 0x263;

/// Callback triggered when RMB / Alt is pressed during capture (or `after_select == "edit"`)
/// so W3 can speculatively warm the lazy `screenshot_editor` WebView2 window (`D6`).
pub type SpeculativeWarmCallback = Arc<dyn Fn() + Send + Sync>;

/// Callback triggered when a capture commits with `CommitAction::Edit`, passing the new
/// `ShotSession.id` stored in [`ShotStore`].
pub type OpenEditorCallback = Arc<dyn Fn(String) + Send + Sync>;

/// Runtime integration callbacks supplied by W3 (`tools_commands.rs`) for Win+V ingest and
/// lazy editor window lifecycle.
#[derive(Clone, Default)]
pub struct ScreenshotCallbacks {
    pub on_clipboard_ingest_png: Option<ClipboardIngestCallback>,
    pub on_speculative_warm_editor: Option<SpeculativeWarmCallback>,
    pub on_open_editor: Option<OpenEditorCallback>,
}

#[derive(Default)]
struct ServiceRuntime {
    config: ScreenshotSettings,
    helper: Option<SnapHelperClient>,
    callbacks: ScreenshotCallbacks,
    thread: Option<JoinHandle<()>>,
    cancel_flag: Option<Arc<AtomicBool>>,
    last_error: Option<String>,
}

static RUNTIME: OnceLock<Mutex<ServiceRuntime>> = OnceLock::new();
static THREAD_RUNNING: AtomicBool = AtomicBool::new(false);
static SHOT_THREAD_ID: AtomicU32 = AtomicU32::new(0);

type DisplayTopologyEntry = (isize, PixelRect, PixelRect, u32, u32, Rotation, AdapterKey);
type DisplayTopologySig = Vec<DisplayTopologyEntry>;

fn display_topology_signature(displays: &[DisplayInfo]) -> DisplayTopologySig {
    displays
        .iter()
        .map(|d| {
            (
                d.hmonitor,
                d.desk,
                d.work,
                d.dpi,
                (d.text_scale * 100.0).round() as u32,
                d.rotation,
                d.adapter,
            )
        })
        .collect()
}

fn should_teardown_on_setting_change(
    wparam: usize,
    prev_sig: &[DisplayTopologyEntry],
    new_sig: &[DisplayTopologyEntry],
) -> bool {
    const SPI_SETWORKAREA: usize = 0x002F;
    prev_sig != new_sig || (wparam == SPI_SETWORKAREA && prev_sig.is_empty())
}

fn post_quit_to_shot_thread() {
    let tid = SHOT_THREAD_ID.load(Ordering::Acquire);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn runtime_cell() -> &'static Mutex<ServiceRuntime> {
    RUNTIME.get_or_init(|| Mutex::new(ServiceRuntime::default()))
}

fn encode_capture_mode(mode: CaptureMode) -> usize {
    match mode {
        CaptureMode::Region => 0,
        CaptureMode::Monitor => 1,
        CaptureMode::Window => 2,
    }
}

fn decode_capture_mode(raw: usize) -> CaptureMode {
    match raw {
        1 => CaptureMode::Monitor,
        2 => CaptureMode::Window,
        _ => CaptureMode::Region,
    }
}

fn sync_helper_relay(helper: &Option<SnapHelperClient>) {
    if let Some(ref client) = helper {
        client.sync_screenshot_relay_from_atomics();
    }
}

fn post_control_message(msg: u32, wparam: usize, lparam: isize) -> bool {
    let hwnd_raw = SHOT_SINK.load(Ordering::Acquire);
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        PostMessageW(
            HWND(hwnd_raw as *mut _),
            msg,
            WPARAM(wparam),
            LPARAM(lparam),
        )
        .is_ok()
    }
}

/// Service facade managing the dedicated `prismbar-shot` thread, hook atomics, helper relay,
/// and active `ShotStore`.
///
/// Invariant (`D1`, Blueprint §1.2): when `cfg.enabled == false`, spawns ZERO threads,
/// allocates ZERO GPU devices, and arms ZERO hooks.
pub struct ScreenshotsService;

impl ScreenshotsService {
    /// Registers Elevated Helper client and W3 callbacks (can be called during `setup` even when
    /// Screenshots is OFF without spawning any threads or GPU devices).
    pub fn set_runtime_hooks(helper: Option<SnapHelperClient>, callbacks: ScreenshotCallbacks) {
        let mut rt = runtime_cell().lock().unwrap_or_else(|e| e.into_inner());
        rt.helper = helper;
        rt.callbacks = callbacks;
    }

    /// Full W3 entrypoint supplying config, optional `SnapHelperClient`, and integration callbacks.
    /// When `cfg.enabled == false`, stops cleanly and leaves 0 threads / 0 GPU devices running.
    pub fn start_with_runtime(
        cfg: &ScreenshotSettings,
        helper: Option<SnapHelperClient>,
        callbacks: ScreenshotCallbacks,
    ) {
        Self::set_runtime_hooks(helper, callbacks);
        Self::start(cfg);
    }

    /// Starts (or updates if already running) the Screenshots service using previously registered
    /// runtime hooks. When `cfg.enabled == false`, delegates to [`Self::stop`] (0 threads, 0 devices).
    pub fn start(cfg: &ScreenshotSettings) {
        if !cfg.enabled {
            Self::stop();
            return;
        }

        let helper_clone;
        let already_running;
        {
            let mut rt = runtime_cell().lock().unwrap_or_else(|e| e.into_inner());
            rt.config = cfg.clone();
            rt.last_error = None;
            helper_clone = rt.helper.clone();
            already_running = rt
                .thread
                .as_ref()
                .is_some_and(|h| !h.is_finished())
                && THREAD_RUNNING.load(Ordering::Acquire);
        }

        SHOT_SKIP_FULLSCREEN.store(cfg.skip_fullscreen_games, Ordering::Release);
        SHOT_HOTKEY.store(cfg.hotkey.to_packed_atomic(true), Ordering::Release);
        sync_helper_relay(&helper_clone);

        if already_running {
            let _ = post_control_message(WM_SHOT_RECONFIGURE, 0, 0);
            return;
        }

        // Clean up any finished join handle before spawning a new thread.
        let (prev_handle, prev_cancel) = {
            let mut rt = runtime_cell().lock().unwrap_or_else(|e| e.into_inner());
            (rt.thread.take(), rt.cancel_flag.take())
        };
        if let Some(flag) = prev_cancel {
            flag.store(true, Ordering::Release);
        }
        if let Some(h) = prev_handle {
            if !post_control_message(WM_SHOT_SHUTDOWN, 0, 0) {
                post_quit_to_shot_thread();
            }
            let _ = h.join();
        }

        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<isize, String>>(1);
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel_for_thread = Arc::clone(&cancel_flag);
        let initial_cfg = cfg.clone();
        let spawn_res = std::thread::Builder::new()
            .name("prismbar-shot".to_string())
            .spawn(move || {
                run_shot_thread(initial_cfg, ready_tx, cancel_for_thread);
            });

        match spawn_res {
            Ok(handle) => {
                let init_res = ready_rx
                    .recv_timeout(Duration::from_millis(1000))
                    .unwrap_or_else(|_| {
                        Err("Таймаут запуска потока prismbar-shot".to_string())
                    });
                match init_res {
                    Ok(_) => {
                        let mut rt = runtime_cell().lock().unwrap_or_else(|e| e.into_inner());
                        rt.thread = Some(handle);
                        rt.cancel_flag = Some(cancel_flag);
                        rt.last_error = None;
                    }
                    Err(err) => {
                        {
                            let mut rt = runtime_cell().lock().unwrap_or_else(|e| e.into_inner());
                            rt.last_error = Some(err);
                        }
                        // Signal the spawned thread to exit BEFORE joining so startup timeout
                        // can never deadlock (`H3`).
                        cancel_flag.store(true, Ordering::Release);
                        let _ = post_control_message(WM_SHOT_SHUTDOWN, 0, 0);
                        post_quit_to_shot_thread();
                        let _ = handle.join();
                    }
                }
            }
            Err(err) => {
                let mut rt = runtime_cell().lock().unwrap_or_else(|e| e.into_inner());
                rt.last_error = Some(format!("Не удалось создать поток prismbar-shot: {err}"));
            }
        }
    }

    /// Stops the `prismbar-shot` thread, renders any delayed clipboard formats, clears all hook
    /// atomics, releases GPU leases/overlays, and joins the thread cleanly.
    pub fn stop() {
        SHOT_HOTKEY.store(0, Ordering::Release);
        set_shot_session_active(false);
        set_overlay_active_bit(OVERLAY_BIT_SHOT, false);

        let (helper_clone, join_handle, cancel_flag) = {
            let mut rt = runtime_cell().lock().unwrap_or_else(|e| e.into_inner());
            rt.config.enabled = false;
            (rt.helper.clone(), rt.thread.take(), rt.cancel_flag.take())
        };

        sync_helper_relay(&helper_clone);

        if let Some(flag) = cancel_flag {
            flag.store(true, Ordering::Release);
        }
        if !post_control_message(WM_SHOT_SHUTDOWN, 0, 0) {
            post_quit_to_shot_thread();
        }

        if let Some(handle) = join_handle {
            let _ = handle.join();
        }

        SHOT_SINK.store(0, Ordering::Release);
        SHOT_THREAD_ID.store(0, Ordering::Release);
        THREAD_RUNNING.store(false, Ordering::Release);
    }

    /// Reconfigures settings live (starts if enabled, stops if disabled, updates hotkey/prefs).
    pub fn reconfigure(cfg: &ScreenshotSettings) {
        if cfg.enabled {
            Self::start(cfg);
        } else {
            Self::stop();
        }
    }

    /// Immediately cancels any active capture session, hides overlays, and clears session atomics
    /// (called by `Ctrl+Alt+Shift+Esc` `EmergencyRestore` and app shutdown).
    pub fn emergency_dismiss() {
        set_shot_session_active(false);
        set_overlay_active_bit(OVERLAY_BIT_SHOT, false);
        let helper_clone = {
            let rt = runtime_cell().lock().unwrap_or_else(|e| e.into_inner());
            rt.helper.clone()
        };
        sync_helper_relay(&helper_clone);
        let _ = post_control_message(WM_SHOT_EMERGENCY_DISMISS, 0, 0);
    }

    /// Programmatically starts a capture session (`Region`, `Monitor`, or `Window`) from Start,
    /// Taskbar, tray, or IPC command.
    pub fn trigger_capture(mode: CaptureMode) -> Result<(), String> {
        if !THREAD_RUNNING.load(Ordering::Acquire) || SHOT_SINK.load(Ordering::Acquire) == 0 {
            return Err("Служба встроенных скриншотов не запущена".to_string());
        }
        if post_control_message(WM_SHOT_TRIGGER, encode_capture_mode(mode), 0) {
            Ok(())
        } else {
            Err("Не удалось передать команду захвата экрану".to_string())
        }
    }

    /// Returns the shared active editor [`ShotStore`] singleton.
    pub fn store() -> Arc<ShotStore> {
        ShotStore::shared()
    }

    /// Returns the `PrismBar.ToolsMsg` clipboard-owner HWND of the running `prismbar-shot` thread
    /// (`0` when stopped).
    pub fn owner_hwnd() -> isize {
        SHOT_SINK.load(Ordering::Acquire)
    }

    pub fn status(cfg: &ScreenshotSettings, helper_ready: bool) -> ScreenshotStatus {
        let last_error = runtime_cell()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_error
            .clone();

        let mut st = ScreenshotStatus::default();
        st.enabled = cfg.enabled;
        st.helper_ready = helper_ready;
        st.hotkey_active = cfg.enabled && SHOT_HOTKEY.load(Ordering::Relaxed) != 0;
        st.session_active = SHOT_SESSION.load(Ordering::Relaxed);
        st.history_count = history::history_count();
        st.error = last_error.clone();
        st.state = if !cfg.enabled {
            ScreenshotServiceState::Disabled
        } else if last_error.is_some() {
            ScreenshotServiceState::Error
        } else {
            ScreenshotServiceState::Active
        };
        st
    }
}

// ======================= DEDICATED `prismbar-shot` THREAD =======================

#[derive(Debug, Clone, Copy)]
enum ToolsMsgEvent {
    NativeInput(NativeInputEvent),
    ThemeChanged,
    DisplayChanged,
    SettingChanged(usize),
    SessionLocked,
    TriggerCapture(CaptureMode),
    Reconfigure,
    EmergencyDismiss,
    Shutdown,
}

thread_local! {
    static PENDING_TOOLS_EVENTS: RefCell<Vec<ToolsMsgEvent>> = const { RefCell::new(Vec::new()) };
}

fn tools_msg_wnd_proc(
    _hwnd: isize,
    msg: u32,
    wparam: usize,
    lparam: isize,
    _userdata: isize,
) -> Option<isize> {
    std::panic::catch_unwind(AssertUnwindSafe(move || {
        // Win32 clipboard delayed-render messages MUST run synchronously inside WndProc!
        match msg {
            WM_RENDERFORMAT => {
                clipboard::handle_render_format(wparam as u32);
                return Some(0);
            }
            WM_RENDERALLFORMATS => {
                clipboard::handle_render_all_formats();
                return Some(0);
            }
            WM_DESTROYCLIPBOARD => {
                clipboard::handle_destroy_clipboard();
                return Some(0);
            }
            _ => {}
        }

        let ev = match msg {
            WM_NATIVE_INPUT => NativeInputEvent::unpack_message(wparam, lparam)
                .map(ToolsMsgEvent::NativeInput),
            WM_APP_THEME => Some(ToolsMsgEvent::ThemeChanged),
            WM_DISPLAYCHANGE | WM_DPICHANGED => Some(ToolsMsgEvent::DisplayChanged),
            WM_SETTINGCHANGE => Some(ToolsMsgEvent::SettingChanged(wparam)),
            WM_WTSSESSION_CHANGE => {
                let reason = wparam as u32;
                if matches!(
                    reason,
                    WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT
                ) {
                    Some(ToolsMsgEvent::SessionLocked)
                } else {
                    None
                }
            }
            WM_SHOT_TRIGGER => Some(ToolsMsgEvent::TriggerCapture(decode_capture_mode(wparam))),
            WM_SHOT_RECONFIGURE => Some(ToolsMsgEvent::Reconfigure),
            WM_SHOT_EMERGENCY_DISMISS => Some(ToolsMsgEvent::EmergencyDismiss),
            WM_SHOT_SHUTDOWN => Some(ToolsMsgEvent::Shutdown),
            _ => None,
        };

        if let Some(event) = ev {
            PENDING_TOOLS_EVENTS.with(|q| {
                if let Ok(mut list) = q.try_borrow_mut() {
                    list.push(event);
                }
            });
            return Some(0);
        }
        None
    }))
    .unwrap_or(None)
}

struct ShotThreadState {
    cfg: ScreenshotSettings,
    owner_hwnd: isize,
    gpucap: GpuCapKit,
    overlay: ShotOverlayHost,
    previous_foreground_hwnd: isize,
    speculative_warmed_this_session: bool,
    last_display_sig: DisplayTopologySig,
    running: bool,
}

impl ShotThreadState {
    fn current_helper_and_callbacks(&self) -> (Option<SnapHelperClient>, ScreenshotCallbacks) {
        let rt = runtime_cell().lock().unwrap_or_else(|e| e.into_inner());
        (rt.helper.clone(), rt.callbacks.clone())
    }

    fn reload_config(&mut self) {
        let cfg = runtime_cell()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .config
            .clone();
        self.cfg = cfg;
        self.overlay.update_visual_prefs(&self.cfg);
    }

    fn set_session_atomics(&self, active: bool) {
        set_shot_session_active(active);
        set_overlay_active_bit(OVERLAY_BIT_SHOT, active);
        let (helper, _) = self.current_helper_and_callbacks();
        sync_helper_relay(&helper);
    }

    fn maybe_speculative_warm(&mut self, should_warm: bool) {
        if !should_warm || self.speculative_warmed_this_session {
            return;
        }
        self.speculative_warmed_this_session = true;
        let (_, callbacks) = self.current_helper_and_callbacks();
        if let Some(cb) = callbacks.on_speculative_warm_editor {
            cb();
        }
    }

    fn begin_capture(&mut self, mode: CaptureMode) {
        // Ignore re-trigger while a session is already active on screen.
        if self.overlay.is_session_active() {
            return;
        }

        self.reload_config();
        self.speculative_warmed_this_session = false;
        self.previous_foreground_hwnd = unsafe { GetForegroundWindow().0 as isize };

        let displays = snapshot_displays();
        if displays.is_empty() {
            return;
        }

        let skip_hwnds = self.overlay.overlay_hwnds();

        // Blueprint §3.2 step 2: capture GPU desktop AND snapshot z-ordered windows in parallel!
        let (desktop_res, windows) = std::thread::scope(|scope| {
            let win_handle = scope.spawn(|| winlist::snapshot_windows_excluding(&skip_hwnds));
            let cap_res = capture::capture_desktop_with_fallback(&mut self.gpucap, &displays);
            let wins = win_handle.join().unwrap_or_default();
            (cap_res, wins)
        });

        let Ok(desktop) = desktop_res else {
            if let Some(prim) = primary_display(&displays) {
                self.overlay.show_toast_chip(
                    prim,
                    "Не удалось захватить экран",
                    ShotChipTone::Error,
                );
            }
            return;
        };

        match self
            .overlay
            .start_session(mode, &self.cfg, desktop, windows)
        {
            Ok(outcome) => {
                self.maybe_speculative_warm(outcome.speculative_warm_editor);
                if outcome.commit.is_some() || outcome.cancelled {
                    self.handle_outcome(outcome);
                } else if self.overlay.is_session_active() {
                    self.set_session_atomics(true);
                }
            }
            Err(err) => {
                if err.is_device_lost() {
                    invalidate_all(InvalidateReason::DeviceRemoved);
                    self.overlay.teardown_all();
                    self.gpucap.teardown();
                } else {
                    let _ = self.overlay.end_session_and_take_desktop();
                }
                self.set_session_atomics(false);
            }
        }
    }

    fn cancel_active_session(&mut self, device_lost: bool) {
        self.set_session_atomics(false);
        if device_lost {
            invalidate_all(InvalidateReason::DeviceRemoved);
            self.overlay.teardown_all();
            self.gpucap.teardown();
        } else {
            let _ = self.overlay.end_session_and_take_desktop();
        }
        self.speculative_warmed_this_session = false;
    }

    fn handle_outcome(&mut self, outcome: OverlayOutcome) {
        self.maybe_speculative_warm(outcome.speculative_warm_editor);

        if outcome.device_lost {
            self.cancel_active_session(true);
            return;
        }

        if let Some((action, rect)) = outcome.commit {
            self.execute_commit(action, rect, outcome.commit_shape);
            return;
        }

        if outcome.cancelled {
            self.cancel_active_session(false);
        }
    }

    fn execute_commit(
        &mut self,
        action: CommitAction,
        rect: PixelRect,
        shape: Option<winlist::WindowCaptureShape>,
    ) {
        // Hide overlays & clear hook session capture BEFORE CPU crop/clipboard work!
        self.set_session_atomics(false);
        self.speculative_warmed_this_session = false;
        let Some(desktop) = self.overlay.end_session_and_take_desktop() else {
            return;
        };

        // Pick display for any native confirmation/error toast chip.
        let cx = rect.left + rect.width() / 2;
        let cy = rect.top + rect.height() / 2;
        let chip_display: Option<DisplayInfo> = desktop
            .output_at_point(cx, cy)
            .or_else(|| desktop.outputs.first())
            .map(|o| o.display.clone());

        let mut crop = match commit::crop_desktop_selection(&desktop, rect) {
            Ok(c) => c,
            Err(_) => {
                if let Some(ref d) = chip_display {
                    self.overlay.show_toast_chip(
                        d,
                        "Не удалось вырезать область",
                        ShotChipTone::Error,
                    );
                }
                return;
            }
        };

        // Preserve unmasked screen pixels for legacy opaque CF_DIB (no black/white corner triangles),
        // then apply clean subpixel-antialiased rounded/HRGN alpha masking for PNG, CF_DIBV5, Save, and Editor.
        let opaque_dib_rgba = if let Some(ref cap_shape) = shape {
            let backup = (action == CommitAction::Copy).then(|| crop.rgba.clone());
            if commit::apply_window_capture_shape(&mut crop, cap_shape) {
                backup
            } else {
                None
            }
        } else {
            None
        };

        // Release desktop output leases immediately now that the selected sub-region is read back.
        drop(desktop);

        let (_, callbacks) = self.current_helper_and_callbacks();

        match action {
            CommitAction::Copy => {
                let png_cache = Arc::new(OnceLock::new());
                match clipboard::copy_rgba_to_clipboard_ex(
                    self.owner_hwnd,
                    crop.width,
                    crop.height,
                    &crop.rgba,
                    opaque_dib_rgba.as_deref(),
                    Arc::clone(&png_cache),
                ) {
                    Ok(clip_res) => {
                        if self.cfg.copy_confirmation {
                            if let Some(ref d) = chip_display {
                                self.overlay.show_toast_chip(
                                    d,
                                    "Скопировано",
                                    ShotChipTone::Success,
                                );
                            }
                        }
                        store::spawn_post_copy_worker(PostCopyJob {
                            width: crop.width,
                            height: crop.height,
                            rgba: crop.rgba,
                            png_cache,
                            keep_history: self.cfg.keep_history,
                            history_limit: self.cfg.history_limit,
                            history_days: self.cfg.history_days,
                            feed_clipboard_history: self.cfg.feed_clipboard_history,
                            clipboard_seq: clip_res.sequence_number,
                            on_clipboard_ingest_png: callbacks.on_clipboard_ingest_png,
                        });
                    }
                    Err(_) => {
                        // Blueprint §3.9: native error chip with zero WebView2 wakeup!
                        if let Some(ref d) = chip_display {
                            self.overlay.show_toast_chip(
                                d,
                                "Буфер обмена занят",
                                ShotChipTone::Error,
                            );
                        }
                    }
                }
            }
            CommitAction::Edit => {
                let session = ShotStore::shared()
                    .create_from_crop(crop, self.previous_foreground_hwnd);
                if let Some(cb) = callbacks.on_open_editor {
                    cb(session.id.clone());
                }
            }
            CommitAction::Save => {
                let save_dir = self
                    .cfg
                    .save_dir
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(history::default_save_dir);

                let png_res = imagefmt::encode_png_fast(crop.width, crop.height, &crop.rgba)
                    .and_then(|png| {
                        history::save_png_to_dir(&save_dir, &png)?;
                        Ok(png)
                    });

                match png_res {
                    Ok(png_bytes) => {
                        if self.cfg.copy_confirmation {
                            if let Some(ref d) = chip_display {
                                self.overlay.show_toast_chip(
                                    d,
                                    "Сохранено",
                                    ShotChipTone::Success,
                                );
                            }
                        }
                        if self.cfg.keep_history {
                            let png_cache = Arc::new(OnceLock::new());
                            let _ = png_cache.set(png_bytes);
                            store::spawn_post_copy_worker(PostCopyJob {
                                width: crop.width,
                                height: crop.height,
                                rgba: crop.rgba,
                                png_cache,
                                keep_history: true,
                                history_limit: self.cfg.history_limit,
                                history_days: self.cfg.history_days,
                                feed_clipboard_history: false,
                                clipboard_seq: 0,
                                on_clipboard_ingest_png: None,
                            });
                        }
                    }
                    Err(_) => {
                        if let Some(ref d) = chip_display {
                            self.overlay.show_toast_chip(
                                d,
                                "Не удалось сохранить",
                                ShotChipTone::Error,
                            );
                        }
                    }
                }
            }
        }
    }

    fn process_tools_events(&mut self) {
        let events: Vec<ToolsMsgEvent> =
            PENDING_TOOLS_EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()));

        for ev in events {
            match ev {
                ToolsMsgEvent::NativeInput(inp) => match inp.kind {
                    NativeInputKind::ShotHotkey => self.begin_capture(CaptureMode::Region),
                    NativeInputKind::ShotKey => {
                        let nm = inp.modifiers();
                        let mods = Modifiers {
                            ctrl: nm.ctrl,
                            alt: nm.alt,
                            shift: nm.shift,
                            win: nm.win,
                        };
                        let outcome =
                            self.overlay
                                .handle_hook_key(inp.vk, inp.is_key_up(), mods);
                        self.handle_outcome(outcome);
                    }
                    NativeInputKind::ShotWheel => {
                        let outcome = self.overlay.handle_hook_wheel(inp.delta, inp.x, inp.y);
                        self.handle_outcome(outcome);
                    }
                    _ => {}
                },
                ToolsMsgEvent::ThemeChanged => {
                    self.overlay.reload_theme();
                }
                ToolsMsgEvent::DisplayChanged => {
                    self.handle_display_topology_change(display_topology_signature(
                        &snapshot_displays(),
                    ));
                }
                ToolsMsgEvent::SettingChanged(wparam) => {
                    // `M6`: ignore benign WM_SETTINGCHANGE broadcasts (power/volume/env/accent)
                    // unless monitor geometry, work area, DPI, or Accessibility TextScaleFactor
                    // actually changed.
                    let new_sig = display_topology_signature(&snapshot_displays());
                    if should_teardown_on_setting_change(wparam, &self.last_display_sig, &new_sig) {
                        self.handle_display_topology_change(new_sig);
                    }
                }
                ToolsMsgEvent::SessionLocked | ToolsMsgEvent::EmergencyDismiss => {
                    if self.overlay.is_session_active() {
                        self.cancel_active_session(false);
                    }
                }
                ToolsMsgEvent::TriggerCapture(mode) => {
                    self.begin_capture(mode);
                }
                ToolsMsgEvent::Reconfigure => {
                    self.reload_config();
                }
                ToolsMsgEvent::Shutdown => {
                    self.running = false;
                    break;
                }
            }
        }
    }

    fn handle_display_topology_change(&mut self, new_sig: DisplayTopologySig) {
        self.last_display_sig = new_sig;
        // Frozen desktop frame is invalid across display/DPI changes!
        if self.overlay.is_session_active() {
            self.cancel_active_session(false);
        }
        invalidate_all(InvalidateReason::DisplayChange);
        self.overlay.teardown_all();
        self.gpucap.teardown();
    }
}

/// RAII cleanup guard ensuring `SHOT_SESSION`, `OVERLAY_BIT_SHOT`, `SHOT_SINK`,
/// `SHOT_THREAD_ID`, `THREAD_RUNNING`, delayed clipboard formats, and helper relay are
/// unconditionally cleared even if `prismbar-shot` exits abnormally or catches a panic (`C1`).
struct ShotThreadGuard {
    owner_hwnd: isize,
}

impl Drop for ShotThreadGuard {
    fn drop(&mut self) {
        set_shot_session_active(false);
        set_overlay_active_bit(OVERLAY_BIT_SHOT, false);
        clipboard::handle_render_all_formats();
        if self.owner_hwnd != 0 {
            theme_bridge::unsubscribe_sink(self.owner_hwnd);
        }
        SHOT_SINK.store(0, Ordering::Release);
        SHOT_THREAD_ID.store(0, Ordering::Release);
        THREAD_RUNNING.store(false, Ordering::Release);
        PENDING_TOOLS_EVENTS.with(|q| q.borrow_mut().clear());
        let helper = runtime_cell()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .helper
            .clone();
        sync_helper_relay(&helper);
    }
}

fn run_shot_thread(
    initial_cfg: ScreenshotSettings,
    ready_tx: mpsc::SyncSender<Result<isize, String>>,
    cancel_flag: Arc<AtomicBool>,
) {
    SHOT_THREAD_ID.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    let mut thread_guard = ShotThreadGuard { owner_hwnd: 0 };
    PENDING_TOOLS_EVENTS.with(|q| q.borrow_mut().clear());

    if cancel_flag.load(Ordering::Acquire) {
        return;
    }

    let msg_win = match ToolsMsgWindow::create_with_handler(
        "PrismBar.ShotMsg",
        Some(tools_msg_wnd_proc),
        0,
    ) {
        Ok(w) => w,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("ToolsMsgWindow creation failed: {err}")));
            return;
        }
    };

    let owner_hwnd = msg_win.hwnd_raw();
    thread_guard.owner_hwnd = owner_hwnd;
    SHOT_SINK.store(owner_hwnd, Ordering::Release);
    theme_bridge::subscribe_sink(owner_hwnd);

    let wts_registered = unsafe {
        WTSRegisterSessionNotification(msg_win.hwnd(), NOTIFY_FOR_THIS_SESSION).is_ok()
    };

    if cancel_flag.load(Ordering::Acquire) {
        if wts_registered {
            unsafe {
                let _ = WTSUnRegisterSessionNotification(msg_win.hwnd());
            }
        }
        drop(thread_guard);
        drop(msg_win);
        return;
    }

    THREAD_RUNNING.store(true, Ordering::Release);
    let _ = ready_tx.send(Ok(owner_hwnd));

    let initial_sig = display_topology_signature(&snapshot_displays());
    let mut state = ShotThreadState {
        cfg: initial_cfg,
        owner_hwnd,
        gpucap: GpuCapKit::new(),
        overlay: ShotOverlayHost::new(),
        previous_foreground_hwnd: 0,
        speculative_warmed_this_session: false,
        last_display_sig: initial_sig,
        running: true,
    };

    // Pre-warm per-adapter GPU devices after signaling thread readiness so the first Home press
    // hits warm D3D11 devices (~10–18 ms freeze-to-screen).
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let _ = state.gpucap.warm_up();
    }));

    // Event-driven VSync message loop: zero busy-spinning when idle, exact VSync pacing when active.
    while state.running && !cancel_flag.load(Ordering::Acquire) {
        // 1. Drain all queued Win32 messages for ToolsMsgWindow and ShotOverlay HWNDs.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    state.running = false;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if !state.running || cancel_flag.load(Ordering::Acquire) {
            break;
        }

        // 2-4. Process queued events & tick under panic containment so an unexpected panic
        // never leaves `SHOT_SESSION` stuck swallowing keyboard input (`C1`).
        let step_res = std::panic::catch_unwind(AssertUnwindSafe(|| {
            state.process_tools_events();
            if !state.running {
                return;
            }
            let win_outcome = state.overlay.drain_window_events();
            state.handle_outcome(win_outcome);

            let (tick_outcome, vram_ttl_fired) = state.overlay.tick();
            if vram_ttl_fired {
                state.gpucap.release_session_textures();
            }
            state.handle_outcome(tick_outcome);
        }));
        if step_res.is_err() {
            state.cancel_active_session(false);
            state.running = false;
            break;
        }

        if !state.running || cancel_flag.load(Ordering::Acquire) {
            break;
        }

        // 5. Sleep until next Win32 message, VSync waitable object, or next timer deadline.
        let timeout_ms = state.overlay.next_wait_timeout_ms();
        let wait_handle = state.overlay.active_waitable_handle();
        unsafe {
            let wait_res = if let Some(h) = wait_handle {
                let handles: [HANDLE; 1] = [h];
                MsgWaitForMultipleObjectsEx(
                    Some(&handles),
                    timeout_ms,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            } else {
                MsgWaitForMultipleObjectsEx(None, timeout_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
            };
            if wait_handle.is_some() && wait_res == WAIT_OBJECT_0 {
                // WAIT_OBJECT_0: swapchain frame latency semaphore decremented -> token now held!
                state.overlay.notify_waitable_signaled();
            }
        }
    }

    // Graceful teardown: materialize any delayed clipboard PNG BEFORE destroying owner HWND!
    state.set_session_atomics(false);
    clipboard::handle_render_all_formats();
    state.overlay.teardown_all();
    state.gpucap.teardown();

    if wts_registered {
        unsafe {
            let _ = WTSUnRegisterSessionNotification(msg_win.hwnd());
        }
    }
    drop(thread_guard);
    drop(msg_win);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_gfx::device_pool;

    #[test]
    fn disabled_service_spawns_zero_threads_and_arms_zero_hooks() {
        let cfg = ScreenshotSettings::default(); // enabled == false
        assert!(!cfg.enabled);
        ScreenshotsService::start(&cfg);
        assert_eq!(SHOT_HOTKEY.load(Ordering::Acquire), 0);
        assert!(!SHOT_SESSION.load(Ordering::Acquire));
        assert_eq!(SHOT_SINK.load(Ordering::Acquire), 0);
        assert!(!THREAD_RUNNING.load(Ordering::Acquire));
        assert!(ScreenshotsService::trigger_capture(CaptureMode::Region).is_err());
        let st = ScreenshotsService::status(&cfg, true);
        assert_eq!(st.state, ScreenshotServiceState::Disabled);
        assert!(!st.hotkey_active);
        assert!(!st.session_active);
        let _ = device_pool::active_device_count();
    }

    #[test]
    fn service_store_shares_global_singleton() {
        let arc_store = ScreenshotsService::store();
        assert!(std::ptr::eq(arc_store.as_ref(), ShotStore::global()));
    }

    #[test]
    fn capture_mode_encoding_round_trip() {
        for mode in [
            CaptureMode::Region,
            CaptureMode::Monitor,
            CaptureMode::Window,
        ] {
            assert_eq!(decode_capture_mode(encode_capture_mode(mode)), mode);
        }
    }

    #[test]
    fn setting_change_filter_ignores_benign_broadcasts_and_catches_topology_or_scale_changes() {
        let base = vec![DisplayInfo {
            hmonitor: 1,
            desk: PixelRect::new(0, 0, 1920, 1080),
            work: PixelRect::new(0, 0, 1920, 1040),
            dpi: 96,
            scale: 1.0,
            text_scale: 1.0,
            rotation: Rotation::Deg0,
            adapter: AdapterKey(1),
            refresh_hz: 60.0,
        }];
        let sig_a = display_topology_signature(&base);
        // Unrelated WM_SETTINGCHANGE (e.g. accent/env/power, wparam=0) with same display topology -> ignored
        assert!(!should_teardown_on_setting_change(0, &sig_a, &sig_a));

        // Work area changed (SPI_SETWORKAREA) -> teardown triggered
        let mut work_changed = base.clone();
        work_changed[0].work = PixelRect::new(0, 0, 1920, 1020);
        let sig_work = display_topology_signature(&work_changed);
        assert!(should_teardown_on_setting_change(0x002F, &sig_a, &sig_work));

        // Accessibility TextScaleFactor changed -> teardown triggered even with wparam=0
        let mut scale_changed = base.clone();
        scale_changed[0].text_scale = 1.25;
        let sig_scale = display_topology_signature(&scale_changed);
        assert!(should_teardown_on_setting_change(0, &sig_a, &sig_scale));
    }
}
