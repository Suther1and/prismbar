use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{BSTR, GUID, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{
    CloseHandle, GlobalFree, BOOL, ERROR_SUCCESS, E_UNEXPECTED, FILETIME, HANDLE, HGLOBAL, HWND,
    LPARAM, LRESULT, POINT, RECT, S_FALSE, S_OK, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, GetDIBits, GetMonitorInfoW, GetObjectW, MonitorFromPoint,
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CoTaskMemFree, CLSCTX_INPROC_SERVER, EOAC_NONE,
    RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Wmi::{
    IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElementArray, IUIAutomationInvokePattern,
    IUIAutomationLegacyIAccessiblePattern, TreeScope_Subtree, UIA_ButtonControlTypeId,
    UIA_ControlTypePropertyId, UIA_InvokePatternId, UIA_LegacyIAccessiblePatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, GetKeyboardLayoutList, SendInput, INPUT, INPUT_0,
    INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, VIRTUAL_KEY, VK_CONTROL,
    VK_LSHIFT, VK_LWIN, VK_RETURN, VK_RSHIFT, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    SHEmptyRecycleBinW, SHGetKnownFolderPath, SHQueryRecycleBinW, ShellExecuteW,
    KNOWN_FOLDER_FLAG, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHQUERYRBINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, EnumChildWindows, EnumWindows,
    FindWindowExW, FindWindowW, GetAncestor, GetClassLongPtrW, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, PostMessageW, RegisterClassW, SendMessageTimeoutW, SetCursorPos,
    SetWindowPos, ShowWindow, TranslateMessage, WindowFromPoint, GA_ROOT, GCLP_HICON, GCLP_HICONSM,
    GWL_EXSTYLE, GWL_STYLE, GW_OWNER, HICON, HWND_MESSAGE, HWND_TOPMOST, ICON_BIG, ICON_SMALL,
    ICON_SMALL2, MSG, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, WM_CLIPBOARDUPDATE, WM_GETICON, WM_INPUTLANGCHANGEREQUEST,
    WNDCLASSW, WS_CAPTION, WS_EX_TOOLWINDOW, WS_SYSMENU, WS_THICKFRAME,
};

use crate::config::{
    self, ClipboardSettings, PinnedClipboardImageMeta, DEFAULT_CLIPBOARD_MAX_ENTRIES,
    DEFAULT_CLIPBOARD_MAX_MEMORY_MB,
};
use crate::icon_cache::{self, IconCache};
use crate::win_shell::wide;
use crate::windows_tracker::{
    extract_path_icon_raw, focus_or_toggle_window, friendly_exe_name, hicon_to_data_url,
    is_application_frame_host, launch_target_with_args, process_exe_path,
    resolve_uwp_core_window_hwnd, terminate_process_pids, AppWindowGroup, ComGuard,
};

const CF_BITMAP: u32 = 2;
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_DIBV5: u32 = 17;
pub const DEFAULT_CLIPBOARD_MAX_MEMORY_BYTES: usize =
    DEFAULT_CLIPBOARD_MAX_MEMORY_MB * 1024 * 1024;
pub const MAX_CLIPBOARD_CHARS: usize = 65_536;
pub const MAX_RICH_FORMAT_BYTES: usize = 512 * 1024;
pub const MAX_CLIPBOARD_IMAGE_DIM: u32 = 16_384;
pub const MAX_DECODED_IMAGE_BYTES: usize = 96 * 1024 * 1024;
pub const CLIPBOARD_THUMB_MAX_W: u32 = 480;
pub const CLIPBOARD_THUMB_MAX_H: u32 = 280;
pub const CLIPBOARD_PREVIEW_MAX_CHARS: usize = 180;
const NO_IGNORED_CLIP_SEQ: u64 = u64::MAX;
const CLIPBOARD_OPEN_RETRY_ATTEMPTS: usize = 5;
const CLIPBOARD_OPEN_RETRY_DELAY_MS: u64 = 10;
const MAX_TRAY_APPS: usize = 48;
const MAX_SESSION_ALERTS: usize = 8;
const MAX_PLAUSIBLE_LINK_SPEED_BPS: u64 = 1_000_000_000_000; // 1 Tbps upper sanity bound

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardEntry {
    pub id: String,
    pub tag: String,
    pub text: String,
    pub color: Option<String>,
    pub pinned: bool,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub line_count: usize,
    #[serde(default)]
    pub char_count: usize,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub created_at_ms: u64,
    #[serde(default)]
    pub has_rich_format: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_bytes: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardVaultStats {
    pub entry_count: usize,
    pub pinned_count: usize,
    pub image_count: usize,
    pub memory_bytes: usize,
    pub max_entries: usize,
    pub max_memory_bytes: usize,
    pub paused: bool,
    pub capture_images: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RichClipboardFormats {
    pub html: Option<Vec<u8>>,
    pub rtf: Option<Vec<u8>>,
}

impl RichClipboardFormats {
    pub fn is_empty(&self) -> bool {
        self.html.as_ref().is_none_or(|b| b.is_empty())
            && self.rtf.as_ref().is_none_or(|b| b.is_empty())
    }

    pub fn byte_len(&self) -> usize {
        self.html.as_ref().map_or(0, Vec::len) + self.rtf.as_ref().map_or(0, Vec::len)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrayAppItem {
    pub id: String,
    pub hwnd: Option<isize>,
    pub pid: u32,
    pub all_pids: Vec<u32>,
    pub name: String,
    pub exe_path: String,
    pub icon_key: Option<String>,
    pub icon_data: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_tooltip: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tray_icon_id: Option<String>,
}

/// Alias matching Wave 1B naming while preserving full compatibility with `TrayAppItem`.
pub type TrayAppInfo = TrayAppItem;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionAlert {
    pub id: String,
    pub level: String, // "info" | "warn" | "error"
    pub title: String,
    pub detail: Option<String>,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInfo {
    pub connected: bool,
    pub kind: String, // "Ethernet" | "Wi-Fi" | "VPN" | "Сеть" | "Нет сети"
    pub speed_label: String,
}

static CLIPBOARD_VAULT: OnceLock<Mutex<ClipboardVault>> = OnceLock::new();
static CLIP_SEQ: AtomicU64 = AtomicU64::new(1);
static CLIPBOARD_PAUSED: AtomicBool = AtomicBool::new(false);
static IGNORED_CLIP_SEQ: AtomicU64 = AtomicU64::new(NO_IGNORED_CLIP_SEQ);
static CF_EXCLUDE_MONITOR_FMT: OnceLock<u32> = OnceLock::new();
static CF_CLIPBOARD_VIEWER_IGNORE_FMT: OnceLock<u32> = OnceLock::new();
static CF_CAN_INCLUDE_HISTORY_FMT: OnceLock<u32> = OnceLock::new();
static CF_PNG_FMT: OnceLock<u32> = OnceLock::new();
static CF_HTML_FMT: OnceLock<u32> = OnceLock::new();
static CF_RTF_FMT: OnceLock<u32> = OnceLock::new();
static LAST_EXTERNAL_FG: OnceLock<Mutex<isize>> = OnceLock::new();
static SESSION_ALERTS: OnceLock<Mutex<Vec<SessionAlert>>> = OnceLock::new();
static ALERT_SEQ: AtomicU64 = AtomicU64::new(1);
static NATIVE_TRAY_WATCHER_GEN: AtomicU64 = AtomicU64::new(0);

fn clipboard_vault() -> &'static Mutex<ClipboardVault> {
    CLIPBOARD_VAULT.get_or_init(|| Mutex::new(ClipboardVault::new()))
}

fn last_fg_store() -> &'static Mutex<isize> {
    LAST_EXTERNAL_FG.get_or_init(|| Mutex::new(0))
}

fn session_alerts_store() -> &'static Mutex<Vec<SessionAlert>> {
    SESSION_ALERTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ======================= LOCAL TESTBAR SESSION ALERTS =======================

pub fn push_session_alert_into(
    list: &mut Vec<SessionAlert>,
    level: &str,
    title: impl Into<String>,
    detail: Option<String>,
    timestamp_ms: u64,
) -> SessionAlert {
    let seq = ALERT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let normalized_level = match level {
        "warn" | "error" => level,
        _ => "info",
    };
    let alert = SessionAlert {
        id: format!("alert-{timestamp_ms}-{seq}"),
        level: normalized_level.to_string(),
        title: title.into(),
        detail: detail.filter(|d| !d.trim().is_empty()),
        timestamp_ms,
    };
    list.insert(0, alert.clone());
    if list.len() > MAX_SESSION_ALERTS {
        list.truncate(MAX_SESSION_ALERTS);
    }
    alert
}

pub fn push_session_alert(
    level: &str,
    title: impl Into<String>,
    detail: Option<String>,
) -> SessionAlert {
    let ts = now_epoch_ms();
    if let Ok(mut list) = session_alerts_store().lock() {
        return push_session_alert_into(&mut list, level, title, detail, ts);
    }
    SessionAlert {
        id: format!("alert-{ts}"),
        level: level.to_string(),
        title: title.into(),
        detail,
        timestamp_ms: ts,
    }
}

pub fn get_session_alerts() -> Vec<SessionAlert> {
    session_alerts_store()
        .lock()
        .map(|v| v.clone())
        .unwrap_or_default()
}

pub fn clear_session_alerts() -> Vec<SessionAlert> {
    if let Ok(mut list) = session_alerts_store().lock() {
        list.clear();
    }
    Vec::new()
}

// ======================= CLIPBOARD =======================

fn exclude_monitor_format_id() -> u32 {
    *CF_EXCLUDE_MONITOR_FMT.get_or_init(|| unsafe {
        let w = wide("ExcludeClipboardContentFromMonitorProcessing");
        RegisterClipboardFormatW(PCWSTR(w.as_ptr()))
    })
}

fn clipboard_viewer_ignore_format_id() -> u32 {
    *CF_CLIPBOARD_VIEWER_IGNORE_FMT.get_or_init(|| unsafe {
        let w = wide("Clipboard Viewer Ignore");
        RegisterClipboardFormatW(PCWSTR(w.as_ptr()))
    })
}

fn can_include_history_format_id() -> u32 {
    *CF_CAN_INCLUDE_HISTORY_FMT.get_or_init(|| unsafe {
        let w = wide("CanIncludeInClipboardHistory");
        RegisterClipboardFormatW(PCWSTR(w.as_ptr()))
    })
}

fn png_format_id() -> u32 {
    *CF_PNG_FMT.get_or_init(|| unsafe {
        let w = wide("PNG");
        RegisterClipboardFormatW(PCWSTR(w.as_ptr()))
    })
}

fn cf_html_format_id() -> u32 {
    *CF_HTML_FMT.get_or_init(|| unsafe {
        let w = wide("HTML Format");
        RegisterClipboardFormatW(PCWSTR(w.as_ptr()))
    })
}

fn cf_rtf_format_id() -> u32 {
    *CF_RTF_FMT.get_or_init(|| unsafe {
        let w = wide("Rich Text Format");
        RegisterClipboardFormatW(PCWSTR(w.as_ptr()))
    })
}

/// Pure privacy decision helper: returns `true` when clipboard content MUST be skipped
/// because a password manager / sensitive app marked it excluded from monitoring or history.
pub fn should_skip_private_clipboard(
    has_exclude_monitor_format: bool,
    can_include_history_dword: Option<u32>,
) -> bool {
    if has_exclude_monitor_format {
        return true;
    }
    matches!(can_include_history_dword, Some(0))
}

/// Pure self-recapture ignore-guard check (`AD-14` §1): compares OS `GetClipboardSequenceNumber()`
/// against our internally recorded self-write sequence number.
pub fn should_ignore_clipboard_sequence(current_seq: u32, ignored_seq: u64) -> bool {
    ignored_seq != NO_IGNORED_CLIP_SEQ && (current_seq as u64) == ignored_seq
}

/// Computes lowercase hex SHA-256 digest used for lossless PNG screenshot deduplication.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Parses a present `CanIncludeInClipboardHistory` format buffer fail-closed:
/// returns `Some(0)` if the format could not be read or is empty so malformed/unreadable
/// private markers never fail open, while supporting both 4-byte DWORD and 1-byte BOOL payloads.
pub fn parse_can_include_history_bytes(bytes: Option<&[u8]>) -> Option<u32> {
    match bytes {
        Some(b) if b.len() >= 4 => Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        Some(b) if !b.is_empty() => Some(b[0] as u32),
        _ => Some(0),
    }
}

/// Trims trailing `GlobalAlloc` heap slack past the first NUL byte on C-string clipboard formats
/// (`HTML Format`, `Rich Text Format`) and guarantees a single trailing NUL terminator.
pub fn normalize_cstr_clipboard_bytes(mut raw: Vec<u8>) -> Vec<u8> {
    if let Some(nul_pos) = raw.iter().position(|&b| b == 0) {
        raw.truncate(nul_pos);
    }
    if raw.is_empty() {
        return raw;
    }
    raw.push(0);
    raw
}

/// Validates image dimensions against both axis limits and a hard decoded RGBA byte ceiling
/// (`MAX_DECODED_IMAGE_BYTES`) so tiny crafted PNG headers cannot trigger multi-gigabyte OOM spikes.
pub fn is_valid_image_dims(width: u32, height: u32) -> bool {
    if width == 0
        || height == 0
        || width > MAX_CLIPBOARD_IMAGE_DIM
        || height > MAX_CLIPBOARD_IMAGE_DIM
    {
        return false;
    }
    (width as u64)
        .checked_mul(height as u64)
        .and_then(|px| px.checked_mul(4))
        .is_some_and(|bytes| bytes <= MAX_DECODED_IMAGE_BYTES as u64)
}

/// Validates PNG header and returns `(width, height)` within safe dimension and memory bounds.
pub fn parse_png_info(png_bytes: &[u8]) -> Option<(u32, u32)> {
    if png_bytes.len() < 24 || !png_bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return None;
    }
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_limits(png::Limits {
        bytes: MAX_DECODED_IMAGE_BYTES,
    });
    let reader = decoder.read_info().ok()?;
    let info = reader.info();
    if !is_valid_image_dims(info.width, info.height) {
        return None;
    }
    Some((info.width, info.height))
}

/// Encodes tightly-packed 8-bit RGBA pixels into a compressed PNG byte buffer.
pub fn encode_rgba_to_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if !is_valid_image_dims(width, height) {
        return Err("Недопустимые размеры изображения".to_string());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Переполнение размера изображения".to_string())?;
    if rgba.len() != expected {
        return Err("Некорректный размер буфера пикселей".to_string());
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("Ошибка заголовка PNG: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("Ошибка кодирования PNG: {e}"))?;
    }
    Ok(out)
}

/// Decodes a PNG buffer into `(width, height, rgba8)` with strict pre-allocation memory bounds.
pub fn decode_png_to_rgba(png_bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    decoder.set_limits(png::Limits {
        bytes: MAX_DECODED_IMAGE_BYTES,
    });
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("Не удалось прочитать PNG: {e}"))?;
    let info_w = reader.info().width;
    let info_h = reader.info().height;
    if !is_valid_image_dims(info_w, info_h) {
        return Err("Недопустимые размеры PNG".to_string());
    }
    let out_size = reader.output_buffer_size();
    if out_size == 0 || out_size > MAX_DECODED_IMAGE_BYTES {
        return Err("Изображение PNG превышает допустимый объём памяти".to_string());
    }
    let mut raw = vec![0u8; out_size];
    let frame = reader
        .next_frame(&mut raw)
        .map_err(|e| format!("Не удалось декодировать PNG: {e}"))?;
    let bytes = &raw[..frame.buffer_size()];
    let px_count = (frame.width as usize)
        .checked_mul(frame.height as usize)
        .ok_or_else(|| "Переполнение размеров PNG".to_string())?;
    let rgba = match frame.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(px_count * 4);
            for chunk in bytes.chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(px_count * 4);
            for &g in bytes {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(px_count * 4);
            for chunk in bytes.chunks_exact(2) {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            out
        }
        png::ColorType::Indexed => {
            return Err("Неожиданный индексированный PNG после EXPAND".to_string());
        }
    };
    if rgba.len() != px_count * 4 {
        return Err("Неполный буфер пикселей PNG".to_string());
    }
    Ok((frame.width, frame.height, rgba))
}

fn extract_bitfield_channel(pixel: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max_val = mask >> shift;
    if max_val == 0 {
        return 0;
    }
    let raw = (pixel & mask) >> shift;
    if max_val == 255 {
        raw as u8
    } else {
        ((raw as u64 * 255 + (max_val as u64 / 2)) / max_val as u64).min(255) as u8
    }
}

struct ParsedDibHeader {
    width: u32,
    height: u32,
    top_down: bool,
    bpp: u16,
    compression: u32,
    r_mask: u32,
    g_mask: u32,
    b_mask: u32,
    a_mask: u32,
    pixel_offset: usize,
    row_stride: usize,
}

fn parse_dib_header(dib: &[u8]) -> Result<ParsedDibHeader, String> {
    if dib.len() < 40 {
        return Err("Буфер DIB слишком мал".to_string());
    }
    let read_u16 = |off: usize| -> u16 { u16::from_le_bytes([dib[off], dib[off + 1]]) };
    let read_u32 = |off: usize| -> u32 {
        u32::from_le_bytes([dib[off], dib[off + 1], dib[off + 2], dib[off + 3]])
    };
    let read_i32 = |off: usize| -> i32 {
        i32::from_le_bytes([dib[off], dib[off + 1], dib[off + 2], dib[off + 3]])
    };

    let header_size = read_u32(0) as usize;
    if header_size < 40 || header_size > dib.len() {
        return Err("Некорректный заголовок DIB".to_string());
    }
    let width_i = read_i32(4);
    let height_i = read_i32(8);
    if width_i <= 0 || height_i == 0 {
        return Err("Некорректные размеры DIB".to_string());
    }
    let width = width_i as u32;
    let height = height_i.unsigned_abs();
    let top_down = height_i < 0;
    if !is_valid_image_dims(width, height) {
        return Err("Изображение DIB превышает лимит размеров".to_string());
    }
    let bpp = read_u16(14);
    let compression = read_u32(16);
    let clr_used = read_u32(32) as usize;

    let (r_mask, g_mask, b_mask, a_mask, extra_mask_bytes) = if compression == 3 {
        if header_size == 40 {
            if dib.len() < 52 {
                return Err("Неполные маски BI_BITFIELDS в DIB".to_string());
            }
            (read_u32(40), read_u32(44), read_u32(48), 0u32, 12usize)
        } else if header_size >= 56 {
            (read_u32(40), read_u32(44), read_u32(48), read_u32(52), 0usize)
        } else if header_size >= 52 {
            (read_u32(40), read_u32(44), read_u32(48), 0u32, 0usize)
        } else {
            return Err("Неподдерживаемый заголовок BI_BITFIELDS".to_string());
        }
    } else {
        (0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000, 0usize)
    };

    if !matches!((bpp, compression), (24, 0) | (32, 0) | (32, 3)) {
        return Err(format!(
            "Неподдерживаемый формат DIB ({bpp}bpp, compression={compression})"
        ));
    }

    let palette_bytes = if bpp <= 8 {
        (if clr_used == 0 { 1usize << bpp } else { clr_used }).saturating_mul(4)
    } else {
        clr_used.saturating_mul(4)
    };
    let pixel_offset = header_size
        .checked_add(extra_mask_bytes)
        .and_then(|v| v.checked_add(palette_bytes))
        .ok_or_else(|| "Переполнение смещения DIB".to_string())?;
    let row_stride = (((width as usize)
        .checked_mul(bpp as usize)
        .ok_or_else(|| "Переполнение строки DIB".to_string())?
        + 31)
        / 32)
        * 4;
    let needed = pixel_offset
        .checked_add(
            row_stride
                .checked_mul(height as usize)
                .ok_or_else(|| "Переполнение буфера DIB".to_string())?,
        )
        .ok_or_else(|| "Переполнение размера DIB".to_string())?;
    if dib.len() < needed {
        return Err("Усечённые пиксельные данные DIB".to_string());
    }

    Ok(ParsedDibHeader {
        width,
        height,
        top_down,
        bpp,
        compression,
        r_mask,
        g_mask,
        b_mask,
        a_mask,
        pixel_offset,
        row_stride,
    })
}

/// Fast header-only check used while the OS clipboard is open so unsupported DIB encodings
/// (e.g. 16bpp, paletted 8/4/1bpp, RLE, `BI_ALPHABITFIELDS`) fall through cleanly to `CF_BITMAP`
/// (`GetDIBits`) instead of dropping the screenshot after `CloseClipboard()`.
pub fn can_decode_dib_header(dib: &[u8]) -> bool {
    parse_dib_header(dib).is_ok()
}

/// Decodes Windows `CF_DIB` / `CF_DIBV5` bytes (`24bpp`/`32bpp` `BI_RGB` or `32bpp` `BI_BITFIELDS`,
/// bottom-up or top-down) into `(width, height, rgba8)` while fixing legacy all-zero GDI alpha.
pub fn dib_bytes_to_rgba(dib: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let ParsedDibHeader {
        width,
        height,
        top_down,
        bpp,
        compression,
        r_mask,
        g_mask,
        b_mask,
        a_mask,
        pixel_offset,
        row_stride,
    } = parse_dib_header(dib)?;

    let px_count = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "Переполнение пикселей DIB".to_string())?;
    let mut rgba = vec![0u8; px_count * 4];
    let mut any_nonzero_alpha = false;

    for dst_y in 0..(height as usize) {
        let src_y = if top_down {
            dst_y
        } else {
            (height as usize) - 1 - dst_y
        };
        let src_row = &dib[pixel_offset + src_y * row_stride..pixel_offset + (src_y + 1) * row_stride];
        let dst_row = &mut rgba[dst_y * (width as usize) * 4..(dst_y + 1) * (width as usize) * 4];
        if bpp == 24 {
            for x in 0..(width as usize) {
                let b = src_row[x * 3];
                let g = src_row[x * 3 + 1];
                let r = src_row[x * 3 + 2];
                dst_row[x * 4] = r;
                dst_row[x * 4 + 1] = g;
                dst_row[x * 4 + 2] = b;
                dst_row[x * 4 + 3] = 255;
            }
            any_nonzero_alpha = true;
        } else if compression == 0 {
            for x in 0..(width as usize) {
                let b = src_row[x * 4];
                let g = src_row[x * 4 + 1];
                let r = src_row[x * 4 + 2];
                let a = src_row[x * 4 + 3];
                if a != 0 {
                    any_nonzero_alpha = true;
                }
                dst_row[x * 4] = r;
                dst_row[x * 4 + 1] = g;
                dst_row[x * 4 + 2] = b;
                dst_row[x * 4 + 3] = a;
            }
        } else {
            for x in 0..(width as usize) {
                let px = u32::from_le_bytes([
                    src_row[x * 4],
                    src_row[x * 4 + 1],
                    src_row[x * 4 + 2],
                    src_row[x * 4 + 3],
                ]);
                let r = extract_bitfield_channel(px, r_mask);
                let g = extract_bitfield_channel(px, g_mask);
                let b = extract_bitfield_channel(px, b_mask);
                let a = if a_mask == 0 {
                    255
                } else {
                    extract_bitfield_channel(px, a_mask)
                };
                if a != 0 {
                    any_nonzero_alpha = true;
                }
                dst_row[x * 4] = r;
                dst_row[x * 4 + 1] = g;
                dst_row[x * 4 + 2] = b;
                dst_row[x * 4 + 3] = a;
            }
        }
    }

    // Legacy GDI / Paint 32bpp BI_RGB bitmaps often leave the 4th byte zeroed for opaque images.
    if !any_nonzero_alpha {
        for chunk in rgba.chunks_exact_mut(4) {
            chunk[3] = 255;
        }
    }
    Ok((width, height, rgba))
}

/// Builds a standard Windows `CF_DIB` (`BITMAPINFOHEADER` + bottom-up 32bpp BGRA) buffer from RGBA.
pub fn rgba_to_dib_bytes(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if !is_valid_image_dims(width, height) {
        return Err("Недопустимые размеры изображения для DIB".to_string());
    }
    let width_i32 = i32::try_from(width).map_err(|_| "Переполнение ширины DIB".to_string())?;
    let height_i32 = i32::try_from(height).map_err(|_| "Переполнение высоты DIB".to_string())?;
    let pixel_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Переполнение буфера DIB".to_string())?;
    if rgba.len() != pixel_bytes {
        return Err("Некорректный размер RGBA буфера для DIB".to_string());
    }
    let size_image =
        u32::try_from(pixel_bytes).map_err(|_| "Превышен размер biSizeImage DIB".to_string())?;
    let mut out = Vec::with_capacity(40 + pixel_bytes);
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&width_i32.to_le_bytes()); // biWidth
    out.extend_from_slice(&height_i32.to_le_bytes()); // biHeight (>0 bottom-up)
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression (BI_RGB)
    out.extend_from_slice(&size_image.to_le_bytes()); // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    let row_bytes = (width as usize) * 4;
    for y in (0..(height as usize)).rev() {
        let row = &rgba[y * row_bytes..(y + 1) * row_bytes];
        for px in row.chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]); // BGRA
        }
    }
    Ok(out)
}

/// Builds a compact `data:image/png;base64,...` preview thumbnail for lazy IPC hydration (`AD-14` §1).
/// Images already within `max_w × max_h` reuse their compressed PNG bytes directly without re-encoding.
pub fn build_png_thumbnail_data_url(
    png_bytes: &[u8],
    max_w: u32,
    max_h: u32,
) -> Result<String, String> {
    let (w, h) = parse_png_info(png_bytes)
        .ok_or_else(|| "Повреждённый PNG в буфере обмена".to_string())?;
    let max_w = max_w.max(1);
    let max_h = max_h.max(1);
    if w <= max_w && h <= max_h {
        let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
        return Ok(format!("data:image/png;base64,{b64}"));
    }

    let (src_w, src_h, src_rgba) = decode_png_to_rgba(png_bytes)?;
    let scale = (max_w as f64 / src_w as f64).min(max_h as f64 / src_h as f64);
    let dst_w = ((src_w as f64 * scale).round() as u32).clamp(1, max_w);
    let dst_h = ((src_h as f64 * scale).round() as u32).clamp(1, max_h);
    let mut dst_rgba = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];

    for dy in 0..(dst_h as usize) {
        let sy0 = (dy * src_h as usize) / dst_h as usize;
        let sy1 = (((dy + 1) * src_h as usize) / dst_h as usize)
            .max(sy0 + 1)
            .min(src_h as usize);
        for dx in 0..(dst_w as usize) {
            let sx0 = (dx * src_w as usize) / dst_w as usize;
            let sx1 = (((dx + 1) * src_w as usize) / dst_w as usize)
                .max(sx0 + 1)
                .min(src_w as usize);
            let mut r_sum = 0u64;
            let mut g_sum = 0u64;
            let mut b_sum = 0u64;
            let mut a_sum = 0u64;
            let mut count = 0u64;
            for sy in sy0..sy1 {
                let row_off = sy * (src_w as usize) * 4;
                for sx in sx0..sx1 {
                    let off = row_off + sx * 4;
                    r_sum += src_rgba[off] as u64;
                    g_sum += src_rgba[off + 1] as u64;
                    b_sum += src_rgba[off + 2] as u64;
                    a_sum += src_rgba[off + 3] as u64;
                    count += 1;
                }
            }
            let d_off = (dy * (dst_w as usize) + dx) * 4;
            let denom = count.max(1);
            dst_rgba[d_off] = (r_sum / denom) as u8;
            dst_rgba[d_off + 1] = (g_sum / denom) as u8;
            dst_rgba[d_off + 2] = (b_sum / denom) as u8;
            dst_rgba[d_off + 3] = (a_sum / denom) as u8;
        }
    }

    let thumb_png = encode_rgba_to_png(dst_w, dst_h, &dst_rgba)?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&thumb_png);
    Ok(format!("data:image/png;base64,{b64}"))
}

/// Atomically writes a pinned PNG screenshot into `%LOCALAPPDATA%\PrismBar\clipboard-pins\<id>.png`.
pub fn save_pinned_image_file_in(dir: &Path, id: &str, png_bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let final_path = config::clipboard_pin_file_path_in(dir, id)
        .ok_or_else(|| "Недопустимый идентификатор изображения".to_string())?;
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Не удалось создать папку закреплённых скриншотов: {e}"))?;
    let tmp_path = dir.join(format!("{id}.png.tmp"));
    {
        let mut f = std::fs::File::create(&tmp_path)
            .map_err(|e| format!("Не удалось создать временный файл PNG: {e}"))?;
        f.write_all(png_bytes)
            .map_err(|e| format!("Не удалось записать PNG: {e}"))?;
        let _ = f.sync_all();
    }
    let mut last_err = None;
    for attempt in 0..4 {
        match std::fs::rename(&tmp_path, &final_path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                let _ = std::fs::remove_file(&final_path);
                if attempt + 1 < 4 {
                    std::thread::sleep(Duration::from_millis(12));
                }
            }
        }
    }
    let _ = std::fs::remove_file(&tmp_path);
    Err(format!(
        "Не удалось сохранить закреплённое изображение: {}",
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown error".to_string())
    ))
}

pub fn save_pinned_image_file(id: &str, png_bytes: &[u8]) -> Result<(), String> {
    save_pinned_image_file_in(&config::clipboard_pins_dir(), id, png_bytes)
}

pub fn load_pinned_image_file_in(dir: &Path, id: &str) -> Result<Vec<u8>, String> {
    let path = config::clipboard_pin_file_path_in(dir, id)
        .ok_or_else(|| "Недопустимый идентификатор изображения".to_string())?;
    std::fs::read(&path).map_err(|e| format!("Не удалось прочитать закреплённое изображение: {e}"))
}

pub fn load_pinned_image_file(id: &str) -> Result<Vec<u8>, String> {
    load_pinned_image_file_in(&config::clipboard_pins_dir(), id)
}

pub fn delete_pinned_image_file_in(dir: &Path, id: &str) {
    if let Some(path) = config::clipboard_pin_file_path_in(dir, id) {
        let _ = std::fs::remove_file(path);
    }
}

pub fn delete_pinned_image_file(id: &str) {
    delete_pinned_image_file_in(&config::clipboard_pins_dir(), id);
}

unsafe fn open_clipboard_with_retry(attempts: usize, delay_ms: u64) -> bool {
    for attempt in 0..attempts.max(1) {
        if OpenClipboard(HWND::default()).is_ok() {
            return true;
        }
        if attempt + 1 < attempts && delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(delay_ms));
        }
    }
    false
}

unsafe fn is_open_clipboard_marked_private() -> bool {
    let exclude_fmt = exclude_monitor_format_id();
    let ignore_fmt = clipboard_viewer_ignore_format_id();
    let has_exclude = (exclude_fmt != 0 && IsClipboardFormatAvailable(exclude_fmt).is_ok())
        || (ignore_fmt != 0 && IsClipboardFormatAvailable(ignore_fmt).is_ok());
    if has_exclude {
        return true;
    }

    let history_fmt = can_include_history_format_id();
    let can_include_dword = if history_fmt != 0 && IsClipboardFormatAvailable(history_fmt).is_ok() {
        let raw_opt = GetClipboardData(history_fmt).ok().and_then(|handle| {
            let hglobal = HGLOBAL(handle.0);
            let byte_size = GlobalSize(hglobal);
            if byte_size == 0 {
                return None;
            }
            let ptr = GlobalLock(hglobal) as *const u8;
            if ptr.is_null() {
                return None;
            }
            let take = byte_size.min(4);
            let bytes = std::slice::from_raw_parts(ptr, take).to_vec();
            let _ = GlobalUnlock(hglobal);
            Some(bytes)
        });
        // Fail-closed when `CanIncludeInClipboardHistory` is present but unreadable/empty.
        parse_can_include_history_bytes(raw_opt.as_deref())
    } else {
        None
    };

    should_skip_private_clipboard(has_exclude, can_include_dword)
}

unsafe fn read_open_clipboard_raw_bytes(format_id: u32, max_bytes: usize) -> Option<Vec<u8>> {
    if format_id == 0 || IsClipboardFormatAvailable(format_id).is_err() {
        return None;
    }
    let handle = GetClipboardData(format_id).ok()?;
    let hglobal = HGLOBAL(handle.0);
    let size = GlobalSize(hglobal);
    if size == 0 || size > max_bytes {
        return None;
    }
    let ptr = GlobalLock(hglobal) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let slice = std::slice::from_raw_parts(ptr, size);
    let out = slice.to_vec();
    let _ = GlobalUnlock(hglobal);
    Some(out)
}

unsafe fn read_open_clipboard_bitmap_rgba() -> Option<(u32, u32, Vec<u8>)> {
    if IsClipboardFormatAvailable(CF_BITMAP).is_err() {
        return None;
    }
    let handle = GetClipboardData(CF_BITMAP).ok()?;
    let hbitmap = HBITMAP(handle.0);
    if hbitmap.0.is_null() {
        return None;
    }
    let mut bm = BITMAP::default();
    let got = GetObjectW(
        HGDIOBJ(hbitmap.0),
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut BITMAP as *mut _),
    );
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
        return None;
    }
    let width = bm.bmWidth as u32;
    let height = bm.bmHeight as u32;
    if !is_valid_image_dims(width, height) {
        return None;
    }
    let px_count = (width as usize).checked_mul(height as usize)?;
    let byte_len = px_count.checked_mul(4)?;
    if byte_len > MAX_DECODED_IMAGE_BYTES {
        return None;
    }
    let hdc = CreateCompatibleDC(HDC::default());
    if hdc.0.is_null() {
        return None;
    }
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32), // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; byte_len];
    let lines = GetDIBits(
        hdc,
        hbitmap,
        0,
        height,
        Some(bgra.as_mut_ptr() as *mut _),
        &mut bmi,
        DIB_RGB_COLORS,
    );
    let _ = DeleteDC(hdc);
    if lines == 0 {
        return None;
    }
    let mut any_alpha = false;
    let mut rgba = vec![0u8; byte_len];
    for (src, dst) in bgra.chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
        if src[3] != 0 {
            any_alpha = true;
        }
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = src[3];
    }
    if !any_alpha {
        for dst in rgba.chunks_exact_mut(4) {
            dst[3] = 255;
        }
    }
    Some((width, height, rgba))
}

enum CapturedClipboardPayload {
    Text {
        text: String,
        rich: Option<RichClipboardFormats>,
    },
    Image {
        png_bytes: Vec<u8>,
        width: u32,
        height: u32,
    },
}

fn read_clipboard_payload_attempts(
    attempts: usize,
    delay_ms: u64,
    capture_images: bool,
    max_image_bytes: usize,
    respect_ignore_guard: bool,
) -> Option<CapturedClipboardPayload> {
    unsafe {
        let exclude_fmt = exclude_monitor_format_id();
        let ignore_fmt = clipboard_viewer_ignore_format_id();
        if (exclude_fmt != 0 && IsClipboardFormatAvailable(exclude_fmt).is_ok())
            || (ignore_fmt != 0 && IsClipboardFormatAvailable(ignore_fmt).is_ok())
        {
            return None;
        }
        let png_fmt = png_format_id();
        let has_text = IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok();
        let has_img = capture_images
            && ((png_fmt != 0 && IsClipboardFormatAvailable(png_fmt).is_ok())
                || IsClipboardFormatAvailable(CF_DIBV5).is_ok()
                || IsClipboardFormatAvailable(CF_DIB).is_ok()
                || IsClipboardFormatAvailable(CF_BITMAP).is_ok());
        if !has_text && !has_img {
            return None;
        }
        if !open_clipboard_with_retry(attempts, delay_ms) {
            return None;
        }
        // Check `GetClipboardSequenceNumber()` WHILE holding the OS clipboard lock (`OpenClipboard`)
        // so happens-before ordering with `write_clipboard_*`'s store-before-`CloseClipboard()` is
        // race-free and never drops external copies or recaptures self-writes (`AD-14` §1).
        if respect_ignore_guard {
            let open_seq = GetClipboardSequenceNumber();
            if should_ignore_clipboard_sequence(
                open_seq,
                IGNORED_CLIP_SEQ.load(Ordering::Acquire),
            ) {
                let _ = CloseClipboard();
                return None;
            }
        }
        let mut out: Option<CapturedClipboardPayload> = None;
        if !is_open_clipboard_marked_private() {
            // 1. Primary path: Unicode text (+ optional bounded HTML/RTF for rich vs plain paste)
            if has_text {
                if let Ok(handle) = GetClipboardData(CF_UNICODETEXT) {
                    let hglobal = HGLOBAL(handle.0);
                    let alloc_bytes = GlobalSize(hglobal);
                    let max_u16 = if alloc_bytes >= 2 {
                        (alloc_bytes / 2).min(MAX_CLIPBOARD_CHARS + 1)
                    } else {
                        MAX_CLIPBOARD_CHARS + 1
                    };
                    let ptr = GlobalLock(hglobal) as *const u16;
                    if !ptr.is_null() {
                        let mut len = 0usize;
                        while len < max_u16 && *ptr.add(len) != 0 {
                            len += 1;
                        }
                        let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                        let normalized = normalize_clipboard_text(&s);
                        let _ = GlobalUnlock(hglobal);
                        if !normalized.is_empty() {
                            let html = read_open_clipboard_raw_bytes(
                                cf_html_format_id(),
                                MAX_RICH_FORMAT_BYTES,
                            )
                            .map(normalize_cstr_clipboard_bytes)
                            .filter(|b| !b.is_empty());
                            let rtf = read_open_clipboard_raw_bytes(
                                cf_rtf_format_id(),
                                MAX_RICH_FORMAT_BYTES,
                            )
                            .map(normalize_cstr_clipboard_bytes)
                            .filter(|b| !b.is_empty());
                            let rich = RichClipboardFormats { html, rtf };
                            out = Some(CapturedClipboardPayload::Text {
                                text: normalized,
                                rich: if rich.is_empty() { None } else { Some(rich) },
                            });
                        }
                    }
                }
            }

            // 2. Image/screenshot capture path (validated PNG -> validated CF_DIBV5 -> validated CF_DIB -> CF_BITMAP)
            if out.is_none() && has_img {
                let raw_limit = max_image_bytes.max(16 * 1024 * 1024).min(MAX_DECODED_IMAGE_BYTES);
                let mut raw_png: Option<(Vec<u8>, u32, u32)> = None;
                let mut raw_dib: Option<Vec<u8>> = None;
                let mut raw_bmp_rgba: Option<(u32, u32, Vec<u8>)> = None;

                if png_fmt != 0 {
                    if let Some(bytes) = read_open_clipboard_raw_bytes(png_fmt, max_image_bytes) {
                        if let Some((width, height)) = parse_png_info(&bytes) {
                            raw_png = Some((bytes, width, height));
                        }
                    }
                }
                if raw_png.is_none() {
                    if let Some(bytes) = read_open_clipboard_raw_bytes(CF_DIBV5, raw_limit) {
                        if can_decode_dib_header(&bytes) {
                            raw_dib = Some(bytes);
                        }
                    }
                    if raw_dib.is_none() {
                        if let Some(bytes) = read_open_clipboard_raw_bytes(CF_DIB, raw_limit) {
                            if can_decode_dib_header(&bytes) {
                                raw_dib = Some(bytes);
                            }
                        }
                    }
                    if raw_dib.is_none() {
                        raw_bmp_rgba = read_open_clipboard_bitmap_rgba();
                    }
                }
                // Release the OS clipboard lock BEFORE running CPU PNG encoding!
                let _ = CloseClipboard();

                if let Some((png_bytes, width, height)) = raw_png {
                    if png_bytes.len() <= max_image_bytes {
                        return Some(CapturedClipboardPayload::Image {
                            png_bytes,
                            width,
                            height,
                        });
                    }
                }
                if let Some(dib_bytes) = raw_dib {
                    if let Ok((width, height, rgba)) = dib_bytes_to_rgba(&dib_bytes) {
                        if let Ok(png_bytes) = encode_rgba_to_png(width, height, &rgba) {
                            if png_bytes.len() <= max_image_bytes {
                                return Some(CapturedClipboardPayload::Image {
                                    png_bytes,
                                    width,
                                    height,
                                });
                            }
                        }
                    }
                }
                if let Some((width, height, rgba)) = raw_bmp_rgba {
                    if let Ok(png_bytes) = encode_rgba_to_png(width, height, &rgba) {
                        if png_bytes.len() <= max_image_bytes {
                            return Some(CapturedClipboardPayload::Image {
                                png_bytes,
                                width,
                                height,
                            });
                        }
                    }
                }
                return None;
            }
        }
        let _ = CloseClipboard();
        out
    }
}

pub fn read_clipboard_text() -> Option<String> {
    match read_clipboard_payload_attempts(
        CLIPBOARD_OPEN_RETRY_ATTEMPTS,
        CLIPBOARD_OPEN_RETRY_DELAY_MS,
        false,
        0,
        false,
    ) {
        Some(CapturedClipboardPayload::Text { text, .. }) => Some(text),
        _ => None,
    }
}

unsafe fn set_open_clipboard_bytes(format_id: u32, bytes: &[u8]) -> Result<(), String> {
    if format_id == 0 || bytes.is_empty() {
        return Ok(());
    }
    let hmem = match GlobalAlloc(GMEM_MOVEABLE, bytes.len()) {
        Ok(h) if !h.0.is_null() => h,
        Ok(_) => return Err("Не удалось выделить память для буфера обмена".to_string()),
        Err(e) => return Err(e.to_string()),
    };
    let dst = GlobalLock(hmem) as *mut u8;
    if dst.is_null() {
        let _ = GlobalFree(hmem);
        return Err("Не удалось заблокировать память буфера обмена".to_string());
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    let _ = GlobalUnlock(hmem);
    if let Err(e) = SetClipboardData(format_id, HANDLE(hmem.0)) {
        let _ = GlobalFree(hmem);
        return Err(format!("Не удалось записать в буфер обмена: {e}"));
    }
    Ok(())
}

/// Writes text (and optional HTML/RTF rich formats) into the Windows clipboard.
/// When `mark_ignore` is `true`, stores `GetClipboardSequenceNumber()` right BEFORE `CloseClipboard()`
/// so the background clipboard listener skips self-recapture (`AD-14` §1).
pub fn write_clipboard_text_ex(
    text: &str,
    rich: Option<&RichClipboardFormats>,
    mark_ignore: bool,
) -> Result<(), String> {
    unsafe {
        let w = wide(text);
        let byte_slice = std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2);
        if !open_clipboard_with_retry(CLIPBOARD_OPEN_RETRY_ATTEMPTS, CLIPBOARD_OPEN_RETRY_DELAY_MS) {
            return Err("Не удалось открыть буфер обмена".to_string());
        }
        if let Err(e) = EmptyClipboard() {
            let _ = CloseClipboard();
            return Err(format!("Не удалось очистить буфер обмена: {e}"));
        }
        if let Err(e) = set_open_clipboard_bytes(CF_UNICODETEXT, byte_slice) {
            let _ = CloseClipboard();
            return Err(e);
        }
        if let Some(rich_fmts) = rich {
            if let Some(html) = &rich_fmts.html {
                let _ = set_open_clipboard_bytes(cf_html_format_id(), html);
            }
            if let Some(rtf) = &rich_fmts.rtf {
                let _ = set_open_clipboard_bytes(cf_rtf_format_id(), rtf);
            }
        }
        if mark_ignore {
            IGNORED_CLIP_SEQ.store(GetClipboardSequenceNumber() as u64, Ordering::Release);
        }
        let _ = CloseClipboard();
        Ok(())
    }
}

pub fn write_clipboard_text(text: &str) -> Result<(), String> {
    write_clipboard_text_ex(text, None, false)
}

/// Writes a full-resolution PNG image into the Windows clipboard as both `CF_DIB` (universal Win32
/// compatibility) and registered `"PNG"` (lossless alpha preservation) with sequence ignore guard.
pub fn write_clipboard_image_png(png_bytes: &[u8], mark_ignore: bool) -> Result<(), String> {
    let (width, height, rgba) = decode_png_to_rgba(png_bytes)?;
    let dib_bytes = rgba_to_dib_bytes(width, height, &rgba)?;
    let png_fmt = png_format_id();
    unsafe {
        if !open_clipboard_with_retry(CLIPBOARD_OPEN_RETRY_ATTEMPTS, CLIPBOARD_OPEN_RETRY_DELAY_MS) {
            return Err("Не удалось открыть буфер обмена".to_string());
        }
        if let Err(e) = EmptyClipboard() {
            let _ = CloseClipboard();
            return Err(format!("Не удалось очистить буфер обмена: {e}"));
        }
        if let Err(e) = set_open_clipboard_bytes(CF_DIB, &dib_bytes) {
            let _ = CloseClipboard();
            return Err(e);
        }
        if png_fmt != 0 {
            let _ = set_open_clipboard_bytes(png_fmt, png_bytes);
        }
        if mark_ignore {
            IGNORED_CLIP_SEQ.store(GetClipboardSequenceNumber() as u64, Ordering::Release);
        }
        let _ = CloseClipboard();
        Ok(())
    }
}

fn is_hex_color(t: &str) -> bool {
    t.starts_with('#')
        && matches!(t.len(), 4 | 7 | 9)
        && t[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn is_url_clip(t: &str) -> bool {
    if t.contains('\n') || t.chars().any(char::is_whitespace) {
        return false;
    }
    let low = t.to_ascii_lowercase();
    (low.starts_with("http://") || low.starts_with("https://")) && t.len() > 8
}

fn is_path_clip(t: &str) -> bool {
    if t.contains('\n') {
        return false;
    }
    let unquoted = t.trim_matches('"');
    if unquoted.starts_with("\\\\") && unquoted.len() > 3 {
        return true;
    }
    let bytes = unquoted.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
}

fn looks_like_code_clip(t: &str) -> bool {
    let trimmed = t.trim();
    if trimmed.is_empty() {
        return false;
    }
    // JSON object / array
    if (trimmed.starts_with('{') && trimmed.ends_with('}') && trimmed.contains(':'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']') && (trimmed.contains('{') || trimmed.contains('"')))
    {
        return true;
    }
    // Shebang / XML / HTML / PHP / SQL / common language constructs
    if trimmed.starts_with("#!/") || trimmed.starts_with("<?") {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("select ") && low.contains(" from ")
        || low.starts_with("insert into ")
        || low.starts_with("create table ")
        || low.starts_with("update ") && low.contains(" set ")
    {
        return true;
    }
    let first_line = trimmed.lines().next().unwrap_or("").trim();
    let cli_prefixes = [
        "git ", "cargo ", "pnpm ", "npm ", "npx ", "yarn ", "docker ", "kubectl ", "curl ",
        "uv ", "python ", "pytest ", "rustc ", "winget ", "powershell ",
    ];
    if cli_prefixes.iter().any(|p| first_line.starts_with(p)) {
        return true;
    }
    let code_keywords = [
        "fn ", "pub fn ", "pub struct ", "struct ", "impl ", "enum ", "use ", "const ", "let ",
        "var ", "function ", "export ", "import ", "class ", "interface ", "type ", "def ",
        "async ", "await ", "return ", "#include ", "package ",
    ];
    let has_keyword_line = trimmed.lines().any(|line| {
        let l = line.trim_start();
        code_keywords.iter().any(|kw| l.starts_with(kw))
    });
    if has_keyword_line {
        return true;
    }
    let has_markup = trimmed.contains("</") && trimmed.contains('>');
    if has_markup {
        return true;
    }
    let has_syntax_ops = trimmed.contains("=>")
        || trimmed.contains("::")
        || trimmed.contains("===")
        || trimmed.contains("!==")
        || trimmed.contains("&&")
        || trimmed.contains("||")
        || (trimmed.contains('{') && trimmed.contains('}') && (trimmed.contains(';') || trimmed.contains("()")));
    if has_syntax_ops {
        return true;
    }
    let semi_lines = trimmed.lines().filter(|l| l.trim_end().ends_with(';')).count();
    semi_lines >= 2
}

/// Smart deterministic clipboard classifier returning `(kind, tag, color)`:
/// `kind` is `"url" | "path" | "hex" | "code" | "text"`.
pub fn classify_clipboard_content(text: &str) -> (String, String, Option<String>) {
    let t = text.trim();
    if is_url_clip(t) {
        return ("url".to_string(), "URL".to_string(), None);
    }
    if is_hex_color(t) {
        return ("hex".to_string(), "HEX".to_string(), Some(t.to_string()));
    }
    if is_path_clip(t) {
        return ("path".to_string(), "PATH".to_string(), None);
    }
    if looks_like_code_clip(t) {
        return ("code".to_string(), "CODE".to_string(), None);
    }
    ("text".to_string(), "TXT".to_string(), None)
}

/// Preserves full clipboard text losslessly (normalizing CRLF/CR to LF and trimming outer
/// whitespace, capped safely at `MAX_CLIPBOARD_CHARS` = 65,536 chars).
pub fn normalize_clipboard_text(text: &str) -> String {
    let normalized_nl = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized_nl.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.chars().count() <= MAX_CLIPBOARD_CHARS {
        trimmed.to_string()
    } else {
        trimmed.chars().take(MAX_CLIPBOARD_CHARS).collect()
    }
}

/// Builds a clean 1–2 line display preview capped strictly at `CLIPBOARD_PREVIEW_MAX_CHARS` (180).
pub fn build_clipboard_preview(full_text: &str) -> String {
    let mut lines: Vec<String> = Vec::with_capacity(2);
    let mut has_more_lines = false;
    for raw_line in full_text.lines() {
        let collapsed: String = raw_line
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if collapsed.is_empty() {
            continue;
        }
        if lines.len() < 2 {
            lines.push(collapsed);
        } else {
            has_more_lines = true;
            break;
        }
    }
    let joined = lines.join("\n");
    let count = joined.chars().count();
    if count > CLIPBOARD_PREVIEW_MAX_CHARS {
        let mut out: String = joined.chars().take(CLIPBOARD_PREVIEW_MAX_CHARS - 1).collect();
        out.push('…');
        out
    } else if has_more_lines && count < CLIPBOARD_PREVIEW_MAX_CHARS {
        format!("{joined}…")
    } else {
        joined
    }
}

fn build_clipboard_entry_at(
    id: String,
    text: String,
    pinned: bool,
    created_at_ms: u64,
    has_rich_format: bool,
) -> ClipboardEntry {
    let (kind, tag, color) = classify_clipboard_content(&text);
    let preview = build_clipboard_preview(&text);
    let line_count = if text.is_empty() {
        0
    } else {
        text.lines().count().max(1)
    };
    let char_count = text.chars().count();
    ClipboardEntry {
        id,
        tag,
        text,
        color,
        pinned,
        preview,
        line_count,
        char_count,
        kind,
        created_at_ms,
        has_rich_format,
        image_width: None,
        image_height: None,
        image_bytes: None,
        image_hash: None,
    }
}

fn format_image_byte_label(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} Б")
    } else if bytes < 1024 * 1024 {
        format!("{} КБ", (bytes as f64 / 1024.0).round() as usize)
    } else {
        format!("{:.1} МБ", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn build_image_clipboard_entry(
    id: String,
    hash: String,
    width: u32,
    height: u32,
    byte_size: usize,
    pinned: bool,
    created_at_ms: u64,
    custom_label: Option<String>,
) -> ClipboardEntry {
    let size_label = format_image_byte_label(byte_size);
    let label = custom_label
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("Скриншот {width} × {height} PNG"));
    let preview = format!("{width} × {height} · {size_label}");
    ClipboardEntry {
        id,
        tag: "PNG".to_string(),
        text: label,
        color: None,
        pinned,
        preview,
        line_count: 1,
        char_count: 0,
        kind: "image".to_string(),
        created_at_ms,
        has_rich_format: false,
        image_width: Some(width),
        image_height: Some(height),
        image_bytes: Some(byte_size),
        image_hash: Some(hash),
    }
}

fn next_clip_id() -> String {
    let seq = CLIP_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("clip-{}-{seq}", now_epoch_ms())
}

fn next_image_clip_id(hash: &str) -> String {
    let seq = CLIP_SEQ.fetch_add(1, Ordering::Relaxed);
    let prefix: String = hash
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(12)
        .collect();
    if prefix.is_empty() {
        format!("img-{}-{seq}", now_epoch_ms())
    } else {
        format!("img-{prefix}-{seq}")
    }
}

/// Pure, unit-testable Clipboard Vault storing text, optional HTML/RTF rich formats, and
/// PNG-compressed images with configurable entry ceiling (`50`) and RAM ceiling (`80 MiB`) (`AD-14` §1).
#[derive(Debug, Clone)]
pub struct ClipboardVault {
    pub entries: Vec<ClipboardEntry>,
    image_blobs: HashMap<String, Vec<u8>>,
    thumb_cache: HashMap<String, String>,
    rich_blobs: HashMap<String, RichClipboardFormats>,
    persisted_pin_ids: HashSet<String>,
    pub max_entries: usize,
    pub max_memory_bytes: usize,
    pub capture_images: bool,
}

impl Default for ClipboardVault {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardVault {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            image_blobs: HashMap::new(),
            thumb_cache: HashMap::new(),
            rich_blobs: HashMap::new(),
            persisted_pin_ids: HashSet::new(),
            max_entries: DEFAULT_CLIPBOARD_MAX_ENTRIES,
            max_memory_bytes: DEFAULT_CLIPBOARD_MAX_MEMORY_BYTES,
            capture_images: true,
        }
    }

    pub fn configure(&mut self, settings: &ClipboardSettings) {
        self.max_entries = settings
            .max_entries
            .clamp(config::MIN_CLIPBOARD_MAX_ENTRIES, config::MAX_CLIPBOARD_MAX_ENTRIES);
        let mem_mb = settings
            .max_memory_mb
            .clamp(config::MIN_CLIPBOARD_MAX_MEMORY_MB, config::MAX_CLIPBOARD_MAX_MEMORY_MB);
        self.max_memory_bytes = mem_mb * 1024 * 1024;
        self.capture_images = settings.capture_images;
        self.enforce_limits();
    }

    pub fn set_limits(&mut self, max_entries: usize, max_memory_bytes: usize, capture_images: bool) {
        self.max_entries = max_entries.max(1);
        self.max_memory_bytes = max_memory_bytes.max(1024);
        self.capture_images = capture_images;
        self.enforce_limits();
    }

    pub fn ram_usage_bytes(&self) -> usize {
        let img_bytes: usize = self.image_blobs.values().map(Vec::len).sum();
        let thumb_bytes: usize = self.thumb_cache.values().map(String::len).sum();
        let rich_bytes: usize = self.rich_blobs.values().map(RichClipboardFormats::byte_len).sum();
        let text_bytes: usize = self
            .entries
            .iter()
            .map(|e| e.text.len() + e.preview.len())
            .sum();
        img_bytes
            .saturating_add(thumb_bytes)
            .saturating_add(rich_bytes)
            .saturating_add(text_bytes)
    }

    pub fn stats(&self, paused: bool) -> ClipboardVaultStats {
        ClipboardVaultStats {
            entry_count: self.entries.len(),
            pinned_count: self.entries.iter().filter(|e| e.pinned).count(),
            image_count: self.entries.iter().filter(|e| e.kind == "image").count(),
            memory_bytes: self.ram_usage_bytes(),
            max_entries: self.max_entries,
            max_memory_bytes: self.max_memory_bytes,
            paused,
            capture_images: self.capture_images,
        }
    }

    fn purge_blobs_for(&mut self, id: &str) {
        self.image_blobs.remove(id);
        self.thumb_cache.remove(id);
        self.rich_blobs.remove(id);
        self.persisted_pin_ids.remove(id);
    }

    fn prune_orphan_blobs(&mut self) {
        let active_ids: HashSet<&str> = self.entries.iter().map(|e| e.id.as_str()).collect();
        self.image_blobs.retain(|k, _| active_ids.contains(k.as_str()));
        self.thumb_cache.retain(|k, _| active_ids.contains(k.as_str()));
        self.rich_blobs.retain(|k, _| active_ids.contains(k.as_str()));
        self.persisted_pin_ids.retain(|k| active_ids.contains(k.as_str()));
    }

    pub fn enforce_limits(&mut self) {
        // 1. Keep pinned items grouped cleanly at top, preserve recency order within groups,
        //    and enforce entry ceiling without ever evicting pinned entries.
        self.entries.sort_by_key(|c| !c.pinned);
        let pinned_count = self.entries.iter().filter(|c| c.pinned).count();
        let keep_len = self.max_entries.max(pinned_count);
        if self.entries.len() > keep_len {
            let dropped: Vec<String> = self
                .entries
                .drain(keep_len..)
                .map(|e| e.id)
                .collect();
            for id in dropped {
                self.purge_blobs_for(&id);
            }
        }
        self.prune_orphan_blobs();

        // 2. Enforce RAM ceiling (default 80 MiB):
        //    (a) Evict regenerable thumbnail cache first.
        if self.ram_usage_bytes() > self.max_memory_bytes && !self.thumb_cache.is_empty() {
            self.thumb_cache.clear();
        }
        //    (b) Evict oldest unpinned heavy (image / rich) entries first so a few huge
        //        screenshots don't wipe tiny recent text snippets.
        while self.ram_usage_bytes() > self.max_memory_bytes {
            let victim_idx = self
                .entries
                .iter()
                .rposition(|e| {
                    !e.pinned
                        && (self.image_blobs.contains_key(&e.id)
                            || self.rich_blobs.contains_key(&e.id))
                })
                .or_else(|| self.entries.iter().rposition(|e| !e.pinned));
            let Some(idx) = victim_idx else {
                break;
            };
            let removed = self.entries.remove(idx);
            self.purge_blobs_for(&removed.id);
        }
        //    (c) If RAM is still above cap due to pinned images already saved on disk,
        //        release their in-RAM PNG bytes (they stay pinned and reload transparently from disk).
        if self.ram_usage_bytes() > self.max_memory_bytes {
            let evictable_pinned: Vec<String> = self
                .entries
                .iter()
                .rev()
                .filter(|e| {
                    e.pinned
                        && self.persisted_pin_ids.contains(&e.id)
                        && self.image_blobs.contains_key(&e.id)
                })
                .map(|e| e.id.clone())
                .collect();
            for id in evictable_pinned {
                if self.ram_usage_bytes() <= self.max_memory_bytes {
                    break;
                }
                self.image_blobs.remove(&id);
            }
        }
    }

    pub fn hydrate_pinned_texts(&mut self, pinned_texts: &[String]) {
        for raw in pinned_texts {
            let normalized = normalize_clipboard_text(raw);
            if normalized.is_empty() {
                continue;
            }
            if let Some(existing) = self
                .entries
                .iter_mut()
                .find(|c| c.kind != "image" && c.text == normalized)
            {
                let has_rich = existing.has_rich_format;
                let created = existing.created_at_ms;
                *existing = build_clipboard_entry_at(
                    existing.id.clone(),
                    normalized,
                    true,
                    created,
                    has_rich,
                );
            } else {
                self.entries.push(build_clipboard_entry_at(
                    next_clip_id(),
                    normalized,
                    true,
                    now_epoch_ms(),
                    false,
                ));
            }
        }
        self.enforce_limits();
    }

    /// Hydrates metadata-only pinned images (whose PNG files exist in `%LOCALAPPDATA%\PrismBar\clipboard-pins\`)
    /// without eagerly reading binary PNGs into RAM at startup.
    pub fn hydrate_pinned_images(&mut self, pinned_images: &[PinnedClipboardImageMeta]) {
        for meta in pinned_images {
            if !config::is_valid_clipboard_pin_id(&meta.id)
                || meta.hash.trim().is_empty()
                || meta.width == 0
                || meta.height == 0
            {
                continue;
            }
            let existing = self.entries.iter_mut().find(|c| {
                c.kind == "image"
                    && (c.id == meta.id || c.image_hash.as_deref() == Some(meta.hash.as_str()))
            });
            if let Some(entry) = existing {
                entry.pinned = true;
                self.persisted_pin_ids.insert(entry.id.clone());
            } else {
                let created = if meta.created_at_ms > 0 {
                    meta.created_at_ms
                } else {
                    now_epoch_ms()
                };
                self.entries.push(build_image_clipboard_entry(
                    meta.id.clone(),
                    meta.hash.clone(),
                    meta.width,
                    meta.height,
                    meta.byte_size,
                    true,
                    created,
                    meta.label.clone(),
                ));
                self.persisted_pin_ids.insert(meta.id.clone());
            }
        }
        self.enforce_limits();
    }

    pub fn push_text(
        &mut self,
        text: &str,
        rich: Option<RichClipboardFormats>,
        created_at_ms: u64,
    ) -> bool {
        let normalized = normalize_clipboard_text(text);
        if normalized.is_empty() {
            return false;
        }
        let clean_rich = rich.filter(|r| !r.is_empty() && r.byte_len() <= MAX_RICH_FORMAT_BYTES * 2);
        let has_rich = clean_rich.is_some();

        if let Some(pos) = self
            .entries
            .iter()
            .position(|c| c.kind != "image" && c.text == normalized)
        {
            let old = self.entries.remove(pos);
            let id = old.id.clone();
            if let Some(r) = clean_rich {
                self.rich_blobs.insert(id.clone(), r);
            }
            let updated_has_rich = has_rich || self.rich_blobs.contains_key(&id);
            let updated = build_clipboard_entry_at(
                id,
                normalized,
                old.pinned,
                created_at_ms,
                updated_has_rich,
            );
            self.entries.insert(0, updated);
        } else {
            let id = next_clip_id();
            if let Some(r) = clean_rich {
                self.rich_blobs.insert(id.clone(), r);
            }
            self.entries.insert(
                0,
                build_clipboard_entry_at(id, normalized, false, created_at_ms, has_rich),
            );
        }
        self.enforce_limits();
        true
    }

    /// Captures a PNG-compressed image/screenshot into the vault, deduplicating by SHA-256 hash
    /// and strictly enforcing the configurable `max_entries` and `max_memory_bytes` ceilings.
    pub fn push_image(
        &mut self,
        png_bytes: Vec<u8>,
        width: u32,
        height: u32,
        created_at_ms: u64,
    ) -> Option<ClipboardEntry> {
        if !self.capture_images
            || png_bytes.is_empty()
            || width == 0
            || height == 0
            || png_bytes.len() > self.max_memory_bytes
        {
            return None;
        }
        let hash = sha256_hex(&png_bytes);
        let byte_size = png_bytes.len();
        if let Some(pos) = self
            .entries
            .iter()
            .position(|c| c.kind == "image" && c.image_hash.as_deref() == Some(hash.as_str()))
        {
            let old = self.entries.remove(pos);
            let id = old.id.clone();
            let entry = build_image_clipboard_entry(
                id.clone(),
                hash,
                width,
                height,
                byte_size,
                old.pinned,
                created_at_ms,
                Some(old.text),
            );
            self.image_blobs.insert(id, png_bytes);
            self.entries.insert(0, entry.clone());
            self.enforce_limits();
            return Some(entry);
        }

        let id = next_image_clip_id(&hash);
        let entry = build_image_clipboard_entry(
            id.clone(),
            hash,
            width,
            height,
            byte_size,
            false,
            created_at_ms,
            None,
        );
        self.image_blobs.insert(id, png_bytes);
        self.entries.insert(0, entry.clone());
        self.enforce_limits();
        // Verify the newly inserted entry survived limits
        self.entries.iter().find(|e| e.id == entry.id).cloned()
    }

    pub fn toggle_pin(&mut self, id: &str) -> Option<ClipboardEntry> {
        let next_pinned = !self.entries.iter().find(|c| c.id == id)?.pinned;
        self.set_pin_state(id, next_pinned, None)
    }

    /// Atomically sets pin state for `id`. When unpinning a disk-backed image, clears
    /// `persisted_pin_ids` and restores `restored_png` into `image_blobs` BEFORE calling
    /// `enforce_limits()` so step (c) cannot evict its bytes out from under it — guaranteeing
    /// the entry either stays intact in RAM or is cleanly evicted with zero orphaned 0-byte cards.
    pub fn set_pin_state(
        &mut self,
        id: &str,
        pinned: bool,
        restored_png: Option<Vec<u8>>,
    ) -> Option<ClipboardEntry> {
        let pos = self.entries.iter().position(|c| c.id == id)?;
        let is_image = self.entries[pos].kind == "image";
        self.entries[pos].pinned = pinned;

        if is_image && !pinned {
            self.persisted_pin_ids.remove(id);
            if !self.image_blobs.contains_key(id) {
                if let Some(bytes) = restored_png.filter(|b| !b.is_empty()) {
                    self.image_blobs.insert(id.to_string(), bytes);
                } else {
                    // Backing bytes are unavailable in both RAM and disk: remove the broken card
                    // rather than leaving an unpinned 0-byte screenshot entry.
                    let removed = self.entries.remove(pos);
                    self.purge_blobs_for(id);
                    self.enforce_limits();
                    return Some(removed);
                }
            }
        }

        let updated = self.entries[pos].clone();
        self.enforce_limits();
        Some(updated)
    }

    pub fn set_image_persisted(&mut self, id: &str, persisted: bool) {
        if persisted {
            self.persisted_pin_ids.insert(id.to_string());
        } else {
            self.persisted_pin_ids.remove(id);
        }
    }

    pub fn cache_image_blob(&mut self, id: &str, png_bytes: Vec<u8>) {
        if self.entries.iter().any(|e| e.id == id && e.kind == "image") {
            self.image_blobs.insert(id.to_string(), png_bytes);
            self.enforce_limits();
        }
    }

    pub fn get_image_blob(&self, id: &str) -> Option<&[u8]> {
        self.image_blobs.get(id).map(Vec::as_slice)
    }

    pub fn get_rich_formats(&self, id: &str) -> Option<&RichClipboardFormats> {
        self.rich_blobs.get(id)
    }

    pub fn get_cached_thumbnail(&self, id: &str) -> Option<&str> {
        self.thumb_cache.get(id).map(String::as_str)
    }

    pub fn cache_thumbnail(&mut self, id: &str, data_url: String) {
        if self.entries.iter().any(|e| e.id == id && e.kind == "image") {
            self.thumb_cache.insert(id.to_string(), data_url);
            if self.ram_usage_bytes() > self.max_memory_bytes {
                // Keep at least the just-requested thumbnail if it fits; drop older cached thumbs.
                let keep_id = id.to_string();
                let stale_keys: Vec<String> = self
                    .thumb_cache
                    .keys()
                    .filter(|k| k.as_str() != keep_id.as_str())
                    .cloned()
                    .collect();
                for k in stale_keys {
                    self.thumb_cache.remove(&k);
                    if self.ram_usage_bytes() <= self.max_memory_bytes {
                        break;
                    }
                }
            }
        }
    }

    pub fn delete_entry(&mut self, id: &str) -> Option<ClipboardEntry> {
        let pos = self.entries.iter().position(|c| c.id == id)?;
        let removed = self.entries.remove(pos);
        self.purge_blobs_for(id);
        Some(removed)
    }

    pub fn clear_unpinned(&mut self) {
        let removed_ids: Vec<String> = self
            .entries
            .iter()
            .filter(|c| !c.pinned)
            .map(|c| c.id.clone())
            .collect();
        self.entries.retain(|c| c.pinned);
        for id in removed_ids {
            self.purge_blobs_for(&id);
        }
    }
}

pub fn configure_clipboard_vault(settings: &ClipboardSettings) -> Vec<ClipboardEntry> {
    let mut vault = config::lock_unpoisoned(clipboard_vault());
    vault.configure(settings);
    vault.entries.clone()
}

pub fn get_clipboard_vault_stats() -> ClipboardVaultStats {
    let paused = is_clipboard_paused();
    let vault = config::lock_unpoisoned(clipboard_vault());
    vault.stats(paused)
}

pub fn hydrate_pinned_clipboard(pinned_texts: &[String]) -> Vec<ClipboardEntry> {
    let mut vault = config::lock_unpoisoned(clipboard_vault());
    vault.hydrate_pinned_texts(pinned_texts);
    vault.entries.clone()
}

pub fn hydrate_pinned_clipboard_images(
    pinned_images: &[PinnedClipboardImageMeta],
) -> Vec<ClipboardEntry> {
    let existing: Vec<PinnedClipboardImageMeta> = pinned_images
        .iter()
        .filter(|meta| {
            config::clipboard_pin_file_path(&meta.id).is_some_and(|p| p.is_file())
        })
        .cloned()
        .collect();
    let mut vault = config::lock_unpoisoned(clipboard_vault());
    vault.hydrate_pinned_images(&existing);
    vault.entries.clone()
}

pub fn get_clipboard_history() -> Vec<ClipboardEntry> {
    config::lock_unpoisoned(clipboard_vault()).entries.clone()
}

pub fn get_clipboard_entry(id: &str) -> Option<ClipboardEntry> {
    config::lock_unpoisoned(clipboard_vault())
        .entries
        .iter()
        .find(|e| e.id == id)
        .cloned()
}

pub fn get_clipboard_image_png_bytes(id: &str) -> Option<Vec<u8>> {
    if let Some(bytes) = config::lock_unpoisoned(clipboard_vault()).get_image_blob(id) {
        return Some(bytes.to_vec());
    }
    load_pinned_image_file(id).ok()
}

/// Lazy IPC image thumbnail loader (`AD-14` §1 — NEVER uses `prismql`).
pub fn get_clipboard_image_thumbnail(id: &str) -> Option<String> {
    {
        let vault = config::lock_unpoisoned(clipboard_vault());
        if let Some(cached) = vault.get_cached_thumbnail(id) {
            return Some(cached.to_string());
        }
        if !vault.entries.iter().any(|e| e.id == id && e.kind == "image") {
            return None;
        }
    }
    let png_bytes = get_clipboard_image_png_bytes(id)?;
    let data_url =
        build_png_thumbnail_data_url(&png_bytes, CLIPBOARD_THUMB_MAX_W, CLIPBOARD_THUMB_MAX_H)
            .ok()?;
    config::lock_unpoisoned(clipboard_vault()).cache_thumbnail(id, data_url.clone());
    Some(data_url)
}

pub fn set_clipboard_pin_atomic(
    id: &str,
    pinned: bool,
    restored_png: Option<Vec<u8>>,
    mark_persisted_on_pin: bool,
) -> (Option<ClipboardEntry>, Vec<ClipboardEntry>) {
    let mut vault = config::lock_unpoisoned(clipboard_vault());
    let outcome = vault.set_pin_state(id, pinned, restored_png);
    if pinned && mark_persisted_on_pin && outcome.is_some() {
        vault.set_image_persisted(id, true);
    }
    (outcome, vault.entries.clone())
}

pub fn toggle_clipboard_pin(id: &str) -> Vec<ClipboardEntry> {
    let mut vault = config::lock_unpoisoned(clipboard_vault());
    let _ = vault.toggle_pin(id);
    vault.entries.clone()
}

pub fn delete_clipboard_entry(id: &str) -> Vec<ClipboardEntry> {
    let mut vault = config::lock_unpoisoned(clipboard_vault());
    let _ = vault.delete_entry(id);
    vault.entries.clone()
}

pub fn clear_unpinned_clipboard() -> Vec<ClipboardEntry> {
    let mut vault = config::lock_unpoisoned(clipboard_vault());
    vault.clear_unpinned();
    vault.entries.clone()
}

pub fn set_clipboard_paused(paused: bool) -> bool {
    CLIPBOARD_PAUSED.store(paused, Ordering::Release);
    paused
}

pub fn is_clipboard_paused() -> bool {
    CLIPBOARD_PAUSED.load(Ordering::Acquire)
}

/// Builds an atomic 4-event `[VK_CONTROL down, 'V' down, 'V' up, VK_CONTROL up]` `SendInput` batch.
pub fn build_ctrl_v_inputs() -> [INPUT; 4] {
    [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(b'V' as u16),
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(b'V' as u16),
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
    ]
}

/// Builds a `Ctrl+V` `SendInput` batch that cleanly releases physically held `LShift`/`RShift`
/// first so `Shift+Enter` plain-text paste never turns into `Ctrl+Shift+V` in the target app.
pub fn build_ctrl_v_inputs_with_shift_release(
    release_lshift: bool,
    release_rshift: bool,
) -> Vec<INPUT> {
    let mut out = Vec::with_capacity(6);
    if release_lshift {
        out.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LSHIFT,
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        });
    }
    if release_rshift {
        out.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_RSHIFT,
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        });
    }
    out.extend_from_slice(&build_ctrl_v_inputs());
    out
}

fn send_ctrl_v_input(release_held_shift: bool) -> Result<(), String> {
    let inputs = if release_held_shift {
        let lshift_down = unsafe { (GetAsyncKeyState(VK_LSHIFT.0 as i32) as u16 & 0x8000) != 0 };
        let rshift_down = unsafe { (GetAsyncKeyState(VK_RSHIFT.0 as i32) as u16 & 0x8000) != 0 };
        build_ctrl_v_inputs_with_shift_release(lshift_down, rshift_down)
    } else {
        build_ctrl_v_inputs().to_vec()
    };
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("Не удалось вставить (целевое окно заблокировало ввод)".to_string())
    }
}

fn is_valid_external_hwnd(raw: isize, own_pid: u32) -> bool {
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut _);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid != 0 && pid != own_pid
    }
}

fn is_valid_paste_target_hwnd(raw: isize, excluded_hwnds: &[isize]) -> bool {
    if raw == 0 || excluded_hwnds.contains(&raw) {
        return false;
    }
    let hwnd = HWND(raw as *mut _);
    unsafe { IsWindow(hwnd).as_bool() }
}

/// Polls until an external (non-TestBar) foreground window owns input focus, up to
/// `max_attempts` checks spaced by `step_delay_ms`.
pub fn wait_for_external_foreground<FPoll>(
    max_attempts: usize,
    step_delay_ms: u64,
    mut is_external_fg: FPoll,
) -> bool
where
    FPoll: FnMut() -> bool,
{
    let attempts = max_attempts.max(1);
    for attempt in 0..attempts {
        if is_external_fg() {
            return true;
        }
        if attempt + 1 < attempts && step_delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(step_delay_ms));
        }
    }
    false
}

fn paste_clipboard_text_with_ops<FWrite, FValid, FFocus, FWaitFg, FSend>(
    target_hwnd: isize,
    fallback_hwnd: isize,
    text: &str,
    mut write_clip: FWrite,
    mut is_valid_external: FValid,
    mut focus_hwnd: FFocus,
    mut wait_external_fg: FWaitFg,
    mut send_ctrl_v: FSend,
) -> Result<(), String>
where
    FWrite: FnMut(&str) -> Result<(), String>,
    FValid: FnMut(isize) -> bool,
    FFocus: FnMut(isize),
    FWaitFg: FnMut() -> bool,
    FSend: FnMut() -> Result<(), String>,
{
    if text.is_empty() {
        return Err("Пустой текст для вставки".to_string());
    }
    // Always write to the Windows clipboard first so the entry is safely copied even if focus fails.
    write_clip(text)?;

    let resolved_hwnd = if target_hwnd != 0 && is_valid_external(target_hwnd) {
        target_hwnd
    } else if fallback_hwnd != 0 && is_valid_external(fallback_hwnd) {
        fallback_hwnd
    } else {
        0
    };

    if resolved_hwnd == 0 {
        return Err(
            "Текст скопирован в буфер, но нет внешнего целевого окна для вставки".to_string(),
        );
    }

    focus_hwnd(resolved_hwnd);
    if !wait_external_fg() {
        return Err(
            "Текст скопирован в буфер, но не удалось вернуть фокус целевому окну для вставки"
                .to_string(),
        );
    }

    send_ctrl_v()
}

/// Writes `text` safely to the Windows clipboard (with self-recapture ignore guard), restores
/// focus to `target_hwnd` (or last tracked external foreground window if `target_hwnd == 0`),
/// verifies `GetForegroundWindow()` actually left TestBar, and injects `Ctrl+V` via `SendInput`.
pub fn paste_clipboard_text(target_hwnd: isize, text: &str) -> Result<(), String> {
    let own_pid = unsafe { GetCurrentProcessId() };
    let fallback_hwnd = last_fg_store().lock().ok().map(|g| *g).unwrap_or(0);
    paste_clipboard_text_with_ops(
        target_hwnd,
        fallback_hwnd,
        text,
        |t| write_clipboard_text_ex(t, None, true),
        |h| is_valid_external_hwnd(h, own_pid),
        |h| focus_or_toggle_window(h, false),
        || {
            wait_for_external_foreground(16, 10, || {
                let fg = unsafe { GetForegroundWindow() };
                is_valid_external_hwnd(fg.0 as isize, own_pid)
            })
        },
        || send_ctrl_v_input(false),
    )
}

/// Copies a vault item (text with optional rich formats, plain text only, or full-resolution PNG
/// image) onto the Windows clipboard while advancing the `GetClipboardSequenceNumber()` ignore guard.
pub fn copy_clipboard_item_by_id(id: &str, plain_text: bool) -> Result<(), String> {
    let (entry, rich, png_opt) = {
        let vault = config::lock_unpoisoned(clipboard_vault());
        let entry = vault
            .entries
            .iter()
            .find(|e| e.id == id)
            .cloned()
            .ok_or_else(|| "Запись буфера обмена не найдена".to_string())?;
        let rich = if plain_text || entry.kind == "image" {
            None
        } else {
            vault.get_rich_formats(id).cloned()
        };
        let png_opt = if entry.kind == "image" {
            vault.get_image_blob(id).map(|b| b.to_vec())
        } else {
            None
        };
        (entry, rich, png_opt)
    };

    if entry.kind == "image" {
        let png_bytes = match png_opt {
            Some(b) => b,
            None => load_pinned_image_file(&entry.id)?,
        };
        write_clipboard_image_png(&png_bytes, true)
    } else {
        write_clipboard_text_ex(&entry.text, rich.as_ref(), true)
    }
}

/// Writes vault item `id` to the Windows clipboard (`plain_text == true` strips HTML/RTF to pure
/// `CF_UNICODETEXT`), restores `target_hwnd` (supporting both external apps and PrismBar desktop
/// windows while excluding shell overlays), verifies focus, and injects `Ctrl+V` (`AD-14` §1).
pub fn paste_clipboard_item_by_id(
    target_hwnd: isize,
    excluded_shell_hwnds: &[isize],
    id: &str,
    plain_text: bool,
) -> Result<(), String> {
    copy_clipboard_item_by_id(id, plain_text)?;

    let fallback_hwnd = last_fg_store().lock().ok().map(|g| *g).unwrap_or(0);
    let resolved_hwnd = if is_valid_paste_target_hwnd(target_hwnd, excluded_shell_hwnds) {
        target_hwnd
    } else if is_valid_paste_target_hwnd(fallback_hwnd, excluded_shell_hwnds) {
        fallback_hwnd
    } else {
        0
    };

    if resolved_hwnd == 0 {
        return Err(
            "Скопировано в буфер, но нет целевого окна для автоматической вставки".to_string(),
        );
    }

    focus_or_toggle_window(resolved_hwnd, false);
    let fg_ok = wait_for_external_foreground(18, 10, || {
        let fg = unsafe { GetForegroundWindow() };
        let fg_raw = fg.0 as isize;
        fg_raw != 0
            && is_valid_paste_target_hwnd(fg_raw, excluded_shell_hwnds)
            && !crate::win_shell::is_hwnd_native_start_menu_raw(fg_raw)
    });
    if !fg_ok {
        return Err(
            "Скопировано в буфер, но не удалось вернуть фокус целевому окну".to_string(),
        );
    }

    send_ctrl_v_input(plain_text)
}

pub fn start_clipboard_listener<F>(
    initial_settings: &ClipboardSettings,
    initial_pinned: &[String],
    initial_pinned_images: &[PinnedClipboardImageMeta],
    on_change: F,
) where
    F: Fn(Vec<ClipboardEntry>) + Send + Sync + 'static,
{
    let _ = configure_clipboard_vault(initial_settings);
    let _ = hydrate_pinned_clipboard(initial_pinned);
    let _ = hydrate_pinned_clipboard_images(initial_pinned_images);

    if !is_clipboard_paused() {
        let (capture_images, max_mem) = {
            let v = config::lock_unpoisoned(clipboard_vault());
            (v.capture_images, v.max_memory_bytes)
        };
        if let Some(initial) = read_clipboard_payload_attempts(
            CLIPBOARD_OPEN_RETRY_ATTEMPTS,
            CLIPBOARD_OPEN_RETRY_DELAY_MS,
            capture_images,
            max_mem,
            true,
        ) {
            let mut vault = config::lock_unpoisoned(clipboard_vault());
            match initial {
                CapturedClipboardPayload::Text { text, rich } => {
                    let _ = vault.push_text(&text, rich, now_epoch_ms());
                }
                CapturedClipboardPayload::Image {
                    png_bytes,
                    width,
                    height,
                } => {
                    let _ = vault.push_image(png_bytes, width, height, now_epoch_ms());
                }
            }
        }
    }

    static CLIP_NOTIFY_TX: OnceLock<mpsc::SyncSender<()>> = OnceLock::new();
    let (tx, rx) = mpsc::sync_channel::<()>(8);
    let _ = CLIP_NOTIFY_TX.set(tx);

    // Dedicated worker thread performs retry-capable text + PNG image reads OFF the WndProc pump.
    let _ = std::thread::Builder::new()
        .name("prismbar-clip-worker".to_string())
        .spawn(move || {
            while rx.recv().is_ok() {
                // Drain coalesced bursts before reading
                while rx.try_recv().is_ok() {}
                if is_clipboard_paused() {
                    continue;
                }
                let cur_seq = unsafe { GetClipboardSequenceNumber() };
                if should_ignore_clipboard_sequence(
                    cur_seq,
                    IGNORED_CLIP_SEQ.load(Ordering::Acquire),
                ) {
                    continue;
                }
                let (capture_images, max_mem) = {
                    let v = config::lock_unpoisoned(clipboard_vault());
                    (v.capture_images, v.max_memory_bytes)
                };
                if let Some(payload) = read_clipboard_payload_attempts(
                    CLIPBOARD_OPEN_RETRY_ATTEMPTS,
                    CLIPBOARD_OPEN_RETRY_DELAY_MS,
                    capture_images,
                    max_mem,
                    true,
                ) {
                    let changed = {
                        let mut vault = config::lock_unpoisoned(clipboard_vault());
                        match payload {
                            CapturedClipboardPayload::Text { text, rich } => {
                                vault.push_text(&text, rich, now_epoch_ms())
                            }
                            CapturedClipboardPayload::Image {
                                png_bytes,
                                width,
                                height,
                            } => vault
                                .push_image(png_bytes, width, height, now_epoch_ms())
                                .is_some(),
                        }
                    };
                    if changed {
                        on_change(get_clipboard_history());
                    }
                }
            }
        });

    let _ = std::thread::Builder::new()
        .name("prismbar-clip-pump".to_string())
        .spawn(|| unsafe {
            extern "system" fn wnd_proc(
                hwnd: HWND,
                msg: u32,
                wparam: WPARAM,
                lparam: LPARAM,
            ) -> LRESULT {
                if msg == WM_CLIPBOARDUPDATE {
                    if !is_clipboard_paused() {
                        if let Some(tx) = CLIP_NOTIFY_TX.get() {
                            let _ = tx.try_send(());
                        }
                    }
                    return LRESULT(0);
                }
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }

            let cls = wide("TestBarClipboardListener");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                lpszClassName: PCWSTR(cls.as_ptr()),
                ..Default::default()
            };
            RegisterClassW(&wc);
            if let Ok(hwnd) = CreateWindowExW(
                Default::default(),
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                Default::default(),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                None,
                None,
            ) {
                let _ = AddClipboardFormatListener(hwnd);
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
        });
}

// ======================= WIN-CHORD SENDINPUT HELPERS =======================

/// Builds an atomic 4-event `[VK_LWIN down, vk down, vk up, VK_LWIN up]` `SendInput` batch.
/// Tagged with `TESTBAR_INJECTED_EXTRA_INFO` so TestBar's `WH_KEYBOARD_LL` hook recognizes
/// our own `Win+N`/`Win+B` chords and passes them through while still intercepting untagged
/// external injected `VK_LWIN` taps from third-party tools.
pub fn build_win_chord_inputs(vk: u16) -> [INPUT; 4] {
    [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    dwFlags: KEYEVENTF_EXTENDEDKEY,
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    dwFlags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
    ]
}

fn send_win_chord(vk: u16) -> Result<(), String> {
    let inputs = build_win_chord_inputs(vk);
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err("Не удалось отправить системную комбинацию клавиш".to_string())
    }
}

fn send_single_vk(vk: VIRTUAL_KEY) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    ..Default::default()
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn find_shell_tray_hwnd() -> Option<HWND> {
    crate::tray_spy::find_real_explorer_shell_tray_hwnd()
}

fn find_native_tray_overflow_hwnd() -> Option<HWND> {
    unsafe {
        let cls = wide("TopLevelWindowForOverflowXamlIsland");
        FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
            .ok()
            .filter(|h| !h.0.is_null())
    }
}

pub fn is_native_shell_tray_visible() -> bool {
    find_shell_tray_hwnd()
        .map(|hwnd| unsafe { IsWindowVisible(hwnd).as_bool() })
        .unwrap_or(false)
}

fn is_native_tray_or_overflow_focused(tray_hwnd: HWND) -> bool {
    unsafe {
        if let Some(ov) = find_native_tray_overflow_hwnd() {
            if IsWindowVisible(ov).as_bool() {
                return true;
            }
        }
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        if fg == tray_hwnd {
            return true;
        }
        let mut cls_buf = [0u16; 96];
        let len = GetClassNameW(fg, &mut cls_buf);
        if len > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
            if matches!(
                cls.as_str(),
                "TopLevelWindowForOverflowXamlIsland"
                    | "NotifyIconOverflowWindow"
                    | "Shell_TrayWnd"
                    | "Xaml_WindowedPopupClass"
                    | "#32768"
            ) {
                return true;
            }
        }
        false
    }
}

/// Triggers native Windows 11 Notification Center via `Win+N` (`AD-7`, zero MSIX `UserNotificationListener`).
pub fn open_windows_notifications() -> Result<(), String> {
    send_win_chord(b'N' as u16)
}

/// Triggers native Windows system tray overflow (`Win+B` + `Enter`) cleanly.
/// When `Shell_TrayWnd` is hidden under TestBar, temporarily reveals it so Windows 11's XAML
/// overflow flyout actually opens, then spawns a bounded watcher thread that re-hides
/// `Shell_TrayWnd` once the overflow closes or loses focus.
static NATIVE_TRAY_TEMP_REVEAL_ACTIVE: AtomicBool = AtomicBool::new(false);
static NATIVE_TRAY_PROBE_DEPTH: AtomicU32 = AtomicU32::new(0);

/// Returns `true` while PrismBar has temporarily unhidden `Shell_TrayWnd` to open the native
/// Windows tray overflow, pausing the taskbar watchdog.
pub fn is_native_tray_temp_reveal_active() -> bool {
    NATIVE_TRAY_TEMP_REVEAL_ACTIVE.load(Ordering::Acquire)
}

/// Reference-counted tray probe depth guard (`M2`): overlapping `open_tray_app_native_menu` calls
/// cannot clear each other's flyout protection prematurely.
pub fn enter_native_tray_probe() {
    NATIVE_TRAY_PROBE_DEPTH.fetch_add(1, Ordering::AcqRel);
}

pub fn exit_native_tray_probe() {
    let _ = NATIVE_TRAY_PROBE_DEPTH.fetch_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
        Some(cur.saturating_sub(1))
    });
}

pub fn is_native_tray_probe_in_progress() -> bool {
    NATIVE_TRAY_PROBE_DEPTH.load(Ordering::Acquire) > 0
}

/// Pure helper deciding whether a native tray call owns temporary reveal/re-hide lifecycle.
/// Returns `true` both when `Shell_TrayWnd` is currently hidden AND when it is only visible
/// because an earlier PrismBar temporary reveal is still active (preventing re-entrant races).
pub fn should_manage_temp_tray_reveal(shell_tray_visible: bool, temp_reveal_active: bool) -> bool {
    !shell_tray_visible || temp_reveal_active
}

/// Atomically clears any orphaned `NATIVE_TRAY_TEMP_REVEAL_ACTIVE` flag left by an earlier
/// `trigger_native_tray_overflow` fallback — ALWAYS clearing the flag even if `Shell_TrayWnd` is
/// temporarily absent during an Explorer restart (`H7`), and hiding `Shell_TrayWnd` when present.
/// Must be called while holding `NATIVE_TRAY_OP_LOCK`.
fn reclaim_orphaned_temp_tray_reveal_locked(tray_opt: Option<HWND>) -> bool {
    if NATIVE_TRAY_TEMP_REVEAL_ACTIVE.swap(false, Ordering::AcqRel) {
        if !crate::win_shell::is_restore_in_progress() {
            if let Some(tray_hwnd) = tray_opt {
                unsafe {
                    if IsWindow(tray_hwnd).as_bool() {
                        let _ = ShowWindow(tray_hwnd, SW_HIDE);
                    }
                }
            }
        }
        return true;
    }
    false
}

/// Restores any displaced `TopLevelWindowForOverflowXamlIsland` canonical origin owned by a
/// superseded right-click cleanup worker (`M2`). Must be called while holding `NATIVE_TRAY_OP_LOCK`.
fn restore_displaced_overflow_origin_locked() {
    if crate::win_shell::is_restore_in_progress() {
        return;
    }
    if let Some((saved_raw, ox, oy)) = take_overflow_canonical_origin() {
        let saved_hwnd = HWND(saved_raw as *mut _);
        unsafe {
            if IsWindow(saved_hwnd).as_bool() {
                if IsWindowVisible(saved_hwnd).as_bool() {
                    let _ = ShowWindow(saved_hwnd, SW_HIDE);
                }
                let _ = SetWindowPos(
                    saved_hwnd,
                    HWND::default(),
                    ox,
                    oy,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

pub fn trigger_native_tray_overflow() -> Result<(), String> {
    let op_gen = NATIVE_TRAY_WATCHER_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let _op_guard = crate::config::lock_unpoisoned(&NATIVE_TRAY_OP_LOCK);
    let tray_opt = find_shell_tray_hwnd();
    let reclaimed_temp = reclaim_orphaned_temp_tray_reveal_locked(tray_opt);
    restore_displaced_overflow_origin_locked();
    if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen {
        return Ok(());
    }
    let was_visible = !reclaimed_temp && is_native_shell_tray_visible();

    // First attempt: invoke the Windows 11 XAML composition bridge chevron directly while
    // `Shell_TrayWnd` stays completely hidden (zero bottom-taskbar flash on Win11 24H2/25H2!).
    if !was_visible {
        if let Some(tray_hwnd) = tray_opt {
            if invoke_native_tray_chevron_uia(tray_hwnd) {
                for _ in 0..14 {
                    if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen {
                        return Ok(());
                    }
                    std::thread::sleep(Duration::from_millis(25));
                    if find_native_tray_overflow_hwnd()
                        .is_some_and(|ov| unsafe { IsWindowVisible(ov).as_bool() })
                    {
                        return Ok(());
                    }
                }
            }
        }
    }

    if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen {
        return Ok(());
    }

    let owns_temp_reveal =
        should_manage_temp_tray_reveal(was_visible, is_native_tray_temp_reveal_active());
    let reveal_gen = if owns_temp_reveal { Some(op_gen) } else { None };

    if owns_temp_reveal {
        if let Some(tray_hwnd) = tray_opt {
            NATIVE_TRAY_TEMP_REVEAL_ACTIVE.store(true, Ordering::Release);
            if !was_visible {
                unsafe {
                    let _ = ShowWindow(tray_hwnd, SW_SHOWNOACTIVATE);
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }

    // Prefer direct UIA InvokePattern on the "Show hidden icons" chevron (zero Win+B / VK_LWIN
    // key synthesis, so native Windows Start can never pop up accidentally).
    let invoked_via_uia = tray_opt
        .map(invoke_native_tray_chevron_uia)
        .unwrap_or(false);

    if !invoked_via_uia {
        if let Err(err) = send_win_chord(b'B' as u16) {
            if let Some(gen) = reveal_gen {
                if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) == gen {
                    NATIVE_TRAY_TEMP_REVEAL_ACTIVE.store(false, Ordering::Release);
                    if let Some(tray_hwnd) = tray_opt {
                        unsafe {
                            if IsWindow(tray_hwnd).as_bool() {
                                let _ = ShowWindow(tray_hwnd, SW_HIDE);
                            }
                        }
                    }
                }
            }
            return Err(err);
        }
    }

    if !owns_temp_reveal {
        if !invoked_via_uia {
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(60));
                send_single_vk(VK_RETURN);
            });
        }
    } else if let (Some(tray_hwnd), Some(gen)) = (tray_opt, reveal_gen) {
        let tray_raw = tray_hwnd.0 as isize;
        let spawn_res = std::thread::Builder::new()
            .name("prismbar-native-tray-watcher".to_string())
            .spawn(move || {
                if !invoked_via_uia {
                    std::thread::sleep(Duration::from_millis(80));
                    if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != gen {
                        return;
                    }
                    send_single_vk(VK_RETURN);
                }

                let hwnd = HWND(tray_raw as *mut _);
                let started = Instant::now();
                let mut saw_overflow_active = false;
                let max_watch = Duration::from_secs(15);
                let initial_grace = Duration::from_millis(900);

                while started.elapsed() < max_watch {
                    std::thread::sleep(Duration::from_millis(150));
                    if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != gen
                        || crate::win_shell::is_restore_in_progress()
                    {
                        let _lock = crate::config::lock_unpoisoned(&NATIVE_TRAY_OP_LOCK);
                        if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) == gen {
                            NATIVE_TRAY_TEMP_REVEAL_ACTIVE.store(false, Ordering::Release);
                        }
                        return;
                    }
                    let active = is_native_tray_or_overflow_focused(hwnd);
                    if active {
                        saw_overflow_active = true;
                        continue;
                    }
                    if saw_overflow_active || started.elapsed() >= initial_grace {
                        break;
                    }
                }

                let _lock = crate::config::lock_unpoisoned(&NATIVE_TRAY_OP_LOCK);
                if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) == gen {
                    NATIVE_TRAY_TEMP_REVEAL_ACTIVE.store(false, Ordering::Release);
                    if !crate::win_shell::is_restore_in_progress() {
                        unsafe {
                            if IsWindow(hwnd).as_bool() {
                                let _ = ShowWindow(hwnd, SW_HIDE);
                            }
                        }
                    }
                }
            });
        if spawn_res.is_err() {
            NATIVE_TRAY_TEMP_REVEAL_ACTIVE.store(false, Ordering::Release);
            if !crate::win_shell::is_restore_in_progress() {
                unsafe {
                    if IsWindow(tray_hwnd).as_bool() {
                        let _ = ShowWindow(tray_hwnd, SW_HIDE);
                    }
                }
            }
        }
    }
    Ok(())
}

fn normalize_uia_token(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn is_tray_chevron_uia_name(lower: &str) -> bool {
    lower.contains("show hidden icons")
        || lower.contains("показать скрытые значки")
        || lower.contains("отображать скрытые значки")
        || lower.contains("скрытые значки")
        || lower.contains("notification chevron")
}

/// Identifies strictly the system tray overflow chevron ("Show hidden icons" / "Показать скрытые значки").
/// NOTE: On Windows 11 Build 26200+, `AutomationId == "SystemTrayIcon"` is shared across Volume,
/// Clock, Network, Input, Privacy, AND the chevron — so bare `SystemTrayIcon` must NEVER match!
fn is_tray_chevron_uia_element(name_low: &str, cls_low: &str, auto_id_low: &str) -> bool {
    is_tray_chevron_uia_name(name_low)
        || auto_id_low.contains("showhiddenicons")
        || cls_low.contains("chevronicon")
}

/// Rejects built-in Windows 11 system tray tiles (clock, volume, network, privacy indicators)
/// so third-party tray menu matching can never click a system indicator.
pub fn is_system_tray_builtin_control(class_name: &str, element_name: &str) -> bool {
    let cls_low = class_name.trim().to_ascii_lowercase();
    if cls_low.contains("omnibutton")
        || cls_low.contains("accenttext")
        || cls_low.contains("accentbutton")
        || cls_low.contains("chevronicon")
    {
        return true;
    }
    let name_low = element_name.trim().to_lowercase();
    is_tray_chevron_uia_name(&name_low)
}

/// Enumerates descendant HWNDs of `parent_hwnd` to find Windows 11 XAML composition bridge hosts
/// (`Windows.UI.Composition.DesktopWindowContentBridge` / `*Xaml*`).
/// On Windows 11 24H2/25H2 (Build 26200+), querying UIA directly on `Shell_TrayWnd` or
/// `TrayNotifyWnd` returns 0 descendants while `Shell_TrayWnd` is hidden, whereas its child
/// `DesktopWindowContentBridge` exposes all live tray UIA elements (including the chevron with
/// working `InvokePattern`) WITHOUT ever revealing `Shell_TrayWnd`.
fn collect_xaml_bridge_roots(parent_hwnd: HWND) -> Vec<HWND> {
    let mut bridges: Vec<HWND> = Vec::new();
    let mut notify_fallback: Vec<HWND> = Vec::new();

    struct EnumCtx {
        bridges: *mut Vec<HWND>,
        notify_fallback: *mut Vec<HWND>,
    }

    unsafe extern "system" fn enum_child_proc(child: HWND, lparam: LPARAM) -> BOOL {
        if child.0.is_null() {
            return BOOL(1);
        }
        let ctx = &mut *(lparam.0 as *mut EnumCtx);
        let mut cls_buf = [0u16; 128];
        let len = GetClassNameW(child, &mut cls_buf);
        if len > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
            let cls_low = cls.to_ascii_lowercase();
            if cls_low.contains("desktopwindowcontentbridge") || cls_low.contains("xaml") {
                (*ctx.bridges).push(child);
            } else if cls_low == "traynotifywnd" {
                (*ctx.notify_fallback).push(child);
            }
        }
        BOOL(1)
    }

    unsafe {
        if !parent_hwnd.0.is_null() && IsWindow(parent_hwnd).as_bool() {
            let mut ctx = EnumCtx {
                bridges: &mut bridges,
                notify_fallback: &mut notify_fallback,
            };
            let _ = EnumChildWindows(
                parent_hwnd,
                Some(enum_child_proc),
                LPARAM(&mut ctx as *mut EnumCtx as isize),
            );
        }
    }

    let mut ordered: Vec<HWND> = Vec::with_capacity(bridges.len() + notify_fallback.len() + 1);
    let mut seen: HashSet<isize> = HashSet::new();
    for h in bridges
        .into_iter()
        .chain(notify_fallback.into_iter())
        .chain(std::iter::once(parent_hwnd))
    {
        let raw = h.0 as isize;
        if raw != 0 && seen.insert(raw) {
            ordered.push(h);
        }
    }
    ordered
}

/// Pure helper computing a monitor-clamped origin `(x, y)` for `TopLevelWindowForOverflowXamlIsland`
/// so a target icon at offset `(icon_dx, icon_dy)` inside the overflow window lands directly under
/// the user's right-click cursor `(cursor_x, cursor_y)` and the app's native context menu opens in place.
pub fn compute_repositioned_overflow_origin(
    cursor: (i32, i32),
    icon_offset_in_window: (i32, i32),
    window_size: (i32, i32),
    work_area: (i32, i32, i32, i32),
) -> (i32, i32) {
    let (wl, wt, wr, wb) = work_area;
    let max_x = (wr - window_size.0).max(wl);
    let max_y = (wb - window_size.1).max(wt);
    let desired_x = cursor.0 - icon_offset_in_window.0;
    let desired_y = cursor.1 - icon_offset_in_window.1;
    (desired_x.clamp(wl, max_x), desired_y.clamp(wt, max_y))
}

/// Directly invokes Windows 11's native system tray overflow chevron via `IUIAutomationInvokePattern`
/// (with `LegacyIAccessiblePattern::DoDefaultAction` fallback) directly on the XAML composition
/// bridge (`Windows.UI.Composition.DesktopWindowContentBridge`), working even while `Shell_TrayWnd`
/// remains `SW_HIDE` — ZERO taskbar flash and ZERO `Win+B` (`VK_LWIN`) key synthesis.
fn invoke_native_tray_chevron_uia(tray_hwnd: HWND) -> bool {
    let _com = ComGuard::init_mta();
    let search_roots = collect_xaml_bridge_roots(tray_hwnd);

    unsafe {
        let Ok(uia): Result<IUIAutomation, _> =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        else {
            return false;
        };
        let btn_cond = uia
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_ButtonControlTypeId.0),
            )
            .ok();
        let true_cond = uia.CreateTrueCondition().ok();

        let try_invoke_from_array = |arr: &IUIAutomationElementArray| -> bool {
            let len = arr.Length().unwrap_or(0).min(512);
            for i in 0..len {
                let Ok(el) = arr.GetElement(i) else {
                    continue;
                };
                let name_low = el
                    .CurrentName()
                    .map(|b| b.to_string().trim().to_lowercase())
                    .unwrap_or_default();
                let cls_low = el
                    .CurrentClassName()
                    .map(|b| b.to_string().trim().to_ascii_lowercase())
                    .unwrap_or_default();
                let auto_id_low = el
                    .CurrentAutomationId()
                    .map(|b| b.to_string().trim().to_ascii_lowercase())
                    .unwrap_or_default();
                if !is_tray_chevron_uia_element(&name_low, &cls_low, &auto_id_low) {
                    continue;
                }
                if let Ok(pat) =
                    el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                {
                    if pat.Invoke().is_ok() {
                        return true;
                    }
                }
                if let Ok(pat) = el.GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                    UIA_LegacyIAccessiblePatternId,
                ) {
                    if pat.DoDefaultAction().is_ok() {
                        return true;
                    }
                }
            }
            false
        };

        for root_hwnd in search_roots {
            if root_hwnd.0.is_null() || !IsWindow(root_hwnd).as_bool() {
                continue;
            }
            let Ok(root) = uia.ElementFromHandle(root_hwnd) else {
                continue;
            };
            if let Some(ref c) = btn_cond {
                if let Ok(arr) = root.FindAll(TreeScope_Subtree, c) {
                    if try_invoke_from_array(&arr) {
                        return true;
                    }
                }
            }
            // Fall back to unrestricted subtree whenever the button query did not locate the chevron
            // (not only on COM error — some Win11 builds host the chevron under a custom control type).
            if let Some(ref c) = true_cond {
                if let Ok(arr) = root.FindAll(TreeScope_Subtree, c) {
                    if try_invoke_from_array(&arr) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Minimum UIA match score required before issuing a native right-click (prevents stale registry
/// records from accidentally clicking an unrelated tray icon on weak partial overlaps).
const MIN_TRAY_UIA_MATCH_SCORE: u32 = 72;

/// Pure accumulator choosing a unique, sufficiently strong tray UIA candidate while deduplicating
/// identical physical buttons observed across both a XAML bridge child and its host window.
#[derive(Debug, Default)]
pub struct TrayCandidateAccumulator {
    best_score: u32,
    best_centers: Vec<(i32, i32)>,
}

impl TrayCandidateAccumulator {
    pub fn record(&mut self, center: (i32, i32), score: u32) {
        if score < MIN_TRAY_UIA_MATCH_SCORE {
            return;
        }
        if score > self.best_score {
            self.best_score = score;
            self.best_centers.clear();
            self.best_centers.push(center);
        } else if score == self.best_score {
            let same_physical = self
                .best_centers
                .iter()
                .any(|&(bx, by)| (bx - center.0).abs() <= 6 && (by - center.1).abs() <= 6);
            if !same_physical {
                self.best_centers.push(center);
            }
        }
    }

    /// Returns `Some((center, score))` strictly when a single unambiguous physical icon wins.
    pub fn finish(self) -> Option<((i32, i32), u32)> {
        if self.best_score >= MIN_TRAY_UIA_MATCH_SCORE && self.best_centers.len() == 1 {
            Some((self.best_centers[0], self.best_score))
        } else {
            None
        }
    }
}

/// Score threshold at or above which a UIA match on pinned `TrayNotifyWnd` is considered exact
/// (exact tooltip or exact app name) and may short-circuit before probing the overflow island.
const EXACT_TRAY_UIA_MATCH_SCORE: u32 = 96;

/// Returns `true` when `needle` occurs inside `haystack` on alphanumeric token boundaries so
/// `"steam"` matches `"steam — online"` or `"steam"` but NEVER `"steamvr"`.
fn contains_whole_token(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    let mut start = 0usize;
    while let Some(rel) = haystack[start..].find(needle) {
        let idx = start + rel;
        let end = idx + needle.len();
        let before_ok = haystack[..idx]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after_ok = haystack[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        let next_step = haystack[idx..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(1);
        start = idx + next_step;
        if start >= haystack.len() {
            break;
        }
    }
    false
}

/// Returns `true` when leading alphanumeric words of `elem_low` concatenate to `target_norm`
/// (e.g. `"Win Dropper v2.1"` -> `"windropper"`), without allowing `"steamvr"` to match `"steam"`.
fn has_normalized_token_prefix(elem_low: &str, target_norm: &str) -> bool {
    if target_norm.len() < 3 {
        return false;
    }
    let mut acc = String::new();
    for word in elem_low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        for ch in word.chars().flat_map(|c| c.to_lowercase()) {
            acc.push(ch);
        }
        if acc == target_norm {
            return true;
        }
        if acc.len() > target_norm.len() {
            break;
        }
    }
    false
}

/// Pure selector preferring the higher-scoring UIA candidate across pinned `TrayNotifyWnd` and
/// the overflow island (ties prefer overflow when the user searched from overflow).
pub fn pick_best_tray_uia_candidate(
    pinned: Option<((i32, i32), u32)>,
    overflow: Option<((i32, i32), u32)>,
) -> Option<((i32, i32), u32)> {
    match (pinned, overflow) {
        (Some(p), Some(o)) => {
            if o.1 >= p.1 {
                Some(o)
            } else {
                Some(p)
            }
        }
        (Some(p), None) => Some(p),
        (None, Some(o)) => Some(o),
        (None, None) => None,
    }
}

/// Pure testable scorer matching a Windows 11 XAML tray icon UIA `CurrentName` against a PrismBar
/// `TrayAppItem`'s tooltip, display name, and executable basename (returns `0` when no match).
pub fn score_tray_uia_match(
    element_name: &str,
    app_name: &str,
    initial_tooltip: Option<&str>,
    exe_path: &str,
) -> u32 {
    let elem = element_name.trim();
    if elem.is_empty() {
        return 0;
    }
    let elem_low = elem.to_lowercase();
    if is_tray_chevron_uia_name(&elem_low) {
        return 0;
    }
    let elem_first_line = elem_low
        .lines()
        .next()
        .map(str::trim)
        .unwrap_or(&elem_low);
    let elem_norm = normalize_uia_token(&elem_low);

    let mut best = 0u32;

    if let Some(tip) = initial_tooltip.map(str::trim).filter(|s| !s.is_empty()) {
        let tip_low = tip.to_lowercase();
        let tip_first = tip_low.lines().next().map(str::trim).unwrap_or(&tip_low);
        if elem_low == tip_low || elem_first_line == tip_first {
            best = best.max(100);
        } else if tip_first.chars().count() >= 3
            && (contains_whole_token(&elem_low, tip_first)
                || (elem_first_line.chars().count() >= 3
                    && contains_whole_token(&tip_low, elem_first_line)))
        {
            best = best.max(85);
        } else {
            let tip_norm = normalize_uia_token(tip_first);
            if tip_norm.len() >= 3
                && (elem_norm == tip_norm || has_normalized_token_prefix(&elem_low, &tip_norm))
            {
                best = best.max(76);
            }
        }
    }

    let app_clean = app_name.trim().to_lowercase();
    if !app_clean.is_empty() {
        if elem_low == app_clean || elem_first_line == app_clean {
            best = best.max(96);
        } else if app_clean.chars().count() >= 3 && contains_whole_token(&elem_low, &app_clean) {
            best = best.max(80);
        } else {
            let app_norm = normalize_uia_token(&app_clean);
            if app_norm.len() >= 3
                && (elem_norm == app_norm
                    || has_normalized_token_prefix(&elem_low, &app_norm)
                    || (elem_first_line.chars().count() >= 3
                        && contains_whole_token(&app_clean, elem_first_line)))
            {
                best = best.max(72);
            }
        }
    }

    let exe_stem = Path::new(exe_path.trim())
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_default();
    if exe_stem.chars().count() >= 3 {
        let stem_norm = normalize_uia_token(&exe_stem);
        if elem_low == exe_stem || elem_first_line == exe_stem {
            best = best.max(78);
        } else if contains_whole_token(&elem_low, &exe_stem)
            || (!stem_norm.is_empty()
                && (elem_norm == stem_norm || has_normalized_token_prefix(&elem_low, &stem_norm)))
        {
            best = best.max(62);
        }
    }

    let friendly = friendly_exe_name(exe_path.trim());
    if !friendly.trim().is_empty() {
        let friendly_low = friendly.trim().to_lowercase();
        let friendly_norm = normalize_uia_token(&friendly_low);
        if elem_low == friendly_low || elem_first_line == friendly_low {
            best = best.max(92);
        } else if friendly_low.chars().count() >= 3 && contains_whole_token(&elem_low, &friendly_low) {
            best = best.max(76);
        } else if friendly_norm.len() >= 3
            && (elem_norm == friendly_norm
                || has_normalized_token_prefix(&elem_low, &friendly_norm))
        {
            best = best.max(68);
        }
    }

    best
}

/// Pure filter ensuring UIA tray icon lookup never clicks a running taskbar app button
/// (`Taskbar.TaskListButtonAutomationPeer` / `Appid:...`) instead of a real notification icon.
pub fn is_tray_uia_candidate_allowed(
    class_name: &str,
    automation_id: &str,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    restrict_rect: Option<(i32, i32, i32, i32)>,
    reject_taskbar_buttons: bool,
) -> bool {
    let w = right - left;
    let h = bottom - top;
    if w < 6 || h < 6 || h > 140 {
        return false;
    }
    // Allow up to 120px width for pinned tray icons so 200%-250% HiDPI scaling never rejects real icons
    // (taskbar window buttons are already excluded by TrayNotifyWnd bounds + TaskListButton/Appid filters).
    let max_w = if reject_taskbar_buttons { 120 } else { 220 };
    if w > max_w {
        return false;
    }
    let cls_low = class_name.to_ascii_lowercase();
    let aid_low = automation_id.to_ascii_lowercase();
    if reject_taskbar_buttons {
        if cls_low.contains("tasklistbutton")
            || cls_low.contains("taskbarframe")
            || aid_low.starts_with("appid:")
            || aid_low.contains("tasklist")
        {
            return false;
        }
    }
    if let Some((rl, rt, rr, rb)) = restrict_rect {
        let cx = left + w / 2;
        let cy = top + h / 2;
        if cx < rl - 4 || cx > rr + 4 || cy < rt - 4 || cy > rb + 4 {
            return false;
        }
    }
    true
}

fn find_tray_notify_hwnd_and_rect(tray_hwnd: HWND) -> Option<(HWND, (i32, i32, i32, i32))> {
    unsafe {
        let cls = wide("TrayNotifyWnd");
        let child = FindWindowExW(tray_hwnd, HWND::default(), PCWSTR(cls.as_ptr()), PCWSTR::null())
            .ok()
            .filter(|h| !h.0.is_null())?;
        let mut rc = RECT::default();
        if GetWindowRect(child, &mut rc).is_ok() && rc.right > rc.left && rc.bottom > rc.top {
            Some((child, (rc.left, rc.top, rc.right, rc.bottom)))
        } else {
            None
        }
    }
}

fn find_tray_button_center_uia_with_count(
    root_hwnd: HWND,
    app_name: &str,
    initial_tooltip: Option<&str>,
    exe_path: &str,
    restrict_rect: Option<(i32, i32, i32, i32)>,
    reject_taskbar_buttons: bool,
) -> (Option<((i32, i32), u32)>, usize) {
    const MAX_UIA_ELEMENTS: i32 = 1024;
    let _com = ComGuard::init_mta();
    let friendly_alias = (!exe_path.trim().is_empty())
        .then(|| friendly_exe_name(exe_path))
        .filter(|s| !s.trim().is_empty() && !s.eq_ignore_ascii_case(app_name.trim()));
    unsafe {
        if root_hwnd.0.is_null() || !IsWindow(root_hwnd).as_bool() {
            return (None, 0);
        }
        let Ok(uia): Result<IUIAutomation, _> =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        else {
            return (None, 0);
        };
        let btn_cond = uia
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &VARIANT::from(UIA_ButtonControlTypeId.0),
            )
            .ok();
        let true_cond = uia.CreateTrueCondition().ok();

        let search_roots = collect_xaml_bridge_roots(root_hwnd);
        let mut acc = TrayCandidateAccumulator::default();
        let mut live_icon_count = 0usize;

        let scan_array = |arr: &IUIAutomationElementArray,
                          acc: &mut TrayCandidateAccumulator,
                          live_icon_count: &mut usize| {
            let len = arr.Length().unwrap_or(0).min(MAX_UIA_ELEMENTS);
            for i in 0..len {
                let Ok(el) = arr.GetElement(i) else {
                    continue;
                };
                let name = el
                    .CurrentName()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                let help_text = el
                    .CurrentHelpText()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                if name.trim().is_empty() && help_text.trim().is_empty() {
                    continue;
                }
                let cls_name = el
                    .CurrentClassName()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                if is_system_tray_builtin_control(&cls_name, &name) {
                    continue;
                }
                let Ok(rc) = el.CurrentBoundingRectangle() else {
                    continue;
                };
                let auto_id = el
                    .CurrentAutomationId()
                    .map(|b| b.to_string())
                    .unwrap_or_default();
                if !is_tray_uia_candidate_allowed(
                    &cls_name,
                    &auto_id,
                    rc.left,
                    rc.top,
                    rc.right,
                    rc.bottom,
                    restrict_rect,
                    reject_taskbar_buttons,
                ) {
                    continue;
                }
                *live_icon_count += 1;

                let mut score = score_tray_uia_match(&name, app_name, initial_tooltip, exe_path);
                if !help_text.trim().is_empty() {
                    score = score.max(score_tray_uia_match(
                        &help_text,
                        app_name,
                        initial_tooltip,
                        exe_path,
                    ));
                }
                if let Some(ref alias) = friendly_alias {
                    score = score.max(score_tray_uia_match(&name, alias, initial_tooltip, exe_path));
                    if !help_text.trim().is_empty() {
                        score = score.max(score_tray_uia_match(
                            &help_text,
                            alias,
                            initial_tooltip,
                            exe_path,
                        ));
                    }
                }
                if score >= MIN_TRAY_UIA_MATCH_SCORE {
                    let w = rc.right - rc.left;
                    let h = rc.bottom - rc.top;
                    acc.record((rc.left + w / 2, rc.top + h / 2), score);
                }
            }
        };

        for sub_hwnd in search_roots {
            if sub_hwnd.0.is_null() || !IsWindow(sub_hwnd).as_bool() {
                continue;
            }
            let Ok(root) = uia.ElementFromHandle(sub_hwnd) else {
                continue;
            };
            let prev_score = acc.best_score;
            if let Some(ref c) = btn_cond {
                if let Ok(arr) = root.FindAll(TreeScope_Subtree, c) {
                    scan_array(&arr, &mut acc, &mut live_icon_count);
                }
            }
            // Fall back to unrestricted subtree whenever button search did not yield a match.
            if acc.best_score == prev_score {
                if let Some(ref c) = true_cond {
                    if let Ok(arr) = root.FindAll(TreeScope_Subtree, c) {
                        scan_array(&arr, &mut acc, &mut live_icon_count);
                    }
                }
            }
        }
        (acc.finish(), live_icon_count)
    }
}

fn find_tray_button_center_uia(
    root_hwnd: HWND,
    app_name: &str,
    initial_tooltip: Option<&str>,
    exe_path: &str,
    restrict_rect: Option<(i32, i32, i32, i32)>,
    reject_taskbar_buttons: bool,
) -> Option<((i32, i32), u32)> {
    find_tray_button_center_uia_with_count(
        root_hwnd,
        app_name,
        initial_tooltip,
        exe_path,
        restrict_rect,
        reject_taskbar_buttons,
    )
    .0
}

/// Moves the cursor to `(x, y)`, waits briefly for Win32 hover settle, and THEN IMMEDIATELY BEFORE
/// `SendInput` re-verifies generation currency, cursor proximity (`<= 2px`), and live hit-testing
/// against `target_hwnd` (`H6`/`M2`). Returns `Ok(true)` if the right-click was injected, `Ok(false)`
/// if aborted safely due to supersession, cursor movement, or occlusion.
fn send_right_click_at_verified(
    x: i32,
    y: i32,
    target_hwnd: HWND,
    op_gen: u64,
) -> Result<bool, String> {
    unsafe {
        if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen
            || !is_point_hitting_window(x, y, target_hwnd)
        {
            return Ok(false);
        }
        if SetCursorPos(x, y).is_err() {
            return Err("Не удалось переместить курсор на значок трея".to_string());
        }
        std::thread::sleep(Duration::from_millis(18));
        // Re-verify generation, actual cursor location, and live hit-test immediately before SendInput.
        if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen {
            return Ok(false);
        }
        let mut cur_pt = POINT::default();
        if GetCursorPos(&mut cur_pt).is_err()
            || (cur_pt.x - x).abs() > 2
            || (cur_pt.y - y).abs() > 2
        {
            return Ok(false);
        }
        if !is_point_hitting_window(cur_pt.x, cur_pt.y, target_hwnd) {
            return Ok(false);
        }
        let inputs = [
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: MOUSEEVENTF_RIGHTDOWN,
                        dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                        ..Default::default()
                    },
                },
            },
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: MOUSEEVENTF_RIGHTUP,
                        dwExtraInfo: crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                        ..Default::default()
                    },
                },
            },
        ];
        let sent = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        if sent as usize != inputs.len() {
            return Err("Windows отклонила правый клик по значку системного трея".to_string());
        }
        Ok(true)
    }
}

fn is_win32_popup_menu_visible() -> bool {
    unsafe {
        let cls = wide("#32768");
        FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null())
            .ok()
            .filter(|h| !h.0.is_null())
            .is_some_and(|h| IsWindowVisible(h).as_bool())
    }
}

fn get_work_area_for_point(x: i32, y: i32) -> (i32, i32, i32, i32) {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !hmon.0.is_null() && GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let r = mi.rcWork;
            return (r.left, r.top, r.right, r.bottom);
        }
    }
    (0, 0, 1920, 1080)
}

/// Opens a specific background app's native Windows tray context menu directly at the user's
/// cursor using strictly AD-2-compliant public Windows UI Automation (`IUIAutomation`, zero DLL
/// injection, zero `ReadProcessMemory` on `explorer.exe`, and ZERO `Win+B` key synthesis so native
/// Windows Start never opens).
/// - Invokes the native overflow chevron directly via UIA `InvokePattern`.
/// - Repositions `TopLevelWindowForOverflowXamlIsland` so the target icon sits right under the
///   user's cursor before right-clicking (opening the app's native menu in place), then restores
///   the overflow window's original coordinates once dismissed.
/// - Immediately re-hides `Shell_TrayWnd` right after the app's popup spawns (~100ms) instead of
///   leaving the native Windows taskbar sitting on screen for 25 seconds.
static NATIVE_OVERFLOW_CANONICAL_ORIGIN: Mutex<Option<(isize, i32, i32)>> = Mutex::new(None);
static NATIVE_TRAY_OP_LOCK: Mutex<()> = Mutex::new(());

fn is_point_hitting_window(x: i32, y: i32, target_hwnd: HWND) -> bool {
    unsafe {
        if target_hwnd.0.is_null() || !IsWindow(target_hwnd).as_bool() {
            return false;
        }
        let hit = WindowFromPoint(POINT { x, y });
        if hit.0.is_null() {
            return false;
        }
        if hit == target_hwnd {
            return true;
        }
        GetAncestor(hit, GA_ROOT) == target_hwnd
    }
}

fn collect_visible_hwnds_by_classes(classes: &[&str]) -> HashSet<isize> {
    struct Ctx<'a> {
        classes: &'a [&'a str],
        out: HashSet<isize>,
    }
    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let ctx = &mut *(lparam.0 as *mut Ctx<'_>);
        let mut cls_buf = [0u16; 96];
        let len = GetClassNameW(hwnd, &mut cls_buf);
        if len > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
            if ctx.classes.iter().any(|&c| cls == c) {
                ctx.out.insert(hwnd.0 as isize);
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx {
        classes,
        out: HashSet::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx<'_> as isize));
    }
    ctx.out
}

#[derive(Debug, Default)]
struct TrayPopupBaseline {
    fg_before: isize,
    win32_menus: HashSet<isize>,
    xaml_popups: HashSet<isize>,
}

fn capture_tray_popup_baseline() -> TrayPopupBaseline {
    TrayPopupBaseline {
        fg_before: unsafe { GetForegroundWindow().0 as isize },
        win32_menus: collect_visible_hwnds_by_classes(&["#32768"]),
        xaml_popups: collect_visible_hwnds_by_classes(&["Xaml_WindowedPopupClass", "PopupHost"]),
    }
}

/// Pure transition verifier (`M1`) proving a NEW native popup or menu appeared attributable to
/// the right-click — rejecting pre-existing menus, already-foreground apps, and desktop focus.
pub fn evaluate_tray_popup_transition(
    has_new_win32_menu: bool,
    has_new_xaml_popup: bool,
    fg_before: isize,
    fg_now: isize,
    fg_pid: u32,
    own_pid: u32,
    target_pid: u32,
    fg_is_tray_or_ov: bool,
    fg_class: &str,
) -> bool {
    if has_new_win32_menu || has_new_xaml_popup {
        return true;
    }
    if fg_now == 0 || fg_now == fg_before || fg_pid == own_pid || fg_is_tray_or_ov {
        return false;
    }
    if matches!(
        fg_class,
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    ) {
        return false;
    }
    if target_pid != 0 && fg_pid == target_pid {
        return true;
    }
    fg_class == "#32768"
        || fg_class.contains("Menu")
        || fg_class.contains("Popup")
        || fg_class.contains("Tray")
        || fg_class.contains("Chrome_WidgetWin")
        || fg_class.contains("Qt")
        || fg_class.contains("HwndWrapper")
        || fg_class == "ApplicationFrameWindow"
}

/// Verifies that a right-click on a live native tray icon actually opened a NEW context menu or
/// switched foreground to a new target popup compared to `baseline` before reporting `Ok(true)`.
fn verify_native_tray_popup_opened(
    baseline: &TrayPopupBaseline,
    ov_opt: Option<HWND>,
    tray_hwnd: HWND,
    target_pid: u32,
    op_gen: u64,
) -> bool {
    let own_pid = unsafe { GetCurrentProcessId() };
    let ov_raw = ov_opt.map(|h| h.0 as isize).unwrap_or(0);
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(320) {
        if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen {
            return false;
        }
        let now_menus = collect_visible_hwnds_by_classes(&["#32768"]);
        let has_new_win32_menu = now_menus.iter().any(|h| !baseline.win32_menus.contains(h));
        let now_xaml = collect_visible_hwnds_by_classes(&["Xaml_WindowedPopupClass", "PopupHost"]);
        let has_new_xaml_popup = now_xaml
            .iter()
            .any(|&h| h != ov_raw && !baseline.xaml_popups.contains(&h));

        let (fg_now, fg_pid, fg_is_tray_or_ov, fg_class) = unsafe {
            let fg = GetForegroundWindow();
            let raw = fg.0 as isize;
            if fg.0.is_null() {
                (0, 0, false, String::new())
            } else {
                let mut pid = 0u32;
                GetWindowThreadProcessId(fg, Some(&mut pid));
                let is_tray_or_ov = fg == tray_hwnd
                    || ov_opt.is_some_and(|ov| fg == ov || GetAncestor(fg, GA_ROOT) == ov);
                let mut cls_buf = [0u16; 96];
                let len = GetClassNameW(fg, &mut cls_buf);
                let cls = if len > 0 {
                    String::from_utf16_lossy(&cls_buf[..len as usize])
                } else {
                    String::new()
                };
                (raw, pid, is_tray_or_ov, cls)
            }
        };

        if evaluate_tray_popup_transition(
            has_new_win32_menu,
            has_new_xaml_popup,
            baseline.fg_before,
            fg_now,
            fg_pid,
            own_pid,
            target_pid,
            fg_is_tray_or_ov,
            &fg_class,
        ) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn is_xaml_popup_visible() -> bool {
    !collect_visible_hwnds_by_classes(&["Xaml_WindowedPopupClass", "PopupHost"]).is_empty()
}

fn record_or_get_overflow_canonical_origin(ov_raw: isize, current_x: i32, current_y: i32) -> (i32, i32) {
    let mut guard = crate::config::lock_unpoisoned(&NATIVE_OVERFLOW_CANONICAL_ORIGIN);
    if let Some((saved_hwnd, ox, oy)) = *guard {
        if saved_hwnd == ov_raw {
            return (ox, oy);
        }
    }
    *guard = Some((ov_raw, current_x, current_y));
    (current_x, current_y)
}

fn clear_overflow_canonical_origin(ov_raw: isize) {
    let mut guard = crate::config::lock_unpoisoned(&NATIVE_OVERFLOW_CANONICAL_ORIGIN);
    if guard.is_some_and(|(saved_hwnd, _, _)| saved_hwnd == ov_raw) {
        *guard = None;
    }
}

fn peek_overflow_canonical_origin() -> Option<(isize, i32, i32)> {
    *crate::config::lock_unpoisoned(&NATIVE_OVERFLOW_CANONICAL_ORIGIN)
}

fn take_overflow_canonical_origin() -> Option<(isize, i32, i32)> {
    crate::config::lock_unpoisoned(&NATIVE_OVERFLOW_CANONICAL_ORIGIN).take()
}

fn hide_and_restore_overflow_if_current(ov_opt: Option<HWND>, op_gen: u64) {
    if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen
        || crate::win_shell::is_restore_in_progress()
    {
        return;
    }
    if let Some(ov) = ov_opt {
        unsafe {
            if IsWindow(ov).as_bool() && IsWindowVisible(ov).as_bool() {
                let _ = ShowWindow(ov, SW_HIDE);
            }
        }
    }
    if let Some((saved_raw, ox, oy)) = take_overflow_canonical_origin() {
        let saved_hwnd = HWND(saved_raw as *mut _);
        unsafe {
            if IsWindow(saved_hwnd).as_bool() {
                if IsWindowVisible(saved_hwnd).as_bool() {
                    let _ = ShowWindow(saved_hwnd, SW_HIDE);
                }
                let _ = SetWindowPos(
                    saved_hwnd,
                    HWND::default(),
                    ox,
                    oy,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

/// Opens the native Windows right-click context menu of a specific background tray app directly at
/// the user's cursor using strictly AD-2-compliant Windows UI Automation (`IUIAutomation`, zero DLL
/// injection, zero `ReadProcessMemory`, ZERO `Win+B` / `VK_LWIN` synthesis, and **ZERO `Shell_TrayWnd`
/// revelation/flash**).
/// - Queries Windows 11's hidden `Windows.UI.Composition.DesktopWindowContentBridge` directly to
///   invoke the "Show hidden icons" chevron while `Shell_TrayWnd` remains completely hidden.
/// - Repositions `TopLevelWindowForOverflowXamlIsland` beneath the cursor, re-resolves the icon's
///   live bounds, verifies hit-testing via `WindowFromPoint`, right-clicks, and verifies a native
///   menu actually opened before returning `Ok(true)`.
/// - Returns `Ok(false)` cleanly (never flashing `Shell_TrayWnd`) whenever the app has no live
///   native icon or fails verification, allowing PrismBar's own menu to appear seamlessly.
pub fn open_tray_app_native_menu(
    app_name: &str,
    initial_tooltip: Option<&str>,
    exe_path: &str,
    target_pid: u32,
    prismbar_taskbar_hwnd: Option<isize>,
) -> Result<bool, String> {
    // Advance generation FIRST so any prior cleanup thread yields immediately before we take the op lock.
    let op_gen = NATIVE_TRAY_WATCHER_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let _op_guard = crate::config::lock_unpoisoned(&NATIVE_TRAY_OP_LOCK);
    let tray_opt = find_shell_tray_hwnd();
    // ALWAYS reclaim any orphaned temporary Shell_TrayWnd reveal flag BEFORE early returns (even if
    // Shell_TrayWnd is absent during Explorer restart, H7), so the watchdog never stalls.
    let reclaimed_temp = reclaim_orphaned_temp_tray_reveal_locked(tray_opt);
    if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen {
        return Ok(false);
    }

    let Some(tray_hwnd) = tray_opt else {
        return Err("Системный трей Windows недоступен".to_string());
    };

    let orig_cursor = unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    };

    // Never reveal `Shell_TrayWnd` on tray icon right-click! Only probe pinned `TrayNotifyWnd`
    // icons directly if the native taskbar was genuinely visible on screen (not temp-revealed).
    let was_visible = !reclaimed_temp && is_native_shell_tray_visible();

    let restore_prismbar_taskbar_topmost = || {
        if let Some(tb_raw) = prismbar_taskbar_hwnd {
            if tb_raw != 0 {
                unsafe {
                    let tb = HWND(tb_raw as *mut _);
                    if IsWindow(tb).as_bool() {
                        let _ = SetWindowPos(
                            tb,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                        );
                    }
                }
            }
        }
    };

    // 1. If `Shell_TrayWnd` is already visible (e.g. `hide_native == false`), check pinned tray icons.
    let pinned_match = if was_visible {
        find_tray_notify_hwnd_and_rect(tray_hwnd).and_then(|(notify_hwnd, notify_rc)| {
            find_tray_button_center_uia(
                notify_hwnd,
                app_name,
                initial_tooltip,
                exe_path,
                Some(notify_rc),
                true,
            )
            .or_else(|| {
                find_tray_button_center_uia(
                    tray_hwnd,
                    app_name,
                    initial_tooltip,
                    exe_path,
                    Some(notify_rc),
                    true,
                )
            })
        })
    } else {
        None
    };

    // 2. Unless pinned tray yielded an exact match (>= 96), invoke the Win11 overflow island via
    //    direct UIA `InvokePattern` on `Shell_TrayWnd`'s hidden XAML `DesktopWindowContentBridge`
    //    (ZERO `ShowWindow(Shell_TrayWnd)` flash and ZERO `Win+B` synthesis!).
    let mut overflow_hwnd: Option<HWND> = None;
    let mut overflow_match: Option<((i32, i32), u32)> = None;
    if pinned_match.is_none_or(|(_, score)| score < EXACT_TRAY_UIA_MATCH_SCORE) {
        let already_visible = find_native_tray_overflow_hwnd()
            .filter(|ov| unsafe { IsWindowVisible(*ov).as_bool() });
        let invoked = if already_visible.is_some() {
            true
        } else {
            invoke_native_tray_chevron_uia(tray_hwnd)
        };

        if invoked {
            if let Some(ov) = already_visible {
                overflow_hwnd = Some(ov);
            }
            let wait_started = Instant::now();
            let mut hydrated_at: Option<Instant> = None;
            let max_wait = if already_visible.is_some() {
                Duration::from_millis(350)
            } else {
                Duration::from_millis(750)
            };

            while wait_started.elapsed() < max_wait {
                if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen {
                    return Ok(false);
                }
                if overflow_hwnd.is_none() {
                    if let Some(ov) = find_native_tray_overflow_hwnd() {
                        if unsafe { IsWindowVisible(ov).as_bool() } {
                            overflow_hwnd = Some(ov);
                        }
                    }
                }
                if let Some(ov) = overflow_hwnd {
                    if !unsafe { IsWindow(ov).as_bool() && IsWindowVisible(ov).as_bool() } {
                        overflow_hwnd = None;
                    } else {
                        let (matched, live_icons) = find_tray_button_center_uia_with_count(
                            ov,
                            app_name,
                            initial_tooltip,
                            exe_path,
                            None,
                            false,
                        );
                        if matched.is_some() {
                            overflow_match = matched;
                            break;
                        }
                        if live_icons > 0 {
                            let first_seen = *hydrated_at.get_or_insert_with(Instant::now);
                            // Overflow is populated with live icons and still no match -> fail fast
                            // so stale registry records fall back smoothly without lagging.
                            if first_seen.elapsed() >= Duration::from_millis(160) {
                                break;
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }

    let best_match = pick_best_tray_uia_candidate(pinned_match, overflow_match);
    let chose_overflow =
        best_match.is_some() && overflow_match == best_match && overflow_hwnd.is_some();
    let chose_pinned = best_match.is_some() && !chose_overflow;

    // No unambiguous live native icon -> hide overflow cleanly (restoring canonical coords) and
    // return Ok(false) so FlyoutView opens PrismBar's menu with ZERO taskbar flash.
    let Some(((mut click_x, mut click_y), _score)) = best_match else {
        hide_and_restore_overflow_if_current(overflow_hwnd, op_gen);
        restore_prismbar_taskbar_topmost();
        return Ok(false);
    };

    if chose_pinned {
        hide_and_restore_overflow_if_current(overflow_hwnd, op_gen);
    }

    // Reposition `TopLevelWindowForOverflowXamlIsland` directly under the user's cursor, then
    // REQUIRE fresh live UIA re-resolution (never clicking stale pre-move offsets, H6) and verify
    // hit-testing + generation currency right before issuing the right-click (M2).
    let mut moved_overflow: Option<(HWND, i32, i32)> = None;
    if chose_overflow {
        if let Some(ov) = overflow_hwnd {
            if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen {
                return Ok(false);
            }
            if let Some((cx, cy)) = orig_cursor {
                unsafe {
                    let mut orig_rc = RECT::default();
                    if GetWindowRect(ov, &mut orig_rc).is_ok()
                        && orig_rc.right > orig_rc.left
                        && orig_rc.bottom > orig_rc.top
                    {
                        let ov_w = orig_rc.right - orig_rc.left;
                        let ov_h = orig_rc.bottom - orig_rc.top;
                        let icon_dx = click_x - orig_rc.left;
                        let icon_dy = click_y - orig_rc.top;
                        let work = get_work_area_for_point(cx, cy);
                        let (target_x, target_y) = compute_repositioned_overflow_origin(
                            (cx, cy),
                            (icon_dx, icon_dy),
                            (ov_w, ov_h),
                            work,
                        );
                        if SetWindowPos(
                            ov,
                            HWND_TOPMOST,
                            target_x,
                            target_y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE,
                        )
                        .is_ok()
                        {
                            let (canon_x, canon_y) = record_or_get_overflow_canonical_origin(
                                ov.0 as isize,
                                orig_rc.left,
                                orig_rc.top,
                            );
                            moved_overflow = Some((ov, canon_x, canon_y));
                            std::thread::sleep(Duration::from_millis(24));
                        }
                    }
                }
            }
            if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen {
                return Ok(false);
            }
            // Strictly re-resolve unambiguous live UIA coordinates right before clicking (H6).
            // Never fall back to stale pre-move offsets if the icon disappeared or became ambiguous!
            let Some(((rx, ry), _)) = find_tray_button_center_uia(
                ov,
                app_name,
                initial_tooltip,
                exe_path,
                None,
                false,
            ) else {
                hide_and_restore_overflow_if_current(
                    overflow_hwnd.or_else(|| moved_overflow.map(|(h, _, _)| h)),
                    op_gen,
                );
                restore_prismbar_taskbar_topmost();
                return Ok(false);
            };
            click_x = rx;
            click_y = ry;

            // Verify hit-test actually lands on the overflow island before sending mouse input.
            if !is_point_hitting_window(click_x, click_y, ov) {
                unsafe {
                    let _ = SetWindowPos(
                        ov,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                std::thread::sleep(Duration::from_millis(16));
                if !is_point_hitting_window(click_x, click_y, ov) {
                    hide_and_restore_overflow_if_current(
                        overflow_hwnd.or_else(|| moved_overflow.map(|(h, _, _)| h)),
                        op_gen,
                    );
                    restore_prismbar_taskbar_topmost();
                    return Ok(false);
                }
            }
        }
    } else if chose_pinned {
        if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen {
            return Ok(false);
        }
        unsafe {
            let _ = SetWindowPos(
                tray_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        std::thread::sleep(Duration::from_millis(12));
        // Re-resolve pinned icon geometry & verify hit-test on Shell_TrayWnd before clicking (H6).
        let live_pinned = find_tray_notify_hwnd_and_rect(tray_hwnd).and_then(|(notify_hwnd, notify_rc)| {
            find_tray_button_center_uia(
                notify_hwnd,
                app_name,
                initial_tooltip,
                exe_path,
                Some(notify_rc),
                true,
            )
            .or_else(|| {
                find_tray_button_center_uia(
                    tray_hwnd,
                    app_name,
                    initial_tooltip,
                    exe_path,
                    Some(notify_rc),
                    true,
                )
            })
        });
        let Some(((rx, ry), _)) = live_pinned else {
            restore_prismbar_taskbar_topmost();
            return Ok(false);
        };
        click_x = rx;
        click_y = ry;
        if !is_point_hitting_window(click_x, click_y, tray_hwnd) {
            restore_prismbar_taskbar_topmost();
            return Ok(false);
        }
    }

    // Capture popup baseline BEFORE final pre-input verification + right-click (H6/M2).
    let click_target_hwnd = if chose_overflow {
        overflow_hwnd.unwrap_or(tray_hwnd)
    } else {
        tray_hwnd
    };
    let popup_baseline = capture_tray_popup_baseline();
    let click_res = send_right_click_at_verified(click_x, click_y, click_target_hwnd, op_gen);

    match click_res {
        Ok(true) => {}
        Ok(false) => {
            // Safely aborted before SendInput (superseded, cursor moved, or occluded).
            hide_and_restore_overflow_if_current(
                overflow_hwnd.or_else(|| moved_overflow.map(|(ov, _, _)| ov)),
                op_gen,
            );
            restore_prismbar_taskbar_topmost();
            return Ok(false);
        }
        Err(err) => {
            hide_and_restore_overflow_if_current(
                overflow_hwnd.or_else(|| moved_overflow.map(|(ov, _, _)| ov)),
                op_gen,
            );
            if let Some((ox, oy)) = orig_cursor {
                unsafe {
                    let _ = SetCursorPos(ox, oy);
                }
            }
            restore_prismbar_taskbar_topmost();
            return Err(err);
        }
    }

    if chose_pinned {
        if let Some((ox, oy)) = orig_cursor {
            std::thread::sleep(Duration::from_millis(8));
            unsafe {
                let _ = SetCursorPos(ox, oy);
            }
        }
        restore_prismbar_taskbar_topmost();
    }

    // Confirm a NEW native context menu or app popup actually appeared compared to baseline (M1)!
    let popup_verified = verify_native_tray_popup_opened(
        &popup_baseline,
        if chose_overflow { overflow_hwnd } else { None },
        tray_hwnd,
        target_pid,
        op_gen,
    );
    if !popup_verified {
        hide_and_restore_overflow_if_current(
            overflow_hwnd.or_else(|| moved_overflow.map(|(ov, _, _)| ov)),
            op_gen,
        );
        if let Some((ox, oy)) = orig_cursor {
            unsafe {
                let _ = SetCursorPos(ox, oy);
            }
        }
        restore_prismbar_taskbar_topmost();
        return Ok(false);
    }

    // Background cleanup: hide lingering overflow island once app popup settles and restore its
    // canonical coordinates ATOMICALLY under NATIVE_TRAY_OP_LOCK while op_gen is still current (M2).
    let moved_ov_info = moved_overflow
        .map(|(h, x, y)| (h.0 as isize, x, y))
        .or_else(peek_overflow_canonical_origin);
    let _ = std::thread::Builder::new()
        .name("prismbar-native-tray-cleanup".to_string())
        .spawn(move || {
            if let Some((ov_raw, orig_x, orig_y)) = moved_ov_info {
                let ov = HWND(ov_raw as *mut _);
                let ov_wait = Instant::now();
                while ov_wait.elapsed() < Duration::from_secs(4) {
                    if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen
                        || crate::win_shell::is_restore_in_progress()
                    {
                        return;
                    }
                    unsafe {
                        if !IsWindow(ov).as_bool() || !IsWindowVisible(ov).as_bool() {
                            break;
                        }
                    }
                    if (is_win32_popup_menu_visible() || is_xaml_popup_visible())
                        && ov_wait.elapsed() >= Duration::from_millis(80)
                    {
                        let _lock = crate::config::lock_unpoisoned(&NATIVE_TRAY_OP_LOCK);
                        if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen
                            || crate::win_shell::is_restore_in_progress()
                        {
                            return;
                        }
                        unsafe {
                            if IsWindow(ov).as_bool() {
                                let _ = ShowWindow(ov, SW_HIDE);
                            }
                        }
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(60));
                }
                let _lock = crate::config::lock_unpoisoned(&NATIVE_TRAY_OP_LOCK);
                if NATIVE_TRAY_WATCHER_GEN.load(Ordering::SeqCst) != op_gen
                    || crate::win_shell::is_restore_in_progress()
                {
                    return;
                }
                unsafe {
                    if IsWindow(ov).as_bool() {
                        let _ = SetWindowPos(
                            ov,
                            HWND::default(),
                            orig_x,
                            orig_y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                clear_overflow_canonical_origin(ov_raw);
            }
        });

    Ok(true)
}

// ======================= KEYBOARD LAYOUT =======================

/// Pure primary-language-ID mapper turning a Win32 `HKL` raw value into a 2-letter UI code.
pub fn lang_id_to_layout_code(hkl_raw: usize) -> &'static str {
    let primary_lang = hkl_raw & 0x03FF;
    match primary_lang {
        0x19 => "RU",
        0x09 => "EN",
        0x22 => "UK",
        0x07 => "DE",
        0x0C => "FR",
        0x0A => "ES",
        0x10 => "IT",
        0x15 => "PL",
        0x1F => "TR",
        0x11 => "JA",
        0x04 => "ZH",
        0x12 => "KO",
        _ => "EN",
    }
}

unsafe fn resolve_layout_target_hwnd() -> HWND {
    let fg = GetForegroundWindow();
    let own_pid = GetCurrentProcessId();
    let mut target = fg;
    let mut target_pid = 0u32;

    if !fg.0.is_null() {
        GetWindowThreadProcessId(fg, Some(&mut target_pid));
        if target_pid != 0 && target_pid != own_pid {
            if let Ok(mut guard) = last_fg_store().lock() {
                *guard = fg.0 as isize;
            }
        } else if let Ok(guard) = last_fg_store().lock() {
            if *guard != 0 {
                let candidate = HWND(*guard as *mut _);
                if IsWindow(candidate).as_bool() {
                    target = candidate;
                    GetWindowThreadProcessId(target, Some(&mut target_pid));
                }
            }
        }
    } else if let Ok(guard) = last_fg_store().lock() {
        if *guard != 0 {
            let candidate = HWND(*guard as *mut _);
            if IsWindow(candidate).as_bool() {
                target = candidate;
                GetWindowThreadProcessId(target, Some(&mut target_pid));
            }
        }
    }

    // For UWP apps hosted inside ApplicationFrameHost.exe, resolve the hosted CoreWindow
    // so keyboard layout reads and switches target the real UWP input thread.
    if !target.0.is_null() && target_pid != 0 {
        if let Some(exe) = process_exe_path(target_pid) {
            if is_application_frame_host(&exe) {
                if let Some((core_hwnd, _)) = resolve_uwp_core_window_hwnd(target, target_pid) {
                    return core_hwnd;
                }
            }
        }
    }

    target
}

/// Tracks the last non-TestBar foreground window (including UWP `CoreWindow`) and returns
/// `(target_hwnd, layout_code)` (`"RU"`, `"EN"`, etc.) for same-window OSD layout heuristics (`AD-13`).
pub fn get_keyboard_layout_with_hwnd() -> (isize, String) {
    unsafe {
        let target = resolve_layout_target_hwnd();
        let tid = if target.0.is_null() {
            0
        } else {
            GetWindowThreadProcessId(target, None)
        };
        let hkl = GetKeyboardLayout(tid);
        (target.0 as isize, lang_id_to_layout_code(hkl.0 as usize).to_string())
    }
}

/// Tracks the last non-TestBar foreground window (including UWP `CoreWindow`) and returns
/// its live keyboard layout (`"RU"`, `"EN"`, etc.).
pub fn get_keyboard_layout_code() -> String {
    get_keyboard_layout_with_hwnd().1
}

/// Pure heuristic deciding whether a keyboard layout change should display the Layout OSD (`AD-13`).
/// - Initial startup baseline (`prev_code` empty) NEVER flashes OSD.
/// - Same-window layout change (`prev_hwnd == cur_hwnd != 0`) or recent explicit switch chord
///   (`Alt+Shift` / `Ctrl+Shift` / `Win+Space` within 450 ms) shows OSD.
/// - Cross-window focus switches update the taskbar indicator ONLY without OSD spam.
pub fn should_trigger_layout_osd(
    prev_hwnd: isize,
    prev_code: &str,
    cur_hwnd: isize,
    cur_code: &str,
    hint_recent: bool,
) -> bool {
    let prev = prev_code.trim();
    let cur = cur_code.trim();
    if prev.is_empty() || cur.is_empty() || prev == cur {
        return false;
    }
    if hint_recent {
        return true;
    }
    prev_hwnd != 0 && cur_hwnd != 0 && prev_hwnd == cur_hwnd
}

// ======================= HARDWARE BRIGHTNESS (WMI PUSH + DXVA2 FALLBACK) =======================

const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;

static BRIGHTNESS_WATCHER_RUNNING: AtomicBool = AtomicBool::new(false);
static BRIGHTNESS_WATCHER_STOP: AtomicBool = AtomicBool::new(false);

unsafe fn set_wmi_proxy_blanket<P: windows::core::Param<windows::core::IUnknown>>(proxy: P) {
    let _ = CoSetProxyBlanket(
        proxy,
        RPC_C_AUTHN_WINNT,
        RPC_C_AUTHZ_NONE,
        PCWSTR::null(),
        RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
        None,
        EOAC_NONE,
    );
}

fn connect_wmi_root_wmi() -> Option<IWbemServices> {
    unsafe {
        let locator: IWbemLocator =
            CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let services = locator
            .ConnectServer(
                &BSTR::from(r"root\WMI"),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                0,
                &BSTR::new(),
                None,
            )
            .ok()?;
        set_wmi_proxy_blanket(&services);
        Some(services)
    }
}

fn brightness_variant_to_u32(v: &VARIANT) -> Option<u32> {
    if let Ok(val) = u32::try_from(v) {
        return Some(val);
    }
    if let Ok(val) = i32::try_from(v) {
        return (val >= 0).then_some(val as u32);
    }
    if let Ok(s) = BSTR::try_from(v) {
        return s.to_string().trim().parse::<u32>().ok();
    }
    v.to_string().trim().parse::<u32>().ok()
}

unsafe fn query_wmi_current_brightness(services: &IWbemServices) -> Option<u32> {
    let enumerator = services
        .ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness"),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
        .ok()?;
    set_wmi_proxy_blanket(&enumerator);
    let mut objects = [None; 1];
    let mut returned = 0u32;
    let hr = enumerator.Next(WBEM_INFINITE, &mut objects, &mut returned);
    if hr.is_err() || returned == 0 {
        return None;
    }
    let obj = objects[0].take()?;
    let prop = wide("CurrentBrightness");
    let mut val = VARIANT::default();
    if obj
        .Get(PCWSTR(prop.as_ptr()), 0, &mut val, None, None)
        .is_ok()
    {
        return brightness_variant_to_u32(&val).map(|p| p.min(100));
    }
    None
}

/// Pure normalizer for DXVA2 `GetMonitorBrightness(min, cur, max)` into `0..=100%`.
pub fn normalize_dxva2_brightness(min: u32, cur: u32, max: u32) -> Option<u32> {
    if max <= min {
        return None;
    }
    let clamped = cur.clamp(min, max);
    let span = (max - min) as f64;
    let pct = (((clamped - min) as f64 / span) * 100.0).round() as u32;
    Some(pct.min(100))
}

struct PhysicalMonitorsGuard(Vec<PHYSICAL_MONITOR>);

impl Drop for PhysicalMonitorsGuard {
    fn drop(&mut self) {
        if !self.0.is_empty() {
            unsafe {
                let _ = DestroyPhysicalMonitors(&self.0);
            }
        }
    }
}

fn read_dxva2_brightness_pct(hmonitor_raw: isize) -> Option<u32> {
    if hmonitor_raw == 0 {
        return None;
    }
    unsafe {
        let hmon = HMONITOR(hmonitor_raw as *mut _);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return None;
        }
        let capped = (count as usize).min(16);
        let mut monitors = vec![PHYSICAL_MONITOR::default(); capped];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
            return None;
        }
        let guard = PhysicalMonitorsGuard(monitors);
        for pm in &guard.0 {
            let mut min = 0u32;
            let mut cur = 0u32;
            let mut max = 0u32;
            if GetMonitorBrightness(pm.hPhysicalMonitor, &mut min, &mut cur, &mut max) != 0 {
                if let Some(pct) = normalize_dxva2_brightness(min, cur, max) {
                    return Some(pct);
                }
            }
        }
        None
    }
}

/// Reads display brightness (`0..=100%`) on demand: tries WMI `WmiMonitorBrightness` (internal
/// laptop panels) via RAII `ComGuard::init_mta()`, falling back to DXVA2 `GetMonitorBrightness`
/// for DDC/CI external monitors (`AD-5`, `AD-13`).
pub fn read_display_brightness_pct(hmonitor_raw: isize) -> Option<u32> {
    let wmi_pct = {
        let com = crate::windows_tracker::ComGuard::init_mta();
        if com.is_usable() {
            // Drop all WMI COM interfaces before `com` calls `CoUninitialize()` (AD-5).
            connect_wmi_root_wmi().and_then(|svc| unsafe { query_wmi_current_brightness(&svc) })
        } else {
            None
        }
    };
    let resolved_hmon = if hmonitor_raw == 0 {
        crate::win_shell::active_monitor_hmonitor()
    } else {
        hmonitor_raw
    };
    wmi_pct.or_else(|| read_dxva2_brightness_pct(resolved_hmon))
}

/// Starts a zero-idle-CPU WMI `WmiMonitorBrightnessEvent` push watcher (`AD-5`, `AD-13`).
/// On desktop systems without internal WMI backlight support, the probe fails immediately and
/// the thread exits cleanly with zero errors and zero polling.
pub fn start_brightness_watcher<F>(on_change: F)
where
    F: Fn(u32) + Send + Sync + 'static,
{
    if BRIGHTNESS_WATCHER_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    BRIGHTNESS_WATCHER_STOP.store(false, Ordering::SeqCst);

    let _ = std::thread::Builder::new()
        .name("prismbar-brightness-wmi".to_string())
        .spawn(move || {
            struct RunningGuard;
            impl Drop for RunningGuard {
                fn drop(&mut self) {
                    BRIGHTNESS_WATCHER_RUNNING.store(false, Ordering::SeqCst);
                }
            }
            let _running = RunningGuard;
            // Declare `ComGuard` BEFORE WMI COM objects so all interfaces drop before `CoUninitialize`.
            let com = crate::windows_tracker::ComGuard::init_mta();
            if !com.is_usable() {
                return;
            }
            {
                let Some(services) = connect_wmi_root_wmi() else {
                    return;
                };
                // Desktop monitors without internal backlight return None -> exit immediately (0% CPU).
                if unsafe { query_wmi_current_brightness(&services) }.is_none() {
                    return;
                }
                let Ok(enumerator) = (unsafe {
                    services.ExecNotificationQuery(
                        &BSTR::from("WQL"),
                        &BSTR::from("SELECT * FROM WmiMonitorBrightnessEvent"),
                        WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                        None,
                    )
                }) else {
                    return;
                };
                unsafe {
                    set_wmi_proxy_blanket(&enumerator);
                }

                let prop_w = wide("Brightness");
                while !BRIGHTNESS_WATCHER_STOP.load(Ordering::Acquire) {
                    let mut objects = [None; 1];
                    let mut returned = 0u32;
                    let hr = unsafe { enumerator.Next(500, &mut objects, &mut returned) };
                    if BRIGHTNESS_WATCHER_STOP.load(Ordering::Acquire) {
                        break;
                    }
                    if hr.is_err() {
                        break;
                    }
                    if returned == 0 {
                        continue;
                    }
                    if let Some(obj) = objects[0].take() {
                        let mut val = VARIANT::default();
                        if unsafe {
                            obj.Get(PCWSTR(prop_w.as_ptr()), 0, &mut val, None, None)
                        }
                        .is_ok()
                        {
                            if let Some(pct) = brightness_variant_to_u32(&val) {
                                on_change(pct.min(100));
                            }
                        }
                    }
                }
            }
        });
}

/// Signals the WMI brightness watcher thread to stop cleanly on shutdown/recovery.
pub fn stop_brightness_watcher() {
    BRIGHTNESS_WATCHER_STOP.store(true, Ordering::SeqCst);
}

pub fn switch_keyboard_layout() -> String {
    let before = get_keyboard_layout_code();
    unsafe {
        let target = resolve_layout_target_hwnd();
        if !target.0.is_null() && IsWindow(target).as_bool() {
            // INPUTLANGCHANGE_FORWARD = 2
            let _ = PostMessageW(target, WM_INPUTLANGCHANGEREQUEST, WPARAM(2), LPARAM(0));
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(35));
    let after = get_keyboard_layout_code();
    if after != before {
        return after;
    }

    // Some modern UWP / WinUI3 surfaces ignore WM_INPUTLANGCHANGEREQUEST; fall back to
    // Win+Space only if at least two keyboard layouts are actually installed.
    let layout_count = unsafe { GetKeyboardLayoutList(None) };
    if layout_count >= 2 && send_win_chord(VK_SPACE.0).is_ok() {
        std::thread::sleep(std::time::Duration::from_millis(55));
        return get_keyboard_layout_code();
    }
    after
}

// ======================= BLUETOOTH & HID PERIPHERALS =======================

pub use crate::battery::PeripheralBattery;

pub fn get_peripheral_batteries() -> Vec<PeripheralBattery> {
    crate::battery::get_peripheral_batteries()
}

// ======================= TWO-TIER TRAY BACKGROUND APPS =======================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTrayWindowCandidate {
    pub hwnd: isize,
    pub pid: u32,
    pub exe_path: String,
    pub title: String,
    pub class_name: String,
    pub is_visible: bool,
    pub is_tool_window: bool,
    pub has_owner: bool,
    pub has_class_icon: bool,
    pub has_app_frame_style: bool,
}

pub fn canonical_tray_exe_key(exe_path: &str) -> String {
    exe_path.trim().replace('/', "\\").to_ascii_lowercase()
}

fn exe_basename_lower(exe_path: &str) -> String {
    let norm = canonical_tray_exe_key(exe_path);
    norm.rsplit('\\').next().unwrap_or(&norm).to_string()
}

/// Filters out synthetic Win32 internal helper window classes (IME, OLE, tooltips, DWM)
/// so headless console/worker processes that only own an IME window are not treated as tray apps.
pub fn is_synthetic_tray_window_class(class_name: &str) -> bool {
    matches!(
        class_name.trim(),
        "IME"
            | "MSCTFIME UI"
            | "Default IME"
            | "CicMarshalWndClass"
            | "GDI+ Hook Window Class"
            | "tooltips_class32"
            | "OleMainThreadWndClass"
            | "WorkerW"
            | "Progman"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "#32768"
            | "EdgeUiInputWndClass"
            | "DummyDWMListenerWindow"
            | "TaskListThumbnailWnd"
    )
}

/// Filters out Windows OS daemons, shell hosts, TestBar itself, and headless subprocess helpers
/// while keeping real user background & tray-resident applications.
pub fn is_excluded_tray_process(exe_path: &str) -> bool {
    let norm = canonical_tray_exe_key(exe_path);
    if norm.is_empty() {
        return true;
    }
    let base = exe_basename_lower(&norm);
    if base.is_empty() {
        return true;
    }

    // Explicitly allow real Windows Security tray icon even though it lives under System32
    if base == "securityhealthsystray.exe" {
        return false;
    }

    if matches!(
        base.as_str(),
        "testbar.exe"
            | "explorer.exe"
            | "shellhost.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "textinputhost.exe"
            | "searchhost.exe"
            | "searchapp.exe"
            | "searchindexer.exe"
            | "runtimebroker.exe"
            | "svchost.exe"
            | "sihost.exe"
            | "taskhostw.exe"
            | "ctfmon.exe"
            | "dwm.exe"
            | "dllhost.exe"
            | "conhost.exe"
            | "applicationframehost.exe"
            | "systemsettings.exe"
            | "lockapp.exe"
            | "smartscreen.exe"
            | "msedgewebview2.exe"
            | "backgroundtaskhost.exe"
            | "compkgsrv.exe"
            | "wmiprvse.exe"
            | "audiodg.exe"
            | "fontdrvhost.exe"
            | "spoolsv.exe"
            | "dashost.exe"
            | "wudfhost.exe"
            | "mousocoreworker.exe"
            | "usoclient.exe"
            | "widgets.exe"
            | "widgetservice.exe"
            | "phoneexperiencehost.exe"
            | "crossdeviceresume.exe"
            | "crossdeviceservice.exe"
            | "yourphone.exe"
            | "gamebar.exe"
            | "gamebarftserver.exe"
            | "amdrsserv.exe"
            | "amdow.exe"
            | "atieclxx.exe"
            | "atiesrxx.exe"
            | "cncmd.exe"
            | "nvcontainer.exe"
            | "nvdisplay.container.exe"
            | "nvtelemetrycontainer.exe"
            | "nvsphelper64.exe"
            | "tabtip.exe"
            | "tabtip32.exe"
            | "msctfmonitor.exe"
            | "credentialuibroker.exe"
            | "useroobebroker.exe"
            | "systemsettingsbroker.exe"
            | "pickerhost.exe"
            | "openwith.exe"
            | "consent.exe"
            | "presentationfontcache.exe"
            | "update.exe"
    ) {
        return true;
    }

    if base.starts_with("gamebar")
        || base.starts_with("amdrsserv")
        || base.starts_with("widgets")
    {
        return true;
    }

    if norm.starts_with(r"c:\windows\system32\")
        || norm.starts_with(r"c:\windows\syswow64\")
        || norm.starts_with(r"c:\windows\systemapps\")
        || norm.starts_with(r"c:\windows\immersivecontrolpanel\")
        || norm.starts_with(r"c:\windows\winsxs\")
        || norm.starts_with(r"c:\windows\servicing\")
    {
        return true;
    }

    const EXCLUDED_BASENAME_TOKENS: [&str; 9] = [
        "webview2",
        "crashpad",
        "crashhandler",
        "crashreporter",
        "webhelper",
        "updater",
        "helper",
        "broker",
        "elevation_service",
    ];
    EXCLUDED_BASENAME_TOKENS.iter().any(|tok| base.contains(tok))
}

/// Scores candidate top-level windows for a background app so we pick its real activatable
/// main/owner window (with title/icon) instead of a tiny hidden helper HWND.
pub fn score_tray_candidate(c: &RawTrayWindowCandidate) -> i32 {
    let mut score = 0;
    if !c.has_owner {
        score += 40;
    }
    if !c.is_tool_window {
        score += 30;
    }
    if !c.title.trim().is_empty() {
        score += 25;
    }
    if c.has_class_icon {
        score += 15;
    }
    if c.has_app_frame_style {
        score += 10;
    }
    if !c.is_visible {
        score += 5;
    }
    score
}

/// Pure grouping & deduplication routine turning enumerated top-level windows into compact
/// `TrayAppItem` entries:
/// - Excludes own process, synthetic IME/OLE classes, OS/helper processes, and any process
///   already represented by a visible taskbar `AppWindowGroup`.
/// - Deduplicates by canonical lowercase `exe_path`, collecting `all_pids` and keeping the
///   highest-scoring hidden/tray `hwnd`.
/// - Resolves `icon_key` via `resolve_icon_key` (`IconCache` pipeline).
pub fn build_tray_background_apps<FResolveIcon>(
    candidates: Vec<RawTrayWindowCandidate>,
    open_taskbar_groups: &[AppWindowGroup],
    own_pid: u32,
    mut resolve_icon_key: FResolveIcon,
) -> Vec<TrayAppItem>
where
    FResolveIcon: FnMut(&str, Option<isize>) -> Option<String>,
{
    let mut open_exe_paths = HashSet::new();
    let mut open_exe_bases = HashSet::new();
    let mut open_pids = HashSet::new();

    for g in open_taskbar_groups {
        let g_norm = canonical_tray_exe_key(&g.exe_path);
        if !g_norm.is_empty() {
            open_exe_paths.insert(g_norm.clone());
            let base = exe_basename_lower(&g_norm);
            if !base.is_empty() {
                open_exe_bases.insert(base);
            }
        }
        for w in &g.windows {
            if w.pid != 0 {
                open_pids.insert(w.pid);
            }
            let w_norm = canonical_tray_exe_key(&w.exe_path);
            if !w_norm.is_empty() {
                open_exe_paths.insert(w_norm.clone());
                let base = exe_basename_lower(&w_norm);
                if !base.is_empty() {
                    open_exe_bases.insert(base);
                }
            }
        }
    }

    struct GroupAcc {
        id: String,
        exe_path: String,
        best_hwnd: isize,
        best_pid: u32,
        best_score: i32,
        has_meaningful_window: bool,
        pids: HashSet<u32>,
    }

    let mut groups: HashMap<String, GroupAcc> = HashMap::new();

    for c in candidates {
        if c.pid == 0 || c.pid == own_pid || c.hwnd == 0 {
            continue;
        }
        if is_synthetic_tray_window_class(&c.class_name) {
            continue;
        }
        if is_excluded_tray_process(&c.exe_path) {
            continue;
        }

        let norm_exe = canonical_tray_exe_key(&c.exe_path);
        let base_exe = exe_basename_lower(&norm_exe);
        if base_exe.is_empty() {
            continue;
        }
        if open_pids.contains(&c.pid)
            || open_exe_paths.contains(&norm_exe)
            || open_exe_bases.contains(&base_exe)
        {
            continue;
        }

        // Skip standard visible unowned desktop windows that belong on the taskbar rather than tray.
        if c.is_visible && !c.is_tool_window && !c.has_owner && !c.title.trim().is_empty() {
            continue;
        }

        let score = score_tray_candidate(&c);
        let meaningful =
            !c.title.trim().is_empty() || c.has_class_icon || c.has_app_frame_style;
        // Deduplicate strictly by lowercase executable filename (`base_exe`) so multi-worker
        // apps never spawn duplicate tray icons across sibling/versioned subdirectories.
        match groups.get_mut(&base_exe) {
            Some(acc) => {
                acc.pids.insert(c.pid);
                acc.has_meaningful_window |= meaningful;
                if score > acc.best_score {
                    acc.best_score = score;
                    acc.best_hwnd = c.hwnd;
                    acc.best_pid = c.pid;
                    acc.exe_path = c.exe_path;
                }
            }
            None => {
                let mut pids = HashSet::new();
                pids.insert(c.pid);
                groups.insert(
                    base_exe.clone(),
                    GroupAcc {
                        id: base_exe,
                        exe_path: c.exe_path,
                        best_hwnd: c.hwnd,
                        best_pid: c.pid,
                        best_score: score,
                        has_meaningful_window: meaningful,
                        pids,
                    },
                );
            }
        }
    }

    let mut items: Vec<TrayAppItem> = groups
        .into_values()
        .filter_map(|acc| {
            let mut all_pids: Vec<u32> = acc.pids.into_iter().collect();
            all_pids.sort_unstable();
            let hwnd = (acc.best_hwnd != 0).then_some(acc.best_hwnd);
            let name = friendly_exe_name(&acc.exe_path);
            let icon_key = resolve_icon_key(&acc.exe_path, hwnd);
            // Drop noisy headless worker hosts that have neither an extracted icon nor a
            // titled/framed/iconed window of their own.
            if icon_key.is_none() && !acc.has_meaningful_window {
                return None;
            }
            Some(TrayAppItem {
                id: acc.id,
                hwnd,
                pid: acc.best_pid,
                all_pids,
                name,
                exe_path: acc.exe_path,
                icon_key,
                icon_data: None,
                initial_tooltip: None,
                tray_icon_id: None,
            })
        })
        .collect();

    items.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    if items.len() > MAX_TRAY_APPS {
        items.truncate(MAX_TRAY_APPS);
    }
    items
}

fn enumerate_tray_window_candidates(own_pid: u32) -> Vec<RawTrayWindowCandidate> {
    struct EnumCtx {
        own_pid: u32,
        exe_memo: HashMap<u32, Option<String>>,
        candidates: Vec<RawTrayWindowCandidate>,
    }

    extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let ctx = &mut *(lparam.0 as *mut EnumCtx);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.own_pid {
                return BOOL(1);
            }

            let mut cls_buf = [0u16; 96];
            let cls_len = GetClassNameW(hwnd, &mut cls_buf);
            let class_name = if cls_len > 0 {
                String::from_utf16_lossy(&cls_buf[..cls_len as usize])
            } else {
                String::new()
            };
            if is_synthetic_tray_window_class(&class_name) {
                return BOOL(1);
            }

            let exe_opt = ctx
                .exe_memo
                .entry(pid)
                .or_insert_with(|| process_exe_path(pid))
                .clone();
            let Some(exe_path) = exe_opt else {
                return BOOL(1);
            };
            if is_excluded_tray_process(&exe_path) {
                return BOOL(1);
            }

            let title_len = GetWindowTextLengthW(hwnd);
            let title = if title_len > 0 && title_len < 512 {
                let mut buf = vec![0u16; (title_len + 1) as usize];
                let got = GetWindowTextW(hwnd, &mut buf);
                if got > 0 {
                    String::from_utf16_lossy(&buf[..got as usize])
                } else {
                    String::new()
                }
            } else {
                String::new()
            };

            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let is_visible = IsWindowVisible(hwnd).as_bool();
            let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
            let has_owner = !GetWindow(hwnd, GW_OWNER).unwrap_or_default().0.is_null();
            let has_class_icon =
                GetClassLongPtrW(hwnd, GCLP_HICON) != 0 || GetClassLongPtrW(hwnd, GCLP_HICONSM) != 0;
            let has_app_frame_style = (style & (WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0)) != 0;

            ctx.candidates.push(RawTrayWindowCandidate {
                hwnd: hwnd.0 as isize,
                pid,
                exe_path,
                title,
                class_name,
                is_visible,
                is_tool_window,
                has_owner,
                has_class_icon,
                has_app_frame_style,
            });
        }
        BOOL(1)
    }

    let mut ctx = EnumCtx {
        own_pid,
        exe_memo: HashMap::new(),
        candidates: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.candidates
}

fn extract_exe_icon_data_uri(path: &str) -> Option<String> {
    extract_path_icon_raw(path)
}

fn extract_hwnd_icon_data_uri(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    unsafe {
        for kind in [ICON_BIG, ICON_SMALL2, ICON_SMALL] {
            let mut result: usize = 0;
            let ok = SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(kind as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                40,
                Some(&mut result),
            );
            if ok.0 != 0 && result != 0 {
                if let Some(url) = hicon_to_data_url(HICON(result as *mut _), 64) {
                    return Some(url);
                }
            }
        }
        for idx in [GCLP_HICON, GCLP_HICONSM] {
            let raw = GetClassLongPtrW(hwnd, idx);
            if raw != 0 {
                if let Some(url) = hicon_to_data_url(HICON(raw as *mut _), 64) {
                    return Some(url);
                }
            }
        }
    }
    None
}

fn resolve_tray_icon_into_cache(
    exe_path: &str,
    hwnd_raw: Option<isize>,
    cache: &mut IconCache,
    icon_sources: &mut Vec<(String, String)>,
    seen_sources: &mut HashSet<String>,
) -> Option<String> {
    let trimmed = exe_path.trim();
    let hwnd = hwnd_raw
        .filter(|&h| h != 0)
        .map(|h| HWND(h as *mut _))
        .unwrap_or_default();

    if !trimmed.is_empty() && !is_application_frame_host(trimmed) {
        let key = icon_cache::path_icon_key(trimmed);
        if seen_sources.insert(key.clone()) {
            icon_sources.push((key.clone(), trimmed.to_string()));
        }
        if cache.get(&key).is_some() {
            return Some(key);
        }
        let extracted = extract_exe_icon_data_uri(trimmed).or_else(|| extract_hwnd_icon_data_uri(hwnd));
        if let Some(uri) = extracted {
            cache.put(key.clone(), uri);
            return Some(key);
        }
    }

    if let Some(raw) = hwnd_raw.filter(|&h| h != 0) {
        let key = icon_cache::hwnd_key(raw, 0);
        if cache.get(&key).is_some() {
            return Some(key);
        }
        let extracted = extract_hwnd_icon_data_uri(HWND(raw as *mut _))?;
        cache.put(key.clone(), extracted);
        return Some(key);
    }

    None
}

/// Pure filter removing user-hidden tray entries matching by normalized `id`, `exe_path`,
/// executable basename, or display `name` (case-insensitive).
pub fn filter_hidden_tray_apps(items: Vec<TrayAppInfo>, hidden_keys: &[String]) -> Vec<TrayAppInfo> {
    if hidden_keys.is_empty() {
        return items;
    }
    let hidden_set: HashSet<String> = hidden_keys
        .iter()
        .map(|k| canonical_tray_exe_key(k))
        .filter(|k| !k.is_empty())
        .collect();
    if hidden_set.is_empty() {
        return items;
    }

    items
        .into_iter()
        .filter(|item| {
            let norm_id = canonical_tray_exe_key(&item.id);
            let norm_exe = canonical_tray_exe_key(&item.exe_path);
            let base = exe_basename_lower(&norm_exe);
            let name_low = item.name.trim().to_ascii_lowercase();
            !(hidden_set.contains(&norm_id)
                || hidden_set.contains(&norm_exe)
                || (!base.is_empty() && hidden_set.contains(&base))
                || (!name_low.is_empty() && hidden_set.contains(&name_low)))
        })
        .collect()
}

// ======================= WIN11 NOTIFYICONSETTINGS TRAY (OPTION A) =======================

const NOTIFY_ICON_SETTINGS_SUBKEY: &str = r"Control Panel\NotifyIconSettings";
const MAX_NOTIFY_ICON_SNAPSHOT_READ_BYTES: usize = 256 * 1024;
const MAX_NOTIFY_ICON_SNAPSHOT_CACHE_BYTES: usize = 128 * 1024;
const FNV1A_TRAY_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_TRAY_PRIME: u64 = 0x0000_0100_0000_01b3;

static KNOWN_FOLDER_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

fn known_folder_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    KNOWN_FOLDER_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

struct SnapshotHandleGuard(HANDLE);

impl Drop for SnapshotHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct CoTaskMemPwstrGuard(PWSTR);

impl Drop for CoTaskMemPwstrGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                CoTaskMemFree(Some(self.0 .0 as *const _));
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawNotifyIconEntry {
    pub subkey: String,
    pub executable_path: String,
    pub initial_tooltip: String,
    pub publisher: String,
    pub is_promoted: Option<bool>,
    pub icon_snapshot: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveProcessEntry {
    pub pid: u32,
    pub exe_path: String,
    pub exe_name: String,
}

fn parse_guid_str(raw: &str) -> Option<GUID> {
    let trimmed = raw.trim().trim_start_matches('{').trim_end_matches('}');
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 5 {
        return None;
    }
    if parts[0].len() != 8
        || parts[1].len() != 4
        || parts[2].len() != 4
        || parts[3].len() != 4
        || parts[4].len() != 12
    {
        return None;
    }
    let data1 = u32::from_str_radix(parts[0], 16).ok()?;
    let data2 = u16::from_str_radix(parts[1], 16).ok()?;
    let data3 = u16::from_str_radix(parts[2], 16).ok()?;
    let d4_hi = u16::from_str_radix(parts[3], 16).ok()?;
    let d4_lo = u64::from_str_radix(parts[4], 16).ok()?;
    let data4 = [
        (d4_hi >> 8) as u8,
        (d4_hi & 0xff) as u8,
        ((d4_lo >> 40) & 0xff) as u8,
        ((d4_lo >> 32) & 0xff) as u8,
        ((d4_lo >> 24) & 0xff) as u8,
        ((d4_lo >> 16) & 0xff) as u8,
        ((d4_lo >> 8) & 0xff) as u8,
        (d4_lo & 0xff) as u8,
    ];
    Some(GUID::from_values(data1, data2, data3, data4))
}

/// Splits a Win11 `NotifyIconSettings` Known Folder prefixed path like
/// `{6D809377-6AF0-444B-8957-A3773F02200E}\App\app.exe` into `("{6D809377-...}", "App\\app.exe")`.
pub fn split_known_folder_prefix(raw: &str) -> Option<(&str, &str)> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let close_idx = trimmed.find('}')?;
    if close_idx != 37 {
        return None;
    }
    let guid_braced = &trimmed[..=close_idx];
    let rest = trimmed[close_idx + 1..].trim_start_matches(['\\', '/']);
    Some((guid_braced, rest))
}

/// Pure Known Folder path normalizer accepting an injectable resolver for deterministic unit tests.
pub fn resolve_known_folder_path_with<F>(raw: &str, resolver: F) -> String
where
    F: FnOnce(&str) -> Option<String>,
{
    let trimmed = raw.trim();
    if let Some((guid_braced, rest)) = split_known_folder_prefix(trimmed) {
        if let Some(base) = resolver(guid_braced) {
            let clean_base = base.trim().trim_end_matches(['\\', '/']);
            if rest.is_empty() {
                return clean_base.to_string();
            }
            return format!("{clean_base}\\{}", rest.replace('/', "\\"));
        }
    }
    trimmed.replace('/', "\\")
}

fn resolve_known_folder_guid_cached(guid_braced: &str) -> Option<String> {
    let key = guid_braced.to_ascii_uppercase();
    if let Some(hit) = known_folder_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        return hit;
    }

    let resolved = parse_guid_str(&key).and_then(|guid| unsafe {
        let pwstr = SHGetKnownFolderPath(&guid, KNOWN_FOLDER_FLAG(0), HANDLE::default()).ok()?;
        let _guard = CoTaskMemPwstrGuard(pwstr);
        let s = pwstr.to_string().ok()?;
        let trimmed = s.trim().to_string();
        (!trimmed.is_empty()).then_some(trimmed)
    });

    known_folder_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, resolved.clone());
    resolved
}

fn resolve_known_folder_path_live(raw: &str) -> String {
    resolve_known_folder_path_with(raw, resolve_known_folder_guid_cached)
}

/// Validates a PNG header (`\x89PNG\r\n\x1a\n` + `IHDR`) and extracts `(width, height)` in `1..=2048`.
pub fn parse_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 24 {
        return None;
    }
    if bytes[..8] != PNG_SIG || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if !(1..=2048).contains(&width) || !(1..=2048).contains(&height) {
        return None;
    }
    Some((width, height))
}

/// Chooses whether to prefer Win11's stored `IconSnapshot` PNG (`tray:<hash>`) over extracting
/// the executable icon (`exe:<hash>`):
/// - Always prefers `IconSnapshot` for `nvcontainer.exe` (generic exe icon vs crisp 128px NVIDIA icon).
/// - Prefers `IconSnapshot` for `WindowsApps` paths (when `<= 256px`) and crisp native tray icons (`32..=256px`).
/// - Prefers crisp exe extraction first for tiny `16×16` snapshots or oversized `> 256px` blobs
///   (falling back to `IconSnapshot` if exe extraction fails).
pub fn should_prefer_icon_snapshot(exe_path: &str, snap_dims: Option<(u32, u32)>) -> bool {
    let Some((w, h)) = snap_dims else {
        return false;
    };
    let norm = canonical_tray_exe_key(exe_path);
    let base = exe_basename_lower(&norm);
    if base == "nvcontainer.exe" {
        return true;
    }
    if norm.contains(r"\windowsapps\") && w <= 256 && h <= 256 {
        return true;
    }
    (32..=256).contains(&w) && (32..=256).contains(&h)
}

/// Deterministic `IconCache` key (`tray:<16hex>`) for a `NotifyIconSettings` PNG `IconSnapshot`.
pub fn tray_snapshot_icon_key(subkey_name: &str, base_exe: &str) -> String {
    let mut hash = FNV1A_TRAY_OFFSET_BASIS;
    for byte in subkey_name.trim().to_ascii_lowercase().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV1A_TRAY_PRIME);
    }
    hash ^= u64::from(b'|');
    hash = hash.wrapping_mul(FNV1A_TRAY_PRIME);
    for byte in base_exe.trim().to_ascii_lowercase().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV1A_TRAY_PRIME);
    }
    format!("tray:{hash:016x}")
}

/// Detects temporary Windows 11 OS privacy indicator entries (mic / camera / location access badges)
/// that Explorer persists in `NotifyIconSettings` under arbitrary app executables (e.g. browsers).
pub fn is_os_privacy_tooltip(tooltip: &str) -> bool {
    let low = tooltip.trim().to_lowercase();
    if low.is_empty() {
        return false;
    }
    const PRIVACY_PHRASES: [&str; 19] = [
        "открыли доступ к своему микрофону",
        "открыли доступ к своей камере",
        "открыли доступ к своему местоположению",
        "контроля доступа",
        "использует ваш микрофон",
        "использует вашу камеру",
        "использует ваше местоположение",
        "доступ к микрофону",
        "доступ к камере",
        "доступ к местоположению",
        "using your microphone",
        "using your camera",
        "using your location",
        "accessed your microphone",
        "accessed your camera",
        "accessed your location",
        "shared your microphone",
        "shared your camera",
        "click to control access",
    ];
    PRIVACY_PHRASES.iter().any(|p| low.contains(p))
}

/// Identifies web browsers so they are excluded from `^` while already open on the taskbar,
/// while still allowing a background-only browser tray icon if no visible window is open.
pub fn is_browser_exe(base_exe: &str) -> bool {
    let base = exe_basename_lower(base_exe);
    matches!(
        base.as_str(),
        "chrome.exe"
            | "msedge.exe"
            | "firefox.exe"
            | "zen.exe"
            | "brave.exe"
            | "opera.exe"
            | "opera_gx.exe"
            | "vivaldi.exe"
            | "browser.exe"
            | "arc.exe"
            | "waterfox.exe"
            | "librewolf.exe"
            | "floorp.exe"
            | "thorium.exe"
            | "chromium.exe"
            | "iexplore.exe"
    )
}

/// Excludes TestBar itself and Windows OS shell/system hosts from `NotifyIconSettings` tray output
/// while explicitly allowing real user tray utilities like `nvcontainer.exe` (NVIDIA Settings),
/// `securityhealthsystray.exe` (Windows Security), and `magicpodsservice.exe`.
pub fn is_excluded_notify_icon_process(exe_path: &str) -> bool {
    let norm = canonical_tray_exe_key(exe_path);
    if norm.is_empty() {
        return true;
    }
    let base = exe_basename_lower(&norm);
    if base.is_empty() {
        return true;
    }

    // Explicitly allow real Win11 system/GPU tray icons that live under System32 or NvContainer.
    if matches!(base.as_str(), "nvcontainer.exe" | "securityhealthsystray.exe") {
        return false;
    }

    if base.starts_with("testbar")
        || base.starts_with("gamebar")
        || base.starts_with("widgets")
    {
        return true;
    }

    if matches!(
        base.as_str(),
        "explorer.exe"
            | "shellhost.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "textinputhost.exe"
            | "searchhost.exe"
            | "searchapp.exe"
            | "searchindexer.exe"
            | "runtimebroker.exe"
            | "svchost.exe"
            | "sihost.exe"
            | "taskhostw.exe"
            | "ctfmon.exe"
            | "dwm.exe"
            | "dllhost.exe"
            | "conhost.exe"
            | "applicationframehost.exe"
            | "systemsettings.exe"
            | "lockapp.exe"
            | "smartscreen.exe"
            | "msedgewebview2.exe"
            | "backgroundtaskhost.exe"
            | "compkgsrv.exe"
            | "wmiprvse.exe"
            | "audiodg.exe"
            | "monotificationux.exe"
            | "mousocoreworker.exe"
            | "usoclient.exe"
            | "phoneexperiencehost.exe"
            | "crossdeviceresume.exe"
            | "crossdeviceservice.exe"
            | "yourphone.exe"
            | "tabtip.exe"
            | "tabtip32.exe"
            | "msctfmonitor.exe"
            | "credentialuibroker.exe"
            | "useroobebroker.exe"
            | "systemsettingsbroker.exe"
            | "pickerhost.exe"
            | "openwith.exe"
            | "consent.exe"
            | "officeclicktorun.exe"
            | "nvdisplay.container.exe"
    ) {
        return true;
    }

    const EXCLUDED_TOKENS: [&str; 4] = [
        "webview2",
        "crashpad",
        "crashhandler",
        "crashreporter",
    ];
    EXCLUDED_TOKENS.iter().any(|tok| base.contains(tok))
}

/// Cleans a `NotifyIconSettings` `InitialTooltip` to a concise app name (first non-empty line,
/// stripping dynamic `" — status"` / `" - status"` suffixes when the app prefix is >= 3 chars).
pub fn clean_tray_tooltip(initial_tooltip: &str) -> Option<String> {
    let first_line = initial_tooltip
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let mut cleaned = first_line;
    for sep in [" — ", " – ", " - ", " | ", "\t"] {
        if let Some((head, _)) = cleaned.split_once(sep) {
            let head_trimmed = head.trim();
            if head_trimmed.chars().count() >= 3 {
                cleaned = head_trimmed;
                break;
            }
        }
    }
    let cleaned = cleaned.trim().trim_end_matches([':', '.']).trim();
    if cleaned.is_empty()
        || cleaned.chars().count() > 48
        || cleaned.contains('\\')
        || cleaned.contains('/')
    {
        return None;
    }
    Some(cleaned.to_string())
}

fn known_tray_display_name(base_exe: &str) -> Option<&'static str> {
    match base_exe {
        "nvcontainer.exe" => Some("Настройки NVIDIA"),
        "securityhealthsystray.exe" => Some("Безопасность Windows"),
        "vgtray.exe" => Some("Riot Vanguard"),
        "magicpodsservice.exe" => Some("MagicPods"),
        "radeonsoftware.exe" => Some("AMD Software"),
        "wallpaper32.exe" | "wallpaper64.exe" => Some("Wallpaper Engine"),
        "spark desktop.exe" => Some("Spark"),
        "hearthstonedecktracker.exe" => Some("Hearthstone Deck Tracker"),
        "fluentflyout.exe" => Some("FluentFlyout"),
        "battle.net.exe" => Some("Battle.net"),
        _ => None,
    }
}

/// Resolves a clean human-readable tray app name from `InitialTooltip`, known tray utility
/// overrides, or executable stem fallback.
pub fn resolve_tray_display_name(exe_path: &str, initial_tooltip: &str) -> String {
    let base = exe_basename_lower(exe_path);
    if let Some(tip) = clean_tray_tooltip(initial_tooltip) {
        return tip;
    }
    if let Some(known) = known_tray_display_name(&base) {
        return known.to_string();
    }
    friendly_exe_name(exe_path)
}

fn score_notify_icon_entry(
    entry: &RawNotifyIconEntry,
    base_exe: &str,
    exact_path_match: bool,
) -> i32 {
    let mut score = 0i32;
    if exact_path_match {
        score += 50;
    }
    if entry.is_promoted == Some(true) {
        score += 30;
    }
    if let Some(cleaned) = clean_tray_tooltip(&entry.initial_tooltip) {
        score += 25;
        let stem = base_exe.strip_suffix(".exe").unwrap_or(base_exe);
        if stem.len() >= 3 && cleaned.to_lowercase().contains(stem) {
            score += 15;
        }
    }
    if let Some(snap) = entry.icon_snapshot.as_deref() {
        if let Some((w, h)) = parse_png_dimensions(snap) {
            score += if w >= 32 && h >= 32 { 20 } else { 10 };
        }
    }
    score
}

/// Pure Option-A Win11 tray builder intersecting `HKCU\Control Panel\NotifyIconSettings` entries
/// against live current-session processes:
/// - Keeps real tray-resident apps (Steam, Telegram, Battle.net, NVIDIA, Wallpaper Engine,
///   Riot Vanguard, PowerToys, etc.) visible in `^` even when they also have an open window
///   on the taskbar, enriching `hwnd` from the open taskbar group when present.
/// - Excludes OS privacy indicator ghosts (mic/camera/location tooltips), open browsers,
///   own TestBar process, and OS shell hosts.
/// - Deduplicates multi-subkey apps (e.g. Overwolf or upgraded paths) strictly by lowercase
///   executable filename, selecting the highest-scoring live subkey.
pub fn build_tray_apps_from_notify_settings<FResolveIcon>(
    entries: Vec<RawNotifyIconEntry>,
    live_processes: &[LiveProcessEntry],
    open_taskbar_groups: &[AppWindowGroup],
    fallback_hwnds: &HashMap<String, (isize, u32)>,
    extra_open_bases: &HashSet<String>,
    own_pid: u32,
    mut resolve_icon: FResolveIcon,
) -> Vec<TrayAppItem>
where
    FResolveIcon: FnMut(&str, Option<isize>, &str, Option<&[u8]>) -> Option<String>,
{
    let mut open_exe_paths = HashSet::new();
    let mut open_exe_bases: HashSet<String> = extra_open_bases.clone();
    let mut open_hwnd_by_base: HashMap<String, (isize, u32)> = HashMap::new();

    for g in open_taskbar_groups {
        let g_norm = canonical_tray_exe_key(&g.exe_path);
        let g_base = exe_basename_lower(&g_norm);
        if !g_norm.is_empty() {
            open_exe_paths.insert(g_norm);
        }
        if !g_base.is_empty() {
            open_exe_bases.insert(g_base.clone());
        }
        for w in &g.windows {
            let w_norm = canonical_tray_exe_key(&w.exe_path);
            let w_base = if !w_norm.is_empty() {
                open_exe_paths.insert(w_norm.clone());
                exe_basename_lower(&w_norm)
            } else {
                g_base.clone()
            };
            if !w_base.is_empty() {
                open_exe_bases.insert(w_base.clone());
                if w.hwnd != 0 {
                    // Prefer the active window if available, otherwise keep the first valid HWND.
                    if w.is_active || !open_hwnd_by_base.contains_key(&w_base) {
                        open_hwnd_by_base.insert(w_base, (w.hwnd, w.pid));
                    }
                }
            }
        }
    }

    let mut live_by_base: HashMap<String, Vec<&LiveProcessEntry>> = HashMap::new();
    for proc in live_processes {
        if proc.pid == 0 || proc.pid == own_pid {
            continue;
        }
        let base = if !proc.exe_name.trim().is_empty() {
            exe_basename_lower(&proc.exe_name)
        } else {
            exe_basename_lower(&proc.exe_path)
        };
        if !base.is_empty() {
            live_by_base.entry(base).or_default().push(proc);
        }
    }

    struct SelectedEntry {
        entry: RawNotifyIconEntry,
        resolved_exe_path: String,
        score: i32,
        cleaned_tip_len: usize,
    }

    let mut winners: HashMap<String, SelectedEntry> = HashMap::new();

    for entry in entries {
        if entry.executable_path.trim().is_empty() {
            continue;
        }
        if is_os_privacy_tooltip(&entry.initial_tooltip) {
            continue;
        }
        let norm_reg = canonical_tray_exe_key(&entry.executable_path);
        let base_exe = exe_basename_lower(&norm_reg);
        if base_exe.is_empty() || !base_exe.ends_with(".exe") {
            continue;
        }
        let Some(procs) = live_by_base.get(&base_exe) else {
            continue;
        };

        let mut exact_path_match = false;
        let mut live_exe_path: Option<&str> = None;
        for p in procs {
            let p_norm = canonical_tray_exe_key(&p.exe_path);
            if !p_norm.is_empty() {
                if p_norm == norm_reg {
                    exact_path_match = true;
                    live_exe_path = Some(&p.exe_path);
                    break;
                }
                if live_exe_path.is_none() {
                    live_exe_path = Some(&p.exe_path);
                }
            }
        }

        let resolved_exe_path = live_exe_path
            .unwrap_or(&entry.executable_path)
            .trim()
            .to_string();
        if is_excluded_notify_icon_process(&resolved_exe_path) {
            continue;
        }

        let resolved_norm = canonical_tray_exe_key(&resolved_exe_path);
        if is_browser_exe(&base_exe)
            && (open_exe_bases.contains(&base_exe) || open_exe_paths.contains(&resolved_norm))
        {
            continue;
        }

        let score = score_notify_icon_entry(&entry, &base_exe, exact_path_match);
        let cleaned_tip_len = clean_tray_tooltip(&entry.initial_tooltip)
            .map(|s| s.chars().count())
            .unwrap_or(usize::MAX);

        let replace = match winners.get(&base_exe) {
            None => true,
            Some(cur) => {
                score > cur.score
                    || (score == cur.score
                        && (cleaned_tip_len < cur.cleaned_tip_len
                            || (cleaned_tip_len == cur.cleaned_tip_len
                                && entry.subkey < cur.entry.subkey)))
            }
        };
        if replace {
            winners.insert(
                base_exe,
                SelectedEntry {
                    entry,
                    resolved_exe_path,
                    score,
                    cleaned_tip_len,
                },
            );
        }
    }

    let mut items: Vec<TrayAppItem> = winners
        .into_iter()
        .filter_map(|(base_exe, selected)| {
            let procs = live_by_base.get(&base_exe)?;
            let mut all_pids: Vec<u32> = procs.iter().map(|p| p.pid).collect();
            all_pids.sort_unstable();
            all_pids.dedup();
            if all_pids.is_empty() {
                return None;
            }

            let (hwnd, pid) = if let Some(&(h, p)) = open_hwnd_by_base.get(&base_exe) {
                (Some(h), if p != 0 { p } else { all_pids[0] })
            } else if let Some(&(h, p)) = fallback_hwnds.get(&base_exe) {
                (
                    (h != 0).then_some(h),
                    if p != 0 { p } else { all_pids[0] },
                )
            } else {
                (None, all_pids[0])
            };

            let name = resolve_tray_display_name(
                &selected.resolved_exe_path,
                &selected.entry.initial_tooltip,
            );
            let icon_key = resolve_icon(
                &selected.resolved_exe_path,
                hwnd,
                &selected.entry.subkey,
                selected.entry.icon_snapshot.as_deref(),
            );

            let raw_tip = selected.entry.initial_tooltip.trim();
            let initial_tooltip = (!raw_tip.is_empty()).then(|| raw_tip.to_string());
            Some(TrayAppItem {
                id: base_exe,
                hwnd,
                pid,
                all_pids,
                name,
                exe_path: selected.resolved_exe_path,
                icon_key,
                icon_data: None,
                initial_tooltip,
                tray_icon_id: None,
            })
        })
        .collect();

    items.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    if items.len() > MAX_TRAY_APPS {
        items.truncate(MAX_TRAY_APPS);
    }
    items
}

fn reg_query_string_value(hkey: HKEY, name: &str) -> Option<String> {
    let wname = wide(name);
    let mut val_type = REG_VALUE_TYPE(0);
    let mut byte_len: u32 = 0;
    let err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut byte_len),
        )
    };
    if err != ERROR_SUCCESS || byte_len < 2 || byte_len > 32_768 {
        return None;
    }
    if val_type != REG_SZ && val_type != REG_EXPAND_SZ {
        return None;
    }
    let mut buf = vec![0u8; byte_len as usize];
    let err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        )
    };
    if err != ERROR_SUCCESS {
        return None;
    }
    let u16_count = (byte_len as usize) / 2;
    let mut wide_chars = Vec::with_capacity(u16_count);
    for chunk in buf[..u16_count * 2].chunks_exact(2) {
        let code = u16::from_le_bytes([chunk[0], chunk[1]]);
        if code == 0 {
            break;
        }
        wide_chars.push(code);
    }
    let s = String::from_utf16_lossy(&wide_chars);
    let trimmed = s.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn reg_query_dword_value(hkey: HKEY, name: &str) -> Option<u32> {
    let wname = wide(name);
    let mut val_type = REG_VALUE_TYPE(0);
    let mut raw = [0u8; 4];
    let mut byte_len: u32 = 4;
    let err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut val_type),
            Some(raw.as_mut_ptr()),
            Some(&mut byte_len),
        )
    };
    if err != ERROR_SUCCESS || val_type != REG_DWORD || byte_len < 4 {
        return None;
    }
    Some(u32::from_le_bytes(raw))
}

fn reg_query_binary_value(hkey: HKEY, name: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let wname = wide(name);
    let mut val_type = REG_VALUE_TYPE(0);
    let mut byte_len: u32 = 0;
    let err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut byte_len),
        )
    };
    if err != ERROR_SUCCESS || byte_len == 0 || (byte_len as usize) > max_bytes {
        return None;
    }
    if val_type != REG_BINARY {
        return None;
    }
    let mut buf = vec![0u8; byte_len as usize];
    let err = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        )
    };
    if err != ERROR_SUCCESS {
        return None;
    }
    buf.truncate(byte_len as usize);
    Some(buf)
}

const NOTIFY_ICON_META_CACHE_TTL: Duration = Duration::from_secs(30);

struct CachedNotifyIconMeta {
    subkey_count: u32,
    last_write_u64: u64,
    refreshed_at: Instant,
    entries: Vec<RawNotifyIconEntry>,
}

static NOTIFY_ICON_META_CACHE: OnceLock<Mutex<Option<CachedNotifyIconMeta>>> = OnceLock::new();

/// Lazily reads a single subkey's `IconSnapshot` (`REG_BINARY`) ONLY on `IconCache` miss
/// (instead of reading ~2MB of PNG blobs across 130+ registry subkeys on every 4.8s poll).
fn read_notify_icon_snapshot_by_subkey(subkey: &str) -> Option<Vec<u8>> {
    if subkey.trim().is_empty() {
        return None;
    }
    let full_path = format!("{NOTIFY_ICON_SETTINGS_SUBKEY}\\{subkey}");
    let full_wide = wide(&full_path);
    let mut sub_hkey = HKEY::default();
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(full_wide.as_ptr()),
            0,
            KEY_READ,
            &mut sub_hkey,
        )
    };
    if err != ERROR_SUCCESS {
        return None;
    }
    let _guard = RegKeyGuard(sub_hkey);
    reg_query_binary_value(sub_hkey, "IconSnapshot", MAX_NOTIFY_ICON_SNAPSHOT_READ_BYTES)
}

/// Reads Windows 11 tray icon metadata from `HKCU\Control Panel\NotifyIconSettings` using
/// strictly documented Win32 Registry APIs (zero DLL injection, zero `explorer.exe` memory access).
/// Uses `RegQueryInfoKeyW` (`subkey_count` + `ftLastWriteTime`) with a 30s metadata cache and
/// defers `IconSnapshot` binary reads to `IconCache` misses so steady-state polls do 1 syscall
/// and allocate zero PNG buffers.
fn read_notify_icon_settings_registry() -> Option<Vec<RawNotifyIconEntry>> {
    let root_wide = wide(NOTIFY_ICON_SETTINGS_SUBKEY);
    let mut root_hkey = HKEY::default();
    let open_err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(root_wide.as_ptr()),
            0,
            KEY_READ,
            &mut root_hkey,
        )
    };
    if open_err != ERROR_SUCCESS {
        return None;
    }
    let _root_guard = RegKeyGuard(root_hkey);

    let mut subkey_count: u32 = 0;
    let mut last_write = FILETIME::default();
    let info_ok = unsafe {
        RegQueryInfoKeyW(
            root_hkey,
            PWSTR::null(),
            None,
            None,
            Some(&mut subkey_count),
            None,
            None,
            None,
            None,
            None,
            None,
            Some(&mut last_write),
        ) == ERROR_SUCCESS
    };
    let last_write_u64 =
        ((last_write.dwHighDateTime as u64) << 32) | (last_write.dwLowDateTime as u64);

    let cache = NOTIFY_ICON_META_CACHE.get_or_init(|| Mutex::new(None));
    if info_ok {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cached) = *guard {
            if cached.subkey_count == subkey_count
                && cached.last_write_u64 == last_write_u64
                && cached.refreshed_at.elapsed() < NOTIFY_ICON_META_CACHE_TTL
            {
                return Some(cached.entries.clone());
            }
        }
    }

    let mut entries = Vec::with_capacity(subkey_count as usize);
    let mut index: u32 = 0;
    let mut name_buf = [0u16; 260];

    loop {
        let mut name_len = name_buf.len() as u32;
        let enum_err = unsafe {
            RegEnumKeyExW(
                root_hkey,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if enum_err != ERROR_SUCCESS {
            break;
        }
        index = index.saturating_add(1);

        let subkey = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let subkey_wide = wide(&subkey);
        let mut sub_hkey = HKEY::default();
        let sub_err = unsafe {
            RegOpenKeyExW(
                root_hkey,
                PCWSTR(subkey_wide.as_ptr()),
                0,
                KEY_READ,
                &mut sub_hkey,
            )
        };
        if sub_err != ERROR_SUCCESS {
            continue;
        }
        let _sub_guard = RegKeyGuard(sub_hkey);

        let Some(raw_exe) = reg_query_string_value(sub_hkey, "ExecutablePath") else {
            continue;
        };
        let executable_path = resolve_known_folder_path_live(&raw_exe);
        let initial_tooltip = reg_query_string_value(sub_hkey, "InitialTooltip").unwrap_or_default();
        let publisher = reg_query_string_value(sub_hkey, "Publisher").unwrap_or_default();
        let is_promoted = reg_query_dword_value(sub_hkey, "IsPromoted").map(|v| v != 0);

        entries.push(RawNotifyIconEntry {
            subkey,
            executable_path,
            initial_tooltip,
            publisher,
            is_promoted,
            // Loaded lazily ONLY on IconCache miss!
            icon_snapshot: None,
        });
    }

    if info_ok {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(CachedNotifyIconMeta {
            subkey_count,
            last_write_u64,
            refreshed_at: Instant::now(),
            entries: entries.clone(),
        });
    }

    Some(entries)
}

/// Independently verifies against Windows 11's `HKCU\Control Panel\NotifyIconSettings` registry
/// whether `exe_path` belongs to a real user-session tray application (and is not an excluded
/// OS/shell host). Used by the Elevated Helper (`AD-11`) to validate `InvokeTrayCallback` targets.
pub fn is_exe_registered_in_notify_icon_settings(exe_path: &str) -> bool {
    if is_excluded_notify_icon_process(exe_path) {
        return false;
    }
    let target_key = canonical_tray_exe_key(exe_path);
    if target_key.is_empty() {
        return false;
    }
    let Some(entries) = read_notify_icon_settings_registry() else {
        return false;
    };
    entries
        .iter()
        .any(|e| canonical_tray_exe_key(&e.executable_path) == target_key)
}

#[link(name = "kernel32")]
extern "system" {
    fn ProcessIdToSessionId(dw_process_id: u32, p_session_id: *mut u32) -> i32;
}

fn process_session_id(pid: u32) -> Option<u32> {
    let mut sid: u32 = 0;
    let ok = unsafe { ProcessIdToSessionId(pid, &mut sid) };
    (ok != 0).then_some(sid)
}

/// Enumerates live processes in the current interactive user session whose lowercase executable
/// basename appears in `candidate_bases` (fast Toolhelp32 scan; queries full image path at most
/// ONCE per unique executable basename to avoid 45x OpenProcess churn on multi-process apps).
fn enumerate_live_session_processes(
    own_pid: u32,
    candidate_bases: &HashSet<String>,
) -> Vec<LiveProcessEntry> {
    if candidate_bases.is_empty() {
        return Vec::new();
    }

    let my_session = process_session_id(own_pid);

    let snap = match unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) } {
        Ok(h) if !h.is_invalid() => h,
        _ => return Vec::new(),
    };
    let _snap_guard = SnapshotHandleGuard(snap);

    let mut pe = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(snap, &mut pe) }.is_err() {
        return Vec::new();
    }

    let mut result = Vec::new();
    let mut path_by_base: HashMap<String, String> = HashMap::new();
    loop {
        let pid = pe.th32ProcessID;
        if pid != 0 && pid != own_pid {
            let nul_pos = pe
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(pe.szExeFile.len());
            let exe_name = String::from_utf16_lossy(&pe.szExeFile[..nul_pos]);
            let base_low = exe_name.trim().to_ascii_lowercase();

            if candidate_bases.contains(&base_low) {
                let same_session = match (my_session, process_session_id(pid)) {
                    (Some(mine), Some(theirs)) => theirs == mine,
                    // SYSTEM / Session-0 services (e.g. OfficeClickToRun, NVDisplay.Container)
                    // fail ProcessIdToSessionId from a Medium-IL user process; exclude them so
                    // only real interactive-session user tray apps appear.
                    (Some(_), None) => false,
                    (None, _) => true,
                };

                if same_session {
                    let exe_path = if let Some(cached_path) = path_by_base.get(&base_low) {
                        cached_path.clone()
                    } else {
                        let resolved = process_exe_path(pid).unwrap_or_default();
                        if !resolved.is_empty() {
                            path_by_base.insert(base_low, resolved.clone());
                        }
                        resolved
                    };
                    result.push(LiveProcessEntry {
                        pid,
                        exe_path,
                        exe_name,
                    });
                }
            }
        }

        if unsafe { Process32NextW(snap, &mut pe) }.is_err() {
            break;
        }
    }

    result
}

/// Fast single-pass PID-filtered `EnumWindows` inspecting ONLY windows owned by matched live
/// tray processes (skips all other PIDs immediately after `GetWindowThreadProcessId`).
/// Returns `(best_hwnd_by_base, visible_main_window_bases)`.
fn enumerate_best_hwnds_for_tray_pids(
    pid_to_base: &HashMap<u32, String>,
    own_pid: u32,
) -> (HashMap<String, (isize, u32)>, HashSet<String>) {
    if pid_to_base.is_empty() {
        return (HashMap::new(), HashSet::new());
    }

    struct FastCtx<'a> {
        own_pid: u32,
        pid_to_base: &'a HashMap<u32, String>,
        best: HashMap<String, (i32, isize, u32)>,
        visible_main_bases: HashSet<String>,
    }

    extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let ctx = &mut *(lparam.0 as *mut FastCtx<'_>);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == ctx.own_pid {
                return BOOL(1);
            }
            let Some(base_exe) = ctx.pid_to_base.get(&pid) else {
                return BOOL(1);
            };

            let mut cls_buf = [0u16; 96];
            let cls_len = GetClassNameW(hwnd, &mut cls_buf);
            let class_name = if cls_len > 0 {
                String::from_utf16_lossy(&cls_buf[..cls_len as usize])
            } else {
                String::new()
            };
            if is_synthetic_tray_window_class(&class_name) {
                return BOOL(1);
            }

            let title_len = GetWindowTextLengthW(hwnd);
            let title = if title_len > 0 && title_len < 512 {
                let mut buf = vec![0u16; (title_len + 1) as usize];
                let got = GetWindowTextW(hwnd, &mut buf);
                if got > 0 {
                    String::from_utf16_lossy(&buf[..got as usize])
                } else {
                    String::new()
                }
            } else {
                String::new()
            };

            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let is_visible = IsWindowVisible(hwnd).as_bool();
            let is_tool_window = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
            let has_owner = !GetWindow(hwnd, GW_OWNER).unwrap_or_default().0.is_null();
            let has_class_icon =
                GetClassLongPtrW(hwnd, GCLP_HICON) != 0 || GetClassLongPtrW(hwnd, GCLP_HICONSM) != 0;
            let has_app_frame_style = (style & (WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0)) != 0;

            if is_visible && !is_tool_window && !has_owner && !title.trim().is_empty() {
                ctx.visible_main_bases.insert(base_exe.clone());
            }

            let cand = RawTrayWindowCandidate {
                hwnd: hwnd.0 as isize,
                pid,
                exe_path: String::new(),
                title,
                class_name,
                is_visible,
                is_tool_window,
                has_owner,
                has_class_icon,
                has_app_frame_style,
            };
            let mut score = score_tray_candidate(&cand);
            if is_visible && !is_tool_window && !has_owner {
                score += 20;
            }
            match ctx.best.get_mut(base_exe) {
                Some(entry) => {
                    if score > entry.0 {
                        *entry = (score, hwnd.0 as isize, pid);
                    }
                }
                None => {
                    ctx.best
                        .insert(base_exe.clone(), (score, hwnd.0 as isize, pid));
                }
            }
        }
        BOOL(1)
    }

    let mut ctx = FastCtx {
        own_pid,
        pid_to_base,
        best: HashMap::new(),
        visible_main_bases: HashSet::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize));
    }

    let best_hwnds = ctx
        .best
        .into_iter()
        .map(|(k, (_, h, p))| (k, (h, p)))
        .collect();
    (best_hwnds, ctx.visible_main_bases)
}

fn try_put_tray_snapshot_into_cache(
    exe_path: &str,
    subkey: &str,
    snapshot: Option<&[u8]>,
    cache: &mut IconCache,
    icon_sources: &mut Vec<(String, String)>,
    seen_sources: &mut HashSet<String>,
) -> Option<String> {
    let bytes = snapshot?;
    if bytes.len() > MAX_NOTIFY_ICON_SNAPSHOT_CACHE_BYTES || parse_png_dimensions(bytes).is_none() {
        return None;
    }
    let base = exe_basename_lower(exe_path);
    let key = tray_snapshot_icon_key(subkey, &base);
    let trimmed = exe_path.trim();
    if !trimmed.is_empty() && seen_sources.insert(key.clone()) {
        icon_sources.push((key.clone(), trimmed.to_string()));
    }
    if cache.get(&key).is_some() {
        return Some(key);
    }
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    cache.put(key.clone(), format!("data:image/png;base64,{encoded}"));
    Some(key)
}

fn try_put_tray_snapshot_into_cache_mutex(
    exe_path: &str,
    subkey: &str,
    snapshot: Option<&[u8]>,
    cache: &Mutex<IconCache>,
    icon_sources: &mut Vec<(String, String)>,
    seen_sources: &mut HashSet<String>,
) -> Option<String> {
    let bytes = snapshot?;
    if bytes.len() > MAX_NOTIFY_ICON_SNAPSHOT_CACHE_BYTES || parse_png_dimensions(bytes).is_none() {
        return None;
    }
    let base = exe_basename_lower(exe_path);
    let key = tray_snapshot_icon_key(subkey, &base);
    let trimmed = exe_path.trim();
    if !trimmed.is_empty() && seen_sources.insert(key.clone()) {
        icon_sources.push((key.clone(), trimmed.to_string()));
    }
    let hit = {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        guard.get(&key).is_some()
    };
    if hit {
        return Some(key);
    }
    // Base64 encode outside the shared IconCache mutex.
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    let uri = format!("data:image/png;base64,{encoded}");
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    guard.put(key.clone(), uri);
    Some(key)
}

fn resolve_notify_tray_icon_into_cache(
    exe_path: &str,
    hwnd_raw: Option<isize>,
    subkey: &str,
    snapshot: Option<&[u8]>,
    cache: &mut IconCache,
    icon_sources: &mut Vec<(String, String)>,
    seen_sources: &mut HashSet<String>,
) -> Option<String> {
    let trimmed = exe_path.trim();
    let base = exe_basename_lower(trimmed);
    let tray_key = tray_snapshot_icon_key(subkey, &base);
    if cache.get(&tray_key).is_some() {
        if !trimmed.is_empty() && seen_sources.insert(tray_key.clone()) {
            icon_sources.push((tray_key.clone(), trimmed.to_string()));
        }
        return Some(tray_key);
    }
    if !trimmed.is_empty() && base != "nvcontainer.exe" && !is_application_frame_host(trimmed) {
        let exe_key = icon_cache::path_icon_key(trimmed);
        if cache.get(&exe_key).is_some() {
            if seen_sources.insert(exe_key.clone()) {
                icon_sources.push((exe_key.clone(), trimmed.to_string()));
            }
            return Some(exe_key);
        }
    }

    // Cold cache miss: lazily load IconSnapshot from HKCU ONLY for this subkey.
    let owned_snap = if snapshot.is_none() {
        read_notify_icon_snapshot_by_subkey(subkey)
    } else {
        None
    };
    let effective_snap = snapshot.or(owned_snap.as_deref());
    let snap_dims = effective_snap.and_then(parse_png_dimensions);
    if should_prefer_icon_snapshot(exe_path, snap_dims) {
        try_put_tray_snapshot_into_cache(
            exe_path,
            subkey,
            effective_snap,
            cache,
            icon_sources,
            seen_sources,
        )
        .or_else(|| {
            resolve_tray_icon_into_cache(exe_path, hwnd_raw, cache, icon_sources, seen_sources)
        })
    } else {
        resolve_tray_icon_into_cache(exe_path, hwnd_raw, cache, icon_sources, seen_sources)
            .or_else(|| {
                try_put_tray_snapshot_into_cache(
                    exe_path,
                    subkey,
                    effective_snap,
                    cache,
                    icon_sources,
                    seen_sources,
                )
            })
    }
}

fn resolve_notify_tray_icon_into_cache_mutex(
    exe_path: &str,
    hwnd_raw: Option<isize>,
    subkey: &str,
    snapshot: Option<&[u8]>,
    cache: &Mutex<IconCache>,
    icon_sources: &mut Vec<(String, String)>,
    seen_sources: &mut HashSet<String>,
) -> Option<String> {
    let trimmed = exe_path.trim();
    let base = exe_basename_lower(trimmed);
    let tray_key = tray_snapshot_icon_key(subkey, &base);
    let exe_key = (!trimmed.is_empty()
        && base != "nvcontainer.exe"
        && !is_application_frame_host(trimmed))
    .then(|| icon_cache::path_icon_key(trimmed));

    // Fast-path cache check: 100% hit on steady-state polls -> ZERO registry I/O, ZERO GDI!
    let cached_hit = {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if guard.get(&tray_key).is_some() {
            Some(tray_key)
        } else if let Some(ref ek) = exe_key {
            if guard.get(ek).is_some() {
                Some(ek.clone())
            } else {
                None
            }
        } else {
            None
        }
    };
    if let Some(hit_key) = cached_hit {
        if !trimmed.is_empty() && seen_sources.insert(hit_key.clone()) {
            icon_sources.push((hit_key.clone(), trimmed.to_string()));
        }
        return Some(hit_key);
    }

    // Cold cache miss: lazily load IconSnapshot outside the IconCache mutex.
    let owned_snap = if snapshot.is_none() {
        read_notify_icon_snapshot_by_subkey(subkey)
    } else {
        None
    };
    let effective_snap = snapshot.or(owned_snap.as_deref());
    let snap_dims = effective_snap.and_then(parse_png_dimensions);
    if should_prefer_icon_snapshot(exe_path, snap_dims) {
        try_put_tray_snapshot_into_cache_mutex(
            exe_path,
            subkey,
            effective_snap,
            cache,
            icon_sources,
            seen_sources,
        )
        .or_else(|| {
            resolve_tray_icon_into_cache_mutex(
                exe_path,
                hwnd_raw,
                cache,
                icon_sources,
                seen_sources,
            )
        })
    } else {
        resolve_tray_icon_into_cache_mutex(exe_path, hwnd_raw, cache, icon_sources, seen_sources)
            .or_else(|| {
                try_put_tray_snapshot_into_cache_mutex(
                    exe_path,
                    subkey,
                    effective_snap,
                    cache,
                    icon_sources,
                    seen_sources,
                )
            })
    }
}

fn collect_live_notify_tray_inputs(
    own_pid: u32,
    open_taskbar_groups: &[AppWindowGroup],
) -> Option<(
    Vec<RawNotifyIconEntry>,
    Vec<LiveProcessEntry>,
    HashMap<String, (isize, u32)>,
    HashSet<String>,
)> {
    let entries = read_notify_icon_settings_registry()?;
    let candidate_bases: HashSet<String> = entries
        .iter()
        .filter(|e| !is_os_privacy_tooltip(&e.initial_tooltip))
        .map(|e| exe_basename_lower(&e.executable_path))
        .filter(|b| !b.is_empty() && b.ends_with(".exe"))
        .collect();

    let live_processes = enumerate_live_session_processes(own_pid, &candidate_bases);
    let mut open_bases_with_hwnd = HashSet::new();
    for g in open_taskbar_groups {
        let g_base = exe_basename_lower(&g.exe_path);
        if !g_base.is_empty() && g.windows.iter().any(|w| w.hwnd != 0) {
            open_bases_with_hwnd.insert(g_base);
        }
        for w in &g.windows {
            if w.hwnd != 0 {
                let w_base = exe_basename_lower(&w.exe_path);
                if !w_base.is_empty() {
                    open_bases_with_hwnd.insert(w_base);
                }
            }
        }
    }

    let mut pid_to_base = HashMap::with_capacity(live_processes.len());
    for p in &live_processes {
        let base = if !p.exe_name.trim().is_empty() {
            exe_basename_lower(&p.exe_name)
        } else {
            exe_basename_lower(&p.exe_path)
        };
        if !base.is_empty() && !open_bases_with_hwnd.contains(&base) {
            pid_to_base.insert(p.pid, base);
        }
    }
    let (fallback_hwnds, visible_main_bases) =
        enumerate_best_hwnds_for_tray_pids(&pid_to_base, own_pid);
    Some((entries, live_processes, fallback_hwnds, visible_main_bases))
}

/// Enumerates real Windows 11 tray apps via `HKCU\Control Panel\NotifyIconSettings` intersected
/// with live current-session processes (Option A), falling back to legacy hidden-window scan only
/// if the registry key is unavailable.
pub fn list_tray_background_apps_cached(
    cache: &Mutex<IconCache>,
    open_taskbar_groups: &[AppWindowGroup],
) -> Vec<TrayAppItem> {
    let (items, _) = list_tray_background_apps_filtered_with_open_mutex(cache, open_taskbar_groups, &[]);
    items
}

fn resolve_tray_icon_into_cache_mutex(
    exe_path: &str,
    hwnd_raw: Option<isize>,
    cache: &Mutex<IconCache>,
    icon_sources: &mut Vec<(String, String)>,
    seen_sources: &mut HashSet<String>,
) -> Option<String> {
    let trimmed = exe_path.trim();
    let hwnd = hwnd_raw
        .filter(|&h| h != 0)
        .map(|h| HWND(h as *mut _))
        .unwrap_or_default();

    if !trimmed.is_empty() && !is_application_frame_host(trimmed) {
        let key = icon_cache::path_icon_key(trimmed);
        if seen_sources.insert(key.clone()) {
            icon_sources.push((key.clone(), trimmed.to_string()));
        }
        let (hit, neg) = {
            let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
            if guard.get(&key).is_some() {
                (true, false)
            } else {
                (false, guard.is_negative_cached(&key))
            }
        };
        if hit {
            return Some(key);
        }
        if !neg {
            // Run SHGetFileInfoW / SendMessageTimeoutW outside the shared IconCache mutex
            let extracted =
                extract_exe_icon_data_uri(trimmed).or_else(|| extract_hwnd_icon_data_uri(hwnd));
            let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(uri) = extracted {
                guard.put(key.clone(), uri);
                return Some(key);
            }
            guard.mark_negative_miss(key);
        }
    }

    if let Some(raw) = hwnd_raw.filter(|&h| h != 0) {
        let key = icon_cache::hwnd_key(raw, 0);
        let (hit, neg) = {
            let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
            if guard.get(&key).is_some() {
                (true, false)
            } else {
                (false, guard.is_negative_cached(&key))
            }
        };
        if hit {
            return Some(key);
        }
        if neg {
            return None;
        }
        let extracted = extract_hwnd_icon_data_uri(HWND(raw as *mut _));
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        match extracted {
            Some(uri) => {
                guard.put(key.clone(), uri);
                return Some(key);
            }
            None => {
                guard.mark_negative_miss(key);
                return None;
            }
        }
    }

    None
}

fn merge_live_tray_spy_items_into_cache(
    live_icons: Vec<crate::tray_spy::LiveTrayIcon>,
    fallback_items: Vec<TrayAppInfo>,
    own_pid: u32,
    cache: &Mutex<IconCache>,
    icon_sources: &mut Vec<(String, String)>,
    seen_sources: &mut HashSet<String>,
) -> Vec<TrayAppInfo> {
    if live_icons.is_empty() {
        return fallback_items;
    }

    let mut fallback_by_exe: HashMap<String, &TrayAppInfo> = HashMap::new();
    let mut fallback_by_pid: HashMap<u32, &TrayAppInfo> = HashMap::new();
    for item in &fallback_items {
        let key = canonical_tray_exe_key(&item.exe_path);
        if !key.is_empty() {
            fallback_by_exe.entry(key).or_insert(item);
        }
        if item.pid != 0 {
            fallback_by_pid.entry(item.pid).or_insert(item);
        }
    }

    let mut merged: Vec<TrayAppInfo> = Vec::with_capacity(live_icons.len() + fallback_items.len());
    let mut covered_exes: HashSet<String> = HashSet::new();
    let mut covered_pids: HashSet<u32> = HashSet::new();

    for live in live_icons {
        if own_pid != 0 && live.owner_pid == own_pid {
            continue;
        }
        let exe_base = exe_basename_lower(&live.exe_path);
        if exe_base == "explorer.exe"
            || exe_base == "sihost.exe"
            || exe_base == "shellexperiencehost.exe"
            || exe_base == "prismbar.exe"
            || exe_base == "testbar.exe"
        {
            continue;
        }
        let exe_key = canonical_tray_exe_key(&live.exe_path);
        let fb = (!exe_key.is_empty())
            .then(|| fallback_by_exe.get(&exe_key).copied())
            .flatten()
            .or_else(|| (live.owner_pid != 0).then(|| fallback_by_pid.get(&live.owner_pid).copied()).flatten());

        let tip_first = live
            .tooltip
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("");
        let friendly = friendly_exe_name(&live.exe_path);
        let name = if !tip_first.is_empty() {
            tip_first.to_string()
        } else if !friendly.trim().is_empty() {
            friendly
        } else if let Some(f) = fb {
            f.name.clone()
        } else {
            "Фоновое приложение".to_string()
        };

        // Prefer crisp high-res (64px) exe/NotifyIconSettings app icon when the app only sent a
        // tiny low-res 16px/24px system-tray HICON; use live HICON directly when crisp (>= 32px)
        // or when no high-res app icon is available.
        let live_icon_is_crisp = live.icon_native_px >= 32 && live.icon_data_url.is_some();
        let icon_key = if live_icon_is_crisp {
            let data_url = live.icon_data_url.as_ref().unwrap();
            let key = format!("tray:live:{}:{}", live.stable_id, live.icon_handle as usize);
            if let Ok(mut guard) = cache.lock() {
                guard.put(key.clone(), data_url.clone());
            }
            Some(key)
        } else {
            resolve_tray_icon_into_cache_mutex(
                &live.exe_path,
                Some(live.window_handle),
                cache,
                icon_sources,
                seen_sources,
            )
            .or_else(|| fb.and_then(|f| f.icon_key.clone()))
            .or_else(|| {
                live.icon_data_url.as_ref().map(|data_url| {
                    let key = format!("tray:live:{}:{}", live.stable_id, live.icon_handle as usize);
                    if let Ok(mut guard) = cache.lock() {
                        guard.put(key.clone(), data_url.clone());
                    }
                    key
                })
            })
        };

        if !exe_key.is_empty() {
            covered_exes.insert(exe_key);
        }
        if live.owner_pid != 0 {
            covered_pids.insert(live.owner_pid);
        }

        let all_pids = fb
            .map(|f| f.all_pids.clone())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                if live.owner_pid != 0 {
                    vec![live.owner_pid]
                } else {
                    Vec::new()
                }
            });

        merged.push(TrayAppInfo {
            id: format!("live:{}", live.stable_id),
            hwnd: fb.and_then(|f| f.hwnd).or(Some(live.window_handle)),
            pid: live.owner_pid,
            all_pids,
            name,
            exe_path: if !live.exe_path.is_empty() {
                live.exe_path
            } else {
                fb.map(|f| f.exe_path.clone()).unwrap_or_default()
            },
            icon_key,
            icon_data: None,
            initial_tooltip: (!live.tooltip.is_empty()).then_some(live.tooltip),
            tray_icon_id: Some(live.stable_id),
        });
    }

    for item in fallback_items {
        let exe_key = canonical_tray_exe_key(&item.exe_path);
        let covered_by_exe = !exe_key.is_empty() && covered_exes.contains(&exe_key);
        let covered_by_pid = item.pid != 0 && covered_pids.contains(&item.pid);
        if covered_by_exe || covered_by_pid {
            continue;
        }
        merged.push(item);
    }

    merged.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    if merged.len() > MAX_TRAY_APPS {
        merged.truncate(MAX_TRAY_APPS);
    }
    merged
}

/// Enumerates real Windows 11 tray apps (`TraySpy` live `WM_COPYDATA` icons merged with
/// `NotifyIconSettings` × live current-session processes) with user ignore-list filtering.
pub fn list_tray_background_apps_filtered_with_open_mutex(
    cache: &Mutex<IconCache>,
    open_taskbar_groups: &[AppWindowGroup],
    hidden_keys: &[String],
) -> (Vec<TrayAppInfo>, Vec<(String, String)>) {
    let own_pid = unsafe { GetCurrentProcessId() };
    let mut icon_sources = Vec::new();
    let mut seen_sources = HashSet::new();
    let live_spy_icons = crate::tray_spy::snapshot_live_tray_icons();

    if let Some((entries, live_processes, fallback_hwnds, visible_main_bases)) =
        collect_live_notify_tray_inputs(own_pid, open_taskbar_groups)
    {
        let items = build_tray_apps_from_notify_settings(
            entries,
            &live_processes,
            open_taskbar_groups,
            &fallback_hwnds,
            &visible_main_bases,
            own_pid,
            |exe, hwnd, subkey, snap| {
                resolve_notify_tray_icon_into_cache_mutex(
                    exe,
                    hwnd,
                    subkey,
                    snap,
                    cache,
                    &mut icon_sources,
                    &mut seen_sources,
                )
            },
        );
        let merged = merge_live_tray_spy_items_into_cache(
            live_spy_icons,
            items,
            own_pid,
            cache,
            &mut icon_sources,
            &mut seen_sources,
        );
        let filtered = filter_hidden_tray_apps(merged, hidden_keys);
        return (filtered, icon_sources);
    }

    // Legacy fallback if HKCU\Control Panel\NotifyIconSettings cannot be opened
    let candidates = enumerate_tray_window_candidates(own_pid);
    let mut extra_open_groups: Vec<AppWindowGroup> = Vec::new();
    let effective_open: &[AppWindowGroup] = if open_taskbar_groups.is_empty() {
        let mut seen_open = HashSet::new();
        for c in &candidates {
            if c.is_visible && !c.is_tool_window && !c.has_owner && !c.title.trim().is_empty() {
                let norm = canonical_tray_exe_key(&c.exe_path);
                if !norm.is_empty() && seen_open.insert(norm.clone()) {
                    extra_open_groups.push(AppWindowGroup {
                        key: norm,
                        name: friendly_exe_name(&c.exe_path),
                        exe_path: c.exe_path.clone(),
                        aumid: None,
                        icon_key: None,
                        icon_data: None,
                        is_active: false,
                        windows: Vec::new(),
                    });
                }
            }
        }
        &extra_open_groups
    } else {
        open_taskbar_groups
    };

    let items = build_tray_background_apps(candidates, effective_open, own_pid, |exe, hwnd| {
        resolve_tray_icon_into_cache_mutex(exe, hwnd, cache, &mut icon_sources, &mut seen_sources)
    });
    let merged = merge_live_tray_spy_items_into_cache(
        live_spy_icons,
        items,
        own_pid,
        cache,
        &mut icon_sources,
        &mut seen_sources,
    );
    let filtered = filter_hidden_tray_apps(merged, hidden_keys);
    (filtered, icon_sources)
}

#[cfg(test)]
mod tray_spy_merge_tests {
    use super::*;
    use crate::tray_spy::LiveTrayIcon;

    #[test]
    fn merges_live_tray_spy_icons_with_fallback_dedup_and_self_exclusion() {
        let cache = Mutex::new(IconCache::new(64));
        let mut sources = Vec::new();
        let mut seen = HashSet::new();

        let live = vec![
            LiveTrayIcon {
                stable_id: "hwnd:1001:1".to_string(),
                window_handle: 1001,
                uid: 1,
                guid: None,
                callback_message: 0x0401,
                version: 4,
                tooltip: "Discord".to_string(),
                icon_handle: 77,
                icon_native_px: 32,
                icon_data_url: Some("data:image/png;base64,AAAA".to_string()),
                is_visible: true,
                owner_pid: 4001,
                exe_path: r"C:\Apps\Discord\Discord.exe".to_string(),
            },
            LiveTrayIcon {
                stable_id: "hwnd:1002:1".to_string(),
                window_handle: 1002,
                uid: 1,
                guid: None,
                callback_message: 0x0401,
                version: 4,
                tooltip: "Explorer".to_string(),
                icon_handle: 88,
                icon_native_px: 16,
                icon_data_url: None,
                is_visible: true,
                owner_pid: 4002,
                exe_path: r"C:\Windows\explorer.exe".to_string(),
            },
            LiveTrayIcon {
                stable_id: "hwnd:1003:1".to_string(),
                window_handle: 1003,
                uid: 1,
                guid: None,
                callback_message: 0x0401,
                version: 4,
                tooltip: "PrismBar".to_string(),
                icon_handle: 99,
                icon_native_px: 16,
                icon_data_url: None,
                is_visible: true,
                owner_pid: 9999,
                exe_path: r"C:\Apps\PrismBar\prismbar.exe".to_string(),
            },
        ];

        let fallback = vec![
            TrayAppInfo {
                id: "notify:discord".to_string(),
                hwnd: Some(5555),
                pid: 4001,
                all_pids: vec![4001, 4005],
                name: "Discord".to_string(),
                exe_path: r"C:\Apps\Discord\Discord.exe".to_string(),
                icon_key: None,
                icon_data: None,
                initial_tooltip: Some("Discord".to_string()),
                tray_icon_id: None,
            },
            TrayAppInfo {
                id: "notify:vpn".to_string(),
                hwnd: Some(6666),
                pid: 5001,
                all_pids: vec![5001],
                name: "Happ".to_string(),
                exe_path: r"C:\Apps\Happ\happ.exe".to_string(),
                icon_key: None,
                icon_data: None,
                initial_tooltip: Some("Happ".to_string()),
                tray_icon_id: None,
            },
        ];

        let merged = merge_live_tray_spy_items_into_cache(
            live,
            fallback,
            9999,
            &cache,
            &mut sources,
            &mut seen,
        );
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].name, "Discord");
        assert_eq!(merged[0].tray_icon_id.as_deref(), Some("hwnd:1001:1"));
        assert_eq!(merged[0].all_pids, vec![4001, 4005]);
        assert!(merged[0]
            .icon_key
            .as_deref()
            .is_some_and(|k| k.starts_with("tray:live:")));
        assert_eq!(merged[1].name, "Happ");
        assert_eq!(merged[1].tray_icon_id, None);
    }
}

/// Enumerates real Windows 11 tray apps with user ignore-list filtering and returns BOTH the
/// filtered `TrayAppInfo` list AND `(icon_key, exe_path)` icon source pairs so callers can
/// register them in `AppState.icon_sources` (surviving 256-LRU eviction).
pub fn list_tray_background_apps_filtered_with_open(
    cache: &mut IconCache,
    open_taskbar_groups: &[AppWindowGroup],
    hidden_keys: &[String],
) -> (Vec<TrayAppInfo>, Vec<(String, String)>) {
    let own_pid = unsafe { GetCurrentProcessId() };
    let mut icon_sources = Vec::new();
    let mut seen_sources = HashSet::new();

    if let Some((entries, live_processes, fallback_hwnds, visible_main_bases)) =
        collect_live_notify_tray_inputs(own_pid, open_taskbar_groups)
    {
        let items = build_tray_apps_from_notify_settings(
            entries,
            &live_processes,
            open_taskbar_groups,
            &fallback_hwnds,
            &visible_main_bases,
            own_pid,
            |exe, hwnd, subkey, snap| {
                resolve_notify_tray_icon_into_cache(
                    exe,
                    hwnd,
                    subkey,
                    snap,
                    cache,
                    &mut icon_sources,
                    &mut seen_sources,
                )
            },
        );
        let filtered = filter_hidden_tray_apps(items, hidden_keys);
        return (filtered, icon_sources);
    }

    // Legacy fallback if HKCU\Control Panel\NotifyIconSettings cannot be opened
    let candidates = enumerate_tray_window_candidates(own_pid);
    let mut extra_open_groups: Vec<AppWindowGroup> = Vec::new();
    let effective_open: &[AppWindowGroup] = if open_taskbar_groups.is_empty() {
        let mut seen_open = HashSet::new();
        for c in &candidates {
            if c.is_visible && !c.is_tool_window && !c.has_owner && !c.title.trim().is_empty() {
                let norm = canonical_tray_exe_key(&c.exe_path);
                if !norm.is_empty() && seen_open.insert(norm.clone()) {
                    extra_open_groups.push(AppWindowGroup {
                        key: norm,
                        name: friendly_exe_name(&c.exe_path),
                        exe_path: c.exe_path.clone(),
                        aumid: None,
                        icon_key: None,
                        icon_data: None,
                        is_active: false,
                        windows: Vec::new(),
                    });
                }
            }
        }
        &extra_open_groups
    } else {
        open_taskbar_groups
    };

    let items = build_tray_background_apps(candidates, effective_open, own_pid, |exe, hwnd| {
        resolve_tray_icon_into_cache(exe, hwnd, cache, &mut icon_sources, &mut seen_sources)
    });
    let filtered = filter_hidden_tray_apps(items, hidden_keys);
    (filtered, icon_sources)
}

/// Enumerates tray background apps (excluding user `hidden_keys`), populating `cache` and
/// returning `(apps, icon_sources)`.
pub fn list_tray_background_apps_filtered(
    cache: &mut IconCache,
    hidden_keys: &[String],
) -> (Vec<TrayAppInfo>, Vec<(String, String)>) {
    list_tray_background_apps_filtered_with_open(cache, &[], hidden_keys)
}

/// Pure decision helper determining whether a candidate hidden HWND represents a real restorable
/// UI window (vs a 0x0 invisible tool/message helper where single-instance relaunch is better).
pub fn should_activate_hidden_hwnd(
    is_valid_window: bool,
    exe_matches: bool,
    is_iconic: bool,
    is_tool_window: bool,
    has_app_frame_style: bool,
    rect_width: i32,
    rect_height: i32,
) -> bool {
    if !is_valid_window || !exe_matches {
        return false;
    }
    is_iconic || !is_tool_window || has_app_frame_style || (rect_width > 40 && rect_height > 40)
}

/// Activates a background tray app by restoring & focusing its existing window when valid
/// (avoiding duplicate app spawns), falling back to a smart shell/UI launch when no restorable
/// window exists (e.g. `windowsdefender:` for SecurityHealthSystray, NVIDIA App/Control Panel
/// for `nvcontainer.exe`, or single-instance relaunch for standard apps).
pub fn activate_tray_app(hwnd_opt: Option<isize>, exe_path: &str) -> Result<(), String> {
    if let Some(raw) = hwnd_opt.filter(|&h| h != 0) {
        unsafe {
            let hwnd = HWND(raw as *mut _);
            let is_valid = IsWindow(hwnd).as_bool();
            if is_valid {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                let exe_matches = if exe_path.trim().is_empty() {
                    true
                } else {
                    process_exe_path(pid)
                        .map(|actual| {
                            canonical_tray_exe_key(&actual) == canonical_tray_exe_key(exe_path)
                        })
                        .unwrap_or(false)
                };
                let is_iconic = IsIconic(hwnd).as_bool();
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
                let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
                let has_frame = (style & (WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0)) != 0;
                let mut rc = RECT::default();
                let (w, h) = if GetWindowRect(hwnd, &mut rc).is_ok() {
                    (rc.right - rc.left, rc.bottom - rc.top)
                } else {
                    (0, 0)
                };

                if should_activate_hidden_hwnd(is_valid, exe_matches, is_iconic, is_tool, has_frame, w, h) {
                    focus_or_toggle_window(raw, false);
                    return Ok(());
                }
            }
        }
    }

    let base = exe_basename_lower(exe_path);
    if base == "securityhealthsystray.exe" {
        return launch_target_with_args("windowsdefender:", None, false);
    }
    if base == "nvcontainer.exe" {
        const NV_APP_PATH: &str = r"C:\Program Files\NVIDIA Corporation\NVIDIA app\CEF\NVIDIA app.exe";
        if std::path::Path::new(NV_APP_PATH).exists() {
            return launch_target_with_args(NV_APP_PATH, None, false);
        }
        if launch_target_with_args("nvcplui.exe", None, false).is_ok() {
            return Ok(());
        }
    }

    launch_target_with_args(exe_path, None, false)
}

pub fn end_tray_app_task(pids: &[u32]) -> Result<(), String> {
    terminate_process_pids(pids)
}

// ======================= NETWORK, SHELL UTILITIES & POWER =======================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawNetworkAdapter {
    pub is_up: bool,
    pub is_hardware: bool,
    pub is_filter: bool,
    pub if_type: u32,
    pub transmit_link_speed: u64,
}

/// Formats a Windows `MIB_IF_ROW2.TransmitLinkSpeed` value safely, guarding `u64::MAX`
/// (`NDIS_LINK_SPEED_UNKNOWN`) and implausibly huge values so UI never prints `18446744074 Гбит/с`.
pub fn format_link_speed(bps: u64) -> String {
    if bps == 0 || bps == u64::MAX || bps > MAX_PLAUSIBLE_LINK_SPEED_BPS {
        return "Подключено".to_string();
    }
    let mbps = bps / 1_000_000;
    if mbps >= 1000 {
        format!("{} Гбит/с", (mbps as f64 / 1000.0).round() as u64)
    } else if mbps > 0 {
        format!("{mbps} Мбит/с")
    } else {
        "Подключено".to_string()
    }
}

fn known_finite_speed(bps: u64) -> u64 {
    if bps == u64::MAX || bps > MAX_PLAUSIBLE_LINK_SPEED_BPS {
        0
    } else {
        bps
    }
}

/// Pure network selector preferring active hardware Ethernet/Wi-Fi adapters, and falling back
/// cleanly to active non-loopback virtual/VPN/USB-tether/WWAN interfaces when no hardware NIC
/// is reported up.
pub fn select_best_network_info(adapters: &[RawNetworkAdapter]) -> NetworkInfo {
    const IF_TYPE_ETHERNET: u32 = 6;
    const IF_TYPE_PPP: u32 = 23;
    const IF_TYPE_LOOPBACK: u32 = 24;
    const IF_TYPE_PROP_VIRTUAL: u32 = 53;
    const IF_TYPE_WIFI: u32 = 71;
    const IF_TYPE_TUNNEL: u32 = 131;
    const IF_TYPE_WWANPP: u32 = 243;
    const IF_TYPE_WWANPP2: u32 = 244;

    // Pass 1: Hardware Ethernet / Wi-Fi NICs (prefer highest finite known link speed)
    let mut best_hw: Option<&RawNetworkAdapter> = None;
    for a in adapters {
        if !a.is_up || !a.is_hardware || a.is_filter {
            continue;
        }
        if a.if_type == IF_TYPE_ETHERNET || a.if_type == IF_TYPE_WIFI {
            let take = match best_hw {
                None => true,
                Some(b) => known_finite_speed(a.transmit_link_speed) > known_finite_speed(b.transmit_link_speed),
            };
            if take {
                best_hw = Some(a);
            }
        }
    }

    if let Some(row) = best_hw {
        let kind = if row.if_type == IF_TYPE_WIFI {
            "Wi-Fi"
        } else {
            "Ethernet"
        }
        .to_string();
        return NetworkInfo {
            connected: true,
            kind,
            speed_label: format_link_speed(row.transmit_link_speed),
        };
    }

    // Pass 2: Active non-loopback virtual/VPN/tether/cellular fallback
    let mut best_fallback: Option<&RawNetworkAdapter> = None;
    for a in adapters {
        if !a.is_up || a.is_filter || a.if_type == IF_TYPE_LOOPBACK {
            continue;
        }
        let supported = matches!(
            a.if_type,
            IF_TYPE_ETHERNET
                | IF_TYPE_WIFI
                | IF_TYPE_PPP
                | IF_TYPE_PROP_VIRTUAL
                | IF_TYPE_TUNNEL
                | IF_TYPE_WWANPP
                | IF_TYPE_WWANPP2
        );
        if !supported {
            continue;
        }
        let take = match best_fallback {
            None => true,
            Some(b) => {
                let a_is_nic = a.if_type == IF_TYPE_ETHERNET || a.if_type == IF_TYPE_WIFI;
                let b_is_nic = b.if_type == IF_TYPE_ETHERNET || b.if_type == IF_TYPE_WIFI;
                (a_is_nic && !b_is_nic)
                    || (a_is_nic == b_is_nic
                        && known_finite_speed(a.transmit_link_speed)
                            > known_finite_speed(b.transmit_link_speed))
            }
        };
        if take {
            best_fallback = Some(a);
        }
    }

    if let Some(row) = best_fallback {
        let kind = match row.if_type {
            IF_TYPE_WIFI => "Wi-Fi",
            IF_TYPE_ETHERNET => "Ethernet",
            IF_TYPE_TUNNEL | IF_TYPE_PROP_VIRTUAL | IF_TYPE_PPP => "VPN",
            IF_TYPE_WWANPP | IF_TYPE_WWANPP2 => "Сотовая сеть",
            _ => "Сеть",
        }
        .to_string();
        return NetworkInfo {
            connected: true,
            kind,
            speed_label: format_link_speed(row.transmit_link_speed),
        };
    }

    NetworkInfo {
        connected: false,
        kind: "Нет сети".to_string(),
        speed_label: "Офлайн".to_string(),
    }
}

struct MibTableGuard(*mut MIB_IF_TABLE2);

impl Drop for MibTableGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                FreeMibTable(self.0 as *const _);
            }
        }
    }
}

pub fn get_network_info() -> NetworkInfo {
    unsafe {
        let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table_ptr).is_err() || table_ptr.is_null() {
            return NetworkInfo {
                connected: true,
                kind: "Сеть".to_string(),
                speed_label: "Подключено".to_string(),
            };
        }
        let _guard = MibTableGuard(table_ptr);
        let table = &*table_ptr;
        let rows: &[MIB_IF_ROW2] =
            std::slice::from_raw_parts(table.Table.as_ptr(), table.NumEntries as usize);

        let adapters: Vec<RawNetworkAdapter> = rows
            .iter()
            .map(|row| {
                let bits = row.InterfaceAndOperStatusFlags._bitfield;
                RawNetworkAdapter {
                    is_up: row.OperStatus == IfOperStatusUp,
                    is_hardware: (bits & 0x01) != 0,
                    is_filter: (bits & 0x02) != 0,
                    if_type: row.Type,
                    transmit_link_speed: row.TransmitLinkSpeed,
                }
            })
            .collect();

        select_best_network_info(&adapters)
    }
}

/// Empties the Windows Recycle Bin cleanly via `SHEmptyRecycleBinW`.
/// Returns `Ok(())` idempotently when the Recycle Bin is already empty.
pub fn empty_recycle_bin() -> Result<(), String> {
    unsafe {
        let mut info = SHQUERYRBINFO {
            cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        if SHQueryRecycleBinW(PCWSTR::null(), &mut info).is_ok() && info.i64NumItems == 0 {
            return Ok(());
        }
        let flags = SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND;
        match SHEmptyRecycleBinW(HWND::default(), PCWSTR::null(), flags) {
            Ok(()) => Ok(()),
            Err(err)
                if err.code() == S_OK
                    || err.code() == S_FALSE
                    || err.code() == E_UNEXPECTED =>
            {
                Ok(())
            }
            Err(err) => Err(format!("Не удалось очистить корзину: {err}")),
        }
    }
}

/// Opens the native Windows 11 Screen Snip overlay (`ms-screenclip:`) via `ShellExecuteW`.
pub fn open_screen_snip() -> Result<(), String> {
    unsafe {
        let verb = wide("open");
        let target = wide("ms-screenclip:");
        let res = ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOW,
        );
        let code = res.0 as isize;
        if code <= 32 {
            return Err(format!("Не удалось открыть Ножницы (код {code})"));
        }
        Ok(())
    }
}

pub fn system_power_action(action: &str) -> Result<(), String> {
    match action {
        "lock" => unsafe {
            LockWorkStation().map_err(|e| e.to_string())?;
            Ok(())
        },
        "sleep" => unsafe {
            let ok = SetSuspendState(false, false, false);
            if ok.as_bool() {
                Ok(())
            } else {
                Err("Не удалось перевести ПК в сон".to_string())
            }
        },
        "reboot" => std::process::Command::new("shutdown.exe")
            .args(["/r", "/t", "0"])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string()),
        "shutdown" => std::process::Command::new("shutdown.exe")
            .args(["/s", "/t", "0"])
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string()),
        _ => Err(format!("Неизвестное действие питания: {action}")),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinXActionSpec {
    Launch {
        target: &'static str,
        args: Option<&'static str>,
        as_admin: bool,
    },
    Terminal {
        as_admin: bool,
    },
    ShowDesktop,
    Power(&'static str),
}

/// Pure resolver mapping a PrismBar Win+X Start right-click action ID to its concrete Windows target.
pub fn resolve_winx_action(action: &str) -> Option<WinXActionSpec> {
    match action.trim() {
        "apps" => Some(WinXActionSpec::Launch {
            target: "ms-settings:appsfeatures",
            args: None,
            as_admin: false,
        }),
        "system" => Some(WinXActionSpec::Launch {
            target: "ms-settings:about",
            args: None,
            as_admin: false,
        }),
        "device_manager" => Some(WinXActionSpec::Launch {
            target: r"C:\Windows\System32\devmgmt.msc",
            args: None,
            as_admin: false,
        }),
        "disk_management" => Some(WinXActionSpec::Launch {
            target: r"C:\Windows\System32\diskmgmt.msc",
            args: None,
            as_admin: false,
        }),
        "computer_management" => Some(WinXActionSpec::Launch {
            target: r"C:\Windows\System32\compmgmt.msc",
            args: None,
            as_admin: false,
        }),
        "event_viewer" => Some(WinXActionSpec::Launch {
            target: r"C:\Windows\System32\eventvwr.msc",
            args: None,
            as_admin: false,
        }),
        "network_connections" => Some(WinXActionSpec::Launch {
            target: r"C:\Windows\System32\ncpa.cpl",
            args: None,
            as_admin: false,
        }),
        "terminal" => Some(WinXActionSpec::Terminal { as_admin: false }),
        "terminal_admin" => Some(WinXActionSpec::Terminal { as_admin: true }),
        "task_manager" => Some(WinXActionSpec::Launch {
            target: r"C:\Windows\System32\Taskmgr.exe",
            args: None,
            as_admin: false,
        }),
        "settings" => Some(WinXActionSpec::Launch {
            target: "ms-settings:",
            args: None,
            as_admin: false,
        }),
        "explorer" => Some(WinXActionSpec::Launch {
            target: r"C:\Windows\explorer.exe",
            args: None,
            as_admin: false,
        }),
        "run" => Some(WinXActionSpec::Launch {
            target: r"C:\Windows\explorer.exe",
            args: Some("shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}"),
            as_admin: false,
        }),
        "desktop" => Some(WinXActionSpec::ShowDesktop),
        "lock" => Some(WinXActionSpec::Power("lock")),
        "sleep" => Some(WinXActionSpec::Power("sleep")),
        "reboot" => Some(WinXActionSpec::Power("reboot")),
        "shutdown" => Some(WinXActionSpec::Power("shutdown")),
        _ => None,
    }
}

/// Executes a Win+X Power User menu action on Windows.
pub fn execute_winx_action(action: &str) -> Result<(), String> {
    let spec = resolve_winx_action(action)
        .ok_or_else(|| format!("Неизвестное системное действие: {action}"))?;
    match spec {
        WinXActionSpec::Launch {
            target,
            args,
            as_admin,
        } => crate::windows_tracker::launch_target_with_args(target, args, as_admin),
        WinXActionSpec::Terminal { as_admin } => {
            crate::windows_tracker::launch_target_with_args("wt.exe", None, as_admin).or_else(|_| {
                crate::windows_tracker::launch_target_with_args("powershell.exe", None, as_admin)
            })
        }
        WinXActionSpec::ShowDesktop => send_win_chord(b'D' as u16),
        WinXActionSpec::Power(p) => system_power_action(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows_tracker::OpenWindowInfo;

    fn build_clipboard_entry(id: String, text: String, pinned: bool) -> ClipboardEntry {
        build_clipboard_entry_at(id, text, pinned, now_epoch_ms(), false)
    }

    fn trim_unpinned_overflow_limit(list: &mut Vec<ClipboardEntry>, max_entries: usize) {
        list.sort_by_key(|c| !c.pinned);
        let pinned_count = list.iter().filter(|c| c.pinned).count();
        let keep_len = max_entries.max(pinned_count);
        if list.len() > keep_len {
            list.truncate(keep_len);
        }
    }

    fn trim_unpinned_overflow(list: &mut Vec<ClipboardEntry>) {
        trim_unpinned_overflow_limit(list, DEFAULT_CLIPBOARD_MAX_ENTRIES);
    }

    fn hydrate_pinned_clipboard_into(list: &mut Vec<ClipboardEntry>, pinned_texts: &[String]) {
        for raw in pinned_texts {
            let normalized = normalize_clipboard_text(raw);
            if normalized.is_empty() {
                continue;
            }
            if let Some(existing) = list.iter_mut().find(|c| c.text == normalized) {
                let refreshed = build_clipboard_entry(existing.id.clone(), normalized, true);
                *existing = refreshed;
            } else {
                list.push(build_clipboard_entry(next_clip_id(), normalized, true));
            }
        }
        trim_unpinned_overflow(list);
    }

    fn push_clipboard_text_into(list: &mut Vec<ClipboardEntry>, text: &str) {
        let normalized = normalize_clipboard_text(text);
        if normalized.is_empty() {
            return;
        }

        if let Some(pos) = list.iter().position(|c| c.text == normalized) {
            let old = list.remove(pos);
            let updated = build_clipboard_entry(old.id, normalized, old.pinned);
            list.insert(0, updated);
        } else {
            list.insert(0, build_clipboard_entry(next_clip_id(), normalized, false));
        }
        trim_unpinned_overflow(list);
    }

    fn toggle_clipboard_pin_in(list: &mut Vec<ClipboardEntry>, id: &str) {
        if let Some(c) = list.iter_mut().find(|c| c.id == id) {
            c.pinned = !c.pinned;
        }
        trim_unpinned_overflow(list);
    }

    fn delete_clipboard_entry_in(list: &mut Vec<ClipboardEntry>, id: &str) -> bool {
        let before = list.len();
        list.retain(|c| c.id != id);
        list.len() != before
    }

    fn clear_unpinned_clipboard_in(list: &mut Vec<ClipboardEntry>) {
        list.retain(|c| c.pinned);
    }

    fn make_open_group(exe_path: &str, pid: u32) -> AppWindowGroup {
        AppWindowGroup {
            key: exe_path.to_ascii_lowercase(),
            name: friendly_exe_name(exe_path),
            exe_path: exe_path.to_string(),
            aumid: None,
            icon_key: Some("exe:open".to_string()),
            icon_data: None,
            is_active: false,
            windows: vec![OpenWindowInfo {
                hwnd: 999,
                pid,
                title: "Visible App".to_string(),
                exe_path: exe_path.to_string(),
                exe_name: friendly_exe_name(exe_path),
                aumid: None,
                is_active: false,
                is_minimized: false,
                is_topmost: false,
                monitor: "primary".to_string(),
            }],
        }
    }

    fn make_cand(
        hwnd: isize,
        pid: u32,
        exe_path: &str,
        title: &str,
        class_name: &str,
    ) -> RawTrayWindowCandidate {
        RawTrayWindowCandidate {
            hwnd,
            pid,
            exe_path: exe_path.to_string(),
            title: title.to_string(),
            class_name: class_name.to_string(),
            is_visible: false,
            is_tool_window: false,
            has_owner: false,
            has_class_icon: true,
            has_app_frame_style: true,
        }
    }

    #[test]
    fn tray_background_apps_filters_os_helpers_open_taskbar_and_deduplicates_pids() {
        let own_pid = 777;
        let open_groups = vec![make_open_group(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            4000,
        )];

        let candidates = vec![
            // Own TestBar process -> excluded
            make_cand(1, own_pid, r"C:\Apps\TestBar\testbar.exe", "TestBar", "WRY"),
            // OS & shell daemons -> excluded
            make_cand(2, 100, r"C:\Windows\explorer.exe", "Shell", "Shell_TrayWnd"),
            make_cand(3, 101, r"C:\Windows\SystemApps\ShellExperienceHost\ShellExperienceHost.exe", "", "ApplicationFrame"),
            make_cand(4, 102, r"C:\Windows\System32\svchost.exe", "", "SvcWnd"),
            make_cand(5, 103, r"C:\Windows\SystemApps\MicrosoftWindows.Client.CBS\TextInputHost.exe", "", "Core"),
            make_cand(6, 104, r"C:\Windows\SystemApps\SearchHost\SearchHost.exe", "", "Core"),
            // Subprocess helpers -> excluded
            make_cand(7, 200, r"C:\Program Files (x86)\Steam\bin\cef\steamwebhelper.exe", "", "Chrome"),
            make_cand(8, 201, r"C:\Apps\Discord\crashpad_handler.exe", "", "Crash"),
            // Synthetic IME-only window -> excluded
            make_cand(9, 202, r"C:\Apps\Node\node.exe", "", "Default IME"),
            // App already visible on taskbar -> excluded even if another PID has a hidden window
            make_cand(10, 4001, r"C:\Program Files\Google\Chrome\Application\Chrome.EXE", "", "Chrome_WidgetWin_0"),
            // Real background tray apps: Telegram (2 hidden windows across 2 PIDs) + Steam + Windows Security Tray
            RawTrayWindowCandidate {
                hwnd: 501,
                pid: 5001,
                exe_path: r"C:\Apps\Telegram\Telegram.exe".to_string(),
                title: "".to_string(),
                class_name: "QtTrayIcon".to_string(),
                is_visible: false,
                is_tool_window: true,
                has_owner: true,
                has_class_icon: false,
                has_app_frame_style: false,
            },
            RawTrayWindowCandidate {
                hwnd: 502,
                pid: 5002,
                exe_path: r"c:/apps/telegram/telegram.exe".to_string(),
                title: "Telegram".to_string(),
                class_name: "Qt5QWindowIcon".to_string(),
                is_visible: false,
                is_tool_window: false,
                has_owner: false,
                has_class_icon: true,
                has_app_frame_style: true,
            },
            make_cand(601, 6001, r"C:\Program Files (x86)\Steam\steam.exe", "Steam", "SDL_app"),
            make_cand(701, 7001, r"C:\Windows\System32\SecurityHealthSystray.exe", "Windows Security", "SecurityHealth"),
        ];

        let items = build_tray_background_apps(candidates, &open_groups, own_pid, |exe, hwnd| {
            Some(format!("exe:{}:{}", exe_basename_lower(exe), hwnd.unwrap_or(0)))
        });

        assert_eq!(items.len(), 3);
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, vec!["SecurityHealthSystray", "Steam", "Telegram"]);

        let tg = items.iter().find(|i| i.name == "Telegram").unwrap();
        // Best HWND is the unowned titled main window 502, NOT the owned tool window 501
        assert_eq!(tg.hwnd, Some(502));
        assert_eq!(tg.pid, 5002);
        assert_eq!(tg.all_pids, vec![5001, 5002]);
        assert_eq!(tg.icon_key.as_deref(), Some("exe:telegram.exe:502"));
        assert!(tg.icon_data.is_none(), "tray payload must carry icon_key only (AD-6)");

        // Verify newly added Windows shell/GPU worker hosts are strictly excluded
        for excluded in [
            r"C:\Windows\SystemApps\ShellHost\ShellHost.exe",
            r"C:\Program Files\WindowsApps\SystemSettings.exe",
            r"C:\Program Files\AMD\CNext\AMDRSServ.exe",
            r"C:\Program Files\WindowsApps\Xbox\GameBarPresenceWriter.exe",
            r"C:\Program Files\WindowsApps\Widgets.exe",
            r"C:\Windows\System32\MoUsoCoreWorker.exe",
        ] {
            assert!(
                is_excluded_tray_process(excluded),
                "noisy host {excluded} must be excluded from tray"
            );
        }

        // Verify strict deduplication by lowercase exe filename across DIFFERENT folders
        // AND dropping of headless untitled/iconless worker processes!
        let dup_candidates = vec![
            RawTrayWindowCandidate {
                hwnd: 801,
                pid: 8001,
                exe_path: r"C:\Apps\Foo\bin\MyTray.exe".to_string(),
                title: "".to_string(),
                class_name: "Worker".to_string(),
                is_visible: false,
                is_tool_window: true,
                has_owner: true,
                has_class_icon: false,
                has_app_frame_style: false,
            },
            RawTrayWindowCandidate {
                hwnd: 802,
                pid: 8002,
                exe_path: r"C:\Apps\Foo\v2\mytray.EXE".to_string(),
                title: "MyTray".to_string(),
                class_name: "MainWnd".to_string(),
                is_visible: false,
                is_tool_window: false,
                has_owner: false,
                has_class_icon: true,
                has_app_frame_style: true,
            },
            // Headless iconless blank worker -> dropped when resolve_icon_key returns None
            RawTrayWindowCandidate {
                hwnd: 901,
                pid: 9001,
                exe_path: r"C:\Apps\Silent\silentdaemon.exe".to_string(),
                title: "".to_string(),
                class_name: "HiddenMsg".to_string(),
                is_visible: false,
                is_tool_window: true,
                has_owner: false,
                has_class_icon: false,
                has_app_frame_style: false,
            },
        ];
        let deduped = build_tray_background_apps(dup_candidates, &[], own_pid, |exe, _| {
            if exe_basename_lower(exe) == "mytray.exe" {
                Some("exe:mytray".to_string())
            } else {
                None
            }
        });
        assert_eq!(deduped.len(), 1, "same lowercase exe across dirs must dedup to 1 and blank iconless worker must be dropped");
        assert_eq!(deduped[0].id, "mytray.exe");
        assert_eq!(deduped[0].hwnd, Some(802));
        assert_eq!(deduped[0].all_pids, vec![8001, 8002]);
    }

    #[test]
    fn tray_activation_decision_prefers_real_hidden_window_and_falls_back_for_zero_size_tool() {
        // Real hidden main window -> activate HWND directly
        assert!(should_activate_hidden_hwnd(true, true, false, false, true, 1280, 720));
        // Minimized window -> activate HWND directly
        assert!(should_activate_hidden_hwnd(true, true, true, true, false, 0, 0));
        // 0x0 invisible tool helper window without frame -> fall back to launch_target
        assert!(!should_activate_hidden_hwnd(true, true, false, true, false, 0, 0));
        // Recycled HWND whose exe no longer matches -> never focus wrong app
        assert!(!should_activate_hidden_hwnd(true, false, false, false, true, 800, 600));
        // Destroyed HWND -> fall back
        assert!(!should_activate_hidden_hwnd(false, true, false, false, true, 800, 600));
    }

    #[test]
    fn win_chord_inputs_and_layout_code_mapping() {
        let win_n = build_win_chord_inputs(b'N' as u16);
        assert_eq!(win_n.len(), 4);
        unsafe {
            assert_eq!(win_n[0].Anonymous.ki.wVk, VK_LWIN);
            assert_eq!(win_n[0].Anonymous.ki.dwFlags, KEYEVENTF_EXTENDEDKEY);
            assert_eq!(win_n[1].Anonymous.ki.wVk, VIRTUAL_KEY(b'N' as u16));
            assert_eq!(win_n[2].Anonymous.ki.wVk, VIRTUAL_KEY(b'N' as u16));
            assert_eq!(win_n[2].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(win_n[3].Anonymous.ki.wVk, VK_LWIN);
            assert_eq!(
                win_n[3].Anonymous.ki.dwFlags,
                KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP
            );
            for input in &win_n {
                assert_eq!(
                    input.Anonymous.ki.dwExtraInfo,
                    crate::win_shell::TESTBAR_INJECTED_EXTRA_INFO,
                    "all Win-chord inputs must carry TESTBAR_INJECTED_EXTRA_INFO"
                );
            }
        }

        assert_eq!(lang_id_to_layout_code(0x0419_0419), "RU");
        assert_eq!(lang_id_to_layout_code(0x0409_0409), "EN");
        assert_eq!(lang_id_to_layout_code(0x0422_0422), "UK");
        assert_eq!(lang_id_to_layout_code(0x0407_0407), "DE");
        assert_eq!(lang_id_to_layout_code(0x0000_0000), "EN");
    }

    #[test]
    fn session_alerts_ring_buffer_caps_newest_first() {
        let mut buf = Vec::new();
        for i in 0..12u64 {
            push_session_alert_into(&mut buf, "info", format!("Event {i}"), None, 1000 + i);
        }
        assert_eq!(buf.len(), MAX_SESSION_ALERTS);
        assert_eq!(buf[0].title, "Event 11");
        assert_eq!(buf[MAX_SESSION_ALERTS - 1].title, "Event 4");
    }

    #[test]
    fn clipboard_hydrates_pinned_entries_deduplicates_and_retains_pins_across_overflow() {
        let mut vault = Vec::new();
        hydrate_pinned_clipboard_into(
            &mut vault,
            &[
                "https://github.com/testbar".to_string(),
                "#38BDF8".to_string(),
                "   ".to_string(),
                "#38BDF8".to_string(), // duplicate must be ignored
                r"C:\Projects\testbar".to_string(),
            ],
        );

        assert_eq!(vault.len(), 3);
        assert!(vault.iter().all(|c| c.pinned));
        assert_eq!(vault[0].tag, "URL");
        assert_eq!(vault[1].tag, "HEX");
        assert_eq!(vault[1].color.as_deref(), Some("#38BDF8"));
        assert_eq!(vault[2].tag, "PATH");
        // Unique IDs even when hydrated within the same millisecond
        let unique_ids: HashSet<&str> = vault.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(unique_ids.len(), 3);

        // Copying an already-pinned snippet deduplicates and preserves `pinned = true`
        push_clipboard_text_into(&mut vault, "#38BDF8\r\n");
        assert_eq!(vault.len(), 3);
        assert!(vault.iter().find(|c| c.text == "#38BDF8").unwrap().pinned);

        // Copying 55 new unpinned entries fills vault to 50 and must NEVER evict pinned entries
        assert_eq!(DEFAULT_CLIPBOARD_MAX_ENTRIES, 50);
        for i in 0..55 {
            push_clipboard_text_into(&mut vault, &format!("unpinned snippet {i}"));
        }
        assert_eq!(vault.len(), DEFAULT_CLIPBOARD_MAX_ENTRIES);
        assert_eq!(vault.iter().filter(|c| c.pinned).count(), 3);
        assert!(vault.iter().any(|c| c.text == "https://github.com/testbar" && c.pinned));
        assert!(vault.iter().any(|c| c.text == "#38BDF8" && c.pinned));
        assert!(vault.iter().any(|c| c.text == r"C:\Projects\testbar" && c.pinned));
        // Most recent unpinned sits directly after pinned entries
        assert_eq!(vault[3].text, "unpinned snippet 54");
        assert!(!vault[3].pinned);

        // Unpin one entry, then clear unpinned -> only remaining 2 pins survive
        let url_id = vault
            .iter()
            .find(|c| c.text == "https://github.com/testbar")
            .unwrap()
            .id
            .clone();
        toggle_clipboard_pin_in(&mut vault, &url_id);
        assert!(!vault.iter().find(|c| c.id == url_id).unwrap().pinned);

        clear_unpinned_clipboard_in(&mut vault);
        assert_eq!(vault.len(), 2);
        assert!(vault.iter().all(|c| c.pinned));
        assert!(!vault.iter().any(|c| c.text == "https://github.com/testbar"));
    }

    #[test]
    fn clipboard_lossless_multiline_classifier_privacy_delete_and_pause() {
        let multiline_code = "pub fn hello(name: &str) -> String {\r\n    let greeting = format!(\"Hello, {name}!\");\r\n    // line 3 extra context ".to_string()
            + &"x".repeat(260)
            + "\r\n    greeting\r\n}";

        let mut vault = Vec::new();
        push_clipboard_text_into(&mut vault, &multiline_code);
        assert_eq!(vault.len(), 1);
        let entry = &vault[0];
        // Full text preserves newlines and length well beyond 180 chars
        assert!(entry.text.contains('\n'));
        assert!(entry.char_count > 300);
        assert_eq!(entry.line_count, 5);
        assert_eq!(entry.kind, "code");
        assert_eq!(entry.tag, "CODE");
        assert!(
            entry.preview.chars().count() <= CLIPBOARD_PREVIEW_MAX_CHARS,
            "preview must be <= 180 chars, got {}",
            entry.preview.chars().count()
        );
        assert!(entry.preview.lines().count() <= 2);

        // Classifier matrix
        assert_eq!(classify_clipboard_content("https://example.com/a?b=1").0, "url");
        assert_eq!(classify_clipboard_content(r"C:\Users\Alex\file.rs").0, "path");
        assert_eq!(classify_clipboard_content(r"\\server\share\docs").0, "path");
        assert_eq!(classify_clipboard_content("#a78bfa").0, "hex");
        assert_eq!(classify_clipboard_content("#38BDF8FF").0, "hex");
        assert_eq!(classify_clipboard_content("{\"ok\": true, \"count\": 3}").0, "code");
        assert_eq!(classify_clipboard_content("SELECT id FROM users WHERE active = 1").0, "code");
        assert_eq!(classify_clipboard_content("git status -sb").0, "code");
        assert_eq!(
            classify_clipboard_content("Привет, это обычная заметка.\nВторая строка текста.").0,
            "text"
        );

        // Privacy format decision matrix
        assert!(should_skip_private_clipboard(true, None));
        assert!(should_skip_private_clipboard(true, Some(1)));
        assert!(should_skip_private_clipboard(false, Some(0)));
        assert!(!should_skip_private_clipboard(false, Some(1)));
        assert!(!should_skip_private_clipboard(false, None));

        // Delete entry
        let id = entry.id.clone();
        assert!(delete_clipboard_entry_in(&mut vault, &id));
        assert!(vault.is_empty());
        assert!(!delete_clipboard_entry_in(&mut vault, "nonexistent"));

        // Pause toggle + Ctrl+V input batch
        assert!(set_clipboard_paused(true));
        assert!(is_clipboard_paused());
        assert!(!set_clipboard_paused(false));
        assert!(!is_clipboard_paused());

        let ctrl_v = build_ctrl_v_inputs();
        assert_eq!(ctrl_v.len(), 4);
        unsafe {
            assert_eq!(ctrl_v[0].Anonymous.ki.wVk, VK_CONTROL);
            assert_eq!(ctrl_v[1].Anonymous.ki.wVk, VIRTUAL_KEY(b'V' as u16));
            assert_eq!(ctrl_v[2].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(ctrl_v[3].Anonymous.ki.wVk, VK_CONTROL);
            assert_eq!(ctrl_v[3].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
        }
    }

    #[test]
    fn story43_clipboard_png_dib_vault_caps_disk_pins_and_ignore_guard() {
        // 1. Sequence ignore guard prevents self-recapture without colliding with sentinel
        assert!(!should_ignore_clipboard_sequence(0, NO_IGNORED_CLIP_SEQ));
        assert!(should_ignore_clipboard_sequence(42, 42));
        assert!(!should_ignore_clipboard_sequence(43, 42));

        // 2. Shift-release Ctrl+V batch for Shift+Enter plain-text paste
        let with_shift = build_ctrl_v_inputs_with_shift_release(true, false);
        assert_eq!(with_shift.len(), 5);
        unsafe {
            assert_eq!(with_shift[0].Anonymous.ki.wVk, VK_LSHIFT);
            assert_eq!(with_shift[0].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(with_shift[1].Anonymous.ki.wVk, VK_CONTROL);
        }

        // 3. PNG encode -> decode -> CF_DIB roundtrip (including opaque alpha repair on legacy 32bpp DIB)
        let rgba: Vec<u8> = vec![
            217, 88, 38, 255, // terracotta
            14, 14, 17, 255, // obsidian
            56, 189, 248, 255, // info
            244, 244, 246, 255, // ink
        ];
        let png = encode_rgba_to_png(2, 2, &rgba).expect("encode 2x2 png");
        assert_eq!(parse_png_info(&png), Some((2, 2)));
        let (dw, dh, decoded) = decode_png_to_rgba(&png).expect("decode 2x2 png");
        assert_eq!((dw, dh), (2, 2));
        assert_eq!(decoded, rgba);

        let mut dib = rgba_to_dib_bytes(2, 2, &rgba).expect("encode 32bpp DIB");
        assert!(can_decode_dib_header(&dib));
        let (dib_w, dib_h, dib_rgba) = dib_bytes_to_rgba(&dib).expect("decode 32bpp DIB");
        assert_eq!((dib_w, dib_h), (2, 2));
        assert_eq!(dib_rgba, rgba);

        // Zero all alpha bytes in 32bpp BI_RGB DIB -> decoder repairs opaque alpha to 255
        for px in dib[40..].chunks_exact_mut(4) {
            px[3] = 0;
        }
        let (_, _, repaired_rgba) = dib_bytes_to_rgba(&dib).expect("repair zero-alpha DIB");
        assert!(repaired_rgba.chunks_exact(4).all(|px| px[3] == 255));

        // 3b. Header precheck rejects 16bpp / 8bpp paletted / BI_ALPHABITFIELDS / truncated DIBs
        //     so clipboard capture falls through to CF_BITMAP (GetDIBits).
        let mut dib16 = dib.clone();
        dib16[14..16].copy_from_slice(&16u16.to_le_bytes());
        assert!(!can_decode_dib_header(&dib16));
        let mut dib_alpha_bf = dib.clone();
        dib_alpha_bf[16..20].copy_from_slice(&6u32.to_le_bytes()); // BI_ALPHABITFIELDS
        assert!(!can_decode_dib_header(&dib_alpha_bf));
        assert!(!can_decode_dib_header(&dib[..dib.len() - 4]));

        // 3c. Pre-decode OOM guard rejects tiny crafted 16384x16384 PNG headers without allocating 1 GiB
        let mut crafted_oom_png = Vec::new();
        crafted_oom_png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        // Minimal valid IHDR chunk declaring 16384x16384 RGBA (1 GiB decoded)
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(b"IHDR");
        ihdr.extend_from_slice(&16_384u32.to_be_bytes());
        ihdr.extend_from_slice(&16_384u32.to_be_bytes());
        ihdr.push(8); // bit depth
        ihdr.push(6); // RGBA
        ihdr.push(0); // compression
        ihdr.push(0); // filter
        ihdr.push(0); // interlace
        let crc = crc32_ieee(&ihdr);
        crafted_oom_png.extend_from_slice(&13u32.to_be_bytes());
        crafted_oom_png.extend_from_slice(&ihdr);
        crafted_oom_png.extend_from_slice(&crc.to_be_bytes());
        assert_eq!(parse_png_info(&crafted_oom_png), None);
        assert!(decode_png_to_rgba(&crafted_oom_png).is_err());
        assert!(rgba_to_dib_bytes(2, 2, &[0u8; 4]).is_err());

        // 3d. Fail-closed private clipboard history parsing & C-string rich format trimming
        assert_eq!(parse_can_include_history_bytes(None), Some(0));
        assert_eq!(parse_can_include_history_bytes(Some(&[])), Some(0));
        assert_eq!(parse_can_include_history_bytes(Some(&[0u8])), Some(0));
        assert_eq!(parse_can_include_history_bytes(Some(&[1u8])), Some(1));
        assert_eq!(
            parse_can_include_history_bytes(Some(&0u32.to_le_bytes())),
            Some(0)
        );
        assert_eq!(
            parse_can_include_history_bytes(Some(&1u32.to_le_bytes())),
            Some(1)
        );
        assert_eq!(
            normalize_cstr_clipboard_bytes(b"<b>hi</b>\0garbage_heap".to_vec()),
            b"<b>hi</b>\0".to_vec()
        );
        assert_eq!(
            normalize_cstr_clipboard_bytes(b"{\\rtf1}".to_vec()),
            b"{\\rtf1}\0".to_vec()
        );
        assert!(normalize_cstr_clipboard_bytes(vec![0, 1, 2]).is_empty());

        // 4. Thumbnail downscaler shrinks large PNG and keeps small PNG directly
        let small_url = build_png_thumbnail_data_url(&png, 480, 280).expect("small thumb");
        assert!(small_url.starts_with("data:image/png;base64,"));
        let big_rgba = vec![120u8; 640 * 400 * 4];
        let big_png = encode_rgba_to_png(640, 400, &big_rgba).expect("encode 640x400");
        let thumb_url = build_png_thumbnail_data_url(&big_png, 160, 100).expect("downscale thumb");
        let b64_part = thumb_url.strip_prefix("data:image/png;base64,").unwrap();
        let thumb_bytes = base64::engine::general_purpose::STANDARD
            .decode(b64_part)
            .unwrap();
        let (tw, th) = parse_png_info(&thumb_bytes).unwrap();
        assert!(tw <= 160 && th <= 100);
        assert_eq!((tw, th), (160, 100));

        // 5. Vault SHA-256 deduplication, 80 MiB (configurable) RAM eviction, and pinned protection
        let mut vault = ClipboardVault::new();
        vault.set_limits(50, 1600, true);
        let img1 = vault
            .push_image(vec![1u8; 600], 100, 100, 1000)
            .expect("insert img1");
        assert_eq!(img1.kind, "image");
        assert_eq!(img1.tag, "PNG");
        // Duplicate bytes deduplicate cleanly
        let img1_dup = vault
            .push_image(vec![1u8; 600], 100, 100, 2000)
            .expect("dedup img1");
        assert_eq!(img1_dup.id, img1.id);
        assert_eq!(vault.entries.len(), 1);
        // Pin img1 and mark disk-backed
        assert!(vault.toggle_pin(&img1.id).unwrap().pinned);
        vault.set_image_persisted(&img1.id, true);
        // Push unpinned images exceeding 1600-byte RAM cap -> oldest unpinned evicted, pinned survives
        let img2 = vault.push_image(vec![2u8; 600], 200, 100, 3000).unwrap();
        let img3 = vault.push_image(vec![3u8; 600], 300, 100, 4000).unwrap();
        assert!(vault.entries.iter().any(|e| e.id == img1.id && e.pinned));
        assert!(vault.entries.iter().any(|e| e.id == img3.id));
        assert!(
            !vault.entries.iter().any(|e| e.id == img2.id),
            "oldest unpinned image must evict under RAM ceiling"
        );
        assert!(vault.ram_usage_bytes() <= 1600);

        // Rich text capture flags has_rich_format and survives Clear Unpinned when pinned
        let rich = RichClipboardFormats {
            html: Some(b"<b>bold</b>".to_vec()),
            rtf: None,
        };
        assert!(vault.push_text("bold", Some(rich), 5000));
        let rich_entry = vault.entries.iter().find(|e| e.text == "bold").unwrap().clone();
        assert!(rich_entry.has_rich_format);
        assert!(vault.get_rich_formats(&rich_entry.id).is_some());

        vault.clear_unpinned();
        assert_eq!(vault.entries.len(), 1);
        assert_eq!(vault.entries[0].id, img1.id);

        // 6. Atomic disk persistence for pinned PNGs outside config.json
        let tmp_dir = std::env::temp_dir().join(format!(
            "prismbar-clip-pin-test-{}",
            now_epoch_ms()
        ));
        save_pinned_image_file_in(&tmp_dir, &img1.id, &png).expect("save pinned png");
        let loaded = load_pinned_image_file_in(&tmp_dir, &img1.id).expect("load pinned png");
        assert_eq!(loaded, png);
        delete_pinned_image_file_in(&tmp_dir, &img1.id);
        assert!(load_pinned_image_file_in(&tmp_dir, &img1.id).is_err());
        let _ = std::fs::remove_dir_all(&tmp_dir);

        // 7. Unpinning a disk-backed pinned image under tight RAM cap NEVER leaves a 0-byte card:
        //    - If restored bytes fit under RAM cap -> entry stays unpinned WITH intact RAM bytes.
        //    - If restored bytes exceed RAM cap -> entry is cleanly evicted (never 0-byte ghost).
        let mut tight_vault = ClipboardVault::new();
        tight_vault.set_limits(2, 1024, true);
        let meta_big = PinnedClipboardImageMeta {
            id: "img-pin-big".to_string(),
            hash: "aaaa".to_string(),
            width: 100,
            height: 100,
            byte_size: 1400,
            created_at_ms: 1000,
            label: None,
        };
        let meta_small = PinnedClipboardImageMeta {
            id: "img-pin-small".to_string(),
            hash: "bbbb".to_string(),
            width: 10,
            height: 10,
            byte_size: 200,
            created_at_ms: 2000,
            label: None,
        };
        tight_vault.hydrate_pinned_images(&[meta_big, meta_small]);
        // Unpin big image (1400 > 1024 cap): returns Some(outcome) AND evicts cleanly (no 0-byte ghost)
        let big_out = tight_vault.set_pin_state("img-pin-big", false, Some(vec![7u8; 1400]));
        assert!(big_out.is_some());
        assert!(
            !tight_vault.entries.iter().any(|e| e.id == "img-pin-big"),
            "oversized unpinned image must evict instead of staying with 0 RAM bytes"
        );
        // Unpin small image (200 <= 1024 cap): stays unpinned WITH intact 200-byte blob in RAM
        let small_out = tight_vault.set_pin_state("img-pin-small", false, Some(vec![9u8; 200]));
        assert!(small_out.is_some());
        assert!(tight_vault
            .entries
            .iter()
            .any(|e| e.id == "img-pin-small" && !e.pinned));
        assert_eq!(
            tight_vault.get_image_blob("img-pin-small").map(|b| b.len()),
            Some(200)
        );
        // Unpinning when pinned_count > max_entries evicts cleanly and still returns Some(entry)
        let mut cap_vault = ClipboardVault::new();
        cap_vault.set_limits(1, 1024 * 1024, true);
        cap_vault.hydrate_pinned_texts(&["pin-a".to_string(), "pin-b".to_string()]);
        let id_b = cap_vault
            .entries
            .iter()
            .find(|e| e.text == "pin-b")
            .unwrap()
            .id
            .clone();
        let unpinned_b = cap_vault.set_pin_state(&id_b, false, None);
        assert!(unpinned_b.is_some());
        assert_eq!(cap_vault.entries.len(), 1);
        assert_eq!(cap_vault.entries[0].text, "pin-a");
    }

    fn crc32_ieee(bytes: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in bytes {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    #[test]
    fn network_info_guards_unknown_link_speed_and_falls_back_to_vpn_virtual() {
        assert_eq!(format_link_speed(u64::MAX), "Подключено");
        assert_eq!(format_link_speed(0), "Подключено");
        assert_eq!(format_link_speed(100_000_000), "100 Мбит/с");
        assert_eq!(format_link_speed(1_000_000_000), "1 Гбит/с");
        assert_eq!(format_link_speed(2_500_000_000), "3 Гбит/с");

        // Hardware NIC with NDIS_LINK_SPEED_UNKNOWN (u64::MAX) must NOT beat real 1Gbps NIC or format overflow
        let hw_unknown = select_best_network_info(&[
            RawNetworkAdapter {
                is_up: true,
                is_hardware: true,
                is_filter: false,
                if_type: 6,
                transmit_link_speed: u64::MAX,
            },
            RawNetworkAdapter {
                is_up: true,
                is_hardware: true,
                is_filter: false,
                if_type: 71,
                transmit_link_speed: 866_000_000,
            },
        ]);
        assert!(hw_unknown.connected);
        assert_eq!(hw_unknown.kind, "Wi-Fi");
        assert_eq!(hw_unknown.speed_label, "866 Мбит/с");

        // Single hardware NIC reporting u64::MAX falls back cleanly to "Подключено"
        let single_unknown = select_best_network_info(&[RawNetworkAdapter {
            is_up: true,
            is_hardware: true,
            is_filter: false,
            if_type: 6,
            transmit_link_speed: u64::MAX,
        }]);
        assert!(single_unknown.connected);
        assert_eq!(single_unknown.speed_label, "Подключено");

        // No hardware NIC up, but WireGuard/VPN tunnel is up -> connected VPN (not offline!)
        let vpn_only = select_best_network_info(&[
            RawNetworkAdapter {
                is_up: true,
                is_hardware: false,
                is_filter: false,
                if_type: 24, // loopback must be ignored
                transmit_link_speed: 10_000_000_000,
            },
            RawNetworkAdapter {
                is_up: true,
                is_hardware: false,
                is_filter: false,
                if_type: 53, // proprietary virtual / VPN
                transmit_link_speed: 100_000_000,
            },
        ]);
        assert!(vpn_only.connected);
        assert_eq!(vpn_only.kind, "VPN");
        assert_eq!(vpn_only.speed_label, "100 Мбит/с");

        // Only loopback up -> offline
        let offline = select_best_network_info(&[RawNetworkAdapter {
            is_up: true,
            is_hardware: false,
            is_filter: false,
            if_type: 24,
            transmit_link_speed: 1_000_000_000,
        }]);
        assert!(!offline.connected);
        assert_eq!(offline.kind, "Нет сети");
    }

    #[test]
    fn tray_hidden_filter_and_live_bluetooth_probe_safe() {
        let items = vec![
            TrayAppInfo {
                id: r"c:\apps\telegram\telegram.exe".into(),
                hwnd: Some(10),
                pid: 100,
                all_pids: vec![100],
                name: "Telegram".into(),
                exe_path: r"C:\Apps\Telegram\Telegram.exe".into(),
                icon_key: Some("exe:tg".into()),
                icon_data: None,
                initial_tooltip: Some("Telegram".into()),
                tray_icon_id: None,
            },
            TrayAppInfo {
                id: r"c:\apps\steam\steam.exe".into(),
                hwnd: Some(20),
                pid: 200,
                all_pids: vec![200],
                name: "Steam".into(),
                exe_path: r"C:\Apps\Steam\Steam.exe".into(),
                icon_key: Some("exe:st".into()),
                icon_data: None,
                initial_tooltip: Some("Steam".into()),
                tray_icon_id: None,
            },
        ];

        let filtered = filter_hidden_tray_apps(items, &["TELEGRAM.EXE".into()]);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "Steam");

        // Live Bluetooth battery probe runs with aligned buffer + BTH/BTHLE enumerators without UB
        let _bats = get_peripheral_batteries();
    }

    #[test]
    fn paste_clipboard_guards_missing_target_and_verifies_external_foreground() {
        // 1. resolved_hwnd == 0 MUST copy text as safe fallback and return Err WITHOUT calling SendInput
        let mut wrote = String::new();
        let mut focus_called = false;
        let mut send_called = false;
        let res_no_target = paste_clipboard_text_with_ops(
            0,
            0,
            "secret snippet",
            |t| {
                wrote = t.to_string();
                Ok(())
            },
            |_| false,
            |_| focus_called = true,
            || true,
            || {
                send_called = true;
                Ok(())
            },
        );
        assert!(res_no_target.is_err());
        assert_eq!(wrote, "secret snippet");
        assert!(!focus_called);
        assert!(!send_called, "blind Ctrl+V must never be injected when resolved_hwnd == 0");

        // 2. Foreground never leaves TestBar -> abort WITHOUT calling SendInput
        let mut focused_hwnd = 0isize;
        let mut send_called_timeout = false;
        let res_fg_timeout = paste_clipboard_text_with_ops(
            0,
            4242,
            "hello",
            |_| Ok(()),
            |h| h == 4242,
            |h| focused_hwnd = h,
            || wait_for_external_foreground(3, 0, || false),
            || {
                send_called_timeout = true;
                Ok(())
            },
        );
        assert!(res_fg_timeout.is_err());
        assert_eq!(focused_hwnd, 4242);
        assert!(
            !send_called_timeout,
            "Ctrl+V must never be injected if foreground stays on TestBar"
        );

        // 3. Valid target + foreground switches to external process on 3rd poll -> SendInput runs once
        let mut polls = 0usize;
        let mut send_count = 0usize;
        let res_ok = paste_clipboard_text_with_ops(
            9001,
            4242,
            "paste me",
            |_| Ok(()),
            |h| h == 9001,
            |h| focused_hwnd = h,
            || {
                wait_for_external_foreground(5, 0, || {
                    polls += 1;
                    polls >= 3
                })
            },
            || {
                send_count += 1;
                Ok(())
            },
        );
        assert!(res_ok.is_ok());
        assert_eq!(focused_hwnd, 9001);
        assert_eq!(polls, 3);
        assert_eq!(send_count, 1);

        // 4. Empty text rejects immediately without touching clipboard or SendInput
        let mut write_called = false;
        let res_empty = paste_clipboard_text_with_ops(
            9001,
            0,
            "",
            |_| {
                write_called = true;
                Ok(())
            },
            |_| true,
            |_| {},
            || true,
            || Ok(()),
        );
        assert!(res_empty.is_err());
        assert!(!write_called);
    }

    fn make_fake_png(width: u32, height: u32) -> Vec<u8> {
        let mut png = Vec::with_capacity(32);
        png.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&width.to_be_bytes());
        png.extend_from_slice(&height.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0]);
        png
    }

    #[test]
    fn notify_icon_known_folder_and_png_snapshot_resolution() {
        let raw = r"{6D809377-6AF0-444B-8957-A3773F02200E}\NVIDIA Corporation\NvContainer\nvcontainer.exe";
        let (guid, rest) = split_known_folder_prefix(raw).expect("GUID prefix must split");
        assert_eq!(guid, "{6D809377-6AF0-444B-8957-A3773F02200E}");
        assert_eq!(rest, r"NVIDIA Corporation\NvContainer\nvcontainer.exe");
        assert!(parse_guid_str(guid).is_some());

        let resolved = resolve_known_folder_path_with(raw, |g| {
            assert_eq!(g, "{6D809377-6AF0-444B-8957-A3773F02200E}");
            Some(r"C:\Program Files".to_string())
        });
        assert_eq!(
            resolved,
            r"C:\Program Files\NVIDIA Corporation\NvContainer\nvcontainer.exe"
        );

        // Plain path stays untouched (slashes normalized)
        assert_eq!(
            resolve_known_folder_path_with("C:/Apps/Steam/steam.exe", |_| None),
            r"C:\Apps\Steam\steam.exe"
        );

        // PNG IHDR validation & snapshot preference matrix
        let png16 = make_fake_png(16, 16);
        let png32 = make_fake_png(32, 32);
        let png128 = make_fake_png(128, 128);
        let png512 = make_fake_png(512, 512);
        assert_eq!(parse_png_dimensions(&png32), Some((32, 32)));
        assert_eq!(parse_png_dimensions(b"not a png"), None);
        assert_eq!(parse_png_dimensions(&make_fake_png(0, 32)), None);

        // nvcontainer always prefers IconSnapshot (even at 16 or 128px)
        assert!(should_prefer_icon_snapshot(
            r"C:\Program Files\NVIDIA Corporation\NvContainer\nvcontainer.exe",
            parse_png_dimensions(&png128)
        ));
        // WindowsApps prefers IconSnapshot <= 256px
        assert!(should_prefer_icon_snapshot(
            r"C:\Program Files\WindowsApps\FluentFlyout\FluentFlyout.exe",
            parse_png_dimensions(&png16)
        ));
        // Desktop 32px native tray icon prefers IconSnapshot
        assert!(should_prefer_icon_snapshot(
            r"C:\Program Files (x86)\Steam\steam.exe",
            parse_png_dimensions(&png32)
        ));
        // Desktop 16px tiny snapshot prefers crisp exe icon extraction first
        assert!(!should_prefer_icon_snapshot(
            r"C:\Apps\Telegram\Telegram.exe",
            parse_png_dimensions(&png16)
        ));
        // Oversized 512px snapshot (e.g. Antigravity) prefers crisp exe icon extraction first
        assert!(!should_prefer_icon_snapshot(
            r"C:\Users\u\AppData\Local\Programs\Antigravity\Antigravity.exe",
            parse_png_dimensions(&png512)
        ));

        // Deterministic tray: cache key
        let k1 = tray_snapshot_icon_key("1234567890", "nvcontainer.exe");
        let k2 = tray_snapshot_icon_key("1234567890", "NVCONTAINER.EXE");
        assert!(k1.starts_with("tray:"));
        assert_eq!(k1, k2);
    }

    #[test]
    fn notify_icon_privacy_tooltip_browser_and_exclusion_filters() {
        // Live Windows 11 Russian & English OS privacy indicator tooltips MUST be filtered
        assert!(is_os_privacy_tooltip(
            "Вы открыли доступ к своему микрофону. Щёлкните для контроля доступа."
        ));
        assert!(is_os_privacy_tooltip(
            "Discord is using your microphone. Click to control access."
        ));
        assert!(is_os_privacy_tooltip("Zoom accessed your camera"));
        // Normal tray tooltips must NOT be misclassified
        assert!(!is_os_privacy_tooltip("Настройки NVIDIA"));
        assert!(!is_os_privacy_tooltip("Telegram Desktop"));
        assert!(!is_os_privacy_tooltip("Безопасность Windows — Действия не требуются"));

        // Tooltip cleanup & friendly overrides
        assert_eq!(
            resolve_tray_display_name(
                r"C:\Windows\System32\SecurityHealthSystray.exe",
                "Безопасность Windows — Действия не требуются"
            ),
            "Безопасность Windows"
        );
        assert_eq!(
            resolve_tray_display_name(r"C:\Program Files\Riot Vanguard\vgtray.exe", ""),
            "Riot Vanguard"
        );
        assert_eq!(
            resolve_tray_display_name(r"C:\Apps\MagicPods\MagicPodsService.exe", ""),
            "MagicPods"
        );
        assert_eq!(
            resolve_tray_display_name(
                r"C:\Program Files\NVIDIA Corporation\NvContainer\nvcontainer.exe",
                "Настройки NVIDIA"
            ),
            "Настройки NVIDIA"
        );

        // Browsers detected
        for b in ["chrome.exe", "zen.exe", "msedge.exe", "firefox.exe", "brave.exe"] {
            assert!(is_browser_exe(b), "{b} must be detected as browser");
        }
        assert!(!is_browser_exe("steam.exe"));
        assert!(!is_browser_exe("telegram.exe"));

        // NotifyIconSettings exclusion matrix: allows real tray daemons, blocks OS/self
        assert!(!is_excluded_notify_icon_process(
            r"C:\Program Files\NVIDIA Corporation\NvContainer\nvcontainer.exe"
        ));
        assert!(!is_excluded_notify_icon_process(
            r"C:\Windows\System32\SecurityHealthSystray.exe"
        ));
        assert!(!is_excluded_notify_icon_process(
            r"C:\Apps\MagicPods\MagicPodsService.exe"
        ));
        for excl in [
            r"C:\Windows\explorer.exe",
            r"C:\Apps\TestBar\testbar-v2.exe",
            r"C:\Windows\System32\MoNotificationUx.exe",
            r"C:\Program Files\WindowsApps\PhoneExperienceHost.exe",
        ] {
            assert!(
                is_excluded_notify_icon_process(excl),
                "{excl} must be excluded from NotifyIconSettings tray"
            );
        }
    }

    #[test]
    fn notify_icon_option_a_keeps_open_tray_apps_excludes_open_browsers_and_dedups_overwolf() {
        let own_pid = 777;
        let png32 = make_fake_png(32, 32);
        let png128 = make_fake_png(128, 128);

        let open_groups = vec![
            make_open_group(r"C:\Program Files (x86)\Steam\steam.exe", 2001),
            make_open_group(r"C:\Program Files\Zen Browser\zen.exe", 3001),
            make_open_group(r"C:\Program Files\Google\Chrome\Application\chrome.exe", 3002),
        ];

        let live_processes = vec![
            LiveProcessEntry {
                pid: own_pid,
                exe_path: r"C:\Apps\TestBar\testbar-v2.exe".into(),
                exe_name: "testbar-v2.exe".into(),
            },
            LiveProcessEntry {
                pid: 2001,
                exe_path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
                exe_name: "steam.exe".into(),
            },
            LiveProcessEntry {
                pid: 2002,
                exe_path: r"C:\Program Files\NVIDIA Corporation\NvContainer\nvcontainer.exe".into(),
                exe_name: "nvcontainer.exe".into(),
            },
            LiveProcessEntry {
                pid: 2003,
                exe_path: String::new(), // Simulates protected anti-cheat process where QueryFullProcessImageNameW failed
                exe_name: "vgtray.exe".into(),
            },
            LiveProcessEntry {
                pid: 2004,
                exe_path: r"C:\Program Files (x86)\Overwolf\0.264\Overwolf.exe".into(),
                exe_name: "Overwolf.exe".into(),
            },
            LiveProcessEntry {
                pid: 2005,
                exe_path: r"C:\Program Files (x86)\Overwolf\0.264\Overwolf.exe".into(),
                exe_name: "Overwolf.exe".into(),
            },
            LiveProcessEntry {
                pid: 3001,
                exe_path: r"C:\Program Files\Zen Browser\zen.exe".into(),
                exe_name: "zen.exe".into(),
            },
            LiveProcessEntry {
                pid: 3002,
                exe_path: r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(),
                exe_name: "chrome.exe".into(),
            },
            LiveProcessEntry {
                pid: 3003,
                exe_path: r"C:\Program Files\Mozilla Firefox\firefox.exe".into(),
                exe_name: "firefox.exe".into(),
            },
            LiveProcessEntry {
                pid: 4000,
                exe_path: r"C:\Windows\explorer.exe".into(),
                exe_name: "explorer.exe".into(),
            },
        ];

        let entries = vec![
            // Open Steam -> MUST stay in tray (Option A) with HWND enriched from open_groups (999)
            RawNotifyIconEntry {
                subkey: "100".into(),
                executable_path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
                initial_tooltip: "Steam".into(),
                publisher: "Valve".into(),
                is_promoted: Some(false),
                icon_snapshot: Some(png32.clone()),
            },
            // NVIDIA Container -> MUST be kept with 128px snapshot & localized tooltip
            RawNotifyIconEntry {
                subkey: "101".into(),
                executable_path: r"C:\Program Files\NVIDIA Corporation\NvContainer\nvcontainer.exe".into(),
                initial_tooltip: "Настройки NVIDIA".into(),
                publisher: "NVIDIA".into(),
                is_promoted: Some(true),
                icon_snapshot: Some(png128),
            },
            // Riot Vanguard (empty live exe_path due to anti-cheat DACL) -> falls back to registry path cleanly!
            RawNotifyIconEntry {
                subkey: "102".into(),
                executable_path: r"C:\Program Files\Riot Vanguard\vgtray.exe".into(),
                initial_tooltip: String::new(),
                publisher: "Riot Games".into(),
                is_promoted: Some(false),
                icon_snapshot: Some(png32.clone()),
            },
            // Multi-subkey Overwolf: old version vs current version -> dedups to 1 winning entry with both PIDs
            RawNotifyIconEntry {
                subkey: "103".into(),
                executable_path: r"C:\Program Files (x86)\Overwolf\0.250\Overwolf.exe".into(),
                initial_tooltip: String::new(),
                publisher: "Overwolf".into(),
                is_promoted: Some(false),
                icon_snapshot: None,
            },
            RawNotifyIconEntry {
                subkey: "104".into(),
                executable_path: r"C:\Program Files (x86)\Overwolf\0.264\Overwolf.exe".into(),
                initial_tooltip: "Overwolf".into(),
                publisher: "Overwolf".into(),
                is_promoted: Some(true),
                icon_snapshot: Some(png32.clone()),
            },
            // Open Zen browser with OS mic privacy ghost -> excluded by BOTH privacy tooltip & open browser rule
            RawNotifyIconEntry {
                subkey: "105".into(),
                executable_path: r"C:\Program Files\Zen Browser\zen.exe".into(),
                initial_tooltip: "Вы открыли доступ к своему микрофону. Щёлкните для контроля доступа.".into(),
                publisher: "".into(),
                is_promoted: Some(false),
                icon_snapshot: Some(png32.clone()),
            },
            // Open Chrome -> excluded because it's a browser currently open on the taskbar
            RawNotifyIconEntry {
                subkey: "106".into(),
                executable_path: r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(),
                initial_tooltip: "Google Chrome".into(),
                publisher: "Google".into(),
                is_promoted: Some(false),
                icon_snapshot: Some(png32.clone()),
            },
            // Background-only Firefox (NOT open on taskbar) -> kept!
            RawNotifyIconEntry {
                subkey: "107".into(),
                executable_path: r"C:\Program Files\Mozilla Firefox\firefox.exe".into(),
                initial_tooltip: "Firefox".into(),
                publisher: "Mozilla".into(),
                is_promoted: Some(false),
                icon_snapshot: Some(png32.clone()),
            },
            // Stale uninstalled/not-running app -> excluded (no live process)
            RawNotifyIconEntry {
                subkey: "108".into(),
                executable_path: r"C:\Apps\NotRunning\ghost.exe".into(),
                initial_tooltip: "Ghost".into(),
                publisher: "".into(),
                is_promoted: Some(false),
                icon_snapshot: Some(png32.clone()),
            },
            // Explorer & own TestBar -> excluded
            RawNotifyIconEntry {
                subkey: "109".into(),
                executable_path: r"C:\Windows\explorer.exe".into(),
                initial_tooltip: "Explorer".into(),
                publisher: "Microsoft".into(),
                is_promoted: Some(false),
                icon_snapshot: Some(png32.clone()),
            },
            RawNotifyIconEntry {
                subkey: "110".into(),
                executable_path: r"C:\Apps\TestBar\testbar-v2.exe".into(),
                initial_tooltip: "TestBar".into(),
                publisher: "".into(),
                is_promoted: Some(false),
                icon_snapshot: Some(png32),
            },
        ];

        let mut fallback_hwnds = HashMap::new();
        fallback_hwnds.insert("overwolf.exe".to_string(), (8888isize, 2004u32));

        let items = build_tray_apps_from_notify_settings(
            entries,
            &live_processes,
            &open_groups,
            &fallback_hwnds,
            &HashSet::new(),
            own_pid,
            |exe, _hwnd, subkey, snap| {
                let dims = snap.and_then(parse_png_dimensions);
                if should_prefer_icon_snapshot(exe, dims) {
                    Some(tray_snapshot_icon_key(subkey, &exe_basename_lower(exe)))
                } else {
                    Some(icon_cache::path_icon_key(exe))
                }
            },
        );

        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["firefox.exe", "overwolf.exe", "vgtray.exe", "steam.exe", "nvcontainer.exe"]
        );

        let steam = items.iter().find(|i| i.id == "steam.exe").unwrap();
        assert_eq!(steam.hwnd, Some(999), "open tray app must receive HWND from open taskbar group");
        assert!(steam.icon_data.is_none(), "AD-6: tray payload must carry icon_key only");

        let nv = items.iter().find(|i| i.id == "nvcontainer.exe").unwrap();
        assert_eq!(nv.name, "Настройки NVIDIA");
        assert!(nv.icon_key.as_deref().unwrap().starts_with("tray:"));

        let vg = items.iter().find(|i| i.id == "vgtray.exe").unwrap();
        assert_eq!(vg.name, "Riot Vanguard");
        assert_eq!(vg.exe_path, r"C:\Program Files\Riot Vanguard\vgtray.exe");

        let ow = items.iter().find(|i| i.id == "overwolf.exe").unwrap();
        assert_eq!(ow.name, "Overwolf");
        assert_eq!(ow.hwnd, Some(8888));
        assert_eq!(ow.all_pids, vec![2004, 2005]);
    }

    #[test]
    fn notify_icon_live_smoke_reads_registry_safely() {
        let cache = Mutex::new(IconCache::default());
        let (items, _sources) =
            list_tray_background_apps_filtered_with_open_mutex(&cache, &[], &[]);
        for item in &items {
            assert!(item.icon_data.is_none(), "AD-6: tray item must not carry inline icon_data");
            assert_ne!(item.id, "explorer.exe");
            assert!(!item.id.starts_with("testbar"));
            assert!(!is_os_privacy_tooltip(&item.name));
        }

        // Second call hits NotifyIconSettings metadata cache + IconCache without error
        let (items2, _sources2) =
            list_tray_background_apps_filtered_with_open_mutex(&cache, &[], &[]);
        for item in &items2 {
            assert!(item.icon_data.is_none());
        }
    }

    #[test]
    fn peripheral_batteries_uses_ttl_cache_on_consecutive_calls() {
        let first = get_peripheral_batteries();
        let t0 = Instant::now();
        let second = get_peripheral_batteries();
        let elapsed = t0.elapsed();
        assert_eq!(first.len(), second.len());
        assert!(
            elapsed < Duration::from_millis(50),
            "2nd peripheral battery call within 30s TTL must hit cache immediately, took {:?}",
            elapsed
        );
    }

    #[test]
    fn resolve_winx_action_covers_all_power_user_entries_and_rejects_unknown() {
        assert_eq!(
            resolve_winx_action("apps"),
            Some(WinXActionSpec::Launch {
                target: "ms-settings:appsfeatures",
                args: None,
                as_admin: false,
            })
        );
        assert_eq!(
            resolve_winx_action("device_manager"),
            Some(WinXActionSpec::Launch {
                target: r"C:\Windows\System32\devmgmt.msc",
                args: None,
                as_admin: false,
            })
        );
        assert_eq!(
            resolve_winx_action("terminal"),
            Some(WinXActionSpec::Terminal { as_admin: false })
        );
        assert_eq!(
            resolve_winx_action("terminal_admin"),
            Some(WinXActionSpec::Terminal { as_admin: true })
        );
        assert_eq!(resolve_winx_action("desktop"), Some(WinXActionSpec::ShowDesktop));
        assert_eq!(resolve_winx_action("reboot"), Some(WinXActionSpec::Power("reboot")));
        assert_eq!(resolve_winx_action("unknown_cmd"), None);
    }

    #[test]
    fn layout_osd_heuristic_and_dxva2_brightness_normalizer() {
        // Startup baseline (empty prev) never flashes OSD
        assert!(!should_trigger_layout_osd(0, "", 100, "RU", false));
        assert!(!should_trigger_layout_osd(0, "", 100, "RU", true));

        // Unchanged code never triggers
        assert!(!should_trigger_layout_osd(100, "RU", 100, "RU", true));

        // Same-window layout switch triggers OSD even without hint
        assert!(should_trigger_layout_osd(100, "EN", 100, "RU", false));

        // Cross-window focus switch (different HWND, no chord hint) updates taskbar ONLY without OSD
        assert!(!should_trigger_layout_osd(100, "EN", 200, "RU", false));

        // Explicit chord hint (Alt+Shift / Ctrl+Shift / Win+Space) triggers even if transient popup shifted HWND
        assert!(should_trigger_layout_osd(100, "EN", 200, "RU", true));

        // DXVA2 brightness normalizer
        assert_eq!(normalize_dxva2_brightness(0, 0, 100), Some(0));
        assert_eq!(normalize_dxva2_brightness(0, 85, 100), Some(85));
        assert_eq!(normalize_dxva2_brightness(20, 60, 100), Some(50));
        assert_eq!(normalize_dxva2_brightness(0, 150, 100), Some(100));
        assert_eq!(normalize_dxva2_brightness(50, 50, 50), None);
        assert_eq!(normalize_dxva2_brightness(100, 50, 20), None);
    }

    #[test]
    fn score_tray_uia_match_matches_tooltip_name_and_exe_while_ignoring_chevron() {
        assert_eq!(
            score_tray_uia_match(
                "Show Hidden Icons",
                "Windropper",
                Some("Windropper"),
                r"C:\Tools\Windropper\windropper.exe"
            ),
            0
        );
        assert_eq!(
            score_tray_uia_match(
                "Показать скрытые значки",
                "Windropper",
                Some("Windropper"),
                r"C:\Tools\Windropper\windropper.exe"
            ),
            0
        );
        assert_eq!(
            score_tray_uia_match(
                "Windropper",
                "Windropper",
                Some("Windropper"),
                r"C:\Tools\Windropper\windropper.exe"
            ),
            100
        );
        assert!(
            score_tray_uia_match(
                "Win Dropper v2.1",
                "Windropper",
                None,
                r"C:\Tools\Windropper\windropper.exe"
            ) >= 62
        );
        assert!(
            score_tray_uia_match(
                "Telegram Desktop — 3 unread",
                "Telegram",
                Some("Telegram Desktop"),
                r"C:\Users\me\AppData\Roaming\Telegram Desktop\Telegram.exe"
            ) >= 80
        );
        assert_eq!(
            score_tray_uia_match("NVIDIA Container", "Steam", Some("Steam"), r"C:\Steam\steam.exe"),
            0
        );
        // Pinned "Steam" must NOT match hidden "SteamVR" (and vice versa!)
        assert_eq!(
            score_tray_uia_match("Steam", "SteamVR", Some("SteamVR"), r"C:\Steam\vrmonitor.exe"),
            0
        );
        assert_eq!(
            score_tray_uia_match("SteamVR", "Steam", Some("Steam"), r"C:\Steam\steam.exe"),
            0
        );
        // Higher-scoring exact overflow match beats a weaker pinned partial match
        assert_eq!(
            pick_best_tray_uia_candidate(Some(((1720, 1050), 80)), Some(((1680, 940), 100))),
            Some(((1680, 940), 100))
        );
        assert_eq!(
            pick_best_tray_uia_candidate(Some(((1720, 1050), 96)), None),
            Some(((1720, 1050), 96))
        );

        // Taskbar app buttons (Taskbar.TaskListButtonAutomationPeer / Appid: / outside TrayNotifyWnd)
        // must be strictly rejected so "Меню приложения" never right-clicks a taskbar window button.
        let notify_rect = Some((1680, 1032, 1920, 1080));
        assert!(!is_tray_uia_candidate_allowed(
            "Taskbar.TaskListButtonAutomationPeer",
            "Appid: Telegram.TelegramDesktop",
            600,
            1036,
            644,
            1076,
            notify_rect,
            true,
        ));
        assert!(!is_tray_uia_candidate_allowed(
            "Button",
            "Appid: Telegram",
            1700,
            1036,
            1732,
            1076,
            notify_rect,
            true,
        ));
        // Real pinned notification icon inside TrayNotifyWnd passes (including 250% HiDPI 96px icons)
        assert!(is_tray_uia_candidate_allowed(
            "SystemTray.NotifyIconView",
            "NotifyItemIcon",
            1710,
            1040,
            1742,
            1072,
            notify_rect,
            true,
        ));
        assert!(is_tray_uia_candidate_allowed(
            "SystemTray.NotifyIconView",
            "NotifyItemIcon",
            1700,
            980,
            1796,
            1076,
            Some((1600, 960, 1920, 1080)),
            true,
        ));
        // Re-entrant temp reveal still claims watcher lifecycle when Shell_TrayWnd is temporarily visible
        assert!(should_manage_temp_tray_reveal(false, false));
        assert!(should_manage_temp_tray_reveal(true, true));
        assert!(!should_manage_temp_tray_reveal(true, false));
        // Overflow island icon passes cleanly with restrict_rect = None
        assert!(is_tray_uia_candidate_allowed(
            "SystemTray.NotifyIconView",
            "NotifyItemIcon",
            1650,
            920,
            1690,
            960,
            None,
            false,
        ));
        // Repositioned overflow places target icon directly under user cursor, clamped to monitor work area
        assert_eq!(
            compute_repositioned_overflow_origin((1100, 920), (48, 36), (220, 140), (0, 0, 1920, 1040)),
            (1052, 884)
        );
        assert_eq!(
            compute_repositioned_overflow_origin((10, 10), (48, 36), (220, 140), (0, 0, 1920, 1040)),
            (0, 0)
        );
        // Chevron selector on Win11 Build 26200+ ru-RU / en-US: must match ONLY the real chevron
        // and NEVER Volume/Clock/Network/Privacy/Input that share AutomationId == "SystemTrayIcon"!
        assert!(is_tray_chevron_uia_element(
            "показать скрытые значки",
            "systemtray.normalbutton",
            "systemtrayicon"
        ));
        assert!(is_tray_chevron_uia_element(
            "show hidden icons",
            "systemtray.normalbutton",
            "systemtrayicon"
        ));
        assert!(is_tray_chevron_uia_element("", "systemtray.chevroniconview", ""));
        assert!(is_tray_chevron_uia_element("", "", "showhiddeniconsbutton"));
        assert!(!is_tray_chevron_uia_element(
            "том: 80%",
            "systemtray.omnibuttonright",
            "systemtrayicon"
        ));
        assert!(!is_tray_chevron_uia_element(
            "часы: 00:25",
            "systemtray.omnibutton",
            "systemtrayicon"
        ));
        assert!(!is_tray_chevron_uia_element(
            "сеть: ethernet",
            "systemtray.accentbutton",
            "systemtrayicon"
        ));
        assert!(!is_tray_chevron_uia_element(
            "конфиденциальность микрофона",
            "systemtray.accenttext",
            "systemtrayicon"
        ));
        assert!(!is_tray_chevron_uia_element(
            "индикатор ввода в области уведомлений",
            "systemtray.normalbutton",
            "systemtrayicon"
        ));
        assert!(!is_tray_chevron_uia_element("telegram", "button", "notifyitemicon"));

        // Built-in Win11 system tiles are rejected as third-party tray app icons
        assert!(is_system_tray_builtin_control("SystemTray.OmniButton", "Часы"));
        assert!(is_system_tray_builtin_control("SystemTray.OmniButtonRight", "Том"));
        assert!(is_system_tray_builtin_control("SystemTray.AccentText", "Конфиденциальность"));
        assert!(is_system_tray_builtin_control("SystemTray.NormalButton", "Показать скрытые значки"));
        assert!(!is_system_tray_builtin_control("SystemTray.NormalButton", "Telegram"));

        // Candidate accumulator requires >= 72, deduplicates same button across bridge/host, rejects ties
        let mut acc_ok = TrayCandidateAccumulator::default();
        acc_ok.record((100, 200), 62); // below threshold -> ignored
        acc_ok.record((160, 200), 96);
        acc_ok.record((162, 201), 96); // same physical icon via host root -> deduped
        assert_eq!(acc_ok.finish(), Some(((160, 200), 96)));

        let mut acc_tie = TrayCandidateAccumulator::default();
        acc_tie.record((160, 200), 80);
        acc_tie.record((220, 200), 80); // distinct second icon with identical top score -> ambiguous!
        assert_eq!(acc_tie.finish(), None);

        // Popup attribution (M1): reject pre-existing menus, unchanged foreground, and desktop focus
        assert!(evaluate_tray_popup_transition(true, false, 100, 100, 10, 1, 20, false, ""));
        assert!(evaluate_tray_popup_transition(false, true, 100, 100, 10, 1, 20, false, ""));
        // Already-foreground target app with NO new menu/popup must NOT false-positive!
        assert!(!evaluate_tray_popup_transition(false, false, 100, 100, 20, 1, 20, false, "Qt5QWindow"));
        // Desktop taking foreground after overflow dismiss must NOT false-positive!
        assert!(!evaluate_tray_popup_transition(false, false, 100, 200, 99, 1, 20, false, "WorkerW"));
        assert!(!evaluate_tray_popup_transition(false, false, 100, 200, 99, 1, 20, false, "Progman"));
        // New foreground window owned by target_pid OR new popup class succeeds
        assert!(evaluate_tray_popup_transition(false, false, 100, 200, 20, 1, 20, false, "Chrome_WidgetWin_1"));
        assert!(evaluate_tray_popup_transition(false, false, 100, 200, 55, 1, 20, false, "Qt6PopupMenu"));
        // Own PrismBar window or tray/overflow never counts
        assert!(!evaluate_tray_popup_transition(false, false, 100, 200, 1, 1, 20, false, "Chrome_WidgetWin_1"));
        assert!(!evaluate_tray_popup_transition(false, false, 100, 200, 20, 1, 20, true, "Popup"));

        // Reference-counted tray probe depth (M2): overlapping enter/exit preserves protection
        assert!(!is_native_tray_probe_in_progress());
        enter_native_tray_probe();
        enter_native_tray_probe();
        assert!(is_native_tray_probe_in_progress());
        exit_native_tray_probe();
        assert!(is_native_tray_probe_in_progress());
        exit_native_tray_probe();
        assert!(!is_native_tray_probe_in_progress());
    }
}
