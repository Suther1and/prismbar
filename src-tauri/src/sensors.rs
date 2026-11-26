//! Anti-cheat-safe 3-tier Sensor Layer (`FR-20`, `AD-14`).
//!
//! Strictly ZERO `WinRing0` / `WinRing0x64.sys` binaries, drivers, or loaders anywhere.
//! - Tier 1 (`tier1` — Штатные): NVML GPU (handled in `telemetry.rs`), Helper NVMe IOCTL temps,
//!   and validated non-dummy WMI/ACPI thermal zones (`root\WMI` `MSAcpi_ThermalZoneTemperature`)
//!   with static-stub / flatline rejection.
//! - Tier 2 (`tier2` — Расширенные, default): Read-only auto-bridge to running HWiNFO64/32
//!   (`Global\HWiNFO_SENS_SM2`) or LibreHardwareMonitor (`root\LibreHardwareMonitor` WMI)
//!   for CPU package/core temps and Fan RPMs without installing any driver.
//! - Tier 3 (`tier3` — Полные, explicit opt-in): Medium-IL WinHTTP HTTPS download of pinned
//!   official `PawnIO` v2.2.0 and signed `PawnIO.Modules` v0.2.12 to temp, verified inside
//!   Elevated Helper's admin-ACL `%ProgramData%\PrismBar\staging\` by compiled-in SHA-256
//!   digests + `WinVerifyTrust` Authenticode signature before installation/module loading.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::{c_void, CString};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::{BSTR, PCSTR, PCWSTR, VARIANT};
use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, HMODULE, WAIT_OBJECT_0};
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE,
    RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, VirtualQuery, FILE_MAP_READ,
    MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS,
};
use windows::Win32::System::Threading::{
    OpenMutexW, ReleaseMutex, WaitForSingleObject, SYNCHRONIZATION_ACCESS_RIGHTS,
};
use windows::Win32::System::Wmi::{
    IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

use crate::win_shell::wide;

// ======================= PINNED TIER-3 OFFICIAL RELEASE CONSTANTS (`AD-14`) =======================

pub const PAWNIO_VERSION: &str = "2.2.0";
pub const PAWNIO_SETUP_FILENAME: &str = "PawnIO_setup.exe";
pub const PAWNIO_SETUP_URL: &str =
    "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe";
pub const PAWNIO_SETUP_SHA256: &str =
    "1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032";

pub const PAWNIO_MODULES_VERSION: &str = "0.2.12";
pub const PAWNIO_MODULES_FILENAME: &str = "release_0_2_12.zip";
pub const PAWNIO_MODULES_URL: &str =
    "https://github.com/namazso/PawnIO.Modules/releases/download/0.2.12/release_0_2_12.zip";
pub const PAWNIO_MODULES_SHA256: &str =
    "09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d";

pub const PAWNIO_MODULE_INTEL_MSR: &str = "IntelMSR.bin";
pub const PAWNIO_MODULE_AMD_FAM17: &str = "AMDFamily17.bin";

pub const IOCTL_PIO_LOAD_BINARY: u32 = 0xA1B2_2084;
pub const IOCTL_PIO_EXECUTE_FN: u32 = 0xA1B2_2104;
pub const PAWNIO_FN_NAME_LEN: usize = 32;

const MAX_TIER3_DOWNLOAD_BYTES: usize = 32 * 1024 * 1024;
const HWINFO_SM2_NAME: &str = r"Global\HWiNFO_SENS_SM2";
const HWINFO_SM2_MUTEX_NAME: &str = r"Global\HWiNFO_SM2_MUTEX";
const HWINFO_SM2_SIGNATURE: u32 = u32::from_le_bytes(*b"HWiS");
const HWINFO_SM2_HEADER_SIZE: usize = 44;
const HWINFO_SM2_SENSOR_MIN_SIZE: usize = 264;
const HWINFO_SM2_READING_MIN_SIZE: usize = 312;
const HWINFO_SM2_MAX_SENSORS: u32 = 2048;
const HWINFO_SM2_MAX_READINGS: u32 = 16_384;
const HWINFO_SM2_STALENESS_SECS: i64 = 15;

const HWINFO_SENSOR_TYPE_TEMP: u32 = 1;
const HWINFO_SENSOR_TYPE_FAN: u32 = 3;

const ACPI_MIN_VALID_TEMP_C: f32 = 5.0;
const ACPI_MAX_VALID_TEMP_C: f32 = 115.0;
const ACPI_FLATLINE_THRESHOLD: u32 = 8;

const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;

// ======================= PUBLIC SENSOR LAYER DATA MODEL =======================

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum SensorTierMode {
    Tier1,
    #[default]
    Tier2,
    Tier3,
}

impl SensorTierMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tier1" | "1" | "standard" => Self::Tier1,
            "tier3" | "3" | "full" | "pawnio" => Self::Tier3,
            _ => Self::Tier2,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tier1 => "tier1",
            Self::Tier2 => "tier2",
            Self::Tier3 => "tier3",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FanSensorReading {
    pub name: String,
    pub rpm: u32,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NvmeDriveTemp {
    pub drive_index: u32,
    pub model: String,
    pub temp_c: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Tier3SensorStatusInfo {
    pub installed: bool,
    pub active: bool,
    pub reboot_required: bool,
    pub module_loaded: Option<String>,
    pub detail: String,
}

impl Default for Tier3SensorStatusInfo {
    fn default() -> Self {
        Self {
            installed: false,
            active: false,
            reboot_required: false,
            module_loaded: None,
            detail: "Уровень 3 не установлен (античит-совместимый режим)".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SensorLayerSnapshot {
    pub requested_tier: String,
    pub active_tier: String,
    pub cpu_temp_c: Option<f32>,
    pub cpu_temp_source: String,
    pub cpu_core_temps_c: Vec<f32>,
    pub fans: Vec<FanSensorReading>,
    pub nvme_temps: Vec<NvmeDriveTemp>,
    pub tier2_bridge: Option<String>,
    pub tier3_status: Tier3SensorStatusInfo,
    pub anti_cheat_warning: bool,
}

impl Default for SensorLayerSnapshot {
    fn default() -> Self {
        Self {
            requested_tier: SensorTierMode::Tier2.as_str().to_string(),
            active_tier: SensorTierMode::Tier1.as_str().to_string(),
            cpu_temp_c: None,
            cpu_temp_source: "unavailable".to_string(),
            cpu_core_temps_c: Vec::new(),
            fans: Vec::new(),
            nvme_temps: Vec::new(),
            tier2_bridge: None,
            tier3_status: Tier3SensorStatusInfo::default(),
            anti_cheat_warning: false,
        }
    }
}

// ======================= CRYPTO / SHA-256 VERIFICATION =======================

pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

pub fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<String, String> {
    let mut file = fs::File::open(path)
        .map_err(|e| format!("Не удалось открыть файл '{}': {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Ошибка чтения '{}': {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut actual = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut actual, "{b:02x}");
    }
    if !actual.eq_ignore_ascii_case(expected_hex.trim()) {
        return Err(format!(
            "Контрольная сумма SHA-256 не совпала для '{}' (ожидалось {}, получено {})",
            path.file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string()),
            expected_hex.trim(),
            actual
        ));
    }
    Ok(actual)
}

// ======================= PAWNIO IOCTL PROTOCOL & THERMAL DECODERS =======================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuVendorFamily {
    Intel,
    AmdFamily17To1A { family: u32 },
    Unsupported,
}

pub fn classify_cpu_vendor_family(vendor: &str, raw_eax_leaf1: u32) -> CpuVendorFamily {
    match vendor {
        "GenuineIntel" => CpuVendorFamily::Intel,
        "AuthenticAMD" => {
            let base_family = (raw_eax_leaf1 >> 8) & 0x0F;
            let ext_family = (raw_eax_leaf1 >> 20) & 0xFF;
            let family = if base_family == 0x0F {
                base_family + ext_family
            } else {
                base_family
            };
            if (0x17..=0x1A).contains(&family) {
                CpuVendorFamily::AmdFamily17To1A { family }
            } else {
                CpuVendorFamily::Unsupported
            }
        }
        _ => CpuVendorFamily::Unsupported,
    }
}

#[cfg(target_arch = "x86_64")]
pub fn detect_cpu_vendor_family() -> CpuVendorFamily {
    let leaf0 = core::arch::x86_64::__cpuid(0);
    let mut vendor_bytes = [0u8; 12];
    vendor_bytes[0..4].copy_from_slice(&leaf0.ebx.to_le_bytes());
    vendor_bytes[4..8].copy_from_slice(&leaf0.edx.to_le_bytes());
    vendor_bytes[8..12].copy_from_slice(&leaf0.ecx.to_le_bytes());
    let vendor = std::str::from_utf8(&vendor_bytes).unwrap_or("");
    let leaf1 = core::arch::x86_64::__cpuid(1);
    classify_cpu_vendor_family(vendor, leaf1.eax)
}

#[cfg(not(target_arch = "x86_64"))]
pub fn detect_cpu_vendor_family() -> CpuVendorFamily {
    CpuVendorFamily::Unsupported
}

/// Builds the binary input payload for `IOCTL_PIO_EXECUTE_FN` (`0xA1B22104`):
/// 32-byte NUL-padded ASCII function name followed by little-endian `u64` arguments.
pub fn build_pawnio_execute_input(fn_name: &str, args: &[u64]) -> Result<Vec<u8>, String> {
    let bytes = fn_name.as_bytes();
    if bytes.is_empty() || bytes.len() >= PAWNIO_FN_NAME_LEN || !bytes.is_ascii() {
        return Err(format!("invalid PawnIO function name '{fn_name}'"));
    }
    let mut buf = Vec::with_capacity(PAWNIO_FN_NAME_LEN + args.len() * 8);
    buf.extend_from_slice(bytes);
    buf.resize(PAWNIO_FN_NAME_LEN, 0u8);
    for &arg in args {
        buf.extend_from_slice(&arg.to_le_bytes());
    }
    Ok(buf)
}

/// Decodes Intel `MSR_TEMPERATURE_TARGET` (`0x1A2`) TjMax (`bits 23:16`).
pub fn decode_intel_tjmax(msr_1a2: u64) -> u8 {
    let raw = ((msr_1a2 >> 16) & 0xFF) as u8;
    if (60..=125).contains(&raw) {
        raw
    } else {
        100
    }
}

/// Decodes Intel `IA32_PACKAGE_THERM_STATUS` (`0x1B1`) or `IA32_THERM_STATUS` (`0x19C`):
/// bit 31 = reading valid, bits 22:16 = digital readout delta below TjMax.
pub fn decode_intel_pkg_temp(tjmax_c: u8, therm_status_msr: u64) -> Option<f32> {
    let valid = ((therm_status_msr >> 31) & 1) != 0;
    if !valid {
        return None;
    }
    let delta = ((therm_status_msr >> 16) & 0x7F) as i32;
    let temp = (tjmax_c as i32 - delta) as f32;
    if (ACPI_MIN_VALID_TEMP_C..=ACPI_MAX_VALID_TEMP_C).contains(&temp) {
        Some(temp)
    } else {
        None
    }
}

/// Decodes AMD Family 17h–1Ah `THM_TCON_CUR_TMP` SMN register (`0x00059800`):
/// `tctl = ((val >> 21) & 0x7FF) * 0.125 - (bit19 ? 49.0 : 0.0)`.
pub fn decode_amd_smn_tctl(smn_59800: u32) -> Option<f32> {
    let raw_ticks = (smn_59800 >> 21) & 0x7FF;
    let range_adjust = if (smn_59800 & (1 << 19)) != 0 {
        49.0f32
    } else {
        0.0f32
    };
    let tctl = (raw_ticks as f32) * 0.125 - range_adjust;
    let rounded = (tctl * 10.0).round() / 10.0;
    if (ACPI_MIN_VALID_TEMP_C..=ACPI_MAX_VALID_TEMP_C).contains(&rounded) {
        Some(rounded)
    } else {
        None
    }
}

// ======================= TIER 1: VALIDATED NON-DUMMY ACPI THERMAL ZONES =======================

pub fn acpi_deci_kelvin_to_celsius(raw_dk: u32) -> f32 {
    ((raw_dk as f64 / 10.0 - 273.15) * 10.0).round() as f32 / 10.0
}

pub fn is_known_acpi_dummy_celsius(temp_c: f32) -> bool {
    if !temp_c.is_finite() || temp_c <= ACPI_MIN_VALID_TEMP_C || temp_c >= ACPI_MAX_VALID_TEMP_C {
        return true;
    }
    // Reject notorious Windows OEM static stub values around 27.8–27.9 °C (3010 dK = 27.85 °C)
    (27.7..=28.0).contains(&temp_c)
}

#[derive(Debug, Default)]
struct AcpiZoneTracker {
    last_raw_dk: u32,
    same_streak: u32,
    flagged_flatline: bool,
}

/// Tracks ACPI thermal zone samples across ticks to reject out-of-range readings,
/// common `27.8–27.9 °C` OEM static stubs, and frozen flatline zones.
#[derive(Debug, Default)]
pub struct AcpiThermalValidator {
    zones: HashMap<String, AcpiZoneTracker>,
}

impl AcpiThermalValidator {
    pub fn evaluate_zones(&mut self, samples: &[(String, u32)]) -> Option<f32> {
        let mut best: Option<f32> = None;

        for (zone_name, raw_dk) in samples {
            let temp_c = acpi_deci_kelvin_to_celsius(*raw_dk);
            if is_known_acpi_dummy_celsius(temp_c) {
                continue;
            }
            let tracker = self.zones.entry(zone_name.clone()).or_default();
            if tracker.last_raw_dk == *raw_dk {
                tracker.same_streak = tracker.same_streak.saturating_add(1);
                if tracker.same_streak >= ACPI_FLATLINE_THRESHOLD {
                    tracker.flagged_flatline = true;
                }
            } else {
                tracker.last_raw_dk = *raw_dk;
                tracker.same_streak = 1;
                tracker.flagged_flatline = false;
            }
            if tracker.flagged_flatline {
                continue;
            }
            best = Some(best.map_or(temp_c, |prev| prev.max(temp_c)));
        }

        best
    }
}

static ACPI_VALIDATOR: OnceLock<Mutex<AcpiThermalValidator>> = OnceLock::new();

fn connect_wmi_namespace(namespace: &str) -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let ns_bstr = BSTR::from(namespace);
        let services = locator
            .ConnectServer(
                &ns_bstr,
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            )
            .ok()?;
        let _ = CoSetProxyBlanket(
            &services,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        );
        Some(services)
    }
}

fn variant_to_u32(v: &VARIANT) -> Option<u32> {
    if let Ok(val) = u32::try_from(v) {
        return Some(val);
    }
    if let Ok(val) = i32::try_from(v) {
        return (val >= 0).then_some(val as u32);
    }
    if let Ok(s) = BSTR::try_from(v) {
        return s.to_string().trim().parse::<u32>().ok();
    }
    None
}

fn variant_to_f32(v: &VARIANT) -> Option<f32> {
    if let Ok(val) = f64::try_from(v) {
        return val.is_finite().then_some(val as f32);
    }
    if let Ok(val) = i32::try_from(v) {
        return Some(val as f32);
    }
    if let Ok(val) = u32::try_from(v) {
        return Some(val as f32);
    }
    if let Ok(s) = BSTR::try_from(v) {
        return s.to_string().trim().parse::<f32>().ok().filter(|x| x.is_finite());
    }
    // Handles VT_R4 (WMI REAL32) and other numeric VARIANTs via Display formatting
    v.to_string().trim().parse::<f32>().ok().filter(|x| x.is_finite())
}

fn variant_to_string(v: &VARIANT) -> Option<String> {
    BSTR::try_from(v)
        .ok()
        .map(|s| s.to_string().trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Queries `root\WMI` `MSAcpi_ThermalZoneTemperature` via RAII `ComGuard::init_mta()` (`AD-5`),
/// filtering out static dummy thermal stubs.
pub fn probe_acpi_cpu_temp() -> Option<f32> {
    let raw_samples = {
        let com = crate::windows_tracker::ComGuard::init_mta();
        if !com.is_usable() {
            return None;
        }
        let mut samples: Vec<(String, u32)> = Vec::new();
        // Scope all WMI COM interfaces strictly inside this block so they Release()
        // before `com` drops and calls `CoUninitialize()` (`AD-5`).
        {
            let services = connect_wmi_namespace(r"root\WMI")?;
            unsafe {
                let Ok(enumerator) = services.ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from(
                        "SELECT InstanceName, CurrentTemperature FROM MSAcpi_ThermalZoneTemperature",
                    ),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                ) else {
                    return None;
                };
                let mut idx = 0u32;
                loop {
                    let mut objects = [None; 1];
                    let mut returned = 0u32;
                    let hr = enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned);
                    if hr.is_err() || returned == 0 {
                        break;
                    }
                    if let Some(obj) = objects[0].take() {
                        let mut temp_var = VARIANT::default();
                        let prop_temp = wide("CurrentTemperature");
                        if obj
                            .Get(PCWSTR(prop_temp.as_ptr()), 0, &mut temp_var, None, None)
                            .is_ok()
                        {
                            if let Some(dk) = variant_to_u32(&temp_var) {
                                let mut name_var = VARIANT::default();
                                let prop_name = wide("InstanceName");
                                let zone_name = if obj
                                    .Get(PCWSTR(prop_name.as_ptr()), 0, &mut name_var, None, None)
                                    .is_ok()
                                {
                                    variant_to_string(&name_var)
                                        .unwrap_or_else(|| format!("zone-{idx}"))
                                } else {
                                    format!("zone-{idx}")
                                };
                                samples.push((zone_name, dk));
                            }
                        }
                    }
                    idx = idx.saturating_add(1);
                    if idx >= 16 {
                        break;
                    }
                }
            }
        }
        drop(com);
        samples
    };

    if raw_samples.is_empty() {
        return None;
    }
    let validator = ACPI_VALIDATOR.get_or_init(|| Mutex::new(AcpiThermalValidator::default()));
    let mut guard = validator.lock().unwrap_or_else(|e| e.into_inner());
    guard.evaluate_zones(&raw_samples)
}

// ======================= TIER 2: READ-ONLY HWINFO SM2 & LHM WMI BRIDGES =======================

#[derive(Debug, Clone, PartialEq)]
pub struct Tier2BridgeReading {
    pub bridge_name: String,
    pub cpu_temp_c: Option<f32>,
    pub cpu_core_temps_c: Vec<f32>,
    pub fans: Vec<FanSensorReading>,
}

fn read_le_u32(buf: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn read_le_i64(buf: &[u8], offset: usize) -> Option<i64> {
    let bytes: [u8; 8] = buf.get(offset..offset + 8)?.try_into().ok()?;
    Some(i64::from_le_bytes(bytes))
}

fn read_le_f64(buf: &[u8], offset: usize) -> Option<f64> {
    let bytes: [u8; 8] = buf.get(offset..offset + 8)?.try_into().ok()?;
    Some(f64::from_le_bytes(bytes))
}

fn read_cstr_lossy(buf: &[u8], offset: usize, max_len: usize) -> String {
    let Some(slice) = buf.get(offset..offset + max_len) else {
        return String::new();
    };
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}

fn cpu_package_label_priority(sensor_name: &str, label: &str) -> u8 {
    let s_low = sensor_name.to_ascii_lowercase();
    let l_low = label.to_ascii_lowercase();
    let is_cpu_sensor = s_low.contains("cpu")
        || s_low.contains("ryzen")
        || s_low.contains("intel")
        || s_low.contains("core")
        || l_low.contains("tctl")
        || l_low.contains("tdie")
        || l_low.contains("cpu package");
    if !is_cpu_sensor || s_low.contains("gpu") || l_low.contains("gpu") || l_low.contains("nvme") {
        return 0;
    }
    if l_low.contains("tctl/tdie") || l_low == "cpu package" || l_low.contains("cpu package") {
        return 100;
    }
    if l_low.contains("cpu (tctl") || l_low.contains("tctl") || l_low.contains("tdie") {
        return 95;
    }
    if l_low.contains("cpu die") || l_low.contains("core max") || l_low.contains("core average") {
        return 85;
    }
    if l_low == "cpu" || l_low.starts_with("cpu ") && !l_low.contains("fan") {
        return 70;
    }
    if l_low.starts_with("core #") || l_low.starts_with("core ") {
        return 40;
    }
    0
}

fn is_cpu_core_temp_label(sensor_name: &str, label: &str) -> bool {
    let s_low = sensor_name.to_ascii_lowercase();
    let l_low = label.to_ascii_lowercase();
    if s_low.contains("gpu") || l_low.contains("gpu") || l_low.contains("max") || l_low.contains("average") {
        return false;
    }
    let cpu_ctx = s_low.contains("cpu") || s_low.contains("ryzen") || s_low.contains("intel");
    cpu_ctx
        && (l_low.starts_with("core #")
            || l_low.starts_with("core ")
            || l_low.starts_with("cpu core #")
            || l_low.starts_with("p-core")
            || l_low.starts_with("e-core")
            || l_low.starts_with("ccd"))
}

/// Pure, bounds-checked parser for `Global\HWiNFO_SENS_SM2` shared memory buffers (`AD-14` §2).
/// Validates magic signature (`HWiS`), poll-time staleness (`<= 15s`), section bounds, and value sanity.
pub fn parse_hwinfo_sm2_buffer(buf: &[u8], now_unix_secs: i64) -> Option<Tier2BridgeReading> {
    if buf.len() < HWINFO_SM2_HEADER_SIZE {
        return None;
    }
    let sig = read_le_u32(buf, 0)?;
    if sig != HWINFO_SM2_SIGNATURE {
        return None;
    }
    let version = read_le_u32(buf, 4)?;
    if version == 0 || version > 8 {
        return None;
    }
    let poll_time = read_le_i64(buf, 12)?;
    if poll_time <= 0 || (now_unix_secs - poll_time).abs() > HWINFO_SM2_STALENESS_SECS {
        return None;
    }

    let sensor_off = read_le_u32(buf, 20)? as usize;
    let sensor_size = read_le_u32(buf, 24)? as usize;
    let sensor_count = read_le_u32(buf, 28)?;
    let reading_off = read_le_u32(buf, 32)? as usize;
    let reading_size = read_le_u32(buf, 36)? as usize;
    let reading_count = read_le_u32(buf, 40)?;

    if sensor_count > HWINFO_SM2_MAX_SENSORS || reading_count > HWINFO_SM2_MAX_READINGS {
        return None;
    }
    if sensor_count > 0 && sensor_size < HWINFO_SM2_SENSOR_MIN_SIZE {
        return None;
    }
    if reading_count > 0 && reading_size < HWINFO_SM2_READING_MIN_SIZE {
        return None;
    }

    let sensor_end = sensor_off.checked_add((sensor_count as usize).checked_mul(sensor_size)?)?;
    let reading_end = reading_off.checked_add((reading_count as usize).checked_mul(reading_size)?)?;
    if sensor_end > buf.len() || reading_end > buf.len() {
        return None;
    }

    let mut sensor_names: Vec<String> = Vec::with_capacity(sensor_count as usize);
    for i in 0..sensor_count as usize {
        let base = sensor_off + i * sensor_size;
        let user_name = read_cstr_lossy(buf, base + 136, 128);
        let orig_name = read_cstr_lossy(buf, base + 8, 128);
        sensor_names.push(if !user_name.is_empty() {
            user_name
        } else {
            orig_name
        });
    }

    let mut best_pkg: Option<(u8, f32)> = None;
    let mut core_temps: Vec<f32> = Vec::new();
    let mut fans: Vec<FanSensorReading> = Vec::new();

    for i in 0..reading_count as usize {
        let base = reading_off + i * reading_size;
        let reading_type = read_le_u32(buf, base)?;
        let sensor_idx = read_le_u32(buf, base + 4)? as usize;
        let label_orig = read_cstr_lossy(buf, base + 12, 128);
        let label_user = read_cstr_lossy(buf, base + 140, 128);
        let label = if !label_user.is_empty() {
            label_user
        } else {
            label_orig
        };
        let val = read_le_f64(buf, base + 284)?;
        if !val.is_finite() {
            continue;
        }
        let sensor_name = sensor_names
            .get(sensor_idx)
            .map(String::as_str)
            .unwrap_or("");

        if reading_type == HWINFO_SENSOR_TYPE_TEMP {
            let temp_c = ((val * 10.0).round() / 10.0) as f32;
            if !(ACPI_MIN_VALID_TEMP_C..=ACPI_MAX_VALID_TEMP_C).contains(&temp_c) {
                continue;
            }
            let prio = cpu_package_label_priority(sensor_name, &label);
            if prio > 0 {
                let take = match best_pkg {
                    None => true,
                    Some((prev_prio, _)) => prio > prev_prio,
                };
                if take {
                    best_pkg = Some((prio, temp_c));
                }
            }
            if is_cpu_core_temp_label(sensor_name, &label) && core_temps.len() < 64 {
                core_temps.push(temp_c);
            }
        } else if reading_type == HWINFO_SENSOR_TYPE_FAN {
            if val > 0.0 && val < 30_000.0 && fans.len() < 12 {
                let clean_name = if label.is_empty() {
                    format!("Вентилятор {}", fans.len() + 1)
                } else {
                    label
                };
                fans.push(FanSensorReading {
                    name: clean_name,
                    rpm: val.round() as u32,
                    source: "HWiNFO".to_string(),
                });
            }
        }
    }

    let cpu_temp_c = best_pkg.map(|(_, t)| t).or_else(|| {
        if core_temps.is_empty() {
            None
        } else {
            core_temps.iter().copied().reduce(f32::max)
        }
    });

    if cpu_temp_c.is_none() && fans.is_empty() {
        return None;
    }

    Some(Tier2BridgeReading {
        bridge_name: "HWiNFO".to_string(),
        cpu_temp_c,
        cpu_core_temps_c: core_temps,
        fans,
    })
}

/// Read-only probe of `Global\HWiNFO_SENS_SM2` shared memory (never installs or touches drivers).
pub fn probe_hwinfo_sm2() -> Option<Tier2BridgeReading> {
    let mapping_w = wide(HWINFO_SM2_NAME);
    unsafe {
        let mapping = OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR(mapping_w.as_ptr())).ok()?;
        if mapping.is_invalid() {
            return None;
        }
        struct HandleCloser(HANDLE);
        impl Drop for HandleCloser {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseHandle(self.0);
                }
            }
        }
        let _map_guard = HandleCloser(mapping);

        // Optional read lock against HWiNFO's SM2 mutex so we copy a consistent snapshot
        let mutex_w = wide(HWINFO_SM2_MUTEX_NAME);
        let mutex_guard = OpenMutexW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000), // SYNCHRONIZE
            false,
            PCWSTR(mutex_w.as_ptr()),
        )
        .ok()
        .and_then(|h| {
            if h.is_invalid() {
                None
            } else if WaitForSingleObject(h, 40) == WAIT_OBJECT_0 {
                Some(h)
            } else {
                let _ = CloseHandle(h);
                None
            }
        });

        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        let result = if !view.Value.is_null() {
            let mut mbi = MEMORY_BASIC_INFORMATION::default();
            let q = VirtualQuery(
                Some(view.Value),
                &mut mbi,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            );
            let mapped_len = if q != 0 {
                mbi.RegionSize.min(16 * 1024 * 1024)
            } else {
                0
            };
            let parsed = if mapped_len >= HWINFO_SM2_HEADER_SIZE {
                let slice = std::slice::from_raw_parts(view.Value as *const u8, mapped_len);
                let copy = slice.to_vec();
                let now_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                parse_hwinfo_sm2_buffer(&copy, now_secs)
            } else {
                None
            };
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: view.Value });
            parsed
        } else {
            None
        };

        if let Some(mh) = mutex_guard {
            let _ = ReleaseMutex(mh);
            let _ = CloseHandle(mh);
        }
        result
    }
}

#[derive(Debug, Clone)]
pub struct LhmSensorRow {
    pub name: String,
    pub sensor_type: String,
    pub identifier: String,
    pub value: f32,
}

/// Pure parser for LibreHardwareMonitor `root\LibreHardwareMonitor` `Sensor` rows.
pub fn parse_lhm_sensor_rows(rows: &[LhmSensorRow]) -> Option<Tier2BridgeReading> {
    let mut best_pkg: Option<(u8, f32)> = None;
    let mut core_temps: Vec<f32> = Vec::new();
    let mut fans: Vec<FanSensorReading> = Vec::new();

    for row in rows {
        if !row.value.is_finite() {
            continue;
        }
        let id_low = row.identifier.to_ascii_lowercase();
        let st_low = row.sensor_type.to_ascii_lowercase();
        let name_low = row.name.to_ascii_lowercase();

        if st_low == "temperature" {
            let temp_c = (row.value * 10.0).round() / 10.0;
            if !(ACPI_MIN_VALID_TEMP_C..=ACPI_MAX_VALID_TEMP_C).contains(&temp_c) {
                continue;
            }
            let is_cpu = id_low.contains("cpu") || name_low.contains("cpu") || name_low.contains("tctl");
            if is_cpu && !id_low.contains("gpu") && !name_low.contains("gpu") {
                let prio = if name_low.contains("tctl/tdie") || name_low.contains("package") {
                    100
                } else if name_low.contains("core max") || name_low.contains("core average") {
                    85
                } else if name_low.starts_with("cpu core") || name_low.starts_with("core #") {
                    40
                } else {
                    60
                };
                if best_pkg.is_none_or(|(p, _)| prio > p) {
                    best_pkg = Some((prio, temp_c));
                }
                if (name_low.starts_with("core #") || name_low.starts_with("cpu core #"))
                    && !name_low.contains("distance")
                    && core_temps.len() < 64
                {
                    core_temps.push(temp_c);
                }
            }
        } else if st_low == "fan" && row.value > 0.0 && row.value < 30_000.0 && fans.len() < 12 {
            let label = if row.name.trim().is_empty() {
                format!("Вентилятор {}", fans.len() + 1)
            } else {
                row.name.trim().to_string()
            };
            fans.push(FanSensorReading {
                name: label,
                rpm: row.value.round() as u32,
                source: "LibreHardwareMonitor".to_string(),
            });
        }
    }

    let cpu_temp_c = best_pkg.map(|(_, t)| t).or_else(|| {
        if core_temps.is_empty() {
            None
        } else {
            core_temps.iter().copied().reduce(f32::max)
        }
    });

    if cpu_temp_c.is_none() && fans.is_empty() {
        return None;
    }

    Some(Tier2BridgeReading {
        bridge_name: "LibreHardwareMonitor".to_string(),
        cpu_temp_c,
        cpu_core_temps_c: core_temps,
        fans,
    })
}

/// Read-only probe of `root\LibreHardwareMonitor` WMI namespace via RAII `ComGuard::init_mta()`.
pub fn probe_lhm_wmi() -> Option<Tier2BridgeReading> {
    let rows = {
        let com = crate::windows_tracker::ComGuard::init_mta();
        if !com.is_usable() {
            return None;
        }
        let mut collected: Vec<LhmSensorRow> = Vec::new();
        // Scope all WMI COM interfaces strictly inside this block so they Release()
        // before `com` drops and calls `CoUninitialize()` (`AD-5`).
        {
            let services = connect_wmi_namespace(r"root\LibreHardwareMonitor")?;
            unsafe {
                let Ok(enumerator) = services.ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from(
                        "SELECT Name, SensorType, Identifier, Value FROM Sensor WHERE SensorType = 'Temperature' OR SensorType = 'Fan'",
                    ),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                ) else {
                    return None;
                };
                let p_name = wide("Name");
                let p_type = wide("SensorType");
                let p_id = wide("Identifier");
                let p_val = wide("Value");
                let mut count = 0usize;
                loop {
                    let mut objects = [None; 1];
                    let mut returned = 0u32;
                    let hr = enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned);
                    if hr.is_err() || returned == 0 {
                        break;
                    }
                    if let Some(obj) = objects[0].take() {
                        let mut v_name = VARIANT::default();
                        let mut v_type = VARIANT::default();
                        let mut v_id = VARIANT::default();
                        let mut v_val = VARIANT::default();
                        let ok_type = obj
                            .Get(PCWSTR(p_type.as_ptr()), 0, &mut v_type, None, None)
                            .is_ok();
                        let ok_val = obj
                            .Get(PCWSTR(p_val.as_ptr()), 0, &mut v_val, None, None)
                            .is_ok();
                        if ok_type && ok_val {
                            if let (Some(sensor_type), Some(value)) =
                                (variant_to_string(&v_type), variant_to_f32(&v_val))
                            {
                                let _ = obj.Get(PCWSTR(p_name.as_ptr()), 0, &mut v_name, None, None);
                                let _ = obj.Get(PCWSTR(p_id.as_ptr()), 0, &mut v_id, None, None);
                                collected.push(LhmSensorRow {
                                    name: variant_to_string(&v_name).unwrap_or_default(),
                                    sensor_type,
                                    identifier: variant_to_string(&v_id).unwrap_or_default(),
                                    value,
                                });
                            }
                        }
                    }
                    count += 1;
                    if count >= 512 {
                        break;
                    }
                }
            }
        }
        drop(com);
        collected
    };
    parse_lhm_sensor_rows(&rows)
}

/// Probes Tier 2 read-only bridges (`HWiNFO` shared memory first, then `LibreHardwareMonitor` WMI).
pub fn probe_tier2_bridges() -> Option<Tier2BridgeReading> {
    probe_hwinfo_sm2().or_else(probe_lhm_wmi)
}

/// Pure assembler merging Tier 1 (NVMe + ACPI), Tier 2 (HWiNFO/LHM), and Tier 3 (PawnIO) readings
/// according to the user's requested `SensorTierMode`. Strictly returns honest `None` when absent.
pub fn assemble_sensor_layer_snapshot(
    requested_tier: SensorTierMode,
    acpi_cpu_temp: Option<f32>,
    nvme_temps: Vec<NvmeDriveTemp>,
    tier2: Option<Tier2BridgeReading>,
    tier3_cpu_temp: Option<(f32, String)>,
    tier3_status: Tier3SensorStatusInfo,
) -> SensorLayerSnapshot {
    let mut active_tier = SensorTierMode::Tier1;
    let mut cpu_temp_c: Option<f32> = None;
    let mut cpu_temp_source = "unavailable".to_string();
    let mut cpu_core_temps_c: Vec<f32> = Vec::new();
    let mut fans: Vec<FanSensorReading> = Vec::new();
    let mut tier2_bridge: Option<String> = None;

    if let Some(t2) = &tier2 {
        tier2_bridge = Some(t2.bridge_name.clone());
    }

    // Tier 3 (opt-in PawnIO) takes priority for CPU temp when requested & active
    if requested_tier == SensorTierMode::Tier3 {
        if let Some((temp, src)) = tier3_cpu_temp {
            if (ACPI_MIN_VALID_TEMP_C..=ACPI_MAX_VALID_TEMP_C).contains(&temp) {
                cpu_temp_c = Some((temp * 10.0).round() / 10.0);
                cpu_temp_source = src;
                active_tier = SensorTierMode::Tier3;
            }
        }
        // Still enrich fans / core temps from Tier 2 bridge if running alongside Tier 3
        if let Some(t2) = tier2 {
            fans = t2.fans;
            cpu_core_temps_c = t2.cpu_core_temps_c;
            if cpu_temp_c.is_none() {
                if let Some(t) = t2.cpu_temp_c {
                    cpu_temp_c = Some(t);
                    cpu_temp_source = t2.bridge_name;
                    active_tier = SensorTierMode::Tier2;
                }
            }
        }
    } else if requested_tier == SensorTierMode::Tier2 {
        if let Some(t2) = tier2 {
            fans = t2.fans;
            cpu_core_temps_c = t2.cpu_core_temps_c;
            if let Some(t) = t2.cpu_temp_c {
                cpu_temp_c = Some(t);
                cpu_temp_source = t2.bridge_name;
                active_tier = SensorTierMode::Tier2;
            } else if !fans.is_empty() {
                active_tier = SensorTierMode::Tier2;
            }
        }
    }

    // Fallback to validated non-dummy Tier 1 ACPI if still no CPU temp
    if cpu_temp_c.is_none() {
        if let Some(acpi) = acpi_cpu_temp {
            if !is_known_acpi_dummy_celsius(acpi) {
                cpu_temp_c = Some(acpi);
                cpu_temp_source = "ACPI".to_string();
            }
        }
    }

    let anti_cheat_warning =
        active_tier == SensorTierMode::Tier3 || tier3_status.active || tier3_status.installed;

    SensorLayerSnapshot {
        requested_tier: requested_tier.as_str().to_string(),
        active_tier: active_tier.as_str().to_string(),
        cpu_temp_c,
        cpu_temp_source,
        cpu_core_temps_c,
        fans,
        nvme_temps,
        tier2_bridge,
        tier3_status,
        anti_cheat_warning,
    }
}

// ======================= MEDIUM-IL WINHTTP HTTPS DOWNLOADER FOR TIER 3 =======================

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
const WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP: u32 = 1;
const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;

type HINTERNET = *mut c_void;
type FnWinHttpOpen = unsafe extern "system" fn(
    *const u16,
    u32,
    *const u16,
    *const u16,
    u32,
) -> HINTERNET;
type FnWinHttpSetTimeouts =
    unsafe extern "system" fn(HINTERNET, i32, i32, i32, i32) -> i32;
type FnWinHttpSetOption =
    unsafe extern "system" fn(HINTERNET, u32, *const c_void, u32) -> i32;
type FnWinHttpConnect =
    unsafe extern "system" fn(HINTERNET, *const u16, u16, u32) -> HINTERNET;
type FnWinHttpOpenRequest = unsafe extern "system" fn(
    HINTERNET,
    *const u16,
    *const u16,
    *const u16,
    *const u16,
    *const *const u16,
    u32,
) -> HINTERNET;
type FnWinHttpSendRequest = unsafe extern "system" fn(
    HINTERNET,
    *const u16,
    u32,
    *const c_void,
    u32,
    u32,
    usize,
) -> i32;
type FnWinHttpReceiveResponse = unsafe extern "system" fn(HINTERNET, *mut c_void) -> i32;
type FnWinHttpQueryHeaders = unsafe extern "system" fn(
    HINTERNET,
    u32,
    *const u16,
    *mut c_void,
    *mut u32,
    *mut u32,
) -> i32;
type FnWinHttpQueryDataAvailable = unsafe extern "system" fn(HINTERNET, *mut u32) -> i32;
type FnWinHttpReadData =
    unsafe extern "system" fn(HINTERNET, *mut c_void, u32, *mut u32) -> i32;
type FnWinHttpCloseHandle = unsafe extern "system" fn(HINTERNET) -> i32;

struct WinHttpDownloadApi {
    _hmod: HMODULE,
    open: FnWinHttpOpen,
    set_timeouts: FnWinHttpSetTimeouts,
    set_option: Option<FnWinHttpSetOption>,
    connect: FnWinHttpConnect,
    open_request: FnWinHttpOpenRequest,
    send_request: FnWinHttpSendRequest,
    receive_response: FnWinHttpReceiveResponse,
    query_headers: FnWinHttpQueryHeaders,
    query_data_available: FnWinHttpQueryDataAvailable,
    read_data: FnWinHttpReadData,
    close_handle: FnWinHttpCloseHandle,
}

unsafe impl Send for WinHttpDownloadApi {}
unsafe impl Sync for WinHttpDownloadApi {}

static WINHTTP_DL_API: OnceLock<Result<WinHttpDownloadApi, String>> = OnceLock::new();

struct WinHttpGuard {
    handle: HINTERNET,
    close_fn: FnWinHttpCloseHandle,
}

impl WinHttpGuard {
    fn new(handle: HINTERNET, close_fn: FnWinHttpCloseHandle) -> Option<Self> {
        if handle.is_null() {
            None
        } else {
            Some(Self { handle, close_fn })
        }
    }
}

impl Drop for WinHttpGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                let _ = (self.close_fn)(self.handle);
            }
        }
    }
}

fn load_winhttp_dl() -> Result<&'static WinHttpDownloadApi, String> {
    let res = WINHTTP_DL_API.get_or_init(|| unsafe {
        let dll = wide("winhttp.dll");
        let hmod = LoadLibraryW(PCWSTR(dll.as_ptr()))
            .map_err(|e| format!("LoadLibraryW(winhttp.dll) failed: {e}"))?;
        if hmod.is_invalid() {
            return Err("LoadLibraryW(winhttp.dll) returned invalid HMODULE".to_string());
        }
        let get_fn = |name: &str| -> Result<*const (), String> {
            let cs = CString::new(name).map_err(|_| format!("invalid symbol {name}"))?;
            GetProcAddress(hmod, PCSTR(cs.as_ptr() as *const u8))
                .map(|p| p as *const ())
                .ok_or_else(|| format!("GetProcAddress({name}) missing in winhttp.dll"))
        };
        Ok(WinHttpDownloadApi {
            _hmod: hmod,
            open: std::mem::transmute(get_fn("WinHttpOpen")?),
            set_timeouts: std::mem::transmute(get_fn("WinHttpSetTimeouts")?),
            set_option: get_fn("WinHttpSetOption")
                .ok()
                .map(|p| std::mem::transmute(p)),
            connect: std::mem::transmute(get_fn("WinHttpConnect")?),
            open_request: std::mem::transmute(get_fn("WinHttpOpenRequest")?),
            send_request: std::mem::transmute(get_fn("WinHttpSendRequest")?),
            receive_response: std::mem::transmute(get_fn("WinHttpReceiveResponse")?),
            query_headers: std::mem::transmute(get_fn("WinHttpQueryHeaders")?),
            query_data_available: std::mem::transmute(get_fn("WinHttpQueryDataAvailable")?),
            read_data: std::mem::transmute(get_fn("WinHttpReadData")?),
            close_handle: std::mem::transmute(get_fn("WinHttpCloseHandle")?),
        })
    });
    res.as_ref().map_err(Clone::clone)
}

fn parse_https_url(url: &str) -> Result<(&str, u16, &str), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("Ожидался HTTPS URL, получено: {url}"))?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(format!("Отсутствует хост в URL: {url}"));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
            let parsed = p
                .parse::<u16>()
                .map_err(|_| format!("Некорректный порт в URL: {url}"))?;
            (h, parsed)
        }
        _ => (authority, INTERNET_DEFAULT_HTTPS_PORT),
    };
    Ok((host, port, path))
}

fn winhttp_download_bytes(url: &str) -> Result<Vec<u8>, String> {
    let api = load_winhttp_dl()?;
    let (host, port, path) = parse_https_url(url)?;

    let agent_w = wide("PrismBar/2.0");
    let session = unsafe {
        WinHttpGuard::new(
            (api.open)(
                agent_w.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            ),
            api.close_handle,
        )
    }
    .ok_or_else(|| {
        let code = unsafe { GetLastError().0 };
        format!("Не удалось открыть WinHTTP-сессию (код {code})")
    })?;

    unsafe {
        let _ = (api.set_timeouts)(session.handle, 10_000, 10_000, 15_000, 30_000);
        if let Some(set_opt) = api.set_option {
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
            let _ = set_opt(
                session.handle,
                WINHTTP_OPTION_REDIRECT_POLICY,
                &policy as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            );
        }
    }

    let host_w = wide(host);
    let connect = unsafe {
        WinHttpGuard::new(
            (api.connect)(session.handle, host_w.as_ptr(), port, 0),
            api.close_handle,
        )
    }
    .ok_or_else(|| "Не удалось подключиться к серверу загрузки PawnIO".to_string())?;

    let verb_w = wide("GET");
    let path_w = wide(path);
    let request = unsafe {
        WinHttpGuard::new(
            (api.open_request)(
                connect.handle,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ),
            api.close_handle,
        )
    }
    .ok_or_else(|| "Не удалось создать HTTPS-запрос загрузки PawnIO".to_string())?;

    unsafe {
        if (api.send_request)(
            request.handle,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            0,
            0,
        ) == 0
        {
            let code = GetLastError().0;
            return Err(format!(
                "Нет подключения к сети или серверу GitHub (WinHTTP {code})"
            ));
        }

        if (api.receive_response)(request.handle, std::ptr::null_mut()) == 0 {
            let code = GetLastError().0;
            return Err(format!("Ошибка получения ответа HTTPS (WinHTTP {code})"));
        }

        let mut status_code: u32 = 0;
        let mut status_size: u32 = size_of::<u32>() as u32;
        if (api.query_headers)(
            request.handle,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            &mut status_code as *mut u32 as *mut c_void,
            &mut status_size,
            std::ptr::null_mut(),
        ) != 0
            && !(200..300).contains(&status_code)
        {
            return Err(format!("Сервер вернул HTTP {status_code} при загрузке"));
        }

        let mut body = Vec::with_capacity(256 * 1024);
        loop {
            let mut avail: u32 = 0;
            if (api.query_data_available)(request.handle, &mut avail) == 0 {
                let code = GetLastError().0;
                return Err(format!("Ошибка чтения потока HTTPS (WinHTTP {code})"));
            }
            if avail == 0 {
                break;
            }
            let remaining = MAX_TIER3_DOWNLOAD_BYTES.saturating_sub(body.len());
            if remaining == 0 {
                return Err("Размер загружаемого пакета PawnIO превысил допустимый лимит".to_string());
            }
            let to_read = (avail as usize).min(remaining).min(64 * 1024);
            let old_len = body.len();
            body.resize(old_len + to_read, 0u8);
            let mut read_bytes: u32 = 0;
            if (api.read_data)(
                request.handle,
                body[old_len..].as_mut_ptr() as *mut c_void,
                to_read as u32,
                &mut read_bytes,
            ) == 0
            {
                let code = GetLastError().0;
                return Err(format!("Прервана загрузка пакета PawnIO (WinHTTP {code})"));
            }
            body.truncate(old_len + read_bytes as usize);
            if read_bytes == 0 {
                break;
            }
        }
        Ok(body)
    }
}

pub struct DownloadedTier3Artifacts {
    pub temp_dir: PathBuf,
    pub setup_path: PathBuf,
    pub modules_zip_path: PathBuf,
}

impl Drop for DownloadedTier3Artifacts {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.temp_dir);
    }
}

/// Medium-IL HTTPS downloader (`AD-14`) fetching pinned official `PawnIO_setup.exe` (v2.2.0)
/// and `release_0_2_12.zip` (v0.2.12) into a random temp folder and pre-verifying SHA-256
/// before handing paths to Elevated Helper (which re-copies into admin-ACL staging and
/// independently verifies SHA-256 + `WinVerifyTrust`).
pub fn download_tier3_artifacts_to_temp() -> Result<DownloadedTier3Artifacts, String> {
    let mut nonce_bytes = [0u8; 8];
    getrandom::fill(&mut nonce_bytes)
        .map_err(|e| format!("CSPRNG failed for staging nonce: {e}"))?;
    let mut nonce = String::with_capacity(16);
    for b in nonce_bytes {
        use std::fmt::Write;
        let _ = write!(&mut nonce, "{b:02x}");
    }

    let temp_dir = std::env::temp_dir().join(format!("prismbar-tier3-{nonce}"));
    fs::create_dir_all(&temp_dir)
        .map_err(|e| format!("Не удалось создать временную папку загрузки: {e}"))?;

    let setup_path = temp_dir.join(PAWNIO_SETUP_FILENAME);
    let modules_zip_path = temp_dir.join(PAWNIO_MODULES_FILENAME);

    let res: Result<(), String> = (|| {
        let setup_bytes = winhttp_download_bytes(PAWNIO_SETUP_URL)?;
        let setup_sha = compute_sha256_hex(&setup_bytes);
        if !setup_sha.eq_ignore_ascii_case(PAWNIO_SETUP_SHA256) {
            return Err(format!(
                "SHA-256 установщика PawnIO v{PAWNIO_VERSION} не совпал (загрузка прервана)"
            ));
        }
        fs::write(&setup_path, &setup_bytes)
            .map_err(|e| format!("Не удалось сохранить {PAWNIO_SETUP_FILENAME}: {e}"))?;

        let zip_bytes = winhttp_download_bytes(PAWNIO_MODULES_URL)?;
        let zip_sha = compute_sha256_hex(&zip_bytes);
        if !zip_sha.eq_ignore_ascii_case(PAWNIO_MODULES_SHA256) {
            return Err(format!(
                "SHA-256 архива PawnIO.Modules v{PAWNIO_MODULES_VERSION} не совпал (загрузка прервана)"
            ));
        }
        fs::write(&modules_zip_path, &zip_bytes)
            .map_err(|e| format!("Не удалось сохранить {PAWNIO_MODULES_FILENAME}: {e}"))?;

        Ok(())
    })();

    if let Err(err) = res {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(err);
    }

    Ok(DownloadedTier3Artifacts {
        temp_dir,
        setup_path,
        modules_zip_path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_fake_hwinfo_sm2(
        sig: u32,
        poll_time: i64,
        sensors: &[&str],
        readings: &[(u32, u32, &str, f64)],
    ) -> Vec<u8> {
        let sensor_off = HWINFO_SM2_HEADER_SIZE;
        let sensor_size = HWINFO_SM2_SENSOR_MIN_SIZE;
        let reading_off = sensor_off + sensors.len() * sensor_size;
        let reading_size = HWINFO_SM2_READING_MIN_SIZE;
        let total = reading_off + readings.len() * reading_size;

        let mut buf = vec![0u8; total];
        buf[0..4].copy_from_slice(&sig.to_le_bytes());
        buf[4..8].copy_from_slice(&1u32.to_le_bytes()); // dwVersion
        buf[8..12].copy_from_slice(&0u32.to_le_bytes()); // dwRevision
        buf[12..20].copy_from_slice(&poll_time.to_le_bytes());
        buf[20..24].copy_from_slice(&(sensor_off as u32).to_le_bytes());
        buf[24..28].copy_from_slice(&(sensor_size as u32).to_le_bytes());
        buf[28..32].copy_from_slice(&(sensors.len() as u32).to_le_bytes());
        buf[32..36].copy_from_slice(&(reading_off as u32).to_le_bytes());
        buf[36..40].copy_from_slice(&(reading_size as u32).to_le_bytes());
        buf[40..44].copy_from_slice(&(readings.len() as u32).to_le_bytes());

        for (i, name) in sensors.iter().enumerate() {
            let base = sensor_off + i * sensor_size;
            let bytes = name.as_bytes();
            let n = bytes.len().min(127);
            buf[base + 8..base + 8 + n].copy_from_slice(&bytes[..n]);
            buf[base + 136..base + 136 + n].copy_from_slice(&bytes[..n]);
        }

        for (i, &(rtype, sidx, label, val)) in readings.iter().enumerate() {
            let base = reading_off + i * reading_size;
            buf[base..base + 4].copy_from_slice(&rtype.to_le_bytes());
            buf[base + 4..base + 8].copy_from_slice(&sidx.to_le_bytes());
            let bytes = label.as_bytes();
            let n = bytes.len().min(127);
            buf[base + 12..base + 12 + n].copy_from_slice(&bytes[..n]);
            buf[base + 140..base + 140 + n].copy_from_slice(&bytes[..n]);
            buf[base + 284..base + 292].copy_from_slice(&val.to_le_bytes());
        }

        buf
    }

    #[test]
    fn hwinfo_sm2_parser_extracts_cpu_cores_and_fans_and_rejects_corrupt_or_stale() {
        let now = 1_760_000_000i64;
        let valid = build_fake_hwinfo_sm2(
            HWINFO_SM2_SIGNATURE,
            now - 2,
            &["CPU [#0]: AMD Ryzen 9 7950X", "ASUS ROG Motherboard"],
            &[
                (HWINFO_SENSOR_TYPE_TEMP, 0, "Core #0", 53.2),
                (HWINFO_SENSOR_TYPE_TEMP, 0, "Core #1", 55.6),
                (HWINFO_SENSOR_TYPE_TEMP, 0, "CPU (Tctl/Tdie)", 61.4),
                (HWINFO_SENSOR_TYPE_FAN, 1, "CPU Fan", 1240.0),
                (HWINFO_SENSOR_TYPE_FAN, 1, "Chassis 1", 890.0),
                (HWINFO_SENSOR_TYPE_FAN, 1, "Stopped Fan", 0.0),
            ],
        );

        let parsed = parse_hwinfo_sm2_buffer(&valid, now).expect("valid SM2 buffer");
        assert_eq!(parsed.bridge_name, "HWiNFO");
        assert_eq!(parsed.cpu_temp_c, Some(61.4));
        assert_eq!(parsed.cpu_core_temps_c, vec![53.2, 55.6]);
        assert_eq!(parsed.fans.len(), 2);
        assert_eq!(parsed.fans[0].name, "CPU Fan");
        assert_eq!(parsed.fans[0].rpm, 1240);

        // Bad magic signature must return None
        let bad_sig = build_fake_hwinfo_sm2(0xDEAD_BEEF, now, &["CPU"], &[(1, 0, "CPU Package", 50.0)]);
        assert!(parse_hwinfo_sm2_buffer(&bad_sig, now).is_none());

        // Stale poll_time (>15s old) must return None
        let stale = build_fake_hwinfo_sm2(
            HWINFO_SM2_SIGNATURE,
            now - 30,
            &["CPU"],
            &[(1, 0, "CPU Package", 50.0)],
        );
        assert!(parse_hwinfo_sm2_buffer(&stale, now).is_none());

        // Truncated buffer must fail bounds check safely without panicking
        assert!(parse_hwinfo_sm2_buffer(&valid[..60], now).is_none());
    }

    #[test]
    fn acpi_validator_rejects_out_of_range_27_8_dummy_and_flatline_stubs() {
        assert_eq!(acpi_deci_kelvin_to_celsius(3010), 27.9); // 301.0 - 273.15 = 27.85 -> 27.9
        assert!(is_known_acpi_dummy_celsius(27.85));
        assert!(is_known_acpi_dummy_celsius(27.9));
        assert!(is_known_acpi_dummy_celsius(2.0));
        assert!(is_known_acpi_dummy_celsius(120.0));
        assert!(!is_known_acpi_dummy_celsius(52.4));

        let mut val = AcpiThermalValidator::default();
        // Dummy 3010 dK (27.85°C) and out-of-range 0 dK are rejected immediately
        assert_eq!(
            val.evaluate_zones(&[("TZ00".into(), 3010), ("TZ01".into(), 0)]),
            None
        );

        // Frozen static zone (exact same reading >= 8 times) gets flagged as dummy flatline
        for i in 1..ACPI_FLATLINE_THRESHOLD {
            let res = val.evaluate_zones(&[("TZ_STATIC".into(), 3180)]); // 44.85°C
            assert!(res.is_some(), "tick {i} before flatline threshold");
        }
        assert_eq!(
            val.evaluate_zones(&[("TZ_STATIC".into(), 3180)]),
            None,
            "frozen static zone must be rejected at flatline threshold"
        );

        // Varying real temperature recovers cleanly
        assert_eq!(
            val.evaluate_zones(&[("TZ_STATIC".into(), 3210)]),
            Some(47.9)
        );
    }

    #[test]
    fn lhm_parser_extracts_package_cores_and_fans() {
        let rows = vec![
            LhmSensorRow {
                name: "CPU Package".into(),
                sensor_type: "Temperature".into(),
                identifier: "/intelcpu/0/temperature/4".into(),
                value: 57.6,
            },
            LhmSensorRow {
                name: "Core #1".into(),
                sensor_type: "Temperature".into(),
                identifier: "/intelcpu/0/temperature/0".into(),
                value: 54.2,
            },
            LhmSensorRow {
                name: "GPU Core".into(),
                sensor_type: "Temperature".into(),
                identifier: "/gpu-nvidia/0/temperature/0".into(),
                value: 63.0,
            },
            LhmSensorRow {
                name: "Fan #1".into(),
                sensor_type: "Fan".into(),
                identifier: "/lpc/nct6798d/fan/0".into(),
                value: 1120.4,
            },
        ];
        let parsed = parse_lhm_sensor_rows(&rows).expect("parsed LHM rows");
        assert_eq!(parsed.bridge_name, "LibreHardwareMonitor");
        assert_eq!(parsed.cpu_temp_c, Some(57.6));
        assert_eq!(parsed.cpu_core_temps_c, vec![54.2]);
        assert_eq!(parsed.fans.len(), 1);
        assert_eq!(parsed.fans[0].rpm, 1120);
    }

    #[test]
    fn pawnio_ioctl_encoder_and_intel_amd_thermal_decoders_are_exact() {
        let payload = build_pawnio_execute_input("ioctl_read_msr", &[0x1B1]).unwrap();
        assert_eq!(payload.len(), 40);
        assert_eq!(&payload[..14], b"ioctl_read_msr");
        assert!(payload[14..32].iter().all(|&b| b == 0));
        assert_eq!(u64::from_le_bytes(payload[32..40].try_into().unwrap()), 0x1B1);
        assert!(build_pawnio_execute_input("", &[]).is_err());

        // Intel: TjMax = 100°C (0x64 << 16), Package delta = 38°C (38 << 16) + valid bit 31 -> 62°C
        let tjmax = decode_intel_tjmax(100u64 << 16);
        assert_eq!(tjmax, 100);
        let therm_valid = (1u64 << 31) | (38u64 << 16);
        assert_eq!(decode_intel_pkg_temp(tjmax, therm_valid), Some(62.0));
        // Invalid bit 31 == 0 must return None
        assert_eq!(decode_intel_pkg_temp(tjmax, 38u64 << 16), None);

        // AMD Family 17h-1Ah: raw ticks = 520 -> 520 * 0.125 = 65.0°C (no bit19 offset)
        let smn_no_off = 520u32 << 21;
        assert_eq!(decode_amd_smn_tctl(smn_no_off), Some(65.0));
        // With bit19 set (-49°C offset): raw ticks = 880 -> 110.0 - 49.0 = 61.0°C
        let smn_with_off = (880u32 << 21) | (1u32 << 19);
        assert_eq!(decode_amd_smn_tctl(smn_with_off), Some(61.0));

        // CPUID vendor + family classifier
        assert_eq!(
            classify_cpu_vendor_family("GenuineIntel", 0x000B_0671),
            CpuVendorFamily::Intel
        );
        // Zen 4 Family 0x19: base=0xF, ext=0xA -> 0x19
        assert_eq!(
            classify_cpu_vendor_family("AuthenticAMD", (0x0Au32 << 20) | (0x0Fu32 << 8)),
            CpuVendorFamily::AmdFamily17To1A { family: 0x19 }
        );
    }

    #[test]
    fn sha256_verification_and_strict_zero_winring0_invariant() {
        // Standard FIPS 180-4 SHA-256 test vectors
        assert_eq!(
            compute_sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            compute_sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(PAWNIO_SETUP_SHA256.len(), 64);
        assert_eq!(PAWNIO_MODULES_SHA256.len(), 64);

        // Enforce strict zero WinRing0 anywhere in Cargo.toml or bundled assets (`AD-14` §2)
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let cargo_toml = fs::read_to_string(manifest_dir.join("Cargo.toml"))
            .expect("read Cargo.toml");
        assert!(
            !cargo_toml.to_ascii_lowercase().contains("winring0"),
            "Cargo.toml must never depend on WinRing0"
        );
        // Ensure zero .sys kernel drivers are bundled inside src-tauri
        let mut stack = vec![manifest_dir.join("src")];
        while let Some(dir) = stack.pop() {
            if let Ok(entries) = fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if let Some(ext) = p.extension() {
                        assert!(
                            !ext.eq_ignore_ascii_case("sys"),
                            "Kernel driver binary must never be bundled: {}",
                            p.display()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn verify_file_sha256_accepts_valid_and_rejects_tampered_or_missing_files() {
        let dir = std::env::temp_dir().join(format!(
            "prismbar_sha256_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");

        let file_path = dir.join("pawnio_setup_payload.bin");
        let payload = b"PrismBar-PawnIO-Release-Verification-Payload-v2.0";
        fs::write(&file_path, payload).expect("write test payload");

        let mut hasher = Sha256::new();
        hasher.update(payload);
        let mut expected_lower = String::with_capacity(64);
        for b in hasher.finalize() {
            use std::fmt::Write;
            let _ = write!(&mut expected_lower, "{b:02x}");
        }
        let expected_upper_padded = format!("  {}  ", expected_lower.to_ascii_uppercase());

        let verified = verify_file_sha256(&file_path, &expected_upper_padded)
            .expect("valid payload must pass SHA-256 verification");
        assert_eq!(verified, expected_lower);

        // Tamper 1 byte -> deterministic rejection mentioning mismatch
        let mut tampered = payload.to_vec();
        tampered[0] ^= 0xFF;
        fs::write(&file_path, &tampered).expect("write tampered payload");
        let mismatch_err = verify_file_sha256(&file_path, &expected_lower)
            .expect_err("tampered payload must fail SHA-256 verification");
        assert!(mismatch_err.contains("SHA-256 не совпала"));

        // Missing file -> readable open error
        let missing_err = verify_file_sha256(&dir.join("missing.bin"), &expected_lower)
            .expect_err("missing file must error");
        assert!(missing_err.contains("Не удалось открыть файл"));

        let _ = fs::remove_dir_all(&dir);
    }
}
