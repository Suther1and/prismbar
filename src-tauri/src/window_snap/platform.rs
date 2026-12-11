//! Win32 implementation of [`SnapPlatform`] routing medium external windows, elevated windows
//! (via [`SnapHelperClient`] on a lazy FIFO RPC worker thread), and own PrismBar desktop windows
//! (via `crate::apply_external_desktop_bounds`) (Blueprint §2.5).
//!
//! Owned by Wave-2 worker `snap-engine` (B1).

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};

#[cfg(target_os = "windows")]
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use std::mem::size_of;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{
    CloseHandle, E_ACCESSDENIED, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM,
};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWCP_DONOTROUND, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_VISIBLE_FRAME_BORDER_THICKNESS,
};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromRect, MonitorFromWindow, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
#[cfg(target_os = "windows")]
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
#[cfg(target_os = "windows")]
use windows::Win32::System::SystemInformation::GetTickCount64;
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, PostMessageW,
    SendMessageTimeoutW, SetWindowPlacement, SetWindowPos, ShowWindowAsync, GA_ROOT, GWL_EXSTYLE,
    GWL_STYLE, GW_OWNER, MINMAXINFO, SMTO_ABORTIFHUNG, SMTO_BLOCK, SWP_ASYNCWINDOWPOS,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_RESTORE, WINDOWPLACEMENT, WINDOWPLACEMENT_FLAGS,
    WM_GETMINMAXINFO, WM_NCHITTEST, WPF_ASYNCWINDOWPLACEMENT, WPF_RESTORETOMAXIMIZED,
    WPF_SETMINPOSITION, WS_CAPTION, WS_CHILD, WS_EX_TOOLWINDOW, WS_THICKFRAME,
};

use crate::coordinator::{
    is_known_overlay_window_class, PixelRect, DESKTOP_WINDOW_MIN_HEIGHT_LOGICAL,
    DESKTOP_WINDOW_MIN_WIDTH_LOGICAL, SCREENSHOT_EDITOR_LABEL,
};
use crate::elevated_snap::{
    compute_compensated_outer_rect, is_forbidden_snap_class, CornerEntry, PlacementDto,
    SnapHelperClient, SnapRect, DWMWCP_DEFAULT_U32,
};
use crate::native_gfx::display_map::{
    display_by_hmonitor, snapshot_displays, DisplayInfo,
};
use crate::native_input::{set_overlay_active_bit, OVERLAY_BIT_SNAP, SNAP_MODE};
use crate::tools_config::{LearnedSize, SnapPreset};
use crate::windows_tracker::lookup_own_desktop_window;

use super::engine::{
    OverlayFrameSpec, SnapMonitor, SnapPlatform, TargetProbe, TargetQueryOutcome, TargetRoute,
    WindowSnapshot,
};
use super::geometry::{pixel_rect_to_snap_rect, snap_rect_to_pixel_rect, PickerLayout};
use super::identity::{self, AppIdentity};
use super::overlay::SnapOverlay;
use super::recovery::{
    self, query_process_create_time, query_window_corner_pref, set_window_corner_pref,
    CornerJournalEntry,
};

/// Posted to `prismbar-snap`'s `ToolsMsgWindow` whenever the lazy Helper RPC worker completes a job.
pub const WM_APP_HELPER_RESULT: u32 = 0x8000 + 0x255;

#[cfg(target_os = "windows")]
const LOCAL_NCHITTEST_TIMEOUT_MS: u32 = 25;
#[cfg(target_os = "windows")]
const LOCAL_MINMAXINFO_TIMEOUT_MS: u32 = 30;
#[cfg(target_os = "windows")]
const HTCLIENT_CODE: i32 = 1;

/// Callback invoked when Window Snap learns a landscape app size after verified placement.
pub type LearnSizeCallback = Arc<dyn Fn(String, LearnedSize) + Send + Sync>;
/// Callback invoked when Window Snap saves or updates a per-app preset in place (HUD segment 3 or `S`).
pub type PresetSavedCallback = Arc<dyn Fn(String, SnapPreset) + Send + Sync>;
/// Optional callback for user-facing diagnostic notices.
pub type NoticeCallback = Arc<dyn Fn(String) + Send + Sync>;
/// Callback routing snapped bounds `(left, top, right, bottom)` for PrismBar's own desktop windows
/// (`explorer*`, `task_manager`, `screenshot_editor`) onto the main thread (`crate::apply_external_desktop_bounds`).
pub type OwnDesktopBoundsCallback =
    Arc<dyn Fn(&str, (i32, i32, i32, i32)) -> Result<(), String> + Send + Sync>;

/// Convenience adapter binding a live `tauri::AppHandle` to `crate::apply_external_desktop_bounds`
/// on the main thread (preserving `resizable: false` per `AD-1`/`AD-9`).
#[cfg(not(test))]
pub fn own_desktop_bounds_from_app(app: tauri::AppHandle) -> OwnDesktopBoundsCallback {
    Arc::new(move |label, rect_tuple| {
        let app_inner = app.clone();
        let label_owned = label.to_string();
        app.run_on_main_thread(move || {
            let _ = crate::apply_external_desktop_bounds(&app_inner, &label_owned, rect_tuple);
        })
        .map_err(|e| format!("Не удалось обновить окно PrismBar: {e}"))
    })
}

/// Async completion posted from the lazy Helper RPC worker thread back to `prismbar-snap`.
#[derive(Debug)]
pub enum HelperCompletion {
    QueryTarget {
        request_id: u64,
        hwnd: isize,
        probe: Option<TargetProbe>,
    },
    SnapFailed {
        hwnd: isize,
        message: String,
    },
}

enum HelperRpcJob {
    SyncSnapMode(u8),
    QuerySnapTarget {
        request_id: u64,
        hwnd: isize,
        pid: u32,
        tid: u32,
        dpi: u32,
    },
    SnapWindow {
        hwnd: isize,
        pid: u32,
        create_time: u64,
        frame: SnapRect,
        restore_if_maximized: bool,
        square_corners: bool,
    },
    RestoreWindowCorners(Vec<CornerEntry>),
    SetWindowPlacementSafe {
        hwnd: isize,
        pid: u32,
        create_time: u64,
        placement: PlacementDto,
    },
    Shutdown,
}

/// Lazy FIFO background worker running Elevated Helper pipe RPCs off the `prismbar-snap` thread.
/// Spawns zero threads until an elevated window interaction actually occurs.
struct HelperRpcWorker {
    tx: Option<mpsc::Sender<HelperRpcJob>>,
    join: Option<JoinHandle<()>>,
}

impl Default for HelperRpcWorker {
    fn default() -> Self {
        Self {
            tx: None,
            join: None,
        }
    }
}

impl HelperRpcWorker {
    fn enqueue(
        &mut self,
        helper: &SnapHelperClient,
        completions: &Arc<Mutex<VecDeque<HelperCompletion>>>,
        sink_hwnd: isize,
        job: HelperRpcJob,
    ) {
        if self.tx.is_none() {
            let (tx, rx) = mpsc::channel::<HelperRpcJob>();
            let helper_clone = helper.clone();
            let comp_clone = Arc::clone(completions);
            if let Ok(handle) = thread::Builder::new()
                .name("prismbar-snap-rpc".to_string())
                .spawn(move || {
                    run_helper_rpc_worker(helper_clone, rx, comp_clone, sink_hwnd);
                })
            {
                self.tx = Some(tx);
                self.join = Some(handle);
            }
        }
        if let Some(tx) = self.tx.as_ref() {
            let _ = tx.send(job);
        }
    }

    fn shutdown(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(HelperRpcJob::Shutdown);
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for HelperRpcWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn post_helper_completion(
    completions: &Arc<Mutex<VecDeque<HelperCompletion>>>,
    sink_hwnd: isize,
    item: HelperCompletion,
) {
    {
        let mut q = completions.lock().unwrap_or_else(|e| e.into_inner());
        q.push_back(item);
    }
    #[cfg(target_os = "windows")]
    if sink_hwnd != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(sink_hwnd as *mut c_void),
                WM_APP_HELPER_RESULT,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = sink_hwnd;
}

fn run_helper_rpc_worker(
    helper: SnapHelperClient,
    rx: mpsc::Receiver<HelperRpcJob>,
    completions: Arc<Mutex<VecDeque<HelperCompletion>>>,
    sink_hwnd: isize,
) {
    while let Ok(job) = rx.recv() {
        match job {
            HelperRpcJob::Shutdown => break,
            HelperRpcJob::SyncSnapMode(mode) => {
                helper.sync_elevated_snap_mode(mode);
            }
            HelperRpcJob::QuerySnapTarget {
                request_id,
                hwnd,
                pid,
                tid,
                dpi,
            } => {
                let probe = match helper.query_snap_target(hwnd, pid) {
                    Ok(info) => {
                        let identity = identity::resolve(hwnd);
                        let frame = snap_rect_to_pixel_rect(info.frame);
                        let placement = query_window_placement_dto(hwnd, frame, info.zoomed);
                        let hit_test = info.hit_test.unwrap_or(0);
                        Some(TargetProbe {
                            snapshot: WindowSnapshot {
                                hwnd,
                                pid,
                                tid,
                                create_time: info.create_time,
                                bounds: frame,
                                placement,
                                route: TargetRoute::ElevatedExternal,
                                zoomed: info.zoomed,
                            },
                            identity,
                            min_w: info.min_w.max(1),
                            min_h: info.min_h.max(1),
                            border_px: info.border_px.clamp(1, 4),
                            resizable: info.thick_frame,
                            hit_test,
                            dpi,
                        })
                    }
                    Err(_) => None,
                };
                post_helper_completion(
                    &completions,
                    sink_hwnd,
                    HelperCompletion::QueryTarget {
                        request_id,
                        hwnd,
                        probe,
                    },
                );
            }
            HelperRpcJob::SnapWindow {
                hwnd,
                pid,
                create_time,
                frame,
                restore_if_maximized,
                square_corners,
            } => {
                if let Err(err) = helper.snap_window(
                    hwnd,
                    pid,
                    create_time,
                    frame,
                    restore_if_maximized,
                    square_corners,
                ) {
                    post_helper_completion(
                        &completions,
                        sink_hwnd,
                        HelperCompletion::SnapFailed {
                            hwnd,
                            message: format!(
                                "Не удалось разместить окно администратора: {}",
                                err.to_russian_message()
                            ),
                        },
                    );
                }
            }
            HelperRpcJob::RestoreWindowCorners(entries) => {
                if !entries.is_empty() {
                    let _ = helper.restore_window_corners(entries);
                }
            }
            HelperRpcJob::SetWindowPlacementSafe {
                hwnd,
                pid,
                create_time,
                placement,
            } => {
                let _ = helper.set_window_placement_safe(hwnd, pid, create_time, placement);
            }
        }
    }
}

/// Real Win32 implementation of [`SnapPlatform`].
pub struct Win32SnapPlatform {
    pub overlay: SnapOverlay,
    displays: Vec<DisplayInfo>,
    helper: Option<SnapHelperClient>,
    helper_worker: HelperRpcWorker,
    helper_completions: Arc<Mutex<VecDeque<HelperCompletion>>>,
    sink_hwnd: isize,
    on_own_bounds: Option<OwnDesktopBoundsCallback>,
    on_learn: Option<LearnSizeCallback>,
    on_preset_saved: Option<PresetSavedCallback>,
    on_notice: Option<NoticeCallback>,
    tracked_medium_corners: Vec<CornerJournalEntry>,
    tracked_elevated_corners: Vec<CornerEntry>,
    next_request_id: u64,
}

impl Default for Win32SnapPlatform {
    fn default() -> Self {
        Self {
            overlay: SnapOverlay::new(),
            displays: Vec::new(),
            helper: None,
            helper_worker: HelperRpcWorker::default(),
            helper_completions: Arc::new(Mutex::new(VecDeque::new())),
            sink_hwnd: 0,
            on_own_bounds: None,
            on_learn: None,
            on_preset_saved: None,
            on_notice: None,
            tracked_medium_corners: Vec::new(),
            tracked_elevated_corners: Vec::new(),
            next_request_id: 1,
        }
    }
}

impl std::fmt::Debug for Win32SnapPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Win32SnapPlatform")
            .field("displays", &self.displays.len())
            .field("helper_attached", &self.helper.is_some())
            .field("sink_hwnd", &self.sink_hwnd)
            .field("medium_corners", &self.tracked_medium_corners.len())
            .field("elevated_corners", &self.tracked_elevated_corners.len())
            .finish()
    }
}

impl Win32SnapPlatform {
    pub fn new(
        sink_hwnd: isize,
        helper: Option<SnapHelperClient>,
        on_own_bounds: Option<OwnDesktopBoundsCallback>,
        on_learn: Option<LearnSizeCallback>,
        on_preset_saved: Option<PresetSavedCallback>,
        on_notice: Option<NoticeCallback>,
    ) -> Self {
        let mut p = Self {
            sink_hwnd,
            helper,
            on_own_bounds,
            on_learn,
            on_preset_saved,
            on_notice,
            ..Default::default()
        };
        p.refresh_displays();
        p
    }

    pub fn set_helper(&mut self, helper: Option<SnapHelperClient>) {
        self.helper = helper;
    }

    pub fn set_own_desktop_bounds_callback(&mut self, cb: Option<OwnDesktopBoundsCallback>) {
        self.on_own_bounds = cb;
    }

    pub fn set_on_learn(&mut self, on_learn: Option<LearnSizeCallback>) {
        self.on_learn = on_learn;
    }

    pub fn set_on_preset_saved(&mut self, on_preset_saved: Option<PresetSavedCallback>) {
        self.on_preset_saved = on_preset_saved;
    }

    pub fn set_on_notice(&mut self, on_notice: Option<NoticeCallback>) {
        self.on_notice = on_notice;
    }

    pub fn refresh_displays(&mut self) {
        #[cfg(target_os = "windows")]
        {
            self.displays = snapshot_displays();
        }
    }

    pub fn drain_helper_completions(&mut self) -> Vec<HelperCompletion> {
        let mut q = self
            .helper_completions
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect()
    }

    pub fn on_display_change(&mut self) {
        self.refresh_displays();
        self.overlay.on_display_change();
    }

    pub fn trim_overlay_if_idle(&mut self) -> bool {
        self.overlay.trim_if_idle(std::time::Instant::now())
    }

    pub fn has_active_gpu_lease(&self) -> bool {
        self.overlay.has_active_gpu_lease()
    }

    pub fn shutdown(&mut self) {
        self.restore_all_corners();
        self.overlay.trim_resources();
        self.helper_worker.shutdown();
    }

    fn display_info_to_snap_monitor(d: &DisplayInfo) -> SnapMonitor {
        SnapMonitor {
            hmonitor: d.hmonitor,
            desk: d.desk,
            work: d.work,
            dpi: d.dpi,
            scale: d.scale,
            text_scale: d.text_scale,
            refresh_hz: d.refresh_hz,
            adapter_luid: d.adapter.0,
        }
    }

    #[cfg(target_os = "windows")]
    fn resolve_monitor_from_hmonitor(&self, hmon: HMONITOR) -> Option<SnapMonitor> {
        let raw = hmon.0 as isize;
        if raw == 0 {
            return None;
        }
        if let Some(d) = display_by_hmonitor(&self.displays, raw) {
            return Some(Self::display_info_to_snap_monitor(d));
        }
        // Fallback direct Win32 query if display topology changed before WM_DISPLAYCHANGE arrived.
        unsafe {
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
                return None;
            }
            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            let dpi = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
                && dpi_x >= 48
            {
                dpi_x
            } else {
                96
            };
            let text_scale = crate::win_shell::windows_text_scale_factor() as f32;
            Some(SnapMonitor {
                hmonitor: raw,
                desk: PixelRect::new(
                    mi.rcMonitor.left,
                    mi.rcMonitor.top,
                    mi.rcMonitor.right,
                    mi.rcMonitor.bottom,
                ),
                work: PixelRect::new(
                    mi.rcWork.left,
                    mi.rcWork.top,
                    mi.rcWork.right,
                    mi.rcWork.bottom,
                ),
                dpi,
                scale: dpi as f32 / 96.0,
                text_scale,
                refresh_hz: 60.0,
                adapter_luid: 0,
            })
        }
    }
}

impl SnapPlatform for Win32SnapPlatform {
    fn cursor_pos(&self) -> Option<(i32, i32)> {
        crate::win_shell::current_cursor_pos()
    }

    fn is_lbutton_down(&self) -> bool {
        crate::win_shell::is_primary_mouse_button_down()
    }

    fn is_window_alive(&self, hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        #[cfg(target_os = "windows")]
        unsafe {
            IsWindow(HWND(hwnd as *mut c_void)).as_bool()
        }
        #[cfg(not(target_os = "windows"))]
        false
    }

    fn window_frame(&self, hwnd: isize) -> Option<PixelRect> {
        query_window_frame(hwnd)
    }

    fn is_window_zoomed(&self, hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        #[cfg(target_os = "windows")]
        unsafe {
            IsZoomed(HWND(hwnd as *mut c_void)).as_bool()
        }
        #[cfg(not(target_os = "windows"))]
        false
    }

    fn is_window_iconic(&self, hwnd: isize) -> bool {
        if hwnd == 0 {
            return false;
        }
        #[cfg(target_os = "windows")]
        unsafe {
            IsIconic(HWND(hwnd as *mut c_void)).as_bool()
        }
        #[cfg(not(target_os = "windows"))]
        false
    }

    fn same_window(&self, snap: &WindowSnapshot) -> bool {
        if snap.hwnd == 0 {
            return false;
        }
        #[cfg(target_os = "windows")]
        unsafe {
            let h = HWND(snap.hwnd as *mut c_void);
            if !IsWindow(h).as_bool() {
                return false;
            }
            let mut pid = 0u32;
            let tid = GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != snap.pid || tid != snap.tid {
                return false;
            }
            if snap.create_time != 0 {
                if let Some(actual_ct) = query_process_create_time(pid) {
                    if actual_ct != snap.create_time {
                        return false;
                    }
                } else if snap.route != TargetRoute::ElevatedExternal {
                    // For medium/own targets, inability to read create_time means process exited.
                    return false;
                }
            }
            true
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = snap;
            false
        }
    }

    fn is_eligible(&self, hwnd: isize, allow_own_desktop: bool) -> bool {
        is_hwnd_eligible(hwnd, allow_own_desktop)
    }

    fn classify_route(&self, hwnd: isize) -> Option<TargetRoute> {
        classify_hwnd_route(hwnd)
    }

    fn resolve_identity(&self, hwnd: isize) -> AppIdentity {
        identity::resolve(hwnd)
    }

    fn helper_ready(&self) -> bool {
        self.helper.as_ref().is_some_and(SnapHelperClient::is_ready)
    }

    fn monitor_at_point(&self, x: i32, y: i32) -> Option<SnapMonitor> {
        #[cfg(target_os = "windows")]
        unsafe {
            let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            self.resolve_monitor_from_hmonitor(hmon)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (x, y);
            None
        }
    }

    fn monitor_for_window(&self, hwnd: isize) -> Option<SnapMonitor> {
        if hwnd == 0 {
            return None;
        }
        #[cfg(target_os = "windows")]
        unsafe {
            let hmon = MonitorFromWindow(HWND(hwnd as *mut c_void), MONITOR_DEFAULTTONEAREST);
            self.resolve_monitor_from_hmonitor(hmon)
        }
        #[cfg(not(target_os = "windows"))]
        None
    }

    fn monitor_for_rect(&self, rect: PixelRect) -> Option<SnapMonitor> {
        #[cfg(target_os = "windows")]
        unsafe {
            let r = RECT {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            };
            let hmon = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
            self.resolve_monitor_from_hmonitor(hmon)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = rect;
            None
        }
    }

    fn query_target(
        &mut self,
        hwnd: isize,
        route: &TargetRoute,
        cursor_pt: (i32, i32),
    ) -> TargetQueryOutcome {
        #[cfg(target_os = "windows")]
        {
            match route {
                TargetRoute::ElevatedExternal => {
                    let Some(helper) = self.helper.clone() else {
                        return TargetQueryOutcome::Rejected;
                    };
                    if !helper.is_ready() {
                        return TargetQueryOutcome::Rejected;
                    }
                    let (pid, tid) = query_window_pid_tid(hwnd);
                    if pid == 0 {
                        return TargetQueryOutcome::Rejected;
                    }
                    let dpi = query_window_dpi(hwnd);
                    let request_id = self.next_request_id;
                    self.next_request_id = self.next_request_id.wrapping_add(1).max(1);
                    self.helper_worker.enqueue(
                        &helper,
                        &self.helper_completions,
                        self.sink_hwnd,
                        HelperRpcJob::QuerySnapTarget {
                            request_id,
                            hwnd,
                            pid,
                            tid,
                            dpi,
                        },
                    );
                    TargetQueryOutcome::PendingAsync(request_id)
                }
                TargetRoute::MediumExternal | TargetRoute::OwnDesktop { .. } => {
                    let Some(snapshot) = self.snapshot_window(hwnd, route) else {
                        return TargetQueryOutcome::Rejected;
                    };
                    let identity = identity::resolve(hwnd);
                    let dpi = query_window_dpi(hwnd);
                    let (min_w, min_h, resizable, hit_test) = match route {
                        TargetRoute::OwnDesktop { label } => {
                            let scale = dpi as f32 / 96.0;
                            let (mw, mh) = if label == SCREENSHOT_EDITOR_LABEL {
                                ((720.0 * scale).round() as i32, (480.0 * scale).round() as i32)
                            } else {
                                (
                                    (DESKTOP_WINDOW_MIN_WIDTH_LOGICAL as f32 * scale).round() as i32,
                                    (DESKTOP_WINDOW_MIN_HEIGHT_LOGICAL as f32 * scale).round() as i32,
                                )
                            };
                            let ht = query_local_nchittest(hwnd, cursor_pt).unwrap_or(HTCLIENT_CODE);
                            (mw.max(1), mh.max(1), true, ht)
                        }
                        _ => {
                            let (mw, mh) = query_local_min_size(hwnd);
                            let thick = query_window_has_thickframe(hwnd);
                            let ht = query_local_nchittest(hwnd, cursor_pt).unwrap_or(0);
                            (mw, mh, thick, ht)
                        }
                    };
                    let border_px = query_visible_frame_border_px(hwnd);
                    TargetQueryOutcome::Ready(TargetProbe {
                        snapshot,
                        identity,
                        min_w,
                        min_h,
                        border_px,
                        resizable,
                        hit_test,
                        dpi,
                    })
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (hwnd, route, cursor_pt);
            TargetQueryOutcome::Rejected
        }
    }

    fn snapshot_window(&self, hwnd: isize, route: &TargetRoute) -> Option<WindowSnapshot> {
        #[cfg(target_os = "windows")]
        unsafe {
            if hwnd == 0 {
                return None;
            }
            let h = HWND(hwnd as *mut c_void);
            if !IsWindow(h).as_bool() {
                return None;
            }
            let (pid, tid) = query_window_pid_tid(hwnd);
            if pid == 0 {
                return None;
            }
            let bounds = query_window_frame(hwnd)?;
            let zoomed = IsZoomed(h).as_bool();
            let placement = query_window_placement_dto(hwnd, bounds, zoomed);
            let create_time = query_process_create_time(pid).unwrap_or(0);
            Some(WindowSnapshot {
                hwnd,
                pid,
                tid,
                create_time,
                bounds,
                placement,
                route: route.clone(),
                zoomed,
            })
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (hwnd, route);
            None
        }
    }

    fn measure_picker_layout(
        &mut self,
        monitor: &SnapMonitor,
        labels: &[String; 4],
    ) -> PickerLayout {
        self.overlay.measure_picker_layout(monitor, labels)
    }

    fn monotonic_ms(&self) -> u64 {
        #[cfg(target_os = "windows")]
        unsafe {
            GetTickCount64()
        }
        #[cfg(not(target_os = "windows"))]
        {
            0
        }
    }

    fn set_medium_snap_mode(&mut self, mode: u8) {
        SNAP_MODE.store(mode, Ordering::Release);
    }

    fn set_helper_snap_mode(&mut self, mode: u8) {
        if let Some(helper) = self.helper.clone() {
            self.helper_worker.enqueue(
                &helper,
                &self.helper_completions,
                self.sink_hwnd,
                HelperRpcJob::SyncSnapMode(mode),
            );
        }
    }

    fn set_overlay_session_active(&mut self, active: bool) {
        set_overlay_active_bit(OVERLAY_BIT_SNAP, active);
    }

    fn render_overlay(&mut self, spec: &OverlayFrameSpec) {
        self.overlay.render(spec);
    }

    fn tick_overlay_animation(&mut self) {
        self.overlay.tick_animation();
    }

    fn hide_overlay(&mut self) {
        self.overlay.hide();
    }

    fn warm_overlay(&mut self, monitor: &SnapMonitor) {
        self.overlay.warm(monitor);
    }

    fn restore_window(&mut self, snap: &WindowSnapshot) -> bool {
        #[cfg(target_os = "windows")]
        {
            if snap.hwnd == 0 {
                return false;
            }
            match &snap.route {
                TargetRoute::OwnDesktop { .. } => {
                    crate::win_shell::restore_zoomed_window(snap.hwnd);
                    true
                }
                TargetRoute::MediumExternal => unsafe {
                    ShowWindowAsync(HWND(snap.hwnd as *mut c_void), SW_RESTORE).as_bool()
                },
                TargetRoute::ElevatedExternal => true,
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = snap;
            false
        }
    }

    fn apply_bounds(
        &mut self,
        snap: &WindowSnapshot,
        target: PixelRect,
        restore_if_maximized: bool,
        square_corners: bool,
    ) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        match &snap.route {
            TargetRoute::OwnDesktop { label } => {
                let rect_tuple = (target.left, target.top, target.right, target.bottom);
                if let Some(cb) = self.on_own_bounds.as_ref() {
                    cb(label, rect_tuple)?;
                } else {
                    if crate::win_shell::is_window_zoomed(snap.hwnd) {
                        crate::win_shell::restore_zoomed_window(snap.hwnd);
                    }
                    crate::win_shell::set_window_bounds_atomic(
                        snap.hwnd,
                        target.left,
                        target.top,
                        target.width(),
                        target.height(),
                        false,
                    );
                }
                Ok(())
            }
            TargetRoute::ElevatedExternal => {
                let Some(helper) = self.helper.clone() else {
                    return Err(
                        "Для окна администратора нужен подключённый помощник PrismBar".to_string(),
                    );
                };
                if !helper.is_ready() {
                    return Err(
                        "Для окна администратора нужен подключённый помощник PrismBar".to_string(),
                    );
                }
                if square_corners
                    && !self
                        .tracked_elevated_corners
                        .iter()
                        .any(|e| e.hwnd == snap.hwnd && e.expected_pid == snap.pid)
                {
                    let orig_pref =
                        query_window_corner_pref(snap.hwnd).unwrap_or(DWMWCP_DEFAULT_U32);
                    self.tracked_elevated_corners.push(CornerEntry {
                        hwnd: snap.hwnd,
                        expected_pid: snap.pid,
                        expected_create_time: snap.create_time,
                        pref: orig_pref,
                    });
                }
                self.helper_worker.enqueue(
                    &helper,
                    &self.helper_completions,
                    self.sink_hwnd,
                    HelperRpcJob::SnapWindow {
                        hwnd: snap.hwnd,
                        pid: snap.pid,
                        create_time: snap.create_time,
                        frame: pixel_rect_to_snap_rect(target),
                        restore_if_maximized,
                        square_corners,
                    },
                );
                Ok(())
            }
            TargetRoute::MediumExternal => {
                let h = HWND(snap.hwnd as *mut c_void);
                let Some(outer) = query_window_outer_rect(snap.hwnd) else {
                    return Err("Целевое окно больше не существует".to_string());
                };
                let frame = query_window_frame(snap.hwnd).unwrap_or(outer);
                let comp = compute_compensated_outer_rect(
                    pixel_rect_to_snap_rect(target),
                    pixel_rect_to_snap_rect(outer),
                    pixel_rect_to_snap_rect(frame),
                );
                unsafe {
                    SetWindowPos(
                        h,
                        HWND::default(),
                        comp.x,
                        comp.y,
                        comp.w,
                        comp.h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                    )
                    .map_err(|e| {
                        if e.code() == E_ACCESSDENIED {
                            "Windows не разрешила изменить это окно. Для окна администратора включи помощник PrismBar."
                                .to_string()
                        } else {
                            format!("Не удалось разместить окно: {e}")
                        }
                    })?;
                }
                Ok(())
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (snap, target, restore_if_maximized, square_corners);
            Err("Поддерживается только в Windows".to_string())
        }
    }

    fn restore_window_placement(&mut self, snap: &WindowSnapshot) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        match &snap.route {
            TargetRoute::OwnDesktop { .. } => self.apply_bounds(snap, snap.bounds, false, false),
            TargetRoute::ElevatedExternal => {
                let Some(helper) = self.helper.clone() else {
                    return Err(
                        "Для отмены размещения окна администратора нужен помощник PrismBar"
                            .to_string(),
                    );
                };
                self.helper_worker.enqueue(
                    &helper,
                    &self.helper_completions,
                    self.sink_hwnd,
                    HelperRpcJob::SetWindowPlacementSafe {
                        hwnd: snap.hwnd,
                        pid: snap.pid,
                        create_time: snap.create_time,
                        placement: snap.placement,
                    },
                );
                Ok(())
            }
            TargetRoute::MediumExternal => {
                let allowed_mask =
                    WPF_SETMINPOSITION.0 | WPF_RESTORETOMAXIMIZED.0 | WPF_ASYNCWINDOWPLACEMENT.0;
                let wp = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    flags: WINDOWPLACEMENT_FLAGS(
                        (snap.placement.flags & allowed_mask) | WPF_ASYNCWINDOWPLACEMENT.0,
                    ),
                    showCmd: snap.placement.show_cmd,
                    ptMinPosition: POINT {
                        x: snap.placement.min_pos.0,
                        y: snap.placement.min_pos.1,
                    },
                    ptMaxPosition: POINT {
                        x: snap.placement.max_pos.0,
                        y: snap.placement.max_pos.1,
                    },
                    rcNormalPosition: RECT {
                        left: snap.placement.normal.x,
                        top: snap.placement.normal.y,
                        right: snap.placement.normal.x.saturating_add(snap.placement.normal.w),
                        bottom: snap.placement.normal.y.saturating_add(snap.placement.normal.h),
                    },
                };
                unsafe {
                    SetWindowPlacement(HWND(snap.hwnd as *mut c_void), &wp)
                        .map_err(|e| format!("Не удалось восстановить положение окна: {e}"))?;
                }
                Ok(())
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = snap;
            Err("Поддерживается только в Windows".to_string())
        }
    }

    fn square_corners(&mut self, snap: &WindowSnapshot) {
        if snap.hwnd == 0 || snap.route == TargetRoute::ElevatedExternal {
            return;
        }
        #[cfg(target_os = "windows")]
        {
            let already = self.tracked_medium_corners.iter().any(|e| {
                e.hwnd == snap.hwnd && e.pid == snap.pid && e.create_time == snap.create_time
            });
            if !already {
                let Some(orig_pref) = query_window_corner_pref(snap.hwnd) else {
                    return;
                };
                let entry = CornerJournalEntry {
                    hwnd: snap.hwnd,
                    pid: snap.pid,
                    create_time: snap.create_time,
                    original_pref: orig_pref,
                };
                // Record journal entry BEFORE DWM squaring so a crash between DWM call and
                // disk write can never leave an unjournaled squared corner (`L7`).
                recovery::record_squared_corner(entry.clone());
                if set_window_corner_pref(snap.hwnd, DWMWCP_DONOTROUND.0 as u32) {
                    self.tracked_medium_corners
                        .retain(|e| e.hwnd != entry.hwnd);
                    self.tracked_medium_corners.push(entry);
                } else {
                    recovery::remove_squared_corner(snap.hwnd);
                }
            } else {
                let _ = set_window_corner_pref(snap.hwnd, DWMWCP_DONOTROUND.0 as u32);
            }
        }
    }

    fn restore_corners(&mut self, hwnd: isize, route: &TargetRoute) {
        if hwnd == 0 {
            return;
        }
        match route {
            TargetRoute::ElevatedExternal => {
                if let Some(pos) = self
                    .tracked_elevated_corners
                    .iter()
                    .position(|e| e.hwnd == hwnd)
                {
                    let entry = self.tracked_elevated_corners.swap_remove(pos);
                    if let Some(helper) = self.helper.clone() {
                        self.helper_worker.enqueue(
                            &helper,
                            &self.helper_completions,
                            self.sink_hwnd,
                            HelperRpcJob::RestoreWindowCorners(vec![entry]),
                        );
                    }
                }
            }
            TargetRoute::MediumExternal | TargetRoute::OwnDesktop { .. } => {
                if let Some(pos) = self
                    .tracked_medium_corners
                    .iter()
                    .position(|e| e.hwnd == hwnd)
                {
                    let entry = self.tracked_medium_corners.swap_remove(pos);
                    let _ = recovery::restore_single_entry(&entry);
                    recovery::remove_squared_corner(hwnd);
                }
            }
        }
    }

    fn restore_all_corners(&mut self) {
        let med = std::mem::take(&mut self.tracked_medium_corners);
        for entry in &med {
            let _ = recovery::restore_single_entry(entry);
            recovery::remove_squared_corner(entry.hwnd);
        }

        let elev = std::mem::take(&mut self.tracked_elevated_corners);
        if !elev.is_empty() {
            if let Some(helper) = self.helper.clone() {
                self.helper_worker.enqueue(
                    &helper,
                    &self.helper_completions,
                    self.sink_hwnd,
                    HelperRpcJob::RestoreWindowCorners(elev),
                );
            }
        }
    }

    fn on_size_learned(&mut self, key: String, learned: LearnedSize) {
        if let Some(cb) = self.on_learn.as_ref() {
            cb(key, learned);
        }
    }

    fn on_preset_saved(&mut self, key: String, preset: SnapPreset) {
        if let Some(cb) = self.on_preset_saved.as_ref() {
            cb(key, preset);
        }
    }

    fn on_notice(&mut self, message: String) {
        if let Some(cb) = self.on_notice.as_ref() {
            cb(message);
        }
    }
}

// ======================= WIN32 WINDOW QUERY HELPERS =======================

#[cfg(target_os = "windows")]
fn query_window_pid_tid(hwnd_raw: isize) -> (u32, u32) {
    if hwnd_raw == 0 {
        return (0, 0);
    }
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(HWND(hwnd_raw as *mut c_void), Some(&mut pid)) };
    (pid, tid)
}

#[cfg(target_os = "windows")]
fn query_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

#[cfg(target_os = "windows")]
fn query_window_outer_rect(hwnd_raw: isize) -> Option<PixelRect> {
    if hwnd_raw == 0 {
        return None;
    }
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(HWND(hwnd_raw as *mut c_void), &mut r).ok()?;
        let pr = PixelRect::new(r.left, r.top, r.right, r.bottom);
        (pr.width() > 0 && pr.height() > 0).then_some(pr)
    }
}

/// Queries visible DWM extended frame bounds (`DWMWA_EXTENDED_FRAME_BOUNDS`), falling back
/// to `GetWindowRect` when DWM does not report a non-empty extended frame.
pub fn query_window_frame(hwnd_raw: isize) -> Option<PixelRect> {
    if hwnd_raw == 0 {
        return None;
    }
    #[cfg(target_os = "windows")]
    unsafe {
        let h = HWND(hwnd_raw as *mut c_void);
        if !IsWindow(h).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        let dwm_ok = DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
        .is_ok();
        if dwm_ok && r.right > r.left && r.bottom > r.top {
            return Some(PixelRect::new(r.left, r.top, r.right, r.bottom));
        }
        query_window_outer_rect(hwnd_raw)
    }
    #[cfg(not(target_os = "windows"))]
    None
}

#[cfg(target_os = "windows")]
fn query_window_dpi(hwnd_raw: isize) -> u32 {
    if hwnd_raw == 0 {
        return 96;
    }
    let dpi = unsafe { GetDpiForWindow(HWND(hwnd_raw as *mut c_void)) };
    if dpi >= 48 {
        dpi
    } else {
        96
    }
}

#[cfg(target_os = "windows")]
fn query_window_has_thickframe(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    let style = unsafe { GetWindowLongPtrW(HWND(hwnd_raw as *mut c_void), GWL_STYLE) as u32 };
    (style & WS_THICKFRAME.0) != 0
}

#[cfg(target_os = "windows")]
fn query_visible_frame_border_px(hwnd_raw: isize) -> i32 {
    if hwnd_raw == 0 {
        return 1;
    }
    let mut border: u32 = 1;
    unsafe {
        let _ = DwmGetWindowAttribute(
            HWND(hwnd_raw as *mut c_void),
            DWMWA_VISIBLE_FRAME_BORDER_THICKNESS,
            &mut border as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        );
    }
    (border as i32).clamp(1, 4)
}

#[cfg(target_os = "windows")]
fn query_local_min_size(hwnd_raw: isize) -> (i32, i32) {
    if hwnd_raw == 0 {
        return (1, 1);
    }
    unsafe {
        let h = HWND(hwnd_raw as *mut c_void);
        let mut info = MINMAXINFO::default();
        let mut res: usize = 0;
        let ok = SendMessageTimeoutW(
            h,
            WM_GETMINMAXINFO,
            WPARAM(0),
            LPARAM(&mut info as *mut MINMAXINFO as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            LOCAL_MINMAXINFO_TIMEOUT_MS,
            Some(&mut res),
        )
        .0 != 0;
        if !ok || info.ptMinTrackSize.x <= 0 || info.ptMinTrackSize.y <= 0 {
            return (1, 1);
        }
        let outer = query_window_outer_rect(hwnd_raw).unwrap_or(PixelRect::new(0, 0, 0, 0));
        let frame = query_window_frame(hwnd_raw).unwrap_or(outer);
        (
            (info.ptMinTrackSize.x - (outer.width() - frame.width())).max(1),
            (info.ptMinTrackSize.y - (outer.height() - frame.height())).max(1),
        )
    }
}

#[cfg(target_os = "windows")]
fn query_local_nchittest(hwnd_raw: isize, pt: (i32, i32)) -> Option<i32> {
    if hwnd_raw == 0 {
        return None;
    }
    let packed = ((pt.0 as i16 as u16 as u32) | ((pt.1 as i16 as u16 as u32) << 16)) as usize;
    let mut hit: usize = 0;
    let ok = unsafe {
        SendMessageTimeoutW(
            HWND(hwnd_raw as *mut c_void),
            WM_NCHITTEST,
            WPARAM(0),
            LPARAM(packed as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            LOCAL_NCHITTEST_TIMEOUT_MS,
            Some(&mut hit),
        )
        .0 != 0
    };
    ok.then_some((hit as isize) as i32)
}

#[cfg(target_os = "windows")]
fn query_window_placement_dto(hwnd_raw: isize, fallback_frame: PixelRect, zoomed: bool) -> PlacementDto {
    unsafe {
        let mut wp = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        if GetWindowPlacement(HWND(hwnd_raw as *mut c_void), &mut wp).is_ok() {
            let nr = wp.rcNormalPosition;
            let normal_rect = PixelRect::new(nr.left, nr.top, nr.right, nr.bottom);
            let normal = if normal_rect.width() > 0 && normal_rect.height() > 0 {
                pixel_rect_to_snap_rect(normal_rect)
            } else {
                pixel_rect_to_snap_rect(fallback_frame)
            };
            PlacementDto {
                show_cmd: wp.showCmd,
                normal,
                min_pos: (wp.ptMinPosition.x, wp.ptMinPosition.y),
                max_pos: (wp.ptMaxPosition.x, wp.ptMaxPosition.y),
                flags: wp.flags.0,
            }
        } else {
            PlacementDto {
                show_cmd: if zoomed { 3 } else { 1 },
                normal: pixel_rect_to_snap_rect(fallback_frame),
                min_pos: (0, 0),
                max_pos: (0, 0),
                flags: 0,
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn query_window_placement_dto(_hwnd_raw: isize, fallback_frame: PixelRect, zoomed: bool) -> PlacementDto {
    PlacementDto {
        show_cmd: if zoomed { 3 } else { 1 },
        normal: pixel_rect_to_snap_rect(fallback_frame),
        min_pos: (0, 0),
        max_pos: (0, 0),
        flags: 0,
    }
}

/// Returns `true` when `pid` is elevated (`TokenElevation != 0`) OR blocks Medium-IL
/// `OpenProcess`/`OpenProcessToken` with `E_ACCESSDENIED` (standard Windows 11 High-IL Admin DACL).
#[cfg(target_os = "windows")]
fn is_pid_elevated_or_access_denied(pid: u32) -> bool {
    unsafe {
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        let proc_h = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) if !h.is_invalid() => h,
            Err(e) if e.code() == E_ACCESSDENIED => return true,
            _ => return false,
        };

        let mut token = HANDLE::default();
        let elevated = match OpenProcessToken(proc_h, TOKEN_QUERY, &mut token) {
            Ok(()) if !token.is_invalid() => {
                let mut elev = TOKEN_ELEVATION::default();
                let mut ret_len = 0u32;
                let ok = GetTokenInformation(
                    token,
                    TokenElevation,
                    Some(&mut elev as *mut TOKEN_ELEVATION as *mut c_void),
                    size_of::<TOKEN_ELEVATION>() as u32,
                    &mut ret_len,
                )
                .is_ok();
                let _ = CloseHandle(token);
                ok && elev.TokenIsElevated != 0
            }
            Err(e) if e.code() == E_ACCESSDENIED => true,
            _ => false,
        };
        let _ = CloseHandle(proc_h);
        elevated
    }
}

/// Checks whether a live Win32 `HWND` is eligible for Window Snap (`MOVESIZESTART` / quick actions).
pub fn is_hwnd_eligible(hwnd_raw: isize, allow_own_desktop: bool) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    #[cfg(target_os = "windows")]
    unsafe {
        let h = HWND(hwnd_raw as *mut c_void);
        if !IsWindow(h).as_bool() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return false;
        }
        if GetAncestor(h, GA_ROOT) != h {
            return false;
        }
        if GetWindow(h, GW_OWNER)
            .ok()
            .is_some_and(|owner| !owner.0.is_null())
        {
            return false;
        }

        let (pid, _) = query_window_pid_tid(hwnd_raw);
        if pid == 0 {
            return false;
        }
        if pid == GetCurrentProcessId() {
            // Only registered PrismBar desktop windows (`explorer*`, `task_manager`,
            // `screenshot_editor`) are eligible; all shell chrome & native overlays are rejected.
            return allow_own_desktop && lookup_own_desktop_window(hwnd_raw).is_some();
        }

        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 || (style & WS_CHILD.0) != 0 {
            return false;
        }
        let has_caption = (style & WS_CAPTION.0) == WS_CAPTION.0
            || ((style & WS_CAPTION.0) != 0 && (style & WS_THICKFRAME.0) != 0);
        if !has_caption {
            return false;
        }

        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(
            h,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return false;
        }

        let cls = query_window_class(h);
        if is_forbidden_snap_class(&cls) || is_known_overlay_window_class(&cls) {
            return false;
        }
        true
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = allow_own_desktop;
        false
    }
}

/// Classifies a live `HWND` into `OwnDesktop`, `ElevatedExternal`, or `MediumExternal`.
pub fn classify_hwnd_route(hwnd_raw: isize) -> Option<TargetRoute> {
    if hwnd_raw == 0 {
        return None;
    }
    if let Some(own) = lookup_own_desktop_window(hwnd_raw) {
        return Some(TargetRoute::OwnDesktop { label: own.label });
    }
    #[cfg(target_os = "windows")]
    unsafe {
        let (pid, _) = query_window_pid_tid(hwnd_raw);
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        if is_pid_elevated_or_access_denied(pid) {
            Some(TargetRoute::ElevatedExternal)
        } else {
            Some(TargetRoute::MediumExternal)
        }
    }
    #[cfg(not(target_os = "windows"))]
    None
}
