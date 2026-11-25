//! Lock & Port Inspector backend (`AD-5`, `AD-7`, `AD-11`, `AD-14`, `AD-15`).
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
//! Story 3.5 will extend this module with the 4-source Startup Manager.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::{c_void, CString};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use windows::core::{PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, DuplicateHandle, GetLastError, DUPLICATE_SAME_ACCESS, ERROR_ACCESS_DENIED,
    ERROR_INSUFFICIENT_BUFFER, ERROR_MORE_DATA, ERROR_SUCCESS, HANDLE, LUID,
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
    CreateFileW, GetFileType, QueryDosDeviceW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_DISK, OPEN_EXISTING,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::IO::CancelSynchronousIo;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::RestartManager::{
    RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY,
    RM_PROCESS_INFO,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, OpenProcess, OpenProcessToken,
    OpenThread, QueryFullProcessImageNameW, PROCESS_DUP_HANDLE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, THREAD_SYNCHRONIZE, THREAD_TERMINATE,
};

use crate::coordinator::LockTarget;
use crate::elevated_helper;
use crate::icon_cache;
use crate::telemetry::{decode_iphelper_port, is_critical_os_process, tcp_state_label};
use crate::win_shell::wide;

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
}
