use base64::Engine;
use ignore::WalkState;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{implement, Interface, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GlobalFree, BOOL, BOOLEAN, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP,
    DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC, DV_E_LINDEX, DV_E_TYMED, E_NOTIMPL,
    GENERIC_READ, GENERIC_WRITE, HANDLE, HGLOBAL, HWND, INVALID_HANDLE_VALUE,
    OLE_E_ADVISENOTSUPPORTED, POINT, RPC_E_CHANGED_MODE, SIZE, S_FALSE, S_OK,
};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetFileAttributesW, GetLogicalDrives,
    GetVolumeInformationW, SetFileAttributesW, FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_HIDDEN,
    FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, INVALID_FILE_ATTRIBUTES, OPEN_EXISTING,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IAdviseSink, IBindCtx,
    IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumFORMATETC_Impl, IEnumSTATDATA,
    IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    DATADIR_GET, DVASPECT_CONTENT, FORMATETC, STGM, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA,
    IOCTL_STORAGE_MEDIA_REMOVAL, PREVENT_MEDIA_REMOVAL,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GHND};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE,
    DROPEFFECT_NONE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS, SFGAO_FOLDER};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LBUTTON, VK_SHIFT,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, BHID_EnumItems, FOLDERID_RecycleBinFolder, FileOperation, IEnumShellItems,
    IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem,
    IShellItemImageFactory, IShellLinkW, ILFree, SHCreateItemFromParsingName,
    SHCreateShellItemArrayFromIDLists, SHFileOperationW, SHGetKnownFolderItem,
    SHMultiFileProperties, SHObjectProperties, SHParseDisplayName, ShellExecuteW, ShellLink,
    DROPFILES, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
    FO_DELETE, KF_FLAG_DEFAULT, SHFILEOPSTRUCTW, SHOP_FILEPATH, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
    SIIGBF_THUMBNAILONLY,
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

/// Splits a filename into `(stem, dot_ext)` preserving dotfiles like `.gitignore` as whole stem.
pub fn split_stem_and_ext(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    if let Some(dot) = name.rfind('.') {
        if dot > 0 && dot + 1 < name.len() {
            return (&name[..dot], &name[dot..]);
        }
    }
    (name, "")
}

/// Generates a unique child name inside `parent_dir` (`"Name"`, `"Name (2)"`, `"Name (3)"`, ...).
pub fn generate_unique_child_name(
    parent_dir: &Path,
    desired_name: &str,
    is_dir: bool,
) -> Result<String, String> {
    let valid = validate_windows_filename(desired_name)?;
    let first = parent_dir.join(&valid);
    if !first.exists() && fs::symlink_metadata(&first).is_err() {
        return Ok(valid);
    }
    let (stem, ext) = split_stem_and_ext(&valid, is_dir);
    for idx in 2..=10_000 {
        let candidate = format!("{stem} ({idx}){ext}");
        let p = parent_dir.join(&candidate);
        if !p.exists() && fs::symlink_metadata(&p).is_err() {
            return Ok(candidate);
        }
    }
    Err("Не удалось подобрать уникальное имя для объекта".to_string())
}

/// Generates a same-directory copy deduplicated name (`"Имя — копия.ext"`, `"Имя — копия (2).ext"`).
pub fn generate_copy_dedup_name(parent_dir: &Path, original_name: &str, is_dir: bool) -> Result<String, String> {
    let valid = validate_windows_filename(original_name)?;
    let (stem, ext) = split_stem_and_ext(&valid, is_dir);
    let first_name = format!("{stem} — копия{ext}");
    let first_path = parent_dir.join(&first_name);
    if !first_path.exists() && fs::symlink_metadata(&first_path).is_err() {
        return Ok(first_name);
    }
    for idx in 2..=10_000 {
        let candidate = format!("{stem} — копия ({idx}){ext}");
        let p = parent_dir.join(&candidate);
        if !p.exists() && fs::symlink_metadata(&p).is_err() {
            return Ok(candidate);
        }
    }
    Err("Не удалось подобрать уникальное имя для копии".to_string())
}

/// Creates a new folder under `parent_path` after Windows filename validation.
pub fn fs_create_folder(parent_path: &str, name: &str) -> Result<FileEntry, String> {
    if normalize_virtual_location(parent_path).is_some() {
        return Err("Нельзя создавать объекты в виртуальном разделе".to_string());
    }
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

/// Atomically creates a new file under `parent_path` using `create_new(true)` (never overwrites).
pub fn fs_create_file(
    parent_path: &str,
    name: &str,
    content: Option<&str>,
) -> Result<FileEntry, String> {
    if normalize_virtual_location(parent_path).is_some() {
        return Err("Нельзя создавать файлы в виртуальном разделе".to_string());
    }
    let parent_norm = normalize_windows_path(parent_path)?;
    let parent = Path::new(&parent_norm);
    if !parent.is_dir() {
        return Err(format!("Родительская папка не найдена: {parent_norm}"));
    }

    let valid_name = validate_windows_filename(name)?;
    let target_path = parent.join(&valid_name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target_path)
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                format!("Элемент «{valid_name}» уже существует")
            } else {
                format!("Не удалось создать файл «{valid_name}»: {e}")
            }
        })?;
    if let Some(text) = content {
        if !text.is_empty() {
            file.write_all(text.as_bytes())
                .map_err(|e| format!("Не удалось записать содержимое файла «{valid_name}»: {e}"))?;
        }
    }
    drop(file);

    let target_norm = if parent_norm.ends_with('\\') {
        format!("{parent_norm}{valid_name}")
    } else {
        format!("{parent_norm}\\{valid_name}")
    };
    let meta = fs::metadata(&target_path).ok();
    Ok(build_file_entry(valid_name, target_norm, meta.as_ref(), false))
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileClipboardState {
    pub paths: Vec<String>,
    /// `"copy"` | `"cut"` | `"none"`
    pub operation: String,
}

/// Encodes `Preferred DropEffect` DWORD (`1` = `DROPEFFECT_COPY`, `2` = `DROPEFFECT_MOVE`).
pub fn build_drop_effect_bytes(operation: &str) -> Result<[u8; 4], String> {
    match operation.trim().to_ascii_lowercase().as_str() {
        "copy" => Ok(DROPEFFECT_COPY.0.to_le_bytes()),
        "cut" | "move" => Ok(DROPEFFECT_MOVE.0.to_le_bytes()),
        other => Err(format!("Неизвестная операция буфера обмена: {other}")),
    }
}

/// Parses a Windows `CF_HDROP` memory payload (`DROPFILES` + UTF-16LE/ANSI double-null list).
pub fn parse_cf_hdrop_payload_bytes(bytes: &[u8]) -> Vec<String> {
    let header_size = std::mem::size_of::<DROPFILES>();
    if bytes.len() < header_size {
        return Vec::new();
    }
    let p_files = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let f_wide = i32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) != 0;
    if p_files >= bytes.len() {
        return Vec::new();
    }
    let tail = &bytes[p_files..];
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    if f_wide {
        let mut units = Vec::with_capacity(tail.len() / 2);
        for chunk in tail.chunks_exact(2) {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        let mut start = 0usize;
        while start < units.len() {
            let mut end = start;
            while end < units.len() && units[end] != 0 {
                end += 1;
            }
            if end == start {
                break;
            }
            let raw = String::from_utf16_lossy(&units[start..end]);
            if let Ok(norm) = normalize_windows_path(&raw) {
                if seen.insert(norm.to_lowercase()) {
                    out.push(norm);
                }
            }
            start = end + 1;
        }
    } else {
        for slice in tail.split(|&b| b == 0) {
            if slice.is_empty() {
                break;
            }
            let raw = String::from_utf8_lossy(slice);
            if let Ok(norm) = normalize_windows_path(&raw) {
                if seen.insert(norm.to_lowercase()) {
                    out.push(norm);
                }
            }
        }
    }
    out
}

fn preferred_drop_effect_format() -> u32 {
    static FMT: OnceLock<u32> = OnceLock::new();
    *FMT.get_or_init(|| {
        let name = wide("Preferred DropEffect");
        unsafe { RegisterClipboardFormatW(PCWSTR(name.as_ptr())) }
    })
}

unsafe fn alloc_hglobal_copy(bytes: &[u8]) -> Result<HGLOBAL, String> {
    let hmem = match GlobalAlloc(GHND, bytes.len()) {
        Ok(h) if !h.0.is_null() => h,
        Ok(_) => return Err("Не удалось выделить память для буфера обмена".to_string()),
        Err(e) => return Err(format!("Ошибка GlobalAlloc: {e}")),
    };
    let ptr = GlobalLock(hmem) as *mut u8;
    if ptr.is_null() {
        let _ = GlobalFree(hmem);
        return Err("Не удалось заблокировать память буфера обмена".to_string());
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
    let _ = GlobalUnlock(hmem);
    Ok(hmem)
}

/// Writes `CF_HDROP` + `Preferred DropEffect` (`copy` or `cut`) into the Windows clipboard.
pub fn fs_set_clipboard_files(
    paths: Vec<String>,
    operation: &str,
) -> Result<FileClipboardState, String> {
    let op_norm = match operation.trim().to_ascii_lowercase().as_str() {
        "copy" => "copy",
        "cut" | "move" => "cut",
        other => return Err(format!("Неизвестный режим буфера обмена: {other}")),
    };
    if paths.is_empty() {
        return Err("Не выбраны файлы для операции буфера обмена".to_string());
    }
    let mut verified = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    for raw in &paths {
        if normalize_virtual_location(raw).is_some() {
            return Err("Нельзя копировать или вырезать виртуальные разделы".to_string());
        }
        let norm = normalize_windows_path(raw)?;
        if is_root_path(&norm) {
            return Err(format!("Нельзя выполнить операцию для корневого диска: {norm}"));
        }
        if fs::symlink_metadata(&norm).is_err() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        if seen.insert(norm.to_lowercase()) {
            verified.push(norm);
        }
    }
    let hdrop_payload = build_cf_hdrop_payload_bytes(&verified)?;
    let drop_effect_bytes = build_drop_effect_bytes(op_norm)?;
    let drop_effect_fmt = preferred_drop_effect_format();

    unsafe {
        let hmem_drop = alloc_hglobal_copy(&hdrop_payload)?;
        let hmem_effect = if drop_effect_fmt != 0 {
            match alloc_hglobal_copy(&drop_effect_bytes) {
                Ok(h) => Some(h),
                Err(e) => {
                    let _ = GlobalFree(hmem_drop);
                    return Err(e);
                }
            }
        } else {
            None
        };

        if !open_clipboard_with_retry(CLIPBOARD_OPEN_RETRIES, CLIPBOARD_RETRY_DELAY_MS) {
            let _ = GlobalFree(hmem_drop);
            if let Some(h) = hmem_effect {
                let _ = GlobalFree(h);
            }
            return Err("Не удалось открыть буфер обмена".to_string());
        }

        if let Err(e) = EmptyClipboard() {
            let _ = CloseClipboard();
            let _ = GlobalFree(hmem_drop);
            if let Some(h) = hmem_effect {
                let _ = GlobalFree(h);
            }
            return Err(format!("Не удалось очистить буфер обмена: {e}"));
        }

        // Windows owns each HGLOBAL only after `SetClipboardData` succeeds.
        if let Err(e) = SetClipboardData(CF_HDROP, HANDLE(hmem_drop.0)) {
            let _ = CloseClipboard();
            let _ = GlobalFree(hmem_drop);
            if let Some(h) = hmem_effect {
                let _ = GlobalFree(h);
            }
            return Err(format!("Не удалось записать файлы в буфер обмена: {e}"));
        }

        if let Some(h_eff) = hmem_effect {
            if SetClipboardData(drop_effect_fmt, HANDLE(h_eff.0)).is_err() {
                let _ = GlobalFree(h_eff);
            }
        }

        let _ = CloseClipboard();
    }

    Ok(FileClipboardState {
        paths: verified,
        operation: op_norm.to_string(),
    })
}

/// Reads current Windows file clipboard (`CF_HDROP` + `Preferred DropEffect`).
pub fn fs_get_clipboard_files() -> Result<FileClipboardState, String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP).is_err() {
            return Ok(FileClipboardState {
                paths: Vec::new(),
                operation: "none".to_string(),
            });
        }
        if !open_clipboard_with_retry(CLIPBOARD_OPEN_RETRIES, CLIPBOARD_RETRY_DELAY_MS) {
            return Err("Не удалось открыть буфер обмена".to_string());
        }

        let mut paths = Vec::new();
        if let Ok(handle) = GetClipboardData(CF_HDROP) {
            if !handle.0.is_null() {
                let hmem = HGLOBAL(handle.0);
                let size = GlobalSize(hmem);
                let ptr = GlobalLock(hmem) as *const u8;
                if !ptr.is_null() && size > 0 {
                    let slice = std::slice::from_raw_parts(ptr, size);
                    paths = parse_cf_hdrop_payload_bytes(slice);
                }
                if !ptr.is_null() {
                    let _ = GlobalUnlock(hmem);
                }
            }
        }

        let mut operation = if paths.is_empty() {
            "none".to_string()
        } else {
            "copy".to_string()
        };

        if !paths.is_empty() {
            let drop_effect_fmt = preferred_drop_effect_format();
            if drop_effect_fmt != 0 && IsClipboardFormatAvailable(drop_effect_fmt).is_ok() {
                if let Ok(handle) = GetClipboardData(drop_effect_fmt) {
                    if !handle.0.is_null() {
                        let hmem = HGLOBAL(handle.0);
                        let size = GlobalSize(hmem);
                        let ptr = GlobalLock(hmem) as *const u8;
                        if !ptr.is_null() && size >= 4 {
                            let val = u32::from_le_bytes([
                                *ptr,
                                *ptr.add(1),
                                *ptr.add(2),
                                *ptr.add(3),
                            ]);
                            if (val & DROPEFFECT_MOVE.0) != 0 && (val & DROPEFFECT_COPY.0) == 0 {
                                operation = "cut".to_string();
                            }
                        }
                        if !ptr.is_null() {
                            let _ = GlobalUnlock(hmem);
                        }
                    }
                }
            }
        }

        let _ = CloseClipboard();
        Ok(FileClipboardState { paths, operation })
    }
}

/// Clears the Windows clipboard ONLY if it currently holds a `"cut"` file list.
pub fn fs_clear_clipboard_if_cut() -> Result<bool, String> {
    let state = fs_get_clipboard_files()?;
    if state.operation != "cut" {
        return Ok(false);
    }
    unsafe {
        if !open_clipboard_with_retry(CLIPBOARD_OPEN_RETRIES, CLIPBOARD_RETRY_DELAY_MS) {
            return Ok(false);
        }
        let cleared = EmptyClipboard().is_ok();
        let _ = CloseClipboard();
        Ok(cleared)
    }
}

/// Copies one or more filesystem items into the Windows clipboard as `CF_HDROP` + `DROPEFFECT_COPY`.
pub fn fs_copy_files_to_clipboard(paths: Vec<String>) -> Result<(), String> {
    fs_set_clipboard_files(paths, "copy").map(|_| ())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrashedItemRecord {
    pub original_path: String,
    pub recycle_bin_path: Option<String>,
    pub is_dir: bool,
}

#[implement(IFileOperationProgressSink)]
struct TrashProgressSink {
    records: Arc<Mutex<Vec<TrashedItemRecord>>>,
}

impl IFileOperationProgressSink_Impl for TrashProgressSink_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn FinishOperations(&self, _hrresult: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreRenameItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psznewname: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostRenameItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psznewname: &PCWSTR,
        _hrrename: HRESULT,
        _psinewlycreated: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreMoveItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostMoveItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
        _hrmove: HRESULT,
        _psinewlycreated: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreCopyItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostCopyItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
        _hrcopy: HRESULT,
        _psinewlycreated: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PreDeleteItem(
        &self,
        _dwflags: u32,
        _psiitem: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostDeleteItem(
        &self,
        _dwflags: u32,
        psiitem: Option<&IShellItem>,
        hrdelete: HRESULT,
        psinewlycreated: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        if hrdelete.is_ok() {
            let orig_path = psiitem.and_then(|item| unsafe {
                item.GetDisplayName(SIGDN_FILESYSPATH)
                    .ok()
                    .and_then(pwstr_to_string_and_free)
                    .and_then(|s| normalize_windows_path(&s).ok())
            });
            let is_dir = psiitem
                .map(|item| unsafe {
                    item.GetAttributes(SFGAO_FOLDER)
                        .map(|a| (a.0 & SFGAO_FOLDER.0) != 0)
                        .unwrap_or(false)
                })
                .unwrap_or(false);
            let recycle_path = psinewlycreated.and_then(|item| unsafe {
                item.GetDisplayName(SIGDN_FILESYSPATH)
                    .ok()
                    .and_then(pwstr_to_string_and_free)
                    .and_then(|s| normalize_windows_path(&s).ok())
            });
            if let Some(original_path) = orig_path {
                lock_unpoisoned(&self.records).push(TrashedItemRecord {
                    original_path,
                    recycle_bin_path: recycle_path,
                    is_dir,
                });
            }
        }
        Ok(())
    }

    fn PreNewItem(
        &self,
        _dwflags: u32,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn PostNewItem(
        &self,
        _dwflags: u32,
        _psidestinationfolder: Option<&IShellItem>,
        _psznewname: &PCWSTR,
        _psztemplatename: &PCWSTR,
        _dwfileattributes: u32,
        _hrnew: HRESULT,
        _psinewitem: Option<&IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn UpdateProgress(&self, _iworktotal: u32, _iworksofar: u32) -> windows::core::Result<()> {
        Ok(())
    }

    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Moves files/folders to the Windows Recycle Bin via `IFileOperation` + `FOFX_RECYCLEONDELETE`
/// capturing each item's `$R...` restore path for `Ctrl+Z` undo, falling back to `SHFileOperationW`.
pub fn fs_trash_items_with_records(paths: Vec<String>) -> Result<Vec<TrashedItemRecord>, String> {
    if paths.is_empty() {
        return Err("Не выбраны элементы для удаления".to_string());
    }

    let mut unique_paths: Vec<(String, bool)> = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    for raw in &paths {
        if normalize_virtual_location(raw).is_some() {
            return Err("Нельзя удалить виртуальный раздел".to_string());
        }
        let norm = normalize_windows_path(raw)?;
        if is_root_path(&norm) {
            return Err(format!("Нельзя удалить корневой диск: {norm}"));
        }
        let meta = fs::symlink_metadata(&norm)
            .map_err(|_| format!("Элемент не найден: {norm}"))?;
        if seen.insert(norm.to_lowercase()) {
            unique_paths.push((norm, meta.is_dir()));
        }
    }

    let _com = ExplorerComGuard::init_sta();

    let mut shell_records: Option<Vec<TrashedItemRecord>> = None;
    let file_op_res: windows::core::Result<IFileOperation> =
        unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER) };

    if let Ok(file_op) = file_op_res {
        let records_arc = Arc::new(Mutex::new(Vec::<TrashedItemRecord>::new()));
        let sink: IFileOperationProgressSink = TrashProgressSink {
            records: Arc::clone(&records_arc),
        }
        .into();

        let flags = FOF_ALLOWUNDO
            | FOF_NOCONFIRMATION
            | FOF_SILENT
            | FOF_NOERRORUI
            | FOFX_RECYCLEONDELETE;

        let setup_ok = unsafe {
            file_op.SetOperationFlags(flags).is_ok()
                && unique_paths.iter().all(|(p, _)| {
                    let wp = wide(p);
                    SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wp.as_ptr()), None)
                        .and_then(|item| file_op.DeleteItem(&item, None))
                        .is_ok()
                })
        };

        if setup_ok {
            let cookie = unsafe { file_op.Advise(&sink).ok() };
            let perf_res = unsafe { file_op.PerformOperations() };
            if let Some(c) = cookie {
                unsafe {
                    let _ = file_op.Unadvise(c);
                }
            }
            let aborted = unsafe {
                file_op
                    .GetAnyOperationsAborted()
                    .map(|b| b.as_bool())
                    .unwrap_or(false)
            };
            if perf_res.is_ok() && !aborted {
                let captured = lock_unpoisoned(&records_arc).clone();
                let out = if captured.is_empty() {
                    unique_paths
                        .iter()
                        .map(|(p, is_dir)| TrashedItemRecord {
                            original_path: p.clone(),
                            recycle_bin_path: None,
                            is_dir: *is_dir,
                        })
                        .collect()
                } else {
                    captured
                };
                shell_records = Some(out);
            } else if let Err(e) = perf_res {
                return Err(format!("Не удалось переместить в корзину: {e}"));
            } else {
                return Err("Перемещение в корзину было отменено".to_string());
            }
        }
    }

    let records = match shell_records {
        Some(recs) => recs,
        None => {
            // Fallback to SHFileOperationW + FOF_ALLOWUNDO if COM IFileOperation could not initialize
            let plain_paths: Vec<String> = unique_paths.iter().map(|(p, _)| p.clone()).collect();
            let wide_from = encode_double_null_utf16(&plain_paths);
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
                return Err(format!("Не удалось переместить в корзину (код {code})"));
            }
            unique_paths
                .iter()
                .map(|(p, is_dir)| TrashedItemRecord {
                    original_path: p.clone(),
                    recycle_bin_path: None,
                    is_dir: *is_dir,
                })
                .collect()
        }
    };

    {
        let mut cache = lock_unpoisoned(thumbnail_cache());
        for (p, _) in &unique_paths {
            cache.invalidate_path(p);
        }
    }

    Ok(records)
}

/// Safely moves files/folders to the Windows Recycle Bin (`IFileOperation` + `FOF_ALLOWUNDO`).
/// Permanent deletion is strictly forbidden here — use confirmed `fs_delete_permanent` (`AD-14` §1).
pub fn fs_trash_items(paths: Vec<String>) -> Result<usize, String> {
    fs_trash_items_with_records(paths).map(|r| r.len())
}

fn clear_readonly_attribute(path: &Path) {
    let w = wide(&path.to_string_lossy());
    unsafe {
        let attrs = GetFileAttributesW(PCWSTR(w.as_ptr()));
        if attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_READONLY.0) != 0 {
            let _ = SetFileAttributesW(
                PCWSTR(w.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(attrs & !FILE_ATTRIBUTE_READONLY.0),
            );
        }
    }
}

fn remove_path_permanently(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Элемент не найден ({}): {e}", path.display()))?;
    let attrs = meta.file_attributes();
    let is_reparse = (attrs & WIN_FILE_ATTRIBUTE_REPARSE_POINT) != 0;

    if is_reparse {
        // Never traverse into symlink/junction targets — unlink the reparse point itself.
        clear_readonly_attribute(path);
        if meta.is_dir() {
            return fs::remove_dir(path)
                .map_err(|e| format!("Не удалось удалить ссылку «{}»: {e}", path.display()));
        }
        return fs::remove_file(path)
            .map_err(|e| format!("Не удалось удалить ссылку «{}»: {e}", path.display()));
    }

    if !meta.is_dir() {
        if let Err(e) = fs::remove_file(path) {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                clear_readonly_attribute(path);
                fs::remove_file(path)
                    .map_err(|e2| format!("Не удалось удалить файл «{}»: {e2}", path.display()))?;
            } else {
                return Err(format!("Не удалось удалить файл «{}»: {e}", path.display()));
            }
        }
        return Ok(());
    }

    // Iterative post-order directory removal so read-only files & nested symlinks/junctions are handled safely
    let mut stack: Vec<(PathBuf, bool)> = vec![(path.to_path_buf(), false)];
    while let Some((cur, visited)) = stack.pop() {
        if visited {
            clear_readonly_attribute(&cur);
            fs::remove_dir(&cur)
                .map_err(|e| format!("Не удалось удалить папку «{}»: {e}", cur.display()))?;
            continue;
        }
        stack.push((cur.clone(), true));
        let iter = fs::read_dir(&cur)
            .map_err(|e| format!("Нет доступа к папке «{}»: {e}", cur.display()))?;
        for child_res in iter {
            let child = child_res
                .map_err(|e| format!("Ошибка чтения папки «{}»: {e}", cur.display()))?;
            let child_path = child.path();
            let cmeta = fs::symlink_metadata(&child_path)
                .map_err(|e| format!("Нет доступа к «{}»: {e}", child_path.display()))?;
            let c_reparse = (cmeta.file_attributes() & WIN_FILE_ATTRIBUTE_REPARSE_POINT) != 0;
            if c_reparse {
                clear_readonly_attribute(&child_path);
                if cmeta.is_dir() {
                    fs::remove_dir(&child_path)
                        .map_err(|e| format!("Не удалось удалить ссылку «{}»: {e}", child_path.display()))?;
                } else {
                    fs::remove_file(&child_path)
                        .map_err(|e| format!("Не удалось удалить ссылку «{}»: {e}", child_path.display()))?;
                }
            } else if cmeta.is_dir() {
                stack.push((child_path, false));
            } else {
                if let Err(e) = fs::remove_file(&child_path) {
                    if e.kind() == std::io::ErrorKind::PermissionDenied {
                        clear_readonly_attribute(&child_path);
                        fs::remove_file(&child_path).map_err(|e2| {
                            format!("Не удалось удалить файл «{}»: {e2}", child_path.display())
                        })?;
                    } else {
                        return Err(format!(
                            "Не удалось удалить файл «{}»: {e}",
                            child_path.display()
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Permanently deletes files/folders bypassing the Recycle Bin (`AD-14` §1).
/// Strictly rejects any invocation unless `confirmed == true` and rejects root drives/virtual URIs.
pub fn fs_delete_permanent(paths: Vec<String>, confirmed: bool) -> Result<usize, String> {
    if !confirmed {
        return Err("Необратимое удаление требует явного подтверждения пользователя".to_string());
    }
    if paths.is_empty() {
        return Err("Не выбраны элементы для удаления".to_string());
    }

    let mut unique_paths = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    for raw in &paths {
        if normalize_virtual_location(raw).is_some() {
            return Err("Нельзя удалить виртуальный раздел".to_string());
        }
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

    let mut deleted = 0usize;
    for p in &unique_paths {
        remove_path_permanently(Path::new(p))?;
        deleted += 1;
    }

    {
        let mut cache = lock_unpoisoned(thumbnail_cache());
        for p in &unique_paths {
            cache.invalidate_path(p);
        }
    }

    Ok(deleted)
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
/// SHA-256 streams, recursive searches, and folder-size jobs on `explorer` `SW_HIDE`, while
/// intentionally keeping `undo` history and active user `transfers` intact across window hides.
pub struct ExplorerRuntimeServices {
    sha256_cache: Mutex<Sha256LruCache>,
    sha256_active: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    sha256_seq: AtomicU64,
    suspended: Arc<AtomicBool>,
    pub watcher: ExplorerWatcherManager,
    pub search: ExplorerSearchManager,
    pub folder_sizes: Arc<ExplorerFolderSizeManager>,
    pub undo: Arc<ExplorerUndoStack>,
    pub transfers: Arc<ExplorerTransferManager>,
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
        let folder_sizes = Arc::new(ExplorerFolderSizeManager::with_suspended(Arc::clone(
            &suspended,
        )));
        let undo = Arc::new(ExplorerUndoStack::new(Arc::clone(&folder_sizes)));
        let transfers = Arc::new(ExplorerTransferManager::new(
            Arc::clone(&undo),
            Arc::clone(&folder_sizes),
        ));
        Self {
            sha256_cache: Mutex::new(Sha256LruCache::new(SHA256_CACHE_CAPACITY)),
            sha256_active: Arc::new(Mutex::new(HashMap::new())),
            sha256_seq: AtomicU64::new(0),
            watcher: ExplorerWatcherManager::with_suspended(Arc::clone(&suspended)),
            search: ExplorerSearchManager::with_suspended(Arc::clone(&suspended)),
            folder_sizes,
            undo,
            transfers,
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

    pub fn undo_status(&self) -> UndoStatus {
        self.undo.status()
    }

    pub fn undo_last(&self) -> Result<UndoResult, String> {
        self.undo.undo_last()
    }

    pub fn record_single_rename(&self, old_path: String, new_path: String, new_name: &str) {
        self.folder_sizes.invalidate_path_and_ancestors(&old_path);
        self.folder_sizes.invalidate_path_and_ancestors(&new_path);
        self.undo.push(UndoEntry::Rename {
            label: format!("Переименование «{new_name}»"),
            pairs: vec![UndoRenamePair { old_path, new_path }],
        });
    }

    pub fn record_trashed_records(&self, records: &[TrashedItemRecord]) {
        let mut undo_items = Vec::new();
        for rec in records {
            self.folder_sizes
                .invalidate_path_and_ancestors(&rec.original_path);
            if let Some(ref rb) = rec.recycle_bin_path {
                undo_items.push(UndoTrashItem {
                    original_path: rec.original_path.clone(),
                    recycle_bin_path: rb.clone(),
                });
            }
        }
        if !undo_items.is_empty() {
            let label = if undo_items.len() == 1 {
                let name = Path::new(&undo_items[0].original_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("объект");
                format!("Удаление «{name}»")
            } else {
                format!("Удаление ({})", undo_items.len())
            };
            self.undo.push(UndoEntry::Trash {
                label,
                items: undo_items,
            });
        }
    }

    pub fn fs_batch_rename(&self, pairs: Vec<BatchRenamePair>) -> Result<BatchRenameResult, String> {
        let res = execute_two_phase_batch_rename(pairs)?;
        let mut undo_pairs = Vec::with_capacity(res.old_paths.len());
        for (old_p, new_p) in res.old_paths.iter().zip(res.new_paths.iter()) {
            self.folder_sizes.invalidate_path_and_ancestors(old_p);
            self.folder_sizes.invalidate_path_and_ancestors(new_p);
            undo_pairs.push(UndoRenamePair {
                old_path: old_p.clone(),
                new_path: new_p.clone(),
            });
        }
        if !undo_pairs.is_empty() {
            let label = if undo_pairs.len() == 1 {
                let name = Path::new(&undo_pairs[0].new_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("объект");
                format!("Переименование «{name}»")
            } else {
                format!("Пакетное переименование ({})", undo_pairs.len())
            };
            self.undo.push(UndoEntry::Rename {
                label,
                pairs: undo_pairs,
            });
        }
        Ok(res)
    }

    pub fn fs_get_properties(&self, paths: Vec<String>) -> Result<ItemPropertiesDetails, String> {
        if paths.is_empty() {
            return Err("Не выбраны элементы для просмотра свойств".to_string());
        }
        if paths.len() == 1 {
            if let Some(virtual_uri) = normalize_virtual_location(&paths[0]) {
                let name = match virtual_uri {
                    VIRTUAL_RECENT_URI => "Недавние",
                    VIRTUAL_TRASH_URI => "Корзина",
                    VIRTUAL_NETWORK_URI => "Сеть",
                    _ => "Раздел",
                };
                return Ok(ItemPropertiesDetails {
                    paths: vec![virtual_uri.to_string()],
                    is_multi: false,
                    is_virtual: true,
                    name: name.to_string(),
                    parent_path: None,
                    is_dir: true,
                    item_count: 1,
                    file_count: 0,
                    folder_count: 1,
                    total_size_bytes: 0,
                    created_ms: 0,
                    modified_ms: 0,
                    accessed_ms: 0,
                    extension: String::new(),
                    category: "folder".to_string(),
                    is_hidden: false,
                    is_hidden_mixed: false,
                    is_readonly: true,
                    is_readonly_mixed: false,
                    is_system: false,
                    is_archive: false,
                    cached_sha256: None,
                    cached_folder_size: None,
                });
            }
        }

        let mut normalized = Vec::with_capacity(paths.len());
        let mut seen = HashSet::new();
        for raw in &paths {
            if normalize_virtual_location(raw).is_some() {
                return Err("Свойства недоступны для виртуальных разделов в группе".to_string());
            }
            let norm = normalize_windows_path(raw)?;
            if seen.insert(norm.to_lowercase()) {
                normalized.push(norm);
            }
        }

        if normalized.len() == 1 {
            let norm = normalized[0].clone();
            let p = Path::new(&norm);
            let meta = fs::metadata(p)
                .or_else(|_| fs::symlink_metadata(p))
                .map_err(|e| format!("Элемент не найден ({norm}): {e}"))?;
            let is_dir = meta.is_dir();
            let attrs = meta.file_attributes();
            let is_hidden = (attrs & FILE_ATTRIBUTE_HIDDEN.0) != 0;
            let is_readonly = (attrs & FILE_ATTRIBUTE_READONLY.0) != 0;
            let is_system = (attrs & FILE_ATTRIBUTE_SYSTEM.0) != 0;
            let is_archive = (attrs & FILE_ATTRIBUTE_ARCHIVE.0) != 0;
            let size_bytes = if is_dir { 0 } else { meta.len() };
            let created_ms = metadata_created_ms(&meta);
            let modified_ms = metadata_modified_ms(&meta);
            let accessed_ms = metadata_accessed_ms(&meta);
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
            let (category, _) = classify_entry(is_dir, &extension);
            let parent_path = compute_parent_path(&norm);
            let cached_sha256 = if is_dir {
                None
            } else {
                self.get_cached_sha256(&norm)
            };
            let cached_folder_size = if is_dir {
                self.folder_sizes.get_cached(&norm, modified_ms)
            } else {
                None
            };
            return Ok(ItemPropertiesDetails {
                paths: vec![norm],
                is_multi: false,
                is_virtual: false,
                name,
                parent_path,
                is_dir,
                item_count: 1,
                file_count: usize::from(!is_dir),
                folder_count: usize::from(is_dir),
                total_size_bytes: size_bytes,
                created_ms,
                modified_ms,
                accessed_ms,
                extension,
                category: category.to_string(),
                is_hidden,
                is_hidden_mixed: false,
                is_readonly,
                is_readonly_mixed: false,
                is_system,
                is_archive,
                cached_sha256,
                cached_folder_size,
            });
        }

        let mut file_count = 0usize;
        let mut folder_count = 0usize;
        let mut total_size_bytes = 0u64;
        let mut latest_modified_ms = 0u64;
        let mut earliest_created_ms = u64::MAX;
        let mut latest_accessed_ms = 0u64;
        let mut hidden_true = 0usize;
        let mut hidden_false = 0usize;
        let mut ro_true = 0usize;
        let mut ro_false = 0usize;
        let mut any_system = false;
        let mut any_archive = false;
        let mut common_parent: Option<String> = None;
        let mut parent_consistent = true;

        for norm in &normalized {
            let p = Path::new(norm);
            let meta = fs::metadata(p)
                .or_else(|_| fs::symlink_metadata(p))
                .map_err(|e| format!("Элемент не найден ({norm}): {e}"))?;
            if meta.is_dir() {
                folder_count += 1;
            } else {
                file_count += 1;
                total_size_bytes = total_size_bytes.saturating_add(meta.len());
            }
            let attrs = meta.file_attributes();
            if (attrs & FILE_ATTRIBUTE_HIDDEN.0) != 0 {
                hidden_true += 1;
            } else {
                hidden_false += 1;
            }
            if (attrs & FILE_ATTRIBUTE_READONLY.0) != 0 {
                ro_true += 1;
            } else {
                ro_false += 1;
            }
            if (attrs & FILE_ATTRIBUTE_SYSTEM.0) != 0 {
                any_system = true;
            }
            if (attrs & FILE_ATTRIBUTE_ARCHIVE.0) != 0 {
                any_archive = true;
            }
            let m_ms = metadata_modified_ms(&meta);
            let c_ms = metadata_created_ms(&meta);
            let a_ms = metadata_accessed_ms(&meta);
            if m_ms > latest_modified_ms {
                latest_modified_ms = m_ms;
            }
            if c_ms > 0 && c_ms < earliest_created_ms {
                earliest_created_ms = c_ms;
            }
            if a_ms > latest_accessed_ms {
                latest_accessed_ms = a_ms;
            }
            let parent = compute_parent_path(norm);
            if parent_consistent {
                match (&common_parent, &parent) {
                    (None, Some(par)) => common_parent = Some(par.clone()),
                    (Some(cur), Some(par)) if cur.eq_ignore_ascii_case(par) => {}
                    _ => {
                        common_parent = None;
                        parent_consistent = false;
                    }
                }
            }
        }

        let count = normalized.len();
        Ok(ItemPropertiesDetails {
            paths: normalized,
            is_multi: true,
            is_virtual: false,
            name: format!("Выбрано объектов: {count}"),
            parent_path: common_parent,
            is_dir: file_count == 0 && folder_count > 0,
            item_count: count,
            file_count,
            folder_count,
            total_size_bytes,
            created_ms: if earliest_created_ms == u64::MAX {
                0
            } else {
                earliest_created_ms
            },
            modified_ms: latest_modified_ms,
            accessed_ms: latest_accessed_ms,
            extension: String::new(),
            category: "multi".to_string(),
            is_hidden: hidden_true > 0 && hidden_false == 0,
            is_hidden_mixed: hidden_true > 0 && hidden_false > 0,
            is_readonly: ro_true > 0 && ro_false == 0,
            is_readonly_mixed: ro_true > 0 && ro_false > 0,
            is_system: any_system,
            is_archive: any_archive,
            cached_sha256: None,
            cached_folder_size: None,
        })
    }
}

// ======================= STORY 2.3 FILE OPS, UNDO, TRANSFERS, BATCH RENAME, PROPERTIES, OLE DND =======================

pub const MAX_UNDO_STACK_DEPTH: usize = 32;
pub const TRANSFER_CHUNK_BYTES: usize = 256 * 1024;
pub const TRANSFER_VISIBLE_THRESHOLD_MS: u64 = 400;
const TRANSFER_PROGRESS_EMIT_INTERVAL_MS: u64 = 60;

static BATCH_RENAME_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
static OUTBOUND_OLE_DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);

fn metadata_accessed_ms(meta: &fs::Metadata) -> u64 {
    meta.accessed()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Checks if `target_dir` equals `source_path` or is a descendant directory of `source_path`.
pub fn is_same_or_descendant_windows_path(source_path: &str, target_dir: &str) -> bool {
    let src = source_path.trim_end_matches('\\').to_lowercase();
    let dst = target_dir.trim_end_matches('\\').to_lowercase();
    if src.is_empty() || dst.is_empty() {
        return false;
    }
    if src == dst {
        return true;
    }
    let prefix = if src.ends_with(':') {
        format!("{src}\\")
    } else {
        format!("{src}\\")
    };
    dst.starts_with(&prefix)
}

fn windows_volume_prefix(norm: &str) -> String {
    let bytes = norm.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return format!("{}:", (bytes[0] as char).to_ascii_uppercase());
    }
    if let Some(rest) = norm.strip_prefix(r"\\") {
        let mut parts = rest.split('\\').filter(|p| !p.is_empty());
        if let (Some(srv), Some(share)) = (parts.next(), parts.next()) {
            return format!(r"\\{}\{}", srv.to_ascii_lowercase(), share.to_ascii_lowercase());
        }
    }
    String::new()
}

pub fn same_windows_volume(a: &str, b: &str) -> bool {
    let va = windows_volume_prefix(a);
    let vb = windows_volume_prefix(b);
    !va.is_empty() && va == vb
}

/// Resolves `"copy" | "move" | "auto"` transfer mode honoring Ctrl/Shift modifiers and volume parity.
pub fn resolve_transfer_mode(
    mode: &str,
    ctrl_held: bool,
    shift_held: bool,
    same_volume: bool,
) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "copy" => "copy",
        "move" | "cut" => "move",
        _ => {
            if ctrl_held {
                "copy"
            } else if shift_held {
                "move"
            } else if same_volume {
                "move"
            } else {
                "copy"
            }
        }
    }
}

fn join_windows_child(parent_norm: &str, child_name: &str) -> String {
    if parent_norm.ends_with('\\') {
        format!("{parent_norm}{child_name}")
    } else {
        format!("{parent_norm}\\{child_name}")
    }
}

/// Computes companion `$I...` Recycle Bin metadata file path for a `$R...` file path.
pub fn derive_recycle_bin_metadata_path(recycle_r_path: &str) -> Option<PathBuf> {
    let p = Path::new(recycle_r_path);
    let file_name = p.file_name()?.to_str()?;
    let rest = file_name
        .strip_prefix("$R")
        .or_else(|| file_name.strip_prefix("$r"))?;
    let parent = p.parent()?;
    Some(parent.join(format!("$I{rest}")))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoRenamePair {
    pub old_path: String,
    pub new_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoMovePair {
    pub from_path: String,
    pub to_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoTrashItem {
    pub original_path: String,
    pub recycle_bin_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoEntry {
    Rename {
        label: String,
        pairs: Vec<UndoRenamePair>,
    },
    Move {
        label: String,
        pairs: Vec<UndoMovePair>,
    },
    Trash {
        label: String,
        items: Vec<UndoTrashItem>,
    },
}

impl UndoEntry {
    pub fn label(&self) -> &str {
        match self {
            UndoEntry::Rename { label, .. }
            | UndoEntry::Move { label, .. }
            | UndoEntry::Trash { label, .. } => label,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UndoStatus {
    pub can_undo: bool,
    pub depth: usize,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    pub undone: bool,
    pub label: Option<String>,
    pub restored_paths: Vec<String>,
    pub affected_dirs: Vec<String>,
    pub remaining: usize,
}

pub struct ExplorerUndoStack {
    entries: Mutex<Vec<UndoEntry>>,
    folder_sizes: Arc<ExplorerFolderSizeManager>,
}

impl ExplorerUndoStack {
    pub fn new(folder_sizes: Arc<ExplorerFolderSizeManager>) -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
            folder_sizes,
        }
    }

    pub fn push(&self, entry: UndoEntry) {
        let mut guard = lock_unpoisoned(&self.entries);
        guard.push(entry);
        if guard.len() > MAX_UNDO_STACK_DEPTH {
            let overflow = guard.len() - MAX_UNDO_STACK_DEPTH;
            guard.drain(0..overflow);
        }
    }

    pub fn status(&self) -> UndoStatus {
        let guard = lock_unpoisoned(&self.entries);
        UndoStatus {
            can_undo: !guard.is_empty(),
            depth: guard.len(),
            label: guard.last().map(|e| e.label().to_string()),
        }
    }

    pub fn undo_last(&self) -> Result<UndoResult, String> {
        let entry = {
            let mut guard = lock_unpoisoned(&self.entries);
            let Some(top) = guard.pop() else {
                return Ok(UndoResult {
                    undone: false,
                    label: None,
                    restored_paths: Vec::new(),
                    affected_dirs: Vec::new(),
                    remaining: 0,
                });
            };
            top
        };

        let label = entry.label().to_string();
        let exec_res = self.execute_undo(&entry);
        match exec_res {
            Ok((restored_paths, affected_dirs)) => {
                let remaining = lock_unpoisoned(&self.entries).len();
                Ok(UndoResult {
                    undone: true,
                    label: Some(label),
                    restored_paths,
                    affected_dirs,
                    remaining,
                })
            }
            Err(err) => {
                // Safe abort: never overwrite newer files; restore entry? Keep popped only if non-recoverable or push back on collision?
                // Do not re-push stale/occupied entries so user isn't stuck on an un-undoable top item.
                Err(err)
            }
        }
    }

    fn execute_undo(&self, entry: &UndoEntry) -> Result<(Vec<String>, Vec<String>), String> {
        let mut affected = HashSet::new();
        let mut restored = Vec::new();

        match entry {
            UndoEntry::Rename { pairs, .. } => {
                let reverse_pairs: Vec<BatchRenamePair> = pairs
                    .iter()
                    .filter_map(|p| {
                        let old_name = Path::new(&p.old_path)
                            .file_name()
                            .and_then(|n| n.to_str())?
                            .to_string();
                        Some(BatchRenamePair {
                            old_path: p.new_path.clone(),
                            new_name: old_name,
                        })
                    })
                    .collect();
                let res = execute_two_phase_batch_rename(reverse_pairs)?;
                for (old_p, new_p) in res.old_paths.iter().zip(res.new_paths.iter()) {
                    self.folder_sizes.invalidate_path_and_ancestors(old_p);
                    self.folder_sizes.invalidate_path_and_ancestors(new_p);
                    if let Some(par) = compute_parent_path(new_p) {
                        affected.insert(par);
                    }
                    restored.push(new_p.clone());
                }
            }
            UndoEntry::Move { pairs, .. } => {
                // Pre-validate every reverse move cleanly before mutating disk
                for pair in pairs {
                    if fs::symlink_metadata(&pair.to_path).is_err() {
                        return Err(format!(
                            "Невозможно отменить перемещение: элемент не найден ({})",
                            pair.to_path
                        ));
                    }
                    let dst = Path::new(&pair.from_path);
                    if dst.exists() || fs::symlink_metadata(dst).is_ok() {
                        return Err(format!(
                            "Невозможно отменить перемещение: путь уже занят ({})",
                            pair.from_path
                        ));
                    }
                    let parent = dst.parent().ok_or_else(|| {
                        format!("Не удалось определить папку назначения для {}", pair.from_path)
                    })?;
                    if !parent.is_dir() {
                        return Err(format!(
                            "Исходная папка больше не существует: {}",
                            parent.display()
                        ));
                    }
                }
                for pair in pairs {
                    move_path_safe(Path::new(&pair.to_path), Path::new(&pair.from_path))?;
                    {
                        let mut cache = lock_unpoisoned(thumbnail_cache());
                        cache.invalidate_path(&pair.to_path);
                        cache.invalidate_path(&pair.from_path);
                    }
                    self.folder_sizes.invalidate_path_and_ancestors(&pair.to_path);
                    self.folder_sizes
                        .invalidate_path_and_ancestors(&pair.from_path);
                    if let Some(p1) = compute_parent_path(&pair.to_path) {
                        affected.insert(p1);
                    }
                    if let Some(p2) = compute_parent_path(&pair.from_path) {
                        affected.insert(p2);
                    }
                    restored.push(pair.from_path.clone());
                }
            }
            UndoEntry::Trash { items, .. } => {
                // Pre-validate all Recycle Bin `$R` entries & destination freedom before moving
                for item in items {
                    if fs::symlink_metadata(&item.recycle_bin_path).is_err() {
                        return Err(format!(
                            "Невозможно восстановить из корзины: объект уже удалён или перемещён ({})",
                            item.original_path
                        ));
                    }
                    let dst = Path::new(&item.original_path);
                    if dst.exists() || fs::symlink_metadata(dst).is_ok() {
                        return Err(format!(
                            "Невозможно восстановить: объект уже существует по пути {}",
                            item.original_path
                        ));
                    }
                    let parent = dst.parent().ok_or_else(|| {
                        format!("Не удалось определить исходную папку для {}", item.original_path)
                    })?;
                    if !parent.is_dir() {
                        return Err(format!(
                            "Исходная папка больше не существует: {}",
                            parent.display()
                        ));
                    }
                }
                for item in items {
                    move_path_safe(
                        Path::new(&item.recycle_bin_path),
                        Path::new(&item.original_path),
                    )?;
                    // Remove companion `$I...` metadata file from `$Recycle.Bin\<SID>\` cleanly
                    if let Some(meta_path) = derive_recycle_bin_metadata_path(&item.recycle_bin_path)
                    {
                        let _ = fs::remove_file(&meta_path);
                    }
                    {
                        let mut cache = lock_unpoisoned(thumbnail_cache());
                        cache.invalidate_path(&item.original_path);
                    }
                    self.folder_sizes
                        .invalidate_path_and_ancestors(&item.original_path);
                    if let Some(par) = compute_parent_path(&item.original_path) {
                        affected.insert(par);
                    }
                    restored.push(item.original_path.clone());
                }
                affected.insert(VIRTUAL_TRASH_URI.to_string());
            }
        }

        let mut dirs: Vec<String> = affected.into_iter().collect();
        dirs.sort_by(|a, b| natural_cmp(a, b));
        Ok((restored, dirs))
    }
}

fn copy_dir_reparse_point(src: &Path, dst: &Path) -> Result<(), String> {
    if let Ok(link_target) = fs::read_link(src) {
        if std::os::windows::fs::symlink_dir(&link_target, dst).is_ok() {
            return Ok(());
        }
    }
    fs::create_dir_all(dst)
        .map_err(|e| format!("Не удалось создать папку «{}»: {e}", dst.display()))
}

fn copy_tree_simple(src: &Path, dst: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(src)
        .map_err(|e| format!("Не удалось прочитать «{}»: {e}", src.display()))?;
    let is_reparse = (meta.file_attributes() & WIN_FILE_ATTRIBUTE_REPARSE_POINT) != 0;
    if meta.is_dir() && is_reparse {
        return copy_dir_reparse_point(src, dst);
    }
    if meta.is_dir() {
        fs::create_dir_all(dst)
            .map_err(|e| format!("Не удалось создать папку «{}»: {e}", dst.display()))?;
        for entry in fs::read_dir(src)
            .map_err(|e| format!("Не удалось прочитать папку «{}»: {e}", src.display()))?
        {
            let entry = entry.map_err(|e| format!("Ошибка чтения папки: {e}"))?;
            copy_tree_simple(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dst)
            .map(|_| ())
            .map_err(|e| format!("Не удалось скопировать «{}»: {e}", src.display()))
    }
}

fn move_path_safe(src: &Path, dst: &Path) -> Result<(), String> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            // Cross-volume move fallback
            copy_tree_simple(src, dst)?;
            remove_path_permanently(src)?;
            Ok(())
        }
    }
}

// ======================= ATOMIC TWO-PHASE BATCH RENAME =======================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenamePair {
    pub old_path: String,
    pub new_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenameResult {
    pub renamed: Vec<FileEntry>,
    pub old_paths: Vec<String>,
    pub new_paths: Vec<String>,
}

struct PlannedRename {
    old_norm: String,
    new_norm: String,
    new_name: String,
    parent_norm: String,
}

fn execute_two_phase_batch_rename(pairs: Vec<BatchRenamePair>) -> Result<BatchRenameResult, String> {
    if pairs.is_empty() {
        return Err("Список элементов для переименования пуст".to_string());
    }

    let mut planned: Vec<PlannedRename> = Vec::with_capacity(pairs.len());
    let mut seen_old = HashSet::new();
    let mut seen_new = HashSet::new();
    let mut all_old_low = HashSet::new();

    for pair in pairs {
        if normalize_virtual_location(&pair.old_path).is_some() {
            return Err("Нельзя переименовать виртуальный раздел".to_string());
        }
        let old_norm = normalize_windows_path(&pair.old_path)?;
        if is_root_path(&old_norm) {
            return Err(format!("Нельзя переименовать корневой диск: {old_norm}"));
        }
        let old_p = Path::new(&old_norm);
        if fs::symlink_metadata(old_p).is_err() {
            return Err(format!("Элемент не найден: {old_norm}"));
        }
        let valid_name = validate_windows_filename(&pair.new_name)?;
        let parent_norm = compute_parent_path(&old_norm)
            .ok_or_else(|| format!("Не удалось определить родительскую папку: {old_norm}"))?;
        let new_norm = join_windows_child(&parent_norm, &valid_name);

        let old_low = old_norm.to_lowercase();
        let new_low = new_norm.to_lowercase();
        if !seen_old.insert(old_low.clone()) {
            return Err(format!("Дублирующийся исходный путь: {old_norm}"));
        }
        if !seen_new.insert(new_low) {
            return Err(format!("Конфликт имён в пакете: «{valid_name}» повторяется"));
        }
        all_old_low.insert(old_low);
        planned.push(PlannedRename {
            old_norm,
            new_norm,
            new_name: valid_name,
            parent_norm,
        });
    }

    // Filter out exact no-ops while keeping case-only changes (e.g. `a.txt -> A.txt`)
    let active: Vec<PlannedRename> = planned
        .into_iter()
        .filter(|p| p.old_norm != p.new_norm)
        .collect();
    if active.is_empty() {
        return Ok(BatchRenameResult {
            renamed: Vec::new(),
            old_paths: Vec::new(),
            new_paths: Vec::new(),
        });
    }

    // Pre-validate that no target collides with an unrelated existing file on disk
    for item in &active {
        let new_low = item.new_norm.to_lowercase();
        if !all_old_low.contains(&new_low) {
            let dst = Path::new(&item.new_norm);
            if dst.exists() || fs::symlink_metadata(dst).is_ok() {
                return Err(format!("Элемент «{}» уже существует", item.new_name));
            }
        }
    }

    // Phase 1: move every participating source to a unique sibling temporary name
    let pid = std::process::id();
    let seq = BATCH_RENAME_TEMP_SEQ.fetch_add(1, AtomicOrdering::Relaxed) + 1;
    let mut temp_paths: Vec<String> = Vec::with_capacity(active.len());
    let mut phase1_done: Vec<(String, String)> = Vec::with_capacity(active.len());

    for (idx, item) in active.iter().enumerate() {
        let mut attempt = 0usize;
        let tmp_norm = loop {
            let tmp_name = if attempt == 0 {
                format!(".__prismbar_ren_{pid}_{seq}_{idx}")
            } else {
                format!(".__prismbar_ren_{pid}_{seq}_{idx}_{attempt}")
            };
            let cand = join_windows_child(&item.parent_norm, &tmp_name);
            let p = Path::new(&cand);
            if !p.exists() && fs::symlink_metadata(p).is_err() {
                break cand;
            }
            attempt += 1;
        };
        if let Err(e) = fs::rename(&item.old_norm, &tmp_norm) {
            // Roll back completed Phase 1 renames
            for (orig, tmp) in phase1_done.iter().rev() {
                let _ = fs::rename(tmp, orig);
            }
            return Err(format!(
                "Не удалось переименовать «{}»: {e}",
                item.old_norm
            ));
        }
        phase1_done.push((item.old_norm.clone(), tmp_norm.clone()));
        temp_paths.push(tmp_norm);
    }

    // Phase 2: move every temp path to its final target name
    let mut phase2_done: Vec<(String, String)> = Vec::with_capacity(active.len());
    for (idx, item) in active.iter().enumerate() {
        let tmp_norm = &temp_paths[idx];
        if let Err(e) = fs::rename(tmp_norm, &item.new_norm) {
            // Roll back Phase 2 back to temp names, then roll back Phase 1 back to original paths
            for (tmp, final_p) in phase2_done.iter().rev() {
                let _ = fs::rename(final_p, tmp);
            }
            for (orig, tmp) in phase1_done.iter().rev() {
                let _ = fs::rename(tmp, orig);
            }
            return Err(format!(
                "Не удалось завершить переименование в «{}»: {e}",
                item.new_name
            ));
        }
        phase2_done.push((tmp_norm.clone(), item.new_norm.clone()));
    }

    let mut renamed = Vec::with_capacity(active.len());
    let mut old_paths = Vec::with_capacity(active.len());
    let mut new_paths = Vec::with_capacity(active.len());

    {
        let mut cache = lock_unpoisoned(thumbnail_cache());
        for item in &active {
            cache.invalidate_path(&item.old_norm);
            cache.invalidate_path(&item.new_norm);
        }
    }

    for item in active {
        let p = Path::new(&item.new_norm);
        let meta = fs::metadata(p).ok().or_else(|| fs::symlink_metadata(p).ok());
        let is_dir = p.is_dir();
        renamed.push(build_file_entry(
            item.new_name,
            item.new_norm.clone(),
            meta.as_ref(),
            is_dir,
        ));
        old_paths.push(item.old_norm);
        new_paths.push(item.new_norm);
    }

    Ok(BatchRenameResult {
        renamed,
        old_paths,
        new_paths,
    })
}

// ======================= CHUNKED PAUSEABLE / CANCELABLE TRANSFER MANAGER =======================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TransferRequest {
    pub sources: Vec<String>,
    pub target_dir: String,
    /// `"copy"` | `"move"` | `"auto"`
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TransferConflictInfo {
    pub source_path: String,
    pub target_path: String,
    pub item_name: String,
    pub is_dir: bool,
    pub source_size: u64,
    pub target_size: u64,
    pub source_modified_ms: u64,
    pub target_modified_ms: u64,
    pub remaining_items: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgressEvent {
    pub job_id: String,
    /// `"copy"` | `"move"`
    pub operation: String,
    /// `"running"` | `"paused"` | `"conflict"` | `"completed"` | `"canceled"` | `"error"`
    pub status: String,
    pub visible: bool,
    pub current_item: String,
    pub source_dir: String,
    pub target_dir: String,
    pub total_items: usize,
    pub completed_items: usize,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub speed_bytes_per_sec: u64,
    pub eta_seconds: Option<u64>,
    pub conflict: Option<TransferConflictInfo>,
    pub completed_paths: Vec<String>,
    pub affected_dirs: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConflictDecision {
    Replace,
    Skip,
    KeepBoth,
    Cancel,
}

impl ConflictDecision {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "replace" | "overwrite" => Ok(Self::Replace),
            "skip" => Ok(Self::Skip),
            "keep_both" | "keepboth" | "rename" => Ok(Self::KeepBoth),
            "cancel" => Ok(Self::Cancel),
            other => Err(format!("Неизвестное решение конфликта: {other}")),
        }
    }
}

struct TransferJobControl {
    state: Mutex<TransferControlState>,
    cvar: Condvar,
}

struct TransferControlState {
    paused: bool,
    canceled: bool,
    waiting_conflict: bool,
    conflict_response: Option<(ConflictDecision, bool)>,
}

impl TransferJobControl {
    fn new() -> Self {
        Self {
            state: Mutex::new(TransferControlState {
                paused: false,
                canceled: false,
                waiting_conflict: false,
                conflict_response: None,
            }),
            cvar: Condvar::new(),
        }
    }

    fn is_canceled(&self) -> bool {
        lock_unpoisoned(&self.state).canceled
    }

    fn wait_if_paused(&self, on_pause_change: &mut dyn FnMut(bool)) -> bool {
        let mut st = lock_unpoisoned(&self.state);
        if st.canceled {
            return true;
        }
        if !st.paused {
            return false;
        }
        on_pause_change(true);
        while st.paused && !st.canceled {
            st = self.cvar.wait(st).unwrap_or_else(|e| e.into_inner());
        }
        let canceled = st.canceled;
        drop(st);
        if !canceled {
            on_pause_change(false);
        }
        canceled
    }

    fn prepare_conflict(&self) {
        let mut st = lock_unpoisoned(&self.state);
        st.waiting_conflict = true;
        st.conflict_response = None;
    }

    fn wait_for_conflict_decision(&self) -> (ConflictDecision, bool) {
        let mut st = lock_unpoisoned(&self.state);
        loop {
            if st.canceled {
                st.waiting_conflict = false;
                return (ConflictDecision::Cancel, false);
            }
            if let Some(resp) = st.conflict_response.take() {
                st.waiting_conflict = false;
                return resp;
            }
            st = self.cvar.wait(st).unwrap_or_else(|e| e.into_inner());
        }
    }
}

pub struct ExplorerTransferManager {
    jobs: Arc<Mutex<HashMap<String, Arc<TransferJobControl>>>>,
    seq: AtomicU64,
    undo: Arc<ExplorerUndoStack>,
    folder_sizes: Arc<ExplorerFolderSizeManager>,
    visibility_threshold_ms: AtomicU64,
}

impl ExplorerTransferManager {
    pub fn new(
        undo: Arc<ExplorerUndoStack>,
        folder_sizes: Arc<ExplorerFolderSizeManager>,
    ) -> Self {
        Self {
            jobs: Arc::new(Mutex::new(HashMap::new())),
            seq: AtomicU64::new(0),
            undo,
            folder_sizes,
            visibility_threshold_ms: AtomicU64::new(TRANSFER_VISIBLE_THRESHOLD_MS),
        }
    }

    #[cfg(test)]
    pub fn set_visibility_threshold_ms_for_test(&self, ms: u64) {
        self.visibility_threshold_ms
            .store(ms, AtomicOrdering::Release);
    }

    pub fn pause_transfer(&self, job_id: &str, paused: bool) -> Result<(), String> {
        let ctrl = lock_unpoisoned(&self.jobs)
            .get(job_id)
            .cloned()
            .ok_or_else(|| format!("Операция переноса не найдена: {job_id}"))?;
        let mut st = lock_unpoisoned(&ctrl.state);
        st.paused = paused;
        ctrl.cvar.notify_all();
        Ok(())
    }

    pub fn cancel_transfer(&self, job_id: &str) -> Result<(), String> {
        let ctrl = lock_unpoisoned(&self.jobs)
            .get(job_id)
            .cloned()
            .ok_or_else(|| format!("Операция переноса не найдена: {job_id}"))?;
        let mut st = lock_unpoisoned(&ctrl.state);
        st.canceled = true;
        st.paused = false;
        ctrl.cvar.notify_all();
        Ok(())
    }

    pub fn resolve_conflict(
        &self,
        job_id: &str,
        action: &str,
        apply_to_all: bool,
    ) -> Result<(), String> {
        let decision = ConflictDecision::parse(action)?;
        let ctrl = lock_unpoisoned(&self.jobs)
            .get(job_id)
            .cloned()
            .ok_or_else(|| format!("Операция переноса не найдена: {job_id}"))?;
        let mut st = lock_unpoisoned(&ctrl.state);
        if decision == ConflictDecision::Cancel {
            st.canceled = true;
            st.paused = false;
        } else {
            st.conflict_response = Some((decision, apply_to_all));
        }
        ctrl.cvar.notify_all();
        Ok(())
    }

    pub fn start_transfer<F>(
        &self,
        req: TransferRequest,
        emit: F,
    ) -> Result<String, String>
    where
        F: Fn(TransferProgressEvent) + Send + Sync + 'static,
    {
        if req.sources.is_empty() {
            return Err("Не выбраны объекты для переноса".to_string());
        }
        if normalize_virtual_location(&req.target_dir).is_some() {
            return Err("Нельзя вставлять или переносить файлы в виртуальный раздел".to_string());
        }
        let target_dir = normalize_windows_path(&req.target_dir)?;
        if !Path::new(&target_dir).is_dir() {
            return Err(format!("Папка назначения не найдена: {target_dir}"));
        }

        let mut sources = Vec::with_capacity(req.sources.len());
        let mut seen = HashSet::new();
        for raw in &req.sources {
            if normalize_virtual_location(raw).is_some() {
                return Err("Нельзя копировать или перемещать виртуальные разделы".to_string());
            }
            let norm = normalize_windows_path(raw)?;
            if is_root_path(&norm) {
                return Err(format!("Нельзя перенести корневой диск: {norm}"));
            }
            if fs::symlink_metadata(&norm).is_err() {
                return Err(format!("Исходный объект не найден: {norm}"));
            }
            if is_same_or_descendant_windows_path(&norm, &target_dir) {
                return Err("Нельзя скопировать или переместить папку саму в себя".to_string());
            }
            if seen.insert(norm.to_lowercase()) {
                sources.push(norm);
            }
        }

        let ctrl_held =
            unsafe { (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
        let shift_held =
            unsafe { (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
        let same_vol = same_windows_volume(&sources[0], &target_dir);
        let operation = resolve_transfer_mode(&req.mode, ctrl_held, shift_held, same_vol).to_string();

        // Moving every source into its own existing parent directory is a no-op; reject cleanly
        if operation == "move" {
            let all_same_parent = sources.iter().all(|s| {
                compute_parent_path(s)
                    .map(|p| p.eq_ignore_ascii_case(&target_dir))
                    .unwrap_or(false)
            });
            if all_same_parent {
                return Err("Элементы уже находятся в этой папке".to_string());
            }
        }

        let source_dir = compute_parent_path(&sources[0]).unwrap_or_default();
        let job_id = format!(
            "xfer-{}",
            self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1
        );
        let ctrl = Arc::new(TransferJobControl::new());
        lock_unpoisoned(&self.jobs).insert(job_id.clone(), Arc::clone(&ctrl));

        let jobs_arc = Arc::clone(&self.jobs);
        let undo_arc = Arc::clone(&self.undo);
        let folder_sizes_arc = Arc::clone(&self.folder_sizes);
        let job_id_thread = job_id.clone();
        let vis_threshold = Duration::from_millis(
            self.visibility_threshold_ms.load(AtomicOrdering::Acquire),
        );

        thread::Builder::new()
            .name(format!("explorer-{job_id_thread}"))
            .spawn(move || {
                struct JobCleanup {
                    map: Arc<Mutex<HashMap<String, Arc<TransferJobControl>>>>,
                    id: String,
                }
                impl Drop for JobCleanup {
                    fn drop(&mut self) {
                        lock_unpoisoned(&self.map).remove(&self.id);
                    }
                }
                let _cleanup = JobCleanup {
                    map: jobs_arc,
                    id: job_id_thread.clone(),
                };

                run_transfer_job(
                    job_id_thread,
                    operation,
                    sources,
                    source_dir,
                    target_dir,
                    ctrl,
                    undo_arc,
                    folder_sizes_arc,
                    vis_threshold,
                    emit,
                );
            })
            .map_err(|e| format!("Не удалось запустить фоновый перенос файлов: {e}"))?;

        Ok(job_id)
    }
}

fn measure_source_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    let is_reparse = (meta.file_attributes() & WIN_FILE_ATTRIBUTE_REPARSE_POINT) != 0;
    if !meta.is_dir() || is_reparse {
        return meta.len();
    }
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    let mut visited = 0usize;
    while let Some(dir) = stack.pop() {
        let Ok(iter) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in iter.flatten() {
            visited += 1;
            if visited > MAX_FOLDER_SIZE_ENTRIES {
                return total;
            }
            let p = entry.path();
            let Ok(m) = fs::symlink_metadata(&p) else {
                continue;
            };
            if (m.file_attributes() & WIN_FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                continue;
            }
            if m.is_dir() {
                stack.push(p);
            } else {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}

#[allow(clippy::too_many_arguments)]
fn run_transfer_job<F>(
    job_id: String,
    operation: String,
    sources: Vec<String>,
    source_dir: String,
    target_dir: String,
    ctrl: Arc<TransferJobControl>,
    undo: Arc<ExplorerUndoStack>,
    folder_sizes: Arc<ExplorerFolderSizeManager>,
    visibility_threshold: Duration,
    emit: F,
) where
    F: Fn(TransferProgressEvent) + Send + Sync + 'static,
{
    let total_items = sources.len();
    let total_bytes: u64 = sources
        .iter()
        .map(|s| measure_source_bytes(Path::new(s)))
        .fold(0u64, u64::saturating_add);

    let started_at = Instant::now();
    let mut active_duration = Duration::ZERO;
    let mut last_tick = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut became_visible = false;
    let mut transferred_bytes = 0u64;
    let mut completed_items = 0usize;
    let mut current_item = String::new();
    let mut completed_paths: Vec<String> = Vec::new();
    let mut moved_pairs: Vec<UndoMovePair> = Vec::new();
    let mut affected_dirs: HashSet<String> = HashSet::new();
    affected_dirs.insert(target_dir.clone());
    let mut apply_all_decision: Option<ConflictDecision> = None;

    let compute_speed_eta = |transferred: u64, active_dur: Duration| -> (u64, Option<u64>) {
        let secs = active_dur.as_secs_f64();
        if secs <= 0.005 || transferred == 0 {
            return (0, None);
        }
        let speed = (transferred as f64 / secs) as u64;
        if speed == 0 {
            return (0, None);
        }
        let rem = total_bytes.saturating_sub(transferred);
        let eta = Some(rem.saturating_add(speed - 1) / speed);
        (speed, eta)
    };

    let mut emit_state = |status: &str,
                          force: bool,
                          cur_item: &str,
                          comp_items: usize,
                          xfer_bytes: u64,
                          active_dur: Duration,
                          conflict: Option<TransferConflictInfo>,
                          comp_paths: &[String],
                          aff_dirs: &HashSet<String>,
                          err: Option<String>| {
        if started_at.elapsed() >= visibility_threshold
            || status == "conflict"
            || status == "paused"
        {
            became_visible = true;
        }
        let is_terminal = matches!(status, "completed" | "canceled" | "error");
        if !force
            && !is_terminal
            && (!became_visible
                || last_emit.elapsed() < Duration::from_millis(TRANSFER_PROGRESS_EMIT_INTERVAL_MS))
        {
            return;
        }
        last_emit = Instant::now();
        let (speed, eta) = compute_speed_eta(xfer_bytes, active_dur);
        let mut dirs_vec: Vec<String> = aff_dirs.iter().cloned().collect();
        dirs_vec.sort_by(|a, b| natural_cmp(a, b));
        emit(TransferProgressEvent {
            job_id: job_id.clone(),
            operation: operation.clone(),
            status: status.to_string(),
            visible: became_visible,
            current_item: cur_item.to_string(),
            source_dir: source_dir.clone(),
            target_dir: target_dir.clone(),
            total_items,
            completed_items: comp_items,
            total_bytes,
            transferred_bytes: xfer_bytes,
            speed_bytes_per_sec: speed,
            eta_seconds: eta,
            conflict,
            completed_paths: comp_paths.to_vec(),
            affected_dirs: dirs_vec,
            error: err,
        });
    };

    let mut transfer_error: Option<String> = None;
    let mut was_canceled = false;

    for (idx, src_norm) in sources.iter().enumerate() {
        let now = Instant::now();
        active_duration += now.saturating_duration_since(last_tick);
        last_tick = now;

        // Check pause/cancel before item
        let mut pause_hook = |paused_now: bool| {
            let t = Instant::now();
            if paused_now {
                active_duration += t.saturating_duration_since(last_tick);
                emit_state(
                    "paused",
                    true,
                    &current_item,
                    completed_items,
                    transferred_bytes,
                    active_duration,
                    None,
                    &completed_paths,
                    &affected_dirs,
                    None,
                );
            } else {
                last_tick = t;
                emit_state(
                    "running",
                    true,
                    &current_item,
                    completed_items,
                    transferred_bytes,
                    active_duration,
                    None,
                    &completed_paths,
                    &affected_dirs,
                    None,
                );
            }
        };
        if ctrl.wait_if_paused(&mut pause_hook) {
            was_canceled = true;
            break;
        }

        let src_path = Path::new(src_norm);
        let src_meta = match fs::symlink_metadata(src_path) {
            Ok(m) => m,
            Err(e) => {
                transfer_error = Some(format!("Исходный элемент не найден ({src_norm}): {e}"));
                break;
            }
        };
        let is_dir = src_meta.is_dir();
        let item_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("item")
            .to_string();
        current_item = item_name.clone();
        if let Some(sp) = compute_parent_path(src_norm) {
            affected_dirs.insert(sp);
        }

        let src_in_target_dir = compute_parent_path(src_norm)
            .map(|p| p.eq_ignore_ascii_case(&target_dir))
            .unwrap_or(false);

        if operation == "move" && src_in_target_dir {
            completed_items += 1;
            continue;
        }

        let mut dst_norm = if operation == "copy" && src_in_target_dir {
            match generate_copy_dedup_name(Path::new(&target_dir), &item_name, is_dir) {
                Ok(dedup) => join_windows_child(&target_dir, &dedup),
                Err(e) => {
                    transfer_error = Some(e);
                    break;
                }
            }
        } else {
            join_windows_child(&target_dir, &item_name)
        };

        // Check destination collision
        let mut replace_existing = false;
        let dst_path_check = Path::new(&dst_norm);
        if dst_path_check.exists() || fs::symlink_metadata(dst_path_check).is_ok() {
            let decision = if let Some(d) = apply_all_decision {
                d
            } else {
                let target_meta = fs::metadata(dst_path_check)
                    .or_else(|_| fs::symlink_metadata(dst_path_check))
                    .ok();
                let conflict_info = TransferConflictInfo {
                    source_path: src_norm.clone(),
                    target_path: dst_norm.clone(),
                    item_name: item_name.clone(),
                    is_dir,
                    source_size: if is_dir { 0 } else { src_meta.len() },
                    target_size: target_meta
                        .as_ref()
                        .map(|m| if m.is_dir() { 0 } else { m.len() })
                        .unwrap_or(0),
                    source_modified_ms: metadata_modified_ms(&src_meta),
                    target_modified_ms: target_meta
                        .as_ref()
                        .map(metadata_modified_ms)
                        .unwrap_or(0),
                    remaining_items: total_items.saturating_sub(idx),
                };
                let t = Instant::now();
                active_duration += t.saturating_duration_since(last_tick);
                ctrl.prepare_conflict();
                emit_state(
                    "conflict",
                    true,
                    &current_item,
                    completed_items,
                    transferred_bytes,
                    active_duration,
                    Some(conflict_info),
                    &completed_paths,
                    &affected_dirs,
                    None,
                );
                let (dec, all) = ctrl.wait_for_conflict_decision();
                last_tick = Instant::now();
                if all && dec != ConflictDecision::Cancel {
                    apply_all_decision = Some(dec);
                }
                dec
            };

            match decision {
                ConflictDecision::Cancel => {
                    was_canceled = true;
                    break;
                }
                ConflictDecision::Skip => {
                    transferred_bytes = transferred_bytes
                        .saturating_add(measure_source_bytes(src_path));
                    completed_items += 1;
                    emit_state(
                        "running",
                        false,
                        &current_item,
                        completed_items,
                        transferred_bytes,
                        active_duration,
                        None,
                        &completed_paths,
                        &affected_dirs,
                        None,
                    );
                    continue;
                }
                ConflictDecision::KeepBoth => {
                    match generate_unique_child_name(Path::new(&target_dir), &item_name, is_dir) {
                        Ok(uniq) => dst_norm = join_windows_child(&target_dir, &uniq),
                        Err(e) => {
                            transfer_error = Some(e);
                            break;
                        }
                    }
                }
                ConflictDecision::Replace => {
                    replace_existing = true;
                }
            }
        }

        // Fast-path Move on same volume (instant O(1) rename with reversible staging backup on Replace)
        let mut fast_moved = false;
        if operation == "move" && same_windows_volume(src_norm, &dst_norm) {
            let mut staged_backup: Option<String> = None;
            let mut ready_for_rename = true;
            if replace_existing {
                let pid = std::process::id();
                let mut bak_candidate = String::new();
                for attempt in 0u32..1000 {
                    let name = format!(".__prismbar_bak_{pid}_{job_id}_{idx}_{attempt}");
                    let full = join_windows_child(&target_dir, &name);
                    if fs::symlink_metadata(&full).is_err() {
                        bak_candidate = full;
                        break;
                    }
                }
                if !bak_candidate.is_empty() && fs::rename(&dst_norm, &bak_candidate).is_ok() {
                    staged_backup = Some(bak_candidate);
                } else {
                    ready_for_rename = false;
                }
            }
            if ready_for_rename && fs::rename(src_path, &dst_norm).is_ok() {
                fast_moved = true;
                if let Some(bak) = staged_backup.take() {
                    let _ = remove_path_permanently(Path::new(&bak));
                }
                transferred_bytes =
                    transferred_bytes.saturating_add(measure_source_bytes(Path::new(&dst_norm)));
                moved_pairs.push(UndoMovePair {
                    from_path: src_norm.clone(),
                    to_path: dst_norm.clone(),
                });
                completed_paths.push(dst_norm.clone());
                completed_items += 1;
                {
                    let mut cache = lock_unpoisoned(thumbnail_cache());
                    cache.invalidate_path(src_norm);
                    cache.invalidate_path(&dst_norm);
                }
                folder_sizes.invalidate_path_and_ancestors(src_norm);
                folder_sizes.invalidate_path_and_ancestors(&dst_norm);
                emit_state(
                    "running",
                    false,
                    &current_item,
                    completed_items,
                    transferred_bytes,
                    active_duration,
                    None,
                    &completed_paths,
                    &affected_dirs,
                    None,
                );
            } else if let Some(bak) = staged_backup.take() {
                // Restore original destination before falling through to chunked copy
                let _ = fs::rename(&bak, &dst_norm);
            }
        }

        if fast_moved {
            continue;
        }

        // Chunked 256 KiB transfer (copy, or cross-volume move)
        if replace_existing {
            if let Err(e) = remove_path_permanently(Path::new(&dst_norm)) {
                transfer_error = Some(e);
                break;
            }
        }

        let copy_res = copy_entry_chunked(
            src_path,
            Path::new(&dst_norm),
            &ctrl,
            &mut |ev| match ev {
                TransferChunkEvent::Bytes(delta_bytes) => {
                    transferred_bytes = transferred_bytes.saturating_add(delta_bytes);
                    let now = Instant::now();
                    active_duration += now.saturating_duration_since(last_tick);
                    last_tick = now;
                    emit_state(
                        "running",
                        false,
                        &current_item,
                        completed_items,
                        transferred_bytes,
                        active_duration,
                        None,
                        &completed_paths,
                        &affected_dirs,
                        None,
                    );
                }
                TransferChunkEvent::Paused(paused_now) => {
                    let t = Instant::now();
                    if paused_now {
                        active_duration += t.saturating_duration_since(last_tick);
                        emit_state(
                            "paused",
                            true,
                            &current_item,
                            completed_items,
                            transferred_bytes,
                            active_duration,
                            None,
                            &completed_paths,
                            &affected_dirs,
                            None,
                        );
                    } else {
                        last_tick = t;
                        emit_state(
                            "running",
                            true,
                            &current_item,
                            completed_items,
                            transferred_bytes,
                            active_duration,
                            None,
                            &completed_paths,
                            &affected_dirs,
                            None,
                        );
                    }
                }
            },
        );

        match copy_res {
            Ok(()) => {
                if operation == "move" {
                    if let Err(e) = remove_path_permanently(src_path) {
                        transfer_error = Some(e);
                        break;
                    }
                    moved_pairs.push(UndoMovePair {
                        from_path: src_norm.clone(),
                        to_path: dst_norm.clone(),
                    });
                }
                completed_paths.push(dst_norm.clone());
                completed_items += 1;
                {
                    let mut cache = lock_unpoisoned(thumbnail_cache());
                    cache.invalidate_path(src_norm);
                    cache.invalidate_path(&dst_norm);
                }
                folder_sizes.invalidate_path_and_ancestors(src_norm);
                folder_sizes.invalidate_path_and_ancestors(&dst_norm);
                emit_state(
                    "running",
                    false,
                    &current_item,
                    completed_items,
                    transferred_bytes,
                    active_duration,
                    None,
                    &completed_paths,
                    &affected_dirs,
                    None,
                );
            }
            Err(CopyChunkError::Canceled) => {
                was_canceled = true;
                break;
            }
            Err(CopyChunkError::Io(msg)) => {
                transfer_error = Some(msg);
                break;
            }
        }
    }

    // Record successful moves into Ctrl+Z undo stack
    if !moved_pairs.is_empty() {
        let label = if moved_pairs.len() == 1 {
            let name = Path::new(&moved_pairs[0].to_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("объект");
            format!("Перемещение «{name}»")
        } else {
            format!("Перемещение ({})", moved_pairs.len())
        };
        undo.push(UndoEntry::Move {
            label,
            pairs: moved_pairs,
        });
    }

    let final_now = Instant::now();
    active_duration += final_now.saturating_duration_since(last_tick);

    if was_canceled {
        emit_state(
            "canceled",
            true,
            &current_item,
            completed_items,
            transferred_bytes,
            active_duration,
            None,
            &completed_paths,
            &affected_dirs,
            None,
        );
    } else if let Some(err) = transfer_error {
        emit_state(
            "error",
            true,
            &current_item,
            completed_items,
            transferred_bytes,
            active_duration,
            None,
            &completed_paths,
            &affected_dirs,
            Some(err),
        );
    } else {
        emit_state(
            "completed",
            true,
            &current_item,
            completed_items,
            transferred_bytes,
            active_duration,
            None,
            &completed_paths,
            &affected_dirs,
            None,
        );
    }
}

enum CopyChunkError {
    Canceled,
    Io(String),
}

enum TransferChunkEvent {
    Bytes(u64),
    Paused(bool),
}

fn copy_file_chunked(
    src: &Path,
    dst: &Path,
    ctrl: &TransferJobControl,
    on_event: &mut dyn FnMut(TransferChunkEvent),
) -> Result<(), CopyChunkError> {
    if ctrl.wait_if_paused(&mut |p| on_event(TransferChunkEvent::Paused(p))) {
        return Err(CopyChunkError::Canceled);
    }
    let mut reader = open_file_non_locking(src)
        .map_err(|e| CopyChunkError::Io(format!("Не удалось открыть «{}»: {e}", src.display())))?;
    let mut writer = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(dst)
        .map_err(|e| CopyChunkError::Io(format!("Не удалось создать «{}»: {e}", dst.display())))?;

    let mut buf = vec![0u8; TRANSFER_CHUNK_BYTES];
    loop {
        if ctrl.wait_if_paused(&mut |p| on_event(TransferChunkEvent::Paused(p))) {
            drop(writer);
            let _ = fs::remove_file(dst);
            return Err(CopyChunkError::Canceled);
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(e) = writer.write_all(&buf[..n]) {
                    drop(writer);
                    let _ = fs::remove_file(dst);
                    return Err(CopyChunkError::Io(format!(
                        "Ошибка записи «{}»: {e}",
                        dst.display()
                    )));
                }
                on_event(TransferChunkEvent::Bytes(n as u64));
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                drop(writer);
                let _ = fs::remove_file(dst);
                return Err(CopyChunkError::Io(format!(
                    "Ошибка чтения «{}»: {e}",
                    src.display()
                )));
            }
        }
    }
    let _ = writer.flush();
    Ok(())
}

fn copy_entry_chunked(
    src: &Path,
    dst: &Path,
    ctrl: &TransferJobControl,
    on_event: &mut dyn FnMut(TransferChunkEvent),
) -> Result<(), CopyChunkError> {
    let meta = fs::symlink_metadata(src)
        .map_err(|e| CopyChunkError::Io(format!("Не удалось прочитать «{}»: {e}", src.display())))?;
    let is_reparse = (meta.file_attributes() & WIN_FILE_ATTRIBUTE_REPARSE_POINT) != 0;
    if meta.is_dir() && is_reparse {
        return copy_dir_reparse_point(src, dst).map_err(CopyChunkError::Io);
    }
    if !meta.is_dir() {
        return copy_file_chunked(src, dst, ctrl, on_event);
    }

    fs::create_dir_all(dst)
        .map_err(|e| CopyChunkError::Io(format!("Не удалось создать папку «{}»: {e}", dst.display())))?;

    let mut stack: Vec<(PathBuf, PathBuf)> = vec![(src.to_path_buf(), dst.to_path_buf())];
    while let Some((cur_src, cur_dst)) = stack.pop() {
        if ctrl.wait_if_paused(&mut |p| on_event(TransferChunkEvent::Paused(p))) {
            return Err(CopyChunkError::Canceled);
        }
        let iter = fs::read_dir(&cur_src).map_err(|e| {
            CopyChunkError::Io(format!("Нет доступа к папке «{}»: {e}", cur_src.display()))
        })?;
        for entry_res in iter {
            if ctrl.is_canceled() {
                return Err(CopyChunkError::Canceled);
            }
            let entry = entry_res.map_err(|e| CopyChunkError::Io(format!("Ошибка чтения: {e}")))?;
            let child_src = entry.path();
            let child_dst = cur_dst.join(entry.file_name());
            let cmeta = fs::symlink_metadata(&child_src).map_err(|e| {
                CopyChunkError::Io(format!("Нет доступа к «{}»: {e}", child_src.display()))
            })?;
            let c_reparse = (cmeta.file_attributes() & WIN_FILE_ATTRIBUTE_REPARSE_POINT) != 0;
            if cmeta.is_dir() && c_reparse {
                copy_dir_reparse_point(&child_src, &child_dst).map_err(CopyChunkError::Io)?;
            } else if cmeta.is_dir() {
                fs::create_dir_all(&child_dst).map_err(|e| {
                    CopyChunkError::Io(format!(
                        "Не удалось создать папку «{}»: {e}",
                        child_dst.display()
                    ))
                })?;
                stack.push((child_src, child_dst));
            } else {
                copy_file_chunked(&child_src, &child_dst, ctrl, on_event)?;
            }
        }
    }
    Ok(())
}

// ======================= PROPERTIES, ATTRIBUTES & NATIVE WINDOWS PROPERTIES =======================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ItemPropertiesDetails {
    pub paths: Vec<String>,
    pub is_multi: bool,
    pub is_virtual: bool,
    pub name: String,
    pub parent_path: Option<String>,
    pub is_dir: bool,
    pub item_count: usize,
    pub file_count: usize,
    pub folder_count: usize,
    pub total_size_bytes: u64,
    pub created_ms: u64,
    pub modified_ms: u64,
    pub accessed_ms: u64,
    pub extension: String,
    pub category: String,
    pub is_hidden: bool,
    pub is_hidden_mixed: bool,
    pub is_readonly: bool,
    pub is_readonly_mixed: bool,
    pub is_system: bool,
    pub is_archive: bool,
    pub cached_sha256: Option<Sha256Result>,
    pub cached_folder_size: Option<FolderSizeUpdate>,
}

/// Updates Windows `FILE_ATTRIBUTE_HIDDEN` / `FILE_ATTRIBUTE_READONLY` on one or more items.
pub fn fs_set_attributes(
    paths: Vec<String>,
    hidden: Option<bool>,
    readonly: Option<bool>,
) -> Result<usize, String> {
    if paths.is_empty() {
        return Err("Не выбраны объекты для изменения атрибутов".to_string());
    }
    if hidden.is_none() && readonly.is_none() {
        return Ok(0);
    }

    let mut normalized = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    for raw in &paths {
        if normalize_virtual_location(raw).is_some() {
            return Err("Нельзя изменять атрибуты виртуальных разделов".to_string());
        }
        let norm = normalize_windows_path(raw)?;
        if is_root_path(&norm) {
            return Err(format!("Нельзя изменять атрибуты корневого диска: {norm}"));
        }
        if fs::symlink_metadata(&norm).is_err() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        if seen.insert(norm.to_lowercase()) {
            normalized.push(norm);
        }
    }

    let mut updated = 0usize;
    for norm in &normalized {
        let w = wide(norm);
        let cur = unsafe { GetFileAttributesW(PCWSTR(w.as_ptr())) };
        if cur == INVALID_FILE_ATTRIBUTES {
            return Err(format!("Не удалось прочитать атрибуты «{norm}»"));
        }
        let mut next = cur;
        if let Some(h) = hidden {
            if h {
                next |= FILE_ATTRIBUTE_HIDDEN.0;
            } else {
                next &= !FILE_ATTRIBUTE_HIDDEN.0;
            }
        }
        if let Some(ro) = readonly {
            if ro {
                next |= FILE_ATTRIBUTE_READONLY.0;
            } else {
                next &= !FILE_ATTRIBUTE_READONLY.0;
            }
        }
        unsafe {
            SetFileAttributesW(PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(next))
                .map_err(|e| format!("Не удалось применить атрибуты для «{norm}»: {e}"))?;
        }
        updated += 1;
    }

    Ok(updated)
}

// ======================= SHELL IDataObject, NATIVE PROPERTIES & OUTBOUND OLE DRAG =======================

struct PidlListGuard(Vec<*mut ITEMIDLIST>);

impl Drop for PidlListGuard {
    fn drop(&mut self) {
        for pidl in self.0.drain(..) {
            if !pidl.is_null() {
                unsafe {
                    ILFree(Some(pidl as *const ITEMIDLIST));
                }
            }
        }
    }
}

#[implement(IEnumFORMATETC)]
struct CfHdropFormatEnum {
    index: Mutex<usize>,
}

impl IEnumFORMATETC_Impl for CfHdropFormatEnum_Impl {
    fn Next(&self, celt: u32, rgelt: *mut FORMATETC, pceltfetched: *mut u32) -> HRESULT {
        if rgelt.is_null() {
            return HRESULT(-2147024809i32); // E_INVALIDARG
        }
        let mut idx = lock_unpoisoned(&self.index);
        if *idx == 0 && celt >= 1 {
            unsafe {
                *rgelt = FORMATETC {
                    cfFormat: CF_HDROP as u16,
                    ptd: std::ptr::null_mut(),
                    dwAspect: DVASPECT_CONTENT.0,
                    lindex: -1,
                    tymed: TYMED_HGLOBAL.0 as u32,
                };
                if !pceltfetched.is_null() {
                    *pceltfetched = 1;
                }
            }
            *idx = 1;
            if celt == 1 {
                S_OK
            } else {
                S_FALSE
            }
        } else {
            unsafe {
                if !pceltfetched.is_null() {
                    *pceltfetched = 0;
                }
            }
            S_FALSE
        }
    }

    fn Skip(&self, celt: u32) -> windows::core::Result<()> {
        let mut idx = lock_unpoisoned(&self.index);
        let next = idx.saturating_add(celt as usize);
        if next <= 1 {
            *idx = next;
            Ok(())
        } else {
            *idx = 1;
            Err(windows::core::Error::from(S_FALSE))
        }
    }

    fn Reset(&self) -> windows::core::Result<()> {
        *lock_unpoisoned(&self.index) = 0;
        Ok(())
    }

    fn Clone(&self) -> windows::core::Result<IEnumFORMATETC> {
        let cur = *lock_unpoisoned(&self.index);
        Ok(CfHdropFormatEnum {
            index: Mutex::new(cur),
        }
        .into())
    }
}

#[implement(IDataObject)]
struct CfHdropDataObject {
    hdrop_bytes: Vec<u8>,
}

impl CfHdropDataObject {
    fn matches_hdrop(fmt: *const FORMATETC) -> Result<(), HRESULT> {
        if fmt.is_null() {
            return Err(DV_E_FORMATETC);
        }
        let f = unsafe { &*fmt };
        if f.cfFormat != CF_HDROP as u16 {
            return Err(DV_E_FORMATETC);
        }
        if (f.dwAspect & DVASPECT_CONTENT.0) == 0 {
            return Err(DV_E_FORMATETC);
        }
        if f.lindex != -1 {
            return Err(DV_E_LINDEX);
        }
        if (f.tymed & (TYMED_HGLOBAL.0 as u32)) == 0 {
            return Err(DV_E_TYMED);
        }
        Ok(())
    }
}

impl IDataObject_Impl for CfHdropDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
        CfHdropDataObject::matches_hdrop(pformatetcin)
            .map_err(windows::core::Error::from)?;
        let hmem = unsafe {
            alloc_hglobal_copy(&self.hdrop_bytes)
                .map_err(|_| windows::core::Error::from(E_NOTIMPL))?
        };
        Ok(STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: hmem },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        })
    }

    fn GetDataHere(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *mut STGMEDIUM,
    ) -> windows::core::Result<()> {
        Err(windows::core::Error::from(E_NOTIMPL))
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        match CfHdropDataObject::matches_hdrop(pformatetc) {
            Ok(()) => S_OK,
            Err(hr) => hr,
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        if !pformatetcout.is_null() {
            unsafe {
                (*pformatetcout).ptd = std::ptr::null_mut();
            }
        }
        HRESULT(0x00040130u32 as i32) // DATA_S_SAMEFORMATETC
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: BOOL,
    ) -> windows::core::Result<()> {
        Err(windows::core::Error::from(E_NOTIMPL))
    }

    fn EnumFormatEtc(&self, dwdirection: u32) -> windows::core::Result<IEnumFORMATETC> {
        if dwdirection == DATADIR_GET.0 as u32 {
            Ok(CfHdropFormatEnum {
                index: Mutex::new(0),
            }
            .into())
        } else {
            Err(windows::core::Error::from(E_NOTIMPL))
        }
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: Option<&IAdviseSink>,
    ) -> windows::core::Result<u32> {
        Err(windows::core::Error::from(OLE_E_ADVISENOTSUPPORTED))
    }

    fn DUnadvise(&self, _dwconnection: u32) -> windows::core::Result<()> {
        Err(windows::core::Error::from(OLE_E_ADVISENOTSUPPORTED))
    }

    fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
        Err(windows::core::Error::from(OLE_E_ADVISENOTSUPPORTED))
    }
}

/// Builds a native Shell `IDataObject` via `SHParseDisplayName` + `SHCreateShellItemArrayFromIDLists`
/// + `BHID_DataObject`, with a pure-Rust `CF_HDROP` `IDataObject` fallback.
fn create_shell_data_object(normalized_paths: &[String]) -> Result<IDataObject, String> {
    let mut pidls = PidlListGuard(Vec::with_capacity(normalized_paths.len()));
    let mut all_parsed = true;
    for path in normalized_paths {
        let w = wide(path);
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        let res = unsafe {
            SHParseDisplayName(PCWSTR(w.as_ptr()), None::<&IBindCtx>, &mut pidl, 0, None)
        };
        if res.is_ok() && !pidl.is_null() {
            pidls.0.push(pidl);
        } else {
            all_parsed = false;
            break;
        }
    }

    if all_parsed && !pidls.0.is_empty() {
        let const_ptrs: Vec<*const ITEMIDLIST> =
            pidls.0.iter().map(|&p| p as *const ITEMIDLIST).collect();
        if let Ok(array) = unsafe { SHCreateShellItemArrayFromIDLists(&const_ptrs) } {
            if let Ok(data_obj) = unsafe { array.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) }
            {
                return Ok(data_obj);
            }
        }
    }

    // Fallback: custom `#[implement(IDataObject)]` serving `CF_HDROP`
    let hdrop_bytes = build_cf_hdrop_payload_bytes(normalized_paths)?;
    Ok(CfHdropDataObject { hdrop_bytes }.into())
}

/// Opens the native Windows Properties dialog (`SHObjectProperties` / `SHMultiFileProperties`).
/// MUST be invoked on the live STA main thread (`app.run_on_main_thread`) so dialogs stay alive.
pub fn open_native_properties_on_sta(paths: Vec<String>) -> Result<(), String> {
    if paths.is_empty() {
        return Err("Не выбраны объекты для системных свойств".to_string());
    }
    let mut normalized = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    for raw in &paths {
        if normalize_virtual_location(raw).is_some() {
            return Err("Системные свойства недоступны для виртуальных разделов".to_string());
        }
        let norm = normalize_windows_path(raw)?;
        if fs::symlink_metadata(&norm).is_err() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        if seen.insert(norm.to_lowercase()) {
            normalized.push(norm);
        }
    }

    if normalized.len() == 1 {
        let w = wide(&normalized[0]);
        let ok = unsafe {
            SHObjectProperties(HWND::default(), SHOP_FILEPATH, PCWSTR(w.as_ptr()), PCWSTR::null())
        };
        if ok.as_bool() {
            Ok(())
        } else {
            Err("Не удалось открыть системное окно свойств Windows".to_string())
        }
    } else {
        let data_obj = create_shell_data_object(&normalized)?;
        unsafe { SHMultiFileProperties(&data_obj, 0) }
            .map_err(|e| format!("Не удалось открыть системные свойства Windows: {e}"))
    }
}

#[implement(IDropSource)]
struct ExplorerDropSource;

impl IDropSource_Impl for ExplorerDropSource_Impl {
    fn QueryContinueDrag(
        &self,
        fescapepressed: BOOL,
        grfkeystate: MODIFIERKEYS_FLAGS,
    ) -> HRESULT {
        if fescapepressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Starts a native Win32 OLE `DoDragDrop` session for dragging selected files out of Explorer
/// into external Windows applications (Telegram, browsers, Desktop, native Explorer).
/// MUST be invoked on the live STA main thread (`app.run_on_main_thread`).
pub fn start_outbound_ole_drag_on_sta(paths: Vec<String>) -> Result<String, String> {
    if paths.is_empty() {
        return Err("Не выбраны файлы для перетаскивания".to_string());
    }
    // Guard against re-entrant OLE drag sessions
    if OUTBOUND_OLE_DRAG_ACTIVE
        .compare_exchange(false, true, AtomicOrdering::AcqRel, AtomicOrdering::Acquire)
        .is_err()
    {
        return Ok("busy".to_string());
    }
    struct DragActiveGuard;
    impl Drop for DragActiveGuard {
        fn drop(&mut self) {
            OUTBOUND_OLE_DRAG_ACTIVE.store(false, AtomicOrdering::Release);
        }
    }
    let _drag_guard = DragActiveGuard;

    // Only initiate modal OLE DoDragDrop while physical left mouse button is still held
    let lbutton_held =
        unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0 };
    if !lbutton_held {
        return Ok("canceled".to_string());
    }

    let mut normalized = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    for raw in &paths {
        if normalize_virtual_location(raw).is_some() {
            return Err("Нельзя перетаскивать виртуальные разделы во внешние приложения".to_string());
        }
        let norm = normalize_windows_path(raw)?;
        if is_root_path(&norm) {
            return Err("Нельзя перетаскивать корневой диск".to_string());
        }
        if fs::symlink_metadata(&norm).is_err() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        if seen.insert(norm.to_lowercase()) {
            normalized.push(norm);
        }
    }

    let data_obj = create_shell_data_object(&normalized)?;
    let drop_source: IDropSource = ExplorerDropSource.into();
    let mut effect = DROPEFFECT_NONE;
    let hr = unsafe {
        DoDragDrop(
            &data_obj,
            &drop_source,
            DROPEFFECT_COPY | DROPEFFECT_MOVE,
            &mut effect,
        )
    };

    if hr == DRAGDROP_S_DROP {
        if (effect & DROPEFFECT_MOVE) != DROPEFFECT_NONE {
            Ok("move".to_string())
        } else if (effect & DROPEFFECT_COPY) != DROPEFFECT_NONE {
            Ok("copy".to_string())
        } else {
            Ok("none".to_string())
        }
    } else if hr == DRAGDROP_S_CANCEL {
        Ok("canceled".to_string())
    } else if hr.is_ok() {
        Ok("none".to_string())
    } else {
        Err(format!("Не удалось запустить системное перетаскивание (0x{:08X})", hr.0 as u32))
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

    #[test]
    fn story23_delete_permanent_safety_and_create_file_and_unique_names() {
        let root = unique_test_dir("story23_create_del");
        let root_str = root.to_string_lossy().to_string();

        // Atomic file creation + duplicate rejection
        let f1 = fs_create_file(&root_str, "note.txt", Some("hello")).unwrap();
        assert!(!f1.is_dir);
        assert_eq!(f1.name, "note.txt");
        assert_eq!(fs::read_to_string(&f1.path).unwrap(), "hello");
        assert!(fs_create_file(&root_str, "note.txt", None).is_err());
        assert!(fs_create_file(VIRTUAL_RECENT_URI, "x.txt", None).is_err());

        // Unique sibling name & same-dir copy dedup name helpers
        assert_eq!(
            generate_unique_child_name(&root, "note.txt", false).unwrap(),
            "note (2).txt"
        );
        assert_eq!(
            generate_copy_dedup_name(&root, "note.txt", false).unwrap(),
            "note — копия.txt"
        );
        fs_create_file(&root_str, "note — копия.txt", None).unwrap();
        assert_eq!(
            generate_copy_dedup_name(&root, "note.txt", false).unwrap(),
            "note — копия (2).txt"
        );

        // AD-14 §1: fs_delete_permanent MUST reject confirmed=false without touching disk
        assert!(fs_delete_permanent(vec![f1.path.clone()], false).is_err());
        assert!(Path::new(&f1.path).exists());
        // Root drive & virtual URI permanently blocked even with confirmed=true
        assert!(fs_delete_permanent(vec![r"C:\".to_string()], true).is_err());
        assert!(fs_delete_permanent(vec![VIRTUAL_TRASH_URI.to_string()], true).is_err());

        // Readonly file + nested folder deleted cleanly ONLY when confirmed=true
        fs_set_attributes(vec![f1.path.clone()], None, Some(true)).unwrap();
        let nested = fs_create_folder(&root_str, "sub").unwrap();
        fs_create_file(&nested.path, "inner.md", Some("# hi")).unwrap();
        let removed = fs_delete_permanent(vec![f1.path.clone(), nested.path.clone()], true).unwrap();
        assert_eq!(removed, 2);
        assert!(!Path::new(&f1.path).exists());
        assert!(!Path::new(&nested.path).exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story23_clipboard_hdrop_roundtrip_and_drop_effect_bytes() {
        let paths = vec![
            r"C:\Temp\alpha.txt".to_string(),
            r"D:\Projects\Документ 1.md".to_string(),
        ];
        let payload = build_cf_hdrop_payload_bytes(&paths).unwrap();
        let parsed = parse_cf_hdrop_payload_bytes(&payload);
        assert_eq!(parsed, paths);

        assert_eq!(build_drop_effect_bytes("copy").unwrap(), 1u32.to_le_bytes());
        assert_eq!(build_drop_effect_bytes("cut").unwrap(), 2u32.to_le_bytes());
        assert!(build_drop_effect_bytes("invalid").is_err());

        assert_eq!(resolve_transfer_mode("auto", true, false, true), "copy");
        assert_eq!(resolve_transfer_mode("auto", false, true, false), "move");
        assert_eq!(resolve_transfer_mode("auto", false, false, true), "move");
        assert_eq!(resolve_transfer_mode("auto", false, false, false), "copy");
        assert_eq!(resolve_transfer_mode("copy", false, true, true), "copy");
        assert_eq!(resolve_transfer_mode("cut", true, false, false), "move");

        assert!(is_same_or_descendant_windows_path(r"D:\Work\A", r"D:\Work\A"));
        assert!(is_same_or_descendant_windows_path(r"D:\Work\A", r"D:\Work\A\B\C"));
        assert!(!is_same_or_descendant_windows_path(r"D:\Work\A", r"D:\Work\AB"));
        assert_eq!(
            derive_recycle_bin_metadata_path(r"C:\$Recycle.Bin\S-1-5-21\$RABC123.txt"),
            Some(PathBuf::from(r"C:\$Recycle.Bin\S-1-5-21\$IABC123.txt"))
        );
    }

    #[test]
    fn story23_two_phase_batch_rename_swap_rollback_and_undo() {
        let root = unique_test_dir("story23_batch_ren");
        let root_str = root.to_string_lossy().to_string();
        let a = fs_create_file(&root_str, "a.txt", Some("AAA")).unwrap();
        let b = fs_create_file(&root_str, "b.txt", Some("BBB")).unwrap();
        let c = fs_create_file(&root_str, "c.txt", Some("CCC")).unwrap();

        let services = ExplorerRuntimeServices::new();

        // Duplicate target in batch must fail cleanly before touching disk
        assert!(services
            .fs_batch_rename(vec![
                BatchRenamePair {
                    old_path: a.path.clone(),
                    new_name: "dup.txt".into(),
                },
                BatchRenamePair {
                    old_path: b.path.clone(),
                    new_name: "DUP.txt".into(),
                },
            ])
            .is_err());
        // Collision with existing non-participating sibling must fail cleanly
        assert!(services
            .fs_batch_rename(vec![BatchRenamePair {
                old_path: a.path.clone(),
                new_name: "c.txt".into(),
            }])
            .is_err());

        // Cyclic swap a.txt <-> b.txt succeeds atomically via two-phase temp rename
        let res = services
            .fs_batch_rename(vec![
                BatchRenamePair {
                    old_path: a.path.clone(),
                    new_name: "b.txt".into(),
                },
                BatchRenamePair {
                    old_path: b.path.clone(),
                    new_name: "a.txt".into(),
                },
            ])
            .unwrap();
        assert_eq!(res.renamed.len(), 2);
        assert_eq!(fs::read_to_string(&a.path).unwrap(), "BBB");
        assert_eq!(fs::read_to_string(&b.path).unwrap(), "AAA");

        // Undo survives SW_HIDE suspend_all() (plan invariant)
        services.suspend_all();
        let status = services.undo_status();
        assert!(status.can_undo);
        assert_eq!(status.depth, 1);

        // Single Ctrl+Z restores exact pre-swap contents!
        let undone = services.undo_last().unwrap();
        assert!(undone.undone);
        assert_eq!(fs::read_to_string(&a.path).unwrap(), "AAA");
        assert_eq!(fs::read_to_string(&b.path).unwrap(), "BBB");
        assert_eq!(fs::read_to_string(&c.path).unwrap(), "CCC");
        assert!(!services.undo_status().can_undo);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story23_transfer_copy_dedup_move_undo_conflicts_and_pause_cancel() {
        let root = unique_test_dir("story23_xfer");
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir(&src_dir).unwrap();
        fs::create_dir(&dst_dir).unwrap();
        let src_str = src_dir.to_string_lossy().to_string();
        let dst_str = dst_dir.to_string_lossy().to_string();

        let f1 = fs_create_file(&src_str, "doc.txt", Some("source-v2")).unwrap();
        let f2 = fs_create_file(&src_str, "two.txt", Some("two-v2")).unwrap();
        let existing_dst = fs_create_file(&dst_str, "doc.txt", Some("old-v1")).unwrap();
        let existing_dst2 = fs_create_file(&dst_str, "two.txt", Some("old-two")).unwrap();

        let services = ExplorerRuntimeServices::new();

        // 1) Same-folder copy auto-deduplicates cleanly without conflict prompt
        let (tx_dedup, rx_dedup) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_transfer(
                TransferRequest {
                    sources: vec![f1.path.clone()],
                    target_dir: src_str.clone(),
                    mode: "copy".into(),
                },
                move |ev| {
                    let _ = tx_dedup.send(ev);
                },
            )
            .unwrap();
        let mut dedup_done = None;
        while let Ok(ev) = rx_dedup.recv_timeout(Duration::from_secs(3)) {
            if ev.status == "completed" {
                dedup_done = Some(ev);
                break;
            }
        }
        let dedup_ev = dedup_done.expect("same-dir copy completes");
        assert!(!dedup_ev.visible, "fast <=400ms transfer completes silently");
        assert_eq!(dedup_ev.completed_paths.len(), 1);
        assert!(dedup_ev.completed_paths[0].ends_with("doc — копия.txt"));

        // 2) Conflict resolution with Replace + ApplyToAll overwrites both colliding files
        let (tx_conf, rx_conf) = mpsc::channel::<TransferProgressEvent>();
        let job_id = services
            .transfers
            .start_transfer(
                TransferRequest {
                    sources: vec![f1.path.clone(), f2.path.clone()],
                    target_dir: dst_str.clone(),
                    mode: "copy".into(),
                },
                move |ev| {
                    let _ = tx_conf.send(ev);
                },
            )
            .unwrap();

        let mut saw_conflict = false;
        let mut completed_ev = None;
        while let Ok(ev) = rx_conf.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "conflict" && !saw_conflict {
                saw_conflict = true;
                assert!(ev.visible);
                assert_eq!(ev.conflict.as_ref().unwrap().item_name, "doc.txt");
                services
                    .transfers
                    .resolve_conflict(&job_id, "replace", true)
                    .unwrap();
            } else if ev.status == "completed" {
                completed_ev = Some(ev);
                break;
            }
        }
        assert!(saw_conflict);
        assert!(completed_ev.is_some());
        assert_eq!(fs::read_to_string(&existing_dst.path).unwrap(), "source-v2");
        assert_eq!(fs::read_to_string(&existing_dst2.path).unwrap(), "two-v2");

        // 3) Conflict Skip & KeepBoth
        fs::write(&f1.path, "v3-keep").unwrap();
        let (tx_kb, rx_kb) = mpsc::channel::<TransferProgressEvent>();
        let job_kb = services
            .transfers
            .start_transfer(
                TransferRequest {
                    sources: vec![f1.path.clone()],
                    target_dir: dst_str.clone(),
                    mode: "copy".into(),
                },
                move |ev| {
                    let _ = tx_kb.send(ev);
                },
            )
            .unwrap();
        while let Ok(ev) = rx_kb.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "conflict" {
                services
                    .transfers
                    .resolve_conflict(&job_kb, "keep_both", false)
                    .unwrap();
            } else if ev.status == "completed" {
                assert!(ev.completed_paths[0].ends_with("doc (2).txt"));
                break;
            }
        }

        // 4) Move records UndoEntry::Move and Ctrl+Z restores cleanly (and aborts safely if occupied!)
        let movable = fs_create_file(&src_str, "move_me.txt", Some("move-payload")).unwrap();
        let (tx_mv, rx_mv) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_transfer(
                TransferRequest {
                    sources: vec![movable.path.clone()],
                    target_dir: dst_str.clone(),
                    mode: "move".into(),
                },
                move |ev| {
                    let _ = tx_mv.send(ev);
                },
            )
            .unwrap();
        let mut moved_to = String::new();
        while let Ok(ev) = rx_mv.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "completed" {
                moved_to = ev.completed_paths[0].clone();
                break;
            }
        }
        assert!(!Path::new(&movable.path).exists());
        assert!(Path::new(&moved_to).exists());

        let undo_res = services.undo_last().unwrap();
        assert!(undo_res.undone);
        assert!(Path::new(&movable.path).exists());
        assert!(!Path::new(&moved_to).exists());

        // 5) Simulated Recycle Bin $R/$I undo restores file & deletes sibling $I metadata without overwriting
        let fake_rb = root.join("fake_rb");
        fs::create_dir(&fake_rb).unwrap();
        let r_file = fake_rb.join("$R123456.txt");
        let i_file = fake_rb.join("$I123456.txt");
        fs::write(&r_file, "restored-from-bin").unwrap();
        fs::write(&i_file, "meta").unwrap();
        let restore_target = src_dir.join("trashed_back.txt");
        let restore_target_norm = normalize_windows_path(&restore_target.to_string_lossy()).unwrap();
        services.record_trashed_records(&[TrashedItemRecord {
            original_path: restore_target_norm.clone(),
            recycle_bin_path: Some(normalize_windows_path(&r_file.to_string_lossy()).unwrap()),
            is_dir: false,
        }]);
        let rb_undo = services.undo_last().unwrap();
        assert!(rb_undo.undone);
        assert_eq!(fs::read_to_string(&restore_target).unwrap(), "restored-from-bin");
        assert!(!i_file.exists(), "companion $I metadata must be cleaned up on trash undo");

        // 6) Cancel during conflict stops cleanly
        let (tx_can, rx_can) = mpsc::channel::<TransferProgressEvent>();
        let job_can = services
            .transfers
            .start_transfer(
                TransferRequest {
                    sources: vec![f1.path.clone()],
                    target_dir: dst_str.clone(),
                    mode: "copy".into(),
                },
                move |ev| {
                    let _ = tx_can.send(ev);
                },
            )
            .unwrap();
        let mut saw_canceled = false;
        while let Ok(ev) = rx_can.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "conflict" {
                services.transfers.cancel_transfer(&job_can).unwrap();
            } else if ev.status == "canceled" {
                saw_canceled = true;
                break;
            }
        }
        assert!(saw_canceled);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story23_properties_attributes_and_shared_sha256_cache() {
        let root = unique_test_dir("story23_props");
        let root_str = root.to_string_lossy().to_string();
        let f1 = fs_create_file(&root_str, "sample.txt", Some("abc")).unwrap();
        let f2 = fs_create_file(&root_str, "second.txt", Some("12345")).unwrap();

        let services = ExplorerRuntimeServices::new();
        // Hash via shared SHA-256 service first (as Inspector does)
        let sha = services.compute_file_sha256(&f1.path, None).unwrap();
        assert!(!sha.cached);

        // Properties MUST reuse the cached SHA-256 instantly
        let props = services.fs_get_properties(vec![f1.path.clone()]).unwrap();
        assert!(!props.is_multi);
        assert_eq!(props.total_size_bytes, 3);
        assert_eq!(
            props.cached_sha256.as_ref().map(|s| s.hash.as_str()),
            Some(sha.hash.as_str())
        );
        assert_eq!(props.cached_sha256.as_ref().map(|s| s.cached), Some(true));

        // Toggle Hidden & ReadOnly via Win32 SetFileAttributesW
        assert_eq!(
            fs_set_attributes(vec![f1.path.clone()], Some(true), Some(true)).unwrap(),
            1
        );
        let props_after = services.fs_get_properties(vec![f1.path.clone()]).unwrap();
        assert!(props_after.is_hidden);
        assert!(props_after.is_readonly);

        // Multi-selection reports mixed attributes cleanly
        let multi = services
            .fs_get_properties(vec![f1.path.clone(), f2.path.clone()])
            .unwrap();
        assert!(multi.is_multi);
        assert_eq!(multi.file_count, 2);
        assert_eq!(multi.total_size_bytes, 8);
        assert!(multi.is_hidden_mixed);
        assert!(multi.is_readonly_mixed);

        // Clear attributes before cleanup
        fs_set_attributes(vec![f1.path.clone()], Some(false), Some(false)).unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story23_sync_conflict_resolution_in_emit_never_deadlocks() {
        let root = unique_test_dir("story23_sync_conflict");
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();
        let src_str = src_dir.to_string_lossy().to_string();
        let dst_str = dst_dir.to_string_lossy().to_string();

        let src_file = fs_create_file(&src_str, "clash.txt", Some("new-content")).unwrap();
        let _existing = fs_create_file(&dst_str, "clash.txt", Some("old-content")).unwrap();

        let services = Arc::new(ExplorerRuntimeServices::new());
        let svc_cb = Arc::clone(&services);
        let (tx, rx) = mpsc::channel::<TransferProgressEvent>();

        services
            .transfers
            .start_transfer(
                TransferRequest {
                    sources: vec![src_file.path.clone()],
                    target_dir: dst_str.clone(),
                    mode: "copy".into(),
                },
                move |ev| {
                    // Synchronously resolve conflict INSIDE emit before wait_for_conflict_decision() acquires mutex
                    if ev.status == "conflict" {
                        svc_cb
                            .transfers
                            .resolve_conflict(&ev.job_id, "keep_both", false)
                            .unwrap();
                    }
                    let _ = tx.send(ev);
                },
            )
            .unwrap();

        let mut completed = false;
        while let Ok(ev) = rx.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "completed" {
                completed = true;
                break;
            }
        }
        assert!(
            completed,
            "synchronous resolve_conflict inside emit must never deadlock wait_for_conflict_decision"
        );
        assert!(dst_dir.join("clash.txt").exists());
        assert!(dst_dir.join("clash (2).txt").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
