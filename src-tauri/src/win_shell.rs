use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_void, OsStr};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use windows::core::{Interface, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, SetLastError, BOOL, ERROR_ALREADY_EXISTS,
    ERROR_CLASS_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT,
    WAIT_OBJECT_0, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmEnableBlurBehindWindow, DwmExtendFrameIntoClientArea, DwmFlush, DwmGetWindowAttribute,
    DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR, DWMWA_CLOAKED, DWMWA_COLOR_NONE,
    DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWM_BB_ENABLE, DWM_BLURBEHIND,
};
use windows::Win32::UI::Controls::MARGINS;
#[cfg(test)]
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_NCRENDERING_ENABLED};
use windows::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, DeleteObject, EnumDisplayMonitors, GetDCEx, GetMonitorInfoW,
    MonitorFromPoint, MonitorFromWindow, PatBlt, ReleaseDC, SetWindowRgn, BLACKNESS, DCX_CACHE,
    DCX_WINDOW, HDC, HMONITOR, HRGN, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::{
    AttachThreadInput, CreateEventW, CreateMutexW, GetCurrentProcessId, GetCurrentThread,
    GetCurrentThreadId, OpenEventW, OpenProcess, OpenProcessToken, QueryFullProcessImageNameW,
    SetEvent, SetThreadPriority, TerminateProcess, WaitForSingleObject, EVENT_MODIFY_STATE,
    INFINITE, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, SYNCHRONIZATION_ACCESS_RIGHTS, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForWindow, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, RegisterHotKey, SendInput, UnregisterHotKey, INPUT, INPUT_0,
    INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL,
    MOD_SHIFT, VIRTUAL_KEY, VK_CAPITAL, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LBUTTON, VK_LCONTROL,
    VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MBUTTON, VK_MENU, VK_NUMLOCK, VK_RBUTTON,
    VK_RCONTROL, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
    VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::Shell::{
    Folder2, IShellFolderViewDual, IShellWindows, IWebBrowserApp, SHAppBarMessage,
    SHQueryUserNotificationState, ShellExecuteW, ShellWindows, ABE_BOTTOM, ABM_NEW, ABM_QUERYPOS,
    ABM_REMOVE, ABM_SETPOS, ABN_FULLSCREENAPP, ABN_POSCHANGED, APPBARDATA,
    QUNS_ACCEPTS_NOTIFICATIONS, QUNS_APP, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE,
    QUNS_QUIET_TIME, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, CallNextHookEx, CallWindowProcW, CreateWindowExW,
    DefWindowProcW, DestroyWindow, DispatchMessageW, EnumChildWindows, EnumWindows, FindWindowW,
    GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetLayeredWindowAttributes,
    SetLayeredWindowAttributes,
    GetMessageW, GetShellWindow, GetSystemMetrics, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    KillTimer, PostMessageW, PostQuitMessage, PostThreadMessageW, RegisterClassExW,
    RegisterWindowMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowsHookExW, ShowWindow, ShowWindowAsync, SwitchToThisWindow, SystemParametersInfoW,
    TranslateMessage, UnhookWindowsHookEx,
    ASFW_ANY, CREATESTRUCTW, GA_ROOT, GWLP_USERDATA, GWLP_WNDPROC, GWL_EXSTYLE, GWL_STYLE,
    GW_OWNER, HC_ACTION, HHOOK, HTTRANSPARENT, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST,
    KBDLLHOOKSTRUCT, LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, MA_NOACTIVATE,
    MA_NOACTIVATEANDEAT, MINMAXINFO, MONITORINFOF_PRIMARY,
    MSG, MSLLHOOKSTRUCT, NCCALCSIZE_PARAMS, SHOW_WINDOW_CMD, SM_CXPADDEDBORDER, SM_CXSCREEN,
    SM_CXSIZEFRAME, SM_CYSCREEN, SPIF_SENDCHANGE, SPI_GETCLIENTAREAANIMATION, SPI_GETWORKAREA,
    SPI_SETWORKAREA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE,
    SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WH_KEYBOARD_LL, WH_MOUSE_LL, WINDOWPOS,
    WM_ACTIVATE, WM_APP, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_DWMCOMPOSITIONCHANGED, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_HOTKEY,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEACTIVATE, WM_NCACTIVATE,
    WM_NCCALCSIZE, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST, WM_NCPAINT, WM_QUIT, WM_RBUTTONDOWN,
    WM_SETFOCUS, WM_SETICON,
    WM_SETTINGCHANGE, WM_SETTEXT, WM_SHOWWINDOW, WM_SIZE, WM_STYLECHANGED, WM_SYSCOLORCHANGE,
    WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_THEMECHANGED, WM_TIMER, WM_WINDOWPOSCHANGED,
    WNDCLASSEXW, WNDPROC, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_DLGFRAME, WS_EX_APPWINDOW, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_POPUP,
    WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE,
};

pub use crate::coordinator::{FLYOUT_ROOT_PAD_LOGICAL, START_ROOT_PAD_LOGICAL};
use crate::coordinator::{
    classify_fullscreen, classify_fullscreen_for_monitor_zorder, compute_appbar_rect, BarMode,
    DetailedForegroundWindow, ForegroundWindowInfo, MonitorFullscreenState, MonitorWorkArea,
    NotificationState, PixelRect, ZOrderWindowCandidate,
};

pub const SINGLE_INSTANCE_MUTEX_NAME: &str = r"Local\TestBar_SingleInstance_v1";
pub const TASKBAR_CREATED_REHIDE_DELAYS_MS: [u64; 3] = [100, 300, 650];
pub const WM_APPBAR_CALLBACK: u32 = WM_APP + 10;
pub const WM_APPBAR_UPDATE_MODE: u32 = WM_APP + 12;
pub const WM_APPBAR_ENSURE_REGISTERED: u32 = WM_APP + 13;
const WM_APP_REINSTALL_KB_HOOK: u32 = WM_APP + 0x51;
const KB_REHOOK_COOLDOWN_MS: u64 = 1000;
pub const HOOK_EVENT_CHANNEL_CAPACITY: usize = 64;
pub const VK_DUMMY_MASK: u16 = 0xE8;
pub const TESTBAR_INJECTED_EXTRA_INFO: usize = 0x5442_4152; // "TBAR" tag for our own SendInput chord forwards
pub const LLKHF_EXTENDED_FLAG: u32 = 0x0000_0001;
pub const LLKHF_INJECTED_FLAG: u32 = 0x0000_0010;
pub const LLKHF_LOWER_IL_INJECTED_FLAG: u32 = 0x0000_0002;
pub const LLKHF_ALTDOWN_FLAG: u32 = 0x0000_0020;
pub const MIN_TEXT_SCALE_PERCENT: u32 = 100;
pub const MAX_TEXT_SCALE_PERCENT: u32 = 225;

/// Centralized hotkey router bitmask (`AD-11` §3), read lock-free inside `WH_KEYBOARD_LL`.
pub const HOTKEY_MASK_START_WIN: u32 = 1 << 0;
pub const HOTKEY_MASK_WIN_X: u32 = 1 << 1;
pub const HOTKEY_MASK_EXPLORER_WIN_E: u32 = 1 << 2;
pub const HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC: u32 = 1 << 3;
pub const HOTKEY_MASK_ALTTAB: u32 = 1 << 4;
pub const HOTKEY_MASK_CLIPBOARD_WIN_V: u32 = 1 << 5;
pub const HOTKEY_MASK_ANY_WIN_CHORD: u32 = HOTKEY_MASK_START_WIN
    | HOTKEY_MASK_WIN_X
    | HOTKEY_MASK_EXPLORER_WIN_E
    | HOTKEY_MASK_CLIPBOARD_WIN_V;
pub const HOTKEY_MASK_DEFAULT: u32 = HOTKEY_MASK_START_WIN
    | HOTKEY_MASK_WIN_X
    | HOTKEY_MASK_EXPLORER_WIN_E
    | HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC
    | HOTKEY_MASK_ALTTAB
    | HOTKEY_MASK_CLIPBOARD_WIN_V;
pub const HOTKEY_MASK_ALL: u32 = HOTKEY_MASK_START_WIN
    | HOTKEY_MASK_WIN_X
    | HOTKEY_MASK_EXPLORER_WIN_E
    | HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC
    | HOTKEY_MASK_ALTTAB
    | HOTKEY_MASK_CLIPBOARD_WIN_V;
/// Extra relay flag bit (kept outside `HOTKEY_MASK_ALL`) instructing Medium-IL & Elevated hooks
/// to swallow `VK_VOLUME_*` hardware keys and drive WASAPI + PrismBar Volume OSD directly.
pub const HOTKEY_MASK_OSD_SWALLOW_VOLUME: u32 = 1 << 16;

/// Bitmask tracking modifier keys currently latched/intercepted by the router so teardown or
/// emergency `Ctrl+Alt+Shift+Esc` releases them cleanly without leaving stuck keys (`AD-11` §3).
pub const LATCHED_MOD_LWIN: u8 = 1 << 0;
pub const LATCHED_MOD_RWIN: u8 = 1 << 1;
pub const LATCHED_MOD_LALT: u8 = 1 << 2;
pub const LATCHED_MOD_RALT: u8 = 1 << 3;
pub const LATCHED_MOD_LCTRL: u8 = 1 << 4;
pub const LATCHED_MOD_RCTRL: u8 = 1 << 5;
pub const LATCHED_MOD_LSHIFT: u8 = 1 << 6;
pub const LATCHED_MOD_RSHIFT: u8 = 1 << 7;

const ACCESSIBILITY_SUBKEY: &str = r"Software\Microsoft\Accessibility";
const TEXT_SCALE_FACTOR_VALUE: &str = "TextScaleFactor";

const APPBAR_MSG_WND_CLASS: &str = "TestBarAppBarMsgWnd";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const HOTKEY_EMERGENCY_ID: i32 = 0x7B01;

static APPBAR_HWND: AtomicIsize = AtomicIsize::new(0);
static NATIVE_HIDDEN: AtomicBool = AtomicBool::new(false);
static KEEP_NATIVE_SECONDARY_TASKBAR: AtomicBool = AtomicBool::new(false);
static RESTORE_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
static PANIC_HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);
static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);
static ORIGINAL_WORKAREA: Mutex<Option<WorkAreaSnapshot>> = Mutex::new(None);
static APPBAR_CLASS_REGISTERED: OnceLock<Result<(), String>> = OnceLock::new();
static APPBAR_MSG_WINDOW: Mutex<Option<AppBarMessageWindow>> = Mutex::new(None);

static HOOK_OVERLAY_OPEN: AtomicBool = AtomicBool::new(false);
static HOOK_THREAD_ACTIVE: AtomicBool = AtomicBool::new(false);
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static MOUSE_HOOK_THREAD_ACTIVE: AtomicBool = AtomicBool::new(false);
static MOUSE_HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static WINEVENT_THREAD_ACTIVE: AtomicBool = AtomicBool::new(false);
static WINEVENT_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static WIN_KEY_HELD_ATOMIC: AtomicBool = AtomicBool::new(false);
static WIN_KEY_HELD_SINCE_MS: AtomicU64 = AtomicU64::new(0);
static WIN_COMBO_CLICK_FLAG: AtomicBool = AtomicBool::new(false);
static OSD_MOUSE_DOWN_TAINT_FLAG: AtomicBool = AtomicBool::new(false);
static LAST_KB_REHOOK_MS: AtomicU64 = AtomicU64::new(0);
static FG_IS_ELEVATED: AtomicBool = AtomicBool::new(false);
static LAST_ELEVATED_CHECK_HWND: AtomicIsize = AtomicIsize::new(0);
static WIN_STATE_RESET_GEN: AtomicU64 = AtomicU64::new(0);

static OVERLAY_ORIG_WNDPROCS: OnceLock<Mutex<HashMap<isize, isize>>> = OnceLock::new();
static DESKTOP_SUBCLASS_LABELS: OnceLock<Mutex<HashMap<isize, &'static str>>> = OnceLock::new();
static DESKTOP_ZOOMED_STATE: OnceLock<Mutex<HashMap<isize, bool>>> = OnceLock::new();
static DESKTOP_ICONIC_STATE: OnceLock<Mutex<HashMap<isize, bool>>> = OnceLock::new();
static DESKTOP_BOUNDS_COMMIT_CB: OnceLock<Mutex<Option<Arc<dyn Fn(&'static str, isize) + Send + Sync>>>> = OnceLock::new();
static DESKTOP_ZOOM_CHANGE_CB: OnceLock<Mutex<Option<Arc<dyn Fn(&'static str, isize, bool) + Send + Sync>>>> = OnceLock::new();
static FLYOUT_SUBCLASSED_HWND: AtomicIsize = AtomicIsize::new(0);
static OSD_SUBCLASSED_HWND: AtomicIsize = AtomicIsize::new(0);
static FLYOUT_NON_ACTIVATING: AtomicBool = AtomicBool::new(false);
static HOTKEY_ROUTER_MASK: AtomicU32 = AtomicU32::new(HOTKEY_MASK_DEFAULT);
static OSD_SWALLOW_VOLUME_KEYS: AtomicBool = AtomicBool::new(false);
static ALTTAB_SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);
static ALTTAB_HELPER_OWNS_SESSION: AtomicBool = AtomicBool::new(false);
static LATCHED_MODIFIERS_MASK: AtomicU8 = AtomicU8::new(0);
static EMERGENCY_LL_TRIGGERED: AtomicBool = AtomicBool::new(false);
static WINDOW_GLIDE_GEN: AtomicU64 = AtomicU64::new(0);
static WATCHDOG_PID: AtomicU32 = AtomicU32::new(0);
static CLEAN_EXIT_EVENT: Mutex<Option<CleanExitEventGuard>> = Mutex::new(None);

/// Returns the PID of the spawned `--watchdog` companion process (0 if not spawned).
pub fn watchdog_pid() -> u32 {
    WATCHDOG_PID.load(Ordering::Acquire)
}

fn overlay_orig_wndprocs() -> &'static Mutex<HashMap<isize, isize>> {
    OVERLAY_ORIG_WNDPROCS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn desktop_subclass_labels() -> &'static Mutex<HashMap<isize, &'static str>> {
    DESKTOP_SUBCLASS_LABELS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn desktop_zoomed_state() -> &'static Mutex<HashMap<isize, bool>> {
    DESKTOP_ZOOMED_STATE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn desktop_iconic_state() -> &'static Mutex<HashMap<isize, bool>> {
    DESKTOP_ICONIC_STATE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn desktop_bounds_commit_cb() -> &'static Mutex<Option<Arc<dyn Fn(&'static str, isize) + Send + Sync>>> {
    DESKTOP_BOUNDS_COMMIT_CB.get_or_init(|| Mutex::new(None))
}

fn desktop_zoom_change_cb() -> &'static Mutex<Option<Arc<dyn Fn(&'static str, isize, bool) + Send + Sync>>> {
    DESKTOP_ZOOM_CHANGE_CB.get_or_init(|| Mutex::new(None))
}

pub fn set_desktop_bounds_commit_handler<F>(cb: F)
where
    F: Fn(&'static str, isize) + Send + Sync + 'static,
{
    let mut slot = desktop_bounds_commit_cb()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *slot = Some(Arc::new(cb));
}

pub fn set_desktop_zoom_change_handler<F>(cb: F)
where
    F: Fn(&'static str, isize, bool) + Send + Sync + 'static,
{
    let mut slot = desktop_zoom_change_cb()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    *slot = Some(Arc::new(cb));
}

pub fn hotkey_mask_from_settings(settings: &crate::config::HotkeySettings) -> u32 {
    let mut mask = 0u32;
    if settings.win_start {
        mask |= HOTKEY_MASK_START_WIN;
    }
    if settings.win_x {
        mask |= HOTKEY_MASK_WIN_X;
    }
    if settings.win_e {
        mask |= HOTKEY_MASK_EXPLORER_WIN_E;
    }
    if settings.ctrl_shift_esc {
        mask |= HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC;
    }
    if settings.alt_tab {
        mask |= HOTKEY_MASK_ALTTAB;
    }
    if settings.win_v {
        mask |= HOTKEY_MASK_CLIPBOARD_WIN_V;
    }
    mask
}

pub fn set_hotkey_router_mask(mask: u32) {
    let masked = mask & HOTKEY_MASK_ALL;
    let prev = HOTKEY_ROUTER_MASK.load(Ordering::Acquire);
    let win_e_now = (masked & HOTKEY_MASK_EXPLORER_WIN_E) != 0;
    let win_e_prev = (prev & HOTKEY_MASK_EXPLORER_WIN_E) != 0;
    HOTKEY_ROUTER_MASK.store(masked, Ordering::Release);
    #[cfg(not(test))]
    if win_e_now != win_e_prev {
        crate::default_explorer::sync_default_file_manager_registration(win_e_now);
    }
    #[cfg(test)]
    let _ = (win_e_now, win_e_prev);
}

pub fn is_native_taskbar_hidden() -> bool {
    NATIVE_HIDDEN.load(Ordering::Acquire)
}

pub fn hotkey_router_mask() -> u32 {
    HOTKEY_ROUTER_MASK.load(Ordering::Acquire)
}

pub fn set_osd_swallow_volume_keys(swallow: bool) {
    OSD_SWALLOW_VOLUME_KEYS.store(swallow, Ordering::Release);
}

pub fn osd_swallow_volume_keys() -> bool {
    OSD_SWALLOW_VOLUME_KEYS.load(Ordering::Acquire)
}

pub fn is_alttab_session_active() -> bool {
    ALTTAB_SESSION_ACTIVE.load(Ordering::Acquire)
}

pub fn clear_alttab_session_active() {
    ALTTAB_SESSION_ACTIVE.store(false, Ordering::Release);
    ALTTAB_HELPER_OWNS_SESSION.store(false, Ordering::Release);
}

pub(crate) fn set_alttab_helper_owns_session(owned: bool) {
    ALTTAB_HELPER_OWNS_SESSION.store(owned, Ordering::Release);
}

/// Atomically clears `ALTTAB_HELPER_OWNS_SESSION` and returns whether the Elevated Helper
/// owned the closing `Alt+Tab` session.
pub(crate) fn take_alttab_helper_owns_session() -> bool {
    ALTTAB_HELPER_OWNS_SESSION.swap(false, Ordering::AcqRel)
}

/// Returns `true` while the Elevated Helper currently owns an active `Alt+Tab` session.
pub fn is_alttab_helper_owns_session() -> bool {
    ALTTAB_HELPER_OWNS_SESSION.load(Ordering::Acquire)
}

pub(crate) fn set_overlay_open_hint(open: bool) {
    HOOK_OVERLAY_OPEN.store(open, Ordering::Release);
}

pub fn is_foreground_elevated() -> bool {
    FG_IS_ELEVATED.load(Ordering::Acquire)
}

/// Immediately clears the cached elevated-foreground hint (called when PrismBar's own
/// Start/Flyout takes foreground focus so a stale elevated flag can never pass a lone `Win` tap).
pub fn clear_foreground_elevated_state() {
    let was_elevated = FG_IS_ELEVATED.swap(false, Ordering::AcqRel);
    LAST_ELEVATED_CHECK_HWND.store(0, Ordering::Release);
    if was_elevated {
        WIN_STATE_RESET_GEN.fetch_add(1, Ordering::Release);
    }
}

/// Checks whether the current foreground window belongs to a **verified** elevated (Admin)
/// process (`TokenElevation.TokenIsElevated != 0`).
///
/// IMPORTANT (BUG #4/#5): Never treat `OpenProcess` / `OpenProcessToken` `ERROR_ACCESS_DENIED`
/// as elevated! Kernel anti-cheat drivers (Riot Vanguard, EAC, BattlEye) strip handle access on
/// **Medium-IL** games via `ObRegisterCallbacks`; falsely returning `true` would disable TestBar's
/// Win-key hook over fullscreen games. On genuinely High-IL Admin windows, UIPI already prevents
/// Medium-IL `WH_KEYBOARD_LL` interception and `dispatch_ll_keyboard_event_ex` falls back cleanly
/// if `SendInput` is ever rejected by UIPI.
fn query_hwnd_elevated_live(fg: HWND) -> bool {
    unsafe {
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        let proc_handle = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(h) if !h.is_invalid() => h,
            _ => return false,
        };

        let mut token = HANDLE::default();
        let elevated = match OpenProcessToken(proc_handle, TOKEN_QUERY, &mut token) {
            Ok(()) if !token.is_invalid() => {
                let mut elev = TOKEN_ELEVATION::default();
                let mut ret_len = 0u32;
                let ok = GetTokenInformation(
                    token,
                    TokenElevation,
                    Some(&mut elev as *mut TOKEN_ELEVATION as *mut c_void),
                    std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                    &mut ret_len,
                )
                .is_ok();
                let _ = CloseHandle(token);
                ok && elev.TokenIsElevated != 0
            }
            _ => false,
        };
        let _ = CloseHandle(proc_handle);
        elevated
    }
}

/// Refreshes the cached `FG_IS_ELEVATED` flag off-hook (safe to call from the fast poller)
/// so `WH_KEYBOARD_LL` never traps elevated Admin windows under UIPI (AD-3).
/// Caches by foreground `HWND` (`LAST_ELEVATED_CHECK_HWND`) so unchanged foreground ticks
/// execute ZERO `OpenProcess`/`OpenProcessToken` syscalls.
pub fn refresh_foreground_elevated_state() -> bool {
    let fg = unsafe { GetForegroundWindow() };
    let fg_raw = fg.0 as isize;
    if fg_raw == 0 {
        let was_elevated = FG_IS_ELEVATED.swap(false, Ordering::AcqRel);
        LAST_ELEVATED_CHECK_HWND.store(0, Ordering::Release);
        if was_elevated {
            WIN_STATE_RESET_GEN.fetch_add(1, Ordering::Release);
        }
        return false;
    }
    if fg_raw == LAST_ELEVATED_CHECK_HWND.load(Ordering::Acquire) {
        return FG_IS_ELEVATED.load(Ordering::Acquire);
    }
    let elevated = query_hwnd_elevated_live(fg);
    let was_elevated = FG_IS_ELEVATED.swap(elevated, Ordering::AcqRel);
    LAST_ELEVATED_CHECK_HWND.store(fg_raw, Ordering::Release);
    if was_elevated && !elevated {
        // Leaving an elevated foreground window where UIPI may have hidden physical Win UP:
        // bump reset generation so any stale unforwarded Win hold in Medium-IL hook is cleared.
        WIN_STATE_RESET_GEN.fetch_add(1, Ordering::Release);
    }
    elevated
}

/// Locks the Windows workstation via the native `LockWorkStation` Win32 API
/// (dispatched off-hook for `Win+L` since Windows ignores injected `SendInput(VK_LWIN + 'L')`).
pub fn lock_workstation() {
    unsafe {
        let _ = LockWorkStation();
    }
}

pub fn is_restore_in_progress() -> bool {
    RESTORE_IN_PROGRESS.load(Ordering::SeqCst)
}

/// Ensures Per-Monitor V2 DPI awareness before querying or setting monitor/work-area rects,
/// including before Tauri/`tao` initializes and throughout `--watchdog` mode.
pub fn ensure_process_dpi_aware() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AltTabDirection {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdLockKeyKind {
    CapsLock,
    NumLock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellHookEvent {
    ToggleStart,
    OpenWinXMenu,
    OpenExplorer,
    ToggleTaskManager,
    ToggleClipboard,
    AltTabStep { reverse: bool },
    AltTabNavigate(AltTabDirection),
    AltTabCommit,
    AltTabCancel,
    LockWorkstation,
    NativeStartSuppressed(isize),
    NativeExplorerOpened(isize),
    NativeExplorerChildProcess(u32),
    EmergencyRestore,
    GlobalMouseDown(i32, i32),
    OsdVolumeKey,
    OsdVolumeStep(i32),
    OsdLockKey(OsdLockKeyKind),
    OsdLayoutHint { allow_cross_window: bool },
}

/// Reads the toggled state (`GetKeyState(vk) & 1 != 0`) of a lock key (`VK_CAPITAL` / `VK_NUMLOCK`).
/// Must be called OFF-HOOK after the physical keystroke passes through `WH_KEYBOARD_LL` (`AD-13`).
pub fn is_lock_key_active(vk: u16) -> bool {
    unsafe { (GetKeyState(vk as i32) & 1) != 0 }
}

pub const VK_CAPS_LOCK_CODE: u16 = VK_CAPITAL.0;
pub const VK_NUM_LOCK_CODE: u16 = VK_NUMLOCK.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct OsdKeyObserverState {
    caps_down: bool,
    num_down: bool,
    lwin_down: bool,
    rwin_down: bool,
    layout_chord_armed: bool,
    layout_chord_tainted: bool,
    win_space_used: bool,
}

impl OsdKeyObserverState {
    pub const fn new() -> Self {
        Self {
            caps_down: false,
            num_down: false,
            lwin_down: false,
            rwin_down: false,
            layout_chord_armed: false,
            layout_chord_tainted: false,
            win_space_used: false,
        }
    }

    pub fn is_any_win_down(&self) -> bool {
        self.lwin_down || self.rwin_down
    }

    pub fn clear_win_keys(&mut self) {
        self.lwin_down = false;
        self.rwin_down = false;
        self.win_space_used = false;
    }

    pub fn reconcile_physical_win_keys(&mut self, phys_lwin_down: bool, phys_rwin_down: bool) {
        if !phys_lwin_down {
            self.lwin_down = false;
        }
        if !phys_rwin_down {
            self.rwin_down = false;
        }
        if !self.lwin_down && !self.rwin_down {
            self.win_space_used = false;
        }
    }

    pub fn taint_layout_chord(&mut self) {
        self.layout_chord_armed = false;
        self.layout_chord_tainted = true;
    }

    /// Observe-only (strictly non-swallowing) detector for hardware volume keys, rising-edge
    /// `CapsLock`/`NumLock`, and layout switch chords (`Alt+Shift`, `Ctrl+Shift`, `Win+Space`).
    ///
    /// For `Alt+Shift` and `Ctrl+Shift`, Windows switches layout on modifier release ONLY when no
    /// non-modifier key (such as `Tab` in `Alt+Shift+Tab` or `Esc` in `Ctrl+Shift+Esc`), `Win`,
    /// or a 3rd modifier intervened. Arming on pure 2-modifier `Down`, tainting on intervening
    /// keys, and emitting on modifier `Up` prevents false Layout OSD flashes during reverse
    /// `Alt+Shift+Tab` window switching and avoids firing probes before release on held chords.
    pub fn observe(
        &mut self,
        vk: u16,
        transition: KeyTransition,
        mods: RouterModifiers,
        win_down: bool,
    ) -> Option<ShellHookEvent> {
        if vk == VK_VOLUME_MUTE.0 || vk == VK_VOLUME_DOWN.0 || vk == VK_VOLUME_UP.0 {
            if transition == KeyTransition::Down {
                self.layout_chord_armed = false;
                self.layout_chord_tainted = true;
                return Some(ShellHookEvent::OsdVolumeKey);
            }
            return None;
        }

        if vk == VK_CAPITAL.0 {
            return match transition {
                KeyTransition::Down => {
                    self.layout_chord_armed = false;
                    self.layout_chord_tainted = true;
                    if !self.caps_down {
                        self.caps_down = true;
                        Some(ShellHookEvent::OsdLockKey(OsdLockKeyKind::CapsLock))
                    } else {
                        None
                    }
                }
                KeyTransition::Up => {
                    self.caps_down = false;
                    None
                }
            };
        }

        if vk == VK_NUMLOCK.0 {
            return match transition {
                KeyTransition::Down => {
                    self.layout_chord_armed = false;
                    self.layout_chord_tainted = true;
                    if !self.num_down {
                        self.num_down = true;
                        Some(ShellHookEvent::OsdLockKey(OsdLockKeyKind::NumLock))
                    } else {
                        None
                    }
                }
                KeyTransition::Up => {
                    self.num_down = false;
                    None
                }
            };
        }

        if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
            let is_down = transition == KeyTransition::Down;
            if vk == VK_LWIN.0 {
                self.lwin_down = is_down;
            } else {
                self.rwin_down = is_down;
            }
            return match transition {
                KeyTransition::Down => {
                    self.layout_chord_armed = false;
                    self.layout_chord_tainted = true;
                    None
                }
                KeyTransition::Up => {
                    self.layout_chord_armed = false;
                    if !mods.ctrl && !mods.alt && !mods.shift && !self.lwin_down && !self.rwin_down {
                        self.layout_chord_tainted = false;
                    }
                    if self.win_space_used {
                        self.win_space_used = false;
                        Some(ShellHookEvent::OsdLayoutHint {
                            allow_cross_window: true,
                        })
                    } else {
                        None
                    }
                }
            };
        }

        let effective_win_down = win_down || self.lwin_down || self.rwin_down;

        if vk == VK_SPACE.0 {
            if transition == KeyTransition::Down {
                self.layout_chord_armed = false;
                self.layout_chord_tainted = true;
                if effective_win_down && !mods.ctrl && !mods.alt {
                    self.win_space_used = true;
                    return Some(ShellHookEvent::OsdLayoutHint {
                        allow_cross_window: true,
                    });
                }
            }
            return None;
        }

        let is_mod_key = is_shift_vk(vk) || is_alt_vk(vk) || is_ctrl_vk(vk);
        if is_mod_key {
            let other_ctrl = mods.ctrl && !is_ctrl_vk(vk);
            let other_alt = mods.alt && !is_alt_vk(vk);
            let other_shift = mods.shift && !is_shift_vk(vk);
            return match transition {
                KeyTransition::Down => {
                    if effective_win_down {
                        self.layout_chord_armed = false;
                        self.layout_chord_tainted = true;
                        return None;
                    }
                    // Starting a fresh modifier chord with no OTHER modifier family held clears prior
                    // taint (Windows sets LLKHF_ALTDOWN -> mods.alt = true on WM_SYSKEYDOWN for Alt).
                    if !other_ctrl && !other_alt && !other_shift {
                        self.layout_chord_tainted = false;
                    }
                    let is_three_way = (is_shift_vk(vk) && other_alt && other_ctrl)
                        || (is_alt_vk(vk) && other_ctrl)
                        || (is_ctrl_vk(vk) && other_alt);
                    if is_three_way {
                        self.layout_chord_armed = false;
                        self.layout_chord_tainted = true;
                        return None;
                    }
                    if !self.layout_chord_tainted {
                        let is_layout_pair = (is_shift_vk(vk) && (other_alt ^ other_ctrl))
                            || (is_alt_vk(vk) && other_shift && !other_ctrl)
                            || (is_ctrl_vk(vk) && other_shift && !other_alt);
                        if is_layout_pair {
                            self.layout_chord_armed = true;
                        }
                    }
                    None
                }
                KeyTransition::Up => {
                    let emit = self.layout_chord_armed;
                    self.layout_chord_armed = false;
                    if !other_ctrl && !other_alt && !other_shift && !effective_win_down {
                        self.layout_chord_tainted = false;
                    }
                    emit.then_some(ShellHookEvent::OsdLayoutHint {
                        allow_cross_window: false,
                    })
                }
            };
        }

        if transition == KeyTransition::Down {
            // Any non-modifier key (e.g. Tab in Alt+Shift+Tab, Esc in Ctrl+Shift+Esc) taints chord.
            self.layout_chord_armed = false;
            self.layout_chord_tainted = true;
        }

        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellAppBarEvent {
    PositionChanged,
    FullscreenHint(bool),
    TaskbarCreated,
    DisplayChanged,
    DpiChanged(u32),
    DwmCompositionChanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkAreaSnapshot {
    pub work_area: PixelRect,
    pub primary_monitor: PixelRect,
    pub dpi: u32,
}

impl WorkAreaSnapshot {
    pub fn is_valid(&self) -> bool {
        is_valid_rect(self.work_area)
            && is_valid_rect(self.primary_monitor)
            && self.primary_monitor.covers(self.work_area)
            && self.dpi > 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WatchdogArgs {
    pub parent_pid: u32,
    pub work_area: Option<PixelRect>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchdogCli {
    NotWatchdog,
    Run(WatchdogArgs),
    Invalid(String),
}

/// RAII Win32 named mutex guard ensuring only one TestBar instance mutates shell state (AD-2).
/// Uses an unowned kernel mutex (`bInitialOwner = false`), so `Drop` only closes the handle
/// and is safe regardless of thread affinity.
pub struct SingleInstanceGuard {
    handle: isize,
}

impl SingleInstanceGuard {
    pub fn acquire() -> Result<Option<Self>, String> {
        Self::acquire_named(SINGLE_INSTANCE_MUTEX_NAME)
    }

    pub fn acquire_named(name: &str) -> Result<Option<Self>, String> {
        if name.is_empty() || name.contains('\0') {
            return Err(
                "single-instance mutex name must be non-empty and contain no NUL bytes".to_string(),
            );
        }
        unsafe {
            SetLastError(WIN32_ERROR(0));
            let wide_name = wide(name);
            let handle = CreateMutexW(None, false, PCWSTR(wide_name.as_ptr()))
                .map_err(|e| format!("CreateMutexW({name}) failed: {e}"))?;
            if handle.is_invalid() {
                return Err(format!("CreateMutexW({name}) returned invalid handle"));
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return Ok(None);
            }
            Ok(Some(Self {
                handle: handle.0 as isize,
            }))
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(self.handle as *mut _));
            }
            self.handle = 0;
        }
    }
}

pub fn clean_exit_event_name(pid: u32) -> String {
    format!(r"Local\TestBar_CleanExit_{pid}")
}

/// RAII Win32 manual-reset named event (`Local\TestBar_CleanExit_<pid>`) coordinating clean
/// shutdown between TestBar and its companion `--watchdog` process so the watchdog exits
/// silently on normal exit instead of racing `SPI_SETWORKAREA` twice.
pub struct CleanExitEventGuard {
    handle: isize,
    pid: u32,
}

impl CleanExitEventGuard {
    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn signal(&self) -> bool {
        if self.handle == 0 {
            return false;
        }
        unsafe { SetEvent(HANDLE(self.handle as *mut _)).is_ok() }
    }

    pub fn is_signaled(&self) -> bool {
        if self.handle == 0 {
            return false;
        }
        unsafe { WaitForSingleObject(HANDLE(self.handle as *mut _), 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for CleanExitEventGuard {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(self.handle as *mut _));
            }
            self.handle = 0;
        }
    }
}

/// Creates (or opens) the manual-reset named event `Local\TestBar_CleanExit_<pid>`.
pub fn create_clean_exit_event(pid: u32) -> Result<CleanExitEventGuard, String> {
    if pid == 0 {
        return Err("clean-exit event pid must be non-zero".to_string());
    }
    let name = clean_exit_event_name(pid);
    unsafe {
        let wide_name = wide(&name);
        let handle = CreateEventW(None, true, false, PCWSTR(wide_name.as_ptr()))
            .map_err(|e| format!("CreateEventW({name}) failed: {e}"))?;
        if handle.is_invalid() {
            return Err(format!("CreateEventW({name}) returned invalid handle"));
        }
        Ok(CleanExitEventGuard {
            handle: handle.0 as isize,
            pid,
        })
    }
}

/// Signals `Local\TestBar_CleanExit_<pid>` so an attached watchdog exits silently once the parent exits.
pub fn signal_clean_exit_event(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let name = clean_exit_event_name(pid);
    unsafe {
        let wide_name = wide(&name);
        if let Ok(handle) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(wide_name.as_ptr())) {
            let ok = SetEvent(handle).is_ok();
            let _ = CloseHandle(handle);
            return ok;
        }
    }
    false
}

/// Non-blocking check returning `true` when `Local\TestBar_CleanExit_<pid>` exists and is signaled.
pub fn is_clean_exit_signaled(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    const SYNCHRONIZE_RIGHT: SYNCHRONIZATION_ACCESS_RIGHTS =
        SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000);
    let name = clean_exit_event_name(pid);
    unsafe {
        let wide_name = wide(&name);
        if let Ok(handle) = OpenEventW(SYNCHRONIZE_RIGHT, false, PCWSTR(wide_name.as_ptr())) {
            let signaled = WaitForSingleObject(handle, 0) == WAIT_OBJECT_0;
            let _ = CloseHandle(handle);
            return signaled;
        }
    }
    false
}

/// Queries Windows `SPI_GETCLIENTAREAANIMATION` (`false` when OS "Animation effects" /
/// `prefers-reduced-motion` is disabled). Defaults to `true` if the OS call fails.
pub fn client_area_animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut BOOL as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    if ok {
        enabled.as_bool()
    } else {
        true
    }
}

pub fn is_valid_rect(rect: PixelRect) -> bool {
    rect.right > rect.left && rect.bottom > rect.top
}

pub fn format_workarea_arg(rect: PixelRect) -> String {
    format!("{},{},{},{}", rect.left, rect.top, rect.right, rect.bottom)
}

fn parse_workarea_arg(raw: &str) -> Result<PixelRect, String> {
    let parts: Vec<&str> = raw.split(',').collect();
    if parts.len() != 4 {
        return Err(format!("expected 4 comma-separated integers, got '{raw}'"));
    }
    let left = parts[0]
        .parse::<i32>()
        .map_err(|_| format!("invalid workarea left '{}'", parts[0]))?;
    let top = parts[1]
        .parse::<i32>()
        .map_err(|_| format!("invalid workarea top '{}'", parts[1]))?;
    let right = parts[2]
        .parse::<i32>()
        .map_err(|_| format!("invalid workarea right '{}'", parts[2]))?;
    let bottom = parts[3]
        .parse::<i32>()
        .map_err(|_| format!("invalid workarea bottom '{}'", parts[3]))?;
    let rect = PixelRect::new(left, top, right, bottom);
    if !is_valid_rect(rect) {
        return Err(format!(
            "inverted or empty workarea rect ({left},{top},{right},{bottom})"
        ));
    }
    Ok(rect)
}

fn parse_pid_arg(raw: &str) -> Result<u32, String> {
    match raw.parse::<u32>() {
        Ok(pid) if pid > 0 => Ok(pid),
        _ => Err(format!("invalid parent pid '{raw}'")),
    }
}

pub fn parse_watchdog_args(args: &[String]) -> WatchdogCli {
    let has_watchdog = args
        .iter()
        .skip(1)
        .any(|a| a == "--watchdog" || a.starts_with("--watchdog="));
    if !has_watchdog {
        return WatchdogCli::NotWatchdog;
    }

    let mut parent_pid: Option<u32> = None;
    let mut work_area: Option<PixelRect> = None;
    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--watchdog" {
            if parent_pid.is_some() {
                return WatchdogCli::Invalid("duplicate --watchdog flag".to_string());
            }
            let Some(val) = args.get(i + 1) else {
                return WatchdogCli::Invalid("missing parent pid after --watchdog".to_string());
            };
            match parse_pid_arg(val) {
                Ok(pid) => parent_pid = Some(pid),
                Err(reason) => return WatchdogCli::Invalid(reason),
            }
            i += 2;
        } else if let Some(val) = arg.strip_prefix("--watchdog=") {
            if parent_pid.is_some() {
                return WatchdogCli::Invalid("duplicate --watchdog flag".to_string());
            }
            match parse_pid_arg(val) {
                Ok(pid) => parent_pid = Some(pid),
                Err(reason) => return WatchdogCli::Invalid(reason),
            }
            i += 1;
        } else if arg == "--workarea" {
            if work_area.is_some() {
                return WatchdogCli::Invalid("duplicate --workarea flag".to_string());
            }
            let Some(val) = args.get(i + 1) else {
                return WatchdogCli::Invalid("missing value after --workarea".to_string());
            };
            match parse_workarea_arg(val) {
                Ok(rect) => work_area = Some(rect),
                Err(reason) => return WatchdogCli::Invalid(reason),
            }
            i += 2;
        } else if let Some(val) = arg.strip_prefix("--workarea=") {
            if work_area.is_some() {
                return WatchdogCli::Invalid("duplicate --workarea flag".to_string());
            }
            match parse_workarea_arg(val) {
                Ok(rect) => work_area = Some(rect),
                Err(reason) => return WatchdogCli::Invalid(reason),
            }
            i += 1;
        } else {
            return WatchdogCli::Invalid(format!("unexpected watchdog argument '{arg}'"));
        }
    }

    match parent_pid {
        Some(pid) => WatchdogCli::Run(WatchdogArgs {
            parent_pid: pid,
            work_area,
        }),
        None => WatchdogCli::Invalid("missing parent pid for --watchdog".to_string()),
    }
}

pub fn recovery_workarea_path() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    base.join("PrismBar").join("recovery-workarea.json")
}

/// Legacy TestBar work-area path retained as a read-only fallback so upgrades or crash recovery
/// across the TestBar -> PrismBar rename still restore the original Windows work area.
pub fn legacy_recovery_workarea_path() -> PathBuf {
    let base = dirs::data_local_dir()
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    base.join("TestBar").join("recovery-workarea.json")
}

pub fn load_workarea_snapshot_with_fallback(
    primary_path: &Path,
    legacy_path: &Path,
) -> Option<WorkAreaSnapshot> {
    load_workarea_snapshot_from(primary_path).or_else(|| load_workarea_snapshot_from(legacy_path))
}

pub fn primary_monitor_dpi() -> u32 {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() && dpi_x > 0 {
            return dpi_x;
        }
        96
    }
}

/// Returns the active monitor `HMONITOR` (under cursor via `MonitorFromPoint`, falling back to
/// the primary monitor) for monitor-scoped APIs such as DXVA2 display brightness fallback (`AD-13`).
pub fn active_monitor_hmonitor() -> isize {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
            if !hmon.0.is_null() {
                return hmon.0 as isize;
            }
        }
        MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY).0 as isize
    }
}

/// Pure parser for Windows Accessibility `TextScaleFactor` (DWORD percent, default 100, clamped 100..=225).
pub fn parse_text_scale_factor(raw: Option<u32>) -> f64 {
    let pct = raw.unwrap_or(MIN_TEXT_SCALE_PERCENT);
    let clamped = pct.clamp(MIN_TEXT_SCALE_PERCENT, MAX_TEXT_SCALE_PERCENT);
    clamped as f64 / 100.0
}

/// Reads `HKCU\Software\Microsoft\Accessibility\TextScaleFactor` (DWORD) and returns
/// the WebView2 rasterization text-scale multiplier (`1.0..=2.25`).
pub fn windows_text_scale_factor() -> f64 {
    let raw = unsafe {
        let subkey = wide(ACCESSIBILITY_SUBKEY);
        let value_name = wide(TEXT_SCALE_FACTOR_VALUE);
        let mut value: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value_name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut c_void),
            Some(&mut size),
        );
        if status == ERROR_SUCCESS {
            Some(value)
        } else {
            None
        }
    };
    parse_text_scale_factor(raw)
}

pub fn query_current_workarea_snapshot() -> Option<WorkAreaSnapshot> {
    unsafe {
        let mut wa = RECT::default();
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut wa as *mut RECT as *mut c_void),
            Default::default(),
        )
        .is_err()
        {
            return None;
        }
        let snap = WorkAreaSnapshot {
            work_area: PixelRect::new(wa.left, wa.top, wa.right, wa.bottom),
            primary_monitor: primary_monitor_rect().to_pixel_rect(),
            dpi: primary_monitor_dpi(),
        };
        if snap.is_valid() {
            Some(snap)
        } else {
            None
        }
    }
}

pub fn save_workarea_snapshot_to(path: &Path, snapshot: &WorkAreaSnapshot) -> Result<(), String> {
    if !snapshot.is_valid() {
        return Err("cannot save invalid or inverted work-area snapshot".to_string());
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create recovery directory: {e}"))?;
    }
    let payload = serde_json::to_string_pretty(snapshot)
        .map_err(|e| format!("failed to serialize work-area snapshot: {e}"))?;

    let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("recovery-workarea.json");
    let tmp_path = path.with_file_name(format!("{file_name}.{}.{}.tmp", std::process::id(), seq));

    let write_res: Result<(), String> = (|| {
        let mut file = std::fs::File::create(&tmp_path)
            .map_err(|e| format!("failed to create temp recovery file: {e}"))?;
        file.write_all(payload.as_bytes())
            .map_err(|e| format!("failed to write temp recovery file: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("failed to sync temp recovery file: {e}"))?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(format!("failed to atomically replace recovery file: {err}"));
    }
    Ok(())
}

pub fn load_workarea_snapshot_from(path: &Path) -> Option<WorkAreaSnapshot> {
    let raw = std::fs::read_to_string(path).ok()?;
    let snap: WorkAreaSnapshot = serde_json::from_str(&raw).ok()?;
    if snap.is_valid() {
        Some(snap)
    } else {
        None
    }
}

fn is_snapshot_compatible(
    snap: &WorkAreaSnapshot,
    current_monitor: PixelRect,
    current_dpi: u32,
) -> bool {
    snap.is_valid() && snap.primary_monitor == current_monitor && snap.dpi == current_dpi
}

fn is_native_taskbar_visible() -> bool {
    unsafe {
        if let Some(hwnd) = crate::tray_spy::find_real_explorer_shell_tray_hwnd() {
            return IsWindowVisible(hwnd).as_bool();
        }
        false
    }
}

fn select_capture_snapshot(
    current: WorkAreaSnapshot,
    native_taskbar_visible: bool,
    existing_disk: Option<WorkAreaSnapshot>,
) -> (WorkAreaSnapshot, bool) {
    if !native_taskbar_visible {
        if let Some(disk) = existing_disk {
            if is_snapshot_compatible(&disk, current.primary_monitor, current.dpi) {
                return (disk, false);
            }
        }
    }
    (current, true)
}

pub fn capture_and_persist_original_workarea() -> Option<WorkAreaSnapshot> {
    let current = query_current_workarea_snapshot()?;
    let path = recovery_workarea_path();
    let legacy_path = legacy_recovery_workarea_path();
    let primary_disk = load_workarea_snapshot_from(&path);
    let existing_disk = primary_disk.or_else(|| load_workarea_snapshot_from(&legacy_path));
    let (chosen, should_persist) =
        select_capture_snapshot(current, is_native_taskbar_visible(), existing_disk);
    {
        let mut guard = ORIGINAL_WORKAREA.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(chosen);
    }
    if should_persist || primary_disk.is_none() {
        let _ = save_workarea_snapshot_to(&path, &chosen);
    }
    Some(chosen)
}

fn is_workarea_compatible_with_monitor(wa: PixelRect, current_monitor: PixelRect) -> bool {
    if !is_valid_rect(wa) || !is_valid_rect(current_monitor) || !current_monitor.covers(wa) {
        return false;
    }
    let matched_edges = u8::from(wa.left == current_monitor.left)
        + u8::from(wa.top == current_monitor.top)
        + u8::from(wa.right == current_monitor.right)
        + u8::from(wa.bottom == current_monitor.bottom);
    if matched_edges < 3 {
        return false;
    }
    wa.width() >= (current_monitor.width() / 2) && wa.height() >= (current_monitor.height() / 2)
}

#[cfg(test)]
fn resolve_recovery_workarea(
    explicit: Option<PixelRect>,
    in_memory: Option<WorkAreaSnapshot>,
    disk_path: &Path,
    current_monitor: PixelRect,
    current_dpi: u32,
) -> Option<PixelRect> {
    resolve_recovery_workarea_with_fallback(
        explicit,
        in_memory,
        disk_path,
        disk_path,
        current_monitor,
        current_dpi,
    )
}

fn resolve_recovery_workarea_with_fallback(
    explicit: Option<PixelRect>,
    in_memory: Option<WorkAreaSnapshot>,
    primary_disk_path: &Path,
    legacy_disk_path: &Path,
    current_monitor: PixelRect,
    current_dpi: u32,
) -> Option<PixelRect> {
    let disk_snap = load_workarea_snapshot_with_fallback(primary_disk_path, legacy_disk_path);
    let explicit_valid = explicit.filter(|&r| {
        if !is_workarea_compatible_with_monitor(r, current_monitor) {
            return false;
        }
        // If explicit --workarea matches an existing snapshot whose monitor or DPI no longer matches,
        // reject it instead of restoring stale DPI-mismatched work-area geometry.
        if let Some(mem) = in_memory {
            if mem.work_area == r && !is_snapshot_compatible(&mem, current_monitor, current_dpi) {
                return false;
            }
        }
        if let Some(disk) = disk_snap {
            if disk.work_area == r && !is_snapshot_compatible(&disk, current_monitor, current_dpi) {
                return false;
            }
        }
        true
    });

    explicit_valid
        .or_else(|| {
            in_memory
                .filter(|s| {
                    is_snapshot_compatible(s, current_monitor, current_dpi)
                        && is_workarea_compatible_with_monitor(s.work_area, current_monitor)
                })
                .map(|s| s.work_area)
        })
        .or_else(|| {
            disk_snap
                .filter(|s| {
                    is_snapshot_compatible(s, current_monitor, current_dpi)
                        && is_workarea_compatible_with_monitor(s.work_area, current_monitor)
                })
                .map(|s| s.work_area)
        })
}

fn get_recovery_workarea(explicit: Option<PixelRect>) -> Option<PixelRect> {
    let in_memory = *ORIGINAL_WORKAREA.lock().unwrap_or_else(|e| e.into_inner());
    let mon_px = primary_monitor_rect().to_pixel_rect();
    let dpi = primary_monitor_dpi();
    resolve_recovery_workarea_with_fallback(
        explicit,
        in_memory,
        &recovery_workarea_path(),
        &legacy_recovery_workarea_path(),
        mon_px,
        dpi,
    )
}

fn invoke_chained_panic_restore<R, P>(restore_fn: R, prev_hook: P)
where
    R: FnOnce(),
    P: FnOnce(),
{
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(restore_fn));
    prev_hook();
}

/// Installs an idempotent chained Rust panic hook that restores the native taskbar
/// non-blockingly without double-panicking before delegating to the previous panic hook.
pub fn install_panic_restore_hook() {
    if PANIC_HOOK_INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        invoke_chained_panic_restore(restore_native_taskbar_nonblocking, || prev_hook(info));
    }));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub width: i32,
    pub height: i32,
    pub dpi: u32,
}

impl MonitorRect {
    pub fn to_pixel_rect(self) -> PixelRect {
        PixelRect::new(self.left, self.top, self.right, self.bottom)
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

unsafe fn monitor_dpi(hmon: HMONITOR) -> u32 {
    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() && dpi_x > 0 {
        dpi_x
    } else {
        96
    }
}

pub fn primary_monitor_rect() -> MonitorRect {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            let r = info.rcMonitor;
            return MonitorRect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
                width: r.right - r.left,
                height: r.bottom - r.top,
                dpi: monitor_dpi(hmon),
            };
        }
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        MonitorRect {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
            width: w,
            height: h,
            dpi: 96,
        }
    }
}

/// Enumerates all non-primary display monitors via `EnumDisplayMonitors` with exact
/// physical bounds and per-monitor effective DPI, sorted deterministically by `(left, top)`.
pub fn secondary_monitor_rects() -> Vec<MonitorRect> {
    extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        unsafe {
            let out = &mut *(lparam.0 as *mut Vec<MonitorRect>);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut info).as_bool()
                && (info.dwFlags & MONITORINFOF_PRIMARY) == 0
            {
                let r = info.rcMonitor;
                out.push(MonitorRect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                    width: r.right - r.left,
                    height: r.bottom - r.top,
                    dpi: monitor_dpi(hmon),
                });
            }
        }
        BOOL(1)
    }

    let mut monitors: Vec<MonitorRect> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_proc),
            LPARAM(&mut monitors as *mut _ as isize),
        );
    }
    monitors.sort_by_key(|m| (m.left, m.top));
    monitors
}

fn monitor_work_area_from_hmonitor(hmon: HMONITOR) -> Option<MonitorWorkArea> {
    if hmon.is_invalid() {
        return None;
    }
    unsafe {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut MONITORINFO).as_bool() {
            return None;
        }
        let end = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let id = String::from_utf16_lossy(&info.szDevice[..end]).trim().to_string();
        let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
        let mr = info.monitorInfo.rcMonitor;
        let wr = info.monitorInfo.rcWork;
        Some(MonitorWorkArea {
            id: if id.is_empty() {
                if is_primary {
                    "primary".to_string()
                } else {
                    format!("display_{}_{}", mr.left, mr.top)
                }
            } else {
                id
            },
            is_primary,
            monitor_rect: PixelRect::new(mr.left, mr.top, mr.right, mr.bottom),
            work_area: PixelRect::new(wr.left, wr.top, wr.right, wr.bottom),
            dpi: monitor_dpi(hmon),
        })
    }
}

/// Enumerates all attached display monitors with stable Win32 device IDs (`MONITORINFOEXW::szDevice`),
/// physical monitor rects, DPI-aware work areas, and effective DPIs (`AD-9` §5).
/// Primary monitor is ordered first, followed deterministically by `(left, top)`.
pub fn enumerate_monitors_with_work_area() -> Vec<MonitorWorkArea> {
    extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        unsafe {
            let out = &mut *(lparam.0 as *mut Vec<MonitorWorkArea>);
            if let Some(m) = monitor_work_area_from_hmonitor(hmon) {
                out.push(m);
            }
        }
        BOOL(1)
    }

    let mut monitors: Vec<MonitorWorkArea> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_proc),
            LPARAM(&mut monitors as *mut _ as isize),
        );
    }
    monitors.sort_by_key(|m| (!m.is_primary, m.monitor_rect.left, m.monitor_rect.top));
    monitors
}

/// Resolves the `MonitorWorkArea` currently hosting `hwnd_raw`.
pub fn monitor_work_area_for_hwnd(hwnd_raw: isize) -> Option<MonitorWorkArea> {
    if hwnd_raw == 0 {
        return None;
    }
    let hmon = unsafe { MonitorFromWindow(HWND(hwnd_raw as *mut _), MONITOR_DEFAULTTONEAREST) };
    monitor_work_area_from_hmonitor(hmon)
}

/// Resolves the `MonitorWorkArea` hosting the live external foreground window (ignoring PrismBar's
/// own process, desktop shell classes, and Windows' transient `Win+Space` input switcher).
pub fn monitor_work_area_for_foreground_external() -> Option<MonitorWorkArea> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindow(fg).as_bool() || !IsWindowVisible(fg).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let mut cls_buf = [0u16; 64];
        let cls_len = GetClassNameW(fg, &mut cls_buf);
        if cls_len > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Shell_InputSwitchTopLevelWindow"
                    | "Shell_InputSwitchDismissOverlay"
            ) {
                return None;
            }
        }
        monitor_work_area_for_hwnd(fg.0 as isize)
    }
}

/// Returns `true` when `hwnd_raw` is an existing, visible, non-minimized, non-cloaked window
/// safe to receive restored foreground focus when an overlay dismisses.
pub fn is_valid_focusable_window(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        IsWindow(hwnd).as_bool()
            && IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && !is_window_cloaked_win32(hwnd)
    }
}

/// Returns the live OS cursor position in physical screen coordinates.
pub fn current_cursor_pos() -> Option<(i32, i32)> {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }
}

/// Returns the current foreground HWND as a raw `isize` (or `0` when none).
pub fn current_foreground_hwnd() -> isize {
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && IsWindow(fg).as_bool() {
            fg.0 as isize
        } else {
            0
        }
    }
}

/// Returns `true` while the primary left mouse button is physically held down.
pub fn is_primary_mouse_button_down() -> bool {
    is_vk_physically_down(VK_LBUTTON)
}

/// Minimizes a desktop shell window cleanly via `ShowWindow(SW_MINIMIZE)`.
pub fn minimize_window(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if IsWindow(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
        }
    }
}

/// Returns the visible on-screen pixel bounds of a frameless desktop window (`explorer`, `task_manager`).
/// When natively maximized (`IsZoomed`), insets the raw `GetWindowRect` by the invisible
/// `SM_CXSIZEFRAME + SM_CXPADDEDBORDER` border so the DComp blur underlay never spills outside the
/// monitor work area.
pub fn get_desktop_visible_pixel_rect(hwnd_raw: isize) -> Option<PixelRect> {
    let mut rect = get_window_pixel_rect(hwnd_raw)?;
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if IsWindow(hwnd).as_bool() && IsZoomed(hwnd).as_bool() {
            let dpi = GetDpiForWindow(hwnd).max(96);
            let frame_pad = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            if frame_pad > 0 && rect.width() > frame_pad * 2 && rect.height() > frame_pad * 2 {
                rect = PixelRect::new(
                    rect.left + frame_pad,
                    rect.top + frame_pad,
                    rect.right - frame_pad,
                    rect.bottom - frame_pad,
                );
            }
        }
    }
    Some(rect)
}

/// Returns `true` when `hwnd_raw` is natively maximized (`WS_MAXIMIZE` / `IsZoomed`).
pub fn is_window_zoomed(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        IsWindow(hwnd).as_bool() && IsZoomed(hwnd).as_bool()
    }
}

/// Clears native `WS_MAXIMIZE` (`IsZoomed`) on a desktop window so subsequent floating or
/// work-area bounds are never inset by `WM_NCCALCSIZE` maximize frame pads.
/// Updates `desktop_zoomed_state` first so programmatic restores never fire a spurious deferred
/// zoom-change callback, and strips `WS_MAXIMIZE` silently when hidden so a hidden window is never
/// prematurely displayed by `SW_RESTORE`.
pub fn restore_zoomed_window(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if IsWindow(hwnd).as_bool() && IsZoomed(hwnd).as_bool() {
            if let Ok(mut map) = desktop_zoomed_state().lock() {
                map.insert(hwnd_raw, false);
            }
            if IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let next_style =
                    style & !(windows::Win32::UI::WindowsAndMessaging::WS_MAXIMIZE.0 as isize);
                SetWindowLongPtrW(hwnd, GWL_STYLE, next_style);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

/// Clears minimized (`WS_MINIMIZE` / `IsIconic`) state silently while hidden so subsequent
/// `set_window_bounds_atomic` positions & sizes the real restored client area without showing a
/// stale frame or leaving the window parked at `(-32000, -32000)`.
pub fn clear_iconic_while_hidden(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if IsWindow(hwnd).as_bool() && IsIconic(hwnd).as_bool() {
            if IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            if IsIconic(hwnd).as_bool() {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let next_style =
                    style & !(windows::Win32::UI::WindowsAndMessaging::WS_MINIMIZE.0 as isize);
                SetWindowLongPtrW(hwnd, GWL_STYLE, next_style);
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    0,
                    0,
                    0,
                    0,
                    SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct DesktopRoundedRegionState {
    last_w: i32,
    last_h: i32,
    last_rad_px: i32,
    restored_radius_px: f32,
}

static DESKTOP_ROUNDED_REGION_STATE: OnceLock<Mutex<HashMap<isize, DesktopRoundedRegionState>>> =
    OnceLock::new();

fn desktop_rounded_region_store() -> &'static Mutex<HashMap<isize, DesktopRoundedRegionState>> {
    DESKTOP_ROUNDED_REGION_STATE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Applies an exact Win32 rounded-rectangle clip region (`SetWindowRgn(CreateRoundRectRgn)`) to
/// frameless `DWMNCRP_DISABLED` desktop windows (`explorer`, `task_manager`) so the 4 outer corner
/// triangles behind the CSS `border-radius` chassis are 100% transparent instead of showing solid
/// black GDI `BLACKNESS` pixels, while keeping `DWMNCRP_DISABLED` (zero ghost caption buttons) and
/// clearing the region cleanly when maximized (`radius_px < 1.0`).
pub fn sync_desktop_window_rounded_region(hwnd_raw: isize, radius_px: f32) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return;
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 0 || h <= 0 {
            return;
        }
        apply_desktop_rounded_region_dims(hwnd, hwnd_raw, w, h, radius_px);
    }
}

unsafe fn apply_desktop_rounded_region_dims(
    hwnd: HWND,
    hwnd_raw: isize,
    w: i32,
    h: i32,
    radius_px: f32,
) {
    let target_rad = if !radius_px.is_finite() || radius_px < 1.0 {
        0
    } else {
        (radius_px.round() as i32).min(w / 2).min(h / 2)
    };
    {
        let mut map = desktop_rounded_region_store()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let prev = map.get(&hwnd_raw).copied();
        let next_restored = if radius_px.is_finite() && radius_px >= 1.0 {
            radius_px
        } else {
            prev.map(|p| p.restored_radius_px).unwrap_or(0.0)
        };
        if let Some(p) = prev {
            if p.last_w == w && p.last_h == h && p.last_rad_px == target_rad {
                if (p.restored_radius_px - next_restored).abs() > 0.01 {
                    map.insert(
                        hwnd_raw,
                        DesktopRoundedRegionState {
                            restored_radius_px: next_restored,
                            ..p
                        },
                    );
                }
                return;
            }
        }
        map.insert(
            hwnd_raw,
            DesktopRoundedRegionState {
                last_w: w,
                last_h: h,
                last_rad_px: target_rad,
                restored_radius_px: next_restored,
            },
        );
    }

    if target_rad <= 0 {
        let _ = SetWindowRgn(hwnd, HRGN::default(), true);
    } else {
        let diam = target_rad.saturating_mul(2);
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, diam, diam);
        if !rgn.is_invalid() {
            // On success Windows owns `rgn`; only delete if SetWindowRgn failed (returns 0).
            if SetWindowRgn(hwnd, rgn, true) == 0 {
                let _ = DeleteObject(rgn);
            }
        }
    }
}

unsafe fn refresh_desktop_window_rounded_region(hwnd: HWND, hwnd_raw: isize, w: i32, h: i32) {
    if w <= 0 || h <= 0 {
        return;
    }
    if IsZoomed(hwnd).as_bool() {
        apply_desktop_rounded_region_dims(hwnd, hwnd_raw, w, h, 0.0);
        return;
    }
    let stored_radius = desktop_rounded_region_store()
        .lock()
        .ok()
        .and_then(|m| m.get(&hwnd_raw).map(|s| s.restored_radius_px))
        .unwrap_or(0.0);
    if stored_radius >= 1.0 {
        apply_desktop_rounded_region_dims(hwnd, hwnd_raw, w, h, stored_radius);
    }
}

/// Keeps DWM window corner rounding disabled on frameless desktop windows (`explorer`,
/// `task_manager`) because `DWMNCRP_DISABLED` delegates exact corner curvature (Sharp / Standard /
/// Soft) to CSS `border-radius` + our DComp Liquid Glass surface without DWM frame chrome.
pub fn set_desktop_window_corner_preference(hwnd_raw: isize, _rounded: bool) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let pref = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

/// Clears the parent HWND's 32-bit GDI redirection bitmap to all-zero RGBA `(0, 0, 0, 0)` without
/// touching child WebView2 DirectComposition visuals. Guarantees that no accidental GDI Aero-Basic
/// caption/border pixels painted by `user32`/`tao` can ever bleed through translucent Liquid Glass.
unsafe fn clear_desktop_gdi_surface(hwnd: HWND) {
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_ok() {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w > 0 && h > 0 {
            let hdc = GetDCEx(hwnd, HRGN::default(), DCX_WINDOW | DCX_CACHE);
            if !hdc.0.is_null() {
                let _ = PatBlt(hdc, 0, 0, w, h, BLACKNESS);
                let _ = ReleaseDC(hwnd, hdc);
            }
        }
    }
}

#[repr(C)]
struct WtaOptions {
    dw_flags: u32,
    dw_mask: u32,
}

#[link(name = "uxtheme")]
extern "system" {
    fn SetWindowThemeAttribute(
        hwnd: HWND,
        e_attribute: i32,
        pv_attribute: *const c_void,
        cb_attribute: u32,
    ) -> i32;
}

/// Applies frameless desktop-app styling (`explorer`, `task_manager`) while keeping full standard
/// resizable app window styles (`WS_OVERLAPPED | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU |
/// WS_MINIMIZEBOX | WS_MAXIMIZEBOX` + `WS_EX_APPWINDOW`) so external window managers (Windropper,
/// FancyZones, AquaSnap, Windows Snap) discover, drag, resize, and snap them cleanly with exact
/// 1:1 `DWMWA_EXTENDED_FRAME_BOUNDS`.
///
/// Prevents BOTH Win11 DWM ghost caption buttons AND legacy GDI Aero-Basic titlebar bleed by
/// combining:
/// 1. `DWMNCRP_DISABLED` + `DWMWA_COLOR_NONE` + `DWMWCP_DONOTROUND` (DWM reports `0x0` caption
///    button bounds and draws zero non-client pixels; CSS + DComp `backdrop.rs` own corner radius).
/// 2. `SetWindowThemeAttribute(WTA_NONCLIENT, WTNCA_NODRAWCAPTION | WTNCA_NODRAWICON | WTNCA_NOSYSMENU | WTNCA_NOMIRRORHELP)`.
/// 3. Subclass `WM_NCCALCSIZE -> 0`, `WM_NCPAINT -> 0`, `WM_ERASEBKGND -> 1`, `WM_NCACTIVATE`
///    forwarding `LPARAM(-1)`, `WS_VISIBLE` guard around `DefWindowProcW` for `WM_SETTEXT` /
///    `WM_SETICON`, and `clear_desktop_gdi_surface` (`PatBlt(BLACKNESS)` -> `0x00000000` alpha=0 on
///    parent GDI DC).
pub fn style_desktop_window(hwnd_raw: isize, label: &'static str, always_on_top: bool) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        if !IsWindow(HWND(hwnd_raw as *mut _)).as_bool() {
            return;
        }
    }
    // Install borderless non-client subclass BEFORE mutating GWL_STYLE / SWP_FRAMECHANGED so
    // `WM_NCCALCSIZE`, `WM_NCPAINT`, `WM_ERASEBKGND`, and `WM_NCACTIVATE` are intercepted immediately.
    install_desktop_window_subclass(hwnd_raw, label);

    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);

        // Strip `WS_CLIPCHILDREN` on owner-hosted desktop windows: WebView2's `WRY_WEBVIEW` child
        // lacks `WS_EX_NOREDIRECTIONBITMAP` and fills 100% of the client area, so `WS_CLIPCHILDREN`
        // clips away 100% of an owner-hosted `DesktopWindowTarget(owner, false)` `HostBackdropBrush`
        // visual. WebView2 renders via D3D DComp (`WS_EX_NOREDIRECTIONBITMAP`) above our visual, and
        // `WM_ERASEBKGND -> 1` keeps the parent GDI surface untouched.
        let strip_style =
            (WS_POPUP.0 | WS_BORDER.0 | WS_DLGFRAME.0 | WS_CLIPCHILDREN.0) as isize;
        let add_style = (WS_OVERLAPPED.0
            | WS_CAPTION.0
            | WS_THICKFRAME.0
            | WS_SYSMENU.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0
            | WS_CLIPSIBLINGS.0) as isize;
        let mut style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        style = (style & !strip_style) | add_style;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);

        let strip_ex = (WS_EX_TOOLWINDOW.0
            | WS_EX_NOACTIVATE.0
            | WS_EX_WINDOWEDGE.0
            | WS_EX_DLGMODALFRAME.0
            | WS_EX_CLIENTEDGE.0) as isize;
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        ex &= !strip_ex;
        ex |= WS_EX_APPWINDOW.0 as isize;
        if always_on_top {
            ex |= WS_EX_TOPMOST.0 as isize;
        } else {
            ex &= !(WS_EX_TOPMOST.0 as isize);
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);

        // Instruct uxtheme never to draw caption text, icon, or system menu chrome.
        const WTA_NONCLIENT: i32 = 1;
        const WTNCA_ALL_SUPPRESS: u32 = 0x0000_000F; // NODRAWCAPTION | NODRAWICON | NOSYSMENU | NOMIRRORHELP
        let wta = WtaOptions {
            dw_flags: WTNCA_ALL_SUPPRESS,
            dw_mask: WTNCA_ALL_SUPPRESS,
        };
        let _ = SetWindowThemeAttribute(
            hwnd,
            WTA_NONCLIENT,
            &wta as *const WtaOptions as *const c_void,
            std::mem::size_of::<WtaOptions>() as u32,
        );

        let ncrp = DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            &ncrp as *const _ as *const _,
            std::mem::size_of_val(&ncrp) as u32,
        );
        let border_none: u32 = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_none as *const _ as *const _,
            std::mem::size_of_val(&border_none) as u32,
        );
        let pref = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );

        // Replace `tao`'s legacy Vista `DwmEnableBlurBehindWindow(CreateRectRgn(0,0,-1,-1))`
        // (which suppresses Win11 `HostBackdropBrush` on owner-hosted DComp targets) with a
        // full-sheet `DwmExtendFrameIntoClientArea(-1)` so owner-hosted Gaussian blur composites
        // cleanly behind WebView2 with 0-frame atomic DWM drag.
        let disable_legacy_bb = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE,
            fEnable: BOOL(0),
            hRgnBlur: HRGN::default(),
            fTransitionOnMaximized: BOOL(0),
        };
        let _ = DwmEnableBlurBehindWindow(hwnd, &disable_legacy_bb);
        let sheet_margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &sheet_margins);

        let z_insert = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = SetWindowPos(
            hwnd,
            z_insert,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOCOPYBITS,
        );
        clear_desktop_gdi_surface(hwnd);
    }
}

/// Switches a frameless desktop window between topmost (`HWND_TOPMOST`) and normal
/// (`HWND_NOTOPMOST`) Z-order bands without stealing focus or adding frame borders.
pub fn set_desktop_window_topmost(hwnd_raw: isize, always_on_top: bool) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let z_insert = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = SetWindowPos(
            hwnd,
            z_insert,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOCOPYBITS,
        );
    }
}

/// Shows or hides a frameless desktop window (`explorer` / `task_manager`) via `SW_SHOW`/`SW_HIDE`
/// respecting its non-topmost or Always-on-Top Z-order band (`AD-9` §1, §3).
pub fn set_desktop_window_visible(hwnd_raw: isize, visible: bool, always_on_top: bool) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        if visible {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            if always_on_top {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                );
            }
            force_focus_window(hwnd_raw);
            clear_desktop_gdi_surface(hwnd);
        } else {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

/// Surfaces a desktop window cleanly above fullscreen/borderless apps (`Ctrl+Shift+Esc` over games,
/// `Win+E` / external Explorer handoffs over browsers) without leaving a non-Always-on-Top window
/// permanently pinned topmost (`AD-9`, `AD-11`).
pub fn bring_desktop_window_over_fullscreen(hwnd_raw: isize, always_on_top: bool) {
    let _ = bring_desktop_window_to_foreground_verified(hwnd_raw, always_on_top);
}

unsafe fn is_window_cloaked_win32(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
}

unsafe fn is_window_foreground_owned(hwnd: HWND) -> bool {
    let fg = GetForegroundWindow();
    if fg.0.is_null() {
        return false;
    }
    if fg == hwnd {
        return true;
    }
    GetAncestor(fg, GA_ROOT) == hwnd
}

/// Returns `true` strictly when `hwnd_raw` is an existing, visible, non-minimized, non-cloaked
/// window that currently owns foreground focus.
pub fn is_desktop_window_visible_and_foreground(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        IsWindow(hwnd).as_bool()
            && IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && !is_window_cloaked_win32(hwnd)
            && is_window_foreground_owned(hwnd)
    }
}

/// Surfaces a desktop window and verifies it is visible, uncloaked, restored, and actually foreground.
/// Used by the transactional native Explorer interceptor so native Explorer is NEVER closed if
/// Windows foreground locks prevented Obsidian Explorer from genuinely surfacing in front.
pub fn bring_desktop_window_to_foreground_verified(hwnd_raw: isize, always_on_top: bool) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        for attempt in 0..2 {
            allow_set_foreground_any();
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            } else {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | SWP_NOCOPYBITS,
            );
            let focused = force_focus_window_verified(hwnd_raw);
            clear_desktop_gdi_surface(hwnd);
            if !always_on_top {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                );
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOCOPYBITS,
                );
            }
            if focused && is_desktop_window_visible_and_foreground(hwnd_raw) {
                return true;
            }
            if attempt == 0 {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
        is_desktop_window_visible_and_foreground(hwnd_raw)
    }
}

/// Re-asserts strictly non-activating, OS-level cross-process click-through styles
/// (`WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT`) on `osd`
/// without calling `SetWindowPos(..., SWP_FRAMECHANGED)` so WebView2 never flickers (`AD-1`).
///
/// Setting `WS_EX_LAYERED | WS_EX_TRANSPARENT` + `SetLayeredWindowAttributes(..., 255, LWA_ALPHA)`
/// ensures Win32 hit-testing skips BOTH the outer `Tauri Window` HWND AND its out-of-process
/// `Chrome_WidgetWin_1` WebView2 child HWND so clicks over an OSD never steal game focus, while
/// keeping the `DwmEnableBlurBehindWindow` window 100% visible with per-pixel alpha intact.
pub fn ensure_osd_non_activating_click_through(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let strip = (WS_EX_APPWINDOW.0
            | WS_EX_WINDOWEDGE.0
            | WS_EX_DLGMODALFRAME.0
            | WS_EX_CLIENTEDGE.0) as isize;
        let required = (WS_EX_TOOLWINDOW.0
            | WS_EX_NOACTIVATE.0
            | WS_EX_LAYERED.0
            | WS_EX_TRANSPARENT.0) as isize;
        let next = (current & !strip) | required;
        if next != current {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
        let mut cur_alpha: u8 = 0;
        let mut cur_flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        let lwa_ready = GetLayeredWindowAttributes(
            hwnd,
            None,
            Some(&mut cur_alpha),
            Some(&mut cur_flags),
        )
        .is_ok()
            && (cur_flags.0 & LWA_ALPHA.0) != 0
            && cur_alpha == 255;
        if !lwa_ready {
            let _ = SetLayeredWindowAttributes(
                hwnd,
                windows::Win32::Foundation::COLORREF(0),
                255,
                LWA_ALPHA,
            );
        }
    }
}

/// Styles the dedicated `osd` overlay strictly as `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE |
/// WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST` with permanent
/// `WM_MOUSEACTIVATE -> MA_NOACTIVATEANDEAT`, `WM_NCHITTEST -> HTTRANSPARENT`, and
/// `WM_SETFOCUS -> 0` blocking (`AD-13`).
pub fn style_osd_window(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    OSD_SUBCLASSED_HWND.store(hwnd_raw, Ordering::SeqCst);
    style_overlay_window(hwnd_raw, true);
    ensure_osd_non_activating_click_through(hwnd_raw);
}

/// Registers a desktop window HWND (`explorer` / `task_manager`) with the borderless subclass so
/// `WM_WINDOWPOSCHANGED` keeps its DComp underlay synchronized 1:1 during `startDragging` / custom
/// resize and `WM_EXITSIZEMOVE` persists final monitor bounds (`AD-9` §3, §5).
pub fn is_desktop_window_styled(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    desktop_subclass_labels()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(&hwnd_raw)
}

pub fn install_desktop_window_subclass(hwnd_raw: isize, label: &'static str) {
    if hwnd_raw == 0 {
        return;
    }
    desktop_subclass_labels()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(hwnd_raw, label);
    install_overlay_borderless_subclass(hwnd_raw);
}

/// Apply borderless tool-window topmost styling so windows never show in Alt+Tab
/// and never receive unwanted Windows 11 DWM square drop-shadow outlines or borders (BUG #2).
pub fn style_overlay_window(hwnd_raw: isize, no_activate: bool) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);

        let strip_style = (WS_CAPTION.0
            | WS_THICKFRAME.0
            | WS_BORDER.0
            | WS_DLGFRAME.0
            | WS_SYSMENU.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0) as isize;
        let add_style = (WS_POPUP.0 | WS_CLIPSIBLINGS.0 | WS_CLIPCHILDREN.0) as isize;
        let mut style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        style = (style & !strip_style) | add_style;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);

        let strip_ex = (WS_EX_APPWINDOW.0
            | WS_EX_WINDOWEDGE.0
            | WS_EX_DLGMODALFRAME.0
            | WS_EX_CLIENTEDGE.0) as isize;
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        ex &= !strip_ex;
        ex |= (WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize;
        if no_activate {
            ex |= WS_EX_NOACTIVATE.0 as isize;
        } else {
            ex &= !(WS_EX_NOACTIVATE.0 as isize);
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);

        let ncrp = DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            &ncrp as *const _ as *const _,
            std::mem::size_of_val(&ncrp) as u32,
        );

        let border_none: u32 = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_none as *const _ as *const _,
            std::mem::size_of_val(&border_none) as u32,
        );

        let pref = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );

        // Install borderless non-client subclass BEFORE SWP_FRAMECHANGED so neither the
        // initial frame change nor any later WM_NCACTIVATE / WM_NCPAINT can ever paint a
        // classic Windows caption bar onto a DWMNCRP_DISABLED transparent overlay.
        install_overlay_borderless_subclass(hwnd_raw);

        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOCOPYBITS,
        );
    }
}

/// Zero-stall foreground activation helper returning `true` strictly when `hwnd_raw` is visible,
/// uncloaked, restored, and actually owns foreground focus after activation:
/// 1. Fast path: if `hwnd` is already visible and foreground, return `true` immediately.
/// 2. Direct path: synchronous `ShowWindow` + `AllowSetForegroundWindow(ASFW_ANY)` + `BringWindowToTop`
///    + `SetForegroundWindow` with ZERO `AttachThreadInput`.
/// 3. Fallback: attach to `fg_tid` (and `target_tid` if distinct) only when direct activation was
///    rejected by Windows foreground lock, then detach immediately.
pub fn force_focus_window_verified(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        if is_desktop_window_visible_and_foreground(hwnd_raw) {
            return true;
        }

        // Fast direct attempt without AttachThreadInput.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if is_desktop_window_visible_and_foreground(hwnd_raw) {
            return true;
        }

        // Fallback: Windows foreground lock rejected direct SetForegroundWindow.
        let fg = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.0.is_null()
            && IsWindow(fg).as_bool()
            && !IsHungAppWindow(fg).as_bool()
        {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let target_tid = if !IsHungAppWindow(hwnd).as_bool() {
            GetWindowThreadProcessId(hwnd, None)
        } else {
            0
        };

        let attach_fg = fg_tid != 0 && fg_tid != cur_tid;
        let attach_target = target_tid != 0 && target_tid != cur_tid && target_tid != fg_tid;
        let fg_attached = attach_fg && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let target_attached =
            attach_target && AttachThreadInput(cur_tid, target_tid, true).as_bool();

        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if target_attached {
            let _ = AttachThreadInput(cur_tid, target_tid, false);
        }
        if fg_attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }

        if is_desktop_window_visible_and_foreground(hwnd_raw) {
            return true;
        }

        // Step 3: Alt-Tab semantic SwitchToThisWindow fallback (works even when the prior
        // foreground window is elevated and UIPI rejected AttachThreadInput).
        SwitchToThisWindow(hwnd, BOOL(1));
        is_desktop_window_visible_and_foreground(hwnd_raw)
    }
}

pub fn force_focus_window(hwnd_raw: isize) {
    let _ = force_focus_window_verified(hwnd_raw);
}

/// Grants foreground activation cleanly to a system-tray icon owner HWND WITHOUT ever calling
/// `ShowWindow(SW_SHOW)` / `SW_RESTORE` / `BringWindowToTop` (tray owner windows are frequently
/// hidden message-only/service HWNDs or minimized main windows — restoring/showing them breaks
/// 1st-click native context menus).
pub fn grant_tray_foreground_no_show(hwnd_raw: isize, target_pid: u32) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        if target_pid != 0 {
            let _ = AllowSetForegroundWindow(target_pid);
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let mut cls_buf = [0u16; 64];
        let cls_len = GetClassNameW(hwnd, &mut cls_buf);
        if cls_len > 0
            && String::from_utf16_lossy(&cls_buf[..cls_len as usize]).starts_with("H.NotifyIcon_")
        {
            return true;
        }
        if SetForegroundWindow(hwnd).as_bool() || GetForegroundWindow() == hwnd {
            return true;
        }
        let fg = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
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
}

/// Atomically applies physical pixel position, size, and optional topmost Z-order in a single
/// `SetWindowPos` call without activating or showing a hidden window.
pub fn set_window_bounds_atomic(
    hwnd_raw: isize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    topmost: bool,
) {
    if hwnd_raw == 0 || w <= 0 || h <= 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let (z_insert, flags) = if topmost {
            (HWND_TOPMOST, SWP_NOACTIVATE | SWP_NOCOPYBITS)
        } else {
            (HWND::default(), SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS)
        };
        let _ = SetWindowPos(hwnd, z_insert, x, y, w, h, flags);
    }
}

/// Smooth cubic ease-out horizontal interpolation helper for `glide_window_x_dwm`.
pub fn interpolate_glide_x(from_x: i32, to_x: i32, progress: f64) -> i32 {
    let t = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let eased = 1.0 - (1.0 - t).powi(3);
    from_x + (((to_x - from_x) as f64) * eased).round() as i32
}

/// Cancels any currently running `glide_window_x_dwm` animation immediately.
pub fn cancel_window_x_glide() {
    WINDOW_GLIDE_GEN.fetch_add(1, Ordering::AcqRel);
}

/// Glides a visible window horizontally using `SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE`
/// synced to `DwmFlush()` so WebView2 never reallocates its swapchain during preview scrubbing.
pub fn glide_window_x_dwm(hwnd_raw: isize, from_x: i32, to_x: i32, y: i32, duration_ms: u64) {
    let my_gen = WINDOW_GLIDE_GEN.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    if hwnd_raw == 0 {
        return;
    }
    if duration_ms == 0 || from_x == to_x {
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            if IsWindow(hwnd).as_bool() {
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    to_x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        return;
    }

    let duration_f = duration_ms.clamp(1, 1000) as f64;
    std::thread::spawn(move || unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        let started = std::time::Instant::now();
        let mut last_x = from_x;
        loop {
            if WINDOW_GLIDE_GEN.load(Ordering::Acquire) != my_gen {
                break;
            }
            if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
                break;
            }
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            let progress = (elapsed_ms / duration_f).min(1.0);
            let next_x = interpolate_glide_x(from_x, to_x, progress);
            if next_x != last_x || progress >= 1.0 {
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    next_x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
                last_x = next_x;
            }
            if progress >= 1.0 {
                break;
            }
            if DwmFlush().is_err() {
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
        }
    });
}

/// Toggles click-through hit-transparency (`WS_EX_TRANSPARENT`) on an overlay window
/// ONLY when the bit actually changes and explicitly WITHOUT calling `SetWindowPos(..., SWP_FRAMECHANGED)`
/// so transparent Win11 WebView2 windows never flicker borders (AD-1 compliant).
pub fn set_window_hit_transparent(hwnd_raw: isize, transparent: bool) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let bit = WS_EX_TRANSPARENT.0 as isize;
        let next = if transparent {
            current | bit
        } else {
            current & !bit
        };
        if next != current {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
    }
}

pub fn is_cursor_near_window(hwnd_raw: isize, pad_x: i32, pad_top: i32, pad_bottom: i32) -> bool {
    unsafe {
        let mut pt = POINT::default();
        let mut rect = RECT::default();
        let hwnd = HWND(hwnd_raw as *mut _);
        if GetCursorPos(&mut pt).is_ok() && GetWindowRect(hwnd, &mut rect).is_ok() {
            return pt.x >= rect.left.saturating_sub(pad_x)
                && pt.x <= rect.right.saturating_add(pad_x)
                && pt.y >= rect.top.saturating_sub(pad_top)
                && pt.y <= rect.bottom.saturating_add(pad_bottom);
        }
        false
    }
}

/// Re-applies borderless DWM window attributes (`DWMNCRP_DISABLED`, `DWMWA_COLOR_NONE`,
/// `DWMWCP_DONOTROUND`) to a shell overlay HWND after `WM_DWMCOMPOSITIONCHANGED` / DWM restart.
pub fn reapply_overlay_dwm_attributes(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let ncrp = DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            &ncrp as *const _ as *const _,
            std::mem::size_of_val(&ncrp) as u32,
        );
        let border_none: u32 = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_none as *const _ as *const _,
            std::mem::size_of_val(&border_none) as u32,
        );
        let pref = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const _,
            std::mem::size_of_val(&pref) as u32,
        );
    }
}

pub fn is_window_visible(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool()
    }
}

pub fn is_window_iconic(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        IsWindow(hwnd).as_bool() && IsIconic(hwnd).as_bool()
    }
}

pub fn get_window_pixel_rect(hwnd_raw: isize) -> Option<PixelRect> {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_ok() {
            Some(PixelRect::new(r.left, r.top, r.right, r.bottom))
        } else {
            None
        }
    }
}

/// Re-asserts `HWND_TOPMOST` Z-order on an already-visible window without activating or
/// moving it (used right after Start demotes a fullscreen game out of DWM's fullscreen band
/// so the revealed taskbar stays strictly above the game for hover and clicks).
pub fn ensure_window_topmost_noactivate(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOCOPYBITS,
        );
    }
}

/// Returns `true` when the current Win32 foreground top-level window matches any non-zero HWND in `hwnds`.
pub fn is_foreground_hwnd_any(hwnds: &[isize]) -> bool {
    if hwnds.is_empty() {
        return false;
    }
    let fg_raw = unsafe { GetForegroundWindow().0 as isize };
    fg_raw != 0 && hwnds.iter().any(|&h| h != 0 && h == fg_raw)
}

/// Returns `true` when the live foreground window is `target_hwnd_raw` itself or a child window
/// whose `GA_ROOT` ancestor is `target_hwnd_raw` (such as an embedded WebView2 host HWND).
pub fn is_foreground_window_or_child(target_hwnd_raw: isize) -> bool {
    if target_hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        if fg.0 as isize == target_hwnd_raw {
            return true;
        }
        let root = GetAncestor(fg, GA_ROOT);
        !root.0.is_null() && root.0 as isize == target_hwnd_raw
    }
}

/// Returns `true` when the live OS cursor lies inside any rect in `rects`.
pub fn is_cursor_in_any_rect(rects: &[PixelRect]) -> bool {
    if rects.is_empty() {
        return false;
    }
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            return rects.iter().any(|r| r.contains(pt.x, pt.y));
        }
        false
    }
}

/// Returns `true` when any primary mouse button (`LBUTTON` / `RBUTTON` / `MBUTTON`) is currently pressed.
pub fn is_any_mouse_button_down() -> bool {
    is_vk_physically_down(VK_LBUTTON)
        || is_vk_physically_down(VK_RBUTTON)
        || is_vk_physically_down(VK_MBUTTON)
}

/// Grants foreground activation permission to newly spawned processes (must be called while
/// our process still owns foreground focus, e.g. right before `ShellExecuteW` + closing Start).
pub fn allow_set_foreground_any() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Returns `true` when the given raw HWND belongs to Windows 11's native Start Menu host.
pub fn is_hwnd_native_start_menu_raw(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    is_hwnd_native_start_menu(HWND(hwnd_raw as *mut _))
}

/// Returns `true` when Windows 11's native Start Menu (`StartMenuExperienceHost.exe`)
/// currently holds foreground focus.
pub fn is_foreground_native_start_menu() -> bool {
    let fg = unsafe { GetForegroundWindow() };
    !fg.0.is_null() && is_hwnd_native_start_menu(fg)
}

/// Returns `true` when `hwnd_raw` is a visible, DWM-uncloaked `StartMenuExperienceHost.exe`
/// surface (catching the brief window where Start has already uncloaked before taking foreground).
pub fn is_hwnd_native_start_menu_visible_uncloaked(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool()
            || !IsWindowVisible(hwnd).as_bool()
            || !is_hwnd_native_start_menu(hwnd)
        {
            return false;
        }
        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
        {
            cloaked == 0
        } else {
            true
        }
    }
}

/// Positions and resizes a window in physical pixels without activating it and
/// without changing its visibility (never passes `SWP_SHOWWINDOW`).
pub fn position_window(hwnd_raw: isize, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_NOCOPYBITS);
    }
}

/// Idempotently subclasses any TestBar overlay HWND (`taskbar`, `taskbar-secondary`, `start`,
/// `flyout`) so Win32 classic non-client painting (`WM_NCPAINT`, `WM_NCACTIVATE` with `lParam=0`)
/// can NEVER draw a `#BFCDDB`/`#99B4D1` 23px title bar onto a `DWMNCRP_DISABLED` transparent
/// WebView2 overlay, while preserving `tao`'s `WM_NCACTIVATE` focus tracking (`lParam = -1`).
pub fn install_overlay_borderless_subclass(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let wnd_proc_addr = overlay_wnd_proc as *const () as usize as isize;
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        let current_proc = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if current_proc == 0 || current_proc == wnd_proc_addr {
            return;
        }
        {
            let mut map = overlay_orig_wndprocs()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if map.contains_key(&hwnd_raw) {
                return;
            }
            map.insert(hwnd_raw, current_proc);
        }
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, wnd_proc_addr);
        let mut map = overlay_orig_wndprocs()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if prev != 0 {
            map.insert(hwnd_raw, prev);
        } else {
            map.remove(&hwnd_raw);
        }
    }
}

/// Subclasses the pre-warmed `flyout` window once so the non-activating `preview`
/// flyout returns `MA_NOACTIVATE` on `WM_MOUSEACTIVATE` without flipping
/// `GWL_EXSTYLE` + `SWP_FRAMECHANGED` per open, while also enforcing
/// borderless non-client paint suppression (`WM_NCPAINT` / `WM_NCACTIVATE(..., -1)`).
pub fn install_flyout_noactivate_subclass(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    FLYOUT_SUBCLASSED_HWND.store(hwnd_raw, Ordering::SeqCst);
    install_overlay_borderless_subclass(hwnd_raw);
}

pub fn set_flyout_non_activating(non_activating: bool) {
    FLYOUT_NON_ACTIVATING.store(non_activating, Ordering::SeqCst);
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let hwnd_raw = hwnd.0 as isize;
    if hwnd_raw == OSD_SUBCLASSED_HWND.load(Ordering::SeqCst) {
        match msg {
            // Hard-block mouse hit-testing, click activation, and programmatic focus transfer
            // (`wry::parent_subclass_proc` calls `MoveFocus` on `WM_SETFOCUS`) so `osd` can
            // NEVER steal keyboard or mouse focus from windowed/borderless/fullscreen games.
            WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATEANDEAT as isize),
            WM_SETFOCUS => return LRESULT(0),
            _ => {}
        }
    }
    if msg == WM_MOUSEACTIVATE
        && hwnd_raw == FLYOUT_SUBCLASSED_HWND.load(Ordering::SeqCst)
        && FLYOUT_NON_ACTIVATING.load(Ordering::SeqCst)
    {
        return LRESULT(MA_NOACTIVATE as isize);
    }

    let desktop_label = desktop_subclass_labels()
        .lock()
        .ok()
        .and_then(|m| m.get(&hwnd_raw).copied());

    // Suppress all GDI non-client painting (prevents classic 23px title bar on DWMNCRP_DISABLED HWNDs).
    if msg == WM_NCPAINT {
        if desktop_label.is_some() {
            clear_desktop_gdi_surface(hwnd);
        }
        return LRESULT(0);
    }

    // Prevent GDI from ever filling a transparent desktop window's redirection surface with an
    // opaque background brush behind translucent WebView2 Liquid Glass.
    if desktop_label.is_some() && msg == WM_ERASEBKGND {
        clear_desktop_gdi_surface(hwnd);
        return LRESULT(1);
    }

    // Frameless desktop windows (`explorer`, `task_manager`) keep WS_THICKFRAME | WS_CAPTION for
    // Windows Snap / Windropper / FancyZones while eliminating every pixel of native title bar and
    // frame via WM_NCCALCSIZE -> 0 (insetting zoomed rects so maximized windows never clip offscreen).
    if desktop_label.is_some() && msg == WM_NCCALCSIZE {
        if wparam.0 != 0 && lparam.0 != 0 && IsZoomed(hwnd).as_bool() {
            let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
            let dpi = GetDpiForWindow(hwnd).max(96);
            let frame_pad = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            if frame_pad > 0 {
                let r = &mut params.rgrc[0];
                if r.right - r.left > frame_pad * 2 && r.bottom - r.top > frame_pad * 2 {
                    r.left += frame_pad;
                    r.top += frame_pad;
                    r.right -= frame_pad;
                    r.bottom -= frame_pad;
                }
            }
        }
        return LRESULT(0);
    }

    let orig = overlay_orig_wndprocs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&hwnd_raw)
        .copied()
        .unwrap_or(0);

    // Per MSDN, passing lParam = -1 on WM_NCACTIVATE prevents DefWindowProcW from repainting
    // the non-client area while still letting tao's WndProc update WindowEvent::Focused cleanly
    // without touching WS_VISIBLE during focus callbacks.
    // For WM_SETTEXT and WM_SETICON (which go straight to DefWindowProcW without synchronous user
    // callbacks), temporarily clear only the WS_VISIBLE bit around CallWindowProcW and restore
    // only that bit onto the live GWL_STYLE afterwards so user32!xxxDrawCaption never paints
    // classic Aero-Basic titlebars into the GDI redirection bitmap and concurrent style bits stay
    // intact.
    let effective_lparam = if msg == WM_NCACTIVATE {
        LPARAM(-1)
    } else {
        lparam
    };
    let mask_visible_for_nc = desktop_label.is_some() && matches!(msg, WM_SETTEXT | WM_SETICON);
    let masked_visible = if mask_visible_for_nc {
        let st = GetWindowLongPtrW(hwnd, GWL_STYLE);
        if (st & (WS_VISIBLE.0 as isize)) != 0 {
            SetWindowLongPtrW(hwnd, GWL_STYLE, st & !(WS_VISIBLE.0 as isize));
            true
        } else {
            false
        }
    } else {
        false
    };

    let res = if orig != 0 {
        let prev_proc: WNDPROC = Some(std::mem::transmute(orig));
        CallWindowProcW(prev_proc, hwnd, msg, wparam, effective_lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, effective_lparam)
    };

    if masked_visible {
        let cur = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, cur | (WS_VISIBLE.0 as isize));
    }
    if desktop_label.is_some()
        && matches!(
            msg,
            WM_NCACTIVATE
                | WM_ACTIVATE
                | WM_SETTEXT
                | WM_SETICON
                | WM_SETTINGCHANGE
                | WM_THEMECHANGED
                | WM_SYSCOLORCHANGE
                | WM_SHOWWINDOW
                | WM_SIZE
                | WM_SYSCOMMAND
                | WM_STYLECHANGED
        )
    {
        clear_desktop_gdi_surface(hwnd);
    }

    if desktop_label.is_some() && msg == WM_GETMINMAXINFO && lparam.0 != 0 {
        let dpi = GetDpiForWindow(hwnd).max(96);
        let scale = crate::coordinator::compute_effective_scale(dpi, windows_text_scale_factor());
        let min_w = (crate::coordinator::DESKTOP_WINDOW_MIN_WIDTH_LOGICAL * scale).round() as i32;
        let min_h = (crate::coordinator::DESKTOP_WINDOW_MIN_HEIGHT_LOGICAL * scale).round() as i32;
        let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
        mmi.ptMinTrackSize.x = mmi.ptMinTrackSize.x.max(min_w);
        mmi.ptMinTrackSize.y = mmi.ptMinTrackSize.y.max(min_h);
        return LRESULT(0);
    }

    if msg == WM_WINDOWPOSCHANGED && lparam.0 != 0 {
        let desktop_label = desktop_subclass_labels()
            .lock()
            .ok()
            .and_then(|m| m.get(&hwnd_raw).copied());
        if let Some(label) = desktop_label {
            let is_vis = IsWindowVisible(hwnd).as_bool();
            let is_iconic = IsIconic(hwnd).as_bool();
            let prev_iconic = desktop_iconic_state()
                .lock()
                .ok()
                .map(|mut m| m.insert(hwnd_raw, is_iconic).unwrap_or(false))
                .unwrap_or(false);
            if !is_vis || is_iconic {
                crate::backdrop::set_visible(label, false);
            } else {
                let wp = &*(lparam.0 as *const WINDOWPOS);
                let size_changed = (wp.flags.0 & SWP_NOSIZE.0) == 0;
                let moved_or_sized =
                    (wp.flags.0 & (SWP_NOMOVE.0 | SWP_NOSIZE.0)) != (SWP_NOMOVE.0 | SWP_NOSIZE.0);
                let owner_hosted = crate::backdrop::is_owner_hosted_backdrop_label(label);
                if moved_or_sized && wp.cx > 0 && wp.cy > 0 {
                    let zoomed = IsZoomed(hwnd).as_bool();
                    let prev_zoomed = desktop_zoomed_state()
                        .lock()
                        .ok()
                        .map(|mut m| m.insert(hwnd_raw, zoomed).unwrap_or(false))
                        .unwrap_or(false);
                    let mut rect = PixelRect::new(wp.x, wp.y, wp.x + wp.cx, wp.y + wp.cy);
                    if zoomed {
                        let dpi = GetDpiForWindow(hwnd).max(96);
                        let frame_pad = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                            + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                        if frame_pad > 0
                            && rect.width() > frame_pad * 2
                            && rect.height() > frame_pad * 2
                        {
                            rect = PixelRect::new(
                                rect.left + frame_pad,
                                rect.top + frame_pad,
                                rect.right - frame_pad,
                                rect.bottom - frame_pad,
                            );
                        }
                        crate::backdrop::update_surface_radius(label, 0.0);
                        set_desktop_window_corner_preference(hwnd_raw, false);
                        apply_desktop_rounded_region_dims(hwnd, hwnd_raw, wp.cx, wp.cy, 0.0);
                    } else if size_changed || prev_zoomed || prev_iconic {
                        refresh_desktop_window_rounded_region(hwnd, hwnd_raw, wp.cx, wp.cy);
                    }
                    // Owner-hosted desktop windows move their DComp target atomically in DWM with
                    // 0-frame lag; skip per-move IPC unless size/zoom/restore actually changed.
                    if !owner_hosted || size_changed || prev_zoomed != zoomed || prev_iconic {
                        crate::backdrop::sync_bounds(label, hwnd_raw, rect);
                    }
                    if prev_zoomed != zoomed {
                        let cb = desktop_zoom_change_cb()
                            .lock()
                            .ok()
                            .and_then(|slot| slot.clone());
                        if let Some(handler) = cb {
                            handler(label, hwnd_raw, zoomed);
                        }
                    }
                }
                if prev_iconic {
                    if let Some(rect) = get_desktop_visible_pixel_rect(hwnd_raw) {
                        crate::backdrop::sync_bounds(label, hwnd_raw, rect);
                    }
                    crate::backdrop::set_visible(label, true);
                    if !owner_hosted {
                        crate::backdrop::sync_z_order(label, hwnd_raw);
                    }
                } else if !owner_hosted && (wp.flags.0 & SWP_NOZORDER.0) == 0 {
                    crate::backdrop::sync_z_order(label, hwnd_raw);
                }
                if (wp.flags.0 & SWP_NOSIZE.0) == 0
                    || (wp.flags.0 & (SWP_FRAMECHANGED.0 | SWP_SHOWWINDOW.0)) != 0
                    || prev_iconic
                {
                    clear_desktop_gdi_surface(hwnd);
                }
            }
        }
    } else if msg == WM_EXITSIZEMOVE {
        let desktop_label = desktop_subclass_labels()
            .lock()
            .ok()
            .and_then(|m| m.get(&hwnd_raw).copied());
        if let Some(label) = desktop_label {
            clear_desktop_gdi_surface(hwnd);
            let cb = desktop_bounds_commit_cb()
                .lock()
                .ok()
                .and_then(|slot| slot.clone());
            if let Some(handler) = cb {
                handler(label, hwnd_raw);
            }
        }
    }

    if msg == WM_NCDESTROY {
        overlay_orig_wndprocs()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&hwnd_raw);
        desktop_subclass_labels()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&hwnd_raw);
        desktop_zoomed_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&hwnd_raw);
        desktop_iconic_state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&hwnd_raw);
        desktop_rounded_region_store()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&hwnd_raw);
        let _ = FLYOUT_SUBCLASSED_HWND.compare_exchange(
            hwnd_raw,
            0,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
        let _ = OSD_SUBCLASSED_HWND.compare_exchange(
            hwnd_raw,
            0,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }

    res
}

pub fn set_window_topmost_noactivate(hwnd_raw: isize, topmost: bool) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let _ = SetWindowPos(
            hwnd,
            if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST },
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub fn set_window_visible(hwnd_raw: isize, visible: bool, no_activate: bool) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if visible {
            let _ = ShowWindow(hwnd, if no_activate { SW_SHOWNOACTIVATE } else { SW_SHOW });
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE
                    | SWP_NOSIZE
                    | SWP_NOCOPYBITS
                    | if no_activate {
                        SWP_NOACTIVATE
                    } else {
                        Default::default()
                    },
            );
            if !no_activate {
                force_focus_window(hwnd_raw);
            }
        } else {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

pub fn secondary_native_taskbar_should_stay_visible(mode: &str) -> bool {
    mode.trim().eq_ignore_ascii_case("native")
}

pub fn set_keep_native_secondary_taskbar(keep_native: bool) {
    KEEP_NATIVE_SECONDARY_TASKBAR.store(keep_native, Ordering::SeqCst);
}

pub fn apply_secondary_taskbar_mode_to_native(mode: &str, hide_native: bool) {
    set_keep_native_secondary_taskbar(secondary_native_taskbar_should_stay_visible(mode));
    if hide_native && !RESTORE_IN_PROGRESS.load(Ordering::SeqCst) {
        hide_native_taskbar();
    }
}

fn is_any_secondary_native_taskbar_visible() -> bool {
    unsafe {
        let mut any_visible = false;
        extern "system" fn check_secondary(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                let mut buf = [0u16; 64];
                let len = GetClassNameW(hwnd, &mut buf);
                if len > 0 {
                    let name = String::from_utf16_lossy(&buf[..len as usize]);
                    if name == "Shell_SecondaryTrayWnd" && IsWindowVisible(hwnd).as_bool() {
                        *(lparam.0 as *mut bool) = true;
                        return BOOL(0);
                    }
                }
            }
            BOOL(1)
        }
        let _ = EnumWindows(
            Some(check_secondary),
            LPARAM(&mut any_visible as *mut bool as isize),
        );
        any_visible
    }
}

fn set_native_taskbars_visibility(primary_cmd: SHOW_WINDOW_CMD, secondary_cmd: SHOW_WINDOW_CMD) {
    unsafe {
        if let Some(hwnd) = crate::tray_spy::find_real_explorer_shell_tray_hwnd() {
            let _ = ShowWindow(hwnd, primary_cmd);
        }
        extern "system" fn set_secondary(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                let mut buf = [0u16; 64];
                let len = GetClassNameW(hwnd, &mut buf);
                if len > 0 {
                    let name = String::from_utf16_lossy(&buf[..len as usize]);
                    if name == "Shell_SecondaryTrayWnd" {
                        let _ = ShowWindow(hwnd, SHOW_WINDOW_CMD(lparam.0 as i32));
                    }
                }
            }
            BOOL(1)
        }
        let _ = EnumWindows(Some(set_secondary), LPARAM(secondary_cmd.0 as isize));
    }
}

/// Safely hides Windows 11 native taskbar(s) without injecting or terminating explorer.exe.
/// Keeps `Shell_SecondaryTrayWnd` visible when `secondary_taskbar_mode == "native"`.
pub fn hide_native_taskbar() {
    if RESTORE_IN_PROGRESS.load(Ordering::SeqCst) {
        return;
    }
    let secondary_cmd = if KEEP_NATIVE_SECONDARY_TASKBAR.load(Ordering::SeqCst) {
        SW_SHOW
    } else {
        SW_HIDE
    };
    set_native_taskbars_visibility(SW_HIDE, secondary_cmd);
    NATIVE_HIDDEN.store(true, Ordering::SeqCst);
}

/// Lightweight check for the 650ms poller: only re-hides native taskbars if Explorer
/// snuck `Shell_TrayWnd` (or `Shell_SecondaryTrayWnd` when hidden) back visible while TestBar owns the shell.
pub fn ensure_native_taskbar_hidden_if_needed() {
    if RESTORE_IN_PROGRESS.load(Ordering::SeqCst)
        || crate::system_widgets::is_native_tray_temp_reveal_active()
    {
        return;
    }
    let keep_secondary = KEEP_NATIVE_SECONDARY_TASKBAR.load(Ordering::SeqCst);
    if is_native_taskbar_visible()
        || (!keep_secondary && is_any_secondary_native_taskbar_visible())
    {
        hide_native_taskbar();
    }
}

/// Re-hides Windows 11 native taskbar(s) across staggered delays after `TaskbarCreated`
/// because Explorer often finishes initializing `Shell_TrayWnd` / `Shell_SecondaryTrayWnd`
/// hundreds of milliseconds after broadcasting `TaskbarCreated`.
pub fn schedule_staggered_native_rehide() {
    if RESTORE_IN_PROGRESS.load(Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let mut elapsed = 0u64;
        for &target_ms in &TASKBAR_CREATED_REHIDE_DELAYS_MS {
            let wait_ms = target_ms.saturating_sub(elapsed);
            if wait_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(wait_ms));
            }
            elapsed = target_ms;
            if RESTORE_IN_PROGRESS.load(Ordering::SeqCst) {
                return;
            }
            ensure_native_taskbar_hidden_if_needed();
        }
    });
}

trait AppBarShellOps: Send {
    fn primary_monitor_rect(&self) -> PixelRect;
    fn primary_monitor_dpi(&self) -> u32;
    fn text_scale_factor(&self) -> f64;
    fn hide_native_taskbar(&self);
    fn schedule_staggered_rehide(&self) {}
    fn abm_new(&self, hwnd: HWND, abd: &mut APPBARDATA) -> bool;
    fn abm_querypos(&self, hwnd: HWND, abd: &mut APPBARDATA);
    fn abm_setpos(&self, hwnd: HWND, abd: &mut APPBARDATA);
    fn abm_remove(&self, hwnd: HWND);
    fn on_appbar_hwnd_registered(&self, hwnd: HWND);
    fn on_appbar_hwnd_removed(&self, hwnd: HWND);
}

struct Win32AppBarShellOps;

impl AppBarShellOps for Win32AppBarShellOps {
    fn primary_monitor_rect(&self) -> PixelRect {
        primary_monitor_rect().to_pixel_rect()
    }

    fn primary_monitor_dpi(&self) -> u32 {
        primary_monitor_dpi()
    }

    fn text_scale_factor(&self) -> f64 {
        windows_text_scale_factor()
    }

    fn hide_native_taskbar(&self) {
        hide_native_taskbar();
    }

    fn schedule_staggered_rehide(&self) {
        schedule_staggered_native_rehide();
    }

    fn abm_new(&self, _hwnd: HWND, abd: &mut APPBARDATA) -> bool {
        unsafe { SHAppBarMessage(ABM_NEW, abd) != 0 }
    }

    fn abm_querypos(&self, _hwnd: HWND, abd: &mut APPBARDATA) {
        unsafe {
            let _ = SHAppBarMessage(ABM_QUERYPOS, abd);
        }
    }

    fn abm_setpos(&self, _hwnd: HWND, abd: &mut APPBARDATA) {
        unsafe {
            let _ = SHAppBarMessage(ABM_SETPOS, abd);
        }
    }

    fn abm_remove(&self, hwnd: HWND) {
        unsafe {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                ..Default::default()
            };
            let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
        }
    }

    fn on_appbar_hwnd_registered(&self, hwnd: HWND) {
        APPBAR_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
    }

    fn on_appbar_hwnd_removed(&self, hwnd: HWND) {
        let _ = APPBAR_HWND.compare_exchange(
            hwnd.0 as isize,
            0,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }
}

struct AppBarWindowContext {
    shell_ops: Box<dyn AppBarShellOps>,
    appbar_registered: Cell<bool>,
    bar_mode: Cell<BarMode>,
    taskbar_created_msg: u32,
    last_appbar_rect: Cell<Option<PixelRect>>,
    last_text_scale_pct: Cell<u32>,
    on_event: Box<dyn Fn(ShellAppBarEvent) + Send + Sync>,
}

/// Dedicated hidden top-level `WS_OVERLAPPED` window (`hWndParent = HWND(0)`, never `HWND_MESSAGE`)
/// that hosts AppBar registration, `TaskbarCreated` broadcasts, `WM_DISPLAYCHANGE`, and `WM_DPICHANGED`.
pub struct AppBarMessageWindow {
    hwnd: isize,
    taskbar_created_msg: u32,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

fn ensure_appbar_window_class() -> Result<(), String> {
    APPBAR_CLASS_REGISTERED
        .get_or_init(|| unsafe {
            let hinstance = GetModuleHandleW(None)
                .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
            let cls = wide(APPBAR_MSG_WND_CLASS);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(appbar_msg_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            SetLastError(WIN32_ERROR(0));
            let atom = RegisterClassExW(&wc);
            if atom == 0 {
                let err = GetLastError();
                if err != ERROR_CLASS_ALREADY_EXISTS {
                    return Err(format!("RegisterClassExW failed: {err:?}"));
                }
            }
            Ok(())
        })
        .clone()
}

/// Anchors a bottom AppBar reservation rect strictly to `primary_monitor.bottom` so hidden
/// `Shell_TrayWnd` reservations returned by `ABM_QUERYPOS` never stack vertically on top of TestBar.
pub fn resolve_bottom_appbar_rect(primary_monitor: PixelRect, reserve_h: i32) -> PixelRect {
    let clamped_h = reserve_h.clamp(0, primary_monitor.height());
    PixelRect::new(
        primary_monitor.left,
        primary_monitor.bottom - clamped_h,
        primary_monitor.right,
        primary_monitor.bottom,
    )
}

fn apply_appbar_on_hwnd(
    hwnd: HWND,
    ctx: &AppBarWindowContext,
    force_new: bool,
    only_if_changed: bool,
    dpi_override: Option<u32>,
) {
    let mon_px = ctx.shell_ops.primary_monitor_rect();
    let dpi = dpi_override
        .filter(|&d| d > 0)
        .unwrap_or_else(|| ctx.shell_ops.primary_monitor_dpi());
    // Taskbars neutralize Windows TextScaleFactor: reserve 64px Dock / 52px Edge scaled strictly by dpi / 96.0.
    let target = compute_appbar_rect(mon_px, dpi, ctx.bar_mode.get());
    let reserve_h = target.height();

    let mut abd = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: WM_APPBAR_CALLBACK,
        uEdge: ABE_BOTTOM,
        rc: RECT {
            left: target.left,
            top: target.top,
            right: target.right,
            bottom: target.bottom,
        },
        ..Default::default()
    };

    if force_new || !ctx.appbar_registered.get() {
        if !ctx.shell_ops.abm_new(hwnd, &mut abd) {
            ctx.appbar_registered.set(false);
            ctx.last_appbar_rect.set(None);
            return;
        }
        ctx.appbar_registered.set(true);
        ctx.last_appbar_rect.set(None);
        ctx.shell_ops.on_appbar_hwnd_registered(hwnd);
    }
    ctx.shell_ops.abm_querypos(hwnd, &mut abd);
    // Anchor strictly to primary_monitor.bottom (never subtract reserve_h from hidden Shell_TrayWnd's shifted rc.bottom).
    let resolved = resolve_bottom_appbar_rect(mon_px, reserve_h);
    abd.rc = RECT {
        left: resolved.left,
        top: resolved.top,
        right: resolved.right,
        bottom: resolved.bottom,
    };
    if only_if_changed && ctx.last_appbar_rect.get() == Some(resolved) {
        return;
    }
    ctx.shell_ops.abm_setpos(hwnd, &mut abd);
    ctx.last_appbar_rect.set(Some(resolved));
}

fn remove_appbar_on_hwnd(hwnd: HWND, ctx: &AppBarWindowContext) {
    ctx.shell_ops.abm_remove(hwnd);
    ctx.shell_ops.on_appbar_hwnd_removed(hwnd);
    ctx.appbar_registered.set(false);
    ctx.last_appbar_rect.set(None);
}

unsafe extern "system" fn appbar_msg_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = lparam.0 as *const CREATESTRUCTW;
        if !cs.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*cs).lpCreateParams as isize);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ctx_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const AppBarWindowContext;
    if ctx_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let ctx = &*ctx_ptr;

        if ctx.taskbar_created_msg != 0 && msg == ctx.taskbar_created_msg {
            if crate::tray_spy::is_own_taskbar_created_broadcast_active() {
                return Some(LRESULT(0));
            }
            crate::tray_spy::stop_tray_spy_nonblocking();
    unveil_all_native_explorer_hwnds();
            ctx.shell_ops.hide_native_taskbar();
            ctx.shell_ops.schedule_staggered_rehide();
            ctx.appbar_registered.set(false);
            apply_appbar_on_hwnd(hwnd, ctx, true, false, None);
            notify_taskbar_created_signal();
            (ctx.on_event)(ShellAppBarEvent::TaskbarCreated);
            return Some(LRESULT(0));
        }

        match msg {
            WM_APPBAR_CALLBACK => {
                match wparam.0 as u32 {
                    ABN_POSCHANGED => {
                        apply_appbar_on_hwnd(hwnd, ctx, false, true, None);
                        (ctx.on_event)(ShellAppBarEvent::PositionChanged);
                    }
                    ABN_FULLSCREENAPP => {
                        let entering = lparam.0 != 0;
                        (ctx.on_event)(ShellAppBarEvent::FullscreenHint(entering));
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_APPBAR_UPDATE_MODE => {
                let next_mode = if wparam.0 == 1 {
                    BarMode::Edge
                } else {
                    BarMode::Dock
                };
                ctx.bar_mode.set(next_mode);
                apply_appbar_on_hwnd(hwnd, ctx, false, false, None);
                (ctx.on_event)(ShellAppBarEvent::PositionChanged);
                Some(LRESULT(0))
            }
            WM_APPBAR_ENSURE_REGISTERED => {
                let force = wparam.0 != 0;
                if force {
                    ctx.appbar_registered.set(false);
                }
                if !ctx.appbar_registered.get() {
                    ctx.shell_ops.hide_native_taskbar();
                    apply_appbar_on_hwnd(hwnd, ctx, true, false, None);
                    if ctx.appbar_registered.get() {
                        (ctx.on_event)(ShellAppBarEvent::PositionChanged);
                    }
                }
                Some(LRESULT(0))
            }
            WM_DISPLAYCHANGE => {
                apply_appbar_on_hwnd(hwnd, ctx, false, false, None);
                (ctx.on_event)(ShellAppBarEvent::DisplayChanged);
                Some(LRESULT(0))
            }
            WM_DWMCOMPOSITIONCHANGED => {
                (ctx.on_event)(ShellAppBarEvent::DwmCompositionChanged);
                Some(LRESULT(0))
            }
            WM_DPICHANGED => {
                let raw_dpi = (wparam.0 & 0xFFFF) as u32;
                let dpi = if raw_dpi > 0 {
                    raw_dpi
                } else {
                    ctx.shell_ops.primary_monitor_dpi()
                };
                apply_appbar_on_hwnd(hwnd, ctx, false, false, Some(dpi));
                (ctx.on_event)(ShellAppBarEvent::DpiChanged(dpi));
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE => {
                let current_pct = (ctx.shell_ops.text_scale_factor() * 100.0).round() as u32;
                if current_pct != ctx.last_text_scale_pct.get() {
                    ctx.last_text_scale_pct.set(current_pct);
                    // AppBar height is DPI-only (neutralizes TextScaleFactor), so avoid redundant ABM_SETPOS
                    // while still notifying Start/views via PositionChanged.
                    apply_appbar_on_hwnd(hwnd, ctx, false, true, None);
                    (ctx.on_event)(ShellAppBarEvent::PositionChanged);
                }
                Some(LRESULT(0))
            }
            WM_CLOSE => {
                if ctx.appbar_registered.get() {
                    remove_appbar_on_hwnd(hwnd, ctx);
                }
                let _ = DestroyWindow(hwnd);
                Some(LRESULT(0))
            }
            WM_DESTROY => {
                if ctx.appbar_registered.get() {
                    remove_appbar_on_hwnd(hwnd, ctx);
                }
                PostQuitMessage(0);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }));

    match result {
        Ok(Some(lres)) => lres,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

impl AppBarMessageWindow {
    pub fn spawn<F>(initial_mode: BarMode, on_event: F) -> Result<Self, String>
    where
        F: Fn(ShellAppBarEvent) + Send + Sync + 'static,
    {
        Self::spawn_with_ops(initial_mode, Box::new(Win32AppBarShellOps), on_event)
    }

    fn spawn_with_ops<F>(
        initial_mode: BarMode,
        shell_ops: Box<dyn AppBarShellOps>,
        on_event: F,
    ) -> Result<Self, String>
    where
        F: Fn(ShellAppBarEvent) + Send + Sync + 'static,
    {
        ensure_appbar_window_class()?;
        let (tx, rx) = mpsc::sync_channel::<Result<(isize, u32), String>>(1);

        let join_handle = std::thread::spawn(move || unsafe {
            let hinstance = match GetModuleHandleW(None) {
                Ok(h) => h,
                Err(e) => {
                    let _ = tx.send(Err(format!("GetModuleHandleW failed: {e}")));
                    return;
                }
            };

            let taskbar_created_msg =
                RegisterWindowMessageW(PCWSTR(wide("TaskbarCreated").as_ptr()));
            let initial_text_scale_pct = (shell_ops.text_scale_factor() * 100.0).round() as u32;
            let ctx = Box::new(AppBarWindowContext {
                shell_ops,
                appbar_registered: Cell::new(false),
                bar_mode: Cell::new(initial_mode),
                taskbar_created_msg,
                last_appbar_rect: Cell::new(None),
                last_text_scale_pct: Cell::new(initial_text_scale_pct),
                on_event: Box::new(on_event),
            });
            let ctx_ptr = Box::into_raw(ctx);

            let cls = wide(APPBAR_MSG_WND_CLASS);
            let hwnd = match CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                HWND::default(),
                None,
                hinstance,
                Some(ctx_ptr as *const c_void),
            ) {
                Ok(h) if !h.0.is_null() => h,
                Ok(_) => {
                    drop(Box::from_raw(ctx_ptr));
                    let _ = tx.send(Err("CreateWindowExW returned null HWND".to_string()));
                    return;
                }
                Err(e) => {
                    drop(Box::from_raw(ctx_ptr));
                    let _ = tx.send(Err(format!("CreateWindowExW failed: {e}")));
                    return;
                }
            };

            apply_appbar_on_hwnd(hwnd, &*ctx_ptr, true, false, None);

            let _ = tx.send(Ok((hwnd.0 as isize, taskbar_created_msg)));

            let mut msg = MSG::default();
            loop {
                let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
                if ret.0 <= 0 {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            // Guarantee cleanup even if GetMessageW exited abnormally without WM_CLOSE/WM_DESTROY.
            let ctx_ref = &*ctx_ptr;
            if ctx_ref.appbar_registered.get() {
                remove_appbar_on_hwnd(hwnd, ctx_ref);
            }
            let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            if IsWindow(hwnd).as_bool() {
                let _ = DestroyWindow(hwnd);
            }
            drop(Box::from_raw(ctx_ptr));
        });

        match rx.recv() {
            Ok(Ok((hwnd, taskbar_created_msg))) => Ok(Self {
                hwnd,
                taskbar_created_msg,
                join_handle: Some(join_handle),
            }),
            Ok(Err(e)) => {
                let _ = join_handle.join();
                Err(e)
            }
            Err(e) => {
                let _ = join_handle.join();
                Err(format!("appbar message window thread exited early: {e}"))
            }
        }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    pub fn taskbar_created_msg(&self) -> u32 {
        self.taskbar_created_msg
    }

    pub fn update_mode(&self, mode: BarMode) {
        if self.hwnd != 0 {
            let mode_arg = if mode == BarMode::Edge { 1 } else { 0 };
            unsafe {
                let _ = PostMessageW(
                    HWND(self.hwnd as *mut _),
                    WM_APPBAR_UPDATE_MODE,
                    WPARAM(mode_arg),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn ensure_registered(&self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(self.hwnd as *mut _),
                    WM_APPBAR_ENSURE_REGISTERED,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn force_reregister(&self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(self.hwnd as *mut _),
                    WM_APPBAR_ENSURE_REGISTERED,
                    WPARAM(1),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn request_close_nonblocking(&self) {
        if self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(HWND(self.hwnd as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn stop(&mut self) {
        let post_ok = if self.hwnd != 0 {
            let hwnd = HWND(self.hwnd as *mut _);
            self.hwnd = 0;
            unsafe { PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok() }
        } else {
            false
        };
        if let Some(jh) = self.join_handle.take() {
            if post_ok && jh.thread().id() != std::thread::current().id() {
                let _ = jh.join();
            }
        }
    }
}

impl Drop for AppBarMessageWindow {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn start_appbar_message_window<F>(initial_mode: BarMode, on_event: F) -> Result<(), String>
where
    F: Fn(ShellAppBarEvent) + Send + Sync + 'static,
{
    if RESTORE_IN_PROGRESS.load(Ordering::SeqCst) {
        return Err("restore in progress; refusing to start AppBar message window".to_string());
    }
    stop_appbar_message_window();
    let wnd = AppBarMessageWindow::spawn(initial_mode, on_event)?;
    let (aborted, prev) = {
        let mut slot = APPBAR_MSG_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
        if RESTORE_IN_PROGRESS.load(Ordering::SeqCst) {
            (Some(wnd), None)
        } else {
            (None, slot.replace(wnd))
        }
    };
    if let Some(mut old) = prev {
        old.stop();
    }
    if let Some(mut new_wnd) = aborted {
        new_wnd.stop();
        return Err("restore began while starting AppBar message window".to_string());
    }
    Ok(())
}

pub fn update_appbar_mode(mode: BarMode) {
    let slot = APPBAR_MSG_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(wnd) = slot.as_ref() {
        wnd.update_mode(mode);
    }
}

/// Retries AppBar registration if initial early-logon `ABM_NEW` ran before `Shell_TrayWnd` was ready.
/// Zero-cost single atomic check once registered.
pub fn ensure_appbar_registered_if_needed() {
    if RESTORE_IN_PROGRESS.load(Ordering::SeqCst) || APPBAR_HWND.load(Ordering::Acquire) != 0 {
        return;
    }
    let slot = APPBAR_MSG_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(wnd) = slot.as_ref() {
        wnd.ensure_registered();
    }
}

/// Forces full `ABM_NEW` + `ABM_SETPOS` re-registration on the live AppBar window even when
/// `APPBAR_HWND` still holds the pre-restart handle (e.g., if `TaskbarCreated` timed out).
pub fn force_reregister_appbar() {
    if RESTORE_IN_PROGRESS.load(Ordering::SeqCst) {
        return;
    }
    let slot = APPBAR_MSG_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(wnd) = slot.as_ref() {
        wnd.force_reregister();
    }
}

pub struct TaskbarCreatedLatch {
    seq: AtomicU64,
    lock: Mutex<u64>,
    cvar: Condvar,
}

impl TaskbarCreatedLatch {
    pub fn new() -> Self {
        Self {
            seq: AtomicU64::new(0),
            lock: Mutex::new(0),
            cvar: Condvar::new(),
        }
    }

    pub fn seq(&self) -> u64 {
        self.seq.load(Ordering::Acquire)
    }

    pub fn notify(&self) {
        let mut guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let next = guard.saturating_add(1);
        *guard = next;
        self.seq.store(next, Ordering::Release);
        self.cvar.notify_all();
    }

    pub fn wait_since(&self, prev_seq: u64, timeout: std::time::Duration) -> bool {
        if self.seq() > prev_seq {
            return true;
        }
        let deadline = std::time::Instant::now() + timeout;
        let mut guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        while *guard <= prev_seq {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return false;
            }
            let (next_guard, wait_res) = self
                .cvar
                .wait_timeout(guard, remaining)
                .unwrap_or_else(|e| e.into_inner());
            guard = next_guard;
            if wait_res.timed_out() {
                return *guard > prev_seq;
            }
        }
        true
    }
}

static TASKBAR_CREATED_LATCH: OnceLock<TaskbarCreatedLatch> = OnceLock::new();

fn taskbar_created_latch() -> &'static TaskbarCreatedLatch {
    TASKBAR_CREATED_LATCH.get_or_init(TaskbarCreatedLatch::new)
}

pub fn taskbar_created_seq() -> u64 {
    taskbar_created_latch().seq()
}

pub fn notify_taskbar_created_signal() {
    taskbar_created_latch().notify();
}

pub fn wait_for_taskbar_created_since(prev_seq: u64, timeout: std::time::Duration) -> bool {
    taskbar_created_latch().wait_since(prev_seq, timeout)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerRestartReport {
    pub captured_folders: usize,
    pub reopened_folders: usize,
    pub taskbar_created_received: bool,
    pub message: String,
}

fn percent_decode_utf8(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h1 = (bytes[i + 1] as char).to_digit(16);
            let h2 = (bytes[i + 2] as char).to_digit(16);
            if let (Some(a), Some(b)) = (h1, h2) {
                out.push(((a << 4) | b) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

/// Converts a COM `IShellWindows` `LocationURL` (`file:///C:/Users/...` or `file://server/share`)
/// into a clean Windows filesystem path. Returns `None` for non-filesystem URLs (`http:`, `shell:`).
pub fn parse_shell_window_file_url(raw_url: &str) -> Option<String> {
    let trimmed = raw_url.trim();
    if trimmed.len() < 8 {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("file://") {
        return None;
    }
    let after_scheme = &trimmed[7..];
    let decoded = if let Some(local) = after_scheme.strip_prefix('/') {
        let mut s = percent_decode_utf8(local).replace('/', "\\");
        while s.starts_with('\\') && s.len() > 2 && s.as_bytes().get(2) == Some(&b':') {
            s.remove(0);
        }
        s
    } else if !after_scheme.is_empty() {
        // UNC share: file://server/share/dir -> \\server\share\dir
        format!(r"\\{}", percent_decode_utf8(after_scheme).replace('/', "\\"))
    } else {
        return None;
    };

    let clean = decoded.trim().to_string();
    if clean.is_empty() || clean.contains('\0') {
        return None;
    }
    let is_drive = clean.len() >= 2
        && clean.as_bytes()[0].is_ascii_alphabetic()
        && clean.as_bytes()[1] == b':';
    let is_unc = clean.starts_with(r"\\") && clean.len() > 3;
    if !is_drive && !is_unc {
        return None;
    }
    Some(clean)
}

pub fn dedupe_explorer_folder_paths(paths: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for p in paths {
        let trimmed = p.trim().to_string();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.trim_end_matches('\\').to_lowercase();
        if seen.insert(key) {
            out.push(trimmed);
        }
    }
    out
}

/// Captures open native Windows Explorer folder filesystem paths via STA COM `IShellWindows` (`AD-5`, `AD-15`).
/// Zero DLL injection and zero `ReadProcessMemory` on `explorer.exe` (`AD-2`).
pub fn capture_open_explorer_folders() -> Vec<String> {
    let com = crate::windows_tracker::ComGuard::init_sta();
    if !com.is_usable() {
        return Vec::new();
    }
    let mut raw_paths = Vec::new();
    unsafe {
        let Ok(shell_windows): Result<IShellWindows, _> =
            CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)
        else {
            return Vec::new();
        };
        let count = shell_windows.Count().unwrap_or(0).clamp(0, 128);
        for idx in 0..count {
            let var = VARIANT::from(idx);
            let Ok(disp) = shell_windows.Item(&var) else {
                continue;
            };
            let Ok(browser) = disp.cast::<IWebBrowserApp>() else {
                continue;
            };
            let Ok(url_bstr) = browser.LocationURL() else {
                continue;
            };
            let url = url_bstr.to_string();
            if let Some(fs_path) = parse_shell_window_file_url(&url) {
                if Path::new(&fs_path).is_dir() {
                    raw_paths.push(fs_path);
                }
            }
        }
    }
    dedupe_explorer_folder_paths(raw_paths)
}

// ======================= NATIVE WINDOWS EXPLORER INTERCEPTOR =======================

static NATIVE_EXPLORER_BYPASS_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
static ALLOWED_NATIVE_EXPLORER_HWNDS: OnceLock<Mutex<std::collections::HashSet<isize>>> =
    OnceLock::new();
static VEILED_NATIVE_EXPLORER_HWNDS: OnceLock<Mutex<std::collections::HashMap<isize, bool>>> =
    OnceLock::new();
static LAST_INTERCEPT_EMIT_MS: OnceLock<Mutex<std::collections::HashMap<isize, u64>>> =
    OnceLock::new();
const NATIVE_EXPLORER_EMIT_DEBOUNCE_MS: u64 = 250;
const NATIVE_EXPLORER_RECONCILE_TIMER_MS: u32 = 350;

fn allowed_native_explorer_store() -> &'static Mutex<std::collections::HashSet<isize>> {
    ALLOWED_NATIVE_EXPLORER_HWNDS.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

fn veiled_native_explorer_store() -> &'static Mutex<std::collections::HashMap<isize, bool>> {
    VEILED_NATIVE_EXPLORER_HWNDS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

/// Immediately sets a newly spawned `CabinetWClass` window to 0% alpha (layered transparent)
/// BEFORE its first painted frame, so hardcoded `explorer.exe /select,"..."` launches (such as
/// T3 Code / VS Code) hand off cleanly to Obsidian Explorer with ZERO visible Windows Explorer flash.
/// Always paired with `unveil_native_explorer_hwnd` on any Control Panel / multi-tab / fallback path.
pub fn veil_native_explorer_hwnd(hwnd_raw: isize) {
    if hwnd_raw == 0 || is_native_explorer_hwnd_allowed(hwnd_raw) {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        if !IsWindow(hwnd).as_bool() || !is_hwnd_cabinet_explorer(hwnd) {
            return;
        }
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let added_layered = (ex_style & WS_EX_LAYERED.0) == 0;
        if added_layered {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex_style | WS_EX_LAYERED.0) as isize);
        }
        let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 0, LWA_ALPHA);
        if let Ok(mut guard) = veiled_native_explorer_store().lock() {
            guard.entry(hwnd_raw).or_insert(added_layered);
        }
    }
}

/// Restores full visibility on a veiled `CabinetWClass` window (used whenever an intercepted
/// window turns out to be Control Panel, multi-tab, bypass-allowed, or failed handoff).
pub fn unveil_native_explorer_hwnd(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    let added_layered = veiled_native_explorer_store()
        .lock()
        .ok()
        .and_then(|mut g| g.remove(&hwnd_raw));
    let Some(added) = added_layered else {
        return;
    };
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        let _ = SetLayeredWindowAttributes(hwnd, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA);
        if added {
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if (ex_style & WS_EX_LAYERED.0) != 0 {
                let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex_style & !WS_EX_LAYERED.0) as isize);
            }
        }
    }
}

/// Unconditionally restores opacity on every currently veiled `CabinetWClass` window (called on
/// PrismBar exit / emergency restore so no native Explorer window can ever be left invisible).
pub fn unveil_all_native_explorer_hwnds() {
    let hwnds: Vec<isize> = veiled_native_explorer_store()
        .lock()
        .ok()
        .map(|g| g.keys().copied().collect())
        .unwrap_or_default();
    for h in hwnds {
        unveil_native_explorer_hwnd(h);
    }
}

fn last_intercept_emit_store() -> &'static Mutex<std::collections::HashMap<isize, u64>> {
    LAST_INTERCEPT_EMIT_MS.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn now_unix_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn foreground_window_hwnd() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Grants a short 4-second bypass window for intentional "Open in Windows Explorer" actions
/// so PrismBar's `CabinetWClass` interceptor never steals explicitly requested native windows.
pub fn mark_native_explorer_bypass() {
    let until = now_unix_epoch_ms().saturating_add(4_000);
    NATIVE_EXPLORER_BYPASS_UNTIL_MS.store(until, Ordering::Release);
}

pub fn is_native_explorer_bypass_active() -> bool {
    now_unix_epoch_ms() < NATIVE_EXPLORER_BYPASS_UNTIL_MS.load(Ordering::Acquire)
}

pub fn mark_native_explorer_hwnd_allowed(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    if let Ok(mut guard) = allowed_native_explorer_store().lock() {
        if guard.len() > 64 {
            guard.retain(|&h| unsafe { IsWindow(HWND(h as *mut _)).as_bool() });
        }
        guard.insert(hwnd_raw);
    }
    if let Ok(mut emits) = last_intercept_emit_store().lock() {
        emits.remove(&hwnd_raw);
    }
    unveil_native_explorer_hwnd(hwnd_raw);
}

pub fn is_native_explorer_hwnd_allowed(hwnd_raw: isize) -> bool {
    allowed_native_explorer_store()
        .lock()
        .map(|g| g.contains(&hwnd_raw))
        .unwrap_or(false)
}

#[derive(Debug, Clone)]
struct RecentFastSelectEntry {
    dir_key: String,
    target_path: Option<String>,
    explorer_hwnd: isize,
    saved_aot: bool,
    recorded_at_ms: u64,
}

static RECENT_FAST_SELECTS: OnceLock<Mutex<Vec<RecentFastSelectEntry>>> = OnceLock::new();
static SEEN_CHILD_EXPLORER_PIDS: OnceLock<Mutex<HashMap<u32, u64>>> = OnceLock::new();

fn recent_fast_select_store() -> &'static Mutex<Vec<RecentFastSelectEntry>> {
    RECENT_FAST_SELECTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn seen_child_explorer_pid_store() -> &'static Mutex<HashMap<u32, u64>> {
    SEEN_CHILD_EXPLORER_PIDS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn normalize_fast_select_dir_key(path: &str) -> String {
    let norm = path.trim().replace('/', "\\");
    if norm.len() == 3 && norm.as_bytes()[1] == b':' && norm.ends_with('\\') {
        return norm.to_ascii_lowercase();
    }
    norm.trim_end_matches('\\').to_ascii_lowercase()
}

/// Records an Obsidian Explorer fast-select handoff (from a child `explorer.exe /select,"<file>"`
/// launcher). May be called with `explorer_hwnd = 0` BEFORE dispatching to the UI thread (`2e09dac1`)
/// so a racing `NativeExplorerOpened` waits for the real HWND instead of emitting a wiping
/// `select_file: None` handoff, and then updated with the surfaced `(explorer_hwnd, saved_aot)`.
pub fn record_recent_fast_select_with_target(
    dir_path: &str,
    target_path: Option<&str>,
    explorer_hwnd: isize,
    saved_aot: bool,
) {
    let dir_key = normalize_fast_select_dir_key(dir_path);
    if dir_key.is_empty() {
        return;
    }
    let clean_target = target_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let now = now_unix_epoch_ms();
    if let Ok(mut guard) = recent_fast_select_store().lock() {
        guard.retain(|e| now.saturating_sub(e.recorded_at_ms) < 6_000);
        if let Some(existing) = guard.iter_mut().rev().find(|e| e.dir_key == dir_key) {
            if explorer_hwnd != 0 || existing.explorer_hwnd == 0 {
                existing.explorer_hwnd = explorer_hwnd;
                existing.saved_aot = saved_aot;
            }
            if clean_target.is_some() {
                existing.target_path = clean_target;
            }
            existing.recorded_at_ms = now;
            return;
        }
        if guard.len() >= 12 {
            guard.remove(0);
        }
        guard.push(RecentFastSelectEntry {
            dir_key,
            target_path: clean_target,
            explorer_hwnd,
            saved_aot,
            recorded_at_ms: now,
        });
    }
}

/// Convenience wrapper preserving the original 3-argument signature.
pub fn record_recent_fast_select(dir_path: &str, explorer_hwnd: isize, saved_aot: bool) {
    record_recent_fast_select_with_target(dir_path, None, explorer_hwnd, saved_aot);
}

/// Clears an in-flight pending fast-select marker (`explorer_hwnd == 0`) if UI dispatch failed so
/// `NativeExplorerOpened` can still perform fallback handoff cleanly.
pub fn clear_pending_fast_select(dir_path: &str) {
    let dir_key = normalize_fast_select_dir_key(dir_path);
    if dir_key.is_empty() {
        return;
    }
    if let Ok(mut guard) = recent_fast_select_store().lock() {
        guard.retain(|e| !(e.dir_key == dir_key && e.explorer_hwnd == 0));
    }
}

/// Returns `true` if a recent (< 6s) fast-select handoff (pending or completed) exists for `dir_path`.
pub fn has_recent_fast_select_for_dir(dir_path: &str) -> bool {
    let dir_key = normalize_fast_select_dir_key(dir_path);
    if dir_key.is_empty() {
        return false;
    }
    let now = now_unix_epoch_ms();
    let Ok(mut guard) = recent_fast_select_store().lock() else {
        return false;
    };
    guard.retain(|e| now.saturating_sub(e.recorded_at_ms) < 6_000);
    guard.iter().any(|e| e.dir_key == dir_key)
}

const RECENT_FAST_SELECT_TARGET_FALLBACK_TTL_MS: u64 = 3_000;

/// Consumes the target path recorded for a recent (< 3s) fast-select in `dir_path`, if present.
/// Consuming once prevents a later unrelated native Explorer window on the same folder from
/// inheriting a stale selection (`LOW-6`).
pub fn take_recent_fast_select_target_for_dir(dir_path: &str) -> Option<String> {
    let dir_key = normalize_fast_select_dir_key(dir_path);
    if dir_key.is_empty() {
        return None;
    }
    let now = now_unix_epoch_ms();
    let mut guard = recent_fast_select_store().lock().ok()?;
    guard.retain(|e| now.saturating_sub(e.recorded_at_ms) < 6_000);
    guard
        .iter_mut()
        .rev()
        .find(|e| {
            e.dir_key == dir_key
                && now.saturating_sub(e.recorded_at_ms) < RECENT_FAST_SELECT_TARGET_FALLBACK_TTL_MS
                && e.target_path.is_some()
        })
        .and_then(|e| e.target_path.take())
}

/// Returns `true` if ANY fast-select launch was recorded within `within_ms`.
pub fn has_any_recent_fast_select(within_ms: u64) -> bool {
    let now = now_unix_epoch_ms();
    let Ok(mut guard) = recent_fast_select_store().lock() else {
        return false;
    };
    guard.retain(|e| now.saturating_sub(e.recorded_at_ms) < 6_000);
    guard
        .iter()
        .any(|e| now.saturating_sub(e.recorded_at_ms) <= within_ms)
}

/// Consumes a matching recent fast-select entry for `dir_path` (TTL 6s), returning the already
/// surfaced Obsidian Explorer `(hwnd, always_on_top)` so the trailing veiled `CabinetWClass` can
/// be closed silently.
pub fn consume_recent_fast_select(dir_path: &str) -> Option<(isize, bool)> {
    let dir_key = normalize_fast_select_dir_key(dir_path);
    if dir_key.is_empty() {
        return None;
    }
    let now = now_unix_epoch_ms();
    let mut guard = recent_fast_select_store().lock().ok()?;
    guard.retain(|e| now.saturating_sub(e.recorded_at_ms) < 6_000);
    let idx = guard
        .iter()
        .rposition(|e| e.dir_key == dir_key && e.explorer_hwnd != 0)?;
    let entry = guard.remove(idx);
    Some((entry.explorer_hwnd, entry.saved_aot))
}

/// Like [`consume_recent_fast_select`], but if an in-flight fast-select for `dir_path` was already
/// pre-recorded (`explorer_hwnd == 0`), waits in short 20ms steps up to `max_wait_ms` for its UI
/// dispatch to populate the surfaced HWND so `NativeExplorerOpened` never beats fast-select (`2e09dac1`).
pub fn consume_recent_fast_select_wait(dir_path: &str, max_wait_ms: u64) -> Option<(isize, bool)> {
    let dir_key = normalize_fast_select_dir_key(dir_path);
    if dir_key.is_empty() {
        return None;
    }
    let started = std::time::Instant::now();
    let max_wait = std::time::Duration::from_millis(max_wait_ms);
    loop {
        let now = now_unix_epoch_ms();
        let has_pending = {
            let mut guard = recent_fast_select_store().lock().ok()?;
            guard.retain(|e| now.saturating_sub(e.recorded_at_ms) < 6_000);
            if let Some(idx) = guard
                .iter()
                .rposition(|e| e.dir_key == dir_key && e.explorer_hwnd != 0)
            {
                let entry = guard.remove(idx);
                return Some((entry.explorer_hwnd, entry.saved_aot));
            }
            guard.iter().any(|e| {
                e.dir_key == dir_key
                    && e.explorer_hwnd == 0
                    && now.saturating_sub(e.recorded_at_ms) < 2_500
            })
        };
        if !has_pending || started.elapsed() >= max_wait {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Pure parser for Windows `explorer.exe /select,"<target>"` command lines.
/// Returns `Some((parent_dir, exact_target))` for real filesystem files/subfolders, and `None`
/// for non-`/select` launches, Control Panel / virtual `::{CLSID}` paths, or root drives.
pub fn parse_explorer_select_command_line(cmd_line: &str) -> Option<(String, String)> {
    let lower = cmd_line.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let needle = b"/select";
    let mut search_from = 0usize;
    let mut select_end = None;
    while search_from + needle.len() <= bytes.len() {
        let rel = lower[search_from..].find("/select")?;
        let pos = search_from + rel;
        let before_ok = pos == 0
            || matches!(
                bytes[pos - 1],
                b' ' | b'\t' | b',' | b'"'
            );
        let after_pos = pos + needle.len();
        let after_ok = after_pos < bytes.len()
            && matches!(bytes[after_pos], b',' | b' ' | b'\t');
        if before_ok && after_ok {
            select_end = Some(after_pos);
            break;
        }
        search_from = pos + needle.len();
    }
    let after_select = &cmd_line[select_end?..];
    let trimmed = after_select
        .trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
    if trimmed.is_empty() {
        return None;
    }
    let raw_target = if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"').unwrap_or(rest.len());
        rest[..end].trim()
    } else {
        trimmed.trim()
    };
    if raw_target.is_empty() {
        return None;
    }
    let target_low = raw_target.to_ascii_lowercase();
    if target_low.starts_with("::{")
        || target_low.starts_with("shell:")
        || target_low.contains("{26ee0668-a00a-44d7-9371-beb064c98683}")
        || target_low.contains("{21ec2020-3aea-1069-a2dd-08002b30309d}")
    {
        return None;
    }
    let normalized = raw_target.replace('/', "\\");
    let stripped = if normalized.len() > 3 {
        normalized.trim_end_matches('\\')
    } else {
        normalized.as_str()
    };
    let path = Path::new(stripped);
    let parent = path.parent()?.to_string_lossy().to_string();
    if parent.is_empty() {
        return None;
    }
    Some((parent, stripped.to_string()))
}

/// Inspects a newly spawned child `explorer.exe` PID using ONLY `PROCESS_QUERY_LIMITED_INFORMATION`
/// and kernel `NtQueryInformationProcess(ProcessCommandLineInformation = 60)` — ZERO DLL injection
/// and ZERO `ReadProcessMemory` (`AD-2`). Returns `Some((parent_dir, exact_target))` when the
/// launcher was invoked with `/select,"<target>"` by an external app (never PrismBar itself).
pub fn inspect_child_explorer_select_pid(pid: u32) -> Option<(String, String)> {
    if pid == 0 || is_restore_in_progress() || is_native_explorer_bypass_active() {
        return None;
    }
    unsafe {
        let self_pid = GetCurrentProcessId();
        if pid == self_pid {
            return None;
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        struct HandleGuard(HANDLE);
        impl Drop for HandleGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
        let _guard = HandleGuard(handle);

        let mut img_buf = [0u16; 512];
        let mut img_len = img_buf.len() as u32;
        if QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(img_buf.as_mut_ptr()),
            &mut img_len,
        )
        .is_err()
        {
            return None;
        }
        let image_path = String::from_utf16_lossy(&img_buf[..img_len as usize]);
        if !image_path
            .to_ascii_lowercase()
            .ends_with("\\explorer.exe")
        {
            return None;
        }
        // Never intercept PrismBar's own native Explorer fallback or "Open in Windows Explorer".
        if crate::elevated_helper::query_process_parent_pid_safe(handle) == Some(self_pid) {
            return None;
        }
        let cmd_line = crate::elevated_helper::query_process_command_line_safe(handle)?;
        parse_explorer_select_command_line(&cmd_line)
    }
}

unsafe fn is_hwnd_ole_main_thread_window(hwnd: HWND) -> bool {
    let mut cls = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut cls) as usize;
    if len != 21 {
        return false;
    }
    let mut expected = [0u16; 21];
    for (dst, ch) in expected.iter_mut().zip("OleMainThreadWndClass".encode_utf16()) {
        *dst = ch;
    }
    cls[..21] == expected
}

unsafe fn maybe_emit_native_explorer_child_pid(hwnd: HWND) {
    if is_restore_in_progress()
        || (hotkey_router_mask() & HOTKEY_MASK_EXPLORER_WIN_E) == 0
        || is_native_explorer_bypass_active()
        || !is_hwnd_ole_main_thread_window(hwnd)
    {
        return;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == GetCurrentProcessId() {
        return;
    }
    let shell_wnd = GetShellWindow();
    if !shell_wnd.0.is_null() {
        let mut shell_pid = 0u32;
        GetWindowThreadProcessId(shell_wnd, Some(&mut shell_pid));
        if pid == shell_pid {
            return;
        }
    }
    let now_ms = now_unix_epoch_ms();
    if let Ok(mut seen) = seen_child_explorer_pid_store().lock() {
        if seen.len() > 64 {
            seen.retain(|_, ts| now_ms.saturating_sub(*ts) < 10_000);
        }
        if let Some(&prev) = seen.get(&pid) {
            if now_ms.saturating_sub(prev) < 5_000 {
                return;
            }
        }
        seen.insert(pid, now_ms);
    }
    let _ = HOOK_EVENT_SENDER.try_with(|slot| {
        if let Some(ref tx) = *slot.borrow() {
            let _ = tx.try_send(ShellHookEvent::NativeExplorerChildProcess(pid));
        }
    });
}

fn is_intercept_emit_debounced(hwnd_raw: isize, now_ms: u64) -> bool {
    last_intercept_emit_store()
        .lock()
        .ok()
        .and_then(|g| g.get(&hwnd_raw).copied())
        .is_some_and(|last| now_ms.saturating_sub(last) < NATIVE_EXPLORER_EMIT_DEBOUNCE_MS)
}

fn record_intercept_emit_sent(hwnd_raw: isize, now_ms: u64) {
    if let Ok(mut guard) = last_intercept_emit_store().lock() {
        if guard.len() > 64 {
            guard.retain(|&h, &mut ts| {
                now_ms.saturating_sub(ts) <= 30_000 && unsafe { IsWindow(HWND(h as *mut _)).as_bool() }
            });
        }
        guard.insert(hwnd_raw, now_ms);
    }
}

fn forget_native_explorer_hwnd(hwnd_raw: isize) {
    if hwnd_raw == 0 {
        return;
    }
    if let Ok(mut guard) = allowed_native_explorer_store().lock() {
        guard.remove(&hwnd_raw);
    }
    if let Ok(mut emits) = last_intercept_emit_store().lock() {
        emits.remove(&hwnd_raw);
    }
    if let Ok(mut veiled) = veiled_native_explorer_store().lock() {
        veiled.remove(&hwnd_raw);
    }
}

/// Registers every already-VISIBLE top-level `CabinetWClass` window at hook startup so pre-existing
/// native Windows Explorer windows (including tabbed windows across virtual desktops) are never
/// intercepted, while hidden pooled `CabinetWClass` windows remain eligible when Explorer later
/// reveals them for external "Show in folder" launches.
unsafe fn seed_existing_native_explorer_hwnds() {
    unsafe extern "system" fn enum_proc(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        if is_hwnd_cabinet_explorer(hwnd) && IsWindowVisible(hwnd).as_bool() {
            mark_native_explorer_hwnd_allowed(hwnd.0 as isize);
        }
        BOOL(1)
    }
    let _ = EnumWindows(Some(enum_proc), LPARAM(0));
}

/// Counts Windows 11 `ShellTabWindowClass` descendant windows inside a `CabinetWClass` frame
/// so multi-tab native Explorer windows are detected independently of COM `IShellWindows`.
unsafe fn count_cabinet_shell_tab_children(cabinet_hwnd: HWND) -> usize {
    let mut count = 0usize;
    unsafe extern "system" fn enum_child_proc(child: HWND, lparam: LPARAM) -> BOOL {
        let mut cls_buf = [0u16; 32];
        let len = GetClassNameW(child, &mut cls_buf);
        if len == 19 {
            let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
            if cls == "ShellTabWindowClass" {
                let counter = &mut *(lparam.0 as *mut usize);
                *counter += 1;
            }
        }
        BOOL(1)
    }
    let _ = EnumChildWindows(
        cabinet_hwnd,
        Some(enum_child_proc),
        LPARAM(&mut count as *mut usize as isize),
    );
    count
}

/// Pure classifier checking whether an `IWebBrowserApp::FullName` path belongs to `explorer.exe`.
pub fn is_explorer_browser_fullname(full_name: &str) -> bool {
    let trimmed = full_name.trim();
    if trimmed.is_empty() {
        return false;
    }
    Path::new(trimmed)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
}

/// Pure fail-closed rule for `IWebBrowserApp::HWND()` errors during `IShellWindows` scans (`H5`):
/// an entry may be skipped ONLY when `FullName()` positively proves it belongs to a non-Explorer
/// executable; missing/empty/error `FullName()` or `explorer.exe` marks the scan incomplete.
pub fn can_skip_shell_window_hwnd_error(full_name: Option<&str>) -> bool {
    match full_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => !is_explorer_browser_fullname(name),
        None => false,
    }
}

/// Positive single-tab check for Win11 `CabinetWClass` (`H5`): requires strictly ONE
/// `ShellTabWindowClass` child window (both `0` and `> 1` refuse destructive closing).
pub fn is_confirmed_single_tab_child_count(shell_tab_children: usize) -> bool {
    shell_tab_children == 1
}

fn normalize_location_for_compare(path: &str) -> String {
    let trimmed = path.trim().replace('/', "\\");
    let stripped = trimmed.trim_end_matches('\\');
    if stripped.len() == 2 && stripped.as_bytes()[1] == b':' {
        format!("{}\\", stripped.to_lowercase())
    } else if stripped.is_empty() && !trimmed.is_empty() {
        trimmed.to_lowercase()
    } else {
        stripped.to_lowercase()
    }
}

/// Revalidates that a native Explorer window is still at the same inspected location (`H4`).
/// Returns `false` if the window navigated elsewhere, switched to Control Panel, or became Unknown.
pub fn native_explorer_locations_match(
    expected: &NativeExplorerLocationClass,
    current: &NativeExplorerLocationClass,
) -> bool {
    match (expected, current) {
        (
            NativeExplorerLocationClass::FsFolder(exp),
            NativeExplorerLocationClass::FsFolder(cur),
        ) => normalize_location_for_compare(exp) == normalize_location_for_compare(cur),
        (
            NativeExplorerLocationClass::Virtual(exp),
            NativeExplorerLocationClass::Virtual(cur),
        ) => exp.trim().eq_ignore_ascii_case(cur.trim()),
        _ => false,
    }
}

struct ShellWindowsScan {
    matched: Vec<IWebBrowserApp>,
    enumeration_complete: bool,
}

/// Scans `IShellWindows` for browsers whose top-level `HWND()` equals `hwnd_raw`.
/// Unrelated non-Explorer COM objects (which Microsoft documents may coexist in `IShellWindows`)
/// are skipped ONLY when positively proven non-Explorer; any `Item()` error or uncertain
/// `HWND()`/`FullName()` failure marks `enumeration_complete = false` (fail-closed, `H5`).
fn is_empty_shell_window_item_hresult(code: windows::core::HRESULT) -> bool {
    // Win11 Build 26200 returns S_OK (0) or S_FALSE (1) with a NULL IDispatch pointer for
    // desktop/pending slots (e.g. IShellWindows::Item(0)); windows-rs converts S_OK+NULL to Err(S_OK).
    code == windows::core::HRESULT(0) || code == windows::core::HRESULT(1)
}

unsafe fn scan_shell_windows_for_hwnd(hwnd_raw: isize) -> Option<ShellWindowsScan> {
    let shell_windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
    let raw_count = shell_windows.Count().ok()?;
    if !(0..=128).contains(&raw_count) {
        return None;
    }
    let mut matched: Vec<IWebBrowserApp> = Vec::new();
    let mut enumeration_complete = true;
    for idx in 0..raw_count {
        let var = VARIANT::from(idx);
        let disp = match shell_windows.Item(&var) {
            Ok(d) => d,
            Err(e) if is_empty_shell_window_item_hresult(e.code()) => continue,
            Err(_) => {
                enumeration_complete = false;
                break;
            }
        };
        let Ok(browser) = disp.cast::<IWebBrowserApp>() else {
            // Non-browser COM object registered in IShellWindows -> cannot be an Explorer tab.
            continue;
        };
        match browser.HWND() {
            Ok(win_hwnd) => {
                if win_hwnd.0 == hwnd_raw {
                    matched.push(browser);
                    if matched.len() > 1 {
                        break;
                    }
                }
            }
            Err(_) => {
                let full_name_opt = browser.FullName().ok().map(|b| b.to_string());
                if !can_skip_shell_window_hwnd_error(full_name_opt.as_deref()) {
                    // Explorer tab or uncertain COM object failed HWND() -> fail closed!
                    enumeration_complete = false;
                    break;
                }
            }
        }
    }
    Some(ShellWindowsScan {
        matched,
        enumeration_complete,
    })
}

unsafe fn read_browser_location_class(browser: &IWebBrowserApp) -> NativeExplorerLocationClass {
    let url = browser
        .LocationURL()
        .map(|b| b.to_string())
        .unwrap_or_default();
    let loc_name = browser
        .LocationName()
        .map(|b| b.to_string())
        .unwrap_or_default();
    let mut folder_self_path: Option<String> = None;
    if let Ok(doc) = browser.Document() {
        if let Ok(view) = doc.cast::<IShellFolderViewDual>() {
            if let Ok(folder) = view.Folder() {
                if let Ok(folder2) = folder.cast::<Folder2>() {
                    if let Ok(self_item) = folder2.Self_() {
                        if let Ok(p) = self_item.Path() {
                            let s = p.to_string();
                            if !s.trim().is_empty() {
                                folder_self_path = Some(s);
                            }
                        }
                    }
                }
            }
        }
    }
    classify_native_explorer_location(&url, folder_self_path.as_deref(), &loc_name)
}

unsafe fn read_selected_item_path(browser: &IWebBrowserApp) -> Option<String> {
    let doc = browser.Document().ok()?;
    let view = doc.cast::<IShellFolderViewDual>().ok()?;
    let sel_items = view.SelectedItems().ok()?;
    if sel_items.Count().unwrap_or(0) <= 0 {
        return None;
    }
    let v0 = VARIANT::from(0i32);
    let item0 = sel_items.Item(&v0).ok()?;
    let p = item0.Path().ok()?.to_string();
    let trimmed = p.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeExplorerLocationClass {
    ControlPanelSkip,
    FsFolder(String),
    Virtual(String),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeExplorerIntercepted {
    pub path: String,
    pub select_file: Option<String>,
    pub location_class: NativeExplorerLocationClass,
}

/// Pure classifier mapping a native `CabinetWClass` window's `LocationURL`, COM `Folder2::Self_.Path`,
/// and `LocationName` into either a safe Control Panel skip or an Obsidian Explorer target.
pub fn classify_native_explorer_location(
    location_url: &str,
    folder_self_path: Option<&str>,
    location_name: &str,
) -> NativeExplorerLocationClass {
    let url_low = location_url.trim().to_ascii_lowercase();
    let self_raw = folder_self_path.unwrap_or("").trim();
    let self_low = self_raw.to_ascii_lowercase();
    let title_low = location_name.trim().to_lowercase();

    // Never hijack Control Panel or system settings applets hosted inside CabinetWClass!
    const CONTROL_PANEL_CLSIDS: &[&str] = &[
        "{26ee0668-a00a-44d7-9371-beb064c98683}", // Control Panel (Category)
        "{21ec2020-3aea-1069-a2dd-08002b30309d}", // All Control Panel Items
        "{7007acc7-3202-11d1-aad2-00805fc1270e}", // Network Connections
        "{2227a280-3aea-1069-a2de-08002b30309d}", // Printers
        "{d20ea4e1-3957-11d2-a40b-0c5020524152}", // Fonts
        "{7b81be6a-ce2b-4676-a29e-eb907a5126c5}", // Programs and Features
        "{a8a91a66-3a7d-4424-8d24-04e180695c7a}", // Devices and Printers
        "{ed7ba470-8e54-465e-825c-99712043e01c}", // GodMode / All Tasks
    ];
    if CONTROL_PANEL_CLSIDS
        .iter()
        .any(|g| url_low.contains(g) || self_low.contains(g))
    {
        return NativeExplorerLocationClass::ControlPanelSkip;
    }
    if matches!(
        title_low.as_str(),
        "control panel"
            | "all control panel items"
            | "панель управления"
            | "все элементы панели управления"
            | "программы и компоненты"
            | "сетевые подключения"
            | "устройства и принтеры"
            | "шрифты"
            | "fonts"
            | "network connections"
            | "programs and features"
    ) {
        return NativeExplorerLocationClass::ControlPanelSkip;
    }

    if let Some(fs_path) = parse_shell_window_file_url(location_url) {
        return NativeExplorerLocationClass::FsFolder(fs_path);
    }

    if !self_raw.is_empty() && !self_raw.starts_with("::") && !self_low.starts_with("shell:") {
        let is_drive = self_raw.len() >= 2 && self_raw.as_bytes()[1] == b':';
        let is_unc = self_raw.starts_with("\\\\");
        if is_drive || is_unc {
            return NativeExplorerLocationClass::FsFolder(self_raw.to_string());
        }
    }

    // Known virtual Shell folders -> map directly into Obsidian Explorer virtual locations
    if url_low.contains("{645ff040-5081-101b-9f08-00aa002f954e}")
        || self_low.contains("{645ff040-5081-101b-9f08-00aa002f954e}")
        || title_low == "корзина"
        || title_low == "recycle bin"
    {
        return NativeExplorerLocationClass::Virtual("explorer://trash".to_string());
    }
    if url_low.contains("{f02c1a0d-be21-4350-88b0-7367fc96ef3c}")
        || self_low.contains("{f02c1a0d-be21-4350-88b0-7367fc96ef3c}")
        || title_low == "сеть"
        || title_low == "network"
    {
        return NativeExplorerLocationClass::Virtual("explorer://network".to_string());
    }
    if url_low.contains("{20d04fe0-3aea-1069-a2d8-08002b30309d}")
        || self_low.contains("{20d04fe0-3aea-1069-a2d8-08002b30309d}")
        || url_low.contains("{f874310e-b6b7-47dc-bc84-b9e6b38f5903}")
        || self_low.contains("{f874310e-b6b7-47dc-bc84-b9e6b38f5903}")
        || matches!(
            title_low.as_str(),
            "главная" | "home" | "этот компьютер" | "this pc" | "быстрый доступ" | "quick access"
        )
    {
        return NativeExplorerLocationClass::Virtual("explorer://newtab".to_string());
    }

    NativeExplorerLocationClass::Unknown
}

unsafe fn is_hwnd_cabinet_explorer(hwnd: HWND) -> bool {
    let mut cls_buf = [0u16; 32];
    let len = GetClassNameW(hwnd, &mut cls_buf);
    if len != 13 {
        return false;
    }
    let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
    cls == "CabinetWClass"
}

/// Pure settle-pass planner for `inspect_native_explorer_hwnd` (`2e09dac1`):
/// - Returns `0` immediately when `SelectedItems` is already populated or fast-select already
///   captured this exact directory (0ms extra overhead on fast paths!).
/// - Otherwise polls up to `12 × 25ms = 300ms` when `LocationURL` just resolved early or a recent
///   `/select` launch occurred (or `8 × 25ms = 200ms` on late resolution) so Win11 XAML Explorer
///   has time to commit `SelectedItems` before closing the native window.
pub fn compute_selected_items_settle_passes(
    delay_ms: u64,
    has_selection: bool,
    recent_select_launch: bool,
    fast_select_already_captured_dir: bool,
) -> usize {
    if has_selection || fast_select_already_captured_dir {
        return 0;
    }
    if recent_select_launch || delay_ms <= 150 {
        12
    } else {
        8
    }
}

/// Inspects a newly opened native Windows Explorer (`CabinetWClass`) window via STA COM
/// `IShellWindows` (`AD-2`: zero DLL injection, zero `ReadProcessMemory` on `explorer.exe`),
/// extracts its folder path and any genuinely selected file (`SelectedItems` only — never
/// `FocusedItem`), and returns the handoff target for Obsidian Explorer WITHOUT closing the native
/// window yet. Call `close_native_explorer_hwnd` ONLY after Obsidian Explorer confirms BOTH
/// frontend handoff acknowledgement AND verified foreground activation. Leaves Control Panel,
/// multi-tab windows, and unresolvable shell namespaces untouched.
pub fn inspect_native_explorer_hwnd(hwnd_raw: isize) -> Option<NativeExplorerIntercepted> {
    if hwnd_raw == 0 || is_native_explorer_hwnd_allowed(hwnd_raw) {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        if !IsWindow(hwnd).as_bool() || !is_hwnd_cabinet_explorer(hwnd) {
            return None;
        }
        if count_cabinet_shell_tab_children(hwnd) > 1 {
            mark_native_explorer_hwnd_allowed(hwnd_raw);
            return None;
        }
    }

    let com = crate::windows_tracker::ComGuard::init_sta();
    if !com.is_usable() {
        return None;
    }

    // Explorer registers new CabinetWClass windows in IShellWindows asynchronously (~15ms-2.5s
    // under load). Keep tight 20-50ms intervals during the first second so any direct
    // `explorer.exe /select` fallback hands off to Obsidian Explorer immediately when ready.
    let delays_ms = [
        15u64, 20, 20, 25, 25, 30, 35, 40, 45, 50, 60, 75, 100, 150, 200, 250, 350, 450,
    ];
    for delay in delays_ms {
        std::thread::sleep(std::time::Duration::from_millis(delay));
        unsafe {
            if !IsWindow(hwnd).as_bool() || is_native_explorer_hwnd_allowed(hwnd_raw) {
                return None;
            }
            let tab_children = count_cabinet_shell_tab_children(hwnd);
            if tab_children > 1 {
                mark_native_explorer_hwnd_allowed(hwnd_raw);
                return None;
            }
            if !is_confirmed_single_tab_child_count(tab_children) {
                continue;
            }
            let Some(scan) = scan_shell_windows_for_hwnd(hwnd_raw) else {
                continue;
            };
            // Multi-tab native Explorer window -> NEVER intercept or close the user's tabs!
            if scan.matched.len() > 1 {
                mark_native_explorer_hwnd_allowed(hwnd_raw);
                return None;
            }
            if !scan.enumeration_complete || scan.matched.is_empty() {
                continue;
            }
            let browser = &scan.matched[0];
            let class = read_browser_location_class(browser);
            let mut select_file = read_selected_item_path(browser);

            match class {
                NativeExplorerLocationClass::ControlPanelSkip => {
                    mark_native_explorer_hwnd_allowed(hwnd_raw);
                    return None;
                }
                NativeExplorerLocationClass::FsFolder(ref fs_path) => {
                    // Extended settlement read(s) (~300ms max in 25ms steps) when `/select` or
                    // `SHOpenFolderAndSelectItems` navigated to the parent folder and Win11 XAML
                    // Explorer is still committing `SelectedItems`. Returns immediately (0ms extra)
                    // as soon as `SelectedItems` is non-empty or fast-select already captured it!
                    let settle_passes = compute_selected_items_settle_passes(
                        delay,
                        select_file.is_some(),
                        has_any_recent_fast_select(2_500),
                        has_recent_fast_select_for_dir(fs_path),
                    );
                    for _ in 0..settle_passes {
                        if select_file.is_some() || has_recent_fast_select_for_dir(fs_path) {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(25));
                        if !IsWindow(hwnd).as_bool() || is_native_explorer_hwnd_allowed(hwnd_raw) {
                            return None;
                        }
                        if count_cabinet_shell_tab_children(hwnd) > 1 {
                            mark_native_explorer_hwnd_allowed(hwnd_raw);
                            return None;
                        }
                        select_file = read_selected_item_path(browser);
                    }
                    if select_file.is_none() {
                        select_file = take_recent_fast_select_target_for_dir(fs_path);
                    }
                    // Re-read location after settlement sleep in case window navigated away.
                    let settled_class = read_browser_location_class(browser);
                    if !native_explorer_locations_match(&class, &settled_class) {
                        continue;
                    }
                    return Some(NativeExplorerIntercepted {
                        path: fs_path.clone(),
                        select_file,
                        location_class: class,
                    });
                }
                NativeExplorerLocationClass::Virtual(ref uri) => {
                    return Some(NativeExplorerIntercepted {
                        path: uri.clone(),
                        select_file: None,
                        location_class: class,
                    });
                }
                NativeExplorerLocationClass::Unknown => {
                    // Window may still be navigating on initial creation; retry next tick
                    continue;
                }
            }
        }
    }

    // Exhausted full observation window on an unresolvable namespace -> allow this HWND so the
    // periodic reconciler never loops indefinitely on it and the user keeps their native window.
    unsafe {
        if IsWindow(hwnd).as_bool() {
            mark_native_explorer_hwnd_allowed(hwnd_raw);
        }
    }
    None
}

/// Closes a single-tab native `CabinetWClass` window strictly after revalidating:
/// 1. The HWND is still an allowed=false `CabinetWClass` with strictly ONE `ShellTabWindowClass` child (`H5`).
/// 2. Complete fail-closed `IShellWindows` scan finds strictly ONE matching browser (`H5`).
/// 3. The native window's CURRENT location STILL matches `expected_location` (did not navigate to
///    Control Panel or another folder while the handoff was in flight, `H4`).
/// 4. `replacement_explorer_hwnd` is STILL visible, uncloaked, restored, and foreground right after
///    the COM scan immediately prior to issuing `Quit()` (`H4`).
/// Returns `true` strictly when the close request was issued; on `false`, callers must mark the
/// HWND allowed so it does not loop (`M4`).
pub fn close_native_explorer_hwnd_if_matching(
    hwnd_raw: isize,
    expected_location: &NativeExplorerLocationClass,
    replacement_explorer_hwnd: isize,
) -> bool {
    if hwnd_raw == 0 || is_native_explorer_hwnd_allowed(hwnd_raw) {
        return false;
    }
    let hwnd = HWND(hwnd_raw as *mut _);
    unsafe {
        if !IsWindow(hwnd).as_bool() || !is_hwnd_cabinet_explorer(hwnd) {
            return false;
        }
        let tab_children = count_cabinet_shell_tab_children(hwnd);
        if tab_children > 1 {
            mark_native_explorer_hwnd_allowed(hwnd_raw);
            return false;
        }
        if !is_confirmed_single_tab_child_count(tab_children) {
            return false;
        }
    }
    let com = crate::windows_tracker::ComGuard::init_sta();
    if !com.is_usable() {
        return false;
    }
    unsafe {
        let Some(scan) = scan_shell_windows_for_hwnd(hwnd_raw) else {
            return false;
        };
        if scan.matched.len() > 1 {
            mark_native_explorer_hwnd_allowed(hwnd_raw);
            return false;
        }
        if !scan.enumeration_complete || scan.matched.len() != 1 {
            return false;
        }
        let current_location = read_browser_location_class(&scan.matched[0]);
        if !native_explorer_locations_match(expected_location, &current_location) {
            mark_native_explorer_hwnd_allowed(hwnd_raw);
            return false;
        }
        // Re-verify single-tab child count AND replacement foreground readiness AFTER COM queries.
        if !is_confirmed_single_tab_child_count(count_cabinet_shell_tab_children(hwnd))
            || is_native_explorer_hwnd_allowed(hwnd_raw)
            || !is_desktop_window_visible_and_foreground(replacement_explorer_hwnd)
        {
            return false;
        }
        if scan.matched[0].Quit().is_ok() {
            return true;
        }
        // Single fallback mechanism: only if Quit() returned Err and a fresh fail-closed re-scan
        // still proves identical location, strictly 1 tab, and replacement foreground readiness (H4).
        if let Some(recheck) = scan_shell_windows_for_hwnd(hwnd_raw) {
            if recheck.matched.len() > 1 {
                mark_native_explorer_hwnd_allowed(hwnd_raw);
                return false;
            }
            if !recheck.enumeration_complete || recheck.matched.len() != 1 {
                return false;
            }
            let recheck_loc = read_browser_location_class(&recheck.matched[0]);
            if !native_explorer_locations_match(expected_location, &recheck_loc) {
                mark_native_explorer_hwnd_allowed(hwnd_raw);
                return false;
            }
            if IsWindow(hwnd).as_bool()
                && !is_native_explorer_hwnd_allowed(hwnd_raw)
                && is_confirmed_single_tab_child_count(count_cabinet_shell_tab_children(hwnd))
                && is_desktop_window_visible_and_foreground(replacement_explorer_hwnd)
            {
                return PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok();
            }
        }
    }
    false
}

#[link(name = "kernel32")]
extern "system" {
    fn ProcessIdToSessionId(dwprocessid: u32, psessionid: *mut u32) -> BOOL;
}

fn list_current_session_explorer_pids() -> Vec<u32> {
    let mut own_session = 0u32;
    let mut out = Vec::new();
    unsafe {
        let _ = ProcessIdToSessionId(GetCurrentProcessId(), &mut own_session);
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if name.eq_ignore_ascii_case("explorer.exe") && entry.th32ProcessID != 0 {
                    let mut proc_sess = 0u32;
                    if ProcessIdToSessionId(entry.th32ProcessID, &mut proc_sess).as_bool()
                        && proc_sess == own_session
                    {
                        out.push(entry.th32ProcessID);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Safely restarts user-session `explorer.exe` (`AD-2`, `AD-15` §2):
/// 1. Captures open native Explorer filesystem folders via STA `IShellWindows`.
/// 2. Terminates user-session `explorer.exe` WITHOUT calling `restore_native_taskbar()`.
/// 3. Relaunches `explorer.exe` at Medium IL if Windows did not auto-respawn it.
/// 4. Awaits `TaskbarCreated` (`AD-2`), re-asserts native taskbar hide + `52px` AppBar.
/// 5. Reopens captured folders via `ShellExecuteW`.
pub fn restart_windows_explorer_safe(hide_native: bool) -> Result<ExplorerRestartReport, String> {
    crate::tray_spy::stop_tray_spy();
    unveil_all_native_explorer_hwnds();
    let folders = capture_open_explorer_folders();
    let captured_folders = folders.len();
    let prev_seq = taskbar_created_seq();

    let old_pids = list_current_session_explorer_pids();
    for &pid in &old_pids {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                let _ = TerminateProcess(h, 0);
                let _ = WaitForSingleObject(h, 1500);
                let _ = CloseHandle(h);
            }
        }
    }

    // Brief grace period for Winlogon AutoRestartShell before launching explorer.exe explicitly at Medium IL
    let mut respawned = false;
    for _ in 0..8 {
        std::thread::sleep(std::time::Duration::from_millis(80));
        let live = list_current_session_explorer_pids();
        if live.iter().any(|pid| !old_pids.contains(pid)) {
            respawned = true;
            break;
        }
    }
    if !respawned {
        let win_dir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        let explorer_exe = PathBuf::from(&win_dir).join("explorer.exe");
        let spawn_target = if explorer_exe.exists() {
            explorer_exe
        } else {
            PathBuf::from("explorer.exe")
        };
        std::process::Command::new(&spawn_target)
            .spawn()
            .map_err(|e| format!("Не удалось запустить explorer.exe: {e}"))?;
    }

    let taskbar_created_received =
        wait_for_taskbar_created_since(prev_seq, std::time::Duration::from_secs(6));

    // Re-assert native taskbar hide + AppBar registration strictly according to `hide_native` (`AD-2`).
    // If `TaskbarCreated` timed out, force full `ABM_NEW` + `ABM_SETPOS` because `APPBAR_HWND`
    // still holds the pre-restart handle.
    if hide_native {
        ensure_native_taskbar_hidden_if_needed();
        if taskbar_created_received {
            ensure_appbar_registered_if_needed();
        } else {
            force_reregister_appbar();
        }
        schedule_staggered_native_rehide();
    } else if !taskbar_created_received {
        force_reregister_appbar();
    }

    let mut reopened_folders = 0usize;
    if !folders.is_empty() {
        mark_native_explorer_bypass();
        std::thread::sleep(std::time::Duration::from_millis(220));
        let _com_reopen = crate::windows_tracker::ComGuard::init_sta();
        let verb_w = wide("open");
        for folder in &folders {
            if !Path::new(folder).is_dir() {
                continue;
            }
            let target_w = wide(folder);
            let hinst = unsafe {
                ShellExecuteW(
                    HWND::default(),
                    PCWSTR(verb_w.as_ptr()),
                    PCWSTR(target_w.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                )
            };
            if (hinst.0 as isize) > 32 {
                reopened_folders += 1;
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
    }

    let message = if taskbar_created_received {
        if captured_folders > 0 {
            format!(
                "Проводник Windows перезапущен · восстановлено папок: {reopened_folders} из {captured_folders}"
            )
        } else {
            "Проводник Windows перезапущен · панель PrismBar восстановлена".to_string()
        }
    } else if captured_folders > 0 {
        format!(
            "Проводник перезапущен (ожидание TaskbarCreated истекло) · восстановлено папок: {reopened_folders} из {captured_folders}"
        )
    } else {
        "Проводник перезапущен (ожидание TaskbarCreated истекло) · панель PrismBar пересинхронизирована".to_string()
    };

    Ok(ExplorerRestartReport {
        captured_folders,
        reopened_folders,
        taskbar_created_received,
        message,
    })
}

pub fn stop_appbar_message_window() {
    let wnd = {
        let mut slot = APPBAR_MSG_WINDOW.lock().unwrap_or_else(|e| e.into_inner());
        slot.take()
    };
    if let Some(mut w) = wnd {
        w.stop();
    }
}

/// Prompts Explorer to prune orphaned AppBar reservations after an abrupt crash
/// by registering and immediately removing a local hidden top-level dummy `WS_OVERLAPPED` AppBar.
pub fn flush_orphaned_appbars() {
    if ensure_appbar_window_class().is_err() {
        return;
    }
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        let cls = wide(APPBAR_MSG_WND_CLASS);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(cls.as_ptr()),
            PCWSTR::null(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            HWND::default(),
            None,
            hinstance,
            None,
        ) else {
            return;
        };
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: WM_APP + 11,
            uEdge: ABE_BOTTOM,
            ..Default::default()
        };
        let _ = SHAppBarMessage(ABM_NEW, &mut abd);
        let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
        let _ = DestroyWindow(hwnd);
    }
}

fn show_native_taskbars_and_restore_workarea(explicit_workarea: Option<PixelRect>) {
    set_native_taskbars_visibility(SW_SHOW, SW_SHOW);
    unsafe {
        if let Some(hwnd) = crate::tray_spy::find_real_explorer_shell_tray_hwnd() {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    if let Some(wa_rect) = get_recovery_workarea(explicit_workarea) {
        let mut wa = RECT {
            left: wa_rect.left,
            top: wa_rect.top,
            right: wa_rect.right,
            bottom: wa_rect.bottom,
        };
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_SETWORKAREA,
                0,
                Some(&mut wa as *mut RECT as *mut c_void),
                SPIF_SENDCHANGE,
            );
        }
    }
}

/// Non-blocking restoration path for panic hooks and emergency hotkey handlers:
/// unregisters the AppBar, shows native taskbars and restores work area immediately,
/// and posts `WM_CLOSE` via `try_lock` without blocking on `APPBAR_MSG_WINDOW` or `join()`.
pub fn restore_native_taskbar_nonblocking() {
    RESTORE_IN_PROGRESS.store(true, Ordering::SeqCst);
    crate::tray_spy::stop_tray_spy_nonblocking();
    unveil_all_native_explorer_hwnds();
    unregister_appbar();
    show_native_taskbars_and_restore_workarea(None);
    ensure_native_start_menu_healthy();
    reset_native_start_menu_host();
    if let Ok(slot) = APPBAR_MSG_WINDOW.try_lock() {
        if let Some(wnd) = slot.as_ref() {
            wnd.request_close_nonblocking();
        }
    }
    NATIVE_HIDDEN.store(false, Ordering::SeqCst);
}

fn restore_native_taskbar_internal(explicit_workarea: Option<PixelRect>, flush_orphans: bool) {
    RESTORE_IN_PROGRESS.store(true, Ordering::SeqCst);
    crate::tray_spy::stop_tray_spy();
    unveil_all_native_explorer_hwnds();
    stop_appbar_message_window();
    unregister_appbar();
    if flush_orphans {
        flush_orphaned_appbars();
    }
    show_native_taskbars_and_restore_workarea(explicit_workarea);
    ensure_native_start_menu_healthy();
    reset_native_start_menu_host();
    NATIVE_HIDDEN.store(false, Ordering::SeqCst);
}

/// Guaranteed restoration of Windows 11 native taskbar(s) + AppBar removal + exact HiDPI workarea refresh.
/// Signals the process clean-exit event so any companion `--watchdog` exits silently without double-restoring.
pub fn restore_native_taskbar() {
    let pid = unsafe { GetCurrentProcessId() };
    let signaled = {
        let guard = CLEAN_EXIT_EVENT.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().map(CleanExitEventGuard::signal).unwrap_or(false)
    };
    if !signaled {
        let _ = signal_clean_exit_event(pid);
    }
    restore_native_taskbar_internal(None, false);
}

/// Returns `true` when Windows' native `Shell_TrayWnd` taskbar exists and is currently hidden.
pub fn is_native_shell_tray_hidden() -> bool {
    unsafe {
        crate::tray_spy::find_real_explorer_shell_tray_hwnd()
            .is_some_and(|hwnd| !IsWindowVisible(hwnd).as_bool())
    }
}

/// Uninstall/recovery safety net: restores Windows' native taskbar and work area ONLY when
/// `Shell_TrayWnd` is currently hidden, avoiding unnecessary shell churn when already visible.
pub fn restore_native_taskbar_if_hidden() {
    ensure_process_dpi_aware();
    if is_native_shell_tray_hidden() {
        restore_native_taskbar_internal(None, true);
    }
}

pub fn unregister_appbar() {
    let prev = APPBAR_HWND.swap(0, Ordering::SeqCst);
    if prev != 0 {
        unsafe {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: HWND(prev as *mut _),
                ..Default::default()
            };
            let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
        }
    }
}

/// Spawns lightweight companion watchdog: `testbar.exe --watchdog <pid> [--workarea <l,t,r,b>]`.
/// Creates the named clean-exit event `Local\TestBar_CleanExit_<pid>` first so clean shutdowns
/// let the watchdog exit silently, while Task Manager kills or crashes trigger full restoration.
pub fn spawn_watchdog(work_area: Option<PixelRect>) {
    if let Ok(exe) = std::env::current_exe() {
        let pid = unsafe { GetCurrentProcessId() };
        if let Ok(ev) = create_clean_exit_event(pid) {
            let mut slot = CLEAN_EXIT_EVENT.lock().unwrap_or_else(|e| e.into_inner());
            *slot = Some(ev);
        }
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--watchdog").arg(pid.to_string());
        if let Some(rect) = work_area.filter(|r| is_valid_rect(*r)) {
            cmd.arg("--workarea").arg(format_workarea_arg(rect));
        }
        if let Ok(child) = cmd.creation_flags(CREATE_NO_WINDOW).spawn() {
            WATCHDOG_PID.store(child.id(), Ordering::Release);
        }
    }
}

pub fn run_watchdog(args: WatchdogArgs) {
    ensure_process_dpi_aware();
    // Hold our own handle to the named clean-exit event BEFORE waiting on the parent so the
    // kernel object outlives parent termination if the parent signaled it during clean shutdown.
    let clean_exit_guard = create_clean_exit_event(args.parent_pid).ok();
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, args.parent_pid) {
            let _ = WaitForSingleObject(handle, INFINITE);
            let _ = CloseHandle(handle);
        }
    }
    if clean_exit_guard
        .as_ref()
        .map(CleanExitEventGuard::is_signaled)
        .unwrap_or_else(|| is_clean_exit_signaled(args.parent_pid))
    {
        return;
    }
    // Avoid clobbering a newly restarted TestBar instance on quick restart.
    let _guard = match SingleInstanceGuard::acquire() {
        Ok(Some(guard)) => Some(guard),
        Ok(None) => return,
        Err(_) => None,
    };
    crate::default_explorer::unregister_default_file_manager();
    crate::window_snap::recovery::restore_from_journal();
    restore_native_taskbar_internal(args.work_area, true);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullscreenSnapshot {
    pub notification_state: NotificationState,
    pub foreground: Option<ForegroundWindowInfo>,
    pub primary_monitor: PixelRect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerMonitorFullscreenSnapshot {
    pub notification_state: NotificationState,
    pub foreground: Option<DetailedForegroundWindow>,
    /// `true` when foreground belongs to one of PrismBar's transient shell overlays (`start`,
    /// `flyout`, `taskbar`, `alttab`, `clipboard`), as opposed to a normal desktop window
    /// (`explorer`, `task_manager`) which must not freeze fullscreen detection on other monitors.
    pub fg_is_own_shell_overlay: bool,
    pub zorder_windows: Vec<ZOrderWindowCandidate>,
    pub primary_monitor: PixelRect,
    pub secondary_monitor: Option<PixelRect>,
}

impl PerMonitorFullscreenSnapshot {
    /// Returns `true` when the current foreground window belongs to a PrismBar shell overlay
    /// (e.g. Start or an interactive Flyout is open or mid-exit animation).
    pub fn fg_is_own_process(&self) -> bool {
        self.fg_is_own_shell_overlay
    }
}

fn query_user_notification_state() -> NotificationState {
    unsafe {
        match SHQueryUserNotificationState() {
            Ok(state) if state == QUNS_NOT_PRESENT => NotificationState::NotPresent,
            Ok(state) if state == QUNS_BUSY => NotificationState::Busy,
            Ok(state) if state == QUNS_RUNNING_D3D_FULL_SCREEN => {
                NotificationState::RunningD3dFullScreen
            }
            Ok(state) if state == QUNS_PRESENTATION_MODE => NotificationState::PresentationMode,
            Ok(state) if state == QUNS_ACCEPTS_NOTIFICATIONS => {
                NotificationState::AcceptsNotifications
            }
            Ok(state) if state == QUNS_QUIET_TIME => NotificationState::QuietTime,
            Ok(state) if state == QUNS_APP => NotificationState::App,
            _ => NotificationState::Unknown,
        }
    }
}

unsafe fn query_window_and_extended_rect(hwnd: HWND) -> Option<(PixelRect, PixelRect)> {
    let mut win_rect = RECT::default();
    GetWindowRect(hwnd, &mut win_rect).ok()?;
    let win_px = PixelRect::new(win_rect.left, win_rect.top, win_rect.right, win_rect.bottom);
    let mut ext_rect = RECT::default();
    let ext_px = if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut ext_rect as *mut RECT as *mut c_void,
        std::mem::size_of::<RECT>() as u32,
    )
    .is_ok()
    {
        let candidate =
            PixelRect::new(ext_rect.left, ext_rect.top, ext_rect.right, ext_rect.bottom);
        if is_valid_rect(candidate) {
            candidate
        } else {
            win_px
        }
    } else {
        win_px
    };
    Some((win_px, ext_px))
}

/// Captures the Win32 inputs required by `coordinator::classify_fullscreen`, using
/// `DWMWA_EXTENDED_FRAME_BOUNDS` (falling back to `GetWindowRect`) so invisible DWM
/// shadow frames never cause false positives on maximized apps.
pub fn query_fullscreen_snapshot() -> FullscreenSnapshot {
    unsafe {
        let notification_state = query_user_notification_state();
        let primary_monitor = primary_monitor_rect().to_pixel_rect();

        let fg = GetForegroundWindow();
        let foreground = if fg.0.is_null() {
            None
        } else {
            let visible = IsWindowVisible(fg).as_bool() && !IsIconic(fg).as_bool();
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, Some(&mut pid));
            let is_own_process = pid == GetCurrentProcessId();

            let mut cls_buf = [0u16; 256];
            let len = GetClassNameW(fg, &mut cls_buf);
            let class_name = if len > 0 {
                String::from_utf16_lossy(&cls_buf[..len as usize])
            } else {
                String::new()
            };

            let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
            query_window_and_extended_rect(fg).map(|(_win_px, ext_px)| ForegroundWindowInfo {
                visible,
                is_own_process,
                class_name,
                style,
                rect: ext_px,
            })
        };

        FullscreenSnapshot {
            notification_state,
            foreground,
            primary_monitor,
        }
    }
}

unsafe fn query_detailed_window_info(
    hwnd: HWND,
    own_pid: u32,
    fallback_monitor: PixelRect,
) -> Option<DetailedForegroundWindow> {
    let visible = IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool();
    let is_maximized = IsZoomed(hwnd).as_bool();
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let is_own_process = pid == own_pid;

    let mut cls_buf = [0u16; 256];
    let len = GetClassNameW(hwnd, &mut cls_buf);
    let class_name = if len > 0 {
        String::from_utf16_lossy(&cls_buf[..len as usize])
    } else {
        String::new()
    };

    let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (monitor_rect, work_area_rect) = if GetMonitorInfoW(hmon, &mut info).as_bool() {
        (
            PixelRect::new(
                info.rcMonitor.left,
                info.rcMonitor.top,
                info.rcMonitor.right,
                info.rcMonitor.bottom,
            ),
            PixelRect::new(
                info.rcWork.left,
                info.rcWork.top,
                info.rcWork.right,
                info.rcWork.bottom,
            ),
        )
    } else {
        (fallback_monitor, fallback_monitor)
    };

    query_window_and_extended_rect(hwnd).map(|(window_rect, extended_rect)| {
        DetailedForegroundWindow {
            visible,
            is_own_process,
            is_maximized,
            class_name,
            style,
            window_rect,
            extended_rect,
            monitor_rect,
            work_area_rect,
        }
    })
}

unsafe fn query_zorder_fullscreen_candidates(
    own_pid: u32,
    fallback_monitor: PixelRect,
) -> Vec<ZOrderWindowCandidate> {
    struct EnumCtx {
        own_pid: u32,
        fallback_monitor: PixelRect,
        out: Vec<ZOrderWindowCandidate>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        let ctx = &mut *(lparam.0 as *mut EnumCtx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.own_pid {
            return BOOL(1);
        }

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
        let is_transparent = (ex_style & WS_EX_TRANSPARENT.0) != 0;
        let is_no_activate = (ex_style & WS_EX_NOACTIVATE.0) != 0;
        if is_tool_window || is_transparent || is_no_activate {
            return BOOL(1);
        }

        let is_layered = (ex_style & WS_EX_LAYERED.0) != 0;
        let is_no_redirection_bitmap = (ex_style & WS_EX_NOREDIRECTIONBITMAP.0) != 0;
        let is_fully_transparent_alpha = if is_layered {
            let mut alpha: u8 = 255;
            let mut lwa_flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
            GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut lwa_flags)).is_ok()
                && (lwa_flags.0 & LWA_ALPHA.0) != 0
                && alpha == 0
        } else {
            false
        };
        if is_fully_transparent_alpha {
            return BOOL(1);
        }

        let mut cloaked: u32 = 0;
        let is_cloaked = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0;
        if is_cloaked {
            return BOOL(1);
        }

        let Some(window) = query_detailed_window_info(hwnd, ctx.own_pid, ctx.fallback_monitor)
        else {
            return BOOL(1);
        };
        if window.extended_rect.width() <= 1 || window.extended_rect.height() <= 1 {
            return BOOL(1);
        }

        let has_owner = GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.0.is_null());

        ctx.out.push(ZOrderWindowCandidate {
            window,
            is_topmost: (ex_style & WS_EX_TOPMOST.0) != 0,
            is_tool_window,
            is_no_activate,
            is_transparent,
            is_cloaked,
            is_layered,
            is_no_redirection_bitmap,
            is_fully_transparent_alpha,
            has_owner,
        });
        BOOL(1)
    }

    let mut ctx = EnumCtx {
        own_pid,
        fallback_monitor,
        out: Vec::with_capacity(24),
    };
    let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut EnumCtx as isize));
    ctx.out
}

/// Captures per-monitor fullscreen state inputs using `MonitorFromWindow`, `DWMWA_EXTENDED_FRAME_BOUNDS`,
/// `IsZoomed`, and top-to-bottom Z-order enumeration so fullscreen suppression stays accurate on every
/// monitor even when focus moves to another display.
pub fn query_per_monitor_fullscreen_snapshot() -> PerMonitorFullscreenSnapshot {
    unsafe {
        let notification_state = query_user_notification_state();
        let primary_monitor = primary_monitor_rect().to_pixel_rect();
        let secondary_monitor = secondary_monitor_rects()
            .into_iter()
            .next()
            .map(MonitorRect::to_pixel_rect);
        let own_pid = GetCurrentProcessId();

        let fg = GetForegroundWindow();
        let foreground = if fg.0.is_null() {
            None
        } else {
            query_detailed_window_info(fg, own_pid, primary_monitor)
        };
        let fg_is_own_shell_overlay = foreground.as_ref().is_some_and(|info| {
            if !info.is_own_process {
                return false;
            }
            let fg_raw = fg.0 as isize;
            let root = GetAncestor(fg, GA_ROOT);
            let root_raw = if !root.0.is_null() {
                root.0 as isize
            } else {
                fg_raw
            };
            let is_own_desktop = desktop_subclass_labels()
                .lock()
                .ok()
                .is_some_and(|m| m.contains_key(&fg_raw) || m.contains_key(&root_raw));
            !is_own_desktop
        });
        let zorder_windows = query_zorder_fullscreen_candidates(own_pid, primary_monitor);

        PerMonitorFullscreenSnapshot {
            notification_state,
            foreground,
            fg_is_own_shell_overlay,
            zorder_windows,
            primary_monitor,
            secondary_monitor,
        }
    }
}

/// Detects fullscreen games / video players independently for primary and secondary monitors
/// (including non-focused monitors via Z-order) AND reports `fg_is_own_process` so
/// `WindowCoordinator` can freeze fullscreen state whenever TestBar's own Start/Flyout holds focus.
pub fn detect_fullscreen_per_monitor_with_fg() -> (MonitorFullscreenState, bool) {
    let snap = query_per_monitor_fullscreen_snapshot();
    let fg_is_own = snap.fg_is_own_process();
    let primary = classify_fullscreen_for_monitor_zorder(
        snap.notification_state,
        snap.foreground.as_ref(),
        &snap.zorder_windows,
        snap.primary_monitor,
        true,
    );
    let secondary = snap
        .secondary_monitor
        .map(|sec| {
            classify_fullscreen_for_monitor_zorder(
                snap.notification_state,
                snap.foreground.as_ref(),
                &snap.zorder_windows,
                sec,
                false,
            )
        })
        .unwrap_or(false);
    let fg_fullscreen = !fg_is_own
        && snap.foreground.as_ref().is_some_and(|fg| {
            crate::coordinator::classify_fullscreen_for_monitor(
                snap.notification_state,
                Some(fg),
                fg.monitor_rect,
                fg.monitor_rect == snap.primary_monitor,
            )
        });
    crate::native_input::FG_FULLSCREEN.store(fg_fullscreen, Ordering::Release);
    (MonitorFullscreenState { primary, secondary }, fg_is_own)
}

/// Detects fullscreen games / video players independently for primary and secondary monitors
/// via `MonitorFromWindow` + `DWMWA_EXTENDED_FRAME_BOUNDS` + `coordinator::classify_fullscreen_for_monitor`.
pub fn detect_fullscreen_per_monitor() -> MonitorFullscreenState {
    detect_fullscreen_per_monitor_with_fg().0
}

/// Detects fullscreen games / video players on primary monitor so taskbar can auto-hide.
/// Gathers Win32 state and delegates strictly to `coordinator::classify_fullscreen`.
pub fn is_fullscreen_active() -> bool {
    let snap = query_fullscreen_snapshot();
    classify_fullscreen(
        snap.notification_state,
        snap.foreground.as_ref(),
        snap.primary_monitor,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTransition {
    Down,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinKeyAction {
    None,
    ToggleStart,
    OpenWinXMenu,
    OpenExplorer,
    ToggleTaskManager,
    ToggleClipboard,
    AltTabStep { reverse: bool },
    AltTabNavigate(AltTabDirection),
    AltTabCommit,
    AltTabCancel,
    LockWorkstation,
    EmergencyRestore,
}

/// Pure decision returned by the centralized non-blocking `WH_KEYBOARD_LL` hotkey router (`AD-3`, `AD-11` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinHookDecision {
    /// When `true`, `ll_keyboard_proc` returns `LRESULT(1)` to swallow the physical event.
    pub swallow: bool,
    /// When `Some(win_vk)`, atomically inject `[win_vk DOWN, current_key DOWN]` via `SendInput`
    /// before returning `LRESULT(1)` to swallow the physical `current_key DOWN`.
    pub forward_win_chord_vk: Option<u16>,
    /// When `true`, inject a tagged `[0xE8 DOWN, 0xE8 UP]` mask tap while a modifier is held
    /// (`KeyTransition::Down`) so native Windows Start or an active app's Alt menu bar never activates (`AD-11` §3).
    pub suppress_start_mask: bool,
    /// When `Some(vk)`, atomically inject `[0xE8 DOWN, 0xE8 UP, vk UP]` tagged `TESTBAR_INJECTED_EXTRA_INFO`
    /// and swallow the physical `KEYUP` via `LRESULT(1)` so `0xE8` strictly precedes `vk UP` (`AGENTS.md`).
    pub masked_keyup_vk: Option<u16>,
    /// When `Some(win_vk)`, inject a tagged `[win_vk DOWN, win_vk UP]` tap so native Windows Start
    /// opens when `winStart` interception is disabled while another `Win+*` chord remains active.
    pub forward_native_win_tap_vk: Option<u16>,
    /// Optional off-hook action to enqueue via bounded `try_send`.
    pub action: WinKeyAction,
}

impl WinHookDecision {
    pub const PASS: Self = Self {
        swallow: false,
        forward_win_chord_vk: None,
        suppress_start_mask: false,
        masked_keyup_vk: None,
        forward_native_win_tap_vk: None,
        action: WinKeyAction::None,
    };

    pub const SWALLOW: Self = Self {
        swallow: true,
        forward_win_chord_vk: None,
        suppress_start_mask: false,
        masked_keyup_vk: None,
        forward_native_win_tap_vk: None,
        action: WinKeyAction::None,
    };
}

/// Live modifier breakdown passed alongside `PhysicalKeySnapshot` to the centralized hotkey router.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RouterModifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl RouterModifiers {
    pub fn any(self) -> bool {
        self.ctrl || self.shift || self.alt
    }
}

pub(crate) fn is_ctrl_vk(vk: u16) -> bool {
    vk == VK_CONTROL.0 || vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0
}

pub(crate) fn is_shift_vk(vk: u16) -> bool {
    vk == VK_SHIFT.0 || vk == VK_LSHIFT.0 || vk == VK_RSHIFT.0
}

pub(crate) fn is_alt_vk(vk: u16) -> bool {
    vk == VK_MENU.0 || vk == VK_LMENU.0 || vk == VK_RMENU.0
}

/// Returns `true` for bare Shift/Ctrl/Alt modifier virtual-key codes.
/// When pressed while Win is held & unforwarded, these pass through to `win32k` without
/// forwarding `Win DOWN` yet so aborted `Win+Shift`/`Win+Ctrl`/`Win+Alt` holds never leak
/// native Windows Start, while full chords like `Win+Shift+S` or `Win+Ctrl+Left` fire cleanly
/// once the non-modifier key arrives.
pub fn is_bare_modifier_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x10 // VK_SHIFT
            | 0x11 // VK_CONTROL
            | 0x12 // VK_MENU
            | 0xA0 // VK_LSHIFT
            | 0xA1 // VK_RSHIFT
            | 0xA2 // VK_LCONTROL
            | 0xA3 // VK_RCONTROL
            | 0xA4 // VK_LMENU
            | 0xA5 // VK_RMENU
    )
}

/// Returns `true` ONLY for Windows 11's native Start Menu host (`StartMenuExperienceHost.exe`).
/// Strictly returns `false` for `ShellExperienceHost.exe` (`Win+N` Notifications),
/// `ScreenClippingHost.exe` (`Win+Shift+S`), `SearchHost.exe`, and all other executables.
pub fn is_native_start_menu_exe(exe_path_or_name: &str) -> bool {
    let trimmed = exe_path_or_name.trim();
    if trimmed.is_empty() {
        return false;
    }
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    base.eq_ignore_ascii_case("startmenuexperiencehost.exe")
}

/// Pure, Win32-independent Hold-and-Forward state machine for `WH_KEYBOARD_LL` Win-key handling (AD-3).
///
/// - Swallows fresh lone physical `VK_LWIN` / `VK_RWIN` `KEYDOWN` and `KEYUP` completely so
///   `win32k` / `StartMenuExperienceHost` NEVER see Win events on 1x/2x/3x/50x rapid taps.
/// - On the first physical non-Win `KEYDOWN` while Win is held & unforwarded:
///   - `Win+L` (no other modifiers) swallows `'L'` and emits `WinKeyAction::LockWorkstation`
///     (native `LockWorkStation()`, since Windows ignores injected `Win+L`).
///   - Any other chord (`Win+D/E/R/V/Tab/Shift+S/Arrows/Space/1..9/...`) atomically forwards
///     `[win_vk DOWN, key DOWN]` and lets all subsequent chord keys & physical `Win UP` pass natively.
/// - Modifier-first chords (e.g. `Shift+Win+S`) and elevated foreground windows pass straight through.
const TRACKED_MOD_ASYNC_LAG_GRACE_MS: u64 = 250;
/// Maximum Windows keyboard initial repeat delay is 1000ms; seeing a second `Win DOWN`
/// after >1500ms while unforwarded means the prior `Win UP` was dropped (e.g. UAC / UIPI).
const WIN_STALE_HOLD_MS: u64 = 1500;

#[inline]
fn monotonic_hook_tick_ms() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WinKeyStateMachine {
    lwin_down: bool,
    rwin_down: bool,
    last_win_down_ms: u64,
    lctrl_down: bool,
    rctrl_down: bool,
    lshift_down: bool,
    rshift_down: bool,
    lalt_down: bool,
    ralt_down: bool,
    lctrl_down_ms: u64,
    rctrl_down_ms: u64,
    lshift_down_ms: u64,
    rshift_down_ms: u64,
    lalt_down_ms: u64,
    ralt_down_ms: u64,
    win_forwarded: bool,
    combo_used: bool,
    suppress_start_on_win_up: bool,
    swallowed_chord_vk: Option<u16>,
    alttab_session_active: bool,
    ctrl_shift_esc_held: bool,
}

impl WinKeyStateMachine {
    pub const fn new() -> Self {
        Self {
            lwin_down: false,
            rwin_down: false,
            last_win_down_ms: 0,
            lctrl_down: false,
            rctrl_down: false,
            lshift_down: false,
            rshift_down: false,
            lalt_down: false,
            ralt_down: false,
            lctrl_down_ms: 0,
            rctrl_down_ms: 0,
            lshift_down_ms: 0,
            rshift_down_ms: 0,
            lalt_down_ms: 0,
            ralt_down_ms: 0,
            win_forwarded: false,
            combo_used: false,
            suppress_start_on_win_up: false,
            swallowed_chord_vk: None,
            alttab_session_active: false,
            ctrl_shift_esc_held: false,
        }
    }

    /// Clears stale unforwarded Win-key state after returning from an elevated window / UAC
    /// where UIPI may have hidden physical `Win UP` from the Medium-IL hook.
    pub fn reset_unforwarded_win_state(&mut self) {
        if !self.win_forwarded && (self.lwin_down || self.rwin_down) {
            self.lwin_down = false;
            self.rwin_down = false;
            self.last_win_down_ms = 0;
            self.combo_used = false;
            self.suppress_start_on_win_up = false;
            self.swallowed_chord_vk = None;
        }
    }

    pub fn has_any_tracked_modifier(&self) -> bool {
        self.lctrl_down
            || self.rctrl_down
            || self.lshift_down
            || self.rshift_down
            || self.lalt_down
            || self.ralt_down
    }

    fn update_tracked_modifiers(&mut self, vk: u16, transition: KeyTransition, now_ms: u64) {
        let is_down = transition == KeyTransition::Down;
        match vk {
            x if x == VK_LCONTROL.0 => {
                self.lctrl_down = is_down;
                if is_down {
                    self.lctrl_down_ms = now_ms;
                }
            }
            x if x == VK_RCONTROL.0 => {
                self.rctrl_down = is_down;
                if is_down {
                    self.rctrl_down_ms = now_ms;
                }
            }
            x if x == VK_CONTROL.0 => {
                self.lctrl_down = is_down;
                if is_down {
                    self.lctrl_down_ms = now_ms;
                } else {
                    self.rctrl_down = false;
                }
            }
            x if x == VK_LSHIFT.0 => {
                self.lshift_down = is_down;
                if is_down {
                    self.lshift_down_ms = now_ms;
                }
            }
            x if x == VK_RSHIFT.0 => {
                self.rshift_down = is_down;
                if is_down {
                    self.rshift_down_ms = now_ms;
                }
            }
            x if x == VK_SHIFT.0 => {
                self.lshift_down = is_down;
                if is_down {
                    self.lshift_down_ms = now_ms;
                } else {
                    self.rshift_down = false;
                }
            }
            x if x == VK_LMENU.0 => {
                self.lalt_down = is_down;
                if is_down {
                    self.lalt_down_ms = now_ms;
                }
            }
            x if x == VK_RMENU.0 => {
                self.ralt_down = is_down;
                if is_down {
                    self.ralt_down_ms = now_ms;
                }
            }
            x if x == VK_MENU.0 => {
                self.lalt_down = is_down;
                if is_down {
                    self.lalt_down_ms = now_ms;
                } else {
                    self.ralt_down = false;
                }
            }
            _ => {}
        }
        if !is_down && (is_ctrl_vk(vk) || is_shift_vk(vk)) {
            // Auto-clear on Ctrl/Shift release so `ctrl_shift_esc_held` can never wedge if Esc Up
            // happened after modifier release or was lost across focus transitions.
            self.ctrl_shift_esc_held = false;
        }
    }

    fn reconcile_tracked_modifiers_on_key(
        &mut self,
        vk: u16,
        transition: KeyTransition,
        flags: u32,
        mods: RouterModifiers,
        now_ms: u64,
    ) {
        if is_bare_modifier_vk(vk) {
            return;
        }
        let is_chord_target = vk == VK_ESCAPE.0
            || vk == VK_TAB.0
            || vk == VK_LEFT.0
            || vk == VK_RIGHT.0
            || vk == VK_UP.0
            || vk == VK_DOWN.0;

        // If `GetAsyncKeyState` reports a modifier is UP, clear tracked state immediately on
        // ordinary keys OR whenever the tracked KeyDown is older than the 250ms async lag grace
        // window — bridging real chord lag while making stuck UAC/UIPI modifiers impossible.
        if !mods.ctrl {
            if self.lctrl_down
                && (!is_chord_target
                    || now_ms.saturating_sub(self.lctrl_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.lctrl_down = false;
            }
            if self.rctrl_down
                && (!is_chord_target
                    || now_ms.saturating_sub(self.rctrl_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.rctrl_down = false;
            }
            if !self.lctrl_down && !self.rctrl_down {
                self.ctrl_shift_esc_held = false;
            }
        }
        if !mods.shift {
            if self.lshift_down
                && (!is_chord_target
                    || now_ms.saturating_sub(self.lshift_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.lshift_down = false;
            }
            if self.rshift_down
                && (!is_chord_target
                    || now_ms.saturating_sub(self.rshift_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.rshift_down = false;
            }
            if !self.lshift_down && !self.rshift_down {
                self.ctrl_shift_esc_held = false;
            }
        }
        if !mods.alt && (flags & LLKHF_ALTDOWN_FLAG) == 0 {
            if self.lalt_down
                && ((!is_chord_target && transition == KeyTransition::Down)
                    || now_ms.saturating_sub(self.lalt_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.lalt_down = false;
            }
            if self.ralt_down
                && ((!is_chord_target && transition == KeyTransition::Down)
                    || now_ms.saturating_sub(self.ralt_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.ralt_down = false;
            }
        }
    }

    pub fn is_any_win_down(&self) -> bool {
        self.lwin_down || self.rwin_down
    }

    pub fn is_win_key_down(&self, vk: u16) -> bool {
        if vk == VK_LWIN.0 {
            self.lwin_down
        } else if vk == VK_RWIN.0 {
            self.rwin_down
        } else {
            false
        }
    }

    pub fn is_win_forwarded(&self) -> bool {
        self.win_forwarded
    }

    pub fn is_combo_used(&self) -> bool {
        self.combo_used
    }

    pub fn is_alttab_session_active(&self) -> bool {
        self.alttab_session_active
    }

    pub fn clear_alttab_session(&mut self) {
        self.alttab_session_active = false;
    }

    /// Computes the bitmask of modifiers currently latched/intercepted by this router so
    /// emergency recovery or hook teardown can release them cleanly (`AD-11` §3).
    pub fn latched_modifiers_mask(&self) -> u8 {
        let mut mask = 0u8;
        if self.lwin_down {
            mask |= LATCHED_MOD_LWIN;
        }
        if self.rwin_down {
            mask |= LATCHED_MOD_RWIN;
        }
        if self.alttab_session_active {
            mask |= LATCHED_MOD_LALT;
        }
        if self.ctrl_shift_esc_held {
            mask |= LATCHED_MOD_LCTRL | LATCHED_MOD_LSHIFT;
        }
        mask
    }

    /// Reconciles tracked Win key flags against OS async key state ONLY when Win was actually
    /// forwarded to `win32k` (e.g. after UAC or `Ctrl+Alt+Del` swallowed `Win Up` on Secure Desktop).
    pub(crate) fn reconcile_physical_win_keys(
        &mut self,
        lwin_physically_down: bool,
        rwin_physically_down: bool,
    ) {
        if !lwin_physically_down {
            self.lwin_down = false;
        }
        if !rwin_physically_down {
            self.rwin_down = false;
        }
        if !self.lwin_down && !self.rwin_down {
            self.combo_used = false;
            self.win_forwarded = false;
            self.suppress_start_on_win_up = false;
            self.swallowed_chord_vk = None;
        }
    }

    pub(crate) fn revert_win_forwarded(&mut self) {
        self.win_forwarded = false;
    }

    pub(crate) fn mark_combo_used(&mut self) {
        if self.is_any_win_down() {
            self.combo_used = true;
        }
    }

    /// Evaluates one low-level keyboard event using default PrismBar Start/Win+X routing mask
    /// (backward-compatible entrypoint preserving all baseline Hold-and-Forward tests).
    pub fn on_ll_key_event(
        &mut self,
        vk: u16,
        transition: KeyTransition,
        flags: u32,
        dw_extra_info: usize,
        phys: PhysicalKeySnapshot,
        fg_elevated: bool,
    ) -> WinHookDecision {
        let mods = RouterModifiers {
            ctrl: false,
            shift: false,
            alt: (flags & LLKHF_ALTDOWN_FLAG) != 0,
        };
        self.on_ll_key_event_routed(
            vk,
            transition,
            flags,
            dw_extra_info,
            phys,
            mods,
            fg_elevated,
            HOTKEY_MASK_DEFAULT,
        )
    }

    /// Evaluates one low-level keyboard event through the centralized PrismBar 2.0 hotkey router
    /// (`AD-3`, `AD-11` §3): lone `Win`, `Win+X`, `Win+L`, `Win+E`, `Win+V` (with `0xE8`
    /// Start-suppression when Win was forwarded), `Ctrl+Shift+Esc`, `Alt+Tab`/`Alt+Shift+Tab`
    /// session navigation, and emergency `Ctrl+Alt+Shift+Esc` fallback.
    #[allow(clippy::too_many_arguments)]
    pub fn on_ll_key_event_routed(
        &mut self,
        vk: u16,
        transition: KeyTransition,
        flags: u32,
        dw_extra_info: usize,
        phys: PhysicalKeySnapshot,
        mods: RouterModifiers,
        fg_elevated: bool,
        router_mask: u32,
    ) -> WinHookDecision {
        self.on_ll_key_event_routed_at(
            vk,
            transition,
            flags,
            dw_extra_info,
            phys,
            mods,
            fg_elevated,
            router_mask,
            monotonic_hook_tick_ms(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_ll_key_event_routed_at(
        &mut self,
        vk: u16,
        transition: KeyTransition,
        flags: u32,
        dw_extra_info: usize,
        phys: PhysicalKeySnapshot,
        mods: RouterModifiers,
        _fg_elevated: bool,
        router_mask: u32,
        now_ms: u64,
    ) -> WinHookDecision {
        let is_win = vk == VK_LWIN.0 || vk == VK_RWIN.0;
        let is_injected = (flags & (LLKHF_INJECTED_FLAG | LLKHF_LOWER_IL_INJECTED_FLAG)) != 0;

        // Always pass our own tagged SendInput events (chord forwards, 0xE8 masks, Escape
        // dismissal, modifier release), dummy mask keys, and injected non-Win keys.
        if vk == VK_DUMMY_MASK
            || dw_extra_info == TESTBAR_INJECTED_EXTRA_INFO
            || (is_injected && !is_win)
        {
            return WinHookDecision::PASS;
        }

        self.update_tracked_modifiers(vk, transition, now_ms);
        self.reconcile_tracked_modifiers_on_key(vk, transition, flags, mods, now_ms);

        let alt_down =
            (flags & LLKHF_ALTDOWN_FLAG) != 0 || mods.alt || self.lalt_down || self.ralt_down;
        let ctrl_down = mods.ctrl || self.lctrl_down || self.rctrl_down;
        let shift_down = mods.shift || self.lshift_down || self.rshift_down;
        let any_non_win_mod = phys.modifier_down || ctrl_down || shift_down || alt_down;

        // Emergency recovery Ctrl+Alt+Shift+Esc is ALWAYS active in WH_KEYBOARD_LL regardless of
        // router_mask or foreground elevation, acting as a redundant backup to RegisterHotKey (AD-2/AD-11).
        if vk == VK_ESCAPE.0
            && transition == KeyTransition::Down
            && ctrl_down
            && shift_down
            && alt_down
            && !self.is_any_win_down()
        {
            self.alttab_session_active = false;
            self.ctrl_shift_esc_held = false;
            self.swallowed_chord_vk = None;
            return WinHookDecision {
                swallow: true,
                action: WinKeyAction::EmergencyRestore,
                ..WinHookDecision::PASS
            };
        }

        // Release matching swallowed Ctrl+Shift+Esc key-up cleanly
        if vk == VK_ESCAPE.0 && transition == KeyTransition::Up && self.ctrl_shift_esc_held {
            self.ctrl_shift_esc_held = false;
            return WinHookDecision::SWALLOW;
        }

        // Active Alt+Tab switcher session routing (`Tab`, `Shift+Tab`, arrows, `Esc`, `Alt UP`)
        if self.alttab_session_active {
            if is_alt_vk(vk) && transition == KeyTransition::Up {
                self.alttab_session_active = false;
                // Strictly swallow physical Alt UP and inject atomic [0xE8 DOWN, 0xE8 UP, Alt UP]
                // so 0xE8 always arrives BEFORE Alt UP and never triggers app menu mnemonics (AGENTS.md).
                return WinHookDecision {
                    swallow: true,
                    masked_keyup_vk: Some(vk),
                    action: WinKeyAction::AltTabCommit,
                    ..WinHookDecision::PASS
                };
            }
            // Safety valve: if Alt is no longer physically held (e.g. UAC / Secure Desktop ate Alt UP),
            // auto-cancel the session so Alt+Tab never stalls open.
            if !alt_down && !is_alt_vk(vk) && !is_shift_vk(vk) {
                self.alttab_session_active = false;
                return WinHookDecision {
                    swallow: false,
                    action: WinKeyAction::AltTabCancel,
                    ..WinHookDecision::PASS
                };
            }
            if transition == KeyTransition::Down {
                if vk == VK_TAB.0 {
                    return WinHookDecision {
                        swallow: true,
                        action: WinKeyAction::AltTabStep {
                            reverse: shift_down,
                        },
                        ..WinHookDecision::PASS
                    };
                }
                if vk == VK_ESCAPE.0 {
                    self.alttab_session_active = false;
                    return WinHookDecision {
                        swallow: true,
                        suppress_start_mask: true,
                        action: WinKeyAction::AltTabCancel,
                        ..WinHookDecision::PASS
                    };
                }
                let nav = match vk {
                    x if x == VK_LEFT.0 => Some(AltTabDirection::Left),
                    x if x == VK_RIGHT.0 => Some(AltTabDirection::Right),
                    x if x == VK_UP.0 => Some(AltTabDirection::Up),
                    x if x == VK_DOWN.0 => Some(AltTabDirection::Down),
                    _ => None,
                };
                if let Some(dir) = nav {
                    return WinHookDecision {
                        swallow: true,
                        action: WinKeyAction::AltTabNavigate(dir),
                        ..WinHookDecision::PASS
                    };
                }
            }
            // Swallow Tab/Arrow key-ups while Alt+Tab session owns navigation
            if transition == KeyTransition::Up
                && (vk == VK_TAB.0
                    || vk == VK_LEFT.0
                    || vk == VK_RIGHT.0
                    || vk == VK_UP.0
                    || vk == VK_DOWN.0)
            {
                return WinHookDecision::SWALLOW;
            }
        }

        // Non-Win centralized chords when Win is NOT held (UIPI naturally shields genuinely
        // elevated windows from Medium-IL hooks, so no stale FG_IS_ELEVATED bypass here):
        if !self.is_any_win_down() && !is_win {
            // Ctrl+Shift+Esc -> Obsidian Task Manager (never shadows Ctrl+Alt+Shift+Esc because !alt_down)
            if (router_mask & HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC) != 0
                && vk == VK_ESCAPE.0
                && transition == KeyTransition::Down
                && ctrl_down
                && shift_down
                && !alt_down
            {
                if self.ctrl_shift_esc_held {
                    return WinHookDecision::SWALLOW;
                }
                self.ctrl_shift_esc_held = true;
                return WinHookDecision {
                    swallow: true,
                    action: WinKeyAction::ToggleTaskManager,
                    ..WinHookDecision::PASS
                };
            }

            // Alt+Tab / Alt+Shift+Tab -> PrismBar Window Switcher (excludes Ctrl+Alt+Tab)
            if (router_mask & HOTKEY_MASK_ALTTAB) != 0
                && vk == VK_TAB.0
                && transition == KeyTransition::Down
                && alt_down
                && !ctrl_down
            {
                self.alttab_session_active = true;
                return WinHookDecision {
                    swallow: true,
                    suppress_start_mask: true,
                    action: WinKeyAction::AltTabStep {
                        reverse: shift_down,
                    },
                    ..WinHookDecision::PASS
                };
            }
        }

        if is_win {
            match transition {
                KeyTransition::Down => {
                    if self.is_any_win_down() && self.win_forwarded {
                        self.reconcile_physical_win_keys(phys.lwin_down, phys.rwin_down);
                    }

                    // If no Win-based chord (Start/Win+X/Win+E/Win+V) is enabled at all, pass Win natively.
                    if !self.is_any_win_down() && (router_mask & HOTKEY_MASK_ANY_WIN_CHORD) == 0 {
                        return WinHookDecision::PASS;
                    }

                    let mut was_this_down = self.is_win_key_down(vk);
                    // Recover cleanly if a previous Win UP was dropped by UAC/Secure Desktop/UIPI
                    // while Win was swallowed (not forwarded): a fresh press after >1.5s cannot be
                    // an OS keyboard auto-repeat (Windows max repeat delay is 1000ms).
                    if was_this_down
                        && !self.win_forwarded
                        && self.last_win_down_ms != 0
                        && now_ms.saturating_sub(self.last_win_down_ms) > WIN_STALE_HOLD_MS
                    {
                        was_this_down = false;
                        self.lwin_down = false;
                        self.rwin_down = false;
                        self.combo_used = false;
                        self.suppress_start_on_win_up = false;
                        self.swallowed_chord_vk = None;
                    }
                    let other_down = if vk == VK_LWIN.0 {
                        self.rwin_down
                    } else {
                        self.lwin_down
                    };
                    if vk == VK_LWIN.0 {
                        self.lwin_down = true;
                    } else {
                        self.rwin_down = true;
                    }
                    self.last_win_down_ms = now_ms;

                    if was_this_down {
                        if alt_down {
                            self.combo_used = true;
                        }
                        return WinHookDecision {
                            swallow: !self.win_forwarded,
                            ..WinHookDecision::PASS
                        };
                    }

                    if other_down {
                        self.combo_used = true;
                        if self.win_forwarded {
                            self.suppress_start_on_win_up = true;
                        }
                        return WinHookDecision {
                            swallow: !self.win_forwarded,
                            ..WinHookDecision::PASS
                        };
                    }

                    if any_non_win_mod {
                        self.combo_used = true;
                        self.win_forwarded = false;
                        self.suppress_start_on_win_up = false;
                        return WinHookDecision::SWALLOW;
                    }

                    // Fresh lone Win press from idle: SWALLOW completely so win32k never arms Start!
                    self.combo_used = false;
                    self.win_forwarded = false;
                    self.suppress_start_on_win_up = false;
                    self.swallowed_chord_vk = None;
                    WinHookDecision::SWALLOW
                }
                KeyTransition::Up => {
                    let was_this_down = self.is_win_key_down(vk);
                    let other_down = if vk == VK_LWIN.0 {
                        self.rwin_down
                    } else {
                        self.lwin_down
                    };
                    if vk == VK_LWIN.0 {
                        self.lwin_down = false;
                    } else {
                        self.rwin_down = false;
                    }

                    if !was_this_down {
                        if !other_down {
                            self.last_win_down_ms = 0;
                            self.combo_used = false;
                            self.win_forwarded = false;
                            self.suppress_start_on_win_up = false;
                            self.swallowed_chord_vk = None;
                            // Orphan Win UP (e.g. Win DOWN happened over an elevated window or
                            // during a brief focus/hook transition before focus returned): swallow
                            // raw Win UP and emit atomic `[0xE8 DOWN, 0xE8 UP, vk UP]` so win32k
                            // cleanly releases Win WITHOUT popping native Windows Start!
                            if (router_mask & HOTKEY_MASK_START_WIN) != 0 && !any_non_win_mod {
                                return WinHookDecision {
                                    swallow: true,
                                    masked_keyup_vk: Some(vk),
                                    ..WinHookDecision::PASS
                                };
                            }
                        } else if self.win_forwarded {
                            self.suppress_start_on_win_up = true;
                        }
                        return WinHookDecision::PASS;
                    }

                    if other_down {
                        self.combo_used = true;
                        if self.win_forwarded {
                            self.suppress_start_on_win_up = true;
                        }
                        return WinHookDecision {
                            swallow: !self.win_forwarded,
                            ..WinHookDecision::PASS
                        };
                    }

                    let was_forwarded = self.win_forwarded;
                    let was_combo = self.combo_used || alt_down;
                    let suppress_mask = self.suppress_start_on_win_up;
                    self.last_win_down_ms = 0;
                    self.win_forwarded = false;
                    self.combo_used = false;
                    self.suppress_start_on_win_up = false;
                    self.swallowed_chord_vk = None;

                    if was_forwarded {
                        // win32k saw Win DOWN for an earlier chord: if a chained consumed Win+E / Win+V /
                        // Win+X or dual-Win release requires Start suppression, atomically inject
                        // `[0xE8 DOWN, 0xE8 UP, vk UP]` and swallow physical Win UP (`AGENTS.md`).
                        if suppress_mask {
                            WinHookDecision {
                                swallow: true,
                                masked_keyup_vk: Some(vk),
                                ..WinHookDecision::PASS
                            }
                        } else {
                            WinHookDecision::PASS
                        }
                    } else if !was_combo {
                        if (router_mask & HOTKEY_MASK_START_WIN) != 0 {
                            WinHookDecision {
                                swallow: true,
                                action: WinKeyAction::ToggleStart,
                                ..WinHookDecision::PASS
                            }
                        } else {
                            // Lone Win tap while Win Start interception is disabled but another Win+*
                            // chord is active: replay a tagged native Win tap so Windows Start opens.
                            WinHookDecision {
                                swallow: true,
                                forward_native_win_tap_vk: Some(vk),
                                ..WinHookDecision::PASS
                            }
                        }
                    } else {
                        WinHookDecision::SWALLOW
                    }
                }
            }
        } else {
            if transition != KeyTransition::Down {
                if self.swallowed_chord_vk == Some(vk) {
                    self.swallowed_chord_vk = None;
                    return WinHookDecision::SWALLOW;
                }
                return WinHookDecision::PASS;
            }
            if !self.is_any_win_down() {
                return WinHookDecision::PASS;
            }

            // Reconcile stale forwarded Win key BEFORE evaluating Win+E / Win+V / Win+X so a
            // UAC-dropped physical Win UP can never hijack normal typing!
            if self.win_forwarded {
                self.reconcile_physical_win_keys(phys.lwin_down, phys.rwin_down);
                if !self.is_any_win_down() {
                    return WinHookDecision::PASS;
                }
            }

            // Consumed PrismBar 2.0 Win+E (Obsidian Explorer), Win+V (Clipboard HUD), and Win+X:
            // intercept even if an earlier chord in the same Win hold forwarded Win DOWN, using
            // 0xE8 Start suppression so native Start never leaks on Win UP (`AD-11` §3).
            if !any_non_win_mod {
                if vk == b'E' as u16 && (router_mask & HOTKEY_MASK_EXPLORER_WIN_E) != 0 {
                    let is_repeat = self.swallowed_chord_vk == Some(vk);
                    self.combo_used = true;
                    self.swallowed_chord_vk = Some(vk);
                    let need_mask = self.win_forwarded;
                    if need_mask {
                        self.suppress_start_on_win_up = true;
                    }
                    return WinHookDecision {
                        swallow: true,
                        suppress_start_mask: need_mask,
                        action: if is_repeat {
                            WinKeyAction::None
                        } else {
                            WinKeyAction::OpenExplorer
                        },
                        ..WinHookDecision::PASS
                    };
                }
                if vk == b'V' as u16 && (router_mask & HOTKEY_MASK_CLIPBOARD_WIN_V) != 0 {
                    let is_repeat = self.swallowed_chord_vk == Some(vk);
                    self.combo_used = true;
                    self.swallowed_chord_vk = Some(vk);
                    let need_mask = self.win_forwarded;
                    if need_mask {
                        self.suppress_start_on_win_up = true;
                    }
                    return WinHookDecision {
                        swallow: true,
                        suppress_start_mask: need_mask,
                        action: if is_repeat {
                            WinKeyAction::None
                        } else {
                            WinKeyAction::ToggleClipboard
                        },
                        ..WinHookDecision::PASS
                    };
                }
                if vk == b'X' as u16 && (router_mask & HOTKEY_MASK_WIN_X) != 0 {
                    let is_repeat = self.swallowed_chord_vk == Some(vk);
                    self.combo_used = true;
                    self.swallowed_chord_vk = Some(vk);
                    let need_mask = self.win_forwarded;
                    if need_mask {
                        self.suppress_start_on_win_up = true;
                    }
                    return WinHookDecision {
                        swallow: true,
                        suppress_start_mask: need_mask,
                        action: if is_repeat {
                            WinKeyAction::None
                        } else {
                            WinKeyAction::OpenWinXMenu
                        },
                        ..WinHookDecision::PASS
                    };
                }
            }

            if self.win_forwarded {
                self.combo_used = true;
                return WinHookDecision::PASS;
            }

            if is_bare_modifier_vk(vk) {
                self.combo_used = true;
                return WinHookDecision::PASS;
            }

            let active_win_vk = if self.lwin_down { VK_LWIN.0 } else { VK_RWIN.0 };

            // Pure Win+L (no Ctrl/Shift/Alt): Windows ignores injected Win+L, so invoke LockWorkStation() off-hook.
            if vk == b'L' as u16 && !any_non_win_mod {
                self.lwin_down = false;
                self.rwin_down = false;
                self.last_win_down_ms = 0;
                self.win_forwarded = false;
                self.combo_used = false;
                self.suppress_start_on_win_up = false;
                self.swallowed_chord_vk = None;
                return WinHookDecision {
                    swallow: true,
                    action: WinKeyAction::LockWorkstation,
                    ..WinHookDecision::PASS
                };
            }

            // All other chords (Win+R, Win+D, Win+Shift+S, Win+Tab, Win+Arrows, Win+Space, or disabled Win+E/V/X):
            // atomically inject [win_vk DOWN, key DOWN] and swallow physical key DOWN!
            self.win_forwarded = true;
            self.combo_used = true;
            WinHookDecision {
                swallow: true,
                forward_win_chord_vk: Some(active_win_vk),
                ..WinHookDecision::PASS
            }
        }
    }

    /// Simplified pure transition helper (uses tracked Win keys as physical state, `dw_extra_info = 0`, `fg_elevated = false`).
    pub fn on_key_event(&mut self, vk: u16, transition: KeyTransition, flags: u32) -> WinKeyAction {
        let phys = PhysicalKeySnapshot {
            lwin_down: self.lwin_down,
            rwin_down: self.rwin_down,
            modifier_down: false,
        };
        self.on_ll_key_event(vk, transition, flags, 0, phys, false)
            .action
    }
}

/// Builds a tagged `[0xE8 DOWN, 0xE8 UP]` `SendInput` batch to suppress native Windows Start or
/// an active window's Alt menu bar on modifier release (`AD-11` §3).
pub fn build_dummy_mask_inputs() -> [INPUT; 2] {
    [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(VK_DUMMY_MASK),
                    dwExtraInfo: TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(VK_DUMMY_MASK),
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
    ]
}

fn send_dummy_mask_tap() {
    let inputs = build_dummy_mask_inputs();
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Builds an atomic 3-event `[0xE8 DOWN, 0xE8 UP, vk UP]` `SendInput` batch tagged
/// `TESTBAR_INJECTED_EXTRA_INFO`, guaranteeing `0xE8` strictly precedes `vk UP` when
/// swallowing physical `Alt UP` or `Win UP` via `LRESULT(1)` (`AGENTS.md`, `AD-11` §3).
pub fn build_masked_keyup_inputs(vk: u16, extended: bool) -> [INPUT; 3] {
    let mask = build_dummy_mask_inputs();
    let mut flags = KEYEVENTF_KEYUP;
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let scan = if vk == VK_LWIN.0 {
        0x5B
    } else if vk == VK_RWIN.0 {
        0x5C
    } else {
        0
    };
    [
        mask[0],
        mask[1],
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: flags,
                    dwExtraInfo: TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
    ]
}

fn send_masked_keyup(vk: u16, extended: bool) {
    let inputs = build_masked_keyup_inputs(vk, extended);
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Builds a tagged `[win_vk DOWN, win_vk UP]` tap so native Windows Start opens when the
/// user disables PrismBar Start interception while keeping other `Win+*` chords enabled.
pub fn build_native_win_tap_inputs(win_vk: u16) -> [INPUT; 2] {
    let scan = if win_vk == VK_LWIN.0 { 0x5B } else { 0x5C };
    [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(win_vk),
                    wScan: scan,
                    dwFlags: KEYEVENTF_EXTENDEDKEY,
                    dwExtraInfo: TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(win_vk),
                    wScan: scan,
                    dwFlags: KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY,
                    dwExtraInfo: TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
    ]
}

fn send_native_win_tap(win_vk: u16) {
    let inputs = build_native_win_tap_inputs(win_vk);
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Builds a tagged `SendInput` `KEYEVENTF_KEYUP` batch releasing every modifier key marked in
/// `latched_mask` (`LATCHED_MOD_*`), prefixed with `[0xE8 DOWN, 0xE8 UP]` whenever a Win key is
/// included so releasing Win never pops native Start (`AD-2`, `AD-11` §3).
pub fn build_modifier_release_inputs(latched_mask: u8) -> Vec<INPUT> {
    if latched_mask == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(10);
    if (latched_mask & (LATCHED_MOD_LWIN | LATCHED_MOD_RWIN)) != 0 {
        out.extend_from_slice(&build_dummy_mask_inputs());
    }
    let specs: [(u8, VIRTUAL_KEY, bool); 8] = [
        (LATCHED_MOD_LWIN, VK_LWIN, true),
        (LATCHED_MOD_RWIN, VK_RWIN, true),
        (LATCHED_MOD_LALT, VK_LMENU, false),
        (LATCHED_MOD_RALT, VK_RMENU, true),
        (LATCHED_MOD_LCTRL, VK_LCONTROL, false),
        (LATCHED_MOD_RCTRL, VK_RCONTROL, true),
        (LATCHED_MOD_LSHIFT, VK_LSHIFT, false),
        (LATCHED_MOD_RSHIFT, VK_RSHIFT, false),
    ];
    for (bit, vk, extended) in specs {
        if (latched_mask & bit) != 0 {
            let mut flags = KEYEVENTF_KEYUP;
            if extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            out.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: vk,
                        dwFlags: flags,
                        dwExtraInfo: TESTBAR_INJECTED_EXTRA_INFO,
                        ..Default::default()
                    },
                },
            });
        }
    }
    out
}

/// Synthesizes clean tagged `KEYUP` releases for any modifiers latched during hook interception
/// (must be called AFTER unhooking `WH_KEYBOARD_LL` on process exit or `Ctrl+Alt+Shift+Esc`).
pub fn release_latched_modifiers() {
    ALTTAB_SESSION_ACTIVE.store(false, Ordering::Release);
    ALTTAB_HELPER_OWNS_SESSION.store(false, Ordering::Release);
    let mask = LATCHED_MODIFIERS_MASK.swap(0, Ordering::AcqRel);
    let inputs = build_modifier_release_inputs(mask);
    if !inputs.is_empty() {
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEnqueueResult {
    Sent,
    DroppedFull,
    Disconnected,
}

#[derive(Clone)]
pub struct HookEventSender {
    tx: mpsc::SyncSender<ShellHookEvent>,
    dropped_count: Arc<AtomicU64>,
}

impl HookEventSender {
    /// Non-blocking enqueue safe for `WH_KEYBOARD_LL` and `WH_MOUSE_LL` callbacks.
    pub fn try_send(&self, event: ShellHookEvent) -> HookEnqueueResult {
        match self.tx.try_send(event) {
            Ok(()) => HookEnqueueResult::Sent,
            Err(mpsc::TrySendError::Full(_)) => {
                self.dropped_count.fetch_add(1, Ordering::Relaxed);
                HookEnqueueResult::DroppedFull
            }
            Err(mpsc::TrySendError::Disconnected(_)) => HookEnqueueResult::Disconnected,
        }
    }

    /// Blocking send reserved strictly for post-unhook critical delivery (e.g. `EmergencyRestore`).
    pub fn send_blocking(&self, event: ShellHookEvent) -> Result<(), ShellHookEvent> {
        self.tx.send(event).map_err(|e| e.0)
    }

    pub fn dropped_count(&self) -> u64 {
        self.dropped_count.load(Ordering::Relaxed)
    }
}

/// Bounded hook event channel (`capacity = 64`) decoupling low-level Win32 hook callbacks
/// from coordinator/IPC dispatch on a dedicated worker thread (AD-3).
pub struct HookEventChannel {
    sender: HookEventSender,
    receiver: mpsc::Receiver<ShellHookEvent>,
}

impl Default for HookEventChannel {
    fn default() -> Self {
        Self::new()
    }
}

impl HookEventChannel {
    pub fn new() -> Self {
        Self::with_capacity(HOOK_EVENT_CHANNEL_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let clamped_capacity = capacity.max(1);
        let (tx, receiver) = mpsc::sync_channel(clamped_capacity);
        let dropped_count = Arc::new(AtomicU64::new(0));
        Self {
            sender: HookEventSender { tx, dropped_count },
            receiver,
        }
    }

    pub fn sender(&self) -> HookEventSender {
        self.sender.clone()
    }

    pub fn dropped_count(&self) -> u64 {
        self.sender.dropped_count()
    }

    pub fn into_parts(self) -> (HookEventSender, mpsc::Receiver<ShellHookEvent>) {
        (self.sender, self.receiver)
    }

    /// Spawns a dedicated worker thread that drains events into `on_event`.
    /// Panics inside `on_event` are caught so the worker continues draining subsequent events
    /// and exits cleanly once all `HookEventSender` handles drop.
    pub fn spawn_worker<F>(self, on_event: F) -> (HookEventSender, std::thread::JoinHandle<()>)
    where
        F: Fn(ShellHookEvent) + Send + 'static,
    {
        let (sender, receiver) = self.into_parts();
        let handle = std::thread::spawn(move || {
            while let Ok(event) = receiver.recv() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    on_event(event);
                }));
            }
        });
        (sender, handle)
    }
}

thread_local! {
    static HOOK_WIN_KEY_STATE: Cell<WinKeyStateMachine> = const { Cell::new(WinKeyStateMachine::new()) };
    static HOOK_WIN_RESET_GEN: Cell<u64> = const { Cell::new(0) };
    static HOOK_OSD_KEY_STATE: Cell<OsdKeyObserverState> = const { Cell::new(OsdKeyObserverState::new()) };
    static HOOK_EVENT_SENDER: RefCell<Option<HookEventSender>> = const { RefCell::new(None) };
}

struct HookThreadGuard;

impl Drop for HookThreadGuard {
    fn drop(&mut self) {
        let _ = HOOK_EVENT_SENDER.try_with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut() {
                let _ = guard.take();
            }
        });
        let _ = HOOK_WIN_KEY_STATE.try_with(|state| state.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|state| state.set(OsdKeyObserverState::new()));
        HOOK_THREAD_ID.store(0, Ordering::SeqCst);
        HOOK_THREAD_ACTIVE.store(false, Ordering::SeqCst);
        crate::native_input::HOOK_THREAD_ACTIVE.store(false, Ordering::Release);
    }
}

struct MouseHookThreadGuard;

impl Drop for MouseHookThreadGuard {
    fn drop(&mut self) {
        let _ = HOOK_EVENT_SENDER.try_with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut() {
                let _ = guard.take();
            }
        });
        MOUSE_HOOK_THREAD_ID.store(0, Ordering::SeqCst);
        MOUSE_HOOK_THREAD_ACTIVE.store(false, Ordering::SeqCst);
    }
}

struct WinEventThreadGuard;

impl Drop for WinEventThreadGuard {
    fn drop(&mut self) {
        let _ = HOOK_EVENT_SENDER.try_with(|slot| {
            if let Ok(mut guard) = slot.try_borrow_mut() {
                let _ = guard.take();
            }
        });
        WINEVENT_THREAD_ID.store(0, Ordering::SeqCst);
        WINEVENT_THREAD_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// Pure cooldown gate for keyboard hook self-healing (`KB_REHOOK_COOLDOWN_MS`).
pub(crate) fn should_reinstall_keyboard_hook(last_ms: u64, now_ms: u64) -> bool {
    last_ms == 0 || now_ms < last_ms || (now_ms - last_ms) >= KB_REHOOK_COOLDOWN_MS
}

/// Requests a non-blocking re-install of `WH_KEYBOARD_LL` on the dedicated keyboard hook thread
/// (rate-limited to at most once per `KB_REHOOK_COOLDOWN_MS`) to auto-heal if Windows silently
/// dropped the hook during a fullscreen game mode switch or CPU stall.
pub(crate) fn request_reinstall_keyboard_hook(now_ms: u64) -> bool {
    let tid = HOOK_THREAD_ID.load(Ordering::SeqCst);
    if tid == 0 {
        return false;
    }
    let prev = LAST_KB_REHOOK_MS.load(Ordering::Acquire);
    if !should_reinstall_keyboard_hook(prev, now_ms) {
        return false;
    }
    if LAST_KB_REHOOK_MS
        .compare_exchange(prev, now_ms.max(1), Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return false;
    }
    unsafe { PostThreadMessageW(tid, WM_APP_REINSTALL_KB_HOOK, WPARAM(0), LPARAM(0)).is_ok() }
}

/// Returns `true` when the active input desktop is the Winlogon / lock / UAC secure desktop
/// (queried via `OpenInputDesktop` + `UOI_NAME`, which fails with `ERROR_ACCESS_DENIED` or
/// reports a non-`Default` desktop name on `Win+L`) or when `LockApp.exe` / `LogonUI.exe` is active.
pub(crate) fn is_foreground_lock_screen() -> bool {
    use windows::Win32::System::StationsAndDesktops::{
        CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, DESKTOP_ACCESS_FLAGS,
        DESKTOP_CONTROL_FLAGS, UOI_NAME,
    };
    const DESKTOP_READOBJECTS_ACCESS: u32 = 0x0001;
    unsafe {
        match OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(DESKTOP_READOBJECTS_ACCESS),
        ) {
            Err(_) => return true,
            Ok(hdesk) => {
                let mut name_buf = [0u16; 64];
                let mut needed = 0u32;
                let got_name = GetUserObjectInformationW(
                    HANDLE(hdesk.0),
                    UOI_NAME,
                    Some(name_buf.as_mut_ptr() as *mut _),
                    (name_buf.len() * std::mem::size_of::<u16>()) as u32,
                    Some(&mut needed),
                )
                .is_ok();
                let _ = CloseDesktop(hdesk);
                if got_name {
                    let nul = name_buf
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(name_buf.len());
                    let desk_name = String::from_utf16_lossy(&name_buf[..nul]);
                    if !desk_name.eq_ignore_ascii_case("Default") {
                        return true;
                    }
                }
            }
        }
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Some(exe) = crate::windows_tracker::process_exe_path(pid) else {
            return false;
        };
        let low = exe.to_ascii_lowercase();
        low.ends_with("\\lockapp.exe") || low.ends_with("\\logonui.exe")
    }
}

/// Returns `true` when Windows 11's `Win+Space` language/input switcher popup is currently visible
/// or foreground so a `Win UP` across an IL or focus transition is never canceled by `0xE8` masking
/// (which would otherwise leave Windows' layout switcher stranded on screen stealing game focus).
pub(crate) fn is_input_switcher_visible() -> bool {
    unsafe {
        for class_name in [
            "Shell_InputSwitchTopLevelWindow",
            "Shell_InputSwitchDismissOverlay",
        ] {
            let cls = wide(class_name);
            if FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
                .ok()
                .filter(|h| !h.0.is_null())
                .is_some_and(|h| IsWindowVisible(h).as_bool())
            {
                return true;
            }
        }
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && IsWindow(fg).as_bool() {
            let mut cls_buf = [0u16; 64];
            let cls_len = GetClassNameW(fg, &mut cls_buf);
            if cls_len > 0 {
                let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
                if matches!(
                    cls.as_str(),
                    "Shell_InputSwitchTopLevelWindow" | "Shell_InputSwitchDismissOverlay"
                ) {
                    return true;
                }
            }
        }
        false
    }
}

const STALE_WIN_HOLD_REHOOK_MS: u64 = 2_500;

/// Pure guard deciding whether `WIN_KEY_HELD_ATOMIC` represents a live key hold or a stale flag
/// left behind because Windows silently unhooked `WH_KEYBOARD_LL` between `Win DOWN` and `Win UP`.
pub(crate) fn is_win_hold_genuinely_active(
    win_held_atomic: bool,
    held_since_ms: u64,
    now_ms: u64,
    phys_win_down: bool,
) -> bool {
    if !win_held_atomic {
        return false;
    }
    if phys_win_down {
        return true;
    }
    held_since_ms != 0 && now_ms.saturating_sub(held_since_ms) < STALE_WIN_HOLD_REHOOK_MS
}

/// Proactively reinstalls `WH_KEYBOARD_LL` on shell/display/fullscreen recovery transitions ONLY
/// when no Win hold or Alt+Tab session is actively in progress (never drops active key holds,
/// while automatically recovering if `WIN_KEY_HELD_ATOMIC` was orphaned by a dropped hook).
pub(crate) fn request_reinstall_keyboard_hook_if_idle(now_ms: u64) -> bool {
    if ALTTAB_SESSION_ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    if WIN_KEY_HELD_ATOMIC.load(Ordering::Acquire) {
        let held_since = WIN_KEY_HELD_SINCE_MS.load(Ordering::Acquire);
        let phys_down = is_vk_physically_down(VK_LWIN) || is_vk_physically_down(VK_RWIN);
        if is_win_hold_genuinely_active(true, held_since, monotonic_hook_tick_ms(), phys_down) {
            return false;
        }
        // Stale flag from a dropped Win UP: clear it so hook self-heal can proceed!
        WIN_KEY_HELD_ATOMIC.store(false, Ordering::Release);
        WIN_KEY_HELD_SINCE_MS.store(0, Ordering::Release);
    }
    request_reinstall_keyboard_hook(now_ms)
}

/// Posts `WM_QUIT` to the low-level keyboard hook thread, mouse hook thread, and separate WinEvent
/// watcher thread, waiting briefly (up to 150ms) so all OS hooks unhook cleanly before `app.exit(0)`.
pub(crate) fn stop_shell_hook_thread() {
    ALTTAB_SESSION_ACTIVE.store(false, Ordering::Release);
    ALTTAB_HELPER_OWNS_SESSION.store(false, Ordering::Release);
    let tid = HOOK_THREAD_ID.load(Ordering::SeqCst);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
    let mouse_tid = MOUSE_HOOK_THREAD_ID.load(Ordering::SeqCst);
    if mouse_tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(mouse_tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
    let winevent_tid = WINEVENT_THREAD_ID.load(Ordering::SeqCst);
    if winevent_tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(winevent_tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
    if tid != 0 || mouse_tid != 0 || winevent_tid != 0 {
        for _ in 0..15 {
            if !HOOK_THREAD_ACTIVE.load(Ordering::Acquire)
                && !MOUSE_HOOK_THREAD_ACTIVE.load(Ordering::Acquire)
                && !WINEVENT_THREAD_ACTIVE.load(Ordering::Acquire)
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    release_latched_modifiers();
}

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const EVENT_OBJECT_CREATE: u32 = 0x8000;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;
const WM_CANCELMODE: u32 = 0x001F;
const OBJID_WINDOW: i32 = 0;
const CHILDID_SELF: i32 = 0;

struct DesktopActivityNotifier {
    seq: AtomicU64,
    mu: Mutex<()>,
    cvar: Condvar,
}

static DESKTOP_ACTIVITY: OnceLock<DesktopActivityNotifier> = OnceLock::new();
static FULLSCREEN_ACTIVITY: OnceLock<DesktopActivityNotifier> = OnceLock::new();

fn desktop_activity_notifier() -> &'static DesktopActivityNotifier {
    DESKTOP_ACTIVITY.get_or_init(|| DesktopActivityNotifier {
        seq: AtomicU64::new(0),
        mu: Mutex::new(()),
        cvar: Condvar::new(),
    })
}

fn fullscreen_activity_notifier() -> &'static DesktopActivityNotifier {
    FULLSCREEN_ACTIVITY.get_or_init(|| DesktopActivityNotifier {
        seq: AtomicU64::new(0),
        mu: Mutex::new(()),
        cvar: Condvar::new(),
    })
}

fn signal_activity_notifier(n: &DesktopActivityNotifier) {
    n.seq.fetch_add(1, Ordering::Release);
    // `mu` is only ever held for ~10ns by the waiter's seq-check before SleepConditionVariableSRW;
    // up to 4 spin attempts guarantee zero missed wakeups while remaining strictly non-blocking.
    for _ in 0..4 {
        if let Ok(_guard) = n.mu.try_lock() {
            n.cvar.notify_all();
            return;
        }
        std::hint::spin_loop();
    }
    n.cvar.notify_all();
}

fn wait_activity_notifier_or_timeout(
    n: &DesktopActivityNotifier,
    last_seq: &mut u64,
    timeout: std::time::Duration,
) -> bool {
    let cur = n.seq.load(Ordering::Acquire);
    if cur != *last_seq {
        *last_seq = cur;
        return true;
    }
    if timeout.is_zero() {
        return false;
    }

    let deadline = std::time::Instant::now() + timeout;
    let mut guard = n.mu.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let cur = n.seq.load(Ordering::Acquire);
        if cur != *last_seq {
            *last_seq = cur;
            return true;
        }
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return false;
        }
        let (next_guard, wait_res) = n
            .cvar
            .wait_timeout(guard, remaining)
            .unwrap_or_else(|e| e.into_inner());
        guard = next_guard;
        let cur = n.seq.load(Ordering::Acquire);
        if cur != *last_seq {
            *last_seq = cur;
            return true;
        }
        if wait_res.timed_out() {
            return false;
        }
    }
}

/// Pure WinEvent filter deciding whether an OS shell event should wake the event-driven
/// desktop poller. Strictly filters `EVENT_OBJECT_CREATE/DESTROY/SHOW/HIDE` to top-level
/// `OBJID_WINDOW && CHILDID_SELF` events (rejecting caret/cursor/child-control noise).
pub(crate) fn is_desktop_activity_event(
    event: u32,
    id_object: i32,
    id_child: i32,
    is_child_hwnd: bool,
) -> bool {
    match event {
        EVENT_SYSTEM_FOREGROUND | EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND => true,
        EVENT_OBJECT_CREATE
        | EVENT_OBJECT_DESTROY
        | EVENT_OBJECT_SHOW
        | EVENT_OBJECT_HIDE => {
            id_object == OBJID_WINDOW && id_child == CHILDID_SELF && !is_child_hwnd
        }
        EVENT_OBJECT_UNCLOAKED => id_object == OBJID_WINDOW && id_child == CHILDID_SELF,
        _ => false,
    }
}

/// Pure WinEvent filter deciding whether an `EVENT_OBJECT_LOCATIONCHANGE` event belongs to a
/// top-level window (e.g. browser/video entering or exiting fullscreen) so the lightweight
/// fullscreen watcher wakes in ~16ms without waking heavy window-group/icon polling.
pub(crate) fn is_fullscreen_location_event(
    event: u32,
    id_object: i32,
    id_child: i32,
    is_child_hwnd: bool,
) -> bool {
    event == EVENT_OBJECT_LOCATIONCHANGE
        && id_object == OBJID_WINDOW
        && id_child == CHILDID_SELF
        && !is_child_hwnd
}

/// Non-blocking fullscreen activity signal safe for `WinEventProc` callbacks.
pub(crate) fn notify_fullscreen_activity() {
    signal_activity_notifier(fullscreen_activity_notifier());
}

/// Non-blocking desktop activity signal safe for `WinEventProc` callbacks:
/// atomically increments the sequence counter and wakes both the desktop poller and
/// the fast fullscreen watcher without ever sleeping or blocking on I/O.
pub(crate) fn notify_desktop_activity() {
    signal_activity_notifier(desktop_activity_notifier());
    signal_activity_notifier(fullscreen_activity_notifier());
}

/// Returns the current monotonic desktop activity sequence number.
pub fn current_desktop_activity_seq() -> u64 {
    desktop_activity_notifier().seq.load(Ordering::Acquire)
}

/// Returns the current monotonic fullscreen activity sequence number.
pub fn current_fullscreen_activity_seq() -> u64 {
    fullscreen_activity_notifier().seq.load(Ordering::Acquire)
}

/// Sleeps the caller until a relevant top-level desktop WinEvent (`FOREGROUND`, `MINIMIZE`,
/// `CREATE/DESTROY/SHOW/HIDE`, `UNCLOAKED`) increments the sequence counter past `*last_seq`,
/// or until `timeout` elapses.
///
/// Returns `true` if woken by an OS desktop event (updating `*last_seq`), or `false` on timeout.
pub fn wait_for_desktop_activity_or_timeout(
    last_seq: &mut u64,
    timeout: std::time::Duration,
) -> bool {
    wait_activity_notifier_or_timeout(desktop_activity_notifier(), last_seq, timeout)
}

/// Sleeps the caller until a top-level window location/size change or desktop event increments
/// the fullscreen activity counter past `*last_seq`, or until `timeout` elapses.
pub fn wait_for_fullscreen_activity_or_timeout(
    last_seq: &mut u64,
    timeout: std::time::Duration,
) -> bool {
    wait_activity_notifier_or_timeout(fullscreen_activity_notifier(), last_seq, timeout)
}

type WinEventProc = unsafe extern "system" fn(
    h_win_event_hook: isize,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    id_event_thread: u32,
    dwms_event_time: u32,
);

#[link(name = "user32")]
extern "system" {
    fn SetWinEventHook(
        event_min: u32,
        event_max: u32,
        hmod_win_event_proc: isize,
        pfn_win_event_proc: WinEventProc,
        id_process: u32,
        id_thread: u32,
        dw_flags: u32,
    ) -> isize;
    fn UnhookWinEvent(h_win_event_hook: isize) -> i32;
}

fn query_process_image_path_fast(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        if handle.is_invalid() {
            return None;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && len > 0 {
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        }
    }
}

fn is_hwnd_native_start_menu(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        query_process_image_path_fast(pid)
            .map(|p| is_native_start_menu_exe(&p))
            .unwrap_or(false)
    }
}

/// Builds a tagged `[VK_ESCAPE down, VK_ESCAPE up]` `SendInput` batch for dismissing
/// Immersive Windows 11 `StartMenuExperienceHost.exe` if stealing foreground focus alone
/// did not dismiss it.
pub(crate) fn build_tagged_escape_inputs() -> [INPUT; 2] {
    [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_ESCAPE,
                    dwExtraInfo: TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_ESCAPE,
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
    ]
}

/// Pure repair decision for `StartMenuExperienceHost.exe`'s persistent `CoreWindow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartMenuVisibilityAction {
    /// `WS_VISIBLE` is already set (`IsWindowVisible == true`) — Win11 DWM cloaking/uncloaking works normally.
    AlreadyHealthy,
    /// `WS_VISIBLE` was cleared while DWM-cloaked (`!visible && cloaked != 0`):
    /// restore `WS_VISIBLE` with `ShowWindowAsync(SW_SHOWNOACTIVATE)` without popping Start open.
    RestoreVisibleOnly,
    /// `WS_VISIBLE` was cleared and DWM is uncloaked (`!visible && cloaked == 0`):
    /// restore `WS_VISIBLE` with `ShowWindowAsync(SW_SHOWNOACTIVATE)` and immediately dismiss
    /// (`WM_CANCELMODE` + `dismiss_native_start_menu`) so Start does not remain open on screen.
    RestoreVisibleAndDismiss,
}

/// Pure testable decision helper determining whether `StartMenuExperienceHost.exe`'s
/// persistent `CoreWindow` needs `WS_VISIBLE` restored (and dismissed if uncloaked).
pub fn should_restore_start_menu_visibility(
    is_visible: bool,
    cloaked_flags: u32,
) -> StartMenuVisibilityAction {
    if is_visible {
        StartMenuVisibilityAction::AlreadyHealthy
    } else if cloaked_flags != 0 {
        StartMenuVisibilityAction::RestoreVisibleOnly
    } else {
        StartMenuVisibilityAction::RestoreVisibleAndDismiss
    }
}

/// Returns `true` strictly for the UWP `CoreWindow` class used by Windows 11 Start Menu,
/// excluding hidden Win32 helper classes (`IME`, `MSCTFIME UI`, etc.) inside the same process.
pub fn is_start_menu_core_window_class(class_name: &str) -> bool {
    class_name == "Windows.UI.Core.CoreWindow"
}

/// Returns `true` STRICTLY for `"startmenuexperiencehost.exe"` (case-insensitive) and `false`
/// for `"explorer.exe"`, `"shellexperiencehost.exe"`, `"searchhost.exe"`, and all other executables.
pub fn is_restartable_start_host_exe(exe_name: &str) -> bool {
    let trimmed = exe_name.trim().trim_end_matches('\0');
    if trimmed.is_empty() {
        return false;
    }
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    base.eq_ignore_ascii_case("startmenuexperiencehost.exe")
}

/// Terminates any wedged `StartMenuExperienceHost.exe` process (NEVER `explorer.exe`) so
/// Windows 11 automatically restarts a clean Start Menu host in `<150ms` on demand.
/// Non-blocking and lock-free; safe during clean exit, panic hooks, and watchdog recovery.
pub fn reset_native_start_menu_host() {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        if snap.is_invalid() || snap.0.is_null() {
            return;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if entry.th32ProcessID != 0 && is_restartable_start_host_exe(&exe_name) {
                    if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, entry.th32ProcessID) {
                        if !handle.is_invalid() && !handle.0.is_null() {
                            let _ = TerminateProcess(handle, 0);
                            let _ = CloseHandle(handle);
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
}

/// Ensures Windows 11's persistent `StartMenuExperienceHost.exe` `CoreWindow` retains `WS_VISIBLE`
/// so native Win+Start DWM uncloaking works cleanly after TestBar exits or recovers from a crash.
/// Lock-free and thread-free (`EnumWindows` + `ShowWindowAsync` + `PostMessageW`), safe for panic hooks.
pub fn ensure_native_start_menu_healthy() {
    unsafe {
        let mut repairs: Vec<(isize, StartMenuVisibilityAction)> = Vec::new();
        extern "system" fn collect_broken_start_windows(hwnd: HWND, lparam: LPARAM) -> BOOL {
            unsafe {
                let mut cls_buf = [0u16; 64];
                let cls_len = GetClassNameW(hwnd, &mut cls_buf);
                if cls_len <= 0 {
                    return BOOL(1);
                }
                let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
                if !is_start_menu_core_window_class(&cls) || !is_hwnd_native_start_menu(hwnd) {
                    return BOOL(1);
                }
                let is_visible = IsWindowVisible(hwnd).as_bool();
                if is_visible {
                    return BOOL(1);
                }
                // Default to cloaked=1 if DwmGetWindowAttribute fails so we restore WS_VISIBLE
                // silently without unnecessarily shifting focus.
                let mut cloaked: u32 = 1;
                let mut queried: u32 = 0;
                if DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED,
                    &mut queried as *mut u32 as *mut c_void,
                    std::mem::size_of::<u32>() as u32,
                )
                .is_ok()
                {
                    cloaked = queried;
                }
                let action = should_restore_start_menu_visibility(is_visible, cloaked);
                if action != StartMenuVisibilityAction::AlreadyHealthy {
                    let out = &mut *(lparam.0 as *mut Vec<(isize, StartMenuVisibilityAction)>);
                    out.push((hwnd.0 as isize, action));
                }
            }
            BOOL(1)
        }

        let _ = EnumWindows(
            Some(collect_broken_start_windows),
            LPARAM(&mut repairs as *mut Vec<(isize, StartMenuVisibilityAction)> as isize),
        );

        for (hwnd_raw, action) in repairs {
            let hwnd = HWND(hwnd_raw as *mut _);
            match action {
                StartMenuVisibilityAction::AlreadyHealthy => {}
                StartMenuVisibilityAction::RestoreVisibleOnly => {
                    let _ = ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE);
                }
                StartMenuVisibilityAction::RestoreVisibleAndDismiss => {
                    let _ = ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE);
                    let _ = PostMessageW(hwnd, WM_CANCELMODE, WPARAM(0), LPARAM(0));
                    dismiss_native_start_menu(hwnd_raw, 0);
                }
            }
        }
    }
}

/// Dismisses Immersive Windows 11 `StartMenuExperienceHost.exe` cleanly (100% AD-2 compliant).
/// Never call `ShowWindowAsync(SW_HIDE)` on `StartMenuExperienceHost.exe` — `SW_HIDE` clears
/// `WS_VISIBLE` on its persistent `CoreWindow` and breaks Win11 DWM uncloaking even after TestBar exits;
/// Start auto-dismisses immediately the moment foreground focus moves away from it.
/// 1. Moves foreground focus to `fallback_focus_hwnd` (if valid, visible, non-iconic, and not
///    itself `StartMenuExperienceHost.exe`), otherwise falls back to `GetShellWindow()`.
/// 2. If `StartMenuExperienceHost.exe` is STILL foreground after focus transfer, sends a single
///    tagged `VK_ESCAPE` tap (`TESTBAR_INJECTED_EXTRA_INFO`) so Start dismisses immediately.
pub fn dismiss_native_start_menu(start_menu_hwnd: isize, fallback_focus_hwnd: isize) {
    unsafe {
        let valid_fallback = if fallback_focus_hwnd != 0 && fallback_focus_hwnd != start_menu_hwnd {
            let h = HWND(fallback_focus_hwnd as *mut _);
            if IsWindow(h).as_bool()
                && IsWindowVisible(h).as_bool()
                && !IsIconic(h).as_bool()
                && !is_hwnd_native_start_menu(h)
            {
                Some(fallback_focus_hwnd)
            } else {
                None
            }
        } else {
            None
        };

        let target = valid_fallback.or_else(|| {
            let shell = GetShellWindow();
            if !shell.0.is_null() && shell.0 as isize != start_menu_hwnd {
                Some(shell.0 as isize)
            } else {
                None
            }
        });

        if let Some(target_hwnd) = target {
            force_focus_window(target_hwnd);
        }

        let fg = GetForegroundWindow();
        // Send Escape ONLY when Windows Start is STILL the actual foreground window.
        // Never send Escape after foreground has moved to PrismBar Start or another app,
        // even if StartMenuExperienceHost is still mid-cloak animation.
        let start_still_foreground = !fg.0.is_null()
            && ((start_menu_hwnd != 0 && fg.0 as isize == start_menu_hwnd)
                || is_hwnd_native_start_menu(fg));
        if start_still_foreground {
            let esc = build_tagged_escape_inputs();
            let _ = SendInput(&esc, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

unsafe extern "system" fn win_event_desktop_activity_proc(
    _h_win_event_hook: isize,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if hwnd.0.is_null() {
        return;
    }
    // Fast reject before touching Win32 GetWindowLongPtrW for non-window/child-element events.
    if matches!(
        event,
        EVENT_OBJECT_CREATE | EVENT_OBJECT_DESTROY | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE
    ) && (id_object != OBJID_WINDOW || id_child != CHILDID_SELF)
    {
        return;
    }
    let is_child_hwnd = matches!(
        event,
        EVENT_OBJECT_CREATE | EVENT_OBJECT_DESTROY | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE
    ) && ((GetWindowLongPtrW(hwnd, GWL_STYLE) as u32) & WS_CHILD.0) != 0;

    if is_desktop_activity_event(event, id_object, id_child, is_child_hwnd) {
        notify_desktop_activity();
    }
    if !is_child_hwnd && id_object == OBJID_WINDOW && id_child == CHILDID_SELF {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match event {
            EVENT_OBJECT_CREATE => {
                if is_hwnd_cabinet_explorer(hwnd) {
                    let hwnd_raw = hwnd.0 as isize;
                    if is_native_explorer_bypass_active() {
                        mark_native_explorer_hwnd_allowed(hwnd_raw);
                    } else {
                        maybe_emit_native_explorer_intercept(hwnd);
                    }
                } else {
                    maybe_emit_native_explorer_child_pid(hwnd);
                }
            }
            EVENT_OBJECT_DESTROY => {
                forget_native_explorer_hwnd(hwnd.0 as isize);
            }
            EVENT_OBJECT_SHOW => {
                maybe_emit_native_explorer_intercept(hwnd);
            }
            _ => {}
        }));
    }
}

/// Layer 2 pre-paint catcher ONLY for apps that hardcode `explorer.exe /select,"..."` directly
/// (such as T3 Code, VS Code, or terminal commands) bypassing `HKCU\Software\Classes\Folder`:
/// veils the newly spawned `CabinetWClass` to 0% alpha before its first frame paints, then hands
/// off to Obsidian Explorer via `IShellWindows` and closes the invisible native window.
unsafe fn maybe_emit_native_explorer_intercept(hwnd: HWND) {
    if is_restore_in_progress()
        || (hotkey_router_mask() & HOTKEY_MASK_EXPLORER_WIN_E) == 0
        || !is_hwnd_cabinet_explorer(hwnd)
    {
        return;
    }
    let hwnd_raw = hwnd.0 as isize;
    if hwnd_raw == 0 || is_native_explorer_hwnd_allowed(hwnd_raw) {
        return;
    }
    if is_native_explorer_bypass_active() {
        mark_native_explorer_hwnd_allowed(hwnd_raw);
        return;
    }
    // Veil immediately before DWM composites a frame (Control Panel / multi-tab / error paths
    // unveil cleanly via `mark_native_explorer_hwnd_allowed` / `UnveilGuard`).
    veil_native_explorer_hwnd(hwnd_raw);

    let now_ms = now_unix_epoch_ms();
    if is_intercept_emit_debounced(hwnd_raw, now_ms) {
        return;
    }
    record_intercept_emit_sent(hwnd_raw, now_ms);
    let _ = HOOK_EVENT_SENDER.try_with(|slot| {
        if let Some(ref tx) = *slot.borrow() {
            let _ = tx.try_send(ShellHookEvent::NativeExplorerOpened(hwnd_raw));
        }
    });
}

/// Reconciles any visible non-allowed `CabinetWClass` window (e.g. pooled hidden Explorer frame
/// revealed without `EVENT_OBJECT_CREATE`) so hardcoded `explorer.exe` launches are never missed.
unsafe fn reconcile_visible_native_explorer_windows() {
    if is_restore_in_progress() || (hotkey_router_mask() & HOTKEY_MASK_EXPLORER_WIN_E) == 0 {
        return;
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, _lparam: LPARAM) -> BOOL {
        if is_hwnd_cabinet_explorer(hwnd) && IsWindowVisible(hwnd).as_bool() {
            maybe_emit_native_explorer_intercept(hwnd);
        }
        BOOL(1)
    }
    let _ = EnumWindows(Some(enum_proc), LPARAM(0));
}

/// Out-of-context `EVENT_SYSTEM_FOREGROUND` + `EVENT_OBJECT_UNCLOAKED` suppressor guard
/// (100% AD-2 compliant — zero DLL injection, zero `ReadProcessMemory` on `explorer.exe`).
/// Always wakes the event-driven desktop activity notifier on relevant window transitions, and
/// whenever native Windows 11 Start (`StartMenuExperienceHost.exe` ONLY — never
/// `ShellExperienceHost.exe` / `ScreenClippingHost.exe`) uncloaks or takes foreground focus
/// while TestBar owns the taskbar, emits `ShellHookEvent::NativeStartSuppressed(hwnd)` so
/// `lib.rs` immediately steals focus back (auto-dismissing Immersive Start cleanly!).
unsafe extern "system" fn win_event_start_guard_proc(
    _h_win_event_hook: isize,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if hwnd.0.is_null() {
        return;
    }
    let relevant = match event {
        EVENT_SYSTEM_FOREGROUND => true,
        EVENT_OBJECT_UNCLOAKED => id_object == OBJID_WINDOW && id_child == CHILDID_SELF,
        _ => false,
    };
    if !relevant {
        return;
    }
    notify_desktop_activity();
    if event == EVENT_SYSTEM_FOREGROUND {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = refresh_foreground_elevated_state();
            crate::windows_tracker::record_window_mru(hwnd.0 as isize);
        }));
    }
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if matches!(event, EVENT_OBJECT_UNCLOAKED | EVENT_SYSTEM_FOREGROUND) {
            maybe_emit_native_explorer_intercept(hwnd);
        }
        if !NATIVE_HIDDEN.load(Ordering::Acquire)
            || is_restore_in_progress()
            || (hotkey_router_mask() & HOTKEY_MASK_START_WIN) == 0
        {
            return;
        }
        if !is_hwnd_native_start_menu(hwnd) {
            return;
        }
        let _ = PostMessageW(hwnd, WM_CANCELMODE, WPARAM(0), LPARAM(0));
        let _ = HOOK_EVENT_SENDER.try_with(|slot| {
            if let Ok(guard) = slot.try_borrow() {
                if let Some(sender) = guard.as_ref() {
                    let _ = sender.try_send(ShellHookEvent::NativeStartSuppressed(hwnd.0 as isize));
                }
            }
        });
    }));
}

unsafe extern "system" fn win_event_fullscreen_location_proc(
    _h_win_event_hook: isize,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if hwnd.0.is_null() || id_object != OBJID_WINDOW || id_child != CHILDID_SELF {
        return;
    }
    let is_child_hwnd = ((GetWindowLongPtrW(hwnd, GWL_STYLE) as u32) & WS_CHILD.0) != 0;
    if is_fullscreen_location_event(event, id_object, id_child, is_child_hwnd) {
        notify_fullscreen_activity();
    }
}

/// Low-level keyboard & mouse hook thread (`THREAD_PRIORITY_HIGHEST`) strictly isolated from
/// `SetWinEventHook` floods so Windows' 300ms `LowLevelHooksTimeout` can NEVER silently unhook
/// `WH_KEYBOARD_LL` when Start/WebView2 opens. A dedicated companion `prismbar-win-events` thread
/// owns all `SetWinEventHook` callbacks (native Start suppressor, desktop activity, and instant
/// `EVENT_OBJECT_LOCATIONCHANGE` fullscreen tracking).
pub fn start_shell_hook_thread<F>(on_event: F)
where
    F: Fn(ShellHookEvent) + Send + 'static,
{
    if HOOK_THREAD_ACTIVE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    let (sender, _worker_handle) = HookEventChannel::new().spawn_worker(on_event);
    let winevent_sender = sender.clone();
    let mouse_sender = sender.clone();

    // Thread 2 (dedicated WinEvent loop): completely decoupled from WH_KEYBOARD_LL / WH_MOUSE_LL!
    if WINEVENT_THREAD_ACTIVE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        let _ = std::thread::Builder::new()
            .name("prismbar-win-events".to_string())
            .spawn(move || unsafe {
                let _guard = WinEventThreadGuard;
                WINEVENT_THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);
                let _ = HOOK_EVENT_SENDER.try_with(|slot| {
                    *slot.borrow_mut() = Some(winevent_sender);
                });
                seed_existing_native_explorer_hwnds();

                let fg_event_hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    0,
                    win_event_start_guard_proc,
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                let uncloak_event_hook = SetWinEventHook(
                    EVENT_OBJECT_UNCLOAKED,
                    EVENT_OBJECT_UNCLOAKED,
                    0,
                    win_event_start_guard_proc,
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                let minimize_event_hook = SetWinEventHook(
                    EVENT_SYSTEM_MINIMIZESTART,
                    EVENT_SYSTEM_MINIMIZEEND,
                    0,
                    win_event_desktop_activity_proc,
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                let object_window_event_hook = SetWinEventHook(
                    EVENT_OBJECT_CREATE,
                    EVENT_OBJECT_HIDE,
                    0,
                    win_event_desktop_activity_proc,
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                let location_event_hook = SetWinEventHook(
                    EVENT_OBJECT_LOCATIONCHANGE,
                    EVENT_OBJECT_LOCATIONCHANGE,
                    0,
                    win_event_fullscreen_location_proc,
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );

                if fg_event_hook != 0
                    || uncloak_event_hook != 0
                    || minimize_event_hook != 0
                    || object_window_event_hook != 0
                    || location_event_hook != 0
                {
                    let reconcile_timer =
                        SetTimer(HWND::default(), 0, NATIVE_EXPLORER_RECONCILE_TIMER_MS, None);
                    let mut msg = MSG::default();
                    loop {
                        let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
                        if ret.0 <= 0 {
                            break;
                        }
                        if msg.message == WM_TIMER
                            && reconcile_timer != 0
                            && msg.wParam.0 == reconcile_timer
                        {
                            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                reconcile_visible_native_explorer_windows();
                            }));
                            continue;
                        }
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    if reconcile_timer != 0 {
                        let _ = KillTimer(HWND::default(), reconcile_timer);
                    }
                }

                if location_event_hook != 0 {
                    let _ = UnhookWinEvent(location_event_hook);
                }
                if object_window_event_hook != 0 {
                    let _ = UnhookWinEvent(object_window_event_hook);
                }
                if minimize_event_hook != 0 {
                    let _ = UnhookWinEvent(minimize_event_hook);
                }
                if uncloak_event_hook != 0 {
                    let _ = UnhookWinEvent(uncloak_event_hook);
                }
                if fg_event_hook != 0 {
                    let _ = UnhookWinEvent(fg_event_hook);
                }
            });
    }

    // Thread 3 (dedicated WH_MOUSE_LL loop): completely decoupled from WH_KEYBOARD_LL so
    // high-polling-rate (1000-8000 Hz) gaming mice can never delay Win-key interception.
    if MOUSE_HOOK_THREAD_ACTIVE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        let _ = std::thread::Builder::new()
            .name("prismbar-ll-mouse".to_string())
            .spawn(move || unsafe {
                let _guard = MouseHookThreadGuard;
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                MOUSE_HOOK_THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);
                let _ = HOOK_EVENT_SENDER.try_with(|slot| {
                    *slot.borrow_mut() = Some(mouse_sender);
                });

                let mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), None, 0);
                if mouse_hook.is_ok() {
                    let mut msg = MSG::default();
                    loop {
                        let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
                        if ret.0 <= 0 {
                            break;
                        }
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                if let Ok(mh) = mouse_hook {
                    let _ = UnhookWindowsHookEx(mh);
                }
            });
    }

    // Thread 1 (dedicated high-priority WH_KEYBOARD_LL + Emergency Hotkey loop with self-heal re-hook)
    let _ = std::thread::Builder::new()
        .name("prismbar-ll-hooks".to_string())
        .spawn(move || unsafe {
            let _active_guard = HookThreadGuard;
            crate::native_input::HOOK_THREAD_ACTIVE.store(true, Ordering::Release);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            HOOK_THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);
            WIN_KEY_HELD_ATOMIC.store(false, Ordering::Release);
            WIN_KEY_HELD_SINCE_MS.store(0, Ordering::Release);
            WIN_COMBO_CLICK_FLAG.store(false, Ordering::Release);
            OSD_MOUSE_DOWN_TAINT_FLAG.store(false, Ordering::Release);
            ALTTAB_SESSION_ACTIVE.store(false, Ordering::Release);
            ALTTAB_HELPER_OWNS_SESSION.store(false, Ordering::Release);
            LATCHED_MODIFIERS_MASK.store(0, Ordering::Release);
            EMERGENCY_LL_TRIGGERED.store(false, Ordering::Release);
            let _ = HOOK_WIN_KEY_STATE.try_with(|state| state.set(WinKeyStateMachine::new()));
            let _ = HOOK_OSD_KEY_STATE.try_with(|state| state.set(OsdKeyObserverState::new()));
            let _ = HOOK_EVENT_SENDER.try_with(|slot| {
                *slot.borrow_mut() = Some(sender);
            });

            let hotkey_ok = RegisterHotKey(
                HWND::default(),
                HOTKEY_EMERGENCY_ID,
                MOD_CONTROL | MOD_ALT | MOD_SHIFT,
                VK_ESCAPE.0 as u32,
            )
            .is_ok();

            let mut hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0);

            if !hotkey_ok && hook.is_err() {
                let mouse_tid = MOUSE_HOOK_THREAD_ID.load(Ordering::SeqCst);
                if mouse_tid != 0 {
                    let _ = PostThreadMessageW(mouse_tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
                let winevent_tid = WINEVENT_THREAD_ID.load(Ordering::SeqCst);
                if winevent_tid != 0 {
                    let _ = PostThreadMessageW(winevent_tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
                return;
            }

            let mut msg = MSG::default();
            let mut emergency_triggered = false;
            loop {
                let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
                if ret.0 <= 0 {
                    break;
                }
                if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY_EMERGENCY_ID {
                    emergency_triggered = true;
                    break;
                }
                if msg.message == WM_APP_REINSTALL_KB_HOOK {
                    if let Ok(old_h) = hook {
                        let _ = UnhookWindowsHookEx(old_h);
                    }
                    WIN_KEY_HELD_ATOMIC.store(false, Ordering::Release);
                    WIN_KEY_HELD_SINCE_MS.store(0, Ordering::Release);
                    WIN_COMBO_CLICK_FLAG.store(false, Ordering::Release);
                    OSD_MOUSE_DOWN_TAINT_FLAG.store(false, Ordering::Release);
                    ALTTAB_SESSION_ACTIVE.store(false, Ordering::Release);
                    ALTTAB_HELPER_OWNS_SESSION.store(false, Ordering::Release);
                    LATCHED_MODIFIERS_MASK.store(0, Ordering::Release);
                    let _ = HOOK_WIN_KEY_STATE.try_with(|state| state.set(WinKeyStateMachine::new()));
                    let _ = HOOK_OSD_KEY_STATE.try_with(|state| state.set(OsdKeyObserverState::new()));
                    hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0);
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            // Unhook global hooks and hotkey BEFORE performing any modifier release or taskbar restoration.
            if let Ok(h) = hook {
                let _ = UnhookWindowsHookEx(h);
            }
            if hotkey_ok {
                let _ = UnregisterHotKey(HWND::default(), HOTKEY_EMERGENCY_ID);
            }
            if EMERGENCY_LL_TRIGGERED.swap(false, Ordering::AcqRel) {
                emergency_triggered = true;
            }

            let mouse_tid = MOUSE_HOOK_THREAD_ID.load(Ordering::SeqCst);
            if mouse_tid != 0 {
                let _ = PostThreadMessageW(mouse_tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            let winevent_tid = WINEVENT_THREAD_ID.load(Ordering::SeqCst);
            if winevent_tid != 0 {
                let _ = PostThreadMessageW(winevent_tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }

            let sender = HOOK_EVENT_SENDER
                .try_with(|slot| slot.try_borrow_mut().ok().and_then(|mut g| g.take()))
                .ok()
                .flatten();
            WIN_KEY_HELD_ATOMIC.store(false, Ordering::Release);
            WIN_KEY_HELD_SINCE_MS.store(0, Ordering::Release);
            WIN_COMBO_CLICK_FLAG.store(false, Ordering::Release);
            let _ = HOOK_WIN_KEY_STATE.try_with(|state| state.set(WinKeyStateMachine::new()));
            release_latched_modifiers();

            if emergency_triggered {
                if NATIVE_HIDDEN.load(Ordering::SeqCst) {
                    restore_native_taskbar_nonblocking();
                }
                if let Some(tx) = sender {
                    let _ = tx.send_blocking(ShellHookEvent::EmergencyRestore);
                }
            }
        });
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PhysicalKeySnapshot {
    pub lwin_down: bool,
    pub rwin_down: bool,
    pub modifier_down: bool,
}

fn is_vk_physically_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

fn query_router_modifiers(flags: u32) -> RouterModifiers {
    RouterModifiers {
        ctrl: is_vk_physically_down(VK_LCONTROL)
            || is_vk_physically_down(VK_RCONTROL)
            || is_vk_physically_down(VK_CONTROL),
        shift: is_vk_physically_down(VK_LSHIFT)
            || is_vk_physically_down(VK_RSHIFT)
            || is_vk_physically_down(VK_SHIFT),
        alt: (flags & LLKHF_ALTDOWN_FLAG) != 0
            || is_vk_physically_down(VK_LMENU)
            || is_vk_physically_down(VK_RMENU)
            || is_vk_physically_down(VK_MENU),
    }
}

fn query_physical_keys() -> PhysicalKeySnapshot {
    let mods = query_router_modifiers(0);
    PhysicalKeySnapshot {
        lwin_down: is_vk_physically_down(VK_LWIN),
        rwin_down: is_vk_physically_down(VK_RWIN),
        modifier_down: mods.any(),
    }
}

static LAST_GLOBAL_MOUSE_X: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static LAST_GLOBAL_MOUSE_Y: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static LAST_GLOBAL_MOUSE_MSG: AtomicU32 = AtomicU32::new(0);
static LAST_GLOBAL_MOUSE_TICK_MS: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn monotonic_tick_ms() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}

/// Returns the most recent physical mouse-down `(x, y, wm_msg, tick_ms)` observed by `WH_MOUSE_LL`
/// via lock-free atomics (zero IPC / zero allocations inside the low-level hook, `AD-3`).
pub fn last_global_mouse_down() -> (i32, i32, u32, u64) {
    let t = LAST_GLOBAL_MOUSE_TICK_MS.load(Ordering::Acquire);
    let x = LAST_GLOBAL_MOUSE_X.load(Ordering::Relaxed);
    let y = LAST_GLOBAL_MOUSE_Y.load(Ordering::Relaxed);
    let m = LAST_GLOBAL_MOUSE_MSG.load(Ordering::Relaxed);
    (x, y, m, t)
}

fn dispatch_ll_mouse_event(msg: u32, x: i32, y: i32, overlay_open: bool) {
    if msg != WM_LBUTTONDOWN && msg != WM_RBUTTONDOWN && msg != WM_MBUTTONDOWN {
        return;
    }
    LAST_GLOBAL_MOUSE_X.store(x, Ordering::Relaxed);
    LAST_GLOBAL_MOUSE_Y.store(y, Ordering::Relaxed);
    LAST_GLOBAL_MOUSE_MSG.store(msg, Ordering::Relaxed);
    LAST_GLOBAL_MOUSE_TICK_MS.store(monotonic_tick_ms(), Ordering::Release);
    // Any mouse click while Win is held (even when no TestBar overlay is open) marks
    // combo_used = true so Win+Click never falsely pops Start on Win release.
    if WIN_KEY_HELD_ATOMIC.load(Ordering::Acquire) {
        WIN_COMBO_CLICK_FLAG.store(true, Ordering::Release);
    }
    // Taint any armed Alt+Shift/Ctrl+Shift layout chord so Ctrl+Shift+Click never emits Layout OSD.
    OSD_MOUSE_DOWN_TAINT_FLAG.store(true, Ordering::Release);
    let _ = HOOK_OSD_KEY_STATE.try_with(|osd_cell| {
        let mut osd_st = osd_cell.get();
        osd_st.taint_layout_chord();
        osd_cell.set(osd_st);
    });
    let _ = HOOK_WIN_KEY_STATE.try_with(|cell| {
        let mut state = cell.get();
        if state.is_any_win_down() {
            state.mark_combo_used();
            cell.set(state);
        }
    });
    if !overlay_open {
        return;
    }
    let _ = HOOK_EVENT_SENDER.try_with(|slot| {
        if let Ok(guard) = slot.try_borrow() {
            if let Some(sender) = guard.as_ref() {
                let _ = sender.try_send(ShellHookEvent::GlobalMouseDown(x, y));
            }
        }
    });
}

unsafe extern "system" fn ll_mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam.0 != 0 {
        let msg = wparam.0 as u32;
        if crate::native_input::any_mouse_mode() {
            let swallow = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                let injected = (ms.flags & crate::native_input::LLMHF_INJECTED_MASK) != 0
                    || ms.dwExtraInfo == TESTBAR_INJECTED_EXTRA_INFO;
                let wheel = ((ms.mouseData >> 16) as u16) as i16;
                crate::native_input::route_mouse_from_hook(msg, ms.pt.x, ms.pt.y, wheel, injected)
                    == crate::native_input::HookVerdict::Swallow
            }))
            .unwrap_or(false);
            if swallow {
                return LRESULT(1);
            }
        }
        if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                if ms.dwExtraInfo == TESTBAR_INJECTED_EXTRA_INFO {
                    return;
                }
                dispatch_ll_mouse_event(
                    msg,
                    ms.pt.x,
                    ms.pt.y,
                    HOOK_OVERLAY_OPEN.load(Ordering::Acquire),
                );
            }));
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

/// Builds an atomic 2-event `[win_vk DOWN, key_vk DOWN]` `SendInput` batch for Hold-and-Forward
/// `Win+<key>` chords, preserving exact `scanCode` and `KEYEVENTF_EXTENDEDKEY` (critical for
/// `Win+Arrows`, `Win+Home`, `Win+RShift`, etc.).
pub(crate) fn build_win_chord_forward_inputs(
    win_vk: u16,
    key_vk: u16,
    key_scan: u16,
    key_flags: u32,
) -> [INPUT; 2] {
    let win_scan: u16 = if win_vk == VK_LWIN.0 {
        0x5B
    } else if win_vk == VK_RWIN.0 {
        0x5C
    } else {
        0
    };
    let key_dw_flags = if (key_flags & LLKHF_EXTENDED_FLAG) != 0 {
        KEYEVENTF_EXTENDEDKEY
    } else {
        Default::default()
    };
    [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(win_vk),
                    wScan: win_scan,
                    dwFlags: KEYEVENTF_EXTENDEDKEY,
                    dwExtraInfo: TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(key_vk),
                    wScan: key_scan,
                    dwFlags: key_dw_flags,
                    dwExtraInfo: TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
    ]
}

/// Atomically injects `[win_vk DOWN, key_vk DOWN]` when the first non-Win key of a chord is
/// pressed while Win is held & swallowed. Returns `true` ONLY when Windows accepted both events.
fn send_win_chord_forward(win_vk: u16, key_vk: u16, key_scan: u16, key_flags: u32) -> bool {
    let inputs = build_win_chord_forward_inputs(win_vk, key_vk, key_scan, key_flags);
    unsafe {
        let sent = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        sent as usize == inputs.len()
    }
}

/// Processes a single low-level keyboard event via Hold-and-Forward (BUG #4, AD-3).
/// Returns `true` when `ll_keyboard_proc` must return `LRESULT(1)` to swallow the event:
/// - Fresh lone physical `Win DOWN`, repeat `Win DOWN` while unforwarded, and lone `Win UP`
///   are ALL swallowed with ZERO `SendInput` and ZERO `0xE8` — `win32k` never sees Win on taps.
/// - First non-Win key of a chord atomically injects `[win_vk DOWN, key DOWN]` and swallows
///   physical `key DOWN` (except `Win+L`, which swallows `'L'` and enqueues `LockWorkstation`).
fn dispatch_ll_keyboard_event_routed<FQuery, FMods, FForwardChord, FMask, FMaskedKeyUp, FWinTap>(
    msg: u32,
    vk_code: u32,
    scan_code: u16,
    flags: u32,
    dw_extra_info: usize,
    fg_elevated: bool,
    router_mask: u32,
    query_physical: FQuery,
    query_mods: FMods,
    forward_chord: FForwardChord,
    send_mask_tap: FMask,
    send_masked_up: FMaskedKeyUp,
    send_win_tap: FWinTap,
) -> bool
where
    FQuery: FnOnce() -> PhysicalKeySnapshot,
    FMods: FnOnce(u32) -> RouterModifiers,
    FForwardChord: FnOnce(u16, u16, u16, u32) -> bool,
    FMask: FnOnce(),
    FMaskedKeyUp: FnOnce(u16, bool),
    FWinTap: FnOnce(u16),
{
    let transition = match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => KeyTransition::Down,
        WM_KEYUP | WM_SYSKEYUP => KeyTransition::Up,
        _ => return false,
    };
    let Ok(vk) = u16::try_from(vk_code) else {
        return false;
    };

    let is_win = vk == VK_LWIN.0 || vk == VK_RWIN.0;
    let is_injected = (flags & (LLKHF_INJECTED_FLAG | LLKHF_LOWER_IL_INJECTED_FLAG)) != 0;

    if vk == VK_DUMMY_MASK || dw_extra_info == TESTBAR_INJECTED_EXTRA_INFO {
        return false;
    }

    // Never swallow keys when hook worker sender is torn down.
    let has_sender = HOOK_EVENT_SENDER
        .try_with(|slot| slot.try_borrow().ok().is_some_and(|g| g.is_some()))
        .unwrap_or(false);
    if !has_sender {
        return false;
    }

    // Hardware / headset volume keys may arrive either physical or driver-injected:
    // - When PrismBar Volume OSD interception (`HOTKEY_MASK_OSD_SWALLOW_VOLUME`) is active,
    //   swallow both Down & Up and enqueue `OsdVolumeStep` (+2 / -2 / 0 mute) so Windows never draws
    //   a duplicate grey volume bar (`AD-13`).
    // - When disabled, observe non-swallowing and pass straight through to Windows.
    if vk == VK_VOLUME_MUTE.0 || vk == VK_VOLUME_DOWN.0 || vk == VK_VOLUME_UP.0 {
        let swallow_volume = (router_mask & HOTKEY_MASK_OSD_SWALLOW_VOLUME) != 0;
        if transition == KeyTransition::Down {
            let _ = HOOK_OSD_KEY_STATE.try_with(|osd_cell| {
                let mut osd_st = osd_cell.get();
                osd_st.taint_layout_chord();
                osd_cell.set(osd_st);
            });
            let _ = HOOK_WIN_KEY_STATE.try_with(|cell| {
                let mut state = cell.get();
                if state.is_any_win_down() {
                    state.mark_combo_used();
                    cell.set(state);
                }
            });
            let ev = if swallow_volume {
                let delta = if vk == VK_VOLUME_UP.0 {
                    2
                } else if vk == VK_VOLUME_DOWN.0 {
                    -2
                } else {
                    0
                };
                ShellHookEvent::OsdVolumeStep(delta)
            } else {
                ShellHookEvent::OsdVolumeKey
            };
            let _ = HOOK_EVENT_SENDER.try_with(|slot| {
                if let Ok(guard) = slot.try_borrow() {
                    if let Some(sender) = guard.as_ref() {
                        let _ = sender.try_send(ev);
                    }
                }
            });
        }
        return swallow_volume;
    }

    if is_injected && !is_win {
        return false;
    }

    let (decision, osd_observed) = HOOK_WIN_KEY_STATE
        .try_with(|cell| {
            let mut state = cell.get();
            let cur_reset_gen = WIN_STATE_RESET_GEN.load(Ordering::Acquire);
            let _ = HOOK_WIN_RESET_GEN.try_with(|gen_cell| {
                if gen_cell.get() != cur_reset_gen {
                    gen_cell.set(cur_reset_gen);
                    state.reset_unforwarded_win_state();
                }
            });
            // Honor external UI/coordinator dismissal and Elevated Helper session ownership immediately (AD-11).
            let helper_owns_alttab = ALTTAB_HELPER_OWNS_SESSION.load(Ordering::Acquire);
            if state.is_alttab_session_active()
                && (!ALTTAB_SESSION_ACTIVE.load(Ordering::Acquire) || helper_owns_alttab)
            {
                state.clear_alttab_session();
            }
            let effective_router_mask = if helper_owns_alttab {
                router_mask & !HOTKEY_MASK_ALTTAB
            } else {
                router_mask
            };
            if state.is_any_win_down() && WIN_COMBO_CLICK_FLAG.swap(false, Ordering::AcqRel) {
                state.mark_combo_used();
            } else if !state.is_any_win_down() && is_win && transition == KeyTransition::Down {
                WIN_COMBO_CLICK_FLAG.store(false, Ordering::Release);
            }
            let pre_latched = state.latched_modifiers_mask();
            let win_down_before = state.is_any_win_down();
            let osd_win_down_before = HOOK_OSD_KEY_STATE
                .try_with(|osd_cell| osd_cell.get().is_any_win_down())
                .unwrap_or(false);
            let needs_mods = state.is_alttab_session_active()
                || state.has_any_tracked_modifier()
                || win_down_before
                || osd_win_down_before
                || is_win
                || vk == VK_ESCAPE.0
                || vk == VK_TAB.0
                || vk == VK_SPACE.0
                || is_ctrl_vk(vk)
                || is_shift_vk(vk)
                || is_alt_vk(vk);
            let mods = if needs_mods {
                query_mods(flags)
            } else {
                RouterModifiers::default()
            };
            let phys = if transition == KeyTransition::Down
                && (win_down_before || osd_win_down_before || is_win)
            {
                query_physical()
            } else {
                PhysicalKeySnapshot::default()
            };
            let osd_ev = HOOK_OSD_KEY_STATE
                .try_with(|osd_cell| {
                    let mut osd_st = osd_cell.get();
                    if OSD_MOUSE_DOWN_TAINT_FLAG.swap(false, Ordering::AcqRel) {
                        osd_st.taint_layout_chord();
                    }
                    // Reconcile stuck Win flags after UAC / Secure Desktop dropped Win Up,
                    // NEVER reconciling while Win is swallowed and unforwarded (GetAsyncKeyState
                    // reports false for a swallowed Win key).
                    if transition == KeyTransition::Down
                        && osd_st.is_any_win_down()
                        && (!state.is_any_win_down() || state.is_win_forwarded())
                    {
                        osd_st.reconcile_physical_win_keys(phys.lwin_down, phys.rwin_down);
                    }
                    let osd_win_down = if transition == KeyTransition::Down
                        && state.is_win_forwarded()
                    {
                        phys.lwin_down || phys.rwin_down
                    } else {
                        win_down_before
                    };
                    let ev = osd_st.observe(vk, transition, mods, osd_win_down);
                    osd_cell.set(osd_st);
                    ev
                })
                .ok()
                .flatten();
            let mut dec = state.on_ll_key_event_routed(
                vk,
                transition,
                flags,
                dw_extra_info,
                phys,
                mods,
                fg_elevated,
                effective_router_mask,
            );
            // If Win UP arrived while Windows' Win+Space input switcher is visible (e.g. Win+Space
            // started over an elevated game or transitioned focus), never mask Win UP with 0xE8 so
            // Windows commits the selected keyboard layout and closes its popup cleanly (AC-1).
            if dec
                .masked_keyup_vk
                .is_some_and(|mk| mk == VK_LWIN.0 || mk == VK_RWIN.0)
                && is_input_switcher_visible()
            {
                dec = WinHookDecision::PASS;
            }
            if dec.action == WinKeyAction::LockWorkstation
                || dec.action == WinKeyAction::EmergencyRestore
            {
                let _ = HOOK_OSD_KEY_STATE.try_with(|osd_cell| {
                    let mut osd_st = osd_cell.get();
                    osd_st.clear_win_keys();
                    osd_cell.set(osd_st);
                });
            }
            let now_win_down = state.is_any_win_down();
            let prev_win_down = WIN_KEY_HELD_ATOMIC.swap(now_win_down, Ordering::AcqRel);
            if now_win_down && !prev_win_down {
                WIN_KEY_HELD_SINCE_MS.store(monotonic_hook_tick_ms(), Ordering::Release);
            } else if !now_win_down {
                WIN_KEY_HELD_SINCE_MS.store(0, Ordering::Release);
            }
            ALTTAB_SESSION_ACTIVE.store(state.is_alttab_session_active(), Ordering::Release);
            if dec.action == WinKeyAction::EmergencyRestore {
                // Preserve pre-clear latched modifiers + currently held Ctrl/Alt/Shift/Win so
                // teardown `release_latched_modifiers()` never leaves stuck keys after Ctrl+Alt+Shift+Esc.
                let mut emergency_mask = pre_latched
                    | LATCHED_MOD_LCTRL
                    | LATCHED_MOD_LSHIFT
                    | LATCHED_MOD_LALT;
                if phys.lwin_down {
                    emergency_mask |= LATCHED_MOD_LWIN;
                }
                if phys.rwin_down {
                    emergency_mask |= LATCHED_MOD_RWIN;
                }
                LATCHED_MODIFIERS_MASK.fetch_or(emergency_mask, Ordering::AcqRel);
            } else {
                LATCHED_MODIFIERS_MASK.store(state.latched_modifiers_mask(), Ordering::Release);
            }
            cell.set(state);
            (dec, osd_ev)
        })
        .unwrap_or((WinHookDecision::PASS, None));

    if let Some(osd_ev) = osd_observed {
        let _ = HOOK_EVENT_SENDER.try_with(|slot| {
            if let Ok(guard) = slot.try_borrow() {
                if let Some(sender) = guard.as_ref() {
                    let _ = sender.try_send(osd_ev);
                }
            }
        });
    }

    if let Some(win_vk) = decision.forward_win_chord_vk {
        if !forward_chord(win_vk, vk, scan_code, flags) {
            let _ = HOOK_WIN_KEY_STATE.try_with(|cell| {
                let mut state = cell.get();
                state.revert_win_forwarded();
                LATCHED_MODIFIERS_MASK.store(state.latched_modifiers_mask(), Ordering::Release);
                cell.set(state);
            });
            return false;
        }
        return true;
    }

    if let Some(key_vk) = decision.masked_keyup_vk {
        let extended = (flags & LLKHF_EXTENDED_FLAG) != 0
            || key_vk == VK_LWIN.0
            || key_vk == VK_RWIN.0
            || key_vk == VK_RMENU.0;
        send_masked_up(key_vk, extended);
    } else if let Some(win_vk) = decision.forward_native_win_tap_vk {
        send_win_tap(win_vk);
    } else if decision.suppress_start_mask {
        send_mask_tap();
    }

    let hook_event = match decision.action {
        WinKeyAction::ToggleStart => Some(ShellHookEvent::ToggleStart),
        WinKeyAction::OpenWinXMenu => Some(ShellHookEvent::OpenWinXMenu),
        WinKeyAction::OpenExplorer => Some(ShellHookEvent::OpenExplorer),
        WinKeyAction::ToggleTaskManager => Some(ShellHookEvent::ToggleTaskManager),
        WinKeyAction::ToggleClipboard => Some(ShellHookEvent::ToggleClipboard),
        WinKeyAction::AltTabStep { reverse } => Some(ShellHookEvent::AltTabStep { reverse }),
        WinKeyAction::AltTabNavigate(dir) => Some(ShellHookEvent::AltTabNavigate(dir)),
        WinKeyAction::AltTabCommit => Some(ShellHookEvent::AltTabCommit),
        WinKeyAction::AltTabCancel => Some(ShellHookEvent::AltTabCancel),
        WinKeyAction::LockWorkstation => Some(ShellHookEvent::LockWorkstation),
        WinKeyAction::EmergencyRestore => {
            EMERGENCY_LL_TRIGGERED.store(true, Ordering::SeqCst);
            let tid = HOOK_THREAD_ID.load(Ordering::SeqCst);
            if tid != 0 {
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
            None
        }
        WinKeyAction::None => None,
    };

    if let Some(ev) = hook_event {
        let _ = HOOK_EVENT_SENDER.try_with(|slot| {
            if let Ok(guard) = slot.try_borrow() {
                if let Some(sender) = guard.as_ref() {
                    let _ = sender.try_send(ev);
                }
            }
        });
    }

    decision.swallow
}

#[cfg(test)]
fn dispatch_ll_keyboard_event_ex<FQuery, FForwardChord>(
    msg: u32,
    vk_code: u32,
    scan_code: u16,
    flags: u32,
    dw_extra_info: usize,
    fg_elevated: bool,
    query_physical: FQuery,
    forward_chord: FForwardChord,
) -> bool
where
    FQuery: FnOnce() -> PhysicalKeySnapshot,
    FForwardChord: FnOnce(u16, u16, u16, u32) -> bool,
{
    dispatch_ll_keyboard_event_routed(
        msg,
        vk_code,
        scan_code,
        flags,
        dw_extra_info,
        fg_elevated,
        HOTKEY_MASK_DEFAULT,
        query_physical,
        |f| RouterModifiers {
            ctrl: false,
            shift: false,
            alt: (f & LLKHF_ALTDOWN_FLAG) != 0,
        },
        forward_chord,
        || {},
        |_, _| {},
        |_| {},
    )
}

fn effective_ll_router_mask() -> u32 {
    let mut mask = hotkey_router_mask();
    if osd_swallow_volume_keys() {
        mask |= HOTKEY_MASK_OSD_SWALLOW_VOLUME;
    }
    mask
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam.0 != 0 {
        let suppress = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if kb.vkCode != VK_DUMMY_MASK as u32
                && kb.dwExtraInfo != TESTBAR_INJECTED_EXTRA_INFO
            {
                if let Ok(vk) = u16::try_from(kb.vkCode) {
                    if crate::native_input::any_key_mode() {
                        let own_pid = GetCurrentProcessId();
                        let verdict =
                            crate::native_input::route_key_from_hook_with_fullscreen_probe(
                                wparam.0 as u32,
                                vk,
                                kb.flags.0,
                                is_foreground_elevated(),
                                ALTTAB_SESSION_ACTIVE.load(Ordering::Acquire),
                                || {
                                    let rm = query_router_modifiers(kb.flags.0);
                                    crate::native_input::NativeModifiers {
                                        ctrl: rm.ctrl,
                                        alt: rm.alt,
                                        shift: rm.shift,
                                        win: WIN_KEY_HELD_ATOMIC.load(Ordering::Acquire)
                                            || is_vk_physically_down(VK_LWIN)
                                            || is_vk_physically_down(VK_RWIN),
                                    }
                                },
                                || {
                                    crate::elevated_snap::is_foreground_fullscreen_fast_excluding_pid(
                                        own_pid,
                                    )
                                },
                            );
                        if verdict == crate::native_input::HookVerdict::Swallow {
                            return true;
                        }
                    }
                }
            }
            dispatch_ll_keyboard_event_routed(
                wparam.0 as u32,
                kb.vkCode,
                kb.scanCode as u16,
                kb.flags.0,
                kb.dwExtraInfo,
                is_foreground_elevated(),
                effective_ll_router_mask(),
                query_physical_keys,
                |f| {
                    let rm = query_router_modifiers(f);
                    // HIGH-1: Only merge hook-tracked modifiers while `SHOT_SESSION` is actively
                    // swallowing key-DOWNs so missed key-UPs on Secure Desktop (`Win+L`,
                    // `Ctrl+Alt+Del`, UAC) can NEVER pollute Start / Alt+Tab / hotkey routing.
                    if crate::native_input::SHOT_SESSION.load(Ordering::Acquire) {
                        let hm = crate::native_input::current_hook_modifiers();
                        RouterModifiers {
                            ctrl: rm.ctrl || hm.ctrl,
                            alt: rm.alt || hm.alt,
                            shift: rm.shift || hm.shift,
                        }
                    } else {
                        rm
                    }
                },
                send_win_chord_forward,
                send_dummy_mask_tap,
                send_masked_keyup,
                send_native_win_tap,
            )
        }))
        .unwrap_or(false);
        if suppress {
            return LRESULT(1);
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

/// Detects when Windows 11's D3D/fullscreen Z-order policy is currently suppressing
/// `SetWindowPos(hwnd, HWND_TOPMOST, SWP_NOACTIVATE)` promotion for background non-topmost
/// windows (e.g. when a fullscreen DirectX/Vulkan game holds foreground on the test host).
#[cfg(test)]
pub(crate) fn os_blocks_background_topmost_promotion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::WS_POPUP;
    unsafe {
        let cls = wide("STATIC");
        let Ok(probe) = CreateWindowExW(
            Default::default(),
            PCWSTR(cls.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            -32_000,
            -32_000,
            16,
            16,
            HWND::default(),
            None,
            None,
            None,
        ) else {
            return false;
        };
        let _ = SetWindowPos(
            probe,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        let promoted = (GetWindowLongPtrW(probe, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0;
        let _ = DestroyWindow(probe);
        !promoted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetDesktopWindow, GetParent, SendMessageW, GA_PARENT, MA_ACTIVATE, WS_CHILD,
        WS_POPUP, WS_VISIBLE,
    };

    static SUBCLASS_TEST_LOCK: Mutex<()> = Mutex::new(());
    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(0);

    fn unique_test_dir(prefix: &str) -> PathBuf {
        let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "testbar_{prefix}_{}_{}",
            std::process::id(),
            seq
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    struct RemoveFileOnDrop(PathBuf);
    impl Drop for RemoveFileOnDrop {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum FakeOp {
        HideNative,
        AbmNew(bool),
        AbmQueryPos(PixelRect),
        AbmSetPos(PixelRect),
        AbmRemove,
    }

    struct FakeShellState {
        monitor: PixelRect,
        dpi: u32,
        text_scale: f64,
        abm_new_results: VecDeque<bool>,
        querypos_bottom_offset: i32,
        ops: Vec<FakeOp>,
    }

    struct FakeAppBarShellOps {
        state: Arc<Mutex<FakeShellState>>,
    }

    impl AppBarShellOps for FakeAppBarShellOps {
        fn primary_monitor_rect(&self) -> PixelRect {
            self.state.lock().unwrap().monitor
        }

        fn primary_monitor_dpi(&self) -> u32 {
            self.state.lock().unwrap().dpi
        }

        fn text_scale_factor(&self) -> f64 {
            self.state.lock().unwrap().text_scale
        }

        fn hide_native_taskbar(&self) {
            self.state.lock().unwrap().ops.push(FakeOp::HideNative);
        }

        fn abm_new(&self, _hwnd: HWND, _abd: &mut APPBARDATA) -> bool {
            let mut st = self.state.lock().unwrap();
            let ok = st.abm_new_results.pop_front().unwrap_or(true);
            st.ops.push(FakeOp::AbmNew(ok));
            ok
        }

        fn abm_querypos(&self, _hwnd: HWND, abd: &mut APPBARDATA) {
            let mut st = self.state.lock().unwrap();
            abd.rc.bottom -= st.querypos_bottom_offset;
            let r = PixelRect::new(abd.rc.left, abd.rc.top, abd.rc.right, abd.rc.bottom);
            st.ops.push(FakeOp::AbmQueryPos(r));
        }

        fn abm_setpos(&self, _hwnd: HWND, abd: &mut APPBARDATA) {
            let mut st = self.state.lock().unwrap();
            let r = PixelRect::new(abd.rc.left, abd.rc.top, abd.rc.right, abd.rc.bottom);
            st.ops.push(FakeOp::AbmSetPos(r));
        }

        fn abm_remove(&self, _hwnd: HWND) {
            self.state.lock().unwrap().ops.push(FakeOp::AbmRemove);
        }

        fn on_appbar_hwnd_registered(&self, _hwnd: HWND) {}

        fn on_appbar_hwnd_removed(&self, _hwnd: HWND) {}
    }

    struct TestWindowGuard {
        hwnd: HWND,
        reset_subclass_statics: bool,
    }

    impl Drop for TestWindowGuard {
        fn drop(&mut self) {
            unsafe {
                let raw = self.hwnd.0 as isize;
                if self.reset_subclass_statics {
                    let orig = overlay_orig_wndprocs()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&raw)
                        .unwrap_or(0);
                    if orig != 0 {
                        let _ = SetWindowLongPtrW(self.hwnd, GWLP_WNDPROC, orig);
                    }
                    let _ = FLYOUT_SUBCLASSED_HWND.compare_exchange(
                        raw,
                        0,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    );
                    FLYOUT_NON_ACTIVATING.store(false, Ordering::SeqCst);
                }
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }

    fn create_hidden_static_window() -> HWND {
        unsafe {
            let cls = wide("STATIC");
            CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                10,
                10,
                100,
                100,
                HWND::default(),
                None,
                None,
                None,
            )
            .expect("CreateWindowExW STATIC failed")
        }
    }

    #[test]
    fn position_window_updates_rect_without_showing_hidden_window() {
        let hwnd = create_hidden_static_window();
        let _guard = TestWindowGuard {
            hwnd,
            reset_subclass_statics: false,
        };

        unsafe {
            assert!(!IsWindowVisible(hwnd).as_bool());
            position_window(hwnd.0 as isize, 120, 140, 320, 240);
            assert!(
                !IsWindowVisible(hwnd).as_bool(),
                "position_window must never force a hidden window visible"
            );

            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect).expect("GetWindowRect failed");
            assert_eq!(rect.left, 120);
            assert_eq!(rect.top, 140);
            assert_eq!(rect.right, 440);
            assert_eq!(rect.bottom, 380);
        }
    }

    #[test]
    fn flyout_subclass_handles_wm_mouseactivate_by_mode() {
        let _lock = SUBCLASS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        FLYOUT_SUBCLASSED_HWND.store(0, Ordering::SeqCst);
        FLYOUT_NON_ACTIVATING.store(false, Ordering::SeqCst);

        let hwnd = create_hidden_static_window();
        let _guard = TestWindowGuard {
            hwnd,
            reset_subclass_statics: true,
        };
        let hwnd_raw = hwnd.0 as isize;

        install_flyout_noactivate_subclass(hwnd_raw);
        let orig_after_first = overlay_orig_wndprocs()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&hwnd_raw)
            .copied()
            .unwrap_or(0);
        assert_ne!(orig_after_first, 0);
        assert_eq!(FLYOUT_SUBCLASSED_HWND.load(Ordering::SeqCst), hwnd_raw);

        // Idempotent re-install must not overwrite original WndProc with overlay_wnd_proc
        install_flyout_noactivate_subclass(hwnd_raw);
        assert_eq!(
            overlay_orig_wndprocs()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&hwnd_raw)
                .copied()
                .unwrap_or(0),
            orig_after_first
        );

        unsafe {
            set_flyout_non_activating(true);
            let res_noact = SendMessageW(hwnd, WM_MOUSEACTIVATE, WPARAM(0), LPARAM(0));
            assert_eq!(res_noact, LRESULT(MA_NOACTIVATE as isize));

            set_flyout_non_activating(false);
            let res_act = SendMessageW(hwnd, WM_MOUSEACTIVATE, WPARAM(0), LPARAM(0));
            assert_eq!(res_act, LRESULT(MA_ACTIVATE as isize));

            // WM_NCPAINT is suppressed directly with LRESULT(0)
            let res_ncpaint = SendMessageW(hwnd, WM_NCPAINT, WPARAM(1), LPARAM(0));
            assert_eq!(res_ncpaint, LRESULT(0));
        }

        // Verify multi-window overlay subclass rewrites WM_NCACTIVATE lParam -> -1 and blocks WM_NCPAINT
        // while forwarding WM_NCACTIVATE to the underlying (tao) WndProc and cleaning up on WM_NCDESTROY.
        static RECORDED_NCACTIVATE_WPARAM: AtomicU64 = AtomicU64::new(u64::MAX);
        static RECORDED_NCACTIVATE_LPARAM: AtomicIsize = AtomicIsize::new(0);
        static RECORDED_NCPAINT_CALLS: AtomicU32 = AtomicU32::new(0);

        unsafe extern "system" fn recording_wnd_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_NCACTIVATE {
                RECORDED_NCACTIVATE_WPARAM.store(wparam.0 as u64, Ordering::SeqCst);
                RECORDED_NCACTIVATE_LPARAM.store(lparam.0, Ordering::SeqCst);
            } else if msg == WM_NCPAINT {
                RECORDED_NCPAINT_CALLS.fetch_add(1, Ordering::SeqCst);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        let start_hwnd = create_hidden_static_window();
        let start_raw = start_hwnd.0 as isize;
        unsafe {
            SetWindowLongPtrW(
                start_hwnd,
                GWLP_WNDPROC,
                recording_wnd_proc as *const () as usize as isize,
            );
        }
        RECORDED_NCACTIVATE_WPARAM.store(u64::MAX, Ordering::SeqCst);
        RECORDED_NCACTIVATE_LPARAM.store(0, Ordering::SeqCst);
        RECORDED_NCPAINT_CALLS.store(0, Ordering::SeqCst);

        install_overlay_borderless_subclass(start_raw);
        assert!(
            overlay_orig_wndprocs()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains_key(&start_raw)
        );
        // Subclassing start_hwnd must NOT disturb flyout's subclass entry
        assert_eq!(FLYOUT_SUBCLASSED_HWND.load(Ordering::SeqCst), hwnd_raw);

        unsafe {
            let nc_res = SendMessageW(start_hwnd, WM_NCACTIVATE, WPARAM(1), LPARAM(0));
            assert_ne!(nc_res, LRESULT(0), "DefWindowProcW(WM_NCACTIVATE, 1, -1) must return TRUE");
            assert_eq!(RECORDED_NCACTIVATE_WPARAM.load(Ordering::SeqCst), 1);
            assert_eq!(
                RECORDED_NCACTIVATE_LPARAM.load(Ordering::SeqCst),
                -1,
                "WM_NCACTIVATE must forward lParam=-1 so DefWindowProcW never paints classic caption"
            );

            let nc_deact = SendMessageW(start_hwnd, WM_NCACTIVATE, WPARAM(0), LPARAM(0));
            assert_ne!(nc_deact, LRESULT(0));
            assert_eq!(RECORDED_NCACTIVATE_WPARAM.load(Ordering::SeqCst), 0);
            assert_eq!(RECORDED_NCACTIVATE_LPARAM.load(Ordering::SeqCst), -1);

            let paint_res = SendMessageW(start_hwnd, WM_NCPAINT, WPARAM(1), LPARAM(0));
            assert_eq!(paint_res, LRESULT(0));
            assert_eq!(
                RECORDED_NCPAINT_CALLS.load(Ordering::SeqCst),
                0,
                "WM_NCPAINT must never reach DefWindowProcW"
            );

            let _ = DestroyWindow(start_hwnd);
        }

        assert!(
            !overlay_orig_wndprocs()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains_key(&start_raw),
            "WM_NCDESTROY must clean up subclass table entry"
        );
    }

    #[test]
    fn single_instance_mutex_rejects_duplicate_and_reacquires_after_drop() {
        let name = format!(
            r"Local\TestBar_UnitTest_SingleInstance_{}_{}",
            std::process::id(),
            TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed)
        );

        assert!(SingleInstanceGuard::acquire_named("").is_err());
        assert!(SingleInstanceGuard::acquire_named("\0LeadingNul").is_err());
        assert!(SingleInstanceGuard::acquire_named("Local\\Bad\0Name").is_err());

        let first = SingleInstanceGuard::acquire_named(&name)
            .expect("first acquire should succeed")
            .expect("first acquire should own mutex");

        let second = SingleInstanceGuard::acquire_named(&name)
            .expect("second acquire should not return Win32 error");
        assert!(
            second.is_none(),
            "second acquire while first is alive must return Ok(None) on ERROR_ALREADY_EXISTS"
        );

        drop(first);

        let third = SingleInstanceGuard::acquire_named(&name)
            .expect("third acquire after drop should succeed");
        assert!(
            third.is_some(),
            "third acquire after first drops must succeed"
        );
    }

    #[test]
    fn workarea_snapshot_atomic_roundtrip_and_invalid_rejection() {
        let dir = unique_test_dir("workarea");
        let path = dir.join("recovery-workarea.json");

        let dpi_cases = [
            (96u32, PixelRect::new(0, 0, 1920, 1080), PixelRect::new(0, 0, 1920, 1032)),
            (120u32, PixelRect::new(0, 0, 2560, 1440), PixelRect::new(0, 0, 2560, 1380)),
            (144u32, PixelRect::new(0, 0, 2560, 1440), PixelRect::new(0, 0, 2560, 1368)),
            (192u32, PixelRect::new(0, 0, 3840, 2160), PixelRect::new(0, 0, 3840, 2064)),
        ];

        for (dpi, primary_monitor, work_area) in dpi_cases {
            let snap = WorkAreaSnapshot {
                work_area,
                primary_monitor,
                dpi,
            };
            save_workarea_snapshot_to(&path, &snap).expect("atomic save should succeed");
            let loaded = load_workarea_snapshot_from(&path)
                .expect("load_workarea_snapshot_from should return saved snapshot");
            assert_eq!(loaded, snap);

            // Verify no leftover .tmp files in directory after atomic rename
            let entries: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect();
            assert_eq!(entries, vec!["recovery-workarea.json".to_string()]);
        }

        // Relative filename (parent() == Some("")) must succeed without failing create_dir_all("")
        let rel_path = PathBuf::from(format!(
            "testbar_rel_workarea_{}_{}.json",
            std::process::id(),
            TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _rel_guard = RemoveFileOnDrop(rel_path.clone());
        let rel_snap = WorkAreaSnapshot {
            work_area: PixelRect::new(0, 0, 1920, 1032),
            primary_monitor: PixelRect::new(0, 0, 1920, 1080),
            dpi: 96,
        };
        save_workarea_snapshot_to(&rel_path, &rel_snap)
            .expect("relative-path atomic save should succeed");
        assert_eq!(load_workarea_snapshot_from(&rel_path), Some(rel_snap));

        // Inverted, zero-DPI, or out-of-monitor snapshots are rejected on save and load
        let inverted_x = WorkAreaSnapshot {
            work_area: PixelRect::new(1920, 0, 1920, 1032),
            primary_monitor: PixelRect::new(0, 0, 1920, 1080),
            dpi: 96,
        };
        assert!(save_workarea_snapshot_to(&path, &inverted_x).is_err());

        let inverted_y = WorkAreaSnapshot {
            work_area: PixelRect::new(0, 1080, 1920, 1000),
            primary_monitor: PixelRect::new(0, 0, 1920, 1080),
            dpi: 96,
        };
        assert!(save_workarea_snapshot_to(&path, &inverted_y).is_err());

        let zero_dpi = WorkAreaSnapshot {
            work_area: PixelRect::new(0, 0, 1920, 1032),
            primary_monitor: PixelRect::new(0, 0, 1920, 1080),
            dpi: 0,
        };
        assert!(save_workarea_snapshot_to(&path, &zero_dpi).is_err());

        let exceeds_monitor = WorkAreaSnapshot {
            work_area: PixelRect::new(0, 0, 2560, 1368),
            primary_monitor: PixelRect::new(0, 0, 1920, 1080),
            dpi: 96,
        };
        assert!(!exceeds_monitor.is_valid());
        assert!(save_workarea_snapshot_to(&path, &exceeds_monitor).is_err());

        // Corrupted JSON, inverted rect, or out-of-monitor rect on disk returns None on load
        std::fs::write(&path, "{not valid json").unwrap();
        assert!(load_workarea_snapshot_from(&path).is_none());

        std::fs::write(&path, serde_json::to_string(&inverted_x).unwrap()).unwrap();
        assert!(load_workarea_snapshot_from(&path).is_none());

        std::fs::write(&path, serde_json::to_string(&exceeds_monitor).unwrap()).unwrap();
        assert!(load_workarea_snapshot_from(&path).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn watchdog_cli_parsing_matrix() {
        let to_vec = |slice: &[&str]| -> Vec<String> { slice.iter().map(|s| s.to_string()).collect() };

        assert_eq!(parse_watchdog_args(&to_vec(&["testbar.exe"])), WatchdogCli::NotWatchdog);
        assert_eq!(
            parse_watchdog_args(&to_vec(&["testbar.exe", "--no-hide-native"])),
            WatchdogCli::NotWatchdog
        );

        assert_eq!(
            parse_watchdog_args(&to_vec(&["testbar.exe", "--watchdog", "4242"])),
            WatchdogCli::Run(WatchdogArgs {
                parent_pid: 4242,
                work_area: None,
            })
        );

        assert_eq!(
            parse_watchdog_args(&to_vec(&["testbar.exe", "--watchdog=4242"])),
            WatchdogCli::Run(WatchdogArgs {
                parent_pid: 4242,
                work_area: None,
            })
        );

        let expected_wa = PixelRect::new(0, 0, 2560, 1368);
        assert_eq!(
            parse_watchdog_args(&to_vec(&[
                "testbar.exe",
                "--watchdog",
                "4242",
                "--workarea",
                &format_workarea_arg(expected_wa),
            ])),
            WatchdogCli::Run(WatchdogArgs {
                parent_pid: 4242,
                work_area: Some(expected_wa),
            })
        );

        // --workarea before --watchdog and --watchdog=<pid> form
        assert_eq!(
            parse_watchdog_args(&to_vec(&[
                "testbar.exe",
                "--workarea=-1920,0,0,1032",
                "--watchdog=4242",
            ])),
            WatchdogCli::Run(WatchdogArgs {
                parent_pid: 4242,
                work_area: Some(PixelRect::new(-1920, 0, 0, 1032)),
            })
        );

        let invalid_cases: &[&[&str]] = &[
            &["testbar.exe", "--watchdog"],
            &["testbar.exe", "--watchdog="],
            &["testbar.exe", "--watchdog=abc"],
            &["testbar.exe", "--watchdog=0"],
            &["testbar.exe", "--watchdog", "abc"],
            &["testbar.exe", "--watchdog", "0"],
            &["testbar.exe", "--watchdog", "-5"],
            &["testbar.exe", "--watchdog", "4242", "--workarea"],
            &["testbar.exe", "--watchdog", "4242", "--workarea", "0,0,2560"],
            &["testbar.exe", "--watchdog", "4242", "--workarea", "0,0,abc,1368"],
            &["testbar.exe", "--watchdog", "4242", "--workarea", "2560,0,2560,1368"],
            &["testbar.exe", "--watchdog", "4242", "--workarea", "0,1368,2560,1368"],
            &["testbar.exe", "--watchdog", "4242", "--workarea", "500,100,400,900"],
            &["testbar.exe", "--watchdog", "4242", "--unexpected"],
            &["testbar.exe", "--no-hide-native", "--watchdog", "4242"],
            &["testbar.exe", "--watchdog", "4242", "--watchdog", "4242"],
            &["testbar.exe", "--watchdog=4242", "--watchdog=4242"],
            &[
                "testbar.exe",
                "--watchdog",
                "4242",
                "--workarea",
                "0,0,1920,1032",
                "--workarea",
                "0,0,1920,1000",
            ],
        ];
        for case in invalid_cases {
            assert!(
                matches!(parse_watchdog_args(&to_vec(case)), WatchdogCli::Invalid(_)),
                "expected Invalid for {case:?}"
            );
        }
    }

    #[test]
    fn recovery_workarea_resolution_priority_geometry_checks_and_crash_capture() {
        let dir = unique_test_dir("recovery_fallback");
        let path = dir.join("recovery-workarea.json");

        let mon_1440 = PixelRect::new(0, 0, 2560, 1440);
        let mon_1080 = PixelRect::new(0, 0, 1920, 1080);
        let disk_rect = PixelRect::new(0, 0, 2560, 1368);
        let mem_rect = PixelRect::new(0, 0, 2560, 1360);
        let cli_rect = PixelRect::new(0, 0, 2560, 1350);

        // All missing -> None (skip SPI_SETWORKAREA)
        assert_eq!(resolve_recovery_workarea(None, None, &path, mon_1440, 144), None);

        // Persisted disk snapshot used when CLI & in-memory are absent and monitor/DPI match
        let disk_snap = WorkAreaSnapshot {
            work_area: disk_rect,
            primary_monitor: mon_1440,
            dpi: 144,
        };
        save_workarea_snapshot_to(&path, &disk_snap).unwrap();
        assert_eq!(
            resolve_recovery_workarea(None, None, &path, mon_1440, 144),
            Some(disk_rect)
        );

        // Stale monitor geometry or DPI change rejects persisted snapshot
        assert_eq!(resolve_recovery_workarea(None, None, &path, mon_1080, 144), None);
        assert_eq!(resolve_recovery_workarea(None, None, &path, mon_1440, 96), None);

        // In-memory snapshot takes priority over disk when explicit is None
        let mem_snap = WorkAreaSnapshot {
            work_area: mem_rect,
            primary_monitor: mon_1440,
            dpi: 144,
        };
        assert_eq!(
            resolve_recovery_workarea(None, Some(mem_snap), &path, mon_1440, 144),
            Some(mem_rect)
        );

        // Invalid or mismatched in-memory snapshot falls back to valid disk snapshot
        let mismatched_mem = WorkAreaSnapshot {
            work_area: PixelRect::new(0, 0, 1920, 1032),
            primary_monitor: mon_1080,
            dpi: 96,
        };
        assert_eq!(
            resolve_recovery_workarea(None, Some(mismatched_mem), &path, mon_1440, 144),
            Some(disk_rect)
        );

        // Explicit CLI --workarea takes priority when contained by current monitor
        assert_eq!(
            resolve_recovery_workarea(Some(cli_rect), Some(mem_snap), &path, mon_1440, 144),
            Some(cli_rect)
        );

        // Explicit CLI --workarea outside current monitor is rejected and falls back
        let oversized_cli = PixelRect::new(0, 0, 3840, 2064);
        assert_eq!(
            resolve_recovery_workarea(Some(oversized_cli), None, &path, mon_1440, 144),
            Some(disk_rect)
        );
        assert_eq!(
            resolve_recovery_workarea(Some(PixelRect::new(100, 0, 100, 500)), None, &path, mon_1440, 144),
            Some(disk_rect)
        );

        // Crash-preservation capture selection: when Shell_TrayWnd is already hidden, preserve matching disk snapshot
        let polluted_current = WorkAreaSnapshot {
            work_area: mon_1440,
            primary_monitor: mon_1440,
            dpi: 144,
        };
        assert_eq!(
            select_capture_snapshot(polluted_current, false, Some(disk_snap)),
            (disk_snap, false)
        );
        // When Shell_TrayWnd IS visible, capture and persist fresh current snapshot
        assert_eq!(
            select_capture_snapshot(polluted_current, true, Some(disk_snap)),
            (polluted_current, true)
        );
        // When Shell_TrayWnd is hidden but disk snapshot is for a different monitor/DPI, overwrite with current
        assert_eq!(
            select_capture_snapshot(polluted_current, false, Some(mismatched_mem)),
            (polluted_current, true)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn style_overlay_window_strips_frame_edges_and_sets_popup_tool_topmost() {
        let _z_lock = crate::WIN32_TOPMOST_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let topmost_promotion_blocked = os_blocks_background_topmost_promotion();
        // Match real Tauri overlay windows (`"alwaysOnTop": true` => created with WS_EX_TOPMOST)
        // while also testing non-topmost promotion whenever the host desktop allows it.
        let initial_ex = if topmost_promotion_blocked {
            WS_EX_APPWINDOW
                | WS_EX_WINDOWEDGE
                | WS_EX_CLIENTEDGE
                | WS_EX_DLGMODALFRAME
                | WS_EX_TOPMOST
        } else {
            WS_EX_APPWINDOW | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE | WS_EX_DLGMODALFRAME
        };
        let hwnd = unsafe {
            let cls = wide("STATIC");
            CreateWindowExW(
                initial_ex,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_OVERLAPPED | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
                -32_000,
                -32_000,
                100,
                100,
                HWND::default(),
                None,
                None,
                None,
            )
            .expect("CreateWindowExW STATIC failed")
        };
        let _guard = TestWindowGuard {
            hwnd,
            reset_subclass_statics: true,
        };

        style_overlay_window(hwnd.0 as isize, true);
        unsafe {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            assert_eq!(
                style
                    & (WS_CAPTION.0
                        | WS_THICKFRAME.0
                        | WS_BORDER.0
                        | WS_DLGFRAME.0
                        | WS_SYSMENU.0
                        | WS_MINIMIZEBOX.0
                        | WS_MAXIMIZEBOX.0),
                0,
                "all frame/caption/border styles must be stripped"
            );
            assert_ne!(style & WS_POPUP.0, 0);
            assert_ne!(style & WS_CLIPSIBLINGS.0, 0);
            assert_ne!(style & WS_CLIPCHILDREN.0, 0);

            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            assert_eq!(
                ex & (WS_EX_APPWINDOW.0
                    | WS_EX_WINDOWEDGE.0
                    | WS_EX_DLGMODALFRAME.0
                    | WS_EX_CLIENTEDGE.0),
                0,
                "WS_EX_APPWINDOW and all extended frame edges must be stripped"
            );
            assert_ne!(ex & WS_EX_TOOLWINDOW.0, 0);
            assert_ne!(ex & WS_EX_TOPMOST.0, 0);
            assert_ne!(ex & WS_EX_NOACTIVATE.0, 0);
            assert!(
                overlay_orig_wndprocs()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .contains_key(&(hwnd.0 as isize)),
                "style_overlay_window must auto-install borderless non-client subclass"
            );
        }

        // Switching no_activate = false clears WS_EX_NOACTIVATE while keeping frame stripped
        style_overlay_window(hwnd.0 as isize, false);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            assert_eq!(ex & WS_EX_NOACTIVATE.0, 0);
            assert_ne!(ex & WS_EX_TOOLWINDOW.0, 0);
            assert_ne!(ex & WS_EX_TOPMOST.0, 0);
        }
    }

    #[test]
    fn style_osd_window_enforces_click_through_layered_noactivate_and_blocks_focus() {
        let _sub_lock = SUBCLASS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _z_lock = crate::WIN32_TOPMOST_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let hwnd = unsafe {
            let cls = wide("STATIC");
            CreateWindowExW(
                WS_EX_APPWINDOW | WS_EX_TOPMOST,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                -32_000,
                -32_000,
                248,
                48,
                HWND::default(),
                None,
                None,
                None,
            )
            .expect("CreateWindowExW STATIC failed")
        };
        let _guard = TestWindowGuard {
            hwnd,
            reset_subclass_statics: true,
        };

        style_osd_window(hwnd.0 as isize);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            assert_eq!(ex & WS_EX_APPWINDOW.0, 0);
            assert_eq!(ex & WS_EX_WINDOWEDGE.0, 0);
            assert_eq!(ex & WS_EX_DLGMODALFRAME.0, 0);
            assert_eq!(ex & WS_EX_CLIENTEDGE.0, 0);
            assert_ne!(ex & WS_EX_TOOLWINDOW.0, 0);
            assert_ne!(ex & WS_EX_NOACTIVATE.0, 0);
            assert_ne!(
                ex & WS_EX_LAYERED.0,
                0,
                "OSD must include WS_EX_LAYERED alongside WS_EX_TRANSPARENT for real cross-process click-through"
            );
            assert_ne!(ex & WS_EX_TRANSPARENT.0, 0);
            assert_ne!(ex & WS_EX_TOPMOST.0, 0);

            // LWA_ALPHA=255 must be initialized so the layered DwmEnableBlurBehindWindow HWND
            // stays 100% visible (not uninitialized 0-alpha invisible on Win11 Build 26200).
            let mut alpha: u8 = 0;
            let mut lwa_flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
            assert!(
                GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut lwa_flags))
                    .is_ok(),
                "GetLayeredWindowAttributes must succeed after style_osd_window"
            );
            assert_eq!(alpha, 255);
            assert_ne!(lwa_flags.0 & LWA_ALPHA.0, 0);

            // Mouse activation, hit-testing, and WM_SETFOCUS must all be hard-blocked on OSD
            assert_eq!(
                SendMessageW(hwnd, WM_MOUSEACTIVATE, WPARAM(0), LPARAM(0)).0,
                MA_NOACTIVATEANDEAT as isize
            );
            assert_eq!(
                SendMessageW(hwnd, WM_NCHITTEST, WPARAM(0), LPARAM(0)).0,
                HTTRANSPARENT as isize
            );
            assert_eq!(
                SendMessageW(hwnd, WM_SETFOCUS, WPARAM(0), LPARAM(0)).0,
                0
            );
        }
    }

    #[test]
    fn appbar_rect_anchors_to_primary_monitor_bottom_without_stacking() {
        let mon = PixelRect::new(0, 0, 3840, 1600);
        let dock_96 = compute_appbar_rect(mon, 96, BarMode::Dock);
        assert_eq!(dock_96, PixelRect::new(0, 1600 - 67, 3840, 1600));
        assert_eq!(
            resolve_bottom_appbar_rect(mon, dock_96.height()),
            PixelRect::new(0, 1533, 3840, 1600)
        );

        let edge_144 = compute_appbar_rect(mon, 144, BarMode::Edge);
        assert_eq!(edge_144, PixelRect::new(0, 1600 - 87, 3840, 1600));
        assert_eq!(
            resolve_bottom_appbar_rect(mon, edge_144.height()),
            PixelRect::new(0, 1513, 3840, 1600)
        );

        // Negative or oversized height clamps cleanly inside monitor bounds
        assert_eq!(resolve_bottom_appbar_rect(mon, -10), PixelRect::new(0, 1600, 3840, 1600));
        assert_eq!(resolve_bottom_appbar_rect(mon, 9999), mon);
    }

    #[test]
    fn top_level_appbar_message_window_reconciliation_retry_dedup_dpi_and_cleanup() {
        let (ev_tx, ev_rx) = mpsc::channel::<ShellAppBarEvent>();
        let mon = PixelRect::new(0, 0, 2560, 1440);
        let fake_state = Arc::new(Mutex::new(FakeShellState {
            monitor: mon,
            dpi: 144, // 150% DPI -> Dock 67*1.5=101px, Edge 58*1.5=87px
            text_scale: 1.0,
            abm_new_results: VecDeque::from([false, true, true]), // 1st ABM_NEW fails -> must retry!
            querypos_bottom_offset: 0,
            ops: Vec::new(),
        }));
        let fake_ops = Box::new(FakeAppBarShellOps {
            state: Arc::clone(&fake_state),
        });

        let mut wnd = AppBarMessageWindow::spawn_with_ops(BarMode::Dock, fake_ops, move |ev| {
            let _ = ev_tx.send(ev);
        })
        .expect("AppBarMessageWindow::spawn_with_ops failed");

        let hwnd = HWND(wnd.hwnd() as *mut _);
        assert_ne!(wnd.hwnd(), 0);
        assert_ne!(wnd.taskbar_created_msg(), 0);

        unsafe {
            assert!(IsWindow(hwnd).as_bool(), "window must exist while running");
            assert!(!IsWindowVisible(hwnd).as_bool(), "window must remain hidden");

            // Must be top-level (GetParent == null and ancestor parent == desktop, never HWND_MESSAGE)
            let parent_is_null = GetParent(hwnd).map(|p| p.0.is_null()).unwrap_or(true);
            assert!(parent_is_null, "window must have no parent (top-level)");
            assert_eq!(
                GetAncestor(hwnd, GA_PARENT),
                GetDesktopWindow(),
                "window must be a top-level desktop child, never HWND_MESSAGE"
            );

            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            assert_ne!(ex_style & WS_EX_TOOLWINDOW.0, 0, "must have WS_EX_TOOLWINDOW");
            assert_ne!(ex_style & WS_EX_NOACTIVATE.0, 0, "must have WS_EX_NOACTIVATE");

            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            assert_eq!(style & WS_CHILD.0, 0, "must not have WS_CHILD");
            assert_eq!(style & WS_VISIBLE.0, 0, "must not have WS_VISIBLE");

            // Initial ABM_NEW returned false -> no QueryPos/SetPos yet
            assert_eq!(fake_state.lock().unwrap().ops, vec![FakeOp::AbmNew(false)]);
            fake_state.lock().unwrap().ops.clear();

            // Next reconciliation retries ABM_NEW (which now succeeds) and reserves Dock 101px at 144 DPI
            PostMessageW(
                hwnd,
                WM_APPBAR_CALLBACK,
                WPARAM(ABN_POSCHANGED as usize),
                LPARAM(0),
            )
            .unwrap();
            assert_eq!(
                ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                ShellAppBarEvent::PositionChanged
            );
            let dock_144 = PixelRect::new(0, 1440 - 101, 2560, 1440);
            assert_eq!(
                fake_state.lock().unwrap().ops,
                vec![
                    FakeOp::AbmNew(true),
                    FakeOp::AbmQueryPos(dock_144),
                    FakeOp::AbmSetPos(dock_144),
                ]
            );
            fake_state.lock().unwrap().ops.clear();

            // Repeated ABN_POSCHANGED with identical resolved rect deduplicates ABM_SETPOS
            PostMessageW(
                hwnd,
                WM_APPBAR_CALLBACK,
                WPARAM(ABN_POSCHANGED as usize),
                LPARAM(0),
            )
            .unwrap();
            assert_eq!(
                ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                ShellAppBarEvent::PositionChanged
            );
            assert_eq!(
                fake_state.lock().unwrap().ops,
                vec![FakeOp::AbmQueryPos(dock_144)]
            );
            fake_state.lock().unwrap().ops.clear();

            // ABN_POSCHANGED where hidden Shell_TrayWnd shifts QueryPos rc.bottom up by 40px
            // MUST NOT stack vertically — resolved rect stays anchored to primary monitor bottom (1440)!
            fake_state.lock().unwrap().querypos_bottom_offset = 40;
            PostMessageW(
                hwnd,
                WM_APPBAR_CALLBACK,
                WPARAM(ABN_POSCHANGED as usize),
                LPARAM(0),
            )
            .unwrap();
            assert_eq!(
                ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                ShellAppBarEvent::PositionChanged
            );
            assert_eq!(
                fake_state.lock().unwrap().ops,
                vec![FakeOp::AbmQueryPos(PixelRect::new(0, 1440 - 101, 2560, 1400))]
            );
            fake_state.lock().unwrap().querypos_bottom_offset = 0;
            fake_state.lock().unwrap().ops.clear();

            // Live mode update to Edge switches height to 58 * 1.5 = 87px
            wnd.update_mode(BarMode::Edge);
            assert_eq!(
                ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                ShellAppBarEvent::PositionChanged
            );
            let edge_144 = PixelRect::new(0, 1440 - 87, 2560, 1440);
            assert_eq!(
                fake_state.lock().unwrap().ops,
                vec![FakeOp::AbmQueryPos(edge_144), FakeOp::AbmSetPos(edge_144)]
            );
            fake_state.lock().unwrap().ops.clear();

            // WM_DPICHANGED propagates wparam DPI (192 = 200%) -> Edge 58 * 2 = 116px even while fake DPI is 144
            let suggested = RECT::default();
            let _ = SendMessageW(
                hwnd,
                WM_DPICHANGED,
                WPARAM((192 << 16) | 192),
                LPARAM(&suggested as *const RECT as isize),
            );
            assert_eq!(
                ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                ShellAppBarEvent::DpiChanged(192)
            );
            let edge_192 = PixelRect::new(0, 1440 - 116, 2560, 1440);
            assert_eq!(
                fake_state.lock().unwrap().ops,
                vec![FakeOp::AbmQueryPos(edge_192), FakeOp::AbmSetPos(edge_192)]
            );
            fake_state.lock().unwrap().ops.clear();

            // ABN_FULLSCREENAPP emits FullscreenHint without mutating AppBar
            PostMessageW(
                hwnd,
                WM_APPBAR_CALLBACK,
                WPARAM(ABN_FULLSCREENAPP as usize),
                LPARAM(1),
            )
            .unwrap();
            assert_eq!(
                ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                ShellAppBarEvent::FullscreenHint(true)
            );
            assert!(fake_state.lock().unwrap().ops.is_empty());

            // WM_DISPLAYCHANGE reconciles AppBar and emits DisplayChanged
            PostMessageW(hwnd, WM_DISPLAYCHANGE, WPARAM(32), LPARAM(0)).unwrap();
            assert_eq!(
                ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                ShellAppBarEvent::DisplayChanged
            );
            assert_eq!(
                fake_state.lock().unwrap().ops,
                vec![FakeOp::AbmQueryPos(edge_144), FakeOp::AbmSetPos(edge_144)]
            );
            fake_state.lock().unwrap().ops.clear();

            // WM_DWMCOMPOSITIONCHANGED emits DwmCompositionChanged without mutating AppBar
            PostMessageW(hwnd, WM_DWMCOMPOSITIONCHANGED, WPARAM(0), LPARAM(0)).unwrap();
            assert_eq!(
                ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                ShellAppBarEvent::DwmCompositionChanged
            );
            assert!(fake_state.lock().unwrap().ops.is_empty());

            // TaskbarCreated re-hides native taskbars and forces ABM_NEW + QueryPos + SetPos
            PostMessageW(hwnd, wnd.taskbar_created_msg(), WPARAM(0), LPARAM(0)).unwrap();
            assert_eq!(
                ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                ShellAppBarEvent::TaskbarCreated
            );
            assert_eq!(
                fake_state.lock().unwrap().ops,
                vec![
                    FakeOp::HideNative,
                    FakeOp::AbmNew(true),
                    FakeOp::AbmQueryPos(edge_144),
                    FakeOp::AbmSetPos(edge_144),
                ]
            );
            fake_state.lock().unwrap().ops.clear();
        }

        wnd.stop();
        assert_eq!(fake_state.lock().unwrap().ops, vec![FakeOp::AbmRemove]);
        unsafe {
            assert!(
                !IsWindow(hwnd).as_bool(),
                "window must be cleanly destroyed after stop()"
            );
        }
    }

    #[test]
    fn chained_panic_restore_helper_delegates_and_never_double_panics() {
        let order = std::cell::RefCell::new(Vec::new());
        invoke_chained_panic_restore(
            || order.borrow_mut().push("restore"),
            || order.borrow_mut().push("prev"),
        );
        assert_eq!(*order.borrow(), vec!["restore", "prev"]);

        let mut prev_called = false;
        invoke_chained_panic_restore(
            || panic!("simulated panic inside restore"),
            || prev_called = true,
        );
        assert!(
            prev_called,
            "previous panic hook must still execute when restore panics"
        );
    }

    #[test]
    fn primary_monitor_dpi_returns_valid_dpi() {
        let dpi = primary_monitor_dpi();
        assert!(dpi >= 96, "expected DPI >= 96, got {dpi}");
    }

    #[test]
    fn win_key_state_machine_lone_tap_repeat_and_stray_keyup() {
        let mut sm = WinKeyStateMachine::new();
        let lwin = VK_LWIN.0;
        let rwin = VK_RWIN.0;

        // Stray keyups from idle return None and keep idle state
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(rwin, KeyTransition::Up, 0), WinKeyAction::None);
        assert!(!sm.is_any_win_down());

        // Lone LWin tap
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert!(sm.is_any_win_down());
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::ToggleStart);
        assert!(!sm.is_any_win_down());

        // Lone RWin tap
        assert_eq!(sm.on_key_event(rwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(rwin, KeyTransition::Up, 0), WinKeyAction::ToggleStart);
        assert!(!sm.is_any_win_down());

        // Lone LWin held with OS key auto-repeat still emits ToggleStart on release
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::ToggleStart);
        assert!(!sm.is_any_win_down());
    }

    #[test]
    fn win_key_state_machine_preserves_os_chords_and_repeat_after_combo() {
        let mut sm = WinKeyStateMachine::new();
        let lwin = VK_LWIN.0;
        let rwin = VK_RWIN.0;

        // Standard forwarded Win+<key> shortcuts: Win+D/R/Tab forward chord, Win+E emits OpenExplorer, Win+V emits ToggleClipboard, Win+L emits LockWorkstation
        for vk in [0x44u16, 0x52, 0x09] {
            assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
            assert_eq!(sm.on_key_event(vk, KeyTransition::Down, 0), WinKeyAction::None);
            assert_eq!(sm.on_key_event(vk, KeyTransition::Up, 0), WinKeyAction::None);
            assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::None);
        }
        // Story 4.3: Win+V is enabled in HOTKEY_MASK_DEFAULT and emits ToggleClipboard
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(0x56u16, KeyTransition::Down, 0),
            WinKeyAction::ToggleClipboard
        );
        assert_eq!(sm.on_key_event(0x56u16, KeyTransition::Up, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::None);
        // Story 2.1: Win+E is enabled in HOTKEY_MASK_DEFAULT and emits OpenExplorer
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(0x45u16, KeyTransition::Down, 0),
            WinKeyAction::OpenExplorer
        );
        assert_eq!(sm.on_key_event(0x45u16, KeyTransition::Up, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::None);
        // Pure Win+L emits LockWorkstation and clears held state immediately
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(0x4Cu16, KeyTransition::Down, 0),
            WinKeyAction::LockWorkstation
        );
        assert!(!sm.is_any_win_down());
        assert_eq!(sm.on_key_event(0x4Cu16, KeyTransition::Up, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::None);

        // Win+Shift+S
        let shift = 0xA0u16; // VK_LSHIFT
        let key_s = 0x53u16;
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(shift, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(key_s, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(key_s, KeyTransition::Up, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(shift, KeyTransition::Up, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::None);

        // LWin released before R Up
        let key_r = 0x52u16;
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(key_r, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(key_r, KeyTransition::Up, 0), WinKeyAction::None);

        // LWin auto-repeat AFTER R Down must NEVER clear combo_used
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(key_r, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(key_r, KeyTransition::Up, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::None);

        // Next lone Win tap after chords succeeds cleanly
        assert_eq!(sm.on_key_event(rwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(rwin, KeyTransition::Up, 0), WinKeyAction::ToggleStart);
    }

    #[test]
    fn win_key_state_machine_ignores_injected_and_dummy_mask_and_handles_dual_win() {
        use windows::Win32::UI::WindowsAndMessaging::{LLKHF_INJECTED, LLKHF_LOWER_IL_INJECTED};

        assert_eq!(LLKHF_INJECTED_FLAG, LLKHF_INJECTED.0);
        assert_eq!(LLKHF_LOWER_IL_INJECTED_FLAG, LLKHF_LOWER_IL_INJECTED.0);

        let mut sm = WinKeyStateMachine::new();
        let lwin = VK_LWIN.0;
        let rwin = VK_RWIN.0;
        let idle = PhysicalKeySnapshot::default();

        // TestBar's own tagged injected Win events (TESTBAR_INJECTED_EXTRA_INFO) bypass cleanly
        for inj_flag in [LLKHF_INJECTED_FLAG, LLKHF_LOWER_IL_INJECTED_FLAG] {
            let dec_down = sm.on_ll_key_event(
                lwin,
                KeyTransition::Down,
                inj_flag,
                TESTBAR_INJECTED_EXTRA_INFO,
                idle,
                false,
            );
            assert_eq!(dec_down, WinHookDecision::PASS);
            assert!(!sm.is_any_win_down());
            let dec_up = sm.on_ll_key_event(
                lwin,
                KeyTransition::Up,
                inj_flag,
                TESTBAR_INJECTED_EXTRA_INFO,
                idle,
                false,
            );
            assert_eq!(dec_up, WinHookDecision::PASS);
        }

        // External untagged injected Win taps (e.g. Start11 / PowerToys / drivers) MUST be
        // swallowed by Hold-and-Forward so they never leak native Windows 11 Start!
        for inj_flag in [LLKHF_INJECTED_FLAG, LLKHF_LOWER_IL_INJECTED_FLAG] {
            let dec_down = sm.on_ll_key_event(lwin, KeyTransition::Down, inj_flag, 0, idle, false);
            assert_eq!(dec_down, WinHookDecision::SWALLOW);
            assert!(sm.is_any_win_down());
            let dec_up = sm.on_ll_key_event(lwin, KeyTransition::Up, inj_flag, 0, idle, false);
            assert!(dec_up.swallow);
            assert_eq!(dec_up.action, WinKeyAction::ToggleStart);
            assert!(!sm.is_any_win_down());
        }

        // Injected non-Win keys and 0xE8 mask key during a real lone Win hold do NOT poison it
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(0x45, KeyTransition::Down, LLKHF_INJECTED_FLAG),
            WinKeyAction::None
        );
        assert_eq!(
            sm.on_key_event(0x45, KeyTransition::Down, LLKHF_LOWER_IL_INJECTED_FLAG),
            WinKeyAction::None
        );
        assert_eq!(
            sm.on_key_event(VK_DUMMY_MASK, KeyTransition::Down, 0),
            WinKeyAction::None
        );
        assert_eq!(
            sm.on_key_event(VK_DUMMY_MASK, KeyTransition::Up, 0),
            WinKeyAction::None
        );
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::ToggleStart);

        // Dual-Win overlapping chords in every release order never trigger ToggleStart
        let dual_sequences = [
            [(lwin, KeyTransition::Down), (rwin, KeyTransition::Down), (lwin, KeyTransition::Up), (rwin, KeyTransition::Up)],
            [(lwin, KeyTransition::Down), (rwin, KeyTransition::Down), (rwin, KeyTransition::Up), (lwin, KeyTransition::Up)],
            [(rwin, KeyTransition::Down), (lwin, KeyTransition::Down), (rwin, KeyTransition::Up), (lwin, KeyTransition::Up)],
            [(rwin, KeyTransition::Down), (lwin, KeyTransition::Down), (lwin, KeyTransition::Up), (rwin, KeyTransition::Up)],
        ];
        for seq in dual_sequences {
            for (vk, tr) in seq {
                assert_eq!(sm.on_key_event(vk, tr, 0), WinKeyAction::None);
            }
            assert!(!sm.is_any_win_down());
            // State is never wedged: subsequent lone Win tap succeeds immediately
            assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, 0), WinKeyAction::None);
            assert_eq!(sm.on_key_event(lwin, KeyTransition::Up, 0), WinKeyAction::ToggleStart);
        }
    }

    #[test]
    fn hook_event_channel_burst_drop_fifo_drain_panic_survival_and_disconnect() {
        // 1. Burst > 64 events while receiver is not yet draining
        let channel = HookEventChannel::new();
        assert_eq!(HOOK_EVENT_CHANNEL_CAPACITY, 64);
        let producer = channel.sender();

        for i in 0..HOOK_EVENT_CHANNEL_CAPACITY {
            assert_eq!(
                producer.try_send(ShellHookEvent::GlobalMouseDown(i as i32, i as i32)),
                HookEnqueueResult::Sent
            );
        }
        assert_eq!(producer.dropped_count(), 0);

        // Excess events return DroppedFull immediately without blocking and increment dropped_count
        let excess = 25usize;
        for i in 0..excess {
            assert_eq!(
                producer.try_send(ShellHookEvent::GlobalMouseDown(1000 + i as i32, 0)),
                HookEnqueueResult::DroppedFull
            );
        }
        assert_eq!(producer.dropped_count(), excess as u64);
        assert_eq!(channel.dropped_count(), excess as u64);

        // Spawn worker to drain all 64 buffered events in exact FIFO order + blocking EmergencyRestore
        let drained = Arc::new(Mutex::new(Vec::new()));
        let drained_clone = Arc::clone(&drained);
        let (worker_sender, worker_handle) = channel.spawn_worker(move |ev| {
            drained_clone.lock().unwrap().push(ev);
        });

        // Post-unhook critical delivery via send_blocking succeeds even after a full burst
        worker_sender
            .send_blocking(ShellHookEvent::EmergencyRestore)
            .expect("send_blocking should deliver EmergencyRestore");

        drop(producer);
        drop(worker_sender);
        worker_handle
            .join()
            .expect("worker thread must exit cleanly when all senders drop");

        let events = drained.lock().unwrap();
        assert_eq!(events.len(), HOOK_EVENT_CHANNEL_CAPACITY + 1);
        for i in 0..HOOK_EVENT_CHANNEL_CAPACITY {
            assert_eq!(events[i], ShellHookEvent::GlobalMouseDown(i as i32, i as i32));
        }
        assert_eq!(events[HOOK_EVENT_CHANNEL_CAPACITY], ShellHookEvent::EmergencyRestore);

        // 2. Worker survives a panicking callback via catch_unwind and continues draining
        let panic_channel = HookEventChannel::new();
        let after_panic = Arc::new(Mutex::new(Vec::new()));
        let after_panic_clone = Arc::clone(&after_panic);
        let (tx, jh) = panic_channel.spawn_worker(move |ev| {
            if ev == ShellHookEvent::GlobalMouseDown(-1, -1) {
                panic!("simulated worker callback panic");
            }
            after_panic_clone.lock().unwrap().push(ev);
        });
        assert_eq!(tx.try_send(ShellHookEvent::ToggleStart), HookEnqueueResult::Sent);
        assert_eq!(
            tx.try_send(ShellHookEvent::GlobalMouseDown(-1, -1)),
            HookEnqueueResult::Sent
        );
        assert_eq!(
            tx.try_send(ShellHookEvent::EmergencyRestore),
            HookEnqueueResult::Sent
        );
        drop(tx);
        jh.join().expect("worker must survive panicking callback");
        assert_eq!(
            *after_panic.lock().unwrap(),
            vec![ShellHookEvent::ToggleStart, ShellHookEvent::EmergencyRestore]
        );

        // 3. Disconnected receiver returns Disconnected on try_send and Err on send_blocking
        let (dead_sender, rx) = HookEventChannel::new().into_parts();
        drop(rx);
        assert_eq!(
            dead_sender.try_send(ShellHookEvent::ToggleStart),
            HookEnqueueResult::Disconnected
        );
        assert_eq!(
            dead_sender.send_blocking(ShellHookEvent::EmergencyRestore),
            Err(ShellHookEvent::EmergencyRestore)
        );

        // 4. with_capacity(0) clamps to capacity 1 so try_send is never degenerate
        let (cap0_tx, cap0_rx) = HookEventChannel::with_capacity(0).into_parts();
        assert_eq!(
            cap0_tx.try_send(ShellHookEvent::ToggleStart),
            HookEnqueueResult::Sent
        );
        assert_eq!(
            cap0_tx.try_send(ShellHookEvent::ToggleStart),
            HookEnqueueResult::DroppedFull
        );
        assert_eq!(cap0_tx.dropped_count(), 1);
        assert_eq!(cap0_rx.recv().unwrap(), ShellHookEvent::ToggleStart);
    }

    #[test]
    fn win_key_state_machine_realistic_flags_rollover_altdown_and_reconcile() {
        use windows::Win32::UI::WindowsAndMessaging::{
            LLKHF_ALTDOWN, LLKHF_EXTENDED, LLKHF_INJECTED, LLKHF_LOWER_IL_INJECTED, LLKHF_UP,
        };

        assert_eq!(LLKHF_ALTDOWN_FLAG, LLKHF_ALTDOWN.0);
        let ext = LLKHF_EXTENDED.0;
        let up = LLKHF_UP.0;
        let alt = LLKHF_ALTDOWN.0;
        let inj = LLKHF_INJECTED.0;
        let low_inj = LLKHF_LOWER_IL_INJECTED.0;

        let mut sm = WinKeyStateMachine::new();
        let lwin = VK_LWIN.0;
        let rwin = VK_RWIN.0;
        let key_a = 0x41u16;
        let key_l = 0x4Cu16;

        // Realistic Win32 flags: LLKHF_EXTENDED on down, LLKHF_EXTENDED | LLKHF_UP on up
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, ext), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(lwin, KeyTransition::Up, ext | up),
            WinKeyAction::ToggleStart
        );

        // Combined injected bitmasks: non-Win injected keys and TestBar's own tagged injected LWin UP are ignored
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, ext), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(key_a, KeyTransition::Down, ext | inj),
            WinKeyAction::None
        );
        assert_eq!(
            sm.on_ll_key_event(
                lwin,
                KeyTransition::Up,
                ext | up | inj,
                TESTBAR_INJECTED_EXTRA_INFO,
                PhysicalKeySnapshot::default(),
                false,
            ),
            WinHookDecision::PASS
        );
        assert_eq!(
            sm.on_key_event(key_a, KeyTransition::Down, up | low_inj),
            WinKeyAction::None
        );
        assert_eq!(
            sm.on_key_event(lwin, KeyTransition::Up, ext | up),
            WinKeyAction::ToggleStart
        );

        // Typing rollover: A Down -> LWin Down -> A Up -> LWin Up still triggers ToggleStart
        assert_eq!(sm.on_key_event(key_a, KeyTransition::Down, 0), WinKeyAction::None);
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, ext), WinKeyAction::None);
        assert_eq!(sm.on_key_event(key_a, KeyTransition::Up, up), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(lwin, KeyTransition::Up, ext | up),
            WinKeyAction::ToggleStart
        );

        // Alt+Win via LLKHF_ALTDOWN on Win Down or Win Up never triggers ToggleStart
        assert_eq!(
            sm.on_key_event(lwin, KeyTransition::Down, ext | alt),
            WinKeyAction::None
        );
        assert_eq!(
            sm.on_key_event(lwin, KeyTransition::Up, ext | up | alt),
            WinKeyAction::None
        );
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, ext), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(lwin, KeyTransition::Up, ext | up | alt),
            WinKeyAction::None
        );

        // Forwarded chord (Win+D) whose LWin Up is lost on UAC/Secure Desktop -> reconcile_physical_win_keys clears stuck state
        let key_d = 0x44u16;
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, ext), WinKeyAction::None);
        assert_eq!(sm.on_key_event(key_d, KeyTransition::Down, 0), WinKeyAction::None);
        assert!(sm.is_any_win_down());
        assert!(sm.is_win_forwarded());
        sm.reconcile_physical_win_keys(false, false);
        assert!(!sm.is_any_win_down());
        assert!(!sm.is_win_forwarded());

        // Win+L immediately triggers LockWorkstation and resets Win state cleanly for post-unlock taps
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, ext), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(key_l, KeyTransition::Down, 0),
            WinKeyAction::LockWorkstation
        );
        assert!(!sm.is_any_win_down());

        // Both LWin and RWin immediately work again after reconciliation
        assert_eq!(sm.on_key_event(lwin, KeyTransition::Down, ext), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(lwin, KeyTransition::Up, ext | up),
            WinKeyAction::ToggleStart
        );
        assert_eq!(sm.on_key_event(rwin, KeyTransition::Down, ext), WinKeyAction::None);
        assert_eq!(
            sm.on_key_event(rwin, KeyTransition::Up, ext | up),
            WinKeyAction::ToggleStart
        );
    }

    #[test]
    fn hold_and_forward_rapid_taps_chords_win_l_modifier_first_elevated_and_mouse_gate() {
        use windows::Win32::UI::WindowsAndMessaging::{
            LLKHF_ALTDOWN, LLKHF_EXTENDED, LLKHF_INJECTED, LLKHF_UP, WM_MOUSEMOVE,
        };

        assert_eq!(LLKHF_EXTENDED_FLAG, LLKHF_EXTENDED.0);

        struct HookTlsResetGuard;
        impl Drop for HookTlsResetGuard {
            fn drop(&mut self) {
                let _ = HOOK_EVENT_SENDER.try_with(|slot| {
                    if let Ok(mut g) = slot.try_borrow_mut() {
                        *g = None;
                    }
                });
                let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
            }
        }
        let _reset = HookTlsResetGuard;

        let ext = LLKHF_EXTENDED.0;
        let up = LLKHF_UP.0;
        let alt = LLKHF_ALTDOWN.0;
        let inj = LLKHF_INJECTED.0;
        let lwin = VK_LWIN.0 as u32;
        let rwin = VK_RWIN.0 as u32;
        let key_d = 0x44u32;
        let key_e = 0x45u32;
        let key_r = 0x52u32;
        let key_l = 0x4Cu32;
        let key_s = 0x53u32;
        let key_tab = 0x09u32;
        let key_lshift = 0xA0u32;
        let key_right = 0x27u32; // VK_RIGHT (extended!)
        let key_up = 0x26u32; // VK_UP (extended!)

        let (sender, rx) = HookEventChannel::with_capacity(16).into_parts();
        HOOK_WIN_KEY_STATE.with(|c| c.set(WinKeyStateMachine::new()));
        HOOK_EVENT_SENDER.with(|slot| *slot.borrow_mut() = Some(sender.clone()));

        let idle_phys = || PhysicalKeySnapshot::default();
        let forwarded: RefCell<Vec<(u16, u16, u16, u32)>> = RefCell::new(Vec::new());
        let ok_forward = |win_vk: u16, key_vk: u16, scan: u16, flags: u32| -> bool {
            forwarded.borrow_mut().push((win_vk, key_vk, scan, flags));
            true
        };
        let blocked_forward = |win_vk: u16, key_vk: u16, scan: u16, flags: u32| -> bool {
            forwarded.borrow_mut().push((win_vk, key_vk, scan, flags));
            false
        };

        // 1. Rapid 1x, 2x, 3x, 5x taps (LWin + RWin + OS key-repeat):
        //    EVERY physical DOWN, repeat DOWN, and physical UP is SWALLOWED (true),
        //    ZERO SendInput chord forwards happen -> win32k NEVER sees Win!
        for (idx, vk) in [lwin, lwin, lwin, rwin, lwin].into_iter().enumerate() {
            assert!(
                dispatch_ll_keyboard_event_ex(WM_KEYDOWN, vk, 0x5B, ext, 0, false, idle_phys, ok_forward),
                "tap #{idx} physical Win KEYDOWN must be swallowed"
            );
            if idx == 1 {
                // OS auto-repeat while held (note: GetAsyncKeyState is 0 because Win DOWN was swallowed!)
                assert!(
                    dispatch_ll_keyboard_event_ex(WM_KEYDOWN, vk, 0x5B, ext, 0, false, idle_phys, ok_forward),
                    "auto-repeat Win KEYDOWN while unforwarded must stay swallowed"
                );
            }
            assert!(
                dispatch_ll_keyboard_event_ex(WM_KEYUP, vk, 0x5B, ext | up, 0, false, idle_phys, ok_forward),
                "tap #{idx} physical Win KEYUP must be swallowed"
            );
            assert_eq!(rx.try_recv().unwrap(), ShellHookEvent::ToggleStart);
        }
        assert!(
            forwarded.borrow().is_empty(),
            "lone rapid taps must invoke ZERO SendInput calls"
        );

        // 2. Win+L: swallows LWin DOWN + 'L' DOWN, enqueues LockWorkstation, zero SendInput!
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, lwin, 0x5B, ext, 0, false, idle_phys, ok_forward
        ));
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, key_l, 0x26, 0, 0, false, idle_phys, ok_forward
        ));
        assert_eq!(rx.try_recv().unwrap(), ShellHookEvent::LockWorkstation);
        assert!(forwarded.borrow().is_empty());
        // Stray L key-up passes harmlessly; orphan Win KEYUP after reset is swallowed and
        // masked with [0xE8 down, 0xE8 up, LWin up] so Windows never pops native Start;
        // next lone Win tap works immediately.
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYUP, key_l, 0x26, up, 0, false, idle_phys, ok_forward
        ));
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYUP, lwin, 0x5B, ext | up, 0, false, idle_phys, ok_forward
        ));
        assert!(forwarded.borrow().is_empty());
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, lwin, 0x5B, ext, 0, false, idle_phys, ok_forward
        ));
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYUP, lwin, 0x5B, ext | up, 0, false, idle_phys, ok_forward
        ));
        assert_eq!(rx.try_recv().unwrap(), ShellHookEvent::ToggleStart);

        // 2b. Story 2.1: Win+E is enabled by default — swallows LWin DOWN + 'E' DOWN,
        //     enqueues OpenExplorer without forwarding native Win+E to Windows Explorer!
        forwarded.borrow_mut().clear();
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, lwin, 0x5B, ext, 0, false, idle_phys, ok_forward
        ));
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, key_e, 0x12, 0, 0, false, idle_phys, ok_forward
        ));
        assert_eq!(rx.try_recv().unwrap(), ShellHookEvent::OpenExplorer);
        assert!(forwarded.borrow().is_empty());
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYUP, key_e, 0x12, up, 0, false, idle_phys, ok_forward
        ));
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYUP, lwin, 0x5B, ext | up, 0, false, idle_phys, ok_forward
        ));

        // 3. Win+D, Win+R, Win+Tab, Win+Right -> Win+Up (extended arrows!), Win+Shift+S (Win-first):
        //    First non-Win key atomically forwards [LWin DOWN, key DOWN] and swallows physical key DOWN;
        //    re-entrant TESTBAR_INJECTED_EXTRA_INFO events pass untouched; subsequent keys & physical Win UP pass through!
        for (vk, scan, flg) in [
            (key_d, 0x20u16, 0u32),
            (key_r, 0x13u16, 0u32),
            (key_tab, 0x0Fu16, 0u32),
            (key_right, 0x4Du16, ext),
        ] {
            forwarded.borrow_mut().clear();
            assert!(dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, lwin, 0x5B, ext, 0, false, idle_phys, ok_forward
            ));
            // Physical non-Win key DOWN triggers atomic forward and is swallowed (not duplicated)
            assert!(dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, vk, scan, flg, 0, false, idle_phys, ok_forward
            ));
            assert_eq!(*forwarded.borrow(), vec![(VK_LWIN.0, vk as u16, scan, flg)]);
            // Simulated re-entrant tagged [LWin DOWN, key DOWN] pass straight through untouched
            assert!(!dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, lwin, 0x5B, ext | inj, TESTBAR_INJECTED_EXTRA_INFO, false, idle_phys, ok_forward
            ));
            assert!(!dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, vk, scan, flg | inj, TESTBAR_INJECTED_EXTRA_INFO, false, idle_phys, ok_forward
            ));
            // Multi-step snap: pressing VK_UP while LWin is STILL held passes straight through (no 2nd forward!)
            if vk == key_right {
                let lwin_held = || PhysicalKeySnapshot {
                    lwin_down: true,
                    rwin_down: false,
                    modifier_down: false,
                };
                assert!(!dispatch_ll_keyboard_event_ex(
                    WM_KEYUP, key_right, 0x4D, ext | up, 0, false, lwin_held, ok_forward
                ));
                assert!(!dispatch_ll_keyboard_event_ex(
                    WM_KEYDOWN, key_up, 0x48, ext, 0, false, lwin_held, ok_forward
                ));
                assert!(!dispatch_ll_keyboard_event_ex(
                    WM_KEYUP, key_up, 0x48, ext | up, 0, false, lwin_held, ok_forward
                ));
                assert_eq!(forwarded.borrow().len(), 1);
            } else {
                assert!(!dispatch_ll_keyboard_event_ex(
                    WM_KEYUP, vk, scan, flg | up, 0, false, idle_phys, ok_forward
                ));
            }
            // Physical LWin UP passes through CallNextHookEx to release Win cleanly in win32k
            assert!(!dispatch_ll_keyboard_event_ex(
                WM_KEYUP, lwin, 0x5B, ext | up, 0, false, idle_phys, ok_forward
            ));
            assert!(rx.try_recv().is_err());
        }

        // Verify build_win_chord_forward_inputs preserves KEYEVENTF_EXTENDEDKEY & tag,
        // and build_tagged_escape_inputs carries VK_ESCAPE + TESTBAR_INJECTED_EXTRA_INFO!
        let arrow_batch = build_win_chord_forward_inputs(VK_LWIN.0, key_right as u16, 0x4D, ext);
        unsafe {
            assert_eq!(arrow_batch[0].Anonymous.ki.wVk, VK_LWIN);
            assert_eq!(arrow_batch[0].Anonymous.ki.wScan, 0x5B);
            assert_eq!(arrow_batch[0].Anonymous.ki.dwFlags, KEYEVENTF_EXTENDEDKEY);
            assert_eq!(arrow_batch[0].Anonymous.ki.dwExtraInfo, TESTBAR_INJECTED_EXTRA_INFO);
            assert_eq!(arrow_batch[1].Anonymous.ki.wVk, VIRTUAL_KEY(key_right as u16));
            assert_eq!(arrow_batch[1].Anonymous.ki.wScan, 0x4D);
            assert_eq!(arrow_batch[1].Anonymous.ki.dwFlags, KEYEVENTF_EXTENDEDKEY);
            assert_eq!(arrow_batch[1].Anonymous.ki.dwExtraInfo, TESTBAR_INJECTED_EXTRA_INFO);

            let esc_batch = build_tagged_escape_inputs();
            assert_eq!(esc_batch[0].Anonymous.ki.wVk, VK_ESCAPE);
            assert_eq!(esc_batch[0].Anonymous.ki.dwExtraInfo, TESTBAR_INJECTED_EXTRA_INFO);
            assert_eq!(esc_batch[1].Anonymous.ki.wVk, VK_ESCAPE);
            assert_eq!(esc_batch[1].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(esc_batch[1].Anonymous.ki.dwExtraInfo, TESTBAR_INJECTED_EXTRA_INFO);
        }

        // 4. Win+Shift+S (Win-first): bare LShift passes through natively WITHOUT forwarding Win yet,
        //    then 'S' atomically forwards [LWin, S] while Shift is already down in win32k!
        forwarded.borrow_mut().clear();
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, lwin, 0x5B, ext, 0, false, idle_phys, ok_forward
        ));
        assert!(
            !dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, key_lshift, 0x2A, 0, 0, false, idle_phys, ok_forward
            ),
            "bare Shift while Win held must pass through without forwarding Win yet"
        );
        assert!(
            forwarded.borrow().is_empty(),
            "no Win DOWN may be forwarded on bare Shift alone"
        );
        let win_shift_held = || PhysicalKeySnapshot {
            lwin_down: true,
            rwin_down: false,
            modifier_down: true,
        };
        assert!(
            dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, key_s, 0x1F, 0, 0, false, win_shift_held, ok_forward
            ),
            "non-modifier 'S' must swallow physical 'S' and forward [LWin, S]"
        );
        assert_eq!(*forwarded.borrow(), vec![(VK_LWIN.0, key_s as u16, 0x1F, 0)]);
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYUP, key_s, 0x1F, up, 0, false, idle_phys, ok_forward
        ));
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYUP, key_lshift, 0x2A, up, 0, false, idle_phys, ok_forward
        ));
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYUP, lwin, 0x5B, ext | up, 0, false, idle_phys, ok_forward
        ));
        assert!(rx.try_recv().is_err());

        // 4b. Grazed/aborted bare modifier while Win held (Win+Shift / Win+Ctrl / Win+Alt released
        //     without pressing a non-modifier key): ZERO Win forwarded (zero native Start!) AND
        //     physical Win UP is swallowed with ZERO TestBar ToggleStart!
        for mod_vk in [0xA0u32, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5] {
            forwarded.borrow_mut().clear();
            assert!(dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, lwin, 0x5B, ext, 0, false, idle_phys, ok_forward
            ));
            assert!(!dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, mod_vk, 0x2A, 0, 0, false, idle_phys, ok_forward
            ));
            assert!(!dispatch_ll_keyboard_event_ex(
                WM_KEYUP, mod_vk, 0x2A, up, 0, false, idle_phys, ok_forward
            ));
            assert!(
                dispatch_ll_keyboard_event_ex(
                    WM_KEYUP, lwin, 0x5B, ext | up, 0, false, idle_phys, ok_forward
                ),
                "unforwarded Win UP after bare modifier {mod_vk:#x} must still be swallowed"
            );
            assert!(
                forwarded.borrow().is_empty(),
                "aborted Win+modifier {mod_vk:#x} must NEVER send Win DOWN to win32k"
            );
            assert!(
                rx.try_recv().is_err(),
                "aborted Win+modifier {mod_vk:#x} must NOT toggle TestBar Start"
            );
        }

        // 5a. LEAK 1 FIX — Modifier-first Shift+Win / Alt+Win released WITHOUT a 3rd key:
        //     SWALLOWS both Win DOWN and Win UP -> ZERO Win forwarded to win32k, ZERO native Start, ZERO TestBar Start!
        forwarded.borrow_mut().clear();
        let mod_held = || PhysicalKeySnapshot {
            lwin_down: false,
            rwin_down: false,
            modifier_down: true,
        };
        assert!(
            dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, lwin, 0x5B, ext, 0, false, mod_held, ok_forward
            ),
            "modifier-first Shift+Win DOWN must be swallowed until a 3rd non-modifier key arrives"
        );
        assert!(
            dispatch_ll_keyboard_event_ex(
                WM_KEYUP, lwin, 0x5B, ext | up, 0, false, idle_phys, ok_forward
            ),
            "aborted modifier-first Shift+Win UP must be swallowed"
        );
        assert!(
            dispatch_ll_keyboard_event_ex(
                WM_SYSKEYDOWN, lwin, 0x5B, ext | alt, 0, false, idle_phys, ok_forward
            ),
            "modifier-first Alt+Win DOWN must be swallowed"
        );
        assert!(
            dispatch_ll_keyboard_event_ex(
                WM_SYSKEYUP, lwin, 0x5B, ext | up | alt, 0, false, idle_phys, ok_forward
            ),
            "aborted modifier-first Alt+Win UP must be swallowed"
        );
        assert!(forwarded.borrow().is_empty());
        assert!(rx.try_recv().is_err());

        // 5b. LEAK 1 FIX — Modifier-first Shift+Win+S: Win DOWN swallowed, then 'S' atomically
        //     forwards [LWin DOWN, 'S' DOWN] while Shift is already held in win32k!
        forwarded.borrow_mut().clear();
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, lwin, 0x5B, ext, 0, false, mod_held, ok_forward
        ));
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, key_s, 0x1F, 0, 0, false, win_shift_held, ok_forward
        ));
        assert_eq!(*forwarded.borrow(), vec![(VK_LWIN.0, key_s as u16, 0x1F, 0)]);
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYUP, key_s, 0x1F, up, 0, false, idle_phys, ok_forward
        ));
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYUP, lwin, 0x5B, ext | up, 0, false, idle_phys, ok_forward
        ));
        assert!(rx.try_recv().is_err());

        // 5c. LEAK 2 FIX — Tagged TESTBAR_INJECTED_EXTRA_INFO (e.g. Win+N) bypasses hook untouched,
        //     while external untagged LLKHF_INJECTED VK_LWIN (Start11/PowerToys/drivers) is SWALLOWED!
        forwarded.borrow_mut().clear();
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, lwin, 0x5B, ext | inj, TESTBAR_INJECTED_EXTRA_INFO, false, idle_phys, ok_forward
        ));
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, b'N' as u32, 0x31, inj, TESTBAR_INJECTED_EXTRA_INFO, false, idle_phys, ok_forward
        ));
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYUP, b'N' as u32, 0x31, inj | up, TESTBAR_INJECTED_EXTRA_INFO, false, idle_phys, ok_forward
        ));
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYUP, lwin, 0x5B, ext | inj | up, TESTBAR_INJECTED_EXTRA_INFO, false, idle_phys, ok_forward
        ));
        assert!(rx.try_recv().is_err());

        assert!(
            dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, lwin, 0x5B, ext | inj, 0, false, idle_phys, ok_forward
            ),
            "external untagged injected LWin DOWN must be swallowed"
        );
        assert!(
            dispatch_ll_keyboard_event_ex(
                WM_KEYUP, lwin, 0x5B, ext | inj | up, 0, false, idle_phys, ok_forward
            ),
            "external untagged injected LWin UP must be swallowed"
        );
        assert_eq!(rx.try_recv().unwrap(), ShellHookEvent::ToggleStart);

        // 6. Stale FG_IS_ELEVATED flag (`fg_elevated = true`) does NOT cause false passthrough
        //    leaks over Windows right after leaving an elevated window; truly elevated windows are
        //    already shielded from Medium-IL hooks by Windows UIPI itself.
        forwarded.borrow_mut().clear();
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, lwin, 0x5B, ext, 0, true, idle_phys, ok_forward
        ));
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYUP, lwin, 0x5B, ext | up, 0, true, idle_phys, ok_forward
        ));
        assert!(forwarded.borrow().is_empty());
        assert_eq!(rx.try_recv().unwrap(), ShellHookEvent::ToggleStart);

        // 6b. UIPI fallback if SendInput unexpectedly returns false during chord forward:
        //     reverts win_forwarded and does NOT swallow the physical key!
        forwarded.borrow_mut().clear();
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, lwin, 0x5B, ext, 0, false, idle_phys, blocked_forward
        ));
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, key_d, 0x20, 0, 0, false, idle_phys, blocked_forward
        ));
        // Physical LWin UP is still swallowed (since win32k never saw Win DOWN) and does NOT open Start (combo_used=true)
        assert!(dispatch_ll_keyboard_event_ex(
            WM_KEYUP, lwin, 0x5B, ext | up, 0, false, idle_phys, blocked_forward
        ));
        assert!(rx.try_recv().is_err());

        // 7. Win + Mouse Click marks combo_used so Win release swallows without opening Start
        for mouse_msg in [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN] {
            assert!(dispatch_ll_keyboard_event_ex(
                WM_KEYDOWN, lwin, 0x5B, ext, 0, false, idle_phys, ok_forward
            ));
            dispatch_ll_mouse_event(mouse_msg, 123, 456, false);
            assert!(dispatch_ll_keyboard_event_ex(
                WM_KEYUP, lwin, 0x5B, ext | up, 0, false, idle_phys, ok_forward
            ));
            assert!(rx.try_recv().is_err());
        }

        // 8. Out-of-range vkCode (> u16::MAX) is ignored safely
        assert!(!dispatch_ll_keyboard_event_ex(
            WM_KEYDOWN, (1u32 << 16) | lwin, 0, ext, 0, false, idle_phys, ok_forward
        ));

        // 9. Mouse dispatch is gated by overlay_open across L/R/M button downs
        dispatch_ll_mouse_event(WM_LBUTTONDOWN, 10, 20, false);
        dispatch_ll_mouse_event(WM_RBUTTONDOWN, 30, 40, false);
        dispatch_ll_mouse_event(WM_MBUTTONDOWN, 50, 60, false);
        assert!(rx.try_recv().is_err());

        dispatch_ll_mouse_event(WM_MOUSEMOVE, 99, 99, true);
        dispatch_ll_mouse_event(WM_LBUTTONDOWN, 10, 20, true);
        dispatch_ll_mouse_event(WM_RBUTTONDOWN, 30, 40, true);
        assert_eq!(rx.try_recv().unwrap(), ShellHookEvent::GlobalMouseDown(10, 20));
        assert_eq!(rx.try_recv().unwrap(), ShellHookEvent::GlobalMouseDown(30, 40));
        dispatch_ll_mouse_event(WM_MBUTTONDOWN, 50, 60, true);
        assert_eq!(rx.try_recv().unwrap(), ShellHookEvent::GlobalMouseDown(50, 60));
    }

    #[test]
    fn parse_text_scale_factor_clamping_and_live_registry_probe() {
        assert!((parse_text_scale_factor(None) - 1.0).abs() < 1e-9);
        assert!((parse_text_scale_factor(Some(0)) - 1.0).abs() < 1e-9);
        assert!((parse_text_scale_factor(Some(50)) - 1.0).abs() < 1e-9);
        assert!((parse_text_scale_factor(Some(100)) - 1.0).abs() < 1e-9);
        assert!((parse_text_scale_factor(Some(140)) - 1.4).abs() < 1e-9);
        assert!((parse_text_scale_factor(Some(175)) - 1.75).abs() < 1e-9);
        assert!((parse_text_scale_factor(Some(225)) - 2.25).abs() < 1e-9);
        assert!((parse_text_scale_factor(Some(400)) - 2.25).abs() < 1e-9);

        let live = windows_text_scale_factor();
        assert!(
            (1.0..=2.25).contains(&live),
            "expected TextScaleFactor in 1.0..=2.25, got {live}"
        );
    }

    #[test]
    fn appbar_message_window_neutralizes_text_scale_factor_and_notifies_on_setting_change() {
        let (ev_tx, ev_rx) = mpsc::channel::<ShellAppBarEvent>();
        let mon = PixelRect::new(0, 0, 2560, 1440);
        let fake_state = Arc::new(Mutex::new(FakeShellState {
            monitor: mon,
            dpi: 96,         // 100% DPI -> AppBar stays crisp 67px Dock / 58px Edge despite 140% TextScaleFactor!
            text_scale: 1.4,
            abm_new_results: VecDeque::from([true]),
            querypos_bottom_offset: 0,
            ops: Vec::new(),
        }));
        let fake_ops = Box::new(FakeAppBarShellOps {
            state: Arc::clone(&fake_state),
        });

        let mut wnd = AppBarMessageWindow::spawn_with_ops(BarMode::Dock, fake_ops, move |ev| {
            let _ = ev_tx.send(ev);
        })
        .expect("spawn_with_ops failed");

        // Dock 67px at 96 DPI (TextScaleFactor neutralized on taskbar)
        let expected_dock = PixelRect::new(0, 1440 - 67, 2560, 1440);
        assert_eq!(
            fake_state.lock().unwrap().ops,
            vec![
                FakeOp::AbmNew(true),
                FakeOp::AbmQueryPos(expected_dock),
                FakeOp::AbmSetPos(expected_dock),
            ]
        );
        fake_state.lock().unwrap().ops.clear();

        // Edge 58px at 96 DPI
        wnd.update_mode(BarMode::Edge);
        assert_eq!(
            ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            ShellAppBarEvent::PositionChanged
        );
        let expected_edge = PixelRect::new(0, 1440 - 58, 2560, 1440);
        assert_eq!(
            fake_state.lock().unwrap().ops,
            vec![FakeOp::AbmQueryPos(expected_edge), FakeOp::AbmSetPos(expected_edge)]
        );
        fake_state.lock().unwrap().ops.clear();

        // Unrelated WM_SETTINGCHANGE (TextScaleFactor unchanged at 1.4) does nothing
        unsafe {
            let hwnd = HWND(wnd.hwnd() as *mut _);
            let _ = SendMessageW(hwnd, WM_SETTINGCHANGE, WPARAM(0), LPARAM(0));
            assert!(fake_state.lock().unwrap().ops.is_empty());
            assert!(ev_rx.try_recv().is_err());

            // Live TextScaleFactor change (1.4 -> 1.75): notifies Start via PositionChanged without changing DPI-only AppBar rect!
            fake_state.lock().unwrap().text_scale = 1.75;
            let _ = SendMessageW(hwnd, WM_SETTINGCHANGE, WPARAM(0), LPARAM(0));
            assert_eq!(
                ev_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                ShellAppBarEvent::PositionChanged
            );
            assert_eq!(
                fake_state.lock().unwrap().ops,
                vec![FakeOp::AbmQueryPos(expected_edge)]
            );
        }

        wnd.stop();
    }

    #[test]
    fn clean_exit_event_roundtrip_and_zero_pid_rejection() {
        assert!(create_clean_exit_event(0).is_err());
        assert!(!signal_clean_exit_event(0));
        assert!(!is_clean_exit_signaled(0));

        let fake_pid = 900_000 + TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed) as u32;
        assert!(!is_clean_exit_signaled(fake_pid));

        let guard = create_clean_exit_event(fake_pid).expect("create_clean_exit_event failed");
        assert_eq!(guard.pid(), fake_pid);
        assert!(!guard.is_signaled());
        assert!(!is_clean_exit_signaled(fake_pid));

        assert!(signal_clean_exit_event(fake_pid));
        assert!(guard.is_signaled());
        assert!(is_clean_exit_signaled(fake_pid));

        drop(guard);
        assert!(!is_clean_exit_signaled(fake_pid));
    }

    #[test]
    fn recovery_workarea_rejects_shrunk_monitor_cli_and_stale_dpi_snapshot() {
        let dir = unique_test_dir("recovery_expanded");
        let path = dir.join("recovery-workarea.json");

        let mon_1440 = PixelRect::new(0, 0, 2560, 1440);
        let stale_1080_wa = PixelRect::new(0, 0, 1920, 1032);

        // Stale 1080p CLI --workarea on an expanded 1440p monitor MUST be rejected (only 2 edges match!)
        assert!(!is_workarea_compatible_with_monitor(stale_1080_wa, mon_1440));
        assert_eq!(
            resolve_recovery_workarea(Some(stale_1080_wa), None, &path, mon_1440, 96),
            None
        );

        // Same 1440p resolution, but DPI changed from 96 -> 144: explicit CLI matching stale 96-DPI disk snapshot is rejected!
        let stale_96_dpi_wa = PixelRect::new(0, 0, 2560, 1392);
        let disk_snap_96 = WorkAreaSnapshot {
            work_area: stale_96_dpi_wa,
            primary_monitor: mon_1440,
            dpi: 96,
        };
        save_workarea_snapshot_to(&path, &disk_snap_96).unwrap();
        assert_eq!(
            resolve_recovery_workarea(Some(stale_96_dpi_wa), None, &path, mon_1440, 144),
            None
        );
        // Matching DPI accepts it cleanly
        assert_eq!(
            resolve_recovery_workarea(Some(stale_96_dpi_wa), None, &path, mon_1440, 96),
            Some(stale_96_dpi_wa)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovery_workarea_uses_prismbar_primary_and_testbar_legacy_fallback() {
        let primary = recovery_workarea_path();
        let legacy = legacy_recovery_workarea_path();
        assert_eq!(
            primary.file_name().and_then(|n| n.to_str()),
            Some("recovery-workarea.json")
        );
        assert_eq!(
            primary
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str()),
            Some("PrismBar")
        );
        assert_eq!(
            legacy
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str()),
            Some("TestBar")
        );

        let dir = unique_test_dir("recovery_prismbar_legacy");
        let primary_path = dir.join("PrismBar").join("recovery-workarea.json");
        let legacy_path = dir.join("TestBar").join("recovery-workarea.json");

        let mon = PixelRect::new(0, 0, 1920, 1080);
        let legacy_wa = PixelRect::new(0, 0, 1920, 1032);
        let primary_wa = PixelRect::new(0, 0, 1920, 1028);

        let legacy_snap = WorkAreaSnapshot {
            work_area: legacy_wa,
            primary_monitor: mon,
            dpi: 96,
        };
        let primary_snap = WorkAreaSnapshot {
            work_area: primary_wa,
            primary_monitor: mon,
            dpi: 96,
        };

        // 1. Missing primary + valid legacy -> resolves legacy TestBar snapshot cleanly
        save_workarea_snapshot_to(&legacy_path, &legacy_snap).unwrap();
        assert_eq!(
            resolve_recovery_workarea_with_fallback(None, None, &primary_path, &legacy_path, mon, 96),
            Some(legacy_wa)
        );

        // 2. Corrupt primary JSON + valid legacy -> resiliently falls back to legacy
        std::fs::create_dir_all(primary_path.parent().unwrap()).unwrap();
        std::fs::write(&primary_path, "{corrupt json").unwrap();
        assert_eq!(
            resolve_recovery_workarea_with_fallback(None, None, &primary_path, &legacy_path, mon, 96),
            Some(legacy_wa)
        );

        // 3. Valid primary overrides legacy TestBar snapshot
        save_workarea_snapshot_to(&primary_path, &primary_snap).unwrap();
        assert_eq!(
            resolve_recovery_workarea_with_fallback(None, None, &primary_path, &legacy_path, mon, 96),
            Some(primary_wa)
        );

        // 4. Both missing/corrupt -> None
        std::fs::write(&primary_path, "nope").unwrap();
        std::fs::write(&legacy_path, "nope").unwrap();
        assert_eq!(
            resolve_recovery_workarea_with_fallback(None, None, &primary_path, &legacy_path, mon, 96),
            None
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_bounds_hit_transparent_and_glide_interpolation() {
        let _z_lock = crate::WIN32_TOPMOST_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        assert_eq!(interpolate_glide_x(100, 300, 0.0), 100);
        assert_eq!(interpolate_glide_x(100, 300, 1.0), 300);
        assert_eq!(interpolate_glide_x(100, 300, 0.5), 275); // cubic ease-out: 1 - 0.5^3 = 0.875 -> 100 + 175
        assert_eq!(interpolate_glide_x(300, 100, 1.5), 100);
        assert_eq!(interpolate_glide_x(300, 100, f64::NAN), 100);

        let hwnd = create_hidden_static_window();
        let _guard = TestWindowGuard {
            hwnd,
            reset_subclass_statics: false,
        };
        let raw = hwnd.0 as isize;

        set_window_bounds_atomic(raw, 200, 180, 420, 260, true);
        unsafe {
            assert!(!IsWindowVisible(hwnd).as_bool());
            let mut r = RECT::default();
            GetWindowRect(hwnd, &mut r).unwrap();
            assert_eq!((r.left, r.top, r.right, r.bottom), (200, 180, 620, 440));

            set_window_hit_transparent(raw, true);
            let ex_on = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            assert_ne!(ex_on & WS_EX_TRANSPARENT.0, 0);

            set_window_hit_transparent(raw, false);
            let ex_off = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            assert_eq!(ex_off & WS_EX_TRANSPARENT.0, 0);
        }
    }

    #[test]
    fn native_start_menu_exe_and_bare_modifier_classification() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_RCONTROL, VK_RMENU, VK_RSHIFT,
        };

        // Strictly matches StartMenuExperienceHost.exe ONLY
        assert!(is_native_start_menu_exe("StartMenuExperienceHost.exe"));
        assert!(is_native_start_menu_exe("startmenuexperiencehost.exe"));
        assert!(is_native_start_menu_exe(
            r"C:\Windows\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"
        ));
        assert!(is_native_start_menu_exe(
            "C:/Windows/SystemApps/StartMenuExperienceHost/STARTMENUEXPERIENCEHOST.EXE"
        ));

        // Strictly rejects Win+N Notifications (ShellExperienceHost), Snipping (ScreenClippingHost), Search, etc.
        for non_start in [
            "",
            "   ",
            "ShellExperienceHost.exe",
            r"C:\Windows\SystemApps\ShellExperienceHost_cw5n1h2txyewy\ShellExperienceHost.exe",
            r"C:\Windows\SystemApps\ScreenClippingHost\ScreenClippingHost.exe",
            r"C:\Windows\SystemApps\SearchHost\SearchHost.exe",
            r"C:\Windows\explorer.exe",
            r"C:\Apps\TestBar\TestBar-v2.exe",
        ] {
            assert!(
                !is_native_start_menu_exe(non_start),
                "{non_start:?} must NOT be suppressed as StartMenuExperienceHost.exe"
            );
        }

        // Bare modifiers match all 9 Win32 Shift/Ctrl/Alt VK codes and reject Win/letter/arrow keys
        for m in [
            VK_SHIFT.0,
            VK_CONTROL.0,
            VK_MENU.0,
            VK_LSHIFT.0,
            VK_RSHIFT.0,
            VK_LCONTROL.0,
            VK_RCONTROL.0,
            VK_LMENU.0,
            VK_RMENU.0,
        ] {
            assert!(is_bare_modifier_vk(m), "VK {m:#x} must be bare modifier");
        }
        for non_mod in [VK_LWIN.0, VK_RWIN.0, b'S' as u16, b'L' as u16, 0x25u16, 0x09u16] {
            assert!(!is_bare_modifier_vk(non_mod), "VK {non_mod:#x} must NOT be bare modifier");
        }
    }

    #[test]
    fn desktop_activity_event_filter_and_condvar_wait_or_timeout() {
        // Foreground & minimize always wake
        assert!(is_desktop_activity_event(EVENT_SYSTEM_FOREGROUND, 0, 0, false));
        assert!(is_desktop_activity_event(EVENT_SYSTEM_MINIMIZESTART, 0, 0, false));
        assert!(is_desktop_activity_event(EVENT_SYSTEM_MINIMIZEEND, 0, 0, false));

        // Object lifecycle strictly filtered to top-level OBJID_WINDOW + CHILDID_SELF
        for ev in [
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_DESTROY,
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_HIDE,
        ] {
            assert!(is_desktop_activity_event(ev, OBJID_WINDOW, CHILDID_SELF, false));
            assert!(!is_desktop_activity_event(ev, OBJID_WINDOW, CHILDID_SELF, true));
            assert!(!is_desktop_activity_event(ev, -8, CHILDID_SELF, false)); // OBJID_CARET
            assert!(!is_desktop_activity_event(ev, -4, CHILDID_SELF, false)); // OBJID_CLIENT
            assert!(!is_desktop_activity_event(ev, OBJID_WINDOW, 1, false)); // non-self child
        }
        assert!(is_desktop_activity_event(
            EVENT_OBJECT_UNCLOAKED,
            OBJID_WINDOW,
            CHILDID_SELF,
            false
        ));
        assert!(!is_desktop_activity_event(EVENT_OBJECT_UNCLOAKED, -4, 0, false));
        assert!(!is_desktop_activity_event(0x800B, OBJID_WINDOW, CHILDID_SELF, false)); // LOCATIONCHANGE
        assert!(is_fullscreen_location_event(
            EVENT_OBJECT_LOCATIONCHANGE,
            OBJID_WINDOW,
            CHILDID_SELF,
            false
        ));
        assert!(!is_fullscreen_location_event(
            EVENT_OBJECT_LOCATIONCHANGE,
            OBJID_WINDOW,
            CHILDID_SELF,
            true
        ));
        assert!(!is_fullscreen_location_event(
            EVENT_OBJECT_LOCATIONCHANGE,
            -4,
            CHILDID_SELF,
            false
        ));

        // Timeout returns false without mutating seq
        let mut seq = current_desktop_activity_seq();
        let before = seq;
        let t0 = std::time::Instant::now();
        assert!(!wait_for_desktop_activity_or_timeout(
            &mut seq,
            std::time::Duration::from_millis(25)
        ));
        assert_eq!(seq, before);
        assert!(t0.elapsed() >= std::time::Duration::from_millis(15));

        // Already-pending event wakes immediately (0ms wait)
        notify_desktop_activity();
        let t_fast = std::time::Instant::now();
        assert!(wait_for_desktop_activity_or_timeout(
            &mut seq,
            std::time::Duration::from_secs(2)
        ));
        assert!(seq > before);
        assert!(t_fast.elapsed() < std::time::Duration::from_millis(50));

        // Cross-thread wakeup wakes promptly out of a long timeout
        let prev_seq = seq;
        let t_wake = std::time::Instant::now();
        let handle = std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(25));
            notify_desktop_activity();
        });
        assert!(wait_for_desktop_activity_or_timeout(
            &mut seq,
            std::time::Duration::from_secs(2)
        ));
        let _ = handle.join();
        assert!(seq > prev_seq);
        assert!(
            t_wake.elapsed() < std::time::Duration::from_millis(500),
            "Condvar wakeup took unexpectedly long: {:?}",
            t_wake.elapsed()
        );
    }

    #[test]
    fn refresh_foreground_elevated_state_caches_and_force_focus_handles_null_safely() {
        // Null / invalid HWND must be a clean no-op
        force_focus_window(0);
        force_focus_window(0x1234_5678);

        // Consecutive elevated checks return consistent value and hit HWND cache
        let first = refresh_foreground_elevated_state();
        let second = refresh_foreground_elevated_state();
        assert_eq!(first, second);
        assert_eq!(is_foreground_elevated(), second);
    }

    #[test]
    fn start_menu_health_decision_and_guard_never_calls_sw_hide() {
        // Already visible: healthy regardless of cloaked flag
        assert_eq!(
            should_restore_start_menu_visibility(true, 0),
            StartMenuVisibilityAction::AlreadyHealthy
        );
        assert_eq!(
            should_restore_start_menu_visibility(true, 2),
            StartMenuVisibilityAction::AlreadyHealthy
        );

        // Hidden + cloaked: restore WS_VISIBLE silently without dismissing/focusing
        assert_eq!(
            should_restore_start_menu_visibility(false, 1),
            StartMenuVisibilityAction::RestoreVisibleOnly
        );
        assert_eq!(
            should_restore_start_menu_visibility(false, 2),
            StartMenuVisibilityAction::RestoreVisibleOnly
        );
        assert_eq!(
            should_restore_start_menu_visibility(false, u32::MAX),
            StartMenuVisibilityAction::RestoreVisibleOnly
        );

        // Hidden + uncloaked: restore WS_VISIBLE and immediately cancel/dismiss
        assert_eq!(
            should_restore_start_menu_visibility(false, 0),
            StartMenuVisibilityAction::RestoreVisibleAndDismiss
        );

        // Strictly targets persistent UWP CoreWindow, never IME/helper windows
        assert!(is_start_menu_core_window_class("Windows.UI.Core.CoreWindow"));
        assert!(!is_start_menu_core_window_class("IME"));
        assert!(!is_start_menu_core_window_class("MSCTFIME UI"));
        assert!(!is_start_menu_core_window_class(""));

        // Verify win_event_start_guard_proc does not invoke SW_HIDE anywhere in its code
        let src = include_str!("win_shell.rs").replace("\r\n", "\n");
        let start = src
            .find("\nunsafe extern \"system\" fn win_event_start_guard_proc(")
            .expect("win_event_start_guard_proc must exist");
        let tail = &src[start..];
        let end = tail
            .find("\n/// Low-level keyboard & mouse hook thread")
            .expect("end of win_event_start_guard_proc");
        let body = &tail[..end];
        let has_sw_hide_code = body
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .any(|line| line.contains("SW_HIDE"));
        assert!(
            !has_sw_hide_code,
            "win_event_start_guard_proc must never call SW_HIDE on StartMenuExperienceHost.exe"
        );
        assert!(body.contains("WM_CANCELMODE"));
        assert!(body.contains("NativeStartSuppressed"));

        // Verify both internal & nonblocking restore paths call ensure_native_start_menu_healthy and reset_native_start_menu_host
        for fn_sig in [
            "\npub fn restore_native_taskbar_nonblocking()",
            "\nfn restore_native_taskbar_internal(",
        ] {
            let fn_start = src.find(fn_sig).expect("restore function must exist");
            let fn_tail = &src[fn_start..];
            let fn_end = fn_tail.find("\n}\n").expect("restore function end");
            assert!(
                fn_tail[..fn_end].contains("ensure_native_start_menu_healthy()"),
                "{fn_sig} must call ensure_native_start_menu_healthy()"
            );
            assert!(
                fn_tail[..fn_end].contains("reset_native_start_menu_host()"),
                "{fn_sig} must call reset_native_start_menu_host()"
            );
        }

        // Smoke-check live execution (non-blocking no-op when Start CoreWindow is healthy/absent)
        ensure_native_start_menu_healthy();
    }

    #[test]
    fn restartable_start_host_exe_strictly_matches_start_menu_experience_host_only() {
        assert!(is_restartable_start_host_exe("StartMenuExperienceHost.exe"));
        assert!(is_restartable_start_host_exe("startmenuexperiencehost.exe"));
        assert!(is_restartable_start_host_exe("STARTMENUEXPERIENCEHOST.EXE"));
        assert!(is_restartable_start_host_exe(
            r"C:\Windows\SystemApps\Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy\StartMenuExperienceHost.exe"
        ));
        assert!(is_restartable_start_host_exe("StartMenuExperienceHost.exe\0"));

        for forbidden in [
            "",
            "   ",
            "explorer.exe",
            "EXPLORER.EXE",
            r"C:\Windows\explorer.exe",
            "ShellExperienceHost.exe",
            "shellexperiencehost.exe",
            "SearchHost.exe",
            "searchhost.exe",
            "ScreenClippingHost.exe",
            "ApplicationFrameHost.exe",
            "testbar.exe",
        ] {
            assert!(
                !is_restartable_start_host_exe(forbidden),
                "{forbidden:?} must NEVER be matched by is_restartable_start_host_exe"
            );
        }
    }

    #[test]
    fn win_x_opens_prismbar_menu_without_forwarding_or_toggling_start() {
        let mut sm = WinKeyStateMachine::new();
        let idle = PhysicalKeySnapshot::default();
        let d_win = sm.on_ll_key_event(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle,
            false,
        );
        assert_eq!(d_win, WinHookDecision::SWALLOW);

        let d_x = sm.on_ll_key_event(b'X' as u16, KeyTransition::Down, 0, 0, idle, false);
        assert!(d_x.swallow);
        assert_eq!(d_x.forward_win_chord_vk, None);
        assert_eq!(d_x.action, WinKeyAction::OpenWinXMenu);

        let d_x_up = sm.on_ll_key_event(b'X' as u16, KeyTransition::Up, 0, 0, idle, false);
        assert_eq!(d_x_up, WinHookDecision::SWALLOW);

        let d_win_up = sm.on_ll_key_event(
            VK_LWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle,
            false,
        );
        assert!(d_win_up.swallow);
        assert_eq!(d_win_up.action, WinKeyAction::None);

        // Win+Shift+X must still forward as a regular chord rather than opening Win+X menu
        let mut sm2 = WinKeyStateMachine::new();
        let _ = sm2.on_ll_key_event(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle,
            false,
        );
        let shift_held = PhysicalKeySnapshot {
            lwin_down: false,
            rwin_down: false,
            modifier_down: true,
        };
        let d_shift_x = sm2.on_ll_key_event(b'X' as u16, KeyTransition::Down, 0, 0, shift_held, false);
        assert!(d_shift_x.swallow);
        assert_eq!(d_shift_x.forward_win_chord_vk, Some(VK_LWIN.0));
        assert_eq!(d_shift_x.action, WinKeyAction::None);
    }

    #[test]
    fn keyboard_hook_reinstall_cooldown_and_mouse_isolation_invariants() {
        assert!(should_reinstall_keyboard_hook(0, 100));
        assert!(!should_reinstall_keyboard_hook(1000, 1500));
        assert!(!should_reinstall_keyboard_hook(1000, 1999));
        assert!(should_reinstall_keyboard_hook(1000, 2000));
        assert!(should_reinstall_keyboard_hook(2000, 100));

        // Verify mouse hook is isolated on its own thread and keyboard hook supports self-heal reinstall
        let src = include_str!("win_shell.rs");
        assert!(
            src.contains("prismbar-ll-mouse"),
            "WH_MOUSE_LL must run on a dedicated thread isolated from WH_KEYBOARD_LL"
        );
        assert!(
            src.contains("WM_APP_REINSTALL_KB_HOOK"),
            "keyboard hook thread must support self-healing WH_KEYBOARD_LL reinstall"
        );
    }

    #[test]
    fn centralized_hotkey_router_handles_all_chords_e8_mask_and_passthrough() {
        let idle = PhysicalKeySnapshot::default();
        let no_mods = RouterModifiers::default();

        // 1. Default mask consumes Win+E while forwarding Win+V / Win+R / Win+D cleanly to Windows;
        //    disabling Win+E (`HOTKEY_MASK_START_WIN | HOTKEY_MASK_WIN_X`) restores native Win+E passthrough.
        {
            let mut sm_default_e = WinKeyStateMachine::new();
            assert_eq!(
                sm_default_e.on_ll_key_event_routed(
                    VK_LWIN.0,
                    KeyTransition::Down,
                    LLKHF_EXTENDED_FLAG,
                    0,
                    idle,
                    no_mods,
                    false,
                    HOTKEY_MASK_DEFAULT,
                ),
                WinHookDecision::SWALLOW
            );
            let dec_e = sm_default_e.on_ll_key_event_routed(
                b'E' as u16,
                KeyTransition::Down,
                0,
                0,
                idle,
                no_mods,
                false,
                HOTKEY_MASK_DEFAULT,
            );
            assert!(dec_e.swallow);
            assert_eq!(dec_e.forward_win_chord_vk, None);
            assert_eq!(dec_e.action, WinKeyAction::OpenExplorer);
        }
        // Story 4.3: Win+V is also enabled in HOTKEY_MASK_DEFAULT and emits ToggleClipboard
        {
            let mut sm_default_v = WinKeyStateMachine::new();
            assert_eq!(
                sm_default_v.on_ll_key_event_routed(
                    VK_LWIN.0,
                    KeyTransition::Down,
                    LLKHF_EXTENDED_FLAG,
                    0,
                    idle,
                    no_mods,
                    false,
                    HOTKEY_MASK_DEFAULT,
                ),
                WinHookDecision::SWALLOW
            );
            let dec_v = sm_default_v.on_ll_key_event_routed(
                b'V' as u16,
                KeyTransition::Down,
                0,
                0,
                idle,
                no_mods,
                false,
                HOTKEY_MASK_DEFAULT,
            );
            assert!(dec_v.swallow);
            assert_eq!(dec_v.forward_win_chord_vk, None);
            assert_eq!(dec_v.action, WinKeyAction::ToggleClipboard);
        }
        let win_e_disabled_mask = HOTKEY_MASK_START_WIN | HOTKEY_MASK_WIN_X;
        let win_v_disabled_mask = HOTKEY_MASK_DEFAULT & !HOTKEY_MASK_CLIPBOARD_WIN_V;
        for (ch, mask) in [
            (b'E', win_e_disabled_mask),
            (b'V', win_v_disabled_mask),
            (b'R', HOTKEY_MASK_DEFAULT),
            (b'D', HOTKEY_MASK_DEFAULT),
        ] {
            let mut sm = WinKeyStateMachine::new();
            assert_eq!(
                sm.on_ll_key_event_routed(
                    VK_LWIN.0,
                    KeyTransition::Down,
                    LLKHF_EXTENDED_FLAG,
                    0,
                    idle,
                    no_mods,
                    false,
                    mask,
                ),
                WinHookDecision::SWALLOW
            );
            let dec = sm.on_ll_key_event_routed(
                ch as u16,
                KeyTransition::Down,
                0,
                0,
                idle,
                no_mods,
                false,
                mask,
            );
            assert!(dec.swallow);
            assert_eq!(dec.forward_win_chord_vk, Some(VK_LWIN.0));
            assert_eq!(dec.action, WinKeyAction::None);
        }

        // 2. Enabled Win+E and Win+V consume chord without forwarding and never trigger Start on Win UP
        for (ch, expected_action) in [
            (b'E', WinKeyAction::OpenExplorer),
            (b'V', WinKeyAction::ToggleClipboard),
        ] {
            let mut sm = WinKeyStateMachine::new();
            let _ = sm.on_ll_key_event_routed(
                VK_LWIN.0,
                KeyTransition::Down,
                LLKHF_EXTENDED_FLAG,
                0,
                idle,
                no_mods,
                false,
                HOTKEY_MASK_ALL,
            );
            let dec = sm.on_ll_key_event_routed(
                ch as u16,
                KeyTransition::Down,
                0,
                0,
                idle,
                no_mods,
                false,
                HOTKEY_MASK_ALL,
            );
            assert!(dec.swallow);
            assert_eq!(dec.forward_win_chord_vk, None);
            assert_eq!(dec.action, expected_action);
            // Key repeat while held is swallowed without duplicating event
            let rep = sm.on_ll_key_event_routed(
                ch as u16,
                KeyTransition::Down,
                0,
                0,
                idle,
                no_mods,
                false,
                HOTKEY_MASK_ALL,
            );
            assert!(rep.swallow);
            assert_eq!(rep.action, WinKeyAction::None);
            // Key-up of swallowed chord key is swallowed cleanly
            assert_eq!(
                sm.on_ll_key_event_routed(
                    ch as u16,
                    KeyTransition::Up,
                    0,
                    0,
                    idle,
                    no_mods,
                    false,
                    HOTKEY_MASK_ALL,
                ),
                WinHookDecision::SWALLOW
            );
            // Releasing Win never opens Start
            let up = sm.on_ll_key_event_routed(
                VK_LWIN.0,
                KeyTransition::Up,
                LLKHF_EXTENDED_FLAG,
                0,
                idle,
                no_mods,
                false,
                HOTKEY_MASK_ALL,
            );
            assert!(up.swallow);
            assert_eq!(up.action, WinKeyAction::None);
        }

        // 3. Chained Win+D (forwarded) -> Win+E (consumed) engages atomic masked Win UP ([0xE8, 0xE8 UP, Win UP])
        let mut sm_chain = WinKeyStateMachine::new();
        let phys_lwin_held = PhysicalKeySnapshot {
            lwin_down: true,
            rwin_down: false,
            modifier_down: false,
        };
        let _ = sm_chain.on_ll_key_event_routed(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        let d_fwd = sm_chain.on_ll_key_event_routed(
            b'D' as u16,
            KeyTransition::Down,
            0,
            0,
            phys_lwin_held,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        assert_eq!(d_fwd.forward_win_chord_vk, Some(VK_LWIN.0));
        let e_chain = sm_chain.on_ll_key_event_routed(
            b'E' as u16,
            KeyTransition::Down,
            0,
            0,
            phys_lwin_held,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        assert!(e_chain.swallow);
        assert!(e_chain.suppress_start_mask);
        assert_eq!(e_chain.action, WinKeyAction::OpenExplorer);
        let win_up_chain = sm_chain.on_ll_key_event_routed(
            VK_LWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        assert!(win_up_chain.swallow);
        assert_eq!(win_up_chain.masked_keyup_vk, Some(VK_LWIN.0));
        assert_eq!(win_up_chain.action, WinKeyAction::None);

        // 3b. Stale forwarded Win key (UAC ate Win UP) reconciles BEFORE Win+E/Win+V so 'e' passes natively!
        let mut sm_stale = WinKeyStateMachine::new();
        let _ = sm_stale.on_ll_key_event_routed(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        let _ = sm_stale.on_ll_key_event_routed(
            b'D' as u16,
            KeyTransition::Down,
            0,
            0,
            phys_lwin_held,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        let stale_e = sm_stale.on_ll_key_event_routed(
            b'E' as u16,
            KeyTransition::Down,
            0,
            0,
            idle, // physical lwin_down == false after UAC ate Win UP
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        assert_eq!(stale_e, WinHookDecision::PASS);
        assert!(!sm_stale.is_any_win_down());

        // 3c. Disabling all Win chords (mask == 0) passes Win natively; disabling only winStart replays native Win tap
        let mut sm_off = WinKeyStateMachine::new();
        assert_eq!(
            sm_off.on_ll_key_event_routed(
                VK_LWIN.0,
                KeyTransition::Down,
                LLKHF_EXTENDED_FLAG,
                0,
                idle,
                no_mods,
                false,
                0,
            ),
            WinHookDecision::PASS
        );
        let mut sm_native_start = WinKeyStateMachine::new();
        assert_eq!(
            sm_native_start.on_ll_key_event_routed(
                VK_LWIN.0,
                KeyTransition::Down,
                LLKHF_EXTENDED_FLAG,
                0,
                idle,
                no_mods,
                false,
                HOTKEY_MASK_EXPLORER_WIN_E,
            ),
            WinHookDecision::SWALLOW
        );
        let tap_up = sm_native_start.on_ll_key_event_routed(
            VK_LWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle,
            no_mods,
            false,
            HOTKEY_MASK_EXPLORER_WIN_E,
        );
        assert!(tap_up.swallow);
        assert_eq!(tap_up.forward_native_win_tap_vk, Some(VK_LWIN.0));
        assert_eq!(tap_up.action, WinKeyAction::None);

        // 4. Ctrl+Shift+Esc toggles Task Manager once without shadowing emergency Ctrl+Alt+Shift+Esc
        let mut sm_tm = WinKeyStateMachine::new();
        let ctrl_shift = RouterModifiers {
            ctrl: true,
            shift: true,
            alt: false,
        };
        let tm_down = sm_tm.on_ll_key_event_routed(
            VK_ESCAPE.0,
            KeyTransition::Down,
            0,
            0,
            idle,
            ctrl_shift,
            false,
            HOTKEY_MASK_ALL,
        );
        assert!(tm_down.swallow);
        assert_eq!(tm_down.action, WinKeyAction::ToggleTaskManager);
        let tm_rep = sm_tm.on_ll_key_event_routed(
            VK_ESCAPE.0,
            KeyTransition::Down,
            0,
            0,
            idle,
            ctrl_shift,
            false,
            HOTKEY_MASK_ALL,
        );
        assert!(tm_rep.swallow);
        assert_eq!(tm_rep.action, WinKeyAction::None);
        let tm_up = sm_tm.on_ll_key_event_routed(
            VK_ESCAPE.0,
            KeyTransition::Up,
            0,
            0,
            idle,
            ctrl_shift,
            false,
            HOTKEY_MASK_ALL,
        );
        assert!(tm_up.swallow);

        // Emergency Ctrl+Alt+Shift+Esc ALWAYS fires even with HOTKEY_MASK == 0 and fg_elevated == true
        let ctrl_alt_shift = RouterModifiers {
            ctrl: true,
            shift: true,
            alt: true,
        };
        let em = sm_tm.on_ll_key_event_routed(
            VK_ESCAPE.0,
            KeyTransition::Down,
            LLKHF_ALTDOWN_FLAG,
            0,
            idle,
            ctrl_alt_shift,
            true,
            0,
        );
        assert!(em.swallow);
        assert_eq!(em.action, WinKeyAction::EmergencyRestore);

        // 5. Alt+Tab / Alt+Shift+Tab session navigation, commit on Alt UP, cancel on Esc, and Ctrl+Alt+Tab passthrough
        let mut sm_at = WinKeyStateMachine::new();
        let alt_only = RouterModifiers {
            ctrl: false,
            shift: false,
            alt: true,
        };
        let alt_shift = RouterModifiers {
            ctrl: false,
            shift: true,
            alt: true,
        };
        // Ctrl+Alt+Tab passes cleanly to Windows
        let ctrl_alt = RouterModifiers {
            ctrl: true,
            shift: false,
            alt: true,
        };
        assert_eq!(
            sm_at.on_ll_key_event_routed(
                VK_TAB.0,
                KeyTransition::Down,
                LLKHF_ALTDOWN_FLAG,
                0,
                idle,
                ctrl_alt,
                false,
                HOTKEY_MASK_ALL,
            ),
            WinHookDecision::PASS
        );

        let step1 = sm_at.on_ll_key_event_routed(
            VK_TAB.0,
            KeyTransition::Down,
            LLKHF_ALTDOWN_FLAG,
            0,
            idle,
            alt_only,
            false,
            HOTKEY_MASK_ALL,
        );
        assert!(step1.swallow);
        assert!(step1.suppress_start_mask);
        assert_eq!(step1.action, WinKeyAction::AltTabStep { reverse: false });
        assert!(sm_at.is_alttab_session_active());
        assert_ne!(sm_at.latched_modifiers_mask() & LATCHED_MOD_LALT, 0);

        let step_rev = sm_at.on_ll_key_event_routed(
            VK_TAB.0,
            KeyTransition::Down,
            LLKHF_ALTDOWN_FLAG,
            0,
            idle,
            alt_shift,
            false,
            HOTKEY_MASK_ALL,
        );
        assert_eq!(step_rev.action, WinKeyAction::AltTabStep { reverse: true });

        let nav_r = sm_at.on_ll_key_event_routed(
            VK_RIGHT.0,
            KeyTransition::Down,
            LLKHF_ALTDOWN_FLAG,
            0,
            idle,
            alt_only,
            false,
            HOTKEY_MASK_ALL,
        );
        assert_eq!(nav_r.action, WinKeyAction::AltTabNavigate(AltTabDirection::Right));

        let commit = sm_at.on_ll_key_event_routed(
            VK_LMENU.0,
            KeyTransition::Up,
            0,
            0,
            idle,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        assert!(commit.swallow);
        assert_eq!(commit.masked_keyup_vk, Some(VK_LMENU.0));
        assert_eq!(commit.action, WinKeyAction::AltTabCommit);
        assert!(!sm_at.is_alttab_session_active());

        // Alt+Tab -> Esc cancels cleanly and masks Alt menu bar
        let _ = sm_at.on_ll_key_event_routed(
            VK_TAB.0,
            KeyTransition::Down,
            LLKHF_ALTDOWN_FLAG,
            0,
            idle,
            alt_only,
            false,
            HOTKEY_MASK_ALL,
        );
        let esc = sm_at.on_ll_key_event_routed(
            VK_ESCAPE.0,
            KeyTransition::Down,
            LLKHF_ALTDOWN_FLAG,
            0,
            idle,
            alt_only,
            false,
            HOTKEY_MASK_ALL,
        );
        assert!(esc.swallow);
        assert!(esc.suppress_start_mask);
        assert_eq!(esc.action, WinKeyAction::AltTabCancel);
        assert!(!sm_at.is_alttab_session_active());
    }

    #[test]
    fn modifier_release_batch_and_saturated_hook_channel_never_block() {
        // 1. Empty mask yields empty SendInput batch
        assert!(build_modifier_release_inputs(0).is_empty());

        // 2. Win + Alt latched yields [0xE8 DOWN, 0xE8 UP, LWIN UP (EXT), LALT UP], all tagged TBAR
        let batch = build_modifier_release_inputs(LATCHED_MOD_LWIN | LATCHED_MOD_LALT);
        assert_eq!(batch.len(), 4);
        unsafe {
            assert_eq!(batch[0].Anonymous.ki.wVk.0, VK_DUMMY_MASK);
            assert_eq!(batch[0].Anonymous.ki.dwFlags.0, 0);
            assert_eq!(batch[1].Anonymous.ki.wVk.0, VK_DUMMY_MASK);
            assert_eq!(batch[1].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(batch[2].Anonymous.ki.wVk, VK_LWIN);
            assert_eq!(batch[2].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY);
            assert_eq!(batch[3].Anonymous.ki.wVk, VK_LMENU);
            assert_eq!(batch[3].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            for inp in &batch {
                assert_eq!(inp.Anonymous.ki.dwExtraInfo, TESTBAR_INJECTED_EXTRA_INFO);
            }
        }

        // 2b. Atomic masked keyup batch puts [0xE8 DOWN, 0xE8 UP, vk UP] in strict order
        let masked_alt_up = build_masked_keyup_inputs(VK_LMENU.0, false);
        unsafe {
            assert_eq!(masked_alt_up[0].Anonymous.ki.wVk.0, VK_DUMMY_MASK);
            assert_eq!(masked_alt_up[1].Anonymous.ki.wVk.0, VK_DUMMY_MASK);
            assert_eq!(masked_alt_up[1].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(masked_alt_up[2].Anonymous.ki.wVk, VK_LMENU);
            assert_eq!(masked_alt_up[2].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            for inp in &masked_alt_up {
                assert_eq!(inp.Anonymous.ki.dwExtraInfo, TESTBAR_INJECTED_EXTRA_INFO);
            }
        }

        // 3. Saturated bounded hook channel (capacity 64) NEVER blocks hook callback (AD-3)
        let ch = HookEventChannel::new();
        let (sender, _blocked_rx) = ch.into_parts();
        HOOK_EVENT_SENDER.with(|slot| {
            *slot.borrow_mut() = Some(sender.clone());
        });
        HOOK_WIN_KEY_STATE.with(|c| c.set(WinKeyStateMachine::new()));

        let started = std::time::Instant::now();
        for _ in 0..100 {
            // Simulate 100 rapid Ctrl+Shift+Esc presses into an unread bounded channel (cap=64)
            let _ = dispatch_ll_keyboard_event_routed(
                WM_KEYDOWN,
                VK_ESCAPE.0 as u32,
                1,
                0,
                0,
                false,
                HOTKEY_MASK_ALL,
                PhysicalKeySnapshot::default,
                |_| RouterModifiers {
                    ctrl: true,
                    shift: true,
                    alt: false,
                },
                |_, _, _, _| true,
                || {},
                |_, _| {},
                |_| {},
            );
            let _ = dispatch_ll_keyboard_event_routed(
                WM_KEYUP,
                VK_ESCAPE.0 as u32,
                1,
                0,
                0,
                false,
                HOTKEY_MASK_ALL,
                PhysicalKeySnapshot::default,
                |_| RouterModifiers::default(),
                |_, _, _, _| true,
                || {},
                |_, _| {},
                |_| {},
            );
        }
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_millis(250),
            "hook dispatch must stay strictly non-blocking even when bounded channel is saturated (took {:?})",
            elapsed
        );
        assert_eq!(
            sender.dropped_count(),
            (100 - HOOK_EVENT_CHANNEL_CAPACITY) as u64
        );

        // 4. External clear_alttab_session_active() syncs into hook TLS state (F5)
        let _ = dispatch_ll_keyboard_event_routed(
            WM_SYSKEYDOWN,
            VK_TAB.0 as u32,
            0x0F,
            LLKHF_ALTDOWN_FLAG,
            0,
            false,
            HOTKEY_MASK_ALL,
            PhysicalKeySnapshot::default,
            |_| RouterModifiers {
                ctrl: false,
                shift: false,
                alt: true,
            },
            |_, _, _, _| true,
            || {},
            |_, _| {},
            |_| {},
        );
        assert!(ALTTAB_SESSION_ACTIVE.load(Ordering::Acquire));
        clear_alttab_session_active();
        let alt_up_swallowed = dispatch_ll_keyboard_event_routed(
            WM_KEYUP,
            VK_LMENU.0 as u32,
            0x38,
            0,
            0,
            false,
            HOTKEY_MASK_ALL,
            PhysicalKeySnapshot::default,
            |_| RouterModifiers::default(),
            |_, _, _, _| true,
            || {},
            |_, _| {},
            |_| {},
        );
        assert!(!alt_up_swallowed);

        // 4b. While Elevated Helper owns an active Alt+Tab session (`ALTTAB_HELPER_OWNS_SESSION == true`),
        // Medium-IL WH_KEYBOARD_LL MUST yield (PASS) on Alt+Tab / Alt+Shift+Tab / arrows / Esc / Alt UP
        // even after Medium-IL `alttab` takes foreground (`fg_elevated == false`).
        set_alttab_helper_owns_session(true);
        assert!(is_alttab_helper_owns_session());
        for (msg, vk, flags, mods) in [
            (
                WM_SYSKEYDOWN,
                VK_TAB.0 as u32,
                LLKHF_ALTDOWN_FLAG,
                RouterModifiers { ctrl: false, shift: false, alt: true },
            ),
            (
                WM_SYSKEYDOWN,
                VK_TAB.0 as u32,
                LLKHF_ALTDOWN_FLAG,
                RouterModifiers { ctrl: false, shift: true, alt: true },
            ),
            (
                WM_SYSKEYDOWN,
                VK_RIGHT.0 as u32,
                LLKHF_ALTDOWN_FLAG,
                RouterModifiers { ctrl: false, shift: false, alt: true },
            ),
            (
                WM_SYSKEYDOWN,
                VK_ESCAPE.0 as u32,
                LLKHF_ALTDOWN_FLAG,
                RouterModifiers { ctrl: false, shift: false, alt: true },
            ),
            (WM_KEYUP, VK_LMENU.0 as u32, 0, RouterModifiers::default()),
        ] {
            let swallowed = dispatch_ll_keyboard_event_routed(
                msg,
                vk,
                0,
                flags,
                0,
                false,
                HOTKEY_MASK_ALL,
                PhysicalKeySnapshot::default,
                move |_| mods,
                |_, _, _, _| true,
                || {},
                |_, _| {},
                |_| {},
            );
            assert!(
                !swallowed,
                "Medium-IL hook must PASS vk={vk:#x} while Elevated Helper owns Alt+Tab session"
            );
        }
        assert!(!ALTTAB_SESSION_ACTIVE.load(Ordering::Acquire));

        // Clearing session restores normal Medium-IL Alt+Tab ownership
        clear_alttab_session_active();
        assert!(!is_alttab_helper_owns_session());
        let resumed_swallowed = dispatch_ll_keyboard_event_routed(
            WM_SYSKEYDOWN,
            VK_TAB.0 as u32,
            0x0F,
            LLKHF_ALTDOWN_FLAG,
            0,
            false,
            HOTKEY_MASK_ALL,
            PhysicalKeySnapshot::default,
            |_| RouterModifiers {
                ctrl: false,
                shift: false,
                alt: true,
            },
            |_, _, _, _| true,
            || {},
            |_, _| {},
            |_| {},
        );
        assert!(resumed_swallowed);
        clear_alttab_session_active();

        // 5. Emergency Ctrl+Alt+Shift+Esc preserves LATCHED_MODIFIERS_MASK for teardown release (F4)
        LATCHED_MODIFIERS_MASK.store(0, Ordering::Release);
        let em_swallowed = dispatch_ll_keyboard_event_routed(
            WM_SYSKEYDOWN,
            VK_ESCAPE.0 as u32,
            1,
            LLKHF_ALTDOWN_FLAG,
            0,
            true,
            0,
            PhysicalKeySnapshot::default,
            |_| RouterModifiers {
                ctrl: true,
                shift: true,
                alt: true,
            },
            |_, _, _, _| true,
            || {},
            |_, _| {},
            |_| {},
        );
        assert!(em_swallowed);
        let preserved = LATCHED_MODIFIERS_MASK.swap(0, Ordering::AcqRel);
        assert_ne!(preserved & LATCHED_MOD_LCTRL, 0);
        assert_ne!(preserved & LATCHED_MOD_LSHIFT, 0);
        assert_ne!(preserved & LATCHED_MOD_LALT, 0);
        EMERGENCY_LL_TRIGGERED.store(false, Ordering::SeqCst);

        HOOK_EVENT_SENDER.with(|slot| {
            *slot.borrow_mut() = None;
        });
        HOOK_WIN_KEY_STATE.with(|c| c.set(WinKeyStateMachine::new()));
    }

    #[test]
    fn enumerate_monitors_with_work_area_returns_primary_with_valid_id() {
        let monitors = enumerate_monitors_with_work_area();
        assert!(!monitors.is_empty(), "at least one monitor must be enumerated");
        assert!(monitors[0].is_primary, "primary monitor must sort first");
        assert!(!monitors[0].id.is_empty());
        assert!(monitors[0].monitor_rect.width() > 0);
        assert!(monitors[0].work_area.width() > 0);
        assert!(monitors[0].dpi >= 96);
    }

    #[test]
    fn taskbar_created_seq_waiter_wakes_promptly_and_times_out_cleanly() {
        let latch = std::sync::Arc::new(TaskbarCreatedLatch::new());
        let seq = latch.seq();
        // Immediate timeout when no signal arrives
        assert!(!latch.wait_since(seq, std::time::Duration::from_millis(30)));

        let latch_clone = std::sync::Arc::clone(&latch);
        let notify_handle = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(25));
            latch_clone.notify();
        });
        assert!(latch.wait_since(seq, std::time::Duration::from_millis(500)));
        assert!(latch.seq() > seq);
        let _ = notify_handle.join();
    }

    #[test]
    fn parse_shell_window_file_url_decodes_local_cyrillic_unc_and_filters_non_fs() {
        assert_eq!(
            parse_shell_window_file_url("file:///C:/Users/loki2/Downloads").as_deref(),
            Some(r"C:\Users\loki2\Downloads")
        );
        assert_eq!(
            parse_shell_window_file_url(
                "file:///D:/%D0%94%D0%BE%D0%BA%D1%83%D0%BC%D0%B5%D0%BD%D1%82%D1%8B/My%20Work"
            )
            .as_deref(),
            Some(r"D:\Документы\My Work")
        );
        assert_eq!(
            parse_shell_window_file_url("file://fileserver/Projects/Alpha").as_deref(),
            Some(r"\\fileserver\Projects\Alpha")
        );
        assert_eq!(parse_shell_window_file_url("https://example.com"), None);
        assert_eq!(parse_shell_window_file_url("shell:::{20D04FE0}"), None);
        assert_eq!(parse_shell_window_file_url(""), None);

        let deduped = dedupe_explorer_folder_paths(vec![
            r"C:\Users\loki2\Downloads\".to_string(),
            r"c:\users\loki2\downloads".to_string(),
            r"D:\Work".to_string(),
        ]);
        assert_eq!(deduped.len(), 2);
    }

    #[test]
    fn classify_native_explorer_location_routes_folders_and_skips_control_panel() {
        assert_eq!(
            classify_native_explorer_location(
                "file:///C:/Users/loki2/Downloads",
                None,
                "Загрузки"
            ),
            NativeExplorerLocationClass::FsFolder(r"C:\Users\loki2\Downloads".to_string())
        );
        assert_eq!(
            classify_native_explorer_location(
                "",
                Some(r"C:\Users\loki2\Downloads"),
                "Загрузки"
            ),
            NativeExplorerLocationClass::FsFolder(r"C:\Users\loki2\Downloads".to_string())
        );
        assert_eq!(
            classify_native_explorer_location(
                "",
                Some("::{26EE0668-A00A-44D7-9371-BEB064C98683}"),
                "Панель управления"
            ),
            NativeExplorerLocationClass::ControlPanelSkip
        );
        assert_eq!(
            classify_native_explorer_location(
                "",
                Some("::{645FF040-5081-101B-9F08-00AA002F954E}"),
                "Корзина"
            ),
            NativeExplorerLocationClass::Virtual("explorer://trash".to_string())
        );
        assert_eq!(
            classify_native_explorer_location("", None, "Этот компьютер"),
            NativeExplorerLocationClass::Virtual("explorer://newtab".to_string())
        );

        // Explorer FullName classifier & fail-closed HWND-error skip rule (H5)
        assert!(is_explorer_browser_fullname(r"C:\Windows\explorer.exe"));
        assert!(is_explorer_browser_fullname(r"C:\WINDOWS\EXPLORER.EXE"));
        assert!(!is_explorer_browser_fullname(r"C:\Program Files\Internet Explorer\iexplore.exe"));
        assert!(!is_explorer_browser_fullname(""));
        assert!(!can_skip_shell_window_hwnd_error(None)); // FullName() failed -> fail closed!
        assert!(!can_skip_shell_window_hwnd_error(Some(""))); // empty -> fail closed!
        assert!(!can_skip_shell_window_hwnd_error(Some(r"C:\Windows\explorer.exe")));
        assert!(can_skip_shell_window_hwnd_error(Some(r"C:\Program Files\Internet Explorer\iexplore.exe")));

        // Positive single-tab child verification (H5): only strictly 1 passes
        assert!(!is_confirmed_single_tab_child_count(0));
        assert!(is_confirmed_single_tab_child_count(1));
        assert!(!is_confirmed_single_tab_child_count(2));

        // Pre-close location revalidation (H4): catches navigation to another folder or Control Panel
        assert!(native_explorer_locations_match(
            &NativeExplorerLocationClass::FsFolder(r"C:\Users\loki2\Downloads\".to_string()),
            &NativeExplorerLocationClass::FsFolder(r"c:\users\loki2\downloads".to_string()),
        ));
        assert!(!native_explorer_locations_match(
            &NativeExplorerLocationClass::FsFolder(r"C:\Users\loki2\Downloads".to_string()),
            &NativeExplorerLocationClass::FsFolder(r"C:\Users\loki2\Desktop".to_string()),
        ));
        assert!(!native_explorer_locations_match(
            &NativeExplorerLocationClass::FsFolder(r"C:\Users\loki2\Downloads".to_string()),
            &NativeExplorerLocationClass::ControlPanelSkip,
        ));
        assert!(native_explorer_locations_match(
            &NativeExplorerLocationClass::Virtual("explorer://trash".to_string()),
            &NativeExplorerLocationClass::Virtual("EXPLORER://TRASH".to_string()),
        ));

        // Non-destructive debounce + allow/forget lifecycle on synthetic HWND keys
        let synth_hwnd: isize = 0x7FFF_1234;
        forget_native_explorer_hwnd(synth_hwnd);
        assert!(!is_native_explorer_hwnd_allowed(synth_hwnd));
        assert!(!is_intercept_emit_debounced(synth_hwnd, 1_000));
        record_intercept_emit_sent(synth_hwnd, 1_000);
        assert!(is_intercept_emit_debounced(synth_hwnd, 1_100));
        assert!(!is_intercept_emit_debounced(synth_hwnd, 1_300));
        mark_native_explorer_hwnd_allowed(synth_hwnd);
        assert!(is_native_explorer_hwnd_allowed(synth_hwnd));
        forget_native_explorer_hwnd(synth_hwnd);
        assert!(!is_native_explorer_hwnd_allowed(synth_hwnd));
    }

    #[test]
    fn osd_key_observer_detects_volume_rising_edge_locks_and_layout_chords_without_swallowing() {
        let mut obs = OsdKeyObserverState::new();
        let no_mods = RouterModifiers::default();

        // Hardware volume keys emit OsdVolumeKey on Down only
        assert_eq!(
            obs.observe(VK_VOLUME_UP.0, KeyTransition::Down, no_mods, false),
            Some(ShellHookEvent::OsdVolumeKey)
        );
        assert_eq!(
            obs.observe(VK_VOLUME_UP.0, KeyTransition::Up, no_mods, false),
            None
        );
        assert_eq!(
            obs.observe(VK_VOLUME_MUTE.0, KeyTransition::Down, no_mods, false),
            Some(ShellHookEvent::OsdVolumeKey)
        );

        // CapsLock rising-edge fires once; held repeats are suppressed until KeyUp
        assert_eq!(
            obs.observe(VK_CAPITAL.0, KeyTransition::Down, no_mods, false),
            Some(ShellHookEvent::OsdLockKey(OsdLockKeyKind::CapsLock))
        );
        assert_eq!(
            obs.observe(VK_CAPITAL.0, KeyTransition::Down, no_mods, false),
            None
        );
        assert_eq!(
            obs.observe(VK_CAPITAL.0, KeyTransition::Up, no_mods, false),
            None
        );
        assert_eq!(
            obs.observe(VK_CAPITAL.0, KeyTransition::Down, no_mods, false),
            Some(ShellHookEvent::OsdLockKey(OsdLockKeyKind::CapsLock))
        );

        // NumLock rising-edge fires once; repeat suppressed
        assert_eq!(
            obs.observe(VK_NUMLOCK.0, KeyTransition::Down, no_mods, false),
            Some(ShellHookEvent::OsdLockKey(OsdLockKeyKind::NumLock))
        );
        assert_eq!(
            obs.observe(VK_NUMLOCK.0, KeyTransition::Down, no_mods, false),
            None
        );
        assert_eq!(
            obs.observe(VK_NUMLOCK.0, KeyTransition::Up, no_mods, false),
            None
        );

        // 1. Pure Alt+Shift arms on Down (no early emit) and emits allow_cross_window=false on release
        let alt_only = RouterModifiers { ctrl: false, shift: false, alt: true };
        let alt_shift = RouterModifiers { ctrl: false, shift: true, alt: true };
        assert_eq!(obs.observe(VK_LMENU.0, KeyTransition::Down, no_mods, false), None);
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Down, alt_only, false), None);
        // Key-repeat while held does not emit early
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Down, alt_shift, false), None);
        assert_eq!(
            obs.observe(VK_LSHIFT.0, KeyTransition::Up, alt_shift, false),
            Some(ShellHookEvent::OsdLayoutHint {
                allow_cross_window: false
            })
        );
        // Releasing remaining modifier does not emit a duplicate hint
        assert_eq!(obs.observe(VK_LMENU.0, KeyTransition::Up, alt_only, false), None);

        // 2. Pure Ctrl+Shift arms on Down and emits allow_cross_window=false on release
        let ctrl_only = RouterModifiers { ctrl: true, shift: false, alt: false };
        let ctrl_shift = RouterModifiers { ctrl: true, shift: true, alt: false };
        assert_eq!(obs.observe(VK_LCONTROL.0, KeyTransition::Down, no_mods, false), None);
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Down, ctrl_only, false), None);
        assert_eq!(
            obs.observe(VK_LSHIFT.0, KeyTransition::Up, ctrl_shift, false),
            Some(ShellHookEvent::OsdLayoutHint {
                allow_cross_window: false
            })
        );
        assert_eq!(obs.observe(VK_LCONTROL.0, KeyTransition::Up, ctrl_only, false), None);

        // 3. Alt+Shift+Tab taints chord on Tab Down so releasing Shift/Alt NEVER emits Layout OSD
        assert_eq!(obs.observe(VK_LMENU.0, KeyTransition::Down, no_mods, false), None);
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Down, alt_only, false), None);
        assert_eq!(obs.observe(VK_TAB.0, KeyTransition::Down, alt_shift, false), None);
        assert_eq!(obs.observe(VK_TAB.0, KeyTransition::Up, alt_shift, false), None);
        // Even a held Shift key-repeat after Tab cannot re-arm the tainted chord
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Down, alt_shift, false), None);
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Up, alt_shift, false), None);
        assert_eq!(obs.observe(VK_LMENU.0, KeyTransition::Up, alt_only, false), None);

        // 4. Ctrl+Shift+Esc taints chord on Esc Down so releasing modifiers NEVER emits Layout OSD
        assert_eq!(obs.observe(VK_LCONTROL.0, KeyTransition::Down, no_mods, false), None);
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Down, ctrl_only, false), None);
        assert_eq!(obs.observe(VK_ESCAPE.0, KeyTransition::Down, ctrl_shift, false), None);
        assert_eq!(obs.observe(VK_ESCAPE.0, KeyTransition::Up, ctrl_shift, false), None);
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Up, ctrl_shift, false), None);
        assert_eq!(obs.observe(VK_LCONTROL.0, KeyTransition::Up, ctrl_only, false), None);

        // 5. Win+Space emits allow_cross_window=true on Space Down AND again on Win Up
        assert_eq!(obs.observe(VK_LWIN.0, KeyTransition::Down, no_mods, false), None);
        assert_eq!(
            obs.observe(VK_SPACE.0, KeyTransition::Down, no_mods, true),
            Some(ShellHookEvent::OsdLayoutHint {
                allow_cross_window: true
            })
        );
        assert_eq!(obs.observe(VK_SPACE.0, KeyTransition::Up, no_mods, true), None);
        assert_eq!(
            obs.observe(VK_LWIN.0, KeyTransition::Up, no_mods, true),
            Some(ShellHookEvent::OsdLayoutHint {
                allow_cross_window: true
            })
        );
        // Plain Win tap afterwards does NOT emit OsdLayoutHint
        assert_eq!(obs.observe(VK_LWIN.0, KeyTransition::Down, no_mods, false), None);
        assert_eq!(obs.observe(VK_LWIN.0, KeyTransition::Up, no_mods, true), None);

        // 6. Ctrl+Alt+Shift is NOT a layout chord
        let ctrl_alt = RouterModifiers { ctrl: true, shift: false, alt: true };
        let ctrl_alt_shift = RouterModifiers { ctrl: true, shift: true, alt: true };
        assert_eq!(obs.observe(VK_LCONTROL.0, KeyTransition::Down, no_mods, false), None);
        assert_eq!(obs.observe(VK_LMENU.0, KeyTransition::Down, ctrl_only, false), None);
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Down, ctrl_alt, false), None);
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Up, ctrl_alt_shift, false), None);
        assert_eq!(obs.observe(VK_LMENU.0, KeyTransition::Up, ctrl_alt, false), None);
        assert_eq!(obs.observe(VK_LCONTROL.0, KeyTransition::Up, ctrl_only, false), None);

        // 7. After typing a letter, WM_SYSKEYDOWN for VK_LMENU sets LLKHF_ALTDOWN (`mods.alt = true`):
        //    taint MUST still clear because no *other* modifier family is held.
        assert_eq!(obs.observe(b'A' as u16, KeyTransition::Down, no_mods, false), None);
        assert_eq!(obs.observe(b'A' as u16, KeyTransition::Up, no_mods, false), None);
        assert_eq!(obs.observe(VK_LMENU.0, KeyTransition::Down, alt_only, false), None);
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Down, alt_only, false), None);
        assert_eq!(
            obs.observe(VK_LSHIFT.0, KeyTransition::Up, alt_shift, false),
            Some(ShellHookEvent::OsdLayoutHint {
                allow_cross_window: false
            })
        );
        assert_eq!(obs.observe(VK_LMENU.0, KeyTransition::Up, alt_only, false), None);

        // 8. Win+Space with bypassed router (`win_down = false`, e.g. elevated foreground or disabled
        //    Win hotkeys) still works via OsdKeyObserverState's own lwin_down/rwin_down tracking.
        assert_eq!(obs.observe(VK_LWIN.0, KeyTransition::Down, no_mods, false), None);
        assert_eq!(
            obs.observe(VK_SPACE.0, KeyTransition::Down, no_mods, false),
            Some(ShellHookEvent::OsdLayoutHint {
                allow_cross_window: true
            })
        );
        assert_eq!(obs.observe(VK_SPACE.0, KeyTransition::Up, no_mods, false), None);
        assert_eq!(
            obs.observe(VK_LWIN.0, KeyTransition::Up, no_mods, false),
            Some(ShellHookEvent::OsdLayoutHint {
                allow_cross_window: true
            })
        );

        // 9. Ctrl+Shift+Click taints armed chord via dispatch_ll_mouse_event so Shift Up stays silent
        assert_eq!(obs.observe(VK_LCONTROL.0, KeyTransition::Down, no_mods, false), None);
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Down, ctrl_only, false), None);
        obs.taint_layout_chord();
        assert_eq!(obs.observe(VK_LSHIFT.0, KeyTransition::Up, ctrl_shift, false), None);
        assert_eq!(obs.observe(VK_LCONTROL.0, KeyTransition::Up, ctrl_only, false), None);

        // 10. Win+L (`LockWorkstation`) clears Win flags via dispatch_ll_keyboard_event_routed so
        //     subsequent Space never falsely emits OsdLayoutHint and Alt+Shift still works.
        let (tx, rx) = std::sync::mpsc::sync_channel::<ShellHookEvent>(16);
        let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|c| c.set(OsdKeyObserverState::new()));
        OSD_MOUSE_DOWN_TAINT_FLAG.store(false, Ordering::Release);
        let _ = HOOK_EVENT_SENDER.try_with(|slot| {
            *slot.borrow_mut() = Some(HookEventSender {
                tx,
                dropped_count: Arc::new(AtomicU64::new(0)),
            });
        });
        let phys_lwin = PhysicalKeySnapshot {
            lwin_down: true,
            rwin_down: false,
            modifier_down: false,
        };
        let phys_none = PhysicalKeySnapshot::default();
        let dispatch_key = |msg: u32,
                            vk: u16,
                            fg_elevated: bool,
                            phys: PhysicalKeySnapshot,
                            mods: RouterModifiers| {
            dispatch_ll_keyboard_event_routed(
                msg,
                vk as u32,
                0,
                0,
                0,
                fg_elevated,
                HOTKEY_MASK_DEFAULT,
                || phys,
                |_| mods,
                |_, _, _, _| true,
                || {},
                |_, _| {},
                |_| {},
            )
        };

        // Win Down -> L Down (Win+L -> LockWorkstation clears osd Win flags)
        let _ = dispatch_key(WM_KEYDOWN, VK_LWIN.0, false, phys_lwin, no_mods);
        let _ = dispatch_key(WM_KEYDOWN, b'L' as u16, false, phys_lwin, no_mods);
        assert_eq!(rx.try_recv().ok(), Some(ShellHookEvent::LockWorkstation));
        assert!(
            !HOOK_OSD_KEY_STATE.try_with(|c| c.get().is_any_win_down()).unwrap_or(true),
            "Win+L must clear OsdKeyObserverState Win keys"
        );
        // Subsequent Space after unlock does NOT emit OsdLayoutHint
        let _ = dispatch_key(WM_KEYDOWN, VK_SPACE.0, false, phys_none, no_mods);
        assert_eq!(rx.try_recv().ok(), None);

        // 11. UAC / forwarded Win Up drop: router win_forwarded == true (or !is_any_win_down())
        //     reconciles against physical GetAsyncKeyState == false on next KeyDown.
        let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|c| c.set(OsdKeyObserverState::new()));
        // Disabled Win router bypasses state machine (`state.is_any_win_down() == false`) while OSD sees Win Down
        let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|c| c.set(OsdKeyObserverState::new()));
        let _ = dispatch_ll_keyboard_event_routed(
            WM_KEYDOWN,
            VK_LWIN.0 as u32,
            0,
            0,
            0,
            false,
            0,
            || phys_lwin,
            |_| no_mods,
            |_, _, _, _| true,
            || {},
            |_, _| {},
            |_| {},
        );
        assert!(HOOK_OSD_KEY_STATE.try_with(|c| c.get().is_any_win_down()).unwrap_or(false));
        // Win Up lost during UAC -> next Space Down sees phys_none and reconciles stuck Win away
        let _ = dispatch_key(WM_KEYDOWN, VK_SPACE.0, false, phys_none, no_mods);
        assert!(!HOOK_OSD_KEY_STATE.try_with(|c| c.get().is_any_win_down()).unwrap_or(true));
        assert_eq!(rx.try_recv().ok(), None);

        // 12. Swallowed unforwarded Win+Space preserves osd Win state even when phys reports false
        let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|c| c.set(OsdKeyObserverState::new()));
        let _ = dispatch_key(WM_KEYDOWN, VK_LWIN.0, false, phys_none, no_mods);
        let _ = dispatch_key(WM_KEYDOWN, VK_SPACE.0, false, phys_none, no_mods);
        assert_eq!(
            rx.try_recv().ok(),
            Some(ShellHookEvent::OsdLayoutHint {
                allow_cross_window: true
            })
        );

        // 13. Live dispatch_ll_mouse_event taints HOOK_OSD_KEY_STATE for Ctrl+Shift+Click
        let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|c| c.set(OsdKeyObserverState::new()));
        OSD_MOUSE_DOWN_TAINT_FLAG.store(false, Ordering::Release);
        let _ = dispatch_key(WM_KEYDOWN, VK_LCONTROL.0, false, phys_none, no_mods);
        let _ = dispatch_key(WM_KEYDOWN, VK_LSHIFT.0, false, phys_none, ctrl_only);
        dispatch_ll_mouse_event(WM_LBUTTONDOWN, 50, 50, false);
        let _ = dispatch_key(WM_KEYUP, VK_LSHIFT.0, false, phys_none, ctrl_shift);
        assert_eq!(rx.try_recv().ok(), None);

        // 14. Forwarded Win+* chord (`state.is_win_forwarded() == true`) with dropped Win Up:
        //     reconciles BOTH `osd_st` AND `osd_win_down` against `phys` so plain Space emits None
        //     without arming `win_space_used` and subsequent Alt+Shift still emits OsdLayoutHint.
        let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|c| c.set(OsdKeyObserverState::new()));
        OSD_MOUSE_DOWN_TAINT_FLAG.store(false, Ordering::Release);
        // Win Down -> R Down forwards Win+R to Windows (`state.is_win_forwarded() == true`)
        let _ = dispatch_key(WM_KEYDOWN, VK_LWIN.0, false, phys_lwin, no_mods);
        let _ = dispatch_key(WM_KEYDOWN, b'R' as u16, false, phys_lwin, no_mods);
        assert!(HOOK_WIN_KEY_STATE.try_with(|c| c.get().is_win_forwarded()).unwrap_or(false));
        assert!(HOOK_OSD_KEY_STATE.try_with(|c| c.get().is_any_win_down()).unwrap_or(false));
        // Win Up dropped by UAC / Secure Desktop -> subsequent plain Space sees phys_none
        let _ = dispatch_key(WM_KEYDOWN, VK_SPACE.0, false, phys_none, no_mods);
        assert!(!HOOK_OSD_KEY_STATE.try_with(|c| c.get().is_any_win_down()).unwrap_or(true));
        assert_eq!(rx.try_recv().ok(), None);
        // Subsequent Alt+Shift still works cleanly (was NOT tainted by stuck forwarded Win)
        let _ = dispatch_key(WM_SYSKEYDOWN, VK_LMENU.0, false, phys_none, alt_only);
        let _ = dispatch_key(WM_SYSKEYDOWN, VK_LSHIFT.0, false, phys_none, alt_only);
        let _ = dispatch_key(WM_KEYUP, VK_LSHIFT.0, false, phys_none, alt_shift);
        let _ = dispatch_key(WM_KEYUP, VK_LMENU.0, false, phys_none, alt_only);
        assert_eq!(
            rx.try_recv().ok(),
            Some(ShellHookEvent::OsdLayoutHint {
                allow_cross_window: false
            })
        );

        // 15. Volume keys during armed Alt+Shift taint the layout chord, and Win+Volume+WinUp
        //     marks `combo_used` so Win Up never pops Start.
        let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|c| c.set(OsdKeyObserverState::new()));
        OSD_MOUSE_DOWN_TAINT_FLAG.store(false, Ordering::Release);
        let _ = dispatch_key(WM_SYSKEYDOWN, VK_LMENU.0, false, phys_none, alt_only);
        let _ = dispatch_key(WM_SYSKEYDOWN, VK_LSHIFT.0, false, phys_none, alt_only);
        let _ = dispatch_key(WM_KEYDOWN, VK_VOLUME_UP.0, false, phys_none, alt_shift);
        assert_eq!(rx.try_recv().ok(), Some(ShellHookEvent::OsdVolumeKey));
        let _ = dispatch_key(WM_KEYUP, VK_LSHIFT.0, false, phys_none, alt_shift);
        let _ = dispatch_key(WM_KEYUP, VK_LMENU.0, false, phys_none, alt_only);
        assert_eq!(rx.try_recv().ok(), None);

        let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|c| c.set(OsdKeyObserverState::new()));
        let _ = dispatch_key(WM_KEYDOWN, VK_LWIN.0, false, phys_lwin, no_mods);
        let _ = dispatch_key(WM_KEYDOWN, VK_VOLUME_UP.0, false, phys_lwin, no_mods);
        assert_eq!(rx.try_recv().ok(), Some(ShellHookEvent::OsdVolumeKey));
        let _ = dispatch_key(WM_KEYUP, VK_LWIN.0, false, phys_none, no_mods);
        assert_eq!(rx.try_recv().ok(), None);

        // 16. Ctrl+Shift+Esc succeeds via hook-tracked modifiers even when GetAsyncKeyState lags,
        //     auto-clears on modifier release, and reconciles stuck modifiers on regular key presses.
        let mut sm_lag = WinKeyStateMachine::new();
        assert_eq!(
            sm_lag.on_ll_key_event_routed(
                VK_LCONTROL.0,
                KeyTransition::Down,
                0,
                0,
                phys_none,
                no_mods,
                false,
                HOTKEY_MASK_ALL,
            ),
            WinHookDecision::PASS
        );
        assert_eq!(
            sm_lag.on_ll_key_event_routed(
                VK_LSHIFT.0,
                KeyTransition::Down,
                0,
                0,
                phys_none,
                no_mods,
                false,
                HOTKEY_MASK_ALL,
            ),
            WinHookDecision::PASS
        );
        let lag_esc = sm_lag.on_ll_key_event_routed(
            VK_ESCAPE.0,
            KeyTransition::Down,
            0,
            0,
            phys_none,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        assert!(lag_esc.swallow);
        assert_eq!(lag_esc.action, WinKeyAction::ToggleTaskManager);
        // Releasing Shift before Esc auto-clears `ctrl_shift_esc_held` so next chord never wedges
        let _ = sm_lag.on_ll_key_event_routed(
            VK_LSHIFT.0,
            KeyTransition::Up,
            0,
            0,
            phys_none,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        let _ = sm_lag.on_ll_key_event_routed(
            VK_ESCAPE.0,
            KeyTransition::Up,
            0,
            0,
            phys_none,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        // Normal typing when OS disagrees clears any orphaned hook-tracked modifiers
        let _ = sm_lag.on_ll_key_event_routed(
            b'A' as u16,
            KeyTransition::Down,
            0,
            0,
            phys_none,
            no_mods,
            false,
            HOTKEY_MASK_ALL,
        );
        assert!(!sm_lag.has_any_tracked_modifier());

        // 17. HOTKEY_MASK_OSD_SWALLOW_VOLUME swallows VK_VOLUME_* (Down & Up) and emits OsdVolumeStep(+2/-2/0)
        let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|c| c.set(OsdKeyObserverState::new()));
        let dispatch_vol_swallow = |msg: u32, vk: u16| {
            dispatch_ll_keyboard_event_routed(
                msg,
                vk as u32,
                0,
                0,
                0,
                false,
                HOTKEY_MASK_DEFAULT | HOTKEY_MASK_OSD_SWALLOW_VOLUME,
                || phys_none,
                |_| no_mods,
                |_, _, _, _| true,
                || {},
                |_, _| {},
                |_| {},
            )
        };
        assert!(dispatch_vol_swallow(WM_KEYDOWN, VK_VOLUME_UP.0));
        assert!(dispatch_vol_swallow(WM_KEYUP, VK_VOLUME_UP.0));
        assert_eq!(rx.try_recv().ok(), Some(ShellHookEvent::OsdVolumeStep(2)));
        assert!(dispatch_vol_swallow(WM_KEYDOWN, VK_VOLUME_DOWN.0));
        assert!(dispatch_vol_swallow(WM_KEYUP, VK_VOLUME_DOWN.0));
        assert_eq!(rx.try_recv().ok(), Some(ShellHookEvent::OsdVolumeStep(-2)));
        assert!(dispatch_vol_swallow(WM_KEYDOWN, VK_VOLUME_MUTE.0));
        assert!(dispatch_vol_swallow(WM_KEYUP, VK_VOLUME_MUTE.0));
        assert_eq!(rx.try_recv().ok(), Some(ShellHookEvent::OsdVolumeStep(0)));

        // 18. style_desktop_window keeps Windropper/Snap standard frame bits while subclass zeroes NC area
        {
            let _guard = SUBCLASS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut appbar = AppBarMessageWindow::spawn_with_ops(
                BarMode::Dock,
                Box::new(FakeAppBarShellOps {
                    state: Arc::new(Mutex::new(FakeShellState {
                        monitor: PixelRect::new(0, 0, 1920, 1080),
                        dpi: 96,
                        text_scale: 1.0,
                        abm_new_results: VecDeque::from([true]),
                        querypos_bottom_offset: 0,
                        ops: Vec::new(),
                    })),
                }),
                |_| {},
            )
            .expect("spawn dummy window");
            let test_hwnd = appbar.hwnd();
            style_desktop_window(test_hwnd, "explorer", false);
            unsafe {
                let hwnd = HWND(test_hwnd as *mut _);
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
                let expected_bits = WS_CAPTION.0
                    | WS_THICKFRAME.0
                    | WS_SYSMENU.0
                    | WS_MINIMIZEBOX.0
                    | WS_MAXIMIZEBOX.0
                    | WS_CLIPSIBLINGS.0;
                assert_eq!(style & expected_bits, expected_bits);
                assert_eq!(
                    style & WS_CLIPCHILDREN.0,
                    0,
                    "style_desktop_window must strip WS_CLIPCHILDREN so owner-hosted DComp HostBackdropBrush renders behind WebView2"
                );
                assert_eq!(style & WS_POPUP.0, 0);
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                assert_ne!(ex & WS_EX_APPWINDOW.0, 0);
                assert_eq!(ex & WS_EX_TOPMOST.0, 0);
                assert_eq!(
                    SendMessageW(hwnd, WM_NCCALCSIZE, WPARAM(0), LPARAM(0)),
                    LRESULT(0)
                );
                assert_eq!(
                    SendMessageW(hwnd, WM_ERASEBKGND, WPARAM(0), LPARAM(0)),
                    LRESULT(1),
                    "WM_ERASEBKGND must suppress opaque GDI background fills behind transparent WebView2"
                );
                let mut nc_enabled = BOOL(1);
                if DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_NCRENDERING_ENABLED,
                    &mut nc_enabled as *mut _ as *mut _,
                    std::mem::size_of_val(&nc_enabled) as u32,
                )
                .is_ok()
                {
                    assert!(
                        !nc_enabled.as_bool(),
                        "style_desktop_window must disable DWM NC rendering so native caption buttons can never bleed through transparent glass"
                    );
                }
                let mut cap_btn = RECT::default();
                if DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CAPTION_BUTTON_BOUNDS,
                    &mut cap_btn as *mut _ as *mut _,
                    std::mem::size_of_val(&cap_btn) as u32,
                )
                .is_ok()
                {
                    assert_eq!(
                        cap_btn.right - cap_btn.left,
                        0,
                        "DWM must report zero native caption button width on frameless desktop windows"
                    );
                }
                let mut mmi = MINMAXINFO::default();
                let _ = SendMessageW(
                    hwnd,
                    WM_GETMINMAXINFO,
                    WPARAM(0),
                    LPARAM(&mut mmi as *mut MINMAXINFO as isize),
                );
                assert!(mmi.ptMinTrackSize.x >= crate::coordinator::DESKTOP_WINDOW_MIN_WIDTH_LOGICAL as i32);
                assert!(mmi.ptMinTrackSize.y >= crate::coordinator::DESKTOP_WINDOW_MIN_HEIGHT_LOGICAL as i32);
            }
            appbar.stop();
        }

        // Clean up thread-local test hook state
        let _ = HOOK_EVENT_SENDER.try_with(|slot| {
            let _ = slot.borrow_mut().take();
        });
        let _ = HOOK_WIN_KEY_STATE.try_with(|c| c.set(WinKeyStateMachine::new()));
        let _ = HOOK_OSD_KEY_STATE.try_with(|c| c.set(OsdKeyObserverState::new()));
        OSD_MOUSE_DOWN_TAINT_FLAG.store(false, Ordering::Release);
    }

    #[test]
    fn win_key_hardening_edge_cases_never_leak_native_start() {
        let idle_phys = PhysicalKeySnapshot::default();
        let no_mods = RouterModifiers::default();
        let all_mask = HOTKEY_MASK_ALL;

        // 1. Orphan Win UP (Win DOWN missed during elevated focus / UAC / hook reinstall):
        // must swallow raw Win UP and inject atomic `[0xE8 DOWN, 0xE8 UP, VK_LWIN UP]`.
        let mut sm = WinKeyStateMachine::new();
        let orphan_up = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            100,
        );
        assert!(orphan_up.swallow);
        assert_eq!(orphan_up.masked_keyup_vk, Some(VK_LWIN.0));
        assert_eq!(orphan_up.action, WinKeyAction::None);

        // 2. Orphan RWin UP also masked when Start interception is enabled
        let orphan_rwin = sm.on_ll_key_event_routed_at(
            VK_RWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            120,
        );
        assert!(orphan_rwin.swallow);
        assert_eq!(orphan_rwin.masked_keyup_vk, Some(VK_RWIN.0));

        // 3. Stale unforwarded Win DOWN after >1500ms (previous Win UP dropped by UAC/UIPI)
        // recovers as a fresh lone press on the next tap instead of getting stuck.
        let d1 = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            1_000,
        );
        assert!(d1.swallow);
        // Simulate Win+Shift (sets combo_used=true) then dropped Win UP across UAC
        let _ = sm.on_ll_key_event_routed_at(
            VK_LSHIFT.0,
            KeyTransition::Down,
            0,
            0,
            idle_phys,
            RouterModifiers { shift: true, ..no_mods },
            false,
            all_mask,
            1_050,
        );
        let _ = sm.on_ll_key_event_routed_at(
            VK_LSHIFT.0,
            KeyTransition::Up,
            0,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            1_090,
        );
        // 3 seconds later, fresh Win tap arrives without having seen prior Win UP:
        let d2 = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            4_200,
        );
        assert!(d2.swallow);
        let u2 = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            4_260,
        );
        assert!(u2.swallow);
        assert_eq!(u2.action, WinKeyAction::ToggleStart);

        // 4. Win+X repeat deduplication + chained Win+D -> Win+X masks Win UP with 0xE8
        let _ = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            5_000,
        );
        let x1 = sm.on_ll_key_event_routed_at(
            b'X' as u16,
            KeyTransition::Down,
            0,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            5_020,
        );
        assert!(x1.swallow);
        assert_eq!(x1.action, WinKeyAction::OpenWinXMenu);
        let x_rep = sm.on_ll_key_event_routed_at(
            b'X' as u16,
            KeyTransition::Down,
            0,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            5_100,
        );
        assert!(x_rep.swallow);
        assert_eq!(x_rep.action, WinKeyAction::None);
        let x_up = sm.on_ll_key_event_routed_at(
            b'X' as u16,
            KeyTransition::Up,
            0,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            5_120,
        );
        assert!(x_up.swallow);
        let win_up_after_x = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            5_150,
        );
        assert!(win_up_after_x.swallow);
        assert_eq!(win_up_after_x.action, WinKeyAction::None);

        // Chained Win+D (forwards Win DOWN) -> Win+X while still holding Win -> Win UP must mask 0xE8
        let _ = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            6_000,
        );
        let fwd_d = sm.on_ll_key_event_routed_at(
            b'D' as u16,
            KeyTransition::Down,
            0,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            6_010,
        );
        assert_eq!(fwd_d.forward_win_chord_vk, Some(VK_LWIN.0));
        let chained_x = sm.on_ll_key_event_routed_at(
            b'X' as u16,
            KeyTransition::Down,
            0,
            0,
            PhysicalKeySnapshot {
                lwin_down: true,
                rwin_down: false,
                modifier_down: false,
            },
            no_mods,
            false,
            all_mask,
            6_040,
        );
        assert!(chained_x.swallow);
        assert!(chained_x.suppress_start_mask);
        assert_eq!(chained_x.action, WinKeyAction::OpenWinXMenu);
        let chained_win_up = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            6_080,
        );
        assert!(chained_win_up.swallow);
        assert_eq!(chained_win_up.masked_keyup_vk, Some(VK_LWIN.0));

        // 5. Dual VK_LWIN + VK_RWIN while forwarded masks final Win UP with 0xE8
        let _ = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            7_000,
        );
        let _ = sm.on_ll_key_event_routed_at(
            b'D' as u16,
            KeyTransition::Down,
            0,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            7_010,
        );
        let _ = sm.on_ll_key_event_routed_at(
            VK_RWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            PhysicalKeySnapshot {
                lwin_down: true,
                rwin_down: true,
                modifier_down: false,
            },
            no_mods,
            false,
            all_mask,
            7_020,
        );
        let _ = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            7_040,
        );
        let rwin_final_up = sm.on_ll_key_event_routed_at(
            VK_RWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            7_060,
        );
        assert!(rwin_final_up.swallow);
        assert_eq!(rwin_final_up.masked_keyup_vk, Some(VK_RWIN.0));

        // 6. Win+Space forwards cleanly WITHOUT 0xE8 mask on Win UP so Windows commits layout switch
        let _ = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            8_000,
        );
        let win_space = sm.on_ll_key_event_routed_at(
            VK_SPACE.0,
            KeyTransition::Down,
            0,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            8_020,
        );
        assert_eq!(win_space.forward_win_chord_vk, Some(VK_LWIN.0));
        let win_space_up = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Up,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            8_080,
        );
        assert!(!win_space_up.swallow);
        assert_eq!(win_space_up.masked_keyup_vk, None);

        // 7. reset_unforwarded_win_state clears orphaned unforwarded hold on elevated focus exit
        let _ = sm.on_ll_key_event_routed_at(
            VK_LWIN.0,
            KeyTransition::Down,
            LLKHF_EXTENDED_FLAG,
            0,
            idle_phys,
            no_mods,
            false,
            all_mask,
            9_000,
        );
        assert!(sm.is_any_win_down());
        sm.reset_unforwarded_win_state();
        assert!(!sm.is_any_win_down());

        // 8. Stale WIN_KEY_HELD_ATOMIC from a dropped hook unblocks proactive self-heal
        assert!(!is_win_hold_genuinely_active(false, 0, 10_000, false));
        // Fresh unforwarded hold (< 2.5s) stays protected even when GetAsyncKeyState is false
        assert!(is_win_hold_genuinely_active(true, 10_000, 11_200, false));
        // Long physical hold stays protected while Win is physically down
        assert!(is_win_hold_genuinely_active(true, 10_000, 20_000, true));
        // Orphaned hold (>= 2.5s with Win physically UP) is treated as stale so hook self-heals!
        assert!(!is_win_hold_genuinely_active(true, 10_000, 13_000, false));
        assert!(!is_win_hold_genuinely_active(true, 0, 13_000, false));
    }

    #[test]
    fn parses_explorer_select_command_lines_for_instant_handoff() {
        assert_eq!(
            parse_explorer_select_command_line(
                r#""C:\Windows\explorer.exe" /select,"C:\Users\loki2\Documents\testbar\package.json" "#
            ),
            Some((
                r"C:\Users\loki2\Documents\testbar".to_string(),
                r"C:\Users\loki2\Documents\testbar\package.json".to_string()
            ))
        );
        assert_eq!(
            parse_explorer_select_command_line(
                r#"explorer.exe /n,/SELECT,"C:\My Docs\Report (1).pdf""#
            ),
            Some((
                r"C:\My Docs".to_string(),
                r"C:\My Docs\Report (1).pdf".to_string()
            ))
        );
        assert_eq!(
            parse_explorer_select_command_line(r"explorer.exe /select,C:\temp\notes.txt"),
            Some((r"C:\temp".to_string(), r"C:\temp\notes.txt".to_string()))
        );
        assert_eq!(
            parse_explorer_select_command_line(r#"explorer.exe /select "D:\work\sub\""#),
            Some((r"D:\work".to_string(), r"D:\work\sub".to_string()))
        );
        assert_eq!(
            parse_explorer_select_command_line(r"C:\Windows\explorer.exe C:\Users\loki2"),
            None
        );
        assert_eq!(
            parse_explorer_select_command_line(
                r"explorer.exe /select,::{26EE0668-A00A-44D7-9371-BEB064C98683}"
            ),
            None
        );
    }

    #[test]
    fn fast_select_prerecord_waits_for_ui_hwnd_and_extends_selected_items_settle_window() {
        // 1. Settle pass budget: 0ms overhead when selection already present or fast-select owns dir;
        //    12 * 25ms = 300ms when empty on early LocationURL resolution or near /select launch.
        assert_eq!(compute_selected_items_settle_passes(25, true, false, false), 0);
        assert_eq!(compute_selected_items_settle_passes(25, false, true, true), 0);
        assert_eq!(compute_selected_items_settle_passes(25, false, false, false), 12);
        assert_eq!(compute_selected_items_settle_passes(250, false, true, false), 12);
        assert_eq!(compute_selected_items_settle_passes(250, false, false, false), 8);

        // 2. Pre-recording pending fast-select (hwnd = 0) before UI dispatch lets a racing consumer
        //    wait until the UI thread populates the real HWND instead of missing and wiping selection!
        let test_dir = r"C:\__prismbar_test_fastselect_race__";
        let test_target = r"C:\__prismbar_test_fastselect_race__\shot.png";
        record_recent_fast_select_with_target(test_dir, Some(test_target), 0, false);
        assert!(has_recent_fast_select_for_dir(test_dir));
        assert_eq!(
            take_recent_fast_select_target_for_dir(test_dir).as_deref(),
            Some(test_target)
        );
        // Consumed on first use so a later unrelated Explorer window cannot inherit stale selection
        assert_eq!(take_recent_fast_select_target_for_dir(test_dir), None);

        let dir_clone = test_dir.to_string();
        let target_clone = test_target.to_string();
        let updater = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(45));
            record_recent_fast_select_with_target(&dir_clone, Some(&target_clone), 0xBEEF, true);
        });
        let consumed = consume_recent_fast_select_wait(test_dir, 400);
        updater.join().unwrap();
        assert_eq!(consumed, Some((0xBEEF, true)));

        // 3. Failed UI dispatch clears pending entry so fallback does not stall
        let fail_dir = r"C:\__prismbar_test_fastselect_fail__";
        record_recent_fast_select_with_target(fail_dir, None, 0, false);
        clear_pending_fast_select(fail_dir);
        assert!(!has_recent_fast_select_for_dir(fail_dir));
        assert_eq!(consume_recent_fast_select_wait(fail_dir, 100), None);
    }
}
