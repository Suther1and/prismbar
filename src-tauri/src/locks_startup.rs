//! Lock & Port Inspector + 4-Source Startup Manager backend (`AD-5`, `AD-7`, `AD-11`, `AD-14`, `AD-15`).
//!
//! Story 3.4 provides:
//! - Pure target parser (`parse_lock_target_input`) supporting files, folders, and `:port` /
//!   `localhost:port` / `127.0.0.1:port` / `[::1]:port` targets with strict `1..=65535` validation.
//! - NT/DOS volume path normalization & strict path-boundary matching (`C:\app` never matches `C:\app2`).
//! - Restart Manager file-lock query (`RmStartSession` / `RmRegisterResources` / `RmGetList` + RAII
//!   `RmEndSession` guard).
//! - IP Helper TCP/UDP IPv4+IPv6 port-owner lookup (`GetExtendedTcpTable` / `GetExtendedUdpTable`
//!   with 8-byte aligned `Vec<u64>` buffers and retry loop).
//! - Pipe-safe, cancelable, streaming handle & process-image scanner with `8000 ms` hard cap:
//!   dynamically resolves the kernel `File` `ObjectTypeIndex` via a benign read-only self-probe
//!   handle (skipping >95% of non-File kernel objects and never reporting the probe itself),
//!   groups handles per PID, and delegates `GetFileType` (`FILE_TYPE_DISK`) +
//!   `NtQueryObject(ObjectNameInformation)` to a dedicated worker thread guarded by
//!   `CancelSynchronousIo` (`<= 25 ms` per handle) so synchronous named pipes can never deadlock.
//! - `LockScanCoordinator` managing monotonic scan IDs, local cancel flags, and in-flight
//!   Elevated Helper scan metadata for instant hide/cancel/disconnect cleanup.
//!
//! Story 3.5 provides:
//! - Unified 4-source Startup Manager: User/Common Startup Folders (`FOLDERID_Startup`,
//!   `FOLDERID_CommonStartup` + `IShellLinkW`/`IPersistFile`), User/Machine 64-bit & 32-bit
//!   (`WOW6432Node`) Registry `Run` + native 12-byte `StartupApproved` reversible toggles,
//!   and `ITaskService` Logon Scheduled Tasks (`IRegisteredTask::SetEnabled`, `ILogonTrigger::Delay`).
//! - Canonical validated `StartupEntryId` parser rejecting path traversal (`..`, `/`, `\`, `\0`),
//!   honest broken-target resolution (`SearchPathW` + `%ENV%`), `.lnk` creation/edit, and
//!   Elevated Helper dispatch entry points (`exec_system_startup_toggle`, `exec_system_startup_manage`).

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_void, CString};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{Interface, BSTR, PCSTR, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Foundation::{
    CloseHandle, DuplicateHandle, GetLastError, DUPLICATE_SAME_ACCESS, ERROR_ACCESS_DENIED,
    ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS,
    ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, E_ACCESSDENIED, HANDLE, HWND, LUID, VARIANT_FALSE,
    VARIANT_TRUE,
};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
    MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Security::{
    AdjustTokenPrivileges, GetTokenInformation, LookupPrivilegeValueW, TokenElevation,
    LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_ELEVATION,
    TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetFileType, QueryDosDeviceW, SearchPathW, FILE_ATTRIBUTE_NORMAL,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK, OPEN_EXISTING,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, STGM,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::IO::CancelSynchronousIo;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_READ,
    KEY_SET_VALUE, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_BINARY, REG_EXPAND_SZ,
    REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY,
    RM_PROCESS_INFO,
};
use windows::Win32::System::TaskScheduler::{
    IExecAction, ILogonTrigger, ITaskFolder, ITaskService, TaskScheduler, TASK_ACTION_EXEC,
    TASK_ACTION_TYPE, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TASK_LOGON_TYPE,
    TASK_RUNLEVEL_HIGHEST, TASK_RUNLEVEL_TYPE, TASK_TRIGGER_LOGON, TASK_TRIGGER_TYPE2,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, OpenProcess, OpenProcessToken,
    OpenThread, QueryFullProcessImageNameW, PROCESS_DUP_HANDLE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, THREAD_SYNCHRONIZE, THREAD_TERMINATE,
};
use windows::Win32::UI::Shell::{
    FOLDERID_CommonStartup, FOLDERID_Startup, IShellLinkW, SHGetKnownFolderPath, ShellExecuteW,
    ShellLink, KNOWN_FOLDER_FLAG, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::coordinator::LockTarget;
use crate::elevated_helper::{self, HelperError, SystemStartupManageAction};
use crate::icon_cache;
use crate::telemetry::{decode_iphelper_port, is_critical_os_process, tcp_state_label};
use crate::win_shell::wide;
use crate::windows_tracker::ComGuard;

pub const LOCK_SCAN_MIN_TIMEOUT_MS: u32 = 500;
pub const LOCK_SCAN_MAX_TIMEOUT_MS: u32 = 8_000;
pub const LOCK_SCAN_DEFAULT_TIMEOUT_MS: u32 = 8_000;

const HANDLE_NAME_WAIT_MS: u64 = 25;
const HANDLE_CANCEL_GRACE_MS: u64 = 5;
const PROGRESS_EMIT_INTERVAL_MS: u64 = 140;
const MAX_MATCHED_RESOURCES_PER_HOLDER: usize = 8;
const MAX_HANDLE_SNAPSHOT_BYTES: usize = 128 * 1024 * 1024;
const MAX_IPHELPER_TABLE_BYTES: usize = 8 * 1024 * 1024;
const SYSTEM_EXTENDED_HANDLE_INFORMATION: u32 = 64;
const OBJECT_NAME_INFORMATION: u32 = 1;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;
const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005u32 as i32;
const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;

// ======================= PUBLIC DATA CONTRACTS =======================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LockHolder {
    pub pid: u32,
    pub name: String,
    pub raw_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_key: Option<String>,
    pub lock_kind: String,
    #[serde(default)]
    pub matched_resources: Vec<String>,
    #[serde(default)]
    pub handle_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_address: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket_state: Option<String>,
    #[serde(default)]
    pub is_critical: bool,
    #[serde(default)]
    pub is_ppl: bool,
    #[serde(default)]
    pub is_self_protected: bool,
    #[serde(default)]
    pub has_visible_window: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hwnd: Option<isize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LockScanProgressEvent {
    pub scan_id: u64,
    pub target: LockTarget,
    pub normalized_target: String,
    pub done: bool,
    pub timed_out: bool,
    pub canceled: bool,
    pub elevated_scan: bool,
    pub partial_due_to_permissions: bool,
    pub progress_pct: u8,
    pub elapsed_ms: u64,
    pub scanned_handles: u32,
    pub phase: String,
    pub holders: Vec<LockHolder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LockScanStartResult {
    pub scan_id: u64,
    pub target: LockTarget,
    pub normalized_target: String,
    pub elevated_scan: bool,
}

// ======================= COORDINATOR STATE =======================

#[derive(Debug, Clone)]
pub struct ActiveHelperScanMeta {
    pub scan_id: u64,
    pub target: LockTarget,
    pub normalized_target: String,
    pub started_at: Instant,
    pub holders: Vec<LockHolder>,
}

#[derive(Debug, Default)]
struct LockScanCoordinatorInner {
    next_scan_id: u64,
    active_local: HashMap<u64, Arc<AtomicBool>>,
    active_helper: HashMap<u64, ActiveHelperScanMeta>,
}

#[derive(Debug, Default)]
pub struct LockScanCoordinator {
    inner: Mutex<LockScanCoordinatorInner>,
}

impl LockScanCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn allocate_scan_id(&self) -> u64 {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.next_scan_id = g.next_scan_id.saturating_add(1).max(1);
        g.next_scan_id
    }

    pub fn register_local_scan(&self, scan_id: u64) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.active_local.insert(scan_id, Arc::clone(&flag));
        flag
    }

    pub fn finish_local_scan(&self, scan_id: u64) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.active_local.remove(&scan_id);
    }

    pub fn register_helper_scan(
        &self,
        scan_id: u64,
        target: LockTarget,
        normalized_target: String,
    ) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.active_helper.insert(
            scan_id,
            ActiveHelperScanMeta {
                scan_id,
                target,
                normalized_target,
                started_at: Instant::now(),
                holders: Vec::new(),
            },
        );
    }

    pub fn remove_helper_scan(&self, scan_id: u64) -> Option<ActiveHelperScanMeta> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.active_helper.remove(&scan_id)
    }

    /// Updates tracked Helper scan state and returns `(target, normalized_target, elapsed_ms)`
    /// if the scan is still active (returns `None` for stale frames after cancellation).
    pub fn update_helper_scan_progress(
        &self,
        scan_id: u64,
        done: bool,
        holders: &[LockHolder],
    ) -> Option<(LockTarget, String, u64)> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if done {
            let meta = g.active_helper.remove(&scan_id)?;
            Some((
                meta.target,
                meta.normalized_target,
                meta.started_at.elapsed().as_millis() as u64,
            ))
        } else {
            let meta = g.active_helper.get_mut(&scan_id)?;
            meta.holders = holders.to_vec();
            Some((
                meta.target.clone(),
                meta.normalized_target.clone(),
                meta.started_at.elapsed().as_millis() as u64,
            ))
        }
    }

    /// Cancels a single scan ID. Returns `true` if the scan was registered on the Elevated Helper
    /// (so caller should dispatch `CancelFileLockScan` over the pipe).
    pub fn cancel_scan(&self, scan_id: u64) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(flag) = g.active_local.remove(&scan_id) {
            flag.store(true, Ordering::Release);
        }
        g.active_helper.remove(&scan_id).is_some()
    }

    /// Cancels all active local and Helper scans immediately (called on `task_manager` hide or new scan).
    /// Returns all active Helper scan IDs so caller can dispatch `CancelFileLockScan`.
    pub fn cancel_all(&self) -> Vec<u64> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        for (_, flag) in g.active_local.drain() {
            flag.store(true, Ordering::Release);
        }
        g.active_helper.drain().map(|(id, _)| id).collect()
    }

    /// Drains all in-flight Helper scans on unexpected Helper pipe disconnect so the caller can
    /// emit clean terminal error events preserving any partial holders already received.
    pub fn drain_helper_scans_on_disconnect(&self) -> Vec<ActiveHelperScanMeta> {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.active_helper.drain().map(|(_, meta)| meta).collect()
    }

    pub fn active_count(&self) -> usize {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.active_local.len() + g.active_helper.len()
    }
}

// ======================= PURE LOGIC (UNIT-TESTABLE WITHOUT WIN32) =======================

pub fn clamp_scan_timeout_ms(timeout_ms: Option<u32>) -> u32 {
    timeout_ms
        .unwrap_or(LOCK_SCAN_DEFAULT_TIMEOUT_MS)
        .clamp(LOCK_SCAN_MIN_TIMEOUT_MS, LOCK_SCAN_MAX_TIMEOUT_MS)
}

fn parse_port_str(port_str: &str) -> Result<u16, String> {
    let trimmed = port_str.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Укажите корректный номер порта от 1 до 65535".to_string());
    }
    match trimmed.parse::<u32>() {
        Ok(n) if (1..=65535).contains(&n) => Ok(n as u16),
        _ => Err("Укажите корректный номер порта от 1 до 65535".to_string()),
    }
}

/// Parses user input (`:3000`, `localhost:3000`, `127.0.0.1:3000`, `[::1]:3000`, or file/folder path)
/// into a validated `LockTarget`.
pub fn parse_lock_target_input(raw: &str) -> Result<LockTarget, String> {
    let mut s = raw.trim();
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        s = s[1..s.len() - 1].trim();
    }
    if s.is_empty() {
        return Err("Укажите путь к файлу, папке или :порт (например, :3000)".to_string());
    }

    // `:3000` syntax
    if let Some(rest) = s.strip_prefix(':') {
        let port = parse_port_str(rest)?;
        return Ok(LockTarget::Port(port));
    }

    // `[::1]:3000` / `[::]:3000` syntax
    if s.starts_with('[') {
        if let Some(idx) = s.find("]:") {
            let port_part = &s[idx + 2..];
            let port = parse_port_str(port_part)?;
            return Ok(LockTarget::Port(port));
        }
    }

    // `localhost:3000`, `127.0.0.1:3000`, `0.0.0.0:3000`, `*:3000`, `tcp:3000`, `udp:3000`
    if !s.contains('\\') && !s.contains('/') {
        if let Some((host, port_part)) = s.rsplit_once(':') {
            let host_lc = host.trim().to_ascii_lowercase();
            let is_known_host = matches!(
                host_lc.as_str(),
                "localhost" | "127.0.0.1" | "0.0.0.0" | "*" | "tcp" | "udp"
            ) || host_lc.parse::<Ipv4Addr>().is_ok();
            if is_known_host {
                let port = parse_port_str(port_part)?;
                return Ok(LockTarget::Port(port));
            }
        }
    }

    // Strip `\\?\` / `\\?\UNC\` and normalize slashes cleanly
    let normalized = clean_display_windows_path(s);
    if normalized.is_empty() {
        return Err("Укажите путь к файлу, папке или :порт (например, :3000)".to_string());
    }
    Ok(LockTarget::Path(normalized))
}

pub fn format_normalized_target(target: &LockTarget) -> String {
    match target {
        LockTarget::Port(p) => format!(":{p}"),
        LockTarget::Path(p) => clean_display_windows_path(p),
    }
}

/// Cleans a Windows filesystem path for display (`/` -> `\`, strips `\\?\`, trims trailing `\` except drive root `C:\`).
pub fn clean_display_windows_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let replaced = trimmed.replace('/', "\\");
    let stripped = if let Some(rest) = replaced.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = replaced.strip_prefix(r"\\?\") {
        rest.to_string()
    } else if let Some(rest) = replaced.strip_prefix(r"\??\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = replaced.strip_prefix(r"\??\") {
        rest.to_string()
    } else {
        replaced
    };

    let bytes = stripped.as_bytes();
    // Preserve drive root `C:\`
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return format!("{stripped}\\");
    }
    let without_trailing = stripped.trim_end_matches('\\');
    let wb = without_trailing.as_bytes();
    if wb.len() == 2 && wb[0].is_ascii_alphabetic() && wb[1] == b':' {
        return format!("{without_trailing}\\");
    }
    if without_trailing.is_empty() {
        stripped
    } else {
        without_trailing.to_string()
    }
}

/// Normalizes a Windows path to lowercase canonical form for strict boundary matching.
pub fn normalize_windows_path_for_match(raw: &str) -> String {
    clean_display_windows_path(raw).to_lowercase()
}

/// Converts an NT kernel path (`\Device\HarddiskVolume3\Work\a.txt`, `\Device\Mup\srv\share\a`,
/// `\??\C:\Work\a.txt`) into a standard DOS path using `device_map` (sorted descending by NT prefix len).
pub fn dos_path_from_nt_path(nt_path: &str, device_map: &[(String, String)]) -> Option<String> {
    let trimmed = nt_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix(r"\??\UNC\") {
        return Some(clean_display_windows_path(&format!(r"\\{rest}")));
    }
    if let Some(rest) = trimmed.strip_prefix(r"\??\") {
        return Some(clean_display_windows_path(rest));
    }
    let lower = trimmed.to_lowercase();
    for (nt_prefix_lower, dos_prefix) in device_map {
        if let Some(tail_start) = lower.strip_prefix(nt_prefix_lower.as_str()) {
            // Enforce strict device-prefix boundary so `\Device\HarddiskVolume1` never matches `HarddiskVolume10`
            if tail_start.is_empty() || tail_start.starts_with('\\') {
                let original_tail = &trimmed[nt_prefix_lower.len()..];
                if dos_prefix == r"\\" {
                    let unc_tail = original_tail.trim_start_matches('\\');
                    if unc_tail.is_empty() {
                        return None;
                    }
                    return Some(clean_display_windows_path(&format!(r"\\{unc_tail}")));
                }
                if original_tail.is_empty() {
                    return Some(format!("{dos_prefix}\\"));
                }
                return Some(clean_display_windows_path(&format!(
                    "{dos_prefix}{original_tail}"
                )));
            }
        }
    }
    None
}

/// Checks whether a candidate NT or DOS path matches `target_dos` with strict directory-boundary semantics.
/// Guarantees `C:\app` NEVER falsely matches `C:\app2` or `C:\app.log`.
pub fn nt_path_matches_target(
    candidate_dos_or_nt: &str,
    target_dos: &str,
    target_is_dir: bool,
    device_map: &[(String, String)],
) -> Option<String> {
    let trimmed = candidate_dos_or_nt.trim();
    if trimmed.is_empty() {
        return None;
    }
    let display_dos = if trimmed.starts_with('\\') && !trimmed.starts_with(r"\\") {
        dos_path_from_nt_path(trimmed, device_map)?
    } else {
        clean_display_windows_path(trimmed)
    };
    let cand_norm = display_dos.to_lowercase();
    let target_norm = normalize_windows_path_for_match(target_dos);
    if target_norm.is_empty() {
        return None;
    }
    if cand_norm == target_norm {
        return Some(display_dos);
    }
    if target_is_dir {
        if target_norm.ends_with('\\') {
            if cand_norm.starts_with(&target_norm) {
                return Some(display_dos);
            }
        } else if cand_norm.starts_with(&target_norm)
            && cand_norm.as_bytes().get(target_norm.len()) == Some(&b'\\')
        {
            return Some(display_dos);
        }
    }
    None
}

fn lock_kind_priority(kind: &str) -> u8 {
    match kind {
        "file_handle" => 5,
        "restart_manager" => 4,
        "tcp_port" => 3,
        "udp_port" => 2,
        "process_image" => 1,
        _ => 0,
    }
}

/// Merges a newly discovered `LockHolder` into `holders`, deduplicating by PID, summing handle counts,
/// preserving the strongest lock kind / `LISTEN` socket state, and collecting unique matched resources.
pub fn merge_lock_holders(holders: &mut Vec<LockHolder>, incoming: LockHolder) {
    if let Some(existing) = holders.iter_mut().find(|h| h.pid == incoming.pid) {
        existing.handle_count = existing
            .handle_count
            .saturating_add(incoming.handle_count.max(1));
        if lock_kind_priority(&incoming.lock_kind) > lock_kind_priority(&existing.lock_kind) {
            existing.lock_kind = incoming.lock_kind;
        }
        if existing.exe_path.is_none() && incoming.exe_path.is_some() {
            existing.exe_path = incoming.exe_path;
        }
        if existing.icon_key.is_none() && incoming.icon_key.is_some() {
            existing.icon_key = incoming.icon_key;
        }
        if (existing.name.is_empty() || existing.name.starts_with("PID ")) && !incoming.name.is_empty()
        {
            existing.name = incoming.name;
        }
        if existing.raw_name.is_empty() && !incoming.raw_name.is_empty() {
            existing.raw_name = incoming.raw_name;
        }
        if incoming.socket_state.as_deref() == Some("LISTEN")
            && existing.socket_state.as_deref() != Some("LISTEN")
        {
            existing.socket_state = incoming.socket_state;
            if incoming.protocol.is_some() {
                existing.protocol = incoming.protocol;
            }
            if incoming.local_address.is_some() {
                existing.local_address = incoming.local_address;
            }
        } else {
            if existing.protocol.is_none() {
                existing.protocol = incoming.protocol;
            }
            if existing.local_address.is_none() {
                existing.local_address = incoming.local_address;
            }
            if existing.socket_state.is_none() {
                existing.socket_state = incoming.socket_state;
            }
        }
        existing.is_critical |= incoming.is_critical;
        existing.is_ppl |= incoming.is_ppl;
        existing.is_self_protected |= incoming.is_self_protected;
        existing.has_visible_window |= incoming.has_visible_window;
        if existing.hwnd.is_none() {
            existing.hwnd = incoming.hwnd;
        }
        for res in incoming.matched_resources {
            if existing.matched_resources.len() >= MAX_MATCHED_RESOURCES_PER_HOLDER {
                break;
            }
            if !res.is_empty()
                && !existing
                    .matched_resources
                    .iter()
                    .any(|r| r.eq_ignore_ascii_case(&res))
            {
                existing.matched_resources.push(res);
            }
        }
        return;
    }

    let mut clean = incoming;
    if clean.handle_count == 0 {
        clean.handle_count = 1;
    }
    clean.matched_resources.truncate(MAX_MATCHED_RESOURCES_PER_HOLDER);
    holders.push(clean);
}

/// Deterministically sorts discovered lock holders: actionable non-self holders first,
/// `LISTEN` sockets next, then higher handle count, then alphabetical name and PID.
pub fn sort_lock_holders(holders: &mut [LockHolder]) {
    holders.sort_by(|a, b| {
        a.is_self_protected
            .cmp(&b.is_self_protected)
            .then_with(|| {
                let a_listen = a.socket_state.as_deref() == Some("LISTEN");
                let b_listen = b.socket_state.as_deref() == Some("LISTEN");
                b_listen.cmp(&a_listen)
            })
            .then_with(|| b.handle_count.cmp(&a.handle_count))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.pid.cmp(&b.pid))
    });
}

fn friendly_name_from_raw(raw_name: &str, pid: u32) -> String {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return format!("PID {pid}");
    }
    if let Some(stem) = trimmed.strip_suffix(".exe").or_else(|| trimmed.strip_suffix(".EXE")) {
        if !stem.is_empty() {
            return stem.to_string();
        }
    }
    trimmed.to_string()
}

// ======================= WIN32 RAII & KERNEL HELPERS =======================

struct OwnedWinHandle(HANDLE);

impl OwnedWinHandle {
    fn from_raw(h: HANDLE) -> Option<Self> {
        if h.is_invalid() || h.0.is_null() {
            None
        } else {
            Some(Self(h))
        }
    }

    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedWinHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct RmSessionGuard(u32);

impl Drop for RmSessionGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = RmEndSession(self.0);
        }
    }
}

fn is_self_protected_pid(pid: u32, protected_pids: &[u32]) -> bool {
    protected_pids.iter().any(|&p| p != 0 && p == pid)
}

pub fn is_current_process_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let _tok_guard = OwnedWinHandle::from_raw(token);
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        if GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elev as *mut TOKEN_ELEVATION).cast::<c_void>()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_err()
        {
            return false;
        }
        elev.TokenIsElevated != 0
    }
}

/// Attempts to enable `SeDebugPrivilege` on the current process token (succeeds when elevated;
/// silently returns `false` at Medium IL).
pub fn enable_se_debug_privilege() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
        .is_err()
        {
            return false;
        }
        let _tok_guard = OwnedWinHandle::from_raw(token);
        let priv_w = wide("SeDebugPrivilege");
        let mut luid = LUID::default();
        if LookupPrivilegeValueW(PCWSTR::null(), PCWSTR(priv_w.as_ptr()), &mut luid).is_err() {
            return false;
        }
        let tp = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES {
                Luid: luid,
                Attributes: SE_PRIVILEGE_ENABLED,
            }],
        };
        if AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None).is_err() {
            return false;
        }
        GetLastError() == ERROR_SUCCESS
    }
}

/// Builds a sorted `(nt_device_prefix_lower, dos_prefix)` map across `A:`..`Z:` plus UNC prefixes.
pub fn build_nt_device_map() -> Vec<(String, String)> {
    let mut map: Vec<(String, String)> = Vec::with_capacity(28);
    let mut buf = vec![0u16; 1024];
    for letter in b'A'..=b'Z' {
        let drive = format!("{}:", letter as char);
        let drive_w = wide(&drive);
        let len = unsafe { QueryDosDeviceW(PCWSTR(drive_w.as_ptr()), Some(&mut buf)) } as usize;
        if len > 0 {
            let first_nul = buf[..len.min(buf.len())]
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(len.min(buf.len()));
            let nt_dev = String::from_utf16_lossy(&buf[..first_nul])
                .trim_end_matches('\\')
                .to_lowercase();
            if !nt_dev.is_empty() {
                map.push((nt_dev, drive));
            }
        }
    }
    map.push((r"\device\mup".to_string(), r"\\".to_string()));
    map.push((r"\device\lanmanredirector".to_string(), r"\\".to_string()));
    map.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    map
}

#[derive(Debug, Clone)]
struct ProcessQuickMeta {
    raw_name: String,
    name: String,
    exe_path: Option<String>,
    icon_key: Option<String>,
    is_critical: bool,
    is_ppl: bool,
    is_self_protected: bool,
}

fn query_exe_path_for_handle(proc_h: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            proc_h,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
    };
    if !ok || len == 0 {
        return None;
    }
    let raw = String::from_utf16_lossy(&buf[..len as usize]);
    let clean = clean_display_windows_path(&raw);
    (!clean.is_empty()).then_some(clean)
}

fn snapshot_process_names() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return map;
        };
        let _guard = OwnedWinHandle::from_raw(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let nul = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let raw = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                if entry.th32ProcessID != 0 {
                    map.insert(entry.th32ProcessID, raw);
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
    }
    map
}

fn resolve_process_meta(
    pid: u32,
    snap_names: &HashMap<u32, String>,
    cache: &mut HashMap<u32, ProcessQuickMeta>,
    protected_pids: &[u32],
    hint_app_name: Option<&str>,
) -> ProcessQuickMeta {
    if let Some(existing) = cache.get(&pid) {
        return existing.clone();
    }
    let mut raw_name = snap_names.get(&pid).cloned().unwrap_or_default();
    let mut exe_path: Option<String> = None;
    let mut is_ppl = false;

    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            if let Some(guard) = OwnedWinHandle::from_raw(h) {
                exe_path = query_exe_path_for_handle(guard.raw());
                is_ppl = elevated_helper::query_process_is_ppl_safe(guard.raw());
            }
        }
    }

    if raw_name.is_empty() {
        if pid == 4 {
            raw_name = "System".to_string();
        } else if let Some(ref p) = exe_path {
            if let Some(fname) = Path::new(p).file_name().and_then(|s| s.to_str()) {
                raw_name = fname.to_string();
            }
        }
    }

    let name = match hint_app_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(h) if !h.eq_ignore_ascii_case("unknown") => h.to_string(),
        _ => friendly_name_from_raw(&raw_name, pid),
    };
    let icon_key = exe_path.as_deref().map(icon_cache::path_icon_key);
    let is_critical = pid == 4 || is_critical_os_process(&raw_name) || is_critical_os_process(&name);
    let is_self_protected = is_self_protected_pid(pid, protected_pids);

    let meta = ProcessQuickMeta {
        raw_name,
        name,
        exe_path,
        icon_key,
        is_critical,
        is_ppl,
        is_self_protected,
    };
    cache.insert(pid, meta.clone());
    meta
}

fn holder_from_meta(
    pid: u32,
    meta: &ProcessQuickMeta,
    lock_kind: &str,
    matched_resource: String,
    protocol: Option<String>,
    local_address: Option<String>,
    socket_state: Option<String>,
) -> LockHolder {
    LockHolder {
        pid,
        name: meta.name.clone(),
        raw_name: meta.raw_name.clone(),
        exe_path: meta.exe_path.clone(),
        icon_key: meta.icon_key.clone(),
        lock_kind: lock_kind.to_string(),
        matched_resources: if matched_resource.is_empty() {
            Vec::new()
        } else {
            vec![matched_resource]
        },
        handle_count: 1,
        protocol,
        local_address,
        socket_state,
        is_critical: meta.is_critical,
        is_ppl: meta.is_ppl,
        is_self_protected: meta.is_self_protected,
        has_visible_window: false,
        hwnd: None,
    }
}

// ======================= RESTART MANAGER FILE LOCK SCAN =======================

fn scan_locks_restart_manager(
    target_dos: &str,
    snap_names: &HashMap<u32, String>,
    meta_cache: &mut HashMap<u32, ProcessQuickMeta>,
    protected_pids: &[u32],
) -> Vec<LockHolder> {
    let mut holders = Vec::new();
    let file_w = wide(target_dos);

    unsafe {
        let mut session: u32 = 0;
        let mut session_key = vec![0u16; (CCH_RM_SESSION_KEY as usize) + 1];
        let rc = RmStartSession(&mut session, 0, PWSTR(session_key.as_mut_ptr()));
        if rc != ERROR_SUCCESS {
            return holders;
        }
        let _guard = RmSessionGuard(session);

        let files = [PCWSTR(file_w.as_ptr())];
        let reg_rc = RmRegisterResources(session, Some(&files), None, None);
        if reg_rc != ERROR_SUCCESS {
            return holders;
        }

        let mut needed: u32 = 0;
        let mut count: u32 = 0;
        let mut reboot_reasons: u32 = 0;
        let first_rc = RmGetList(session, &mut needed, &mut count, None, &mut reboot_reasons);
        if first_rc != ERROR_MORE_DATA || needed == 0 {
            return holders;
        }

        let mut infos = vec![RM_PROCESS_INFO::default(); (needed as usize).saturating_add(8)];
        for _ in 0..3 {
            count = infos.len() as u32;
            let list_rc = RmGetList(
                session,
                &mut needed,
                &mut count,
                Some(infos.as_mut_ptr()),
                &mut reboot_reasons,
            );
            if list_rc == ERROR_SUCCESS {
                for info in infos.iter().take(count as usize) {
                    let pid = info.Process.dwProcessId;
                    if pid == 0 {
                        continue;
                    }
                    let app_nul = info
                        .strAppName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(info.strAppName.len());
                    let app_hint = String::from_utf16_lossy(&info.strAppName[..app_nul]);
                    let meta = resolve_process_meta(
                        pid,
                        snap_names,
                        meta_cache,
                        protected_pids,
                        Some(&app_hint),
                    );
                    let holder = holder_from_meta(
                        pid,
                        &meta,
                        "restart_manager",
                        target_dos.to_string(),
                        None,
                        None,
                        None,
                    );
                    merge_lock_holders(&mut holders, holder);
                }
                break;
            }
            if list_rc == ERROR_MORE_DATA && needed > 0 {
                infos.resize((needed as usize).saturating_add(8), RM_PROCESS_INFO::default());
                continue;
            }
            break;
        }
    }

    holders
}

// ======================= IP HELPER TCP/UDP PORT-OWNER SCAN =======================

unsafe fn fetch_iphelper_table_aligned<F>(max_bytes: usize, mut query: F) -> Option<(Vec<u64>, usize)>
where
    F: FnMut(Option<*mut c_void>, &mut u32) -> u32,
{
    let mut size = 0u32;
    let rc0 = query(None, &mut size);
    if rc0 != ERROR_INSUFFICIENT_BUFFER.0 && rc0 != 0 {
        return None;
    }
    if size <= 4 || (size as usize) > max_bytes {
        return None;
    }
    for _ in 0..3 {
        let alloc_bytes = (size as usize).saturating_add(64).min(max_bytes);
        let words = alloc_bytes.div_ceil(std::mem::size_of::<u64>());
        let mut buf = vec![0u64; words];
        let byte_cap = words * std::mem::size_of::<u64>();
        let mut actual = byte_cap as u32;
        let rc = query(Some(buf.as_mut_ptr() as *mut c_void), &mut actual);
        if rc == 0 {
            let valid = if actual > 0 && (actual as usize) <= byte_cap {
                actual as usize
            } else {
                byte_cap
            };
            return Some((buf, valid));
        }
        if rc == ERROR_INSUFFICIENT_BUFFER.0 && actual > size && (actual as usize) <= max_bytes {
            size = actual;
            continue;
        }
        break;
    }
    None
}

pub fn scan_port_owners(target_port: u16, protected_pids: &[u32]) -> Vec<LockHolder> {
    const AF_INET_U32: u32 = 2;
    const AF_INET6_U32: u32 = 23;

    let snap_names = snapshot_process_names();
    let mut meta_cache: HashMap<u32, ProcessQuickMeta> = HashMap::new();
    let mut holders: Vec<LockHolder> = Vec::new();

    unsafe {
        // TCP IPv4
        if let Some((buf, valid_len)) =
            fetch_iphelper_table_aligned(MAX_IPHELPER_TABLE_BYTES, |ptr, sz| {
                GetExtendedTcpTable(ptr, sz, false, AF_INET_U32, TCP_TABLE_OWNER_PID_ALL, 0)
            })
        {
            let base = buf.as_ptr() as *const u8;
            let count = *(base as *const u32) as usize;
            let row_sz = std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
            let max_rows = valid_len.saturating_sub(4) / row_sz;
            for i in 0..count.min(max_rows) {
                let row = &*(base.add(4 + i * row_sz) as *const MIB_TCPROW_OWNER_PID);
                if decode_iphelper_port(row.dwLocalPort) != target_port {
                    continue;
                }
                let pid = row.dwOwningPid;
                if pid == 0 {
                    continue;
                }
                let ip = Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes());
                let addr = format!("{ip}:{target_port}");
                let state = tcp_state_label(row.dwState).map(str::to_string);
                let res_label = match &state {
                    Some(st) => format!("TCP {addr} ({st})"),
                    None => format!("TCP {addr}"),
                };
                let meta = resolve_process_meta(pid, &snap_names, &mut meta_cache, protected_pids, None);
                merge_lock_holders(
                    &mut holders,
                    holder_from_meta(
                        pid,
                        &meta,
                        "tcp_port",
                        res_label,
                        Some("TCP".to_string()),
                        Some(addr),
                        state,
                    ),
                );
            }
        }

        // TCP IPv6
        if let Some((buf, valid_len)) =
            fetch_iphelper_table_aligned(MAX_IPHELPER_TABLE_BYTES, |ptr, sz| {
                GetExtendedTcpTable(ptr, sz, false, AF_INET6_U32, TCP_TABLE_OWNER_PID_ALL, 0)
            })
        {
            let base = buf.as_ptr() as *const u8;
            let count = *(base as *const u32) as usize;
            let row_sz = std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>();
            let max_rows = valid_len.saturating_sub(4) / row_sz;
            for i in 0..count.min(max_rows) {
                let row = &*(base.add(4 + i * row_sz) as *const MIB_TCP6ROW_OWNER_PID);
                if decode_iphelper_port(row.dwLocalPort) != target_port {
                    continue;
                }
                let pid = row.dwOwningPid;
                if pid == 0 {
                    continue;
                }
                let ip = Ipv6Addr::from(row.ucLocalAddr);
                let addr = format!("[{ip}]:{target_port}");
                let state = tcp_state_label(row.dwState).map(str::to_string);
                let res_label = match &state {
                    Some(st) => format!("TCP {addr} ({st})"),
                    None => format!("TCP {addr}"),
                };
                let meta = resolve_process_meta(pid, &snap_names, &mut meta_cache, protected_pids, None);
                merge_lock_holders(
                    &mut holders,
                    holder_from_meta(
                        pid,
                        &meta,
                        "tcp_port",
                        res_label,
                        Some("TCP".to_string()),
                        Some(addr),
                        state,
                    ),
                );
            }
        }

        // UDP IPv4
        if let Some((buf, valid_len)) =
            fetch_iphelper_table_aligned(MAX_IPHELPER_TABLE_BYTES, |ptr, sz| {
                GetExtendedUdpTable(ptr, sz, false, AF_INET_U32, UDP_TABLE_OWNER_PID, 0)
            })
        {
            let base = buf.as_ptr() as *const u8;
            let count = *(base as *const u32) as usize;
            let row_sz = std::mem::size_of::<MIB_UDPROW_OWNER_PID>();
            let max_rows = valid_len.saturating_sub(4) / row_sz;
            for i in 0..count.min(max_rows) {
                let row = &*(base.add(4 + i * row_sz) as *const MIB_UDPROW_OWNER_PID);
                if decode_iphelper_port(row.dwLocalPort) != target_port {
                    continue;
                }
                let pid = row.dwOwningPid;
                if pid == 0 {
                    continue;
                }
                let ip = Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes());
                let addr = format!("{ip}:{target_port}");
                let res_label = format!("UDP {addr}");
                let meta = resolve_process_meta(pid, &snap_names, &mut meta_cache, protected_pids, None);
                merge_lock_holders(
                    &mut holders,
                    holder_from_meta(
                        pid,
                        &meta,
                        "udp_port",
                        res_label,
                        Some("UDP".to_string()),
                        Some(addr),
                        None,
                    ),
                );
            }
        }

        // UDP IPv6
        if let Some((buf, valid_len)) =
            fetch_iphelper_table_aligned(MAX_IPHELPER_TABLE_BYTES, |ptr, sz| {
                GetExtendedUdpTable(ptr, sz, false, AF_INET6_U32, UDP_TABLE_OWNER_PID, 0)
            })
        {
            let base = buf.as_ptr() as *const u8;
            let count = *(base as *const u32) as usize;
            let row_sz = std::mem::size_of::<MIB_UDP6ROW_OWNER_PID>();
            let max_rows = valid_len.saturating_sub(4) / row_sz;
            for i in 0..count.min(max_rows) {
                let row = &*(base.add(4 + i * row_sz) as *const MIB_UDP6ROW_OWNER_PID);
                if decode_iphelper_port(row.dwLocalPort) != target_port {
                    continue;
                }
                let pid = row.dwOwningPid;
                if pid == 0 {
                    continue;
                }
                let ip = Ipv6Addr::from(row.ucLocalAddr);
                let addr = format!("[{ip}]:{target_port}");
                let res_label = format!("UDP {addr}");
                let meta = resolve_process_meta(pid, &snap_names, &mut meta_cache, protected_pids, None);
                merge_lock_holders(
                    &mut holders,
                    holder_from_meta(
                        pid,
                        &meta,
                        "udp_port",
                        res_label,
                        Some("UDP".to_string()),
                        Some(addr),
                        None,
                    ),
                );
            }
        }
    }

    sort_lock_holders(&mut holders);
    holders
}

// ======================= PIPE-SAFE KERNEL HANDLE SCANNER =======================

#[repr(C)]
struct NtUnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

#[repr(C)]
struct SystemHandleInformationExHeader {
    number_of_handles: usize,
    reserved: usize,
}

#[repr(C)]
struct SystemHandleTableEntryInfoEx {
    object: usize,
    unique_process_id: usize,
    handle_value: usize,
    granted_access: u32,
    creator_back_trace_index: u16,
    object_type_index: u16,
    handle_attributes: u32,
    reserved: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<NtUnicodeString>() == 16);
    assert!(std::mem::size_of::<SystemHandleInformationExHeader>() == 16);
    assert!(std::mem::size_of::<SystemHandleTableEntryInfoEx>() == 40);
};

type NtQuerySystemInformationFn =
    unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;
type NtQueryObjectFn = unsafe extern "system" fn(HANDLE, u32, *mut c_void, u32, *mut u32) -> i32;

struct NtApi {
    query_system_info: NtQuerySystemInformationFn,
    query_object: NtQueryObjectFn,
}

fn resolve_nt_api() -> Option<NtApi> {
    unsafe {
        let ntdll_w = wide("ntdll.dll");
        let hmod = GetModuleHandleW(PCWSTR(ntdll_w.as_ptr()))
            .or_else(|_| LoadLibraryW(PCWSTR(ntdll_w.as_ptr())))
            .ok()?;
        let qsi_name = CString::new("NtQuerySystemInformation").ok()?;
        let qo_name = CString::new("NtQueryObject").ok()?;
        let qsi_ptr = GetProcAddress(hmod, PCSTR(qsi_name.as_ptr() as *const u8))?;
        let qo_ptr = GetProcAddress(hmod, PCSTR(qo_name.as_ptr() as *const u8))?;
        Some(NtApi {
            query_system_info: std::mem::transmute::<_, NtQuerySystemInformationFn>(qsi_ptr),
            query_object: std::mem::transmute::<_, NtQueryObjectFn>(qo_ptr),
        })
    }
}

/// Queries `NtQueryObject(ObjectNameInformation)` on a duplicated handle ONLY after verifying
/// `GetFileType(h) == FILE_TYPE_DISK`, always taking ownership of `h` and closing it before return.
fn query_disk_handle_nt_name_owned(
    handle_raw: isize,
    query_object: NtQueryObjectFn,
    buf: &mut Vec<u64>,
) -> Option<String> {
    let owned = OwnedWinHandle::from_raw(HANDLE(handle_raw as *mut c_void))?;
    let file_type = unsafe { GetFileType(owned.raw()) };
    if file_type != FILE_TYPE_DISK {
        return None;
    }

    if buf.len() < 512 {
        buf.resize(512, 0);
    }

    for _ in 0..3 {
        let byte_cap = buf.len() * std::mem::size_of::<u64>();
        let mut ret_len: u32 = 0;
        let status = unsafe {
            query_object(
                owned.raw(),
                OBJECT_NAME_INFORMATION,
                buf.as_mut_ptr() as *mut c_void,
                byte_cap as u32,
                &mut ret_len,
            )
        };
        if status >= 0 {
            if byte_cap < std::mem::size_of::<NtUnicodeString>() {
                return None;
            }
            let us = unsafe { &*(buf.as_ptr() as *const NtUnicodeString) };
            if us.length == 0 || us.buffer.is_null() {
                return None;
            }
            let char_len = (us.length as usize) / 2;
            let buf_start = buf.as_ptr() as usize;
            let buf_end = buf_start.saturating_add(byte_cap);
            let str_start = us.buffer as usize;
            let str_end = str_start.saturating_add(char_len.saturating_mul(2));
            if str_start < buf_start || str_end > buf_end {
                return None;
            }
            let slice = unsafe { std::slice::from_raw_parts(us.buffer, char_len) };
            let name = String::from_utf16_lossy(slice);
            return (!name.is_empty()).then_some(name);
        }
        if status == STATUS_INFO_LENGTH_MISMATCH
            || status == STATUS_BUFFER_OVERFLOW
            || status == STATUS_BUFFER_TOO_SMALL
        {
            let next_bytes = (ret_len as usize)
                .saturating_add(512)
                .max(byte_cap.saturating_mul(2))
                .min(64 * 1024);
            buf.resize(next_bytes.div_ceil(std::mem::size_of::<u64>()), 0);
            continue;
        }
        break;
    }
    None
}

struct NameWorkerSlot {
    req: Option<(u64, isize)>,
    resp: Option<(u64, Option<String>)>,
    thread_id: u32,
    stop: bool,
}

/// Dedicated worker thread executing `GetFileType` + `NtQueryObject(ObjectNameInformation)` with
/// `<= 25 ms` bounded wait and `CancelSynchronousIo` interruption to prevent synchronous named-pipe
/// kernel deadlocks. Takes ownership of every duplicated handle so handles never leak or race.
struct PipeSafeNameResolver {
    query_object: NtQueryObjectFn,
    slot: Arc<(Mutex<NameWorkerSlot>, Condvar)>,
    worker_thread_handle: Option<OwnedWinHandle>,
    worker_alive: bool,
    next_req_id: u64,
    respawn_count: u32,
}

impl PipeSafeNameResolver {
    fn new(query_object: NtQueryObjectFn) -> Self {
        let mut this = Self {
            query_object,
            slot: Arc::new((
                Mutex::new(NameWorkerSlot {
                    req: None,
                    resp: None,
                    thread_id: 0,
                    stop: false,
                }),
                Condvar::new(),
            )),
            worker_thread_handle: None,
            worker_alive: false,
            next_req_id: 0,
            respawn_count: 0,
        };
        this.spawn_worker();
        this
    }

    fn spawn_worker(&mut self) {
        self.worker_alive = false;
        self.worker_thread_handle = None;

        let slot = Arc::new((
            Mutex::new(NameWorkerSlot {
                req: None,
                resp: None,
                thread_id: 0,
                stop: false,
            }),
            Condvar::new(),
        ));
        let slot_bg = Arc::clone(&slot);
        let qo = self.query_object;
        let spawned = std::thread::Builder::new()
            .name("prismbar-lock-name-worker".to_string())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                {
                    let (lk, cv) = &*slot_bg;
                    let mut g = lk.lock().unwrap_or_else(|e| e.into_inner());
                    g.thread_id = tid;
                    cv.notify_all();
                }

                let mut reusable_buf: Vec<u64> = vec![0u64; 1024];
                loop {
                    let job = {
                        let (lk, cv) = &*slot_bg;
                        let mut g = lk.lock().unwrap_or_else(|e| e.into_inner());
                        while g.req.is_none() && !g.stop {
                            g = cv.wait(g).unwrap_or_else(|e| e.into_inner());
                        }
                        if g.stop && g.req.is_none() {
                            break;
                        }
                        g.req.take()
                    };
                    if let Some((req_id, handle_raw)) = job {
                        let result = query_disk_handle_nt_name_owned(handle_raw, qo, &mut reusable_buf);
                        let (lk, cv) = &*slot_bg;
                        let mut g = lk.lock().unwrap_or_else(|e| e.into_inner());
                        if !g.stop {
                            g.resp = Some((req_id, result));
                            cv.notify_all();
                        } else {
                            break;
                        }
                    }
                }
            });

        if spawned.is_err() {
            return;
        }

        // Wait briefly for worker thread ID so we can acquire its handle for CancelSynchronousIo
        let tid = {
            let (lk, cv) = &*slot;
            let mut g = lk.lock().unwrap_or_else(|e| e.into_inner());
            let start = Instant::now();
            while g.thread_id == 0 && start.elapsed() < Duration::from_millis(120) {
                let (ng, _) = cv
                    .wait_timeout(g, Duration::from_millis(30))
                    .unwrap_or_else(|e| e.into_inner());
                g = ng;
            }
            if g.thread_id == 0 {
                g.stop = true;
                cv.notify_all();
            }
            g.thread_id
        };

        self.slot = slot;
        if tid != 0 {
            self.worker_alive = true;
            self.worker_thread_handle = unsafe {
                OpenThread(THREAD_TERMINATE | THREAD_SYNCHRONIZE, false, tid)
                    .ok()
                    .and_then(OwnedWinHandle::from_raw)
            };
        }
    }

    fn resolve_handle_owned(&mut self, dup_handle: OwnedWinHandle, max_wait: Duration) -> Option<String> {
        if !self.worker_alive {
            // Drop `dup_handle` cleanly without stalling or leaking kernel handles
            return None;
        }

        let handle_raw = dup_handle.raw().0 as isize;
        // Transfer handle ownership strictly to the worker (so Drop here does NOT double-close).
        std::mem::forget(dup_handle);

        self.next_req_id = self.next_req_id.saturating_add(1);
        let req_id = self.next_req_id;

        {
            let (lk, cv) = &*self.slot;
            let mut g = lk.lock().unwrap_or_else(|e| e.into_inner());
            g.resp = None;
            g.req = Some((req_id, handle_raw));
            cv.notify_one();
        }

        let wait_limit = max_wait.min(Duration::from_millis(HANDLE_NAME_WAIT_MS));
        let deadline = Instant::now() + wait_limit;

        {
            let (lk, cv) = &*self.slot;
            let mut g = lk.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some((rid, res)) = g.resp.take() {
                    if rid == req_id {
                        return res;
                    }
                }
                let rem = deadline.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    break;
                }
                let (ng, timeout_res) = cv
                    .wait_timeout(g, rem)
                    .unwrap_or_else(|e| e.into_inner());
                g = ng;
                if timeout_res.timed_out() {
                    if let Some((rid, res)) = g.resp.take() {
                        if rid == req_id {
                            return res;
                        }
                    }
                    break;
                }
            }
        }

        // Timed out — likely blocked on a synchronous named pipe! Abort syscall with CancelSynchronousIo.
        if let Some(ref th) = self.worker_thread_handle {
            unsafe {
                let _ = CancelSynchronousIo(th.raw());
            }
        }

        // Brief grace wait for worker to exit the canceled kernel call cleanly
        let grace_deadline = Instant::now() + Duration::from_millis(HANDLE_CANCEL_GRACE_MS);
        let mut recovered = false;
        {
            let (lk, cv) = &*self.slot;
            let mut g = lk.lock().unwrap_or_else(|e| e.into_inner());
            while Instant::now() < grace_deadline {
                if let Some((rid, _)) = g.resp.take() {
                    if rid == req_id {
                        recovered = true;
                        break;
                    }
                }
                let rem = grace_deadline.saturating_duration_since(Instant::now());
                let (ng, _) = cv
                    .wait_timeout(g, rem)
                    .unwrap_or_else(|e| e.into_inner());
                g = ng;
            }
            if !recovered {
                // Detach stuck worker (it owns & will close dup_handle if it ever unblocks)
                g.stop = true;
                cv.notify_all();
            }
        }

        if !recovered {
            self.worker_alive = false;
            self.worker_thread_handle = None;
            if self.respawn_count < 16 {
                self.respawn_count += 1;
                self.spawn_worker();
            }
        }
        None
    }
}

impl Drop for PipeSafeNameResolver {
    fn drop(&mut self) {
        let (lk, cv) = &*self.slot;
        let mut g = lk.lock().unwrap_or_else(|e| e.into_inner());
        g.stop = true;
        cv.notify_all();
    }
}

/// Captures `SystemExtendedHandleInformation (64)` into an 8-byte aligned `Vec<u64>` buffer.
fn query_extended_handle_table(
    query_system_info: NtQuerySystemInformationFn,
) -> Option<(Vec<u64>, usize)> {
    let mut buf_bytes: usize = 4 * 1024 * 1024;
    let mut buf: Vec<u64> = Vec::new();
    let mut ret_len: u32 = 0;

    for _ in 0..8 {
        let words = buf_bytes.div_ceil(std::mem::size_of::<u64>());
        buf.resize(words, 0);
        let byte_cap = words * std::mem::size_of::<u64>();
        let status = unsafe {
            query_system_info(
                SYSTEM_EXTENDED_HANDLE_INFORMATION,
                buf.as_mut_ptr() as *mut c_void,
                byte_cap as u32,
                &mut ret_len,
            )
        };
        if status >= 0 {
            let valid = if (ret_len as usize) > 0 && (ret_len as usize) <= byte_cap {
                ret_len as usize
            } else {
                byte_cap
            };
            return Some((buf, valid));
        }
        if status == STATUS_INFO_LENGTH_MISMATCH
            || status == STATUS_BUFFER_OVERFLOW
            || status == STATUS_BUFFER_TOO_SMALL
        {
            let next = (ret_len as usize)
                .saturating_add(1024 * 1024)
                .max(buf_bytes.saturating_mul(2))
                .min(MAX_HANDLE_SNAPSHOT_BYTES);
            if next <= buf_bytes {
                break;
            }
            buf_bytes = next;
            continue;
        }
        break;
    }
    None
}

/// Opens a benign read-only handle to the current executable solely to resolve the kernel
/// `File` `object_type_index` dynamically from `SystemExtendedHandleInformation (64)`.
fn open_benign_file_probe() -> Option<OwnedWinHandle> {
    let exe = std::env::current_exe().ok()?;
    let exe_w = wide(&exe.to_string_lossy());
    unsafe {
        let h = CreateFileW(
            PCWSTR(exe_w.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            HANDLE::default(),
        )
        .ok()?;
        OwnedWinHandle::from_raw(h)
    }
}

/// Runs a complete, cancelable, streaming Lock & Port Inspector scan bounded by `timeout_ms` (`500..=8000 ms`).
/// Emits incremental `LockScanProgressEvent` updates via `emit` and always finishes with a terminal
/// `done: true` frame (normal completion, `canceled: true`, `timed_out: true`, or `error: Some(...)`).
pub fn run_lock_scan_streaming<F>(
    scan_id: u64,
    target: LockTarget,
    timeout_ms: Option<u32>,
    cancel_flag: &AtomicBool,
    protected_pids: &[u32],
    mut emit: F,
) where
    F: FnMut(LockScanProgressEvent),
{
    let started_at = Instant::now();
    let clamped_timeout = clamp_scan_timeout_ms(timeout_ms);
    let deadline = started_at + Duration::from_millis(clamped_timeout as u64);
    let normalized_target = format_normalized_target(&target);
    let elevated_scan = is_current_process_elevated();

    let make_event = |done: bool,
                      timed_out: bool,
                      canceled: bool,
                      partial_due_to_permissions: bool,
                      progress_pct: u8,
                      scanned_handles: u32,
                      phase: &str,
                      holders: &[LockHolder],
                      error: Option<String>| LockScanProgressEvent {
        scan_id,
        target: target.clone(),
        normalized_target: normalized_target.clone(),
        done,
        timed_out,
        canceled,
        elevated_scan,
        partial_due_to_permissions,
        progress_pct,
        elapsed_ms: started_at.elapsed().as_millis() as u64,
        scanned_handles,
        phase: phase.to_string(),
        holders: holders.to_vec(),
        error,
    };

    if cancel_flag.load(Ordering::Acquire) {
        emit(make_event(true, false, true, false, 0, 0, "canceled", &[], None));
        return;
    }

    match &target {
        LockTarget::Port(port) => {
            if *port == 0 {
                emit(make_event(
                    true,
                    false,
                    false,
                    false,
                    100,
                    0,
                    "error",
                    &[],
                    Some("Укажите корректный номер порта от 1 до 65535".to_string()),
                ));
                return;
            }
            emit(make_event(false, false, false, false, 20, 0, "ports", &[], None));
            let holders = scan_port_owners(*port, protected_pids);
            if cancel_flag.load(Ordering::Acquire) {
                emit(make_event(true, false, true, false, 100, 0, "canceled", &holders, None));
                return;
            }
            emit(make_event(true, false, false, false, 100, 0, "done", &holders, None));
        }
        LockTarget::Path(raw_path) => {
            let clean_path = clean_display_windows_path(raw_path);
            if clean_path.is_empty() {
                emit(make_event(
                    true,
                    false,
                    false,
                    false,
                    100,
                    0,
                    "error",
                    &[],
                    Some("Укажите путь к файлу, папке или :порт (например, :3000)".to_string()),
                ));
                return;
            }

            let meta_res = std::fs::metadata(&clean_path);
            let target_is_dir = match meta_res {
                Ok(m) => m.is_dir(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    emit(make_event(
                        true,
                        false,
                        false,
                        false,
                        100,
                        0,
                        "error",
                        &[],
                        Some(format!("Указанный путь не найден: {clean_path}")),
                    ));
                    return;
                }
                Err(_) => Path::new(&clean_path).is_dir(),
            };

            let canonical_target = std::fs::canonicalize(&clean_path)
                .ok()
                .map(|p| clean_display_windows_path(&p.to_string_lossy()))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| clean_path.clone());

            emit(make_event(false, false, false, false, 6, 0, "init", &[], None));

            let _se_debug = enable_se_debug_privilege();
            let snap_names = snapshot_process_names();
            let mut meta_cache: HashMap<u32, ProcessQuickMeta> = HashMap::new();
            let mut holders: Vec<LockHolder> = Vec::new();
            let device_map = build_nt_device_map();
            let mut partial_due_to_permissions = !elevated_scan;
            let mut scanned_handles: u32 = 0;

            // Phase 1: Restart Manager (fast ~15 ms native lock detection for single files)
            if !target_is_dir {
                emit(make_event(
                    false,
                    false,
                    false,
                    partial_due_to_permissions,
                    12,
                    0,
                    "restart_manager",
                    &holders,
                    None,
                ));
                let rm_holders = scan_locks_restart_manager(
                    &canonical_target,
                    &snap_names,
                    &mut meta_cache,
                    protected_pids,
                );
                for h in rm_holders {
                    merge_lock_holders(&mut holders, h);
                }
                if !holders.is_empty() {
                    sort_lock_holders(&mut holders);
                    emit(make_event(
                        false,
                        false,
                        false,
                        partial_due_to_permissions,
                        20,
                        0,
                        "handles",
                        &holders,
                        None,
                    ));
                }
            }

            if cancel_flag.load(Ordering::Acquire) {
                sort_lock_holders(&mut holders);
                emit(make_event(
                    true,
                    false,
                    true,
                    partial_due_to_permissions,
                    20,
                    0,
                    "canceled",
                    &holders,
                    None,
                ));
                return;
            }
            if Instant::now() >= deadline {
                sort_lock_holders(&mut holders);
                emit(make_event(
                    true,
                    true,
                    false,
                    partial_due_to_permissions,
                    100,
                    0,
                    "timeout",
                    &holders,
                    None,
                ));
                return;
            }

            // Phase 2A: Running process executable image path check (fast, detects running EXEs inside folders)
            let all_pids: Vec<u32> = snap_names.keys().copied().collect();
            for pid in all_pids {
                if pid <= 4 {
                    continue;
                }
                if cancel_flag.load(Ordering::Acquire) || Instant::now() >= deadline {
                    break;
                }
                let meta = resolve_process_meta(
                    pid,
                    &snap_names,
                    &mut meta_cache,
                    protected_pids,
                    None,
                );
                if let Some(ref exe) = meta.exe_path {
                    if let Some(matched) =
                        nt_path_matches_target(exe, &canonical_target, target_is_dir, &device_map)
                    {
                        merge_lock_holders(
                            &mut holders,
                            holder_from_meta(pid, &meta, "process_image", matched, None, None, None),
                        );
                    }
                }
            }

            // Phase 2B: Kernel Extended Handle Table (`SystemExtendedHandleInformation = 64`)
            #[cfg(target_pointer_width = "64")]
            {
                if let Some(nt_api) = resolve_nt_api() {
                    let own_pid = unsafe { GetCurrentProcessId() };
                    let probe_guard = open_benign_file_probe();
                    let probe_val = probe_guard.as_ref().map(|g| g.raw().0 as usize).unwrap_or(0);

                    if let Some((table_buf, valid_len)) =
                        query_extended_handle_table(nt_api.query_system_info)
                    {
                        // Close our own benign probe handle immediately after snapshot capture!
                        drop(probe_guard);

                        let hdr_sz = std::mem::size_of::<SystemHandleInformationExHeader>();
                        let ent_sz = std::mem::size_of::<SystemHandleTableEntryInfoEx>();
                        if valid_len >= hdr_sz {
                            let base_ptr = table_buf.as_ptr() as *const u8;
                            let hdr =
                                unsafe { &*(base_ptr as *const SystemHandleInformationExHeader) };
                            let max_entries = valid_len.saturating_sub(hdr_sz) / ent_sz;
                            let total_entries = hdr.number_of_handles.min(max_entries);
                            let entries = unsafe {
                                std::slice::from_raw_parts(
                                    base_ptr.add(hdr_sz) as *const SystemHandleTableEntryInfoEx,
                                    total_entries,
                                )
                            };

                            // Dynamically resolve exact kernel `File` object_type_index from our probe handle
                            let file_type_index = if probe_val != 0 {
                                entries
                                    .iter()
                                    .find(|e| {
                                        e.unique_process_id == own_pid as usize
                                            && e.handle_value == probe_val
                                    })
                                    .map(|e| e.object_type_index)
                            } else {
                                None
                            };

                            if let Some(file_type_idx) = file_type_index {
                                // Filter strictly to `File` handles & group by PID (>95% reduction!)
                                let mut by_pid: HashMap<u32, Vec<usize>> = HashMap::new();
                                let mut total_file_handles: usize = 0;
                                for e in entries {
                                    if e.object_type_index != file_type_idx {
                                        continue;
                                    }
                                    let pid = e.unique_process_id as u32;
                                    if pid <= 4 {
                                        continue;
                                    }
                                    // Never inspect or report PrismBar's own scan probe handle
                                    if pid == own_pid && e.handle_value == probe_val {
                                        continue;
                                    }
                                    by_pid.entry(pid).or_default().push(e.handle_value);
                                    total_file_handles += 1;
                                }

                                let mut resolver = PipeSafeNameResolver::new(nt_api.query_object);
                                let current_proc = unsafe { GetCurrentProcess() };
                                let mut last_emit = Instant::now();
                                let mut processed_file_handles: usize = 0;
                                let mut visited_pids: HashSet<u32> = HashSet::new();

                                // Sort PIDs deterministically (check non-critical user apps first for fastest hits!)
                                let mut pid_list: Vec<u32> = by_pid.keys().copied().collect();
                                pid_list.sort_unstable();

                                for pid in pid_list {
                                    if !visited_pids.insert(pid) {
                                        continue;
                                    }
                                    if cancel_flag.load(Ordering::Acquire) || Instant::now() >= deadline {
                                        break;
                                    }
                                    let Some(handle_vals) = by_pid.get(&pid) else {
                                        continue;
                                    };

                                    let proc_open = unsafe {
                                        OpenProcess(
                                            PROCESS_DUP_HANDLE | PROCESS_QUERY_LIMITED_INFORMATION,
                                            false,
                                            pid,
                                        )
                                    };
                                    let proc_guard = match proc_open {
                                        Ok(h) => match OwnedWinHandle::from_raw(h) {
                                            Some(g) => g,
                                            None => {
                                                processed_file_handles += handle_vals.len();
                                                continue;
                                            }
                                        },
                                        Err(_) => {
                                            if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
                                                partial_due_to_permissions = true;
                                            }
                                            processed_file_handles += handle_vals.len();
                                            continue;
                                        }
                                    };

                                    let mut found_in_pid = false;
                                    for &h_val in handle_vals {
                                        processed_file_handles += 1;
                                        scanned_handles = scanned_handles.saturating_add(1);

                                        if cancel_flag.load(Ordering::Acquire) {
                                            break;
                                        }
                                        let rem = deadline.saturating_duration_since(Instant::now());
                                        if rem.is_zero() {
                                            break;
                                        }

                                        let mut dup = HANDLE::default();
                                        let dup_ok = unsafe {
                                            DuplicateHandle(
                                                proc_guard.raw(),
                                                HANDLE(h_val as *mut c_void),
                                                current_proc,
                                                &mut dup,
                                                0,
                                                false,
                                                DUPLICATE_SAME_ACCESS,
                                            )
                                            .is_ok()
                                        };
                                        if !dup_ok {
                                            continue;
                                        }
                                        let Some(dup_guard) = OwnedWinHandle::from_raw(dup) else {
                                            continue;
                                        };

                                        if let Some(nt_name) =
                                            resolver.resolve_handle_owned(dup_guard, rem)
                                        {
                                            if let Some(matched_dos) = nt_path_matches_target(
                                                &nt_name,
                                                &canonical_target,
                                                target_is_dir,
                                                &device_map,
                                            ) {
                                                let meta = resolve_process_meta(
                                                    pid,
                                                    &snap_names,
                                                    &mut meta_cache,
                                                    protected_pids,
                                                    None,
                                                );
                                                merge_lock_holders(
                                                    &mut holders,
                                                    holder_from_meta(
                                                        pid,
                                                        &meta,
                                                        "file_handle",
                                                        matched_dos,
                                                        None,
                                                        None,
                                                        None,
                                                    ),
                                                );
                                                found_in_pid = true;
                                            }
                                        }

                                        if last_emit.elapsed()
                                            >= Duration::from_millis(PROGRESS_EMIT_INTERVAL_MS)
                                        {
                                            let frac = if total_file_handles > 0 {
                                                (processed_file_handles as f64
                                                    / total_file_handles as f64)
                                                    .clamp(0.0, 1.0)
                                            } else {
                                                1.0
                                            };
                                            let pct = (20.0 + frac * 76.0).round() as u8;
                                            sort_lock_holders(&mut holders);
                                            emit(make_event(
                                                false,
                                                false,
                                                false,
                                                partial_due_to_permissions,
                                                pct.min(96),
                                                scanned_handles,
                                                "handles",
                                                &holders,
                                                None,
                                            ));
                                            last_emit = Instant::now();
                                        }
                                    }

                                    if found_in_pid
                                        && last_emit.elapsed() >= Duration::from_millis(60)
                                    {
                                        let frac = if total_file_handles > 0 {
                                            (processed_file_handles as f64
                                                / total_file_handles as f64)
                                                .clamp(0.0, 1.0)
                                        } else {
                                            1.0
                                        };
                                        let pct = (20.0 + frac * 76.0).round() as u8;
                                        sort_lock_holders(&mut holders);
                                        emit(make_event(
                                            false,
                                            false,
                                            false,
                                            partial_due_to_permissions,
                                            pct.min(96),
                                            scanned_handles,
                                            "handles",
                                            &holders,
                                            None,
                                        ));
                                        last_emit = Instant::now();
                                    }
                                }
                            }
                        }
                    }
                }
            }

            sort_lock_holders(&mut holders);
            if cancel_flag.load(Ordering::Acquire) {
                emit(make_event(
                    true,
                    false,
                    true,
                    partial_due_to_permissions,
                    100,
                    scanned_handles,
                    "canceled",
                    &holders,
                    None,
                ));
                return;
            }
            if Instant::now() >= deadline {
                emit(make_event(
                    true,
                    true,
                    false,
                    partial_due_to_permissions,
                    100,
                    scanned_handles,
                    "timeout",
                    &holders,
                    None,
                ));
                return;
            }

            emit(make_event(
                true,
                false,
                false,
                partial_due_to_permissions,
                100,
                scanned_handles,
                "done",
                &holders,
                None,
            ));
        }
    }
}

/// Native file/folder picker for Lock Inspector (`rfd`). Caller must hold `ModalPickerGuard`.
pub fn pick_lock_target_dialog(kind: &str) -> Option<String> {
    if kind.trim().eq_ignore_ascii_case("folder") {
        rfd::FileDialog::new()
            .set_title("Выберите папку для проверки блокировок")
            .pick_folder()
            .map(|p| clean_display_windows_path(&p.to_string_lossy()))
    } else {
        rfd::FileDialog::new()
            .set_title("Выберите файл для проверки блокировок")
            .pick_file()
            .map(|p| clean_display_windows_path(&p.to_string_lossy()))
    }
}

// ======================= STORY 3.5: 4-SOURCE STARTUP MANAGER =======================

const REG_RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const REG_APPROVED_RUN_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const REG_APPROVED_RUN32_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32";
const REG_APPROVED_FOLDER_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
const REG_REGEDIT_APPLETS_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Applets\Regedit";

const MAX_STARTUP_ID_LEN: usize = 512;
const MAX_STARTUP_ARGS_LEN: usize = 4096;
const MAX_TASK_FOLDER_DEPTH: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupEntryId {
    FolderUser(String),
    FolderSystem(String),
    RegHkcu(String),
    RegHklm(String),
    RegHklm32(String),
    Task(String),
}

impl StartupEntryId {
    pub fn to_canonical_string(&self) -> String {
        match self {
            StartupEntryId::FolderUser(name) => format!("folder:user:{name}"),
            StartupEntryId::FolderSystem(name) => format!("folder:system:{name}"),
            StartupEntryId::RegHkcu(name) => format!("reg:hkcu:{name}"),
            StartupEntryId::RegHklm(name) => format!("reg:hklm:{name}"),
            StartupEntryId::RegHklm32(name) => format!("reg:hklm32:{name}"),
            StartupEntryId::Task(path) => format!("task:{path}"),
        }
    }

    pub fn is_system_scope(&self) -> bool {
        matches!(
            self,
            StartupEntryId::FolderSystem(_)
                | StartupEntryId::RegHklm(_)
                | StartupEntryId::RegHklm32(_)
        )
    }

    /// Strict `AD-11` §2 allow-list for Elevated Helper RPC (`ToggleSystemStartup` / `ManageSystemStartup`).
    pub fn is_allowed_in_helper(&self) -> bool {
        matches!(
            self,
            StartupEntryId::FolderSystem(_)
                | StartupEntryId::RegHklm(_)
                | StartupEntryId::RegHklm32(_)
                | StartupEntryId::Task(_)
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StartupEntry {
    pub id: String,
    pub name: String,
    /// `"folder"` | `"registry"` | `"task"`
    pub source_kind: String,
    /// `"user"` | `"system"`
    pub scope: String,
    /// `"user_folder"` | `"common_folder"` | `"hkcu_run"` | `"hklm_run"` | `"hklm_run32"` | `"task_scheduler"`
    pub source_detail: String,
    pub source_location: String,
    pub target_path: String,
    pub args: String,
    pub raw_command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_file_path: Option<String>,
    pub enabled: bool,
    pub is_new: bool,
    pub is_broken: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broken_reason: Option<String>,
    /// `"none"` (honest `—`) | `"low"` | `"medium"` | `"high"`
    pub impact_level: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_label: Option<String>,
    pub requires_elevation: bool,
    pub can_edit_args: bool,
    pub can_open_location: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StartupListSnapshot {
    pub entries: Vec<StartupEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_startup_folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub common_startup_folder: Option<String>,
    pub new_count: usize,
    pub broken_count: usize,
    pub baseline_initialized: bool,
    pub elevated_ready: bool,
    pub collected_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StartupActionResult {
    pub ok: bool,
    pub elevation_required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StartupCleanBrokenResult {
    pub ok: bool,
    pub cleaned_count: usize,
    pub cleaned_ids: Vec<String>,
    pub remaining_system_ids: Vec<String>,
    pub elevation_required: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupOpError {
    InvalidRequest(String),
    AccessDenied(String),
    NotFound(String),
    IoError(String),
}

impl StartupOpError {
    pub fn into_helper_error(self) -> HelperError {
        match self {
            StartupOpError::InvalidRequest(m) => HelperError::InvalidRequest(m),
            StartupOpError::AccessDenied(m) => HelperError::AccessDenied(m),
            StartupOpError::NotFound(m) | StartupOpError::IoError(m) => HelperError::IoError(m),
        }
    }

    pub fn into_action_result(self, entry_id: Option<String>) -> StartupActionResult {
        match self {
            StartupOpError::AccessDenied(msg) => StartupActionResult {
                ok: false,
                elevation_required: true,
                error_code: Some("access_denied".to_string()),
                message: msg,
                entry_id,
            },
            StartupOpError::InvalidRequest(msg) => StartupActionResult {
                ok: false,
                elevation_required: false,
                error_code: Some("invalid_request".to_string()),
                message: msg,
                entry_id,
            },
            StartupOpError::NotFound(msg) => StartupActionResult {
                ok: false,
                elevation_required: false,
                error_code: Some("not_found".to_string()),
                message: msg,
                entry_id,
            },
            StartupOpError::IoError(msg) => StartupActionResult {
                ok: false,
                elevation_required: false,
                error_code: Some("io_error".to_string()),
                message: msg,
                entry_id,
            },
        }
    }
}

// ======================= PURE STARTUP PARSERS & CODECS (`AD-7`) =======================

fn has_control_or_nul(s: &str) -> bool {
    s.bytes().any(|b| b == 0 || b < 0x20)
}

fn validate_single_segment_name(name: &str, label: &str) -> Result<String, String> {
    if name.is_empty() || name.trim().is_empty() {
        return Err(format!("Пустое имя записи ({label})"));
    }
    if name.len() > 255 || has_control_or_nul(name) {
        return Err(format!("Недопустимые символы в имени записи ({label})"));
    }
    if name == "."
        || name == ".."
        || name.contains("..")
        || name.contains('/')
        || name.contains('\\')
        || name.contains(':')
    {
        return Err(format!("Недопустимый путь или спецсимволы в имени ({label})"));
    }
    Ok(name.to_string())
}

fn validate_registry_value_name(name: &str) -> Result<String, String> {
    if name.is_empty() || name.trim().is_empty() {
        return Err("Пустое имя параметра реестра".to_string());
    }
    if name.len() > 255 || has_control_or_nul(name) {
        return Err("Недопустимые символы в имени параметра реестра".to_string());
    }
    if name.contains("..") || name.contains('/') || name.contains('\\') {
        return Err("Недопустимый путь в имени параметра реестра".to_string());
    }
    Ok(name.to_string())
}

fn validate_task_path(path: &str) -> Result<String, String> {
    if path.len() < 2 || path.len() > 384 || has_control_or_nul(path) {
        return Err("Некорректный путь задачи планировщика".to_string());
    }
    if !path.starts_with('\\') || path.ends_with('\\') || path.contains('/') || path.contains("..") {
        return Err("Путь задачи планировщика должен начинаться с '\\' и не содержать '..' или '/'".to_string());
    }
    if path.contains(r"\\") {
        return Err("Путь задачи планировщика содержит пустой сегмент".to_string());
    }
    for seg in path[1..].split('\\') {
        if seg.trim().is_empty() || seg == "." || seg == ".." {
            return Err("Некорректный сегмент пути задачи планировщика".to_string());
        }
    }
    Ok(path.to_string())
}

/// Strictly parses & validates a canonical Startup Entry ID, rejecting path traversal (`..`, `/`, `\`, `\0`).
pub fn parse_startup_entry_id(raw: &str) -> Result<StartupEntryId, String> {
    if raw.is_empty() || raw.len() > MAX_STARTUP_ID_LEN || has_control_or_nul(raw) {
        return Err("Некорректный идентификатор записи автозагрузки".to_string());
    }
    if let Some(name) = raw.strip_prefix("folder:user:") {
        return Ok(StartupEntryId::FolderUser(validate_single_segment_name(
            name,
            "папка пользователя",
        )?));
    }
    if let Some(name) = raw.strip_prefix("folder:system:") {
        return Ok(StartupEntryId::FolderSystem(validate_single_segment_name(
            name,
            "общая папка",
        )?));
    }
    if let Some(name) = raw.strip_prefix("reg:hkcu:") {
        return Ok(StartupEntryId::RegHkcu(validate_registry_value_name(name)?));
    }
    if let Some(name) = raw.strip_prefix("reg:hklm:") {
        return Ok(StartupEntryId::RegHklm(validate_registry_value_name(name)?));
    }
    if let Some(name) = raw.strip_prefix("reg:hklm32:") {
        return Ok(StartupEntryId::RegHklm32(validate_registry_value_name(
            name,
        )?));
    }
    if let Some(path) = raw.strip_prefix("task:") {
        return Ok(StartupEntryId::Task(validate_task_path(path)?));
    }
    Err("Неизвестный тип источника автозагрузки".to_string())
}

/// Decodes Windows `StartupApproved` 12-byte `REG_BINARY` value:
/// - Absent or empty => enabled (`true`)
/// - Even first byte (`(b[0] & 1) == 0`, e.g. `0x02`, `0x06`) => enabled (`true`)
/// - Odd first byte (`(b[0] & 1) == 1`, e.g. `0x03`, `0x07`) => disabled (`false`)
pub fn is_startup_approved_enabled(bytes: Option<&[u8]>) -> bool {
    match bytes {
        None | Some([]) => true,
        Some(b) => (b[0] & 1) == 0,
    }
}

/// Encodes native Windows 12-byte `StartupApproved` `REG_BINARY` payload:
/// - Enabled: `[0x02, 0..0]`
/// - Disabled: `[0x03, 0, 0, 0, <8-byte LE FILETIME>]`
pub fn encode_startup_approved_bytes(enabled: bool, filetime: u64) -> [u8; 12] {
    let mut out = [0u8; 12];
    if enabled {
        out[0] = 0x02;
    } else {
        out[0] = 0x03;
        out[4..12].copy_from_slice(&filetime.to_le_bytes());
    }
    out
}

/// Current UTC timestamp as Windows 100-nanosecond FILETIME since 1601-01-01.
pub fn current_windows_filetime() -> u64 {
    const UNIX_TO_WINDOWS_SECS: u64 = 11_644_473_600;
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs().saturating_add(UNIX_TO_WINDOWS_SECS);
    secs.saturating_mul(10_000_000)
        .saturating_add((dur.subsec_nanos() / 100) as u64)
}

/// Expands Windows `%VAR%` environment tokens using a custom case-insensitive lookup closure.
pub fn expand_windows_env_vars_with<F>(input: &str, lookup: F) -> String
where
    F: Fn(&str) -> Option<String>,
{
    if !input.contains('%') {
        return input.to_string();
    }
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + 32);
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let end = i + 1 + rel_end;
                if end > i + 1 {
                    let var_name: String = chars[i + 1..end].iter().collect();
                    if let Some(val) = lookup(&var_name) {
                        out.push_str(&val);
                        i = end + 1;
                        continue;
                    }
                }
                // Leave unmatched or `%%` literal
                out.push('%');
                i += 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// Expands Windows `%ENV%` tokens against the current process environment (case-insensitive).
pub fn expand_windows_env_vars(input: &str) -> String {
    if !input.contains('%') {
        return input.to_string();
    }
    let env_map: HashMap<String, String> = std::env::vars()
        .map(|(k, v)| (k.to_ascii_lowercase(), v))
        .collect();
    expand_windows_env_vars_with(input, |name| env_map.get(&name.to_ascii_lowercase()).cloned())
}

const KNOWN_EXEC_EXTENSIONS: &[&str] = &[
    ".exe", ".com", ".bat", ".cmd", ".msc", ".vbs", ".vbe", ".js", ".jse", ".wsf", ".ps1",
    ".lnk", ".cpl", ".scr", ".msi",
];

/// Splits a Windows Registry `Run` command line into `(executable, arguments)`.
/// Handles quoted paths (`"C:\Program Files\App\app.exe" --tray`) AND unquoted paths containing
/// spaces (`C:\Program Files\Vendor\App.exe --minimized`) accurately.
pub fn split_windows_command_line(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), String::new());
    }

    // Quoted executable path
    if let Some(after_open) = trimmed.strip_prefix('"') {
        if let Some(close_idx) = after_open.find('"') {
            let exe = after_open[..close_idx].trim().to_string();
            let args = after_open[close_idx + 1..].trim().to_string();
            return (exe, args);
        }
        return (after_open.trim().to_string(), String::new());
    }

    // No whitespace at all -> whole string is executable
    if !trimmed.chars().any(char::is_whitespace) {
        return (trimmed.to_string(), String::new());
    }

    // Unquoted path that may contain spaces: locate executable extension followed by EOL or whitespace
    let lower = trimmed.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut best_split: Option<usize> = None;
    for ext in KNOWN_EXEC_EXTENSIONS {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(ext) {
            let end_idx = search_from + rel + ext.len();
            let at_boundary = end_idx == bytes.len()
                || bytes
                    .get(end_idx)
                    .is_some_and(|b| b.is_ascii_whitespace());
            if at_boundary {
                best_split = match best_split {
                    None => Some(end_idx),
                    Some(prev) => Some(prev.min(end_idx)),
                };
                break;
            }
            search_from = end_idx;
        }
    }
    if let Some(split_idx) = best_split {
        let exe = trimmed[..split_idx].trim().to_string();
        let args = trimmed[split_idx..].trim().to_string();
        return (exe, args);
    }

    // Fallback: split at first whitespace
    if let Some(ws_idx) = trimmed.find(char::is_whitespace) {
        return (
            trimmed[..ws_idx].trim().to_string(),
            trimmed[ws_idx..].trim().to_string(),
        );
    }
    (trimmed.to_string(), String::new())
}

/// Reassembles a Windows Registry `Run` command line, quoting `exe` when it contains spaces.
pub fn format_windows_command_line(exe: &str, args: &str) -> String {
    let clean_exe = exe.trim().trim_matches('"').trim();
    let clean_args = args.trim();
    if clean_exe.is_empty() {
        return clean_args.to_string();
    }
    let quoted_exe = if clean_exe.chars().any(char::is_whitespace) {
        format!("\"{clean_exe}\"")
    } else {
        clean_exe.to_string()
    };
    if clean_args.is_empty() {
        quoted_exe
    } else {
        format!("{quoted_exe} {clean_args}")
    }
}

/// Parses an ISO-8601 Task Scheduler duration string (e.g. `PT30S`, `PT2M`, `PT1M30S`, `P1DT2H`)
/// into total seconds. Returns `None` for empty, zero (`PT0S`), or invalid values.
pub fn parse_iso_duration_secs(raw: &str) -> Option<u32> {
    let s = raw.trim().to_ascii_uppercase();
    let body = s.strip_prefix('P')?;
    if body.is_empty() {
        return None;
    }
    let mut in_time = false;
    let mut num_buf = String::new();
    let mut total: u64 = 0;

    for ch in body.chars() {
        if ch == 'T' {
            in_time = true;
            num_buf.clear();
            continue;
        }
        if ch.is_ascii_digit() {
            num_buf.push(ch);
            continue;
        }
        if num_buf.is_empty() {
            return None;
        }
        let val = num_buf.parse::<u64>().ok()?;
        num_buf.clear();
        match (in_time, ch) {
            (false, 'D') => total = total.saturating_add(val.saturating_mul(86_400)),
            (true, 'H') => total = total.saturating_add(val.saturating_mul(3_600)),
            (true, 'M') => total = total.saturating_add(val.saturating_mul(60)),
            (true, 'S') => total = total.saturating_add(val),
            _ => return None,
        }
    }

    if !num_buf.is_empty() || total == 0 {
        return None;
    }
    Some(total.min(u32::MAX as u64) as u32)
}

/// Formats a positive logon delay in concise Russian (`30 с`, `2 мин`, `1 мин 30 с`, `1 ч`).
pub fn format_delay_secs_ru(secs: u32) -> String {
    if secs < 60 {
        return format!("{secs} с");
    }
    if secs < 3600 {
        let mins = secs / 60;
        let rem = secs % 60;
        return if rem == 0 {
            format!("{mins} мин")
        } else {
            format!("{mins} мин {rem} с")
        };
    }
    let hours = secs / 3600;
    let rem_mins = (secs % 3600) / 60;
    if rem_mins == 0 {
        format!("{hours} ч")
    } else {
        format!("{hours} ч {rem_mins} мин")
    }
}

pub fn parse_iso_duration_delay_ru(raw: &str) -> Option<(u32, String)> {
    let secs = parse_iso_duration_secs(raw)?;
    Some((secs, format_delay_secs_ru(secs)))
}

fn friendly_startup_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Без имени".to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    for ext in [".lnk", ".exe", ".bat", ".cmd", ".vbs", ".ps1", ".url"] {
        if lower.ends_with(ext) && trimmed.len() > ext.len() {
            return trimmed[..trimmed.len() - ext.len()].to_string();
        }
    }
    trimmed.to_string()
}

fn is_skipped_startup_folder_file(file_name: &str) -> bool {
    let lc = file_name.trim().to_ascii_lowercase();
    lc.is_empty() || lc == "desktop.ini" || lc == "thumbs.db"
}

fn is_internal_windows_task_folder(folder_path: &str) -> bool {
    let lc = folder_path.trim().to_ascii_lowercase();
    lc == r"\microsoft\windows" || lc.starts_with(r"\microsoft\windows\")
}

fn split_task_folder_and_name(full_path: &str) -> Result<(String, String), String> {
    let validated = validate_task_path(full_path)?;
    if let Some(pos) = validated.rfind('\\') {
        let folder = if pos == 0 {
            "\\".to_string()
        } else {
            validated[..pos].to_string()
        };
        let name = validated[pos + 1..].to_string();
        if name.is_empty() {
            return Err("Пустое имя задачи планировщика".to_string());
        }
        Ok((folder, name))
    } else {
        Err("Некорректный путь задачи планировщика".to_string())
    }
}

// ======================= WIN32 REGISTRY, FOLDER, .LNK & TASK HELPERS =======================

struct OwnedRegKey(HKEY);

impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

struct CoTaskMemPwstrGuard(PWSTR);

impl Drop for CoTaskMemPwstrGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CoTaskMemFree(Some(self.0 .0.cast::<c_void>()));
            }
        }
    }
}

fn resolve_known_startup_folder(system_scope: bool) -> Option<String> {
    let guid = if system_scope {
        &FOLDERID_CommonStartup
    } else {
        &FOLDERID_Startup
    };
    unsafe {
        let pwstr = SHGetKnownFolderPath(guid, KNOWN_FOLDER_FLAG(0), HANDLE::default()).ok()?;
        let _guard = CoTaskMemPwstrGuard(pwstr);
        let raw = pwstr.to_string().ok()?;
        let clean = clean_display_windows_path(&raw);
        (!clean.is_empty()).then_some(clean)
    }
}

pub fn get_startup_folder_path(system_scope: bool) -> Result<String, String> {
    let folder = resolve_known_startup_folder(system_scope).ok_or_else(|| {
        if system_scope {
            "Общая папка автозагрузки недоступна".to_string()
        } else {
            "Папка автозагрузки пользователя не найдена".to_string()
        }
    })?;
    if !Path::new(&folder).exists() {
        if !system_scope {
            std::fs::create_dir_all(&folder)
                .map_err(|e| format!("Не удалось открыть папку автозагрузки: {e}"))?;
        } else {
            return Err("Общая папка автозагрузки не найдена на диске".to_string());
        }
    }
    Ok(folder)
}

fn search_windows_executable_path(name: &str) -> Option<String> {
    let name_w = wide(name);
    let ext_w = wide(".exe");
    let has_ext = Path::new(name).extension().is_some();
    let mut buf = vec![0u16; 1024];
    let len = unsafe {
        SearchPathW(
            PCWSTR::null(),
            PCWSTR(name_w.as_ptr()),
            if has_ext {
                PCWSTR::null()
            } else {
                PCWSTR(ext_w.as_ptr())
            },
            Some(&mut buf),
            None,
        )
    } as usize;
    if len > 0 && len < buf.len() {
        let found = clean_display_windows_path(&String::from_utf16_lossy(&buf[..len]));
        if !found.is_empty() && Path::new(&found).exists() {
            return Some(found);
        }
    }

    // Explicit %SystemRoot%\System32 & %SystemRoot% fallback for core OS binaries
    if let Ok(sys_root) = std::env::var("SystemRoot").or_else(|_| std::env::var("WINDIR")) {
        let candidates = if has_ext {
            vec![
                PathBuf::from(&sys_root).join("System32").join(name),
                PathBuf::from(&sys_root).join(name),
            ]
        } else {
            vec![
                PathBuf::from(&sys_root)
                    .join("System32")
                    .join(format!("{name}.exe")),
                PathBuf::from(&sys_root).join(format!("{name}.exe")),
            ]
        };
        for cand in candidates {
            if cand.exists() {
                return Some(clean_display_windows_path(&cand.to_string_lossy()));
            }
        }
    }
    None
}

/// Resolves and validates a Startup executable/target honestly without false `Битая запись` positives
/// on `%SystemRoot%` paths or bare Windows binaries (`ctfmon.exe`, `rundll32.exe`, `cmd.exe`, etc.).
/// Returns `(resolved_display_path, exists_on_disk, is_file_location_openable, broken_reason)`.
pub fn validate_startup_target(raw_target: &str) -> (String, bool, bool, Option<String>) {
    let trimmed = raw_target.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return (
            String::new(),
            false,
            false,
            Some("Пустой путь запуска".to_string()),
        );
    }

    let lc = trimmed.to_ascii_lowercase();
    if lc.starts_with("shell:") || lc.starts_with("ms-settings:") || lc.starts_with("http://") || lc.starts_with("https://") {
        return (trimmed.to_string(), true, false, None);
    }

    let expanded = expand_windows_env_vars(trimmed);
    let clean = clean_display_windows_path(&expanded);

    // Explicit filesystem path (drive letter or UNC or contains separator)
    if clean.contains('\\') || clean.contains(':') {
        let p = Path::new(&clean);
        if p.exists() {
            return (clean, true, true, None);
        }
        // Handle paths omitting `.exe` (e.g. `C:\Windows\System32\rundll32`)
        if p.extension().is_none() {
            let with_exe = format!("{clean}.exe");
            if Path::new(&with_exe).exists() {
                return (with_exe, true, true, None);
            }
        }
        return (
            clean,
            false,
            false,
            Some("Файл не найден на диске".to_string()),
        );
    }

    // Bare binary name (e.g. `ctfmon.exe`, `rundll32.exe`, `SecurityHealthSystray.exe`)
    if let Some(found) = search_windows_executable_path(&clean) {
        return (found, true, true, None);
    }

    (
        clean,
        false,
        false,
        Some("Исполняемый файл не найден в PATH или System32".to_string()),
    )
}

#[derive(Debug, Clone)]
struct ParsedLnkInfo {
    target_path: String,
    args: String,
    has_pidl_target: bool,
}

fn read_lnk_target_and_args(lnk_path: &Path) -> Result<ParsedLnkInfo, String> {
    let com = ComGuard::init_sta();
    if !com.is_usable() {
        return Err("Не удалось инициализировать COM для чтения ярлыка".to_string());
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("IShellLinkW init failed: {e}"))?;
        let persist: IPersistFile = link
            .cast()
            .map_err(|e| format!("IPersistFile cast failed: {e}"))?;
        let w = wide(&lnk_path.to_string_lossy());
        persist
            .Load(PCWSTR(w.as_ptr()), STGM(0))
            .map_err(|e| format!("Повреждённый ярлык .lnk: {e}"))?;

        let mut path_buf = [0u16; 1024];
        let mut fd = std::mem::zeroed();
        let mut target_path = String::new();
        if link
            .GetPath(&mut path_buf, &mut fd, SLGP_RAWPATH.0 as u32)
            .is_ok()
        {
            let len = path_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(path_buf.len());
            target_path = String::from_utf16_lossy(&path_buf[..len]).trim().to_string();
        }
        if target_path.is_empty() {
            let mut path_buf2 = [0u16; 1024];
            let mut fd2 = std::mem::zeroed();
            if link.GetPath(&mut path_buf2, &mut fd2, 0).is_ok() {
                let len = path_buf2
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(path_buf2.len());
                target_path = String::from_utf16_lossy(&path_buf2[..len]).trim().to_string();
            }
        }

        let mut args_buf = [0u16; 2048];
        let args = if link.GetArguments(&mut args_buf).is_ok() {
            let len = args_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(args_buf.len());
            String::from_utf16_lossy(&args_buf[..len]).trim().to_string()
        } else {
            String::new()
        };

        let mut has_pidl_target = false;
        if target_path.is_empty() {
            if let Ok(pidl) = link.GetIDList() {
                if !pidl.is_null() {
                    has_pidl_target = true;
                    CoTaskMemFree(Some(pidl.cast::<c_void>()));
                }
            }
        }

        Ok(ParsedLnkInfo {
            target_path,
            args,
            has_pidl_target,
        })
    }
}

fn create_lnk_shortcut_at(
    dest_lnk_path: &Path,
    target_exe: &Path,
    args: &str,
) -> Result<(), String> {
    let com = ComGuard::init_sta();
    if !com.is_usable() {
        return Err("Не удалось инициализировать COM для создания ярлыка".to_string());
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("IShellLinkW init failed: {e}"))?;
        let target_w = wide(&clean_display_windows_path(&target_exe.to_string_lossy()));
        link.SetPath(PCWSTR(target_w.as_ptr()))
            .map_err(|e| format!("Не удалось задать путь ярлыка: {e}"))?;
        if let Some(parent) = target_exe.parent() {
            let wd_w = wide(&clean_display_windows_path(&parent.to_string_lossy()));
            let _ = link.SetWorkingDirectory(PCWSTR(wd_w.as_ptr()));
        }
        let clean_args = args.trim();
        if !clean_args.is_empty() {
            let args_w = wide(clean_args);
            link.SetArguments(PCWSTR(args_w.as_ptr()))
                .map_err(|e| format!("Не удалось задать аргументы ярлыка: {e}"))?;
        }
        let persist: IPersistFile = link
            .cast()
            .map_err(|e| format!("IPersistFile cast failed: {e}"))?;
        let dest_w = wide(&clean_display_windows_path(&dest_lnk_path.to_string_lossy()));
        persist
            .Save(PCWSTR(dest_w.as_ptr()), true)
            .map_err(|e| format!("Не удалось сохранить ярлык автозагрузки: {e}"))?;
        Ok(())
    }
}

fn edit_lnk_arguments_at(lnk_path: &Path, new_args: &str) -> Result<(), StartupOpError> {
    if !lnk_path.exists() {
        return Err(StartupOpError::NotFound(
            "Файл ярлыка автозагрузки не найден".to_string(),
        ));
    }
    if new_args.len() > MAX_STARTUP_ARGS_LEN || new_args.contains('\0') {
        return Err(StartupOpError::InvalidRequest(
            "Аргументы запуска слишком длинные или содержат недопустимые символы".to_string(),
        ));
    }
    let com = ComGuard::init_sta();
    if !com.is_usable() {
        return Err(StartupOpError::IoError(
            "Не удалось инициализировать COM для изменения ярлыка".to_string(),
        ));
    }
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| StartupOpError::IoError(format!("IShellLinkW init failed: {e}")))?;
        let persist: IPersistFile = link
            .cast()
            .map_err(|e| StartupOpError::IoError(format!("IPersistFile cast failed: {e}")))?;
        let path_w = wide(&clean_display_windows_path(&lnk_path.to_string_lossy()));
        persist.Load(PCWSTR(path_w.as_ptr()), STGM(0)).map_err(|e| {
            if e.code() == E_ACCESSDENIED {
                StartupOpError::AccessDenied(
                    "Недостаточно прав для чтения ярлыка автозагрузки".to_string(),
                )
            } else {
                StartupOpError::IoError(format!("Не удалось открыть ярлык: {e}"))
            }
        })?;

        let args_w = wide(new_args.trim());
        link.SetArguments(PCWSTR(args_w.as_ptr())).map_err(|e| {
            StartupOpError::IoError(format!("Не удалось обновить аргументы ярлыка: {e}"))
        })?;
        persist.Save(PCWSTR(path_w.as_ptr()), true).map_err(|e| {
            if e.code() == E_ACCESSDENIED || (e.code().0 as u32) == 0x8007_0005 {
                StartupOpError::AccessDenied(
                    "Недостаточно прав для сохранения ярлыка автозагрузки".to_string(),
                )
            } else {
                StartupOpError::IoError(format!("Не удалось сохранить ярлык: {e}"))
            }
        })?;
        Ok(())
    }
}

fn read_startup_approved_map(root: HKEY, subkey: &str) -> HashMap<String, bool> {
    let mut map = HashMap::new();
    let subkey_w = wide(subkey);
    let mut hkey = HKEY::default();
    let open_res = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_READ | KEY_WOW64_64KEY,
            &mut hkey,
        )
    };
    if open_res != ERROR_SUCCESS {
        return map;
    }
    let _guard = OwnedRegKey(hkey);

    let mut name_buf = vec![0u16; 512];
    let mut data_buf = vec![0u8; 64];
    let mut index = 0u32;
    loop {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut val_type = 0u32;
        let status = unsafe {
            RegEnumValueW(
                hkey,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                Some(&mut val_type),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        index += 1;
        if status != ERROR_SUCCESS {
            if status == ERROR_MORE_DATA {
                if data_len as usize > data_buf.len() && data_len <= 4096 {
                    data_buf.resize(data_len as usize, 0);
                    index -= 1;
                    continue;
                }
            }
            continue;
        }
        if val_type == REG_BINARY.0 {
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let enabled = is_startup_approved_enabled(Some(&data_buf[..data_len as usize]));
            map.insert(name.to_lowercase(), enabled);
        }
    }
    map
}

fn write_startup_approved_state(
    root: HKEY,
    subkey: &str,
    value_name: &str,
    enabled: bool,
) -> Result<(), StartupOpError> {
    let subkey_w = wide(subkey);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            None,
            &mut hkey,
            None,
        )
    };
    if status == ERROR_ACCESS_DENIED {
        return Err(StartupOpError::AccessDenied(
            "Требуются права администратора для изменения состояния автозагрузки".to_string(),
        ));
    }
    if status != ERROR_SUCCESS {
        return Err(StartupOpError::IoError(format!(
            "Не удалось открыть StartupApproved (код {})",
            status.0
        )));
    }
    let _guard = OwnedRegKey(hkey);

    let bytes = encode_startup_approved_bytes(enabled, current_windows_filetime());
    let name_w = wide(value_name);
    let set_status = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            0,
            REG_BINARY,
            Some(&bytes),
        )
    };
    if set_status == ERROR_ACCESS_DENIED {
        return Err(StartupOpError::AccessDenied(
            "Требуются права администратора для записи StartupApproved".to_string(),
        ));
    }
    if set_status != ERROR_SUCCESS {
        return Err(StartupOpError::IoError(format!(
            "Не удалось записать StartupApproved (код {})",
            set_status.0
        )));
    }
    Ok(())
}

fn delete_startup_approved_value_best_effort(root: HKEY, subkey: &str, value_name: &str) {
    let subkey_w = wide(subkey);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return;
    }
    let _guard = OwnedRegKey(hkey);
    let name_w = wide(value_name);
    unsafe {
        let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
    }
}

fn enumerate_startup_folder_entries(
    folder_path: &str,
    system_scope: bool,
    approved_map: &HashMap<String, bool>,
) -> Vec<StartupEntry> {
    let mut out = Vec::new();
    let Ok(read_dir) = std::fs::read_dir(folder_path) else {
        return out;
    };
    let scope = if system_scope { "system" } else { "user" };
    let source_detail = if system_scope {
        "common_folder"
    } else {
        "user_folder"
    };

    for dir_entry in read_dir.flatten() {
        let path = dir_entry.path();
        let Ok(meta) = dir_entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let file_name = dir_entry.file_name().to_string_lossy().to_string();
        if is_skipped_startup_folder_file(&file_name) {
            continue;
        }
        let id = if system_scope {
            format!("folder:system:{file_name}")
        } else {
            format!("folder:user:{file_name}")
        };
        let entry_file_path = clean_display_windows_path(&path.to_string_lossy());
        let enabled = approved_map
            .get(&file_name.to_lowercase())
            .copied()
            .unwrap_or(true);
        let is_lnk = file_name.to_ascii_lowercase().ends_with(".lnk");

        let (target_path, args, raw_command, is_broken, broken_reason, can_open_location, icon_src) =
            if is_lnk {
                match read_lnk_target_and_args(&path) {
                    Ok(info) => {
                        if info.target_path.is_empty() && info.has_pidl_target {
                            (
                                entry_file_path.clone(),
                                info.args,
                                entry_file_path.clone(),
                                false,
                                None,
                                true,
                                Some(entry_file_path.clone()),
                            )
                        } else {
                            let (resolved, exists, openable, reason) =
                                validate_startup_target(&info.target_path);
                            let raw_cmd = format_windows_command_line(&resolved, &info.args);
                            let icon_cand = if exists && openable {
                                Some(resolved.clone())
                            } else {
                                Some(entry_file_path.clone())
                            };
                            (
                                resolved,
                                info.args,
                                raw_cmd,
                                !exists,
                                reason,
                                exists && openable,
                                icon_cand,
                            )
                        }
                    }
                    Err(err_msg) => (
                        entry_file_path.clone(),
                        String::new(),
                        entry_file_path.clone(),
                        true,
                        Some(err_msg),
                        false,
                        None,
                    ),
                }
            } else {
                (
                    entry_file_path.clone(),
                    String::new(),
                    entry_file_path.clone(),
                    false,
                    None,
                    true,
                    Some(entry_file_path.clone()),
                )
            };

        let icon_key = icon_src
            .as_deref()
            .filter(|p| !p.is_empty())
            .map(icon_cache::path_icon_key);

        out.push(StartupEntry {
            id,
            name: friendly_startup_name(&file_name),
            source_kind: "folder".to_string(),
            scope: scope.to_string(),
            source_detail: source_detail.to_string(),
            source_location: folder_path.to_string(),
            target_path,
            args,
            raw_command,
            entry_file_path: Some(entry_file_path),
            enabled,
            is_new: false,
            is_broken,
            broken_reason,
            impact_level: "none".to_string(),
            delay_secs: None,
            delay_label: None,
            requires_elevation: system_scope,
            can_edit_args: is_lnk && !is_broken,
            can_open_location,
            icon_key,
        });
    }
    out
}

fn enumerate_registry_run_entries(
    root: HKEY,
    wow_flag: REG_SAM_FLAGS,
    id_prefix: &str,
    scope: &str,
    source_detail: &str,
    source_location: &str,
    requires_elevation: bool,
    approved_map: &HashMap<String, bool>,
) -> Vec<StartupEntry> {
    let mut out = Vec::new();
    let subkey_w = wide(REG_RUN_SUBKEY);
    let mut hkey = HKEY::default();
    let open_res = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_READ | wow_flag,
            &mut hkey,
        )
    };
    if open_res != ERROR_SUCCESS {
        return out;
    }
    let _guard = OwnedRegKey(hkey);

    let mut name_buf = vec![0u16; 512];
    let mut data_buf = vec![0u8; 4096];
    let mut index = 0u32;
    loop {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut val_type = 0u32;
        let status = unsafe {
            RegEnumValueW(
                hkey,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                Some(&mut val_type),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status == ERROR_MORE_DATA && data_len as usize > data_buf.len() && data_len <= 65_536 {
            data_buf.resize(data_len as usize, 0);
            continue;
        }
        index += 1;
        if status != ERROR_SUCCESS {
            continue;
        }
        if val_type != REG_SZ.0 && val_type != REG_EXPAND_SZ.0 {
            continue;
        }
        let val_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if val_name.trim().is_empty() {
            continue;
        }
        let u16_slice: Vec<u16> = data_buf[..data_len as usize]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let nul = u16_slice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(u16_slice.len());
        let raw_cmd = String::from_utf16_lossy(&u16_slice[..nul]).trim().to_string();
        if raw_cmd.is_empty() {
            continue;
        }

        let (exe_raw, args) = split_windows_command_line(&raw_cmd);
        let (resolved_target, exists, openable, broken_reason) = validate_startup_target(&exe_raw);
        let enabled = approved_map
            .get(&val_name.to_lowercase())
            .copied()
            .unwrap_or(true);
        let icon_key = if exists && openable && !resolved_target.is_empty() {
            Some(icon_cache::path_icon_key(&resolved_target))
        } else {
            None
        };

        out.push(StartupEntry {
            id: format!("{id_prefix}{val_name}"),
            name: val_name,
            source_kind: "registry".to_string(),
            scope: scope.to_string(),
            source_detail: source_detail.to_string(),
            source_location: source_location.to_string(),
            target_path: resolved_target,
            args,
            raw_command: raw_cmd,
            entry_file_path: None,
            enabled,
            is_new: false,
            is_broken: !exists,
            broken_reason,
            impact_level: "none".to_string(),
            delay_secs: None,
            delay_label: None,
            requires_elevation,
            can_edit_args: true,
            can_open_location: exists && openable,
            icon_key,
        });
    }
    out
}

fn is_system_task_user_id(user_id: &str) -> bool {
    let lc = user_id.trim().to_ascii_lowercase();
    lc == "system"
        || lc == r"nt authority\system"
        || lc == "local service"
        || lc == r"nt authority\local service"
        || lc == "network service"
        || lc == r"nt authority\network service"
        || lc == "s-1-5-18"
        || lc == "s-1-5-19"
        || lc == "s-1-5-20"
}

fn walk_logon_tasks_recursive(
    folder: &ITaskFolder,
    depth: usize,
    out: &mut Vec<StartupEntry>,
) {
    if depth > MAX_TASK_FOLDER_DEPTH {
        return;
    }
    let folder_path = unsafe { folder.Path() }
        .map(|b| b.to_string())
        .unwrap_or_else(|_| "\\".to_string());
    if is_internal_windows_task_folder(&folder_path) {
        return;
    }

    if let Ok(tasks) = unsafe { folder.GetTasks(0) } {
        let count = unsafe { tasks.Count() }.unwrap_or(0);
        for i in 1..=count {
            let Ok(task) = (unsafe { tasks.get_Item(&VARIANT::from(i)) }) else {
                continue;
            };
            let Ok(def) = (unsafe { task.Definition() }) else {
                continue;
            };
            let Ok(triggers) = (unsafe { def.Triggers() }) else {
                continue;
            };
            let mut trig_count = 0i32;
            let _ = unsafe { triggers.Count(&mut trig_count) };
            let mut has_logon_trigger = false;
            let mut delay_pair: Option<(u32, String)> = None;
            for ti in 1..=trig_count {
                let Ok(trig) = (unsafe { triggers.get_Item(ti) }) else {
                    continue;
                };
                let mut trig_type = TASK_TRIGGER_TYPE2::default();
                if unsafe { trig.Type(&mut trig_type) }.is_ok() && trig_type == TASK_TRIGGER_LOGON {
                    has_logon_trigger = true;
                    if delay_pair.is_none() {
                        if let Ok(logon_trig) = trig.cast::<ILogonTrigger>() {
                            let mut delay_bstr = BSTR::new();
                            if unsafe { logon_trig.Delay(&mut delay_bstr) }.is_ok() {
                                delay_pair = parse_iso_duration_delay_ru(&delay_bstr.to_string());
                            }
                        }
                    }
                }
            }
            if !has_logon_trigger {
                continue;
            }

            let Ok(actions) = (unsafe { def.Actions() }) else {
                continue;
            };
            let mut act_count = 0i32;
            let _ = unsafe { actions.Count(&mut act_count) };
            let mut exec_path_raw: Option<String> = None;
            let mut exec_args = String::new();
            for ai in 1..=act_count {
                let Ok(action) = (unsafe { actions.get_Item(ai) }) else {
                    continue;
                };
                let mut act_type = TASK_ACTION_TYPE::default();
                if unsafe { action.Type(&mut act_type) }.is_ok() && act_type == TASK_ACTION_EXEC {
                    if let Ok(exec) = action.cast::<IExecAction>() {
                        let mut p = BSTR::new();
                        if unsafe { exec.Path(&mut p) }.is_ok() {
                            let s = p.to_string().trim().to_string();
                            if !s.is_empty() {
                                exec_path_raw = Some(s);
                                let mut a = BSTR::new();
                                if unsafe { exec.Arguments(&mut a) }.is_ok() {
                                    exec_args = a.to_string().trim().to_string();
                                }
                                break;
                            }
                        }
                    }
                }
            }
            let Some(raw_exe) = exec_path_raw else {
                continue;
            };

            let full_path = unsafe { task.Path() }
                .map(|b| b.to_string())
                .unwrap_or_default();
            if validate_task_path(&full_path).is_err() {
                continue;
            }
            let task_name = unsafe { task.Name() }
                .map(|b| b.to_string())
                .unwrap_or_else(|_| full_path.clone());
            let enabled = unsafe { task.Enabled() }
                .map(|v| v.as_bool())
                .unwrap_or(true);

            let (is_elevated_task, is_sys_user) = unsafe { def.Principal() }
                .map(|p| unsafe {
                    let mut rl = TASK_RUNLEVEL_TYPE::default();
                    let is_hi = p.RunLevel(&mut rl).is_ok() && rl == TASK_RUNLEVEL_HIGHEST;
                    let mut uid = BSTR::new();
                    let su = p.UserId(&mut uid).is_ok() && is_system_task_user_id(&uid.to_string());
                    (is_hi, su)
                })
                .unwrap_or((false, false));
            let is_system_scope = is_elevated_task || is_sys_user;

            let (resolved_target, exists, openable, broken_reason) =
                validate_startup_target(&raw_exe);
            let raw_command = format_windows_command_line(&resolved_target, &exec_args);
            let icon_key = if exists && openable && !resolved_target.is_empty() {
                Some(icon_cache::path_icon_key(&resolved_target))
            } else {
                None
            };
            let (delay_secs, delay_label) = match delay_pair {
                Some((s, lbl)) => (Some(s), Some(lbl)),
                None => (None, None),
            };

            out.push(StartupEntry {
                id: format!("task:{full_path}"),
                name: task_name,
                source_kind: "task".to_string(),
                scope: if is_system_scope {
                    "system".to_string()
                } else {
                    "user".to_string()
                },
                source_detail: "task_scheduler".to_string(),
                source_location: full_path,
                target_path: resolved_target,
                args: exec_args,
                raw_command,
                entry_file_path: None,
                enabled,
                is_new: false,
                is_broken: !exists,
                broken_reason,
                impact_level: "none".to_string(),
                delay_secs,
                delay_label,
                requires_elevation: is_system_scope,
                can_edit_args: true,
                can_open_location: exists && openable,
                icon_key,
            });
        }
    }

    if let Ok(subfolders) = unsafe { folder.GetFolders(0) } {
        let count = unsafe { subfolders.Count() }.unwrap_or(0);
        for i in 1..=count {
            if let Ok(sub) = unsafe { subfolders.get_Item(&VARIANT::from(i)) } {
                walk_logon_tasks_recursive(&sub, depth + 1, out);
            }
        }
    }
}

fn enumerate_logon_scheduled_tasks() -> Vec<StartupEntry> {
    let mut out = Vec::new();
    let com = ComGuard::init_sta();
    if !com.is_usable() {
        return out;
    }
    unsafe {
        let Ok(service): Result<ITaskService, _> =
            CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
        else {
            return out;
        };
        if service
            .Connect(
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
            )
            .is_err()
        {
            return out;
        }
        let Ok(root) = service.GetFolder(&BSTR::from("\\")) else {
            return out;
        };
        walk_logon_tasks_recursive(&root, 0, &mut out);
    }
    out
}

/// Enumerates all 4 Windows Startup Sources without touching config or baseline:
/// 1. User & Common Startup Folders (`FOLDERID_Startup`, `FOLDERID_CommonStartup`)
/// 2. User Registry `HKCU\...\Run`
/// 3. Machine Registry `HKLM\...\Run` (64-bit) & `HKLM\...\WOW6432Node\...\Run` (32-bit)
/// 4. Task Scheduler Logon Tasks (`ITaskService`, skipping internal `\Microsoft\Windows\*`)
pub fn collect_startup_entries_raw() -> (Vec<StartupEntry>, Option<String>, Option<String>) {
    let user_folder = resolve_known_startup_folder(false);
    let common_folder = resolve_known_startup_folder(true);

    let hkcu_folder_approved = read_startup_approved_map(HKEY_CURRENT_USER, REG_APPROVED_FOLDER_SUBKEY);
    let hklm_folder_approved = read_startup_approved_map(HKEY_LOCAL_MACHINE, REG_APPROVED_FOLDER_SUBKEY);
    let hkcu_run_approved = read_startup_approved_map(HKEY_CURRENT_USER, REG_APPROVED_RUN_SUBKEY);
    let hklm_run_approved = read_startup_approved_map(HKEY_LOCAL_MACHINE, REG_APPROVED_RUN_SUBKEY);
    let hklm_run32_approved = read_startup_approved_map(HKEY_LOCAL_MACHINE, REG_APPROVED_RUN32_SUBKEY);

    let mut entries = Vec::new();

    if let Some(ref uf) = user_folder {
        entries.extend(enumerate_startup_folder_entries(uf, false, &hkcu_folder_approved));
    }
    if let Some(ref cf) = common_folder {
        entries.extend(enumerate_startup_folder_entries(cf, true, &hklm_folder_approved));
    }

    entries.extend(enumerate_registry_run_entries(
        HKEY_CURRENT_USER,
        KEY_WOW64_64KEY,
        "reg:hkcu:",
        "user",
        "hkcu_run",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
        false,
        &hkcu_run_approved,
    ));
    entries.extend(enumerate_registry_run_entries(
        HKEY_LOCAL_MACHINE,
        KEY_WOW64_64KEY,
        "reg:hklm:",
        "system",
        "hklm_run",
        r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run",
        true,
        &hklm_run_approved,
    ));
    entries.extend(enumerate_registry_run_entries(
        HKEY_LOCAL_MACHINE,
        KEY_WOW64_32KEY,
        "reg:hklm32:",
        "system",
        "hklm_run32",
        r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        true,
        &hklm_run32_approved,
    ));

    entries.extend(enumerate_logon_scheduled_tasks());

    // Deterministic order: name ascending, then id
    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.to_lowercase().cmp(&b.id.to_lowercase()))
    });

    (entries, user_folder, common_folder)
}

// ======================= STARTUP MUTATIONS (CORE & ELEVATED HELPER) =======================

fn read_registry_run_value(
    root: HKEY,
    wow_flag: REG_SAM_FLAGS,
    value_name: &str,
) -> Result<(String, REG_VALUE_TYPE), StartupOpError> {
    let subkey_w = wide(REG_RUN_SUBKEY);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_QUERY_VALUE | wow_flag,
            &mut hkey,
        )
    };
    if status == ERROR_ACCESS_DENIED {
        return Err(StartupOpError::AccessDenied(
            "Требуются права администратора для доступа к разделу Run".to_string(),
        ));
    }
    if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        return Err(StartupOpError::NotFound(
            "Раздел автозагрузки в реестре не найден".to_string(),
        ));
    }
    if status != ERROR_SUCCESS {
        return Err(StartupOpError::IoError(format!(
            "Ошибка чтения реестра (код {})",
            status.0
        )));
    }
    let _guard = OwnedRegKey(hkey);

    let name_w = wide(value_name);
    let mut val_type = REG_VALUE_TYPE(0);
    let mut size = 0u32;
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut size),
        )
    };
    if q1 == ERROR_FILE_NOT_FOUND {
        return Err(StartupOpError::NotFound(
            "Запись автозагрузки в реестре не найдена".to_string(),
        ));
    }
    if q1 != ERROR_SUCCESS || size == 0 {
        return Err(StartupOpError::IoError(format!(
            "Не удалось прочитать значение реестра (код {})",
            q1.0
        )));
    }
    let mut buf = vec![0u8; size as usize];
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if q2 != ERROR_SUCCESS {
        return Err(StartupOpError::IoError(format!(
            "Не удалось прочитать значение реестра (код {})",
            q2.0
        )));
    }
    let u16s: Vec<u16> = buf[..size as usize]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let nul = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
    let val_str = String::from_utf16_lossy(&u16s[..nul]).trim().to_string();
    let out_type = if val_type == REG_EXPAND_SZ {
        REG_EXPAND_SZ
    } else {
        REG_SZ
    };
    Ok((val_str, out_type))
}

fn edit_registry_run_args(
    root: HKEY,
    wow_flag: REG_SAM_FLAGS,
    value_name: &str,
    new_args: &str,
) -> Result<(), StartupOpError> {
    if new_args.len() > MAX_STARTUP_ARGS_LEN || new_args.contains('\0') {
        return Err(StartupOpError::InvalidRequest(
            "Аргументы запуска слишком длинные или содержат недопустимые символы".to_string(),
        ));
    }
    let (existing_cmd, val_type) = read_registry_run_value(root, wow_flag, value_name)?;
    let (exe_part, _) = split_windows_command_line(&existing_cmd);
    if exe_part.is_empty() {
        return Err(StartupOpError::InvalidRequest(
            "Не удалось определить исполняемый файл в записи реестра".to_string(),
        ));
    }
    let updated_cmd = format_windows_command_line(&exe_part, new_args);

    let subkey_w = wide(REG_RUN_SUBKEY);
    let mut hkey = HKEY::default();
    let open_res = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_SET_VALUE | wow_flag,
            &mut hkey,
        )
    };
    if open_res == ERROR_ACCESS_DENIED {
        return Err(StartupOpError::AccessDenied(
            "Требуются права администратора для изменения параметра реестра".to_string(),
        ));
    }
    if open_res != ERROR_SUCCESS {
        return Err(StartupOpError::IoError(format!(
            "Не удалось открыть раздел реестра для записи (код {})",
            open_res.0
        )));
    }
    let _guard = OwnedRegKey(hkey);

    let name_w = wide(value_name);
    let data_w = wide(&updated_cmd);
    let byte_slice = unsafe {
        std::slice::from_raw_parts(data_w.as_ptr().cast::<u8>(), data_w.len() * 2)
    };
    let set_res = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            0,
            val_type,
            Some(byte_slice),
        )
    };
    if set_res == ERROR_ACCESS_DENIED {
        return Err(StartupOpError::AccessDenied(
            "Требуются права администратора для сохранения параметра реестра".to_string(),
        ));
    }
    if set_res != ERROR_SUCCESS {
        return Err(StartupOpError::IoError(format!(
            "Не удалось сохранить параметр реестра (код {})",
            set_res.0
        )));
    }
    Ok(())
}

fn delete_registry_run_value(
    root: HKEY,
    wow_flag: REG_SAM_FLAGS,
    approved_subkey: &str,
    value_name: &str,
) -> Result<(), StartupOpError> {
    let subkey_w = wide(REG_RUN_SUBKEY);
    let mut hkey = HKEY::default();
    let open_res = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_SET_VALUE | wow_flag,
            &mut hkey,
        )
    };
    if open_res == ERROR_ACCESS_DENIED {
        return Err(StartupOpError::AccessDenied(
            "Требуются права администратора для удаления параметра реестра".to_string(),
        ));
    }
    if open_res == ERROR_FILE_NOT_FOUND || open_res == ERROR_PATH_NOT_FOUND {
        return Err(StartupOpError::NotFound(
            "Раздел автозагрузки не найден".to_string(),
        ));
    }
    if open_res != ERROR_SUCCESS {
        return Err(StartupOpError::IoError(format!(
            "Не удалось открыть реестр для удаления (код {})",
            open_res.0
        )));
    }
    let _guard = OwnedRegKey(hkey);

    let name_w = wide(value_name);
    let del_res = unsafe { RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr())) };
    if del_res == ERROR_ACCESS_DENIED {
        return Err(StartupOpError::AccessDenied(
            "Требуются права администратора для удаления параметра реестра".to_string(),
        ));
    }
    if del_res == ERROR_FILE_NOT_FOUND {
        return Err(StartupOpError::NotFound(
            "Запись автозагрузки уже удалена".to_string(),
        ));
    }
    if del_res != ERROR_SUCCESS {
        return Err(StartupOpError::IoError(format!(
            "Не удалось удалить параметр реестра (код {})",
            del_res.0
        )));
    }
    delete_startup_approved_value_best_effort(root, approved_subkey, value_name);
    Ok(())
}

fn map_task_com_err(err: windows::core::Error, fallback_label: &str) -> StartupOpError {
    let code = err.code().0 as u32;
    if err.code() == E_ACCESSDENIED || code == 0x8007_0005 {
        StartupOpError::AccessDenied(
            "Требуются права администратора для изменения задачи планировщика".to_string(),
        )
    } else if code == 0x8007_0002 || code == 0x8007_0003 {
        StartupOpError::NotFound("Задача планировщика не найдена".to_string())
    } else {
        StartupOpError::IoError(format!("{fallback_label}: {err}"))
    }
}

fn toggle_scheduled_task_local(full_path: &str, enabled: bool) -> Result<(), StartupOpError> {
    let (folder_path, task_name) =
        split_task_folder_and_name(full_path).map_err(StartupOpError::InvalidRequest)?;
    let com = ComGuard::init_sta();
    if !com.is_usable() {
        return Err(StartupOpError::IoError(
            "Не удалось инициализировать COM для Планировщика заданий".to_string(),
        ));
    }
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| map_task_com_err(e, "ITaskService"))?;
        service
            .Connect(
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
            )
            .map_err(|e| map_task_com_err(e, "Подключение к Планировщику"))?;
        let folder = service
            .GetFolder(&BSTR::from(folder_path))
            .map_err(|e| map_task_com_err(e, "Открытие папки Планировщика"))?;
        let task = folder
            .GetTask(&BSTR::from(task_name))
            .map_err(|e| map_task_com_err(e, "Поиск задачи Планировщика"))?;
        task.SetEnabled(if enabled { VARIANT_TRUE } else { VARIANT_FALSE })
            .map_err(|e| map_task_com_err(e, "Переключение задачи Планировщика"))?;
        Ok(())
    }
}

fn edit_scheduled_task_args_local(full_path: &str, new_args: &str) -> Result<(), StartupOpError> {
    if new_args.len() > MAX_STARTUP_ARGS_LEN || new_args.contains('\0') {
        return Err(StartupOpError::InvalidRequest(
            "Аргументы запуска слишком длинные или содержат недопустимые символы".to_string(),
        ));
    }
    let (folder_path, task_name) =
        split_task_folder_and_name(full_path).map_err(StartupOpError::InvalidRequest)?;
    let com = ComGuard::init_sta();
    if !com.is_usable() {
        return Err(StartupOpError::IoError(
            "Не удалось инициализировать COM для Планировщика заданий".to_string(),
        ));
    }
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| map_task_com_err(e, "ITaskService"))?;
        service
            .Connect(
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
            )
            .map_err(|e| map_task_com_err(e, "Подключение к Планировщику"))?;
        let folder = service
            .GetFolder(&BSTR::from(folder_path))
            .map_err(|e| map_task_com_err(e, "Открытие папки Планировщика"))?;
        let task = folder
            .GetTask(&BSTR::from(task_name.as_str()))
            .map_err(|e| map_task_com_err(e, "Поиск задачи Планировщика"))?;
        let def = task
            .Definition()
            .map_err(|e| map_task_com_err(e, "Чтение описания задачи"))?;
        let actions = def
            .Actions()
            .map_err(|e| map_task_com_err(e, "Чтение действий задачи"))?;
        let mut act_count = 0i32;
        let _ = actions.Count(&mut act_count);
        let mut updated = false;
        for ai in 1..=act_count {
            if let Ok(action) = actions.get_Item(ai) {
                let mut act_type = TASK_ACTION_TYPE::default();
                if action.Type(&mut act_type).is_ok() && act_type == TASK_ACTION_EXEC {
                    if let Ok(exec) = action.cast::<IExecAction>() {
                        exec.SetArguments(&BSTR::from(new_args.trim()))
                            .map_err(|e| map_task_com_err(e, "Обновление аргументов задачи"))?;
                        updated = true;
                        break;
                    }
                }
            }
        }
        if !updated {
            return Err(StartupOpError::InvalidRequest(
                "Задача не содержит исполняемого действия".to_string(),
            ));
        }
        let mut logon_type = TASK_LOGON_INTERACTIVE_TOKEN;
        if let Ok(principal) = def.Principal() {
            let mut lt = TASK_LOGON_TYPE::default();
            if principal.LogonType(&mut lt).is_ok() {
                logon_type = lt;
            }
        }
        folder
            .RegisterTaskDefinition(
                &BSTR::from(task_name),
                &def,
                TASK_CREATE_OR_UPDATE.0,
                &VARIANT::default(),
                &VARIANT::default(),
                logon_type,
                &VARIANT::default(),
            )
            .map_err(|e| map_task_com_err(e, "Сохранение задачи Планировщика"))?;
        Ok(())
    }
}

fn delete_scheduled_task_local(full_path: &str) -> Result<(), StartupOpError> {
    let (folder_path, task_name) =
        split_task_folder_and_name(full_path).map_err(StartupOpError::InvalidRequest)?;
    let com = ComGuard::init_sta();
    if !com.is_usable() {
        return Err(StartupOpError::IoError(
            "Не удалось инициализировать COM для Планировщика заданий".to_string(),
        ));
    }
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| map_task_com_err(e, "ITaskService"))?;
        service
            .Connect(
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
            )
            .map_err(|e| map_task_com_err(e, "Подключение к Планировщику"))?;
        let folder = service
            .GetFolder(&BSTR::from(folder_path))
            .map_err(|e| map_task_com_err(e, "Открытие папки Планировщика"))?;
        folder
            .DeleteTask(&BSTR::from(task_name), 0)
            .map_err(|e| map_task_com_err(e, "Удаление задачи Планировщика"))?;
        Ok(())
    }
}

fn delete_startup_folder_file(system_scope: bool, file_name: &str) -> Result<(), StartupOpError> {
    let folder = resolve_known_startup_folder(system_scope).ok_or_else(|| {
        StartupOpError::NotFound("Папка автозагрузки не найдена".to_string())
    })?;
    let target = PathBuf::from(&folder).join(file_name);
    if !target.exists() {
        return Err(StartupOpError::NotFound(
            "Файл автозагрузки уже удалён".to_string(),
        ));
    }
    std::fs::remove_file(&target).map_err(|e| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            StartupOpError::AccessDenied(
                "Требуются права администратора для удаления файла из общей автозагрузки".to_string(),
            )
        } else {
            StartupOpError::IoError(format!("Не удалось удалить файл автозагрузки: {e}"))
        }
    })?;
    let root = if system_scope {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    delete_startup_approved_value_best_effort(root, REG_APPROVED_FOLDER_SUBKEY, file_name);
    Ok(())
}

/// Executes a parsed Startup toggle locally (used for user entries in core, and for system entries
/// inside Elevated Helper or when core itself is already elevated).
pub fn execute_startup_toggle_local(
    parsed: &StartupEntryId,
    enabled: bool,
) -> Result<(), StartupOpError> {
    match parsed {
        StartupEntryId::FolderUser(name) => {
            let folder = resolve_known_startup_folder(false).ok_or_else(|| {
                StartupOpError::NotFound("Папка автозагрузки пользователя не найдена".to_string())
            })?;
            if !PathBuf::from(&folder).join(name).exists() {
                return Err(StartupOpError::NotFound(
                    "Файл автозагрузки не найден".to_string(),
                ));
            }
            write_startup_approved_state(HKEY_CURRENT_USER, REG_APPROVED_FOLDER_SUBKEY, name, enabled)
        }
        StartupEntryId::FolderSystem(name) => {
            let folder = resolve_known_startup_folder(true).ok_or_else(|| {
                StartupOpError::NotFound("Общая папка автозагрузки не найдена".to_string())
            })?;
            if !PathBuf::from(&folder).join(name).exists() {
                return Err(StartupOpError::NotFound(
                    "Файл общей автозагрузки не найден".to_string(),
                ));
            }
            write_startup_approved_state(HKEY_LOCAL_MACHINE, REG_APPROVED_FOLDER_SUBKEY, name, enabled)
        }
        StartupEntryId::RegHkcu(name) => {
            let _ = read_registry_run_value(HKEY_CURRENT_USER, KEY_WOW64_64KEY, name)?;
            write_startup_approved_state(HKEY_CURRENT_USER, REG_APPROVED_RUN_SUBKEY, name, enabled)
        }
        StartupEntryId::RegHklm(name) => {
            let _ = read_registry_run_value(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, name)?;
            write_startup_approved_state(HKEY_LOCAL_MACHINE, REG_APPROVED_RUN_SUBKEY, name, enabled)
        }
        StartupEntryId::RegHklm32(name) => {
            let _ = read_registry_run_value(HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, name)?;
            write_startup_approved_state(HKEY_LOCAL_MACHINE, REG_APPROVED_RUN32_SUBKEY, name, enabled)
        }
        StartupEntryId::Task(path) => toggle_scheduled_task_local(path, enabled),
    }
}

/// Executes a parsed Startup delete or edit-args action locally.
pub fn execute_startup_manage_local(
    parsed: &StartupEntryId,
    action: SystemStartupManageAction,
    args: Option<&str>,
) -> Result<(), StartupOpError> {
    match action {
        SystemStartupManageAction::Delete => match parsed {
            StartupEntryId::FolderUser(name) => delete_startup_folder_file(false, name),
            StartupEntryId::FolderSystem(name) => delete_startup_folder_file(true, name),
            StartupEntryId::RegHkcu(name) => delete_registry_run_value(
                HKEY_CURRENT_USER,
                KEY_WOW64_64KEY,
                REG_APPROVED_RUN_SUBKEY,
                name,
            ),
            StartupEntryId::RegHklm(name) => delete_registry_run_value(
                HKEY_LOCAL_MACHINE,
                KEY_WOW64_64KEY,
                REG_APPROVED_RUN_SUBKEY,
                name,
            ),
            StartupEntryId::RegHklm32(name) => delete_registry_run_value(
                HKEY_LOCAL_MACHINE,
                KEY_WOW64_32KEY,
                REG_APPROVED_RUN32_SUBKEY,
                name,
            ),
            StartupEntryId::Task(path) => delete_scheduled_task_local(path),
        },
        SystemStartupManageAction::EditArgs => {
            let new_args = args.unwrap_or("");
            match parsed {
                StartupEntryId::FolderUser(name) => {
                    if !name.to_ascii_lowercase().ends_with(".lnk") {
                        return Err(StartupOpError::InvalidRequest(
                            "Аргументы можно изменить только для ярлыков .lnk".to_string(),
                        ));
                    }
                    let folder = resolve_known_startup_folder(false).ok_or_else(|| {
                        StartupOpError::NotFound("Папка автозагрузки не найдена".to_string())
                    })?;
                    edit_lnk_arguments_at(&PathBuf::from(folder).join(name), new_args)
                }
                StartupEntryId::FolderSystem(name) => {
                    if !name.to_ascii_lowercase().ends_with(".lnk") {
                        return Err(StartupOpError::InvalidRequest(
                            "Аргументы можно изменить только для ярлыков .lnk".to_string(),
                        ));
                    }
                    let folder = resolve_known_startup_folder(true).ok_or_else(|| {
                        StartupOpError::NotFound("Общая папка автозагрузки не найдена".to_string())
                    })?;
                    edit_lnk_arguments_at(&PathBuf::from(folder).join(name), new_args)
                }
                StartupEntryId::RegHkcu(name) => {
                    edit_registry_run_args(HKEY_CURRENT_USER, KEY_WOW64_64KEY, name, new_args)
                }
                StartupEntryId::RegHklm(name) => {
                    edit_registry_run_args(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, name, new_args)
                }
                StartupEntryId::RegHklm32(name) => {
                    edit_registry_run_args(HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, name, new_args)
                }
                StartupEntryId::Task(path) => edit_scheduled_task_args_local(path, new_args),
            }
        }
    }
}

/// Strictly validated Elevated Helper entry point for `ToggleSystemStartup` (`AD-11` §2).
pub fn exec_system_startup_toggle(id: &str, enabled: bool) -> Result<(), HelperError> {
    let parsed = parse_startup_entry_id(id).map_err(HelperError::InvalidRequest)?;
    if !parsed.is_allowed_in_helper() {
        return Err(HelperError::InvalidRequest(
            "Метод помощника принимает только системные источники автозагрузки".to_string(),
        ));
    }
    execute_startup_toggle_local(&parsed, enabled).map_err(StartupOpError::into_helper_error)
}

/// Strictly validated Elevated Helper entry point for `ManageSystemStartup` (`AD-11` §2).
pub fn exec_system_startup_manage(
    id: &str,
    action: SystemStartupManageAction,
    args: Option<&str>,
) -> Result<(), HelperError> {
    let parsed = parse_startup_entry_id(id).map_err(HelperError::InvalidRequest)?;
    if !parsed.is_allowed_in_helper() {
        return Err(HelperError::InvalidRequest(
            "Метод помощника принимает только системные источники автозагрузки".to_string(),
        ));
    }
    execute_startup_manage_local(&parsed, action, args).map_err(StartupOpError::into_helper_error)
}

/// Adds an `.exe` or `.lnk` file into a specified Startup directory (purely testable with temp dirs).
/// Returns `(dest_filename, display_name, dest_full_path)`.
pub fn add_startup_program_into_dir(
    source_path: &str,
    startup_dir: &Path,
) -> Result<(String, String, PathBuf), String> {
    let cleaned = clean_display_windows_path(source_path);
    if cleaned.is_empty() {
        return Err("Укажите файл .exe или ярлык .lnk".to_string());
    }
    let src = Path::new(&cleaned);
    let meta = std::fs::metadata(src)
        .map_err(|_| "Выбранный файл не найден на диске".to_string())?;
    if !meta.is_file() {
        return Err("Можно добавить только файлы .exe или ярлыки .lnk (не папки)".to_string());
    }
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext != "exe" && ext != "lnk" {
        return Err("Поддерживаются только файлы .exe и ярлыки .lnk".to_string());
    }

    std::fs::create_dir_all(startup_dir)
        .map_err(|e| format!("Не удалось подготовить папку автозагрузки: {e}"))?;

    let base_stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Program");

    // Pick collision-free `.lnk` filename
    let mut chosen_name = format!("{base_stem}.lnk");
    let mut dest_path = startup_dir.join(&chosen_name);
    if dest_path.exists() {
        let mut found = false;
        for idx in 2..=99 {
            let cand_name = format!("{base_stem} ({idx}).lnk");
            let cand_path = startup_dir.join(&cand_name);
            if !cand_path.exists() {
                chosen_name = cand_name;
                dest_path = cand_path;
                found = true;
                break;
            }
        }
        if !found {
            return Err("Не удалось подобрать уникальное имя ярлыка в автозагрузке".to_string());
        }
    }

    if ext == "lnk" {
        // Verify shortcut is readable before copying
        let _ = read_lnk_target_and_args(src)?;
        std::fs::copy(src, &dest_path)
            .map_err(|e| format!("Не удалось скопировать ярлык в автозагрузку: {e}"))?;
    } else {
        create_lnk_shortcut_at(&dest_path, src, "")?;
    }

    let display_name = friendly_startup_name(&chosen_name);
    Ok((chosen_name, display_name, dest_path))
}

/// Adds an `.exe` or `.lnk` file to the current user's Startup folder and ensures it starts Enabled.
/// Returns `(canonical_entry_id, display_name)`.
pub fn add_startup_program_to_user_folder(source_path: &str) -> Result<(String, String), String> {
    let user_folder = get_startup_folder_path(false)?;
    let (file_name, display_name, _) =
        add_startup_program_into_dir(source_path, Path::new(&user_folder))?;
    // Ensure any stale disabled StartupApproved entry with the same name is cleared
    delete_startup_approved_value_best_effort(
        HKEY_CURRENT_USER,
        REG_APPROVED_FOLDER_SUBKEY,
        &file_name,
    );
    Ok((format!("folder:user:{file_name}"), display_name))
}

/// Native `.exe`/`.lnk` file picker for Startup Manager (`rfd`). Caller must hold `ModalPickerGuard`.
pub fn pick_startup_program_dialog() -> Option<String> {
    rfd::FileDialog::new()
        .set_title("Добавить программу в автозагрузку")
        .add_filter("Программы и ярлыки (*.exe; *.lnk)", &["exe", "lnk"])
        .pick_file()
        .map(|p| clean_display_windows_path(&p.to_string_lossy()))
}

fn launch_shell_open(target: &str, params: Option<&str>) -> Result<(), String> {
    let verb_w = wide("open");
    let target_w = wide(target);
    let params_w = params.map(wide);
    let hinst = unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(target_w.as_ptr()),
            params_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (hinst.0 as isize) <= 32 {
        return Err(format!("Не удалось открыть «{target}»"));
    }
    Ok(())
}

/// Opens Windows Registry Editor positioned directly on the specified `Computer\HKEY_...` key.
pub fn open_registry_key_in_regedit(reg_full_key: &str) -> Result<(), String> {
    let subkey_w = wide(REG_REGEDIT_APPLETS_SUBKEY);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_WOW64_64KEY,
            None,
            &mut hkey,
            None,
        )
    };
    if status == ERROR_SUCCESS {
        let _guard = OwnedRegKey(hkey);
        let name_w = wide("LastKey");
        let val_w = wide(reg_full_key);
        let bytes = unsafe {
            std::slice::from_raw_parts(val_w.as_ptr().cast::<u8>(), val_w.len() * 2)
        };
        unsafe {
            let _ = RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), 0, REG_SZ, Some(bytes));
        }
    }
    launch_shell_open("regedit.exe", None)
}

/// Opens Windows Task Scheduler MMC snap-in (`taskschd.msc`).
pub fn open_task_scheduler_mmc() -> Result<(), String> {
    launch_shell_open("taskschd.msc", None)
}

// ======================= UNIT & LIVE OS TESTS =======================

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn target_parser_accepts_paths_and_ports_and_rejects_invalid_ports() {
        assert_eq!(
            parse_lock_target_input(":3000"),
            Ok(LockTarget::Port(3000))
        );
        assert_eq!(
            parse_lock_target_input("localhost:5173"),
            Ok(LockTarget::Port(5173))
        );
        assert_eq!(
            parse_lock_target_input("127.0.0.1:8080"),
            Ok(LockTarget::Port(8080))
        );
        assert_eq!(
            parse_lock_target_input("[::1]:3000"),
            Ok(LockTarget::Port(3000))
        );
        assert_eq!(
            parse_lock_target_input("tcp:443"),
            Ok(LockTarget::Port(443))
        );
        assert_eq!(
            parse_lock_target_input("  \"C:/Work/PrismBar/demo.mp4\"  "),
            Ok(LockTarget::Path(r"C:\Work\PrismBar\demo.mp4".to_string()))
        );
        assert_eq!(
            parse_lock_target_input(r"\\?\D:\Projects\App\"),
            Ok(LockTarget::Path(r"D:\Projects\App".to_string()))
        );
        assert_eq!(
            parse_lock_target_input(r"C:\"),
            Ok(LockTarget::Path(r"C:\".to_string()))
        );

        for invalid in [":0", ":65536", ":99999", ":abc", "localhost:0", "127.0.0.1:70000", "[::1]:0"]
        {
            let err = parse_lock_target_input(invalid).expect_err(&format!("must reject {invalid}"));
            assert_eq!(err, "Укажите корректный номер порта от 1 до 65535");
        }
        assert!(parse_lock_target_input("   ").is_err());
    }

    #[test]
    fn timeout_clamps_strictly_within_500_to_8000_ms() {
        assert_eq!(clamp_scan_timeout_ms(None), 8_000);
        assert_eq!(clamp_scan_timeout_ms(Some(100)), 500);
        assert_eq!(clamp_scan_timeout_ms(Some(500)), 500);
        assert_eq!(clamp_scan_timeout_ms(Some(3_000)), 3_000);
        assert_eq!(clamp_scan_timeout_ms(Some(25_000)), 8_000);
    }

    #[test]
    fn nt_and_dos_path_boundary_matching_prevents_false_prefix_matches() {
        let dev_map = vec![
            (r"\device\harddiskvolume10".to_string(), "D:".to_string()),
            (r"\device\harddiskvolume1".to_string(), "C:".to_string()),
            (r"\device\mup".to_string(), r"\\".to_string()),
        ];

        assert_eq!(
            dos_path_from_nt_path(r"\Device\HarddiskVolume1\app\file.txt", &dev_map),
            Some(r"C:\app\file.txt".to_string())
        );
        assert_eq!(
            dos_path_from_nt_path(r"\Device\HarddiskVolume10\data\db.sqlite", &dev_map),
            Some(r"D:\data\db.sqlite".to_string())
        );
        assert_eq!(
            dos_path_from_nt_path(r"\Device\Mup\nas\share\video.mp4", &dev_map),
            Some(r"\\nas\share\video.mp4".to_string())
        );

        // Exact file match
        assert_eq!(
            nt_path_matches_target(
                r"\Device\HarddiskVolume1\app\file.txt",
                r"C:\app\file.txt",
                false,
                &dev_map
            ),
            Some(r"C:\app\file.txt".to_string())
        );
        // Folder match includes nested descendants
        assert_eq!(
            nt_path_matches_target(
                r"\Device\HarddiskVolume1\app\sub\file.txt",
                r"C:\app",
                true,
                &dev_map
            ),
            Some(r"C:\app\sub\file.txt".to_string())
        );
        // Critical invariant: `C:\app` MUST NEVER match `C:\app2\file.txt` or `C:\app.txt`!
        assert_eq!(
            nt_path_matches_target(
                r"\Device\HarddiskVolume1\app2\file.txt",
                r"C:\app",
                true,
                &dev_map
            ),
            None
        );
        assert_eq!(
            nt_path_matches_target(
                r"\Device\HarddiskVolume1\app.txt",
                r"C:\app",
                true,
                &dev_map
            ),
            None
        );
    }

    #[test]
    fn holder_merge_and_sort_deduplicates_pid_and_prioritizes_actionable_listen_sockets() {
        let mut list = Vec::new();
        merge_lock_holders(
            &mut list,
            LockHolder {
                pid: 4200,
                name: "node".to_string(),
                raw_name: "node.exe".to_string(),
                exe_path: Some(r"C:\Program Files\nodejs\node.exe".to_string()),
                icon_key: None,
                lock_kind: "tcp_port".to_string(),
                matched_resources: vec!["TCP 127.0.0.1:3000 (ESTABLISHED)".to_string()],
                handle_count: 1,
                protocol: Some("TCP".to_string()),
                local_address: Some("127.0.0.1:3000".to_string()),
                socket_state: Some("ESTABLISHED".to_string()),
                is_critical: false,
                is_ppl: false,
                is_self_protected: false,
                has_visible_window: false,
                hwnd: None,
            },
        );
        merge_lock_holders(
            &mut list,
            LockHolder {
                pid: 4200,
                name: "node".to_string(),
                raw_name: "node.exe".to_string(),
                exe_path: None,
                icon_key: Some("path:node".to_string()),
                lock_kind: "tcp_port".to_string(),
                matched_resources: vec!["TCP 0.0.0.0:3000 (LISTEN)".to_string()],
                handle_count: 1,
                protocol: Some("TCP".to_string()),
                local_address: Some("0.0.0.0:3000".to_string()),
                socket_state: Some("LISTEN".to_string()),
                is_critical: false,
                is_ppl: false,
                is_self_protected: false,
                has_visible_window: false,
                hwnd: None,
            },
        );
        merge_lock_holders(
            &mut list,
            LockHolder {
                pid: 100,
                name: "PrismBar".to_string(),
                raw_name: "prismbar.exe".to_string(),
                exe_path: None,
                icon_key: None,
                lock_kind: "file_handle".to_string(),
                matched_resources: vec![r"C:\a.txt".to_string()],
                handle_count: 9,
                protocol: None,
                local_address: None,
                socket_state: None,
                is_critical: false,
                is_ppl: false,
                is_self_protected: true,
                has_visible_window: false,
                hwnd: None,
            },
        );

        sort_lock_holders(&mut list);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].pid, 4200);
        assert_eq!(list[0].handle_count, 2);
        assert_eq!(list[0].socket_state.as_deref(), Some("LISTEN"));
        assert_eq!(list[0].matched_resources.len(), 2);
        assert_eq!(list[0].icon_key.as_deref(), Some("path:node"));
        assert_eq!(list[1].pid, 100); // self-protected sorted last
    }

    #[test]
    fn coordinator_cancels_local_and_helper_scans_and_drains_on_disconnect() {
        let coord = LockScanCoordinator::new();
        let id1 = coord.allocate_scan_id();
        let id2 = coord.allocate_scan_id();
        assert!(id2 > id1);

        let local_flag = coord.register_local_scan(id1);
        coord.register_helper_scan(id2, LockTarget::Port(3000), ":3000".to_string());
        assert_eq!(coord.active_count(), 2);

        let helper_ids = coord.cancel_all();
        assert!(local_flag.load(Ordering::Acquire));
        assert_eq!(helper_ids, vec![id2]);
        assert_eq!(coord.active_count(), 0);

        let id3 = coord.allocate_scan_id();
        coord.register_helper_scan(id3, LockTarget::Path(r"C:\test.bin".to_string()), r"C:\test.bin".to_string());
        let drained = coord.drain_helper_scans_on_disconnect();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].scan_id, id3);
        assert_eq!(coord.active_count(), 0);
    }

    #[test]
    fn live_windows_port_scan_finds_bound_tcp_listener_owned_by_current_process() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral loopback port");
        let port = listener.local_addr().expect("local addr").port();
        let own_pid = std::process::id();

        let holders = scan_port_owners(port, &[]);
        let found = holders
            .iter()
            .find(|h| h.pid == own_pid)
            .expect("must find current process owning the bound TCP port");
        assert_eq!(found.protocol.as_deref(), Some("TCP"));
        assert_eq!(found.socket_state.as_deref(), Some("LISTEN"));
        assert!(
            found
                .local_address
                .as_deref()
                .is_some_and(|a| a.ends_with(&format!(":{port}"))),
            "expected local_address ending in :{port}, got {:?}",
            found.local_address
        );
        drop(listener);
    }

    #[test]
    fn live_windows_file_lock_scan_detects_open_temp_file_and_supports_cancel() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "prismbar_lock_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&tmp_dir).expect("create temp test dir");
        let locked_path = tmp_dir.join("locked-sample.bin");

        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&locked_path)
            .expect("open temp locked file");
        let _ = file.write_all(b"prismbar-lock-probe");
        let _ = file.flush();

        let own_pid = std::process::id();
        let cancel = AtomicBool::new(false);
        let mut events: Vec<LockScanProgressEvent> = Vec::new();

        run_lock_scan_streaming(
            1,
            LockTarget::Path(locked_path.to_string_lossy().to_string()),
            Some(5_000),
            &cancel,
            &[],
            |ev| events.push(ev),
        );

        let last = events.last().expect("at least one terminal event");
        assert!(last.done, "final event must be done");
        assert!(!last.canceled);
        assert!(last.error.is_none(), "unexpected error: {:?}", last.error);
        assert!(
            last.holders.iter().any(|h| h.pid == own_pid),
            "expected current PID {own_pid} to be detected holding {:?}, got {:?}",
            locked_path,
            last.holders
        );

        // Pre-canceled scan terminates immediately with canceled: true
        let cancel_now = AtomicBool::new(true);
        let mut canceled_events = Vec::new();
        run_lock_scan_streaming(
            2,
            LockTarget::Path(locked_path.to_string_lossy().to_string()),
            Some(5_000),
            &cancel_now,
            &[],
            |ev| canceled_events.push(ev),
        );
        let c_last = canceled_events.last().expect("canceled terminal event");
        assert!(c_last.done && c_last.canceled);

        drop(file);
        let _ = std::fs::remove_file(&locked_path);
        let _ = std::fs::remove_dir(&tmp_dir);
    }

    #[test]
    fn system_pid4_is_critical_and_not_self_protected() {
        let snap_names: HashMap<u32, String> = HashMap::new();
        let mut cache: HashMap<u32, ProcessQuickMeta> = HashMap::new();
        let protected = [1001u32, 2002u32, 3003u32];

        let sys_meta = resolve_process_meta(4, &snap_names, &mut cache, &protected, None);
        assert_eq!(sys_meta.name, "System");
        assert!(sys_meta.is_critical, "PID 4 must be classified as critical OS process");
        assert!(
            !sys_meta.is_self_protected,
            "PID 4 must NOT be classified as PrismBar self-protected"
        );

        let own_meta = resolve_process_meta(1001, &snap_names, &mut cache, &protected, None);
        assert!(own_meta.is_self_protected);
    }

    // ======================= STORY 3.5 STARTUP MANAGER TESTS =======================

    #[test]
    fn startup_entry_id_parser_accepts_canonical_ids_and_rejects_traversal() {
        assert_eq!(
            parse_startup_entry_id("folder:user:Discord.lnk"),
            Ok(StartupEntryId::FolderUser("Discord.lnk".to_string()))
        );
        assert_eq!(
            parse_startup_entry_id("folder:system:SharedApp.lnk"),
            Ok(StartupEntryId::FolderSystem("SharedApp.lnk".to_string()))
        );
        assert_eq!(
            parse_startup_entry_id("reg:hkcu:PrismBar"),
            Ok(StartupEntryId::RegHkcu("PrismBar".to_string()))
        );
        assert_eq!(
            parse_startup_entry_id("reg:hklm:SecurityHealth"),
            Ok(StartupEntryId::RegHklm("SecurityHealth".to_string()))
        );
        assert_eq!(
            parse_startup_entry_id("reg:hklm32:LegacyApp 32"),
            Ok(StartupEntryId::RegHklm32("LegacyApp 32".to_string()))
        );
        assert_eq!(
            parse_startup_entry_id(r"task:\PrismBar\ElevatedHelper"),
            Ok(StartupEntryId::Task(r"\PrismBar\ElevatedHelper".to_string()))
        );

        assert!(!StartupEntryId::FolderUser("a.lnk".into()).is_allowed_in_helper());
        assert!(!StartupEntryId::RegHkcu("a".into()).is_allowed_in_helper());
        assert!(StartupEntryId::FolderSystem("a.lnk".into()).is_allowed_in_helper());
        assert!(StartupEntryId::RegHklm("a".into()).is_allowed_in_helper());
        assert!(StartupEntryId::RegHklm32("a".into()).is_allowed_in_helper());
        assert!(StartupEntryId::Task(r"\MyTask".into()).is_allowed_in_helper());

        // Strict traversal & malformed rejections
        for bad in [
            "",
            "unknown:foo",
            "folder:user:",
            "folder:user:.",
            "folder:user:..",
            r"folder:user:..\evil.lnk",
            "folder:system:../evil.lnk",
            r"folder:system:sub\app.lnk",
            "folder:system:sub/app.lnk",
            "folder:system:C:evil.lnk",
            "folder:user:bad\0name.lnk",
            "reg:hkcu:",
            r"reg:hklm:..\evil",
            "reg:hklm:foo/bar",
            r"reg:hklm32:foo\bar",
            "reg:hklm:nul\0val",
            "task:",
            "task:\\",
            "task:NoLeadingSlash",
            r"task:\PrismBar\..\Evil",
            "task:/Unix/Path",
            r"task:\Double\\Slash",
            r"task:\Trailing\",
            "task:\\Null\0Byte",
        ] {
            assert!(
                parse_startup_entry_id(bad).is_err(),
                "must reject invalid startup entry id: {bad:?}"
            );
        }
    }

    #[test]
    fn startup_approved_binary_codec_matches_windows_reversible_bitmask() {
        assert!(is_startup_approved_enabled(None));
        assert!(is_startup_approved_enabled(Some(&[])));
        assert!(is_startup_approved_enabled(Some(&[0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(is_startup_approved_enabled(Some(&[0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(!is_startup_approved_enabled(Some(&[0x03, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8])));
        assert!(!is_startup_approved_enabled(Some(&[0x07, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8])));

        let enabled_bytes = encode_startup_approved_bytes(true, 133_000_000_000_000_000);
        assert_eq!(enabled_bytes, [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(is_startup_approved_enabled(Some(&enabled_bytes)));

        let ft = 133_770_000_000_000_000u64;
        let disabled_bytes = encode_startup_approved_bytes(false, ft);
        assert_eq!(disabled_bytes[0], 0x03);
        assert_eq!(&disabled_bytes[1..4], &[0, 0, 0]);
        assert_eq!(&disabled_bytes[4..12], &ft.to_le_bytes());
        assert!(!is_startup_approved_enabled(Some(&disabled_bytes)));
    }

    #[test]
    fn windows_command_line_splitter_expander_formatter_and_iso_duration_work() {
        // Quoted path with args
        assert_eq!(
            split_windows_command_line(r#""C:\Program Files\PrismBar\prismbar.exe" --silent --tray"#),
            (
                r"C:\Program Files\PrismBar\prismbar.exe".to_string(),
                "--silent --tray".to_string()
            )
        );
        // Unquoted path WITH spaces (legacy Run entry)
        assert_eq!(
            split_windows_command_line(r"C:\Program Files\Vendor Suite\updater.exe -silent /min"),
            (
                r"C:\Program Files\Vendor Suite\updater.exe".to_string(),
                "-silent /min".to_string()
            )
        );
        // Bare OS binary with args
        assert_eq!(
            split_windows_command_line("rundll32.exe shell32.dll,Control_RunDLL"),
            (
                "rundll32.exe".to_string(),
                "shell32.dll,Control_RunDLL".to_string()
            )
        );
        // Formatting re-quotes paths with spaces
        assert_eq!(
            format_windows_command_line(r"C:\Program Files\App\app.exe", "--minimized"),
            r#""C:\Program Files\App\app.exe" --minimized"#
        );
        assert_eq!(
            format_windows_command_line(r"C:\Tools\app.exe", ""),
            r"C:\Tools\app.exe"
        );

        // Env var expansion (case-insensitive)
        let expanded = expand_windows_env_vars_with(
            r"%SystemRoot%\System32\SecurityHealthSystray.exe",
            |k| (k.eq_ignore_ascii_case("systemroot")).then(|| r"C:\Windows".to_string()),
        );
        assert_eq!(expanded, r"C:\Windows\System32\SecurityHealthSystray.exe");

        // ISO-8601 task delay formatting
        assert_eq!(parse_iso_duration_delay_ru(""), None);
        assert_eq!(parse_iso_duration_delay_ru("PT0S"), None);
        assert_eq!(parse_iso_duration_delay_ru("PT30S"), Some((30, "30 с".to_string())));
        assert_eq!(parse_iso_duration_delay_ru("PT2M"), Some((120, "2 мин".to_string())));
        assert_eq!(parse_iso_duration_delay_ru("PT1M30S"), Some((90, "1 мин 30 с".to_string())));
        assert_eq!(parse_iso_duration_delay_ru("PT1H"), Some((3600, "1 ч".to_string())));
        assert_eq!(parse_iso_duration_delay_ru("PT1H15M"), Some((4500, "1 ч 15 мин".to_string())));
    }

    #[test]
    fn startup_target_validation_never_marks_valid_os_binaries_broken_and_detects_missing_files() {
        for valid in [
            "cmd.exe",
            "rundll32.exe",
            r"%SystemRoot%\System32\cmd.exe",
            r"%WINDIR%\explorer.exe",
        ] {
            let (resolved, exists, openable, reason) = validate_startup_target(valid);
            assert!(
                exists && openable && reason.is_none(),
                "valid OS binary {valid:?} must NOT be marked broken (resolved={resolved:?}, reason={reason:?})"
            );
        }

        let (_, exists_missing, openable_missing, reason_missing) =
            validate_startup_target(r"C:\NonExistent_PrismBar_Startup_99999\ghost.exe");
        assert!(!exists_missing);
        assert!(!openable_missing);
        assert!(reason_missing.is_some());
    }

    #[test]
    fn startup_lnk_create_read_edit_args_collision_and_broken_detection_in_temp_dir() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "prismbar_startup_test_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let startup_dir = tmp_dir.join("Startup");
        std::fs::create_dir_all(&startup_dir).expect("create temp startup dir");

        let dummy_exe = tmp_dir.join("DemoApp.exe");
        std::fs::write(&dummy_exe, b"MZ-demo").expect("write dummy exe");

        // 1. Reject unsupported extension and folder
        let bad_txt = tmp_dir.join("readme.txt");
        std::fs::write(&bad_txt, b"hello").expect("write txt");
        assert!(add_startup_program_into_dir(&bad_txt.to_string_lossy(), &startup_dir).is_err());
        assert!(add_startup_program_into_dir(&tmp_dir.to_string_lossy(), &startup_dir).is_err());

        // 2. Add `.exe` creates real `.lnk`
        let (name1, disp1, lnk1) =
            add_startup_program_into_dir(&dummy_exe.to_string_lossy(), &startup_dir)
                .expect("create first lnk");
        assert_eq!(name1, "DemoApp.lnk");
        assert_eq!(disp1, "DemoApp");
        assert!(lnk1.exists());

        // 3. Read back `.lnk` and edit arguments
        let parsed1 = read_lnk_target_and_args(&lnk1).expect("read lnk");
        assert!(parsed1.target_path.to_lowercase().ends_with("demoapp.exe"));
        assert_eq!(parsed1.args, "");

        edit_lnk_arguments_at(&lnk1, "--minimized --tray").expect("edit lnk args");
        let parsed1_edited = read_lnk_target_and_args(&lnk1).expect("read edited lnk");
        assert_eq!(parsed1_edited.args, "--minimized --tray");

        // 4. Adding same `.exe` again creates unique collision-free `DemoApp (2).lnk`
        let (name2, _, lnk2) =
            add_startup_program_into_dir(&dummy_exe.to_string_lossy(), &startup_dir)
                .expect("create second lnk");
        assert_eq!(name2, "DemoApp (2).lnk");
        assert!(lnk2.exists());

        // 5. Enumerate folder: healthy entries detected; disabled map respected
        let mut approved = HashMap::new();
        approved.insert("demoapp (2).lnk".to_string(), false);
        let listed = enumerate_startup_folder_entries(&startup_dir.to_string_lossy(), false, &approved);
        assert_eq!(listed.len(), 2);
        let e1 = listed.iter().find(|e| e.id == "folder:user:DemoApp.lnk").unwrap();
        let e2 = listed.iter().find(|e| e.id == "folder:user:DemoApp (2).lnk").unwrap();
        assert!(e1.enabled);
        assert!(!e1.is_broken);
        assert_eq!(e1.args, "--minimized --tray");
        assert!(e1.can_edit_args);
        assert!(!e2.enabled);

        // 6. Delete target exe -> entries become accurately flagged `is_broken = true`
        std::fs::remove_file(&dummy_exe).expect("remove dummy exe");
        let listed_broken = enumerate_startup_folder_entries(&startup_dir.to_string_lossy(), false, &approved);
        assert!(listed_broken.iter().all(|e| e.is_broken));
        assert!(listed_broken.iter().all(|e| e.broken_reason.is_some()));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn helper_startup_dispatch_rejects_user_scope_and_traversal_ids() {
        assert!(matches!(
            exec_system_startup_toggle("folder:user:Discord.lnk", false),
            Err(HelperError::InvalidRequest(_))
        ));
        assert!(matches!(
            exec_system_startup_toggle("reg:hkcu:PrismBar", false),
            Err(HelperError::InvalidRequest(_))
        ));
        assert!(matches!(
            exec_system_startup_toggle(r"folder:system:..\evil.lnk", false),
            Err(HelperError::InvalidRequest(_))
        ));
        assert!(matches!(
            exec_system_startup_manage(r"task:\..\evil", SystemStartupManageAction::Delete, None),
            Err(HelperError::InvalidRequest(_))
        ));
    }
}
