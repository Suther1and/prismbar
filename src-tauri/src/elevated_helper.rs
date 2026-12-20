//! Isolated single-binary Elevated Helper (`AD-11`).
//!
//! Responsibilities:
//! - CLI parsing (`--register-helper`, `--unregister-helper`, `--elevated-helper`,
//!   `--elevated-helper --once --parent-pid <pid>`) before WebView2 initialization.
//! - One-time UAC Task Scheduler logon task `\PrismBar\ElevatedHelper` (reusing `ComGuard` pattern).
//! - Medium-IL-accessible User-SID SDDL Named Pipe (`\\.\pipe\ObsidianShell_ElevatedHelper_<sid>`,
//!   `D:(A;;GA;;;SY)(A;;GA;;;<sid>)S:(ML;;NW;;;ME)`) with full-duplex `FILE_FLAG_OVERLAPPED` framing.
//! - Client token User-SID + canonical `QueryFullProcessImageNameW == GetModuleFileNameW` check.
//! - Closed allow-listed JSON-RPC (`u32 LE` length-prefixed, `<= 4 MiB`), Self-PID/UI/Watchdog guard,
//!   version-mismatch restricted mode (`Ping` / `Shutdown` / `ManageTier3Sensor(status)`), and
//!   immediate ETW / lock-scan / hook-relay cleanup on `ERROR_BROKEN_PIPE`.
//! - Out-of-band `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)` elevation tracking into an `AtomicBool`
//!   (zero `OpenProcess`/IPC inside `WH_KEYBOARD_LL`) + off-hook `AllowSetForegroundWindow(uiPid)`
//!   relay of `Ctrl+Shift+Esc` and `Alt+Tab` session keys over elevated windows.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_void, CString};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{Interface, BSTR, GUID, HRESULT, PCSTR, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, BOOL, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS,
    ERROR_BROKEN_PIPE, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_MORE_DATA,
    ERROR_NO_DATA, ERROR_PATH_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_SUCCESS,
    FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE, HLOCAL, HWND, INVALID_HANDLE_VALUE, LPARAM,
    LRESULT, VARIANT_FALSE, VARIANT_TRUE, WAIT_OBJECT_0, WIN32_ERROR, WPARAM,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::WinTrust::{
    WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
    WINTRUST_FILE_INFO, WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};
use windows::Win32::Security::{
    GetTokenInformation, SetFileSecurityW, TokenElevation, TokenUser, DACL_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
    TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    CreateDirectoryW, CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Diagnostics::Etw::{
    CloseTrace, ControlTraceW, OpenTraceW, ProcessTrace, StartTraceW, CONTROLTRACE_HANDLE,
    EVENT_RECORD, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_FLAG_NETWORK_TCPIP, EVENT_TRACE_LOGFILEW,
    EVENT_TRACE_LOGFILEW_0, EVENT_TRACE_LOGFILEW_1, EVENT_TRACE_PROPERTIES,
    EVENT_TRACE_REAL_TIME_MODE, EVENT_TRACE_SYSTEM_LOGGER_MODE, PROCESSTRACE_HANDLE,
    PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_REAL_TIME, WNODE_FLAG_TRACED_GUID,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, StorageDeviceTemperatureProperty,
    IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
    STORAGE_TEMPERATURE_DATA_DESCRIPTOR,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleW, GetProcAddress, LoadLibraryW,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, SetNamedPipeHandleState, WaitNamedPipeW, NAMED_PIPE_MODE,
    PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
};
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
    SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS,
};
use windows::Win32::System::TaskScheduler::{
    IExecAction, ILogonTrigger, ITaskService, TaskScheduler, TASK_ACTION_EXEC,
    TASK_CREATE_OR_UPDATE, TASK_INSTANCES_IGNORE_NEW, TASK_LOGON_INTERACTIVE_TOKEN,
    TASK_RUNLEVEL_HIGHEST, TASK_TRIGGER_LOGON,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, CreateEventW, CreateMutexW, CreateProcessW, GetCurrentProcess,
    GetCurrentProcessId, GetCurrentThread, GetCurrentThreadId, GetExitCodeProcess, GetPriorityClass,
    GetProcessHandleCount, GetProcessTimes, OpenMutexW, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, ReleaseMutex, ResetEvent, SetEvent, SetPriorityClass,
    SetThreadPriority, TerminateProcess, WaitForMultipleObjects, WaitForSingleObject,
    ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW,
    HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, INFINITE, NORMAL_PRIORITY_CLASS,
    PROCESS_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_INFORMATION, PROCESS_SUSPEND_RESUME, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    REALTIME_PRIORITY_CLASS, STARTUPINFOW, SYNCHRONIZATION_ACCESS_RIGHTS,
    THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, IsWindowEnabled, SendInput, INPUT, VK_CONTROL, VK_DOWN, VK_ESCAPE,
    VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_RCONTROL, VK_RIGHT, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_TAB, VK_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, CallNextHookEx, DispatchMessageW, GetAncestor,
    GetForegroundWindow, GetLastActivePopup, GetMessageW, GetWindowThreadProcessId,
    IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, PostMessageW, PostThreadMessageW,
    SetForegroundWindow, SetWindowsHookExW, ShowWindow, ShowWindowAsync, SwitchToThisWindow,
    TranslateMessage, UnhookWindowsHookEx, ASFW_ANY, GA_ROOTOWNER, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, SW_HIDE, SW_RESTORE, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_CLOSE, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN,
    WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN,
};

use crate::coordinator::LockTarget;
use crate::win_shell::{
    build_dummy_mask_inputs, build_masked_keyup_inputs, build_modifier_release_inputs,
    build_native_win_tap_inputs, build_win_chord_forward_inputs, is_alt_vk, is_bare_modifier_vk,
    is_ctrl_vk, is_shift_vk, wide, AltTabDirection, SingleInstanceGuard, HOTKEY_MASK_ALTTAB,
    HOTKEY_MASK_CLIPBOARD_WIN_V, HOTKEY_MASK_EXPLORER_WIN_E, HOTKEY_MASK_OSD_SWALLOW_VOLUME,
    HOTKEY_MASK_START_WIN,
    HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC, HOTKEY_MASK_WIN_X, LATCHED_MOD_LALT,
    LATCHED_MOD_LCTRL, LATCHED_MOD_LSHIFT, LATCHED_MOD_LWIN, LATCHED_MOD_RALT, LATCHED_MOD_RCTRL,
    LATCHED_MOD_RSHIFT, LATCHED_MOD_RWIN, LLKHF_ALTDOWN_FLAG, LLKHF_EXTENDED_FLAG,
    LLKHF_INJECTED_FLAG, LLKHF_LOWER_IL_INJECTED_FLAG, TESTBAR_INJECTED_EXTRA_INFO, VK_DUMMY_MASK,
};

pub const HELPER_PROTOCOL_VERSION: u32 = 1;
pub const MAX_RPC_FRAME_BYTES: usize = 4 * 1024 * 1024;
pub const PIPE_BUFFER_BYTES: u32 = 64 * 1024;
pub const PIPE_PREFIX: &str = r"\\.\pipe\ObsidianShell_ElevatedHelper_";
pub const HELPER_MUTEX_PREFIX: &str = r"Local\ObsidianShell_ElevatedHelper_";
pub const HELPER_TASK_FOLDER: &str = r"\PrismBar";
pub const HELPER_TASK_NAME: &str = "ElevatedHelper";
pub const HELPER_TASK_FULL_PATH: &str = r"\PrismBar\ElevatedHelper";
pub const HELPER_VERSION: &str = env!("CARGO_PKG_VERSION");

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;
const HELPER_RELAY_CHANNEL_CAP: usize = 64;
const PIPE_CONNECT_RETRY_MS: u64 = 1200;
const PIPE_CONNECT_MAX_BACKOFF_MS: u64 = 30_000;
const PIPE_CALL_DEFAULT_TIMEOUT: Duration = Duration::from_secs(3);

// ======================= CLI PARSING (AD-11 §1) =======================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperCli {
    NotHelper,
    Register,
    Unregister,
    Serve { once: bool, parent_pid: Option<u32> },
    Invalid(String),
}

fn parse_positive_pid(raw: &str) -> Result<u32, String> {
    match raw.trim().parse::<u32>() {
        Ok(pid) if pid > 0 => Ok(pid),
        _ => Err(format!("invalid --parent-pid value '{raw}'")),
    }
}

/// Parses single-binary Elevated Helper CLI flags before WebView2 initialization (`AD-11` §1).
pub fn parse_helper_cli_args(args: &[String]) -> HelperCli {
    let mut mode_register = false;
    let mut mode_unregister = false;
    let mut mode_serve = false;
    let mut once = false;
    let mut parent_pid: Option<u32> = None;

    let has_any_helper_flag = args.iter().skip(1).any(|a| {
        a == "--register-helper"
            || a == "--unregister-helper"
            || a == "--elevated-helper"
            || a == "--once"
            || a == "--parent-pid"
            || a.starts_with("--parent-pid=")
    });
    if !has_any_helper_flag {
        return HelperCli::NotHelper;
    }

    let mut i = 1usize;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--register-helper" => {
                if mode_register {
                    return HelperCli::Invalid("duplicate --register-helper flag".to_string());
                }
                mode_register = true;
                i += 1;
            }
            "--unregister-helper" => {
                if mode_unregister {
                    return HelperCli::Invalid("duplicate --unregister-helper flag".to_string());
                }
                mode_unregister = true;
                i += 1;
            }
            "--elevated-helper" => {
                if mode_serve {
                    return HelperCli::Invalid("duplicate --elevated-helper flag".to_string());
                }
                mode_serve = true;
                i += 1;
            }
            "--once" => {
                if once {
                    return HelperCli::Invalid("duplicate --once flag".to_string());
                }
                once = true;
                i += 1;
            }
            "--parent-pid" => {
                if parent_pid.is_some() {
                    return HelperCli::Invalid("duplicate --parent-pid flag".to_string());
                }
                let Some(val) = args.get(i + 1) else {
                    return HelperCli::Invalid("missing PID after --parent-pid".to_string());
                };
                match parse_positive_pid(val) {
                    Ok(pid) => parent_pid = Some(pid),
                    Err(e) => return HelperCli::Invalid(e),
                }
                i += 2;
            }
            other if other.starts_with("--parent-pid=") => {
                if parent_pid.is_some() {
                    return HelperCli::Invalid("duplicate --parent-pid flag".to_string());
                }
                let val = &other["--parent-pid=".len()..];
                match parse_positive_pid(val) {
                    Ok(pid) => parent_pid = Some(pid),
                    Err(e) => return HelperCli::Invalid(e),
                }
                i += 1;
            }
            other => {
                return HelperCli::Invalid(format!("unexpected helper argument '{other}'"));
            }
        }
    }

    let mode_count = u8::from(mode_register) + u8::from(mode_unregister) + u8::from(mode_serve);
    if mode_count == 0 {
        return HelperCli::Invalid(
            "--once / --parent-pid requires --elevated-helper".to_string(),
        );
    }
    if mode_count > 1 {
        return HelperCli::Invalid(
            "conflicting helper mode flags; specify only one subcommand".to_string(),
        );
    }

    if mode_register {
        if once || parent_pid.is_some() {
            return HelperCli::Invalid(
                "--register-helper does not accept --once or --parent-pid".to_string(),
            );
        }
        return HelperCli::Register;
    }

    if mode_unregister {
        if once || parent_pid.is_some() {
            return HelperCli::Invalid(
                "--unregister-helper does not accept --once or --parent-pid".to_string(),
            );
        }
        return HelperCli::Unregister;
    }

    if once && parent_pid.is_none() {
        return HelperCli::Invalid(
            "--elevated-helper --once requires --parent-pid <pid>".to_string(),
        );
    }
    if !once && parent_pid.is_some() {
        return HelperCli::Invalid("--parent-pid requires --once".to_string());
    }

    HelperCli::Serve { once, parent_pid }
}

// ======================= SID, SDDL & IDENTITY VALIDATION (AD-11 §2) =======================

pub fn validate_windows_sid(sid: &str) -> Result<&str, String> {
    let trimmed = sid.trim();
    if !trimmed.starts_with("S-1-") || trimmed.len() < 7 || trimmed.len() > 180 {
        return Err(format!("invalid Windows SID '{sid}'"));
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b'-' || b == b'S')
    {
        return Err(format!("Windows SID contains forbidden characters: '{sid}'"));
    }
    if trimmed.contains("--") || trimmed.ends_with('-') {
        return Err(format!("malformed Windows SID '{sid}'"));
    }
    Ok(trimmed)
}

pub fn build_pipe_name(user_sid: &str) -> Result<String, String> {
    let sid = validate_windows_sid(user_sid)?;
    Ok(format!("{PIPE_PREFIX}{sid}"))
}

pub fn build_helper_mutex_name(user_sid: &str) -> Result<String, String> {
    let sid = validate_windows_sid(user_sid)?;
    Ok(format!("{HELPER_MUTEX_PREFIX}{sid}"))
}

/// Builds the mandatory `AD-11` §2 SDDL granting `GA` strictly to LocalSystem (`SY`) and the
/// owning user SID (`<user_sid>`) with a Medium Integrity Label (`ML;;NW;;;ME`) so Medium-IL
/// PrismBar can connect while Low-IL / AppContainer / other users are blocked at kernel level.
pub fn build_pipe_sddl(user_sid: &str) -> Result<String, String> {
    let sid = validate_windows_sid(user_sid)?;
    Ok(format!("D:(A;;GA;;;SY)(A;;GA;;;{sid})S:(ML;;NW;;;ME)"))
}

pub fn normalize_canonical_exe_path(raw: &str) -> String {
    let trimmed = raw.trim().replace('/', "\\");
    let stripped = trimmed
        .strip_prefix(r"\\?\UNC\")
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| trimmed.strip_prefix(r"\\?\").map(str::to_string))
        .unwrap_or(trimmed);
    stripped.to_lowercase()
}

pub fn task_exec_path_matches_current(task_path: &str, current_exe: &str) -> bool {
    let cleaned_task = task_path.trim().trim_matches('"');
    let norm_task = normalize_canonical_exe_path(cleaned_task);
    let norm_cur = normalize_canonical_exe_path(current_exe);
    !norm_task.is_empty() && !norm_cur.is_empty() && norm_task == norm_cur
}

pub fn verify_client_identity_values(
    client_sid: &str,
    expected_sid: &str,
    client_exe: &str,
    helper_exe: &str,
) -> Result<(), HelperError> {
    let c_sid = validate_windows_sid(client_sid)
        .map_err(|e| HelperError::AccessDenied(format!("некорректный SID клиента: {e}")))?;
    let e_sid = validate_windows_sid(expected_sid)
        .map_err(|e| HelperError::AccessDenied(format!("некорректный SID владельца: {e}")))?;
    if !c_sid.eq_ignore_ascii_case(e_sid) {
        return Err(HelperError::AccessDenied(
            "SID клиента не совпадает с владельцем канала".to_string(),
        ));
    }

    let c_exe = normalize_canonical_exe_path(client_exe);
    let h_exe = normalize_canonical_exe_path(helper_exe);
    if c_exe.is_empty() || h_exe.is_empty() || c_exe != h_exe {
        return Err(HelperError::AccessDenied(
            "Исполняемый файл клиента не совпадает с бинарём PrismBar".to_string(),
        ));
    }
    Ok(())
}

/// Validates target PID against Self-PID, UI-PID, Watchdog-PID, and kernel pseudo-PIDs (`AD-11` §2).
pub fn validate_target_pid(
    target_pid: u32,
    helper_pid: u32,
    ui_pid: u32,
    watchdog_pid: u32,
) -> Result<(), HelperError> {
    if target_pid == 0 || target_pid == 4 {
        return Err(HelperError::SelfProtected(
            "Системный процесс ядра Windows защищён от завершения".to_string(),
        ));
    }
    if target_pid == helper_pid
        || (ui_pid != 0 && target_pid == ui_pid)
        || (watchdog_pid != 0 && target_pid == watchdog_pid)
    {
        return Err(HelperError::SelfProtected(
            "Процесс PrismBar, Watchdog и Привилегированный помощник защищены от самозавершения"
                .to_string(),
        ));
    }
    Ok(())
}

// ======================= CLOSED ALLOW-LISTED RPC SCHEMA (AD-11 §2) =======================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum HelperError {
    AccessDenied(String),
    PplProtected(String),
    SelfProtected(String),
    HelperUnavailable(String),
    VersionMismatch {
        #[serde(rename = "helperVersion")]
        helper_version: String,
        #[serde(rename = "appVersion")]
        app_version: String,
    },
    RebootRequired(String),
    Timeout(String),
    Canceled(String),
    InvalidRequest(String),
    IoError(String),
}

impl HelperError {
    pub fn to_russian_message(&self) -> String {
        match self {
            HelperError::AccessDenied(_) => {
                "Недостаточно прав доступа. Включите режим администратора.".to_string()
            }
            HelperError::PplProtected(_) => {
                "Защищено ядром Windows / античитом (PPL)".to_string()
            }
            HelperError::SelfProtected(msg) => msg.clone(),
            HelperError::HelperUnavailable(_) => {
                "Привилегированный помощник не запущен".to_string()
            }
            HelperError::VersionMismatch {
                helper_version,
                app_version,
            } => format!(
                "Версия помощника ({helper_version}) отличается от PrismBar ({app_version}). Обновите задачу помощника."
            ),
            HelperError::RebootRequired(_) => {
                "Требуется перезагрузка Windows для завершения операции".to_string()
            }
            HelperError::Timeout(_) => "Превышено время ожидания ответа помощника".to_string(),
            HelperError::Canceled(_) => "Операция отменена".to_string(),
            HelperError::InvalidRequest(msg) => format!("Некорректный запрос: {msg}"),
            HelperError::IoError(msg) => format!("Ошибка канала помощника: {msg}"),
        }
    }
}

/// Strictly 5 safe Windows process priority levels (`REALTIME_PRIORITY_CLASS` is forbidden by `AD-11` §2).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SafeProcessPriority {
    Idle,
    BelowNormal,
    Normal,
    AboveNormal,
    High,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SystemStartupManageAction {
    Delete,
    EditArgs,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Tier3SensorAction {
    Status,
    Install,
    Uninstall,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NvmeTempReading {
    pub drive_index: u32,
    #[serde(default)]
    pub model: String,
    pub temp_c: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CompanionTaskEntry {
    pub id: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe_path: Option<String>,
}

/// Closed allow-list of Elevated Helper RPC methods (`AD-11` §2).
/// Arbitrary shell / command execution is strictly absent and forbidden.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum HelperRpcRequest {
    Ping,
    Handshake {
        #[serde(rename = "protocolVersion")]
        protocol_version: u32,
        #[serde(rename = "appVersion")]
        app_version: String,
        #[serde(rename = "uiPid")]
        ui_pid: u32,
        #[serde(rename = "watchdogPid")]
        watchdog_pid: u32,
    },
    Shutdown,
    SoftCloseWindow {
        hwnd: isize,
    },
    FocusWindow {
        hwnd: isize,
    },
    KillPid {
        pid: u32,
        #[serde(rename = "expectedCreateTime", default)]
        expected_create_time: u64,
    },
    KillTree {
        pid: u32,
    },
    SuspendResume {
        pid: u32,
        suspend: bool,
    },
    SetPriority {
        pid: u32,
        priority: SafeProcessPriority,
    },
    QueryProcessDetails {
        pid: u32,
    },
    StartEtwNet,
    StopEtwNet,
    ScanFileLocks {
        #[serde(rename = "scanId")]
        scan_id: u64,
        target: LockTarget,
        #[serde(rename = "timeoutMs", default)]
        timeout_ms: Option<u32>,
    },
    CancelFileLockScan {
        #[serde(rename = "scanId")]
        scan_id: u64,
    },
    ReadNvmeTemp,
    ReadTier3CpuTemp,
    ToggleSystemStartup {
        id: String,
        enabled: bool,
    },
    ManageSystemStartup {
        id: String,
        action: SystemStartupManageAction,
        #[serde(default)]
        args: Option<String>,
    },
    ManageTier3Sensor {
        action: Tier3SensorAction,
        #[serde(rename = "stagedPaths", default)]
        staged_paths: Vec<String>,
    },
    SetElevatedHookRelay {
        #[serde(rename = "hotkeyMask")]
        hotkey_mask: u32,
        #[serde(rename = "alttabSessionActive")]
        alttab_session_active: bool,
        #[serde(rename = "snapMode", default)]
        snap_mode: u8,
        #[serde(rename = "screenshotHotkey", default)]
        screenshot_hotkey: u32,
        #[serde(rename = "screenshotSessionActive", default)]
        screenshot_session_active: bool,
        #[serde(rename = "screenshotSkipFullscreen", default)]
        screenshot_skip_fullscreen: bool,
    },
    QuerySnapTarget {
        hwnd: isize,
        #[serde(rename = "expectedPid")]
        expected_pid: u32,
    },
    SnapWindow {
        hwnd: isize,
        #[serde(rename = "expectedPid")]
        expected_pid: u32,
        #[serde(rename = "expectedCreateTime")]
        expected_create_time: u64,
        frame: crate::elevated_snap::SnapRect,
        #[serde(rename = "restoreIfMaximized")]
        restore_if_maximized: bool,
        #[serde(rename = "squareCorners")]
        square_corners: bool,
    },
    RestoreWindowCorners {
        entries: Vec<crate::elevated_snap::CornerEntry>,
    },
    SetWindowPlacementSafe {
        hwnd: isize,
        #[serde(rename = "expectedPid")]
        expected_pid: u32,
        #[serde(rename = "expectedCreateTime")]
        expected_create_time: u64,
        placement: crate::elevated_snap::PlacementDto,
    },
    InvokeTrayCallback {
        hwnd: isize,
        #[serde(default, rename = "expectedPid")]
        expected_pid: u32,
        #[serde(rename = "callbackMsg")]
        callback_msg: u32,
        uid: u32,
        version: u32,
        #[serde(rename = "cursorX")]
        cursor_x: i32,
        #[serde(rename = "cursorY")]
        cursor_y: i32,
        action: crate::tray_spy::TrayClickAction,
    },
    BroadcastTaskbarCreated,
    ScanCompanionTasks {
        tool: crate::tools_config::ToolId,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum HelperRpcResult {
    Pong {
        #[serde(rename = "helperPid")]
        helper_pid: u32,
        #[serde(rename = "helperVersion")]
        helper_version: String,
        #[serde(rename = "protocolVersion")]
        protocol_version: u32,
    },
    HandshakeAck {
        #[serde(rename = "helperPid")]
        helper_pid: u32,
        #[serde(rename = "helperVersion")]
        helper_version: String,
        #[serde(rename = "protocolVersion")]
        protocol_version: u32,
        ephemeral: bool,
    },
    Ack {
        #[serde(rename = "helperPid", default, skip_serializing_if = "Option::is_none")]
        helper_pid: Option<u32>,
    },
    ProcessDetails(serde_json::Value),
    NvmeTemps(Vec<NvmeTempReading>),
    Tier3CpuTemp {
        #[serde(rename = "tempC")]
        temp_c: Option<f32>,
        source: String,
    },
    Tier3SensorStatus {
        installed: bool,
        active: bool,
        #[serde(rename = "rebootRequired", default)]
        reboot_required: bool,
        #[serde(rename = "moduleLoaded", default)]
        module_loaded: Option<String>,
        detail: String,
    },
    FileLockScanStarted {
        #[serde(rename = "scanId")]
        scan_id: u64,
    },
    SnapTarget(crate::elevated_snap::SnapTargetInfo),
    SnapApplied(crate::elevated_snap::SnapApplied),
    CompanionTasks(Vec<CompanionTaskEntry>),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum HelperRpcResponse {
    Ok { result: HelperRpcResult },
    Err { error: HelperError },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HelperRelayAction {
    ToggleStart,
    OpenWinXMenu,
    OpenExplorer,
    ToggleClipboard,
    ToggleTaskManager,
    OsdVolumeStep { delta: i32 },
    AltTabStep { reverse: bool },
    AltTabNavigate { direction: AltTabDirection },
    AltTabCommit,
    AltTabCancel,
    TriggerScreenshot,
    EmergencyRestore,
    NativeInput {
        #[serde(rename = "inputKind")]
        kind: u8,
        vk: u16,
        flags: u8,
        x: i32,
        y: i32,
        delta: i32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum HelperPushEvent {
    HotkeyRelay {
        #[serde(rename = "eventId")]
        event_id: u64,
        action: HelperRelayAction,
    },
    FileLockPartial {
        #[serde(rename = "scanId")]
        scan_id: u64,
        done: bool,
        holders: Vec<serde_json::Value>,
        #[serde(rename = "progressPct", default)]
        progress_pct: u8,
        #[serde(rename = "elapsedMs", default)]
        elapsed_ms: u64,
        #[serde(rename = "scannedHandles", default)]
        scanned_handles: u32,
        #[serde(rename = "timedOut", default)]
        timed_out: bool,
        #[serde(default)]
        canceled: bool,
        #[serde(default)]
        phase: String,
        #[serde(rename = "partialDueToPermissions", default)]
        partial_due_to_permissions: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Per-PID combined TCP/UDP network bytes/sec pushed 1/s strictly while `StartEtwNet` is active (`AD-11`).
    /// Encoded as `[pid, bytesPerSec]` pairs (not a JSON map) so internally-tagged `serde` frames
    /// never hit string-key integer deserialization limits.
    EtwNetTick {
        rates: Vec<(u32, u64)>,
    },
}

/// Duplex wire frame carrying request/response RPC and asynchronous elevated hotkey push frames
/// over the single `AD-11` Named Pipe without deadlocking reads against writes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "frame", rename_all = "snake_case")]
pub enum HelperWireFrame {
    Request { id: u64, req: HelperRpcRequest },
    Response { id: u64, resp: HelperRpcResponse },
    Push { event: HelperPushEvent },
}

pub fn encode_wire_frame(frame: &HelperWireFrame) -> Result<Vec<u8>, HelperError> {
    let payload = serde_json::to_vec(frame)
        .map_err(|e| HelperError::InvalidRequest(format!("JSON serialize failed: {e}")))?;
    if payload.is_empty() || payload.len() > MAX_RPC_FRAME_BYTES {
        return Err(HelperError::InvalidRequest(format!(
            "frame size {} exceeds 1..={MAX_RPC_FRAME_BYTES} byte limit",
            payload.len()
        )));
    }
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

pub fn decode_wire_frame(payload: &[u8]) -> Result<HelperWireFrame, HelperError> {
    if payload.is_empty() || payload.len() > MAX_RPC_FRAME_BYTES {
        return Err(HelperError::InvalidRequest(format!(
            "invalid frame payload length {}",
            payload.len()
        )));
    }
    serde_json::from_slice(payload)
        .map_err(|e| HelperError::InvalidRequest(format!("unsupported RPC frame: {e}")))
}

// ======================= PURE SESSION STATE & POLICY ENGINE =======================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionAuthState {
    AwaitHandshake,
    Ready {
        ui_pid: u32,
        watchdog_pid: u32,
    },
    VersionMismatch {
        helper_version: String,
        app_version: String,
        ui_pid: u32,
        watchdog_pid: u32,
    },
}

#[derive(Debug)]
pub struct HelperSessionState {
    pub helper_pid: u32,
    pub helper_version: String,
    pub ephemeral: bool,
    pub auth: SessionAuthState,
    pub etw_active: bool,
    pub active_lock_scans: HashSet<u64>,
    pub relay_hotkey_mask: u32,
    pub relay_alttab_active: bool,
}

impl HelperSessionState {
    pub fn new(helper_pid: u32, helper_version: impl Into<String>, ephemeral: bool) -> Self {
        Self {
            helper_pid,
            helper_version: helper_version.into(),
            ephemeral,
            auth: SessionAuthState::AwaitHandshake,
            etw_active: false,
            active_lock_scans: HashSet::new(),
            relay_hotkey_mask: 0,
            relay_alttab_active: false,
        }
    }

    pub fn ui_pid(&self) -> u32 {
        match &self.auth {
            SessionAuthState::Ready { ui_pid, .. }
            | SessionAuthState::VersionMismatch { ui_pid, .. } => *ui_pid,
            SessionAuthState::AwaitHandshake => 0,
        }
    }

    pub fn watchdog_pid(&self) -> u32 {
        match &self.auth {
            SessionAuthState::Ready { watchdog_pid, .. }
            | SessionAuthState::VersionMismatch { watchdog_pid, .. } => *watchdog_pid,
            SessionAuthState::AwaitHandshake => 0,
        }
    }

    /// Resets session-scoped resources immediately on client disconnect / `ERROR_BROKEN_PIPE` (`AD-11` §2).
    pub fn on_client_disconnected(&mut self) {
        self.auth = SessionAuthState::AwaitHandshake;
        self.etw_active = false;
        self.active_lock_scans.clear();
        self.relay_hotkey_mask = 0;
        self.relay_alttab_active = false;
    }

    /// Evaluates handshake / restricted-mode / self-PID policy for an incoming request.
    /// Returns `Ok(())` if execution is allowed or `Err(HelperError)` if policy rejects it.
    pub fn check_request_policy(&self, req: &HelperRpcRequest) -> Result<(), HelperError> {
        let allowed_in_restricted = matches!(
            req,
            HelperRpcRequest::Ping
                | HelperRpcRequest::Shutdown
                | HelperRpcRequest::ManageTier3Sensor {
                    action: Tier3SensorAction::Status,
                    ..
                }
        );

        match &self.auth {
            SessionAuthState::AwaitHandshake => {
                if !allowed_in_restricted && !matches!(req, HelperRpcRequest::Handshake { .. }) {
                    return Err(HelperError::AccessDenied(
                        "Требуется Handshake перед выполнением привилегированного RPC".to_string(),
                    ));
                }
            }
            SessionAuthState::VersionMismatch {
                helper_version,
                app_version,
                ..
            } => {
                if !allowed_in_restricted {
                    return Err(HelperError::VersionMismatch {
                        helper_version: helper_version.clone(),
                        app_version: app_version.clone(),
                    });
                }
            }
            SessionAuthState::Ready { .. } => {}
        }

        match req {
            HelperRpcRequest::KillPid { pid, .. }
            | HelperRpcRequest::KillTree { pid }
            | HelperRpcRequest::SuspendResume { pid, .. }
            | HelperRpcRequest::SetPriority { pid, .. } => {
                validate_target_pid(*pid, self.helper_pid, self.ui_pid(), self.watchdog_pid())?;
            }
            _ => {}
        }

        Ok(())
    }

    /// Applies `Handshake` transition cleanly, returning `HandshakeAck` or `VersionMismatch`.
    pub fn apply_handshake(
        &mut self,
        protocol_version: u32,
        app_version: String,
        ui_pid: u32,
        watchdog_pid: u32,
    ) -> HelperRpcResponse {
        if protocol_version != HELPER_PROTOCOL_VERSION
            || app_version.trim() != self.helper_version.trim()
        {
            self.auth = SessionAuthState::VersionMismatch {
                helper_version: self.helper_version.clone(),
                app_version: app_version.clone(),
                ui_pid,
                watchdog_pid,
            };
            return HelperRpcResponse::Err {
                error: HelperError::VersionMismatch {
                    helper_version: self.helper_version.clone(),
                    app_version,
                },
            };
        }

        self.auth = SessionAuthState::Ready {
            ui_pid,
            watchdog_pid,
        };
        HelperRpcResponse::Ok {
            result: HelperRpcResult::HandshakeAck {
                helper_pid: self.helper_pid,
                helper_version: self.helper_version.clone(),
                protocol_version: HELPER_PROTOCOL_VERSION,
                ephemeral: self.ephemeral,
            },
        }
    }
}

// ======================= STATUS SNAPSHOT FOR UI =======================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperTaskRegistrationState {
    Absent,
    RegisteredMatches,
    RegisteredPathMismatch,
    RegisteredUnknown,
}

impl HelperTaskRegistrationState {
    pub fn is_registered(self) -> bool {
        !matches!(self, Self::Absent)
    }

    pub fn is_path_mismatch(self) -> bool {
        matches!(self, Self::RegisteredPathMismatch)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HelperStatusSnapshot {
    pub connected: bool,
    /// `"none"` | `"scheduled"` | `"once"`
    pub mode: String,
    pub task_registered: bool,
    #[serde(default)]
    pub task_path_mismatch: bool,
    pub helper_pid: Option<u32>,
    pub helper_version: Option<String>,
    pub app_version: String,
    pub version_mismatch: bool,
    pub etw_active: bool,
    pub elevated_relay_active: bool,
    pub last_error: Option<String>,
}

impl HelperStatusSnapshot {
    pub fn disconnected(app_version: impl Into<String>, task_registered: bool) -> Self {
        Self {
            connected: false,
            mode: if task_registered {
                "scheduled".to_string()
            } else {
                "none".to_string()
            },
            task_registered,
            task_path_mismatch: false,
            helper_pid: None,
            helper_version: None,
            app_version: app_version.into(),
            version_mismatch: false,
            etw_active: false,
            elevated_relay_active: false,
            last_error: None,
        }
    }

    pub fn disconnected_with_task_state(
        app_version: impl Into<String>,
        task_state: HelperTaskRegistrationState,
    ) -> Self {
        let mut snap = Self::disconnected(app_version, task_state.is_registered());
        snap.task_path_mismatch = task_state.is_path_mismatch();
        snap
    }
}

// ======================= WIN32 SECURITY & TOKEN HELPERS =======================

struct OwnedHandle(isize);

impl OwnedHandle {
    fn from_raw(h: HANDLE) -> Option<Self> {
        if h.is_invalid() || h.0.is_null() {
            None
        } else {
            Some(Self(h.0 as isize))
        }
    }

    fn raw(&self) -> HANDLE {
        HANDLE(self.0 as *mut c_void)
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if self.0 != 0 {
            let h = HANDLE(self.0 as *mut c_void);
            if !h.is_invalid() {
                unsafe {
                    let _ = CloseHandle(h);
                }
            }
            self.0 = 0;
        }
    }
}

struct OwnedLocalMem(*mut c_void);

impl Drop for OwnedLocalMem {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = LocalFree(HLOCAL(self.0));
            }
            self.0 = std::ptr::null_mut();
        }
    }
}

fn query_token_user_sid(token: HANDLE) -> Result<String, String> {
    unsafe {
        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut needed);
        if needed == 0 {
            return Err("GetTokenInformation(TokenUser) returned zero length".to_string());
        }
        let mut buf = vec![0u8; needed as usize];
        GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut c_void),
            needed,
            &mut needed,
        )
        .map_err(|e| format!("GetTokenInformation(TokenUser) failed: {e}"))?;

        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_w = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut sid_w)
            .map_err(|e| format!("ConvertSidToStringSidW failed: {e}"))?;
        let _guard = OwnedLocalMem(sid_w.0 as *mut c_void);
        let sid_str = sid_w
            .to_string()
            .map_err(|e| format!("SID UTF-16 decode failed: {e}"))?;
        validate_windows_sid(&sid_str)?;
        Ok(sid_str)
    }
}

pub fn current_user_sid_string() -> Result<String, String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)
            .map_err(|e| format!("OpenProcessToken(current) failed: {e}"))?;
        let _tok_guard = OwnedHandle::from_raw(token);
        query_token_user_sid(token)
    }
}

pub fn current_module_exe_path() -> Result<String, String> {
    unsafe {
        let mut buf = vec![0u16; 32_768];
        let len = GetModuleFileNameW(None, &mut buf) as usize;
        if len == 0 || len >= buf.len() {
            return Err("GetModuleFileNameW failed".to_string());
        }
        Ok(String::from_utf16_lossy(&buf[..len]))
    }
}

fn query_process_sid_and_exe(pid: u32) -> Result<(String, String), HelperError> {
    unsafe {
        let proc_h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(|e| {
            HelperError::AccessDenied(format!("OpenProcess({pid}) failed during pipe auth: {e}"))
        })?;
        let _proc_guard = OwnedHandle::from_raw(proc_h);

        let mut token = HANDLE::default();
        OpenProcessToken(proc_h, TOKEN_QUERY, &mut token).map_err(|e| {
            HelperError::AccessDenied(format!("OpenProcessToken({pid}) failed: {e}"))
        })?;
        let _tok_guard = OwnedHandle::from_raw(token);
        let sid = query_token_user_sid(token).map_err(HelperError::AccessDenied)?;

        let mut buf = vec![0u16; 32_768];
        let mut size = buf.len() as u32;
        QueryFullProcessImageNameW(proc_h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size)
            .map_err(|e| {
                HelperError::AccessDenied(format!("QueryFullProcessImageNameW({pid}) failed: {e}"))
            })?;
        let exe = String::from_utf16_lossy(&buf[..size as usize]);
        Ok((sid, exe))
    }
}

fn verify_pipe_client_identity(
    pipe: HANDLE,
    expected_sid: &str,
    helper_exe: &str,
) -> Result<u32, HelperError> {
    let mut client_pid = 0u32;
    unsafe {
        GetNamedPipeClientProcessId(pipe, &mut client_pid).map_err(|e| {
            HelperError::AccessDenied(format!("GetNamedPipeClientProcessId failed: {e}"))
        })?;
    }
    if client_pid == 0 {
        return Err(HelperError::AccessDenied(
            "GetNamedPipeClientProcessId returned PID 0".to_string(),
        ));
    }
    let (client_sid, client_exe) = query_process_sid_and_exe(client_pid)?;
    verify_client_identity_values(&client_sid, expected_sid, &client_exe, helper_exe)?;
    Ok(client_pid)
}

fn build_security_descriptor_from_sddl(sddl: &str) -> Result<OwnedLocalMem, String> {
    unsafe {
        let w = wide(sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(w.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .map_err(|e| format!("ConvertStringSecurityDescriptorToSecurityDescriptorW failed: {e}"))?;
        if sd.0.is_null() {
            return Err("SDDL conversion returned null security descriptor".to_string());
        }
        Ok(OwnedLocalMem(sd.0))
    }
}

// ======================= OVERLAPPED FULL-DUPLEX PIPE I/O =======================

fn create_manual_event(initial: bool) -> Result<OwnedHandle, String> {
    unsafe {
        let h = CreateEventW(None, true, initial, PCWSTR::null())
            .map_err(|e| format!("CreateEventW failed: {e}"))?;
        OwnedHandle::from_raw(h).ok_or_else(|| "CreateEventW returned invalid handle".to_string())
    }
}

fn is_pipe_broken_error(code: WIN32_ERROR) -> bool {
    code == ERROR_BROKEN_PIPE || code == ERROR_NO_DATA
}

unsafe fn overlapped_read_exact(
    pipe: HANDLE,
    buf: &mut [u8],
    io_event: HANDLE,
    cancel_event: Option<HANDLE>,
) -> Result<(), HelperError> {
    let mut offset = 0usize;
    while offset < buf.len() {
        let _ = ResetEvent(io_event);
        let mut ov = OVERLAPPED::default();
        ov.hEvent = io_event;

        let slice = &mut buf[offset..];
        let res = ReadFile(pipe, Some(slice), None, Some(&mut ov));
        let mut transferred = 0u32;

        match res {
            Ok(()) => {
                if GetOverlappedResult(pipe, &ov, &mut transferred, true).is_err() {
                    let err = GetLastError();
                    if is_pipe_broken_error(err) {
                        return Err(HelperError::HelperUnavailable("broken pipe".to_string()));
                    }
                    return Err(HelperError::IoError(format!("GetOverlappedResult: {err:?}")));
                }
            }
            Err(_) => {
                let err = GetLastError();
                if err == ERROR_IO_PENDING {
                    let wait_res = if let Some(ce) = cancel_event {
                        let handles = [io_event, ce];
                        WaitForMultipleObjects(&handles, false, INFINITE)
                    } else {
                        WaitForSingleObject(io_event, INFINITE)
                    };
                    if cancel_event.is_some() && wait_res.0 == WAIT_OBJECT_0.0 + 1 {
                        let _ = CancelIoEx(pipe, Some(&ov));
                        let mut dummy = 0u32;
                        let _ = GetOverlappedResult(pipe, &ov, &mut dummy, true);
                        return Err(HelperError::Canceled("pipe read canceled".to_string()));
                    }
                    if GetOverlappedResult(pipe, &ov, &mut transferred, true).is_err() {
                        let gerr = GetLastError();
                        if gerr != ERROR_MORE_DATA {
                            if is_pipe_broken_error(gerr) {
                                return Err(HelperError::HelperUnavailable(
                                    "broken pipe".to_string(),
                                ));
                            }
                            return Err(HelperError::IoError(format!(
                                "GetOverlappedResult(read): {gerr:?}"
                            )));
                        }
                    }
                } else if err == ERROR_MORE_DATA {
                    if GetOverlappedResult(pipe, &ov, &mut transferred, true).is_err() {
                        let gerr = GetLastError();
                        if gerr != ERROR_MORE_DATA {
                            return Err(HelperError::IoError(format!(
                                "GetOverlappedResult(more): {gerr:?}"
                            )));
                        }
                    }
                } else if is_pipe_broken_error(err) {
                    return Err(HelperError::HelperUnavailable("broken pipe".to_string()));
                } else {
                    return Err(HelperError::IoError(format!("ReadFile failed: {err:?}")));
                }
            }
        }

        if transferred == 0 {
            return Err(HelperError::HelperUnavailable("EOF on pipe".to_string()));
        }
        offset += transferred as usize;
    }
    Ok(())
}

unsafe fn overlapped_write_all(
    pipe: HANDLE,
    data: &[u8],
    io_event: HANDLE,
) -> Result<(), HelperError> {
    let mut offset = 0usize;
    while offset < data.len() {
        let _ = ResetEvent(io_event);
        let mut ov = OVERLAPPED::default();
        ov.hEvent = io_event;

        let res = WriteFile(pipe, Some(&data[offset..]), None, Some(&mut ov));
        let mut transferred = 0u32;
        match res {
            Ok(()) => {
                if GetOverlappedResult(pipe, &ov, &mut transferred, true).is_err() {
                    let err = GetLastError();
                    if is_pipe_broken_error(err) {
                        return Err(HelperError::HelperUnavailable("broken pipe".to_string()));
                    }
                    return Err(HelperError::IoError(format!(
                        "GetOverlappedResult(write): {err:?}"
                    )));
                }
            }
            Err(_) => {
                let err = GetLastError();
                if err == ERROR_IO_PENDING {
                    let wait = WaitForSingleObject(io_event, 5000);
                    if wait != WAIT_OBJECT_0 {
                        let _ = CancelIoEx(pipe, Some(&ov));
                        let mut dummy = 0u32;
                        let _ = GetOverlappedResult(pipe, &ov, &mut dummy, true);
                        return Err(HelperError::Timeout("pipe write timeout".to_string()));
                    }
                    if GetOverlappedResult(pipe, &ov, &mut transferred, true).is_err() {
                        let gerr = GetLastError();
                        if is_pipe_broken_error(gerr) {
                            return Err(HelperError::HelperUnavailable("broken pipe".to_string()));
                        }
                        return Err(HelperError::IoError(format!(
                            "GetOverlappedResult(write pending): {gerr:?}"
                        )));
                    }
                } else if is_pipe_broken_error(err) {
                    return Err(HelperError::HelperUnavailable("broken pipe".to_string()));
                } else {
                    return Err(HelperError::IoError(format!("WriteFile failed: {err:?}")));
                }
            }
        }
        if transferred == 0 {
            return Err(HelperError::HelperUnavailable("zero-byte pipe write".to_string()));
        }
        offset += transferred as usize;
    }
    Ok(())
}

unsafe fn read_wire_frame_overlapped(
    pipe: HANDLE,
    read_event: HANDLE,
    cancel_event: Option<HANDLE>,
) -> Result<HelperWireFrame, HelperError> {
    let mut len_buf = [0u8; 4];
    overlapped_read_exact(pipe, &mut len_buf, read_event, cancel_event)?;
    let frame_len = u32::from_le_bytes(len_buf) as usize;
    if frame_len == 0 || frame_len > MAX_RPC_FRAME_BYTES {
        return Err(HelperError::IoError(format!(
            "invalid incoming RPC frame size {frame_len}"
        )));
    }
    let mut payload = vec![0u8; frame_len];
    overlapped_read_exact(pipe, &mut payload, read_event, cancel_event)?;
    decode_wire_frame(&payload)
}

struct SyncPipeWriter {
    pipe_raw: isize,
    write_event_raw: isize,
}

impl SyncPipeWriter {
    fn write_frame(&self, frame: &HelperWireFrame) -> Result<(), HelperError> {
        let encoded = encode_wire_frame(frame)?;
        unsafe {
            overlapped_write_all(
                HANDLE(self.pipe_raw as *mut c_void),
                &encoded,
                HANDLE(self.write_event_raw as *mut c_void),
            )
        }
    }
}

// ======================= OUT-OF-BAND ELEVATED HOTKEY RELAY (AD-11 §3) =======================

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

const HELPER_ALLOWED_RELAY_MASK: u32 = HOTKEY_MASK_START_WIN
    | HOTKEY_MASK_WIN_X
    | HOTKEY_MASK_EXPLORER_WIN_E
    | HOTKEY_MASK_CLIPBOARD_WIN_V
    | HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC
    | HOTKEY_MASK_ALTTAB
    | HOTKEY_MASK_OSD_SWALLOW_VOLUME;

const HELPER_ANY_WIN_CHORD_MASK: u32 =
    HOTKEY_MASK_START_WIN | HOTKEY_MASK_WIN_X | HOTKEY_MASK_EXPLORER_WIN_E | HOTKEY_MASK_CLIPBOARD_WIN_V;

/// Single packed atomic holding `((hwnd_raw as u64) << 1) | (elevated as u64)` so the WinEvent
/// thread and `WH_KEYBOARD_LL` thread can never observe a torn `(hwnd, elevated)` pair.
static HELPER_FG_STATE: AtomicU64 = AtomicU64::new(0);
static HELPER_WIN_COMBO_CLICK_FLAG: AtomicBool = AtomicBool::new(false);
static HELPER_RELAY_MASK: AtomicU32 = AtomicU32::new(0);
static HELPER_RELAY_ALTTAB_ACTIVE: AtomicBool = AtomicBool::new(false);
static HELPER_CTRL_SHIFT_ESC_HELD: AtomicBool = AtomicBool::new(false);
static HELPER_HOOK_RESET_GEN: AtomicU64 = AtomicU64::new(0);
static HELPER_LATCHED_MODS: AtomicU8 = AtomicU8::new(0);
static HELPER_RELAY_UI_PID: AtomicU32 = AtomicU32::new(0);
static HELPER_RELAY_EVENT_SEQ: AtomicU64 = AtomicU64::new(0);
const TRACKED_MOD_ASYNC_LAG_GRACE_MS: u64 = 250;
const HELPER_WIN_STALE_HOLD_MS: u64 = 1500;

#[inline]
fn monotonic_helper_tick_ms() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HelperRelayWork {
    Action(HelperRelayAction),
    LockWorkstation,
}

static HELPER_RELAY_TX: OnceLock<Mutex<Option<mpsc::SyncSender<HelperRelayWork>>>> =
    OnceLock::new();

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HelperHookKeyState {
    pub lwin_down: bool,
    pub rwin_down: bool,
    pub last_win_down_ms: u64,
    pub win_forwarded: bool,
    pub win_combo_used: bool,
    pub suppress_start_on_win_up: bool,
    pub swallowed_chord_vk: Option<u16>,
    pub lctrl_down: bool,
    pub rctrl_down: bool,
    pub lshift_down: bool,
    pub rshift_down: bool,
    pub lalt_down: bool,
    pub ralt_down: bool,
    pub lctrl_down_ms: u64,
    pub rctrl_down_ms: u64,
    pub lshift_down_ms: u64,
    pub rshift_down_ms: u64,
    pub lalt_down_ms: u64,
    pub ralt_down_ms: u64,
    pub alttab_session_active: bool,
    pub ctrl_shift_esc_held: bool,
}

impl HelperHookKeyState {
    pub const fn new() -> Self {
        Self {
            lwin_down: false,
            rwin_down: false,
            last_win_down_ms: 0,
            win_forwarded: false,
            win_combo_used: false,
            suppress_start_on_win_up: false,
            swallowed_chord_vk: None,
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
            alttab_session_active: false,
            ctrl_shift_esc_held: false,
        }
    }

    pub fn is_any_win_down(&self) -> bool {
        self.lwin_down || self.rwin_down
    }

    pub fn reconcile_physical_win_keys(&mut self, lwin_phys_down: bool, rwin_phys_down: bool) {
        if !lwin_phys_down {
            self.lwin_down = false;
        }
        if !rwin_phys_down {
            self.rwin_down = false;
        }
        if !self.lwin_down && !self.rwin_down {
            self.last_win_down_ms = 0;
            self.win_forwarded = false;
            self.win_combo_used = false;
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

    fn update_tracked_modifiers(&mut self, vk: u16, is_down: bool, is_up: bool, now_ms: u64) {
        if !is_down && !is_up {
            return;
        }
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
        if is_up && (is_ctrl_vk(vk) || is_shift_vk(vk)) {
            self.ctrl_shift_esc_held = false;
        }
    }

    fn reconcile_tracked_modifiers(
        &mut self,
        vk: u16,
        is_down: bool,
        flags: u32,
        ctrl_down: bool,
        shift_down: bool,
        alt_down: bool,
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

        if !ctrl_down {
            if self.lctrl_down
                && ((!is_chord_target && is_down)
                    || now_ms.saturating_sub(self.lctrl_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.lctrl_down = false;
            }
            if self.rctrl_down
                && ((!is_chord_target && is_down)
                    || now_ms.saturating_sub(self.rctrl_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.rctrl_down = false;
            }
            if !self.lctrl_down && !self.rctrl_down {
                self.ctrl_shift_esc_held = false;
            }
        }
        if !shift_down {
            if self.lshift_down
                && ((!is_chord_target && is_down)
                    || now_ms.saturating_sub(self.lshift_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.lshift_down = false;
            }
            if self.rshift_down
                && ((!is_chord_target && is_down)
                    || now_ms.saturating_sub(self.rshift_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.rshift_down = false;
            }
            if !self.lshift_down && !self.rshift_down {
                self.ctrl_shift_esc_held = false;
            }
        }
        if !alt_down && (flags & LLKHF_ALTDOWN_FLAG) == 0 {
            if self.lalt_down
                && ((!is_chord_target && is_down)
                    || now_ms.saturating_sub(self.lalt_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.lalt_down = false;
            }
            if self.ralt_down
                && ((!is_chord_target && is_down)
                    || now_ms.saturating_sub(self.ralt_down_ms) > TRACKED_MOD_ASYNC_LAG_GRACE_MS)
            {
                self.ralt_down = false;
            }
        }
    }
}

thread_local! {
    static HELPER_HOOK_LOCAL_STATE: std::cell::Cell<(u64, HelperHookKeyState)> =
        const { std::cell::Cell::new((0, HelperHookKeyState::new())) };
}

#[inline]
fn modifier_bit_for_vk(vk: u16) -> u8 {
    match vk {
        x if x == VK_LWIN.0 => LATCHED_MOD_LWIN,
        x if x == VK_RWIN.0 => LATCHED_MOD_RWIN,
        x if x == VK_LMENU.0 => LATCHED_MOD_LALT,
        x if x == VK_RMENU.0 => LATCHED_MOD_RALT,
        x if x == VK_MENU.0 => LATCHED_MOD_LALT | LATCHED_MOD_RALT,
        x if x == VK_LCONTROL.0 => LATCHED_MOD_LCTRL,
        x if x == VK_RCONTROL.0 => LATCHED_MOD_RCTRL,
        x if x == VK_CONTROL.0 => LATCHED_MOD_LCTRL | LATCHED_MOD_RCTRL,
        x if x == VK_LSHIFT.0 => LATCHED_MOD_LSHIFT,
        x if x == VK_RSHIFT.0 => LATCHED_MOD_RSHIFT,
        x if x == VK_SHIFT.0 => LATCHED_MOD_LSHIFT | LATCHED_MOD_RSHIFT,
        _ => 0,
    }
}

fn release_helper_latched_modifiers() {
    let latched = HELPER_LATCHED_MODS.swap(0, Ordering::AcqRel);
    let inputs = build_modifier_release_inputs(latched);
    if !inputs.is_empty() {
        unsafe {
            let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HelperHookDecision {
    pub swallow: bool,
    pub action: Option<HelperRelayAction>,
    /// When `Some(vk)`, swallow physical `Alt UP` via `LRESULT(1)` and inject atomic
    /// `[0xE8 DOWN, 0xE8 UP, vk UP]` via `SendInput` (`AGENTS.md`, `AD-11` §3).
    pub masked_keyup_vk: Option<u16>,
    /// When `true`, inject tagged `[0xE8 DOWN, 0xE8 UP]` to suppress app menu mnemonics.
    pub suppress_alt_mask: bool,
    /// When `Some(win_vk)`, inject `[win_vk DOWN, vk DOWN]` before passing elevated Win+chord.
    pub forward_win_chord_vk: Option<u16>,
    /// When `Some(win_vk)`, inject `[win_vk DOWN, win_vk UP]` (tagged) so lone Win still opens
    /// native Windows Start over elevated windows when PrismBar Start override is disabled.
    pub forward_native_win_tap_vk: Option<u16>,
    /// When `true`, invoke native `LockWorkStation()` off-hook (`Win+L` over elevated windows).
    pub lock_workstation: bool,
}

fn helper_relay_tx() -> &'static Mutex<Option<mpsc::SyncSender<HelperRelayWork>>> {
    HELPER_RELAY_TX.get_or_init(|| Mutex::new(None))
}

fn query_hwnd_is_elevated_off_hook(hwnd: HWND) -> bool {
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return false;
        }
        let ui_pid = HELPER_RELAY_UI_PID.load(Ordering::Acquire);
        if ui_pid != 0 && pid == ui_pid {
            return false;
        }
        let Ok(proc_h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let _proc_guard = OwnedHandle::from_raw(proc_h);
        let mut token = HANDLE::default();
        if OpenProcessToken(proc_h, TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let _tok_guard = OwnedHandle::from_raw(token);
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
        ok && elev.TokenIsElevated != 0
    }
}

#[inline]
pub(crate) fn pack_helper_fg_state(hwnd_raw: isize, elevated: bool) -> u64 {
    if hwnd_raw == 0 {
        0
    } else {
        ((hwnd_raw as usize as u64) << 1) | u64::from(elevated)
    }
}

#[inline]
pub(crate) fn unpack_helper_fg_state(packed: u64) -> (isize, bool) {
    ((packed >> 1) as usize as isize, (packed & 1) != 0)
}

#[inline]
fn store_helper_fg_state(hwnd_raw: isize, elevated: bool) {
    HELPER_FG_STATE.store(pack_helper_fg_state(hwnd_raw, elevated), Ordering::Release);
}

#[inline]
fn load_helper_fg_elevated() -> bool {
    unpack_helper_fg_state(HELPER_FG_STATE.load(Ordering::Acquire)).1
}

unsafe extern "system" fn helper_fg_win_event_proc(
    _hook: isize,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_thread: u32,
    _time: u32,
) {
    if event != EVENT_SYSTEM_FOREGROUND {
        return;
    }
    // Runs strictly out-of-band on the dedicated WinEvent thread — NEVER inside WH_KEYBOARD_LL.
    let elevated = query_hwnd_is_elevated_off_hook(hwnd);
    store_helper_fg_state(hwnd.0 as isize, elevated);
}

/// Returns whether the live foreground window is elevated with zero syscalls on cache hit
/// (`GetForegroundWindow() == cached_hwnd`) using a single torn-read-free `AtomicU64`.
#[inline]
fn resolve_helper_fg_elevated_fast() -> bool {
    let fg = unsafe { GetForegroundWindow() };
    let fg_raw = fg.0 as isize;
    if fg_raw == 0 {
        store_helper_fg_state(0, false);
        return false;
    }
    let (cached_hwnd, cached_elevated) =
        unpack_helper_fg_state(HELPER_FG_STATE.load(Ordering::Acquire));
    if fg_raw == cached_hwnd {
        return cached_elevated;
    }
    let elevated = query_hwnd_is_elevated_off_hook(fg);
    store_helper_fg_state(fg_raw, elevated);
    elevated
}

#[inline]
fn is_vk_down_async(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

/// Typed input snapshot for Helper's lock-free `WH_KEYBOARD_LL` decision evaluator (`AD-11` §3).
#[derive(Debug, Clone, Copy)]
pub struct HelperLlKeyEventInput {
    pub msg: u32,
    pub vk: u16,
    pub flags: u32,
    pub dw_extra_info: usize,
    pub fg_elevated: bool,
    pub relay_mask: u32,
    pub ctrl_down: bool,
    pub shift_down: bool,
    pub alt_down: bool,
}

/// Backward-compatible wrapper evaluating one elevated `WH_KEYBOARD_LL` event over caller-owned
/// `alttab_session_active` and `ctrl_shift_esc_held` flags.
pub fn evaluate_helper_ll_key_event(
    input: &HelperLlKeyEventInput,
    alttab_session_active: &mut bool,
    ctrl_shift_esc_held: &mut bool,
) -> HelperHookDecision {
    let mut state = HelperHookKeyState {
        alttab_session_active: *alttab_session_active,
        ctrl_shift_esc_held: *ctrl_shift_esc_held,
        ..HelperHookKeyState::new()
    };
    let decision = evaluate_helper_ll_key_event_stateful(input, &mut state);
    *alttab_session_active = state.alttab_session_active;
    *ctrl_shift_esc_held = state.ctrl_shift_esc_held;
    decision
}

/// Pure lock-free stateful decision function for Helper's elevated `WH_KEYBOARD_LL` callback (`AD-11` §3).
/// Tracks modifiers + lone-Win tap/chord state in-hook so `GetAsyncKeyState` lag cannot miss
/// `Ctrl+Shift+Esc` and pressing lone `Win` over elevated windows relays `ToggleStart` reliably.
pub fn evaluate_helper_ll_key_event_stateful(
    input: &HelperLlKeyEventInput,
    state: &mut HelperHookKeyState,
) -> HelperHookDecision {
    evaluate_helper_ll_key_event_stateful_at(input, state, monotonic_helper_tick_ms())
}

pub fn evaluate_helper_ll_key_event_stateful_at(
    input: &HelperLlKeyEventInput,
    state: &mut HelperHookKeyState,
    now_ms: u64,
) -> HelperHookDecision {
    let &HelperLlKeyEventInput {
        msg,
        vk,
        flags,
        dw_extra_info,
        fg_elevated,
        relay_mask,
        ctrl_down,
        shift_down,
        alt_down,
    } = input;
    let is_win = vk == VK_LWIN.0 || vk == VK_RWIN.0;
    let is_injected = (flags & (LLKHF_INJECTED_FLAG | LLKHF_LOWER_IL_INJECTED_FLAG)) != 0;
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    if vk == VK_DUMMY_MASK || dw_extra_info == TESTBAR_INJECTED_EXTRA_INFO {
        // If Medium-IL PrismBar released/masked Win UP via a tagged SendInput batch (e.g. after
        // focus left an elevated window mid-hold), clear our matching tracked Win key so helper's
        // state never stays wedged and hijacks subsequent Medium-IL typing.
        if dw_extra_info == TESTBAR_INJECTED_EXTRA_INFO && is_win && is_up {
            if vk == VK_LWIN.0 {
                state.lwin_down = false;
            } else {
                state.rwin_down = false;
            }
            if !state.is_any_win_down() {
                state.last_win_down_ms = 0;
                state.win_forwarded = false;
                state.win_combo_used = false;
                state.suppress_start_on_win_up = false;
                state.swallowed_chord_vk = None;
            }
        }
        return HelperHookDecision::default();
    }

    // Hardware / USB headset / wheel volume keys may arrive either physical or driver-injected.
    // Evaluate BEFORE `is_injected && !is_win` so elevated foreground windows never leak the
    // duplicate native Windows grey volume OSD (`AD-13`).
    if vk == VK_VOLUME_UP.0 || vk == VK_VOLUME_DOWN.0 || vk == VK_VOLUME_MUTE.0 {
        if fg_elevated && (relay_mask & HOTKEY_MASK_OSD_SWALLOW_VOLUME) != 0 {
            if is_down {
                if state.is_any_win_down() {
                    state.win_combo_used = true;
                }
                let delta = if vk == VK_VOLUME_UP.0 {
                    2
                } else if vk == VK_VOLUME_DOWN.0 {
                    -2
                } else {
                    0
                };
                return HelperHookDecision {
                    swallow: true,
                    action: Some(HelperRelayAction::OsdVolumeStep { delta }),
                    ..HelperHookDecision::default()
                };
            }
            if is_up {
                return HelperHookDecision {
                    swallow: true,
                    ..HelperHookDecision::default()
                };
            }
        }
        return HelperHookDecision::default();
    }

    if is_injected && !is_win {
        return HelperHookDecision::default();
    }

    state.update_tracked_modifiers(vk, is_down, is_up, now_ms);
    state.reconcile_tracked_modifiers(vk, is_down, flags, ctrl_down, shift_down, alt_down, now_ms);
    let eff_ctrl = ctrl_down || state.lctrl_down || state.rctrl_down;
    let eff_shift = shift_down || state.lshift_down || state.rshift_down;
    let eff_alt =
        alt_down || (flags & LLKHF_ALTDOWN_FLAG) != 0 || state.lalt_down || state.ralt_down;

    // Emergency recovery Ctrl+Alt+Shift+Esc MUST NEVER be swallowed, even during Alt+Tab session
    if vk == VK_ESCAPE.0 && is_down && eff_ctrl && eff_shift && eff_alt {
        state.alttab_session_active = false;
        state.ctrl_shift_esc_held = false;
        return HelperHookDecision::default();
    }

    // Swallow the matching VK_ESCAPE key-up after an intercepted Ctrl+Shift+Esc press
    if vk == VK_ESCAPE.0 && is_up && state.ctrl_shift_esc_held {
        state.ctrl_shift_esc_held = false;
        return HelperHookDecision {
            swallow: true,
            ..HelperHookDecision::default()
        };
    }

    if relay_mask == 0 && !state.alttab_session_active && !state.is_any_win_down() {
        return HelperHookDecision::default();
    }

    // Active Alt+Tab session over elevated window: relay navigation/commit/cancel even if focus shifted
    if state.alttab_session_active && (relay_mask & HOTKEY_MASK_ALTTAB) != 0 {
        if is_up && is_alt_vk(vk) {
            state.alttab_session_active = false;
            return HelperHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::AltTabCommit),
                masked_keyup_vk: Some(vk),
                ..HelperHookDecision::default()
            };
        }
        // Safety valve: if Alt UP was lost (e.g. UAC / Secure Desktop), auto-cancel without swallowing key
        if !eff_alt && !is_alt_vk(vk) && !is_shift_vk(vk) {
            state.alttab_session_active = false;
            return HelperHookDecision {
                swallow: false,
                action: Some(HelperRelayAction::AltTabCancel),
                ..HelperHookDecision::default()
            };
        }
        if is_down {
            if vk == VK_TAB.0 {
                return HelperHookDecision {
                    swallow: true,
                    action: Some(HelperRelayAction::AltTabStep { reverse: eff_shift }),
                    ..HelperHookDecision::default()
                };
            }
            if vk == VK_ESCAPE.0 {
                state.alttab_session_active = false;
                return HelperHookDecision {
                    swallow: true,
                    action: Some(HelperRelayAction::AltTabCancel),
                    suppress_alt_mask: true,
                    ..HelperHookDecision::default()
                };
            }
            let nav = match vk {
                x if x == VK_LEFT.0 => Some(AltTabDirection::Left),
                x if x == VK_RIGHT.0 => Some(AltTabDirection::Right),
                x if x == VK_UP.0 => Some(AltTabDirection::Up),
                x if x == VK_DOWN.0 => Some(AltTabDirection::Down),
                _ => None,
            };
            if let Some(direction) = nav {
                return HelperHookDecision {
                    swallow: true,
                    action: Some(HelperRelayAction::AltTabNavigate { direction }),
                    ..HelperHookDecision::default()
                };
            }
        }
        // Swallow orphan Tab/Arrow key-ups while Alt+Tab session owns navigation
        if is_up
            && (vk == VK_TAB.0
                || vk == VK_LEFT.0
                || vk == VK_RIGHT.0
                || vk == VK_UP.0
                || vk == VK_DOWN.0)
        {
            return HelperHookDecision {
                swallow: true,
                ..HelperHookDecision::default()
            };
        }
        return HelperHookDecision::default();
    }

    // Lone Win tap & Win+<chord> Hold-and-Forward over an elevated foreground window
    // (or completing an already-swallowed Win hold if foreground changed before Win Up).
    if is_win && (fg_elevated || state.is_any_win_down()) && (relay_mask & HELPER_ANY_WIN_CHORD_MASK) != 0
    {
        if is_down {
            let mut was_this_down = if vk == VK_LWIN.0 {
                state.lwin_down
            } else {
                state.rwin_down
            };
            if was_this_down
                && !state.win_forwarded
                && state.last_win_down_ms != 0
                && now_ms.saturating_sub(state.last_win_down_ms) > HELPER_WIN_STALE_HOLD_MS
            {
                was_this_down = false;
                state.lwin_down = false;
                state.rwin_down = false;
                state.win_combo_used = false;
                state.suppress_start_on_win_up = false;
                state.swallowed_chord_vk = None;
            }
            let other_down = if vk == VK_LWIN.0 {
                state.rwin_down
            } else {
                state.lwin_down
            };
            if vk == VK_LWIN.0 {
                state.lwin_down = true;
            } else {
                state.rwin_down = true;
            }
            state.last_win_down_ms = now_ms;

            if was_this_down {
                if eff_alt {
                    state.win_combo_used = true;
                }
                return HelperHookDecision {
                    swallow: !state.win_forwarded,
                    ..HelperHookDecision::default()
                };
            }

            if other_down {
                state.win_combo_used = true;
                if state.win_forwarded {
                    state.suppress_start_on_win_up = true;
                }
                return HelperHookDecision {
                    swallow: !state.win_forwarded,
                    ..HelperHookDecision::default()
                };
            }

            if eff_ctrl || eff_shift || eff_alt {
                // Swallow Win DOWN while another modifier is already held (matching Medium-IL)
                // so releasing the modifier before Win can never leak native Windows Start.
                state.win_combo_used = true;
                state.win_forwarded = false;
                state.suppress_start_on_win_up = false;
                state.swallowed_chord_vk = None;
                return HelperHookDecision {
                    swallow: true,
                    ..HelperHookDecision::default()
                };
            }

            state.win_forwarded = false;
            state.win_combo_used = false;
            state.suppress_start_on_win_up = false;
            state.swallowed_chord_vk = None;
            return HelperHookDecision {
                swallow: true,
                ..HelperHookDecision::default()
            };
        }
        if is_up {
            let was_this_down = if vk == VK_LWIN.0 {
                state.lwin_down
            } else {
                state.rwin_down
            };
            let other_down = if vk == VK_LWIN.0 {
                state.rwin_down
            } else {
                state.lwin_down
            };
            if vk == VK_LWIN.0 {
                state.lwin_down = false;
            } else {
                state.rwin_down = false;
            }
            if !was_this_down {
                if !other_down {
                    state.last_win_down_ms = 0;
                    state.win_forwarded = false;
                    state.win_combo_used = false;
                    state.suppress_start_on_win_up = false;
                    state.swallowed_chord_vk = None;
                    // Orphan Win UP over an elevated window (e.g. Win DOWN happened on Medium-IL
                    // before focus switched to an elevated window): swallow raw Win UP and emit
                    // atomic `[0xE8 DOWN, 0xE8 UP, vk UP]` so native Windows Start never pops.
                    if fg_elevated
                        && (relay_mask & HOTKEY_MASK_START_WIN) != 0
                        && !(eff_ctrl || eff_shift || eff_alt)
                    {
                        return HelperHookDecision {
                            swallow: true,
                            masked_keyup_vk: Some(vk),
                            ..HelperHookDecision::default()
                        };
                    }
                } else if state.win_forwarded {
                    state.suppress_start_on_win_up = true;
                }
                return HelperHookDecision::default();
            }
            if other_down {
                state.win_combo_used = true;
                if state.win_forwarded {
                    state.suppress_start_on_win_up = true;
                }
                return HelperHookDecision {
                    swallow: !state.win_forwarded,
                    ..HelperHookDecision::default()
                };
            }
            let was_forwarded = state.win_forwarded;
            let was_combo = state.win_combo_used || eff_alt;
            let suppress_mask = state.suppress_start_on_win_up;
            state.last_win_down_ms = 0;
            state.win_forwarded = false;
            state.win_combo_used = false;
            state.suppress_start_on_win_up = false;
            state.swallowed_chord_vk = None;
            if was_forwarded {
                if suppress_mask {
                    return HelperHookDecision {
                        swallow: true,
                        masked_keyup_vk: Some(vk),
                        ..HelperHookDecision::default()
                    };
                }
                return HelperHookDecision::default();
            }
            if !was_combo {
                if (relay_mask & HOTKEY_MASK_START_WIN) != 0 {
                    return HelperHookDecision {
                        swallow: true,
                        action: Some(HelperRelayAction::ToggleStart),
                        ..HelperHookDecision::default()
                    };
                }
                // Start override is disabled, while Win+E/Win+V/Win+X remain enabled: replay a
                // clean native Win tap so Windows Start still works over elevated windows.
                return HelperHookDecision {
                    swallow: true,
                    forward_native_win_tap_vk: Some(vk),
                    ..HelperHookDecision::default()
                };
            }
            return HelperHookDecision {
                swallow: true,
                ..HelperHookDecision::default()
            };
        }
    }

    if !is_win && state.is_any_win_down() {
        if !is_down {
            if state.swallowed_chord_vk == Some(vk) {
                state.swallowed_chord_vk = None;
                return HelperHookDecision {
                    swallow: true,
                    ..HelperHookDecision::default()
                };
            }
            return HelperHookDecision::default();
        }
        // If foreground exited an elevated window (or an unforwarded Win hold went stale) without
        // helper seeing physical Win UP (e.g. focus moved to Medium-IL and Medium-IL consumed Win UP),
        // clear the stale unforwarded Win state immediately so normal Medium-IL typing ('l', 'e', etc.)
        // is NEVER hijacked as Win+<key>!
        let stale_unforwarded = !state.win_forwarded
            && state.last_win_down_ms != 0
            && now_ms.saturating_sub(state.last_win_down_ms) > HELPER_WIN_STALE_HOLD_MS;
        if (!fg_elevated && !state.win_forwarded) || stale_unforwarded {
            state.lwin_down = false;
            state.rwin_down = false;
            state.last_win_down_ms = 0;
            state.win_forwarded = false;
            state.win_combo_used = false;
            state.suppress_start_on_win_up = false;
            state.swallowed_chord_vk = None;
            return HelperHookDecision::default();
        }
        // Intercept PrismBar Win+E, Win+V, Win+X over elevated windows too (including chained
        // after an earlier forwarded chord via 0xE8 Start suppression).
        if !eff_ctrl && !eff_shift && !eff_alt {
            if vk == b'E' as u16 && (relay_mask & HOTKEY_MASK_EXPLORER_WIN_E) != 0 {
                let is_repeat = state.swallowed_chord_vk == Some(vk);
                state.win_combo_used = true;
                state.swallowed_chord_vk = Some(vk);
                let need_mask = state.win_forwarded;
                if need_mask {
                    state.suppress_start_on_win_up = true;
                }
                return HelperHookDecision {
                    swallow: true,
                    action: if is_repeat {
                        None
                    } else {
                        Some(HelperRelayAction::OpenExplorer)
                    },
                    suppress_alt_mask: need_mask,
                    ..HelperHookDecision::default()
                };
            }
            if vk == b'V' as u16 && (relay_mask & HOTKEY_MASK_CLIPBOARD_WIN_V) != 0 {
                let is_repeat = state.swallowed_chord_vk == Some(vk);
                state.win_combo_used = true;
                state.swallowed_chord_vk = Some(vk);
                let need_mask = state.win_forwarded;
                if need_mask {
                    state.suppress_start_on_win_up = true;
                }
                return HelperHookDecision {
                    swallow: true,
                    action: if is_repeat {
                        None
                    } else {
                        Some(HelperRelayAction::ToggleClipboard)
                    },
                    suppress_alt_mask: need_mask,
                    ..HelperHookDecision::default()
                };
            }
            if vk == b'X' as u16 && (relay_mask & HOTKEY_MASK_WIN_X) != 0 {
                let is_repeat = state.swallowed_chord_vk == Some(vk);
                state.win_combo_used = true;
                state.swallowed_chord_vk = Some(vk);
                let need_mask = state.win_forwarded;
                if need_mask {
                    state.suppress_start_on_win_up = true;
                }
                return HelperHookDecision {
                    swallow: true,
                    action: if is_repeat {
                        None
                    } else {
                        Some(HelperRelayAction::OpenWinXMenu)
                    },
                    suppress_alt_mask: need_mask,
                    ..HelperHookDecision::default()
                };
            }
        }
        if state.win_forwarded || is_bare_modifier_vk(vk) {
            state.win_combo_used = true;
            return HelperHookDecision::default();
        }
        // Windows `winlogon` ignores injected Win+L; clear Win state and invoke `LockWorkStation`
        // off-hook so locking works reliably even when an elevated window has focus.
        if vk == b'L' as u16 && !eff_ctrl && !eff_shift && !eff_alt {
            state.lwin_down = false;
            state.rwin_down = false;
            state.last_win_down_ms = 0;
            state.win_forwarded = false;
            state.win_combo_used = false;
            state.suppress_start_on_win_up = false;
            state.swallowed_chord_vk = None;
            return HelperHookDecision {
                swallow: true,
                lock_workstation: true,
                ..HelperHookDecision::default()
            };
        }
        let win_vk = if state.lwin_down {
            VK_LWIN.0
        } else {
            VK_RWIN.0
        };
        state.win_forwarded = true;
        state.win_combo_used = true;
        return HelperHookDecision {
            swallow: true,
            forward_win_chord_vk: Some(win_vk),
            ..HelperHookDecision::default()
        };
    }

    if !fg_elevated || !is_down {
        return HelperHookDecision::default();
    }

    // Ctrl+Shift+Esc over an elevated window (never swallowing Ctrl+Alt+Shift+Esc emergency recovery)
    if vk == VK_ESCAPE.0
        && eff_ctrl
        && eff_shift
        && !eff_alt
        && (relay_mask & HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC) != 0
    {
        if state.ctrl_shift_esc_held {
            return HelperHookDecision {
                swallow: true,
                ..HelperHookDecision::default()
            };
        }
        state.ctrl_shift_esc_held = true;
        return HelperHookDecision {
            swallow: true,
            action: Some(HelperRelayAction::ToggleTaskManager),
            ..HelperHookDecision::default()
        };
    }

    // Alt+Tab / Alt+Shift+Tab initiation over an elevated window
    if vk == VK_TAB.0 && eff_alt && !eff_ctrl && (relay_mask & HOTKEY_MASK_ALTTAB) != 0 {
        state.alttab_session_active = true;
        return HelperHookDecision {
            swallow: true,
            action: Some(HelperRelayAction::AltTabStep { reverse: eff_shift }),
            suppress_alt_mask: true,
            ..HelperHookDecision::default()
        };
    }

    HelperHookDecision::default()
}

/// Strictly lock-free `WH_MOUSE_LL` observer for elevated windows: records mouse button clicks
/// while `Win` is held so `Win + Click` marks `win_combo_used` and never opens PrismBar Start.
unsafe extern "system" fn helper_ll_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 {
        let msg = wparam.0 as u32;
        if lparam.0 != 0 && crate::elevated_snap::has_active_helper_mouse_tools_relay() {
            let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            let injected = (ms.flags & crate::native_input::LLMHF_INJECTED_MASK) != 0;
            let wheel = ((ms.mouseData >> 16) as u16) as i16;
            let dec =
                crate::elevated_snap::decide_helper_mouse(msg, ms.pt.x, ms.pt.y, wheel, injected);
            if let Some(action) = dec.action {
                if let Ok(guard) = helper_relay_tx().try_lock() {
                    if let Some(tx) = guard.as_ref() {
                        let _ = tx.try_send(HelperRelayWork::Action(action));
                    }
                }
            }
            if dec.swallow {
                return LRESULT(1);
            }
        }
        if matches!(
            msg,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        ) {
            HELPER_WIN_COMBO_CLICK_FLAG.store(true, Ordering::Release);
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

/// Returns `true` only when a non-injected (physical) keyboard event should reconcile forwarded
/// `Win` key state against `GetAsyncKeyState`. Skipping injected events prevents the helper's own
/// forwarded `[Win DOWN, Space DOWN]` replay from seeing stale `GetAsyncKeyState == 0` and wiping
/// `win_forwarded` before physical `Win UP` arrives.
pub fn should_reconcile_helper_physical_win_keys(flags: u32, state: &HelperHookKeyState) -> bool {
    let is_injected = (flags & (LLKHF_INJECTED_FLAG | LLKHF_LOWER_IL_INJECTED_FLAG)) != 0;
    !is_injected && state.is_any_win_down() && state.win_forwarded
}

unsafe extern "system" fn helper_ll_keyboard_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code == HC_ACTION as i32 && lparam.0 != 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let vk = kb.vkCode as u16;
        let scan_code = kb.scanCode as u16;
        let flags = kb.flags.0;
        let extra = kb.dwExtraInfo;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

        // Clear latched modifier bit on physical release
        if is_up && (flags & (LLKHF_INJECTED_FLAG | LLKHF_LOWER_IL_INJECTED_FLAG)) == 0 {
            let mod_bit = modifier_bit_for_vk(vk);
            if mod_bit != 0 {
                HELPER_LATCHED_MODS.fetch_and(!mod_bit, Ordering::AcqRel);
            }
        }

        let is_hotkey_trigger_vk = vk == VK_LWIN.0
            || vk == VK_RWIN.0
            || vk == VK_ESCAPE.0
            || vk == VK_TAB.0
            || vk == VK_VOLUME_UP.0
            || vk == VK_VOLUME_DOWN.0
            || vk == VK_VOLUME_MUTE.0
            || crate::elevated_snap::is_helper_shot_hotkey_vk(vk);
        // M1 (AD-3): NEVER call OpenProcess on ordinary typing when Screenshots is enabled;
        // use cached foreground elevation and only probe synchronously on exact trigger VKs!
        let fg_elevated = if is_hotkey_trigger_vk {
            resolve_helper_fg_elevated_fast()
        } else {
            load_helper_fg_elevated()
        };
        if crate::elevated_snap::has_active_helper_tools_relay() {
            let ctrl = is_vk_down_async(VK_LCONTROL.0)
                || is_vk_down_async(VK_RCONTROL.0)
                || is_vk_down_async(VK_CONTROL.0);
            let shift = is_vk_down_async(VK_LSHIFT.0)
                || is_vk_down_async(VK_RSHIFT.0)
                || is_vk_down_async(VK_SHIFT.0);
            let alt = (flags & LLKHF_ALTDOWN_FLAG) != 0
                || is_vk_down_async(VK_LMENU.0)
                || is_vk_down_async(VK_RMENU.0)
                || is_vk_down_async(VK_MENU.0);
            let win = is_vk_down_async(VK_LWIN.0) || is_vk_down_async(VK_RWIN.0);
            let alttab_active = HELPER_RELAY_ALTTAB_ACTIVE.load(Ordering::Acquire);
            let dec = crate::elevated_snap::decide_helper_key(
                msg,
                vk,
                flags,
                fg_elevated,
                ctrl,
                alt,
                shift,
                win,
                alttab_active,
            );
            if let Some(action) = dec.action {
                if let Ok(guard) = helper_relay_tx().try_lock() {
                    if let Some(tx) = guard.as_ref() {
                        let _ = tx.try_send(HelperRelayWork::Action(action));
                    }
                }
            }
            if dec.swallow {
                return LRESULT(1);
            }
        }
        let mask = HELPER_RELAY_MASK.load(Ordering::Acquire);
        let reset_gen = HELPER_HOOK_RESET_GEN.load(Ordering::Acquire);
        let mut state = HELPER_HOOK_LOCAL_STATE
            .try_with(|cell| {
                let (prev_gen, prev_state) = cell.get();
                if prev_gen != reset_gen {
                    HelperHookKeyState::new()
                } else {
                    prev_state
                }
            })
            .unwrap_or_default();
        state.alttab_session_active = HELPER_RELAY_ALTTAB_ACTIVE.load(Ordering::Acquire);
        state.ctrl_shift_esc_held = HELPER_CTRL_SHIFT_ESC_HELD.load(Ordering::Acquire);

        // Reconcile Win+MouseClick over elevated windows (zero IPC/locks; physical events only).
        let is_injected = (flags & (LLKHF_INJECTED_FLAG | LLKHF_LOWER_IL_INJECTED_FLAG)) != 0;
        let is_win_vk = vk == VK_LWIN.0 || vk == VK_RWIN.0;
        let is_down_msg = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        if !is_injected {
            if is_win_vk && is_down_msg && !state.is_any_win_down() {
                HELPER_WIN_COMBO_CLICK_FLAG.store(false, Ordering::Release);
            } else if state.is_any_win_down()
                && HELPER_WIN_COMBO_CLICK_FLAG.swap(false, Ordering::AcqRel)
            {
                state.win_combo_used = true;
            }
        }

        if mask != 0
            || state.alttab_session_active
            || state.ctrl_shift_esc_held
            || state.is_any_win_down()
            || state.has_any_tracked_modifier()
        {
            if should_reconcile_helper_physical_win_keys(flags, &state) {
                state.reconcile_physical_win_keys(
                    is_vk_down_async(VK_LWIN.0),
                    is_vk_down_async(VK_RWIN.0),
                );
            }
            let lctrl = is_vk_down_async(VK_LCONTROL.0);
            let rctrl = is_vk_down_async(VK_RCONTROL.0);
            let ctrl = lctrl || rctrl || is_vk_down_async(VK_CONTROL.0);
            let lshift = is_vk_down_async(VK_LSHIFT.0);
            let rshift = is_vk_down_async(VK_RSHIFT.0);
            let shift = lshift || rshift || is_vk_down_async(VK_SHIFT.0);
            let lalt = is_vk_down_async(VK_LMENU.0);
            let ralt = is_vk_down_async(VK_RMENU.0);
            let alt = (flags & LLKHF_ALTDOWN_FLAG) != 0
                || lalt
                || ralt
                || is_vk_down_async(VK_MENU.0);

            let decision = evaluate_helper_ll_key_event_stateful(
                &HelperLlKeyEventInput {
                    msg,
                    vk,
                    flags,
                    dw_extra_info: extra,
                    fg_elevated,
                    relay_mask: mask,
                    ctrl_down: ctrl,
                    shift_down: shift,
                    alt_down: alt,
                },
                &mut state,
            );
            HELPER_RELAY_ALTTAB_ACTIVE.store(state.alttab_session_active, Ordering::Release);
            HELPER_CTRL_SHIFT_ESC_HELD.store(state.ctrl_shift_esc_held, Ordering::Release);

            if let Some(win_vk) = decision.forward_win_chord_vk {
                let inputs = build_win_chord_forward_inputs(win_vk, vk, scan_code, flags);
                let sent = SendInput(&inputs, size_of::<INPUT>() as i32);
                if sent as usize != inputs.len() {
                    state.win_forwarded = false;
                    let _ = HELPER_HOOK_LOCAL_STATE
                        .try_with(|cell| cell.set((reset_gen, state)));
                    return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
                }
                let win_bit = if win_vk == VK_RWIN.0 {
                    LATCHED_MOD_RWIN
                } else {
                    LATCHED_MOD_LWIN
                };
                HELPER_LATCHED_MODS.fetch_or(win_bit, Ordering::AcqRel);
                let _ = HELPER_HOOK_LOCAL_STATE.try_with(|cell| cell.set((reset_gen, state)));
                return LRESULT(1);
            }

            let _ = HELPER_HOOK_LOCAL_STATE.try_with(|cell| cell.set((reset_gen, state)));

            if decision.lock_workstation {
                if let Ok(guard) = helper_relay_tx().try_lock() {
                    if let Some(tx) = guard.as_ref() {
                        let _ = tx.try_send(HelperRelayWork::LockWorkstation);
                    }
                }
            }

            if let Some(action) = decision.action {
                match action {
                    HelperRelayAction::AltTabStep { .. } => {
                        let mut bits = 0u8;
                        if lalt || (!ralt && alt) {
                            bits |= LATCHED_MOD_LALT;
                        }
                        if ralt {
                            bits |= LATCHED_MOD_RALT;
                        }
                        if lshift {
                            bits |= LATCHED_MOD_LSHIFT;
                        }
                        if rshift {
                            bits |= LATCHED_MOD_RSHIFT;
                        }
                        if bits != 0 {
                            HELPER_LATCHED_MODS.fetch_or(bits, Ordering::AcqRel);
                        }
                    }
                    HelperRelayAction::ToggleTaskManager => {
                        let mut bits = 0u8;
                        if lctrl || (!rctrl && ctrl) {
                            bits |= LATCHED_MOD_LCTRL;
                        }
                        if rctrl {
                            bits |= LATCHED_MOD_RCTRL;
                        }
                        if lshift || (!rshift && shift) {
                            bits |= LATCHED_MOD_LSHIFT;
                        }
                        if rshift {
                            bits |= LATCHED_MOD_RSHIFT;
                        }
                        if bits != 0 {
                            HELPER_LATCHED_MODS.fetch_or(bits, Ordering::AcqRel);
                        }
                    }
                    HelperRelayAction::AltTabCommit | HelperRelayAction::AltTabCancel => {
                        HELPER_LATCHED_MODS
                            .fetch_and(!(LATCHED_MOD_LALT | LATCHED_MOD_RALT), Ordering::AcqRel);
                    }
                    HelperRelayAction::ToggleStart
                    | HelperRelayAction::OpenWinXMenu
                    | HelperRelayAction::OpenExplorer
                    | HelperRelayAction::ToggleClipboard
                    | HelperRelayAction::OsdVolumeStep { .. }
                    | HelperRelayAction::AltTabNavigate { .. }
                    | HelperRelayAction::TriggerScreenshot
                    | HelperRelayAction::EmergencyRestore
                    | HelperRelayAction::NativeInput { .. } => {}
                }

                if let Ok(guard) = helper_relay_tx().try_lock() {
                    if let Some(tx) = guard.as_ref() {
                        let _ = tx.try_send(HelperRelayWork::Action(action));
                    }
                }
            }

            // If Win UP arrived while Windows' Win+Space input switcher is visible (e.g. Win+Space
            // transitioned across IL boundaries), never mask Win UP with 0xE8 so Windows commits
            // the keyboard layout and closes its popup instead of stranding it over games.
            let bypass_mask_for_input_switcher = decision
                .masked_keyup_vk
                .is_some_and(|mk| mk == VK_LWIN.0 || mk == VK_RWIN.0)
                && crate::win_shell::is_input_switcher_visible();

            if let Some(tap_vk) = decision.forward_native_win_tap_vk {
                let inputs = build_native_win_tap_inputs(tap_vk);
                let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
            } else if let Some(mk_vk) = decision.masked_keyup_vk {
                if bypass_mask_for_input_switcher {
                    return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
                }
                let extended = (flags & LLKHF_EXTENDED_FLAG) != 0
                    || mk_vk == VK_LWIN.0
                    || mk_vk == VK_RWIN.0
                    || mk_vk == VK_RMENU.0;
                let inputs = build_masked_keyup_inputs(mk_vk, extended);
                let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
            } else if decision.suppress_alt_mask {
                let inputs = build_dummy_mask_inputs();
                let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
            }

            if decision.swallow {
                return LRESULT(1);
            }
        } else {
            let _ = HELPER_HOOK_LOCAL_STATE.try_with(|cell| cell.set((reset_gen, state)));
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

struct ElevatedRelayHooks {
    kb_tid: Arc<AtomicU32>,
    we_tid: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
}

impl ElevatedRelayHooks {
    fn start(
        active_writer: Arc<Mutex<Option<Arc<Mutex<SyncPipeWriter>>>>>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let kb_tid = Arc::new(AtomicU32::new(0));
        let we_tid = Arc::new(AtomicU32::new(0));

        let (tx, rx) = mpsc::sync_channel::<HelperRelayWork>(HELPER_RELAY_CHANNEL_CAP);
        *helper_relay_tx()
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(tx);

        // 1. Out-of-band WinEvent thread tracking foreground window elevation
        let we_tid_clone = Arc::clone(&we_tid);
        let stop_we = Arc::clone(&stop);
        let _ = std::thread::Builder::new()
            .name("prismbar-helper-winevent".to_string())
            .spawn(move || unsafe {
                let tid = GetCurrentThreadId();
                we_tid_clone.store(tid, Ordering::Release);
                let initial_fg = GetForegroundWindow();
                store_helper_fg_state(
                    initial_fg.0 as isize,
                    query_hwnd_is_elevated_off_hook(initial_fg),
                );
                let hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    0,
                    helper_fg_win_event_proc,
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                let mut msg = MSG::default();
                while !stop_we.load(Ordering::Acquire) && GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if hook != 0 {
                    let _ = UnhookWinEvent(hook);
                }
            });

        // 2. High-priority WH_KEYBOARD_LL thread (strictly lock-free & non-blocking)
        let kb_tid_clone = Arc::clone(&kb_tid);
        let stop_kb = Arc::clone(&stop);
        let _ = std::thread::Builder::new()
            .name("prismbar-helper-kbhook".to_string())
            .spawn(move || unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                let tid = GetCurrentThreadId();
                kb_tid_clone.store(tid, Ordering::Release);
                let hmod = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(helper_ll_keyboard_proc), hmod, 0)
                    .unwrap_or_default();
                let mouse_hook =
                    SetWindowsHookExW(WH_MOUSE_LL, Some(helper_ll_mouse_proc), hmod, 0)
                        .unwrap_or_default();
                let mut msg = MSG::default();
                while !stop_kb.load(Ordering::Acquire) && GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if !mouse_hook.is_invalid() {
                    let _ = UnhookWindowsHookEx(mouse_hook);
                }
                if !hook.is_invalid() {
                    let _ = UnhookWindowsHookEx(hook);
                }
            });

        // 3. Off-hook relay emitter thread: calls AllowSetForegroundWindow(uiPid) & writes Push frame
        let stop_emit = Arc::clone(&stop);
        let _ = std::thread::Builder::new()
            .name("prismbar-helper-relay-emit".to_string())
            .spawn(move || {
                while !stop_emit.load(Ordering::Acquire) {
                    match rx.recv_timeout(Duration::from_millis(250)) {
                        Ok(HelperRelayWork::LockWorkstation) => {
                            unsafe {
                                let _ = windows::Win32::System::Shutdown::LockWorkStation();
                            }
                        }
                        Ok(HelperRelayWork::Action(action)) => {
                            let ui_pid = HELPER_RELAY_UI_PID.load(Ordering::Acquire);
                            if ui_pid != 0 {
                                unsafe {
                                    let _ = AllowSetForegroundWindow(ui_pid);
                                }
                            }
                            let event_id =
                                HELPER_RELAY_EVENT_SEQ.fetch_add(1, Ordering::AcqRel) + 1;
                            let writer_opt = active_writer
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .clone();
                            if let Some(writer) = writer_opt {
                                let frame = HelperWireFrame::Push {
                                    event: HelperPushEvent::HotkeyRelay { event_id, action },
                                };
                                let guard = writer.lock().unwrap_or_else(|e| e.into_inner());
                                let _ = guard.write_frame(&frame);
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            });

        Self {
            kb_tid,
            we_tid,
            stop,
        }
    }

    fn disable_relay() {
        HELPER_RELAY_MASK.store(0, Ordering::Release);
        HELPER_RELAY_ALTTAB_ACTIVE.store(false, Ordering::Release);
        HELPER_CTRL_SHIFT_ESC_HELD.store(false, Ordering::Release);
        HELPER_HOOK_RESET_GEN.fetch_add(1, Ordering::Release);
        HELPER_RELAY_UI_PID.store(0, Ordering::Release);
        crate::elevated_snap::reset_helper_relay_tools_state();
        release_helper_latched_modifiers();
    }

    fn shutdown(&self) {
        Self::disable_relay();
        self.stop.store(true, Ordering::Release);
        *helper_relay_tx()
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        let ktid = self.kb_tid.load(Ordering::Acquire);
        if ktid != 0 {
            unsafe {
                let _ = PostThreadMessageW(ktid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        let wtid = self.we_tid.load(Ordering::Acquire);
        if wtid != 0 {
            unsafe {
                let _ = PostThreadMessageW(wtid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

impl Drop for ElevatedRelayHooks {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ======================= PRIVILEGED OPERATIONS & LIVE ETW NET =======================

pub const ETW_NET_SESSION_NAME: &str = "PrismBarEtwNet";
const ETW_NET_STALENESS_TTL: Duration = Duration::from_secs(3);
const INVALID_PROCESSTRACE_HANDLE_VAL: u64 = u64::MAX;

/// Kernel `TcpIp` ETW provider GUID (`{9a280ac0-c8e0-11d1-84e2-00c04fb998a2}`).
pub const TCPIP_PROVIDER_GUID: GUID = GUID::from_u128(0x9a280ac0_c8e0_11d1_84e2_00c04fb998a2);
/// Kernel `UdpIp` ETW provider GUID (`{bf3a50c5-a9c9-4988-a005-2df0b7c80f80}`).
pub const UDPIP_PROVIDER_GUID: GUID = GUID::from_u128(0xbf3a50c5_a9c9_4988_a005_2df0b7c80f80);
/// Dedicated session GUID for independent `EVENT_TRACE_SYSTEM_LOGGER_MODE` `"PrismBarEtwNet"`.
const PRISMBAR_ETW_SESSION_GUID: GUID = GUID::from_u128(0x7c4e29a1_8b63_4e5f_9a12_3d8b4c7e1f90);

static ETW_NET_ACCUM: OnceLock<Mutex<HashMap<u32, u64>>> = OnceLock::new();

fn etw_net_accum() -> &'static Mutex<HashMap<u32, u64>> {
    ETW_NET_ACCUM.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Pure parser for kernel `TcpIp` / `UdpIp` Send/Recv ETW event records.
/// Extracts `(pid, transferred_bytes)` for IPv4/IPv6 Send/Recv opcodes (`10`, `11`, `26`, `27`).
pub fn parse_etw_network_event(
    provider: &GUID,
    opcode: u8,
    header_pid: u32,
    user_data: &[u8],
) -> Option<(u32, u64)> {
    if *provider != TCPIP_PROVIDER_GUID && *provider != UDPIP_PROVIDER_GUID {
        return None;
    }
    // 10 = SendIPV4, 11 = RecvIPV4, 26 = SendIPV6, 27 = RecvIPV6
    if !matches!(opcode, 10 | 11 | 26 | 27) {
        return None;
    }
    if user_data.len() < 8 {
        return None;
    }
    let payload_pid = u32::from_le_bytes([user_data[0], user_data[1], user_data[2], user_data[3]]);
    let size = u32::from_le_bytes([user_data[4], user_data[5], user_data[6], user_data[7]]) as u64;
    let pid = if payload_pid != 0 && payload_pid != u32::MAX {
        payload_pid
    } else if header_pid != 0 && header_pid != u32::MAX {
        header_pid
    } else {
        return None;
    };
    if size == 0 || size > 64 * 1024 * 1024 {
        return None;
    }
    Some((pid, size))
}

unsafe extern "system" fn etw_net_event_record_callback(record: *mut EVENT_RECORD) {
    if record.is_null() {
        return;
    }
    let rec = &*record;
    let provider = rec.EventHeader.ProviderId;
    let opcode = rec.EventHeader.EventDescriptor.Opcode;
    let header_pid = rec.EventHeader.ProcessId;
    let data_len = rec.UserDataLength as usize;
    if rec.UserData.is_null() || data_len < 8 {
        return;
    }
    let slice = std::slice::from_raw_parts(rec.UserData as *const u8, data_len);
    if let Some((pid, bytes)) = parse_etw_network_event(&provider, opcode, header_pid, slice) {
        if let Ok(mut map) = etw_net_accum().try_lock() {
            let entry = map.entry(pid).or_insert(0);
            *entry = entry.saturating_add(bytes);
        }
    }
}

static ETW_NET_STOP_FLAG: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn etw_net_buffer_callback(_logfile: *mut EVENT_TRACE_LOGFILEW) -> u32 {
    if ETW_NET_STOP_FLAG.load(Ordering::Acquire) {
        0
    } else {
        1
    }
}

fn build_etw_properties_buffer(session_name: &str) -> (Vec<u64>, Vec<u16>) {
    let name_w = wide(session_name);
    let props_size = size_of::<EVENT_TRACE_PROPERTIES>();
    let name_bytes = name_w.len() * size_of::<u16>();
    let total_size = props_size + name_bytes + 64;
    let word_count = total_size.div_ceil(size_of::<u64>());
    let mut buf = vec![0u64; word_count];
    let byte_len = word_count * size_of::<u64>();
    unsafe {
        let base_ptr = buf.as_mut_ptr() as *mut u8;
        let props = &mut *(base_ptr as *mut EVENT_TRACE_PROPERTIES);
        props.Wnode.BufferSize = byte_len as u32;
        props.Wnode.Guid = PRISMBAR_ETW_SESSION_GUID;
        props.Wnode.ClientContext = 1; // QPC
        props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        props.BufferSize = 64; // 64 KB buffers
        props.MinimumBuffers = 2;
        props.MaximumBuffers = 8;
        props.FlushTimer = 1;
        props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
        props.EnableFlags = EVENT_TRACE_FLAG_NETWORK_TCPIP;
        props.LoggerNameOffset = props_size as u32;
        std::ptr::copy_nonoverlapping(
            name_w.as_ptr() as *const u8,
            base_ptr.add(props_size),
            name_bytes,
        );
    }
    (buf, name_w)
}

fn stop_etw_session_by_name(session_name: &str) {
    let (mut buf, name_w) = build_etw_properties_buffer(session_name);
    unsafe {
        let props = buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
        let _ = ControlTraceW(
            CONTROLTRACE_HANDLE::default(),
            PCWSTR(name_w.as_ptr()),
            props,
            EVENT_TRACE_CONTROL_STOP,
        );
    }
}

struct EtwNetController {
    running: bool,
    session_handle: u64,
    trace_handle: u64,
    stop_signal: Option<Arc<(Mutex<bool>, Condvar)>>,
    flush_join: Option<std::thread::JoinHandle<()>>,
    consume_join: Option<std::thread::JoinHandle<()>>,
}

impl EtwNetController {
    fn new() -> Self {
        Self {
            running: false,
            session_handle: 0,
            trace_handle: INVALID_PROCESSTRACE_HANDLE_VAL,
            stop_signal: None,
            flush_join: None,
            consume_join: None,
        }
    }

    /// Starts the independent `"PrismBarEtwNet"` real-time system logger and 1/s pipe push flusher.
    /// Returns `Err(HelperError::AccessDenied)` when lacking trace privileges (keeping `etw_active == false`).
    fn start(
        &mut self,
        active_writer: Arc<Mutex<Option<Arc<Mutex<SyncPipeWriter>>>>>,
    ) -> Result<(), HelperError> {
        if self.running {
            return Ok(());
        }
        ETW_NET_STOP_FLAG.store(false, Ordering::Release);
        etw_net_accum()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();

        let (mut props_buf, name_w) = build_etw_properties_buffer(ETW_NET_SESSION_NAME);
        let mut session_handle = CONTROLTRACE_HANDLE::default();
        let mut err = unsafe {
            StartTraceW(
                &mut session_handle,
                PCWSTR(name_w.as_ptr()),
                props_buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES,
            )
        };
        if err == ERROR_ALREADY_EXISTS {
            stop_etw_session_by_name(ETW_NET_SESSION_NAME);
            let (mut retry_buf, retry_name) = build_etw_properties_buffer(ETW_NET_SESSION_NAME);
            err = unsafe {
                StartTraceW(
                    &mut session_handle,
                    PCWSTR(retry_name.as_ptr()),
                    retry_buf.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES,
                )
            };
        }
        if err != ERROR_SUCCESS {
            if err == ERROR_ACCESS_DENIED {
                return Err(HelperError::AccessDenied(format!(
                    "StartTraceW({ETW_NET_SESSION_NAME}) denied: administrator trace privilege required"
                )));
            }
            return Err(HelperError::IoError(format!(
                "StartTraceW({ETW_NET_SESSION_NAME}) failed: {err:?}"
            )));
        }

        let mut log_name_w = wide(ETW_NET_SESSION_NAME);
        let mut logfile = EVENT_TRACE_LOGFILEW {
            LoggerName: PWSTR(log_name_w.as_mut_ptr()),
            Anonymous1: EVENT_TRACE_LOGFILEW_0 {
                ProcessTraceMode: PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD,
            },
            BufferCallback: Some(etw_net_buffer_callback),
            Anonymous2: EVENT_TRACE_LOGFILEW_1 {
                EventRecordCallback: Some(etw_net_event_record_callback),
            },
            ..Default::default()
        };
        let trace_h = unsafe { OpenTraceW(&mut logfile) };
        if trace_h.Value == INVALID_PROCESSTRACE_HANDLE_VAL {
            stop_etw_session_by_name(ETW_NET_SESSION_NAME);
            return Err(HelperError::IoError(
                "OpenTraceW(PrismBarEtwNet) returned invalid handle".to_string(),
            ));
        }

        let stop_signal = Arc::new((Mutex::new(false), Condvar::new()));
        let trace_val = trace_h.Value;
        let consume_join = std::thread::Builder::new()
            .name("prismbar-helper-etw-consume".to_string())
            .spawn(move || unsafe {
                let handles = [PROCESSTRACE_HANDLE { Value: trace_val }];
                let _ = ProcessTrace(&handles, None, None);
            })
            .ok();

        let flush_stop = Arc::clone(&stop_signal);
        let flush_join = std::thread::Builder::new()
            .name("prismbar-helper-etw-flush".to_string())
            .spawn(move || {
                let (lock, cvar) = &*flush_stop;
                let mut last_flush = Instant::now();
                loop {
                    let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                    if *guard {
                        break;
                    }
                    let (next_g, _) = cvar
                        .wait_timeout(guard, Duration::from_secs(1))
                        .unwrap_or_else(|e| e.into_inner());
                    if *next_g {
                        break;
                    }
                    drop(next_g);

                    let elapsed = last_flush.elapsed().as_secs_f64().max(0.25);
                    last_flush = Instant::now();
                    let drained: HashMap<u32, u64> = {
                        let mut acc = etw_net_accum().lock().unwrap_or_else(|e| e.into_inner());
                        std::mem::take(&mut *acc)
                    };
                    let mut rates: Vec<(u32, u64)> = Vec::with_capacity(drained.len());
                    for (pid, bytes) in drained {
                        let bps = (bytes as f64 / elapsed).round().max(0.0) as u64;
                        if bps > 0 {
                            rates.push((pid, bps));
                        }
                    }

                    let writer_opt = active_writer
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                    if let Some(writer) = writer_opt {
                        let frame = HelperWireFrame::Push {
                            event: HelperPushEvent::EtwNetTick { rates },
                        };
                        let guard = writer.lock().unwrap_or_else(|e| e.into_inner());
                        if guard.write_frame(&frame).is_err() {
                            break;
                        }
                    } else {
                        break;
                    }
                }
            })
            .ok();

        self.running = true;
        self.session_handle = session_handle.Value;
        self.trace_handle = trace_val;
        self.stop_signal = Some(stop_signal);
        self.consume_join = consume_join;
        self.flush_join = flush_join;
        Ok(())
    }

    fn stop(&mut self) {
        ETW_NET_STOP_FLAG.store(true, Ordering::Release);
        if let Some(sig) = self.stop_signal.take() {
            let (lock, cvar) = &*sig;
            let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
            *g = true;
            cvar.notify_all();
        }
        // Call ControlTraceW(STOP) BEFORE CloseTrace so the real-time session flushes and
        // wakes ProcessTrace promptly without hanging on buffer delivery.
        if self.running || self.session_handle != 0 {
            stop_etw_session_by_name(ETW_NET_SESSION_NAME);
            self.session_handle = 0;
            self.running = false;
        }
        if self.trace_handle != INVALID_PROCESSTRACE_HANDLE_VAL {
            let th = PROCESSTRACE_HANDLE {
                Value: self.trace_handle,
            };
            self.trace_handle = INVALID_PROCESSTRACE_HANDLE_VAL;
            unsafe {
                let _ = CloseTrace(th);
            }
        }
        etw_net_accum()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        if let Some(j) = self.flush_join.take() {
            let _ = j.join();
        }
        if let Some(j) = self.consume_join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for EtwNetController {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HelperProcessDetailsPayload {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub exe_path: Option<String>,
    pub command_line: Option<String>,
    pub working_dir: Option<String>,
    pub priority: Option<String>,
    pub threads: u32,
    pub handles: u32,
    pub suspended: bool,
    pub uptime_secs: Option<u64>,
    pub elevated: Option<bool>,
    pub is_ppl: bool,
}

#[repr(C)]
struct NtUnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *mut u16,
}

#[repr(C)]
struct NtProcessBasicInformation {
    exit_status: i32,
    peb_base_address: *mut c_void,
    affinity_mask: usize,
    base_priority: i32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
}

/// Queries process command line via kernel `NtQueryInformationProcess(ProcessCommandLineInformation = 60)`
/// using ONLY `PROCESS_QUERY_LIMITED_INFORMATION` — ZERO `ReadProcessMemory` ever called (`AD-2`).
pub fn query_process_command_line_safe(handle: HANDLE) -> Option<String> {
    type NtQueryInfoFn =
        unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;
    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005u32 as i32;
    const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;

    unsafe {
        let ntdll_w = wide("ntdll.dll");
        let hmod = LoadLibraryW(PCWSTR(ntdll_w.as_ptr())).ok()?;
        let cs = CString::new("NtQueryInformationProcess").ok()?;
        let ptr = GetProcAddress(hmod, PCSTR(cs.as_ptr() as *const u8))?;
        let func: NtQueryInfoFn = std::mem::transmute(ptr);

        let mut needed: u32 = 512;
        for _ in 0..3 {
            let cap = (needed as usize).clamp(128, 131_072);
            let word_count = cap.div_ceil(size_of::<u64>());
            let mut buf = vec![0u64; word_count];
            let buf_bytes = word_count * size_of::<u64>();
            let mut ret_len = 0u32;
            let status = func(
                handle,
                PROCESS_COMMAND_LINE_INFORMATION,
                buf.as_mut_ptr() as *mut c_void,
                buf_bytes as u32,
                &mut ret_len,
            );
            if status >= 0 && buf_bytes >= size_of::<NtUnicodeString>() {
                let us = &*(buf.as_ptr() as *const NtUnicodeString);
                let byte_len = us.length as usize;
                if us.buffer.is_null() || byte_len == 0 || (byte_len % 2) != 0 {
                    return None;
                }
                let ptr_addr = us.buffer as usize;
                let buf_start = buf.as_ptr() as usize;
                let buf_end = buf_start.saturating_add(buf_bytes);
                let Some(str_end) = ptr_addr.checked_add(byte_len) else {
                    return None;
                };
                if (ptr_addr % align_of::<u16>()) != 0
                    || ptr_addr < buf_start
                    || str_end > buf_end
                {
                    return None;
                }
                let units = byte_len / 2;
                let slice = std::slice::from_raw_parts(us.buffer, units);
                let s = String::from_utf16_lossy(slice).trim().to_string();
                return (!s.is_empty()).then_some(s);
            }
            if matches!(
                status,
                STATUS_BUFFER_OVERFLOW | STATUS_BUFFER_TOO_SMALL | STATUS_INFO_LENGTH_MISMATCH
            ) && ret_len > needed
                && ret_len <= 131_072
            {
                needed = ret_len + 64;
                continue;
            }
            break;
        }
        None
    }
}

/// Queries PPL protection via `NtQueryInformationProcess(ProcessProtectionInformation = 61)`.
pub fn query_process_is_ppl_safe(handle: HANDLE) -> bool {
    type NtQueryInfoFn =
        unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;
    const PROCESS_PROTECTION_INFORMATION: u32 = 61;
    unsafe {
        let ntdll_w = wide("ntdll.dll");
        let Ok(hmod) = LoadLibraryW(PCWSTR(ntdll_w.as_ptr())) else {
            return false;
        };
        let Ok(cs) = CString::new("NtQueryInformationProcess") else {
            return false;
        };
        let Some(ptr) = GetProcAddress(hmod, PCSTR(cs.as_ptr() as *const u8)) else {
            return false;
        };
        let func: NtQueryInfoFn = std::mem::transmute(ptr);
        let mut ps_protection: u8 = 0;
        let mut ret_len: u32 = 0;
        let status = func(
            handle,
            PROCESS_PROTECTION_INFORMATION,
            &mut ps_protection as *mut u8 as *mut c_void,
            1,
            &mut ret_len,
        );
        status >= 0 && (ps_protection & 0x07) != 0
    }
}

/// Queries parent PID via `NtQueryInformationProcess(ProcessBasicInformation = 0)`.
pub fn query_process_parent_pid_safe(handle: HANDLE) -> Option<u32> {
    type NtQueryInfoFn =
        unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;
    unsafe {
        let ntdll_w = wide("ntdll.dll");
        let hmod = LoadLibraryW(PCWSTR(ntdll_w.as_ptr())).ok()?;
        let cs = CString::new("NtQueryInformationProcess").ok()?;
        let ptr = GetProcAddress(hmod, PCSTR(cs.as_ptr() as *const u8))?;
        let func: NtQueryInfoFn = std::mem::transmute(ptr);
        let mut info = std::mem::zeroed::<NtProcessBasicInformation>();
        let mut ret_len = 0u32;
        let status = func(
            handle,
            0,
            &mut info as *mut _ as *mut c_void,
            size_of::<NtProcessBasicInformation>() as u32,
            &mut ret_len,
        );
        if status >= 0 && info.inherited_from_unique_process_id > 0 {
            Some(info.inherited_from_unique_process_id as u32)
        } else {
            None
        }
    }
}

pub fn map_priority_class_to_label(raw: u32) -> Option<&'static str> {
    if raw == 0 {
        return None;
    }
    if raw == IDLE_PRIORITY_CLASS.0 {
        Some("idle")
    } else if raw == BELOW_NORMAL_PRIORITY_CLASS.0 {
        Some("below_normal")
    } else if raw == NORMAL_PRIORITY_CLASS.0 {
        Some("normal")
    } else if raw == ABOVE_NORMAL_PRIORITY_CLASS.0 {
        Some("above_normal")
    } else if raw == HIGH_PRIORITY_CLASS.0 {
        Some("high")
    } else if raw == REALTIME_PRIORITY_CLASS.0 {
        Some("realtime")
    } else {
        Some("normal")
    }
}

pub fn filetime_to_uptime_secs(creation: FILETIME) -> Option<u64> {
    let ticks = ((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64);
    if ticks == 0 {
        return None;
    }
    const WINDOWS_TO_UNIX_EPOCH_SECS: u64 = 11_644_473_600;
    let unix_secs = (ticks / 10_000_000).checked_sub(WINDOWS_TO_UNIX_EPOCH_SECS)?;
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(now_secs.saturating_sub(unix_secs))
}

/// Inspects process details using strictly `PROCESS_QUERY_LIMITED_INFORMATION` + kernel syscalls
/// (never calling `ReadProcessMemory` on any process, guaranteeing `AD-2` safety).
pub fn inspect_process_details_os(pid: u32) -> Result<HelperProcessDetailsPayload, HelperError> {
    if pid == 0 {
        return Err(HelperError::InvalidRequest("pid is 0".to_string()));
    }
    let kernel_map = crate::telemetry::query_system_process_kernel_info();
    let kernel_info = kernel_map.get(&pid).copied();

    unsafe {
        let handle_res = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        let handle = match handle_res {
            Ok(h) => h,
            Err(e) => {
                if let Some(ki) = kernel_info {
                    // Never infer PPL from OpenProcess ERROR_ACCESS_DENIED (Medium IL also gets
                    // ACCESS_DENIED on ordinary non-PPL SYSTEM services). Only `query_process_is_ppl_safe`
                    // authoritatively sets `is_ppl`.
                    return Ok(HelperProcessDetailsPayload {
                        pid,
                        parent_pid: ki.parent_pid,
                        exe_path: None,
                        command_line: None,
                        working_dir: None,
                        priority: None,
                        threads: ki.threads,
                        handles: ki.handles,
                        suspended: ki.suspended,
                        uptime_secs: None,
                        elevated: None,
                        is_ppl: false,
                    });
                }
                return Err(classify_open_process_err(e, pid));
            }
        };
        let _guard = OwnedHandle::from_raw(handle);

        let mut exe_buf = vec![0u16; 32_768];
        let mut exe_len = exe_buf.len() as u32;
        let exe_path = if QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(exe_buf.as_mut_ptr()),
            &mut exe_len,
        )
        .is_ok()
            && exe_len > 0
        {
            Some(String::from_utf16_lossy(&exe_buf[..exe_len as usize]))
        } else {
            None
        };

        let command_line = query_process_command_line_safe(handle);
        let working_dir = exe_path
            .as_deref()
            .and_then(|p| Path::new(p).parent())
            .map(|p| p.to_string_lossy().to_string())
            .filter(|s| !s.is_empty());

        let priority = map_priority_class_to_label(GetPriorityClass(handle)).map(str::to_string);
        let parent_pid = query_process_parent_pid_safe(handle)
            .or_else(|| kernel_info.and_then(|k| k.parent_pid));
        let is_ppl = query_process_is_ppl_safe(handle);

        let mut handles = kernel_info.map(|k| k.handles).unwrap_or(0);
        if handles == 0 {
            let mut hcount = 0u32;
            if GetProcessHandleCount(handle, &mut hcount).is_ok() {
                handles = hcount;
            }
        }
        let threads = kernel_info.map(|k| k.threads).unwrap_or(0);
        let suspended = kernel_info.map(|k| k.suspended).unwrap_or(false);

        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let uptime_secs = if GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_ok() {
            filetime_to_uptime_secs(creation)
        } else {
            None
        };

        let elevated = {
            let mut tok = HANDLE::default();
            if OpenProcessToken(handle, TOKEN_QUERY, &mut tok).is_ok() {
                let _tg = OwnedHandle::from_raw(tok);
                let mut elev = TOKEN_ELEVATION::default();
                let mut ret_len = 0u32;
                if GetTokenInformation(
                    tok,
                    TokenElevation,
                    Some(&mut elev as *mut TOKEN_ELEVATION as *mut c_void),
                    size_of::<TOKEN_ELEVATION>() as u32,
                    &mut ret_len,
                )
                .is_ok()
                {
                    Some(elev.TokenIsElevated != 0)
                } else {
                    None
                }
            } else {
                None
            }
        };

        Ok(HelperProcessDetailsPayload {
            pid,
            parent_pid,
            exe_path,
            command_line,
            working_dir,
            priority,
            threads,
            handles,
            suspended,
            uptime_secs,
            elevated,
            is_ppl,
        })
    }
}

fn exec_soft_close_window(
    hwnd_raw: isize,
    helper_pid: u32,
    ui_pid: u32,
    watchdog_pid: u32,
) -> Result<HelperRpcResult, HelperError> {
    if hwnd_raw == 0 {
        return Err(HelperError::InvalidRequest("hwnd is 0".to_string()));
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        if !IsWindow(hwnd).as_bool() {
            return Err(HelperError::InvalidRequest(
                "Окно уже закрыто".to_string(),
            ));
        }
        let mut owner_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut owner_pid));
        if owner_pid != 0 {
            validate_target_pid(owner_pid, helper_pid, ui_pid, watchdog_pid)?;
        }
        PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).map_err(|e| {
            HelperError::AccessDenied(format!("PostMessageW(WM_CLOSE) failed: {e}"))
        })?;
    }
    Ok(HelperRpcResult::Ack { helper_pid: None })
}

fn is_fg_matching_focus_target(target: HWND, base: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        if fg == target || fg == base {
            return true;
        }
        let fg_root = GetAncestor(fg, GA_ROOTOWNER);
        !fg_root.0.is_null() && fg_root == base
    }
}

/// Elevated foreground focus relay (`145ff4bb`, `c2016a4e.#8`): raises an existing window across
/// UIPI/foreground-lock boundaries without injecting code or modifying any process state.
fn exec_focus_window(
    hwnd_raw: isize,
    helper_pid: u32,
    watchdog_pid: u32,
) -> Result<HelperRpcResult, HelperError> {
    if hwnd_raw == 0 {
        return Err(HelperError::InvalidRequest("hwnd is 0".to_string()));
    }
    unsafe {
        let base = HWND(hwnd_raw as *mut c_void);
        if !IsWindow(base).as_bool() {
            return Err(HelperError::InvalidRequest(
                "Окно больше не существует".to_string(),
            ));
        }
        let mut owner_pid = 0u32;
        GetWindowThreadProcessId(base, Some(&mut owner_pid));
        if owner_pid == 0 || owner_pid == helper_pid || (watchdog_pid != 0 && owner_pid == watchdog_pid) {
            return Err(HelperError::SelfProtected(
                "Фокусировка служебного процесса помощника запрещена".to_string(),
            ));
        }

        let is_iconic = IsIconic(base).as_bool();
        if is_iconic {
            if !IsHungAppWindow(base).as_bool() {
                let _ = ShowWindow(base, SW_RESTORE);
            } else {
                let _ = ShowWindowAsync(base, SW_RESTORE);
            }
        }

        let popup = GetLastActivePopup(base);
        let target = if !popup.0.is_null()
            && popup != base
            && IsWindow(popup).as_bool()
            && IsWindowVisible(popup).as_bool()
            && IsWindowEnabled(popup).as_bool()
        {
            popup
        } else {
            base
        };

        let mut target_pid = 0u32;
        let target_tid = if !IsHungAppWindow(target).as_bool() {
            GetWindowThreadProcessId(target, Some(&mut target_pid))
        } else {
            GetWindowThreadProcessId(target, Some(&mut target_pid));
            0
        };
        if target_pid != 0 {
            let _ = AllowSetForegroundWindow(target_pid);
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);

        let visible_target = IsWindowVisible(target).as_bool();
        if visible_target {
            let _ = BringWindowToTop(target);
        }
        let direct_ok = SetForegroundWindow(target).as_bool();
        if !direct_ok && !is_fg_matching_focus_target(target, base) {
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
            let attach_fg = fg_tid != 0 && fg_tid != cur_tid;
            let attach_target = target_tid != 0 && target_tid != cur_tid && target_tid != fg_tid;
            let fg_attached = attach_fg && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
            let target_attached =
                attach_target && AttachThreadInput(cur_tid, target_tid, true).as_bool();

            if visible_target {
                let _ = BringWindowToTop(target);
            }
            let _ = SetForegroundWindow(target);

            if target_attached {
                let _ = AttachThreadInput(cur_tid, target_tid, false);
            }
            if fg_attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
        }
        if visible_target && !is_fg_matching_focus_target(target, base) {
            SwitchToThisWindow(target, BOOL(1));
        }
    }
    Ok(HelperRpcResult::Ack { helper_pid: None })
}

fn classify_open_process_err(err: windows::core::Error, pid: u32) -> HelperError {
    if WIN32_ERROR::from_error(&err) == Some(ERROR_ACCESS_DENIED) {
        HelperError::PplProtected(format!(
            "Процесс PID {pid} защищён ядром Windows / античитом (PPL)"
        ))
    } else {
        HelperError::IoError(format!("OpenProcess({pid}) failed: {err}"))
    }
}

pub fn verify_process_create_time_match(
    expected_create_time: u64,
    actual_create_time: u64,
    pid: u32,
) -> Result<(), HelperError> {
    if expected_create_time != 0 && actual_create_time != expected_create_time {
        return Err(HelperError::InvalidRequest(format!(
            "PID {pid} был переиспользован другим процессом (время создания не совпадает)"
        )));
    }
    Ok(())
}

fn exec_kill_pid(pid: u32, expected_create_time: u64) -> Result<HelperRpcResult, HelperError> {
    unsafe {
        let access = if expected_create_time != 0 {
            PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION
        } else {
            PROCESS_TERMINATE
        };
        let handle = OpenProcess(access, false, pid)
            .map_err(|e| classify_open_process_err(e, pid))?;
        let _guard = OwnedHandle::from_raw(handle);
        if expected_create_time != 0 {
            let mut creation = FILETIME::default();
            let mut exit = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            if GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_err() {
                return Err(HelperError::AccessDenied(format!(
                    "Не удалось проверить время создания процесса PID {pid}"
                )));
            }
            let actual_ct =
                ((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64);
            verify_process_create_time_match(expected_create_time, actual_ct, pid)?;
        }
        TerminateProcess(handle, 1).map_err(|e| {
            if WIN32_ERROR::from_error(&e) == Some(ERROR_ACCESS_DENIED) {
                HelperError::PplProtected(format!("Невозможно завершить PID {pid}: {e}"))
            } else {
                HelperError::IoError(format!("TerminateProcess({pid}) failed: {e}"))
            }
        })?;
    }
    Ok(HelperRpcResult::Ack { helper_pid: None })
}

fn collect_descendant_pids(root_pid: u32) -> Vec<u32> {
    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return vec![root_pid];
        };
        let _guard = OwnedHandle::from_raw(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                children_map
                    .entry(entry.th32ParentProcessID)
                    .or_default()
                    .push(entry.th32ProcessID);
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
    }

    let mut visited = HashSet::new();
    let mut stack = vec![root_pid];
    let mut order = Vec::new();
    while let Some(pid) = stack.pop() {
        if !visited.insert(pid) {
            continue;
        }
        order.push(pid);
        if let Some(kids) = children_map.get(&pid) {
            for &kid in kids {
                if !visited.contains(&kid) {
                    stack.push(kid);
                }
            }
        }
    }
    order.reverse(); // Terminate leaf children first
    order
}

fn exec_kill_tree(
    root_pid: u32,
    helper_pid: u32,
    ui_pid: u32,
    watchdog_pid: u32,
) -> Result<HelperRpcResult, HelperError> {
    let pids = collect_descendant_pids(root_pid);
    let mut first_err: Option<HelperError> = None;
    let mut killed_any = false;
    for pid in pids {
        if validate_target_pid(pid, helper_pid, ui_pid, watchdog_pid).is_err() {
            continue;
        }
        match exec_kill_pid(pid, 0) {
            Ok(_) => killed_any = true,
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }
    if killed_any {
        Ok(HelperRpcResult::Ack { helper_pid: None })
    } else if let Some(err) = first_err {
        Err(err)
    } else {
        Ok(HelperRpcResult::Ack { helper_pid: None })
    }
}

fn exec_suspend_resume(pid: u32, suspend: bool) -> Result<HelperRpcResult, HelperError> {
    type NtProcFn = unsafe extern "system" fn(HANDLE) -> i32;
    unsafe {
        let handle = OpenProcess(PROCESS_SUSPEND_RESUME, false, pid)
            .map_err(|e| classify_open_process_err(e, pid))?;
        let _guard = OwnedHandle::from_raw(handle);
        let ntdll_w = wide("ntdll.dll");
        let hmod = LoadLibraryW(PCWSTR(ntdll_w.as_ptr()))
            .map_err(|e| HelperError::IoError(format!("LoadLibraryW(ntdll.dll): {e}")))?;
        let fn_name = if suspend {
            "NtSuspendProcess"
        } else {
            "NtResumeProcess"
        };
        let cs = CString::new(fn_name).expect("valid static cstr");
        let Some(ptr) = GetProcAddress(hmod, PCSTR(cs.as_ptr() as *const u8)) else {
            return Err(HelperError::IoError(format!(
                "missing export {fn_name} in ntdll.dll"
            )));
        };
        let func: NtProcFn = std::mem::transmute(ptr);
        let status = func(handle);
        if status < 0 {
            return Err(HelperError::PplProtected(format!(
                "{fn_name}({pid}) returned NTSTATUS 0x{:08X}",
                status as u32
            )));
        }
    }
    Ok(HelperRpcResult::Ack { helper_pid: None })
}

fn exec_set_priority(pid: u32, priority: SafeProcessPriority) -> Result<HelperRpcResult, HelperError> {
    let class = match priority {
        SafeProcessPriority::Idle => IDLE_PRIORITY_CLASS,
        SafeProcessPriority::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
        SafeProcessPriority::Normal => NORMAL_PRIORITY_CLASS,
        SafeProcessPriority::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
        SafeProcessPriority::High => HIGH_PRIORITY_CLASS,
    };
    unsafe {
        let handle = OpenProcess(PROCESS_SET_INFORMATION, false, pid)
            .map_err(|e| classify_open_process_err(e, pid))?;
        let _guard = OwnedHandle::from_raw(handle);
        SetPriorityClass(handle, class)
            .map_err(|e| HelperError::AccessDenied(format!("SetPriorityClass({pid}): {e}")))?;
    }
    Ok(HelperRpcResult::Ack { helper_pid: None })
}

fn extract_cstr_at(buf: &[u8], offset: u32) -> String {
    let off = offset as usize;
    if off == 0 || off >= buf.len() {
        return String::new();
    }
    let slice = &buf[off..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}

unsafe fn query_physical_drive_model(handle: HANDLE, idx: u32) -> String {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut buf = vec![0u8; 1024];
    let mut returned = 0u32;
    let ok = DeviceIoControl(
        handle,
        IOCTL_STORAGE_QUERY_PROPERTY,
        Some(&query as *const _ as *const c_void),
        size_of::<STORAGE_PROPERTY_QUERY>() as u32,
        Some(buf.as_mut_ptr() as *mut c_void),
        buf.len() as u32,
        Some(&mut returned),
        None,
    )
    .is_ok();
    if !ok || (returned as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return format!("NVMe #{idx}");
    }
    let desc = &*(buf.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR);
    let vendor = extract_cstr_at(&buf[..returned as usize], desc.VendorIdOffset);
    let product = extract_cstr_at(&buf[..returned as usize], desc.ProductIdOffset);
    let combined = match (vendor.is_empty(), product.is_empty()) {
        (true, true) => format!("NVMe #{idx}"),
        (true, false) => product,
        (false, true) => vendor,
        (false, false) if product.to_ascii_lowercase().starts_with(&vendor.to_ascii_lowercase()) => {
            product
        }
        (false, false) => format!("{vendor} {product}"),
    };
    combined
}

/// Tier-1 zero-driver NVMe/SATA storage temperature query across `PhysicalDrive0..7`
/// via `IOCTL_STORAGE_QUERY_PROPERTY` (`AD-14` §2).
fn exec_read_nvme_temps() -> Vec<NvmeTempReading> {
    let mut out = Vec::new();
    for idx in 0..8u32 {
        let path = format!(r"\\.\PhysicalDrive{idx}");
        let w = wide(&path);
        unsafe {
            let Ok(handle) = CreateFileW(
                PCWSTR(w.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                HANDLE::default(),
            ) else {
                continue;
            };
            let _guard = OwnedHandle::from_raw(handle);
            let query = STORAGE_PROPERTY_QUERY {
                PropertyId: StorageDeviceTemperatureProperty,
                QueryType: PropertyStandardQuery,
                AdditionalParameters: [0],
            };
            let mut desc = STORAGE_TEMPERATURE_DATA_DESCRIPTOR::default();
            let mut bytes_returned = 0u32;
            let ok = DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some(&query as *const _ as *const c_void),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(&mut desc as *mut _ as *mut c_void),
                size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() as u32,
                Some(&mut bytes_returned),
                None,
            )
            .is_ok();
            if ok && desc.InfoCount > 0 {
                let temp = desc.TemperatureInfo[0].Temperature as i32;
                if (1..=125).contains(&temp) {
                    let model = query_physical_drive_model(handle, idx);
                    out.push(NvmeTempReading {
                        drive_index: idx,
                        model,
                        temp_c: temp,
                    });
                }
            }
        }
    }
    out
}

// ======================= TIER 3 ZERO-TOCTOU PAWNIO LIFECYCLE (`AD-14`) =======================

pub const TIER3_STAGING_SDDL: &str = "D:P(A;OICI;GA;;;SY)(A;OICI;GA;;;BA)";
const PAWNIO_SERVICE_NAME: &str = "PawnIO";
const PAWNIO_DEFAULT_UNINSTALLER: &str = r"C:\Program Files\PawnIO\uninstall.exe";
const ERROR_SUCCESS_REBOOT_REQUIRED_CODE: u32 = 3010;
const PAWNIO_MAX_MODULE_BYTES: u64 = 2 * 1024 * 1024;

pub fn tier3_staging_dir() -> std::path::PathBuf {
    let base = std::env::var_os("ProgramData")
        .map(std::path::PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\ProgramData"));
    base.join("PrismBar").join("staging")
}

fn ensure_admin_only_staging_dir(dir: &Path) -> Result<(), HelperError> {
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            HelperError::IoError(format!("Не удалось создать папку '{}': {e}", parent.display()))
        })?;
    }
    let sd_mem = build_security_descriptor_from_sddl(TIER3_STAGING_SDDL)
        .map_err(HelperError::AccessDenied)?;
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd_mem.0,
        bInheritHandle: BOOL(0),
    };
    let dir_w = wide(&dir.to_string_lossy());
    unsafe {
        if let Err(e) = CreateDirectoryW(PCWSTR(dir_w.as_ptr()), Some(&sa)) {
            if WIN32_ERROR::from_error(&e) != Some(ERROR_ALREADY_EXISTS) {
                return Err(HelperError::IoError(format!(
                    "CreateDirectoryW('{}') failed: {e}",
                    dir.display()
                )));
            }
        }
        // Always enforce protected SYSTEM+Admins-only DACL even if directory pre-existed
        if !SetFileSecurityW(
            PCWSTR(dir_w.as_ptr()),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            PSECURITY_DESCRIPTOR(sd_mem.0),
        )
        .as_bool()
        {
            return Err(HelperError::AccessDenied(format!(
                "Не удалось применить admin-only ACL к staging-папке (Win32 {:?})",
                GetLastError()
            )));
        }
    }
    Ok(())
}

fn harden_staging_file_acl(path: &Path) -> Result<(), HelperError> {
    let sd_mem = build_security_descriptor_from_sddl(TIER3_STAGING_SDDL)
        .map_err(HelperError::AccessDenied)?;
    let w = wide(&path.to_string_lossy());
    unsafe {
        if !SetFileSecurityW(
            PCWSTR(w.as_ptr()),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            PSECURITY_DESCRIPTOR(sd_mem.0),
        )
        .as_bool()
        {
            return Err(HelperError::AccessDenied(format!(
                "Не удалось защитить файл staging ACL ('{}', Win32 {:?})",
                path.display(),
                GetLastError()
            )));
        }
    }
    Ok(())
}

fn verify_authenticode_signature(path: &Path) -> Result<(), HelperError> {
    let mut path_w = wide(&path.to_string_lossy());
    let mut file_info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path_w.as_mut_ptr()),
        hFile: HANDLE::default(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut wt_data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 {
            pFile: &mut file_info,
        },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action_guid = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let status = unsafe {
        WinVerifyTrust(
            HWND(-1isize as *mut c_void),
            &mut action_guid,
            &mut wt_data as *mut _ as *mut c_void,
        )
    };
    // Always close WinVerifyTrust state handle to prevent leaks
    wt_data.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe {
        let _ = WinVerifyTrust(
            HWND(-1isize as *mut c_void),
            &mut action_guid,
            &mut wt_data as *mut _ as *mut c_void,
        );
    }
    if status != 0 {
        return Err(HelperError::InvalidRequest(format!(
            "Цифровая подпись Authenticode не прошла проверку WinVerifyTrust (0x{:08X})",
            status as u32
        )));
    }
    Ok(())
}

fn extract_verified_pawnio_modules(
    zip_path: &Path,
    staging_dir: &Path,
) -> Result<Vec<String>, HelperError> {
    let file = std::fs::File::open(zip_path).map_err(|e| {
        HelperError::IoError(format!("Не удалось открыть архив PawnIO.Modules: {e}"))
    })?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| {
        HelperError::InvalidRequest(format!("Повреждённый ZIP-архив PawnIO.Modules: {e}"))
    })?;

    let wanted = [
        crate::sensors::PAWNIO_MODULE_INTEL_MSR,
        crate::sensors::PAWNIO_MODULE_AMD_FAM17,
    ];
    let mut extracted = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| HelperError::IoError(format!("Ошибка чтения записи ZIP: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry
            .name()
            .map_err(|e| HelperError::InvalidRequest(format!("Некорректное имя файла в ZIP: {e}")))?
            .replace('\\', "/");
        let base_name = raw_name.rsplit('/').next().unwrap_or("");
        let Some(&canonical_name) = wanted.iter().find(|w| w.eq_ignore_ascii_case(base_name)) else {
            continue;
        };
        if entry.size() == 0 || entry.size() > PAWNIO_MAX_MODULE_BYTES {
            return Err(HelperError::InvalidRequest(format!(
                "Недопустимый размер модуля {canonical_name} ({} байт)",
                entry.size()
            )));
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        std::io::Read::read_to_end(&mut entry, &mut bytes).map_err(|e| {
            HelperError::IoError(format!("Ошибка распаковки {canonical_name}: {e}"))
        })?;
        let dest = staging_dir.join(canonical_name);
        std::fs::write(&dest, &bytes).map_err(|e| {
            HelperError::IoError(format!("Не удалось записать {}: {e}", dest.display()))
        })?;
        harden_staging_file_acl(&dest)?;
        extracted.push(canonical_name.to_string());
    }

    if extracted.is_empty() {
        return Err(HelperError::InvalidRequest(
            "В архиве PawnIO.Modules не найдены подписанные модули IntelMSR.bin / AMDFamily17.bin"
                .to_string(),
        ));
    }
    Ok(extracted)
}

fn run_hidden_command_wait(
    exe: &Path,
    args: &str,
    timeout_ms: u32,
) -> Result<u32, HelperError> {
    let exe_str = exe.to_string_lossy();
    let has_path = exe.is_absolute() || exe.components().count() > 1;
    let cmdline = if args.trim().is_empty() {
        format!("\"{exe_str}\"")
    } else {
        format!("\"{exe_str}\" {args}")
    };
    let app_w = wide(&exe_str);
    let mut cmd_w = wide(&cmdline);
    // Pass NULL lpApplicationName for bare command names (e.g. `winget.exe`) so Windows searches PATH;
    // keep explicit `app_w` for rooted/qualified paths.
    let app_name = if has_path {
        PCWSTR(app_w.as_ptr())
    } else {
        PCWSTR::null()
    };
    unsafe {
        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        CreateProcessW(
            app_name,
            PWSTR(cmd_w.as_mut_ptr()),
            None,
            None,
            false,
            CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &si,
            &mut pi,
        )
        .map_err(|e| {
            HelperError::IoError(format!("Не удалось запустить '{}': {e}", exe.display()))
        })?;
        let _thread_g = OwnedHandle::from_raw(pi.hThread);
        let proc_g = OwnedHandle::from_raw(pi.hProcess);
        let Some(pg) = proc_g else {
            return Err(HelperError::IoError(
                "CreateProcessW не вернул дескриптор процесса".to_string(),
            ));
        };
        let wait = WaitForSingleObject(pg.raw(), timeout_ms);
        if wait != WAIT_OBJECT_0 {
            let _ = TerminateProcess(pg.raw(), 1);
            return Err(HelperError::Timeout(format!(
                "Превышено время ожидания выполнения '{}'",
                exe.file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| exe_str.to_string())
            )));
        }
        let mut exit_code: u32 = 0;
        GetExitCodeProcess(pg.raw(), &mut exit_code)
            .map_err(|e| HelperError::IoError(format!("GetExitCodeProcess failed: {e}")))?;
        Ok(exit_code)
    }
}

fn query_pawnio_service_state() -> (bool, bool) {
    unsafe {
        let Ok(scm) = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) else {
            return (false, false);
        };
        let svc_w = wide(PAWNIO_SERVICE_NAME);
        let result = match OpenServiceW(scm, PCWSTR(svc_w.as_ptr()), SERVICE_QUERY_STATUS) {
            Ok(svc) => {
                let mut status = SERVICE_STATUS::default();
                let running = QueryServiceStatus(svc, &mut status).is_ok()
                    && status.dwCurrentState == SERVICE_RUNNING;
                let _ = CloseServiceHandle(svc);
                (true, running)
            }
            Err(_) => (false, false),
        };
        let _ = CloseServiceHandle(scm);
        result
    }
}

fn probe_pawnio_device_openable() -> bool {
    let device_w = wide(r"\\.\PawnIO");
    unsafe {
        match CreateFileW(
            PCWSTR(device_w.as_ptr()),
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        ) {
            Ok(h) => {
                let _g = OwnedHandle::from_raw(h);
                true
            }
            Err(_) => false,
        }
    }
}

fn detect_staged_module_for_cpu(staging_dir: &Path) -> Option<String> {
    match crate::sensors::detect_cpu_vendor_family() {
        crate::sensors::CpuVendorFamily::Intel => {
            let p = staging_dir.join(crate::sensors::PAWNIO_MODULE_INTEL_MSR);
            p.exists()
                .then(|| crate::sensors::PAWNIO_MODULE_INTEL_MSR.to_string())
        }
        crate::sensors::CpuVendorFamily::AmdFamily17To1A { .. } => {
            let p = staging_dir.join(crate::sensors::PAWNIO_MODULE_AMD_FAM17);
            p.exists()
                .then(|| crate::sensors::PAWNIO_MODULE_AMD_FAM17.to_string())
        }
        crate::sensors::CpuVendorFamily::Unsupported => None,
    }
}

struct PawnIoSession {
    handle: OwnedHandle,
    vendor: crate::sensors::CpuVendorFamily,
    module_name: String,
    intel_tjmax: Option<u8>,
}

static PAWNIO_SESSION: OnceLock<Mutex<Option<PawnIoSession>>> = OnceLock::new();
static TIER3_REBOOT_REQUIRED: AtomicBool = AtomicBool::new(false);

fn pawnio_session_lock() -> &'static Mutex<Option<PawnIoSession>> {
    PAWNIO_SESSION.get_or_init(|| Mutex::new(None))
}

/// Closes any cached open `\\.\PawnIO` handle immediately (required before 1-click Uninstall,
/// on Helper Shutdown, and on client disconnect).
pub fn close_cached_pawnio_session() {
    let mut guard = pawnio_session_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _ = guard.take();
}

unsafe fn pawnio_execute_fn(
    handle: HANDLE,
    fn_name: &str,
    args: &[u64],
    out_u64_len: usize,
) -> Result<Vec<u64>, String> {
    let in_buf = crate::sensors::build_pawnio_execute_input(fn_name, args)?;
    let mut out_buf = vec![0u64; out_u64_len.max(1)];
    let mut returned = 0u32;
    DeviceIoControl(
        handle,
        crate::sensors::IOCTL_PIO_EXECUTE_FN,
        Some(in_buf.as_ptr() as *const c_void),
        in_buf.len() as u32,
        Some(out_buf.as_mut_ptr() as *mut c_void),
        (out_buf.len() * size_of::<u64>()) as u32,
        Some(&mut returned),
        None,
    )
    .map_err(|e| format!("IOCTL_PIO_EXECUTE_FN({fn_name}) failed: {e}"))?;
    Ok(out_buf)
}

fn acquire_pci_access_mutex() -> Option<OwnedHandle> {
    let name_w = wide(r"Global\Access_PCI");
    unsafe {
        let handle = OpenMutexW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
            false,
            PCWSTR(name_w.as_ptr()),
        )
        .or_else(|_| CreateMutexW(None, false, PCWSTR(name_w.as_ptr())))
        .ok()?;
        let guard = OwnedHandle::from_raw(handle)?;
        if WaitForSingleObject(guard.raw(), 40) == WAIT_OBJECT_0 {
            Some(guard)
        } else {
            None
        }
    }
}

fn ensure_pawnio_session(slot: &mut Option<PawnIoSession>) -> Result<&mut PawnIoSession, String> {
    if slot.is_some() {
        return Ok(slot.as_mut().unwrap());
    }
    let vendor = crate::sensors::detect_cpu_vendor_family();
    let module_name = match vendor {
        crate::sensors::CpuVendorFamily::Intel => crate::sensors::PAWNIO_MODULE_INTEL_MSR,
        crate::sensors::CpuVendorFamily::AmdFamily17To1A { .. } => {
            crate::sensors::PAWNIO_MODULE_AMD_FAM17
        }
        crate::sensors::CpuVendorFamily::Unsupported => {
            return Err("Процессор не поддерживается модулями PawnIO".to_string());
        }
    };

    let staging = tier3_staging_dir();
    let module_path = staging.join(module_name);
    let module_bytes = std::fs::read(&module_path).map_err(|_| {
        format!("Подписанный модуль {module_name} не найден в защищённой папке staging")
    })?;
    if module_bytes.is_empty() || (module_bytes.len() as u64) > PAWNIO_MAX_MODULE_BYTES {
        return Err(format!("Некорректный размер модуля {module_name}"));
    }

    let device_w = wide(r"\\.\PawnIO");
    let handle = unsafe {
        CreateFileW(
            PCWSTR(device_w.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        )
        .map_err(|e| format!("Не удалось открыть устройство \\\\.\\PawnIO: {e}"))?
    };
    let owned = OwnedHandle::from_raw(handle)
        .ok_or_else(|| "CreateFileW(\\\\.\\PawnIO) вернул пустой дескриптор".to_string())?;

    let mut returned = 0u32;
    unsafe {
        DeviceIoControl(
            owned.raw(),
            crate::sensors::IOCTL_PIO_LOAD_BINARY,
            Some(module_bytes.as_ptr() as *const c_void),
            module_bytes.len() as u32,
            None,
            0,
            Some(&mut returned),
            None,
        )
        .map_err(|e| format!("IOCTL_PIO_LOAD_BINARY({module_name}) failed: {e}"))?;
    }

    *slot = Some(PawnIoSession {
        handle: owned,
        vendor,
        module_name: module_name.to_string(),
        intel_tjmax: None,
    });
    Ok(slot.as_mut().unwrap())
}

fn exec_read_tier3_cpu_temp() -> (Option<f32>, String) {
    let mut guard = pawnio_session_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let sess = match ensure_pawnio_session(&mut guard) {
        Ok(s) => s,
        Err(_) => return (None, "unavailable".to_string()),
    };

    let read_res: Result<Option<f32>, String> = (|| match sess.vendor {
        crate::sensors::CpuVendorFamily::Intel => unsafe {
            let tjmax = match sess.intel_tjmax {
                Some(t) => t,
                None => {
                    let t = pawnio_execute_fn(sess.handle.raw(), "ioctl_read_msr", &[0x1A2], 1)
                        .ok()
                        .and_then(|v| v.first().copied())
                        .map(crate::sensors::decode_intel_tjmax)
                        .unwrap_or(100);
                    sess.intel_tjmax = Some(t);
                    t
                }
            };
            let pkg = pawnio_execute_fn(sess.handle.raw(), "ioctl_read_msr", &[0x1B1], 1)
                .ok()
                .and_then(|v| v.first().copied())
                .and_then(|val| crate::sensors::decode_intel_pkg_temp(tjmax, val));
            if pkg.is_some() {
                Ok(pkg)
            } else {
                let core0 = pawnio_execute_fn(sess.handle.raw(), "ioctl_read_msr", &[0x19C], 1)?
                    .first()
                    .copied()
                    .and_then(|val| crate::sensors::decode_intel_pkg_temp(tjmax, val));
                Ok(core0)
            }
        },
        crate::sensors::CpuVendorFamily::AmdFamily17To1A { .. } => unsafe {
            let pci_lock = acquire_pci_access_mutex();
            let res = pawnio_execute_fn(sess.handle.raw(), "ioctl_read_smn", &[0x0005_9800], 1);
            if let Some(ref ml) = pci_lock {
                let _ = ReleaseMutex(ml.raw());
            }
            let out = res?;
            Ok(out
                .first()
                .copied()
                .and_then(|v| crate::sensors::decode_amd_smn_tctl(v as u32)))
        },
        crate::sensors::CpuVendorFamily::Unsupported => Ok(None),
    })();

    match read_res {
        Ok(Some(temp)) => (Some(temp), "PawnIO".to_string()),
        Ok(None) => (None, "unavailable".to_string()),
        Err(_) => {
            // Reset session handle on IOCTL failure so next poll cleanly re-opens if available
            let _ = guard.take();
            (None, "unavailable".to_string())
        }
    }
}

fn probe_pawnio_status_full(reboot_required: bool) -> HelperRpcResult {
    let reboot_required = reboot_required || TIER3_REBOOT_REQUIRED.load(Ordering::Acquire);
    let active = probe_pawnio_device_openable();
    let (svc_present, svc_running) = query_pawnio_service_state();
    let uninstaller_present = Path::new(PAWNIO_DEFAULT_UNINSTALLER).exists();
    let staging_dir = tier3_staging_dir();
    let module_loaded = {
        let g = pawnio_session_lock()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        g.as_ref()
            .map(|s| s.module_name.clone())
            .or_else(|| detect_staged_module_for_cpu(&staging_dir))
    };
    let installed = active || svc_present || uninstaller_present;
    let detail = if reboot_required {
        "Требуется перезагрузка Windows для завершения операции с PawnIO".to_string()
    } else if active && module_loaded.is_some() {
        format!(
            "PawnIO активен ({})",
            module_loaded.as_deref().unwrap_or("модуль готов")
        )
    } else if active {
        "PawnIO активен, но подписанные модули не установлены в staging".to_string()
    } else if installed {
        if svc_running {
            "Служба PawnIO запущена, устройство недоступно".to_string()
        } else {
            "PawnIO установлен, служба не запущена".to_string()
        }
    } else {
        "Уровень 3 не установлен (античит-совместимый режим)".to_string()
    };
    HelperRpcResult::Tier3SensorStatus {
        installed,
        active,
        reboot_required,
        module_loaded,
        detail,
    }
}

fn cleanup_staging_artifacts(staging_dir: &Path) {
    for name in [
        crate::sensors::PAWNIO_SETUP_FILENAME,
        crate::sensors::PAWNIO_MODULES_FILENAME,
        crate::sensors::PAWNIO_MODULE_INTEL_MSR,
        crate::sensors::PAWNIO_MODULE_AMD_FAM17,
    ] {
        let _ = std::fs::remove_file(staging_dir.join(name));
    }
}

/// Zero-TOCTOU Tier 3 `Install` / `Uninstall` / `Status` inside Elevated Helper (`AD-14` §2).
fn exec_manage_tier3_sensor(
    action: Tier3SensorAction,
    staged_paths: &[String],
) -> Result<HelperRpcResult, HelperError> {
    match action {
        Tier3SensorAction::Status => Ok(probe_pawnio_status_full(false)),
        Tier3SensorAction::Install => {
            if staged_paths.len() < 2 {
                return Err(HelperError::InvalidRequest(
                    "Для установки Уровня 3 требуются пути к PawnIO_setup.exe и архиву PawnIO.Modules"
                        .to_string(),
                ));
            }
            let src_setup = Path::new(staged_paths[0].trim());
            let src_zip = Path::new(staged_paths[1].trim());
            if !src_setup.is_file() || !src_zip.is_file() {
                return Err(HelperError::InvalidRequest(
                    "Временные файлы загрузки PawnIO не найдены".to_string(),
                ));
            }

            // 1. Create and harden %ProgramData%\PrismBar\staging\ strictly to SYSTEM + Admins
            let staging_dir = tier3_staging_dir();
            ensure_admin_only_staging_dir(&staging_dir)?;

            // 2. Copy untrusted Medium-IL temp files into locked admin-only staging (zero TOCTOU)
            let locked_setup = staging_dir.join(crate::sensors::PAWNIO_SETUP_FILENAME);
            let locked_zip = staging_dir.join(crate::sensors::PAWNIO_MODULES_FILENAME);
            std::fs::copy(src_setup, &locked_setup).map_err(|e| {
                HelperError::IoError(format!("Не удалось скопировать установщик в staging: {e}"))
            })?;
            if let Err(err) = harden_staging_file_acl(&locked_setup) {
                cleanup_staging_artifacts(&staging_dir);
                return Err(err);
            }
            if let Err(e) = std::fs::copy(src_zip, &locked_zip) {
                cleanup_staging_artifacts(&staging_dir);
                return Err(HelperError::IoError(format!(
                    "Не удалось скопировать архив модулей в staging: {e}"
                )));
            }
            if let Err(err) = harden_staging_file_acl(&locked_zip) {
                cleanup_staging_artifacts(&staging_dir);
                return Err(err);
            }

            // 3. Verify compiled-in pinned SHA-256 digests on the locked staging copies
            if let Err(msg) =
                crate::sensors::verify_file_sha256(&locked_setup, crate::sensors::PAWNIO_SETUP_SHA256)
            {
                cleanup_staging_artifacts(&staging_dir);
                return Err(HelperError::InvalidRequest(msg));
            }
            if let Err(msg) = crate::sensors::verify_file_sha256(
                &locked_zip,
                crate::sensors::PAWNIO_MODULES_SHA256,
            ) {
                cleanup_staging_artifacts(&staging_dir);
                return Err(HelperError::InvalidRequest(msg));
            }

            // 4. Verify Authenticode signature of the locked installer via WinVerifyTrust
            if let Err(err) = verify_authenticode_signature(&locked_setup) {
                cleanup_staging_artifacts(&staging_dir);
                return Err(err);
            }

            // 5. Extract signed IntelMSR.bin and AMDFamily17.bin inside locked staging
            if let Err(err) = extract_verified_pawnio_modules(&locked_zip, &staging_dir) {
                cleanup_staging_artifacts(&staging_dir);
                return Err(err);
            }

            // 6. Install PawnIO silently only if \\.\PawnIO is not already active
            let mut reboot_required = false;
            if !probe_pawnio_device_openable() {
                match run_hidden_command_wait(&locked_setup, "-silent", 45_000) {
                    Ok(exit_code) if exit_code == ERROR_SUCCESS_REBOOT_REQUIRED_CODE => {
                        reboot_required = true;
                    }
                    Ok(0) => {}
                    Ok(exit_code) => {
                        cleanup_staging_artifacts(&staging_dir);
                        return Err(HelperError::IoError(format!(
                            "Установщик PawnIO завершился с кодом {exit_code}"
                        )));
                    }
                    Err(err) => {
                        cleanup_staging_artifacts(&staging_dir);
                        return Err(err);
                    }
                }
            }

            TIER3_REBOOT_REQUIRED.store(reboot_required, Ordering::Release);

            // Drop any stale cached handle and re-probe clean state
            close_cached_pawnio_session();
            Ok(probe_pawnio_status_full(reboot_required))
        }
        Tier3SensorAction::Uninstall => {
            // 1. Explicitly close all open \\.\PawnIO handles FIRST so driver can unload cleanly
            close_cached_pawnio_session();

            let staging_dir = tier3_staging_dir();
            let default_uninstaller = Path::new(PAWNIO_DEFAULT_UNINSTALLER);
            let staged_setup = staging_dir.join(crate::sensors::PAWNIO_SETUP_FILENAME);
            let mut reboot_required = false;

            if default_uninstaller.is_file() {
                let code =
                    run_hidden_command_wait(default_uninstaller, "-uninstall -silent", 45_000)?;
                if code == ERROR_SUCCESS_REBOOT_REQUIRED_CODE {
                    reboot_required = true;
                } else if code != 0 {
                    return Err(HelperError::IoError(format!(
                        "Удаление PawnIO завершилось с кодом {code}"
                    )));
                }
            } else if staged_setup.is_file() {
                let code = run_hidden_command_wait(&staged_setup, "-uninstall -silent", 45_000)?;
                if code == ERROR_SUCCESS_REBOOT_REQUIRED_CODE {
                    reboot_required = true;
                } else if code != 0 {
                    return Err(HelperError::IoError(format!(
                        "Удаление PawnIO через setup завершилось с кодом {code}"
                    )));
                }
            } else {
                // Fallback: winget uninstall if PawnIO was installed externally via winget
                let (svc_present, _) = query_pawnio_service_state();
                if svc_present || probe_pawnio_device_openable() {
                    let winget = Path::new("winget.exe");
                    if let Ok(code) = run_hidden_command_wait(
                        winget,
                        "uninstall --id namazso.PawnIO --silent --accept-source-agreements",
                        45_000,
                    ) {
                        if code == ERROR_SUCCESS_REBOOT_REQUIRED_CODE {
                            reboot_required = true;
                        }
                    }
                }
            }

            // 2. Clean staged modules and archives
            cleanup_staging_artifacts(&staging_dir);

            // 3. Verify absence of \\.\PawnIO device and PawnIO SCM service
            let still_active = probe_pawnio_device_openable();
            let (svc_present, _) = query_pawnio_service_state();
            if still_active || svc_present {
                reboot_required = true;
            }

            TIER3_REBOOT_REQUIRED.store(reboot_required, Ordering::Release);

            Ok(probe_pawnio_status_full(reboot_required))
        }
    }
}

// ======================= TASK SCHEDULER MANAGEMENT (AD-11 §1) =======================

fn is_task_not_found(hr: HRESULT) -> bool {
    hr == HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0)
        || hr == HRESULT::from_win32(ERROR_PATH_NOT_FOUND.0)
}

fn is_task_access_denied(hr: HRESULT) -> bool {
    hr == HRESULT::from_win32(ERROR_ACCESS_DENIED.0) || hr == HRESULT(0x8007_0005u32 as i32)
}

/// Attempts to start an already-registered `\PrismBar\ElevatedHelper` task via Windows Task Scheduler.
/// Returns `Ok(true)` if `Run()` was dispatched, `Ok(false)` if the task does not exist,
/// or `Err(russian_message)` if disabled or rejected by Task Scheduler permissions.
pub fn trigger_helper_scheduled_task() -> Result<bool, String> {
    let com = crate::windows_tracker::ComGuard::init_sta();
    if !com.is_usable() {
        return Err("Не удалось инициализировать COM для Планировщика заданий Windows".to_string());
    }
    let result = (|| -> Result<bool, String> {
        unsafe {
            let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Не удалось открыть Планировщик заданий Windows: {e}"))?;
            let empty = VARIANT::default();
            service
                .Connect(&empty, &empty, &empty, &empty)
                .map_err(|e| format!("Не удалось подключиться к Планировщику заданий Windows: {e}"))?;

            let folder = match service.GetFolder(&BSTR::from(HELPER_TASK_FOLDER)) {
                Ok(f) => f,
                Err(err) if is_task_not_found(err.code()) => return Ok(false),
                Err(err) if is_task_access_denied(err.code()) => {
                    return Err(
                        "Windows не разрешила доступ к задаче помощника без прав администратора. Нажмите «Обновить задачу помощника (UAC)» или «Запустить один раз (UAC)»."
                            .to_string(),
                    );
                }
                Err(err) => {
                    return Err(format!("Не удалось найти папку задачи помощника: {err}"));
                }
            };

            let task = match folder.GetTask(&BSTR::from(HELPER_TASK_NAME)) {
                Ok(t) => t,
                Err(err) if is_task_not_found(err.code()) => return Ok(false),
                Err(err) if is_task_access_denied(err.code()) => {
                    return Err(
                        "Windows не разрешила запустить задачу помощника без прав администратора. Нажмите «Обновить задачу помощника (UAC)» или «Запустить один раз (UAC)»."
                            .to_string(),
                    );
                }
                Err(err) => {
                    return Err(format!("Не удалось получить задачу помощника: {err}"));
                }
            };

            if let Ok(enabled) = task.Enabled() {
                if enabled == VARIANT_FALSE {
                    return Err(
                        "Задача помощника отключена в Планировщике заданий. Нажмите «Обновить задачу помощника (UAC)»."
                            .to_string(),
                    );
                }
            }

            let run_out = match task.Run(&empty) {
                Ok(running) => {
                    drop(running);
                    Ok(true)
                }
                Err(err) if is_task_access_denied(err.code()) => Err(
                    "Windows не разрешила запустить задачу помощника без прав администратора. Нажмите «Обновить задачу помощника (UAC)» или «Запустить один раз (UAC)»."
                        .to_string(),
                ),
                Err(err) => Err(format!(
                    "Не удалось запустить задачу помощника в Планировщике заданий: {err}"
                )),
            };
            run_out
        }
    })();
    drop(com);
    result
}

fn format_helper_exec_path(exe_path: &Path) -> Result<(String, Option<String>), String> {
    let raw = exe_path.to_string_lossy();
    let trimmed = raw
        .trim()
        .strip_prefix(r"\\?\")
        .unwrap_or(raw.trim())
        .trim();
    if trimmed.is_empty() || trimmed.contains('"') || trimmed.contains('\0') {
        return Err("invalid PrismBar executable path for helper registration".to_string());
    }
    let wd = Path::new(trimmed)
        .parent()
        .and_then(|p| p.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Ok((trimmed.to_string(), wd))
}

/// Checks whether `\PrismBar\ElevatedHelper` exists in Windows Task Scheduler (works at Medium IL)
/// and verifies whether its configured executable path matches the running PrismBar binary.
pub fn query_helper_task_state() -> HelperTaskRegistrationState {
    let com = crate::windows_tracker::ComGuard::init_sta();
    if !com.is_usable() {
        return HelperTaskRegistrationState::Absent;
    }
    let current_exe = current_module_exe_path().ok();
    let state = (|| -> HelperTaskRegistrationState {
        unsafe {
            let Ok(service): Result<ITaskService, _> =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
            else {
                return HelperTaskRegistrationState::Absent;
            };
            let empty = VARIANT::default();
            if service.Connect(&empty, &empty, &empty, &empty).is_err() {
                return HelperTaskRegistrationState::Absent;
            }
            let folder = match service.GetFolder(&BSTR::from(HELPER_TASK_FOLDER)) {
                Ok(f) => f,
                Err(err) => {
                    return if is_task_access_denied(err.code()) {
                        HelperTaskRegistrationState::RegisteredUnknown
                    } else {
                        HelperTaskRegistrationState::Absent
                    };
                }
            };
            let task = match folder.GetTask(&BSTR::from(HELPER_TASK_NAME)) {
                Ok(t) => t,
                Err(err) => {
                    return if is_task_access_denied(err.code()) {
                        HelperTaskRegistrationState::RegisteredUnknown
                    } else {
                        HelperTaskRegistrationState::Absent
                    };
                }
            };
            let Some(ref cur_exe) = current_exe else {
                return HelperTaskRegistrationState::RegisteredUnknown;
            };
            let Ok(def) = task.Definition() else {
                return HelperTaskRegistrationState::RegisteredUnknown;
            };
            let Ok(actions) = def.Actions() else {
                return HelperTaskRegistrationState::RegisteredUnknown;
            };
            let mut count: i32 = 0;
            if actions.Count(&mut count).is_err() {
                return HelperTaskRegistrationState::RegisteredUnknown;
            }
            if count < 1 {
                return HelperTaskRegistrationState::RegisteredPathMismatch;
            }
            let Ok(action) = actions.get_Item(1) else {
                return HelperTaskRegistrationState::RegisteredUnknown;
            };
            let Ok(exec) = action.cast::<IExecAction>() else {
                return HelperTaskRegistrationState::RegisteredPathMismatch;
            };
            let mut path_bstr = BSTR::new();
            if exec.Path(&mut path_bstr).is_err() {
                return HelperTaskRegistrationState::RegisteredUnknown;
            }
            let path_str = path_bstr.to_string();
            if task_exec_path_matches_current(&path_str, cur_exe) {
                HelperTaskRegistrationState::RegisteredMatches
            } else {
                HelperTaskRegistrationState::RegisteredPathMismatch
            }
        }
    })();
    drop(com);
    state
}

/// Checks whether `\PrismBar\ElevatedHelper` exists in Windows Task Scheduler (works at Medium IL).
pub fn query_helper_task_registered() -> bool {
    query_helper_task_state().is_registered()
}

fn is_prismbar_helper_exe_name(exe_path: &str) -> bool {
    let file_name = Path::new(exe_path)
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase());
    matches!(
        file_name.as_deref(),
        Some("prismbar.exe") | Some("testbar.exe")
    )
}

/// Terminates a stale PrismBar Elevated Helper that still owns `pipe_name` for `user_sid`
/// after graceful shutdown / Task Scheduler `Stop(0)` failed (e.g. a helper launched from a
/// different executable path that rejects our `Shutdown` RPC under `verify_pipe_client_identity`).
/// Must only be called from elevated `--register-helper` / `--unregister-helper`.
fn terminate_stale_pipe_owner_for_user(pipe_name: &str, user_sid: &str) {
    let pipe_w = wide(pipe_name);
    let self_pid = unsafe { GetCurrentProcessId() };
    let server_pid = unsafe {
        let mut handle = HANDLE::default();
        for _ in 0..3 {
            match CreateFileW(
                PCWSTR(pipe_w.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                HANDLE::default(),
            ) {
                Ok(h) if !h.is_invalid() => {
                    handle = h;
                    break;
                }
                Err(e) if WIN32_ERROR::from_error(&e) == Some(ERROR_PIPE_BUSY) => {
                    let _ = WaitNamedPipeW(PCWSTR(pipe_w.as_ptr()), 250);
                }
                _ => break,
            }
        }
        let Some(pipe_guard) = OwnedHandle::from_raw(handle) else {
            return;
        };
        let mut pid = 0u32;
        if GetNamedPipeServerProcessId(pipe_guard.raw(), &mut pid).is_err() {
            return;
        }
        pid
    };

    if server_pid == 0 || server_pid == self_pid {
        return;
    }
    let Ok((owner_sid, owner_exe)) = query_process_sid_and_exe(server_pid) else {
        return;
    };
    if !owner_sid.eq_ignore_ascii_case(user_sid) || !is_prismbar_helper_exe_name(&owner_exe) {
        return;
    }

    unsafe {
        if let Ok(proc_h) = OpenProcess(
            PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
            false,
            server_pid,
        ) {
            let _proc_guard = OwnedHandle::from_raw(proc_h);
            let _ = TerminateProcess(proc_h, 1);
            let _ = WaitForSingleObject(proc_h, 2_000);
        }
    }
    let _ = wait_for_helper_exit(pipe_name, Some(server_pid), Duration::from_secs(2));
}

/// Registers `\PrismBar\ElevatedHelper` with `TASK_TRIGGER_LOGON` (current user SID),
/// `TASK_RUNLEVEL_HIGHEST`, `DisallowStartIfOnBatteries = false`, `ExecutionTimeLimit = PT0S`,
/// 3 restart retries, and launches it immediately (`AD-11` §1).
pub fn register_helper_scheduled_task() -> Result<(), String> {
    let user_sid = current_user_sid_string()?;
    let pipe_name = build_pipe_name(&user_sid)?;
    let exe_path = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let (exec_path, working_dir) = format_helper_exec_path(&exe_path)?;

    // Gracefully stop any stale running helper binary before re-registering/starting.
    let _ = shutdown_helper_and_wait(Duration::from_millis(800));

    let com = crate::windows_tracker::ComGuard::init_sta();
    if !com.is_usable() {
        return Err("COM initialization failed for Task Scheduler".to_string());
    }
    let result = (|| -> Result<(), String> {
        unsafe {
            let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance(TaskScheduler) failed: {e}"))?;
            let empty = VARIANT::default();
            service
                .Connect(&empty, &empty, &empty, &empty)
                .map_err(|e| format!("ITaskService::Connect failed: {e}"))?;

            let folder = match service.GetFolder(&BSTR::from(HELPER_TASK_FOLDER)) {
                Ok(f) => f,
                Err(err) if is_task_not_found(err.code()) => {
                    let root = service
                        .GetFolder(&BSTR::from("\\"))
                        .map_err(|e| format!("ITaskService::GetFolder(\\) failed: {e}"))?;
                    root.CreateFolder(&BSTR::from("PrismBar"), &empty)
                        .map_err(|e| format!("ITaskFolder::CreateFolder(PrismBar) failed: {e}"))?
                }
                Err(err) => {
                    return Err(format!(
                        "ITaskService::GetFolder({HELPER_TASK_FOLDER}) failed: {err}"
                    ));
                }
            };

            let td = service
                .NewTask(0)
                .map_err(|e| format!("ITaskService::NewTask failed: {e}"))?;

            let principal = td
                .Principal()
                .map_err(|e| format!("ITaskDefinition::Principal failed: {e}"))?;
            principal
                .SetUserId(&BSTR::from(&user_sid))
                .map_err(|e| format!("IPrincipal::SetUserId failed: {e}"))?;
            principal
                .SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)
                .map_err(|e| format!("IPrincipal::SetLogonType failed: {e}"))?;
            principal
                .SetRunLevel(TASK_RUNLEVEL_HIGHEST)
                .map_err(|e| format!("IPrincipal::SetRunLevel failed: {e}"))?;

            let settings = td
                .Settings()
                .map_err(|e| format!("ITaskDefinition::Settings failed: {e}"))?;
            settings
                .SetEnabled(VARIANT_TRUE)
                .map_err(|e| format!("ITaskSettings::SetEnabled failed: {e}"))?;
            settings
                .SetDisallowStartIfOnBatteries(VARIANT_FALSE)
                .map_err(|e| format!("ITaskSettings::SetDisallowStartIfOnBatteries failed: {e}"))?;
            settings
                .SetStopIfGoingOnBatteries(VARIANT_FALSE)
                .map_err(|e| format!("ITaskSettings::SetStopIfGoingOnBatteries failed: {e}"))?;
            settings
                .SetExecutionTimeLimit(&BSTR::from("PT0S"))
                .map_err(|e| format!("ITaskSettings::SetExecutionTimeLimit failed: {e}"))?;
            settings
                .SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)
                .map_err(|e| format!("ITaskSettings::SetMultipleInstances failed: {e}"))?;
            settings
                .SetRestartCount(3)
                .map_err(|e| format!("ITaskSettings::SetRestartCount failed: {e}"))?;
            settings
                .SetRestartInterval(&BSTR::from("PT1M"))
                .map_err(|e| format!("ITaskSettings::SetRestartInterval failed: {e}"))?;

            let triggers = td
                .Triggers()
                .map_err(|e| format!("ITaskDefinition::Triggers failed: {e}"))?;
            let trig = triggers
                .Create(TASK_TRIGGER_LOGON)
                .map_err(|e| format!("ITriggerCollection::Create(LOGON) failed: {e}"))?;
            let logon_trig: ILogonTrigger = trig
                .cast()
                .map_err(|e| format!("ITrigger -> ILogonTrigger cast failed: {e}"))?;
            logon_trig
                .SetUserId(&BSTR::from(&user_sid))
                .map_err(|e| format!("ILogonTrigger::SetUserId failed: {e}"))?;

            let actions = td
                .Actions()
                .map_err(|e| format!("ITaskDefinition::Actions failed: {e}"))?;
            let action = actions
                .Create(TASK_ACTION_EXEC)
                .map_err(|e| format!("IActionCollection::Create(EXEC) failed: {e}"))?;
            let exec: IExecAction = action
                .cast()
                .map_err(|e| format!("IAction -> IExecAction cast failed: {e}"))?;
            exec.SetPath(&BSTR::from(&exec_path))
                .map_err(|e| format!("IExecAction::SetPath failed: {e}"))?;
            exec.SetArguments(&BSTR::from("--elevated-helper"))
                .map_err(|e| format!("IExecAction::SetArguments failed: {e}"))?;
            if let Some(wd) = working_dir {
                let _ = exec.SetWorkingDirectory(&BSTR::from(&wd));
            }

            if let Ok(existing) = folder.GetTask(&BSTR::from(HELPER_TASK_NAME)) {
                let _ = existing.Stop(0);
            }

            // Ensure the old helper process has released the pipe & single-instance mutex
            // before starting the updated task; otherwise the new helper may silently exit.
            if !wait_for_helper_exit(&pipe_name, None, Duration::from_secs(2)) {
                terminate_stale_pipe_owner_for_user(&pipe_name, &user_sid);
            }

            let reg_task = folder
                .RegisterTaskDefinition(
                    &BSTR::from(HELPER_TASK_NAME),
                    &td,
                    TASK_CREATE_OR_UPDATE.0,
                    &empty,
                    &empty,
                    TASK_LOGON_INTERACTIVE_TOKEN,
                    &empty,
                )
                .map_err(|e| format!("ITaskFolder::RegisterTaskDefinition failed: {e}"))?;

            let _ = reg_task.Run(&empty);
            Ok(())
        }
    })();
    drop(com);
    result
}

/// Stops any running Elevated Helper over its pipe and deletes `\PrismBar\ElevatedHelper` (`AD-11` §1).
pub fn unregister_helper_scheduled_task() -> Result<(), String> {
    let _ = shutdown_helper_and_wait(Duration::from_millis(800));
    let user_sid_and_pipe = current_user_sid_string()
        .ok()
        .and_then(|sid| build_pipe_name(&sid).ok().map(|p| (sid, p)));

    let com = crate::windows_tracker::ComGuard::init_sta();
    if !com.is_usable() {
        return Err("COM initialization failed for Task Scheduler".to_string());
    }
    let result = (|| -> Result<(), String> {
        unsafe {
            let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("CoCreateInstance(TaskScheduler) failed: {e}"))?;
            let empty = VARIANT::default();
            service
                .Connect(&empty, &empty, &empty, &empty)
                .map_err(|e| format!("ITaskService::Connect failed: {e}"))?;

            match service.GetFolder(&BSTR::from(HELPER_TASK_FOLDER)) {
                Ok(folder) => {
                    if let Ok(existing) = folder.GetTask(&BSTR::from(HELPER_TASK_NAME)) {
                        let _ = existing.Stop(0);
                    }
                    if let Err(err) = folder.DeleteTask(&BSTR::from(HELPER_TASK_NAME), 0) {
                        if !is_task_not_found(err.code()) {
                            return Err(format!("DeleteTask({HELPER_TASK_FULL_PATH}) failed: {err}"));
                        }
                    }
                    if let Ok(root) = service.GetFolder(&BSTR::from("\\")) {
                        let _ = root.DeleteFolder(&BSTR::from("PrismBar"), 0);
                    }
                }
                Err(err) if is_task_not_found(err.code()) => {}
                Err(err) => {
                    return Err(format!("GetFolder({HELPER_TASK_FOLDER}) failed: {err}"));
                }
            }
        }
        Ok(())
    })();
    drop(com);

    if let Some((user_sid, pipe_name)) = user_sid_and_pipe {
        if !wait_for_helper_exit(&pipe_name, None, Duration::from_secs(1)) {
            terminate_stale_pipe_owner_for_user(&pipe_name, &user_sid);
        }
    }
    result
}

/// Launches the current PrismBar binary elevated (`runas`) with explicit helper CLI args.
/// Returns `Ok(())` if started (and exited 0 when `wait_for_exit` is true), or `Err` on UAC cancel/failure.
pub fn launch_self_elevated(args: &str, wait_for_exit: bool) -> Result<(), HelperError> {
    let exe = std::env::current_exe()
        .map_err(|e| HelperError::IoError(format!("current_exe: {e}")))?;
    let (exe_str, wd) = format_helper_exec_path(&exe).map_err(HelperError::IoError)?;

    let verb_w = wide("runas");
    let file_w = wide(&exe_str);
    let params_w = wide(args);
    let dir_w = wd.as_deref().map(wide);

    unsafe {
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb_w.as_ptr()),
            lpFile: PCWSTR(file_w.as_ptr()),
            lpParameters: PCWSTR(params_w.as_ptr()),
            lpDirectory: dir_w
                .as_ref()
                .map(|w| PCWSTR(w.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        if let Err(e) = ShellExecuteExW(&mut sei) {
            if WIN32_ERROR::from_error(&e) == Some(ERROR_CANCELLED) {
                return Err(HelperError::Canceled(
                    "Запрос UAC отменён пользователем".to_string(),
                ));
            }
            return Err(HelperError::AccessDenied(format!(
                "ShellExecuteExW(runas) failed: {e}"
            )));
        }
        let proc_guard = OwnedHandle::from_raw(sei.hProcess);
        if wait_for_exit {
            if let Some(ref pg) = proc_guard {
                let wait = WaitForSingleObject(pg.raw(), 15_000);
                if wait != WAIT_OBJECT_0 {
                    return Err(HelperError::Timeout(
                        "Превышено время ожидания регистрации помощника".to_string(),
                    ));
                }
                let mut exit_code: u32 = 0;
                if GetExitCodeProcess(pg.raw(), &mut exit_code).is_ok() && exit_code != 0 {
                    return Err(HelperError::IoError(format!(
                        "Операция помощника завершилась с кодом {exit_code}"
                    )));
                }
            }
        }
    }
    Ok(())
}

// ======================= STREAMING HELPER LOCK SCAN MANAGER (AD-11) =======================

struct PendingLockScanStart {
    scan_id: u64,
    target: LockTarget,
    timeout_ms: Option<u32>,
    protected_pids: [u32; 3],
}

struct ManagedLockScanEntry {
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicBool>,
    join: Option<std::thread::JoinHandle<()>>,
}

#[derive(Default)]
struct HelperLockScanManager {
    scans: Mutex<HashMap<u64, ManagedLockScanEntry>>,
}

impl HelperLockScanManager {
    fn new() -> Self {
        Self::default()
    }

    fn prune_completed(&self, session: &mut HelperSessionState) {
        let mut finished_joins: Vec<std::thread::JoinHandle<()>> = Vec::new();
        {
            let mut g = self.scans.lock().unwrap_or_else(|e| e.into_inner());
            let done_ids: Vec<u64> = g
                .iter()
                .filter_map(|(&id, entry)| entry.done.load(Ordering::Acquire).then_some(id))
                .collect();
            for id in done_ids {
                if let Some(mut entry) = g.remove(&id) {
                    if let Some(jh) = entry.join.take() {
                        finished_joins.push(jh);
                    }
                }
                session.active_lock_scans.remove(&id);
            }
        }
        for jh in finished_joins {
            let _ = jh.join();
        }
    }

    /// Spawns a streaming lock scan strictly bound to the current connection's `writer`.
    /// Must be called AFTER sending `FileLockScanStarted` so push frames never overtake the RPC reply.
    fn start_scan(
        &self,
        start: PendingLockScanStart,
        conn_writer: Arc<Mutex<SyncPipeWriter>>,
    ) {
        // Cancel and join any prior scan sharing the same scan_id cleanly
        let prev_entry = {
            let mut g = self.scans.lock().unwrap_or_else(|e| e.into_inner());
            g.remove(&start.scan_id)
        };
        if let Some(mut prev) = prev_entry {
            prev.cancel.store(true, Ordering::Release);
            if let Some(jh) = prev.join.take() {
                let _ = jh.join();
            }
        }

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let done_flag = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel_flag);
        let done_bg = Arc::clone(&done_flag);
        let scan_id = start.scan_id;
        let clamped_timeout = crate::locks_startup::clamp_scan_timeout_ms(start.timeout_ms);

        let join = std::thread::Builder::new()
            .name(format!("prismbar-helper-lock-scan-{scan_id}"))
            .spawn(move || {
                crate::locks_startup::run_lock_scan_streaming(
                    scan_id,
                    start.target,
                    Some(clamped_timeout),
                    &cancel_bg,
                    &start.protected_pids,
                    |ev| {
                        let holders_json: Vec<serde_json::Value> = ev
                            .holders
                            .iter()
                            .filter_map(|h| serde_json::to_value(h).ok())
                            .collect();
                        let frame = HelperWireFrame::Push {
                            event: HelperPushEvent::FileLockPartial {
                                scan_id: ev.scan_id,
                                done: ev.done,
                                holders: holders_json,
                                progress_pct: ev.progress_pct,
                                elapsed_ms: ev.elapsed_ms,
                                scanned_handles: ev.scanned_handles,
                                timed_out: ev.timed_out,
                                canceled: ev.canceled,
                                phase: ev.phase,
                                partial_due_to_permissions: ev.partial_due_to_permissions,
                                error: ev.error,
                            },
                        };
                        let write_ok = conn_writer
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .write_frame(&frame)
                            .is_ok();
                        if !write_ok {
                            cancel_bg.store(true, Ordering::Release);
                        }
                    },
                );
                done_bg.store(true, Ordering::Release);
            })
            .ok();

        if join.is_none() {
            done_flag.store(true, Ordering::Release);
            return;
        }

        let mut g = self.scans.lock().unwrap_or_else(|e| e.into_inner());
        g.insert(
            scan_id,
            ManagedLockScanEntry {
                cancel: cancel_flag,
                done: done_flag,
                join,
            },
        );
    }

    fn cancel_scan(&self, scan_id: u64) {
        let entry = {
            let mut g = self.scans.lock().unwrap_or_else(|e| e.into_inner());
            g.remove(&scan_id)
        };
        if let Some(mut e) = entry {
            e.cancel.store(true, Ordering::Release);
            if let Some(jh) = e.join.take() {
                let _ = jh.join();
            }
        }
    }

    /// Signals cancellation on all active scans and joins every scan thread cleanly before
    /// disconnecting the Named Pipe or dropping pipe/event handles.
    fn cancel_and_join_all(&self) {
        let drained: Vec<ManagedLockScanEntry> = {
            let mut g = self.scans.lock().unwrap_or_else(|e| e.into_inner());
            g.drain().map(|(_, entry)| entry).collect()
        };
        for entry in &drained {
            entry.cancel.store(true, Ordering::Release);
        }
        for mut entry in drained {
            if let Some(jh) = entry.join.take() {
                let _ = jh.join();
            }
        }
    }
}

// ======================= NAMED PIPE SERVER =======================

struct ServerConfig {
    pipe_name: String,
    expected_sid: String,
    helper_exe: String,
    helper_version: String,
    ephemeral: bool,
    parent_pid: Option<u32>,
    install_hooks: bool,
}

fn dispatch_rpc_request(
    session: &mut HelperSessionState,
    req: HelperRpcRequest,
    shutdown_flag: &AtomicBool,
    cancel_event: HANDLE,
    etw: &mut EtwNetController,
    lock_scans: &HelperLockScanManager,
    active_writer: &Arc<Mutex<Option<Arc<Mutex<SyncPipeWriter>>>>>,
    pending_lock_start: &mut Option<PendingLockScanStart>,
) -> HelperRpcResponse {
    lock_scans.prune_completed(session);
    if let Err(err) = session.check_request_policy(&req) {
        return HelperRpcResponse::Err { error: err };
    }

    match req {
        HelperRpcRequest::Ping => HelperRpcResponse::Ok {
            result: HelperRpcResult::Pong {
                helper_pid: session.helper_pid,
                helper_version: session.helper_version.clone(),
                protocol_version: HELPER_PROTOCOL_VERSION,
            },
        },
        HelperRpcRequest::Handshake {
            protocol_version,
            app_version,
            ui_pid,
            watchdog_pid,
        } => {
            let resp = session.apply_handshake(protocol_version, app_version, ui_pid, watchdog_pid);
            if matches!(session.auth, SessionAuthState::Ready { .. }) {
                HELPER_RELAY_UI_PID.store(session.ui_pid(), Ordering::Release);
            }
            resp
        }
        HelperRpcRequest::Shutdown => {
            etw.stop();
            lock_scans.cancel_and_join_all();
            close_cached_pawnio_session();
            session.on_client_disconnected();
            ElevatedRelayHooks::disable_relay();
            shutdown_flag.store(true, Ordering::Release);
            unsafe {
                let _ = SetEvent(cancel_event);
            }
            HelperRpcResponse::Ok {
                result: HelperRpcResult::Ack {
                    helper_pid: Some(session.helper_pid),
                },
            }
        }
        HelperRpcRequest::SoftCloseWindow { hwnd } => match exec_soft_close_window(
            hwnd,
            session.helper_pid,
            session.ui_pid(),
            session.watchdog_pid(),
        ) {
            Ok(result) => HelperRpcResponse::Ok { result },
            Err(error) => HelperRpcResponse::Err { error },
        },
        HelperRpcRequest::FocusWindow { hwnd } => {
            match exec_focus_window(hwnd, session.helper_pid, session.watchdog_pid()) {
                Ok(result) => HelperRpcResponse::Ok { result },
                Err(error) => HelperRpcResponse::Err { error },
            }
        }
        HelperRpcRequest::KillPid {
            pid,
            expected_create_time,
        } => match exec_kill_pid(pid, expected_create_time) {
            Ok(result) => HelperRpcResponse::Ok { result },
            Err(error) => HelperRpcResponse::Err { error },
        },
        HelperRpcRequest::KillTree { pid } => {
            match exec_kill_tree(
                pid,
                session.helper_pid,
                session.ui_pid(),
                session.watchdog_pid(),
            ) {
                Ok(result) => HelperRpcResponse::Ok { result },
                Err(error) => HelperRpcResponse::Err { error },
            }
        }
        HelperRpcRequest::SuspendResume { pid, suspend } => {
            match exec_suspend_resume(pid, suspend) {
                Ok(result) => HelperRpcResponse::Ok { result },
                Err(error) => HelperRpcResponse::Err { error },
            }
        }
        HelperRpcRequest::SetPriority { pid, priority } => match exec_set_priority(pid, priority) {
            Ok(result) => HelperRpcResponse::Ok { result },
            Err(error) => HelperRpcResponse::Err { error },
        },
        HelperRpcRequest::QueryProcessDetails { pid } => match inspect_process_details_os(pid) {
            Ok(details) => match serde_json::to_value(details) {
                Ok(val) => HelperRpcResponse::Ok {
                    result: HelperRpcResult::ProcessDetails(val),
                },
                Err(e) => HelperRpcResponse::Err {
                    error: HelperError::IoError(format!("serialize process details: {e}")),
                },
            },
            Err(error) => HelperRpcResponse::Err { error },
        },
        HelperRpcRequest::StartEtwNet => match etw.start(Arc::clone(active_writer)) {
            Ok(()) => {
                session.etw_active = true;
                HelperRpcResponse::Ok {
                    result: HelperRpcResult::Ack { helper_pid: None },
                }
            }
            Err(error) => {
                session.etw_active = false;
                HelperRpcResponse::Err { error }
            }
        },
        HelperRpcRequest::StopEtwNet => {
            etw.stop();
            session.etw_active = false;
            HelperRpcResponse::Ok {
                result: HelperRpcResult::Ack { helper_pid: None },
            }
        }
        HelperRpcRequest::ScanFileLocks {
            scan_id,
            target,
            timeout_ms,
        } => {
            session.active_lock_scans.insert(scan_id);
            let protected_pids = [session.helper_pid, session.ui_pid(), session.watchdog_pid()];
            *pending_lock_start = Some(PendingLockScanStart {
                scan_id,
                target,
                timeout_ms,
                protected_pids,
            });
            HelperRpcResponse::Ok {
                result: HelperRpcResult::FileLockScanStarted { scan_id },
            }
        }
        HelperRpcRequest::CancelFileLockScan { scan_id } => {
            session.active_lock_scans.remove(&scan_id);
            lock_scans.cancel_scan(scan_id);
            HelperRpcResponse::Ok {
                result: HelperRpcResult::Ack { helper_pid: None },
            }
        }
        HelperRpcRequest::ReadNvmeTemp => HelperRpcResponse::Ok {
            result: HelperRpcResult::NvmeTemps(exec_read_nvme_temps()),
        },
        HelperRpcRequest::ReadTier3CpuTemp => {
            let (temp_c, source) = exec_read_tier3_cpu_temp();
            HelperRpcResponse::Ok {
                result: HelperRpcResult::Tier3CpuTemp { temp_c, source },
            }
        }
        HelperRpcRequest::ToggleSystemStartup { id, enabled } => {
            match crate::locks_startup::exec_system_startup_toggle(&id, enabled) {
                Ok(()) => HelperRpcResponse::Ok {
                    result: HelperRpcResult::Ack { helper_pid: None },
                },
                Err(error) => HelperRpcResponse::Err { error },
            }
        }
        HelperRpcRequest::ManageSystemStartup { id, action, args } => {
            match crate::locks_startup::exec_system_startup_manage(&id, action, args.as_deref()) {
                Ok(()) => HelperRpcResponse::Ok {
                    result: HelperRpcResult::Ack { helper_pid: None },
                },
                Err(error) => HelperRpcResponse::Err { error },
            }
        }
        HelperRpcRequest::ManageTier3Sensor {
            action,
            staged_paths,
        } => match exec_manage_tier3_sensor(action, &staged_paths) {
            Ok(result) => HelperRpcResponse::Ok { result },
            Err(error) => HelperRpcResponse::Err { error },
        },
        HelperRpcRequest::SetElevatedHookRelay {
            hotkey_mask,
            alttab_session_active,
            snap_mode,
            screenshot_hotkey,
            screenshot_session_active,
            screenshot_skip_fullscreen,
        } => {
            let safe_mask = hotkey_mask & HELPER_ALLOWED_RELAY_MASK;
            session.relay_hotkey_mask = safe_mask;
            session.relay_alttab_active = alttab_session_active;
            HELPER_RELAY_MASK.store(safe_mask, Ordering::Release);
            HELPER_RELAY_ALTTAB_ACTIVE.store(alttab_session_active, Ordering::Release);
            HELPER_RELAY_UI_PID.store(session.ui_pid(), Ordering::Release);
            crate::elevated_snap::set_helper_relay_tools_state_live(
                snap_mode,
                screenshot_hotkey,
                screenshot_session_active,
                screenshot_skip_fullscreen,
            );
            if safe_mask == 0 && !alttab_session_active {
                HELPER_CTRL_SHIFT_ESC_HELD.store(false, Ordering::Release);
                HELPER_HOOK_RESET_GEN.fetch_add(1, Ordering::Release);
                release_helper_latched_modifiers();
            }
            HelperRpcResponse::Ok {
                result: HelperRpcResult::Ack { helper_pid: None },
            }
        }
        HelperRpcRequest::QuerySnapTarget { hwnd, expected_pid } => {
            let protected = crate::elevated_snap::HelperProtectedPids {
                helper_pid: session.helper_pid,
                ui_pid: session.ui_pid(),
                watchdog_pid: session.watchdog_pid(),
            };
            match crate::elevated_snap::handle_query_snap_target(hwnd, expected_pid, protected) {
                Ok(info) => HelperRpcResponse::Ok {
                    result: HelperRpcResult::SnapTarget(info),
                },
                Err(error) => HelperRpcResponse::Err { error },
            }
        }
        HelperRpcRequest::SnapWindow {
            hwnd,
            expected_pid,
            expected_create_time,
            frame,
            restore_if_maximized,
            square_corners,
        } => {
            let protected = crate::elevated_snap::HelperProtectedPids {
                helper_pid: session.helper_pid,
                ui_pid: session.ui_pid(),
                watchdog_pid: session.watchdog_pid(),
            };
            match crate::elevated_snap::handle_snap_window(
                hwnd,
                expected_pid,
                expected_create_time,
                frame,
                restore_if_maximized,
                square_corners,
                protected,
            ) {
                Ok(applied) => HelperRpcResponse::Ok {
                    result: HelperRpcResult::SnapApplied(applied),
                },
                Err(error) => HelperRpcResponse::Err { error },
            }
        }
        HelperRpcRequest::RestoreWindowCorners { entries } => {
            let protected = crate::elevated_snap::HelperProtectedPids {
                helper_pid: session.helper_pid,
                ui_pid: session.ui_pid(),
                watchdog_pid: session.watchdog_pid(),
            };
            match crate::elevated_snap::handle_restore_window_corners(&entries, protected) {
                Ok(()) => HelperRpcResponse::Ok {
                    result: HelperRpcResult::Ack { helper_pid: None },
                },
                Err(error) => HelperRpcResponse::Err { error },
            }
        }
        HelperRpcRequest::SetWindowPlacementSafe {
            hwnd,
            expected_pid,
            expected_create_time,
            placement,
        } => {
            let protected = crate::elevated_snap::HelperProtectedPids {
                helper_pid: session.helper_pid,
                ui_pid: session.ui_pid(),
                watchdog_pid: session.watchdog_pid(),
            };
            match crate::elevated_snap::handle_set_window_placement_safe(
                hwnd,
                expected_pid,
                expected_create_time,
                &placement,
                protected,
            ) {
                Ok(()) => HelperRpcResponse::Ok {
                    result: HelperRpcResult::Ack { helper_pid: None },
                },
                Err(error) => HelperRpcResponse::Err { error },
            }
        }
        HelperRpcRequest::InvokeTrayCallback {
            hwnd,
            expected_pid,
            callback_msg,
            uid,
            version,
            cursor_x,
            cursor_y,
            action,
        } => {
            if callback_msg < 0x0400 || callback_msg > 0xFFFF || version > 4 {
                return HelperRpcResponse::Err {
                    error: HelperError::InvalidRequest(
                        "Недопустимые параметры callback-сообщения значка трея".to_string(),
                    ),
                };
            }
            let mut target_pid = 0u32;
            let mut target_visible = true;
            unsafe {
                let h = HWND(hwnd as *mut _);
                if hwnd != 0 && IsWindow(h).as_bool() {
                    GetWindowThreadProcessId(h, Some(&mut target_pid));
                    target_visible = IsWindowVisible(h).as_bool();
                }
            }
            if expected_pid == 0 || target_pid == 0 || target_pid != expected_pid {
                return HelperRpcResponse::Err {
                    error: HelperError::InvalidRequest(
                        "Окно приложения в трее не найдено или сменило владельца".to_string(),
                    ),
                };
            }
            if target_visible {
                return HelperRpcResponse::Err {
                    error: HelperError::AccessDenied(
                        "Прямые callback-сообщения в видимые окна приложений запрещены".to_string(),
                    ),
                };
            }
            if let Err(err) = validate_target_pid(
                target_pid,
                session.helper_pid,
                session.ui_pid(),
                session.watchdog_pid(),
            ) {
                return HelperRpcResponse::Err { error: err };
            }
            let Some(exe) = crate::windows_tracker::process_exe_path(target_pid)
                .or_else(|| crate::tray_spy::lookup_process_exe_name_toolhelp(target_pid))
            else {
                return HelperRpcResponse::Err {
                    error: HelperError::AccessDenied(
                        "Не удалось подтвердить исполняемый файл процесса трея".to_string(),
                    ),
                };
            };
            if is_protected_tray_callback_exe(&exe) {
                return HelperRpcResponse::Err {
                    error: HelperError::SelfProtected(
                        "Прямые callback-сообщения в системные процессы запрещены".to_string(),
                    ),
                };
            }
            match crate::tray_spy::invoke_tray_callback_direct(
                hwnd,
                callback_msg,
                uid,
                version,
                cursor_x,
                cursor_y,
                action,
            ) {
                Ok(()) => HelperRpcResponse::Ok {
                    result: HelperRpcResult::Ack { helper_pid: None },
                },
                Err(msg) => HelperRpcResponse::Err {
                    error: HelperError::IoError(msg),
                },
            }
        }
        HelperRpcRequest::BroadcastTaskbarCreated => {
            crate::tray_spy::broadcast_taskbar_created_raw();
            HelperRpcResponse::Ok {
                result: HelperRpcResult::Ack { helper_pid: None },
            }
        }
        HelperRpcRequest::ScanCompanionTasks { tool } => {
            let tasks = crate::companion_migration::scan_companion_tasks_local(tool)
                .into_iter()
                .map(|(r, exe_path)| CompanionTaskEntry {
                    id: r.id,
                    enabled: r.enabled,
                    exe_path,
                })
                .collect();
            HelperRpcResponse::Ok {
                result: HelperRpcResult::CompanionTasks(tasks),
            }
        }
    }
}

fn run_pipe_server_loop(
    cfg: ServerConfig,
    shutdown_flag: Arc<AtomicBool>,
    ready_tx: Option<mpsc::Sender<Result<(), String>>>,
    disconnect_observer: Option<Arc<Mutex<Option<(bool, usize, u32)>>>>,
) -> Result<(), String> {
    let sddl = build_pipe_sddl(&cfg.expected_sid)?;
    let sd_mem = build_security_descriptor_from_sddl(&sddl)?;
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd_mem.0,
        bInheritHandle: BOOL(0),
    };

    let cancel_event = create_manual_event(false)?;
    let cancel_raw = cancel_event.raw().0 as isize;

    // Ephemeral --once watcher: exit automatically when parent_pid terminates (`AD-11` §1)
    if cfg.ephemeral {
        if let Some(parent_pid) = cfg.parent_pid {
            let shut_watch = Arc::clone(&shutdown_flag);
            let _ = std::thread::Builder::new()
                .name("prismbar-helper-parent-watch".to_string())
                .spawn(move || unsafe {
                    if let Ok(proc_h) = OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid) {
                        let _g = OwnedHandle::from_raw(proc_h);
                        let _ = WaitForSingleObject(proc_h, INFINITE);
                    }
                    shut_watch.store(true, Ordering::Release);
                    let _ = SetEvent(HANDLE(cancel_raw as *mut c_void));
                });
        }
    }

    let active_writer: Arc<Mutex<Option<Arc<Mutex<SyncPipeWriter>>>>> =
        Arc::new(Mutex::new(None));
    let _hooks = if cfg.install_hooks {
        Some(ElevatedRelayHooks::start(Arc::clone(&active_writer)))
    } else {
        None
    };

    let pipe_w = wide(&cfg.pipe_name);
    let connect_event = create_manual_event(false)?;
    let read_event = create_manual_event(false)?;
    let write_event = create_manual_event(false)?;
    let helper_pid = unsafe { GetCurrentProcessId() };

    // Create the single-instance Named Pipe ONCE before the accept loop so the kernel
    // endpoint never vanishes between DisconnectNamedPipe and the next ConnectNamedPipe.
    let pipe = unsafe {
        CreateNamedPipeW(
            PCWSTR(pipe_w.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            NAMED_PIPE_MODE(
                PIPE_TYPE_MESSAGE.0
                    | PIPE_READMODE_MESSAGE.0
                    | PIPE_WAIT.0
                    | PIPE_REJECT_REMOTE_CLIENTS.0,
            ),
            1,
            PIPE_BUFFER_BYTES,
            PIPE_BUFFER_BYTES,
            0,
            Some(&sa),
        )
    };
    if pipe == INVALID_HANDLE_VALUE || pipe.is_invalid() {
        let err = format!("CreateNamedPipeW({}) failed: {:?}", cfg.pipe_name, unsafe {
            GetLastError()
        });
        if let Some(ref tx) = ready_tx {
            let _ = tx.send(Err(err.clone()));
        }
        return Err(err);
    }
    let pipe_guard = OwnedHandle::from_raw(pipe).unwrap();

    if let Some(ref tx) = ready_tx {
        let _ = tx.send(Ok(()));
    }

    while !shutdown_flag.load(Ordering::Acquire) {
        // Overlapped ConnectNamedPipe wait (interruptible by shutdown cancel_event)
        let connected = unsafe {
            let _ = ResetEvent(connect_event.raw());
            let mut ov = OVERLAPPED::default();
            ov.hEvent = connect_event.raw();
            match ConnectNamedPipe(pipe_guard.raw(), Some(&mut ov)) {
                Ok(()) => true,
                Err(_) => {
                    let err = GetLastError();
                    if err == ERROR_PIPE_CONNECTED {
                        true
                    } else if err == ERROR_IO_PENDING {
                        let handles = [connect_event.raw(), cancel_event.raw()];
                        let wait = WaitForMultipleObjects(&handles, false, INFINITE);
                        if wait.0 == WAIT_OBJECT_0.0 + 1 {
                            let _ = CancelIoEx(pipe_guard.raw(), Some(&ov));
                            let mut dummy = 0u32;
                            let _ = GetOverlappedResult(pipe_guard.raw(), &ov, &mut dummy, true);
                            false
                        } else {
                            let mut dummy = 0u32;
                            GetOverlappedResult(pipe_guard.raw(), &ov, &mut dummy, true).is_ok()
                        }
                    } else {
                        false
                    }
                }
            }
        };

        if !connected || shutdown_flag.load(Ordering::Acquire) {
            break;
        }

        // Authenticate client PID token SID & canonical executable path BEFORE reading any RPC bytes
        if verify_pipe_client_identity(pipe_guard.raw(), &cfg.expected_sid, &cfg.helper_exe)
            .is_err()
        {
            unsafe {
                let _ = DisconnectNamedPipe(pipe_guard.raw());
            }
            continue;
        }

        let writer = Arc::new(Mutex::new(SyncPipeWriter {
            pipe_raw: pipe_guard.raw().0 as isize,
            write_event_raw: write_event.raw().0 as isize,
        }));
        *active_writer.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&writer));

        let mut session =
            HelperSessionState::new(helper_pid, cfg.helper_version.clone(), cfg.ephemeral);
        let mut etw_controller = EtwNetController::new();
        let lock_scan_manager = HelperLockScanManager::new();

        while !shutdown_flag.load(Ordering::Acquire) {
            let frame_res = unsafe {
                read_wire_frame_overlapped(
                    pipe_guard.raw(),
                    read_event.raw(),
                    Some(cancel_event.raw()),
                )
            };
            match frame_res {
                Ok(HelperWireFrame::Request { id, req }) => {
                    let is_shutdown = matches!(req, HelperRpcRequest::Shutdown);
                    let mut pending_lock_start: Option<PendingLockScanStart> = None;
                    let resp = dispatch_rpc_request(
                        &mut session,
                        req,
                        &shutdown_flag,
                        cancel_event.raw(),
                        &mut etw_controller,
                        &lock_scan_manager,
                        &active_writer,
                        &mut pending_lock_start,
                    );
                    let reply = HelperWireFrame::Response { id, resp };
                    let write_res = writer
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .write_frame(&reply);
                    // Spawn scan strictly AFTER sending FileLockScanStarted so fast scans never race the reply
                    if write_res.is_ok() {
                        if let Some(start) = pending_lock_start {
                            lock_scan_manager.start_scan(start, Arc::clone(&writer));
                        }
                    }
                    if write_res.is_ok() && is_shutdown {
                        // Give the client a bounded window (<= 150ms) to read the Shutdown Ack
                        // and close its handle before DisconnectNamedPipe discards buffered data.
                        unsafe {
                            let _ = ResetEvent(read_event.raw());
                            let mut ov = OVERLAPPED::default();
                            ov.hEvent = read_event.raw();
                            let mut drain_buf = [0u8; 1];
                            if ReadFile(
                                pipe_guard.raw(),
                                Some(&mut drain_buf),
                                None,
                                Some(&mut ov),
                            )
                            .is_err()
                                && GetLastError() == ERROR_IO_PENDING
                            {
                                let wait = WaitForSingleObject(read_event.raw(), 150);
                                if wait != WAIT_OBJECT_0 {
                                    let _ = CancelIoEx(pipe_guard.raw(), Some(&ov));
                                }
                                let mut dummy = 0u32;
                                let _ = GetOverlappedResult(pipe_guard.raw(), &ov, &mut dummy, true);
                            }
                        }
                    }
                    if write_res.is_err() || is_shutdown {
                        break;
                    }
                }
                Ok(_) => {
                    let reply = HelperWireFrame::Response {
                        id: 0,
                        resp: HelperRpcResponse::Err {
                            error: HelperError::InvalidRequest(
                                "unexpected non-request frame from client".to_string(),
                            ),
                        },
                    };
                    let _ = writer
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .write_frame(&reply);
                }
                Err(HelperError::InvalidRequest(msg)) => {
                    let reply = HelperWireFrame::Response {
                        id: 0,
                        resp: HelperRpcResponse::Err {
                            error: HelperError::InvalidRequest(msg),
                        },
                    };
                    if writer
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .write_frame(&reply)
                        .is_err()
                    {
                        break;
                    }
                }
                Err(_) => {
                    // ERROR_BROKEN_PIPE / cancel / disconnect
                    break;
                }
            }
        }

        // Immediate disconnect cleanup (`AD-11` §2): tear down ETW, PawnIO handle, lock scans (join all), & elevated relay
        etw_controller.stop();
        lock_scan_manager.cancel_and_join_all();
        close_cached_pawnio_session();
        crate::elevated_snap::restore_all_helper_corners();
        *active_writer.lock().unwrap_or_else(|e| e.into_inner()) = None;
        session.on_client_disconnected();
        ElevatedRelayHooks::disable_relay();
        unsafe {
            let _ = DisconnectNamedPipe(pipe_guard.raw());
        }
        if let Some(ref obs) = disconnect_observer {
            *obs.lock().unwrap_or_else(|e| e.into_inner()) = Some((
                session.etw_active,
                session.active_lock_scans.len(),
                session.relay_hotkey_mask,
            ));
        }
    }

    Ok(())
}

/// Entrypoint for `--register-helper`, `--unregister-helper`, and `--elevated-helper [--once]`.
pub fn run_helper_cli(cli: HelperCli) -> i32 {
    match cli {
        HelperCli::Register => match register_helper_scheduled_task() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("Elevated helper registration failed: {e}");
                1
            }
        },
        HelperCli::Unregister => match unregister_helper_scheduled_task() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("Elevated helper unregistration failed: {e}");
                1
            }
        },
        HelperCli::Serve { once, parent_pid } => {
            let Ok(user_sid) = current_user_sid_string() else {
                eprintln!("Elevated helper failed to resolve user SID");
                return 1;
            };
            let Ok(mutex_name) = build_helper_mutex_name(&user_sid) else {
                return 1;
            };
            let deadline = Instant::now() + Duration::from_secs(2);
            let _mutex_guard = loop {
                match SingleInstanceGuard::acquire_named(&mutex_name) {
                    Ok(Some(g)) => break g,
                    Ok(None) => {
                        if Instant::now() >= deadline {
                            return 0; // Another helper instance is steadily serving
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    Err(e) => {
                        eprintln!("Elevated helper mutex error: {e}");
                        return 1;
                    }
                }
            };
            let Ok(pipe_name) = build_pipe_name(&user_sid) else {
                return 1;
            };
            let Ok(helper_exe) = current_module_exe_path() else {
                eprintln!("Elevated helper failed to resolve executable path");
                return 1;
            };
            let cfg = ServerConfig {
                pipe_name,
                expected_sid: user_sid,
                helper_exe,
                helper_version: HELPER_VERSION.to_string(),
                ephemeral: once,
                parent_pid,
                install_hooks: true,
            };
            let shutdown = Arc::new(AtomicBool::new(false));
            match run_pipe_server_loop(cfg, shutdown, None, None) {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("Elevated helper server error: {e}");
                    1
                }
            }
        }
        HelperCli::Invalid(reason) => {
            eprintln!("Invalid helper arguments: {reason}");
            2
        }
        HelperCli::NotHelper => 0,
    }
}

// ======================= OVERLAPPED FULL-DUPLEX PIPE CLIENT =======================

pub struct HelperPipeClient {
    pipe_raw: isize,
    write_lock: Mutex<()>,
    write_event: OwnedHandle,
    cancel_event: OwnedHandle,
    next_id: AtomicU64,
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<HelperRpcResponse>>>>,
    alive: Arc<AtomicBool>,
    reader_join: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl HelperPipeClient {
    pub fn connect(
        pipe_name: &str,
        on_push: Option<Arc<dyn Fn(HelperPushEvent) + Send + Sync>>,
        on_disconnect: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Arc<Self>, HelperError> {
        let pipe_w = wide(pipe_name);
        let handle = unsafe {
            let mut attempt = 0u8;
            loop {
                match CreateFileW(
                    PCWSTR(pipe_w.as_ptr()),
                    GENERIC_READ.0 | GENERIC_WRITE.0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED,
                    HANDLE::default(),
                ) {
                    Ok(h) if !h.is_invalid() => break h,
                    Ok(_) => {
                        return Err(HelperError::HelperUnavailable(
                            "CreateFileW returned invalid handle".to_string(),
                        ));
                    }
                    Err(e) => {
                        let win_err = WIN32_ERROR::from_error(&e);
                        if win_err == Some(ERROR_PIPE_BUSY) && attempt < 3 {
                            attempt += 1;
                            let _ = WaitNamedPipeW(PCWSTR(pipe_w.as_ptr()), 250);
                            continue;
                        }
                        if win_err == Some(ERROR_ACCESS_DENIED) {
                            return Err(HelperError::AccessDenied(format!(
                                "Доступ к каналу помощника запрещён: {e}"
                            )));
                        }
                        return Err(HelperError::HelperUnavailable(format!(
                            "Канал помощника недоступен: {e}"
                        )));
                    }
                }
            }
        };

        unsafe {
            let mode = PIPE_READMODE_MESSAGE;
            let _ = SetNamedPipeHandleState(handle, Some(&mode), None, None);
        }

        let write_event = create_manual_event(false).map_err(HelperError::IoError)?;
        let read_event = create_manual_event(false).map_err(HelperError::IoError)?;
        let cancel_event = create_manual_event(false).map_err(HelperError::IoError)?;

        let pending: Arc<Mutex<HashMap<u64, mpsc::Sender<HelperRpcResponse>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));

        let client = Arc::new(Self {
            pipe_raw: handle.0 as isize,
            write_lock: Mutex::new(()),
            write_event,
            cancel_event,
            next_id: AtomicU64::new(1),
            pending: Arc::clone(&pending),
            alive: Arc::clone(&alive),
            reader_join: Mutex::new(None),
        });

        let pipe_raw = client.pipe_raw;
        let cancel_raw = client.cancel_event.raw().0 as isize;
        let pending_reader = Arc::clone(&pending);
        let alive_reader = Arc::clone(&alive);

        let reader = std::thread::Builder::new()
            .name("prismbar-helper-client-reader".to_string())
            .spawn(move || {
                let _read_ev = read_event;
                loop {
                    let frame = unsafe {
                        read_wire_frame_overlapped(
                            HANDLE(pipe_raw as *mut c_void),
                            _read_ev.raw(),
                            Some(HANDLE(cancel_raw as *mut c_void)),
                        )
                    };
                    match frame {
                        Ok(HelperWireFrame::Response { id, resp }) => {
                            let waiter = pending_reader
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .remove(&id);
                            if let Some(tx) = waiter {
                                let _ = tx.send(resp);
                            }
                        }
                        Ok(HelperWireFrame::Push { event }) => {
                            if let Some(ref cb) = on_push {
                                cb(event);
                            }
                        }
                        Ok(HelperWireFrame::Request { .. }) => {}
                        Err(_) => break,
                    }
                }
                alive_reader.store(false, Ordering::Release);
                let drained: Vec<_> = pending_reader
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .drain()
                    .collect();
                for (_, tx) in drained {
                    let _ = tx.send(HelperRpcResponse::Err {
                        error: HelperError::HelperUnavailable("Соединение с помощником закрыто".to_string()),
                    });
                }
                if let Some(ref cb) = on_disconnect {
                    cb();
                }
            })
            .map_err(|e| HelperError::IoError(format!("spawn reader thread: {e}")))?;

        *client
            .reader_join
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(reader);

        Ok(client)
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    pub fn call(
        &self,
        req: HelperRpcRequest,
        timeout: Duration,
    ) -> Result<HelperRpcResult, HelperError> {
        if !self.is_alive() {
            return Err(HelperError::HelperUnavailable(
                "Соединение с помощником потеряно".to_string(),
            ));
        }
        let id = self.next_id.fetch_add(1, Ordering::AcqRel);
        let (tx, rx) = mpsc::channel();
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, tx);

        let encoded = match encode_wire_frame(&HelperWireFrame::Request { id, req }) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                return Err(e);
            }
        };

        let write_res = {
            let _wg = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
            unsafe {
                overlapped_write_all(
                    HANDLE(self.pipe_raw as *mut c_void),
                    &encoded,
                    self.write_event.raw(),
                )
            }
        };
        if let Err(e) = write_res {
            self.pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            self.alive.store(false, Ordering::Release);
            return Err(e);
        }

        match rx.recv_timeout(timeout) {
            Ok(HelperRpcResponse::Ok { result }) => Ok(result),
            Ok(HelperRpcResponse::Err { error }) => Err(error),
            Err(_) => {
                self.pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                Err(HelperError::Timeout(
                    "Таймаут ожидания ответа от помощника".to_string(),
                ))
            }
        }
    }

    pub fn close(&self) {
        self.alive.store(false, Ordering::Release);
        unsafe {
            let _ = SetEvent(self.cancel_event.raw());
        }
        if let Some(join) = self
            .reader_join
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            if join.thread().id() != std::thread::current().id() {
                let _ = join.join();
            }
        }
    }
}

impl Drop for HelperPipeClient {
    fn drop(&mut self) {
        self.close();
        if self.pipe_raw != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(self.pipe_raw as *mut c_void));
            }
            self.pipe_raw = 0;
        }
    }
}

/// Waits for an Elevated Helper process to exit cleanly up to `timeout`.
/// Uses `OpenProcess(PROCESS_SYNCHRONIZE)` when accessible; when cross-IL access returns
/// `ERROR_ACCESS_DENIED` (Medium-IL UI targeting High-IL helper under UAC split-token), polls
/// `WaitNamedPipeW` until `ERROR_FILE_NOT_FOUND` confirms the pipe endpoint closed, plus a brief
/// bounded settle window within `timeout`. Returns `false` if the pipe/process is still alive at deadline.
fn wait_for_helper_exit(pipe_name: &str, helper_pid: Option<u32>, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    if let Some(pid) = helper_pid.filter(|&p| p != 0) {
        unsafe {
            if let Ok(proc_h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                let _guard = OwnedHandle::from_raw(proc_h);
                let ms = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .min(u32::MAX as u128) as u32;
                return WaitForSingleObject(proc_h, ms) == WAIT_OBJECT_0;
            }
        }
    }

    let pipe_w = wide(pipe_name);
    loop {
        let pipe_gone = unsafe {
            let ok = WaitNamedPipeW(PCWSTR(pipe_w.as_ptr()), 25).as_bool();
            !ok && GetLastError() == ERROR_FILE_NOT_FOUND
        };
        if pipe_gone {
            let settle = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(60));
            if !settle.is_zero() {
                std::thread::sleep(settle);
            }
            return true;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return unsafe {
                let ok = WaitNamedPipeW(PCWSTR(pipe_w.as_ptr()), 0).as_bool();
                !ok && GetLastError() == ERROR_FILE_NOT_FOUND
            };
        }
        std::thread::sleep(remaining.min(Duration::from_millis(25)));
    }
}

/// Sends `Shutdown` to any running Elevated Helper over its User-SID Named Pipe and waits up to
/// `timeout` (e.g. `2 s` in `updater.rs` `before_install()`) for the helper process to exit cleanly.
/// Returns `true` if helper was absent or exited cleanly within `timeout`.
pub fn shutdown_helper_and_wait(timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let Ok(sid) = current_user_sid_string() else {
        return true;
    };
    let Ok(pipe_name) = build_pipe_name(&sid) else {
        return true;
    };
    let Ok(client) = HelperPipeClient::connect(&pipe_name, None, None) else {
        return true;
    };

    let call_timeout = deadline
        .saturating_duration_since(Instant::now())
        .min(Duration::from_millis(800));
    let helper_pid = match client.call(HelperRpcRequest::Shutdown, call_timeout) {
        Ok(HelperRpcResult::Ack { helper_pid }) => helper_pid,
        _ => None,
    };
    client.close();
    drop(client);

    wait_for_helper_exit(
        &pipe_name,
        helper_pid,
        deadline.saturating_duration_since(Instant::now()),
    )
}

// ======================= HELPER RUNTIME MANAGER (UI CORE) =======================

struct HelperRuntimeInner {
    client: Option<Arc<HelperPipeClient>>,
    status: HelperStatusSnapshot,
    desired_hotkey_mask: u32,
    desired_alttab_active: bool,
    desired_snap_mode: u8,
    desired_screenshot_hotkey: u32,
    desired_screenshot_session_active: bool,
    desired_screenshot_skip_fullscreen: bool,
    desired_etw_active: bool,
    detaching: bool,
    stopped: bool,
}

pub struct HelperRuntime {
    app_version: String,
    inner: Arc<Mutex<HelperRuntimeInner>>,
    etw_rates: Arc<Mutex<Option<(Instant, HashMap<u32, u64>)>>>,
    connect_lock: Mutex<()>,
    rpc_ctrl_lock: Mutex<()>,
    alttab_relay_gen: AtomicU64,
    tools_relay_tx: OnceLock<mpsc::SyncSender<()>>,
    wake: Arc<Condvar>,
    on_push: Arc<Mutex<Option<Arc<dyn Fn(HelperPushEvent) + Send + Sync>>>>,
    on_status_change: Arc<Mutex<Option<Arc<dyn Fn(HelperStatusSnapshot) + Send + Sync>>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReconnectWaitDecision {
    Stop,
    ParkIndefinitely,
    RetryAfterMs { wait_ms: u64, next_backoff_ms: u64 },
}

fn compute_reconnect_wait_decision(
    stopped: bool,
    connected_alive: bool,
    task_registered: bool,
    current_backoff_ms: u64,
) -> ReconnectWaitDecision {
    if stopped {
        return ReconnectWaitDecision::Stop;
    }
    if connected_alive || !task_registered {
        return ReconnectWaitDecision::ParkIndefinitely;
    }
    let wait_ms = current_backoff_ms.clamp(PIPE_CONNECT_RETRY_MS, PIPE_CONNECT_MAX_BACKOFF_MS);
    let next_backoff_ms = wait_ms
        .saturating_mul(2)
        .min(PIPE_CONNECT_MAX_BACKOFF_MS);
    ReconnectWaitDecision::RetryAfterMs {
        wait_ms,
        next_backoff_ms,
    }
}

impl HelperRuntime {
    pub fn new(app_version: impl Into<String>, initial_hotkey_mask: u32) -> Arc<Self> {
        let ver = app_version.into();
        let task_state = query_helper_task_state();
        Arc::new(Self {
            app_version: ver.clone(),
            inner: Arc::new(Mutex::new(HelperRuntimeInner {
                client: None,
                status: HelperStatusSnapshot::disconnected_with_task_state(ver, task_state),
                desired_hotkey_mask: initial_hotkey_mask,
                desired_alttab_active: false,
                desired_snap_mode: 0,
                desired_screenshot_hotkey: 0,
                desired_screenshot_session_active: false,
                desired_screenshot_skip_fullscreen: false,
                desired_etw_active: false,
                detaching: false,
                stopped: false,
            })),
            etw_rates: Arc::new(Mutex::new(None)),
            connect_lock: Mutex::new(()),
            rpc_ctrl_lock: Mutex::new(()),
            alttab_relay_gen: AtomicU64::new(0),
            tools_relay_tx: OnceLock::new(),
            wake: Arc::new(Condvar::new()),
            on_push: Arc::new(Mutex::new(None)),
            on_status_change: Arc::new(Mutex::new(None)),
        })
    }

    pub fn set_callbacks<FPush, FStatus>(
        &self,
        on_push: FPush,
        on_status_change: FStatus,
    ) where
        FPush: Fn(HelperPushEvent) + Send + Sync + 'static,
        FStatus: Fn(HelperStatusSnapshot) + Send + Sync + 'static,
    {
        *self.on_push.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(on_push));
        *self
            .on_status_change
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(on_status_change));
    }

    pub fn status(&self) -> HelperStatusSnapshot {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .status
            .clone()
    }

    fn emit_status_if_changed(&self, next: HelperStatusSnapshot) -> HelperStatusSnapshot {
        let changed = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.status != next {
                g.status = next.clone();
                true
            } else {
                false
            }
        };
        if changed {
            if let Some(cb) = self
                .on_status_change
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
            {
                cb(next.clone());
            }
        }
        next
    }

    fn update_status_field<F>(&self, mutate: F) -> HelperStatusSnapshot
    where
        F: FnOnce(&mut HelperStatusSnapshot),
    {
        let (changed, next) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let mut candidate = g.status.clone();
            mutate(&mut candidate);
            if candidate != g.status {
                g.status = candidate.clone();
                (true, candidate)
            } else {
                (false, g.status.clone())
            }
        };
        if changed {
            if let Some(cb) = self
                .on_status_change
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
            {
                cb(next.clone());
            }
        }
        next
    }

    fn update_status_if_connected<F>(&self, client: &Arc<HelperPipeClient>, mutate: F)
    where
        F: FnOnce(&mut HelperStatusSnapshot),
    {
        let emit_next = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let same_live = g
                .client
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, client) && c.is_alive());
            if !same_live || !g.status.connected || g.status.version_mismatch {
                None
            } else {
                let mut candidate = g.status.clone();
                mutate(&mut candidate);
                if candidate != g.status {
                    g.status = candidate.clone();
                    Some(candidate)
                } else {
                    None
                }
            }
        };
        if let Some(next) = emit_next {
            if let Some(cb) = self
                .on_status_change
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
            {
                cb(next);
            }
        }
    }

    pub fn start_reconnect_worker(self: &Arc<Self>) {
        let rt = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("prismbar-helper-reconnect".to_string())
            .spawn(move || {
                // Single startup probe in case the scheduled helper is already serving.
                let initial_stopped = rt
                    .inner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .stopped;
                if initial_stopped {
                    return;
                }
                let _ = rt.try_connect_with_task_flag(false);

                let mut backoff_ms = PIPE_CONNECT_RETRY_MS;
                loop {
                    let guard = rt.inner.lock().unwrap_or_else(|e| e.into_inner());
                    let connected_alive = guard.client.as_ref().is_some_and(|c| c.is_alive());
                    let decision = compute_reconnect_wait_decision(
                        guard.stopped,
                        connected_alive,
                        guard.status.task_registered && !guard.status.task_path_mismatch,
                        backoff_ms,
                    );
                    match decision {
                        ReconnectWaitDecision::Stop => break,
                        ReconnectWaitDecision::ParkIndefinitely => {
                            // Zero CPU / zero COM polling while connected, absent, or mismatched task path.
                            backoff_ms = PIPE_CONNECT_RETRY_MS;
                            let next_guard = rt.wake.wait(guard).unwrap_or_else(|e| e.into_inner());
                            if next_guard.stopped {
                                break;
                            }
                            let should_probe = !next_guard
                                .client
                                .as_ref()
                                .is_some_and(|c| c.is_alive())
                                && next_guard.status.task_registered
                                && !next_guard.status.task_path_mismatch;
                            drop(next_guard);
                            if should_probe {
                                let st = rt.try_connect_with_task_flag(false);
                                if st.connected {
                                    backoff_ms = PIPE_CONNECT_RETRY_MS;
                                }
                            }
                        }
                        ReconnectWaitDecision::RetryAfterMs {
                            wait_ms,
                            next_backoff_ms,
                        } => {
                            let (next_guard, wait_res) = rt
                                .wake
                                .wait_timeout(guard, Duration::from_millis(wait_ms))
                                .unwrap_or_else(|e| e.into_inner());
                            if next_guard.stopped {
                                break;
                            }
                            let already_alive = next_guard
                                .client
                                .as_ref()
                                .is_some_and(|c| c.is_alive());
                            let still_reconnectable = next_guard.status.task_registered
                                && !next_guard.status.task_path_mismatch;
                            drop(next_guard);
                            if already_alive || !still_reconnectable {
                                backoff_ms = PIPE_CONNECT_RETRY_MS;
                                continue;
                            }
                            let st = rt.try_connect_with_task_flag(false);
                            if st.connected || !wait_res.timed_out() {
                                backoff_ms = PIPE_CONNECT_RETRY_MS;
                            } else {
                                backoff_ms = next_backoff_ms;
                            }
                        }
                    }
                }
            });
    }

    pub fn wake_reconnect(&self) {
        self.wake.notify_all();
    }

    pub fn try_connect_once(self: &Arc<Self>) -> HelperStatusSnapshot {
        self.try_connect_with_task_flag(true)
    }

    /// Reconnects to the Elevated Helper pipe, and when a scheduled task is registered
    /// but stopped, triggers Task Scheduler `Run()` and waits briefly for handshake.
    pub fn reconnect_or_start_task(self: &Arc<Self>) -> HelperStatusSnapshot {
        let _conn_guard = self.connect_lock.lock().unwrap_or_else(|e| e.into_inner());
        let initial = self.try_connect_with_task_flag_locked(true);
        if initial.connected {
            self.wake_reconnect();
            return initial;
        }
        if initial.task_path_mismatch {
            let mut next = HelperStatusSnapshot::disconnected_with_task_state(
                self.app_version.clone(),
                HelperTaskRegistrationState::RegisteredPathMismatch,
            );
            next.last_error = Some(
                "Задача помощника привязана к другой копии PrismBar. Нажмите «Обновить задачу помощника (UAC)»."
                    .to_string(),
            );
            self.wake_reconnect();
            return self.emit_status_if_changed(next);
        }

        match trigger_helper_scheduled_task() {
            Ok(true) => {
                let deadline = Instant::now() + Duration::from_millis(4000);
                while Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(120));
                    let st = self.try_connect_with_task_flag_locked(false);
                    if st.connected {
                        self.wake_reconnect();
                        return st;
                    }
                }
                let final_st = self.try_connect_with_task_flag_locked(true);
                if final_st.connected {
                    self.wake_reconnect();
                    return final_st;
                }
                let mut next = HelperStatusSnapshot::disconnected(
                    self.app_version.clone(),
                    final_st.task_registered,
                );
                next.task_path_mismatch = final_st.task_path_mismatch;
                next.last_error = Some(if final_st.task_path_mismatch {
                    "Задача помощника привязана к другой копии PrismBar. Нажмите «Обновить задачу помощника (UAC)»."
                        .to_string()
                } else {
                    "Задача помощника запущена, но канал не ответил вовремя. Попробуйте «Обновить задачу помощника (UAC)»."
                        .to_string()
                });
                self.wake_reconnect();
                self.emit_status_if_changed(next)
            }
            Ok(false) => {
                let mut next = HelperStatusSnapshot::disconnected(self.app_version.clone(), false);
                next.last_error = Some(
                    "Задача планировщика помощника не найдена. Включите режим администратора заново."
                        .to_string(),
                );
                self.emit_status_if_changed(next)
            }
            Err(reason) => {
                let retry_st = self.try_connect_with_task_flag_locked(true);
                if retry_st.connected {
                    self.wake_reconnect();
                    return retry_st;
                }
                let mut next = HelperStatusSnapshot::disconnected(
                    self.app_version.clone(),
                    retry_st.task_registered,
                );
                next.task_path_mismatch = retry_st.task_path_mismatch;
                next.last_error = Some(reason);
                self.wake_reconnect();
                self.emit_status_if_changed(next)
            }
        }
    }

    fn try_connect_with_task_flag(
        self: &Arc<Self>,
        refresh_task_registered: bool,
    ) -> HelperStatusSnapshot {
        let _conn_guard = self.connect_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.try_connect_with_task_flag_locked(refresh_task_registered)
    }

    fn try_connect_with_task_flag_locked(
        self: &Arc<Self>,
        refresh_task_registered: bool,
    ) -> HelperStatusSnapshot {
        let already_live = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.client.as_ref().is_some_and(|c| c.is_alive())
        };
        if already_live {
            if refresh_task_registered {
                let ts = query_helper_task_state();
                return self.update_status_field(|st| {
                    st.task_registered = ts.is_registered();
                    st.task_path_mismatch = ts.is_path_mismatch();
                });
            }
            return self.status();
        }

        let task_state = if refresh_task_registered {
            query_helper_task_state()
        } else {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !g.status.task_registered {
                HelperTaskRegistrationState::Absent
            } else if g.status.task_path_mismatch {
                HelperTaskRegistrationState::RegisteredPathMismatch
            } else {
                HelperTaskRegistrationState::RegisteredMatches
            }
        };
        let task_registered = task_state.is_registered();
        let task_path_mismatch = task_state.is_path_mismatch();
        let Ok(sid) = current_user_sid_string() else {
            return self.emit_status_if_changed(
                HelperStatusSnapshot::disconnected_with_task_state(
                    self.app_version.clone(),
                    task_state,
                ),
            );
        };
        let Ok(pipe_name) = build_pipe_name(&sid) else {
            return self.emit_status_if_changed(
                HelperStatusSnapshot::disconnected_with_task_state(
                    self.app_version.clone(),
                    task_state,
                ),
            );
        };

        let external_push_cb = self.on_push.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let etw_rates_push = Arc::clone(&self.etw_rates);
        let on_push_cb: Option<Arc<dyn Fn(HelperPushEvent) + Send + Sync>> =
            Some(Arc::new(move |ev: HelperPushEvent| {
                if let HelperPushEvent::EtwNetTick { ref rates } = ev {
                    let rate_map: HashMap<u32, u64> = rates.iter().copied().collect();
                    *etw_rates_push.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some((Instant::now(), rate_map));
                }
                if let Some(ref cb) = external_push_cb {
                    cb(ev);
                }
            }));
        let rt_disc = Arc::clone(self);
        let on_disc = Arc::new(move || {
            rt_disc.clear_etw_net_rates();
            let mut g = rt_disc.inner.lock().unwrap_or_else(|e| e.into_inner());
            if g.stopped || g.detaching {
                return;
            }
            if g.client.as_ref().is_some_and(|c| c.is_alive()) {
                return;
            }
            g.client = None;
            let prev_registered = g.status.task_registered;
            drop(g);
            let ts = if prev_registered {
                query_helper_task_state()
            } else {
                HelperTaskRegistrationState::Absent
            };
            let next = HelperStatusSnapshot::disconnected_with_task_state(
                rt_disc.app_version.clone(),
                ts,
            );
            let _ = rt_disc.emit_status_if_changed(next);
            rt_disc.wake.notify_all();
        });

        let client = match HelperPipeClient::connect(&pipe_name, on_push_cb, Some(on_disc)) {
            Ok(c) => c,
            Err(_) => {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if !g.client.as_ref().is_some_and(|c| c.is_alive()) {
                    g.client = None;
                }
                drop(g);
                return self.emit_status_if_changed(
                    HelperStatusSnapshot::disconnected_with_task_state(
                        self.app_version.clone(),
                        task_state,
                    ),
                );
            }
        };

        let ui_pid = unsafe { GetCurrentProcessId() };
        let watchdog_pid = crate::win_shell::watchdog_pid();
        let handshake_res = client.call(
            HelperRpcRequest::Handshake {
                protocol_version: HELPER_PROTOCOL_VERSION,
                app_version: self.app_version.clone(),
                ui_pid,
                watchdog_pid,
            },
            Duration::from_millis(1200),
        );

        match handshake_res {
            Ok(HelperRpcResult::HandshakeAck {
                helper_pid,
                helper_version,
                ephemeral,
                ..
            }) => {
                let (mask, alttab, snap_mode, shot_hk, shot_sess, shot_skip_fs) = {
                    let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    g.client = Some(Arc::clone(&client));
                    (
                        g.desired_hotkey_mask,
                        g.desired_alttab_active,
                        g.desired_snap_mode,
                        g.desired_screenshot_hotkey,
                        g.desired_screenshot_session_active,
                        g.desired_screenshot_skip_fullscreen,
                    )
                };
                let relay_ok = client
                    .call(
                        HelperRpcRequest::SetElevatedHookRelay {
                            hotkey_mask: mask,
                            alttab_session_active: alttab,
                            snap_mode,
                            screenshot_hotkey: shot_hk,
                            screenshot_session_active: shot_sess,
                            screenshot_skip_fullscreen: shot_skip_fs,
                        },
                        Duration::from_millis(800),
                    )
                    .is_ok();
                let next = HelperStatusSnapshot {
                    connected: true,
                    mode: if ephemeral {
                        "once".to_string()
                    } else {
                        "scheduled".to_string()
                    },
                    task_registered,
                    task_path_mismatch,
                    helper_pid: Some(helper_pid),
                    helper_version: Some(helper_version),
                    app_version: self.app_version.clone(),
                    version_mismatch: false,
                    etw_active: false,
                    elevated_relay_active: relay_ok && (mask & HELPER_ALLOWED_RELAY_MASK) != 0,
                    last_error: None,
                };
                self.emit_status_if_changed(next)
            }
            Err(HelperError::VersionMismatch {
                helper_version,
                app_version,
            }) => {
                let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                g.client = Some(Arc::clone(&client));
                drop(g);
                let next = HelperStatusSnapshot {
                    connected: true,
                    mode: if task_registered {
                        "scheduled".to_string()
                    } else {
                        "once".to_string()
                    },
                    task_registered,
                    task_path_mismatch,
                    helper_pid: None,
                    helper_version: Some(helper_version.clone()),
                    app_version: app_version.clone(),
                    version_mismatch: true,
                    etw_active: false,
                    elevated_relay_active: false,
                    last_error: Some(
                        HelperError::VersionMismatch {
                            helper_version,
                            app_version,
                        }
                        .to_russian_message(),
                    ),
                };
                self.emit_status_if_changed(next)
            }
            Err(err) => {
                client.close();
                let mut next = HelperStatusSnapshot::disconnected_with_task_state(
                    self.app_version.clone(),
                    task_state,
                );
                next.last_error = Some(err.to_russian_message());
                self.emit_status_if_changed(next)
            }
            Ok(_) => {
                client.close();
                self.emit_status_if_changed(
                    HelperStatusSnapshot::disconnected_with_task_state(
                        self.app_version.clone(),
                        task_state,
                    ),
                )
            }
        }
    }

    pub fn call_with_timeout(
        &self,
        req: HelperRpcRequest,
        timeout: Duration,
    ) -> Result<HelperRpcResult, HelperError> {
        let client = self
            .inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .client
            .clone();
        let Some(client) = client else {
            return Err(HelperError::HelperUnavailable(
                "Привилегированный помощник не подключён".to_string(),
            ));
        };
        client.call(req, timeout)
    }

    pub fn call(&self, req: HelperRpcRequest) -> Result<HelperRpcResult, HelperError> {
        self.call_with_timeout(req, PIPE_CALL_DEFAULT_TIMEOUT)
    }

    /// Synchronously records desired Helper `Alt+Tab` relay state and bumps the monotonic
    /// `alttab_relay_gen` token so delayed background teardown RPCs from an earlier session
    /// cannot overwrite a newer Elevated Helper `Alt+Tab` session.
    pub fn mark_alttab_relay_active(&self, active: bool) -> u64 {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.desired_alttab_active = active;
        self.alttab_relay_gen.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Synchronizes the Helper hotkey relay strictly if `alttab_relay_gen` still equals
    /// `expected_gen` both before and after acquiring `rpc_ctrl_lock`.
    pub fn sync_hotkey_relay_if_gen(
        &self,
        hotkey_mask: u32,
        alttab_session_active: bool,
        expected_gen: u64,
    ) {
        if self.alttab_relay_gen.load(Ordering::Acquire) != expected_gen {
            return;
        }
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if self.alttab_relay_gen.load(Ordering::Acquire) != expected_gen {
                return;
            }
            g.desired_hotkey_mask = hotkey_mask;
            g.desired_alttab_active = alttab_session_active;
        }
        let _ctrl = self.rpc_ctrl_lock.lock().unwrap_or_else(|e| e.into_inner());
        if self.alttab_relay_gen.load(Ordering::Acquire) != expected_gen {
            return;
        }
        let (mask, alttab, snap_mode, shot_hk, shot_sess, shot_skip_fs, client) = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if self.alttab_relay_gen.load(Ordering::Acquire) != expected_gen {
                return;
            }
            if !g.status.connected || g.status.version_mismatch {
                return;
            }
            (
                g.desired_hotkey_mask,
                g.desired_alttab_active,
                g.desired_snap_mode,
                g.desired_screenshot_hotkey,
                g.desired_screenshot_session_active,
                g.desired_screenshot_skip_fullscreen,
                g.client.clone(),
            )
        };
        if let Some(client) = client {
            let ok = client
                .call(
                    HelperRpcRequest::SetElevatedHookRelay {
                        hotkey_mask: mask,
                        alttab_session_active: alttab,
                        snap_mode,
                        screenshot_hotkey: shot_hk,
                        screenshot_session_active: shot_sess,
                        screenshot_skip_fullscreen: shot_skip_fs,
                    },
                    Duration::from_millis(600),
                )
                .is_ok();
            let relay_active = ok && (mask & HELPER_ALLOWED_RELAY_MASK) != 0;
            self.update_status_if_connected(&client, |st| {
                st.elevated_relay_active = relay_active;
            });
        }
    }

    pub fn sync_hotkey_relay(&self, hotkey_mask: u32, alttab_session_active: bool) {
        let gen = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.desired_hotkey_mask = hotkey_mask;
            g.desired_alttab_active = alttab_session_active;
            self.alttab_relay_gen.fetch_add(1, Ordering::AcqRel) + 1
        };
        self.sync_hotkey_relay_if_gen(hotkey_mask, alttab_session_active, gen);
    }

    pub fn sync_tools_hook_relay(
        &self,
        snap_mode: u8,
        screenshot_hotkey: u32,
        screenshot_session_active: bool,
        screenshot_skip_fullscreen: bool,
    ) {
        let (mask, alttab, gen) = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.desired_snap_mode = snap_mode;
            g.desired_screenshot_hotkey = screenshot_hotkey;
            g.desired_screenshot_session_active = screenshot_session_active;
            g.desired_screenshot_skip_fullscreen = screenshot_skip_fullscreen;
            let next_gen = self.alttab_relay_gen.fetch_add(1, Ordering::AcqRel) + 1;
            (g.desired_hotkey_mask, g.desired_alttab_active, next_gen)
        };
        self.sync_hotkey_relay_if_gen(mask, alttab, gen);
    }

    /// Non-blocking coalesced Native Tools relay sync (`M2`/`L1`):
    /// - Reads `native_input` Screenshots atomics strictly UNDER `self.inner.lock()` so an older
    ///   thread can never overwrite a newer emergency `false`.
    /// - Dispatches the 600ms pipe RPC on a single lazy coalescing background thread (zero threads
    ///   until first call; retries once after 120ms on transient pipe error while still connected).
    pub fn sync_tools_hook_relay_coalesced(
        self: &Arc<Self>,
        snap_mode_update: Option<u8>,
        read_shot_atomics: bool,
    ) {
        {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(sm) = snap_mode_update {
                g.desired_snap_mode = sm;
            }
            if read_shot_atomics {
                g.desired_screenshot_hotkey =
                    crate::native_input::SHOT_HOTKEY.load(Ordering::Acquire);
                g.desired_screenshot_session_active =
                    crate::native_input::SHOT_SESSION.load(Ordering::Acquire);
                g.desired_screenshot_skip_fullscreen =
                    crate::native_input::SHOT_SKIP_FULLSCREEN.load(Ordering::Acquire);
            }
            self.alttab_relay_gen.fetch_add(1, Ordering::AcqRel);
            if !g.status.connected || g.status.version_mismatch || g.stopped {
                return;
            }
        }

        let tx = self.tools_relay_tx.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<()>(1);
            let runtime_weak = Arc::downgrade(self);
            let _ = std::thread::Builder::new()
                .name("prismbar-helper-relay".to_string())
                .spawn(move || {
                    while rx.recv().is_ok() {
                        // Drain coalesced bursts
                        while rx.try_recv().is_ok() {}
                        let Some(rt) = runtime_weak.upgrade() else {
                            break;
                        };
                        for attempt in 0..2 {
                            let target_gen = rt.alttab_relay_gen.load(Ordering::Acquire);
                            let _ctrl = rt.rpc_ctrl_lock.lock().unwrap_or_else(|e| e.into_inner());
                            let snap = {
                                let g = rt.inner.lock().unwrap_or_else(|e| e.into_inner());
                                if g.stopped || !g.status.connected || g.status.version_mismatch {
                                    None
                                } else {
                                    g.client.clone().map(|c| {
                                        (
                                            c,
                                            g.desired_hotkey_mask,
                                            g.desired_alttab_active,
                                            g.desired_snap_mode,
                                            g.desired_screenshot_hotkey,
                                            g.desired_screenshot_session_active,
                                            g.desired_screenshot_skip_fullscreen,
                                        )
                                    })
                                }
                            };
                            let Some((client, mask, alttab, snap_mode, shot_hk, shot_sess, shot_skip_fs)) = snap else {
                                break;
                            };
                            let ok = client
                                .call(
                                    HelperRpcRequest::SetElevatedHookRelay {
                                        hotkey_mask: mask,
                                        alttab_session_active: alttab,
                                        snap_mode,
                                        screenshot_hotkey: shot_hk,
                                        screenshot_session_active: shot_sess,
                                        screenshot_skip_fullscreen: shot_skip_fs,
                                    },
                                    Duration::from_millis(600),
                                )
                                .is_ok();
                            let relay_active = ok && (mask & HELPER_ALLOWED_RELAY_MASK) != 0;
                            rt.update_status_if_connected(&client, |st| {
                                st.elevated_relay_active = relay_active;
                            });
                            drop(_ctrl);
                            if ok || rt.alttab_relay_gen.load(Ordering::Acquire) != target_gen {
                                break;
                            }
                            if attempt == 0 {
                                std::thread::sleep(Duration::from_millis(120));
                            }
                        }
                    }
                });
            tx
        });
        let _ = tx.try_send(());
    }

    pub fn query_snap_target(
        &self,
        hwnd: isize,
        expected_pid: u32,
    ) -> Result<crate::elevated_snap::SnapTargetInfo, HelperError> {
        match self.call_with_timeout(
            HelperRpcRequest::QuerySnapTarget { hwnd, expected_pid },
            Duration::from_millis(500),
        )? {
            HelperRpcResult::SnapTarget(info) => Ok(info),
            other => Err(HelperError::InvalidRequest(format!(
                "Неожиданный ответ помощника для QuerySnapTarget: {other:?}"
            ))),
        }
    }

    pub fn snap_window(
        &self,
        hwnd: isize,
        expected_pid: u32,
        expected_create_time: u64,
        frame: crate::elevated_snap::SnapRect,
        restore_if_maximized: bool,
        square_corners: bool,
    ) -> Result<crate::elevated_snap::SnapApplied, HelperError> {
        match self.call_with_timeout(
            HelperRpcRequest::SnapWindow {
                hwnd,
                expected_pid,
                expected_create_time,
                frame,
                restore_if_maximized,
                square_corners,
            },
            Duration::from_millis(600),
        )? {
            HelperRpcResult::SnapApplied(applied) => Ok(applied),
            other => Err(HelperError::InvalidRequest(format!(
                "Неожиданный ответ помощника для SnapWindow: {other:?}"
            ))),
        }
    }

    pub fn restore_window_corners(
        &self,
        entries: Vec<crate::elevated_snap::CornerEntry>,
    ) -> Result<(), HelperError> {
        match self.call_with_timeout(
            HelperRpcRequest::RestoreWindowCorners { entries },
            Duration::from_millis(500),
        )? {
            HelperRpcResult::Ack { .. } => Ok(()),
            other => Err(HelperError::InvalidRequest(format!(
                "Неожиданный ответ помощника для RestoreWindowCorners: {other:?}"
            ))),
        }
    }

    pub fn set_window_placement_safe(
        &self,
        hwnd: isize,
        expected_pid: u32,
        expected_create_time: u64,
        placement: crate::elevated_snap::PlacementDto,
    ) -> Result<(), HelperError> {
        match self.call_with_timeout(
            HelperRpcRequest::SetWindowPlacementSafe {
                hwnd,
                expected_pid,
                expected_create_time,
                placement,
            },
            Duration::from_millis(500),
        )? {
            HelperRpcResult::Ack { .. } => Ok(()),
            other => Err(HelperError::InvalidRequest(format!(
                "Неожиданный ответ помощника для SetWindowPlacementSafe: {other:?}"
            ))),
        }
    }

    pub fn clear_etw_net_rates(&self) {
        *self.etw_rates.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn record_etw_net_rates(&self, rates: HashMap<u32, u64>, at: Instant) {
        *self.etw_rates.lock().unwrap_or_else(|e| e.into_inner()) = Some((at, rates));
    }

    /// Returns the latest Helper ETW per-PID network rates (B/s) strictly when connected,
    /// version-matched, ETW active, and updated within `3 s`; returns `None` otherwise (`AD-11`).
    pub fn etw_net_rates_snapshot(&self) -> Option<HashMap<u32, u64>> {
        let etw_live = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.status.connected && !g.status.version_mismatch && g.status.etw_active
        };
        if !etw_live {
            return None;
        }
        let guard = self.etw_rates.lock().unwrap_or_else(|e| e.into_inner());
        let (updated_at, ref map) = *guard.as_ref()?;
        if updated_at.elapsed() > ETW_NET_STALENESS_TTL {
            return None;
        }
        Some(map.clone())
    }

    /// Synchronously records the desired ETW active state (called on the UI/main thread
    /// before spawning `reconcile_etw_active` so quick show->hide transitions converge cleanly).
    pub fn set_desired_etw_active(&self, active: bool) {
        if !active {
            self.clear_etw_net_rates();
        }
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.desired_etw_active = active;
    }

    /// Reconciles the helper's ETW session under `rpc_ctrl_lock` to match `desired_etw_active`.
    pub fn reconcile_etw_active(&self) {
        let _ctrl = self.rpc_ctrl_lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let (desired, current, client) = {
                let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                if !g.status.connected || g.status.version_mismatch {
                    return;
                }
                (g.desired_etw_active, g.status.etw_active, g.client.clone())
            };
            if desired == current {
                return;
            }
            let Some(client) = client else {
                return;
            };
            let req = if desired {
                HelperRpcRequest::StartEtwNet
            } else {
                HelperRpcRequest::StopEtwNet
            };
            if !desired {
                self.clear_etw_net_rates();
            }
            if client.call(req, Duration::from_millis(2500)).is_err() {
                return;
            }
            self.update_status_if_connected(&client, |st| {
                st.etw_active = desired;
            });
        }
    }

    pub fn set_etw_active(&self, active: bool) {
        self.set_desired_etw_active(active);
        self.reconcile_etw_active();
    }

    pub fn stop_etw_if_active(&self) {
        self.set_etw_active(false);
    }

    pub fn read_nvme_temps_if_connected(&self) -> Vec<NvmeTempReading> {
        let connected = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.status.connected && !g.status.version_mismatch
        };
        if !connected {
            return Vec::new();
        }
        match self.call(HelperRpcRequest::ReadNvmeTemp) {
            Ok(HelperRpcResult::NvmeTemps(list)) => list,
            _ => Vec::new(),
        }
    }

    pub fn read_tier3_cpu_temp_if_connected(&self) -> Option<(f32, String)> {
        let connected = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.status.connected && !g.status.version_mismatch
        };
        if !connected {
            return None;
        }
        match self.call_with_timeout(HelperRpcRequest::ReadTier3CpuTemp, Duration::from_millis(1200))
        {
            Ok(HelperRpcResult::Tier3CpuTemp {
                temp_c: Some(t),
                source,
            }) => Some((t, source)),
            _ => None,
        }
    }

    pub fn manage_tier3_sensor(
        &self,
        action: Tier3SensorAction,
        staged_paths: Vec<String>,
    ) -> Result<crate::sensors::Tier3SensorStatusInfo, HelperError> {
        let timeout = match action {
            Tier3SensorAction::Status => Duration::from_secs(3),
            Tier3SensorAction::Install | Tier3SensorAction::Uninstall => Duration::from_secs(60),
        };
        match self.call_with_timeout(
            HelperRpcRequest::ManageTier3Sensor {
                action,
                staged_paths,
            },
            timeout,
        )? {
            HelperRpcResult::Tier3SensorStatus {
                installed,
                active,
                reboot_required,
                module_loaded,
                detail,
            } => Ok(crate::sensors::Tier3SensorStatusInfo {
                installed,
                active,
                reboot_required,
                module_loaded,
                detail,
            }),
            other => Err(HelperError::IoError(format!(
                "Неожиданный ответ помощника для ManageTier3Sensor: {other:?}"
            ))),
        }
    }

    pub fn start_file_lock_scan(
        &self,
        scan_id: u64,
        target: LockTarget,
        timeout_ms: Option<u32>,
    ) -> Result<(), HelperError> {
        let ready = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.status.connected && !g.status.version_mismatch
        };
        if !ready {
            return Err(HelperError::HelperUnavailable(
                "Привилегированный помощник не подключён".to_string(),
            ));
        }
        match self.call_with_timeout(
            HelperRpcRequest::ScanFileLocks {
                scan_id,
                target,
                timeout_ms,
            },
            Duration::from_millis(1200),
        )? {
            HelperRpcResult::FileLockScanStarted { .. } => Ok(()),
            other => Err(HelperError::IoError(format!(
                "Неожиданный ответ помощника для ScanFileLocks: {other:?}"
            ))),
        }
    }

    pub fn cancel_file_lock_scan(&self, scan_id: u64) {
        let ready = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.status.connected && !g.status.version_mismatch
        };
        if !ready {
            return;
        }
        let _ = self.call_with_timeout(
            HelperRpcRequest::CancelFileLockScan { scan_id },
            Duration::from_millis(400),
        );
    }

    pub fn toggle_system_startup(&self, id: String, enabled: bool) -> Result<(), HelperError> {
        let ready = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.status.connected && !g.status.version_mismatch
        };
        if !ready {
            return Err(HelperError::HelperUnavailable(
                "Привилегированный помощник не подключён".to_string(),
            ));
        }
        match self.call_with_timeout(
            HelperRpcRequest::ToggleSystemStartup { id, enabled },
            Duration::from_secs(4),
        )? {
            HelperRpcResult::Ack { .. } => Ok(()),
            other => Err(HelperError::IoError(format!(
                "Неожиданный ответ помощника для ToggleSystemStartup: {other:?}"
            ))),
        }
    }

    pub fn scan_companion_tasks(
        &self,
        tool: crate::tools_config::ToolId,
    ) -> Result<Vec<CompanionTaskEntry>, HelperError> {
        let ready = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.status.connected && !g.status.version_mismatch
        };
        if !ready {
            return Err(HelperError::HelperUnavailable(
                "Привилегированный помощник не подключён".to_string(),
            ));
        }
        match self.call_with_timeout(
            HelperRpcRequest::ScanCompanionTasks { tool },
            Duration::from_secs(4),
        )? {
            HelperRpcResult::CompanionTasks(tasks) => Ok(tasks),
            other => Err(HelperError::IoError(format!(
                "Неожиданный ответ помощника для ScanCompanionTasks: {other:?}"
            ))),
        }
    }

    pub fn manage_system_startup(
        &self,
        id: String,
        action: SystemStartupManageAction,
        args: Option<String>,
    ) -> Result<(), HelperError> {
        let ready = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.status.connected && !g.status.version_mismatch
        };
        if !ready {
            return Err(HelperError::HelperUnavailable(
                "Привилегированный помощник не подключён".to_string(),
            ));
        }
        match self.call_with_timeout(
            HelperRpcRequest::ManageSystemStartup { id, action, args },
            Duration::from_secs(4),
        )? {
            HelperRpcResult::Ack { .. } => Ok(()),
            other => Err(HelperError::IoError(format!(
                "Неожиданный ответ помощника для ManageSystemStartup: {other:?}"
            ))),
        }
    }

    pub fn invoke_tray_callback(
        &self,
        hwnd: isize,
        expected_pid: u32,
        callback_msg: u32,
        uid: u32,
        version: u32,
        cursor_x: i32,
        cursor_y: i32,
        action: crate::tray_spy::TrayClickAction,
    ) -> Result<(), HelperError> {
        match self.call_with_timeout(
            HelperRpcRequest::InvokeTrayCallback {
                hwnd,
                expected_pid,
                callback_msg,
                uid,
                version,
                cursor_x,
                cursor_y,
                action,
            },
            Duration::from_millis(1200),
        )? {
            HelperRpcResult::Ack { .. } => Ok(()),
            other => Err(HelperError::IoError(format!(
                "Неожиданный ответ помощника для InvokeTrayCallback: {other:?}"
            ))),
        }
    }

    /// Arms `TraySpy`'s synthetic `TaskbarCreated` guard and asks the High-IL Elevated Helper to
    /// broadcast `TaskbarCreated` so elevated tray apps (e.g. `v2rayN` TUN, admin tools) re-register
    /// their live icons with PrismBar's `TraySpy`.
    pub fn broadcast_taskbar_created(&self) -> Result<(), HelperError> {
        let ready = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.status.connected && !g.status.version_mismatch
        };
        if !ready {
            return Err(HelperError::HelperUnavailable(
                "Привилегированный помощник не подключён".to_string(),
            ));
        }
        if !crate::tray_spy::arm_own_taskbar_created_guard() {
            return Ok(());
        }
        match self.call_with_timeout(
            HelperRpcRequest::BroadcastTaskbarCreated,
            Duration::from_millis(1500),
        )? {
            HelperRpcResult::Ack { .. } => Ok(()),
            other => Err(HelperError::IoError(format!(
                "Неожиданный ответ помощника для BroadcastTaskbarCreated: {other:?}"
            ))),
        }
    }

    pub fn focus_window(&self, hwnd: isize) -> Result<(), HelperError> {
        if hwnd == 0 {
            return Err(HelperError::InvalidRequest("hwnd is 0".to_string()));
        }
        let ready = {
            let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.status.connected && !g.status.version_mismatch
        };
        if !ready {
            return Err(HelperError::HelperUnavailable(
                "Привилегированный помощник не подключён".to_string(),
            ));
        }
        match self.call_with_timeout(
            HelperRpcRequest::FocusWindow { hwnd },
            Duration::from_millis(800),
        )? {
            HelperRpcResult::Ack { .. } => Ok(()),
            other => Err(HelperError::IoError(format!(
                "Неожиданный ответ помощника для FocusWindow: {other:?}"
            ))),
        }
    }

    /// Stops elevated relay & closes client pipe cleanly on PrismBar exit or `Ctrl+Alt+Shift+Esc`.
    pub fn detach_and_stop_relay(&self) {
        self.clear_etw_net_rates();
        let client = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.stopped = true;
            g.desired_hotkey_mask = 0;
            g.desired_alttab_active = false;
            g.desired_snap_mode = 0;
            g.desired_screenshot_hotkey = 0;
            g.desired_screenshot_session_active = false;
            g.desired_etw_active = false;
            g.client.take()
        };
        self.wake.notify_all();
        if let Some(client) = client {
            let _ = client.call(
                HelperRpcRequest::SetElevatedHookRelay {
                    hotkey_mask: 0,
                    alttab_session_active: false,
                    snap_mode: 0,
                    screenshot_hotkey: 0,
                    screenshot_session_active: false,
                    screenshot_skip_fullscreen: true,
                },
                Duration::from_millis(250),
            );
            let _ = client.call(HelperRpcRequest::StopEtwNet, Duration::from_millis(250));
            client.close();
        }
    }

    /// Temporarily detaches and closes `HelperRuntime`'s pipe client WITHOUT sending `Shutdown`
    /// so an elevated `--register-helper` / `--unregister-helper` child can connect to the
    /// single-instance pipe cleanly while keeping the existing helper alive if UAC is cancelled.
    fn detach_client_without_shutdown(&self) -> bool {
        let client = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let taken = g.client.take();
            if taken.is_some() {
                g.detaching = true;
            }
            taken
        };
        if let Some(c) = client {
            c.close();
            drop(c);
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.detaching = false;
            true
        } else {
            false
        }
    }

    /// Gracefully shuts down the running Elevated Helper process and waits up to `timeout`
    /// (`updater.rs` `before_install()` <= 2 s contract, `AD-11` §1).
    pub fn shutdown_helper_and_wait(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let client = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.stopped = true;
            g.desired_etw_active = false;
            g.client.take()
        };
        self.wake.notify_all();
        if let Some(client) = client {
            let call_timeout = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(800));
            let helper_pid = match client.call(HelperRpcRequest::Shutdown, call_timeout) {
                Ok(HelperRpcResult::Ack { helper_pid }) => helper_pid,
                _ => None,
            };
            client.close();
            drop(client);
            if let Ok(sid) = current_user_sid_string() {
                if let Ok(pipe_name) = build_pipe_name(&sid) {
                    return wait_for_helper_exit(
                        &pipe_name,
                        helper_pid,
                        deadline.saturating_duration_since(Instant::now()),
                    );
                }
            }
            return true;
        }
        shutdown_helper_and_wait(deadline.saturating_duration_since(Instant::now()))
    }

    /// Sends `Shutdown` over the currently held pipe client (without stopping `HelperRuntime`),
    /// avoiding `ERROR_PIPE_BUSY` on the single-instance pipe when replacing or unregistering the helper.
    fn shutdown_active_client_and_wait(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let client = {
            let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            g.client.take()
        };
        if let Some(client) = client {
            let call_timeout = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(800));
            let helper_pid = match client.call(HelperRpcRequest::Shutdown, call_timeout) {
                Ok(HelperRpcResult::Ack { helper_pid }) => helper_pid,
                _ => None,
            };
            client.close();
            drop(client);
            if let Ok(sid) = current_user_sid_string() {
                if let Ok(pipe_name) = build_pipe_name(&sid) {
                    return wait_for_helper_exit(
                        &pipe_name,
                        helper_pid,
                        deadline.saturating_duration_since(Instant::now()),
                    );
                }
            }
            return true;
        }
        shutdown_helper_and_wait(deadline.saturating_duration_since(Instant::now()))
    }

    /// Triggers 1-time UAC registration of `\PrismBar\ElevatedHelper` and reconnects cleanly.
    pub fn register_via_uac(self: &Arc<Self>) -> Result<HelperStatusSnapshot, String> {
        let _conn_guard = self.connect_lock.lock().unwrap_or_else(|e| e.into_inner());
        let had_client = self.detach_client_without_shutdown();
        if let Err(e) = launch_self_elevated("--register-helper", true) {
            if had_client {
                let _ = self.try_connect_with_task_flag_locked(true);
            }
            return Err(e.to_russian_message());
        }
        // Wait briefly for the newly started scheduled task helper pipe to accept connections
        let deadline = Instant::now() + Duration::from_millis(4500);
        while Instant::now() < deadline {
            let st = self.try_connect_with_task_flag_locked(true);
            if st.connected {
                self.wake_reconnect();
                return Ok(st);
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        let st = self.try_connect_with_task_flag_locked(true);
        self.wake_reconnect();
        Ok(st)
    }

    /// Launches ephemeral `--elevated-helper --once --parent-pid <ui_pid>` without creating a scheduled task.
    pub fn run_once_via_uac(self: &Arc<Self>) -> Result<HelperStatusSnapshot, String> {
        let _conn_guard = self.connect_lock.lock().unwrap_or_else(|e| e.into_inner());
        let had_client = self.detach_client_without_shutdown();
        let ui_pid = unsafe { GetCurrentProcessId() };
        let args = format!("--elevated-helper --once --parent-pid {ui_pid}");
        if let Err(e) = launch_self_elevated(&args, false) {
            if had_client {
                let _ = self.try_connect_with_task_flag_locked(true);
            }
            return Err(e.to_russian_message());
        }
        let deadline = Instant::now() + Duration::from_millis(3000);
        while Instant::now() < deadline {
            let st = self.try_connect_with_task_flag_locked(true);
            if st.connected {
                return Ok(st);
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        Ok(self.try_connect_with_task_flag_locked(true))
    }

    /// Unregisters `\PrismBar\ElevatedHelper` via UAC and disconnects cleanly.
    pub fn unregister_via_uac(self: &Arc<Self>) -> Result<HelperStatusSnapshot, String> {
        let _conn_guard = self.connect_lock.lock().unwrap_or_else(|e| e.into_inner());
        // Detach our pipe handle (without Shutdown) so --unregister-helper can gracefully
        // shut down the running scheduled helper without ERROR_PIPE_BUSY, while preserving
        // any active session if the user cancels UAC.
        let had_client = self.detach_client_without_shutdown();
        if let Err(e) = launch_self_elevated("--unregister-helper", true) {
            if had_client {
                let _ = self.try_connect_with_task_flag_locked(true);
            }
            return Err(e.to_russian_message());
        }
        // Clean up any remaining ephemeral --once helper if still running
        let _ = self.shutdown_active_client_and_wait(Duration::from_secs(1));
        let next = HelperStatusSnapshot::disconnected_with_task_state(
            self.app_version.clone(),
            query_helper_task_state(),
        );
        self.wake_reconnect();
        Ok(self.emit_status_if_changed(next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(list: &[&str]) -> Vec<String> {
        list.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn parses_helper_cli_subcommands_and_rejects_invalid_combinations() {
        assert_eq!(
            parse_helper_cli_args(&s(&["prismbar.exe"])),
            HelperCli::NotHelper
        );
        assert_eq!(
            parse_helper_cli_args(&s(&["prismbar.exe", "--no-hide-native"])),
            HelperCli::NotHelper
        );
        assert_eq!(
            parse_helper_cli_args(&s(&["prismbar.exe", "--register-helper"])),
            HelperCli::Register
        );
        assert_eq!(
            parse_helper_cli_args(&s(&["prismbar.exe", "--unregister-helper"])),
            HelperCli::Unregister
        );
        assert_eq!(
            parse_helper_cli_args(&s(&["prismbar.exe", "--elevated-helper"])),
            HelperCli::Serve {
                once: false,
                parent_pid: None
            }
        );
        assert_eq!(
            parse_helper_cli_args(&s(&[
                "prismbar.exe",
                "--elevated-helper",
                "--once",
                "--parent-pid",
                "4242"
            ])),
            HelperCli::Serve {
                once: true,
                parent_pid: Some(4242)
            }
        );
        assert_eq!(
            parse_helper_cli_args(&s(&[
                "prismbar.exe",
                "--elevated-helper",
                "--once",
                "--parent-pid=9001"
            ])),
            HelperCli::Serve {
                once: true,
                parent_pid: Some(9001)
            }
        );

        // Invalid combinations
        assert!(matches!(
            parse_helper_cli_args(&s(&["prismbar.exe", "--elevated-helper", "--once"])),
            HelperCli::Invalid(_)
        ));
        assert!(matches!(
            parse_helper_cli_args(&s(&[
                "prismbar.exe",
                "--elevated-helper",
                "--once",
                "--parent-pid",
                "0"
            ])),
            HelperCli::Invalid(_)
        ));
        assert!(matches!(
            parse_helper_cli_args(&s(&[
                "prismbar.exe",
                "--elevated-helper",
                "--once",
                "--parent-pid",
                "abc"
            ])),
            HelperCli::Invalid(_)
        ));
        assert!(matches!(
            parse_helper_cli_args(&s(&[
                "prismbar.exe",
                "--register-helper",
                "--elevated-helper"
            ])),
            HelperCli::Invalid(_)
        ));
        assert!(matches!(
            parse_helper_cli_args(&s(&["prismbar.exe", "--once", "--parent-pid", "123"])),
            HelperCli::Invalid(_)
        ));
    }

    #[test]
    fn builds_valid_sddl_pipe_name_and_verifies_client_identity() {
        let sid = "S-1-5-21-3623811015-3361044348-30300820-1001";
        assert_eq!(
            build_pipe_name(sid).unwrap(),
            r"\\.\pipe\ObsidianShell_ElevatedHelper_S-1-5-21-3623811015-3361044348-30300820-1001"
        );
        assert_eq!(
            build_helper_mutex_name(sid).unwrap(),
            r"Local\ObsidianShell_ElevatedHelper_S-1-5-21-3623811015-3361044348-30300820-1001"
        );
        let sddl = build_pipe_sddl(sid).unwrap();
        assert_eq!(
            sddl,
            "D:(A;;GA;;;SY)(A;;GA;;;S-1-5-21-3623811015-3361044348-30300820-1001)S:(ML;;NW;;;ME)"
        );
        // Real Win32 SDDL parser accepts the generated descriptor
        let _sd = build_security_descriptor_from_sddl(&sddl).expect("valid Win32 SDDL");

        // Reject malformed / injection SIDs
        assert!(build_pipe_sddl("WD").is_err());
        assert!(build_pipe_sddl("S-1-5-21-1)(A;;GA;;;WD").is_err());

        // Identity check: matching SID + canonical exe path (case-insensitive, Unicode Cyrillic & \\?\ tolerant) passes
        assert!(verify_client_identity_values(
            sid,
            sid,
            r"\\?\C:\Program Files\PrismBar\prismbar.exe",
            r"c:\program files\prismbar\PrismBar.exe"
        )
        .is_ok());
        assert!(verify_client_identity_values(
            sid,
            sid,
            r"\\?\C:\Users\Алексей\AppData\Local\PrismBar\prismbar.exe",
            r"c:\users\АЛЕКСЕЙ\appdata\local\prismbar\PrismBar.exe"
        )
        .is_ok());

        // Mismatched SID rejected
        assert!(matches!(
            verify_client_identity_values(
                "S-1-5-21-999-999-999-1002",
                sid,
                r"C:\Program Files\PrismBar\prismbar.exe",
                r"C:\Program Files\PrismBar\prismbar.exe"
            ),
            Err(HelperError::AccessDenied(_))
        ));

        // Different executable rejected
        assert!(matches!(
            verify_client_identity_values(
                sid,
                sid,
                r"C:\Temp\evil.exe",
                r"C:\Program Files\PrismBar\prismbar.exe"
            ),
            Err(HelperError::AccessDenied(_))
        ));
    }

    #[test]
    fn closed_rpc_allow_list_rejects_unknown_methods_realtime_priority_and_oversized_frames() {
        // Unknown method rejected at deserialization
        let bad_method = br#"{"frame":"request","id":1,"req":{"method":"exec_shell","params":{"cmd":"calc.exe"}}}"#;
        assert!(matches!(
            decode_wire_frame(bad_method),
            Err(HelperError::InvalidRequest(_))
        ));

        // Realtime priority strictly forbidden
        let bad_prio = br#"{"frame":"request","id":2,"req":{"method":"set_priority","params":{"pid":1234,"priority":"realtime"}}}"#;
        assert!(matches!(
            decode_wire_frame(bad_prio),
            Err(HelperError::InvalidRequest(_))
        ));

        // All 5 safe priorities round-trip cleanly
        for prio in ["idle", "below_normal", "normal", "above_normal", "high"] {
            let raw = format!(
                r#"{{"frame":"request","id":3,"req":{{"method":"set_priority","params":{{"pid":1234,"priority":"{prio}"}}}}}}"#
            );
            assert!(decode_wire_frame(raw.as_bytes()).is_ok(), "priority {prio} should parse");
        }

        // Oversized > 4 MiB payload rejected
        let huge = vec![b' '; MAX_RPC_FRAME_BYTES + 1];
        assert!(matches!(
            decode_wire_frame(&huge),
            Err(HelperError::InvalidRequest(_))
        ));
    }

    #[test]
    fn self_pid_guard_and_version_mismatch_restricted_mode_enforce_ad11() {
        let mut session = HelperSessionState::new(5000, "3.3.2", false);

        // Before handshake, KillPid is rejected while Ping is allowed
        assert!(session.check_request_policy(&HelperRpcRequest::Ping).is_ok());
        assert!(matches!(
            session.check_request_policy(&HelperRpcRequest::KillPid {
                pid: 1234,
                expected_create_time: 0
            }),
            Err(HelperError::AccessDenied(_))
        ));

        // Version mismatch enters restricted mode: allows Ping, Shutdown, ManageTier3Sensor(Status) only
        let mismatch = session.apply_handshake(1, "3.4.0".to_string(), 6000, 7000);
        assert!(matches!(
            mismatch,
            HelperRpcResponse::Err {
                error: HelperError::VersionMismatch { .. }
            }
        ));
        assert!(session.check_request_policy(&HelperRpcRequest::Ping).is_ok());
        assert!(session
            .check_request_policy(&HelperRpcRequest::Shutdown)
            .is_ok());
        assert!(session
            .check_request_policy(&HelperRpcRequest::ManageTier3Sensor {
                action: Tier3SensorAction::Status,
                staged_paths: vec![],
            })
            .is_ok());
        assert!(matches!(
            session.check_request_policy(&HelperRpcRequest::KillPid {
                pid: 1234,
                expected_create_time: 0
            }),
            Err(HelperError::VersionMismatch { .. })
        ));
        assert!(matches!(
            session.check_request_policy(&HelperRpcRequest::StartEtwNet),
            Err(HelperError::VersionMismatch { .. })
        ));
        assert!(matches!(
            session.check_request_policy(&HelperRpcRequest::SetElevatedHookRelay {
                hotkey_mask: HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC,
                alttab_session_active: false,
                snap_mode: 0,
                screenshot_hotkey: 0,
                screenshot_session_active: false,
                screenshot_skip_fullscreen: true,
            }),
            Err(HelperError::VersionMismatch { .. })
        ));

        // Valid handshake unlocks ready mode & enforces Self-PID / UI-PID / Watchdog-PID protection
        let ok = session.apply_handshake(1, "3.3.2".to_string(), 6000, 7000);
        assert!(matches!(
            ok,
            HelperRpcResponse::Ok {
                result: HelperRpcResult::HandshakeAck { .. }
            }
        ));
        for protected_pid in [0u32, 4, 5000, 6000, 7000] {
            assert!(
                matches!(
                    session.check_request_policy(&HelperRpcRequest::KillPid {
                        pid: protected_pid,
                        expected_create_time: 0
                    }),
                    Err(HelperError::SelfProtected(_))
                ),
                "PID {protected_pid} must be protected"
            );
            assert!(matches!(
                session.check_request_policy(&HelperRpcRequest::KillTree { pid: protected_pid }),
                Err(HelperError::SelfProtected(_))
            ));
            assert!(matches!(
                session.check_request_policy(&HelperRpcRequest::SuspendResume {
                    pid: protected_pid,
                    suspend: true
                }),
                Err(HelperError::SelfProtected(_))
            ));
        }
        assert!(session
            .check_request_policy(&HelperRpcRequest::KillPid {
                pid: 9999,
                expected_create_time: 0
            })
            .is_ok());
        // H4: verify create-time anti-PID-reuse check
        assert!(verify_process_create_time_match(0, 12345, 9999).is_ok());
        assert!(verify_process_create_time_match(12345, 12345, 9999).is_ok());
        assert!(matches!(
            verify_process_create_time_match(12345, 99999, 9999),
            Err(HelperError::InvalidRequest(_))
        ));
    }

    #[test]
    fn create_manual_event_produces_true_manual_reset_events() {
        let ev_sig = create_manual_event(true).expect("signaled manual event");
        unsafe {
            // A true manual-reset event remains signaled across repeated waits until ResetEvent.
            assert_eq!(WaitForSingleObject(ev_sig.raw(), 0), WAIT_OBJECT_0);
            assert_eq!(WaitForSingleObject(ev_sig.raw(), 0), WAIT_OBJECT_0);
            let _ = ResetEvent(ev_sig.raw());
            assert_ne!(WaitForSingleObject(ev_sig.raw(), 0), WAIT_OBJECT_0);
        }
        let ev_unsig = create_manual_event(false).expect("unsignaled manual event");
        unsafe {
            assert_ne!(WaitForSingleObject(ev_unsig.raw(), 0), WAIT_OBJECT_0);
            let _ = SetEvent(ev_unsig.raw());
            assert_eq!(WaitForSingleObject(ev_unsig.raw(), 0), WAIT_OBJECT_0);
            assert_eq!(WaitForSingleObject(ev_unsig.raw(), 0), WAIT_OBJECT_0);
        }
    }

    #[test]
    fn helper_ll_key_evaluator_mirrors_win_shell_hook_safety_invariants() {
        let mask = HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC | HOTKEY_MASK_ALTTAB;
        let mut alttab = false;
        let mut cse_held = false;

        // 1. Medium-IL foreground -> never intercepts Ctrl+Shift+Esc
        assert_eq!(
            evaluate_helper_ll_key_event(
                &HelperLlKeyEventInput {
                    msg: WM_KEYDOWN,
                    vk: VK_ESCAPE.0,
                    flags: 0,
                    dw_extra_info: 0,
                    fg_elevated: false,
                    relay_mask: mask,
                    ctrl_down: true,
                    shift_down: true,
                    alt_down: false,
                },
                &mut alttab,
                &mut cse_held,
            ),
            HelperHookDecision::default()
        );
        assert!(!cse_held);

        // 2. Elevated foreground + Ctrl+Shift+Esc -> relays once, suppresses repeat, swallows matching Esc UP
        let d1 = evaluate_helper_ll_key_event(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_ESCAPE.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: mask,
                ctrl_down: true,
                shift_down: true,
                alt_down: false,
            },
            &mut alttab,
            &mut cse_held,
        );
        assert!(d1.swallow);
        assert_eq!(d1.action, Some(HelperRelayAction::ToggleTaskManager));
        assert!(cse_held);

        // Auto-repeat while held swallows without re-emitting ToggleTaskManager
        let d_rep = evaluate_helper_ll_key_event(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_ESCAPE.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: mask,
                ctrl_down: true,
                shift_down: true,
                alt_down: false,
            },
            &mut alttab,
            &mut cse_held,
        );
        assert!(d_rep.swallow);
        assert_eq!(d_rep.action, None);
        assert!(cse_held);

        // Matching VK_ESCAPE key-up is swallowed cleanly and clears held latch
        let d_up = evaluate_helper_ll_key_event(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_ESCAPE.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: mask,
                ctrl_down: true,
                shift_down: true,
                alt_down: false,
            },
            &mut alttab,
            &mut cse_held,
        );
        assert!(d_up.swallow);
        assert_eq!(d_up.action, None);
        assert!(!cse_held);

        // 3. Emergency Ctrl+Alt+Shift+Esc is NEVER swallowed — even while alttab_session_active == true
        alttab = true;
        cse_held = true;
        let d_emerg = evaluate_helper_ll_key_event(
            &HelperLlKeyEventInput {
                msg: WM_SYSKEYDOWN,
                vk: VK_ESCAPE.0,
                flags: LLKHF_ALTDOWN_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: mask,
                ctrl_down: true,
                shift_down: true,
                alt_down: true,
            },
            &mut alttab,
            &mut cse_held,
        );
        assert_eq!(d_emerg, HelperHookDecision::default());
        assert!(!alttab);
        assert!(!cse_held);

        // 4. Elevated Alt+Tab initiation -> arrows -> Alt UP commit with atomic [0xE8, 0xE8 UP, Alt UP]
        let d_at = evaluate_helper_ll_key_event(
            &HelperLlKeyEventInput {
                msg: WM_SYSKEYDOWN,
                vk: VK_TAB.0,
                flags: LLKHF_ALTDOWN_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: true,
            },
            &mut alttab,
            &mut cse_held,
        );
        assert!(d_at.swallow);
        assert!(d_at.suppress_alt_mask);
        assert_eq!(d_at.action, Some(HelperRelayAction::AltTabStep { reverse: false }));
        assert!(alttab);

        let d_nav = evaluate_helper_ll_key_event(
            &HelperLlKeyEventInput {
                msg: WM_SYSKEYDOWN,
                vk: VK_RIGHT.0,
                flags: LLKHF_ALTDOWN_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: true,
            },
            &mut alttab,
            &mut cse_held,
        );
        assert!(d_nav.swallow);
        assert_eq!(
            d_nav.action,
            Some(HelperRelayAction::AltTabNavigate {
                direction: AltTabDirection::Right
            })
        );

        let d_commit = evaluate_helper_ll_key_event(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LMENU.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut alttab,
            &mut cse_held,
        );
        assert!(d_commit.swallow);
        assert_eq!(d_commit.action, Some(HelperRelayAction::AltTabCommit));
        assert_eq!(d_commit.masked_keyup_vk, Some(VK_LMENU.0));
        assert!(!alttab);
        let batch = build_masked_keyup_inputs(VK_LMENU.0, false);
        assert_eq!(batch.len(), 3);
        unsafe {
            assert_eq!(batch[0].Anonymous.ki.wVk.0, VK_DUMMY_MASK);
            assert_eq!(batch[1].Anonymous.ki.wVk.0, VK_DUMMY_MASK);
            assert_eq!(batch[2].Anonymous.ki.wVk.0, VK_LMENU.0);
        }

        // 5. Safety valve: !alt_down while alttab_session_active == true (e.g. UAC ate Alt UP)
        // auto-cancels session without swallowing the user's key
        alttab = true;
        let d_valve = evaluate_helper_ll_key_event(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: 0x41,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut alttab,
            &mut cse_held,
        );
        assert!(!d_valve.swallow);
        assert_eq!(d_valve.action, Some(HelperRelayAction::AltTabCancel));
        assert!(!alttab);

        // 6. Active Alt+Tab Esc cancel sets suppress_alt_mask and clears session
        alttab = true;
        let d_cancel = evaluate_helper_ll_key_event(
            &HelperLlKeyEventInput {
                msg: WM_SYSKEYDOWN,
                vk: VK_ESCAPE.0,
                flags: LLKHF_ALTDOWN_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: true,
            },
            &mut alttab,
            &mut cse_held,
        );
        assert!(d_cancel.swallow);
        assert!(d_cancel.suppress_alt_mask);
        assert_eq!(d_cancel.action, Some(HelperRelayAction::AltTabCancel));
        assert!(!alttab);

        // 7. disable_relay() clears mask, alttab, ctrl_shift_esc_held, and latched modifier state
        {
            let _tools_guard = crate::elevated_snap::HELPER_RELAY_TOOLS_TEST_LOCK
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            HELPER_RELAY_MASK.store(mask, Ordering::Release);
            HELPER_RELAY_ALTTAB_ACTIVE.store(true, Ordering::Release);
            HELPER_CTRL_SHIFT_ESC_HELD.store(true, Ordering::Release);
            HELPER_LATCHED_MODS.store(0, Ordering::Release);
            ElevatedRelayHooks::disable_relay();
            assert_eq!(HELPER_RELAY_MASK.load(Ordering::Acquire), 0);
            assert!(!HELPER_RELAY_ALTTAB_ACTIVE.load(Ordering::Acquire));
            assert!(!HELPER_CTRL_SHIFT_ESC_HELD.load(Ordering::Acquire));
            assert_eq!(HELPER_LATCHED_MODS.load(Ordering::Acquire), 0);
        }
        // Verify modifier release batch includes Alt/Ctrl/Shift cleanly
        let rel = build_modifier_release_inputs(LATCHED_MOD_LALT | LATCHED_MOD_LCTRL | LATCHED_MOD_LSHIFT);
        assert_eq!(rel.len(), 3);

        // 8. Helper stateful evaluator handles elevated lone Win tap (`ToggleStart`),
        //    hook-tracked Ctrl+Shift+Esc despite GetAsyncKeyState lag, Win+D forwarding,
        //    and elevated volume suppression (`OsdVolumeStep`).
        let full_mask = HOTKEY_MASK_START_WIN
            | HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC
            | HOTKEY_MASK_ALTTAB
            | HOTKEY_MASK_OSD_SWALLOW_VOLUME;
        let mut hstate = HelperHookKeyState::new();
        let lwin_down = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );
        assert!(lwin_down.swallow);
        assert!(hstate.is_any_win_down());
        let lwin_up = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );
        assert!(lwin_up.swallow);
        assert_eq!(lwin_up.action, Some(HelperRelayAction::ToggleStart));
        assert!(!hstate.is_any_win_down());

        // Win+D over elevated window forwards `[VK_LWIN, 'D']` cleanly
        let _ = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );
        let win_d = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: b'D' as u16,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );
        assert!(win_d.swallow);
        assert_eq!(win_d.forward_win_chord_vk, Some(VK_LWIN.0));
        let _ = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );

        // Hook-tracked Ctrl+Shift+Esc with GetAsyncKeyState returning false (`ctrl_down/shift_down = false`)
        let _ = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LCONTROL.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );
        let _ = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LSHIFT.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );
        let cse = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_ESCAPE.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );
        assert!(cse.swallow);
        assert_eq!(cse.action, Some(HelperRelayAction::ToggleTaskManager));
        let _ = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LSHIFT.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );
        assert!(!hstate.ctrl_shift_esc_held);

        // Elevated volume key suppression relays OsdVolumeStep(+2 / 0) and swallows Down/Up
        let vol_up = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_VOLUME_UP.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );
        assert!(vol_up.swallow);
        assert_eq!(vol_up.action, Some(HelperRelayAction::OsdVolumeStep { delta: 2 }));
        let vol_mute = evaluate_helper_ll_key_event_stateful(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_VOLUME_MUTE.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut hstate,
        );
        assert!(vol_mute.swallow);
        assert_eq!(vol_mute.action, Some(HelperRelayAction::OsdVolumeStep { delta: 0 }));
    }

    #[test]
    fn wait_for_helper_exit_cross_il_pipe_poll_handles_absent_and_still_alive_pipes() {
        let nonexistent = format!(
            r"\\.\pipe\ObsidianShell_ElevatedHelper_Absent_{}",
            std::process::id()
        );
        assert!(wait_for_helper_exit(
            &nonexistent,
            None,
            Duration::from_millis(100)
        ));

        // Create a real open pipe and confirm wait_for_helper_exit returns false past timeout when still alive
        let sid = current_user_sid_string().expect("current user SID");
        let sddl = build_pipe_sddl(&sid).expect("sddl");
        let sd_mem = build_security_descriptor_from_sddl(&sddl).expect("sd");
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd_mem.0,
            bInheritHandle: BOOL(0),
        };
        let alive_pipe = format!(
            r"\\.\pipe\ObsidianShell_ElevatedHelper_WaitAlive_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let pipe_w = wide(&alive_pipe);
        let pipe_h = unsafe {
            CreateNamedPipeW(
                PCWSTR(pipe_w.as_ptr()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                NAMED_PIPE_MODE(
                    PIPE_TYPE_MESSAGE.0
                        | PIPE_READMODE_MESSAGE.0
                        | PIPE_WAIT.0
                        | PIPE_REJECT_REMOTE_CLIENTS.0,
                ),
                1,
                PIPE_BUFFER_BYTES,
                PIPE_BUFFER_BYTES,
                0,
                Some(&sa),
            )
        };
        let pipe_guard = OwnedHandle::from_raw(pipe_h).expect("valid pipe");
        // Pipe stays open -> wait_for_helper_exit(None) must return false at deadline
        assert!(!wait_for_helper_exit(
            &alive_pipe,
            None,
            Duration::from_millis(80)
        ));
        drop(pipe_guard);
        // Once pipe closes -> wait_for_helper_exit returns true immediately
        assert!(wait_for_helper_exit(
            &alive_pipe,
            None,
            Duration::from_millis(200)
        ));
    }

    #[test]
    fn real_overlapped_duplex_named_pipe_round_trip_self_pid_disconnect_cleanup_and_shutdown() {
        let _tools_guard = crate::elevated_snap::HELPER_RELAY_TOOLS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let sid = current_user_sid_string().expect("current user SID");
        let exe = current_module_exe_path().expect("current exe path");
        let unique_pipe = format!(
            r"\\.\pipe\ObsidianShell_ElevatedHelper_Test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );

        let shutdown = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel();
        let disc_obs: Arc<Mutex<Option<(bool, usize, u32)>>> = Arc::new(Mutex::new(None));

        let cfg = ServerConfig {
            pipe_name: unique_pipe.clone(),
            expected_sid: sid,
            helper_exe: exe,
            helper_version: "3.3.2".to_string(),
            ephemeral: true,
            parent_pid: None,
            install_hooks: false,
        };
        let shut_srv = Arc::clone(&shutdown);
        let obs_srv = Arc::clone(&disc_obs);
        let srv_thread = std::thread::spawn(move || {
            run_pipe_server_loop(cfg, shut_srv, Some(ready_tx), Some(obs_srv))
        });

        ready_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("server ready signal")
            .expect("pipe server started cleanly");

        // 1. Connect client, activate ETW + lock scan + hook relay, then abruptly close (broken pipe)
        {
            let client = HelperPipeClient::connect(&unique_pipe, None, None)
                .expect("client connect #1");
            let hs = client
                .call(
                    HelperRpcRequest::Handshake {
                        protocol_version: 1,
                        app_version: "3.3.2".to_string(),
                        ui_pid: std::process::id(),
                        watchdog_pid: 424242,
                    },
                    Duration::from_secs(2),
                )
                .expect("handshake ok");
            assert!(matches!(hs, HelperRpcResult::HandshakeAck { ephemeral: true, .. }));

            // Self-PID protection over real pipe
            let self_kill = client.call(
                HelperRpcRequest::KillPid {
                    pid: std::process::id(),
                    expected_create_time: 0,
                },
                Duration::from_secs(2),
            );
            assert!(matches!(self_kill, Err(HelperError::SelfProtected(_))));

            let wd_kill = client.call(
                HelperRpcRequest::KillPid {
                    pid: 424242,
                    expected_create_time: 0,
                },
                Duration::from_secs(2),
            );
            assert!(matches!(wd_kill, Err(HelperError::SelfProtected(_))));

            // Turn on ETW (succeeds when elevated, returns AccessDenied when non-admin),
            // lock scan, and relay then drop connection without stopping them
            let etw_res = client.call(HelperRpcRequest::StartEtwNet, Duration::from_secs(2));
            assert!(
                etw_res.is_ok() || matches!(etw_res, Err(HelperError::AccessDenied(_))),
                "StartEtwNet must return Ok (elevated) or AccessDenied (non-admin), got {etw_res:?}"
            );
            assert!(client
                .call(
                    HelperRpcRequest::ScanFileLocks {
                        scan_id: 77,
                        target: LockTarget::Port(3000),
                        timeout_ms: Some(1000),
                    },
                    Duration::from_secs(2),
                )
                .is_ok());
            assert!(client
                .call(
                    HelperRpcRequest::SetElevatedHookRelay {
                        hotkey_mask: HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC,
                        alttab_session_active: false,
                        snap_mode: 0,
                        screenshot_hotkey: 0,
                        screenshot_session_active: false,
                        screenshot_skip_fullscreen: true,
                    },
                    Duration::from_secs(2),
                )
                .is_ok());
        }

        // Wait for server disconnect cleanup to observe zeroed ETW / lock scans / relay mask
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if disc_obs.lock().unwrap().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            *disc_obs.lock().unwrap(),
            Some((false, 0, 0)),
            "ERROR_BROKEN_PIPE must immediately clear ETW, active lock scans, and relay mask"
        );

        // 2. Reconnect with version mismatch -> restricted mode -> Ping & Shutdown succeed
        let client2 =
            HelperPipeClient::connect(&unique_pipe, None, None).expect("client connect #2");
        let mm = client2.call(
            HelperRpcRequest::Handshake {
                protocol_version: 1,
                app_version: "9.9.9".to_string(),
                ui_pid: 1111,
                watchdog_pid: 2222,
            },
            Duration::from_secs(2),
        );
        assert!(matches!(mm, Err(HelperError::VersionMismatch { .. })));

        assert!(matches!(
            client2.call(HelperRpcRequest::Ping, Duration::from_secs(2)),
            Ok(HelperRpcResult::Pong { .. })
        ));
        assert!(matches!(
            client2.call(
                HelperRpcRequest::ManageTier3Sensor {
                    action: Tier3SensorAction::Status,
                    staged_paths: vec![],
                },
                Duration::from_secs(2),
            ),
            Ok(HelperRpcResult::Tier3SensorStatus { .. })
        ));
        assert!(matches!(
            client2.call(HelperRpcRequest::StartEtwNet, Duration::from_secs(2)),
            Err(HelperError::VersionMismatch { .. })
        ));

        // Graceful Shutdown terminates server loop cleanly
        assert!(matches!(
            client2.call(HelperRpcRequest::Shutdown, Duration::from_secs(2)),
            Ok(HelperRpcResult::Ack { helper_pid: Some(_) })
        ));
        drop(client2);

        let srv_res = srv_thread.join().expect("server thread joined");
        assert!(srv_res.is_ok());
    }

    #[test]
    fn reconnect_worker_decision_parks_idle_when_uninstalled_or_connected_and_backs_off_when_registered()
    {
        assert_eq!(
            compute_reconnect_wait_decision(true, false, true, PIPE_CONNECT_RETRY_MS),
            ReconnectWaitDecision::Stop
        );
        assert_eq!(
            compute_reconnect_wait_decision(false, true, true, PIPE_CONNECT_RETRY_MS),
            ReconnectWaitDecision::ParkIndefinitely
        );
        // Critical <0.5% idle CPU invariant: zero background polling when helper is not installed
        assert_eq!(
            compute_reconnect_wait_decision(false, false, false, PIPE_CONNECT_RETRY_MS),
            ReconnectWaitDecision::ParkIndefinitely
        );
        // Bounded exponential backoff when helper task IS registered but pipe is disconnected
        assert_eq!(
            compute_reconnect_wait_decision(false, false, true, PIPE_CONNECT_RETRY_MS),
            ReconnectWaitDecision::RetryAfterMs {
                wait_ms: 1200,
                next_backoff_ms: 2400
            }
        );
        assert_eq!(
            compute_reconnect_wait_decision(false, false, true, 20_000),
            ReconnectWaitDecision::RetryAfterMs {
                wait_ms: 20_000,
                next_backoff_ms: PIPE_CONNECT_MAX_BACKOFF_MS
            }
        );
    }

    #[test]
    fn etw_network_parser_extracts_tcp_udp_pid_bytes_and_rejects_noise() {
        let mut payload = [0u8; 16];
        payload[0..4].copy_from_slice(&4242u32.to_le_bytes());
        payload[4..8].copy_from_slice(&1500u32.to_le_bytes());

        // TCP IPv4 Send (10), Recv (11), IPv6 Send (26), UDP Recv IPv6 (27)
        assert_eq!(
            parse_etw_network_event(&TCPIP_PROVIDER_GUID, 10, 999, &payload),
            Some((4242, 1500))
        );
        assert_eq!(
            parse_etw_network_event(&TCPIP_PROVIDER_GUID, 26, 999, &payload),
            Some((4242, 1500))
        );
        assert_eq!(
            parse_etw_network_event(&UDPIP_PROVIDER_GUID, 27, 999, &payload),
            Some((4242, 1500))
        );

        // Fallback to header PID when payload PID is 0
        payload[0..4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            parse_etw_network_event(&TCPIP_PROVIDER_GUID, 11, 8888, &payload),
            Some((8888, 1500))
        );

        // Non-transfer opcode or unrelated provider rejected
        assert_eq!(
            parse_etw_network_event(&TCPIP_PROVIDER_GUID, 12, 8888, &payload),
            None
        );
        assert_eq!(
            parse_etw_network_event(&PRISMBAR_ETW_SESSION_GUID, 10, 8888, &payload),
            None
        );

        // Wire frame round-trip for HelperPushEvent::EtwNetTick
        let rates = vec![(4242u32, 125_000u64), (7777u32, 4_096u64)];
        let frame = HelperWireFrame::Push {
            event: HelperPushEvent::EtwNetTick { rates },
        };
        let encoded = encode_wire_frame(&frame).expect("encode etw tick");
        let decoded = decode_wire_frame(&encoded[4..]).expect("decode etw tick");
        assert_eq!(decoded, frame);
    }

    #[test]
    fn helper_runtime_etw_rate_cache_honors_connection_staleness_and_clear() {
        let rt = HelperRuntime::new("3.3.2", 0);
        let mut map = HashMap::new();
        map.insert(1010, 8192);
        rt.record_etw_net_rates(map.clone(), Instant::now());

        // Disconnected -> strictly None
        assert!(rt.etw_net_rates_snapshot().is_none());

        // Simulate connected + etw_active -> returns fresh rates
        {
            let mut g = rt.inner.lock().unwrap();
            g.status.connected = true;
            g.status.version_mismatch = false;
            g.status.etw_active = true;
        }
        assert_eq!(rt.etw_net_rates_snapshot(), Some(map));

        // Stale (> 3 s) -> strictly None
        rt.record_etw_net_rates(HashMap::new(), Instant::now() - Duration::from_secs(5));
        assert!(rt.etw_net_rates_snapshot().is_none());

        // Fresh again, then set_desired_etw_active(false) clears immediately
        let mut map2 = HashMap::new();
        map2.insert(2020, 4096);
        rt.record_etw_net_rates(map2, Instant::now());
        assert!(rt.etw_net_rates_snapshot().is_some());
        rt.set_desired_etw_active(false);
        assert!(rt.etw_net_rates_snapshot().is_none());
    }

    #[test]
    fn inspect_process_details_and_soft_close_self_protection_work_cleanly() {
        let my_pid = std::process::id();
        let details = inspect_process_details_os(my_pid).expect("inspect own process details");
        assert_eq!(details.pid, my_pid);
        assert!(details.exe_path.as_deref().is_some_and(|p| !p.is_empty()));
        assert!(details.working_dir.as_deref().is_some_and(|p| !p.is_empty()));
        assert!(details.threads >= 1);
        assert!(details.handles >= 1);
        assert!(details.priority.is_some());
        assert!(!details.is_ppl);

        // SoftCloseWindow targeting a real HWND owned by our own PID must return SelfProtected
        unsafe {
            let cls = wide("STATIC");
            let hwnd = windows::Win32::UI::WindowsAndMessaging::CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                Default::default(),
                0,
                0,
                0,
                0,
                HWND::default(),
                None,
                None,
                None,
            )
            .expect("create hidden test window");
            let res = exec_soft_close_window(hwnd.0 as isize, 999_991, my_pid, 999_992);
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
            assert!(
                matches!(res, Err(HelperError::SelfProtected(_))),
                "SoftCloseWindow targeting UI PID must be rejected as SelfProtected, got {res:?}"
            );
        }

        // Verify 8-byte aligned ETW properties buffer and BufferCallback stop flag
        let (etw_buf, _) = build_etw_properties_buffer(ETW_NET_SESSION_NAME);
        assert_eq!(
            (etw_buf.as_ptr() as usize) % align_of::<EVENT_TRACE_PROPERTIES>(),
            0
        );
        ETW_NET_STOP_FLAG.store(false, Ordering::Release);
        assert_eq!(unsafe { etw_net_buffer_callback(std::ptr::null_mut()) }, 1);
        ETW_NET_STOP_FLAG.store(true, Ordering::Release);
        assert_eq!(unsafe { etw_net_buffer_callback(std::ptr::null_mut()) }, 0);
        ETW_NET_STOP_FLAG.store(false, Ordering::Release);

        // Verify StartEtwNet keeps session.etw_active == false when StartTraceW returns AccessDenied
        let mut sess = HelperSessionState::new(999_991, "3.3.2", false);
        sess.auth = SessionAuthState::Ready {
            ui_pid: my_pid,
            watchdog_pid: 999_992,
        };
        let shutdown_flag = AtomicBool::new(false);
        let mut etw_ctrl = EtwNetController::new();
        let lock_mgr = HelperLockScanManager::new();
        let active_writer: Arc<Mutex<Option<Arc<Mutex<SyncPipeWriter>>>>> =
            Arc::new(Mutex::new(None));
        let mut pending_start = None;
        let start_resp = dispatch_rpc_request(
            &mut sess,
            HelperRpcRequest::StartEtwNet,
            &shutdown_flag,
            HANDLE::default(),
            &mut etw_ctrl,
            &lock_mgr,
            &active_writer,
            &mut pending_start,
        );
        match start_resp {
            HelperRpcResponse::Ok { .. } => {
                assert!(sess.etw_active);
                let _ = dispatch_rpc_request(
                    &mut sess,
                    HelperRpcRequest::StopEtwNet,
                    &shutdown_flag,
                    HANDLE::default(),
                    &mut etw_ctrl,
                    &lock_mgr,
                    &active_writer,
                    &mut pending_start,
                );
                assert!(!sess.etw_active);
            }
            HelperRpcResponse::Err {
                error: HelperError::AccessDenied(_),
            } => {
                assert!(
                    !sess.etw_active,
                    "session.etw_active must remain false when StartTraceW returns AccessDenied"
                );
            }
            other => panic!("unexpected StartEtwNet response: {other:?}"),
        }
    }

    #[test]
    fn tier3_staging_sddl_policy_and_error_handling_work_cleanly() {
        // SDDL must strictly grant SYSTEM + Built-in Administrators with protected DACL
        assert_eq!(TIER3_STAGING_SDDL, "D:P(A;OICI;GA;;;SY)(A;OICI;GA;;;BA)");
        let sd = build_security_descriptor_from_sddl(TIER3_STAGING_SDDL)
            .expect("TIER3_STAGING_SDDL must parse into a valid Windows SECURITY_DESCRIPTOR");
        assert!(!sd.0.is_null());

        // Install with missing/insufficient staged_paths must fail cleanly with InvalidRequest
        let err_missing = exec_manage_tier3_sensor(Tier3SensorAction::Install, &[]);
        assert!(matches!(err_missing, Err(HelperError::InvalidRequest(_))));

        let err_nonexistent = exec_manage_tier3_sensor(
            Tier3SensorAction::Install,
            &[
                r"C:\nonexistent\PawnIO_setup.exe".to_string(),
                r"C:\nonexistent\release_0_2_12.zip".to_string(),
            ],
        );
        assert!(matches!(err_nonexistent, Err(HelperError::InvalidRequest(_))));

        // Status probe honors the TIER3_REBOOT_REQUIRED latch across refreshes
        TIER3_REBOOT_REQUIRED.store(true, Ordering::Release);
        let st_reboot = exec_manage_tier3_sensor(Tier3SensorAction::Status, &[])
            .expect("Tier 3 status probe succeeds with reboot latch");
        assert!(matches!(
            st_reboot,
            HelperRpcResult::Tier3SensorStatus {
                reboot_required: true,
                ..
            }
        ));
        TIER3_REBOOT_REQUIRED.store(false, Ordering::Release);
        let st_clear = exec_manage_tier3_sensor(Tier3SensorAction::Status, &[])
            .expect("Tier 3 status probe succeeds after latch clear");
        assert!(matches!(
            st_clear,
            HelperRpcResult::Tier3SensorStatus {
                reboot_required: false,
                ..
            }
        ));

        // SHA-256 and WinVerifyTrust failures preserve their exact message in Russian output
        let sha_err = HelperError::InvalidRequest("SHA-256 не совпадает".to_string());
        assert!(sha_err.to_russian_message().contains("SHA-256"));
        assert!(!sha_err.to_russian_message().contains("Недостаточно прав"));

        let tmp_unsigned = std::env::temp_dir().join(format!(
            "prismbar_unsigned_{}.bin",
            std::process::id()
        ));
        std::fs::write(&tmp_unsigned, b"unsigned-dummy-payload").expect("write temp file");
        let auth_err = verify_authenticode_signature(&tmp_unsigned)
            .expect_err("unsigned temp file must fail WinVerifyTrust");
        let _ = std::fs::remove_file(&tmp_unsigned);
        assert!(matches!(auth_err, HelperError::InvalidRequest(_)));
        let auth_msg = auth_err.to_russian_message();
        assert!(auth_msg.contains("WinVerifyTrust"));
        assert!(!auth_msg.contains("Недостаточно прав"));

        // HelperRuntime wrappers return honest None/Err when disconnected
        let rt = HelperRuntime::new("3.3.2", 0);
        assert!(rt.read_tier3_cpu_temp_if_connected().is_none());
        assert!(matches!(
            rt.manage_tier3_sensor(Tier3SensorAction::Status, vec![]),
            Err(HelperError::HelperUnavailable(_))
        ));
    }

    #[test]
    fn named_pipe_streams_lock_scan_results_and_supports_cancel() {
        let _tools_guard = crate::elevated_snap::HELPER_RELAY_TOOLS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let sid = current_user_sid_string().expect("current user SID");
        let exe = current_module_exe_path().expect("current module exe");
        let unique_pipe = format!(
            r"\\.\pipe\ObsidianShell_TestLockScan_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );

        let shutdown = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel();
        let cfg = ServerConfig {
            pipe_name: unique_pipe.clone(),
            expected_sid: sid,
            helper_exe: exe,
            helper_version: "3.3.2".to_string(),
            ephemeral: true,
            parent_pid: None,
            install_hooks: false,
        };
        let shut_srv = Arc::clone(&shutdown);
        let srv_thread =
            std::thread::spawn(move || run_pipe_server_loop(cfg, shut_srv, Some(ready_tx), None));
        ready_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("server ready")
            .expect("server start ok");

        let (push_tx, push_rx) = mpsc::channel::<HelperPushEvent>();
        let on_push: Arc<dyn Fn(HelperPushEvent) + Send + Sync> = Arc::new(move |ev| {
            let _ = push_tx.send(ev);
        });
        let client = HelperPipeClient::connect(&unique_pipe, Some(on_push), None)
            .expect("client connect");
        client
            .call(
                HelperRpcRequest::Handshake {
                    protocol_version: 1,
                    app_version: "3.3.2".to_string(),
                    ui_pid: std::process::id(),
                    watchdog_pid: 999_999,
                },
                Duration::from_secs(2),
            )
            .expect("handshake ok");

        // Bind a live loopback port and scan it over the pipe
        let listener =
            std::net::TcpListener::bind("127.0.0.1:0").expect("bind test tcp port");
        let bound_port = listener.local_addr().expect("addr").port();
        let own_pid = std::process::id();

        let started = client
            .call(
                HelperRpcRequest::ScanFileLocks {
                    scan_id: 101,
                    target: LockTarget::Port(bound_port),
                    timeout_ms: Some(3000),
                },
                Duration::from_secs(2),
            )
            .expect("ScanFileLocks started");
        assert!(matches!(
            started,
            HelperRpcResult::FileLockScanStarted { scan_id: 101 }
        ));

        let mut terminal_found = false;
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if let Ok(HelperPushEvent::FileLockPartial {
                scan_id: 101,
                done,
                holders,
                ..
            }) = push_rx.recv_timeout(Duration::from_millis(200))
            {
                if done {
                    let parsed: Vec<crate::locks_startup::LockHolder> = holders
                        .into_iter()
                        .filter_map(|v| serde_json::from_value(v).ok())
                        .collect();
                    assert!(
                        parsed.iter().any(|h| h.pid == own_pid),
                        "expected own PID {own_pid} in streamed port holders, got {parsed:?}"
                    );
                    terminal_found = true;
                    break;
                }
            }
        }
        assert!(terminal_found, "expected terminal FileLockPartial push event");
        drop(listener);

        // CancelFileLockScan must succeed cleanly without blocking
        assert!(client
            .call(
                HelperRpcRequest::CancelFileLockScan { scan_id: 101 },
                Duration::from_secs(2),
            )
            .is_ok());

        assert!(client
            .call(HelperRpcRequest::Shutdown, Duration::from_secs(2))
            .is_ok());
        drop(client);
        assert!(srv_thread.join().expect("server joined").is_ok());
    }

    #[test]
    fn named_pipe_startup_rpcs_enforce_allowlist_and_execute_real_validation() {
        let _tools_guard = crate::elevated_snap::HELPER_RELAY_TOOLS_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let sid = current_user_sid_string().expect("current user SID");
        let exe = current_module_exe_path().expect("current module exe");
        let unique_pipe = format!(
            r"\\.\pipe\ObsidianShell_TestStartupRpc_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );

        let shutdown = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = mpsc::channel();
        let cfg = ServerConfig {
            pipe_name: unique_pipe.clone(),
            expected_sid: sid,
            helper_exe: exe,
            helper_version: "3.3.2".to_string(),
            ephemeral: true,
            parent_pid: None,
            install_hooks: false,
        };
        let shut_srv = Arc::clone(&shutdown);
        let srv_thread =
            std::thread::spawn(move || run_pipe_server_loop(cfg, shut_srv, Some(ready_tx), None));
        ready_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("server ready")
            .expect("server start ok");

        let client = HelperPipeClient::connect(&unique_pipe, None, None).expect("client connect");
        client
            .call(
                HelperRpcRequest::Handshake {
                    protocol_version: 1,
                    app_version: "3.3.2".to_string(),
                    ui_pid: std::process::id(),
                    watchdog_pid: 999_999,
                },
                Duration::from_secs(2),
            )
            .expect("handshake ok");

        // Reject user-scope IDs and traversal attempts strictly (`AD-11` §2)
        for bad_id in [
            "folder:user:Discord.lnk",
            "reg:hkcu:PrismBar",
            r"folder:system:..\escape.lnk",
            r"task:\..\Escape",
            "unknown:source",
        ] {
            let err = client
                .call(
                    HelperRpcRequest::ToggleSystemStartup {
                        id: bad_id.to_string(),
                        enabled: false,
                    },
                    Duration::from_secs(2),
                )
                .expect_err("must reject disallowed startup id");
            assert!(
                matches!(err, HelperError::InvalidRequest(_)),
                "expected InvalidRequest for {bad_id:?}, got {err:?}"
            );
        }

        // Valid system ID targeting nonexistent entry returns real IoError/AccessDenied (NOT stub Ok!)
        let missing_res = client.call(
            HelperRpcRequest::ManageSystemStartup {
                id: "folder:system:__prismbar_nonexistent_test_99999.lnk".to_string(),
                action: SystemStartupManageAction::Delete,
                args: None,
            },
            Duration::from_secs(2),
        );
        assert!(
            matches!(missing_res, Err(HelperError::IoError(_)) | Err(HelperError::AccessDenied(_))),
            "expected real execution error for missing system startup file, got {missing_res:?}"
        );

        assert!(client
            .call(HelperRpcRequest::Shutdown, Duration::from_secs(2))
            .is_ok());
        drop(client);
        assert!(srv_thread.join().expect("server joined").is_ok());
    }

    #[test]
    fn stale_alttab_relay_gen_skips_teardown_sync() {
        let rt = HelperRuntime::new("3.3.2", HOTKEY_MASK_ALTTAB);

        // 1. Pre-lock stale generation abort: teardown captures gen1, then a new Helper Alt+Tab
        //    session starts (gen2, desired_alttab_active=true). Stale teardown must NOT clobber state.
        let teardown_gen = rt.mark_alttab_relay_active(false);
        let new_session_gen = rt.mark_alttab_relay_active(true);
        assert!(new_session_gen > teardown_gen);

        rt.sync_hotkey_relay_if_gen(0, false, teardown_gen);
        {
            let g = rt.inner.lock().unwrap();
            assert!(
                g.desired_alttab_active,
                "stale teardown must not clear desired_alttab_active"
            );
            assert_eq!(
                g.desired_hotkey_mask, HOTKEY_MASK_ALTTAB,
                "stale teardown must not overwrite desired_hotkey_mask"
            );
        }

        // 2. Post-rpc_ctrl_lock stale generation abort: thread enters sync_hotkey_relay_if_gen with
        //    gen3 while rpc_ctrl_lock is held; before lock release, a new Helper session bumps gen4.
        let gen3 = rt.mark_alttab_relay_active(false);
        let ctrl_guard = rt.rpc_ctrl_lock.lock().unwrap();
        let rt_bg = Arc::clone(&rt);
        let bg = std::thread::spawn(move || {
            rt_bg.sync_hotkey_relay_if_gen(HOTKEY_MASK_ALTTAB, false, gen3);
        });
        // Wait briefly for bg thread to park on rpc_ctrl_lock, then start a new Helper session
        std::thread::sleep(Duration::from_millis(20));
        let gen4 = rt.mark_alttab_relay_active(true);
        assert!(gen4 > gen3);
        drop(ctrl_guard);
        bg.join().expect("bg sync joined");

        let g = rt.inner.lock().unwrap();
        assert!(
            g.desired_alttab_active,
            "stale post-lock teardown must not clear newly opened session"
        );
    }

    #[test]
    fn elevated_win_key_hardening_covers_orphan_mod_before_and_chords() {
        let full_mask = HELPER_ALLOWED_RELAY_MASK;
        let mut st = HelperHookKeyState::new();

        // 1. Orphan Win UP over elevated window masks Start with atomic [0xE8, VK_LWIN UP]
        let orphan_up = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st,
            100,
        );
        assert!(orphan_up.swallow);
        assert_eq!(orphan_up.masked_keyup_vk, Some(VK_LWIN.0));
        assert_eq!(orphan_up.action, None);

        // 2. Modifier-before-Win (Ctrl down -> Win down -> Ctrl up -> Win up) swallows Win cleanly
        let _ = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LCONTROL.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: true,
                shift_down: false,
                alt_down: false,
            },
            &mut st,
            200,
        );
        let win_with_ctrl = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: true,
                shift_down: false,
                alt_down: false,
            },
            &mut st,
            210,
        );
        assert!(win_with_ctrl.swallow);
        let _ = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LCONTROL.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st,
            220,
        );
        let win_up_after_ctrl = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st,
            240,
        );
        assert!(win_up_after_ctrl.swallow);
        assert_eq!(win_up_after_ctrl.action, None);

        // 3. Win+E, Win+V, Win+X over elevated window relay PrismBar actions and swallow cleanly
        for (ch, expected) in [
            (b'E', HelperRelayAction::OpenExplorer),
            (b'V', HelperRelayAction::ToggleClipboard),
            (b'X', HelperRelayAction::OpenWinXMenu),
        ] {
            let _ = evaluate_helper_ll_key_event_stateful_at(
                &HelperLlKeyEventInput {
                    msg: WM_KEYDOWN,
                    vk: VK_LWIN.0,
                    flags: LLKHF_EXTENDED_FLAG,
                    dw_extra_info: 0,
                    fg_elevated: true,
                    relay_mask: full_mask,
                    ctrl_down: false,
                    shift_down: false,
                    alt_down: false,
                },
                &mut st,
                1_000,
            );
            let chord = evaluate_helper_ll_key_event_stateful_at(
                &HelperLlKeyEventInput {
                    msg: WM_KEYDOWN,
                    vk: ch as u16,
                    flags: 0,
                    dw_extra_info: 0,
                    fg_elevated: true,
                    relay_mask: full_mask,
                    ctrl_down: false,
                    shift_down: false,
                    alt_down: false,
                },
                &mut st,
                1_020,
            );
            assert!(chord.swallow);
            assert_eq!(chord.action, Some(expected));
            let chord_up = evaluate_helper_ll_key_event_stateful_at(
                &HelperLlKeyEventInput {
                    msg: WM_KEYUP,
                    vk: ch as u16,
                    flags: 0,
                    dw_extra_info: 0,
                    fg_elevated: true,
                    relay_mask: full_mask,
                    ctrl_down: false,
                    shift_down: false,
                    alt_down: false,
                },
                &mut st,
                1_040,
            );
            assert!(chord_up.swallow);
            let win_up = evaluate_helper_ll_key_event_stateful_at(
                &HelperLlKeyEventInput {
                    msg: WM_KEYUP,
                    vk: VK_LWIN.0,
                    flags: LLKHF_EXTENDED_FLAG,
                    dw_extra_info: 0,
                    fg_elevated: true,
                    relay_mask: full_mask,
                    ctrl_down: false,
                    shift_down: false,
                    alt_down: false,
                },
                &mut st,
                1_060,
            );
            assert!(win_up.swallow);
            assert_eq!(win_up.action, None);
        }

        // 4. Chained Win+D (forwarded) -> Win+E over elevated window masks Win UP with 0xE8
        let _ = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st,
            2_000,
        );
        let fwd_d = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: b'D' as u16,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st,
            2_010,
        );
        assert_eq!(fwd_d.forward_win_chord_vk, Some(VK_LWIN.0));
        let chained_e = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: b'E' as u16,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st,
            2_040,
        );
        assert!(chained_e.swallow);
        assert!(chained_e.suppress_alt_mask);
        assert_eq!(chained_e.action, Some(HelperRelayAction::OpenExplorer));
        let final_up = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st,
            2_070,
        );
        assert!(final_up.swallow);
        assert_eq!(final_up.masked_keyup_vk, Some(VK_LWIN.0));

        // 4. Atomic packed (hwnd, elevated) roundtrip prevents torn reads
        let packed_elev = pack_helper_fg_state(0x0004_1234, true);
        assert_eq!(unpack_helper_fg_state(packed_elev), (0x0004_1234, true));
        let packed_med = pack_helper_fg_state(0x0004_1234, false);
        assert_eq!(unpack_helper_fg_state(packed_med), (0x0004_1234, false));
        assert_eq!(unpack_helper_fg_state(pack_helper_fg_state(0, true)), (0, false));

        // 5. Lone Win over elevated window when Start override is OFF but Win+E is ON replays native Win tap!
        let mut st_no_start = HelperHookKeyState::new();
        let explorer_only_mask = HOTKEY_MASK_EXPLORER_WIN_E;
        let _ = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: explorer_only_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st_no_start,
            3_000,
        );
        let tap_up = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: explorer_only_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st_no_start,
            3_050,
        );
        assert!(tap_up.swallow);
        assert_eq!(tap_up.action, None);
        assert_eq!(tap_up.forward_native_win_tap_vk, Some(VK_LWIN.0));

        // 6. Win+Space over elevated window: injected [Win DOWN, Space DOWN] MUST NOT trigger
        //    reconcile_physical_win_keys, so physical Win UP stays unmasked and commits layout!
        let mut st_space = HelperHookKeyState::new();
        let _ = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st_space,
            4_000,
        );
        let fwd_space = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: windows::Win32::UI::Input::KeyboardAndMouse::VK_SPACE.0,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st_space,
            4_015,
        );
        assert_eq!(fwd_space.forward_win_chord_vk, Some(VK_LWIN.0));
        // Injected replay arrives while GetAsyncKeyState may still be false -> MUST NOT reconcile!
        assert!(!should_reconcile_helper_physical_win_keys(
            LLKHF_INJECTED_FLAG | LLKHF_EXTENDED_FLAG,
            &st_space
        ));
        assert!(should_reconcile_helper_physical_win_keys(
            LLKHF_EXTENDED_FLAG,
            &st_space
        ));
        // Physical Win UP after forwarded Win+Space must pass through unmasked
        let space_up = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st_space,
            4_060,
        );
        assert!(!space_up.swallow);
        assert_eq!(space_up.masked_keyup_vk, None);

        // 7. Medium-IL tagged Win UP clears helper's tracked Win state so helper never wedges
        let mut st_tagged = HelperHookKeyState::new();
        let _ = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st_tagged,
            5_000,
        );
        assert!(st_tagged.is_any_win_down());
        let tagged_up = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYUP,
                vk: VK_LWIN.0,
                flags: LLKHF_INJECTED_FLAG | LLKHF_EXTENDED_FLAG,
                dw_extra_info: TESTBAR_INJECTED_EXTRA_INFO,
                fg_elevated: false,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st_tagged,
            5_020,
        );
        assert!(!tagged_up.swallow);
        assert!(!st_tagged.is_any_win_down());

        // 8. Focus exiting elevated window before Win UP never hijacks normal Medium-IL typing ('l'/'e')
        let mut st_exit = HelperHookKeyState::new();
        let _ = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: VK_LWIN.0,
                flags: LLKHF_EXTENDED_FLAG,
                dw_extra_info: 0,
                fg_elevated: true,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st_exit,
            6_000,
        );
        assert!(st_exit.is_any_win_down());
        let med_l = evaluate_helper_ll_key_event_stateful_at(
            &HelperLlKeyEventInput {
                msg: WM_KEYDOWN,
                vk: b'L' as u16,
                flags: 0,
                dw_extra_info: 0,
                fg_elevated: false,
                relay_mask: full_mask,
                ctrl_down: false,
                shift_down: false,
                alt_down: false,
            },
            &mut st_exit,
            6_050,
        );
        assert!(!med_l.swallow);
        assert!(!med_l.lock_workstation);
        assert_eq!(med_l.action, None);
        assert!(!st_exit.is_any_win_down());
    }

    #[test]
    fn recognizes_task_scheduler_access_denied_and_not_found_hresults() {
        assert!(is_task_access_denied(HRESULT::from_win32(ERROR_ACCESS_DENIED.0)));
        assert!(is_task_access_denied(HRESULT(0x8007_0005u32 as i32)));
        assert!(!is_task_access_denied(HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0)));
        assert!(is_task_not_found(HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0)));
        assert!(is_task_not_found(HRESULT::from_win32(ERROR_PATH_NOT_FOUND.0)));
    }

    #[test]
    fn query_helper_task_registered_releases_com_objects_before_co_uninitialize() {
        // Fresh OS thread guarantees ComGuard owns the sole STA apartment refcount and
        // invokes CoUninitialize on Drop; any COM temporary outliving ComGuard would AV (0xC0000005).
        std::thread::spawn(|| {
            let first = query_helper_task_state();
            let second = query_helper_task_state();
            assert_eq!(first, second);
            assert_eq!(first.is_registered(), query_helper_task_registered());
        })
        .join()
        .expect("query_helper_task_state must not crash on STA CoUninitialize");
    }

    #[test]
    fn task_exec_path_matches_current_normalizes_quotes_prefixes_and_case() {
        assert!(task_exec_path_matches_current(
            r#""C:\Users\loki2\AppData\Local\PrismBar\prismbar.exe""#,
            r"\\?\c:\users\loki2\appdata\local\prismbar\prismbar.exe",
        ));
        assert!(!task_exec_path_matches_current(
            r"C:\Users\loki2\Documents\testbar\src-tauri\target\release\prismbar.exe",
            r"C:\Users\loki2\AppData\Local\PrismBar\prismbar.exe",
        ));
        assert!(!task_exec_path_matches_current("", r"C:\PrismBar\prismbar.exe"));
        assert!(is_prismbar_helper_exe_name(
            r"C:\Users\loki2\AppData\Local\PrismBar\PrismBar.exe"
        ));
        assert!(is_prismbar_helper_exe_name(r"C:\dev\testbar.exe"));
        assert!(!is_prismbar_helper_exe_name(r"C:\Windows\System32\notepad.exe"));
    }

    #[test]
    fn invoke_tray_callback_rpc_validates_protocol_and_rejects_low_messages() {
        let req = HelperRpcRequest::InvokeTrayCallback {
            hwnd: 0x1234,
            expected_pid: 4242,
            callback_msg: 0x0405,
            uid: 2,
            version: 4,
            cursor_x: 1500,
            cursor_y: 980,
            action: crate::tray_spy::TrayClickAction::RightClick,
        };
        let raw = serde_json::to_string(&req).expect("serialize InvokeTrayCallback");
        let parsed: HelperRpcRequest =
            serde_json::from_str(&raw).expect("deserialize InvokeTrayCallback");
        assert_eq!(parsed, req);

        let bcast = HelperRpcRequest::BroadcastTaskbarCreated;
        let bcast_raw = serde_json::to_string(&bcast).expect("serialize BroadcastTaskbarCreated");
        let bcast_parsed: HelperRpcRequest =
            serde_json::from_str(&bcast_raw).expect("deserialize BroadcastTaskbarCreated");
        assert_eq!(bcast_parsed, bcast);

        assert!(is_protected_tray_callback_exe(r"C:\Windows\explorer.exe"));
        assert!(is_protected_tray_callback_exe(r"C:\Windows\System32\consent.exe"));
        assert!(is_protected_tray_callback_exe(r"C:\Windows\System32\lsass.exe"));
        assert!(!is_protected_tray_callback_exe(r"C:\Program Files\ExitLag\ExitLag.exe"));

        // Callback messages below WM_USER (0x0400) must be rejected by direct helper invocation.
        let err = crate::tray_spy::invoke_tray_callback_direct(
            0x1234,
            0x0100,
            1,
            4,
            100,
            100,
            crate::tray_spy::TrayClickAction::RightClick,
        );
        assert!(err.is_err());
    }

    #[test]
    fn focus_window_rpc_roundtrips_and_rejects_zero_hwnd() {
        let req = HelperRpcRequest::FocusWindow { hwnd: 0x4242 };
        let raw = serde_json::to_string(&req).expect("serialize FocusWindow");
        let parsed: HelperRpcRequest =
            serde_json::from_str(&raw).expect("deserialize FocusWindow");
        assert_eq!(parsed, req);

        assert!(matches!(
            exec_focus_window(0, 100, 200),
            Err(HelperError::InvalidRequest(_))
        ));
    }

    #[test]
    fn native_tools_helper_rpc_and_relay_frames_roundtrip_and_preserve_compat() {
        // Backward-compatible legacy SetElevatedHookRelay without the 4 new fields
        let legacy_json = r#"{"method":"set_elevated_hook_relay","params":{"hotkeyMask":1,"alttabSessionActive":false}}"#;
        let parsed_legacy: HelperRpcRequest =
            serde_json::from_str(legacy_json).expect("legacy SetElevatedHookRelay");
        assert_eq!(
            parsed_legacy,
            HelperRpcRequest::SetElevatedHookRelay {
                hotkey_mask: 1,
                alttab_session_active: false,
                snap_mode: 0,
                screenshot_hotkey: 0,
                screenshot_session_active: false,
                screenshot_skip_fullscreen: false,
            }
        );

        let snap_req = HelperRpcRequest::SnapWindow {
            hwnd: 0x1234,
            expected_pid: 9001,
            expected_create_time: 123_456_789,
            frame: crate::elevated_snap::SnapRect {
                x: 100,
                y: 50,
                w: 1200,
                h: 900,
            },
            restore_if_maximized: true,
            square_corners: true,
        };
        let encoded_req = serde_json::to_string(&snap_req).expect("serialize SnapWindow");
        assert_eq!(
            serde_json::from_str::<HelperRpcRequest>(&encoded_req).expect("deserialize SnapWindow"),
            snap_req
        );

        let relay_frame = HelperWireFrame::Push {
            event: HelperPushEvent::HotkeyRelay {
                event_id: 77,
                action: HelperRelayAction::NativeInput {
                    kind: crate::native_input::NativeInputKind::SnapWheel as u8,
                    vk: 0,
                    flags: 0,
                    x: 420,
                    y: 310,
                    delta: -120,
                },
            },
        };
        let wire_bytes = encode_wire_frame(&relay_frame).expect("encode NativeInput push");
        let decoded: HelperWireFrame =
            serde_json::from_slice(&wire_bytes[4..]).expect("decode NativeInput push");
        assert_eq!(decoded, relay_frame);

        let trigger_frame = HelperWireFrame::Push {
            event: HelperPushEvent::HotkeyRelay {
                event_id: 78,
                action: HelperRelayAction::TriggerScreenshot,
            },
        };
        let trigger_bytes = encode_wire_frame(&trigger_frame).expect("encode TriggerScreenshot");
        let decoded_trigger: HelperWireFrame =
            serde_json::from_slice(&trigger_bytes[4..]).expect("decode TriggerScreenshot");
        assert_eq!(decoded_trigger, trigger_frame);
    }
}

fn is_protected_tray_callback_exe(exe_path: &str) -> bool {
    let base = std::path::Path::new(exe_path)
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        base.as_str(),
        "" | "explorer.exe"
            | "lsass.exe"
            | "csrss.exe"
            | "winlogon.exe"
            | "consent.exe"
            | "svchost.exe"
            | "dwm.exe"
            | "services.exe"
            | "smss.exe"
            | "wininit.exe"
            | "sihost.exe"
            | "taskmgr.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "windowsterminal.exe"
            | "conhost.exe"
            | "openconsole.exe"
            | "regedit.exe"
            | "mmc.exe"
            | "msiexec.exe"
            | "rundll32.exe"
            | "control.exe"
            | "wsl.exe"
            | "prismbar.exe"
            | "testbar.exe"
    )
}
