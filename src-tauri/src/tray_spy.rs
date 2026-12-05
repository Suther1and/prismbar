use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_SELECT, NIS_HIDDEN, NOTIFY_ICON_DATA_FLAGS, NOTIFY_ICON_MESSAGE,
    NOTIFY_ICON_STATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, FindWindowExW, GetCursorPos, GetIconInfo, GetMessageW,
    GetWindowThreadProcessId, IsWindow, KillTimer, PostMessageW, PostQuitMessage,
    PostThreadMessageW, RegisterClassExW, RegisterWindowMessageW, RemovePropW, SendMessageTimeoutW,
    SendNotifyMessageW, SetForegroundWindow, SetPropW, SetTimer, SetWindowPos, TranslateMessage,
    HICON, HMENU, HWND_BROADCAST, HWND_TOPMOST, ICONINFO, MSG, MSGFLT_ALLOW, SMTO_ABORTIFHUNG,
    SMTO_NORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WM_ACTIVATEAPP, WM_CLOSE, WM_COMMAND,
    WM_CONTEXTMENU, WM_COPYDATA, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_TIMER, WM_USER,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::win_shell::wide;
use crate::windows_tracker::{hicon_to_data_url, process_exe_path};

const SPY_KEEP_TOPMOST_TIMER_ID: usize = 1;
const SPY_KEEP_TOPMOST_INTERVAL_MS: u32 = 500;
const WM_TRAY_ASYNC_NOTIFY_372: u32 = WM_USER + 372;
const SHELL_TRAY_DATA_MAGIC: i32 = 0x3475_3423;
const OWN_TASKBAR_CREATED_GUARD_MS: u64 = 550;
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
static NATIVE_TRAY_MENU_ARMED_AT_MS: AtomicU64 = AtomicU64::new(0);
static NATIVE_TRAY_MENU_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

const NATIVE_TRAY_MENU_KEEPOPEN_MAX_MS: u64 = 15_000;

/// Keeps PrismBar's `^` tray popover visibly anchored while a native tray app context menu is
/// open on top of it (matching native Windows 11 tray overflow UX).
pub fn arm_native_tray_menu_open() {
    let now = now_epoch_ms();
    NATIVE_TRAY_MENU_ARMED_AT_MS.store(now, Ordering::Release);
    NATIVE_TRAY_MENU_UNTIL_MS.store(
        now.saturating_add(NATIVE_TRAY_MENU_KEEPOPEN_MAX_MS),
        Ordering::Release,
    );
}

pub fn is_native_tray_menu_open() -> bool {
    now_epoch_ms() < NATIVE_TRAY_MENU_UNTIL_MS.load(Ordering::Acquire)
}

pub fn native_tray_menu_age_ms() -> u64 {
    let armed = NATIVE_TRAY_MENU_ARMED_AT_MS.load(Ordering::Acquire);
    if armed == 0 {
        return u64::MAX;
    }
    now_epoch_ms().saturating_sub(armed)
}

pub fn clear_native_tray_menu_open() {
    NATIVE_TRAY_MENU_UNTIL_MS.store(0, Ordering::Release);
    NATIVE_TRAY_MENU_ARMED_AT_MS.store(0, Ordering::Release);
}

static SPY_LIFECYCLE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static LIVE_ICONS: OnceLock<Mutex<HashMap<String, LiveTrayIcon>>> = OnceLock::new();
static SPY_CHANGE_CB: OnceLock<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>> = OnceLock::new();
static LAST_CLICK_ANCHOR: OnceLock<Mutex<Option<(i32, i32, u64)>>> = OnceLock::new();
static SPY_JOIN_HANDLE: OnceLock<Mutex<Option<std::thread::JoinHandle<()>>>> = OnceLock::new();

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

fn spy_join_handle_store() -> &'static Mutex<Option<std::thread::JoinHandle<()>>> {
    SPY_JOIN_HANDLE.get_or_init(|| Mutex::new(None))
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

fn apply_shell_tray_message(msg: &ShellTrayMessage) {
    let own_pid = unsafe { GetCurrentProcessId() };
    let data = &msg.icon_data;
    let hwnd_raw = data.window_handle as isize;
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
    let (extracted_icon_url, extracted_icon_px) = if action != NIM_SETVERSION
        && (flags.0 & NIF_ICON.0) != 0
        && data.icon_handle != 0
    {
        let hicon = HICON(data.icon_handle as isize as *mut c_void);
        let native_px = measure_hicon_native_px(hicon);
        (hicon_to_data_url(hicon, 64), native_px)
    } else {
        (None, 0)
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

    let version_opt = if action == NIM_SETVERSION {
        Some(data.version_or_timeout.min(4))
    } else {
        None
    };

    let state_visible_opt = if action != NIM_SETVERSION
        && (flags.0 & NIF_STATE.0) != 0
        && (data.state_mask.0 & NIS_HIDDEN.0) != 0
    {
        Some((data.state.0 & NIS_HIDDEN.0) == 0)
    } else {
        None
    };

    let exe_path = if owner_pid != 0 {
        process_exe_path(owner_pid).unwrap_or_default()
    } else {
        String::new()
    };

    let changed = if let Ok(mut map) = live_icons_store().lock() {
        if let Some(existing_key) = find_matching_key_locked(&map, guid.as_deref(), hwnd_raw, uid) {
            if let Some(entry) = map.get_mut(&existing_key) {
                if hwnd_raw != 0 {
                    entry.window_handle = hwnd_raw;
                    entry.uid = uid;
                }
                if let Some(g) = guid {
                    entry.guid = Some(g);
                }
                if let Some(cb) = callback_opt {
                    entry.callback_message = cb;
                }
                if let Some(v) = version_opt {
                    entry.version = v;
                }
                if let Some(tip) = tooltip_opt {
                    if !tip.is_empty() {
                        entry.tooltip = tip;
                    }
                }
                if let Some(url) = extracted_icon_url {
                    entry.icon_handle = data.icon_handle as isize;
                    entry.icon_native_px = extracted_icon_px;
                    entry.icon_data_url = Some(url);
                }
                if let Some(vis) = state_visible_opt {
                    entry.is_visible = vis;
                }
                if owner_pid != 0 {
                    entry.owner_pid = owner_pid;
                }
                if !exe_path.is_empty() {
                    entry.exe_path = exe_path;
                }
            }
            true
        } else if hwnd_raw != 0 || guid.is_some() {
            let stable_id = make_stable_id(guid.as_deref(), hwnd_raw, uid);
            let entry = LiveTrayIcon {
                stable_id: stable_id.clone(),
                window_handle: hwnd_raw,
                uid,
                guid,
                callback_message: callback_opt.unwrap_or(0),
                version: version_opt.unwrap_or(0),
                tooltip: tooltip_opt.unwrap_or_default(),
                icon_handle: data.icon_handle as isize,
                icon_native_px: extracted_icon_px,
                icon_data_url: extracted_icon_url,
                is_visible: state_visible_opt.unwrap_or(true),
                owner_pid,
                exe_path,
            };
            map.insert(stable_id, entry);
            true
        } else {
            false
        }
    } else {
        false
    };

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
    let Some(real_tray) = find_real_explorer_shell_tray_hwnd() else {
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
                500,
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
                        if let Some(tray_msg) = parse_shell_tray_message(copy_data) {
                            apply_shell_tray_message(&tray_msg);
                        }
                        forward_to_real_explorer_tray(hwnd, msg, wparam, lparam)
                    }
                    3 => {
                        if !copy_data.lpData.is_null()
                            && (copy_data.cbData as usize)
                                >= std::mem::size_of::<WinNotifyIconIdentifier>()
                        {
                            let ident = &*(copy_data.lpData as *const WinNotifyIconIdentifier);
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

/// Broadcasts a guarded `TaskbarCreated` notification so running tray apps re-register their live
/// `(hWnd, uID, uCallbackMessage, HICON, tooltip)` directly with `TraySpy` without touching
/// `explorer.exe` memory (`AD-2`).
pub fn broadcast_guarded_taskbar_created() {
    if !SPY_RUNNING.load(Ordering::Acquire)
        || SPY_STOP_REQUESTED.load(Ordering::Acquire)
        || crate::win_shell::is_restore_in_progress()
    {
        return;
    }
    let Some((exp_hwnd, exp_pid)) = current_real_explorer_tray_identity() else {
        return;
    };
    OWN_BROADCAST_EXPLORER_HWND.store(exp_hwnd, Ordering::Release);
    OWN_BROADCAST_EXPLORER_PID.store(exp_pid, Ordering::Release);
    OWN_TASKBAR_CREATED_UNTIL_MS.store(
        now_epoch_ms().saturating_add(OWN_TASKBAR_CREATED_GUARD_MS),
        Ordering::Release,
    );
    unsafe {
        let msg_w = wide("TaskbarCreated");
        let msg = RegisterWindowMessageW(PCWSTR(msg_w.as_ptr()));
        if msg != 0 {
            let _ = SendNotifyMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));
        }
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
        let target_base = std::path::Path::new(&target_exe)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        if let Some(icon) = map.values().find(|i| {
            if !i.is_visible || i.callback_message == 0 {
                return false;
            }
            let low = i.exe_path.trim().to_lowercase();
            if low == target_exe {
                return true;
            }
            !target_base.is_empty()
                && std::path::Path::new(&low)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|b| b == target_base)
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

/// Sends a real Win32 tray notification click/right-click directly to a live captured icon's owner
/// HWND at `(cursor_x, cursor_y)` — opening the app's real native context menu in-place with ZERO
/// Windows tray overflow flash and ZERO UIA/SendInput hacks.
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
        let _ = SetForegroundWindow(hwnd);
        live_pid
    };

    let messages = tray_messages_for_action(action, icon.version);
    let mut delivered_any = false;
    let mut last_error: Option<String> = None;
    for wm in messages {
        let (wp, lp) =
            build_tray_callback_params(icon.uid, icon.version, wm, cursor_x, cursor_y);
        match unsafe { SendNotifyMessageW(hwnd, icon.callback_message, WPARAM(wp), LPARAM(lp)) } {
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
                last_error = Some(format!("SendNotifyMessageW failed: {err}"));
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
/// belongs to an elevated Admin process (UIPI blocks Medium-IL `SendNotifyMessageW`).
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
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return Err("Окно приложения трея больше не существует".to_string());
        }
        let mut target_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut target_pid));
        if target_pid != 0 {
            let _ = AllowSetForegroundWindow(target_pid);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    for wm in tray_messages_for_action(action, version) {
        let (wp, lp) = build_tray_callback_params(uid, version, wm, cursor_x, cursor_y);
        unsafe {
            SendNotifyMessageW(hwnd, callback_msg, WPARAM(wp), LPARAM(lp))
                .map_err(|e| format!("SendNotifyMessageW failed: {e}"))?;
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
}
