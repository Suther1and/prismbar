use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{c_void, CString};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use sysinfo::{
    CpuRefreshKind, DiskKind, Disks, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate,
    RefreshKind, System, UpdateKind,
};
use windows::core::{PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, FreeLibrary, ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, HANDLE, HMODULE,
    HWND, LPARAM, STILL_ACTIVE, WIN32_ERROR, WPARAM,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
    MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
};
use windows::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    CreateProcessW, GetCurrentProcessId, GetExitCodeProcess, OpenProcess, SetPriorityClass,
    TerminateProcess, WaitForSingleObject, ABOVE_NORMAL_PRIORITY_CLASS,
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_NEW_PROCESS_GROUP, HIGH_PRIORITY_CLASS,
    IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SUSPEND_RESUME,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, STARTUPINFOW,
};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, ShellExecuteW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetWindowThreadProcessId, IsWindow, PostMessageW, SW_SHOWNORMAL, WM_CLOSE,
};

use crate::elevated_helper::{self, SafeProcessPriority};
use crate::icon_cache::{self, IconCache};
use crate::win_shell::wide;
use crate::windows_tracker::{
    enumerate_window_process_meta, extract_icon_for_path, extract_icon_for_path_cached,
    friendly_exe_name, hicon_to_data_url, terminate_process_pids, WindowProcessMeta,
};

const BYTES_PER_GIB: f64 = 1_073_741_824.0;
const NVML_SUCCESS: i32 = 0;
const NVML_ERROR_UNINITIALIZED: i32 = 1;
const NVML_ERROR_INSUFFICIENT_SIZE: i32 = 7;
const NVML_ERROR_GPU_IS_LOST: i32 = 15;
const NVML_ERROR_RESET_REQUIRED: i32 = 18;
const NVML_VALUE_NOT_AVAILABLE_U64: u64 = u64::MAX;
const NVML_TDR_RETRY_COOLDOWN: Duration = Duration::from_secs(15);
const DISK_CACHE_TTL: Duration = Duration::from_secs(30);
const TELEMETRY_SAMPLE_MIN_INTERVAL: Duration = Duration::from_secs(2);
const DEFAULT_PROCESS_LIMIT: usize = 5;
const UNIFIED_PROCESS_LIMIT: usize = 16;

pub const PERFORMANCE_HISTORY_CAPACITY: usize = 60;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiskHeadroomInfo {
    pub mount: String,
    pub name: String,
    pub used_gb: f32,
    pub total_gb: f32,
    pub free_gb: f32,
    pub used_pct: u8,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub read_bytes_per_sec: u64,
    #[serde(default)]
    pub write_bytes_per_sec: u64,
    #[serde(default)]
    pub active_pct: f32,
    #[serde(default)]
    pub temp_c: Option<i32>,
    #[serde(default)]
    pub physical_drive_index: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GpuAdapterMetrics {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub is_discrete: bool,
    pub luid_high: i32,
    pub luid_low: u32,
    pub utilization_pct: u32,
    pub temp_c: Option<u32>,
    pub vram_used_gb: f32,
    pub vram_total_gb: f32,
    pub vram_pct: u32,
    pub shared_vram_used_gb: f32,
    pub shared_vram_total_gb: f32,
    pub power_w: Option<f32>,
    pub clock_mhz: Option<u32>,
    pub encode_pct: Option<u32>,
    pub decode_pct: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TopProcessInfo {
    pub pid: u32,
    pub pids: Vec<u32>,
    pub name: String,
    pub mem_gb: f32,
    pub vram_gb: f32,
    pub uses_gpu: bool,
    pub cpu_pct: u32,
    #[serde(default)]
    pub cpu_pct_exact: f32,
    #[serde(default)]
    pub gpu_pct: f32,
    pub icon_data: Option<String>,
    #[serde(default)]
    pub icon_key: Option<String>,
    #[serde(default)]
    pub hwnd: Option<isize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryState {
    pub cpu_name: String,
    pub cpu_pct: u32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_pct: u32,
    pub gpu_available: bool,
    pub gpu_name: String,
    pub gpu_pct: u32,
    pub gpu_temp_c: u32,
    pub vram_used_gb: f32,
    pub vram_total_gb: f32,
    pub vram_pct: u32,
    pub top_processes: Vec<TopProcessInfo>,
    pub gpu_processes: Vec<TopProcessInfo>,
    #[serde(default)]
    pub disks: Vec<DiskHeadroomInfo>,
}

/// Alias matching Wave 1B naming while preserving full compatibility with `TelemetryState`.
pub type TelemetrySnapshot = TelemetryState;

/// Consolidated single-source snapshot (`FR-25`, `AD-14`) unifying system telemetry,
/// multi-GPU metrics, per-core CPU, RAM commit/cache, per-disk I/O + NVMe temps,
/// 3-tier Sensor Layer, group-aggregated Top-3 consumers, and shared `NetworkSnapshot`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UnifiedTelemetrySnapshot {
    pub timestamp_ms: u64,
    pub cpu_name: String,
    #[serde(default)]
    pub cpu_model_full: String,
    pub cpu_pct: u32,
    pub cpu_freq_ghz: Option<f32>,
    pub cpu_cores: u32,
    #[serde(default)]
    pub cpu_physical_cores: u32,
    #[serde(default)]
    pub cpu_per_core_pct: Vec<f32>,
    pub cpu_temp_c: Option<f32>,
    #[serde(default)]
    pub total_thread_count: u32,
    #[serde(default)]
    pub total_handle_count: u32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_pct: u32,
    #[serde(default)]
    pub ram_available_gb: f32,
    #[serde(default)]
    pub ram_cached_gb: f32,
    #[serde(default)]
    pub ram_commit_used_gb: f32,
    #[serde(default)]
    pub ram_commit_limit_gb: f32,
    #[serde(default)]
    pub ram_paged_pool_gb: f32,
    #[serde(default)]
    pub ram_non_paged_pool_gb: f32,
    pub gpu_available: bool,
    pub gpu_name: String,
    pub gpu_pct: u32,
    pub gpu_temp_c: Option<u32>,
    pub vram_used_gb: f32,
    pub vram_total_gb: f32,
    pub vram_pct: u32,
    #[serde(default)]
    pub gpus: Vec<GpuAdapterMetrics>,
    pub disks: Vec<DiskHeadroomInfo>,
    pub disk_read_bytes_per_sec: u64,
    pub disk_write_bytes_per_sec: u64,
    pub nvme_temp_c: Option<i32>,
    pub network: crate::network_monitor::NetworkSnapshot,
    pub uptime_secs: u64,
    pub total_process_count: u32,
    pub top_processes: Vec<TopProcessInfo>,
    pub gpu_processes: Vec<TopProcessInfo>,
    #[serde(default)]
    pub top_cpu_processes: Vec<TopProcessInfo>,
    #[serde(default)]
    pub top_ram_processes: Vec<TopProcessInfo>,
    #[serde(default)]
    pub top_gpu_processes: Vec<TopProcessInfo>,
    #[serde(default)]
    pub sensors: crate::sensors::SensorLayerSnapshot,
}

/// Bounded 60-sample backend telemetry ring buffer so opening Performance hydrates immediately.
#[derive(Debug, Clone)]
pub struct TelemetryHistoryRing {
    capacity: usize,
    entries: VecDeque<UnifiedTelemetrySnapshot>,
}

impl TelemetryHistoryRing {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            entries: VecDeque::with_capacity(cap),
        }
    }

    pub fn push(&mut self, snap: UnifiedTelemetrySnapshot) {
        if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(snap);
    }

    pub fn snapshot_vec(&self) -> Vec<UnifiedTelemetrySnapshot> {
        self.entries.iter().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

static PERF_HISTORY_RING: OnceLock<Mutex<TelemetryHistoryRing>> = OnceLock::new();

fn perf_history_lock() -> &'static Mutex<TelemetryHistoryRing> {
    PERF_HISTORY_RING.get_or_init(|| Mutex::new(TelemetryHistoryRing::new(PERFORMANCE_HISTORY_CAPACITY)))
}

pub fn push_performance_history(snap: UnifiedTelemetrySnapshot) {
    let mut ring = perf_history_lock().lock().unwrap_or_else(|e| e.into_inner());
    ring.push(snap);
}

pub fn get_performance_history_snapshot() -> Vec<UnifiedTelemetrySnapshot> {
    let ring = perf_history_lock().lock().unwrap_or_else(|e| e.into_inner());
    ring.snapshot_vec()
}

pub fn clear_performance_history() {
    let mut ring = perf_history_lock().lock().unwrap_or_else(|e| e.into_inner());
    ring.clear();
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawDiskSample {
    pub mount: String,
    pub name: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct RawProcessSample {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub raw_name: String,
    pub exe_path: Option<String>,
    pub mem_bytes: u64,
    pub cpu_pct_normalized: f32,
    pub disk_read_bytes_per_sec: u64,
    pub disk_write_bytes_per_sec: u64,
    pub start_time_secs: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GpuProcessSample {
    pub vram_bytes: u64,
    pub active_context: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GpuTelemetrySnapshot {
    pub available: bool,
    pub name: String,
    pub gpu_pct: u32,
    pub temp_c: u32,
    pub vram_used_gb: f32,
    pub vram_total_gb: f32,
    pub vram_pct: u32,
    pub per_pid_gpu: HashMap<u32, GpuProcessSample>,
}

impl GpuTelemetrySnapshot {
    pub fn unavailable() -> Self {
        Self {
            available: false,
            name: "GPU".to_string(),
            gpu_pct: 0,
            temp_c: 0,
            vram_used_gb: 0.0,
            vram_total_gb: 0.0,
            vram_pct: 0,
            per_pid_gpu: HashMap::new(),
        }
    }
}

// Dynamic NVML bindings (zero build dependency on CUDA SDK — loads nvml.dll directly from NVIDIA driver)
#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

#[repr(C)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessInfoV1 {
    pid: u32,
    used_gpu_memory: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NvmlProcessInfoV2 {
    pid: u32,
    used_gpu_memory: u64,
    gpu_instance_id: u32,
    compute_instance_id: u32,
}

type NvmlDevice = *mut c_void;
type FnInit = unsafe extern "C" fn() -> i32;
type FnShutdown = unsafe extern "C" fn() -> i32;
type FnGetDeviceCount = unsafe extern "C" fn(*mut u32) -> i32;
type FnGetHandle = unsafe extern "C" fn(u32, *mut NvmlDevice) -> i32;
type FnGetName = unsafe extern "C" fn(NvmlDevice, *mut u8, u32) -> i32;
type FnGetUtil = unsafe extern "C" fn(NvmlDevice, *mut NvmlUtilization) -> i32;
type FnGetTemp = unsafe extern "C" fn(NvmlDevice, u32, *mut u32) -> i32;
type FnGetMem = unsafe extern "C" fn(NvmlDevice, *mut NvmlMemory) -> i32;
type FnGetPower = unsafe extern "C" fn(NvmlDevice, *mut u32) -> i32;
type FnGetClock = unsafe extern "C" fn(NvmlDevice, u32, *mut u32) -> i32;
type FnGetEncDecUtil = unsafe extern "C" fn(NvmlDevice, *mut u32, *mut u32) -> i32;
type FnGetRunningProcsV2 = unsafe extern "C" fn(NvmlDevice, *mut u32, *mut NvmlProcessInfoV2) -> i32;
type FnGetRunningProcsV1 = unsafe extern "C" fn(NvmlDevice, *mut u32, *mut NvmlProcessInfoV1) -> i32;

#[derive(Clone, Copy)]
enum NvmlProcQueryFn {
    V2(FnGetRunningProcsV2),
    V1(FnGetRunningProcsV1),
}

struct NvmlDeviceSlot {
    handle: NvmlDevice,
    gpu_name: String,
    raw_name: String,
}

struct NvmlApi {
    hmod: HMODULE,
    shutdown: Option<FnShutdown>,
    devices: Vec<NvmlDeviceSlot>,
    get_util: FnGetUtil,
    get_temp: FnGetTemp,
    get_mem: FnGetMem,
    get_power: Option<FnGetPower>,
    get_clock: Option<FnGetClock>,
    get_encoder_util: Option<FnGetEncDecUtil>,
    get_decoder_util: Option<FnGetEncDecUtil>,
    get_graphics_procs: Option<NvmlProcQueryFn>,
    get_compute_procs: Option<NvmlProcQueryFn>,
}

#[derive(Debug, Clone)]
pub struct NvmlDeviceMetrics {
    pub index: u32,
    pub name: String,
    pub raw_name: String,
    pub gpu_pct: u32,
    pub temp_c: Option<u32>,
    pub vram_used_gb: f32,
    pub vram_total_gb: f32,
    pub vram_pct: u32,
    pub power_w: Option<f32>,
    pub clock_mhz: Option<u32>,
    pub encode_pct: Option<u32>,
    pub decode_pct: Option<u32>,
}

impl NvmlApi {
    fn teardown(self) {
        unsafe {
            if let Some(shutdown) = self.shutdown {
                let _ = shutdown();
            }
            if !self.hmod.is_invalid() {
                let _ = FreeLibrary(self.hmod);
            }
        }
    }
}

unsafe impl Send for NvmlApi {}
unsafe impl Sync for NvmlApi {}

#[derive(Default)]
struct NvmlHolder {
    api: Option<NvmlApi>,
    last_init_attempt: Option<Instant>,
    permanently_unavailable: bool,
}

enum NvmlInitOutcome {
    Ready(NvmlApi),
    NotInstalled,
    TransientFailure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NvmlQueryHealth {
    Healthy,
    PartialDegraded,
    LostNeedsReset,
}

/// Returns `true` when an NVML status code indicates driver TDR/reset or lost GPU context.
pub fn is_nvml_fatal_code(rc: i32) -> bool {
    matches!(
        rc,
        NVML_ERROR_UNINITIALIZED | NVML_ERROR_GPU_IS_LOST | NVML_ERROR_RESET_REQUIRED
    )
}

/// Classifies the trio of primary NVML polling return codes (`util`, `temp`, `mem`).
pub fn classify_nvml_query_codes(rc_util: i32, rc_temp: i32, rc_mem: i32) -> NvmlQueryHealth {
    if is_nvml_fatal_code(rc_util) || is_nvml_fatal_code(rc_temp) || is_nvml_fatal_code(rc_mem) {
        return NvmlQueryHealth::LostNeedsReset;
    }
    if rc_util != NVML_SUCCESS && rc_temp != NVML_SUCCESS && rc_mem != NVML_SUCCESS {
        return NvmlQueryHealth::LostNeedsReset;
    }
    if rc_util == NVML_SUCCESS && rc_temp == NVML_SUCCESS && rc_mem == NVML_SUCCESS {
        NvmlQueryHealth::Healthy
    } else {
        NvmlQueryHealth::PartialDegraded
    }
}

struct CachedDiskHeadroom {
    disks: Vec<DiskHeadroomInfo>,
    refreshed_at: Instant,
}

#[derive(Clone)]
struct CachedRawTelemetry {
    refreshed_at: Instant,
    cpu_name: String,
    cpu_model_full: String,
    cpu_pct: u32,
    cpu_freq_ghz: Option<f32>,
    cpu_cores: u32,
    cpu_physical_cores: u32,
    cpu_per_core_pct: Vec<f32>,
    total_thread_count: u32,
    total_handle_count: u32,
    ram_used_bytes: u64,
    ram_total_bytes: u64,
    ram_available_bytes: u64,
    ram_cached_bytes: u64,
    ram_commit_used_bytes: u64,
    ram_commit_limit_bytes: u64,
    ram_paged_pool_bytes: u64,
    ram_non_paged_pool_bytes: u64,
    disk_read_bytes_per_sec: u64,
    disk_write_bytes_per_sec: u64,
    uptime_secs: u64,
    total_process_count: u32,
    samples: Vec<RawProcessSample>,
    gpu: Option<GpuTelemetrySnapshot>,
    nvml_devices: Vec<NvmlDeviceMetrics>,
}

struct TelemetrySamplerState {
    sys: System,
    cached: Option<CachedRawTelemetry>,
    last_disk_io_at: Option<Instant>,
}

static NVML_STATE: OnceLock<Mutex<NvmlHolder>> = OnceLock::new();
static SYS_STATE: OnceLock<Mutex<TelemetrySamplerState>> = OnceLock::new();
static DISK_CACHE: OnceLock<Mutex<Option<CachedDiskHeadroom>>> = OnceLock::new();

fn round_gb_1(bytes: u64) -> f32 {
    (((bytes as f64 / BYTES_PER_GIB) * 10.0).round() / 10.0) as f32
}

fn normalize_disk_mount(raw: &str) -> String {
    let trimmed = raw.trim().replace('/', "\\");
    if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        trimmed.chars().take(2).collect::<String>().to_ascii_uppercase()
    } else {
        trimmed
    }
}

/// Pure storage-headroom builder turning raw mounted-volume samples into sorted `DiskHeadroomInfo`
/// entries (`C:` first, then alphabetical), skipping zero-byte pseudo-volumes and deduplicating mounts.
pub fn build_disk_headroom_list(raw: &[RawDiskSample]) -> Vec<DiskHeadroomInfo> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<DiskHeadroomInfo> = Vec::new();

    for sample in raw {
        if sample.total_bytes == 0 {
            continue;
        }
        let mount = normalize_disk_mount(&sample.mount);
        if mount.is_empty() {
            continue;
        }
        let key = mount.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }

        let free_bytes = sample.available_bytes.min(sample.total_bytes);
        let used_bytes = sample.total_bytes.saturating_sub(free_bytes);
        let used_pct = ((used_bytes as f64 / sample.total_bytes as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8;
        let label = sample.name.trim();
        let name = if label.is_empty() {
            mount.clone()
        } else {
            label.to_string()
        };

        out.push(DiskHeadroomInfo {
            mount,
            name,
            used_gb: round_gb_1(used_bytes),
            total_gb: round_gb_1(sample.total_bytes),
            free_gb: round_gb_1(free_bytes),
            used_pct,
            kind: String::new(),
            read_bytes_per_sec: 0,
            write_bytes_per_sec: 0,
            active_pct: 0.0,
            temp_c: None,
            physical_drive_index: None,
        });
    }

    out.sort_by(|a, b| {
        let a_is_c = a.mount.eq_ignore_ascii_case("C:");
        let b_is_c = b.mount.eq_ignore_ascii_case("C:");
        b_is_c
            .cmp(&a_is_c)
            .then_with(|| a.mount.to_ascii_lowercase().cmp(&b.mount.to_ascii_lowercase()))
    });
    out
}

/// Returns mounted disk headroom refreshed at most once every 30 seconds so telemetry polling causes zero disk thrash.
pub fn get_disks_headroom_cached() -> Vec<DiskHeadroomInfo> {
    let cache = DISK_CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.as_ref() {
            if entry.refreshed_at.elapsed() < DISK_CACHE_TTL {
                return entry.disks.clone();
            }
        }
    }

    let disks = Disks::new_with_refreshed_list();
    let mut kind_by_mount: HashMap<String, String> = HashMap::new();
    let samples: Vec<RawDiskSample> = disks
        .iter()
        .map(|d| {
            let mount_raw = d.mount_point().to_string_lossy().to_string();
            let norm = normalize_disk_mount(&mount_raw);
            let kind_str = match d.kind() {
                DiskKind::SSD => "SSD",
                DiskKind::HDD => "HDD",
                DiskKind::Unknown(_) => "Диск",
            };
            if !norm.is_empty() {
                kind_by_mount.insert(norm.to_ascii_lowercase(), kind_str.to_string());
            }
            RawDiskSample {
                mount: mount_raw,
                name: d.name().to_string_lossy().to_string(),
                total_bytes: d.total_space(),
                available_bytes: d.available_space(),
            }
        })
        .collect();
    let mut built = build_disk_headroom_list(&samples);
    for d in &mut built {
        if let Some(k) = kind_by_mount.get(&d.mount.to_ascii_lowercase()) {
            d.kind = k.clone();
        }
    }

    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(CachedDiskHeadroom {
        disks: built.clone(),
        refreshed_at: Instant::now(),
    });
    built
}

fn sanitize_nvml_vram_bytes(raw: u64) -> u64 {
    if raw == NVML_VALUE_NOT_AVAILABLE_U64 {
        0
    } else {
        raw
    }
}

/// Merges NVML graphics and compute running-process lists per PID cleanly,
/// treating `NVML_VALUE_NOT_AVAILABLE` (`u64::MAX`) as `0` bytes while preserving `active_context`.
pub fn merge_nvml_process_lists(
    graphics: &[(u32, u64)],
    compute: &[(u32, u64)],
) -> HashMap<u32, GpuProcessSample> {
    let mut map: HashMap<u32, GpuProcessSample> = HashMap::new();
    for &(pid, raw_bytes) in graphics.iter().chain(compute.iter()) {
        if pid == 0 {
            continue;
        }
        let clean_bytes = sanitize_nvml_vram_bytes(raw_bytes);
        let entry = map.entry(pid).or_default();
        entry.active_context = true;
        entry.vram_bytes = entry.vram_bytes.saturating_add(clean_bytes);
    }
    map
}

fn is_excluded_telemetry_process(raw_name: &str) -> bool {
    let low = raw_name.trim().to_ascii_lowercase();
    if (low.starts_with("testbar") || low.starts_with("prismbar")) && low.ends_with(".exe") {
        return true;
    }
    matches!(
        low.as_str(),
        ""
            | "system"
            | "system idle process"
            | "registry"
            | "memory compression"
            | "idle"
            | "svchost.exe"
            | "dwm.exe"
    )
}

/// Pure multi-PID process-group aggregator producing BOTH:
/// - `top_processes`: top RAM consumers for Work («Кто сейчас ест память»)
/// - `gpu_processes`: top GPU VRAM + active GPU / RAM consumers for Studio («Активные процессы GPU / ОЗУ»)
pub fn aggregate_process_groups<FIcon>(
    samples: &[RawProcessSample],
    gpu_by_pid: &HashMap<u32, GpuProcessSample>,
    limit: usize,
    mut resolve_icon: FIcon,
) -> (Vec<TopProcessInfo>, Vec<TopProcessInfo>)
where
    FIcon: FnMut(&str) -> Option<String>,
{
    struct GroupAcc {
        display_name: String,
        primary_pid: u32,
        primary_mem: u64,
        primary_vram: u64,
        pids: HashSet<u32>,
        total_mem: u64,
        total_vram: u64,
        uses_gpu: bool,
        total_cpu: f32,
        exe_path: Option<String>,
    }

    let mut groups: HashMap<String, GroupAcc> = HashMap::new();

    for sample in samples {
        if sample.pid == 0 || is_excluded_telemetry_process(&sample.raw_name) {
            continue;
        }
        let nice_name = sample
            .exe_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(friendly_exe_name)
            .unwrap_or_else(|| {
                let trimmed = sample.raw_name.trim();
                trimmed
                    .strip_suffix(".exe")
                    .or_else(|| trimmed.strip_suffix(".EXE"))
                    .unwrap_or(trimmed)
                    .to_string()
            });
        if nice_name.trim().is_empty() {
            continue;
        }
        let group_key = nice_name.to_lowercase();
        let gpu_info = gpu_by_pid.get(&sample.pid).copied().unwrap_or_default();

        match groups.get_mut(&group_key) {
            Some(acc) => {
                acc.pids.insert(sample.pid);
                acc.total_mem = acc.total_mem.saturating_add(sample.mem_bytes);
                acc.total_vram = acc.total_vram.saturating_add(gpu_info.vram_bytes);
                acc.uses_gpu |= gpu_info.active_context || gpu_info.vram_bytes > 0;
                acc.total_cpu += sample.cpu_pct_normalized.max(0.0);
                if acc.exe_path.is_none() && sample.exe_path.is_some() {
                    acc.exe_path = sample.exe_path.clone();
                }
                if sample.mem_bytes > acc.primary_mem
                    || (sample.mem_bytes == acc.primary_mem
                        && gpu_info.vram_bytes > acc.primary_vram)
                {
                    acc.primary_pid = sample.pid;
                    acc.primary_mem = sample.mem_bytes;
                    acc.primary_vram = gpu_info.vram_bytes;
                }
            }
            None => {
                let mut pids = HashSet::new();
                pids.insert(sample.pid);
                groups.insert(
                    group_key,
                    GroupAcc {
                        display_name: nice_name,
                        primary_pid: sample.pid,
                        primary_mem: sample.mem_bytes,
                        primary_vram: gpu_info.vram_bytes,
                        pids,
                        total_mem: sample.mem_bytes,
                        total_vram: gpu_info.vram_bytes,
                        uses_gpu: gpu_info.active_context || gpu_info.vram_bytes > 0,
                        total_cpu: sample.cpu_pct_normalized.max(0.0),
                        exe_path: sample.exe_path.clone(),
                    },
                );
            }
        }
    }

    struct BuiltGroup {
        info: TopProcessInfo,
        mem_bytes: u64,
        vram_bytes: u64,
        exe_path: Option<String>,
    }

    let mut built: Vec<BuiltGroup> = groups
        .into_values()
        .map(|acc| {
            let mut pids: Vec<u32> = acc.pids.into_iter().collect();
            pids.sort_unstable();
            BuiltGroup {
                info: TopProcessInfo {
                    pid: acc.primary_pid,
                    pids,
                    name: acc.display_name,
                    mem_gb: round_gb_1(acc.total_mem),
                    vram_gb: round_gb_1(acc.total_vram),
                    uses_gpu: acc.uses_gpu,
                    cpu_pct: acc.total_cpu.round().clamp(0.0, 100.0) as u32,
                    cpu_pct_exact: ((acc.total_cpu * 10.0).round() / 10.0).clamp(0.0, 100.0),
                    gpu_pct: 0.0,
                    icon_data: None,
                    icon_key: None,
                    hwnd: None,
                },
                mem_bytes: acc.total_mem,
                vram_bytes: acc.total_vram,
                exe_path: acc.exe_path,
            }
        })
        .collect();

    let mut icon_memo: HashMap<String, Option<String>> = HashMap::new();
    let mut get_icon = |exe: &Option<String>| -> Option<String> {
        let path = exe.as_deref()?;
        if let Some(cached) = icon_memo.get(path) {
            return cached.clone();
        }
        let resolved = resolve_icon(path);
        icon_memo.insert(path.to_string(), resolved.clone());
        resolved
    };

    // 1. RAM-sorted top processes (Work: "Кто сейчас ест память")
    built.sort_by(|a, b| {
        b.mem_bytes
            .cmp(&a.mem_bytes)
            .then_with(|| b.vram_bytes.cmp(&a.vram_bytes))
            .then_with(|| a.info.name.to_lowercase().cmp(&b.info.name.to_lowercase()))
    });
    let top_processes: Vec<TopProcessInfo> = built
        .iter()
        .take(limit)
        .map(|g| {
            let mut info = g.info.clone();
            info.icon_data = get_icon(&g.exe_path);
            info
        })
        .collect();

    // 2. GPU VRAM + active GPU context + RAM-sorted processes (Studio: "Активные процессы GPU / ОЗУ")
    built.sort_by(|a, b| {
        (b.vram_bytes > 0)
            .cmp(&(a.vram_bytes > 0))
            .then_with(|| b.vram_bytes.cmp(&a.vram_bytes))
            .then_with(|| b.info.uses_gpu.cmp(&a.info.uses_gpu))
            .then_with(|| b.mem_bytes.cmp(&a.mem_bytes))
            .then_with(|| a.info.name.to_lowercase().cmp(&b.info.name.to_lowercase()))
    });
    let gpu_processes: Vec<TopProcessInfo> = built
        .iter()
        .take(limit)
        .map(|g| {
            let mut info = g.info.clone();
            info.icon_data = get_icon(&g.exe_path);
            info
        })
        .collect();

    (top_processes, gpu_processes)
}

fn resolve_group_hwnd(primary_pid: u32, pids: &[u32], pid_to_hwnd: &HashMap<u32, isize>) -> Option<isize> {
    if let Some(&hwnd) = pid_to_hwnd.get(&primary_pid) {
        if hwnd != 0 {
            return Some(hwnd);
        }
    }
    pids.iter()
        .find_map(|pid| pid_to_hwnd.get(pid).copied().filter(|&h| h != 0))
}

/// Pure multi-PID process-group aggregator for Wave 1B icon-key IPC (`AD-6`):
/// populates `icon_key` (leaving `icon_data: None`), maps focusable `hwnd` via `pid_to_hwnd`,
/// and returns deduplicated `(icon_key, exe_path)` source registrations for cache reload on LRU eviction.
pub fn aggregate_process_groups_with_icons<FKey>(
    samples: &[RawProcessSample],
    gpu_by_pid: &HashMap<u32, GpuProcessSample>,
    pid_to_hwnd: &HashMap<u32, isize>,
    limit: usize,
    mut resolve_icon_key: FKey,
) -> (Vec<TopProcessInfo>, Vec<TopProcessInfo>, Vec<(String, String)>)
where
    FKey: FnMut(&str) -> Option<String>,
{
    let mut exe_by_name_lower: HashMap<String, String> = HashMap::new();
    for s in samples {
        if s.pid == 0 || is_excluded_telemetry_process(&s.raw_name) {
            continue;
        }
        if let Some(exe) = s.exe_path.as_deref().filter(|p| !p.trim().is_empty()) {
            let key = friendly_exe_name(exe).to_lowercase();
            exe_by_name_lower
                .entry(key)
                .or_insert_with(|| exe.trim().to_string());
        }
    }

    let (mut top_processes, mut gpu_processes) =
        aggregate_process_groups(samples, gpu_by_pid, limit, |_| None);

    let mut memo: HashMap<String, Option<String>> = HashMap::new();
    let mut seen_sources: HashSet<String> = HashSet::new();
    let mut icon_sources: Vec<(String, String)> = Vec::new();

    let mut enrich = |item: &mut TopProcessInfo| {
        item.icon_data = None;
        item.hwnd = resolve_group_hwnd(item.pid, &item.pids, pid_to_hwnd);
        let group_key = item.name.to_lowercase();
        let Some(exe_path) = exe_by_name_lower.get(&group_key) else {
            return;
        };
        let resolved_key = if let Some(cached) = memo.get(exe_path) {
            cached.clone()
        } else {
            let k = resolve_icon_key(exe_path);
            memo.insert(exe_path.clone(), k.clone());
            k
        };
        if let Some(k) = resolved_key {
            if seen_sources.insert(k.clone()) {
                icon_sources.push((k.clone(), exe_path.clone()));
            }
            item.icon_key = Some(k);
        }
    };

    for item in &mut top_processes {
        enrich(item);
    }
    for item in &mut gpu_processes {
        enrich(item);
    }

    (top_processes, gpu_processes, icon_sources)
}

/// Pure assembler turning CPU/RAM metrics, optional NVML snapshot, and process samples into `TelemetryState`.
/// Gracefully handles `gpu == None` (NVML absent) without crashing or fabricating GPU data.
pub fn build_telemetry_state<FIcon>(
    cpu_name: String,
    cpu_pct: u32,
    ram_used_bytes: u64,
    ram_total_bytes: u64,
    gpu: Option<GpuTelemetrySnapshot>,
    samples: &[RawProcessSample],
    resolve_icon: FIcon,
) -> TelemetryState
where
    FIcon: FnMut(&str) -> Option<String>,
{
    let total_ram = ram_total_bytes.max(1);
    let ram_total_gb = (total_ram as f64 / BYTES_PER_GIB).round() as f32;
    let ram_used_gb = round_gb_1(ram_used_bytes);
    let ram_pct = ((ram_used_bytes as f64 / total_ram as f64) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u32;

    let gpu_snap = gpu.unwrap_or_else(GpuTelemetrySnapshot::unavailable);
    let (top_processes, gpu_processes) = aggregate_process_groups(
        samples,
        &gpu_snap.per_pid_gpu,
        DEFAULT_PROCESS_LIMIT,
        resolve_icon,
    );

    TelemetryState {
        cpu_name,
        cpu_pct: cpu_pct.min(100),
        ram_used_gb,
        ram_total_gb,
        ram_pct,
        gpu_available: gpu_snap.available,
        gpu_name: gpu_snap.name,
        gpu_pct: gpu_snap.gpu_pct.min(100),
        gpu_temp_c: gpu_snap.temp_c,
        vram_used_gb: gpu_snap.vram_used_gb,
        vram_total_gb: gpu_snap.vram_total_gb,
        vram_pct: gpu_snap.vram_pct.min(100),
        top_processes,
        gpu_processes,
        disks: Vec::new(),
    }
}

/// Pure assembler for icon-key + HWND + disk headroom telemetry snapshots.
pub fn build_telemetry_snapshot_with_icons<FKey>(
    cpu_name: String,
    cpu_pct: u32,
    ram_used_bytes: u64,
    ram_total_bytes: u64,
    gpu: Option<GpuTelemetrySnapshot>,
    samples: &[RawProcessSample],
    disks: Vec<DiskHeadroomInfo>,
    pid_to_hwnd: &HashMap<u32, isize>,
    resolve_icon_key: FKey,
) -> (TelemetrySnapshot, Vec<(String, String)>)
where
    FKey: FnMut(&str) -> Option<String>,
{
    let total_ram = ram_total_bytes.max(1);
    let ram_total_gb = (total_ram as f64 / BYTES_PER_GIB).round() as f32;
    let ram_used_gb = round_gb_1(ram_used_bytes);
    let ram_pct = ((ram_used_bytes as f64 / total_ram as f64) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u32;

    let gpu_snap = gpu.unwrap_or_else(GpuTelemetrySnapshot::unavailable);
    let (top_processes, gpu_processes, icon_sources) = aggregate_process_groups_with_icons(
        samples,
        &gpu_snap.per_pid_gpu,
        pid_to_hwnd,
        DEFAULT_PROCESS_LIMIT,
        resolve_icon_key,
    );

    (
        TelemetrySnapshot {
            cpu_name,
            cpu_pct: cpu_pct.min(100),
            ram_used_gb,
            ram_total_gb,
            ram_pct,
            gpu_available: gpu_snap.available,
            gpu_name: gpu_snap.name,
            gpu_pct: gpu_snap.gpu_pct.min(100),
            gpu_temp_c: gpu_snap.temp_c,
            vram_used_gb: gpu_snap.vram_used_gb,
            vram_total_gb: gpu_snap.vram_total_gb,
            vram_pct: gpu_snap.vram_pct.min(100),
            top_processes,
            gpu_processes,
            disks,
        },
        icon_sources,
    )
}

fn init_nvml() -> NvmlInitOutcome {
    unsafe {
        let candidates = [
            "nvml.dll",
            r"C:\Windows\System32\nvml.dll",
            r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll",
        ];
        let mut hmod = None;
        for c in candidates {
            let w = wide(c);
            if let Ok(m) = LoadLibraryW(PCWSTR(w.as_ptr())) {
                if !m.is_invalid() {
                    hmod = Some(m);
                    break;
                }
            }
        }
        let Some(hmod) = hmod else {
            return NvmlInitOutcome::NotInstalled;
        };

        let get_fn = |name: &str| -> Option<*const ()> {
            let cs = CString::new(name).ok()?;
            GetProcAddress(hmod, PCSTR(cs.as_ptr() as *const u8)).map(|f| f as *const ())
        };

        let shutdown: Option<FnShutdown> = get_fn("nvmlShutdown").map(|p| std::mem::transmute(p));

        let cleanup = |initialized: bool| {
            if initialized {
                if let Some(f) = shutdown {
                    let _ = f();
                }
            }
            let _ = FreeLibrary(hmod);
        };

        let Some(init_ptr) = get_fn("nvmlInit_v2").or_else(|| get_fn("nvmlInit")) else {
            cleanup(false);
            return NvmlInitOutcome::NotInstalled;
        };
        let init: FnInit = std::mem::transmute(init_ptr);
        if init() != NVML_SUCCESS {
            cleanup(false);
            return NvmlInitOutcome::TransientFailure;
        }

        let Some(handle_ptr) = get_fn("nvmlDeviceGetHandleByIndex_v2")
            .or_else(|| get_fn("nvmlDeviceGetHandleByIndex"))
        else {
            cleanup(true);
            return NvmlInitOutcome::NotInstalled;
        };
        let Some(name_ptr) = get_fn("nvmlDeviceGetName") else {
            cleanup(true);
            return NvmlInitOutcome::NotInstalled;
        };
        let Some(util_ptr) = get_fn("nvmlDeviceGetUtilizationRates") else {
            cleanup(true);
            return NvmlInitOutcome::NotInstalled;
        };
        let Some(temp_ptr) = get_fn("nvmlDeviceGetTemperature") else {
            cleanup(true);
            return NvmlInitOutcome::NotInstalled;
        };
        let Some(mem_ptr) = get_fn("nvmlDeviceGetMemoryInfo") else {
            cleanup(true);
            return NvmlInitOutcome::NotInstalled;
        };

        let get_handle: FnGetHandle = std::mem::transmute(handle_ptr);
        let get_name: FnGetName = std::mem::transmute(name_ptr);
        let get_util: FnGetUtil = std::mem::transmute(util_ptr);
        let get_temp: FnGetTemp = std::mem::transmute(temp_ptr);
        let get_mem: FnGetMem = std::mem::transmute(mem_ptr);
        let get_count: Option<FnGetDeviceCount> = get_fn("nvmlDeviceGetCount_v2")
            .or_else(|| get_fn("nvmlDeviceGetCount"))
            .map(|p| std::mem::transmute(p));
        let get_power: Option<FnGetPower> =
            get_fn("nvmlDeviceGetPowerUsage").map(|p| std::mem::transmute(p));
        let get_clock: Option<FnGetClock> =
            get_fn("nvmlDeviceGetClockInfo").map(|p| std::mem::transmute(p));
        let get_encoder_util: Option<FnGetEncDecUtil> =
            get_fn("nvmlDeviceGetEncoderUtilization").map(|p| std::mem::transmute(p));
        let get_decoder_util: Option<FnGetEncDecUtil> =
            get_fn("nvmlDeviceGetDecoderUtilization").map(|p| std::mem::transmute(p));

        let get_graphics_procs = get_fn("nvmlDeviceGetGraphicsRunningProcesses_v3")
            .or_else(|| get_fn("nvmlDeviceGetGraphicsRunningProcesses_v2"))
            .map(|p| NvmlProcQueryFn::V2(std::mem::transmute(p)))
            .or_else(|| {
                get_fn("nvmlDeviceGetGraphicsRunningProcesses")
                    .map(|p| NvmlProcQueryFn::V1(std::mem::transmute(p)))
            });

        let get_compute_procs = get_fn("nvmlDeviceGetComputeRunningProcesses_v3")
            .or_else(|| get_fn("nvmlDeviceGetComputeRunningProcesses_v2"))
            .map(|p| NvmlProcQueryFn::V2(std::mem::transmute(p)))
            .or_else(|| {
                get_fn("nvmlDeviceGetComputeRunningProcesses")
                    .map(|p| NvmlProcQueryFn::V1(std::mem::transmute(p)))
            });

        let mut dev_count = 1u32;
        if let Some(f_cnt) = get_count {
            let mut n = 0u32;
            if f_cnt(&mut n) == NVML_SUCCESS && n > 0 {
                dev_count = n.min(8);
            }
        }

        let mut devices = Vec::with_capacity(dev_count as usize);
        for idx in 0..dev_count {
            let mut dev: NvmlDevice = std::ptr::null_mut();
            if get_handle(idx, &mut dev) != NVML_SUCCESS || dev.is_null() {
                continue;
            }
            let mut name_buf = [0u8; 96];
            let (raw_name, gpu_name) =
                if get_name(dev, name_buf.as_mut_ptr(), name_buf.len() as u32) == NVML_SUCCESS {
                    let end = name_buf
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap_or(name_buf.len());
                    let raw = String::from_utf8_lossy(&name_buf[..end]).trim().to_string();
                    let short = raw
                        .replace("NVIDIA GeForce ", "")
                        .replace("NVIDIA ", "")
                        .trim()
                        .to_string();
                    (raw, short)
                } else {
                    ("NVIDIA GPU".to_string(), "GPU".to_string())
                };
            devices.push(NvmlDeviceSlot {
                handle: dev,
                gpu_name,
                raw_name,
            });
        }

        if devices.is_empty() {
            cleanup(true);
            return NvmlInitOutcome::TransientFailure;
        }

        NvmlInitOutcome::Ready(NvmlApi {
            hmod,
            shutdown,
            devices,
            get_util,
            get_temp,
            get_mem,
            get_power,
            get_clock,
            get_encoder_util,
            get_decoder_util,
            get_graphics_procs,
            get_compute_procs,
        })
    }
}

unsafe fn query_nvml_running_procs(
    device: NvmlDevice,
    func: NvmlProcQueryFn,
) -> (Vec<(u32, u64)>, bool) {
    match func {
        NvmlProcQueryFn::V2(f) => {
            let mut count: u32 = 64;
            let mut buf = vec![NvmlProcessInfoV2::default(); count as usize];
            let mut rc = f(device, &mut count, buf.as_mut_ptr());
            if rc == NVML_ERROR_INSUFFICIENT_SIZE && count > buf.len() as u32 && count <= 512 {
                buf.resize(count as usize, NvmlProcessInfoV2::default());
                rc = f(device, &mut count, buf.as_mut_ptr());
            }
            if rc != NVML_SUCCESS {
                return (Vec::new(), is_nvml_fatal_code(rc));
            }
            let n = (count as usize).min(buf.len());
            (
                buf[..n]
                    .iter()
                    .filter(|p| p.pid != 0)
                    .map(|p| (p.pid, p.used_gpu_memory))
                    .collect(),
                false,
            )
        }
        NvmlProcQueryFn::V1(f) => {
            let mut count: u32 = 64;
            let mut buf = vec![NvmlProcessInfoV1::default(); count as usize];
            let mut rc = f(device, &mut count, buf.as_mut_ptr());
            if rc == NVML_ERROR_INSUFFICIENT_SIZE && count > buf.len() as u32 && count <= 512 {
                buf.resize(count as usize, NvmlProcessInfoV1::default());
                rc = f(device, &mut count, buf.as_mut_ptr());
            }
            if rc != NVML_SUCCESS {
                return (Vec::new(), is_nvml_fatal_code(rc));
            }
            let n = (count as usize).min(buf.len());
            (
                buf[..n]
                    .iter()
                    .filter(|p| p.pid != 0)
                    .map(|p| (p.pid, p.used_gpu_memory))
                    .collect(),
                false,
            )
        }
    }
}

fn query_gpu_with_devices() -> (Option<GpuTelemetrySnapshot>, Vec<NvmlDeviceMetrics>) {
    let lock = NVML_STATE.get_or_init(|| Mutex::new(NvmlHolder::default()));
    let mut holder = lock.lock().unwrap_or_else(|e| e.into_inner());
    if holder.permanently_unavailable {
        return (None, Vec::new());
    }

    if holder.api.is_none() {
        if let Some(last) = holder.last_init_attempt {
            if last.elapsed() < NVML_TDR_RETRY_COOLDOWN {
                return (None, Vec::new());
            }
        }
        holder.last_init_attempt = Some(Instant::now());
        match init_nvml() {
            NvmlInitOutcome::Ready(api) => {
                holder.api = Some(api);
            }
            NvmlInitOutcome::NotInstalled => {
                holder.permanently_unavailable = true;
                return (None, Vec::new());
            }
            NvmlInitOutcome::TransientFailure => {
                return (None, Vec::new());
            }
        }
    }

    let (snapshot, devices_out, needs_reset) = {
        let Some(api) = holder.api.as_ref() else {
            return (None, Vec::new());
        };
        unsafe {
            let mut all_graphics: Vec<(u32, u64)> = Vec::new();
            let mut all_compute: Vec<(u32, u64)> = Vec::new();
            let mut per_dev: Vec<NvmlDeviceMetrics> = Vec::with_capacity(api.devices.len());
            let mut lost = false;

            for (idx, slot) in api.devices.iter().enumerate() {
                let mut util = NvmlUtilization { gpu: 0, memory: 0 };
                let mut temp = 0u32;
                let mut mem = NvmlMemory {
                    total: 0,
                    free: 0,
                    used: 0,
                };
                let rc_util = (api.get_util)(slot.handle, &mut util);
                let rc_temp = (api.get_temp)(slot.handle, 0, &mut temp);
                let rc_mem = (api.get_mem)(slot.handle, &mut mem);

                if classify_nvml_query_codes(rc_util, rc_temp, rc_mem)
                    == NvmlQueryHealth::LostNeedsReset
                {
                    lost = true;
                    break;
                }

                let (graphics, gfx_lost) = api
                    .get_graphics_procs
                    .map(|f| query_nvml_running_procs(slot.handle, f))
                    .unwrap_or_else(|| (Vec::new(), false));
                let (compute, cmp_lost) = api
                    .get_compute_procs
                    .map(|f| query_nvml_running_procs(slot.handle, f))
                    .unwrap_or_else(|| (Vec::new(), false));
                if gfx_lost || cmp_lost {
                    lost = true;
                    break;
                }
                all_graphics.extend(graphics);
                all_compute.extend(compute);

                let (used_gb, total_gb, pct) = if rc_mem == NVML_SUCCESS {
                    let used_gb = round_gb_1(mem.used);
                    let total_gb = (mem.total as f64 / BYTES_PER_GIB).round() as f32;
                    let pct = if mem.total > 0 {
                        ((mem.used as f64 / mem.total as f64) * 100.0)
                            .round()
                            .clamp(0.0, 100.0) as u32
                    } else {
                        0
                    };
                    (used_gb, total_gb, pct)
                } else {
                    (0.0, 0.0, 0)
                };

                let power_w = api.get_power.and_then(|f| {
                    let mut mw = 0u32;
                    (f(slot.handle, &mut mw) == NVML_SUCCESS && mw > 0)
                        .then(|| ((mw as f64 / 1000.0) * 10.0).round() as f32 / 10.0)
                });
                let clock_mhz = api.get_clock.and_then(|f| {
                    let mut mhz = 0u32;
                    // NVML_CLOCK_GRAPHICS = 0
                    (f(slot.handle, 0, &mut mhz) == NVML_SUCCESS && mhz > 0).then_some(mhz)
                });
                let encode_pct = api.get_encoder_util.and_then(|f| {
                    let mut u = 0u32;
                    let mut period = 0u32;
                    (f(slot.handle, &mut u, &mut period) == NVML_SUCCESS).then(|| u.min(100))
                });
                let decode_pct = api.get_decoder_util.and_then(|f| {
                    let mut u = 0u32;
                    let mut period = 0u32;
                    (f(slot.handle, &mut u, &mut period) == NVML_SUCCESS).then(|| u.min(100))
                });

                per_dev.push(NvmlDeviceMetrics {
                    index: idx as u32,
                    name: slot.gpu_name.clone(),
                    raw_name: slot.raw_name.clone(),
                    gpu_pct: if rc_util == NVML_SUCCESS {
                        util.gpu.min(100)
                    } else {
                        0
                    },
                    temp_c: (rc_temp == NVML_SUCCESS && temp > 0).then_some(temp),
                    vram_used_gb: used_gb,
                    vram_total_gb: total_gb,
                    vram_pct: pct,
                    power_w,
                    clock_mhz,
                    encode_pct,
                    decode_pct,
                });
            }

            if lost || per_dev.is_empty() {
                (None, Vec::new(), true)
            } else {
                let per_pid_gpu = merge_nvml_process_lists(&all_graphics, &all_compute);
                let primary = &per_dev[0];
                let snap = GpuTelemetrySnapshot {
                    available: true,
                    name: primary.name.clone(),
                    gpu_pct: primary.gpu_pct,
                    temp_c: primary.temp_c.unwrap_or(0),
                    vram_used_gb: primary.vram_used_gb,
                    vram_total_gb: primary.vram_total_gb,
                    vram_pct: primary.vram_pct,
                    per_pid_gpu,
                };
                (Some(snap), per_dev, false)
            }
        }
    };

    if needs_reset {
        if let Some(old) = holder.api.take() {
            old.teardown();
        }
        holder.last_init_attempt = Some(Instant::now());
        return (None, Vec::new());
    }

    (snapshot, devices_out)
}

// ======================= SYSTEM MEMORY COUNTERS, MULTI-GPU DXGI & PER-DISK PDH =======================

#[derive(Debug, Clone, Copy, Default)]
struct SystemMemoryPerfCounters {
    ram_available_bytes: u64,
    ram_cached_bytes: u64,
    ram_commit_used_bytes: u64,
    ram_commit_limit_bytes: u64,
    ram_paged_pool_bytes: u64,
    ram_non_paged_pool_bytes: u64,
    total_thread_count: u32,
    total_handle_count: u32,
}

fn query_system_memory_perf_counters(
    fallback_total_bytes: u64,
    fallback_used_bytes: u64,
) -> SystemMemoryPerfCounters {
    let mut out = SystemMemoryPerfCounters {
        ram_available_bytes: fallback_total_bytes.saturating_sub(fallback_used_bytes),
        ..Default::default()
    };
    unsafe {
        let mut ms = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut ms).is_ok() {
            out.ram_available_bytes = ms.ullAvailPhys;
            out.ram_commit_limit_bytes = ms.ullTotalPageFile;
            out.ram_commit_used_bytes = ms.ullTotalPageFile.saturating_sub(ms.ullAvailPageFile);
        }

        let mut pi = PERFORMANCE_INFORMATION {
            cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
            ..Default::default()
        };
        if GetPerformanceInfo(&mut pi, pi.cb).is_ok() {
            let page = pi.PageSize as u64;
            if page > 0 {
                out.ram_available_bytes = (pi.PhysicalAvailable as u64).saturating_mul(page);
                out.ram_cached_bytes = (pi.SystemCache as u64).saturating_mul(page);
                out.ram_commit_used_bytes = (pi.CommitTotal as u64).saturating_mul(page);
                out.ram_commit_limit_bytes = (pi.CommitLimit as u64).saturating_mul(page);
                out.ram_paged_pool_bytes = (pi.KernelPaged as u64).saturating_mul(page);
                out.ram_non_paged_pool_bytes = (pi.KernelNonpaged as u64).saturating_mul(page);
            }
            out.total_thread_count = pi.ThreadCount;
            out.total_handle_count = pi.HandleCount;
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct DxgiAdapterInfo {
    pub name: String,
    pub vendor_id: u32,
    pub dedicated_vram_bytes: u64,
    pub shared_vram_bytes: u64,
    pub luid_high: i32,
    pub luid_low: u32,
    pub is_software: bool,
}

fn classify_gpu_vendor(vendor_id: u32, name: &str) -> &'static str {
    match vendor_id {
        0x10DE => "NVIDIA",
        0x1002 | 0x1022 => "AMD",
        0x8086 => "Intel",
        0x1414 => "Microsoft",
        _ => {
            let low = name.to_ascii_lowercase();
            if low.contains("nvidia") || low.contains("geforce") || low.contains("rtx") {
                "NVIDIA"
            } else if low.contains("amd") || low.contains("radeon") {
                "AMD"
            } else if low.contains("intel") {
                "Intel"
            } else {
                "GPU"
            }
        }
    }
}

fn shorten_gpu_name(raw: &str) -> String {
    raw.replace("NVIDIA GeForce ", "")
        .replace("NVIDIA ", "")
        .replace("AMD Radeon(TM) ", "Radeon ")
        .replace("AMD Radeon ", "Radeon ")
        .replace("Intel(R) ", "Intel ")
        .trim()
        .to_string()
}

pub fn classify_gpu_is_discrete(
    vendor_id: u32,
    name: &str,
    dedicated_vram_bytes: u64,
    is_software: bool,
) -> bool {
    if is_software {
        return false;
    }
    let low = name.to_ascii_lowercase();
    if low.contains("uhd graphics")
        || low.contains("iris")
        || low.contains("hd graphics")
        || low.contains("radeon(tm) graphics")
        || low.contains("vega 8")
        || low.contains("vega 7")
        || low.contains("vega 11")
    {
        return false;
    }
    if vendor_id == 0x10DE {
        return true;
    }
    if vendor_id == 0x8086 {
        return low.contains("arc") && dedicated_vram_bytes >= 2 * 1_073_741_824;
    }
    dedicated_vram_bytes >= 2 * 1_073_741_824
}

fn enumerate_dxgi_adapters() -> Vec<DxgiAdapterInfo> {
    let mut out = Vec::new();
    unsafe {
        let Ok(factory): Result<IDXGIFactory1, _> = CreateDXGIFactory1() else {
            return out;
        };
        let mut idx = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(idx) {
            idx += 1;
            if let Ok(desc) = adapter.GetDesc1() {
                let end = desc
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(desc.Description.len());
                let name = String::from_utf16_lossy(&desc.Description[..end])
                    .trim()
                    .to_string();
                let is_software = (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0
                    || desc.VendorId == 0x1414;
                if is_software {
                    continue;
                }
                out.push(DxgiAdapterInfo {
                    name,
                    vendor_id: desc.VendorId,
                    dedicated_vram_bytes: desc.DedicatedVideoMemory as u64,
                    shared_vram_bytes: desc.SharedSystemMemory as u64,
                    luid_high: desc.AdapterLuid.HighPart,
                    luid_low: desc.AdapterLuid.LowPart,
                    is_software,
                });
            }
            if idx >= 16 {
                break;
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PdhGpuAdapterSample {
    pub util_3d_pct: f32,
    pub util_max_pct: f32,
    pub encode_pct: f32,
    pub decode_pct: f32,
    pub dedicated_vram_used_bytes: u64,
    pub shared_vram_used_bytes: u64,
}

/// Parses `luid_0xHHHHHHHH_0xLLLLLLLL` from a Windows PDH GPU counter instance name.
pub fn parse_pdh_gpu_instance_luid(instance_name: &str) -> Option<(i32, u32)> {
    let lower = instance_name.trim().to_ascii_lowercase();
    let idx = lower.find("luid_0x")?;
    let rest = &lower[idx + "luid_0x".len()..];
    let mut parts = rest.split('_');
    let high_hex = parts.next()?;
    let low_part = parts.next()?.strip_prefix("0x")?;
    let high = u32::from_str_radix(high_hex, 16).ok()? as i32;
    let low = u32::from_str_radix(low_part, 16).ok()?;
    Some((high, low))
}

pub fn parse_pdh_gpu_engine_type(instance_name: &str) -> &str {
    let lower = instance_name.trim();
    if let Some(pos) = lower.rfind("engtype_") {
        &lower[pos + "engtype_".len()..]
    } else {
        ""
    }
}

/// Pure multi-GPU merger combining DXGI hardware adapters, NVML telemetry, and PDH per-LUID counters,
/// sorting discrete GPUs first (highest VRAM first) so `gpus[0]` is always the primary dGPU.
pub fn merge_and_sort_gpu_adapters(
    dxgi: &[DxgiAdapterInfo],
    nvml: &[NvmlDeviceMetrics],
    pdh_by_luid: &HashMap<(i32, u32), PdhGpuAdapterSample>,
) -> Vec<GpuAdapterMetrics> {
    let mut used_nvml = vec![false; nvml.len()];
    let mut out: Vec<GpuAdapterMetrics> = Vec::new();

    for adapter in dxgi {
        if adapter.is_software {
            continue;
        }
        let vendor = classify_gpu_vendor(adapter.vendor_id, &adapter.name);
        let is_discrete = classify_gpu_is_discrete(
            adapter.vendor_id,
            &adapter.name,
            adapter.dedicated_vram_bytes,
            adapter.is_software,
        );
        let short_name = shorten_gpu_name(&adapter.name);
        let pdh = pdh_by_luid
            .get(&(adapter.luid_high, adapter.luid_low))
            .copied()
            .unwrap_or_default();

        // Match NVML device strictly onto NVIDIA adapters by normalized name or first unused slot
        let matched_nvml = if vendor == "NVIDIA" {
            let norm_adapter = adapter.name.to_ascii_lowercase();
            let exact_idx = nvml.iter().enumerate().find_map(|(i, n)| {
                if !used_nvml[i]
                    && (n.raw_name.to_ascii_lowercase() == norm_adapter
                        || norm_adapter.contains(&n.name.to_ascii_lowercase())
                        || n.raw_name.to_ascii_lowercase().contains(&short_name.to_ascii_lowercase()))
                {
                    Some(i)
                } else {
                    None
                }
            });
            let idx = exact_idx.or_else(|| used_nvml.iter().position(|&u| !u));
            idx.map(|i| {
                used_nvml[i] = true;
                &nvml[i]
            })
        } else {
            None
        };

        let pdh_util = pdh.util_3d_pct.max(pdh.util_max_pct).round().clamp(0.0, 100.0) as u32;
        let utilization_pct = matched_nvml
            .map(|n| n.gpu_pct.max(pdh_util).min(100))
            .unwrap_or(pdh_util);

        let vram_total_gb = matched_nvml
            .map(|n| n.vram_total_gb)
            .filter(|&v| v > 0.0)
            .unwrap_or_else(|| round_gb_1(adapter.dedicated_vram_bytes));
        let vram_used_gb = matched_nvml
            .map(|n| n.vram_used_gb)
            .unwrap_or_else(|| round_gb_1(pdh.dedicated_vram_used_bytes));
        let vram_pct = if vram_total_gb > 0.0 {
            ((vram_used_gb / vram_total_gb) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u32
        } else {
            0
        };

        let encode_pct = matched_nvml
            .and_then(|n| n.encode_pct)
            .or_else(|| (pdh.encode_pct >= 0.05).then(|| pdh.encode_pct.round().clamp(0.0, 100.0) as u32));
        let decode_pct = matched_nvml
            .and_then(|n| n.decode_pct)
            .or_else(|| (pdh.decode_pct >= 0.05).then(|| pdh.decode_pct.round().clamp(0.0, 100.0) as u32));

        out.push(GpuAdapterMetrics {
            id: format!("luid:0x{:08x}_0x{:08x}", adapter.luid_high as u32, adapter.luid_low),
            name: if short_name.is_empty() {
                adapter.name.clone()
            } else {
                short_name
            },
            vendor: vendor.to_string(),
            is_discrete,
            luid_high: adapter.luid_high,
            luid_low: adapter.luid_low,
            utilization_pct,
            temp_c: matched_nvml.and_then(|n| n.temp_c),
            vram_used_gb,
            vram_total_gb,
            vram_pct,
            shared_vram_used_gb: round_gb_1(pdh.shared_vram_used_bytes),
            shared_vram_total_gb: round_gb_1(adapter.shared_vram_bytes),
            power_w: matched_nvml.and_then(|n| n.power_w),
            clock_mhz: matched_nvml.and_then(|n| n.clock_mhz),
            encode_pct,
            decode_pct,
        });
    }

    // Fallback: if DXGI returned no matching NVIDIA entry (e.g. headless/test), append unmatched NVML devices
    for (i, n) in nvml.iter().enumerate() {
        if used_nvml[i] {
            continue;
        }
        out.push(GpuAdapterMetrics {
            id: format!("nvml:{}", n.index),
            name: n.name.clone(),
            vendor: "NVIDIA".to_string(),
            is_discrete: true,
            luid_high: 0,
            luid_low: n.index,
            utilization_pct: n.gpu_pct,
            temp_c: n.temp_c,
            vram_used_gb: n.vram_used_gb,
            vram_total_gb: n.vram_total_gb,
            vram_pct: n.vram_pct,
            shared_vram_used_gb: 0.0,
            shared_vram_total_gb: 0.0,
            power_w: n.power_w,
            clock_mhz: n.clock_mhz,
            encode_pct: n.encode_pct,
            decode_pct: n.decode_pct,
        });
    }

    // Sort discrete GPUs first, then highest dedicated VRAM, then stable name
    out.sort_by(|a, b| {
        b.is_discrete
            .cmp(&a.is_discrete)
            .then_with(|| {
                b.vram_total_gb
                    .partial_cmp(&a.vram_total_gb)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

/// Parses a Windows `\PhysicalDisk(*)` instance name such as `"0 C:"` or `"1 D: E:"` into `(drive_index, mounts)`.
pub fn parse_pdh_physical_disk_instance(instance_name: &str) -> Option<(u32, Vec<String>)> {
    let trimmed = instance_name.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("_Total") {
        return None;
    }
    let mut parts = trimmed.split_whitespace();
    let idx = parts.next()?.parse::<u32>().ok()?;
    let mounts: Vec<String> = parts
        .filter_map(|tok| {
            let norm = normalize_disk_mount(tok);
            (norm.len() == 2 && norm.ends_with(':')).then_some(norm)
        })
        .collect();
    Some((idx, mounts))
}

#[derive(Debug, Clone, Default)]
pub struct PdhPhysicalDiskSample {
    pub drive_index: u32,
    pub mounts: Vec<String>,
    pub read_bytes_per_sec: u64,
    pub write_bytes_per_sec: u64,
    pub active_pct: f32,
}

struct PdhDiskState {
    query: isize,
    read_counter: isize,
    write_counter: isize,
    active_counter: isize,
    primed: bool,
    last_sample_at: Option<Instant>,
    cached: Vec<PdhPhysicalDiskSample>,
}

impl Drop for PdhDiskState {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
            self.query = 0;
        }
    }
}

static PDH_DISK_STATE: OnceLock<Mutex<Option<PdhDiskState>>> = OnceLock::new();
static PDH_DISK_INIT_FAILED: OnceLock<bool> = OnceLock::new();

pub fn query_pdh_physical_disks() -> Vec<PdhPhysicalDiskSample> {
    if PDH_DISK_INIT_FAILED.get().copied().unwrap_or(false) {
        return Vec::new();
    }
    let lock = PDH_DISK_STATE.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    if guard.is_none() {
        unsafe {
            let mut query: isize = 0;
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 || query == 0 {
                let _ = PDH_DISK_INIT_FAILED.set(true);
                return Vec::new();
            }
            let r_path = wide(r"\PhysicalDisk(*)\Disk Read Bytes/sec");
            let w_path = wide(r"\PhysicalDisk(*)\Disk Write Bytes/sec");
            let a_path = wide(r"\PhysicalDisk(*)\% Disk Time");
            let mut read_c: isize = 0;
            let mut write_c: isize = 0;
            let mut active_c: isize = 0;
            let r_ok = PdhAddEnglishCounterW(query, PCWSTR(r_path.as_ptr()), 0, &mut read_c) == 0;
            let w_ok = PdhAddEnglishCounterW(query, PCWSTR(w_path.as_ptr()), 0, &mut write_c) == 0;
            let a_ok = PdhAddEnglishCounterW(query, PCWSTR(a_path.as_ptr()), 0, &mut active_c) == 0;
            if !r_ok && !w_ok && !a_ok {
                let _ = PdhCloseQuery(query);
                let _ = PDH_DISK_INIT_FAILED.set(true);
                return Vec::new();
            }
            let _ = PdhCollectQueryData(query);
            *guard = Some(PdhDiskState {
                query,
                read_counter: if r_ok { read_c } else { 0 },
                write_counter: if w_ok { write_c } else { 0 },
                active_counter: if a_ok { active_c } else { 0 },
                primed: true,
                last_sample_at: Some(Instant::now()),
                cached: Vec::new(),
            });
            return Vec::new();
        }
    }

    let Some(st) = guard.as_mut() else {
        return Vec::new();
    };
    if let Some(last) = st.last_sample_at {
        if last.elapsed() < Duration::from_millis(350) {
            return st.cached.clone();
        }
    }

    let mut by_idx: HashMap<u32, PdhPhysicalDiskSample> = HashMap::new();
    unsafe {
        if PdhCollectQueryData(st.query) != 0 {
            return st.cached.clone();
        }
        if st.primed {
            for (name, val) in read_pdh_double_array_non_negative(st.read_counter) {
                if let Some((idx, mounts)) = parse_pdh_physical_disk_instance(&name) {
                    let e = by_idx.entry(idx).or_insert_with(|| PdhPhysicalDiskSample {
                        drive_index: idx,
                        mounts: mounts.clone(),
                        ..Default::default()
                    });
                    if e.mounts.is_empty() {
                        e.mounts = mounts;
                    }
                    e.read_bytes_per_sec = val.round().max(0.0) as u64;
                }
            }
            for (name, val) in read_pdh_double_array_non_negative(st.write_counter) {
                if let Some((idx, mounts)) = parse_pdh_physical_disk_instance(&name) {
                    let e = by_idx.entry(idx).or_insert_with(|| PdhPhysicalDiskSample {
                        drive_index: idx,
                        mounts: mounts.clone(),
                        ..Default::default()
                    });
                    if e.mounts.is_empty() {
                        e.mounts = mounts;
                    }
                    e.write_bytes_per_sec = val.round().max(0.0) as u64;
                }
            }
            for (name, val) in read_pdh_double_array_non_negative(st.active_counter) {
                if let Some((idx, mounts)) = parse_pdh_physical_disk_instance(&name) {
                    let e = by_idx.entry(idx).or_insert_with(|| PdhPhysicalDiskSample {
                        drive_index: idx,
                        mounts: mounts.clone(),
                        ..Default::default()
                    });
                    if e.mounts.is_empty() {
                        e.mounts = mounts;
                    }
                    e.active_pct = ((val as f32) * 10.0).round() / 10.0;
                    e.active_pct = e.active_pct.clamp(0.0, 100.0);
                }
            }
        }
    }

    let mut out: Vec<PdhPhysicalDiskSample> = by_idx.into_values().collect();
    out.sort_by_key(|d| d.drive_index);
    st.last_sample_at = Some(Instant::now());
    st.cached = out.clone();
    out
}

/// Pure merger mapping per-disk PDH throughput/activity + Helper NVMe temperatures onto volumes.
pub fn enrich_disks_with_io_and_temps(
    disks: &mut [DiskHeadroomInfo],
    pdh_disks: &[PdhPhysicalDiskSample],
    nvme_temps: &[crate::sensors::NvmeDriveTemp],
) {
    let mut temp_by_drive: HashMap<u32, &crate::sensors::NvmeDriveTemp> = HashMap::new();
    for t in nvme_temps {
        temp_by_drive.insert(t.drive_index, t);
    }

    let mut pdh_by_mount: HashMap<String, &PdhPhysicalDiskSample> = HashMap::new();
    for pd in pdh_disks {
        for m in &pd.mounts {
            pdh_by_mount.insert(m.to_ascii_lowercase(), pd);
        }
    }

    for (pos, disk) in disks.iter_mut().enumerate() {
        let key = disk.mount.to_ascii_lowercase();
        if let Some(pd) = pdh_by_mount.get(&key) {
            disk.physical_drive_index = Some(pd.drive_index);
            disk.read_bytes_per_sec = pd.read_bytes_per_sec;
            disk.write_bytes_per_sec = pd.write_bytes_per_sec;
            disk.active_pct = pd.active_pct;
            if let Some(nt) = temp_by_drive.get(&pd.drive_index) {
                disk.temp_c = Some(nt.temp_c);
                if nt.model.to_ascii_lowercase().contains("nvme") || disk.kind == "SSD" || disk.kind.is_empty() {
                    disk.kind = "NVMe".to_string();
                }
            }
        } else if pos == 0 && nvme_temps.len() == 1 {
            // Single-drive fallback when PDH hasn't primed yet
            disk.physical_drive_index = Some(nvme_temps[0].drive_index);
            disk.temp_c = Some(nvme_temps[0].temp_c);
            if disk.kind.is_empty() || disk.kind == "SSD" {
                disk.kind = "NVMe".to_string();
            }
        }
        if disk.kind.is_empty() {
            disk.kind = "Диск".to_string();
        }
    }
}

fn is_ungrouped_cli_process_name(raw_name: &str) -> bool {
    let low = raw_name.trim().to_ascii_lowercase();
    let stem = low.strip_suffix(".exe").unwrap_or(&low);
    matches!(
        stem,
        "pwsh"
            | "powershell"
            | "cmd"
            | "python"
            | "pythonw"
            | "python3"
            | "node"
            | "deno"
            | "bun"
            | "bash"
            | "sh"
            | "wsl"
            | "conhost"
            | "ruby"
            | "perl"
            | "php"
            | "java"
            | "javaw"
            | "dotnet"
            | "cargo"
            | "rustc"
            | "git"
            | "ffmpeg"
    )
}

/// Group-aggregated Top-3 consumers for CPU, RAM, and GPU matching Story 3.2's CLI ungrouping rule
/// so multi-process GUI apps (`Chrome`, `VS Code`) sum cleanly and resolve a stable primary PID for `focus_process`.
pub fn build_top3_subsystem_consumers(
    samples: &[RawProcessSample],
    nvml_gpu_by_pid: &HashMap<u32, GpuProcessSample>,
    pdh_gpu_by_pid: &HashMap<u32, PdhGpuProcessSample>,
    pid_to_hwnd: &HashMap<u32, isize>,
) -> (Vec<TopProcessInfo>, Vec<TopProcessInfo>, Vec<TopProcessInfo>) {
    struct ConsumerAcc {
        display_name: String,
        primary_pid: u32,
        primary_score: f64,
        pids: Vec<u32>,
        total_cpu: f32,
        total_mem: u64,
        total_gpu_pct: f32,
        total_vram: u64,
        uses_gpu: bool,
    }

    let mut groups: HashMap<String, ConsumerAcc> = HashMap::new();

    for s in samples {
        if s.pid == 0 || is_excluded_telemetry_process(&s.raw_name) {
            continue;
        }
        let nice_name = s
            .exe_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .map(friendly_exe_name)
            .unwrap_or_else(|| {
                let trimmed = s.raw_name.trim();
                trimmed
                    .strip_suffix(".exe")
                    .or_else(|| trimmed.strip_suffix(".EXE"))
                    .unwrap_or(trimmed)
                    .to_string()
            });
        if nice_name.trim().is_empty() {
            continue;
        }
        let ungrouped = is_ungrouped_cli_process_name(&s.raw_name);
        let group_key = if ungrouped {
            format!("pid:{}", s.pid)
        } else {
            format!("grp:{}", nice_name.to_lowercase())
        };

        let nv = nvml_gpu_by_pid.get(&s.pid).copied().unwrap_or_default();
        let pdh = pdh_gpu_by_pid.get(&s.pid).copied().unwrap_or_default();
        let vram = nv.vram_bytes.max(pdh.dedicated_vram_bytes);
        let gpu_pct = pdh.gpu_pct.clamp(0.0, 100.0);
        let uses_gpu = nv.active_context || vram > 0 || gpu_pct >= 0.1;
        let has_win = pid_to_hwnd.get(&s.pid).is_some_and(|&h| h != 0);
        // Prefer visible-window main PID, then highest CPU+RAM contributor
        let pid_score = (if has_win { 1_000_000.0 } else { 0.0 })
            + (s.cpu_pct_normalized.max(0.0) as f64) * 100.0
            + (s.mem_bytes as f64 / BYTES_PER_GIB) * 10.0;

        match groups.get_mut(&group_key) {
            Some(acc) => {
                acc.pids.push(s.pid);
                acc.total_cpu += s.cpu_pct_normalized.max(0.0);
                acc.total_mem = acc.total_mem.saturating_add(s.mem_bytes);
                acc.total_gpu_pct = (acc.total_gpu_pct + gpu_pct).min(100.0);
                acc.total_vram = acc.total_vram.saturating_add(vram);
                acc.uses_gpu |= uses_gpu;
                if pid_score > acc.primary_score {
                    acc.primary_score = pid_score;
                    acc.primary_pid = s.pid;
                }
            }
            None => {
                groups.insert(
                    group_key,
                    ConsumerAcc {
                        display_name: nice_name,
                        primary_pid: s.pid,
                        primary_score: pid_score,
                        pids: vec![s.pid],
                        total_cpu: s.cpu_pct_normalized.max(0.0),
                        total_mem: s.mem_bytes,
                        total_gpu_pct: gpu_pct,
                        total_vram: vram,
                        uses_gpu,
                    },
                );
            }
        }
    }

    let mut entries: Vec<(TopProcessInfo, u64, u64, f32, f32)> = groups
        .into_values()
        .map(|mut acc| {
            acc.pids.sort_unstable();
            let cpu_exact = ((acc.total_cpu * 10.0).round() / 10.0).clamp(0.0, 100.0);
            let gpu_exact = ((acc.total_gpu_pct * 10.0).round() / 10.0).clamp(0.0, 100.0);
            let hwnd = resolve_group_hwnd(acc.primary_pid, &acc.pids, pid_to_hwnd);
            let info = TopProcessInfo {
                pid: acc.primary_pid,
                pids: acc.pids,
                name: acc.display_name,
                mem_gb: round_gb_1(acc.total_mem),
                vram_gb: round_gb_1(acc.total_vram),
                uses_gpu: acc.uses_gpu,
                cpu_pct: cpu_exact.round().clamp(0.0, 100.0) as u32,
                cpu_pct_exact: cpu_exact,
                gpu_pct: gpu_exact,
                icon_data: None,
                icon_key: None,
                hwnd,
            };
            (info, acc.total_mem, acc.total_vram, cpu_exact, gpu_exact)
        })
        .collect();

    // Top 3 CPU
    entries.sort_by(|a, b| {
        b.3.partial_cmp(&a.3)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.0.name.to_lowercase().cmp(&b.0.name.to_lowercase()))
    });
    let top_cpu = entries
        .iter()
        .filter(|e| e.3 > 0.0 || e.1 > 0)
        .take(3)
        .map(|e| e.0.clone())
        .collect();

    // Top 3 RAM
    entries.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| a.0.name.to_lowercase().cmp(&b.0.name.to_lowercase()))
    });
    let top_ram = entries
        .iter()
        .filter(|e| e.1 > 0)
        .take(3)
        .map(|e| e.0.clone())
        .collect();

    // Top 3 GPU (strictly active GPU consumers ranked by GPU % then VRAM)
    entries.sort_by(|a, b| {
        (b.4 >= 0.1)
            .cmp(&(a.4 >= 0.1))
            .then_with(|| b.4.partial_cmp(&a.4).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| b.0.uses_gpu.cmp(&a.0.uses_gpu))
            .then_with(|| b.1.cmp(&a.1))
    });
    let top_gpu = entries
        .iter()
        .filter(|e| e.0.uses_gpu || e.2 > 0 || e.4 >= 0.1)
        .take(3)
        .map(|e| e.0.clone())
        .collect();

    (top_cpu, top_ram, top_gpu)
}

fn lean_process_refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing()
        .with_memory()
        .with_cpu()
        .with_disk_usage()
        .with_exe(UpdateKind::OnlyIfNotSet)
}

fn lean_cpu_refresh_kind() -> CpuRefreshKind {
    CpuRefreshKind::nothing().with_cpu_usage().with_frequency()
}

fn lean_memory_refresh_kind() -> MemoryRefreshKind {
    MemoryRefreshKind::nothing().with_ram()
}

/// Invalidates the shared telemetry + network cooldown cache (e.g. immediately after terminating
/// a process group so the next sample reflects the exited process right away).
pub fn invalidate_telemetry_cache() {
    if let Some(lock) = SYS_STATE.get() {
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        state.cached = None;
    }
    crate::network_monitor::invalidate_network_cache();
}

fn collect_raw_telemetry_cached() -> CachedRawTelemetry {
    collect_raw_telemetry_with_ttl(TELEMETRY_SAMPLE_MIN_INTERVAL)
}

fn collect_raw_telemetry_with_ttl(min_interval: Duration) -> CachedRawTelemetry {
    let state_mutex = SYS_STATE.get_or_init(|| {
        let specifics = RefreshKind::nothing()
            .with_cpu(lean_cpu_refresh_kind())
            .with_memory(lean_memory_refresh_kind())
            .with_processes(lean_process_refresh_kind());
        Mutex::new(TelemetrySamplerState {
            sys: System::new_with_specifics(specifics),
            cached: None,
            last_disk_io_at: None,
        })
    });

    // Coalesce concurrent/rapid callers behind a shared cooldown so sysinfo + NVML never storm
    // the kernel across PrismBar taskbar, Start, and Obsidian Task Manager (`FR-25`, `AD-14`).
    let mut state = state_mutex.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ref cached) = state.cached {
        if cached.refreshed_at.elapsed() < min_interval {
            return cached.clone();
        }
    }

    let now = Instant::now();
    state.sys.refresh_cpu_specifics(lean_cpu_refresh_kind());
    state.sys.refresh_memory_specifics(lean_memory_refresh_kind());
    state
        .sys
        .refresh_processes_specifics(ProcessesToUpdate::All, true, lean_process_refresh_kind());

    let cpu_model_full = state
        .sys
        .cpus()
        .first()
        .map(|c| c.brand().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "CPU".to_string());

    let cpu_name = {
        let b = cpu_model_full.as_str();
        if b.contains("Ryzen 9") {
            "Ryzen 9".to_string()
        } else if b.contains("Ryzen 7") {
            "Ryzen 7".to_string()
        } else if b.contains("Ryzen 5") {
            "Ryzen 5".to_string()
        } else if b.contains("Core") {
            b.split_whitespace().take(3).collect::<Vec<_>>().join(" ")
        } else {
            b.chars().take(18).collect()
        }
    };

    let cpu_freq_ghz = state
        .sys
        .cpus()
        .first()
        .map(|c| c.frequency())
        .filter(|&mhz| mhz > 0)
        .map(|mhz| ((mhz as f64 / 1000.0) * 100.0).round() as f32 / 100.0);

    let cpu_pct = state.sys.global_cpu_usage().round().clamp(0.0, 100.0) as u32;
    let cpu_per_core_pct: Vec<f32> = state
        .sys
        .cpus()
        .iter()
        .map(|c| ((c.cpu_usage() * 10.0).round() / 10.0).clamp(0.0, 100.0))
        .collect();
    let ram_total_bytes = state.sys.total_memory().max(1);
    let ram_used_bytes = state.sys.used_memory();
    let cpu_cores = state.sys.cpus().len().max(1) as u32;
    let cpu_physical_cores = state
        .sys
        .physical_core_count()
        .map(|c| c.max(1) as u32)
        .unwrap_or_else(|| (cpu_cores / 2).max(1));
    let cpu_count = cpu_cores as f32;
    let mem_perf = query_system_memory_perf_counters(ram_total_bytes, ram_used_bytes);

    let disk_elapsed_secs = state
        .last_disk_io_at
        .map(|prev| now.saturating_duration_since(prev).as_secs_f64())
        .filter(|&secs| secs >= 0.05);

    let mut total_disk_read = 0u64;
    let mut total_disk_write = 0u64;
    let mut total_process_count = 0u32;

    let samples: Vec<RawProcessSample> = state
        .sys
        .processes()
        .iter()
        .map(|(pid, proc_)| {
            total_process_count = total_process_count.saturating_add(1);
            let du = proc_.disk_usage();
            total_disk_read = total_disk_read.saturating_add(du.read_bytes);
            total_disk_write = total_disk_write.saturating_add(du.written_bytes);
            let (proc_read_bps, proc_write_bps) = match disk_elapsed_secs {
                Some(secs) => (
                    (du.read_bytes as f64 / secs).round().max(0.0) as u64,
                    (du.written_bytes as f64 / secs).round().max(0.0) as u64,
                ),
                None => (0, 0),
            };
            RawProcessSample {
                pid: pid.as_u32(),
                parent_pid: proc_.parent().map(|p| p.as_u32()),
                raw_name: proc_.name().to_string_lossy().to_string(),
                exe_path: proc_.exe().map(|p| p.to_string_lossy().to_string()),
                mem_bytes: proc_.memory(),
                cpu_pct_normalized: proc_.cpu_usage() / cpu_count,
                disk_read_bytes_per_sec: proc_read_bps,
                disk_write_bytes_per_sec: proc_write_bps,
                start_time_secs: proc_.start_time(),
            }
        })
        .collect();

    let (disk_read_bytes_per_sec, disk_write_bytes_per_sec) = match disk_elapsed_secs {
        Some(secs) => (
            (total_disk_read as f64 / secs).round().max(0.0) as u64,
            (total_disk_write as f64 / secs).round().max(0.0) as u64,
        ),
        None => (0, 0),
    };
    state.last_disk_io_at = Some(now);

    let (gpu, nvml_devices) = query_gpu_with_devices();
    let uptime_secs = System::uptime();

    let fresh = CachedRawTelemetry {
        refreshed_at: now,
        cpu_name,
        cpu_model_full,
        cpu_pct,
        cpu_freq_ghz,
        cpu_cores,
        cpu_physical_cores,
        cpu_per_core_pct,
        total_thread_count: mem_perf.total_thread_count,
        total_handle_count: mem_perf.total_handle_count,
        ram_used_bytes,
        ram_total_bytes,
        ram_available_bytes: mem_perf.ram_available_bytes,
        ram_cached_bytes: mem_perf.ram_cached_bytes,
        ram_commit_used_bytes: mem_perf.ram_commit_used_bytes,
        ram_commit_limit_bytes: mem_perf.ram_commit_limit_bytes,
        ram_paged_pool_bytes: mem_perf.ram_paged_pool_bytes,
        ram_non_paged_pool_bytes: mem_perf.ram_non_paged_pool_bytes,
        disk_read_bytes_per_sec,
        disk_write_bytes_per_sec,
        uptime_secs,
        total_process_count,
        samples,
        gpu,
        nvml_devices,
    };
    state.cached = Some(fresh.clone());
    fresh
}

/// Typed input bundle for `build_unified_telemetry_snapshot`.
pub struct UnifiedTelemetryAssemblyInput<'a> {
    pub timestamp_ms: u64,
    pub cpu_name: String,
    pub cpu_pct: u32,
    pub cpu_freq_ghz: Option<f32>,
    pub cpu_cores: u32,
    pub cpu_temp_c: Option<f32>,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub gpu: Option<GpuTelemetrySnapshot>,
    pub samples: &'a [RawProcessSample],
    pub disks: Vec<DiskHeadroomInfo>,
    pub disk_read_bytes_per_sec: u64,
    pub disk_write_bytes_per_sec: u64,
    pub nvme_temp_c: Option<i32>,
    pub network: crate::network_monitor::NetworkSnapshot,
    pub uptime_secs: u64,
    pub total_process_count: u32,
    pub pid_to_hwnd: &'a HashMap<u32, isize>,
}

/// Pure assembler building a `UnifiedTelemetrySnapshot` from cached raw samples + network snapshot.
/// Guarantees honest `None` for unavailable temperatures (zero fake numbers, `AD-14` §2).
pub fn build_unified_telemetry_snapshot<FKey>(
    input: UnifiedTelemetryAssemblyInput<'_>,
    resolve_icon_key: FKey,
) -> (UnifiedTelemetrySnapshot, Vec<(String, String)>)
where
    FKey: FnMut(&str) -> Option<String>,
{
    let UnifiedTelemetryAssemblyInput {
        timestamp_ms,
        cpu_name,
        cpu_pct,
        cpu_freq_ghz,
        cpu_cores,
        cpu_temp_c,
        ram_used_bytes,
        ram_total_bytes,
        gpu,
        samples,
        disks,
        disk_read_bytes_per_sec,
        disk_write_bytes_per_sec,
        nvme_temp_c,
        network,
        uptime_secs,
        total_process_count,
        pid_to_hwnd,
    } = input;
    let total_ram = ram_total_bytes.max(1);
    let ram_total_gb = (total_ram as f64 / BYTES_PER_GIB).round() as f32;
    let ram_used_gb = round_gb_1(ram_used_bytes);
    let ram_available_gb = round_gb_1(total_ram.saturating_sub(ram_used_bytes));
    let ram_pct = ((ram_used_bytes as f64 / total_ram as f64) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u32;

    let gpu_snap = gpu.unwrap_or_else(GpuTelemetrySnapshot::unavailable);
    let (top_processes, gpu_processes, icon_sources) = aggregate_process_groups_with_icons(
        samples,
        &gpu_snap.per_pid_gpu,
        pid_to_hwnd,
        UNIFIED_PROCESS_LIMIT,
        resolve_icon_key,
    );

    let gpu_temp_opt = if gpu_snap.available && gpu_snap.temp_c > 0 {
        Some(gpu_snap.temp_c)
    } else {
        None
    };

    (
        UnifiedTelemetrySnapshot {
            timestamp_ms,
            cpu_model_full: cpu_name.clone(),
            cpu_name,
            cpu_pct: cpu_pct.min(100),
            cpu_freq_ghz,
            cpu_cores: cpu_cores.max(1),
            cpu_physical_cores: (cpu_cores / 2).max(1),
            cpu_per_core_pct: Vec::new(),
            cpu_temp_c,
            total_thread_count: 0,
            total_handle_count: 0,
            ram_used_gb,
            ram_total_gb,
            ram_pct,
            ram_available_gb,
            ram_cached_gb: 0.0,
            ram_commit_used_gb: ram_used_gb,
            ram_commit_limit_gb: ram_total_gb,
            ram_paged_pool_gb: 0.0,
            ram_non_paged_pool_gb: 0.0,
            gpu_available: gpu_snap.available,
            gpu_name: gpu_snap.name,
            gpu_pct: gpu_snap.gpu_pct.min(100),
            gpu_temp_c: gpu_temp_opt,
            vram_used_gb: gpu_snap.vram_used_gb,
            vram_total_gb: gpu_snap.vram_total_gb,
            vram_pct: gpu_snap.vram_pct.min(100),
            gpus: Vec::new(),
            disks,
            disk_read_bytes_per_sec,
            disk_write_bytes_per_sec,
            nvme_temp_c,
            network,
            uptime_secs,
            total_process_count,
            top_processes,
            gpu_processes,
            top_cpu_processes: Vec::new(),
            top_ram_processes: Vec::new(),
            top_gpu_processes: Vec::new(),
            sensors: crate::sensors::SensorLayerSnapshot::default(),
        },
        icon_sources,
    )
}

/// Consolidated single-source telemetry + network collector (`FR-25`, `AD-14`).
/// Both `get_telemetry` / `get_network_snapshot` and Obsidian Task Manager read from this shared cache.
pub struct CollectorService;

impl CollectorService {
    pub fn sample_unified(
        cache: &Mutex<IconCache>,
        pid_to_hwnd: &HashMap<u32, isize>,
        min_interval: Duration,
        nvme_temp_c: Option<i32>,
    ) -> (UnifiedTelemetrySnapshot, Vec<(String, String)>) {
        let mut sensors = crate::sensors::SensorLayerSnapshot::default();
        if let Some(t) = nvme_temp_c {
            sensors.nvme_temps.push(crate::sensors::NvmeDriveTemp {
                drive_index: 0,
                model: "NVMe #0".to_string(),
                temp_c: t,
            });
        }
        Self::sample_unified_with_sensors(cache, pid_to_hwnd, min_interval, sensors)
    }

    pub fn sample_unified_with_sensors(
        cache: &Mutex<IconCache>,
        pid_to_hwnd: &HashMap<u32, isize>,
        min_interval: Duration,
        sensors: crate::sensors::SensorLayerSnapshot,
    ) -> (UnifiedTelemetrySnapshot, Vec<(String, String)>) {
        let raw = collect_raw_telemetry_with_ttl(min_interval);
        let mut disks = get_disks_headroom_cached();
        let pdh_disks = query_pdh_physical_disks();
        enrich_disks_with_io_and_temps(&mut disks, &pdh_disks, &sensors.nvme_temps);

        // Prefer accurate physical-disk PDH totals when primed, fallback to per-process disk sum
        let pdh_read_sum: u64 = pdh_disks.iter().map(|d| d.read_bytes_per_sec).sum();
        let pdh_write_sum: u64 = pdh_disks.iter().map(|d| d.write_bytes_per_sec).sum();
        let disk_read_bps = if !pdh_disks.is_empty() {
            pdh_read_sum
        } else {
            raw.disk_read_bytes_per_sec
        };
        let disk_write_bps = if !pdh_disks.is_empty() {
            pdh_write_sum
        } else {
            raw.disk_write_bytes_per_sec
        };

        let (pdh_per_pid, pdh_per_luid) = query_pdh_gpu_full();
        let dxgi_adapters = enumerate_dxgi_adapters();
        let gpus = merge_and_sort_gpu_adapters(&dxgi_adapters, &raw.nvml_devices, &pdh_per_luid);

        let net_ttl = min_interval.min(Duration::from_millis(900));
        let network = crate::network_monitor::get_network_snapshot_cached(false, net_ttl);
        let timestamp_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        let primary_nvme_temp = sensors.nvme_temps.first().map(|t| t.temp_c);
        let empty_nvml_map = HashMap::new();
        let nvml_pid_map = raw
            .gpu
            .as_ref()
            .map(|g| &g.per_pid_gpu)
            .unwrap_or(&empty_nvml_map);
        let (top_cpu_processes, top_ram_processes, top_gpu_processes) =
            build_top3_subsystem_consumers(&raw.samples, nvml_pid_map, &pdh_per_pid, pid_to_hwnd);

        let (mut snap, icon_sources) = build_unified_telemetry_snapshot(
            UnifiedTelemetryAssemblyInput {
                timestamp_ms,
                cpu_name: raw.cpu_name,
                cpu_pct: raw.cpu_pct,
                cpu_freq_ghz: raw.cpu_freq_ghz,
                cpu_cores: raw.cpu_cores,
                cpu_temp_c: sensors.cpu_temp_c,
                ram_used_bytes: raw.ram_used_bytes,
                ram_total_bytes: raw.ram_total_bytes,
                gpu: raw.gpu,
                samples: &raw.samples,
                disks,
                disk_read_bytes_per_sec: disk_read_bps,
                disk_write_bytes_per_sec: disk_write_bps,
                nvme_temp_c: primary_nvme_temp,
                network,
                uptime_secs: raw.uptime_secs,
                total_process_count: raw.total_process_count,
                pid_to_hwnd,
            },
            |exe| resolve_exe_icon_key_into_cache_mutex(exe, cache),
        );

        snap.cpu_model_full = raw.cpu_model_full;
        snap.cpu_physical_cores = raw.cpu_physical_cores;
        snap.cpu_per_core_pct = raw.cpu_per_core_pct;
        snap.total_thread_count = raw.total_thread_count;
        snap.total_handle_count = raw.total_handle_count;
        snap.ram_available_gb = round_gb_1(raw.ram_available_bytes);
        snap.ram_cached_gb = round_gb_1(raw.ram_cached_bytes);
        snap.ram_commit_used_gb = round_gb_1(raw.ram_commit_used_bytes);
        snap.ram_commit_limit_gb = round_gb_1(raw.ram_commit_limit_bytes);
        snap.ram_paged_pool_gb = round_gb_1(raw.ram_paged_pool_bytes);
        snap.ram_non_paged_pool_gb = round_gb_1(raw.ram_non_paged_pool_bytes);
        snap.top_cpu_processes = top_cpu_processes;
        snap.top_ram_processes = top_ram_processes;
        snap.top_gpu_processes = top_gpu_processes;
        snap.sensors = sensors;

        // Primary dGPU (gpus[0]) governs top-level gpu_* / vram_* fields for flat 5-metric strip (`FR-19`)
        if let Some(primary_gpu) = gpus.first() {
            snap.gpu_available = true;
            snap.gpu_name = primary_gpu.name.clone();
            snap.gpu_pct = primary_gpu.utilization_pct.min(100);
            snap.gpu_temp_c = primary_gpu.temp_c;
            snap.vram_used_gb = primary_gpu.vram_used_gb;
            snap.vram_total_gb = primary_gpu.vram_total_gb;
            snap.vram_pct = primary_gpu.vram_pct.min(100);
        }
        snap.gpus = gpus;

        (snap, icon_sources)
    }

    pub fn sample_legacy_telemetry(
        cache: &Mutex<IconCache>,
        pid_to_hwnd: &HashMap<u32, isize>,
    ) -> (TelemetrySnapshot, Vec<(String, String)>) {
        sample_telemetry_with_icons_mutex(cache, pid_to_hwnd)
    }

    pub fn sample_network(probe_ping: bool) -> crate::network_monitor::NetworkSnapshot {
        crate::network_monitor::get_network_snapshot(probe_ping)
    }

    pub fn invalidate() {
        invalidate_telemetry_cache();
    }

    /// Full single-pass Processes snapshot for Obsidian Task Manager sharing the exact same
    /// `collect_raw_telemetry_with_ttl` sample (`FR-25`, `AD-14`), registering lazy `(icon_key, exe_path)`
    /// sources without eager `SHGetFileInfoW` extraction across 300+ rows.
    pub fn sample_processes(
        min_interval: Duration,
        etw_net_rates: Option<&HashMap<u32, u64>>,
        own_pid: u32,
        helper_pid: Option<u32>,
        watchdog_pid: u32,
    ) -> (TaskManagerProcessesSnapshot, Vec<(String, String)>) {
        let raw = collect_raw_telemetry_with_ttl(min_interval);
        let kernel_info = query_system_process_kernel_info();
        let window_meta = enumerate_window_process_meta();
        let ports_by_pid = collect_process_ports();
        let pdh_gpu = query_pdh_gpu_per_pid();
        let nvml_gpu = raw
            .gpu
            .as_ref()
            .map(|g| &g.per_pid_gpu);
        let timestamp_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        build_task_manager_processes_snapshot(ProcessesSnapshotAssemblyInput {
            timestamp_ms,
            samples: &raw.samples,
            kernel_info: &kernel_info,
            window_meta: &window_meta,
            ports_by_pid: &ports_by_pid,
            nvml_gpu,
            pdh_gpu: &pdh_gpu,
            etw_net_rates,
            own_pid,
            helper_pid: helper_pid.unwrap_or(0),
            watchdog_pid,
        })
    }
}

// ======================= STORY 3.2: FULL PROCESSES WORKSPACE BACKEND =======================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProcessPortInfo {
    pub protocol: String,
    pub local_port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProcessEntrySnapshot {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub raw_name: String,
    pub exe_path: Option<String>,
    pub icon_key: Option<String>,
    pub window_title: Option<String>,
    pub hwnd: Option<isize>,
    pub has_visible_window: bool,
    pub is_hung: bool,
    pub is_suspended: bool,
    pub is_critical: bool,
    pub is_ppl: bool,
    pub is_self_protected: bool,
    pub cpu_pct: f32,
    pub mem_bytes: u64,
    pub gpu_pct: f32,
    pub vram_bytes: u64,
    pub uses_gpu: bool,
    pub disk_read_bytes_per_sec: u64,
    pub disk_write_bytes_per_sec: u64,
    pub net_bytes_per_sec: Option<u64>,
    pub threads: u32,
    pub handles: u32,
    pub start_time_secs: u64,
    pub ports: Vec<ProcessPortInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TaskManagerProcessesSnapshot {
    pub timestamp_ms: u64,
    pub total_count: u32,
    pub etw_net_available: bool,
    pub processes: Vec<ProcessEntrySnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProcessDetailsSnapshot {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub raw_name: String,
    pub exe_path: Option<String>,
    pub command_line: Option<String>,
    pub working_dir: Option<String>,
    pub priority: Option<String>,
    pub threads: u32,
    pub handles: u32,
    pub is_suspended: bool,
    pub is_hung: bool,
    pub is_critical: bool,
    pub is_ppl: bool,
    pub is_self_protected: bool,
    pub elevated: Option<bool>,
    pub uptime_secs: Option<u64>,
    pub window_title: Option<String>,
    pub hwnd: Option<isize>,
    pub ports: Vec<ProcessPortInfo>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProcessActionErrorCode {
    AccessDenied,
    PplProtected,
    SelfProtected,
    NotFound,
    HelperUnavailable,
    InvalidRequest,
    IoError,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProcessActionResult {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<ProcessActionErrorCode>,
    pub message: String,
    #[serde(default)]
    pub affected_pids: Vec<u32>,
}

impl ProcessActionResult {
    pub fn success(message: impl Into<String>, affected_pids: Vec<u32>) -> Self {
        Self {
            ok: true,
            error_code: None,
            message: message.into(),
            affected_pids,
        }
    }

    pub fn err(code: ProcessActionErrorCode, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            error_code: Some(code),
            message: message.into(),
            affected_pids: Vec::new(),
        }
    }
}

/// Identifies critical Windows OS processes whose termination/suspension risks an immediate crash/BSOD.
pub fn is_critical_os_process(raw_name: &str) -> bool {
    let low = raw_name.trim().to_ascii_lowercase();
    let stem = low.strip_suffix(".exe").unwrap_or(low.as_str());
    matches!(
        stem,
        "system" | "csrss" | "lsass" | "wininit" | "smss" | "services" | "winlogon" | "dwm"
    )
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemProcKernelInfo {
    pub parent_pid: Option<u32>,
    pub threads: u32,
    pub handles: u32,
    pub suspended: bool,
}

#[cfg(target_pointer_width = "64")]
#[repr(C)]
struct NtSystemProcessInformation {
    next_entry_offset: u32,
    number_of_threads: u32,
    working_set_private_size: i64,
    hard_fault_count: u32,
    number_of_threads_high_watermark: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: [usize; 2],
    base_priority: i32,
    _pad1: u32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
    handle_count: u32,
    session_id: u32,
    unique_process_key: usize,
    peak_virtual_size: usize,
    virtual_size: usize,
    page_fault_count: u32,
    _pad2: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_page_count: usize,
    read_operation_count: i64,
    write_operation_count: i64,
    other_operation_count: i64,
    read_transfer_count: i64,
    write_transfer_count: i64,
    other_transfer_count: i64,
}

#[cfg(target_pointer_width = "64")]
#[repr(C)]
struct NtSystemThreadInformation {
    kernel_time: i64,
    user_time: i64,
    create_time: i64,
    wait_time: u32,
    _pad1: u32,
    start_address: *mut c_void,
    client_id_unique_process: usize,
    client_id_unique_thread: usize,
    priority: i32,
    base_priority: i32,
    context_switches: u32,
    thread_state: u32,
    wait_reason: u32,
    _pad2: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(size_of::<NtSystemProcessInformation>() == 256);
    assert!(size_of::<NtSystemThreadInformation>() == 80);
};

/// Single-pass `NtQuerySystemInformation(SystemProcessInformation = 5)` extracting thread count,
/// handle count, parent PID, and exact suspended status across all processes without per-PID syscalls.
pub fn query_system_process_kernel_info() -> HashMap<u32, SystemProcKernelInfo> {
    #[cfg(not(target_pointer_width = "64"))]
    {
        return HashMap::new();
    }

    #[cfg(target_pointer_width = "64")]
    {
        type NtQuerySystemInformationFn =
            unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;
        const SYSTEM_PROCESS_INFORMATION: u32 = 5;
        const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;
        const THREAD_STATE_WAITING: u32 = 5;
        const WAIT_REASON_SUSPENDED: u32 = 5;

        let mut out = HashMap::new();
        unsafe {
            let ntdll_w = wide("ntdll.dll");
            let Ok(hmod) = LoadLibraryW(PCWSTR(ntdll_w.as_ptr())) else {
                return out;
            };
            let Ok(cs) = CString::new("NtQuerySystemInformation") else {
                return out;
            };
            let Some(ptr) = GetProcAddress(hmod, PCSTR(cs.as_ptr() as *const u8)) else {
                return out;
            };
            let func: NtQuerySystemInformationFn = std::mem::transmute(ptr);

            let mut buf_size: usize = 512 * 1024;
            let mut buf: Vec<u64> = Vec::new();
            let mut ret_len: u32 = 0;

            for _ in 0..5 {
                let word_count = buf_size.div_ceil(size_of::<u64>());
                buf.resize(word_count, 0);
                let byte_cap = word_count * size_of::<u64>();
                let status = func(
                    SYSTEM_PROCESS_INFORMATION,
                    buf.as_mut_ptr() as *mut c_void,
                    byte_cap as u32,
                    &mut ret_len,
                );
                if status >= 0 {
                    let valid_len = if (ret_len as usize) > 0 && (ret_len as usize) <= byte_cap {
                        ret_len as usize
                    } else {
                        byte_cap
                    };
                    let base_ptr = buf.as_ptr() as *const u8;
                    let proc_sz = size_of::<NtSystemProcessInformation>();
                    let thr_sz = size_of::<NtSystemThreadInformation>();
                    let proc_align = align_of::<NtSystemProcessInformation>();
                    let thr_align = align_of::<NtSystemThreadInformation>();
                    let mut offset = 0usize;

                    while offset + proc_sz <= valid_len && (offset % proc_align) == 0 {
                        let entry =
                            &*(base_ptr.add(offset) as *const NtSystemProcessInformation);
                        let pid = entry.unique_process_id as u32;
                        let threads = entry.number_of_threads;
                        let handles = entry.handle_count;
                        let parent_pid = if entry.inherited_from_unique_process_id > 0 {
                            Some(entry.inherited_from_unique_process_id as u32)
                        } else {
                            None
                        };

                        let entry_end = if entry.next_entry_offset > 0 {
                            (offset + entry.next_entry_offset as usize).min(valid_len)
                        } else {
                            valid_len
                        };

                        let mut suspended = false;
                        if pid != 0 && threads > 0 {
                            let thr_start = offset + proc_sz;
                            if (thr_start % thr_align) == 0 {
                                let avail_threads = entry_end.saturating_sub(thr_start) / thr_sz;
                                let count = (threads as usize).min(avail_threads);
                                if count > 0 {
                                    suspended = true;
                                    for ti in 0..count {
                                        let t = &*(base_ptr.add(thr_start + ti * thr_sz)
                                            as *const NtSystemThreadInformation);
                                        if t.thread_state != THREAD_STATE_WAITING
                                            || t.wait_reason != WAIT_REASON_SUSPENDED
                                        {
                                            suspended = false;
                                            break;
                                        }
                                    }
                                }
                            }
                        }

                        if pid != 0 {
                            out.insert(
                                pid,
                                SystemProcKernelInfo {
                                    parent_pid,
                                    threads,
                                    handles,
                                    suspended,
                                },
                            );
                        }

                        if entry.next_entry_offset == 0 {
                            break;
                        }
                        let next = offset.saturating_add(entry.next_entry_offset as usize);
                        if next <= offset {
                            break;
                        }
                        offset = next;
                    }
                    break;
                }
                if status == STATUS_INFO_LENGTH_MISMATCH {
                    buf_size = (ret_len as usize)
                        .saturating_add(131_072)
                        .max(buf_size.saturating_mul(2))
                        .min(32 * 1024 * 1024);
                    continue;
                }
                break;
            }
        }
        out
    }
}

/// Converts a Windows IP Helper network-byte-order `dwLocalPort` into host `u16` port.
pub fn decode_iphelper_port(raw: u32) -> u16 {
    (((raw & 0xFF) << 8) | ((raw >> 8) & 0xFF)) as u16
}

pub fn tcp_state_label(state: u32) -> Option<&'static str> {
    match state {
        1 => Some("CLOSED"),
        2 => Some("LISTEN"),
        3 => Some("SYN_SENT"),
        4 => Some("SYN_RCVD"),
        5 => Some("ESTABLISHED"),
        6 => Some("FIN_WAIT1"),
        7 => Some("FIN_WAIT2"),
        8 => Some("CLOSE_WAIT"),
        9 => Some("CLOSING"),
        10 => Some("LAST_ACK"),
        11 => Some("TIME_WAIT"),
        _ => None,
    }
}

const MAX_PORTS_PER_PID: usize = 24;

fn push_port_dedup(
    map: &mut HashMap<u32, Vec<ProcessPortInfo>>,
    pid: u32,
    protocol: &str,
    port: u16,
    state: Option<&'static str>,
) {
    if pid == 0 || port == 0 {
        return;
    }
    let list = map.entry(pid).or_default();
    if let Some(existing) = list
        .iter_mut()
        .find(|p| p.local_port == port && p.protocol == protocol)
    {
        if existing.state.as_deref() != Some("LISTEN") && state == Some("LISTEN") {
            existing.state = state.map(str::to_string);
        }
        return;
    }
    list.push(ProcessPortInfo {
        protocol: protocol.to_string(),
        local_port: port,
        state: state.map(str::to_string),
    });
}

/// Sorts each PID's sockets with `LISTEN` first (then ascending port/protocol) and truncates
/// to `MAX_PORTS_PER_PID` AFTER sorting so busy processes never lose listening ports like `:3000`.
pub fn finalize_process_ports(map: &mut HashMap<u32, Vec<ProcessPortInfo>>) {
    for list in map.values_mut() {
        list.sort_by(|a, b| {
            let a_listen = a.state.as_deref() == Some("LISTEN");
            let b_listen = b.state.as_deref() == Some("LISTEN");
            b_listen
                .cmp(&a_listen)
                .then_with(|| a.local_port.cmp(&b.local_port))
                .then_with(|| a.protocol.cmp(&b.protocol))
        });
        list.truncate(MAX_PORTS_PER_PID);
    }
}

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
        let words = alloc_bytes.div_ceil(size_of::<u64>());
        let mut buf = vec![0u64; words];
        let byte_cap = words * size_of::<u64>();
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

/// Collects active TCP & UDP IPv4/IPv6 local ports per PID via Windows IP Helper APIs.
pub fn collect_process_ports() -> HashMap<u32, Vec<ProcessPortInfo>> {
    const AF_INET_U32: u32 = 2;
    const AF_INET6_U32: u32 = 23;
    const MAX_PORTS_BUF: usize = 8 * 1024 * 1024;
    let mut map: HashMap<u32, Vec<ProcessPortInfo>> = HashMap::new();

    unsafe {
        // TCP IPv4
        if let Some((buf, valid_len)) = fetch_iphelper_table_aligned(MAX_PORTS_BUF, |ptr, sz| {
            GetExtendedTcpTable(ptr, sz, false, AF_INET_U32, TCP_TABLE_OWNER_PID_ALL, 0)
        }) {
            let base = buf.as_ptr() as *const u8;
            let count = *(base as *const u32) as usize;
            let row_sz = size_of::<MIB_TCPROW_OWNER_PID>();
            let max_rows = valid_len.saturating_sub(4) / row_sz;
            for i in 0..count.min(max_rows) {
                let row = &*(base.add(4 + i * row_sz) as *const MIB_TCPROW_OWNER_PID);
                let port = decode_iphelper_port(row.dwLocalPort);
                push_port_dedup(
                    &mut map,
                    row.dwOwningPid,
                    "TCP",
                    port,
                    tcp_state_label(row.dwState),
                );
            }
        }

        // TCP IPv6
        if let Some((buf, valid_len)) = fetch_iphelper_table_aligned(MAX_PORTS_BUF, |ptr, sz| {
            GetExtendedTcpTable(ptr, sz, false, AF_INET6_U32, TCP_TABLE_OWNER_PID_ALL, 0)
        }) {
            let base = buf.as_ptr() as *const u8;
            let count = *(base as *const u32) as usize;
            let row_sz = size_of::<MIB_TCP6ROW_OWNER_PID>();
            let max_rows = valid_len.saturating_sub(4) / row_sz;
            for i in 0..count.min(max_rows) {
                let row = &*(base.add(4 + i * row_sz) as *const MIB_TCP6ROW_OWNER_PID);
                let port = decode_iphelper_port(row.dwLocalPort);
                push_port_dedup(
                    &mut map,
                    row.dwOwningPid,
                    "TCP",
                    port,
                    tcp_state_label(row.dwState),
                );
            }
        }

        // UDP IPv4
        if let Some((buf, valid_len)) = fetch_iphelper_table_aligned(MAX_PORTS_BUF, |ptr, sz| {
            GetExtendedUdpTable(ptr, sz, false, AF_INET_U32, UDP_TABLE_OWNER_PID, 0)
        }) {
            let base = buf.as_ptr() as *const u8;
            let count = *(base as *const u32) as usize;
            let row_sz = size_of::<MIB_UDPROW_OWNER_PID>();
            let max_rows = valid_len.saturating_sub(4) / row_sz;
            for i in 0..count.min(max_rows) {
                let row = &*(base.add(4 + i * row_sz) as *const MIB_UDPROW_OWNER_PID);
                let port = decode_iphelper_port(row.dwLocalPort);
                push_port_dedup(&mut map, row.dwOwningPid, "UDP", port, None);
            }
        }

        // UDP IPv6
        if let Some((buf, valid_len)) = fetch_iphelper_table_aligned(MAX_PORTS_BUF, |ptr, sz| {
            GetExtendedUdpTable(ptr, sz, false, AF_INET6_U32, UDP_TABLE_OWNER_PID, 0)
        }) {
            let base = buf.as_ptr() as *const u8;
            let count = *(base as *const u32) as usize;
            let row_sz = size_of::<MIB_UDP6ROW_OWNER_PID>();
            let max_rows = valid_len.saturating_sub(4) / row_sz;
            for i in 0..count.min(max_rows) {
                let row = &*(base.add(4 + i * row_sz) as *const MIB_UDP6ROW_OWNER_PID);
                let port = decode_iphelper_port(row.dwLocalPort);
                push_port_dedup(&mut map, row.dwOwningPid, "UDP", port, None);
            }
        }
    }

    finalize_process_ports(&mut map);
    map
}

/// Parses a Windows PDH GPU counter instance name (`pid_14820_luid_0x00000000_...`) into its PID.
pub fn parse_pdh_gpu_instance_pid(instance_name: &str) -> Option<u32> {
    let lower = instance_name.trim().to_ascii_lowercase();
    let rest = lower.strip_prefix("pid_")?;
    let digits = rest.split('_').next()?;
    let pid = digits.parse::<u32>().ok()?;
    (pid > 0).then_some(pid)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PdhGpuProcessSample {
    pub gpu_pct: f32,
    pub dedicated_vram_bytes: u64,
}

struct PdhGpuState {
    query: isize,
    engine_counter: isize,
    mem_counter: isize,
    adapter_ded_counter: isize,
    adapter_shared_counter: isize,
    primed: bool,
    last_sample_at: Option<Instant>,
    cached_per_pid: HashMap<u32, PdhGpuProcessSample>,
    cached_per_luid: HashMap<(i32, u32), PdhGpuAdapterSample>,
}

impl Drop for PdhGpuState {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
            self.query = 0;
        }
    }
}

static PDH_GPU_STATE: OnceLock<Mutex<Option<PdhGpuState>>> = OnceLock::new();
static PDH_GPU_INIT_FAILED: OnceLock<bool> = OnceLock::new();

fn should_keep_pdh_double_value(val: f64, keep_zero: bool) -> bool {
    val.is_finite() && if keep_zero { val >= 0.0 } else { val > 0.0 }
}

unsafe fn read_pdh_double_array_with_zero_policy(
    counter: isize,
    keep_zero: bool,
) -> Vec<(String, f64)> {
    if counter == 0 {
        return Vec::new();
    }
    let mut buf_size = 0u32;
    let mut item_count = 0u32;
    let status = PdhGetFormattedCounterArrayW(
        counter,
        PDH_FMT_DOUBLE,
        &mut buf_size,
        &mut item_count,
        None,
    );
    if status != PDH_MORE_DATA || buf_size == 0 || buf_size > 8 * 1024 * 1024 {
        return Vec::new();
    }
    let words = (buf_size as usize).div_ceil(size_of::<u64>());
    let mut raw = vec![0u64; words];
    let mut alloc_bytes = (words * size_of::<u64>()) as u32;
    let items_ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
    let status2 = PdhGetFormattedCounterArrayW(
        counter,
        PDH_FMT_DOUBLE,
        &mut alloc_bytes,
        &mut item_count,
        Some(items_ptr),
    );
    if status2 != 0 || item_count == 0 {
        return Vec::new();
    }
    let slice = std::slice::from_raw_parts(items_ptr, item_count as usize);
    let mut out = Vec::with_capacity(slice.len());
    for item in slice {
        if item.FmtValue.CStatus != 0 || item.szName.is_null() {
            continue;
        }
        if let Ok(name) = item.szName.to_string() {
            let val = item.FmtValue.Anonymous.doubleValue;
            if should_keep_pdh_double_value(val, keep_zero) {
                out.push((name, val));
            }
        }
    }
    out
}

unsafe fn read_pdh_double_array(counter: isize) -> Vec<(String, f64)> {
    read_pdh_double_array_with_zero_policy(counter, false)
}

unsafe fn read_pdh_double_array_non_negative(counter: isize) -> Vec<(String, f64)> {
    read_pdh_double_array_with_zero_policy(counter, true)
}

/// Consolidated PDH GPU reader returning both per-PID metrics (for Processes) and
/// per-LUID adapter metrics (3D / Encode / Decode / Dedicated & Shared VRAM for Multi-GPU Performance).
pub fn query_pdh_gpu_full() -> (
    HashMap<u32, PdhGpuProcessSample>,
    HashMap<(i32, u32), PdhGpuAdapterSample>,
) {
    if PDH_GPU_INIT_FAILED.get().copied().unwrap_or(false) {
        return (HashMap::new(), HashMap::new());
    }
    let lock = PDH_GPU_STATE.get_or_init(|| Mutex::new(None));
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());

    if guard.is_none() {
        unsafe {
            let mut query: isize = 0;
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 || query == 0 {
                let _ = PDH_GPU_INIT_FAILED.set(true);
                return (HashMap::new(), HashMap::new());
            }
            let eng_path = wide(r"\GPU Engine(*)\Utilization Percentage");
            let mut engine_counter: isize = 0;
            let eng_ok =
                PdhAddEnglishCounterW(query, PCWSTR(eng_path.as_ptr()), 0, &mut engine_counter) == 0;
            let mem_path = wide(r"\GPU Process Memory(*)\Dedicated Usage");
            let mut mem_counter: isize = 0;
            let mem_ok =
                PdhAddEnglishCounterW(query, PCWSTR(mem_path.as_ptr()), 0, &mut mem_counter) == 0;
            let ad_ded_path = wide(r"\GPU Adapter Memory(*)\Dedicated Usage");
            let mut adapter_ded_counter: isize = 0;
            let ad_ded_ok = PdhAddEnglishCounterW(
                query,
                PCWSTR(ad_ded_path.as_ptr()),
                0,
                &mut adapter_ded_counter,
            ) == 0;
            let ad_sh_path = wide(r"\GPU Adapter Memory(*)\Shared Usage");
            let mut adapter_shared_counter: isize = 0;
            let ad_sh_ok = PdhAddEnglishCounterW(
                query,
                PCWSTR(ad_sh_path.as_ptr()),
                0,
                &mut adapter_shared_counter,
            ) == 0;

            if !eng_ok && !mem_ok && !ad_ded_ok && !ad_sh_ok {
                let _ = PdhCloseQuery(query);
                let _ = PDH_GPU_INIT_FAILED.set(true);
                return (HashMap::new(), HashMap::new());
            }
            let _ = PdhCollectQueryData(query);
            *guard = Some(PdhGpuState {
                query,
                engine_counter: if eng_ok { engine_counter } else { 0 },
                mem_counter: if mem_ok { mem_counter } else { 0 },
                adapter_ded_counter: if ad_ded_ok { adapter_ded_counter } else { 0 },
                adapter_shared_counter: if ad_sh_ok { adapter_shared_counter } else { 0 },
                primed: true,
                last_sample_at: Some(Instant::now()),
                cached_per_pid: HashMap::new(),
                cached_per_luid: HashMap::new(),
            });
            return (HashMap::new(), HashMap::new());
        }
    }

    let Some(st) = guard.as_mut() else {
        return (HashMap::new(), HashMap::new());
    };
    if let Some(last) = st.last_sample_at {
        if last.elapsed() < Duration::from_millis(400) {
            return (st.cached_per_pid.clone(), st.cached_per_luid.clone());
        }
    }

    let mut out_pid: HashMap<u32, PdhGpuProcessSample> = HashMap::new();
    let mut out_luid: HashMap<(i32, u32), PdhGpuAdapterSample> = HashMap::new();
    unsafe {
        if PdhCollectQueryData(st.query) != 0 {
            return (st.cached_per_pid.clone(), st.cached_per_luid.clone());
        }
        if st.primed {
            for (name, pct) in read_pdh_double_array(st.engine_counter) {
                let pct_f = pct as f32;
                if let Some(pid) = parse_pdh_gpu_instance_pid(&name) {
                    let entry = out_pid.entry(pid).or_default();
                    entry.gpu_pct = (entry.gpu_pct + pct_f).min(100.0);
                }
                if let Some(luid) = parse_pdh_gpu_instance_luid(&name) {
                    let ad = out_luid.entry(luid).or_default();
                    let et = parse_pdh_gpu_engine_type(&name).to_ascii_lowercase();
                    if et.contains("3d") {
                        ad.util_3d_pct = (ad.util_3d_pct + pct_f).min(100.0);
                    } else if et.contains("videoencode") || et.contains("encode") {
                        ad.encode_pct = (ad.encode_pct + pct_f).min(100.0);
                    } else if et.contains("videodecode") || et.contains("decode") {
                        ad.decode_pct = (ad.decode_pct + pct_f).min(100.0);
                    }
                    ad.util_max_pct = ad
                        .util_max_pct
                        .max(ad.util_3d_pct)
                        .max(ad.encode_pct)
                        .max(ad.decode_pct)
                        .max(pct_f.min(100.0));
                }
            }
            for (name, bytes) in read_pdh_double_array(st.mem_counter) {
                if let Some(pid) = parse_pdh_gpu_instance_pid(&name) {
                    let entry = out_pid.entry(pid).or_default();
                    entry.dedicated_vram_bytes = entry
                        .dedicated_vram_bytes
                        .saturating_add(bytes.round().max(0.0) as u64);
                }
            }
            for (name, bytes) in read_pdh_double_array(st.adapter_ded_counter) {
                if let Some(luid) = parse_pdh_gpu_instance_luid(&name) {
                    let ad = out_luid.entry(luid).or_default();
                    ad.dedicated_vram_used_bytes = ad
                        .dedicated_vram_used_bytes
                        .max(bytes.round().max(0.0) as u64);
                }
            }
            for (name, bytes) in read_pdh_double_array(st.adapter_shared_counter) {
                if let Some(luid) = parse_pdh_gpu_instance_luid(&name) {
                    let ad = out_luid.entry(luid).or_default();
                    ad.shared_vram_used_bytes = ad
                        .shared_vram_used_bytes
                        .max(bytes.round().max(0.0) as u64);
                }
            }
        }
    }
    st.last_sample_at = Some(Instant::now());
    st.cached_per_pid = out_pid.clone();
    st.cached_per_luid = out_luid.clone();
    (out_pid, out_luid)
}

/// Lightweight PDH per-PID GPU Engine % + Dedicated VRAM reader (only invoked while Task Manager is open).
pub fn query_pdh_gpu_per_pid() -> HashMap<u32, PdhGpuProcessSample> {
    query_pdh_gpu_full().0
}

/// Typed input bundle for `build_task_manager_processes_snapshot`.
pub struct ProcessesSnapshotAssemblyInput<'a> {
    pub timestamp_ms: u64,
    pub samples: &'a [RawProcessSample],
    pub kernel_info: &'a HashMap<u32, SystemProcKernelInfo>,
    pub window_meta: &'a HashMap<u32, WindowProcessMeta>,
    pub ports_by_pid: &'a HashMap<u32, Vec<ProcessPortInfo>>,
    pub nvml_gpu: Option<&'a HashMap<u32, GpuProcessSample>>,
    pub pdh_gpu: &'a HashMap<u32, PdhGpuProcessSample>,
    pub etw_net_rates: Option<&'a HashMap<u32, u64>>,
    pub own_pid: u32,
    pub helper_pid: u32,
    pub watchdog_pid: u32,
}

/// Pure assembler turning single-pass OS telemetry, kernel info, window/hung metadata,
/// IP Helper ports, NVML/PDH GPU, and optional Helper ETW net rates into `TaskManagerProcessesSnapshot`.
/// Registers lazy `(icon_key, exe_path)` sources WITHOUT eagerly extracting icons.
pub fn build_task_manager_processes_snapshot(
    input: ProcessesSnapshotAssemblyInput<'_>,
) -> (TaskManagerProcessesSnapshot, Vec<(String, String)>) {
    let ProcessesSnapshotAssemblyInput {
        timestamp_ms,
        samples,
        kernel_info,
        window_meta,
        ports_by_pid,
        nvml_gpu,
        pdh_gpu,
        etw_net_rates,
        own_pid,
        helper_pid,
        watchdog_pid,
    } = input;
    let mut processes = Vec::with_capacity(samples.len());
    let mut icon_sources: Vec<(String, String)> = Vec::new();
    let mut seen_icon_keys: HashSet<String> = HashSet::new();

    for s in samples {
        if s.pid == 0 {
            continue;
        }
        let exe_clean = s
            .exe_path
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(str::to_string);

        let icon_key = exe_clean.as_deref().map(|exe| {
            let key = icon_cache::path_icon_key(exe);
            if seen_icon_keys.insert(key.clone()) {
                icon_sources.push((key.clone(), exe.to_string()));
            }
            key
        });

        let nice_name = exe_clean
            .as_deref()
            .map(friendly_exe_name)
            .unwrap_or_else(|| {
                let trimmed = s.raw_name.trim();
                trimmed
                    .strip_suffix(".exe")
                    .or_else(|| trimmed.strip_suffix(".EXE"))
                    .unwrap_or(trimmed)
                    .to_string()
            });
        let display_name = if nice_name.trim().is_empty() {
            s.raw_name.clone()
        } else {
            nice_name
        };

        let ki = kernel_info.get(&s.pid).copied().unwrap_or_default();
        let win = window_meta.get(&s.pid);
        let nv = nvml_gpu.and_then(|m| m.get(&s.pid)).copied().unwrap_or_default();
        let pdh = pdh_gpu.get(&s.pid).copied().unwrap_or_default();

        let vram_bytes = nv.vram_bytes.max(pdh.dedicated_vram_bytes);
        let gpu_pct = ((pdh.gpu_pct * 10.0).round() / 10.0).clamp(0.0, 100.0);
        let uses_gpu = nv.active_context || vram_bytes > 0 || gpu_pct >= 0.1;

        let net_bytes_per_sec = etw_net_rates.map(|rates| rates.get(&s.pid).copied().unwrap_or(0));
        let is_self_protected = s.pid == own_pid
            || (helper_pid != 0 && s.pid == helper_pid)
            || (watchdog_pid != 0 && s.pid == watchdog_pid);

        let cpu_pct = ((s.cpu_pct_normalized.max(0.0) * 10.0).round() / 10.0).clamp(0.0, 100.0);
        let ports = ports_by_pid.get(&s.pid).cloned().unwrap_or_default();

        processes.push(ProcessEntrySnapshot {
            pid: s.pid,
            parent_pid: s.parent_pid.or(ki.parent_pid),
            name: display_name,
            raw_name: s.raw_name.clone(),
            exe_path: exe_clean,
            icon_key,
            window_title: win.map(|w| w.title.clone()),
            hwnd: win.map(|w| w.hwnd),
            has_visible_window: win.is_some(),
            is_hung: win.map(|w| w.is_hung).unwrap_or(false),
            is_suspended: ki.suspended,
            is_critical: is_critical_os_process(&s.raw_name),
            is_ppl: false,
            is_self_protected,
            cpu_pct,
            mem_bytes: s.mem_bytes,
            gpu_pct,
            vram_bytes,
            uses_gpu,
            disk_read_bytes_per_sec: s.disk_read_bytes_per_sec,
            disk_write_bytes_per_sec: s.disk_write_bytes_per_sec,
            net_bytes_per_sec,
            threads: ki.threads,
            handles: ki.handles,
            start_time_secs: s.start_time_secs,
            ports,
        });
    }

    let total_count = processes.len() as u32;
    (
        TaskManagerProcessesSnapshot {
            timestamp_ms,
            total_count,
            etw_net_available: etw_net_rates.is_some(),
            processes,
        },
        icon_sources,
    )
}

/// Pure tree descendant collector returning leaf-first PIDs (cycle-safe) for Kill Tree.
pub fn collect_descendants_from_edges(root_pid: u32, edges: &[(u32, u32)]) -> Vec<u32> {
    if root_pid == 0 {
        return Vec::new();
    }
    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
    for &(pid, ppid) in edges {
        if pid != 0 {
            children_map.entry(ppid).or_default().push(pid);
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
    order.reverse();
    order
}

pub fn collect_process_tree_pids(root_pid: u32) -> Vec<u32> {
    let mut edges = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return vec![root_pid];
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                edges.push((entry.th32ProcessID, entry.th32ParentProcessID));
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    collect_descendants_from_edges(root_pid, &edges)
}

fn check_local_self_protection(
    pid: u32,
    own_pid: u32,
    helper_pid: u32,
    watchdog_pid: u32,
) -> Result<(), ProcessActionResult> {
    if pid == 0 || pid == 4 {
        return Err(ProcessActionResult::err(
            ProcessActionErrorCode::SelfProtected,
            "Системный процесс ядра Windows защищён от завершения",
        ));
    }
    if pid == own_pid
        || (helper_pid != 0 && pid == helper_pid)
        || (watchdog_pid != 0 && pid == watchdog_pid)
    {
        return Err(ProcessActionResult::err(
            ProcessActionErrorCode::SelfProtected,
            "Процесс PrismBar, Watchdog и Привилегированный помощник защищены от завершения",
        ));
    }
    Ok(())
}

pub fn soft_close_process_window_local(
    pid: u32,
    hwnd_raw: isize,
    own_pid: u32,
    helper_pid: u32,
    watchdog_pid: u32,
) -> ProcessActionResult {
    if let Err(r) = check_local_self_protection(pid, own_pid, helper_pid, watchdog_pid) {
        return r;
    }
    if hwnd_raw == 0 {
        return ProcessActionResult::err(
            ProcessActionErrorCode::InvalidRequest,
            "У процесса нет видимого окна для мягкого закрытия",
        );
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        if !IsWindow(hwnd).as_bool() {
            return ProcessActionResult::err(
                ProcessActionErrorCode::NotFound,
                "Окно процесса уже закрыто",
            );
        }
        let mut owner_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut owner_pid));
        if owner_pid != 0 {
            if let Err(r) =
                check_local_self_protection(owner_pid, own_pid, helper_pid, watchdog_pid)
            {
                return r;
            }
        }
        match PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)) {
            Ok(()) => ProcessActionResult::success(
                format!("Отправлен запрос закрытия окну (PID {pid})"),
                vec![pid],
            ),
            Err(e) => {
                if WIN32_ERROR::from_error(&e) == Some(ERROR_ACCESS_DENIED) {
                    ProcessActionResult::err(
                        ProcessActionErrorCode::AccessDenied,
                        "Окно запущено от имени администратора (UIPI). Требуются права администратора.",
                    )
                } else {
                    ProcessActionResult::err(
                        ProcessActionErrorCode::IoError,
                        format!("Не удалось отправить WM_CLOSE (PID {pid}): {e}"),
                    )
                }
            }
        }
    }
}

pub fn kill_process_pid_local(
    pid: u32,
    own_pid: u32,
    helper_pid: u32,
    watchdog_pid: u32,
) -> ProcessActionResult {
    if let Err(r) = check_local_self_protection(pid, own_pid, helper_pid, watchdog_pid) {
        return r;
    }
    unsafe {
        match OpenProcess(PROCESS_TERMINATE, false, pid) {
            Ok(h) => {
                let res = TerminateProcess(h, 1);
                let _ = CloseHandle(h);
                match res {
                    Ok(()) => {
                        invalidate_telemetry_cache();
                        ProcessActionResult::success(format!("Процесс PID {pid} снят"), vec![pid])
                    }
                    Err(e) => {
                        if WIN32_ERROR::from_error(&e) == Some(ERROR_ACCESS_DENIED) {
                            ProcessActionResult::err(
                                ProcessActionErrorCode::AccessDenied,
                                "Недостаточно прав для завершения процесса",
                            )
                        } else {
                            ProcessActionResult::err(
                                ProcessActionErrorCode::IoError,
                                format!("TerminateProcess({pid}) failed: {e}"),
                            )
                        }
                    }
                }
            }
            Err(e) => {
                if WIN32_ERROR::from_error(&e) == Some(ERROR_ACCESS_DENIED) {
                    // Check if target is actually PPL protected before classifying as AccessDenied
                    if let Ok(qh) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                        let ppl = elevated_helper::query_process_is_ppl_safe(qh);
                        let _ = CloseHandle(qh);
                        if ppl {
                            return ProcessActionResult::err(
                                ProcessActionErrorCode::PplProtected,
                                "Защищено ядром Windows / античитом",
                            );
                        }
                    }
                    ProcessActionResult::err(
                        ProcessActionErrorCode::AccessDenied,
                        "Недостаточно прав для завершения процесса",
                    )
                } else {
                    ProcessActionResult::err(
                        ProcessActionErrorCode::NotFound,
                        format!("Процесс PID {pid} уже завершён"),
                    )
                }
            }
        }
    }
}

pub fn kill_process_tree_local(
    root_pid: u32,
    extra_pids: &[u32],
    own_pid: u32,
    helper_pid: u32,
    watchdog_pid: u32,
) -> ProcessActionResult {
    if let Err(r) = check_local_self_protection(root_pid, own_pid, helper_pid, watchdog_pid) {
        return r;
    }
    let mut all_pids = collect_process_tree_pids(root_pid);
    for &extra in extra_pids {
        if extra != 0 {
            for d in collect_process_tree_pids(extra) {
                if !all_pids.contains(&d) {
                    all_pids.push(d);
                }
            }
        }
    }

    let mut killed = Vec::new();
    let mut first_err: Option<ProcessActionResult> = None;
    for pid in all_pids {
        if check_local_self_protection(pid, own_pid, helper_pid, watchdog_pid).is_err() {
            continue;
        }
        let r = kill_process_pid_local(pid, own_pid, helper_pid, watchdog_pid);
        if r.ok {
            killed.push(pid);
        } else if first_err.is_none() && r.error_code != Some(ProcessActionErrorCode::NotFound) {
            first_err = Some(r);
        }
    }
    if !killed.is_empty() && first_err.is_none() {
        invalidate_telemetry_cache();
        ProcessActionResult::success(
            format!("Снято процессов: {}", killed.len()),
            killed,
        )
    } else if let Some(err) = first_err {
        err
    } else if !killed.is_empty() {
        invalidate_telemetry_cache();
        ProcessActionResult::success(format!("Снято процессов: {}", killed.len()), killed)
    } else {
        ProcessActionResult::err(
            ProcessActionErrorCode::NotFound,
            "Процессы уже завершены",
        )
    }
}

pub fn suspend_resume_local(
    pid: u32,
    suspend: bool,
    own_pid: u32,
    helper_pid: u32,
    watchdog_pid: u32,
) -> ProcessActionResult {
    if let Err(r) = check_local_self_protection(pid, own_pid, helper_pid, watchdog_pid) {
        return r;
    }
    type NtProcFn = unsafe extern "system" fn(HANDLE) -> i32;
    unsafe {
        let handle = match OpenProcess(PROCESS_SUSPEND_RESUME, false, pid) {
            Ok(h) => h,
            Err(e) => {
                if WIN32_ERROR::from_error(&e) == Some(ERROR_ACCESS_DENIED) {
                    if let Ok(qh) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                        let ppl = elevated_helper::query_process_is_ppl_safe(qh);
                        let _ = CloseHandle(qh);
                        if ppl {
                            return ProcessActionResult::err(
                                ProcessActionErrorCode::PplProtected,
                                "Защищено ядром Windows / античитом",
                            );
                        }
                    }
                    return ProcessActionResult::err(
                        ProcessActionErrorCode::AccessDenied,
                        "Недостаточно прав для изменения состояния процесса",
                    );
                }
                return ProcessActionResult::err(
                    ProcessActionErrorCode::NotFound,
                    format!("Процесс PID {pid} не найден"),
                );
            }
        };
        let ntdll_w = wide("ntdll.dll");
        let Ok(hmod) = LoadLibraryW(PCWSTR(ntdll_w.as_ptr())) else {
            let _ = CloseHandle(handle);
            return ProcessActionResult::err(
                ProcessActionErrorCode::IoError,
                "Не удалось загрузить ntdll.dll",
            );
        };
        let fn_name = if suspend {
            "NtSuspendProcess"
        } else {
            "NtResumeProcess"
        };
        let cs = CString::new(fn_name).expect("valid static cstr");
        let Some(ptr) = GetProcAddress(hmod, PCSTR(cs.as_ptr() as *const u8)) else {
            let _ = CloseHandle(handle);
            return ProcessActionResult::err(
                ProcessActionErrorCode::IoError,
                format!("Не найдена функция {fn_name}"),
            );
        };
        let func: NtProcFn = std::mem::transmute(ptr);
        let status = func(handle);
        let _ = CloseHandle(handle);
        if status < 0 {
            return ProcessActionResult::err(
                ProcessActionErrorCode::AccessDenied,
                format!("{fn_name}({pid}) отклонён системой"),
            );
        }
    }
    invalidate_telemetry_cache();
    ProcessActionResult::success(
        if suspend {
            format!("Процесс PID {pid} приостановлен")
        } else {
            format!("Процесс PID {pid} возобновлён")
        },
        vec![pid],
    )
}

pub fn set_priority_local(
    pid: u32,
    priority: SafeProcessPriority,
    own_pid: u32,
    helper_pid: u32,
    watchdog_pid: u32,
) -> ProcessActionResult {
    if let Err(r) = check_local_self_protection(pid, own_pid, helper_pid, watchdog_pid) {
        return r;
    }
    let class = match priority {
        SafeProcessPriority::Idle => IDLE_PRIORITY_CLASS,
        SafeProcessPriority::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
        SafeProcessPriority::Normal => NORMAL_PRIORITY_CLASS,
        SafeProcessPriority::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
        SafeProcessPriority::High => HIGH_PRIORITY_CLASS,
    };
    unsafe {
        let handle = match OpenProcess(PROCESS_SET_INFORMATION, false, pid) {
            Ok(h) => h,
            Err(e) => {
                if WIN32_ERROR::from_error(&e) == Some(ERROR_ACCESS_DENIED) {
                    if let Ok(qh) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                        let ppl = elevated_helper::query_process_is_ppl_safe(qh);
                        let _ = CloseHandle(qh);
                        if ppl {
                            return ProcessActionResult::err(
                                ProcessActionErrorCode::PplProtected,
                                "Защищено ядром Windows / античитом",
                            );
                        }
                    }
                    return ProcessActionResult::err(
                        ProcessActionErrorCode::AccessDenied,
                        "Недостаточно прав для смены приоритета",
                    );
                }
                return ProcessActionResult::err(
                    ProcessActionErrorCode::NotFound,
                    format!("Процесс PID {pid} не найден"),
                );
            }
        };
        let res = SetPriorityClass(handle, class);
        let _ = CloseHandle(handle);
        match res {
            Ok(()) => {
                invalidate_telemetry_cache();
                ProcessActionResult::success(
                    format!("Приоритет процесса PID {pid} обновлён"),
                    vec![pid],
                )
            }
            Err(e) => ProcessActionResult::err(
                ProcessActionErrorCode::AccessDenied,
                format!("Не удалось изменить приоритет (PID {pid}): {e}"),
            ),
        }
    }
}

/// Waits up to `timeout` for a process PID to exit (used between kill and relaunch during restart).
pub fn wait_for_process_exit(pid: u32, timeout: Duration) -> bool {
    if pid == 0 {
        return true;
    }
    let deadline = Instant::now() + timeout;
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let ms = timeout.as_millis().min(u32::MAX as u128) as u32;
            let _ = WaitForSingleObject(h, ms);
            let mut exit_code = 0u32;
            let exited = GetExitCodeProcess(h, &mut exit_code).is_ok()
                && exit_code != STILL_ACTIVE.0 as u32;
            let _ = CloseHandle(h);
            return exited;
        }
    }
    while Instant::now() < deadline {
        if !crate::windows_tracker::is_process_alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    !crate::windows_tracker::is_process_alive(pid)
}

/// Launches a restarted process strictly at Medium IL inside PrismBar core (`AD-11` — NEVER via Helper)
/// so restarted user apps and games never inherit administrator elevation.
pub fn restart_process_medium_il(
    exe_path: &str,
    command_line: Option<&str>,
    working_dir: Option<&str>,
) -> Result<u32, String> {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() || !Path::new(trimmed).exists() {
        return Err("Исполняемый файл процесса недоступен для перезапуска".to_string());
    }
    let app_w = wide(trimmed);
    let mut cmd_w = command_line
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(wide);
    let dir_w = working_dir
        .map(str::trim)
        .filter(|s| !s.is_empty() && Path::new(s).is_dir())
        .map(wide);

    unsafe {
        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        let created = CreateProcessW(
            PCWSTR(app_w.as_ptr()),
            cmd_w
                .as_mut()
                .map(|v| PWSTR(v.as_mut_ptr()))
                .unwrap_or(PWSTR::null()),
            None,
            None,
            false,
            CREATE_NEW_PROCESS_GROUP,
            None,
            dir_w
                .as_ref()
                .map(|v| PCWSTR(v.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            &si,
            &mut pi,
        );
        if created.is_ok() {
            let new_pid = pi.dwProcessId;
            if !pi.hThread.is_invalid() {
                let _ = CloseHandle(pi.hThread);
            }
            if !pi.hProcess.is_invalid() {
                let _ = CloseHandle(pi.hProcess);
            }
            return Ok(new_pid);
        }

        // Fallback to ShellExecuteW (still Medium IL in PrismBar core, with STA COM initialized)
        let _com = crate::windows_tracker::ComGuard::init_sta();
        let verb_w = wide("open");
        let hinst = ShellExecuteW(
            HWND::default(),
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(app_w.as_ptr()),
            PCWSTR::null(),
            dir_w
                .as_ref()
                .map(|v| PCWSTR(v.as_ptr()))
                .unwrap_or(PCWSTR::null()),
            SW_SHOWNORMAL,
        );
        if (hinst.0 as isize) > 32 {
            Ok(0)
        } else {
            Err(format!("Не удалось перезапустить «{trimmed}»"))
        }
    }
}

/// On-demand process details lookup for a single selected PID (never run across all 300+ rows).
pub fn query_process_details_local(
    pid: u32,
    own_pid: u32,
    helper_pid: Option<u32>,
    watchdog_pid: u32,
) -> Result<ProcessDetailsSnapshot, String> {
    let base = elevated_helper::inspect_process_details_os(pid)
        .map_err(|e| e.to_russian_message())?;
    let window_meta = enumerate_window_process_meta();
    let win = window_meta.get(&pid);
    let ports_map = collect_process_ports();
    let ports = ports_map.get(&pid).cloned().unwrap_or_default();

    let raw_name = base
        .exe_path
        .as_deref()
        .and_then(|p| Path::new(p).file_name())
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if pid == 4 {
                "System".to_string()
            } else {
                format!("PID {pid}")
            }
        });
    let name = base
        .exe_path
        .as_deref()
        .map(friendly_exe_name)
        .unwrap_or_else(|| raw_name.clone());
    let hpid = helper_pid.unwrap_or(0);
    let is_self_protected =
        pid == own_pid || (hpid != 0 && pid == hpid) || (watchdog_pid != 0 && pid == watchdog_pid);

    Ok(ProcessDetailsSnapshot {
        pid,
        parent_pid: base.parent_pid,
        name,
        raw_name: raw_name.clone(),
        exe_path: base.exe_path,
        command_line: base.command_line,
        working_dir: base.working_dir,
        priority: base.priority,
        threads: base.threads,
        handles: base.handles,
        is_suspended: base.suspended,
        is_hung: win.map(|w| w.is_hung).unwrap_or(false),
        is_critical: is_critical_os_process(&raw_name),
        is_ppl: base.is_ppl,
        is_self_protected,
        elevated: base.elevated,
        uptime_secs: base.uptime_secs,
        window_title: win.map(|w| w.title.clone()),
        hwnd: win.map(|w| w.hwnd),
        ports,
    })
}

pub fn current_process_pid() -> u32 {
    unsafe { GetCurrentProcessId() }
}

fn extract_shell_icon_png(exe_path: &str) -> Option<String> {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    unsafe {
        let mut sfi = SHFILEINFOW::default();
        let w = wide(trimmed);
        let res = SHGetFileInfoW(
            PCWSTR(w.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || sfi.hIcon.is_invalid() {
            return None;
        }
        let data_url = hicon_to_data_url(sfi.hIcon, 32);
        let _ = DestroyIcon(sfi.hIcon);
        data_url
    }
}

fn resolve_exe_icon_key_into_cache(exe_path: &str, cache: &mut IconCache) -> Option<String> {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key = icon_cache::path_icon_key(trimmed);
    if cache.get(&key).is_some() {
        return Some(key);
    }
    if cache.is_negative_cached(&key) {
        return None;
    }
    match extract_shell_icon_png(trimmed) {
        Some(data_uri) => {
            cache.put(key.clone(), data_uri);
            Some(key)
        }
        None => {
            cache.mark_negative_miss(key);
            None
        }
    }
}

fn resolve_exe_icon_key_into_cache_mutex(
    exe_path: &str,
    cache: &Mutex<IconCache>,
) -> Option<String> {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key = icon_cache::path_icon_key(trimmed);
    {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if guard.get(&key).is_some() {
            return Some(key);
        }
        if guard.is_negative_cached(&key) {
            return None;
        }
    }
    // Perform SHGetFileInfoW / GDI icon extraction outside the shared cache mutex.
    let extracted = extract_shell_icon_png(trimmed);
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    match extracted {
        Some(data_uri) => {
            guard.put(key.clone(), data_uri);
            Some(key)
        }
        None => {
            guard.mark_negative_miss(key);
            None
        }
    }
}

/// Samples lean telemetry with disk headroom, process-to-HWND mapping, and `icon_key`-only entries (`AD-6`),
/// running CPU/RAM/NVML/disk scans completely outside `cache` and locking `IconCache` only for brief
/// individual cache hits/writes.
pub fn sample_telemetry_with_icons_mutex(
    cache: &Mutex<IconCache>,
    pid_to_hwnd: &HashMap<u32, isize>,
) -> (TelemetrySnapshot, Vec<(String, String)>) {
    let raw = collect_raw_telemetry_cached();
    let disks = get_disks_headroom_cached();

    build_telemetry_snapshot_with_icons(
        raw.cpu_name,
        raw.cpu_pct,
        raw.ram_used_bytes,
        raw.ram_total_bytes,
        raw.gpu,
        &raw.samples,
        disks,
        pid_to_hwnd,
        |exe| resolve_exe_icon_key_into_cache_mutex(exe, cache),
    )
}

/// Samples lean telemetry with disk headroom, process-to-HWND mapping, and `icon_key`-only entries (`AD-6`).
/// Returns `(snapshot, icon_sources)` so Wave 1B registers `(icon_key, exe_path)` for LRU reload.
pub fn sample_telemetry_with_icons(
    cache: &mut IconCache,
    pid_to_hwnd: &HashMap<u32, isize>,
) -> (TelemetrySnapshot, Vec<(String, String)>) {
    let raw = collect_raw_telemetry_cached();
    let disks = get_disks_headroom_cached();

    build_telemetry_snapshot_with_icons(
        raw.cpu_name,
        raw.cpu_pct,
        raw.ram_used_bytes,
        raw.ram_total_bytes,
        raw.gpu,
        &raw.samples,
        disks,
        pid_to_hwnd,
        |exe| resolve_exe_icon_key_into_cache(exe, cache),
    )
}

fn collect_telemetry_with_icon_resolver<FIcon>(resolve_icon: FIcon) -> TelemetryState
where
    FIcon: FnMut(&str) -> Option<String>,
{
    let raw = collect_raw_telemetry_cached();
    let mut state = build_telemetry_state(
        raw.cpu_name,
        raw.cpu_pct,
        raw.ram_used_bytes,
        raw.ram_total_bytes,
        raw.gpu,
        &raw.samples,
        resolve_icon,
    );
    state.disks = get_disks_headroom_cached();
    state
}

pub fn get_telemetry_cached(cache: &Mutex<IconCache>) -> TelemetryState {
    collect_telemetry_with_icon_resolver(|exe| extract_icon_for_path_cached(exe, cache))
}

pub fn get_telemetry() -> TelemetryState {
    collect_telemetry_with_icon_resolver(extract_icon_for_path)
}

/// Backward-compatible alias for legacy telemetry callers.
pub fn sample_telemetry() -> TelemetrySnapshot {
    get_telemetry()
}

/// Terminates ALL PIDs belonging to a multi-process app group and propagates OS permission errors.
pub fn kill_process_group(pids: &[u32]) -> Result<(), String> {
    let res = terminate_process_pids(pids);
    if res.is_ok() {
        invalidate_telemetry_cache();
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1_073_741_824;

    fn sample(
        pid: u32,
        raw_name: &str,
        exe_path: Option<&str>,
        mem_gib: f64,
        cpu_pct: f32,
    ) -> RawProcessSample {
        RawProcessSample {
            pid,
            parent_pid: None,
            raw_name: raw_name.to_string(),
            exe_path: exe_path.map(str::to_string),
            mem_bytes: (mem_gib * GIB as f64) as u64,
            cpu_pct_normalized: cpu_pct,
            disk_read_bytes_per_sec: 0,
            disk_write_bytes_per_sec: 0,
            start_time_secs: 0,
        }
    }

    #[test]
    fn aggregates_multi_pid_groups_and_ranks_gpu_vram_separately_from_ram() {
        let samples = vec![
            // Excluded OS/TestBar processes
            sample(4, "System", None, 2.0, 1.0),
            sample(900, "testbar.exe", Some(r"C:\Apps\testbar.exe"), 0.5, 0.5),
            sample(901, "dwm.exe", Some(r"C:\Windows\System32\dwm.exe"), 1.0, 2.0),
            // Chrome with 3 PIDs -> 6.0 GiB total RAM, 0.4 GiB GPU VRAM on PID 102
            sample(101, "chrome.exe", Some(r"C:\Program Files\Google\Chrome\chrome.exe"), 1.2, 4.0),
            sample(102, "chrome.exe", Some(r"C:\Program Files\Google\Chrome\chrome.exe"), 3.3, 6.0),
            sample(103, "chrome.exe", Some(r"C:\Program Files\Google\Chrome\chrome.exe"), 1.5, 2.0),
            // Blender with 1 PID -> 2.0 GiB RAM, 8.5 GiB GPU VRAM (graphics + compute merged)
            sample(201, "blender.exe", Some(r"C:\Program Files\Blender\blender.exe"), 2.0, 18.0),
            // VS Code with 2 PIDs -> 4.0 GiB RAM, active GPU context (WDDM NVML_VALUE_NOT_AVAILABLE -> 0 VRAM)
            sample(301, "Code.exe", Some(r"C:\Apps\VS Code\Code.exe"), 2.5, 5.0),
            sample(302, "Code.exe", Some(r"C:\Apps\VS Code\Code.exe"), 1.5, 1.0),
            // Pure RAM app (Obsidian) -> 3.0 GiB RAM, no GPU
            sample(401, "Obsidian.exe", Some(r"C:\Apps\Obsidian\Obsidian.exe"), 3.0, 1.0),
        ];

        let gpu_map = merge_nvml_process_lists(
            &[
                (102, (0.4 * GIB as f64) as u64),
                (201, (2.5 * GIB as f64) as u64),
                (301, NVML_VALUE_NOT_AVAILABLE_U64),
            ],
            &[(201, (6.0 * GIB as f64) as u64)],
        );

        assert_eq!(gpu_map.get(&301).unwrap().vram_bytes, 0);
        assert!(gpu_map.get(&301).unwrap().active_context);
        assert_eq!(
            round_gb_1(gpu_map.get(&201).unwrap().vram_bytes),
            8.5
        );

        let (top_ram, gpu_procs) =
            aggregate_process_groups(&samples, &gpu_map, 5, |exe| Some(format!("icon:{exe}")));

        // Work RAM order: Chrome (6.0) > VS Code (4.0) > Obsidian (3.0) > blender (2.0)
        let ram_names: Vec<&str> = top_ram.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(ram_names, vec!["Chrome", "VS Code", "Obsidian", "blender"]);

        // Chrome aggregates all 3 PIDs and chooses largest-mem PID 102 as primary
        assert_eq!(top_ram[0].pid, 102);
        assert_eq!(top_ram[0].pids, vec![101, 102, 103]);
        assert_eq!(top_ram[0].mem_gb, 6.0);
        assert_eq!(top_ram[0].vram_gb, 0.4);
        assert!(top_ram[0].uses_gpu);
        assert_eq!(top_ram[0].cpu_pct, 12);

        // Studio GPU/RAM order: blender (8.5 VRAM) > Chrome (0.4 VRAM) > VS Code (active GPU ctx) > Obsidian (RAM fallback)
        let gpu_names: Vec<&str> = gpu_procs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(gpu_names, vec!["blender", "Chrome", "VS Code", "Obsidian"]);
        assert_eq!(gpu_procs[0].vram_gb, 8.5);
        assert_eq!(gpu_procs[0].mem_gb, 2.0);
        assert!(gpu_procs[0].uses_gpu);
        assert!(gpu_procs[2].uses_gpu);
        assert_eq!(gpu_procs[2].vram_gb, 0.0);
        assert!(!gpu_procs[3].uses_gpu);
    }

    #[test]
    fn nvml_absent_fallback_preserves_cpu_ram_and_populates_gpu_processes_gracefully() {
        let samples = vec![
            sample(501, "zen.exe", Some(r"C:\Program Files\Zen\zen.exe"), 3.2, 8.0),
            sample(502, "zen.exe", Some(r"C:\Program Files\Zen\zen.exe"), 1.3, 4.0),
            sample(601, "Telegram.exe", Some(r"C:\Apps\Telegram.exe"), 0.8, 1.0),
        ];

        let state = build_telemetry_state(
            "Ryzen 9".to_string(),
            34,
            24 * GIB,
            64 * GIB,
            None, // NVML unavailable
            &samples,
            |_| None,
        );

        assert!(!state.gpu_available);
        assert_eq!(state.gpu_name, "GPU");
        assert_eq!(state.gpu_pct, 0);
        assert_eq!(state.gpu_temp_c, 0);
        assert_eq!(state.vram_used_gb, 0.0);
        assert_eq!(state.vram_total_gb, 0.0);
        assert_eq!(state.ram_used_gb, 24.0);
        assert_eq!(state.ram_total_gb, 64.0);
        assert_eq!(state.ram_pct, 38);

        assert_eq!(state.top_processes.len(), 2);
        assert_eq!(state.top_processes[0].name, "Zen Browser");
        assert_eq!(state.top_processes[0].pids, vec![501, 502]);
        assert_eq!(state.top_processes[0].mem_gb, 4.5);
        assert_eq!(state.top_processes[0].vram_gb, 0.0);
        assert!(!state.top_processes[0].uses_gpu);

        // Studio gpu_processes still degrades gracefully to RAM-ranked processes
        assert_eq!(state.gpu_processes.len(), 2);
        assert_eq!(state.gpu_processes[0].name, "Zen Browser");
    }

    #[test]
    fn disk_headroom_builder_sorts_c_first_deduplicates_and_skips_zero_volumes() {
        let raw = vec![
            RawDiskSample {
                mount: r"E:\".into(),
                name: "Games".into(),
                total_bytes: 1000 * GIB,
                available_bytes: 250 * GIB,
            },
            RawDiskSample {
                mount: r"C:\".into(),
                name: "Windows".into(),
                total_bytes: 500 * GIB,
                available_bytes: 100 * GIB,
            },
            RawDiskSample {
                mount: r"c:/".into(), // duplicate of C: must be skipped
                name: "Duplicate".into(),
                total_bytes: 500 * GIB,
                available_bytes: 50 * GIB,
            },
            RawDiskSample {
                mount: r"D:\".into(),
                name: "".into(),
                total_bytes: 200 * GIB,
                available_bytes: 150 * GIB,
            },
            RawDiskSample {
                mount: r"Z:\".into(),
                name: "Empty Optical".into(),
                total_bytes: 0,
                available_bytes: 0,
            },
        ];

        let disks = build_disk_headroom_list(&raw);
        assert_eq!(disks.len(), 3);
        assert_eq!(disks[0].mount, "C:");
        assert_eq!(disks[0].name, "Windows");
        assert_eq!(disks[0].used_gb, 400.0);
        assert_eq!(disks[0].free_gb, 100.0);
        assert_eq!(disks[0].total_gb, 500.0);
        assert_eq!(disks[0].used_pct, 80);

        assert_eq!(disks[1].mount, "D:");
        assert_eq!(disks[1].name, "D:");
        assert_eq!(disks[1].used_pct, 25);

        assert_eq!(disks[2].mount, "E:");
        assert_eq!(disks[2].used_pct, 75);
    }

    #[test]
    fn nvml_return_code_classifier_detects_tdr_reset_and_partial_degradation() {
        assert_eq!(
            classify_nvml_query_codes(NVML_SUCCESS, NVML_SUCCESS, NVML_SUCCESS),
            NvmlQueryHealth::Healthy
        );
        assert_eq!(
            classify_nvml_query_codes(NVML_SUCCESS, 3, NVML_SUCCESS),
            NvmlQueryHealth::PartialDegraded
        );
        assert_eq!(
            classify_nvml_query_codes(NVML_ERROR_GPU_IS_LOST, NVML_SUCCESS, NVML_SUCCESS),
            NvmlQueryHealth::LostNeedsReset
        );
        assert_eq!(
            classify_nvml_query_codes(NVML_SUCCESS, NVML_ERROR_RESET_REQUIRED, NVML_SUCCESS),
            NvmlQueryHealth::LostNeedsReset
        );
        assert_eq!(
            classify_nvml_query_codes(NVML_SUCCESS, NVML_SUCCESS, NVML_ERROR_UNINITIALIZED),
            NvmlQueryHealth::LostNeedsReset
        );
        assert_eq!(
            classify_nvml_query_codes(99, 99, 99),
            NvmlQueryHealth::LostNeedsReset
        );
    }

    #[test]
    fn telemetry_snapshot_with_icons_populates_icon_key_hwnd_disks_and_omits_inline_base64() {
        let samples = vec![
            sample(101, "chrome.exe", Some(r"C:\Apps\Chrome\chrome.exe"), 1.0, 2.0),
            sample(102, "chrome.exe", Some(r"C:\Apps\Chrome\chrome.exe"), 3.0, 4.0),
            sample(201, "Code.exe", Some(r"C:\Apps\VS Code\Code.exe"), 2.0, 5.0),
        ];

        // Notice Chrome's primary PID is 102 (highest RAM), while its visible window belongs to PID 101!
        let mut pid_to_hwnd = HashMap::new();
        pid_to_hwnd.insert(101, 0x1234_isize);
        pid_to_hwnd.insert(201, 0x5678_isize);

        let disks = vec![DiskHeadroomInfo {
            mount: "C:".into(),
            name: "OS".into(),
            used_gb: 200.0,
            total_gb: 500.0,
            free_gb: 300.0,
            used_pct: 40,
            kind: "NVMe".into(),
            read_bytes_per_sec: 0,
            write_bytes_per_sec: 0,
            active_pct: 0.0,
            temp_c: None,
            physical_drive_index: None,
        }];

        let (snap, sources) = build_telemetry_snapshot_with_icons(
            "Ryzen 9".into(),
            22,
            16 * GIB,
            64 * GIB,
            None,
            &samples,
            disks,
            &pid_to_hwnd,
            |exe| Some(icon_cache::path_icon_key(exe)),
        );

        assert_eq!(snap.disks.len(), 1);
        assert_eq!(snap.disks[0].mount, "C:");
        assert_eq!(snap.top_processes.len(), 2);
        assert_eq!(snap.top_processes[0].name, "Chrome");
        assert_eq!(snap.top_processes[0].pid, 102);
        assert_eq!(snap.top_processes[0].hwnd, Some(0x1234));
        assert!(snap.top_processes[0].icon_data.is_none());
        assert_eq!(
            snap.top_processes[0].icon_key.as_deref(),
            Some(icon_cache::path_icon_key(r"C:\Apps\Chrome\chrome.exe").as_str())
        );

        assert_eq!(snap.top_processes[1].name, "VS Code");
        assert_eq!(snap.top_processes[1].hwnd, Some(0x5678));
        assert!(snap.top_processes[1].icon_data.is_none());

        // Deduplicated across top_processes and gpu_processes: exactly 2 unique icon_sources
        assert_eq!(sources.len(), 2);
    }

    static TELEMETRY_CACHE_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn telemetry_excludes_testbar_variants_and_coalesces_burst_samples() {
        let _guard = TELEMETRY_CACHE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        assert!(is_excluded_telemetry_process("testbar.exe"));
        assert!(is_excluded_telemetry_process("TestBar-v2.exe"));
        assert!(is_excluded_telemetry_process("testbar_dev.exe"));
        assert!(is_excluded_telemetry_process("prismbar.exe"));
        assert!(is_excluded_telemetry_process("PrismBar.exe"));
        assert!(!is_excluded_telemetry_process("chrome.exe"));

        invalidate_telemetry_cache();
        let cache = Mutex::new(IconCache::new(64));
        let (first, _) = sample_telemetry_with_icons_mutex(&cache, &HashMap::new());
        let t0 = Instant::now();
        let (second, _) = sample_telemetry_with_icons_mutex(&cache, &HashMap::new());
        let elapsed = t0.elapsed();
        assert_eq!(first.cpu_pct, second.cpu_pct);
        assert_eq!(first.ram_pct, second.ram_pct);
        assert!(
            elapsed < Duration::from_millis(250),
            "2nd telemetry sample inside 2s cooldown should hit cache immediately, took {:?}",
            elapsed
        );
        invalidate_telemetry_cache();
    }

    #[test]
    fn collector_service_shares_single_cache_and_reports_honest_none_for_missing_sensors() {
        let _guard = TELEMETRY_CACHE_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        CollectorService::invalidate();
        let cache = Mutex::new(IconCache::new(64));
        let (unified, _) = CollectorService::sample_unified(
            &cache,
            &HashMap::new(),
            Duration::from_millis(900),
            None,
        );
        assert!(unified.ram_total_gb > 0.0);
        assert!(unified.cpu_cores >= 1);
        assert!(unified.cpu_temp_c.is_none());
        assert!(unified.nvme_temp_c.is_none());
        assert!(unified.total_process_count > 0);
        assert!(matches!(
            unified.network.kind.as_str(),
            "ethernet" | "wifi" | "offline"
        ));

        let t0 = Instant::now();
        let (legacy, _) = CollectorService::sample_legacy_telemetry(&cache, &HashMap::new());
        assert!(
            t0.elapsed() < Duration::from_millis(250),
            "legacy telemetry should reuse CollectorService cache without re-polling OS"
        );
        assert_eq!(legacy.cpu_pct, unified.cpu_pct);
        assert_eq!(legacy.ram_pct, unified.ram_pct);
        CollectorService::invalidate();
    }

    #[test]
    fn critical_os_process_ports_pdh_and_tree_descendants_work_accurately() {
        // Critical OS classification
        for critical in [
            "System",
            "csrss.exe",
            "LSASS.EXE",
            "wininit.exe",
            "smss.exe",
            "services.exe",
            "winlogon.exe",
            "dwm.exe",
        ] {
            assert!(is_critical_os_process(critical), "{critical} must be critical");
        }
        assert!(!is_critical_os_process("chrome.exe"));
        assert!(!is_critical_os_process("pwsh.exe"));
        assert!(!is_critical_os_process("notepad.exe"));

        // Network-byte-order IP Helper port decoding (e.g. 3000 = 0x0BB8 -> LE bytes [0x0B, 0xB8] = 0xB80B)
        assert_eq!(decode_iphelper_port(0xB80B), 3000);
        assert_eq!(decode_iphelper_port(0xBB01), 443);
        assert_eq!(decode_iphelper_port(0x5000), 80);
        assert_eq!(tcp_state_label(2), Some("LISTEN"));
        assert_eq!(tcp_state_label(5), Some("ESTABLISHED"));

        // PDH GPU instance name parsing
        assert_eq!(
            parse_pdh_gpu_instance_pid("pid_14820_luid_0x00000000_0x00010b4c_phys_0_eng_0_engtype_3D"),
            Some(14820)
        );
        assert_eq!(parse_pdh_gpu_instance_pid("pid_0_luid_0x0"), None);
        assert_eq!(parse_pdh_gpu_instance_pid("_Total"), None);

        // Process tree descendant ordering (leaf-first, cycle-safe)
        let edges = vec![(10, 1), (20, 10), (21, 10), (30, 20), (10, 30)];
        let tree = collect_descendants_from_edges(10, &edges);
        assert_eq!(tree.len(), 4);
        assert_eq!(*tree.last().unwrap(), 10, "root PID must be terminated last");
        assert!(tree.contains(&30) && tree.contains(&20) && tree.contains(&21));

        // LISTEN port retention across >24 ephemeral ESTABLISHED ports
        let mut port_map: HashMap<u32, Vec<ProcessPortInfo>> = HashMap::new();
        for p in 50_000u16..50_040u16 {
            push_port_dedup(&mut port_map, 9001, "TCP", p, Some("ESTABLISHED"));
        }
        push_port_dedup(&mut port_map, 9001, "TCP", 3000, Some("LISTEN"));
        finalize_process_ports(&mut port_map);
        let retained = port_map.get(&9001).expect("ports for pid 9001");
        assert_eq!(retained.len(), MAX_PORTS_PER_PID);
        assert_eq!(retained[0].local_port, 3000);
        assert_eq!(retained[0].state.as_deref(), Some("LISTEN"));
    }

    #[test]
    fn kernel_info_processes_snapshot_and_self_protection_guards_hold() {
        let my_pid = current_process_pid();
        let kernel = query_system_process_kernel_info();
        let mine = kernel
            .get(&my_pid)
            .expect("current test process must exist in SystemProcessInformation");
        assert!(mine.threads >= 1);
        assert!(mine.handles >= 1);
        assert!(!mine.suspended);

        // Local actions must reject own PID / helper PID / watchdog PID / System PID 4
        for protected in [0u32, 4, my_pid, 77777, 88888] {
            let res = kill_process_pid_local(protected, my_pid, 77777, 88888);
            assert!(!res.ok);
            assert_eq!(res.error_code, Some(ProcessActionErrorCode::SelfProtected));
            let susp = suspend_resume_local(protected, true, my_pid, 77777, 88888);
            assert_eq!(susp.error_code, Some(ProcessActionErrorCode::SelfProtected));
            let prio = set_priority_local(
                protected,
                SafeProcessPriority::Normal,
                my_pid,
                77777,
                88888,
            );
            assert_eq!(prio.error_code, Some(ProcessActionErrorCode::SelfProtected));
        }

        // Snapshot respects ETW None -> honest None and ETW Some -> populated B/s
        let samples = vec![
            sample(1001, "chrome.exe", Some(r"C:\Apps\Chrome\chrome.exe"), 0.5, 4.2),
            sample(1002, "dwm.exe", Some(r"C:\Windows\System32\dwm.exe"), 0.1, 0.5),
        ];
        let empty_kernel = HashMap::new();
        let empty_windows = HashMap::new();
        let empty_ports = HashMap::new();
        let empty_pdh = HashMap::new();
        let (snap_no_etw, sources) =
            build_task_manager_processes_snapshot(ProcessesSnapshotAssemblyInput {
                timestamp_ms: 12345,
                samples: &samples,
                kernel_info: &empty_kernel,
                window_meta: &empty_windows,
                ports_by_pid: &empty_ports,
                nvml_gpu: None,
                pdh_gpu: &empty_pdh,
                etw_net_rates: None,
                own_pid: my_pid,
                helper_pid: 0,
                watchdog_pid: 0,
            });
        assert!(!snap_no_etw.etw_net_available);
        assert_eq!(snap_no_etw.total_count, 2);
        assert_eq!(sources.len(), 2);
        assert!(snap_no_etw.processes.iter().all(|p| p.net_bytes_per_sec.is_none()));
        assert!(snap_no_etw.processes.iter().any(|p| p.raw_name == "dwm.exe" && p.is_critical));

        let mut etw_map = HashMap::new();
        etw_map.insert(1001u32, 512_000u64);
        let (snap_etw, _) =
            build_task_manager_processes_snapshot(ProcessesSnapshotAssemblyInput {
                timestamp_ms: 12346,
                samples: &samples,
                kernel_info: &empty_kernel,
                window_meta: &empty_windows,
                ports_by_pid: &empty_ports,
                nvml_gpu: None,
                pdh_gpu: &empty_pdh,
                etw_net_rates: Some(&etw_map),
                own_pid: my_pid,
                helper_pid: 0,
                watchdog_pid: 0,
            });
        assert!(snap_etw.etw_net_available);
        assert_eq!(snap_etw.processes[0].net_bytes_per_sec, Some(512_000));
        assert_eq!(snap_etw.processes[1].net_bytes_per_sec, Some(0));
    }

    #[test]
    fn multi_gpu_dgpu_first_ordering_history_ring_disks_and_top3_grouping_work() {
        // 1. Multi-GPU dGPU-first ordering (iGPU listed first in DXGI, RTX 4080 dGPU listed second)
        let dxgi = vec![
            DxgiAdapterInfo {
                name: "AMD Radeon(TM) Graphics".into(),
                vendor_id: 0x1002,
                dedicated_vram_bytes: 512 * 1024 * 1024,
                shared_vram_bytes: 32 * GIB,
                luid_high: 0,
                luid_low: 0x1001,
                is_software: false,
            },
            DxgiAdapterInfo {
                name: "NVIDIA GeForce RTX 4080".into(),
                vendor_id: 0x10DE,
                dedicated_vram_bytes: 16 * GIB,
                shared_vram_bytes: 32 * GIB,
                luid_high: 0,
                luid_low: 0x2002,
                is_software: false,
            },
            DxgiAdapterInfo {
                name: "Microsoft Basic Render Driver".into(),
                vendor_id: 0x1414,
                dedicated_vram_bytes: 0,
                shared_vram_bytes: 0,
                luid_high: 0,
                luid_low: 0x9999,
                is_software: true,
            },
        ];
        let nvml = vec![NvmlDeviceMetrics {
            index: 0,
            name: "RTX 4080".into(),
            raw_name: "NVIDIA GeForce RTX 4080".into(),
            gpu_pct: 34,
            temp_c: Some(58),
            vram_used_gb: 5.2,
            vram_total_gb: 16.0,
            vram_pct: 33,
            power_w: Some(142.5),
            clock_mhz: Some(2520),
            encode_pct: Some(12),
            decode_pct: Some(4),
        }];
        let mut pdh_luid = HashMap::new();
        pdh_luid.insert(
            (0, 0x1001),
            PdhGpuAdapterSample {
                util_3d_pct: 6.0,
                util_max_pct: 6.0,
                encode_pct: 0.0,
                decode_pct: 2.0,
                dedicated_vram_used_bytes: 128 * 1024 * 1024,
                shared_vram_used_bytes: 256 * 1024 * 1024,
            },
        );

        let merged = merge_and_sort_gpu_adapters(&dxgi, &nvml, &pdh_luid);
        assert_eq!(merged.len(), 2, "software render driver must be excluded");
        assert!(merged[0].is_discrete, "dGPU must sort before iGPU");
        assert_eq!(merged[0].name, "RTX 4080");
        assert_eq!(merged[0].temp_c, Some(58));
        assert_eq!(merged[0].power_w, Some(142.5));
        assert_eq!(merged[0].clock_mhz, Some(2520));
        assert!(!merged[1].is_discrete);
        assert_eq!(merged[1].utilization_pct, 6);
        assert_eq!(merged[1].decode_pct, Some(2));

        // 2. PDH LUID & PhysicalDisk parsing + NVMe temp enrichment
        assert_eq!(
            parse_pdh_gpu_instance_luid("pid_14820_luid_0x00000000_0x00010b4c_phys_0_eng_0_engtype_3D"),
            Some((0, 0x0001_0B4C))
        );
        assert_eq!(
            parse_pdh_physical_disk_instance("0 C:"),
            Some((0, vec!["C:".to_string()]))
        );
        assert_eq!(
            parse_pdh_physical_disk_instance("1 D: E:"),
            Some((1, vec!["D:".to_string(), "E:".to_string()]))
        );
        assert_eq!(parse_pdh_physical_disk_instance("_Total"), None);

        let mut disks = vec![DiskHeadroomInfo {
            mount: "C:".into(),
            name: "OS".into(),
            used_gb: 200.0,
            total_gb: 1000.0,
            free_gb: 800.0,
            used_pct: 20,
            kind: "SSD".into(),
            read_bytes_per_sec: 0,
            write_bytes_per_sec: 0,
            active_pct: 0.0,
            temp_c: None,
            physical_drive_index: None,
        }];
        enrich_disks_with_io_and_temps(
            &mut disks,
            &[PdhPhysicalDiskSample {
                drive_index: 0,
                mounts: vec!["C:".into()],
                read_bytes_per_sec: 45_000_000,
                write_bytes_per_sec: 12_000_000,
                active_pct: 18.5,
            }],
            &[crate::sensors::NvmeDriveTemp {
                drive_index: 0,
                model: "Samsung 990 PRO NVMe".into(),
                temp_c: 42,
            }],
        );
        assert_eq!(disks[0].physical_drive_index, Some(0));
        assert_eq!(disks[0].temp_c, Some(42));
        assert_eq!(disks[0].kind, "NVMe");
        assert_eq!(disks[0].active_pct, 18.5);

        // 3. Top-3 grouping sums GUI apps (Chrome) while keeping CLI interpreters (node.exe) separate
        let samples = vec![
            sample(101, "chrome.exe", Some(r"C:\Apps\chrome.exe"), 1.0, 5.0),
            sample(102, "chrome.exe", Some(r"C:\Apps\chrome.exe"), 2.0, 7.5),
            sample(201, "node.exe", Some(r"C:\Tools\node.exe"), 0.4, 9.0),
            sample(202, "node.exe", Some(r"C:\Tools\node.exe"), 0.5, 3.0),
        ];
        let mut pdh_pid = HashMap::new();
        pdh_pid.insert(
            102,
            PdhGpuProcessSample {
                gpu_pct: 14.2,
                dedicated_vram_bytes: 512 * 1024 * 1024,
            },
        );
        let (top_cpu, top_ram, top_gpu) =
            build_top3_subsystem_consumers(&samples, &HashMap::new(), &pdh_pid, &HashMap::new());
        assert_eq!(top_cpu[0].name, "Chrome");
        assert_eq!(top_cpu[0].pids, vec![101, 102]);
        assert_eq!(top_cpu[0].cpu_pct_exact, 12.5);
        // node.exe stays ungrouped individual rows (9.0% and 3.0%)
        assert_eq!(top_cpu[1].pid, 201);
        assert_eq!(top_cpu[1].pids, vec![201]);
        assert_eq!(top_ram[0].name, "Chrome");
        assert_eq!(top_ram[0].mem_gb, 3.0);
        assert_eq!(top_gpu.len(), 1);
        assert_eq!(top_gpu[0].name, "Chrome");
        assert_eq!(top_gpu[0].gpu_pct, 14.2);

        // 4. 60-sample TelemetryHistoryRing keeps newest 60 samples cleanly
        let mut ring = TelemetryHistoryRing::new(60);
        let empty_hwnds = HashMap::new();
        let (base_snap, _) = build_unified_telemetry_snapshot(
            UnifiedTelemetryAssemblyInput {
                timestamp_ms: 1,
                cpu_name: "Ryzen 9".into(),
                cpu_pct: 10,
                cpu_freq_ghz: Some(4.5),
                cpu_cores: 16,
                cpu_temp_c: None,
                ram_used_bytes: 8 * GIB,
                ram_total_bytes: 32 * GIB,
                gpu: None,
                samples: &[],
                disks: vec![],
                disk_read_bytes_per_sec: 0,
                disk_write_bytes_per_sec: 0,
                nvme_temp_c: None,
                network: crate::network_monitor::NetworkSnapshot {
                    online: true,
                    kind: "ethernet".into(),
                    adapter_name: "Ethernet".into(),
                    local_ip: "127.0.0.1".into(),
                    rx_bytes_per_sec: 0,
                    tx_bytes_per_sec: 0,
                    ping_ms: None,
                    ping_host: "1.1.1.1".into(),
                    link_speed_bps: Some(1_000_000_000),
                    session_rx_bytes: 0,
                    session_tx_bytes: 0,
                    session_started_at_ms: 1,
                },
                uptime_secs: 100,
                total_process_count: 10,
                pid_to_hwnd: &empty_hwnds,
            },
            |_| None,
        );
        for i in 1..=75u64 {
            let mut s = base_snap.clone();
            s.timestamp_ms = i;
            ring.push(s);
        }
        let hist = ring.snapshot_vec();
        assert_eq!(hist.len(), 60);
        assert_eq!(hist.first().unwrap().timestamp_ms, 16);
        assert_eq!(hist.last().unwrap().timestamp_ms, 75);
    }

    #[test]
    fn idle_zero_io_multi_nvme_disks_retain_drive_index_temp_and_nvme_kind() {
        // Non-negative PDH filter preserves idle 0.0 disk samples while > 0.0 policy excludes 0.0 GPU noise
        assert!(should_keep_pdh_double_value(0.0, true));
        assert!(!should_keep_pdh_double_value(0.0, false));
        assert!(!should_keep_pdh_double_value(-1.0, true));
        assert!(!should_keep_pdh_double_value(f64::NAN, true));

        let mut disks = vec![
            DiskHeadroomInfo {
                mount: "C:".to_string(),
                name: "System".to_string(),
                used_gb: 300.0,
                total_gb: 950.0,
                free_gb: 650.0,
                used_pct: 32,
                kind: "SSD".to_string(),
                read_bytes_per_sec: 0,
                write_bytes_per_sec: 0,
                active_pct: 0.0,
                temp_c: None,
                physical_drive_index: None,
            },
            DiskHeadroomInfo {
                mount: "D:".to_string(),
                name: "Projects".to_string(),
                used_gb: 500.0,
                total_gb: 1860.0,
                free_gb: 1360.0,
                used_pct: 27,
                kind: "SSD".to_string(),
                read_bytes_per_sec: 0,
                write_bytes_per_sec: 0,
                active_pct: 0.0,
                temp_c: None,
                physical_drive_index: None,
            },
        ];

        // Idle tick: both physical disks have 0 read, 0 write, 0% active
        let pdh_idle = vec![
            PdhPhysicalDiskSample {
                drive_index: 0,
                mounts: vec!["C:".to_string()],
                read_bytes_per_sec: 0,
                write_bytes_per_sec: 0,
                active_pct: 0.0,
            },
            PdhPhysicalDiskSample {
                drive_index: 1,
                mounts: vec!["D:".to_string()],
                read_bytes_per_sec: 0,
                write_bytes_per_sec: 0,
                active_pct: 0.0,
            },
        ];
        let nvme_temps = vec![
            crate::sensors::NvmeDriveTemp {
                drive_index: 0,
                model: "Samsung 990 PRO NVMe".to_string(),
                temp_c: 41,
            },
            crate::sensors::NvmeDriveTemp {
                drive_index: 1,
                model: "WD Black SN850X".to_string(),
                temp_c: 38,
            },
        ];

        enrich_disks_with_io_and_temps(&mut disks, &pdh_idle, &nvme_temps);
        assert_eq!(disks[0].physical_drive_index, Some(0));
        assert_eq!(disks[0].temp_c, Some(41));
        assert_eq!(disks[0].kind, "NVMe");
        assert_eq!(disks[0].read_bytes_per_sec, 0);
        assert_eq!(disks[1].physical_drive_index, Some(1));
        assert_eq!(disks[1].temp_c, Some(38));
        assert_eq!(disks[1].kind, "NVMe");
        assert_eq!(disks[1].write_bytes_per_sec, 0);
    }
}
