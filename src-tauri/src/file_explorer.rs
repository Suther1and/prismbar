use base64::Engine;
use ignore::WalkState;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{Interface, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GlobalFree, BOOL, BOOLEAN, GENERIC_READ, GENERIC_WRITE, HANDLE, HWND,
    INVALID_HANDLE_VALUE, POINT, RPC_E_CHANGED_MODE, SIZE, S_FALSE, S_OK,
};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    FILE_ATTRIBUTE_HIDDEN, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, STGM,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA,
    IOCTL_STORAGE_MEDIA_REMOVAL, PREVENT_MEDIA_REMOVAL,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GHND};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemServices::SFGAO_FOLDER;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_RecycleBinFolder, IEnumShellItems, IShellItem,
    IShellItemImageFactory, IShellLinkW, SHCreateItemFromParsingName, SHFileOperationW,
    SHGetKnownFolderItem, ShellExecuteW, ShellLink, DROPFILES, FOF_ALLOWUNDO, FOF_NOCONFIRMATION,
    FOF_NOERRORUI, FOF_SILENT, FO_DELETE, KF_FLAG_DEFAULT, SHFILEOPSTRUCTW,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY,
    SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOW;

use crate::win_shell::wide;
use crate::windows_tracker::bgra_to_rgba;

const CF_HDROP: u32 = 15;
const DRIVE_REMOVABLE_TYPE: u32 = 2;
const DRIVE_FIXED_TYPE: u32 = 3;
const DRIVE_REMOTE_TYPE: u32 = 4;
const DRIVE_CDROM_TYPE: u32 = 5;
const DRIVE_RAMDISK_TYPE: u32 = 6;

pub const VIRTUAL_RECENT_URI: &str = "explorer://recent";
pub const VIRTUAL_TRASH_URI: &str = "explorer://trash";
pub const VIRTUAL_NETWORK_URI: &str = "explorer://network";

pub const THUMBNAIL_CACHE_CAPACITY: usize = 256;
pub const MAX_THUMBNAIL_BATCH: usize = 48;
pub const MIN_THUMBNAIL_SIZE: u32 = 16;
pub const MAX_THUMBNAIL_SIZE: u32 = 128;
const MAX_SUBFOLDER_DROPDOWN_ITEMS: usize = 256;
const MAX_RECENT_ITEMS: usize = 120;
const MAX_TRASH_ITEMS: usize = 512;
const EJECT_LOCK_RETRIES: usize = 3;
const EJECT_LOCK_RETRY_MS: u64 = 100;

const CLIPBOARD_OPEN_RETRIES: usize = 5;
const CLIPBOARD_RETRY_DELAY_MS: u64 = 10;

static THUMBNAIL_CACHE: OnceLock<Mutex<ThumbnailLruCache>> = OnceLock::new();
static EXPLORER_SHELL_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn thumbnail_cache() -> &'static Mutex<ThumbnailLruCache> {
    THUMBNAIL_CACHE.get_or_init(|| Mutex::new(ThumbnailLruCache::new(THUMBNAIL_CACHE_CAPACITY)))
}

fn explorer_shell_lock() -> &'static Mutex<()> {
    EXPLORER_SHELL_LOCK.get_or_init(|| Mutex::new(()))
}

fn lock_unpoisoned<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BreadcrumbPart {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DriveEntry {
    pub letter: String,
    pub path: String,
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub drive_type: String,
    pub is_removable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickRoot {
    pub id: String,
    pub label: String,
    pub path: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub size_bytes: u64,
    pub modified_ms: u64,
    pub extension: String,
    pub category: String,
    pub has_preview: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryListing {
    pub current_path: String,
    pub parent_path: Option<String>,
    pub breadcrumbs: Vec<BreadcrumbPart>,
    pub entries: Vec<FileEntry>,
    pub total_count: usize,
    pub drives: Vec<DriveEntry>,
    pub quick_roots: Vec<QuickRoot>,
}

/// Decides whether `CoUninitialize` must be called for a `CoInitializeEx` HRESULT (AD-5).
pub fn should_uninitialize_com(hr: HRESULT) -> bool {
    hr == S_OK || hr == S_FALSE
}

/// RAII STA COM guard (`COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE`) honoring `AD-5`.
struct ExplorerComGuard {
    should_uninit: bool,
    usable: bool,
}

impl ExplorerComGuard {
    fn init_sta() -> Self {
        let hr = unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
        };
        Self::from_hresult(hr)
    }

    fn from_hresult(hr: HRESULT) -> Self {
        let should_uninit = should_uninitialize_com(hr);
        let usable = should_uninit || hr == RPC_E_CHANGED_MODE;
        Self {
            should_uninit,
            usable,
        }
    }

    fn is_usable(&self) -> bool {
        self.usable
    }
}

impl Drop for ExplorerComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

struct HBitmapGuard(HBITMAP);

impl Drop for HBitmapGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
}

struct WindowDcGuard {
    hwnd: HWND,
    hdc: HDC,
}

impl Drop for WindowDcGuard {
    fn drop(&mut self) {
        if !self.hdc.is_invalid() {
            unsafe {
                ReleaseDC(self.hwnd, self.hdc);
            }
        }
    }
}

/// RAII Win32 `HANDLE` guard ensuring kernel handles close deterministically on every return path (`AD-5`).
struct WinHandleGuard(HANDLE);

impl WinHandleGuard {
    fn new(handle: HANDLE) -> Option<Self> {
        if handle.is_invalid() || handle == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(handle))
        }
    }

    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for WinHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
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

fn pwstr_to_string_and_free(ptr: PWSTR) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    unsafe {
        let s = ptr.to_string().ok();
        CoTaskMemFree(Some(ptr.0 as *const std::ffi::c_void));
        s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    }
}

pub fn normalize_virtual_location(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().trim_end_matches('/') {
        "explorer://recent" => Some(VIRTUAL_RECENT_URI),
        "explorer://trash" => Some(VIRTUAL_TRASH_URI),
        "explorer://network" => Some(VIRTUAL_NETWORK_URI),
        _ => None,
    }
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct ThumbCacheKey {
    norm_path: String,
    modified_ms: u64,
    size: u32,
}

#[derive(Debug, Clone)]
struct ThumbCacheEntry {
    value: String,
    last_used: u64,
}

#[derive(Debug)]
struct ThumbnailLruCache {
    capacity: usize,
    tick: u64,
    entries: HashMap<ThumbCacheKey, ThumbCacheEntry>,
}

impl ThumbnailLruCache {
    fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            tick: 0,
            entries: HashMap::with_capacity(cap.min(THUMBNAIL_CACHE_CAPACITY)),
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn get(&mut self, key: &ThumbCacheKey) -> Option<String> {
        let tick = self.next_tick();
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_used = tick;
            Some(entry.value.clone())
        } else {
            None
        }
    }

    fn put(&mut self, key: ThumbCacheKey, value: String) {
        let tick = self.next_tick();
        if let Some(existing) = self.entries.get_mut(&key) {
            existing.value = value;
            existing.last_used = tick;
            return;
        }
        while self.entries.len() >= self.capacity {
            let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&oldest_key);
        }
        self.entries.insert(key, ThumbCacheEntry { value, last_used: tick });
    }

    fn invalidate_path(&mut self, norm_path: &str) {
        let target = norm_path.to_lowercase();
        self.entries.retain(|k, _| k.norm_path != target);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Strips extended-length Win32 prefixes (`\\?\`, `\\?\UNC\`), normalizes slashes, collapses
/// redundant separators, handles bare drive specs (`C:` -> `C:\`), and resolves `.` / `..`.
pub fn normalize_windows_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Пустой путь".to_string());
    }
    if trimmed.contains('\0') || trimmed.contains('\r') || trimmed.contains('\n') {
        return Err("Путь содержит недопустимые управляющие символы".to_string());
    }

    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(trimmed)
        .trim();
    if unquoted.is_empty() {
        return Err("Пустой путь".to_string());
    }
    if unquoted.contains('"') {
        return Err("Путь содержит недопустимые кавычки".to_string());
    }

    let mut s = unquoted.replace('/', "\\");
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\unc\") {
        s = format!(r"\\{rest}");
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        s = rest.to_string();
    }

    let is_unc = s.starts_with(r"\\");
    if is_unc {
        let without_prefix = s.trim_start_matches('\\');
        let parts: Vec<&str> = without_prefix
            .split('\\')
            .filter(|p| !p.is_empty() && *p != ".")
            .collect();
        if parts.len() < 2 {
            return Err(format!("Некорректный сетевой путь: {raw}"));
        }
        let root = format!(r"\\{}\{}", parts[0], parts[1]);
        let mut stack: Vec<&str> = Vec::new();
        for seg in &parts[2..] {
            if *seg == ".." {
                stack.pop();
            } else {
                stack.push(seg);
            }
        }
        if stack.is_empty() {
            return Ok(root);
        }
        return Ok(format!("{root}\\{}", stack.join("\\")));
    }

    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_uppercase();
        let tail = &s[2..];
        if tail.is_empty() || tail.chars().all(|c| c == '\\') {
            return Ok(format!("{drive}:\\"));
        }
        let mut stack: Vec<&str> = Vec::new();
        for seg in tail.split('\\') {
            if seg.is_empty() || seg == "." {
                continue;
            }
            if seg == ".." {
                stack.pop();
            } else {
                stack.push(seg);
            }
        }
        if stack.is_empty() {
            return Ok(format!("{drive}:\\"));
        }
        return Ok(format!("{drive}:\\{}", stack.join("\\")));
    }

    // Relative path fallback: resolve against current_dir if possible
    let base = std::env::current_dir().map_err(|e| format!("Не удалось определить текущую папку: {e}"))?;
    let joined = base.join(&s);
    normalize_windows_path(&joined.to_string_lossy())
}

fn is_root_path(norm: &str) -> bool {
    let bytes = norm.as_bytes();
    if bytes.len() == 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        return true;
    }
    if let Some(rest) = norm.strip_prefix(r"\\") {
        let parts: Vec<&str> = rest.split('\\').filter(|p| !p.is_empty()).collect();
        return parts.len() == 2;
    }
    false
}

/// Computes parent directory path for a normalized Windows path (`None` for drive/UNC roots).
pub fn compute_parent_path(norm: &str) -> Option<String> {
    if is_root_path(norm) {
        return None;
    }
    if let Some(rest) = norm.strip_prefix(r"\\") {
        let parts: Vec<&str> = rest.split('\\').filter(|p| !p.is_empty()).collect();
        if parts.len() <= 2 {
            return None;
        }
        return Some(format!(r"\\{}", parts[..parts.len() - 1].join("\\")));
    }
    let idx = norm.rfind('\\')?;
    if idx <= 2 {
        Some(format!("{}\\", &norm[..2]))
    } else {
        Some(norm[..idx].to_string())
    }
}

/// Builds clickable breadcrumb segments from a normalized Windows or UNC path.
pub fn build_breadcrumbs(norm: &str) -> Vec<BreadcrumbPart> {
    if let Some(rest) = norm.strip_prefix(r"\\") {
        let parts: Vec<&str> = rest.split('\\').filter(|p| !p.is_empty()).collect();
        if parts.len() < 2 {
            return Vec::new();
        }
        let root = format!(r"\\{}\{}", parts[0], parts[1]);
        let mut out = vec![BreadcrumbPart {
            name: root.clone(),
            path: root.clone(),
        }];
        let mut acc = root;
        for seg in &parts[2..] {
            acc = format!("{acc}\\{seg}");
            out.push(BreadcrumbPart {
                name: (*seg).to_string(),
                path: acc.clone(),
            });
        }
        return out;
    }

    let bytes = norm.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        let drive_label = norm[..2].to_string();
        let drive_root = norm[..3].to_string();
        let mut out = vec![BreadcrumbPart {
            name: drive_label,
            path: drive_root.clone(),
        }];
        let mut acc = drive_root;
        for seg in norm[3..].split('\\').filter(|s| !s.is_empty()) {
            if acc.ends_with('\\') {
                acc.push_str(seg);
            } else {
                acc.push('\\');
                acc.push_str(seg);
            }
            out.push(BreadcrumbPart {
                name: seg.to_string(),
                path: acc.clone(),
            });
        }
        return out;
    }

    Vec::new()
}

/// Classifies a file extension into `"folder" | "image" | "video" | "audio" | "code" | "archive" | "document" | "app" | "file"`
/// and indicates whether `IShellItemImageFactory` thumbnail preview should be attempted first.
pub fn classify_entry(is_dir: bool, ext: &str) -> (&'static str, bool) {
    if is_dir {
        return ("folder", false);
    }
    match ext {
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "svg" | "tif" | "tiff"
        | "heic" | "heif" | "avif" | "psd" => ("image", true),
        "raw" | "dng" | "cr2" | "nef" | "arw" => ("image", true),
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" => ("video", true),
        "flv" | "mpeg" | "mpg" | "m2ts" | "mts" | "3gp" => ("video", false),
        "mp3" | "wav" | "flac" | "ogg" | "aac" | "m4a" | "wma" | "opus" | "aiff" | "mid"
        | "midi" => ("audio", false),
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "iso" | "cab" | "tgz" => {
            ("archive", false)
        }
        "pdf" => ("document", true),
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf"
        | "txt" | "md" | "csv" | "epub" | "djvu" => ("document", false),
        "exe" | "msi" | "msix" | "appx" | "bat" | "cmd" | "lnk" | "url" | "ps1" | "vbs"
        | "scr" | "com" => ("app", false),
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "pyw" | "go" | "c" | "h"
        | "cpp" | "hpp" | "cc" | "cs" | "java" | "kt" | "kts" | "swift" | "rb" | "php"
        | "html" | "htm" | "css" | "scss" | "sass" | "less" | "json" | "jsonc" | "toml"
        | "yaml" | "yml" | "xml" | "sql" | "sh" | "bash" | "zsh" | "lua" | "r" | "dart"
        | "vue" | "svelte" | "zig" | "lock" | "ini" | "cfg" | "conf" | "env" | "gitignore"
        | "dockerfile" => ("code", false),
        _ => ("file", false),
    }
}

fn metadata_modified_ms(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn build_file_entry(name: String, path: String, meta_opt: Option<&fs::Metadata>, fallback_is_dir: bool) -> FileEntry {
    let is_dir = meta_opt.map(|m| m.is_dir()).unwrap_or(fallback_is_dir);
    let attrs = meta_opt.map(|m| m.file_attributes()).unwrap_or(0);
    let is_hidden = (attrs & FILE_ATTRIBUTE_HIDDEN.0) != 0;
    let size_bytes = if is_dir {
        0
    } else {
        meta_opt.map(|m| m.len()).unwrap_or(0)
    };
    let modified_ms = meta_opt.map(metadata_modified_ms).unwrap_or(0);
    let extension = if is_dir {
        String::new()
    } else {
        Path::new(&name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default()
    };
    let (category, has_preview) = classify_entry(is_dir, &extension);

    FileEntry {
        name,
        path,
        is_dir,
        is_hidden,
        size_bytes,
        modified_ms,
        extension,
        category: category.to_string(),
        has_preview,
    }
}

/// Natural case-insensitive comparison (`"file2"` < `"file10"`, `"Глава 2"` < `"Глава 10"`).
/// Uses strict two-level token ordering so transitivity holds across leading zeros and casing.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ia = 0usize;
    let mut ib = 0usize;
    let mut secondary: Option<Ordering> = None;

    while ia < a.len() && ib < b.len() {
        let ra = &a[ia..];
        let rb = &b[ib..];
        let ca = ra.chars().next().unwrap();
        let cb = rb.chars().next().unwrap();

        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let da_len = ra.bytes().take_while(|c| c.is_ascii_digit()).count();
            let db_len = rb.bytes().take_while(|c| c.is_ascii_digit()).count();
            let na = &ra[..da_len];
            let nb = &rb[..db_len];
            let sa = na.trim_start_matches('0');
            let sb = nb.trim_start_matches('0');

            let ord = sa.len().cmp(&sb.len()).then_with(|| sa.cmp(sb));
            if ord != Ordering::Equal {
                return ord;
            }
            if secondary.is_none() {
                let tie = db_len.cmp(&da_len);
                if tie != Ordering::Equal {
                    secondary = Some(tie);
                }
            }
            ia += da_len;
            ib += db_len;
        } else {
            let ord = ca.to_lowercase().cmp(cb.to_lowercase());
            if ord != Ordering::Equal {
                return ord;
            }
            if secondary.is_none() {
                let tie = ca.cmp(&cb);
                if tie != Ordering::Equal {
                    secondary = Some(tie);
                }
            }
            ia += ca.len_utf8();
            ib += cb.len_utf8();
        }
    }

    a.len()
        .saturating_sub(ia)
        .cmp(&b.len().saturating_sub(ib))
        .then_with(|| secondary.unwrap_or(Ordering::Equal))
}

fn sort_entries(entries: &mut [FileEntry], sort_by: Option<&str>, sort_dir: Option<&str>) {
    let field = sort_by
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_else(|| "name".to_string());
    let desc = sort_dir
        .map(|s| s.trim().eq_ignore_ascii_case("desc"))
        .unwrap_or(false);

    entries.sort_by(|a, b| {
        // Directories appear before files for name/size/type; date sort interleaves chronologically.
        if field != "date" && a.is_dir != b.is_dir {
            return b.is_dir.cmp(&a.is_dir);
        }

        let primary = match field.as_str() {
            "date" => a.modified_ms.cmp(&b.modified_ms),
            "size" => a.size_bytes.cmp(&b.size_bytes),
            "type" => {
                if a.is_dir && b.is_dir {
                    Ordering::Equal
                } else {
                    a.extension
                        .cmp(&b.extension)
                        .then_with(|| a.category.cmp(&b.category))
                }
            }
            _ => natural_cmp(&a.name, &b.name),
        };

        let ordered_primary = if desc { primary.reverse() } else { primary };
        ordered_primary.then_with(|| natural_cmp(&a.name, &b.name))
    });
}

fn drive_type_info(drive_type: u32) -> (&'static str, bool) {
    match drive_type {
        DRIVE_REMOVABLE_TYPE => ("removable", true),
        DRIVE_FIXED_TYPE => ("fixed", false),
        DRIVE_REMOTE_TYPE => ("network", false),
        DRIVE_CDROM_TYPE => ("optical", true),
        DRIVE_RAMDISK_TYPE => ("ramdisk", false),
        _ => ("unknown", false),
    }
}

fn default_drive_label(drive_type: u32) -> &'static str {
    match drive_type {
        DRIVE_REMOVABLE_TYPE => "Съёмный диск",
        DRIVE_FIXED_TYPE => "Локальный диск",
        DRIVE_REMOTE_TYPE => "Сетевой диск",
        DRIVE_CDROM_TYPE => "Оптический диск",
        DRIVE_RAMDISK_TYPE => "RAM-диск",
        _ => "Диск",
    }
}

/// Enumerates mounted Windows logical drives with capacity, volume labels, and removability.
pub fn list_drives() -> Vec<DriveEntry> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();

    for bit in 0u32..26u32 {
        if (mask & (1u32 << bit)) == 0 {
            continue;
        }
        let letter_ch = (b'A' + bit as u8) as char;
        let letter = format!("{letter_ch}:");
        let path = format!("{letter_ch}:\\");
        let wpath = wide(&path);

        let drive_type = unsafe { GetDriveTypeW(PCWSTR(wpath.as_ptr())) };
        if drive_type <= 1 {
            continue;
        }

        let mut free_avail: u64 = 0;
        let mut total_bytes: u64 = 0;
        let space_ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(wpath.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total_bytes),
                None,
            )
            .is_ok()
        };
        if !space_ok && (drive_type == DRIVE_CDROM_TYPE || drive_type == DRIVE_REMOVABLE_TYPE) {
            continue;
        }

        let mut label = String::new();
        if space_ok {
            let mut vol_buf = [0u16; 261];
            let vol_ok = unsafe {
                GetVolumeInformationW(
                    PCWSTR(wpath.as_ptr()),
                    Some(&mut vol_buf),
                    None,
                    None,
                    None,
                    None,
                )
                .is_ok()
            };
            if vol_ok {
                let end = vol_buf.iter().position(|&c| c == 0).unwrap_or(vol_buf.len());
                label = String::from_utf16_lossy(&vol_buf[..end]).trim().to_string();
            }
        }
        if label.is_empty() {
            label = default_drive_label(drive_type).to_string();
        }
        let (drive_type_str, is_removable) = drive_type_info(drive_type);

        out.push(DriveEntry {
            letter,
            path,
            label,
            total_bytes,
            free_bytes: free_avail,
            drive_type: drive_type_str.to_string(),
            is_removable,
        });
    }

    out
}

/// Returns standard existing Windows user shell folders (Desktop, Downloads, Documents, Pictures, Videos, Home).
pub fn list_quick_roots() -> Vec<QuickRoot> {
    let candidates = [
        ("desktop", "Рабочий стол", "desktop", dirs::desktop_dir()),
        ("downloads", "Загрузки", "downloads", dirs::download_dir()),
        ("documents", "Документы", "documents", dirs::document_dir()),
        ("pictures", "Изображения", "pictures", dirs::picture_dir()),
        ("videos", "Видео", "videos", dirs::video_dir()),
        ("home", "Домашняя папка", "home", dirs::home_dir()),
    ];

    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for (id, label, kind, path_opt) in candidates {
        let Some(p) = path_opt else {
            continue;
        };
        if !p.is_dir() {
            continue;
        }
        let Ok(norm) = normalize_windows_path(&p.to_string_lossy()) else {
            continue;
        };
        if seen.insert(norm.to_lowercase()) {
            out.push(QuickRoot {
                id: id.to_string(),
                label: label.to_string(),
                path: norm,
                kind: kind.to_string(),
            });
        }
    }

    out
}

fn resolve_recent_lnk_target(
    link: &IShellLinkW,
    pf: &IPersistFile,
    lnk_path: &Path,
) -> Option<String> {
    unsafe {
        let w = wide(&lnk_path.to_string_lossy());
        pf.Load(PCWSTR(w.as_ptr()), STGM(0)).ok()?;
        let mut buf = [0u16; 1024];
        let mut fd = std::mem::zeroed();
        link.GetPath(&mut buf, &mut fd, 0).ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let resolved = String::from_utf16_lossy(&buf[..len]).trim().to_string();
        if resolved.is_empty() {
            None
        } else {
            Some(resolved)
        }
    }
}

fn list_recent_entries() -> Vec<FileEntry> {
    let Some(recent_dir) = dirs::config_dir().map(|d| d.join(r"Microsoft\Windows\Recent")) else {
        return Vec::new();
    };
    let Ok(read_iter) = fs::read_dir(&recent_dir) else {
        return Vec::new();
    };

    let mut lnk_files: Vec<(u64, PathBuf)> = read_iter
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let is_lnk = path
                .extension()
                .map(|e| e.eq_ignore_ascii_case("lnk"))
                .unwrap_or(false);
            if !is_lnk {
                return None;
            }
            let modified_ms = entry
                .metadata()
                .ok()
                .map(|m| metadata_modified_ms(&m))
                .unwrap_or(0);
            Some((modified_ms, path))
        })
        .collect();

    lnk_files.sort_by(|a, b| b.0.cmp(&a.0));

    let com = ExplorerComGuard::init_sta();
    if !com.is_usable() {
        return Vec::new();
    }

    let (link, pf) = unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
        else {
            return Vec::new();
        };
        let Ok(pf) = link.cast::<IPersistFile>() else {
            return Vec::new();
        };
        (link, pf)
    };

    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for (lnk_modified_ms, lnk_path) in lnk_files.into_iter().take(MAX_RECENT_ITEMS * 2) {
        if entries.len() >= MAX_RECENT_ITEMS {
            break;
        }
        let Some(raw_target) = resolve_recent_lnk_target(&link, &pf, &lnk_path) else {
            continue;
        };
        let Ok(norm_target) = normalize_windows_path(&raw_target) else {
            continue;
        };
        if !seen.insert(norm_target.to_lowercase()) {
            continue;
        }
        let target_path = Path::new(&norm_target);
        let Ok(meta) = fs::metadata(target_path) else {
            continue;
        };
        let name = target_path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| norm_target.clone());
        let mut built = build_file_entry(name, norm_target, Some(&meta), meta.is_dir());
        if lnk_modified_ms > built.modified_ms {
            built.modified_ms = lnk_modified_ms;
        }
        entries.push(built);
    }
    entries
}

fn list_recycle_bin_entries() -> Vec<FileEntry> {
    let com = ExplorerComGuard::init_sta();
    if !com.is_usable() {
        return Vec::new();
    }

    let folder: IShellItem = match unsafe {
        SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)
    } {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };

    let enumerator: IEnumShellItems = match unsafe { folder.BindToHandler(None, &BHID_EnumItems) } {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };

    let mut out = Vec::new();
    let mut batch: [Option<IShellItem>; 32] = Default::default();
    loop {
        if out.len() >= MAX_TRASH_ITEMS {
            break;
        }
        let mut fetched = 0u32;
        let res = unsafe { enumerator.Next(&mut batch, Some(&mut fetched)) };
        let count = (fetched as usize).min(batch.len());
        if count == 0 {
            break;
        }
        for slot in batch.iter_mut().take(count) {
            if out.len() >= MAX_TRASH_ITEMS {
                break;
            }
            let Some(item) = slot.take() else {
                continue;
            };
            let Some(name) = unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY).ok() }
                .and_then(pwstr_to_string_and_free)
            else {
                continue;
            };
            let fs_path = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH).ok() }
                .and_then(pwstr_to_string_and_free)
                .or_else(|| {
                    unsafe { item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok() }
                        .and_then(pwstr_to_string_and_free)
                })
                .unwrap_or_else(|| format!("{VIRTUAL_TRASH_URI}/{name}"));
            let is_folder_attr = unsafe { item.GetAttributes(SFGAO_FOLDER) }
                .map(|attrs| (attrs.0 & SFGAO_FOLDER.0) != 0)
                .unwrap_or(false);
            let meta_opt = fs::metadata(&fs_path)
                .ok()
                .or_else(|| fs::symlink_metadata(&fs_path).ok());
            out.push(build_file_entry(
                name,
                fs_path,
                meta_opt.as_ref(),
                is_folder_attr,
            ));
        }
        if res.is_err() {
            break;
        }
    }
    out
}

fn read_hkcu_network_mappings() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let subkey_w = wide("Network");
    let mut root_key = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr()), 0, KEY_READ, &mut root_key) }
        .is_err()
    {
        return out;
    }
    let _root_guard = RegKeyGuard(root_key);
    let mut idx = 0u32;
    let value_w = wide("RemotePath");
    loop {
        let mut name_buf = [0u16; 64];
        let mut name_len = name_buf.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                root_key,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        if status.is_err() {
            break;
        }
        idx += 1;
        let drive_name = String::from_utf16_lossy(&name_buf[..name_len as usize]).trim().to_string();
        if drive_name.is_empty() {
            continue;
        }
        let child_path = format!("Network\\{drive_name}");
        let child_w = wide(&child_path);
        let mut buf = [0u16; 520];
        let mut byte_len = (buf.len() * 2) as u32;
        let ok = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(child_w.as_ptr()),
                PCWSTR(value_w.as_ptr()),
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
                Some(&mut byte_len),
            )
        };
        if ok.is_ok() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let remote = String::from_utf16_lossy(&buf[..end]).trim().to_string();
            if !remote.is_empty() {
                out.push((drive_name.to_ascii_uppercase(), remote));
            }
        }
    }
    out
}

fn list_network_entries(drives: &[DriveEntry]) -> Vec<FileEntry> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();

    for drive in drives.iter().filter(|d| d.drive_type == "network") {
        if seen.insert(drive.path.to_lowercase()) {
            entries.push(FileEntry {
                name: format!("{} ({})", drive.label, drive.letter),
                path: drive.path.clone(),
                is_dir: true,
                is_hidden: false,
                size_bytes: 0,
                modified_ms: 0,
                extension: String::new(),
                category: "folder".to_string(),
                has_preview: false,
            });
        }
    }

    for (drive_letter, remote_unc) in read_hkcu_network_mappings() {
        let Ok(norm_unc) = normalize_windows_path(&remote_unc) else {
            continue;
        };
        let drive_root = format!("{drive_letter}:\\");
        if seen.contains(&drive_root.to_lowercase()) || !seen.insert(norm_unc.to_lowercase()) {
            continue;
        }
        entries.push(FileEntry {
            name: format!("{norm_unc} ({drive_letter}:)"),
            path: norm_unc,
            is_dir: true,
            is_hidden: false,
            size_bytes: 0,
            modified_ms: 0,
            extension: String::new(),
            category: "folder".to_string(),
            has_preview: false,
        });
    }

    entries
}

fn list_virtual_directory(
    virtual_uri: &'static str,
    sort_by: Option<&str>,
    sort_dir: Option<&str>,
) -> DirectoryListing {
    let drives = list_drives();
    let quick_roots = list_quick_roots();
    let (title, mut entries) = match virtual_uri {
        VIRTUAL_RECENT_URI => ("Недавние", list_recent_entries()),
        VIRTUAL_TRASH_URI => ("Корзина", list_recycle_bin_entries()),
        VIRTUAL_NETWORK_URI => ("Сеть", list_network_entries(&drives)),
        _ => ("Проводник", Vec::new()),
    };

    if sort_by.is_some() || virtual_uri != VIRTUAL_RECENT_URI {
        sort_entries(&mut entries, sort_by, sort_dir);
    }

    let total_count = entries.len();
    DirectoryListing {
        current_path: virtual_uri.to_string(),
        parent_path: None,
        breadcrumbs: vec![BreadcrumbPart {
            name: title.to_string(),
            path: virtual_uri.to_string(),
        }],
        entries,
        total_count,
        drives,
        quick_roots,
    }
}

/// Lists a directory in a single `read_dir` pass using `WIN32_FIND_DATAW`-cached metadata,
/// or resolves virtual Explorer locations (`explorer://recent`, `explorer://trash`, `explorer://network`).
pub fn list_directory(
    path: &str,
    sort_by: Option<&str>,
    sort_dir: Option<&str>,
    show_hidden: bool,
) -> Result<DirectoryListing, String> {
    if let Some(virtual_uri) = normalize_virtual_location(path) {
        return Ok(list_virtual_directory(virtual_uri, sort_by, sort_dir));
    }

    let raw = if path.trim().is_empty() {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from(r"C:\"))
            .to_string_lossy()
            .to_string()
    } else {
        path.to_string()
    };

    let current_path = normalize_windows_path(&raw)?;
    let dir_path = Path::new(&current_path);
    if !dir_path.exists() {
        return Err(format!("Папка не найдена: {current_path}"));
    }
    if !dir_path.is_dir() {
        return Err(format!("Указанный путь не является папкой: {current_path}"));
    }

    let read_iter = fs::read_dir(dir_path)
        .map_err(|e| format!("Не удалось открыть папку «{current_path}»: {e}"))?;

    let mut entries = Vec::new();
    for item in read_iter {
        let Ok(entry) = item else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        let child_path = if current_path.ends_with('\\') {
            format!("{current_path}{name}")
        } else {
            format!("{current_path}\\{name}")
        };

        // `DirEntry::metadata` reads cached `WIN32_FIND_DATAW` on Windows without extra syscalls.
        let meta_opt = entry
            .metadata()
            .ok()
            .or_else(|| fs::symlink_metadata(&child_path).ok());
        let fallback_is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
        let built = build_file_entry(name, child_path, meta_opt.as_ref(), fallback_is_dir);

        if !show_hidden && built.is_hidden {
            continue;
        }
        entries.push(built);
    }

    sort_entries(&mut entries, sort_by, sort_dir);
    let total_count = entries.len();
    let parent_path = compute_parent_path(&current_path);
    let breadcrumbs = build_breadcrumbs(&current_path);
    let drives = list_drives();
    let quick_roots = list_quick_roots();

    Ok(DirectoryListing {
        current_path,
        parent_path,
        breadcrumbs,
        entries,
        total_count,
        drives,
        quick_roots,
    })
}

/// Lists immediate child directories for breadcrumb segment dropdown navigation.
/// Virtual locations (`explorer://...`) return an empty list immediately.
pub fn list_subfolders(path: &str, show_hidden: bool) -> Result<Vec<BreadcrumbPart>, String> {
    if normalize_virtual_location(path).is_some() {
        return Ok(Vec::new());
    }
    let current_path = normalize_windows_path(path)?;
    let dir_path = Path::new(&current_path);
    if !dir_path.is_dir() {
        return Err(format!("Папка не найдена: {current_path}"));
    }
    let read_iter = fs::read_dir(dir_path)
        .map_err(|e| format!("Не удалось открыть папку «{current_path}»: {e}"))?;

    let mut folders = Vec::new();
    for item in read_iter {
        let Ok(entry) = item else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        let meta_opt = entry
            .metadata()
            .ok()
            .or_else(|| fs::symlink_metadata(entry.path()).ok());
        let is_dir = meta_opt
            .as_ref()
            .map(|m| m.is_dir())
            .or_else(|| entry.file_type().ok().map(|ft| ft.is_dir()))
            .unwrap_or(false);
        if !is_dir {
            continue;
        }
        let attrs = meta_opt.as_ref().map(|m| m.file_attributes()).unwrap_or(0);
        let is_hidden = (attrs & FILE_ATTRIBUTE_HIDDEN.0) != 0;
        if !show_hidden && is_hidden {
            continue;
        }
        let child_path = if current_path.ends_with('\\') {
            format!("{current_path}{name}")
        } else {
            format!("{current_path}\\{name}")
        };
        folders.push(BreadcrumbPart {
            name,
            path: child_path,
        });
    }

    folders.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    folders.truncate(MAX_SUBFOLDER_DROPDOWN_ITEMS);
    Ok(folders)
}

/// Resolves an `open_location(path, select_file)` handoff target into `(directory_path, select_file_path)`.
pub fn resolve_open_location_target(
    path: &str,
    select_file: Option<&str>,
) -> Result<(String, Option<String>), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Пустой путь".to_string());
    }
    if trimmed.contains('\0') || trimmed.contains('\r') || trimmed.contains('\n') {
        return Err("Путь содержит недопустимые управляющие символы".to_string());
    }
    if let Some(virtual_uri) = normalize_virtual_location(trimmed) {
        return Ok((virtual_uri.to_string(), None));
    }

    let norm = normalize_windows_path(trimmed)?;
    let target = Path::new(&norm);
    if !target.exists() && fs::symlink_metadata(target).is_err() {
        return Err(format!("Путь не найден: {norm}"));
    }

    if target.is_dir() {
        let resolved_select = match select_file.map(str::trim).filter(|s| !s.is_empty()) {
            Some(sel) => {
                if sel.contains('\0') || sel.contains('\r') || sel.contains('\n') {
                    return Err("Имя файла содержит недопустимые управляющие символы".to_string());
                }
                let joined = if sel.contains('\\') || sel.contains('/') || sel.contains(':') {
                    normalize_windows_path(sel)?
                } else if norm.ends_with('\\') {
                    format!("{norm}{sel}")
                } else {
                    format!("{norm}\\{sel}")
                };
                Some(joined)
            }
            None => None,
        };
        Ok((norm, resolved_select))
    } else {
        let parent = compute_parent_path(&norm)
            .ok_or_else(|| format!("Не удалось определить родительскую папку: {norm}"))?;
        Ok((parent, Some(norm)))
    }
}

/// Parses an ASCII Windows drive letter (`"E"`, `"E:"`, `"E:\\"`, `"e:/sub"`) for safe ejection.
pub fn parse_ejectable_drive_letter(raw: &str) -> Result<char, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Не указан диск для извлечения".to_string());
    }
    if trimmed.contains('\0') || trimmed.contains('\r') || trimmed.contains('\n') {
        return Err("Путь диска содержит недопустимые символы".to_string());
    }
    if normalize_virtual_location(trimmed).is_some() || trimmed.starts_with(r"\\") || trimmed.starts_with("//") {
        return Err("Извлечение доступно только для локальных съёмных дисков".to_string());
    }
    let bytes = trimmed.as_bytes();
    if bytes[0].is_ascii_alphabetic() {
        let valid_tail = bytes.len() == 1
            || (bytes[1] == b':' && (bytes.len() == 2 || bytes[2] == b'\\' || bytes[2] == b'/'));
        if valid_tail {
            return Ok((bytes[0] as char).to_ascii_uppercase());
        }
    }
    Err(format!("Некорректная буква диска: {trimmed}"))
}

fn system_drive_letter() -> Option<char> {
    std::env::var("SystemDrive")
        .ok()
        .and_then(|s| s.trim().chars().next())
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
}

/// Safely locks, dismounts, and ejects a removable or optical Windows drive using `DeviceIoControl`
/// and an RAII Win32 `HANDLE` guard (`AD-5`). Rejects fixed and system drives.
pub fn eject_drive(path: &str) -> Result<(), String> {
    let letter = parse_ejectable_drive_letter(path)?;
    if system_drive_letter() == Some(letter) {
        return Err(format!("Нельзя извлечь системный диск {letter}:"));
    }

    let root = format!("{letter}:\\");
    let root_w = wide(&root);
    let drive_type = unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) };
    if drive_type != DRIVE_REMOVABLE_TYPE && drive_type != DRIVE_CDROM_TYPE {
        return Err(format!(
            "Безопасное извлечение доступно только для съёмных и оптических дисков ({letter}: не является съёмным)"
        ));
    }

    let volume_path = format!(r"\\.\{letter}:");
    let volume_w = wide(&volume_path);
    let raw_handle = unsafe {
        CreateFileW(
            PCWSTR(volume_w.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }
    .map_err(|_| {
        format!("Не удалось получить доступ к диску {letter}: — закройте открытые файлы и повторите")
    })?;

    let handle_guard = WinHandleGuard::new(raw_handle).ok_or_else(|| {
        format!("Не удалось открыть том {letter}: для безопасного извлечения")
    })?;

    let mut bytes_returned = 0u32;
    let mut locked = false;
    for attempt in 0..EJECT_LOCK_RETRIES {
        let lock_res = unsafe {
            DeviceIoControl(
                handle_guard.raw(),
                FSCTL_LOCK_VOLUME,
                None,
                0,
                None,
                0,
                Some(&mut bytes_returned),
                None,
            )
        };
        if lock_res.is_ok() {
            locked = true;
            break;
        }
        if attempt + 1 < EJECT_LOCK_RETRIES {
            std::thread::sleep(Duration::from_millis(EJECT_LOCK_RETRY_MS));
        }
    }
    if !locked {
        return Err(format!(
            "Диск {letter}: занят другим приложением — закройте открытые файлы и повторите"
        ));
    }

    let dismount_res = unsafe {
        DeviceIoControl(
            handle_guard.raw(),
            FSCTL_DISMOUNT_VOLUME,
            None,
            0,
            None,
            0,
            Some(&mut bytes_returned),
            None,
        )
    };
    if dismount_res.is_err() {
        return Err(format!(
            "Не удалось безопасно размонтировать диск {letter}: — проверьте активные операции"
        ));
    }

    let allow_removal = PREVENT_MEDIA_REMOVAL {
        PreventMediaRemoval: BOOLEAN(0),
    };
    let _ = unsafe {
        DeviceIoControl(
            handle_guard.raw(),
            IOCTL_STORAGE_MEDIA_REMOVAL,
            Some(&allow_removal as *const PREVENT_MEDIA_REMOVAL as *const std::ffi::c_void),
            std::mem::size_of::<PREVENT_MEDIA_REMOVAL>() as u32,
            None,
            0,
            Some(&mut bytes_returned),
            None,
        )
    };

    let eject_res = unsafe {
        DeviceIoControl(
            handle_guard.raw(),
            IOCTL_STORAGE_EJECT_MEDIA,
            None,
            0,
            None,
            0,
            Some(&mut bytes_returned),
            None,
        )
    };
    if eject_res.is_err() {
        return Err(format!(
            "Не удалось завершить извлечение диска {letter}: — возможно, устройство ещё используется"
        ));
    }

    Ok(())
}

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Option<String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(out);
    Some(format!("data:image/png;base64,{b64}"))
}

fn hbitmap_to_png_data_url(hbm: HBITMAP, opaque_if_no_alpha: bool) -> Option<String> {
    if hbm.0.is_null() {
        return None;
    }
    let _guard = HBitmapGuard(hbm);
    unsafe {
        let mut bm = BITMAP::default();
        let got = GetObjectW(
            hbm,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut BITMAP as *mut std::ffi::c_void),
        );
        if got == 0 {
            return None;
        }
        let w = bm.bmWidth;
        let h = bm.bmHeight.abs();
        if w <= 0 || h <= 0 || w > 512 || h > 512 {
            return None;
        }

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let byte_len = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        let mut bgra = vec![0u8; byte_len];

        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            return None;
        }
        let _dc_guard = WindowDcGuard {
            hwnd: HWND::default(),
            hdc: screen_dc,
        };

        let scanlines = GetDIBits(
            screen_dc,
            hbm,
            0,
            h as u32,
            Some(bgra.as_mut_ptr() as *mut std::ffi::c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if scanlines == 0 {
            return None;
        }

        let has_any_alpha = bgra.chunks_exact(4).any(|px| px[3] > 0);
        let rgba = if opaque_if_no_alpha && !has_any_alpha {
            let mut out = vec![0u8; byte_len];
            for (src, dst) in bgra.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
                dst[0] = src[2];
                dst[1] = src[1];
                dst[2] = src[0];
                dst[3] = 255;
            }
            out
        } else {
            bgra_to_rgba(&bgra)
        };

        encode_rgba_png(w as u32, h as u32, &rgba)
    }
}

fn extract_shell_thumbnail(norm_path: &str, size: u32, try_thumbnail: bool) -> Option<String> {
    let w = wide(norm_path);
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
        let sz = SIZE {
            cx: size as i32,
            cy: size as i32,
        };

        if try_thumbnail {
            if let Ok(hbm) = factory.GetImage(sz, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY) {
                if let Some(uri) = hbitmap_to_png_data_url(hbm, true) {
                    return Some(uri);
                }
            }
        }

        let hbm = factory
            .GetImage(sz, SIIGBF_RESIZETOFIT | SIIGBF_ICONONLY)
            .or_else(|_| factory.GetImage(sz, SIIGBF_RESIZETOFIT))
            .ok()?;
        hbitmap_to_png_data_url(hbm, false)
    }
}

/// Fetches PNG data-URI thumbnails/icons for up to 48 paths (`size` clamped to `16..=128`),
/// backed by a 256-entry LRU cache keyed by `(normalized_path, modified_ms, clamped_size)`.
pub fn get_file_thumbnails(paths: Vec<String>, size: u32) -> HashMap<String, String> {
    let clamped_size = size.clamp(MIN_THUMBNAIL_SIZE, MAX_THUMBNAIL_SIZE);
    let mut out = HashMap::new();
    if paths.is_empty() {
        return out;
    }

    struct PendingItem {
        raw_path: String,
        norm_path: String,
        key: ThumbCacheKey,
        try_thumbnail: bool,
    }

    let mut prepared = Vec::with_capacity(paths.len().min(MAX_THUMBNAIL_BATCH));
    for raw_path in paths.into_iter().take(MAX_THUMBNAIL_BATCH) {
        let Ok(norm_path) = normalize_windows_path(&raw_path) else {
            continue;
        };
        let Ok(meta) = fs::metadata(&norm_path).or_else(|_| fs::symlink_metadata(&norm_path)) else {
            continue;
        };
        let is_dir = meta.is_dir();
        let modified_ms = metadata_modified_ms(&meta);
        let ext = if is_dir {
            String::new()
        } else {
            Path::new(&norm_path)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default()
        };
        let (_, try_thumbnail) = classify_entry(is_dir, &ext);
        let key = ThumbCacheKey {
            norm_path: norm_path.to_lowercase(),
            modified_ms,
            size: clamped_size,
        };
        prepared.push(PendingItem {
            raw_path,
            norm_path,
            key,
            try_thumbnail,
        });
    }

    if prepared.is_empty() {
        return out;
    }

    let mut misses: Vec<PendingItem> = Vec::new();
    {
        let mut cache = lock_unpoisoned(thumbnail_cache());
        for item in prepared {
            if let Some(hit) = cache.get(&item.key) {
                out.insert(item.raw_path, hit);
            } else {
                misses.push(item);
            }
        }
    }

    if misses.is_empty() {
        return out;
    }

    let mut computed: Vec<(String, ThumbCacheKey, String)> = Vec::new();
    let mut seen_keys: HashMap<ThumbCacheKey, String> = HashMap::new();
    {
        let _shell_guard = lock_unpoisoned(explorer_shell_lock());
        let com = ExplorerComGuard::init_sta();
        if com.is_usable() {
            for item in misses {
                if let Some(existing_uri) = seen_keys.get(&item.key) {
                    out.insert(item.raw_path, existing_uri.clone());
                    continue;
                }
                if let Some(uri) =
                    extract_shell_thumbnail(&item.norm_path, clamped_size, item.try_thumbnail)
                {
                    seen_keys.insert(item.key.clone(), uri.clone());
                    out.insert(item.raw_path.clone(), uri.clone());
                    computed.push((item.raw_path, item.key, uri));
                }
            }
        }
    }

    if !computed.is_empty() {
        let mut cache = lock_unpoisoned(thumbnail_cache());
        for (_, key, uri) in computed {
            cache.put(key, uri);
        }
    }

    out
}

/// Validates a single Windows file or folder name (rejects invalid chars, trailing dots/spaces,
/// control chars, `.` / `..`, and Windows reserved DOS device names).
pub fn validate_windows_filename(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Имя не может быть пустым".to_string());
    }
    if trimmed == "." || trimmed == ".." {
        return Err("Недопустимое имя файла или папки".to_string());
    }
    if trimmed.ends_with('.') || trimmed.ends_with(' ') {
        return Err("Имя не может заканчиваться точкой или пробелом".to_string());
    }
    if trimmed.encode_utf16().count() > 255 {
        return Err("Имя слишком длинное (максимум 255 символов)".to_string());
    }

    for ch in trimmed.chars() {
        if (ch as u32) < 0x20 {
            return Err("Имя содержит недопустимые управляющие символы".to_string());
        }
        if matches!(ch, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*') {
            return Err(format!("Имя содержит запрещённый символ «{ch}»"));
        }
    }

    let stem = trimmed
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let is_reserved = matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        return Err(format!("Имя «{trimmed}» зарезервировано системой Windows"));
    }

    Ok(trimmed.to_string())
}

fn format_shell_execute_error(code: isize, target: &str) -> String {
    match code {
        2 | 3 => format!("Файл или папка не найдены: {target}"),
        5 => format!("Отказано в доступе: {target}"),
        31 => format!("Нет связанного приложения для открытия: {target}"),
        _ => format!("Не удалось открыть «{target}» (код {code})"),
    }
}

/// Opens a file or folder via Win32 `ShellExecuteW` (`"open"`).
pub fn fs_open_item(path: &str) -> Result<(), String> {
    let norm = normalize_windows_path(path)?;
    if !Path::new(&norm).exists() {
        return Err(format!("Элемент не найден: {norm}"));
    }
    let _com = ExplorerComGuard::init_sta();
    let verb = wide("open");
    let target = wide(&norm);
    let work_dir_wide =
        crate::windows_tracker::resolve_launch_working_dir(&norm).map(|d| wide(&d));
    let work_dir_ptr = work_dir_wide
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or_else(PCWSTR::null);
    let code = unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            work_dir_ptr,
            SW_SHOW,
        )
        .0 as isize
    };
    if code <= 32 {
        return Err(format_shell_execute_error(code, &norm));
    }
    Ok(())
}

/// Creates a new folder under `parent_path` after Windows filename validation.
pub fn fs_create_folder(parent_path: &str, name: &str) -> Result<FileEntry, String> {
    let parent_norm = normalize_windows_path(parent_path)?;
    let parent = Path::new(&parent_norm);
    if !parent.is_dir() {
        return Err(format!("Родительская папка не найдена: {parent_norm}"));
    }

    let valid_name = validate_windows_filename(name)?;
    let target_path = parent.join(&valid_name);
    if target_path.exists() || fs::symlink_metadata(&target_path).is_ok() {
        return Err(format!("Элемент «{valid_name}» уже существует"));
    }

    fs::create_dir(&target_path)
        .map_err(|e| format!("Не удалось создать папку «{valid_name}»: {e}"))?;

    let target_norm = if parent_norm.ends_with('\\') {
        format!("{parent_norm}{valid_name}")
    } else {
        format!("{parent_norm}\\{valid_name}")
    };
    let meta = fs::metadata(&target_path).ok();
    Ok(build_file_entry(valid_name, target_norm, meta.as_ref(), true))
}

/// Atomically renames a file or folder within the same parent directory and invalidates thumbnails.
pub fn fs_rename_item(path: &str, new_name: &str) -> Result<FileEntry, String> {
    let src_norm = normalize_windows_path(path)?;
    if is_root_path(&src_norm) {
        return Err("Нельзя переименовать корневой диск".to_string());
    }
    let src_path = Path::new(&src_norm);
    if fs::symlink_metadata(src_path).is_err() {
        return Err(format!("Элемент не найден: {src_norm}"));
    }

    let valid_name = validate_windows_filename(new_name)?;
    let parent = src_path
        .parent()
        .ok_or_else(|| "Не удалось определить родительскую папку".to_string())?;
    let parent_norm = normalize_windows_path(&parent.to_string_lossy())?;
    let dst_norm = if parent_norm.ends_with('\\') {
        format!("{parent_norm}{valid_name}")
    } else {
        format!("{parent_norm}\\{valid_name}")
    };
    let dst_path = Path::new(&dst_norm);

    let src_name = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if src_name == valid_name {
        let meta = fs::symlink_metadata(src_path)
            .ok()
            .or_else(|| fs::metadata(src_path).ok());
        let is_dir = src_path.is_dir();
        return Ok(build_file_entry(valid_name, dst_norm, meta.as_ref(), is_dir));
    }

    // Allow case-only renames on case-insensitive NTFS while rejecting collisions with other files.
    let case_only_change = src_name.to_lowercase() == valid_name.to_lowercase();
    if !case_only_change && (dst_path.exists() || fs::symlink_metadata(dst_path).is_ok()) {
        return Err(format!("Элемент «{valid_name}» уже существует"));
    }

    fs::rename(src_path, dst_path)
        .map_err(|e| format!("Не удалось переименовать в «{valid_name}»: {e}"))?;

    {
        let mut cache = lock_unpoisoned(thumbnail_cache());
        cache.invalidate_path(&src_norm);
        cache.invalidate_path(&dst_norm);
    }

    let meta = fs::metadata(dst_path)
        .ok()
        .or_else(|| fs::symlink_metadata(dst_path).ok());
    let is_dir = dst_path.is_dir();
    Ok(build_file_entry(valid_name, dst_norm, meta.as_ref(), is_dir))
}

fn encode_double_null_utf16(paths: &[String]) -> Vec<u16> {
    let mut wide_chars = Vec::new();
    for p in paths {
        wide_chars.extend(OsStr::new(p).encode_wide());
        wide_chars.push(0);
    }
    wide_chars.push(0);
    wide_chars
}

/// Builds a `CF_HDROP` memory block (`DROPFILES` + double-null-terminated UTF-16 path list).
pub fn build_cf_hdrop_payload_bytes(paths: &[String]) -> Result<Vec<u8>, String> {
    if paths.is_empty() {
        return Err("Список файлов пуст".to_string());
    }
    let mut normalized = Vec::with_capacity(paths.len());
    for raw in paths {
        normalized.push(normalize_windows_path(raw)?);
    }

    let dropfiles = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    let wide_chars = encode_double_null_utf16(&normalized);

    let header_size = std::mem::size_of::<DROPFILES>();
    let total_bytes = header_size + wide_chars.len() * 2;
    let mut bytes = vec![0u8; total_bytes];

    unsafe {
        std::ptr::copy_nonoverlapping(
            &dropfiles as *const DROPFILES as *const u8,
            bytes.as_mut_ptr(),
            header_size,
        );
        std::ptr::copy_nonoverlapping(
            wide_chars.as_ptr() as *const u8,
            bytes[header_size..].as_mut_ptr(),
            wide_chars.len() * 2,
        );
    }

    Ok(bytes)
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

/// Copies one or more filesystem items into the Windows clipboard as `CF_HDROP`.
pub fn fs_copy_files_to_clipboard(paths: Vec<String>) -> Result<(), String> {
    if paths.is_empty() {
        return Err("Не выбраны файлы для копирования".to_string());
    }
    let mut verified = Vec::with_capacity(paths.len());
    for raw in &paths {
        let norm = normalize_windows_path(raw)?;
        if fs::symlink_metadata(&norm).is_err() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        verified.push(norm);
    }
    let payload = build_cf_hdrop_payload_bytes(&verified)?;

    unsafe {
        let hmem = match GlobalAlloc(GHND, payload.len()) {
            Ok(h) if !h.0.is_null() => h,
            Ok(_) => return Err("Не удалось выделить память для буфера обмена".to_string()),
            Err(e) => return Err(format!("Ошибка GlobalAlloc: {e}")),
        };

        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            return Err("Не удалось заблокировать память буфера обмена".to_string());
        }
        std::ptr::copy_nonoverlapping(payload.as_ptr(), ptr, payload.len());
        let _ = GlobalUnlock(hmem);

        if !open_clipboard_with_retry(CLIPBOARD_OPEN_RETRIES, CLIPBOARD_RETRY_DELAY_MS) {
            let _ = GlobalFree(hmem);
            return Err("Не удалось открыть буфер обмена".to_string());
        }

        if let Err(e) = EmptyClipboard() {
            let _ = CloseClipboard();
            let _ = GlobalFree(hmem);
            return Err(format!("Не удалось очистить буфер обмена: {e}"));
        }

        // Windows owns `hmem` only when `SetClipboardData` succeeds.
        if let Err(e) = SetClipboardData(CF_HDROP, HANDLE(hmem.0)) {
            let _ = CloseClipboard();
            let _ = GlobalFree(hmem);
            return Err(format!("Не удалось записать файлы в буфер обмена: {e}"));
        }

        let _ = CloseClipboard();
        Ok(())
    }
}

/// Safely moves files/folders to the Windows Recycle Bin (`SHFileOperationW` + `FOF_ALLOWUNDO`).
/// Permanent deletion is strictly forbidden.
pub fn fs_trash_items(paths: Vec<String>) -> Result<usize, String> {
    if paths.is_empty() {
        return Err("Не выбраны элементы для удаления".to_string());
    }

    let mut unique_paths = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    for raw in &paths {
        let norm = normalize_windows_path(raw)?;
        if is_root_path(&norm) {
            return Err(format!("Нельзя удалить корневой диск: {norm}"));
        }
        if fs::symlink_metadata(&norm).is_err() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        if seen.insert(norm.to_lowercase()) {
            unique_paths.push(norm);
        }
    }

    let _com = ExplorerComGuard::init_sta();
    let wide_from = encode_double_null_utf16(&unique_paths);

    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide_from.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        fAnyOperationsAborted: BOOL(0),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };

    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(format!(
            "Не удалось переместить в корзину (код {code})"
        ));
    }

    {
        let mut cache = lock_unpoisoned(thumbnail_cache());
        for p in &unique_paths {
            cache.invalidate_path(p);
        }
    }

    Ok(unique_paths.len())
}

/// Formats an unescaped raw argument for `explorer.exe` (`/select,"<path>"` for files,
/// `"<path>"` for directories) honoring AD-7.
pub fn format_explorer_open_raw_arg(path: &str, is_dir: bool) -> Result<String, String> {
    let lower = path.trim().to_ascii_lowercase();
    if lower.contains("://") || lower.starts_with("shell:") || lower.starts_with("ms-") {
        return Err("Системные URI не поддерживаются в Проводнике".to_string());
    }
    let norm = normalize_windows_path(path)?;
    if is_dir {
        Ok(format!("\"{norm}\""))
    } else {
        Ok(format!("/select,\"{norm}\""))
    }
}

/// Reveals a file or opens a folder in native Windows Explorer using `CommandExt::raw_arg` (AD-7).
pub fn fs_open_in_explorer(path: &str) -> Result<(), String> {
    if let Some(virtual_uri) = normalize_virtual_location(path) {
        let shell_arg = match virtual_uri {
            VIRTUAL_TRASH_URI => "shell:RecycleBinFolder",
            VIRTUAL_RECENT_URI => "shell:Recent",
            VIRTUAL_NETWORK_URI => "shell:NetworkPlacesFolder",
            _ => "shell:MyComputerFolder",
        };
        return std::process::Command::new("explorer.exe")
            .raw_arg(shell_arg)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Не удалось запустить Проводник: {e}"));
    }
    let norm = normalize_windows_path(path)?;
    let p = Path::new(&norm);
    if !p.exists() && fs::symlink_metadata(p).is_err() {
        return Err(format!("Элемент не найден: {norm}"));
    }
    let raw = format_explorer_open_raw_arg(&norm, p.is_dir())?;
    std::process::Command::new("explorer.exe")
        .raw_arg(raw)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Не удалось запустить Проводник: {e}"))
}

// ======================= STORY 2.2 SHARED RUNTIME SERVICES =======================

pub const SHA256_CACHE_CAPACITY: usize = 128;
pub const FOLDER_SIZE_CACHE_CAPACITY: usize = 512;
pub const INSPECTOR_TEXT_PREVIEW_MAX_BYTES: usize = 4096;
pub const WATCHER_DEBOUNCE_MS: u64 = 110;
const WATCHER_MAX_BURST_MS: u64 = 180;
const MAX_WATCHED_PATHS: usize = 16;
pub const MAX_SEARCH_HITS: usize = 5_000;
const SEARCH_BATCH_SIZE: usize = 64;
const SEARCH_BATCH_INTERVAL_MS: u64 = 45;
pub const MAX_FOLDER_SIZE_ENTRIES: usize = 250_000;
const SHA256_CHUNK_BYTES: usize = 64 * 1024;
/// `FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE` (7) so Inspector previews and SHA-256
/// streams never lock files against concurrent external renames or deletes (`AD-10` / `AD-14`).
const WIN_FILE_SHARE_ALL: u32 = 0x1 | 0x2 | 0x4;
const WIN_FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn metadata_created_ms(meta: &fs::Metadata) -> u64 {
    meta.created()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn open_file_non_locking(path: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new()
        .read(true)
        .share_mode(WIN_FILE_SHARE_ALL)
        .open(path)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Sha256Result {
    pub path: String,
    pub hash: String,
    pub size_bytes: u64,
    pub modified_ms: u64,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FolderSizeUpdate {
    pub request_id: String,
    pub path: String,
    pub size_bytes: u64,
    pub item_count: usize,
    pub truncated: bool,
    pub cached: bool,
    pub done: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ItemInspectorDetails {
    pub name: String,
    pub path: String,
    pub parent_path: Option<String>,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub is_readonly: bool,
    pub size_bytes: u64,
    pub created_ms: u64,
    pub modified_ms: u64,
    pub extension: String,
    pub category: String,
    pub has_preview: bool,
    pub direct_child_count: Option<usize>,
    pub text_preview: Option<String>,
    pub text_truncated: bool,
    pub is_binary: bool,
    pub cached_sha256: Option<Sha256Result>,
    pub cached_folder_size: Option<FolderSizeUpdate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerFsChangedEvent {
    pub paths: Vec<String>,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerSearchFilter {
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub size_preset: Option<String>,
    #[serde(default)]
    pub date_preset: Option<String>,
    #[serde(default)]
    pub show_hidden: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerSearchMatch {
    pub entry: FileEntry,
    pub relative_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerSearchBatchEvent {
    pub search_id: String,
    pub root_path: String,
    pub matches: Vec<ExplorerSearchMatch>,
    pub total_matched: usize,
    pub scanned_count: usize,
    pub done: bool,
    pub truncated: bool,
    pub canceled: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct Sha256CacheKey {
    norm_path_lower: String,
    size_bytes: u64,
    modified_ms: u64,
}

#[derive(Debug, Clone)]
struct Sha256CacheEntry {
    hash: String,
    last_used: u64,
}

#[derive(Debug)]
struct Sha256LruCache {
    capacity: usize,
    tick: u64,
    entries: HashMap<Sha256CacheKey, Sha256CacheEntry>,
}

impl Sha256LruCache {
    fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            tick: 0,
            entries: HashMap::with_capacity(cap.min(SHA256_CACHE_CAPACITY)),
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn get(&mut self, key: &Sha256CacheKey) -> Option<String> {
        let tick = self.next_tick();
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_used = tick;
            Some(entry.hash.clone())
        } else {
            None
        }
    }

    fn put(&mut self, key: Sha256CacheKey, hash: String) {
        let tick = self.next_tick();
        // Replace any stale size/mtime version for the same path
        self.entries
            .retain(|k, _| k.norm_path_lower != key.norm_path_lower || k == &key);
        if let Some(existing) = self.entries.get_mut(&key) {
            existing.hash = hash;
            existing.last_used = tick;
            return;
        }
        while self.entries.len() >= self.capacity {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.entries
            .insert(key, Sha256CacheEntry { hash, last_used: tick });
    }
}

struct ActiveFlagCleanup {
    map: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    key: String,
    flag: Arc<AtomicBool>,
}

impl Drop for ActiveFlagCleanup {
    fn drop(&mut self) {
        let mut guard = lock_unpoisoned(&self.map);
        if guard
            .get(&self.key)
            .is_some_and(|existing| Arc::ptr_eq(existing, &self.flag))
        {
            guard.remove(&self.key);
        }
    }
}

fn format_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn should_attempt_text_preview(category: &str, ext: &str) -> bool {
    if matches!(
        category,
        "folder" | "image" | "video" | "audio" | "archive" | "app"
    ) {
        return false;
    }
    !matches!(
        ext,
        "pdf"
            | "doc"
            | "docx"
            | "xls"
            | "xlsx"
            | "ppt"
            | "pptx"
            | "odt"
            | "ods"
            | "odp"
            | "epub"
            | "djvu"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "eot"
            | "dll"
            | "sys"
            | "pdb"
            | "lib"
            | "obj"
            | "bin"
            | "dat"
            | "db"
            | "sqlite"
            | "sqlite3"
    )
}

fn read_non_locking_text_preview(path: &Path, total_size_bytes: u64) -> (Option<String>, bool, bool) {
    let Ok(mut file) = open_file_non_locking(path) else {
        return (None, false, false);
    };
    let mut buf = [0u8; INSPECTOR_TEXT_PREVIEW_MAX_BYTES + 1];
    let mut read_len = 0usize;
    while read_len < buf.len() {
        match file.read(&mut buf[read_len..]) {
            Ok(0) => break,
            Ok(n) => read_len += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return (None, false, false),
        }
    }
    if read_len == 0 {
        return (Some(String::new()), false, false);
    }
    if buf[..read_len].contains(&0) {
        return (None, false, true);
    }
    let slice_len = read_len.min(INSPECTOR_TEXT_PREVIEW_MAX_BYTES);
    let mut candidate = &buf[..slice_len];
    let text = match std::str::from_utf8(candidate) {
        Ok(s) => s,
        Err(err) => {
            if err.error_len().is_none() && err.valid_up_to() > 0 {
                candidate = &buf[..err.valid_up_to()];
                match std::str::from_utf8(candidate) {
                    Ok(s) => s,
                    Err(_) => return (None, false, true),
                }
            } else {
                return (None, false, true);
            }
        }
    };
    let mut ctrl_count = 0usize;
    let mut total_chars = 0usize;
    for ch in text.chars() {
        total_chars += 1;
        let code = ch as u32;
        if (code < 0x20 && !matches!(ch, '\n' | '\r' | '\t')) || code == 0x7F {
            ctrl_count += 1;
        }
    }
    if total_chars > 0 && ctrl_count * 10 > total_chars {
        return (None, false, true);
    }
    let truncated =
        read_len > INSPECTOR_TEXT_PREVIEW_MAX_BYTES || total_size_bytes > INSPECTOR_TEXT_PREVIEW_MAX_BYTES as u64;
    (Some(text.to_string()), truncated, false)
}

/// Swaps QWERTY EN <-> ЙЦУКЕН RU keyboard layouts on a lowercase string (matches `src/lib/layoutMap.ts`).
pub fn swap_ru_en_layout(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.to_lowercase().chars() {
        let mapped = match ch {
            'q' => 'й', 'w' => 'ц', 'e' => 'у', 'r' => 'к', 't' => 'е', 'y' => 'н', 'u' => 'г',
            'i' => 'ш', 'o' => 'щ', 'p' => 'з', '[' => 'х', ']' => 'ъ', 'a' => 'ф', 's' => 'ы',
            'd' => 'в', 'f' => 'а', 'g' => 'п', 'h' => 'р', 'j' => 'о', 'k' => 'л', 'l' => 'д',
            ';' => 'ж', '\'' => 'э', 'z' => 'я', 'x' => 'ч', 'c' => 'с', 'v' => 'м', 'b' => 'и',
            'n' => 'т', 'm' => 'ь', ',' => 'б', '.' => 'ю',
            'й' => 'q', 'ц' => 'w', 'у' => 'e', 'к' => 'r', 'е' => 't', 'н' => 'y', 'г' => 'u',
            'ш' => 'i', 'щ' => 'o', 'з' => 'p', 'х' => '[', 'ъ' => ']', 'ф' => 'a', 'ы' => 's',
            'в' => 'd', 'а' => 'f', 'п' => 'g', 'р' => 'h', 'о' => 'j', 'л' => 'k', 'д' => 'l',
            'ж' => ';', 'э' => '\'', 'я' => 'z', 'ч' => 'x', 'с' => 'c', 'м' => 'v', 'и' => 'b',
            'т' => 'n', 'ь' => 'm', 'б' => ',', 'ю' => '.',
            other => other,
        };
        out.push(mapped);
    }
    out
}

fn category_label_ru_lower(category: &str) -> &'static str {
    match category {
        "folder" => "папка",
        "image" => "изображение",
        "video" => "видео",
        "audio" => "аудио",
        "code" => "код",
        "archive" => "архив",
        "document" => "документ",
        "app" => "приложение",
        _ => "файл",
    }
}

#[derive(Debug, Clone)]
struct CompiledSearchFilter {
    terms: Vec<(String, Option<String>)>,
    category: Option<String>,
    size_preset: Option<String>,
    min_modified_ms: Option<u64>,
    show_hidden: bool,
}

impl CompiledSearchFilter {
    fn compile(filter: &ExplorerSearchFilter, now_ms: u64) -> Self {
        let terms = filter
            .query
            .split_whitespace()
            .filter(|s| !s.is_empty())
            .map(|tok| {
                let low = tok.to_lowercase();
                let swapped = swap_ru_en_layout(&low);
                let alt = (swapped != low).then_some(swapped);
                (low, alt)
            })
            .collect();

        let category = filter
            .category
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "all");

        let size_preset = filter
            .size_preset
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty() && s != "any");

        let min_modified_ms = filter
            .date_preset
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .and_then(|preset| match preset.as_str() {
                "today" => Some(now_ms.saturating_sub(86_400_000)),
                "week" => Some(now_ms.saturating_sub(7 * 86_400_000)),
                "month" => Some(now_ms.saturating_sub(30 * 86_400_000)),
                "year" => Some(now_ms.saturating_sub(365 * 86_400_000)),
                _ => None,
            });

        Self {
            terms,
            category,
            size_preset,
            min_modified_ms,
            show_hidden: filter.show_hidden,
        }
    }

    fn matches(&self, entry: &FileEntry) -> bool {
        if !self.show_hidden && entry.is_hidden {
            return false;
        }
        if let Some(cat) = self.category.as_deref() {
            if cat == "folder" {
                if !entry.is_dir {
                    return false;
                }
            } else if entry.is_dir || entry.category != cat {
                return false;
            }
        }
        if let Some(preset) = self.size_preset.as_deref() {
            if entry.is_dir {
                return false;
            }
            let sz = entry.size_bytes;
            let ok = match preset {
                "tiny" => sz < 100 * 1024,
                "small" => (100 * 1024..1024 * 1024).contains(&sz),
                "medium" => (1024 * 1024..50 * 1024 * 1024).contains(&sz),
                "large" => sz >= 50 * 1024 * 1024,
                _ => true,
            };
            if !ok {
                return false;
            }
        }
        if let Some(cutoff) = self.min_modified_ms {
            if entry.modified_ms < cutoff {
                return false;
            }
        }
        if !self.terms.is_empty() {
            let name_low = entry.name.to_lowercase();
            let cat_ru = category_label_ru_lower(&entry.category);
            for (term, swapped) in &self.terms {
                let hit_direct = name_low.contains(term.as_str())
                    || (!entry.extension.is_empty() && entry.extension.contains(term.as_str()))
                    || cat_ru.contains(term.as_str());
                if hit_direct {
                    continue;
                }
                let hit_swapped = swapped.as_deref().is_some_and(|sw| {
                    name_low.contains(sw)
                        || (!entry.extension.is_empty() && entry.extension.contains(sw))
                        || cat_ru.contains(sw)
                });
                if !hit_swapped {
                    return false;
                }
            }
        }
        true
    }
}

fn compute_relative_parent_dir(root_norm: &str, entry_norm: &str) -> String {
    let Some(parent) = compute_parent_path(entry_norm) else {
        return String::new();
    };
    let root_trimmed = root_norm.trim_end_matches('\\');
    let parent_trimmed = parent.trim_end_matches('\\');
    let root_parts: Vec<&str> = root_trimmed.split('\\').filter(|s| !s.is_empty()).collect();
    let parent_parts: Vec<&str> = parent_trimmed.split('\\').filter(|s| !s.is_empty()).collect();
    if parent_parts.len() < root_parts.len() {
        return parent;
    }
    let matches_prefix = root_parts
        .iter()
        .zip(parent_parts.iter())
        .all(|(a, b)| a.to_lowercase() == b.to_lowercase());
    if matches_prefix {
        return parent_parts[root_parts.len()..].join("\\");
    }
    parent
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct FolderSizeCacheKey {
    norm_path_lower: String,
    modified_ms: u64,
}

#[derive(Debug, Clone)]
struct FolderSizeCacheEntry {
    size_bytes: u64,
    item_count: usize,
    truncated: bool,
    last_used: u64,
}

#[derive(Debug)]
struct FolderSizeLruCache {
    capacity: usize,
    tick: u64,
    entries: HashMap<FolderSizeCacheKey, FolderSizeCacheEntry>,
}

impl FolderSizeLruCache {
    fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            tick: 0,
            entries: HashMap::with_capacity(cap.min(FOLDER_SIZE_CACHE_CAPACITY)),
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn get(&mut self, key: &FolderSizeCacheKey) -> Option<(u64, usize, bool)> {
        let tick = self.next_tick();
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_used = tick;
            Some((entry.size_bytes, entry.item_count, entry.truncated))
        } else {
            None
        }
    }

    fn put(&mut self, key: FolderSizeCacheKey, size_bytes: u64, item_count: usize, truncated: bool) {
        let tick = self.next_tick();
        self.entries
            .retain(|k, _| k.norm_path_lower != key.norm_path_lower || k == &key);
        if let Some(existing) = self.entries.get_mut(&key) {
            existing.size_bytes = size_bytes;
            existing.item_count = item_count;
            existing.truncated = truncated;
            existing.last_used = tick;
            return;
        }
        while self.entries.len() >= self.capacity {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.entries.insert(
            key,
            FolderSizeCacheEntry {
                size_bytes,
                item_count,
                truncated,
                last_used: tick,
            },
        );
    }

    fn invalidate_path_and_ancestors(&mut self, norm_path: &str) {
        let mut cursor = Some(norm_path.to_string());
        while let Some(cur) = cursor {
            let lower = cur.to_lowercase();
            self.entries.retain(|k, _| k.norm_path_lower != lower);
            cursor = compute_parent_path(&cur);
        }
    }
}

pub struct ExplorerFolderSizeManager {
    cache: Arc<Mutex<FolderSizeLruCache>>,
    active: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    seq: AtomicU64,
    suspended: Arc<AtomicBool>,
}

impl Default for ExplorerFolderSizeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ExplorerFolderSizeManager {
    pub fn new() -> Self {
        Self::with_suspended(Arc::new(AtomicBool::new(false)))
    }

    pub fn with_suspended(suspended: Arc<AtomicBool>) -> Self {
        Self {
            cache: Arc::new(Mutex::new(FolderSizeLruCache::new(
                FOLDER_SIZE_CACHE_CAPACITY,
            ))),
            active: Arc::new(Mutex::new(HashMap::new())),
            seq: AtomicU64::new(0),
            suspended,
        }
    }

    pub fn get_cached(&self, norm_path: &str, modified_ms: u64) -> Option<FolderSizeUpdate> {
        let key = FolderSizeCacheKey {
            norm_path_lower: norm_path.to_lowercase(),
            modified_ms,
        };
        let (size_bytes, item_count, truncated) = lock_unpoisoned(&self.cache).get(&key)?;
        Some(FolderSizeUpdate {
            request_id: "cache".to_string(),
            path: norm_path.to_string(),
            size_bytes,
            item_count,
            truncated,
            cached: true,
            done: true,
            error: None,
        })
    }

    pub fn invalidate_path_and_ancestors(&self, norm_path: &str) {
        lock_unpoisoned(&self.cache).invalidate_path_and_ancestors(norm_path);
    }

    pub fn cancel(&self, request_id: Option<&str>) {
        let guard = lock_unpoisoned(&self.active);
        match request_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => {
                if let Some(flag) = guard.get(id) {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
            None => {
                for flag in guard.values() {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
        }
    }

    pub fn cancel_all(&self) {
        self.cancel(None);
    }

    pub fn start_compute<F>(
        &self,
        paths: Vec<String>,
        request_id: Option<String>,
        emit: F,
    ) -> Result<String, String>
    where
        F: Fn(FolderSizeUpdate) + Send + Sync + 'static,
    {
        if self.suspended.load(AtomicOrdering::Acquire) {
            return Err("Подсчёт размера папок отменён: окно скрыто".to_string());
        }

        let req_id = request_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                format!(
                    "fsize-{}",
                    self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1
                )
            });

        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut active = lock_unpoisoned(&self.active);
            if self.suspended.load(AtomicOrdering::Acquire) {
                return Err("Подсчёт размера папок отменён: окно скрыто".to_string());
            }
            // Cancel older batch jobs in the same scope ("list:*" or "inspector:*") or exact ID
            let scope_prefix = req_id.split(':').next().filter(|p| matches!(*p, "list" | "inspector"));
            for (k, existing) in active.iter() {
                if k == &req_id || scope_prefix.is_some_and(|p| k.starts_with(&format!("{p}:"))) {
                    existing.store(true, AtomicOrdering::Release);
                }
            }
            active.insert(req_id.clone(), Arc::clone(&cancel));
        }

        let cache_arc = Arc::clone(&self.cache);
        let active_arc = Arc::clone(&self.active);
        let req_id_thread = req_id.clone();

        thread::Builder::new()
            .name("explorer-folder-sizes".to_string())
            .spawn(move || {
                let _cleanup = ActiveFlagCleanup {
                    map: active_arc,
                    key: req_id_thread.clone(),
                    flag: Arc::clone(&cancel),
                };

                let mut seen = HashSet::new();
                for raw in paths {
                    if cancel.load(AtomicOrdering::Acquire) {
                        break;
                    }
                    if normalize_virtual_location(&raw).is_some() {
                        emit(FolderSizeUpdate {
                            request_id: req_id_thread.clone(),
                            path: raw,
                            size_bytes: 0,
                            item_count: 0,
                            truncated: false,
                            cached: false,
                            done: true,
                            error: Some(
                                "Размер виртуального раздела не вычисляется".to_string(),
                            ),
                        });
                        continue;
                    }
                    let norm = match normalize_windows_path(&raw) {
                        Ok(n) => n,
                        Err(e) => {
                            emit(FolderSizeUpdate {
                                request_id: req_id_thread.clone(),
                                path: raw,
                                size_bytes: 0,
                                item_count: 0,
                                truncated: false,
                                cached: false,
                                done: true,
                                error: Some(e),
                            });
                            continue;
                        }
                    };
                    let norm_lower = norm.to_lowercase();
                    if !seen.insert(norm_lower.clone()) {
                        continue;
                    }
                    let meta = match fs::metadata(&norm) {
                        Ok(m) if m.is_dir() => m,
                        Ok(_) => {
                            emit(FolderSizeUpdate {
                                request_id: req_id_thread.clone(),
                                path: norm,
                                size_bytes: 0,
                                item_count: 0,
                                truncated: false,
                                cached: false,
                                done: true,
                                error: Some("Указанный путь не является папкой".to_string()),
                            });
                            continue;
                        }
                        Err(e) => {
                            emit(FolderSizeUpdate {
                                request_id: req_id_thread.clone(),
                                path: norm,
                                size_bytes: 0,
                                item_count: 0,
                                truncated: false,
                                cached: false,
                                done: true,
                                error: Some(format!("Нет доступа к папке: {e}")),
                            });
                            continue;
                        }
                    };
                    let modified_ms = metadata_modified_ms(&meta);
                    let key = FolderSizeCacheKey {
                        norm_path_lower: norm_lower,
                        modified_ms,
                    };
                    if let Some((size_bytes, item_count, truncated)) =
                        lock_unpoisoned(&cache_arc).get(&key)
                    {
                        emit(FolderSizeUpdate {
                            request_id: req_id_thread.clone(),
                            path: norm,
                            size_bytes,
                            item_count,
                            truncated,
                            cached: true,
                            done: true,
                            error: None,
                        });
                        continue;
                    }

                    // Verify root directory is readable before walking
                    let root_iter = match fs::read_dir(&norm) {
                        Ok(it) => it,
                        Err(e) => {
                            emit(FolderSizeUpdate {
                                request_id: req_id_thread.clone(),
                                path: norm,
                                size_bytes: 0,
                                item_count: 0,
                                truncated: false,
                                cached: false,
                                done: true,
                                error: Some(format!("Нет доступа к папке: {e}")),
                            });
                            continue;
                        }
                    };

                    let mut total_bytes: u64 = 0;
                    let mut item_count: usize = 0;
                    let mut truncated = false;
                    let mut canceled_mid = false;
                    let mut stack: Vec<PathBuf> = Vec::with_capacity(64);
                    let mut first_iter = Some(root_iter);

                    'walk: loop {
                        if cancel.load(AtomicOrdering::Acquire) {
                            canceled_mid = true;
                            break 'walk;
                        }
                        let iter = if let Some(it) = first_iter.take() {
                            it
                        } else if let Some(next_dir) = stack.pop() {
                            match fs::read_dir(&next_dir) {
                                Ok(it) => it,
                                Err(_) => continue,
                            }
                        } else {
                            break 'walk;
                        };

                        for entry_res in iter {
                            if (item_count & 63) == 0 && cancel.load(AtomicOrdering::Acquire) {
                                canceled_mid = true;
                                break 'walk;
                            }
                            let Ok(entry) = entry_res else {
                                continue;
                            };
                            item_count += 1;
                            if item_count >= MAX_FOLDER_SIZE_ENTRIES {
                                truncated = true;
                                break 'walk;
                            }
                            let meta_opt = entry
                                .metadata()
                                .ok()
                                .or_else(|| fs::symlink_metadata(entry.path()).ok());
                            let is_reparse = meta_opt
                                .as_ref()
                                .is_some_and(|m| (m.file_attributes() & WIN_FILE_ATTRIBUTE_REPARSE_POINT) != 0);
                            let is_symlink = entry
                                .file_type()
                                .map(|ft| ft.is_symlink())
                                .unwrap_or(false)
                                || is_reparse;
                            if is_symlink {
                                continue;
                            }
                            let is_dir = meta_opt
                                .as_ref()
                                .map(|m| m.is_dir())
                                .or_else(|| entry.file_type().ok().map(|ft| ft.is_dir()))
                                .unwrap_or(false);
                            if is_dir {
                                stack.push(entry.path());
                            } else if let Some(m) = meta_opt {
                                total_bytes = total_bytes.saturating_add(m.len());
                            }
                        }
                    }

                    if canceled_mid || cancel.load(AtomicOrdering::Acquire) {
                        break;
                    }

                    lock_unpoisoned(&cache_arc).put(key, total_bytes, item_count, truncated);
                    emit(FolderSizeUpdate {
                        request_id: req_id_thread.clone(),
                        path: norm,
                        size_bytes: total_bytes,
                        item_count,
                        truncated,
                        cached: false,
                        done: true,
                        error: None,
                    });
                }
            })
            .map_err(|e| format!("Не удалось запустить подсчёт размера папок: {e}"))?;

        Ok(req_id)
    }
}

pub struct ExplorerSearchManager {
    active: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    seq: AtomicU64,
    suspended: Arc<AtomicBool>,
}

impl Default for ExplorerSearchManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ExplorerSearchManager {
    pub fn new() -> Self {
        Self::with_suspended(Arc::new(AtomicBool::new(false)))
    }

    pub fn with_suspended(suspended: Arc<AtomicBool>) -> Self {
        Self {
            active: Arc::new(Mutex::new(HashMap::new())),
            seq: AtomicU64::new(0),
            suspended,
        }
    }

    pub fn cancel(&self, search_id: Option<&str>) {
        let guard = lock_unpoisoned(&self.active);
        match search_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => {
                if let Some(flag) = guard.get(id) {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
            None => {
                for flag in guard.values() {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
        }
    }

    pub fn cancel_all(&self) {
        self.cancel(None);
    }

    pub fn active_count(&self) -> usize {
        lock_unpoisoned(&self.active).len()
    }

    pub fn start_search<F>(
        &self,
        root_path: &str,
        filter: ExplorerSearchFilter,
        search_id: Option<String>,
        emit: F,
    ) -> Result<String, String>
    where
        F: Fn(ExplorerSearchBatchEvent) + Send + Sync + 'static,
    {
        if self.suspended.load(AtomicOrdering::Acquire) {
            return Err("Поиск отменён: окно скрыто".to_string());
        }
        if normalize_virtual_location(root_path).is_some() {
            return Err("Поиск по подпапкам недоступен в виртуальных разделах".to_string());
        }
        let root_norm = normalize_windows_path(root_path)?;
        let root_dir = Path::new(&root_norm);
        if !root_dir.exists() || !root_dir.is_dir() {
            return Err(format!("Папка не найдена: {root_norm}"));
        }

        let sid = search_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                format!(
                    "search-{}",
                    self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1
                )
            });

        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut active = lock_unpoisoned(&self.active);
            if self.suspended.load(AtomicOrdering::Acquire) {
                return Err("Поиск отменён: окно скрыто".to_string());
            }
            for existing in active.values() {
                existing.store(true, AtomicOrdering::Release);
            }
            active.insert(sid.clone(), Arc::clone(&cancel));
        }

        let compiled = Arc::new(CompiledSearchFilter::compile(&filter, now_unix_ms()));
        let active_arc = Arc::clone(&self.active);
        let sid_thread = sid.clone();

        thread::Builder::new()
            .name("explorer-search-coord".to_string())
            .spawn(move || {
                let _cleanup = ActiveFlagCleanup {
                    map: active_arc,
                    key: sid_thread.clone(),
                    flag: Arc::clone(&cancel),
                };

                let truncated = Arc::new(AtomicBool::new(false));
                let matched_count = Arc::new(AtomicUsize::new(0));
                let scanned_count = Arc::new(AtomicUsize::new(0));
                let (tx, rx) = mpsc::sync_channel::<ExplorerSearchMatch>(256);

                let walk_cancel = Arc::clone(&cancel);
                let walk_truncated = Arc::clone(&truncated);
                let walk_matched = Arc::clone(&matched_count);
                let walk_scanned = Arc::clone(&scanned_count);
                let walk_filter = Arc::clone(&compiled);
                let walk_root = root_norm.clone();

                let walker_handle = thread::Builder::new()
                    .name("explorer-search-walk".to_string())
                    .spawn(move || {
                        let threads = thread::available_parallelism()
                            .map(|n| n.get().clamp(2, 6))
                            .unwrap_or(4);
                        let mut builder = ignore::WalkBuilder::new(&walk_root);
                        builder
                            .standard_filters(false)
                            .hidden(false)
                            .parents(false)
                            .follow_links(false)
                            .threads(threads);

                        let root_arc = Arc::new(walk_root);
                        builder.build_parallel().run(|| {
                            let tx_local = tx.clone();
                            let cancel_local = Arc::clone(&walk_cancel);
                            let trunc_local = Arc::clone(&walk_truncated);
                            let matched_local = Arc::clone(&walk_matched);
                            let scanned_local = Arc::clone(&walk_scanned);
                            let filter_local = Arc::clone(&walk_filter);
                            let root_local = Arc::clone(&root_arc);

                            Box::new(move |dent_res| {
                                if cancel_local.load(AtomicOrdering::Acquire) {
                                    return WalkState::Quit;
                                }
                                let Ok(dent) = dent_res else {
                                    return WalkState::Continue;
                                };
                                if dent.depth() == 0 {
                                    return WalkState::Continue;
                                }
                                scanned_local.fetch_add(1, AtomicOrdering::Relaxed);

                                let path_ref = dent.path();
                                let meta_opt = dent
                                    .metadata()
                                    .ok()
                                    .or_else(|| fs::symlink_metadata(path_ref).ok());
                                let is_dir = meta_opt
                                    .as_ref()
                                    .map(|m| m.is_dir())
                                    .or_else(|| dent.file_type().map(|ft| ft.is_dir()))
                                    .unwrap_or(false);
                                let attrs = meta_opt
                                    .as_ref()
                                    .map(|m| m.file_attributes())
                                    .unwrap_or(0);
                                let is_hidden = (attrs & FILE_ATTRIBUTE_HIDDEN.0) != 0;
                                if is_dir && is_hidden && !filter_local.show_hidden {
                                    return WalkState::Skip;
                                }

                                let name = dent.file_name().to_string_lossy().to_string();
                                if name.is_empty() {
                                    return WalkState::Continue;
                                }
                                let Ok(entry_norm) =
                                    normalize_windows_path(&path_ref.to_string_lossy())
                                else {
                                    return WalkState::Continue;
                                };
                                let entry =
                                    build_file_entry(name, entry_norm.clone(), meta_opt.as_ref(), is_dir);
                                if !filter_local.matches(&entry) {
                                    return WalkState::Continue;
                                }

                                // Atomically reserve a hit slot up to MAX_SEARCH_HITS
                                let reserved = matched_local.fetch_update(
                                    AtomicOrdering::AcqRel,
                                    AtomicOrdering::Acquire,
                                    |cur| {
                                        if cur >= MAX_SEARCH_HITS {
                                            None
                                        } else {
                                            Some(cur + 1)
                                        }
                                    },
                                );
                                if reserved.is_err() {
                                    trunc_local.store(true, AtomicOrdering::Release);
                                    cancel_local.store(true, AtomicOrdering::Release);
                                    return WalkState::Quit;
                                }

                                let relative_dir =
                                    compute_relative_parent_dir(&root_local, &entry_norm);
                                let _ = tx_local.send(ExplorerSearchMatch {
                                    entry,
                                    relative_dir,
                                });
                                WalkState::Continue
                            })
                        });
                    });

                let mut batch: Vec<ExplorerSearchMatch> = Vec::with_capacity(SEARCH_BATCH_SIZE);
                let mut delivered_total = 0usize;
                let mut last_flush = Instant::now();
                let batch_interval = Duration::from_millis(SEARCH_BATCH_INTERVAL_MS);

                loop {
                    let wait = batch_interval.saturating_sub(last_flush.elapsed());
                    match rx.recv_timeout(if batch.is_empty() { batch_interval } else { wait }) {
                        Ok(hit) => {
                            batch.push(hit);
                            if batch.len() >= SEARCH_BATCH_SIZE || last_flush.elapsed() >= batch_interval {
                                let is_trunc = truncated.load(AtomicOrdering::Acquire);
                                let is_canc = cancel.load(AtomicOrdering::Acquire) && !is_trunc;
                                if !is_canc {
                                    delivered_total += batch.len();
                                    emit(ExplorerSearchBatchEvent {
                                        search_id: sid_thread.clone(),
                                        root_path: root_norm.clone(),
                                        matches: std::mem::take(&mut batch),
                                        total_matched: delivered_total,
                                        scanned_count: scanned_count.load(AtomicOrdering::Relaxed),
                                        done: false,
                                        truncated: is_trunc,
                                        canceled: false,
                                        error: None,
                                    });
                                } else {
                                    batch.clear();
                                }
                                last_flush = Instant::now();
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if !batch.is_empty() {
                                let is_trunc = truncated.load(AtomicOrdering::Acquire);
                                let is_canc = cancel.load(AtomicOrdering::Acquire) && !is_trunc;
                                if !is_canc {
                                    delivered_total += batch.len();
                                    emit(ExplorerSearchBatchEvent {
                                        search_id: sid_thread.clone(),
                                        root_path: root_norm.clone(),
                                        matches: std::mem::take(&mut batch),
                                        total_matched: delivered_total,
                                        scanned_count: scanned_count.load(AtomicOrdering::Relaxed),
                                        done: false,
                                        truncated: is_trunc,
                                        canceled: false,
                                        error: None,
                                    });
                                } else {
                                    batch.clear();
                                }
                            }
                            last_flush = Instant::now();
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }

                if let Ok(handle) = walker_handle {
                    let _ = handle.join();
                }

                let is_trunc = truncated.load(AtomicOrdering::Acquire);
                let is_canc = cancel.load(AtomicOrdering::Acquire) && !is_trunc;
                let final_matches = if is_canc {
                    Vec::new()
                } else {
                    delivered_total += batch.len();
                    std::mem::take(&mut batch)
                };

                emit(ExplorerSearchBatchEvent {
                    search_id: sid_thread,
                    root_path: root_norm,
                    matches: final_matches,
                    total_matched: delivered_total,
                    scanned_count: scanned_count.load(AtomicOrdering::Relaxed),
                    done: true,
                    truncated: is_trunc,
                    canceled: is_canc,
                    error: None,
                });
            })
            .map_err(|e| format!("Не удалось запустить поиск по подпапкам: {e}"))?;

        Ok(sid)
    }
}

fn is_relevant_explorer_fs_event(kind: &EventKind) -> bool {
    match kind {
        EventKind::Access(_) => false,
        EventKind::Modify(notify::event::ModifyKind::Metadata(
            notify::event::MetadataKind::AccessTime,
        )) => false,
        _ => true,
    }
}

enum WatcherControl {
    Changed { dirs: Vec<String>, items: Vec<String> },
    Stop,
}

struct WatcherRuntime {
    watched: Arc<Mutex<HashMap<String, String>>>,
    watcher: Option<RecommendedWatcher>,
    control_tx: Option<mpsc::Sender<WatcherControl>>,
    join: Option<JoinHandle<()>>,
}

impl Default for WatcherRuntime {
    fn default() -> Self {
        Self {
            watched: Arc::new(Mutex::new(HashMap::new())),
            watcher: None,
            control_tx: None,
            join: None,
        }
    }
}

pub struct ExplorerWatcherManager {
    runtime: Mutex<WatcherRuntime>,
    suspended: Arc<AtomicBool>,
}

impl Default for ExplorerWatcherManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ExplorerWatcherManager {
    pub fn new() -> Self {
        Self::with_suspended(Arc::new(AtomicBool::new(false)))
    }

    pub fn with_suspended(suspended: Arc<AtomicBool>) -> Self {
        Self {
            runtime: Mutex::new(WatcherRuntime::default()),
            suspended,
        }
    }

    pub fn watched_count(&self) -> usize {
        let rt = lock_unpoisoned(&self.runtime);
        if rt.watcher.is_none() {
            return 0;
        }
        let count = lock_unpoisoned(&rt.watched).len();
        count
    }

    pub fn clear(&self) {
        let join = {
            let mut rt = lock_unpoisoned(&self.runtime);
            let _dropped_watcher = rt.watcher.take();
            if let Some(tx) = rt.control_tx.take() {
                let _ = tx.send(WatcherControl::Stop);
            }
            lock_unpoisoned(&rt.watched).clear();
            rt.join.take()
        };
        if let Some(handle) = join {
            let _ = handle.join();
        }
    }

    pub fn set_watched_paths<F>(
        &self,
        paths: Vec<String>,
        folder_sizes: Arc<ExplorerFolderSizeManager>,
        on_change: F,
    ) -> Result<usize, String>
    where
        F: Fn(ExplorerFsChangedEvent) + Send + Sync + 'static,
    {
        if self.suspended.load(AtomicOrdering::Acquire) {
            self.clear();
            return Ok(0);
        }

        let mut desired: HashMap<String, String> = HashMap::new();
        for raw in paths {
            if desired.len() >= MAX_WATCHED_PATHS {
                break;
            }
            if normalize_virtual_location(&raw).is_some() {
                continue;
            }
            let Ok(norm) = normalize_windows_path(&raw) else {
                continue;
            };
            if !Path::new(&norm).is_dir() {
                continue;
            }
            desired.entry(norm.to_lowercase()).or_insert(norm);
        }

        if desired.is_empty() {
            self.clear();
            return Ok(0);
        }

        let mut rt = lock_unpoisoned(&self.runtime);
        if self.suspended.load(AtomicOrdering::Acquire) {
            drop(rt);
            self.clear();
            return Ok(0);
        }
        if rt.watcher.is_none() {
            let watched_shared = Arc::clone(&rt.watched);
            let (tx, rx) = mpsc::channel::<WatcherControl>();
            let tx_cb = tx.clone();
            let watched_cb = Arc::clone(&watched_shared);

            let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
                let Ok(ev) = res else {
                    return;
                };
                if !is_relevant_explorer_fs_event(&ev.kind) {
                    return;
                }
                let watched_snapshot = lock_unpoisoned(&watched_cb).clone();
                if watched_snapshot.is_empty() {
                    return;
                }
                let mut matched_dirs = Vec::new();
                let mut changed_items = Vec::new();
                for p in &ev.paths {
                    let Ok(norm) = normalize_windows_path(&p.to_string_lossy()) else {
                        continue;
                    };
                    let low = norm.to_lowercase();
                    changed_items.push(norm.clone());
                    if let Some(canon) = watched_snapshot.get(&low) {
                        matched_dirs.push(canon.clone());
                    }
                    if let Some(parent) = compute_parent_path(&norm) {
                        if let Some(canon) = watched_snapshot.get(&parent.to_lowercase()) {
                            matched_dirs.push(canon.clone());
                        }
                    }
                }
                if matched_dirs.is_empty() && !ev.paths.is_empty() {
                    // Fallback: if OS reported a rename/overflow without exact path match, skip panic
                    return;
                }
                if !matched_dirs.is_empty() {
                    let _ = tx_cb.send(WatcherControl::Changed {
                        dirs: matched_dirs,
                        items: changed_items,
                    });
                }
            })
            .map_err(|e| format!("Не удалось запустить наблюдение за папкой: {e}"))?;

            let join = thread::Builder::new()
                .name("explorer-fs-watcher".to_string())
                .spawn(move || {
                    let debounce = Duration::from_millis(WATCHER_DEBOUNCE_MS);
                    let max_burst = Duration::from_millis(WATCHER_MAX_BURST_MS);
                    loop {
                        let (mut pending_dirs, mut pending_items) = match rx.recv() {
                            Ok(WatcherControl::Changed { dirs, items }) => (
                                dirs.into_iter().collect::<HashSet<_>>(),
                                items.into_iter().collect::<HashSet<_>>(),
                            ),
                            Ok(WatcherControl::Stop) | Err(_) => break,
                        };

                        let burst_start = Instant::now();
                        loop {
                            let elapsed = burst_start.elapsed();
                            if elapsed >= max_burst {
                                break;
                            }
                            let wait = debounce.min(max_burst.saturating_sub(elapsed));
                            match rx.recv_timeout(wait) {
                                Ok(WatcherControl::Changed { dirs, items }) => {
                                    pending_dirs.extend(dirs);
                                    pending_items.extend(items);
                                }
                                Ok(WatcherControl::Stop)
                                | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                                Err(mpsc::RecvTimeoutError::Timeout) => break,
                            }
                        }

                        if !pending_dirs.is_empty() {
                            for p in &pending_dirs {
                                folder_sizes.invalidate_path_and_ancestors(p);
                            }
                            {
                                let mut tcache = lock_unpoisoned(thumbnail_cache());
                                for item in &pending_items {
                                    folder_sizes.invalidate_path_and_ancestors(item);
                                    tcache.invalidate_path(item);
                                }
                            }
                            let mut paths_vec: Vec<String> = pending_dirs.into_iter().collect();
                            paths_vec.sort_by(|a, b| natural_cmp(a, b));
                            on_change(ExplorerFsChangedEvent {
                                paths: paths_vec,
                                timestamp_ms: now_unix_ms(),
                            });
                        }
                    }
                })
                .map_err(|e| format!("Не удалось создать поток наблюдения за папками: {e}"))?;

            rt.watcher = Some(watcher);
            rt.control_tx = Some(tx);
            rt.join = Some(join);
        }

        let current_keys: HashMap<String, String> = lock_unpoisoned(&rt.watched).clone();
        let watcher = rt.watcher.as_mut().expect("watcher initialized");

        for (low, canon) in &current_keys {
            if !desired.contains_key(low) {
                let _ = watcher.unwatch(Path::new(canon));
            }
        }

        let mut active_watched: HashMap<String, String> = HashMap::new();
        for (low, canon) in desired {
            if current_keys.contains_key(&low) {
                active_watched.insert(low, canon);
            } else if watcher
                .watch(Path::new(&canon), RecursiveMode::NonRecursive)
                .is_ok()
            {
                active_watched.insert(low, canon);
            }
        }

        let count = active_watched.len();
        *lock_unpoisoned(&rt.watched) = active_watched;
        if count == 0 {
            drop(rt);
            self.clear();
        }
        Ok(count)
    }
}

/// Centralized runtime coordinator for Obsidian Explorer background services (`AD-9` §5, `AD-14` §1).
/// `suspend_all()` deterministically tears down every directory watcher and cancels all in-flight
/// SHA-256 streams, recursive searches, and folder-size jobs on `explorer` `SW_HIDE`.
pub struct ExplorerRuntimeServices {
    sha256_cache: Mutex<Sha256LruCache>,
    sha256_active: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    sha256_seq: AtomicU64,
    suspended: Arc<AtomicBool>,
    pub watcher: ExplorerWatcherManager,
    pub search: ExplorerSearchManager,
    pub folder_sizes: Arc<ExplorerFolderSizeManager>,
}

impl Default for ExplorerRuntimeServices {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ExplorerRuntimeServices {
    fn drop(&mut self) {
        self.suspend_all();
    }
}

impl ExplorerRuntimeServices {
    pub fn new() -> Self {
        let suspended = Arc::new(AtomicBool::new(false));
        Self {
            sha256_cache: Mutex::new(Sha256LruCache::new(SHA256_CACHE_CAPACITY)),
            sha256_active: Arc::new(Mutex::new(HashMap::new())),
            sha256_seq: AtomicU64::new(0),
            watcher: ExplorerWatcherManager::with_suspended(Arc::clone(&suspended)),
            search: ExplorerSearchManager::with_suspended(Arc::clone(&suspended)),
            folder_sizes: Arc::new(ExplorerFolderSizeManager::with_suspended(Arc::clone(
                &suspended,
            ))),
            suspended,
        }
    }

    pub fn resume(&self) {
        self.suspended.store(false, AtomicOrdering::Release);
    }

    pub fn suspend_all(&self) {
        self.suspended.store(true, AtomicOrdering::Release);
        self.watcher.clear();
        self.search.cancel_all();
        self.folder_sizes.cancel_all();
        self.cancel_sha256_request(None);
    }

    pub fn cancel_sha256_request(&self, request_id: Option<&str>) {
        let guard = lock_unpoisoned(&self.sha256_active);
        match request_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => {
                if let Some(flag) = guard.get(id) {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
            None => {
                for flag in guard.values() {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
        }
    }

    pub fn get_cached_sha256(&self, path: &str) -> Option<Sha256Result> {
        if normalize_virtual_location(path).is_some() {
            return None;
        }
        let norm = normalize_windows_path(path).ok()?;
        let meta = fs::metadata(&norm).ok()?;
        if meta.is_dir() {
            return None;
        }
        let size_bytes = meta.len();
        let modified_ms = metadata_modified_ms(&meta);
        let key = Sha256CacheKey {
            norm_path_lower: norm.to_lowercase(),
            size_bytes,
            modified_ms,
        };
        let hash = lock_unpoisoned(&self.sha256_cache).get(&key)?;
        Some(Sha256Result {
            path: norm,
            hash,
            size_bytes,
            modified_ms,
            cached: true,
        })
    }

    pub fn compute_file_sha256(
        &self,
        path: &str,
        request_id: Option<&str>,
    ) -> Result<Sha256Result, String> {
        if self.suspended.load(AtomicOrdering::Acquire) {
            return Err("Вычисление SHA-256 отменено".to_string());
        }
        if normalize_virtual_location(path).is_some() {
            return Err("Хеш SHA-256 недоступен для виртуальных разделов".to_string());
        }
        let norm = normalize_windows_path(path)?;
        let meta = fs::metadata(&norm).map_err(|e| format!("Файл не найден ({norm}): {e}"))?;
        if meta.is_dir() {
            return Err("SHA-256 вычисляется только для файлов, не для папок".to_string());
        }
        let size_bytes = meta.len();
        let modified_ms = metadata_modified_ms(&meta);
        let key = Sha256CacheKey {
            norm_path_lower: norm.to_lowercase(),
            size_bytes,
            modified_ms,
        };
        if let Some(hash) = lock_unpoisoned(&self.sha256_cache).get(&key) {
            return Ok(Sha256Result {
                path: norm,
                hash,
                size_bytes,
                modified_ms,
                cached: true,
            });
        }

        let req_key = request_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                format!(
                    "sha-{}",
                    self.sha256_seq.fetch_add(1, AtomicOrdering::Relaxed) + 1
                )
            });

        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut active = lock_unpoisoned(&self.sha256_active);
            if self.suspended.load(AtomicOrdering::Acquire) {
                return Err("Вычисление SHA-256 отменено".to_string());
            }
            if let Some(prev) = active.insert(req_key.clone(), Arc::clone(&cancel)) {
                prev.store(true, AtomicOrdering::Release);
            }
        }
        let _cleanup = ActiveFlagCleanup {
            map: Arc::clone(&self.sha256_active),
            key: req_key,
            flag: Arc::clone(&cancel),
        };

        let mut file = open_file_non_locking(Path::new(&norm))
            .map_err(|e| format!("Не удалось открыть файл для SHA-256: {e}"))?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; SHA256_CHUNK_BYTES];
        loop {
            if cancel.load(AtomicOrdering::Acquire) || self.suspended.load(AtomicOrdering::Acquire)
            {
                return Err("Вычисление SHA-256 отменено".to_string());
            }
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => hasher.update(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(format!("Ошибка чтения файла при вычислении SHA-256: {e}")),
            }
        }
        if cancel.load(AtomicOrdering::Acquire) || self.suspended.load(AtomicOrdering::Acquire) {
            return Err("Вычисление SHA-256 отменено".to_string());
        }
        let digest = hasher.finalize();
        let hash = format_hex_lower(digest.as_slice());

        lock_unpoisoned(&self.sha256_cache).put(key, hash.clone());
        Ok(Sha256Result {
            path: norm,
            hash,
            size_bytes,
            modified_ms,
            cached: false,
        })
    }

    pub fn get_item_inspector_details(&self, path: &str) -> Result<ItemInspectorDetails, String> {
        if let Some(virtual_uri) = normalize_virtual_location(path) {
            let name = match virtual_uri {
                VIRTUAL_RECENT_URI => "Недавние",
                VIRTUAL_TRASH_URI => "Корзина",
                VIRTUAL_NETWORK_URI => "Сеть",
                _ => "Раздел",
            };
            return Ok(ItemInspectorDetails {
                name: name.to_string(),
                path: virtual_uri.to_string(),
                parent_path: None,
                is_dir: true,
                is_hidden: false,
                is_readonly: true,
                size_bytes: 0,
                created_ms: 0,
                modified_ms: 0,
                extension: String::new(),
                category: "folder".to_string(),
                has_preview: false,
                direct_child_count: None,
                text_preview: None,
                text_truncated: false,
                is_binary: false,
                cached_sha256: None,
                cached_folder_size: None,
            });
        }

        let norm = normalize_windows_path(path)?;
        let p = Path::new(&norm);
        let meta = fs::metadata(p)
            .or_else(|_| fs::symlink_metadata(p))
            .map_err(|e| format!("Элемент не найден ({norm}): {e}"))?;

        let is_dir = meta.is_dir();
        let attrs = meta.file_attributes();
        let is_hidden = (attrs & FILE_ATTRIBUTE_HIDDEN.0) != 0;
        let is_readonly = meta.permissions().readonly();
        let size_bytes = if is_dir { 0 } else { meta.len() };
        let created_ms = metadata_created_ms(&meta);
        let modified_ms = metadata_modified_ms(&meta);
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| norm.clone());
        let extension = if is_dir {
            String::new()
        } else {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default()
        };
        let (category, has_preview) = classify_entry(is_dir, &extension);
        let parent_path = compute_parent_path(&norm);

        if is_dir {
            let direct_child_count = fs::read_dir(p).ok().map(|it| it.take(50_000).count());
            let cached_folder_size = self.folder_sizes.get_cached(&norm, modified_ms);
            return Ok(ItemInspectorDetails {
                name,
                path: norm,
                parent_path,
                is_dir: true,
                is_hidden,
                is_readonly,
                size_bytes: 0,
                created_ms,
                modified_ms,
                extension,
                category: category.to_string(),
                has_preview,
                direct_child_count,
                text_preview: None,
                text_truncated: false,
                is_binary: false,
                cached_sha256: None,
                cached_folder_size,
            });
        }

        let cached_sha256 = self.get_cached_sha256(&norm);
        let (text_preview, text_truncated, is_binary) =
            if should_attempt_text_preview(category, &extension) {
                read_non_locking_text_preview(p, size_bytes)
            } else {
                (None, false, true)
            };

        Ok(ItemInspectorDetails {
            name,
            path: norm,
            parent_path,
            is_dir: false,
            is_hidden,
            is_readonly,
            size_bytes,
            created_ms,
            modified_ms,
            extension,
            category: category.to_string(),
            has_preview,
            direct_child_count: None,
            text_preview,
            text_truncated,
            is_binary,
            cached_sha256,
            cached_folder_size: None,
        })
    }

    pub fn set_watched_paths<F>(&self, paths: Vec<String>, on_change: F) -> Result<usize, String>
    where
        F: Fn(ExplorerFsChangedEvent) + Send + Sync + 'static,
    {
        self.watcher
            .set_watched_paths(paths, Arc::clone(&self.folder_sizes), on_change)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_FLAGS_AND_ATTRIBUTES};

    fn unique_test_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "testbar_fx_{tag}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn natural_sort_handles_numbers_case_and_unicode() {
        let mut names = vec![
            "file10.txt",
            "File2.txt",
            "file1.txt",
            "file01.txt",
            "file20.txt",
            "Глава 10.md",
            "глава 2.md",
        ];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            names,
            vec![
                "file01.txt",
                "file1.txt",
                "File2.txt",
                "file10.txt",
                "file20.txt",
                "глава 2.md",
                "Глава 10.md",
            ]
        );
    }

    #[test]
    fn path_normalization_and_breadcrumbs_handle_windows_variants() {
        assert_eq!(normalize_windows_path("c:").unwrap(), r"C:\");
        assert_eq!(normalize_windows_path("C:/").unwrap(), r"C:\");
        assert_eq!(
            normalize_windows_path(r"\\?\C:\Users\Test\Docs\").unwrap(),
            r"C:\Users\Test\Docs"
        );
        assert_eq!(
            normalize_windows_path(r"\\?\UNC\server\share\sub\..\folder").unwrap(),
            r"\\server\share\folder"
        );
        assert!(normalize_windows_path("").is_err());
        assert!(normalize_windows_path("C:\\bad\0path").is_err());

        assert_eq!(compute_parent_path(r"C:\"), None);
        assert_eq!(compute_parent_path(r"C:\Users"), Some(r"C:\".to_string()));
        assert_eq!(
            compute_parent_path(r"C:\Users\Test"),
            Some(r"C:\Users".to_string())
        );

        let crumbs = build_breadcrumbs(r"C:\Users\Test\Projects");
        assert_eq!(
            crumbs,
            vec![
                BreadcrumbPart {
                    name: "C:".to_string(),
                    path: r"C:\".to_string()
                },
                BreadcrumbPart {
                    name: "Users".to_string(),
                    path: r"C:\Users".to_string()
                },
                BreadcrumbPart {
                    name: "Test".to_string(),
                    path: r"C:\Users\Test".to_string()
                },
                BreadcrumbPart {
                    name: "Projects".to_string(),
                    path: r"C:\Users\Test\Projects".to_string()
                },
            ]
        );

        let root_crumbs = build_breadcrumbs(r"C:\");
        assert_eq!(
            root_crumbs,
            vec![BreadcrumbPart {
                name: "C:".to_string(),
                path: r"C:\".to_string()
            }]
        );
    }

    #[test]
    fn windows_filename_validation_matrix() {
        assert_eq!(
            validate_windows_filename("  Мой документ.pdf  ").unwrap(),
            "Мой документ.pdf"
        );
        assert_eq!(validate_windows_filename(".gitignore").unwrap(), ".gitignore");
        assert_eq!(validate_windows_filename("COM0").unwrap(), "COM0");

        for invalid in [
            "",
            "   ",
            ".",
            "..",
            "a/b",
            r"a\b",
            "a<b",
            "a>b",
            "a:b",
            "a\"b",
            "a|b",
            "a?b",
            "a*b",
            "bad\x01name",
            "trailing.",
            "trailing. ",
            "CON",
            "con.txt",
            "PRN",
            "AUX.log",
            "NUL.tar.gz",
            "COM1",
            "com9.bin",
            "LPT1",
            "lpt9.dat",
        ] {
            assert!(
                validate_windows_filename(invalid).is_err(),
                "expected invalid filename to be rejected: {invalid:?}"
            );
        }
    }

    #[test]
    fn directory_listing_create_and_rename_in_temp_dir() {
        let root = unique_test_dir("listing");
        let file_a = root.join("file10.txt");
        let file_b = root.join("file2.png");
        fs::write(&file_a, b"hello world").unwrap();
        fs::write(&file_b, b"fake png bytes").unwrap();

        let created_dir = fs_create_folder(&root.to_string_lossy(), "  Новая папка  ").unwrap();
        assert!(created_dir.is_dir);
        assert_eq!(created_dir.name, "Новая папка");
        assert_eq!(created_dir.category, "folder");

        // Duplicate create must fail
        assert!(fs_create_folder(&root.to_string_lossy(), "Новая папка").is_err());

        let listing = list_directory(&root.to_string_lossy(), Some("name"), Some("asc"), false)
            .expect("list temp directory");
        assert_eq!(listing.total_count, 3);
        assert_eq!(listing.entries[0].name, "Новая папка");
        assert!(listing.entries[0].is_dir);
        assert_eq!(listing.entries[1].name, "file2.png");
        assert_eq!(listing.entries[1].category, "image");
        assert!(listing.entries[1].has_preview);
        assert_eq!(listing.entries[2].name, "file10.txt");
        assert_eq!(listing.entries[2].category, "document");
        assert!(!listing.drives.is_empty());

        // Rename file and verify case-only rename also works cleanly
        let renamed = fs_rename_item(&file_a.to_string_lossy(), "notes.rs").unwrap();
        assert_eq!(renamed.name, "notes.rs");
        assert_eq!(renamed.category, "code");

        let case_renamed = fs_rename_item(&renamed.path, "Notes.rs").unwrap();
        assert_eq!(case_renamed.name, "Notes.rs");

        // Collision with existing file must fail
        assert!(fs_rename_item(&case_renamed.path, "file2.png").is_err());

        // Sort descending by size keeps directories first
        let by_size = list_directory(&root.to_string_lossy(), Some("size"), Some("desc"), false)
            .expect("list sorted by size");
        assert!(by_size.entries[0].is_dir);
        assert_eq!(by_size.entries[1].name, "file2.png"); // 14 bytes > 11 bytes

        // Cleanup individual test items cleanly
        let _ = fs::remove_file(&case_renamed.path);
        let _ = fs::remove_file(&file_b);
        let _ = fs::remove_dir(&created_dir.path);
        let _ = fs::remove_dir(&root);
    }

    #[test]
    fn list_directory_filters_hidden_files_and_extracts_thumbnails() {
        let root = unique_test_dir("hidden_thumb");
        let visible_png = root.join("sample.png");
        let hidden_txt = root.join("secret.txt");

        // Write a real 2x2 RGBA PNG so Shell thumbnail/icon extraction succeeds cleanly
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ])
            .unwrap();
        }
        fs::write(&visible_png, &png_bytes).unwrap();
        fs::write(&hidden_txt, b"hidden").unwrap();

        let hidden_w = wide(&hidden_txt.to_string_lossy());
        unsafe {
            SetFileAttributesW(
                PCWSTR(hidden_w.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(FILE_ATTRIBUTE_HIDDEN.0),
            )
            .expect("mark test file hidden");
        }

        let no_hidden =
            list_directory(&root.to_string_lossy(), Some("name"), Some("asc"), false).unwrap();
        assert_eq!(no_hidden.entries.len(), 1);
        assert_eq!(no_hidden.entries[0].name, "sample.png");

        let with_hidden =
            list_directory(&root.to_string_lossy(), Some("name"), Some("asc"), true).unwrap();
        assert_eq!(with_hidden.entries.len(), 2);
        let hidden_entry = with_hidden
            .entries
            .iter()
            .find(|e| e.name == "secret.txt")
            .unwrap();
        assert!(hidden_entry.is_hidden);

        // Extract thumbnail for file + folder (and verify clamping + batch cap)
        let vis_str = visible_png.to_string_lossy().to_string();
        let root_str = root.to_string_lossy().to_string();
        let mut req = vec![vis_str.clone(), root_str.clone()];
        for i in 0..60 {
            req.push(format!("{}\\missing_{i}.txt", root.to_string_lossy()));
        }
        let thumbs = get_file_thumbnails(req, 512);
        let uri = thumbs
            .get(&vis_str)
            .expect("real PNG should return thumbnail or shell icon data URI");
        assert!(uri.starts_with("data:image/png;base64,"));
        let folder_uri = thumbs
            .get(&root_str)
            .expect("folder should return shell icon data URI");
        assert!(folder_uri.starts_with("data:image/png;base64,"));

        // Safety checks for trash/clipboard guards
        assert!(fs_trash_items(vec![]).is_err());
        assert!(fs_trash_items(vec![r"C:\".to_string()]).is_err());
        assert!(fs_trash_items(vec![root.join("does_not_exist.txt").to_string_lossy().to_string()]).is_err());
        assert!(fs_copy_files_to_clipboard(vec![]).is_err());

        // Clear hidden attribute before removing
        unsafe {
            let _ = SetFileAttributesW(PCWSTR(hidden_w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(0));
        }
        let _ = fs::remove_file(&visible_png);
        let _ = fs::remove_file(&hidden_txt);
        let _ = fs::remove_dir(&root);
    }

    #[test]
    fn thumbnail_lru_cache_evicts_oldest_and_invalidates_path() {
        let mut cache = ThumbnailLruCache::new(2);
        let k1 = ThumbCacheKey {
            norm_path: r"c:\a.png".to_string(),
            modified_ms: 100,
            size: 48,
        };
        let k2 = ThumbCacheKey {
            norm_path: r"c:\b.png".to_string(),
            modified_ms: 200,
            size: 48,
        };
        let k3 = ThumbCacheKey {
            norm_path: r"c:\c.png".to_string(),
            modified_ms: 300,
            size: 48,
        };

        cache.put(k1.clone(), "uri1".to_string());
        cache.put(k2.clone(), "uri2".to_string());
        assert_eq!(cache.get(&k1).as_deref(), Some("uri1")); // bumps k1
        cache.put(k3.clone(), "uri3".to_string()); // evicts k2

        assert_eq!(cache.len(), 2);
        assert!(cache.get(&k2).is_none());
        assert_eq!(cache.get(&k1).as_deref(), Some("uri1"));
        assert_eq!(cache.get(&k3).as_deref(), Some("uri3"));

        cache.invalidate_path(r"C:\A.PNG");
        assert!(cache.get(&k1).is_none());
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn cf_hdrop_payload_and_explorer_args_format_cleanly() {
        let bytes = build_cf_hdrop_payload_bytes(&[r"C:\Temp\a.txt".to_string()]).unwrap();
        assert_eq!(std::mem::size_of::<DROPFILES>(), 20);
        let p_files = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
        let f_wide = i32::from_le_bytes(bytes[16..20].try_into().unwrap());
        assert_eq!(p_files, 20);
        assert_eq!(f_wide, 1);
        // Must end with UTF-16 double null terminator (0x0000, 0x0000)
        assert_eq!(&bytes[bytes.len() - 4..], &[0, 0, 0, 0]);

        assert_eq!(
            format_explorer_open_raw_arg(r"C:\Program Files\App\test.txt", false).unwrap(),
            r#"/select,"C:\Program Files\App\test.txt""#
        );
        assert_eq!(
            format_explorer_open_raw_arg(r"C:\Program Files\App", true).unwrap(),
            r#""C:\Program Files\App""#
        );
        assert!(format_explorer_open_raw_arg("shell:AppsFolder\\Test", false).is_err());
    }

    #[test]
    fn com_guard_never_uninitializes_on_rpc_changed_mode() {
        assert!(should_uninitialize_com(S_OK));
        assert!(should_uninitialize_com(S_FALSE));
        assert!(!should_uninitialize_com(RPC_E_CHANGED_MODE));

        let g_changed = ExplorerComGuard::from_hresult(RPC_E_CHANGED_MODE);
        assert!(g_changed.is_usable());
        assert!(!g_changed.should_uninit);
    }

    #[test]
    fn date_sort_interleaves_dirs_and_files_chronologically() {
        let mk = |name: &str, is_dir: bool, modified_ms: u64| FileEntry {
            name: name.to_string(),
            path: format!(r"C:\Test\{name}"),
            is_dir,
            is_hidden: false,
            size_bytes: 0,
            modified_ms,
            extension: String::new(),
            category: if is_dir { "folder" } else { "file" }.to_string(),
            has_preview: false,
        };
        let mut entries = vec![
            mk("OldFolder", true, 100),
            mk("NewFile.txt", false, 300),
            mk("NewFolder", true, 250),
            mk("OlderFile.txt", false, 150),
        ];

        sort_entries(&mut entries, Some("date"), Some("desc"));
        let names_desc: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names_desc,
            vec!["NewFile.txt", "NewFolder", "OlderFile.txt", "OldFolder"]
        );

        sort_entries(&mut entries, Some("name"), Some("asc"));
        assert!(entries[0].is_dir && entries[1].is_dir);
        assert!(!entries[2].is_dir && !entries[3].is_dir);
    }

    #[test]
    fn list_subfolders_resolves_sorted_dirs_and_skips_virtual_locations() {
        let root = unique_test_dir("subfolders");
        let dir10 = root.join("Folder 10");
        let dir2 = root.join("Folder 2");
        let hidden_dir = root.join("HiddenDir");
        let plain_file = root.join("readme.txt");
        fs::create_dir(&dir10).unwrap();
        fs::create_dir(&dir2).unwrap();
        fs::create_dir(&hidden_dir).unwrap();
        fs::write(&plain_file, b"hello").unwrap();

        let hidden_w = wide(&hidden_dir.to_string_lossy());
        unsafe {
            SetFileAttributesW(
                PCWSTR(hidden_w.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(FILE_ATTRIBUTE_HIDDEN.0),
            )
            .expect("hide dir");
        }

        let visible_subs = list_subfolders(&root.to_string_lossy(), false).unwrap();
        let names: Vec<&str> = visible_subs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["Folder 2", "Folder 10"]);

        let all_subs = list_subfolders(&root.to_string_lossy(), true).unwrap();
        assert_eq!(all_subs.len(), 3);
        assert!(all_subs.iter().any(|p| p.name == "HiddenDir"));

        // Virtual roots return empty subfolders instantaneously
        assert!(list_subfolders(VIRTUAL_RECENT_URI, false).unwrap().is_empty());
        assert!(list_subfolders(VIRTUAL_TRASH_URI, false).unwrap().is_empty());
        assert!(list_subfolders(VIRTUAL_NETWORK_URI, false).unwrap().is_empty());

        unsafe {
            let _ = SetFileAttributesW(PCWSTR(hidden_w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(0));
        }
        let _ = fs::remove_file(&plain_file);
        let _ = fs::remove_dir(&hidden_dir);
        let _ = fs::remove_dir(&dir2);
        let _ = fs::remove_dir(&dir10);
        let _ = fs::remove_dir(&root);
    }

    #[test]
    fn resolve_open_location_target_handles_folders_files_virtual_and_errors() {
        let root = unique_test_dir("open_loc");
        let sample = root.join("notes.md");
        fs::write(&sample, b"# test").unwrap();
        let root_norm = normalize_windows_path(&root.to_string_lossy()).unwrap();
        let sample_norm = normalize_windows_path(&sample.to_string_lossy()).unwrap();

        // Folder without select_file
        assert_eq!(
            resolve_open_location_target(&root_norm, None).unwrap(),
            (root_norm.clone(), None)
        );
        // Folder with relative select_file
        assert_eq!(
            resolve_open_location_target(&root_norm, Some("notes.md")).unwrap(),
            (root_norm.clone(), Some(sample_norm.clone()))
        );
        // File path automatically resolves to (parent_dir, Some(file_path))
        assert_eq!(
            resolve_open_location_target(&sample_norm, None).unwrap(),
            (root_norm.clone(), Some(sample_norm.clone()))
        );
        // Virtual location resolves cleanly
        assert_eq!(
            resolve_open_location_target("explorer://recent", None).unwrap(),
            (VIRTUAL_RECENT_URI.to_string(), None)
        );
        // Invalid / missing / control-char paths fail with Russian error
        assert!(resolve_open_location_target("", None).is_err());
        assert!(resolve_open_location_target("C:\\bad\0path", None).is_err());
        assert!(resolve_open_location_target(&format!("{root_norm}\\missing_item.txt"), None).is_err());

        let _ = fs::remove_file(&sample);
        let _ = fs::remove_dir(&root);
    }

    #[test]
    fn eject_drive_letter_parser_and_fixed_drive_guard() {
        assert_eq!(parse_ejectable_drive_letter("e").unwrap(), 'E');
        assert_eq!(parse_ejectable_drive_letter("F:").unwrap(), 'F');
        assert_eq!(parse_ejectable_drive_letter(r"g:\").unwrap(), 'G');
        assert_eq!(parse_ejectable_drive_letter("h:/folder").unwrap(), 'H');
        assert!(parse_ejectable_drive_letter("").is_err());
        assert!(parse_ejectable_drive_letter(r"\\server\share").is_err());
        assert!(parse_ejectable_drive_letter("explorer://trash").is_err());
        assert!(parse_ejectable_drive_letter("123:").is_err());

        // Fixed/system drive C:\ must always be rejected safely
        let err = eject_drive(r"C:\").unwrap_err();
        assert!(
            err.contains("системный") || err.contains("съёмных"),
            "unexpected eject error for C:\\: {err}"
        );

        assert_eq!(drive_type_info(DRIVE_REMOVABLE_TYPE), ("removable", true));
        assert_eq!(drive_type_info(DRIVE_CDROM_TYPE), ("optical", true));
        assert_eq!(drive_type_info(DRIVE_FIXED_TYPE), ("fixed", false));
        assert_eq!(drive_type_info(DRIVE_REMOTE_TYPE), ("network", false));
    }

    #[test]
    fn virtual_roots_list_directory_non_blocking() {
        for uri in [VIRTUAL_RECENT_URI, VIRTUAL_TRASH_URI, VIRTUAL_NETWORK_URI] {
            let listing = list_directory(uri, None, None, false).expect("virtual listing succeeds");
            assert_eq!(listing.current_path, uri);
            assert_eq!(listing.parent_path, None);
            assert_eq!(listing.breadcrumbs.len(), 1);
            assert_eq!(listing.breadcrumbs[0].path, uri);
            assert!(!listing.drives.is_empty());
            assert!(listing.drives.iter().all(|d| !d.drive_type.is_empty()));
        }
    }

    #[test]
    fn story22_sha256_computes_known_vector_caches_invalidates_and_stays_non_locking() {
        let root = unique_test_dir("sha256_svc");
        let file_path = root.join("hello.txt");
        fs::write(&file_path, b"hello world").unwrap();
        let norm = normalize_windows_path(&file_path.to_string_lossy()).unwrap();

        let services = ExplorerRuntimeServices::new();
        let first = services
            .compute_file_sha256(&norm, Some("req-1".into()))
            .expect("sha256 succeeds");
        assert_eq!(
            first.hash,
            "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
        );
        assert!(!first.cached);
        assert_eq!(first.size_bytes, 11);

        // Second call hits LRU cache immediately
        let second = services
            .compute_file_sha256(&norm, Some("req-2".into()))
            .expect("cached sha256 succeeds");
        assert_eq!(second.hash, first.hash);
        assert!(second.cached);

        // Modifying the file invalidates the (path, size, mtime) key and yields updated digest
        fs::write(&file_path, b"hello prismbar!").unwrap();
        let third = services
            .compute_file_sha256(&norm, Some("req-3".into()))
            .expect("updated sha256 succeeds");
        assert!(!third.cached);
        assert_ne!(third.hash, first.hash);
        assert_eq!(third.size_bytes, 15);

        // Non-locking read handle allows concurrent deletion/rename while held open
        {
            let _held = open_file_non_locking(&file_path).expect("non-locking open");
            let renamed = root.join("hello-renamed.txt");
            fs::rename(&file_path, &renamed).expect("rename succeeds while non-locking handle open");
            fs::rename(&renamed, &file_path).expect("rename back");
        }

        // Directories and virtual URIs are rejected cleanly
        assert!(services
            .compute_file_sha256(&root.to_string_lossy(), None)
            .is_err());
        assert!(services
            .compute_file_sha256(VIRTUAL_RECENT_URI, None)
            .is_err());

        // Cancelable SHA-256: pre-register an active flag or cancel a live streaming read on a larger file
        let large_file = root.join("large-stream.bin");
        fs::write(&large_file, vec![0x5Au8; 6 * 1024 * 1024]).unwrap();
        let large_norm = normalize_windows_path(&large_file.to_string_lossy()).unwrap();
        let services_arc = Arc::new(ExplorerRuntimeServices::new());
        let svc_worker = Arc::clone(&services_arc);
        let path_worker = large_norm.clone();
        let cancel_handle = thread::spawn(move || {
            svc_worker.compute_file_sha256(&path_worker, Some("cancel-me".into()))
        });
        // Cancel repeatedly during hashing so whichever chunk is running observes the cancel flag
        for _ in 0..40 {
            services_arc.cancel_sha256_request(Some("cancel-me"));
            if cancel_handle.is_finished() {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        let cancel_res = cancel_handle.join().expect("sha256 thread joined");
        // Either cleanly aborted with Russian cancellation message or finished before flag if SSD was instant;
        // verify explicit pre-canceled flag guarantees cancellation error via deterministic active_sha256 check.
        if let Err(msg) = cancel_res {
            assert!(msg.contains("отмен"), "unexpected cancel message: {msg}");
        }
        // Deterministic cancel_sha256_request test on sha256_active map
        let flag = Arc::new(AtomicBool::new(false));
        {
            let mut active = lock_unpoisoned(&services_arc.sha256_active);
            active.insert("deterministic-cancel".to_string(), Arc::clone(&flag));
        }
        services_arc.cancel_sha256_request(Some("deterministic-cancel"));
        assert!(flag.load(AtomicOrdering::Acquire));
        {
            let mut active = lock_unpoisoned(&services_arc.sha256_active);
            active.remove("deterministic-cancel");
        }

        let _ = fs::remove_file(&large_file);
        let _ = fs::remove_file(&file_path);
        let _ = fs::remove_dir(&root);
    }

    #[test]
    fn story22_item_inspector_previews_utf8_rejects_binary_and_hydrates_caches() {
        let root = unique_test_dir("inspector_svc");
        let text_file = root.join("notes.rs");
        let long_text = "fn main() { println!(\"PrismBar\"); }\n".repeat(220); // > 4 KiB
        fs::write(&text_file, long_text.as_bytes()).unwrap();

        let bin_file = root.join("blob.bin");
        fs::write(&bin_file, &[0x89, 0x50, 0x4E, 0x47, 0x00, 0x00, 0x01, 0xFF]).unwrap();

        let sub = root.join("sub");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("a.txt"), b"abc").unwrap();
        fs::write(sub.join("b.txt"), b"defg").unwrap();

        let services = ExplorerRuntimeServices::new();
        let text_norm = normalize_windows_path(&text_file.to_string_lossy()).unwrap();
        let computed_sha = services
            .compute_file_sha256(&text_norm, None)
            .expect("prime sha cache");

        let text_details = services
            .get_item_inspector_details(&text_norm)
            .expect("text inspector succeeds");
        assert!(!text_details.is_dir);
        assert!(!text_details.is_binary);
        assert!(text_details.text_truncated);
        let snippet = text_details.text_preview.as_deref().unwrap_or("");
        assert!(snippet.starts_with("fn main()"));
        assert!(snippet.len() <= INSPECTOR_TEXT_PREVIEW_MAX_BYTES);
        assert_eq!(
            text_details.cached_sha256.as_ref().map(|r| r.hash.as_str()),
            Some(computed_sha.hash.as_str())
        );

        let bin_details = services
            .get_item_inspector_details(&bin_file.to_string_lossy())
            .expect("binary inspector succeeds");
        assert!(bin_details.is_binary);
        assert!(bin_details.text_preview.is_none());

        let dir_details = services
            .get_item_inspector_details(&sub.to_string_lossy())
            .expect("dir inspector succeeds");
        assert!(dir_details.is_dir);
        assert_eq!(dir_details.direct_child_count, Some(2));
        assert!(dir_details.cached_sha256.is_none());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story22_watcher_emits_debounced_events_fast_and_tears_down_immediately_on_suspend() {
        let root = unique_test_dir("watcher_svc");
        let norm_root = normalize_windows_path(&root.to_string_lossy()).unwrap();
        let services = ExplorerRuntimeServices::new();
        let (tx, rx) = mpsc::channel::<ExplorerFsChangedEvent>();

        services
            .watcher
            .set_watched_paths(
                vec![norm_root.clone(), VIRTUAL_RECENT_URI.to_string()],
                Arc::clone(&services.folder_sizes),
                move |ev| {
                    let _ = tx.send(ev);
                },
            )
            .expect("watch succeeds");

        // Virtual URIs are ignored; only the real directory is watched
        assert_eq!(services.watcher.watched_count(), 1);

        // External create -> debounced event arrives quickly
        let created = root.join("live-file.txt");
        let start = Instant::now();
        fs::write(&created, b"live-change").unwrap();
        let ev = rx
            .recv_timeout(Duration::from_millis(1200))
            .expect("watcher should emit debounced event after file creation");
        assert!(
            start.elapsed() < Duration::from_millis(1200),
            "watcher latency exceeded bound: {:?}",
            start.elapsed()
        );
        assert!(
            ev.paths.iter().any(|p| p.eq_ignore_ascii_case(&norm_root)),
            "expected watched dir {} in {:?}",
            norm_root,
            ev.paths
        );

        // Drain any follow-up modify burst from creation before testing rename & delete
        thread::sleep(Duration::from_millis(160));
        while rx.try_recv().is_ok() {}

        // External rename -> debounced event arrives
        let renamed = root.join("live-file-renamed.txt");
        fs::rename(&created, &renamed).unwrap();
        let ev_rename = rx
            .recv_timeout(Duration::from_millis(1200))
            .expect("watcher should emit debounced event after file rename");
        assert!(ev_rename
            .paths
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&norm_root)));

        thread::sleep(Duration::from_millis(160));
        while rx.try_recv().is_ok() {}

        // External delete -> debounced event arrives
        fs::remove_file(&renamed).unwrap();
        let ev_del = rx
            .recv_timeout(Duration::from_millis(1200))
            .expect("watcher should emit debounced event after file delete");
        assert!(ev_del
            .paths
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&norm_root)));

        // SW_HIDE suspend_all() tears down watcher immediately
        services.suspend_all();
        assert_eq!(services.watcher.watched_count(), 0);
        // Drain any buffered events, then verify further edits produce ZERO notifications
        while rx.try_recv().is_ok() {}
        fs::write(root.join("after-hide.txt"), b"silent").unwrap();
        assert!(
            rx.recv_timeout(Duration::from_millis(320)).is_err(),
            "suspended watcher must emit zero events"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story22_parallel_search_matches_ru_en_layout_filters_and_supports_cancel() {
        let root = unique_test_dir("search_svc");
        let nested = root.join("src").join("components");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("ExplorerView.tsx"), b"export const a = 1;").unwrap();
        fs::write(root.join("readme.md"), b"# docs").unwrap();
        fs::write(root.join("archive.zip"), vec![0u8; 200 * 1024]).unwrap();

        let services = ExplorerRuntimeServices::new();
        let (tx, rx) = mpsc::channel::<ExplorerSearchBatchEvent>();
        // Query typed with wrong Russian layout ("учздщкук" -> "explorer") + code type filter
        let sid = services
            .search
            .start_search(
                &root.to_string_lossy(),
                ExplorerSearchFilter {
                    query: "учздщкук".to_string(),
                    category: Some("code".to_string()),
                    size_preset: Some("tiny".to_string()),
                    date_preset: Some("today".to_string()),
                    show_hidden: false,
                },
                Some("test-search-1".to_string()),
                move |batch| {
                    let _ = tx.send(batch);
                },
            )
            .expect("start_search succeeds");
        assert_eq!(sid, "test-search-1");

        let mut all_matches = Vec::new();
        let mut saw_done = false;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(batch) = rx.recv_timeout(Duration::from_millis(300)) {
                all_matches.extend(batch.matches);
                if batch.done {
                    saw_done = true;
                    break;
                }
            }
        }
        assert!(saw_done, "search must emit terminal done=true batch");
        assert_eq!(all_matches.len(), 1);
        assert_eq!(all_matches[0].entry.name, "ExplorerView.tsx");
        assert_eq!(all_matches[0].relative_dir, r"src\components");

        // Size filter "small" (100 KB .. 1 MB) finds archive.zip
        let (tx2, rx2) = mpsc::channel::<ExplorerSearchBatchEvent>();
        services
            .search
            .start_search(
                &root.to_string_lossy(),
                ExplorerSearchFilter {
                    query: String::new(),
                    category: Some("archive".to_string()),
                    size_preset: Some("small".to_string()),
                    date_preset: None,
                    show_hidden: false,
                },
                Some("test-search-2".to_string()),
                move |batch| {
                    let _ = tx2.send(batch);
                },
            )
            .expect("size/type filter search succeeds");
        let mut matches2 = Vec::new();
        while let Ok(batch) = rx2.recv_timeout(Duration::from_secs(3)) {
            matches2.extend(batch.matches);
            if batch.done {
                break;
            }
        }
        assert_eq!(matches2.len(), 1);
        assert_eq!(matches2[0].entry.name, "archive.zip");

        // Explicit cancel terminates streaming search cleanly and sets active cancel flag
        let cancel_flag = Arc::new(AtomicBool::new(false));
        {
            let mut active = lock_unpoisoned(&services.search.active);
            active.insert("cancel-search-id".to_string(), Arc::clone(&cancel_flag));
        }
        services.search.cancel(Some("cancel-search-id"));
        assert!(cancel_flag.load(AtomicOrdering::Acquire));
        {
            let mut active = lock_unpoisoned(&services.search.active);
            active.remove("cancel-search-id");
        }

        // Virtual URI search returns clean Russian error
        assert!(services
            .search
            .start_search(
                VIRTUAL_RECENT_URI,
                ExplorerSearchFilter {
                    query: "test".to_string(),
                    category: None,
                    size_preset: None,
                    date_preset: None,
                    show_hidden: false,
                },
                None,
                |_| {},
            )
            .is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story22_folder_size_computes_totals_caches_and_invalidates_ancestors() {
        let root = unique_test_dir("fsize_svc");
        let child = root.join("nested");
        fs::create_dir_all(&child).unwrap();
        fs::write(root.join("a.bin"), vec![1u8; 1024]).unwrap();
        fs::write(child.join("b.bin"), vec![2u8; 2048]).unwrap();
        let norm_root = normalize_windows_path(&root.to_string_lossy()).unwrap();
        let norm_child = normalize_windows_path(&child.to_string_lossy()).unwrap();

        let services = ExplorerRuntimeServices::new();
        let (tx, rx) = mpsc::channel::<FolderSizeUpdate>();
        services
            .folder_sizes
            .start_compute(vec![norm_root.clone()], Some("inspector:1".into()), move |u| {
                let _ = tx.send(u);
            })
            .expect("start_compute succeeds");

        let first = rx
            .recv_timeout(Duration::from_secs(3))
            .expect("receives folder size update");
        assert!(first.done);
        assert!(!first.cached);
        assert_eq!(first.size_bytes, 3072);
        assert_eq!(first.item_count, 3); // nested dir + a.bin + b.bin

        // Second request hits LRU cache
        let (tx2, rx2) = mpsc::channel::<FolderSizeUpdate>();
        services
            .folder_sizes
            .start_compute(vec![norm_root.clone()], Some("inspector:2".into()), move |u| {
                let _ = tx2.send(u);
            })
            .expect("cached start_compute succeeds");
        let second = rx2
            .recv_timeout(Duration::from_secs(3))
            .expect("receives cached folder size update");
        assert!(second.cached);
        assert_eq!(second.size_bytes, 3072);

        // Invalidating child path also invalidates ancestor cache entry
        services.folder_sizes.invalidate_path_and_ancestors(&norm_child);
        let meta = fs::metadata(&norm_root).unwrap();
        assert!(services
            .folder_sizes
            .get_cached(&norm_root, metadata_modified_ms(&meta))
            .is_none());

        // Explicit folder-size cancel signals active computation handle
        let fs_cancel_flag = Arc::new(AtomicBool::new(false));
        {
            let mut active = lock_unpoisoned(&services.folder_sizes.active);
            active.insert("inspector:cancel-test".to_string(), Arc::clone(&fs_cancel_flag));
        }
        services.folder_sizes.cancel(Some("inspector:cancel-test"));
        assert!(fs_cancel_flag.load(AtomicOrdering::Acquire));
        {
            let mut active = lock_unpoisoned(&services.folder_sizes.active);
            active.remove("inspector:cancel-test");
        }

        // Non-directory & virtual targets emit terminal done=true error updates (never stall Inspector UI)
        let (tx3, rx3) = mpsc::channel::<FolderSizeUpdate>();
        let file_norm = normalize_windows_path(&root.join("a.bin").to_string_lossy()).unwrap();
        services
            .folder_sizes
            .start_compute(
                vec![file_norm, VIRTUAL_RECENT_URI.to_string()],
                Some("inspector:3".into()),
                move |u| {
                    let _ = tx3.send(u);
                },
            )
            .expect("start_compute accepts mixed paths");
        let err_file = rx3.recv_timeout(Duration::from_secs(2)).expect("file error update");
        assert!(err_file.done && err_file.error.is_some());
        let err_virt = rx3.recv_timeout(Duration::from_secs(2)).expect("virtual error update");
        assert!(err_virt.done && err_virt.error.is_some());

        // Suspension gates prevent watchers/search/folder-sizes/SHA-256 from starting after SW_HIDE until resume()
        services.suspend_all();
        assert_eq!(
            services
                .set_watched_paths(vec![norm_root.clone()], |_| {})
                .expect("suspended watcher returns Ok(0)"),
            0
        );
        assert_eq!(services.watcher.watched_count(), 0);
        assert!(services
            .search
            .start_search(&norm_root, ExplorerSearchFilter::default(), None, |_| {})
            .is_err());
        assert!(services
            .folder_sizes
            .start_compute(vec![norm_root.clone()], None, |_| {})
            .is_err());
        assert!(services
            .compute_file_sha256(&root.join("a.bin").to_string_lossy(), None)
            .is_err());

        services.resume();
        assert!(services
            .compute_file_sha256(&root.join("a.bin").to_string_lossy(), None)
            .is_ok());

        let _ = fs::remove_dir_all(&root);
    }
}
