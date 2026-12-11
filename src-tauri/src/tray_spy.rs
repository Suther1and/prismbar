use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, ERROR_ACCESS_DENIED, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId,
};
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NIS_HIDDEN, NOTIFY_ICON_DATA_FLAGS,
    NOTIFY_ICON_MESSAGE, NOTIFY_ICON_STATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CopyIcon, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW,
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetIconInfo, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsHungAppWindow, IsIconic,
    IsWindow, IsWindowVisible, KillTimer, PostMessageW, PostQuitMessage, PostThreadMessageW,
    RegisterClassExW, RegisterWindowMessageW, RemovePropW, SendMessageTimeoutW, SendNotifyMessageW,
    SetForegroundWindow, SetPropW, SetTimer, SetWindowPos, TranslateMessage, ASFW_ANY,
    GUITHREADINFO, GUI_INMENUMODE, GUI_POPUPMENUMODE, GWL_EXSTYLE, HICON, HMENU, HWND_BROADCAST,
    HWND_MESSAGE, HWND_TOPMOST, ICONINFO, MSG, MSGFLT_ALLOW, SMTO_ABORTIFHUNG, SMTO_NORMAL,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_ACTIVATEAPP, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU,
    WM_COPYDATA, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WM_USER, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::win_shell::wide;
use crate::windows_tracker::{hicon_to_data_url, process_exe_path};

const SPY_KEEP_TOPMOST_TIMER_ID: usize = 1;
const SPY_KEEP_TOPMOST_INTERVAL_MS: u32 = 500;
const WM_TRAY_ASYNC_NOTIFY_372: u32 = WM_USER + 372;
const SHELL_TRAY_DATA_MAGIC: i32 = 0x3475_3423;
const OWN_TASKBAR_CREATED_GUARD_MS: u64 = 3_000;
const LAST_CLICK_ANCHOR_TTL_MS: u64 = 3_000;
const NOTIFY_DEBOUNCE_MS: u64 = 120;

static SPY_RUNNING: AtomicBool = AtomicBool::new(false);
static SPY_STOP_REQUESTED: AtomicBool = AtomicBool::new(false);
static SPY_HWND: AtomicIsize = AtomicIsize::new(0);
static SPY_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static SPY_GENERATION: AtomicU64 = AtomicU64::new(0);
static TRACKED_EXPLORER_TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static TRACKED_EXPLORER_PID: AtomicU32 = AtomicU32::new(0);
static OWN_TASKBAR_CREATED_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static OWN_BROADCAST_EXPLORER_HWND: AtomicIsize = AtomicIsize::new(0);
static OWN_BROADCAST_EXPLORER_PID: AtomicU32 = AtomicU32::new(0);
static LAST_NOTIFY_EMIT_MS: AtomicU64 = AtomicU64::new(0);

pub fn is_tray_spy_running() -> bool {
    SPY_RUNNING.load(Ordering::Acquire) && !SPY_STOP_REQUESTED.load(Ordering::Acquire)
}

#[derive(Debug, Clone, Copy)]
struct ActiveTrayIconRect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    expires_at_ms: Option<u64>,
}

static SPY_LIFECYCLE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static LIVE_ICONS: OnceLock<Mutex<HashMap<String, LiveTrayIcon>>> = OnceLock::new();
static SPY_CHANGE_CB: OnceLock<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>> = OnceLock::new();
static LAST_CLICK_ANCHOR: OnceLock<Mutex<Option<(i32, i32, u64)>>> = OnceLock::new();
static ACTIVE_ICON_RECT: OnceLock<Mutex<Option<ActiveTrayIconRect>>> = OnceLock::new();
static VERSION_CACHE: OnceLock<Mutex<HashMap<String, u32>>> = OnceLock::new();
static VERSION_CACHE_LOADED: AtomicBool = AtomicBool::new(false);
static SPY_JOIN_HANDLE: OnceLock<Mutex<Option<std::thread::JoinHandle<()>>>> = OnceLock::new();
static PID_EXE_CACHE: OnceLock<Mutex<HashMap<u32, String>>> = OnceLock::new();
static TRAY_ENRICH_TX: OnceLock<std::sync::mpsc::Sender<TrayEnrichJob>> = OnceLock::new();

struct TrayEnrichJob {
    stable_id: String,
    owner_pid: u32,
    icon_handle_raw: isize,
    copied_hicon: isize,
    inferred_version: Option<u32>,
}

fn pid_exe_cache() -> &'static Mutex<HashMap<u32, String>> {
    PID_EXE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cached_pid_exe(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    pid_exe_cache()
        .lock()
        .ok()
        .and_then(|map| map.get(&pid).cloned())
}

fn resolve_and_cache_pid_exe(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    if let Some(hit) = cached_pid_exe(pid) {
        return hit;
    }
    let resolved = process_exe_path(pid)
        .or_else(|| lookup_process_exe_name_toolhelp(pid))
        .unwrap_or_default();
    if !resolved.is_empty() {
        if let Ok(mut map) = pid_exe_cache().lock() {
            if map.len() >= 512 {
                map.clear();
            }
            map.insert(pid, resolved.clone());
        }
    }
    resolved
}

fn enqueue_tray_enrich_job(job: TrayEnrichJob) {
    let tx = TRAY_ENRICH_TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<TrayEnrichJob>();
        let _ = std::thread::Builder::new()
            .name("prismbar-tray-enrich".to_string())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let exe_path = resolve_and_cache_pid_exe(job.owner_pid);
                    let (icon_url, icon_px) = if job.copied_hicon != 0 {
                        let h = HICON(job.copied_hicon as *mut c_void);
                        let px = measure_hicon_native_px(h);
                        let url = hicon_to_data_url(h, 64);
                        unsafe {
                            let _ = DestroyIcon(h);
                        }
                        (url, px)
                    } else {
                        (None, 0)
                    };

                    let mut version_to_persist: Option<(String, Option<String>, u32, u32)> = None;
                    let mut changed = false;

                    if let Ok(mut map) = live_icons_store().lock() {
                        if let Some(entry) = map.get_mut(&job.stable_id) {
                            if !exe_path.is_empty() && entry.exe_path != exe_path {
                                entry.exe_path = exe_path;
                                changed = true;
                            }
                            if entry.version == 0 && !entry.exe_path.is_empty() {
                                if let Some(cached_v) = lookup_cached_tray_version(
                                    &entry.exe_path,
                                    entry.guid.as_deref(),
                                    entry.uid,
                                ) {
                                    entry.version =
                                        merge_tray_icon_version(entry.version, Some(cached_v));
                                }
                            }
                            if job.inferred_version.is_some_and(|v| v > 0)
                                && !entry.exe_path.is_empty()
                            {
                                version_to_persist = Some((
                                    entry.exe_path.clone(),
                                    entry.guid.clone(),
                                    entry.uid,
                                    entry.version,
                                ));
                            }
                            if let Some(url) = icon_url {
                                entry.icon_handle = job.icon_handle_raw;
                                entry.icon_native_px = icon_px;
                                entry.icon_data_url = Some(url);
                                changed = true;
                            }
                        }
                    }

                    if let Some((persist_exe, persist_guid, persist_uid, persist_v)) =
                        version_to_persist
                    {
                        persist_cached_tray_version_async(
                            &persist_exe,
                            persist_guid.as_deref(),
                            persist_uid,
                            persist_v,
                        );
                    }
                    if changed {
                        emit_change_debounced();
                    }
                }
            });
        tx
    });
    if let Err(err) = tx.send(job) {
        let h = err.0.copied_hicon;
        if h != 0 {
            unsafe {
                let _ = DestroyIcon(HICON(h as *mut c_void));
            }
        }
    }
}

fn spy_lifecycle_lock() -> &'static Mutex<()> {
    SPY_LIFECYCLE_LOCK.get_or_init(|| Mutex::new(()))
}

fn live_icons_store() -> &'static Mutex<HashMap<String, LiveTrayIcon>> {
    LIVE_ICONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn spy_change_cb_store() -> &'static Mutex<Option<Arc<dyn Fn() + Send + Sync>>> {
    SPY_CHANGE_CB.get_or_init(|| Mutex::new(None))
}

fn last_click_anchor_store() -> &'static Mutex<Option<(i32, i32, u64)>> {
    LAST_CLICK_ANCHOR.get_or_init(|| Mutex::new(None))
}

fn active_icon_rect_store() -> &'static Mutex<Option<ActiveTrayIconRect>> {
    ACTIVE_ICON_RECT.get_or_init(|| Mutex::new(None))
}

fn version_cache_store() -> &'static Mutex<HashMap<String, u32>> {
    VERSION_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn tray_versions_file_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|d| d.join("PrismBar").join("tray_versions.json"))
}

fn ensure_version_cache_loaded() {
    if VERSION_CACHE_LOADED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let Some(path) = tray_versions_file_path() else {
        return;
    };
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return;
    };
    if let Ok(parsed) = serde_json::from_str::<HashMap<String, u32>>(&raw) {
        if let Ok(mut cache) = version_cache_store().lock() {
            for (k, v) in parsed {
                if v > 0 && v <= 4 {
                    cache.entry(k).or_insert(v);
                }
            }
        }
    }
}

/// Builds a stable persistence key `(exe_basename_lower, guid_or_uid)` for remembering a tray
/// app's observed `NOTIFYICON_VERSION` across `TaskbarCreated` replays and app restarts.
pub fn tray_version_cache_key(exe_path: &str, guid: Option<&str>, uid: u32) -> Option<String> {
    let base = std::path::Path::new(exe_path.trim())
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if base.is_empty() {
        return None;
    }
    if let Some(g) = guid.map(str::trim).filter(|s| !s.is_empty()) {
        Some(format!("{base}|guid:{}", g.to_ascii_lowercase()))
    } else {
        Some(format!("{base}|uid:{uid}"))
    }
}

fn lookup_cached_tray_version(exe_path: &str, guid: Option<&str>, uid: u32) -> Option<u32> {
    ensure_version_cache_loaded();
    let key = tray_version_cache_key(exe_path, guid, uid)?;
    version_cache_store()
        .lock()
        .ok()
        .and_then(|map| map.get(&key).copied())
}

fn persist_cached_tray_version_async(exe_path: &str, guid: Option<&str>, uid: u32, version: u32) {
    if version == 0 || version > 4 {
        return;
    }
    ensure_version_cache_loaded();
    let Some(key) = tray_version_cache_key(exe_path, guid, uid) else {
        return;
    };
    let snapshot_to_save = if let Ok(mut map) = version_cache_store().lock() {
        let prev = map.get(&key).copied().unwrap_or(0);
        if prev == version {
            None
        } else {
            map.insert(key, version);
            Some(map.clone())
        }
    } else {
        None
    };
    let Some(snapshot) = snapshot_to_save else {
        return;
    };
    // Serialize disk writes so rapid NIM_SETVERSION updates never race on the temp file.
    static VERSION_SAVE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    std::thread::spawn(move || {
        let _guard = VERSION_SAVE_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let Some(path) = tray_versions_file_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&snapshot) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    });
}

/// Sets the active physical screen rectangle of a right-clicked tray icon so `Shell_NotifyIconGetRect`
/// (`dwData == 3`, used by Electron `tray.getBounds()`) receives exact bounds throughout the menu session.
pub fn set_active_tray_icon_rect(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    ttl_ms: Option<u64>,
) {
    if right <= left || bottom <= top {
        return;
    }
    let expires_at_ms = ttl_ms.map(|ttl| now_epoch_ms().saturating_add(ttl));
    if let Ok(mut slot) = active_icon_rect_store().lock() {
        *slot = Some(ActiveTrayIconRect {
            left,
            top,
            right,
            bottom,
            expires_at_ms,
        });
    }
}

pub fn clear_active_tray_icon_rect() {
    if let Ok(mut slot) = active_icon_rect_store().lock() {
        *slot = None;
    }
}

fn current_active_tray_icon_rect() -> Option<(i32, i32, i32, i32)> {
    let now = now_epoch_ms();
    if let Ok(mut slot) = active_icon_rect_store().lock() {
        if let Some(r) = *slot {
            if r.expires_at_ms.is_none_or(|exp| now <= exp) {
                return Some((r.left, r.top, r.right, r.bottom));
            }
            *slot = None;
        }
    }
    None
}

/// Infers `NOTIFYICON_VERSION` from an incoming `Shell_NotifyIcon` message.
/// `NIF_SHOWTIP` (`0x80`) is defined exclusively for `NOTIFYICON_VERSION_4` (Qt/Telegram, WinUI),
/// recovering v4 even if an app's initial `NIM_SETVERSION(4)` raced past our spy window.
#[inline]
pub fn infer_tray_icon_version(
    action: NOTIFY_ICON_MESSAGE,
    flags: NOTIFY_ICON_DATA_FLAGS,
    version_or_timeout: u32,
) -> Option<u32> {
    if action == NIM_SETVERSION {
        Some(version_or_timeout.min(4))
    } else if (flags.0 & NIF_SHOWTIP.0) != 0 {
        Some(4)
    } else {
        None
    }
}

fn spy_join_handle_store() -> &'static Mutex<Option<std::thread::JoinHandle<()>>> {
    SPY_JOIN_HANDLE.get_or_init(|| Mutex::new(None))
}

pub(crate) fn lookup_process_exe_name_toolhelp(target_pid: u32) -> Option<String> {
    if target_pid == 0 {
        return None;
    }
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return None;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = None;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                if entry.th32ProcessID == target_pid {
                    let nul = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..nul])
                        .trim()
                        .to_string();
                    if !name.is_empty() {
                        found = Some(name);
                    }
                    break;
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Normalizes related multi-binary tray families (e.g. NVIDIA `NVDisplay.Container.exe` <-> `nvcontainer.exe`,
/// MagicPods `MagicPodsService.exe` <-> `MagicPodsUI.exe`) so registry/live matching and popup tracking work
/// seamlessly across service/UI process pairs.
pub fn tray_exe_bases_match(a: &str, b: &str) -> bool {
    let ba = std::path::Path::new(a.trim())
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(a.trim())
        .to_ascii_lowercase();
    let bb = std::path::Path::new(b.trim())
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(b.trim())
        .to_ascii_lowercase();
    if ba.is_empty() || bb.is_empty() {
        return false;
    }
    if ba == bb {
        return true;
    }
    let is_nv = |s: &str| s == "nvdisplay.container.exe" || s == "nvcontainer.exe";
    let is_mp = |s: &str| s == "magicpodsservice.exe" || s == "magicpodsui.exe";
    (is_nv(&ba) && is_nv(&bb)) || (is_mp(&ba) && is_mp(&bb))
}

/// Collects all live PIDs belonging to the same tray application family as `(target_pid, exe_path)`
/// so multi-process apps (Electron, Battle.net, MagicPodsService/UI, NVIDIA containers) are treated
/// as one foreground/popup unit during native tray menu sessions.
pub fn collect_related_tray_pids(target_pid: u32, exe_path: &str) -> Vec<u32> {
    let mut pids = Vec::new();
    if target_pid != 0 {
        pids.push(target_pid);
    }
    let seed_name = if !exe_path.trim().is_empty() {
        exe_path.trim().to_string()
    } else {
        lookup_process_exe_name_toolhelp(target_pid).unwrap_or_default()
    };
    if seed_name.is_empty() {
        return pids;
    }
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pids;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                if pid != 0 && !pids.contains(&pid) {
                    let nul = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                    if tray_exe_bases_match(&name, &seed_name) {
                        pids.push(pid);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    pids
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ======================= WIRE STRUCTS & PURE HELPERS =======================

/// Exact 32-bit wire layout of `NOTIFYICONDATAW` sent inside `WM_COPYDATA` (`dwData == 1`)
/// by `shell32.dll!Shell_NotifyIconW` on 64-bit Windows 10/11 (handles are 32-bit `u32`).
#[repr(C)]
#[derive(Clone, Copy)]
struct RawNotifyIconData {
    cb_size: u32,
    window_handle: u32,
    uid: u32,
    flags: NOTIFY_ICON_DATA_FLAGS,
    callback_message: u32,
    icon_handle: u32,
    tooltip: [u16; 128],
    state: NOTIFY_ICON_STATE,
    state_mask: NOTIFY_ICON_STATE,
    info: [u16; 256],
    version_or_timeout: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid_item: GUID,
    balloon_icon_handle: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ShellTrayMessage {
    magic_number: i32,
    message_type: u32,
    icon_data: RawNotifyIconData,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WinNotifyIconIdentifier {
    magic_number: i32,
    message: i32,
    cb_size: i32,
    padding: i32,
    window_handle: u32,
    uid: u32,
    guid_item: GUID,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TrayClickAction {
    RightClick,
    LeftClick,
    LeftDoubleClick,
    MiddleClick,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveTrayIcon {
    pub stable_id: String,
    pub window_handle: isize,
    pub uid: u32,
    pub guid: Option<String>,
    pub callback_message: u32,
    pub version: u32,
    pub tooltip: String,
    pub icon_handle: isize,
    pub icon_native_px: u32,
    pub icon_data_url: Option<String>,
    pub is_visible: bool,
    pub owner_pid: u32,
    pub exe_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayActionDispatchResult {
    Delivered,
    NeedsElevatedHelper {
        hwnd: isize,
        expected_pid: u32,
        callback_msg: u32,
        uid: u32,
        version: u32,
        cursor_x: i32,
        cursor_y: i32,
        action: TrayClickAction,
    },
    Failed(String),
    NotFound,
}

/// Sign-safe Win32 `MAKELPARAM`/`MAKEWPARAM` coordinate packer (handles negative multi-monitor
/// coordinates without clobbering the upper 16 bits).
pub fn pack_i16_pair_to_usize(low: i32, high: i32) -> usize {
    let lo = (low as i16) as u16 as usize;
    let hi = (high as i16) as u16 as usize;
    lo | (hi << 16)
}

/// Computes `(wparam, lparam)` for a Windows notification area callback message according to
/// Microsoft's `Shell_NotifyIcon` v0..v3 vs `NOTIFYICON_VERSION_4` specification.
pub fn build_tray_callback_params(
    uid: u32,
    version: u32,
    message: u32,
    cursor_x: i32,
    cursor_y: i32,
) -> (usize, isize) {
    if version >= 4 {
        let wp = pack_i16_pair_to_usize(cursor_x, cursor_y);
        let lp = pack_i16_pair_to_usize(message as i32, uid as i32) as isize;
        (wp, lp)
    } else {
        (uid as usize, message as isize)
    }
}

/// Returns the ordered Win32 mouse/context messages to deliver for `action` & `version`.
pub fn tray_messages_for_action(action: TrayClickAction, version: u32) -> Vec<u32> {
    let mut msgs = match action {
        TrayClickAction::RightClick => vec![WM_RBUTTONDOWN, WM_RBUTTONUP],
        TrayClickAction::LeftClick => vec![WM_LBUTTONDOWN, WM_LBUTTONUP],
        TrayClickAction::LeftDoubleClick => vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP],
        TrayClickAction::MiddleClick => vec![WM_MBUTTONDOWN, WM_MBUTTONUP],
    };
    if version >= 3 {
        match action {
            TrayClickAction::RightClick => msgs.push(WM_CONTEXTMENU),
            TrayClickAction::LeftClick | TrayClickAction::LeftDoubleClick => msgs.push(NIN_SELECT),
            TrayClickAction::MiddleClick => {}
        }
    }
    msgs
}

fn format_guid(guid: &GUID) -> Option<String> {
    if *guid == GUID::default() {
        return None;
    }
    Some(format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[0],
        guid.data4[1],
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7],
    ))
}

fn make_stable_id(guid: Option<&str>, hwnd: isize, uid: u32) -> String {
    if let Some(g) = guid.filter(|s| !s.is_empty()) {
        format!("guid:{g}")
    } else {
        format!("hwnd:{hwnd}:{uid}")
    }
}

fn extract_utf16_z(slice: &[u16]) -> String {
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..len])
        .replace('\r', "")
        .trim()
        .to_string()
}

/// Safely copies a variable-length `COPYDATASTRUCT` (`dwData == 1`) into a zeroed `ShellTrayMessage`
/// so legacy V1/V2/V3 `NOTIFYICONDATA` senders shorter than 956 bytes never cause out-of-bounds reads.
unsafe fn parse_shell_tray_message(copy_data: &COPYDATASTRUCT) -> Option<ShellTrayMessage> {
    const MIN_LEN: usize = 8 + 24; // magic + message_type + cb_size..icon_handle
    let cb = copy_data.cbData as usize;
    if copy_data.lpData.is_null() || cb < MIN_LEN {
        return None;
    }
    let mut msg: ShellTrayMessage = std::mem::zeroed();
    let to_copy = cb.min(std::mem::size_of::<ShellTrayMessage>());
    std::ptr::copy_nonoverlapping(
        copy_data.lpData as *const u8,
        &mut msg as *mut ShellTrayMessage as *mut u8,
        to_copy,
    );
    if msg.magic_number != SHELL_TRAY_DATA_MAGIC {
        return None;
    }
    Some(msg)
}

// ======================= REAL EXPLORER Shell_TrayWnd FINDER =======================

/// Finds `explorer.exe`'s REAL `Shell_TrayWnd`, strictly skipping PrismBar's own hidden
/// `TraySpy` window and any third-party `Shell_TrayWnd` processes (never returning a non-Explorer window).
pub fn find_real_explorer_shell_tray_hwnd() -> Option<HWND> {
    let own_pid = unsafe { GetCurrentProcessId() };
    let own_spy_raw = SPY_HWND.load(Ordering::Acquire);
    let cls_w = wide("Shell_TrayWnd");

    unsafe {
        let mut cursor = HWND::default();
        for _ in 0..32 {
            let Ok(next) = FindWindowExW(
                HWND::default(),
                cursor,
                PCWSTR(cls_w.as_ptr()),
                PCWSTR::null(),
            ) else {
                break;
            };
            if next.0.is_null() {
                break;
            }
            cursor = next;
            if next.0 as isize == own_spy_raw {
                continue;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(next, Some(&mut pid));
            if pid == 0 || pid == own_pid {
                continue;
            }
            if let Some(exe) = process_exe_path(pid) {
                let base = std::path::Path::new(&exe)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                if base.eq_ignore_ascii_case("explorer.exe") {
                    return Some(next);
                }
            }
        }
    }
    None
}

fn current_real_explorer_tray_identity() -> Option<(isize, u32)> {
    let tray = find_real_explorer_shell_tray_hwnd()?;
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(tray, Some(&mut pid));
    }
    (pid != 0).then_some((tray.0 as isize, pid))
}

/// Returns `true` ONLY while our own synthetic `TaskbarCreated` broadcast is in flight AND
/// `explorer.exe`'s real `Shell_TrayWnd` HWND & PID remain identical (so a genuine concurrent
/// Explorer crash/restart is NEVER falsely swallowed).
pub fn is_own_taskbar_created_broadcast_active() -> bool {
    if now_epoch_ms() >= OWN_TASKBAR_CREATED_UNTIL_MS.load(Ordering::Acquire) {
        return false;
    }
    let expected_hwnd = OWN_BROADCAST_EXPLORER_HWND.load(Ordering::Acquire);
    let expected_pid = OWN_BROADCAST_EXPLORER_PID.load(Ordering::Acquire);
    if expected_hwnd == 0 || expected_pid == 0 {
        return false;
    }
    current_real_explorer_tray_identity()
        .is_some_and(|(hwnd, pid)| hwnd == expected_hwnd && pid == expected_pid)
}

// ======================= TRAY SPY WINDOW & LIFECYCLE =======================

fn measure_hicon_native_px(hicon: HICON) -> u32 {
    if hicon.0.is_null() {
        return 0;
    }
    unsafe {
        let mut info = ICONINFO::default();
        if GetIconInfo(hicon, &mut info).is_err() {
            return 0;
        }
        let mut px = 0u32;
        let bmp_handle = if !info.hbmColor.0.is_null() {
            info.hbmColor
        } else {
            info.hbmMask
        };
        if !bmp_handle.0.is_null() {
            let mut bm = BITMAP::default();
            if GetObjectW(
                bmp_handle,
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bm as *mut BITMAP as *mut c_void),
            ) > 0
            {
                px = bm.bmWidth.unsigned_abs();
            }
        }
        if !info.hbmColor.0.is_null() {
            let _ = DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.0.is_null() {
            let _ = DeleteObject(info.hbmMask);
        }
        px
    }
}

fn emit_change_debounced() {
    let now = now_epoch_ms();
    let prev = LAST_NOTIFY_EMIT_MS.load(Ordering::Acquire);
    if now.saturating_sub(prev) < NOTIFY_DEBOUNCE_MS {
        return;
    }
    if LAST_NOTIFY_EMIT_MS
        .compare_exchange(prev, now, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let cb = spy_change_cb_store()
        .lock()
        .ok()
        .and_then(|g| g.clone());
    if let Some(f) = cb {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(NOTIFY_DEBOUNCE_MS));
            f();
        });
    }
}

fn find_matching_key_locked(
    map: &HashMap<String, LiveTrayIcon>,
    guid: Option<&str>,
    hwnd: isize,
    uid: u32,
) -> Option<String> {
    if let Some(g) = guid {
        let key = format!("guid:{g}");
        if map.contains_key(&key) {
            return Some(key);
        }
        if let Some((k, _)) = map.iter().find(|(_, v)| v.guid.as_deref() == Some(g)) {
            return Some(k.clone());
        }
    }
    if hwnd != 0 {
        let key = format!("hwnd:{hwnd}:{uid}");
        if map.contains_key(&key) {
            return Some(key);
        }
        if let Some((k, _)) = map
            .iter()
            .find(|(_, v)| v.window_handle == hwnd && v.uid == uid)
        {
            return Some(k.clone());
        }
    }
    None
}

/// Sign-extends a 32-bit wire handle from `NOTIFYICONDATAW` (`WM_COPYDATA`) to a 64-bit Win32 handle.
#[inline]
pub const fn sign_extend_win32_handle(raw: u32) -> isize {
    raw as i32 as isize
}

/// Preserves known `NOTIFYICON_VERSION` > 0 across subsequent `NIM_ADD`/`NIM_MODIFY`/`NIM_SETVERSION(0)`
/// replays so tray apps are never silently downgraded from v4 to legacy v0.
#[inline]
pub const fn merge_tray_icon_version(existing: u32, incoming: Option<u32>) -> u32 {
    match incoming {
        Some(v) if v > 0 || existing == 0 => v,
        _ => existing,
    }
}

fn apply_shell_tray_message(msg: &ShellTrayMessage) {
    let own_pid = unsafe { GetCurrentProcessId() };
    let data = &msg.icon_data;
    let hwnd_raw = sign_extend_win32_handle(data.window_handle);
    let uid = data.uid;
    let flags = data.flags;
    let guid = if (flags.0 & NIF_GUID.0) != 0 {
        format_guid(&data.guid_item)
    } else {
        None
    };

    let mut owner_pid = 0u32;
    if hwnd_raw != 0 {
        unsafe {
            GetWindowThreadProcessId(HWND(hwnd_raw as *mut c_void), Some(&mut owner_pid));
        }
    }
    if owner_pid == own_pid {
        return;
    }

    let action = NOTIFY_ICON_MESSAGE(msg.message_type);
    if action == NIM_DELETE {
        let removed = if let Ok(mut map) = live_icons_store().lock() {
            if let Some(key) = find_matching_key_locked(&map, guid.as_deref(), hwnd_raw, uid) {
                map.remove(&key).is_some()
            } else {
                false
            }
        } else {
            false
        };
        if removed {
            emit_change_debounced();
        }
        return;
    }

    if action != NIM_ADD && action != NIM_MODIFY && action != NIM_SETVERSION {
        return;
    }

    // Extract live HICON immediately BEFORE returning from WM_COPYDATA because many apps call
    // DestroyIcon(hIcon) as soon as Shell_NotifyIconW returns! Also measure its native bitmap size
    // so tiny 16x16 tray icons never replace PrismBar's crisp 64px app icons.
    // Keep WM_COPYDATA non-blocking: duplicate HICON via CopyIcon (microseconds) so it survives
    // the sender's immediate DestroyIcon, then offload PNG encoding + pid->exe resolution to our
    // single ordered background worker thread.
    let icon_handle_raw = sign_extend_win32_handle(data.icon_handle);
    let copied_hicon_raw = if action != NIM_SETVERSION
        && (flags.0 & NIF_ICON.0) != 0
        && data.icon_handle != 0
    {
        let hicon = HICON(icon_handle_raw as *mut c_void);
        unsafe { CopyIcon(hicon).map(|h| h.0 as isize).unwrap_or(0) }
    } else {
        0
    };

    let tooltip_opt = if action != NIM_SETVERSION && (flags.0 & NIF_TIP.0) != 0 {
        Some(extract_utf16_z(&data.tooltip))
    } else {
        None
    };

    let callback_opt = if action != NIM_SETVERSION && (flags.0 & NIF_MESSAGE.0) != 0 {
        Some(data.callback_message)
    } else {
        None
    };

    let inferred_version_opt =
        infer_tray_icon_version(action, flags, data.version_or_timeout);

    let state_visible_opt = if action != NIM_SETVERSION
        && (flags.0 & NIF_STATE.0) != 0
        && (data.state_mask.0 & NIS_HIDDEN.0) != 0
    {
        Some((data.state.0 & NIS_HIDDEN.0) == 0)
    } else {
        None
    };

    let cached_exe = cached_pid_exe(owner_pid).unwrap_or_default();
    let mut target_stable_id: Option<String> = None;
    let mut needs_exe_lookup = false;

    let changed = if let Ok(mut map) = live_icons_store().lock() {
        if let Some(existing_key) = find_matching_key_locked(&map, guid.as_deref(), hwnd_raw, uid) {
            if let Some(entry) = map.get_mut(&existing_key) {
                if hwnd_raw != 0 {
                    entry.window_handle = hwnd_raw;
                    entry.uid = uid;
                }
                if let Some(g) = guid.clone() {
                    entry.guid = Some(g);
                }
                if let Some(cb) = callback_opt {
                    entry.callback_message = cb;
                }
                if !cached_exe.is_empty() && entry.exe_path.is_empty() {
                    entry.exe_path = cached_exe.clone();
                }
                let cached_v = if inferred_version_opt.is_none()
                    && entry.version == 0
                    && !entry.exe_path.is_empty()
                {
                    lookup_cached_tray_version(&entry.exe_path, entry.guid.as_deref(), entry.uid)
                } else {
                    None
                };
                entry.version = merge_tray_icon_version(
                    entry.version,
                    inferred_version_opt.or(cached_v),
                );
                if let Some(tip) = tooltip_opt {
                    if !tip.is_empty() {
                        entry.tooltip = tip;
                    }
                }
                if let Some(vis) = state_visible_opt {
                    entry.is_visible = vis;
                }
                if owner_pid != 0 {
                    entry.owner_pid = owner_pid;
                }
                needs_exe_lookup = owner_pid != 0 && entry.exe_path.is_empty();
            }
            target_stable_id = Some(existing_key);
            true
        } else if hwnd_raw != 0 || guid.is_some() {
            let stable_id = make_stable_id(guid.as_deref(), hwnd_raw, uid);
            let initial_version = inferred_version_opt
                .or_else(|| {
                    (!cached_exe.is_empty())
                        .then(|| lookup_cached_tray_version(&cached_exe, guid.as_deref(), uid))
                        .flatten()
                })
                .unwrap_or(0);
            needs_exe_lookup = owner_pid != 0 && cached_exe.is_empty();
            let entry = LiveTrayIcon {
                stable_id: stable_id.clone(),
                window_handle: hwnd_raw,
                uid,
                guid: guid.clone(),
                callback_message: callback_opt.unwrap_or(0),
                version: initial_version,
                tooltip: tooltip_opt.unwrap_or_default(),
                icon_handle: icon_handle_raw,
                icon_native_px: 0,
                icon_data_url: None,
                is_visible: state_visible_opt.unwrap_or(true),
                owner_pid,
                exe_path: cached_exe,
            };
            map.insert(stable_id.clone(), entry);
            target_stable_id = Some(stable_id);
            true
        } else {
            false
        }
    } else {
        false
    };

    if let Some(stable_id) = target_stable_id {
        if copied_hicon_raw != 0
            || needs_exe_lookup
            || inferred_version_opt.is_some_and(|v| v > 0)
        {
            enqueue_tray_enrich_job(TrayEnrichJob {
                stable_id,
                owner_pid,
                icon_handle_raw,
                copied_hicon: copied_hicon_raw,
                inferred_version: inferred_version_opt,
            });
        }
    } else if copied_hicon_raw != 0 {
        unsafe {
            let _ = DestroyIcon(HICON(copied_hicon_raw as *mut c_void));
        }
    }

    if changed {
        emit_change_debounced();
    }
}

fn forward_to_real_explorer_tray(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let cached_raw = TRACKED_EXPLORER_TRAY_HWND.load(Ordering::Acquire);
    let real_tray = if cached_raw != 0
        && unsafe { IsWindow(HWND(cached_raw as *mut c_void)).as_bool() }
    {
        Some(HWND(cached_raw as *mut c_void))
    } else {
        find_real_explorer_shell_tray_hwnd()
    };
    let Some(real_tray) = real_tray else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    unsafe {
        if msg == WM_TRAY_ASYNC_NOTIFY_372 || msg > WM_USER {
            let _ = PostMessageW(real_tray, msg, wparam, lparam);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        } else {
            let mut result: usize = 0;
            let ok = SendMessageTimeoutW(
                real_tray,
                msg,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG | SMTO_NORMAL,
                120,
                Some(&mut result),
            );
            if ok.0 != 0 {
                LRESULT(result as isize)
            } else {
                LRESULT(0)
            }
        }
    }
}

fn recent_tray_anchor_point() -> Option<(i32, i32)> {
    let now = now_epoch_ms();
    if let Ok(guard) = last_click_anchor_store().lock() {
        if let Some((x, y, ts)) = *guard {
            if now.saturating_sub(ts) <= LAST_CLICK_ANCHOR_TTL_MS {
                return Some((x, y));
            }
        }
    }
    None
}

unsafe extern "system" fn tray_spy_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            let _ = KillTimer(hwnd, SPY_KEEP_TOPMOST_TIMER_ID);
            let prop_w = wide("TaskbandHWND");
            let _ = RemovePropW(hwnd, PCWSTR(prop_w.as_ptr()));
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            SPY_HWND.store(0, Ordering::SeqCst);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == SPY_KEEP_TOPMOST_TIMER_ID {
                let tracked_hwnd = TRACKED_EXPLORER_TRAY_HWND.load(Ordering::Acquire);
                let tracked_pid = TRACKED_EXPLORER_PID.load(Ordering::Acquire);
                let explorer_restarted_or_gone = tracked_hwnd != 0
                    && tracked_pid != 0
                    && current_real_explorer_tray_identity()
                        .is_none_or(|(h, p)| h != tracked_hwnd || p != tracked_pid);
                if explorer_restarted_or_gone
                    || SPY_STOP_REQUESTED.load(Ordering::Acquire)
                    || crate::win_shell::is_restore_in_progress()
                    || !crate::win_shell::is_native_taskbar_hidden()
                {
                    let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                    return LRESULT(0);
                }
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let Some(copy_data) = (lparam.0 as *const COPYDATASTRUCT).as_ref() else {
                    return LRESULT(0);
                };
                match copy_data.dwData {
                    1 => {
                        let parsed = parse_shell_tray_message(copy_data);
                        let mut is_nim_add = false;
                        let mut nim_add_owner_hwnd: isize = 0;
                        let mut icon_already_live = false;
                        let mut force_modify_readd = false;
                        if let Some(ref tray_msg) = parsed {
                            let action = NOTIFY_ICON_MESSAGE(tray_msg.message_type);
                            let owner_hwnd =
                                sign_extend_win32_handle(tray_msg.icon_data.window_handle);
                            let guid = if (tray_msg.icon_data.flags.0 & NIF_GUID.0) != 0 {
                                format_guid(&tray_msg.icon_data.guid_item)
                            } else {
                                None
                            };
                            if action == NIM_ADD {
                                is_nim_add = true;
                                nim_add_owner_hwnd = owner_hwnd;
                                icon_already_live =
                                    live_icons_store().lock().ok().is_some_and(|map| {
                                        find_matching_key_locked(
                                            &map,
                                            guid.as_deref(),
                                            nim_add_owner_hwnd,
                                            tray_msg.icon_data.uid,
                                        )
                                        .is_some()
                                    });
                            } else if action == NIM_MODIFY
                                && is_own_taskbar_created_broadcast_active()
                                && owner_hwnd != 0
                            {
                                let incoming_has_cb =
                                    (tray_msg.icon_data.flags.0 & NIF_MESSAGE.0) != 0
                                        && tray_msg.icon_data.callback_message != 0;
                                let existing_has_cb =
                                    live_icons_store().lock().ok().is_some_and(|map| {
                                        find_matching_key_locked(
                                            &map,
                                            guid.as_deref(),
                                            owner_hwnd,
                                            tray_msg.icon_data.uid,
                                        )
                                        .and_then(|k| map.get(&k))
                                        .is_some_and(|e| e.callback_message != 0)
                                    });
                                // Apps like SecurityHealthSystray probe with NIM_MODIFY (without
                                // NIF_MESSAGE) on TaskbarCreated and only call NIM_ADD when
                                // NIM_MODIFY returns FALSE. Return FALSE once during our synthetic
                                // broadcast while callback_message is unknown so they emit NIM_ADD.
                                if !incoming_has_cb && !existing_has_cb {
                                    force_modify_readd = true;
                                }
                            }
                            apply_shell_tray_message(tray_msg);
                        }
                        let fwd = forward_to_real_explorer_tray(hwnd, msg, wparam, lparam);
                        if force_modify_readd {
                            return LRESULT(0);
                        }
                        // Explorer rejects duplicate NIM_ADD with FALSE (0) during our synthetic
                        // TaskbarCreated re-capture (or when an icon is already live). Return TRUE
                        // (1) so Qt/Electron/Win32/.NET apps proceed to NIM_SETVERSION(4) and
                        // never self-delete with NIM_DELETE.
                        if is_nim_add
                            && fwd.0 == 0
                            && (is_own_taskbar_created_broadcast_active() || icon_already_live)
                            && nim_add_owner_hwnd != 0
                            && IsWindow(HWND(nim_add_owner_hwnd as *mut c_void)).as_bool()
                        {
                            return LRESULT(1);
                        }
                        fwd
                    }
                    3 => {
                        if !copy_data.lpData.is_null()
                            && (copy_data.cbData as usize)
                                >= std::mem::size_of::<WinNotifyIconIdentifier>()
                        {
                            let ident = &*(copy_data.lpData as *const WinNotifyIconIdentifier);
                            if let Some((left, top, right, bottom)) = current_active_tray_icon_rect()
                            {
                                match ident.message {
                                    1 => {
                                        return LRESULT(pack_i16_pair_to_usize(left, top) as isize);
                                    }
                                    2 => {
                                        return LRESULT(
                                            pack_i16_pair_to_usize(right, bottom) as isize,
                                        );
                                    }
                                    _ => {}
                                }
                            }
                            if let Some((cx, cy)) = recent_tray_anchor_point() {
                                match ident.message {
                                    1 => {
                                        return LRESULT(pack_i16_pair_to_usize(
                                            cx.saturating_sub(12),
                                            cy.saturating_sub(12),
                                        ) as isize);
                                    }
                                    2 => {
                                        return LRESULT(pack_i16_pair_to_usize(
                                            cx.saturating_add(12),
                                            cy.saturating_add(12),
                                        ) as isize);
                                    }
                                    _ => {}
                                }
                            }
                        }
                        forward_to_real_explorer_tray(hwnd, msg, wparam, lparam)
                    }
                    _ => forward_to_real_explorer_tray(hwnd, msg, wparam, lparam),
                }
            }));
            res.unwrap_or(LRESULT(0))
        }
        _ => {
            if msg == WM_ACTIVATEAPP || msg == WM_COMMAND || msg >= WM_USER {
                forward_to_real_explorer_tray(hwnd, msg, wparam, lparam)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
    }
}

/// Arms the 1500ms synthetic `TaskbarCreated` guard window tied to `explorer.exe`'s current
/// `Shell_TrayWnd` identity so both Medium-IL and High-IL (Elevated Helper) broadcasts are
/// recognized as PrismBar's own re-capture and never mistaken for an Explorer crash/restart.
pub fn arm_own_taskbar_created_guard() -> bool {
    if !SPY_RUNNING.load(Ordering::Acquire)
        || SPY_STOP_REQUESTED.load(Ordering::Acquire)
        || crate::win_shell::is_restore_in_progress()
    {
        return false;
    }
    let Some((exp_hwnd, exp_pid)) = current_real_explorer_tray_identity() else {
        return false;
    };
    OWN_BROADCAST_EXPLORER_HWND.store(exp_hwnd, Ordering::Release);
    OWN_BROADCAST_EXPLORER_PID.store(exp_pid, Ordering::Release);
    OWN_TASKBAR_CREATED_UNTIL_MS.store(
        now_epoch_ms().saturating_add(OWN_TASKBAR_CREATED_GUARD_MS),
        Ordering::Release,
    );
    true
}

/// Broadcasts `TaskbarCreated` to all top-level windows AND every `HWND_MESSAGE` message-only
/// window (such as NVIDIA `NotificationIconWindowClass`, Qt/WPF/.NET message sinks, which
/// `HWND_BROADCAST` skips). Uses non-blocking `SendNotifyMessageW` so hung apps never stall us.
pub fn broadcast_taskbar_created_raw() {
    unsafe {
        let msg_w = wide("TaskbarCreated");
        let msg = RegisterWindowMessageW(PCWSTR(msg_w.as_ptr()));
        if msg == 0 {
            return;
        }
        let own_pid = GetCurrentProcessId();
        let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));

        let mut cursor = HWND::default();
        for _ in 0..4096 {
            let Ok(next) = FindWindowExW(
                HWND_MESSAGE,
                cursor,
                PCWSTR::null(),
                PCWSTR::null(),
            ) else {
                break;
            };
            if next.0.is_null() {
                break;
            }
            cursor = next;
            let mut pid = 0u32;
            GetWindowThreadProcessId(next, Some(&mut pid));
            if pid != 0 && pid == own_pid {
                continue;
            }
            let _ = SendNotifyMessageW(next, msg, WPARAM(0), LPARAM(0));
        }
    }
}

/// Broadcasts a guarded `TaskbarCreated` notification so running tray apps re-register their live
/// `(hWnd, uID, uCallbackMessage, HICON, tooltip)` directly with `TraySpy` without touching
/// `explorer.exe` memory (`AD-2`).
pub fn broadcast_guarded_taskbar_created() {
    if arm_own_taskbar_created_guard() {
        broadcast_taskbar_created_raw();
    }
}

/// Starts the hidden `Shell_TrayWnd` spy window while PrismBar owns the taskbar (`hide_native`).
/// Synchronized via `SPY_LIFECYCLE_LOCK` + readiness handshake so `stop_tray_spy()` can never race
/// with `CreateWindowExW` and leave an orphan `Shell_TrayWnd` behind.
pub fn start_tray_spy<F>(on_change: F)
where
    F: Fn() + Send + Sync + 'static,
{
    if let Ok(mut slot) = spy_change_cb_store().lock() {
        *slot = Some(Arc::new(on_change));
    }
    start_tray_spy_with_existing_callback();
}

pub fn start_tray_spy_with_existing_callback() {
    ensure_version_cache_loaded();
    let _lifecycle = spy_lifecycle_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if crate::win_shell::is_restore_in_progress() || !crate::win_shell::is_native_taskbar_hidden() {
        return;
    }
    if SPY_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let my_gen = SPY_GENERATION.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
    SPY_STOP_REQUESTED.store(false, Ordering::SeqCst);
    if let Some((exp_hwnd, exp_pid)) = current_real_explorer_tray_identity() {
        TRACKED_EXPLORER_TRAY_HWND.store(exp_hwnd, Ordering::SeqCst);
        TRACKED_EXPLORER_PID.store(exp_pid, Ordering::SeqCst);
    } else {
        TRACKED_EXPLORER_TRAY_HWND.store(0, Ordering::SeqCst);
        TRACKED_EXPLORER_PID.store(0, Ordering::SeqCst);
    }

    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<bool>(1);

    let spawn_res = std::thread::Builder::new()
        .name("prismbar-tray-spy".to_string())
        .spawn(move || unsafe {
            struct SpyGuard;
            impl Drop for SpyGuard {
                fn drop(&mut self) {
                    SPY_HWND.store(0, Ordering::SeqCst);
                    SPY_THREAD_ID.store(0, Ordering::SeqCst);
                    SPY_RUNNING.store(false, Ordering::SeqCst);
                }
            }
            let _guard = SpyGuard;
            SPY_THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);

            if SPY_STOP_REQUESTED.load(Ordering::Acquire) {
                let _ = ready_tx.send(false);
                return;
            }

            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let cls_w = wide("Shell_TrayWnd");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(tray_spy_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: PCWSTR(cls_w.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);

            let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                PCWSTR(cls_w.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                let _ = ready_tx.send(false);
                return;
            };

            SPY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
            if SPY_STOP_REQUESTED.load(Ordering::Acquire) {
                let _ = DestroyWindow(hwnd);
                let _ = ready_tx.send(false);
                return;
            }

            let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
            let prop_w = wide("TaskbandHWND");
            let _ = SetPropW(hwnd, PCWSTR(prop_w.as_ptr()), HANDLE(hwnd.0));
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = SetTimer(
                hwnd,
                SPY_KEEP_TOPMOST_TIMER_ID,
                SPY_KEEP_TOPMOST_INTERVAL_MS,
                None,
            );

            let _ = ready_tx.send(true);

            // Delay the initial TaskbarCreated broadcast slightly so our message pump is live
            // before apps reply synchronously with WM_COPYDATA(NIM_ADD).
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(120));
                if SPY_GENERATION.load(Ordering::Acquire) == my_gen {
                    broadcast_guarded_taskbar_created();
                }
            });

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

    match spawn_res {
        Ok(handle) => {
            let _ = ready_rx.recv_timeout(Duration::from_millis(400));
            if let Ok(mut slot) = spy_join_handle_store().lock() {
                *slot = Some(handle);
            }
        }
        Err(_) => {
            SPY_RUNNING.store(false, Ordering::SeqCst);
        }
    }
}

/// Immediately destroys the hidden `Shell_TrayWnd` spy window and clears stale icon cache so
/// `explorer.exe`'s native taskbar never suffers a duplicate `Shell_TrayWnd` collision.
pub fn stop_tray_spy() {
    let _lifecycle = spy_lifecycle_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    SPY_STOP_REQUESTED.store(true, Ordering::SeqCst);
    SPY_GENERATION.fetch_add(1, Ordering::SeqCst);

    let raw = SPY_HWND.load(Ordering::Acquire);
    let tid = SPY_THREAD_ID.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut c_void), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    } else if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }

    let handle_opt = spy_join_handle_store()
        .lock()
        .ok()
        .and_then(|mut g| g.take());
    if let Some(handle) = handle_opt {
        let deadline = Instant::now() + Duration::from_millis(1_500);
        while SPY_RUNNING.load(Ordering::Acquire) && Instant::now() < deadline {
            let cur_hwnd = SPY_HWND.load(Ordering::Acquire);
            if cur_hwnd != 0 {
                unsafe {
                    let _ =
                        PostMessageW(HWND(cur_hwnd as *mut c_void), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !SPY_RUNNING.load(Ordering::Acquire) {
            let _ = handle.join();
        } else if let Ok(mut slot) = spy_join_handle_store().lock() {
            *slot = Some(handle);
        }
    }

    if let Ok(mut map) = live_icons_store().lock() {
        map.clear();
    }
    // Re-advertise TaskbarCreated after our spy HWND is gone so apps cleanly re-register back
    // with native explorer.exe when PrismBar exits or restores the Windows taskbar.
    if raw != 0 || tid != 0 {
        broadcast_taskbar_created_raw();
    }
}

/// Non-blocking emergency teardown for panic hooks and `Ctrl+Alt+Shift+Esc`.
pub fn stop_tray_spy_nonblocking() {
    SPY_STOP_REQUESTED.store(true, Ordering::SeqCst);
    SPY_GENERATION.fetch_add(1, Ordering::SeqCst);
    let raw = SPY_HWND.load(Ordering::Acquire);
    let tid = SPY_THREAD_ID.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut c_void), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    } else if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

// ======================= LIVE SNAPSHOT & DIRECT CLICK DISPATCH =======================

/// Returns all currently alive, visible captured tray icons (automatically pruning dead HWNDs).
pub fn snapshot_live_tray_icons() -> Vec<LiveTrayIcon> {
    let mut out = Vec::new();
    if let Ok(mut map) = live_icons_store().lock() {
        map.retain(|_, icon| {
            icon.window_handle == 0
                || unsafe { IsWindow(HWND(icon.window_handle as *mut c_void)).as_bool() }
        });
        for icon in map.values() {
            if icon.is_visible && icon.window_handle != 0 && icon.callback_message != 0 {
                out.push(icon.clone());
            }
        }
    }
    out.sort_by(|a, b| a.stable_id.cmp(&b.stable_id));
    out
}

fn lookup_live_icon(
    tray_icon_id: Option<&str>,
    pid: u32,
    exe_path: &str,
    name: &str,
) -> Option<LiveTrayIcon> {
    let mut map = live_icons_store().lock().ok()?;
    map.retain(|_, icon| {
        icon.window_handle == 0
            || unsafe { IsWindow(HWND(icon.window_handle as *mut c_void)).as_bool() }
    });

    if let Some(id) = tray_icon_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(icon) = map.get(id) {
            if icon.window_handle != 0 && icon.callback_message != 0 {
                return Some(icon.clone());
            }
        }
    }

    if pid != 0 {
        if let Some(icon) = map
            .values()
            .find(|i| i.is_visible && i.owner_pid == pid && i.callback_message != 0)
        {
            return Some(icon.clone());
        }
    }

    let target_exe = exe_path.trim().to_lowercase();
    if !target_exe.is_empty() {
        if let Some(icon) = map.values().find(|i| {
            if !i.is_visible || i.callback_message == 0 {
                return false;
            }
            let low = i.exe_path.trim().to_lowercase();
            low == target_exe || tray_exe_bases_match(&low, &target_exe)
        }) {
            return Some(icon.clone());
        }
    }

    let target_name = name.trim().to_lowercase();
    if target_name.len() >= 3 {
        if let Some(icon) = map.values().find(|i| {
            i.is_visible
                && i.callback_message != 0
                && i.tooltip.trim().to_lowercase().contains(&target_name)
        }) {
            return Some(icon.clone());
        }
    }

    None
}

/// Resolves a live captured tray icon's validated `(owner_hwnd, live_pid)` without dispatching a click.
/// Allows callers to grant foreground cleanly from the UI thread (or helper) before invoking the menu.
pub fn resolve_live_icon_target(
    tray_icon_id: Option<&str>,
    pid: u32,
    exe_path: &str,
    name: &str,
) -> Option<(isize, u32)> {
    let icon = lookup_live_icon(tray_icon_id, pid, exe_path, name)?;
    let hwnd = HWND(icon.window_handle as *mut c_void);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let mut live_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut live_pid));
        if live_pid == 0 || (icon.owner_pid != 0 && live_pid != icon.owner_pid) {
            return None;
        }
        Some((icon.window_handle, live_pid))
    }
}

/// Snapshot of pre-existing visible `#32768` menus, visible target-PID top-level windows, and
/// foreground HWND taken BEFORE transferring focus or posting a tray RMB callback.
#[derive(Debug, Clone)]
pub struct TrayPopupBaseline {
    pub existing_menus: HashSet<isize>,
    pub existing_target_windows: HashSet<isize>,
    pub fg_before: isize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisiblePopupWindow {
    pub hwnd: isize,
    pub is_menu_class: bool,
    pub is_topmost: bool,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl VisiblePopupWindow {
    #[inline]
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// Enumerates all currently visible `#32768` system menus and visible non-minimized top-level
/// windows belonging to any PID in `target_pids` (works across IL boundaries including High-IL apps).
pub fn enumerate_visible_tray_popups_for_pids(target_pids: &[u32]) -> Vec<VisiblePopupWindow> {
    struct ScanCtx<'a> {
        target_pids: &'a [u32],
        out: Vec<VisiblePopupWindow>,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut ScanCtx<'_>);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut cls_buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut cls_buf);
        let raw = hwnd.0 as isize;
        let is_menu_class = len > 0 && {
            let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
            cls == "#32768"
        };
        if is_menu_class {
            let mut rc = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rc);
            let is_topmost =
                (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0;
            ctx.out.push(VisiblePopupWindow {
                hwnd: raw,
                is_menu_class: true,
                is_topmost,
                left: rc.left,
                top: rc.top,
                right: rc.right,
                bottom: rc.bottom,
            });
            return BOOL(1);
        }
        if !ctx.target_pids.is_empty() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 && ctx.target_pids.contains(&pid) {
                let mut rc = RECT::default();
                if GetWindowRect(hwnd, &mut rc).is_ok()
                    && rc.right.saturating_sub(rc.left) >= 24
                    && rc.bottom.saturating_sub(rc.top) >= 16
                {
                    let is_topmost =
                        (GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0;
                    ctx.out.push(VisiblePopupWindow {
                        hwnd: raw,
                        is_menu_class: false,
                        is_topmost,
                        left: rc.left,
                        top: rc.top,
                        right: rc.right,
                        bottom: rc.bottom,
                    });
                }
            }
        }
        BOOL(1)
    }

    let mut ctx = ScanCtx {
        target_pids,
        out: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.out
}

pub fn enumerate_visible_tray_popups(target_pid: u32) -> Vec<VisiblePopupWindow> {
    if target_pid == 0 {
        enumerate_visible_tray_popups_for_pids(&[])
    } else {
        enumerate_visible_tray_popups_for_pids(&[target_pid])
    }
}

pub fn snapshot_tray_popup_baseline_for_pids(target_pids: &[u32]) -> TrayPopupBaseline {
    let mut existing_menus = HashSet::new();
    let mut existing_target_windows = HashSet::new();
    for item in enumerate_visible_tray_popups_for_pids(target_pids) {
        if item.is_menu_class {
            existing_menus.insert(item.hwnd);
        } else {
            existing_target_windows.insert(item.hwnd);
        }
    }
    let fg_before = unsafe { GetForegroundWindow().0 as isize };
    TrayPopupBaseline {
        existing_menus,
        existing_target_windows,
        fg_before,
    }
}

unsafe fn enumerate_visible_menus_and_target_windows(
    target_pid: u32,
) -> (HashSet<isize>, HashSet<isize>) {
    let mut menus = HashSet::new();
    let mut target_wins = HashSet::new();
    for item in enumerate_visible_tray_popups(target_pid) {
        if item.is_menu_class {
            menus.insert(item.hwnd);
        } else {
            target_wins.insert(item.hwnd);
        }
    }
    (menus, target_wins)
}

pub fn snapshot_tray_popup_baseline(target_pid: u32) -> TrayPopupBaseline {
    unsafe {
        let (existing_menus, existing_target_windows) =
            enumerate_visible_menus_and_target_windows(target_pid);
        let fg_before = GetForegroundWindow().0 as isize;
        TrayPopupBaseline {
            existing_menus,
            existing_target_windows,
            fg_before,
        }
    }
}

/// Polls up to `timeout_ms` (every 20ms) verifying via `evaluate_tray_popup_transition`,
/// `GetGUIThreadInfo(GUI_INMENUMODE | GUI_POPUPMENUMODE)`, new `#32768` menus, and new visible
/// target-PID popups whether the tray app actually opened a native context menu.
pub fn wait_for_tray_popup_transition(
    baseline: &TrayPopupBaseline,
    target_hwnd: isize,
    target_pid: u32,
    timeout_ms: u64,
) -> bool {
    let own_pid = unsafe { GetCurrentProcessId() };
    let target_tid = if target_hwnd != 0 {
        unsafe { GetWindowThreadProcessId(HWND(target_hwnd as *mut c_void), None) }
    } else {
        0
    };
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        let opened = unsafe {
            let (menus_now, target_wins_now) =
                enumerate_visible_menus_and_target_windows(target_pid);
            let has_new_menu = menus_now.iter().any(|h| !baseline.existing_menus.contains(h));
            let has_new_target_popup = target_wins_now
                .iter()
                .any(|h| !baseline.existing_target_windows.contains(h));

            let in_menu_mode = if target_tid != 0 {
                let mut gti = GUITHREADINFO {
                    cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                if GetGUIThreadInfo(target_tid, &mut gti).is_ok() {
                    let menu_bits = GUI_INMENUMODE.0 | GUI_POPUPMENUMODE.0;
                    (gti.flags.0 & menu_bits) != 0 || !gti.hwndMenuOwner.0.is_null()
                } else {
                    false
                }
            } else {
                false
            };

            let fg = GetForegroundWindow();
            let fg_now = fg.0 as isize;
            let mut fg_pid = 0u32;
            let mut fg_class = String::new();
            if !fg.0.is_null() {
                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                let mut cls_buf = [0u16; 64];
                let len = GetClassNameW(fg, &mut cls_buf);
                if len > 0 {
                    fg_class = String::from_utf16_lossy(&cls_buf[..len as usize]);
                }
            }

            crate::system_widgets::evaluate_tray_popup_transition(
                has_new_menu || in_menu_mode,
                has_new_target_popup,
                baseline.fg_before,
                fg_now,
                fg_pid,
                own_pid,
                target_pid,
                false,
                &fg_class,
            )
        };
        if opened {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Returns `true` when `hwnd` is a hidden `H.NotifyIcon_*` message sink (used by `v2rayN` and
/// WPF/WinUI `H.NotifyIcon` apps). Those libraries call `SetForegroundWindow(popupHwnd)` directly
/// after opening their WPF `ContextMenu`; forcing `SetForegroundWindow(hidden_sink)` beforehand
/// triggers an immediate `WM_ACTIVATE(WA_INACTIVE)` / `CAPTUREEND` race that closes the menu.
unsafe fn is_h_notify_icon_window(hwnd: HWND) -> bool {
    let mut cls_buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut cls_buf);
    if len <= 0 {
        return false;
    }
    let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
    cls.starts_with("H.NotifyIcon_")
}

/// Grants foreground activation cleanly to a tray icon owner HWND inside the Elevated Helper
/// (High-IL context where `SetForegroundWindow` succeeds directly without UI-thread hopping).
unsafe fn grant_tray_target_foreground_helper(hwnd: HWND, target_pid: u32) -> bool {
    if target_pid != 0 {
        let _ = AllowSetForegroundWindow(target_pid);
    }
    let _ = AllowSetForegroundWindow(ASFW_ANY);
    if is_h_notify_icon_window(hwnd) {
        return true;
    }
    if SetForegroundWindow(hwnd).as_bool() || GetForegroundWindow() == hwnd {
        return true;
    }
    let cur_tid = GetCurrentThreadId();
    let fg = GetForegroundWindow();
    let fg_tid = if !fg.0.is_null()
        && IsWindow(fg).as_bool()
        && !IsHungAppWindow(fg).as_bool()
    {
        GetWindowThreadProcessId(fg, None)
    } else {
        0
    };
    if fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool() {
        let ok = SetForegroundWindow(hwnd).as_bool();
        let _ = AttachThreadInput(cur_tid, fg_tid, false);
        if ok || GetForegroundWindow() == hwnd {
            return true;
        }
    }
    GetForegroundWindow() == hwnd
}

/// Sends a real Win32 tray notification click/right-click directly to a live captured icon's owner
/// HWND at `(cursor_x, cursor_y)` via strict FIFO `PostMessageW` (matching native Explorer without
/// cross-thread `SendNotifyMessageW` re-entrancy inside `TrackPopupMenu`).
pub fn dispatch_live_tray_action(
    tray_icon_id: Option<&str>,
    pid: u32,
    exe_path: &str,
    name: &str,
    action: TrayClickAction,
    explicit_cursor: Option<(i32, i32)>,
) -> TrayActionDispatchResult {
    let Some(icon) = lookup_live_icon(tray_icon_id, pid, exe_path, name) else {
        return TrayActionDispatchResult::NotFound;
    };

    let (cursor_x, cursor_y) = explicit_cursor.unwrap_or_else(|| unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            (pt.x, pt.y)
        } else {
            (0, 0)
        }
    });

    if let Ok(mut anchor) = last_click_anchor_store().lock() {
        *anchor = Some((cursor_x, cursor_y, now_epoch_ms()));
    }

    let hwnd = HWND(icon.window_handle as *mut c_void);
    let target_pid = unsafe {
        if !IsWindow(hwnd).as_bool() {
            return TrayActionDispatchResult::NotFound;
        }
        let mut live_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut live_pid));
        if live_pid == 0 {
            return TrayActionDispatchResult::NotFound;
        }
        // Guard against HWND reuse by an unrelated process after the original tray app exited.
        if icon.owner_pid != 0 && live_pid != icon.owner_pid {
            return TrayActionDispatchResult::NotFound;
        }
        let _ = AllowSetForegroundWindow(live_pid);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        live_pid
    };

    // `H.NotifyIcon_*` (WPF / `v2rayN`) opens its WPF `ContextMenu` immediately on `WM_RBUTTONUP`;
    // posting a redundant `WM_CONTEXTMENU` causes it to lose capture and self-close. Detect it in
    // 1us via `GetClassNameW` instead of blocking 50ms with EnumWindows sleeps.
    let skip_context_menu =
        action == TrayClickAction::RightClick && unsafe { is_h_notify_icon_window(hwnd) };
    let messages = tray_messages_for_action(action, icon.version);
    let mut delivered_any = false;
    let mut last_error: Option<String> = None;
    for wm in messages {
        if skip_context_menu && wm == WM_CONTEXTMENU {
            continue;
        }
        let (wp, lp) =
            build_tray_callback_params(icon.uid, icon.version, wm, cursor_x, cursor_y);
        match unsafe { PostMessageW(hwnd, icon.callback_message, WPARAM(wp), LPARAM(lp)) } {
            Ok(()) => {
                delivered_any = true;
            }
            Err(err) => {
                if err.code() == HRESULT::from_win32(ERROR_ACCESS_DENIED.0) {
                    return TrayActionDispatchResult::NeedsElevatedHelper {
                        hwnd: icon.window_handle,
                        expected_pid: target_pid,
                        callback_msg: icon.callback_message,
                        uid: icon.uid,
                        version: icon.version,
                        cursor_x,
                        cursor_y,
                        action,
                    };
                }
                last_error = Some(format!("PostMessageW failed: {err}"));
            }
        }
    }

    if delivered_any {
        TrayActionDispatchResult::Delivered
    } else {
        TrayActionDispatchResult::Failed(
            last_error.unwrap_or_else(|| "Не удалось доставить клик значку трея".to_string()),
        )
    }
}

/// Shared low-level callback sender used by the Elevated Helper (`AD-11`) when a live tray icon
/// belongs to an elevated Admin process (UIPI blocks Medium-IL `PostMessageW`).
pub fn invoke_tray_callback_direct(
    hwnd_raw: isize,
    callback_msg: u32,
    uid: u32,
    version: u32,
    cursor_x: i32,
    cursor_y: i32,
    action: TrayClickAction,
) -> Result<(), String> {
    if hwnd_raw == 0 || callback_msg < WM_USER {
        return Err("Некорректные параметры значка трея".to_string());
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    let _target_pid = unsafe {
        if !IsWindow(hwnd).as_bool() {
            return Err("Окно приложения трея больше не существует".to_string());
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let _ = grant_tray_target_foreground_helper(hwnd, pid);
        pid
    };

    let skip_context_menu =
        action == TrayClickAction::RightClick && unsafe { is_h_notify_icon_window(hwnd) };
    for wm in tray_messages_for_action(action, version) {
        if skip_context_menu && wm == WM_CONTEXTMENU {
            continue;
        }
        let (wp, lp) = build_tray_callback_params(uid, version, wm, cursor_x, cursor_y);
        unsafe {
            PostMessageW(hwnd, callback_msg, WPARAM(wp), LPARAM(lp))
                .map_err(|e| format!("PostMessageW failed: {e}"))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_negative_multi_monitor_coordinates_without_clobbering_high_word() {
        let packed = pack_i16_pair_to_usize(-500, 320);
        let lo = (packed & 0xFFFF) as u16 as i16;
        let hi = ((packed >> 16) & 0xFFFF) as u16 as i16;
        assert_eq!(lo, -500);
        assert_eq!(hi, 320);

        let packed_both_neg = pack_i16_pair_to_usize(-1280, -40);
        assert_eq!((packed_both_neg & 0xFFFF) as u16 as i16, -1280);
        assert_eq!(((packed_both_neg >> 16) & 0xFFFF) as u16 as i16, -40);
    }

    #[test]
    fn builds_v4_and_legacy_tray_callback_params_per_win32_spec() {
        let (wp_v4, lp_v4) = build_tray_callback_params(7, 4, WM_CONTEXTMENU, 1450, 980);
        assert_eq!((wp_v4 & 0xFFFF) as u16 as i16, 1450);
        assert_eq!(((wp_v4 >> 16) & 0xFFFF) as u16 as i16, 980);
        assert_eq!((lp_v4 as usize & 0xFFFF) as u32, WM_CONTEXTMENU);
        assert_eq!(((lp_v4 as usize >> 16) & 0xFFFF) as u32, 7);

        let (wp_v0, lp_v0) = build_tray_callback_params(7, 0, WM_RBUTTONUP, 1450, 980);
        assert_eq!(wp_v0, 7);
        assert_eq!(lp_v0 as u32, WM_RBUTTONUP);
    }

    #[test]
    fn maps_tray_actions_to_exact_win32_message_sequences() {
        assert_eq!(
            tray_messages_for_action(TrayClickAction::RightClick, 4),
            vec![WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU]
        );
        assert_eq!(
            tray_messages_for_action(TrayClickAction::RightClick, 0),
            vec![WM_RBUTTONDOWN, WM_RBUTTONUP]
        );
        assert_eq!(
            tray_messages_for_action(TrayClickAction::LeftClick, 4),
            vec![WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT]
        );
    }

    #[test]
    fn wire_struct_sizes_match_win64_shell_notify_icon_protocol() {
        assert_eq!(std::mem::size_of::<RawNotifyIconData>(), 956);
        assert_eq!(std::mem::size_of::<ShellTrayMessage>(), 964);
        assert_eq!(std::mem::size_of::<WinNotifyIconIdentifier>(), 40);
    }

    #[test]
    fn sign_extends_32bit_handles_and_never_downgrades_tray_version() {
        assert_eq!(sign_extend_win32_handle(0x0012_3456), 0x0012_3456);
        assert_eq!(sign_extend_win32_handle(0x8000_0010), -2_147_483_632_isize);
        assert_eq!(merge_tray_icon_version(0, Some(4)), 4);
        assert_eq!(merge_tray_icon_version(4, None), 4);
        assert_eq!(merge_tray_icon_version(4, Some(0)), 4);
        assert_eq!(merge_tray_icon_version(3, Some(4)), 4);
        assert_eq!(OWN_TASKBAR_CREATED_GUARD_MS, 3_000);
    }

    #[test]
    fn infers_v4_from_nif_showtip_and_tracks_active_icon_rect() {
        assert_eq!(
            infer_tray_icon_version(NIM_ADD, NIF_ICON | NIF_TIP | NIF_SHOWTIP, 0),
            Some(4)
        );
        assert_eq!(
            infer_tray_icon_version(NIM_MODIFY, NIF_TIP | NIF_SHOWTIP, 0),
            Some(4)
        );
        assert_eq!(infer_tray_icon_version(NIM_ADD, NIF_ICON | NIF_TIP, 0), None);
        assert_eq!(infer_tray_icon_version(NIM_SETVERSION, NOTIFY_ICON_DATA_FLAGS(0), 4), Some(4));
        assert_eq!(infer_tray_icon_version(NIM_SETVERSION, NOTIFY_ICON_DATA_FLAGS(0), 0), Some(0));

        assert_eq!(
            tray_version_cache_key(r"C:\Users\demo\Telegram.exe", Some("ABC-123"), 5),
            Some("telegram.exe|guid:abc-123".to_string())
        );
        assert_eq!(
            tray_version_cache_key(r"C:\Apps\Wispr Flow\Wispr Flow.exe", None, 1),
            Some("wispr flow.exe|uid:1".to_string())
        );
        assert_eq!(tray_version_cache_key("", None, 1), None);

        set_active_tray_icon_rect(1400, 900, 1434, 934, None);
        assert_eq!(current_active_tray_icon_rect(), Some((1400, 900, 1434, 934)));
        clear_active_tray_icon_rect();
        assert_eq!(current_active_tray_icon_rect(), None);
    }
}
