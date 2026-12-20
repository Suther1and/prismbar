use base64::Engine;
use ignore::WalkState;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{implement, Interface, HRESULT, PCSTR, PCWSTR, PSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, GlobalFree, BOOL, BOOLEAN, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP,
    DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC, DV_E_LINDEX, DV_E_TYMED, ERROR_CANCELLED,
    E_NOTIMPL, GENERIC_READ, GENERIC_WRITE, HANDLE, HGLOBAL, HINSTANCE, HWND,
    INVALID_HANDLE_VALUE, LPARAM, LRESULT, OLE_E_ADVISENOTSUPPORTED, POINT, RPC_E_CHANGED_MODE,
    SIZE, S_FALSE, S_OK, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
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
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GHND};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE,
    DROPEFFECT_NONE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CLASSES_ROOT,
    HKEY_CURRENT_USER, KEY_READ, RRF_RT_ANY, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS, SFGAO_FOLDER};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LBUTTON, VK_SHIFT,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, BHID_EnumItems, BHID_SFObject, BHID_SFUIObject, FOLDERID_RecycleBinFolder,
    FileOperation, IAssocHandler, IContextMenu, IContextMenu2, IContextMenu3, IEnumShellItems,
    IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellFolder,
    IShellItem, IShellItemImageFactory, IShellLinkW, ILFree, SHAssocEnumHandlers,
    SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists, SHFileOperationW,
    SHGetKnownFolderItem, SHLoadIndirectString, SHMultiFileProperties, SHObjectProperties,
    SHOpenWithDialog, SHParseDisplayName, ShellExecuteW, ShellLink, ASSOC_FILTER_NONE,
    ASSOC_FILTER_RECOMMENDED, CMF_EXPLORE, CMF_EXTENDEDVERBS, CMF_NORMAL, CMINVOKECOMMANDINFO,
    CMINVOKECOMMANDINFOEX, DROPFILES, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION,
    FOF_NOERRORUI, FOF_SILENT, FO_DELETE, GCS_VERBW, KF_FLAG_DEFAULT, OAIF_ALLOW_REGISTRATION,
    OAIF_EXEC, OPENASINFO, SEE_MASK_UNICODE, SHFILEOPSTRUCTW, SHOP_FILEPATH,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY,
    SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GetCursorPos, GetMenuItemCount, GetMenuItemInfoW, GetWindowLongPtrW,
    PostMessageW, RegisterClassExW, SetForegroundWindow, SetWindowLongPtrW, TrackPopupMenuEx,
    ASFW_ANY, GWLP_USERDATA, HMENU, MENUITEMINFOW, MFS_DISABLED, MFT_SEPARATOR, MIIM_FTYPE,
    MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, SW_SHOW, SW_SHOWNORMAL, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR,
    WM_NULL, WNDCLASSEXW, WS_POPUP,
};

use crate::win_shell::wide;
use crate::windows_tracker::bgra_to_rgba;

const CF_HDROP: u32 = 15;
const DRIVE_REMOVABLE_TYPE: u32 = 2;
const DRIVE_FIXED_TYPE: u32 = 3;
const DRIVE_REMOTE_TYPE: u32 = 4;
const DRIVE_CDROM_TYPE: u32 = 5;
const DRIVE_RAMDISK_TYPE: u32 = 6;

pub const VIRTUAL_NEWTAB_URI: &str = "explorer://newtab";
pub const VIRTUAL_RECENT_URI: &str = "explorer://recent";
pub const VIRTUAL_TRASH_URI: &str = "explorer://trash";
pub const VIRTUAL_NETWORK_URI: &str = "explorer://network";

pub const THUMBNAIL_CACHE_CAPACITY: usize = 256;
pub const MAX_THUMBNAIL_BATCH: usize = 48;
pub const MIN_THUMBNAIL_SIZE: u32 = 16;
pub const MAX_THUMBNAIL_SIZE: u32 = 256;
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
        "explorer://newtab" => Some(VIRTUAL_NEWTAB_URI),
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
        "pdf" => ("document", false),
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
        VIRTUAL_NEWTAB_URI => ("Новая вкладка", Vec::new()),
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

fn resolve_on_disk_filename(norm: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
    let trimmed = norm.trim_end_matches('\\');
    if trimmed.is_empty() || trimmed.ends_with(':') {
        return None;
    }
    let wide: Vec<u16> = OsStr::new(trimmed)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut data = WIN32_FIND_DATAW::default();
    let handle = unsafe { FindFirstFileW(PCWSTR(wide.as_ptr()), &mut data) }.ok()?;
    unsafe {
        let _ = FindClose(handle);
    }
    let len = data
        .cFileName
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(data.cFileName.len());
    let name = String::from_utf16_lossy(&data.cFileName[..len]);
    if name.is_empty() || name == "." || name == ".." {
        None
    } else {
        Some(name)
    }
}

/// Resolves a list of tagged file/folder paths into a sorted [`DirectoryListing`] without touching
/// unrelated folders; missing, relative, or invalid paths are skipped gracefully.
pub fn list_entries_by_paths(
    paths: Vec<String>,
    sort_by: &str,
    sort_dir: &str,
    tag_label: &str,
    show_hidden: bool,
) -> DirectoryListing {
    let cap = paths.len().min(crate::config::MAX_EXPLORER_FILE_TAGS);
    let mut seen = HashSet::with_capacity(cap);
    let mut entries = Vec::with_capacity(cap);

    for raw in paths.into_iter().take(crate::config::MAX_EXPLORER_FILE_TAGS) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || !Path::new(trimmed).is_absolute() {
            continue;
        }
        let Ok(norm) = normalize_windows_path(trimmed) else {
            continue;
        };
        if !Path::new(&norm).is_absolute() {
            continue;
        }
        if !seen.insert(norm.to_lowercase()) {
            continue;
        }
        let target = Path::new(&norm);
        let Ok(meta) = fs::metadata(target).or_else(|_| fs::symlink_metadata(target)) else {
            continue;
        };
        let name = resolve_on_disk_filename(&norm)
            .or_else(|| {
                target
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| norm.clone());
        let entry = build_file_entry(name, norm, Some(&meta), meta.is_dir());
        if !show_hidden && entry.is_hidden {
            continue;
        }
        entries.push(entry);
    }

    let sort_by_opt = if sort_by.trim().is_empty() {
        None
    } else {
        Some(sort_by)
    };
    let sort_dir_opt = if sort_dir.trim().is_empty() {
        None
    } else {
        Some(sort_dir)
    };
    sort_entries(&mut entries, sort_by_opt, sort_dir_opt);

    let total_count = entries.len();
    let title = if tag_label.trim().is_empty() {
        "Тег".to_string()
    } else {
        tag_label.trim().to_string()
    };

    DirectoryListing {
        current_path: title.clone(),
        parent_path: None,
        breadcrumbs: vec![BreadcrumbPart {
            name: title,
            path: String::new(),
        }],
        entries,
        total_count,
        drives: list_drives(),
        quick_roots: list_quick_roots(),
    }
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
            thread::sleep(Duration::from_millis(EJECT_LOCK_RETRY_MS));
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
            size_of::<PREVENT_MEDIA_REMOVAL>() as u32,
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
            size_of::<BITMAP>() as i32,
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
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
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
            let hbm = factory
                .GetImage(sz, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY)
                .ok()?;
            return hbitmap_to_png_data_url(hbm, true);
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
/// Skips folders and non-preview/non-app files so Obsidian vector icons never flicker into shell icons.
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
        if is_dir {
            continue;
        }
        let modified_ms = metadata_modified_ms(&meta);
        let ext = Path::new(&norm_path)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let (category, try_thumbnail) = classify_entry(is_dir, &ext);
        if !try_thumbnail && category != "app" {
            continue;
        }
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

/// Strictly validates an external URL for safe default-browser / mail client launch.
/// Allows ONLY `http://`, `https://`, and `mailto:` and rejects control characters / quotes.
pub fn validate_external_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return Err("Некорректная ссылка".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c == '"') {
        return Err("Ссылка содержит недопустимые символы".to_string());
    }
    let low = trimmed.to_ascii_lowercase();
    let allowed = low.starts_with("https://")
        || low.starts_with("http://")
        || low.starts_with("mailto:");
    if !allowed {
        return Err("Поддерживаются только ссылки http, https и mailto".to_string());
    }
    Ok(trimmed.to_string())
}

/// Opens a validated `http://`, `https://`, or `mailto:` URL via Win32 `ShellExecuteW` (`"open"`).
pub fn open_external_url(raw_url: &str) -> Result<(), String> {
    let url = validate_external_url(raw_url)?;
    let _com = ExplorerComGuard::init_sta();
    let verb = wide("open");
    let target = wide(&url);
    let code = unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOW,
        )
        .0 as isize
    };
    if code <= 32 {
        return Err(format_shell_execute_error(code, &url));
    }
    Ok(())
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
        pFiles: size_of::<DROPFILES>() as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    let wide_chars = encode_double_null_utf16(&normalized);

    let header_size = size_of::<DROPFILES>();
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
            thread::sleep(Duration::from_millis(delay_ms));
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
    let header_size = size_of::<DROPFILES>();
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
    crate::win_shell::mark_native_explorer_bypass();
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

    pub fn cancel_for_owner(&self, owner: &str, request_id: Option<&str>) {
        let guard = lock_unpoisoned(&self.active);
        match request_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => {
                if let Some(flag) = guard.get(id) {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
            None => {
                let prefix = format!("{owner}:");
                for (k, flag) in guard.iter() {
                    if k.starts_with(&prefix) {
                        flag.store(true, AtomicOrdering::Release);
                    }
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
            // Cancel older batch jobs in the same window + scope ("explorer-2:list:*" or legacy "list:*")
            let parts: Vec<&str> = req_id.split(':').collect();
            let scope_prefix: Option<String> = match parts.as_slice() {
                [win, scope, ..]
                    if !win.is_empty()
                        && matches!(*scope, "list" | "inspector" | "sel" | "props") =>
                {
                    Some(format!("{win}:{scope}:"))
                }
                [scope, ..] if matches!(*scope, "list" | "inspector" | "sel" | "props") => {
                    Some(format!("{scope}:"))
                }
                _ => None,
            };
            for (k, existing) in active.iter() {
                if k == &req_id || scope_prefix.as_deref().is_some_and(|p| k.starts_with(p)) {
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

struct SearchFlagCleanup {
    map: Arc<Mutex<HashMap<String, (String, Arc<AtomicBool>)>>>,
    key: String,
    flag: Arc<AtomicBool>,
}

impl Drop for SearchFlagCleanup {
    fn drop(&mut self) {
        let mut guard = lock_unpoisoned(&self.map);
        if guard
            .get(&self.key)
            .is_some_and(|(_, existing)| Arc::ptr_eq(existing, &self.flag))
        {
            guard.remove(&self.key);
        }
    }
}

pub struct ExplorerSearchManager {
    active: Arc<Mutex<HashMap<String, (String, Arc<AtomicBool>)>>>,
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
                if let Some((_, flag)) = guard.get(id) {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
            None => {
                for (_, flag) in guard.values() {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
        }
    }

    pub fn cancel_for_owner(&self, owner: &str, search_id: Option<&str>) {
        let guard = lock_unpoisoned(&self.active);
        match search_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => {
                if let Some((_, flag)) = guard.get(id) {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
            None => {
                for (entry_owner, flag) in guard.values() {
                    if entry_owner == owner {
                        flag.store(true, AtomicOrdering::Release);
                    }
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
        self.start_search_for_owner("default", root_path, filter, search_id, emit)
    }

    pub fn start_search_for_owner<F>(
        &self,
        owner: &str,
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

        let owner_key = if owner.trim().is_empty() {
            "default"
        } else {
            owner.trim()
        };
        let sid = search_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                format!(
                    "{owner_key}:search-{}",
                    self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1
                )
            });

        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut active = lock_unpoisoned(&self.active);
            if self.suspended.load(AtomicOrdering::Acquire) {
                return Err("Поиск отменён: окно скрыто".to_string());
            }
            for (existing_id, (existing_owner, existing_flag)) in active.iter() {
                if existing_owner == owner_key || existing_id == &sid {
                    existing_flag.store(true, AtomicOrdering::Release);
                }
            }
            active.insert(sid.clone(), (owner_key.to_string(), Arc::clone(&cancel)));
        }

        let compiled = Arc::new(CompiledSearchFilter::compile(&filter, now_unix_ms()));
        let active_arc = Arc::clone(&self.active);
        let sid_thread = sid.clone();

        thread::Builder::new()
            .name("explorer-search-coord".to_string())
            .spawn(move || {
                let _cleanup = SearchFlagCleanup {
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
    watched_by_window: HashMap<String, Vec<String>>,
    watcher: Option<RecommendedWatcher>,
    control_tx: Option<mpsc::Sender<WatcherControl>>,
    join: Option<JoinHandle<()>>,
}

impl Default for WatcherRuntime {
    fn default() -> Self {
        Self {
            watched: Arc::new(Mutex::new(HashMap::new())),
            watched_by_window: HashMap::new(),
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

    fn take_watcher_stop_locked(rt: &mut WatcherRuntime) -> Option<JoinHandle<()>> {
        let _dropped_watcher = rt.watcher.take();
        if let Some(tx) = rt.control_tx.take() {
            let _ = tx.send(WatcherControl::Stop);
        }
        lock_unpoisoned(&rt.watched).clear();
        rt.join.take()
    }

    pub fn clear(&self) {
        let join = {
            let mut rt = lock_unpoisoned(&self.runtime);
            rt.watched_by_window.clear();
            Self::take_watcher_stop_locked(&mut rt)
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
        self.set_watched_paths_for_window("explorer", paths, folder_sizes, on_change)
    }

    pub fn set_watched_paths_for_window<F>(
        &self,
        window_label: &str,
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

        // Hold `self.runtime` across BOTH per-window path merging and watcher updates so
        // concurrent multi-window calls can never interleave and apply a stale path union.
        let mut rt = lock_unpoisoned(&self.runtime);
        if self.suspended.load(AtomicOrdering::Acquire) {
            rt.watched_by_window.clear();
            let join = Self::take_watcher_stop_locked(&mut rt);
            drop(rt);
            if let Some(handle) = join {
                let _ = handle.join();
            }
            return Ok(0);
        }

        if paths.is_empty() {
            rt.watched_by_window.remove(window_label);
        } else {
            rt.watched_by_window.insert(window_label.to_string(), paths);
        }

        let mut win_keys: Vec<String> = rt.watched_by_window.keys().cloned().collect();
        win_keys.sort();
        let mut desired: HashMap<String, String> = HashMap::new();
        'outer: for k in win_keys {
            if let Some(list) = rt.watched_by_window.get(&k) {
                for raw in list {
                    if desired.len() >= MAX_WATCHED_PATHS {
                        break 'outer;
                    }
                    if normalize_virtual_location(raw).is_some() {
                        continue;
                    }
                    let Ok(norm) = normalize_windows_path(raw) else {
                        continue;
                    };
                    if !Path::new(&norm).is_dir() {
                        continue;
                    }
                    desired.entry(norm.to_lowercase()).or_insert(norm);
                }
            }
        }

        if desired.is_empty() {
            let join = Self::take_watcher_stop_locked(&mut rt);
            drop(rt);
            if let Some(handle) = join {
                let _ = handle.join();
            }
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
            let join = Self::take_watcher_stop_locked(&mut rt);
            drop(rt);
            if let Some(handle) = join {
                let _ = handle.join();
            }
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
    context_extras_cache: Mutex<ContextExtrasCache>,
    quicklook: Mutex<QuickLookTokenStore>,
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
            context_extras_cache: Mutex::new(ContextExtrasCache::new()),
            quicklook: Mutex::new(QuickLookTokenStore::new(PRISMQL_MAX_ACTIVE_TOKENS)),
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
        lock_unpoisoned(&self.quicklook).clear();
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

    pub fn cancel_sha256_for_owner(&self, owner: &str, request_id: Option<&str>) {
        let guard = lock_unpoisoned(&self.sha256_active);
        match request_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => {
                if let Some(flag) = guard.get(id) {
                    flag.store(true, AtomicOrdering::Release);
                }
            }
            None => {
                let prefix = format!("{owner}:");
                for (k, flag) in guard.iter() {
                    if k.starts_with(&prefix) {
                        flag.store(true, AtomicOrdering::Release);
                    }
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
                VIRTUAL_NEWTAB_URI => "Новая вкладка",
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

    pub fn set_watched_paths_for_window<F>(
        &self,
        window_label: &str,
        paths: Vec<String>,
        on_change: F,
    ) -> Result<usize, String>
    where
        F: Fn(ExplorerFsChangedEvent) + Send + Sync + 'static,
    {
        self.watcher.set_watched_paths_for_window(
            window_label,
            paths,
            Arc::clone(&self.folder_sizes),
            on_change,
        )
    }

    pub fn release_window_services<F>(&self, window_label: &str, on_change: F)
    where
        F: Fn(ExplorerFsChangedEvent) + Send + Sync + 'static,
    {
        self.search.cancel_for_owner(window_label, None);
        self.folder_sizes.cancel_for_owner(window_label, None);
        self.cancel_sha256_for_owner(window_label, None);
        let _ = self.watcher.set_watched_paths_for_window(
            window_label,
            Vec::new(),
            Arc::clone(&self.folder_sizes),
            on_change,
        );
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
                    VIRTUAL_NEWTAB_URI => "Новая вкладка",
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
                    TransferJobParams {
                        job_id: job_id_thread,
                        operation,
                        sources,
                        source_dir,
                        target_dir,
                        ctrl,
                        undo: undo_arc,
                        folder_sizes: folder_sizes_arc,
                        visibility_threshold: vis_threshold,
                    },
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

struct TransferJobParams {
    job_id: String,
    operation: String,
    sources: Vec<String>,
    source_dir: String,
    target_dir: String,
    ctrl: Arc<TransferJobControl>,
    undo: Arc<ExplorerUndoStack>,
    folder_sizes: Arc<ExplorerFolderSizeManager>,
    visibility_threshold: Duration,
}

struct ZipCompressJobParams {
    job_id: String,
    sources: Vec<String>,
    target_dir: String,
    archive_name: String,
    final_archive_path: String,
    ctrl: Arc<TransferJobControl>,
    folder_sizes: Arc<ExplorerFolderSizeManager>,
    visibility_threshold: Duration,
}

struct ZipExtractJobParams {
    job_id: String,
    archive_norm: String,
    target_dir: String,
    dest_folder_path: String,
    strip_single_root: Option<String>,
    skip_macosx: bool,
    ctrl: Arc<TransferJobControl>,
    folder_sizes: Arc<ExplorerFolderSizeManager>,
    visibility_threshold: Duration,
}

struct TarExtractJobParams {
    job_id: String,
    archive_norm: String,
    target_dir: String,
    archive_stem: String,
    total_items: usize,
    ctrl: Arc<TransferJobControl>,
    folder_sizes: Arc<ExplorerFolderSizeManager>,
    visibility_threshold: Duration,
}

fn compute_transfer_speed_eta(
    transferred: u64,
    total_bytes: u64,
    active_dur: Duration,
) -> (u64, Option<u64>) {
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
}

fn run_transfer_job<F>(params: TransferJobParams, emit: F)
where
    F: Fn(TransferProgressEvent) + Send + Sync + 'static,
{
    let TransferJobParams {
        job_id,
        operation,
        sources,
        source_dir,
        target_dir,
        ctrl,
        undo,
        folder_sizes,
        visibility_threshold,
    } = params;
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
        let (speed, eta) = compute_transfer_speed_eta(xfer_bytes, total_bytes, active_dur);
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

// ======================= STORY 2.4: ZIP, OPEN WITH, SHELL VERBS & NATIVE ICONTEXTMENU =======================

const CONTEXT_EXTRAS_CACHE_TTL_SECS: u64 = 300;
const CONTEXT_EXTRAS_CACHE_CAPACITY: usize = 64;
const CONTEXT_SHELL_VERB_MAX: usize = 6;
const CONTEXT_OPEN_WITH_MAX: usize = 12;
const CONTEXT_SHELL_PROBE_TIMEOUT_MS: u64 = 350;
const ZIP_EXTRACT_MAX_ENTRIES: usize = 100_000;
const CMIC_MASK_PTINVOKE: u32 = 0x2000_0000;
const HRESULT_WIN32_CANCELLED: i32 = 0x8007_04C7u32 as i32;

static NATIVE_CTX_MENU_ACTIVE: AtomicBool = AtomicBool::new(false);
static NATIVE_CTX_CLASS_REGISTERED: OnceLock<bool> = OnceLock::new();
static DETECTED_EDITORS_CACHE: OnceLock<Vec<DetectedEditorEntry>> = OnceLock::new();

#[derive(Debug, Clone)]
struct DetectedEditorEntry {
    id: &'static str,
    label: &'static str,
    exe_path: String,
    supports_folder: bool,
    supports_file: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenWithApp {
    pub id: String,
    pub name: String,
    pub exe_path: Option<String>,
    pub icon_data: Option<String>,
    pub recommended: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ContextShellVerb {
    pub id: String,
    pub label: String,
    pub verb: Option<String>,
    pub command: Option<String>,
    pub source: String,
    pub icon_data: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuExtras {
    pub open_with: Vec<OpenWithApp>,
    pub editors: Vec<ContextShellVerb>,
    pub shell_verbs: Vec<ContextShellVerb>,
    pub from_cache: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NativeMenuRequest {
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub dir_path: String,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default = "default_true")]
    pub extended: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NativeMenuResult {
    pub invoked: bool,
    pub verb: Option<String>,
    pub canceled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZipCompressRequest {
    pub sources: Vec<String>,
    #[serde(default)]
    pub target_dir: Option<String>,
    #[serde(default)]
    pub archive_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZipExtractRequest {
    pub archive_path: String,
    #[serde(default)]
    pub target_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InvokeShellVerbRequest {
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub dir_path: Option<String>,
    pub source: String,
    #[serde(default)]
    pub verb: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenWithInvokeRequest {
    pub path: String,
    pub app_id: String,
    #[serde(default)]
    pub exe_path: Option<String>,
}

#[derive(Debug, Clone)]
struct ContextExtrasCacheItem {
    stored_at: Instant,
    last_used: u64,
    open_with: Vec<OpenWithApp>,
    shell_verbs: Vec<ContextShellVerb>,
}

#[derive(Debug)]
struct ContextExtrasCache {
    tick: u64,
    entries: HashMap<String, ContextExtrasCacheItem>,
}

impl ContextExtrasCache {
    fn new() -> Self {
        Self {
            tick: 0,
            entries: HashMap::with_capacity(16),
        }
    }

    fn get(&mut self, key: &str) -> Option<(Vec<OpenWithApp>, Vec<ContextShellVerb>)> {
        let ttl = Duration::from_secs(CONTEXT_EXTRAS_CACHE_TTL_SECS);
        let expired = self
            .entries
            .get(key)
            .is_some_and(|e| e.stored_at.elapsed() > ttl);
        if expired {
            self.entries.remove(key);
            return None;
        }
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let entry = self.entries.get_mut(key)?;
        entry.last_used = tick;
        Some((entry.open_with.clone(), entry.shell_verbs.clone()))
    }

    fn put(
        &mut self,
        key: String,
        open_with: Vec<OpenWithApp>,
        shell_verbs: Vec<ContextShellVerb>,
    ) {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        let ttl = Duration::from_secs(CONTEXT_EXTRAS_CACHE_TTL_SECS);
        self.entries.retain(|_, v| v.stored_at.elapsed() <= ttl);
        while self.entries.len() >= CONTEXT_EXTRAS_CACHE_CAPACITY {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.entries.insert(
            key,
            ContextExtrasCacheItem {
                stored_at: Instant::now(),
                last_used: tick,
                open_with,
                shell_verbs,
            },
        );
    }
}

/// Pure helper: checks whether a path points to a Windows executable or script eligible for `runas`.
pub fn is_executable_or_script_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return false;
    }
    let ext = Path::new(trimmed)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "exe" | "bat" | "cmd" | "msi" | "ps1" | "lnk" | "com" | "scr"
    )
}

fn is_code_or_text_extension(ext: &str) -> bool {
    matches!(
        ext,
        "txt"
            | "md"
            | "markdown"
            | "json"
            | "jsonc"
            | "toml"
            | "yaml"
            | "yml"
            | "xml"
            | "ini"
            | "cfg"
            | "conf"
            | "env"
            | "log"
            | "csv"
            | "tsv"
            | "rs"
            | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "cjs"
            | "css"
            | "scss"
            | "sass"
            | "less"
            | "html"
            | "htm"
            | "svg"
            | "py"
            | "pyw"
            | "go"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "cc"
            | "cs"
            | "java"
            | "kt"
            | "kts"
            | "swift"
            | "rb"
            | "php"
            | "sql"
            | "sh"
            | "bash"
            | "zsh"
            | "ps1"
            | "bat"
            | "cmd"
            | "lua"
            | "vue"
            | "svelte"
            | "zig"
            | "gitignore"
            | "dockerfile"
            | "lock"
    )
}

/// Computes a collision-free `.zip` filename inside `parent_dir` for 1+ selected sources.
pub fn compute_zip_archive_name(sources: &[String], parent_dir: &Path) -> Result<String, String> {
    if sources.is_empty() {
        return Err("Не выбраны объекты для сжатия".to_string());
    }
    let base_stem = if sources.len() == 1 {
        let p = Path::new(&sources[0]);
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Архив")
            .trim();
        let is_dir = fs::symlink_metadata(p).map(|m| m.is_dir()).unwrap_or(false);
        let (stem, _) = split_stem_and_ext(name, is_dir);
        let clean = stem.trim().trim_end_matches('.');
        if clean.is_empty() {
            "Архив".to_string()
        } else {
            clean.to_string()
        }
    } else {
        let folder_name = parent_dir
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Архив");
        let clean = folder_name.trim_end_matches('.');
        if clean.is_empty() {
            "Архив".to_string()
        } else {
            clean.to_string()
        }
    };

    let desired = format!("{base_stem}.zip");
    match generate_unique_child_name(parent_dir, &desired, false) {
        Ok(name) => Ok(name),
        Err(_) => generate_unique_child_name(parent_dir, "Архив.zip", false),
    }
}

/// Strict Zip-Slip & Windows filename guard for archive entry relative paths.
/// Returns `Ok(None)` for benign standalone root directory entries such as `"."` or `"./"`.
pub fn sanitize_zip_entry_relative_path(raw_name: &str) -> Result<Option<PathBuf>, String> {
    if raw_name.is_empty() {
        return Err("Архив содержит запись с пустым путём".to_string());
    }
    if raw_name.contains('\0') {
        return Err("Архив содержит небезопасный путь (Zip-Slip)".to_string());
    }
    if raw_name.starts_with('/') || raw_name.starts_with('\\') {
        return Err("Архив содержит небезопасный абсолютный путь (Zip-Slip)".to_string());
    }
    let bytes = raw_name.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err("Архив содержит небезопасный путь с буквой диска (Zip-Slip)".to_string());
    }

    let trimmed = raw_name.trim_end_matches(|c| c == '/' || c == '\\');
    if trimmed.is_empty() {
        return Err("Архив содержит запись с пустым путём".to_string());
    }

    let mut out = PathBuf::new();
    let mut saw_dot_seg = false;
    for seg in trimmed.split(|c| c == '/' || c == '\\') {
        if seg.is_empty() {
            continue;
        }
        if seg == ".." {
            return Err("Архив содержит небезопасный путь (Zip-Slip)".to_string());
        }
        if seg == "." {
            saw_dot_seg = true;
            continue;
        }
        let valid_seg = validate_windows_filename(seg)
            .map_err(|e| format!("Небезопасное имя в архиве «{seg}»: {e}"))?;
        out.push(valid_seg);
    }

    if out.as_os_str().is_empty() {
        if saw_dot_seg {
            return Ok(None);
        }
        return Err("Архив содержит некорректный путь".to_string());
    }
    Ok(Some(out))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveExtractPlan {
    pub desired_folder_name: String,
    pub strip_single_root: Option<String>,
    pub skip_macosx: bool,
}

const COMPOUND_ARCHIVE_SUFFIXES: &[&str] = &[
    ".tar.gz",
    ".tar.bz2",
    ".tar.xz",
    ".tar.zst",
    ".tar.lz",
    ".tar.lzma",
    ".tar.br",
];

const SINGLE_ARCHIVE_SUFFIXES: &[&str] = &[
    ".zip", ".7z", ".rar", ".tar", ".tgz", ".tbz", ".tbz2", ".txz", ".tzst", ".gz", ".bz2",
    ".xz", ".zst", ".cbz", ".jar", ".war", ".apk", ".whl",
];

/// Derives a safe Windows folder name from an archive filename, stripping compound suffixes
/// like `.tar.gz`/`.tar.bz2`/`.tar.xz` as well as `.zip`/`.7z`/`.rar`.
pub fn archive_extract_folder_stem(archive_name: &str) -> String {
    let trimmed = archive_name.trim();
    let lower = trimmed.to_ascii_lowercase();
    let mut stripped = trimmed;

    let mut matched_compound = false;
    for suffix in COMPOUND_ARCHIVE_SUFFIXES {
        if lower.ends_with(suffix) && trimmed.len() >= suffix.len() {
            stripped = &trimmed[..trimmed.len() - suffix.len()];
            matched_compound = true;
            break;
        }
    }
    if !matched_compound {
        for suffix in SINGLE_ARCHIVE_SUFFIXES {
            if lower.ends_with(suffix) && trimmed.len() >= suffix.len() {
                stripped = &trimmed[..trimmed.len() - suffix.len()];
                break;
            }
        }
    }

    let cleaned = stripped.trim().trim_end_matches(['.', ' ']);
    if cleaned.is_empty() {
        return "Архив".to_string();
    }
    validate_windows_filename(cleaned).unwrap_or_else(|_| "Архив".to_string())
}

/// Returns `true` when `archive_path` should be extracted via Windows built-in `tar.exe` (libarchive)
/// instead of the native Rust `zip` crate.
pub fn is_tar_handled_archive_path(archive_path: &str) -> bool {
    let low = archive_path.trim().to_ascii_lowercase();
    COMPOUND_ARCHIVE_SUFFIXES.iter().any(|s| low.ends_with(s))
        || [
            ".tar", ".tgz", ".tbz", ".tbz2", ".txz", ".tzst", ".7z", ".rar",
        ]
        .iter()
        .any(|s| low.ends_with(s))
}

fn is_macosx_meta_component(seg: &str) -> bool {
    seg.eq_ignore_ascii_case("__MACOSX")
}

/// Computes smart subfolder extraction layout from pre-sanitized archive entries `(rel_path, is_dir)`:
/// - If ALL non-`__MACOSX` entries live inside a single top-level directory, unwrap that root folder
///   directly into `<parent>/<root_dir>` (or deduplicated `<root_dir> (2)`) to avoid `foo/foo/` double-nesting.
/// - Otherwise (flat files, single loose file, multiple top-level folders, or empty archive), create a
///   dedicated subfolder named after `archive_extract_folder_stem(archive_name)` so loose files NEVER dump into parent.
pub fn plan_archive_extract_layout(
    archive_name: &str,
    entries: &[(Option<PathBuf>, bool)],
) -> ArchiveExtractPlan {
    let fallback_stem = archive_extract_folder_stem(archive_name);
    let mut saw_macosx = false;
    let mut single_root_key: Option<String> = None;
    let mut single_root_display: Option<String> = None;
    let mut can_unwrap = true;
    let mut saw_non_macosx = false;

    for (rel_opt, is_dir) in entries {
        let Some(rel) = rel_opt else {
            continue;
        };
        let mut comps = rel.components();
        let Some(first) = comps.next() else {
            continue;
        };
        let first_str = first.as_os_str().to_string_lossy().to_string();
        if is_macosx_meta_component(&first_str) {
            saw_macosx = true;
            continue;
        }
        saw_non_macosx = true;
        let has_nested = comps.next().is_some();
        // A single loose file at archive root MUST NOT be unwrapped directly into the parent folder!
        if !has_nested && !*is_dir {
            can_unwrap = false;
            break;
        }
        let key = first_str.to_lowercase();
        match &single_root_key {
            None => {
                single_root_key = Some(key);
                single_root_display = Some(first_str);
            }
            Some(existing) if existing == &key => {}
            Some(_) => {
                can_unwrap = false;
                break;
            }
        }
    }

    if can_unwrap && saw_non_macosx {
        if let Some(root_name) = single_root_display {
            let safe_folder =
                validate_windows_filename(&root_name).unwrap_or_else(|_| fallback_stem.clone());
            return ArchiveExtractPlan {
                desired_folder_name: safe_folder,
                strip_single_root: Some(root_name),
                skip_macosx: saw_macosx,
            };
        }
    }

    ArchiveExtractPlan {
        desired_folder_name: fallback_stem,
        strip_single_root: None,
        skip_macosx: false,
    }
}

fn resolve_windows_tar_exe() -> PathBuf {
    if let Ok(sys_root) = std::env::var("SystemRoot") {
        let candidate = PathBuf::from(sys_root).join("System32").join("tar.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("tar.exe")
}

fn validate_raw_tar_listing_line(raw: &str) -> Result<(), String> {
    if raw.contains('\0') {
        return Err("Архив содержит небезопасный путь (Zip-Slip)".to_string());
    }
    let trimmed = raw.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err("Архив содержит небезопасный абсолютный путь (Zip-Slip)".to_string());
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err("Архив содержит небезопасный путь с буквой диска (Zip-Slip)".to_string());
    }
    for seg in trimmed.split(|c| c == '/' || c == '\\') {
        if seg == ".." {
            return Err("Архив содержит небезопасный путь (Zip-Slip)".to_string());
        }
    }
    Ok(())
}

fn verify_extracted_tree_confined(dir: &Path, canonical_root: &Path) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Не удалось проверить распакованные файлы: {e}"))?;
    for item in entries {
        let item = item.map_err(|e| format!("Ошибка чтения распакованного файла: {e}"))?;
        let p = item.path();
        let meta = fs::symlink_metadata(&p)
            .map_err(|e| format!("Не удалось проверить атрибуты файла: {e}"))?;
        let is_reparse = (meta.file_attributes() & WIN_FILE_ATTRIBUTE_REPARSE_POINT) != 0;
        if is_reparse || meta.file_type().is_symlink() {
            if !canonical_path_is_inside_dir(&p, canonical_root) {
                return Err("Архив содержит небезопасную ссылку за пределы папки (Zip-Slip)".to_string());
            }
            continue;
        }
        if meta.is_dir() {
            if !canonical_path_is_inside_dir(&p, canonical_root) {
                return Err("Архив содержит небезопасный путь (Zip-Slip)".to_string());
            }
            verify_extracted_tree_confined(&p, canonical_root)?;
        }
    }
    Ok(())
}

/// Resolves Windows MUI indirect strings (`@dll,-id`) and strips Win32 mnemonic `&` / hotkey tabs.
pub fn parse_mui_verb_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let resolved = if trimmed.starts_with('@') {
        let src_w = wide(trimmed);
        let mut buf = vec![0u16; 512];
        let ok = unsafe { SHLoadIndirectString(PCWSTR(src_w.as_ptr()), &mut buf, None).is_ok() };
        if !ok {
            return String::new();
        }
        let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..nul])
    } else {
        trimmed.to_string()
    };

    let before_tab = resolved.split('\t').next().unwrap_or(&resolved);
    let mut cleaned = String::with_capacity(before_tab.len());
    let mut chars = before_tab.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            if chars.peek() == Some(&'&') {
                chars.next();
                cleaned.push('&');
            }
            // Otherwise drop single Win32 accelerator mnemonic prefix
        } else {
            cleaned.push(ch);
        }
    }
    cleaned.trim().to_string()
}

/// Filters out built-in Explorer verbs already rendered natively in Obsidian Explorer's 1-level menu.
pub fn filter_shell_verb_candidate(label: &str, canonical_verb: Option<&str>) -> bool {
    let clean_label = label.trim();
    if clean_label.is_empty() || clean_label.chars().count() > 72 {
        return false;
    }

    if let Some(verb) = canonical_verb {
        let v = verb.trim().to_ascii_lowercase();
        if matches!(
            v.as_str(),
            "open"
                | "opennewprocess"
                | "opennewwindow"
                | "openas"
                | "runas"
                | "runasuser"
                | "cut"
                | "copy"
                | "paste"
                | "link"
                | "delete"
                | "rename"
                | "properties"
                | "find"
                | "explore"
                | "print"
                | "printto"
                | "copyaspath"
                | "pintohome"
                | "pintostartscreen"
                | "taskbarpin"
                | "taskbarunpin"
                | "extract"
                | "extractall"
                | "compress"
                | "sendto"
                | "windows.share"
                | "windows.modernshare"
                | "sharing"
                | "restorepreviousversions"
                | "preview"
                | "powershell"
                | "cmd"
                | "windowsterminal"
                | "wt"
                | "openinwindowsterminal"
                | "windows.compress"
                | "windows.compress.zip"
                | "windows.extractall"
                | "windows.openwith"
                | "windows.copyaspath"
                | "windows.delete"
                | "windows.rename"
                | "windows.properties"
        ) {
            return false;
        }
    }

    let low = clean_label
        .to_lowercase()
        .replace('…', "")
        .replace("...", "")
        .trim()
        .to_string();

    if matches!(
        low.as_str(),
        "open"
            | "open with"
            | "open in new window"
            | "open in new tab"
            | "open in terminal"
            | "open in windows terminal"
            | "run as administrator"
            | "cut"
            | "copy"
            | "paste"
            | "delete"
            | "rename"
            | "properties"
            | "copy as path"
            | "create shortcut"
            | "send to"
            | "share"
            | "pin to quick access"
            | "pin to start"
            | "pin to taskbar"
            | "unpin from quick access"
            | "unpin from start"
            | "unpin from taskbar"
            | "extract all"
            | "compress to"
            | "compress to zip file"
            | "show more options"
            | "restore previous versions"
            | "include in library"
            | "give access to"
            | "print"
            | "открыть"
            | "открыть с помощью"
            | "открыть в новом окне"
            | "открыть в новой вкладке"
            | "закрепить на панели задач"
            | "открепить от панели задач"
            | "закрепить на начальном экране"
            | "открепить от начального экрана"
            | "закрепить на панели быстрого доступа"
            | "открепить от панели быстрого доступа"
            | "открыть в терминале"
            | "открыть в терминале windows"
            | "запуск от имени администратора"
            | "запустить от имени администратора"
            | "вырезать"
            | "копировать"
            | "вставить"
            | "удалить"
            | "переименовать"
            | "свойства"
            | "копировать как путь"
            | "создать ярлык"
            | "отправить"
            | "поделиться"
            | "извлечь все"
            | "сжать в"
            | "сжать в zip-файл"
            | "показать дополнительные параметры"
            | "восстановить прежнюю версию"
            | "добавить в библиотеку"
            | "предоставить доступ"
            | "печать"
    ) {
        return false;
    }

    if low.starts_with("compress to ") || low.starts_with("сжать в ") {
        return false;
    }

    true
}

fn canonical_path_is_inside_dir(candidate: &Path, canonical_root: &Path) -> bool {
    let Ok(canon) = fs::canonicalize(candidate) else {
        return false;
    };
    let root_s = canonical_root
        .to_string_lossy()
        .to_lowercase()
        .trim_end_matches('\\')
        .to_string();
    let cand_s = canon
        .to_string_lossy()
        .to_lowercase()
        .trim_end_matches('\\')
        .to_string();
    cand_s == root_s || cand_s.starts_with(&format!("{root_s}\\"))
}

fn format_zip_error(err: zip::result::ZipError) -> String {
    match err {
        zip::result::ZipError::InvalidArchive(msg) => {
            format!("Файл повреждён или не является корректным ZIP-архивом ({msg})")
        }
        zip::result::ZipError::UnsupportedArchive(msg) => {
            let low = msg.to_ascii_lowercase();
            if low.contains("password") || low.contains("encrypt") || low.contains("aes") {
                "Архив защищён паролем — распаковка зашифрованных ZIP не поддерживается".to_string()
            } else {
                format!("Неподдерживаемый формат ZIP-архива ({msg})")
            }
        }
        zip::result::ZipError::Io(io_err) => format!("Ошибка чтения/записи архива: {io_err}"),
        other => format!("Ошибка обработки ZIP-архива: {other}"),
    }
}

fn zip_datetime_to_unix_ms(dt: Option<zip::DateTime>) -> u64 {
    let Some(d) = dt else {
        return 0;
    };
    // Approximate UTC epoch calculation for conflict comparison display (sufficient for UI)
    let year = d.year() as i64;
    let month = d.month() as i64;
    let day = d.day() as i64;
    if !(1970..=2107).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return 0;
    }
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days
        .saturating_mul(86_400)
        .saturating_add((d.hour() as i64) * 3600)
        .saturating_add((d.minute() as i64) * 60)
        .saturating_add(d.second() as i64);
    if secs <= 0 {
        0
    } else {
        (secs as u64).saturating_mul(1000)
    }
}

struct ZipPlanEntry {
    src_path: Option<PathBuf>,
    zip_name: String,
    is_dir: bool,
    size_bytes: u64,
}

#[inline]
fn should_skip_zip_reparse_entry(is_dir: bool, file_attributes: u32) -> bool {
    is_dir && (file_attributes & WIN_FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

fn collect_zip_compress_plan(
    sources: &[String],
    skip_norm_lowers: &[String],
) -> Result<(Vec<ZipPlanEntry>, u64), String> {
    let mut entries: Vec<ZipPlanEntry> = Vec::new();
    let mut total_bytes = 0u64;

    for raw_src in sources {
        let src_path = Path::new(raw_src);
        let meta = fs::symlink_metadata(src_path)
            .map_err(|e| format!("Исходный объект не найден ({raw_src}): {e}"))?;
        if should_skip_zip_reparse_entry(meta.is_dir(), meta.file_attributes()) {
            continue;
        }
        let base_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("Некорректное имя объекта: {raw_src}"))?
            .to_string();

        if !meta.is_dir() {
            let low = raw_src.to_lowercase();
            if skip_norm_lowers.iter().any(|s| s == &low) {
                continue;
            }
            let sz = meta.len();
            total_bytes = total_bytes.saturating_add(sz);
            entries.push(ZipPlanEntry {
                src_path: Some(src_path.to_path_buf()),
                zip_name: base_name,
                is_dir: false,
                size_bytes: sz,
            });
            continue;
        }

        // Iterative walk of directory skipping directory reparse-point loops and output archive
        let mut stack: Vec<(PathBuf, String)> = vec![(src_path.to_path_buf(), base_name)];
        let mut visited = 0usize;
        while let Some((cur_dir, rel_prefix)) = stack.pop() {
            visited += 1;
            if visited > ZIP_EXTRACT_MAX_ENTRIES {
                return Err("Слишком много объектов для сжатия в один ZIP-архив".to_string());
            }
            let dir_zip_name = format!("{rel_prefix}/");
            entries.push(ZipPlanEntry {
                src_path: None,
                zip_name: dir_zip_name,
                is_dir: true,
                size_bytes: 0,
            });

            let iter = fs::read_dir(&cur_dir).map_err(|e| {
                format!("Нет доступа к папке «{}»: {e}", cur_dir.display())
            })?;
            let mut children: Vec<PathBuf> = Vec::new();
            for item in iter {
                let child = item.map_err(|e| format!("Ошибка чтения папки: {e}"))?;
                children.push(child.path());
            }
            children.sort_by(|a, b| {
                let na = a.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let nb = b.file_name().and_then(|n| n.to_str()).unwrap_or("");
                natural_cmp(na, nb)
            });

            for child_path in children {
                let child_norm = child_path.to_string_lossy().to_lowercase();
                if skip_norm_lowers.iter().any(|s| s == &child_norm) {
                    continue;
                }
                let Ok(cmeta) = fs::symlink_metadata(&child_path) else {
                    continue;
                };
                if should_skip_zip_reparse_entry(cmeta.is_dir(), cmeta.file_attributes()) {
                    continue;
                }
                let Some(cname) = child_path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let child_rel = format!("{rel_prefix}/{cname}");
                if cmeta.is_dir() {
                    stack.push((child_path, child_rel));
                } else {
                    let sz = cmeta.len();
                    total_bytes = total_bytes.saturating_add(sz);
                    entries.push(ZipPlanEntry {
                        src_path: Some(child_path),
                        zip_name: child_rel,
                        is_dir: false,
                        size_bytes: sz,
                    });
                }
            }
        }
    }

    if entries.is_empty() {
        return Err("Нет доступных файлов или папок для сжатия в ZIP-архив".to_string());
    }

    Ok((entries, total_bytes))
}

impl ExplorerTransferManager {
    /// Compresses 1+ selected files/folders atomically into a uniquely named `.zip` archive,
    /// streaming progress (`> 400 ms` card), Pause, and Cancel through `TransferProgressEvent`.
    pub fn start_zip_compress<F>(
        &self,
        req: ZipCompressRequest,
        emit: F,
    ) -> Result<String, String>
    where
        F: Fn(TransferProgressEvent) + Send + Sync + 'static,
    {
        if req.sources.is_empty() {
            return Err("Не выбраны объекты для сжатия".to_string());
        }
        let mut sources = Vec::with_capacity(req.sources.len());
        let mut seen = HashSet::new();
        for raw in &req.sources {
            if normalize_virtual_location(raw).is_some() {
                return Err("Нельзя сжимать виртуальные разделы".to_string());
            }
            let norm = normalize_windows_path(raw)?;
            if is_root_path(&norm) {
                return Err(format!("Нельзя сжать корневой диск: {norm}"));
            }
            if fs::symlink_metadata(&norm).is_err() {
                return Err(format!("Исходный объект не найден: {norm}"));
            }
            if seen.insert(norm.to_lowercase()) {
                sources.push(norm);
            }
        }

        let target_dir = if let Some(ref td) = req.target_dir {
            if normalize_virtual_location(td).is_some() {
                return Err("Нельзя создать архив в виртуальном разделе".to_string());
            }
            normalize_windows_path(td)?
        } else {
            compute_parent_path(&sources[0])
                .ok_or_else(|| "Не удалось определить папку для создания архива".to_string())?
        };
        let target_dir_path = Path::new(&target_dir);
        if !target_dir_path.is_dir() {
            return Err(format!("Папка назначения не найдена: {target_dir}"));
        }

        let archive_name = if let Some(ref explicit) = req.archive_name {
            let trimmed = explicit.trim();
            let with_ext = if trimmed.to_ascii_lowercase().ends_with(".zip") {
                trimmed.to_string()
            } else {
                format!("{trimmed}.zip")
            };
            generate_unique_child_name(target_dir_path, &with_ext, false)?
        } else {
            compute_zip_archive_name(&sources, target_dir_path)?
        };
        let final_archive_path = join_windows_child(&target_dir, &archive_name);

        let job_id = format!(
            "zip-{}",
            self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1
        );
        let ctrl = Arc::new(TransferJobControl::new());
        lock_unpoisoned(&self.jobs).insert(job_id.clone(), Arc::clone(&ctrl));

        let jobs_arc = Arc::clone(&self.jobs);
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

                run_zip_compress_job(
                    ZipCompressJobParams {
                        job_id: job_id_thread,
                        sources,
                        target_dir,
                        archive_name,
                        final_archive_path,
                        ctrl,
                        folder_sizes: folder_sizes_arc,
                        visibility_threshold: vis_threshold,
                    },
                    emit,
                );
            })
            .map_err(|e| format!("Не удалось запустить сжатие в ZIP: {e}"))?;

        Ok(job_id)
    }

    /// Safely extracts an archive (`.zip` natively, or `.tar.*`/`.7z`/`.rar` via Windows `tar.exe`)
    /// into a dedicated deduplicated subfolder inside `target_dir` (or archive's parent folder)
    /// with smart single-root unwrap (no `foo/foo/` double-nesting, never dumping loose files into Downloads),
    /// strict Zip-Slip protection, and atomic writes.
    pub fn start_zip_extract<F>(
        &self,
        req: ZipExtractRequest,
        emit: F,
    ) -> Result<String, String>
    where
        F: Fn(TransferProgressEvent) + Send + Sync + 'static,
    {
        if normalize_virtual_location(&req.archive_path).is_some() {
            return Err("Нельзя распаковывать виртуальные разделы".to_string());
        }
        let archive_norm = normalize_windows_path(&req.archive_path)?;
        if is_root_path(&archive_norm) {
            return Err("Нельзя распаковать корневой диск".to_string());
        }
        let archive_meta = fs::metadata(&archive_norm)
            .map_err(|e| format!("Архив не найден ({archive_norm}): {e}"))?;
        if archive_meta.is_dir() {
            return Err("Указанный путь является папкой, а не архивом".to_string());
        }

        let target_dir = if let Some(ref td) = req.target_dir {
            if normalize_virtual_location(td).is_some() {
                return Err("Нельзя распаковывать в виртуальный раздел".to_string());
            }
            normalize_windows_path(td)?
        } else {
            compute_parent_path(&archive_norm)
                .ok_or_else(|| "Не удалось определить папку назначения для распаковки".to_string())?
        };
        if !Path::new(&target_dir).is_dir() {
            return Err(format!("Папка назначения не найдена: {target_dir}"));
        }

        let archive_file_name = Path::new(&archive_norm)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Архив")
            .to_string();

        if is_tar_handled_archive_path(&archive_norm) {
            let tar_exe = resolve_windows_tar_exe();
            let list_out = std::process::Command::new(&tar_exe)
                .arg("-tf")
                .arg(&archive_norm)
                .creation_flags(0x0800_0000)
                .output()
                .map_err(|e| format!("Не удалось запустить системный распаковщик архивов: {e}"))?;
            if !list_out.status.success() {
                let stderr = String::from_utf8_lossy(&list_out.stderr);
                let low = stderr.to_ascii_lowercase();
                if low.contains("passphrase") || low.contains("password") || low.contains("encrypted") {
                    return Err("Архив защищён паролем — распаковка не поддерживается".to_string());
                }
                return Err("Файл повреждён или формат архива не поддерживается".to_string());
            }
            let listing = String::from_utf8_lossy(&list_out.stdout);
            let mut total_items = 0usize;
            for line in listing.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                total_items += 1;
                if total_items > ZIP_EXTRACT_MAX_ENTRIES {
                    return Err("Архив содержит слишком много записей для безопасной распаковки".to_string());
                }
                validate_raw_tar_listing_line(line)?;
            }

            let archive_stem = archive_extract_folder_stem(&archive_file_name);
            let job_id = format!(
                "unzip-{}",
                self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1
            );
            let ctrl = Arc::new(TransferJobControl::new());
            lock_unpoisoned(&self.jobs).insert(job_id.clone(), Arc::clone(&ctrl));

            let jobs_arc = Arc::clone(&self.jobs);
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

                    run_tar_extract_job(
                        TarExtractJobParams {
                            job_id: job_id_thread,
                            archive_norm,
                            target_dir,
                            archive_stem,
                            total_items,
                            ctrl,
                            folder_sizes: folder_sizes_arc,
                            visibility_threshold: vis_threshold,
                        },
                        emit,
                    );
                })
                .map_err(|e| format!("Не удалось запустить распаковку архива: {e}"))?;

            return Ok(job_id);
        }

        // Upfront archive open, full Zip-Slip pre-scan, and smart single-root layout planning
        let file = open_file_non_locking(Path::new(&archive_norm))
            .map_err(|e| format!("Не удалось открыть архив «{archive_norm}»: {e}"))?;
        let mut archive = zip::ZipArchive::new(file).map_err(format_zip_error)?;
        let entry_count = archive.len();
        if entry_count > ZIP_EXTRACT_MAX_ENTRIES {
            return Err("Архив содержит слишком много записей для безопасной распаковки".to_string());
        }
        let mut scanned_entries: Vec<(Option<PathBuf>, bool)> = Vec::with_capacity(entry_count);
        for i in 0..entry_count {
            let entry = archive.by_index_raw(i).map_err(format_zip_error)?;
            if entry.enclosed_name().is_none() {
                return Err("Архив содержит небезопасный путь (Zip-Slip)".to_string());
            }
            let raw_name = entry.name().map_err(format_zip_error)?;
            let sanitized = sanitize_zip_entry_relative_path(raw_name.as_ref())?;
            if sanitized.is_none() && !entry.is_dir() {
                return Err("Архив содержит некорректный путь".to_string());
            }
            scanned_entries.push((sanitized, entry.is_dir()));
        }
        drop(archive);

        let plan = plan_archive_extract_layout(&archive_file_name, &scanned_entries);
        let final_folder_name =
            generate_unique_child_name(Path::new(&target_dir), &plan.desired_folder_name, true)?;
        let dest_folder_path = join_windows_child(&target_dir, &final_folder_name);

        let job_id = format!(
            "unzip-{}",
            self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1
        );
        let ctrl = Arc::new(TransferJobControl::new());
        lock_unpoisoned(&self.jobs).insert(job_id.clone(), Arc::clone(&ctrl));

        let jobs_arc = Arc::clone(&self.jobs);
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

                run_zip_extract_job(
                    ZipExtractJobParams {
                        job_id: job_id_thread,
                        archive_norm,
                        target_dir,
                        dest_folder_path,
                        strip_single_root: plan.strip_single_root,
                        skip_macosx: plan.skip_macosx,
                        ctrl,
                        folder_sizes: folder_sizes_arc,
                        visibility_threshold: vis_threshold,
                    },
                    emit,
                );
            })
            .map_err(|e| format!("Не удалось запустить распаковку ZIP: {e}"))?;

        Ok(job_id)
    }
}

fn run_zip_compress_job<F>(params: ZipCompressJobParams, emit: F)
where
    F: Fn(TransferProgressEvent) + Send + Sync + 'static,
{
    let ZipCompressJobParams {
        job_id,
        sources,
        target_dir,
        archive_name,
        final_archive_path,
        ctrl,
        folder_sizes,
        visibility_threshold,
    } = params;
    let pid = std::process::id();
    let temp_name = format!(".__prismbar_zip_{pid}_{job_id}.tmp");
    let temp_path = join_windows_child(&target_dir, &temp_name);
    let skip_list = vec![temp_path.to_lowercase(), final_archive_path.to_lowercase()];

    let started_at = Instant::now();
    let mut active_duration = Duration::ZERO;
    let mut last_tick = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut became_visible = false;
    let source_dir = compute_parent_path(&sources[0]).unwrap_or_else(|| target_dir.clone());
    let affected_dirs = vec![target_dir.clone()];

    let (plan, total_bytes) = match collect_zip_compress_plan(&sources, &skip_list) {
        Ok(res) => res,
        Err(msg) => {
            emit(TransferProgressEvent {
                job_id,
                operation: "zip".to_string(),
                status: "error".to_string(),
                visible: true,
                current_item: archive_name,
                source_dir,
                target_dir,
                total_items: sources.len(),
                completed_items: 0,
                total_bytes: 0,
                transferred_bytes: 0,
                speed_bytes_per_sec: 0,
                eta_seconds: None,
                conflict: None,
                completed_paths: Vec::new(),
                affected_dirs,
                error: Some(msg),
            });
            return;
        }
    };

    let total_items = plan.len().max(1);
    let mut completed_items = 0usize;
    let mut transferred_bytes = 0u64;
    let mut current_item: String;

    let mut emit_state = |status: &str,
                          force: bool,
                          cur_item: &str,
                          comp_items: usize,
                          xfer_bytes: u64,
                          active_dur: Duration,
                          comp_paths: Vec<String>,
                          err: Option<String>| {
        if started_at.elapsed() >= visibility_threshold || status == "paused" {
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
        let (speed, eta) = compute_transfer_speed_eta(xfer_bytes, total_bytes, active_dur);
        emit(TransferProgressEvent {
            job_id: job_id.clone(),
            operation: "zip".to_string(),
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
            conflict: None,
            completed_paths: comp_paths,
            affected_dirs: affected_dirs.clone(),
            error: err,
        });
    };

    let tmp_file = match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)
    {
        Ok(f) => f,
        Err(e) => {
            emit_state(
                "error",
                true,
                &archive_name,
                0,
                0,
                active_duration,
                Vec::new(),
                Some(format!("Не удалось создать временный архив: {e}")),
            );
            return;
        }
    };

    let mut writer = zip::ZipWriter::new(tmp_file);
    let file_opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let dir_opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored);

    let mut buf = vec![0u8; TRANSFER_CHUNK_BYTES];
    let mut was_canceled = false;
    let mut zip_err: Option<String> = None;

    for item in &plan {
        let now = Instant::now();
        active_duration += now.saturating_duration_since(last_tick);
        last_tick = now;
        current_item = item.zip_name.clone();

        let mut pause_cb = |paused_now: bool| {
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
                    Vec::new(),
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
                    Vec::new(),
                    None,
                );
            }
        };
        if ctrl.wait_if_paused(&mut pause_cb) {
            was_canceled = true;
            break;
        }

        if item.is_dir {
            if let Err(e) = writer.add_directory(&item.zip_name, dir_opts) {
                zip_err = Some(format_zip_error(e));
                break;
            }
            completed_items += 1;
            continue;
        }

        let Some(ref src_path) = item.src_path else {
            completed_items += 1;
            continue;
        };
        let mut reader = match open_file_non_locking(src_path) {
            Ok(f) => f,
            Err(e) => {
                zip_err = Some(format!(
                    "Не удалось открыть «{}» для сжатия: {e}",
                    src_path.display()
                ));
                break;
            }
        };
        let opts = if item.size_bytes >= 4 * 1024 * 1024 * 1024 {
            file_opts.large_file(true)
        } else {
            file_opts
        };
        if let Err(e) = writer.start_file(&item.zip_name, opts) {
            zip_err = Some(format_zip_error(e));
            break;
        }

        loop {
            let mut pause_chunk_cb = |paused_now: bool| {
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
                        Vec::new(),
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
                        Vec::new(),
                        None,
                    );
                }
            };
            if ctrl.wait_if_paused(&mut pause_chunk_cb) {
                was_canceled = true;
                break;
            }

            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = writer.write_all(&buf[..n]) {
                        zip_err = Some(format!("Ошибка записи в ZIP-архив: {e}"));
                        break;
                    }
                    transferred_bytes = transferred_bytes.saturating_add(n as u64);
                    let t = Instant::now();
                    active_duration += t.saturating_duration_since(last_tick);
                    last_tick = t;
                    emit_state(
                        "running",
                        false,
                        &current_item,
                        completed_items,
                        transferred_bytes,
                        active_duration,
                        Vec::new(),
                        None,
                    );
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    zip_err = Some(format!(
                        "Ошибка чтения «{}»: {e}",
                        src_path.display()
                    ));
                    break;
                }
            }
        }
        if was_canceled || zip_err.is_some() {
            break;
        }
        completed_items += 1;
        emit_state(
            "running",
            false,
            &current_item,
            completed_items,
            transferred_bytes,
            active_duration,
            Vec::new(),
            None,
        );
    }

    if was_canceled || zip_err.is_some() {
        drop(writer);
        let _ = fs::remove_file(&temp_path);
        if was_canceled {
            emit_state(
                "canceled",
                true,
                &archive_name,
                completed_items,
                transferred_bytes,
                active_duration,
                Vec::new(),
                None,
            );
        } else {
            emit_state(
                "error",
                true,
                &archive_name,
                completed_items,
                transferred_bytes,
                active_duration,
                Vec::new(),
                zip_err,
            );
        }
        return;
    }

    match writer.finish() {
        Ok(mut f) => {
            let _ = f.flush();
            drop(f);
        }
        Err(e) => {
            let _ = fs::remove_file(&temp_path);
            emit_state(
                "error",
                true,
                &archive_name,
                completed_items,
                transferred_bytes,
                active_duration,
                Vec::new(),
                Some(format_zip_error(e)),
            );
            return;
        }
    }

    if let Err(e) = fs::rename(&temp_path, &final_archive_path) {
        let _ = fs::remove_file(&temp_path);
        emit_state(
            "error",
            true,
            &archive_name,
            completed_items,
            transferred_bytes,
            active_duration,
            Vec::new(),
            Some(format!("Не удалось сохранить ZIP-архив «{archive_name}»: {e}")),
        );
        return;
    }

    folder_sizes.invalidate_path_and_ancestors(&final_archive_path);
    emit_state(
        "completed",
        true,
        &archive_name,
        total_items,
        total_bytes.max(transferred_bytes),
        active_duration,
        vec![final_archive_path],
        None,
    );
}

fn run_tar_extract_job<F>(params: TarExtractJobParams, emit: F)
where
    F: Fn(TransferProgressEvent) + Send + Sync + 'static,
{
    let TarExtractJobParams {
        job_id,
        archive_norm,
        target_dir,
        archive_stem,
        total_items,
        ctrl,
        folder_sizes,
        visibility_threshold,
    } = params;
    let started_at = Instant::now();
    let source_dir = compute_parent_path(&archive_norm).unwrap_or_else(|| target_dir.clone());
    let affected_dirs = vec![target_dir.clone()];
    let target_dir_path = Path::new(&target_dir);
    let pid = std::process::id();
    let staging_name = format!(".__prismbar_extract_{pid}_{job_id}");
    let staging_path = target_dir_path.join(&staging_name);

    let emit_terminal = |status: &str, completed_paths: Vec<String>, error: Option<String>| {
        let became_visible = started_at.elapsed() >= visibility_threshold || error.is_some();
        emit(TransferProgressEvent {
            job_id: job_id.clone(),
            operation: "unzip".to_string(),
            status: status.to_string(),
            visible: became_visible,
            current_item: archive_stem.clone(),
            source_dir: source_dir.clone(),
            target_dir: target_dir.clone(),
            total_items: total_items.max(1),
            completed_items: if status == "completed" {
                total_items.max(1)
            } else {
                0
            },
            total_bytes: 0,
            transferred_bytes: 0,
            speed_bytes_per_sec: 0,
            eta_seconds: None,
            conflict: None,
            completed_paths,
            affected_dirs: affected_dirs.clone(),
            error,
        });
    };

    if ctrl.is_canceled() {
        emit_terminal("canceled", Vec::new(), None);
        return;
    }

    if let Err(e) = fs::create_dir_all(&staging_path) {
        emit_terminal(
            "error",
            Vec::new(),
            Some(format!("Не удалось создать папку распаковки: {e}")),
        );
        return;
    }

    let tar_exe = resolve_windows_tar_exe();
    let res: Result<String, String> = (|| {
        let out = std::process::Command::new(&tar_exe)
            .arg("-xf")
            .arg(&archive_norm)
            .arg("-C")
            .arg(&staging_path)
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("Не удалось запустить распаковку архива: {e}"))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let low = stderr.to_ascii_lowercase();
            if low.contains("passphrase") || low.contains("password") || low.contains("encrypted") {
                return Err("Архив защищён паролем — распаковка не поддерживается".to_string());
            }
            return Err("Не удалось распаковать архив: файл повреждён или формат не поддерживается".to_string());
        }
        let canonical_staging = fs::canonicalize(&staging_path)
            .map_err(|e| format!("Папка распаковки недоступна: {e}"))?;
        verify_extracted_tree_confined(&staging_path, &canonical_staging)?;

        let mut top_entries: Vec<(String, PathBuf, bool)> = Vec::new();
        for entry in fs::read_dir(&staging_path)
            .map_err(|e| format!("Не удалось прочитать распакованную папку: {e}"))?
        {
            let entry = entry.map_err(|e| format!("Ошибка чтения распакованной папки: {e}"))?;
            let name = entry.file_name().to_string_lossy().to_string();
            let path = entry.path();
            let is_dir = fs::symlink_metadata(&path)
                .map(|m| m.is_dir())
                .unwrap_or(false);
            top_entries.push((name, path, is_dir));
        }

        let non_macosx: Vec<&(String, PathBuf, bool)> = top_entries
            .iter()
            .filter(|(name, _, _)| !is_macosx_meta_component(name))
            .collect();

        if non_macosx.len() == 1 && non_macosx[0].2 {
            // Smart single-root unwrap: move the single top-level folder directly to parent
            let (root_name, root_path, _) = non_macosx[0];
            let safe_name =
                validate_windows_filename(root_name).unwrap_or_else(|_| archive_stem.clone());
            let final_name = generate_unique_child_name(target_dir_path, &safe_name, true)?;
            let final_path = target_dir_path.join(&final_name);
            fs::rename(root_path, &final_path)
                .map_err(|e| format!("Не удалось переместить распакованную папку: {e}"))?;
            let _ = fs::remove_dir_all(&staging_path);
            Ok(join_windows_child(&target_dir, &final_name))
        } else {
            let final_name = generate_unique_child_name(target_dir_path, &archive_stem, true)?;
            let final_path = target_dir_path.join(&final_name);
            fs::rename(&staging_path, &final_path)
                .map_err(|e| format!("Не удалось переименовать распакованную папку: {e}"))?;
            Ok(join_windows_child(&target_dir, &final_name))
        }
    })();

    folder_sizes.invalidate_path_and_ancestors(&target_dir);
    match res {
        Ok(final_folder) => {
            if ctrl.is_canceled() {
                emit_terminal("canceled", vec![final_folder], None);
            } else {
                emit_terminal("completed", vec![final_folder], None);
            }
        }
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_path);
            emit_terminal("error", Vec::new(), Some(err));
        }
    }
}

fn run_zip_extract_job<F>(params: ZipExtractJobParams, emit: F)
where
    F: Fn(TransferProgressEvent) + Send + Sync + 'static,
{
    let ZipExtractJobParams {
        job_id,
        archive_norm,
        target_dir,
        dest_folder_path,
        strip_single_root,
        skip_macosx,
        ctrl,
        folder_sizes,
        visibility_threshold,
    } = params;
    let started_at = Instant::now();
    let mut active_duration = Duration::ZERO;
    let mut last_tick = Instant::now();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut became_visible = false;
    let source_dir = compute_parent_path(&archive_norm).unwrap_or_else(|| target_dir.clone());
    let affected_dirs = vec![target_dir.clone()];

    let dest_dir_path = Path::new(&dest_folder_path);
    if let Err(e) = fs::create_dir_all(dest_dir_path) {
        emit(TransferProgressEvent {
            job_id,
            operation: "unzip".to_string(),
            status: "error".to_string(),
            visible: true,
            current_item: String::new(),
            source_dir,
            target_dir,
            total_items: 0,
            completed_items: 0,
            total_bytes: 0,
            transferred_bytes: 0,
            speed_bytes_per_sec: 0,
            eta_seconds: None,
            conflict: None,
            completed_paths: Vec::new(),
            affected_dirs,
            error: Some(format!("Не удалось создать папку распаковки: {e}")),
        });
        return;
    }

    let canonical_root = match fs::canonicalize(dest_dir_path) {
        Ok(c) => c,
        Err(e) => {
            let _ = fs::remove_dir(&dest_dir_path);
            emit(TransferProgressEvent {
                job_id,
                operation: "unzip".to_string(),
                status: "error".to_string(),
                visible: true,
                current_item: String::new(),
                source_dir,
                target_dir,
                total_items: 0,
                completed_items: 0,
                total_bytes: 0,
                transferred_bytes: 0,
                speed_bytes_per_sec: 0,
                eta_seconds: None,
                conflict: None,
                completed_paths: Vec::new(),
                affected_dirs,
                error: Some(format!("Папка назначения недоступна: {e}")),
            });
            return;
        }
    };

    let file = match open_file_non_locking(Path::new(&archive_norm)) {
        Ok(f) => f,
        Err(e) => {
            let _ = fs::remove_dir(&dest_dir_path);
            emit(TransferProgressEvent {
                job_id,
                operation: "unzip".to_string(),
                status: "error".to_string(),
                visible: true,
                current_item: String::new(),
                source_dir,
                target_dir,
                total_items: 0,
                completed_items: 0,
                total_bytes: 0,
                transferred_bytes: 0,
                speed_bytes_per_sec: 0,
                eta_seconds: None,
                conflict: None,
                completed_paths: Vec::new(),
                affected_dirs,
                error: Some(format!("Не удалось открыть архив: {e}")),
            });
            return;
        }
    };

    let mut archive = match zip::ZipArchive::new(file) {
        Ok(a) => a,
        Err(e) => {
            let _ = fs::remove_dir(&dest_dir_path);
            emit(TransferProgressEvent {
                job_id,
                operation: "unzip".to_string(),
                status: "error".to_string(),
                visible: true,
                current_item: String::new(),
                source_dir,
                target_dir,
                total_items: 0,
                completed_items: 0,
                total_bytes: 0,
                transferred_bytes: 0,
                speed_bytes_per_sec: 0,
                eta_seconds: None,
                conflict: None,
                completed_paths: Vec::new(),
                affected_dirs,
                error: Some(format_zip_error(e)),
            });
            return;
        }
    };

    let total_items = archive.len();
    let mut total_bytes = 0u64;
    for i in 0..total_items {
        if let Ok(entry) = archive.by_index_raw(i) {
            if !entry.is_dir() {
                total_bytes = total_bytes.saturating_add(entry.size());
            }
        }
    }

    let mut completed_items = 0usize;
    let mut transferred_bytes = 0u64;
    let mut current_item = String::new();
    let completed_folder_paths: Vec<String> = vec![dest_folder_path.clone()];
    let mut apply_all_decision: Option<ConflictDecision> = None;

    let mut emit_state = |status: &str,
                          force: bool,
                          cur_item: &str,
                          comp_items: usize,
                          xfer_bytes: u64,
                          active_dur: Duration,
                          conflict: Option<TransferConflictInfo>,
                          comp_paths: &[String],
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
        let (speed, eta) = compute_transfer_speed_eta(xfer_bytes, total_bytes, active_dur);
        emit(TransferProgressEvent {
            job_id: job_id.clone(),
            operation: "unzip".to_string(),
            status: status.to_string(),
            visible: became_visible,
            current_item: cur_item.to_string(),
            source_dir: source_dir.clone(),
            target_dir: target_dir.clone(),
            total_items: total_items.max(1),
            completed_items: comp_items,
            total_bytes,
            transferred_bytes: xfer_bytes,
            speed_bytes_per_sec: speed,
            eta_seconds: eta,
            conflict,
            completed_paths: comp_paths.to_vec(),
            affected_dirs: affected_dirs.clone(),
            error: err,
        });
    };

    let pid = std::process::id();
    let mut buf = vec![0u8; TRANSFER_CHUNK_BYTES];
    let mut was_canceled = false;
    let mut extract_err: Option<String> = None;
    let mut wrote_any_entry = false;

    for idx in 0..total_items {
        let now = Instant::now();
        active_duration += now.saturating_duration_since(last_tick);
        last_tick = now;

        let mut pause_cb = |paused_now: bool| {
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
                    &completed_folder_paths,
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
                    &completed_folder_paths,
                    None,
                );
            }
        };
        if ctrl.wait_if_paused(&mut pause_cb) {
            was_canceled = true;
            break;
        }

        let mut entry = match archive.by_index(idx) {
            Ok(e) => e,
            Err(e) => {
                extract_err = Some(format_zip_error(e));
                break;
            }
        };

        if entry.enclosed_name().is_none() {
            extract_err = Some("Архив содержит небезопасный путь (Zip-Slip)".to_string());
            break;
        }
        let raw_entry_name = match entry.name() {
            Ok(n) => n,
            Err(e) => {
                extract_err = Some(format_zip_error(e));
                break;
            }
        };
        let sanitized_rel = match sanitize_zip_entry_relative_path(raw_entry_name.as_ref()) {
            Ok(Some(p)) => p,
            Ok(None) if entry.is_dir() => {
                completed_items += 1;
                continue;
            }
            Ok(None) => {
                extract_err = Some("Архив содержит некорректный путь".to_string());
                break;
            }
            Err(msg) => {
                extract_err = Some(msg);
                break;
            }
        };

        let first_seg = sanitized_rel
            .components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().to_string())
            .unwrap_or_default();

        if skip_macosx && is_macosx_meta_component(&first_seg) {
            completed_items += 1;
            continue;
        }

        let rel_path = if let Some(ref root_prefix) = strip_single_root {
            if first_seg.eq_ignore_ascii_case(root_prefix)
                || first_seg.to_lowercase() == root_prefix.to_lowercase()
            {
                let stripped: PathBuf = sanitized_rel.components().skip(1).collect();
                if stripped.as_os_str().is_empty() {
                    completed_items += 1;
                    continue;
                }
                stripped
            } else {
                sanitized_rel
            }
        } else {
            sanitized_rel
        };

        let entry_display_name = rel_path.to_string_lossy().to_string();
        current_item = entry_display_name.clone();

        let mut out_path = dest_dir_path.join(&rel_path);
        if entry.is_dir() {
            if let Err(e) = fs::create_dir_all(&out_path) {
                extract_err = Some(format!(
                    "Не удалось создать папку «{}»: {e}",
                    out_path.display()
                ));
                break;
            }
            if !canonical_path_is_inside_dir(&out_path, &canonical_root) {
                extract_err = Some("Архив содержит небезопасный путь (Zip-Slip)".to_string());
                break;
            }
            wrote_any_entry = true;
            completed_items += 1;
            continue;
        }

        let parent_dir = out_path.parent().unwrap_or(dest_dir_path).to_path_buf();
        if let Err(e) = fs::create_dir_all(&parent_dir) {
            extract_err = Some(format!(
                "Не удалось создать папку «{}»: {e}",
                parent_dir.display()
            ));
            break;
        }
        if !canonical_path_is_inside_dir(&parent_dir, &canonical_root) {
            extract_err = Some("Архив содержит небезопасный путь (Zip-Slip)".to_string());
            break;
        }

        let file_name = out_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        let entry_size = entry.size();
        let entry_mtime_ms = zip_datetime_to_unix_ms(entry.last_modified());

        // Safe interactive conflict resolution (handles intra-archive duplicate filenames safely)
        let mut replace_existing = false;
        if out_path.exists() || fs::symlink_metadata(&out_path).is_ok() {
            let decision = if let Some(d) = apply_all_decision {
                d
            } else {
                let target_meta = fs::metadata(&out_path)
                    .or_else(|_| fs::symlink_metadata(&out_path))
                    .ok();
                let conflict_info = TransferConflictInfo {
                    source_path: format!("{archive_norm}\\{entry_display_name}"),
                    target_path: out_path.to_string_lossy().to_string(),
                    item_name: file_name.clone(),
                    is_dir: false,
                    source_size: entry_size,
                    target_size: target_meta
                        .as_ref()
                        .map(|m| if m.is_dir() { 0 } else { m.len() })
                        .unwrap_or(0),
                    source_modified_ms: entry_mtime_ms,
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
                    &completed_folder_paths,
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
                    transferred_bytes = transferred_bytes.saturating_add(entry_size);
                    completed_items += 1;
                    emit_state(
                        "running",
                        false,
                        &current_item,
                        completed_items,
                        transferred_bytes,
                        active_duration,
                        None,
                        &completed_folder_paths,
                        None,
                    );
                    continue;
                }
                ConflictDecision::KeepBoth => {
                    match generate_unique_child_name(&parent_dir, &file_name, false) {
                        Ok(uniq) => out_path = parent_dir.join(uniq),
                        Err(e) => {
                            extract_err = Some(e);
                            break;
                        }
                    }
                }
                ConflictDecision::Replace => {
                    replace_existing = true;
                }
            }
        }

        // Write entry to sibling temp file first so cancel/corrupt never leaves partial files
        let temp_entry_path = parent_dir.join(format!(".__prismbar_unzip_{pid}_{job_id}_{idx}.tmp"));
        let mut out_file = match fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temp_entry_path)
        {
            Ok(f) => f,
            Err(e) => {
                extract_err = Some(format!(
                    "Не удалось создать файл «{}»: {e}",
                    out_path.display()
                ));
                break;
            }
        };

        let mut entry_failed = false;
        loop {
            let mut pause_chunk_cb = |paused_now: bool| {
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
                        &completed_folder_paths,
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
                        &completed_folder_paths,
                        None,
                    );
                }
            };
            if ctrl.wait_if_paused(&mut pause_chunk_cb) {
                was_canceled = true;
                entry_failed = true;
                break;
            }
            match entry.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = out_file.write_all(&buf[..n]) {
                        extract_err = Some(format!(
                            "Ошибка записи «{}»: {e}",
                            out_path.display()
                        ));
                        entry_failed = true;
                        break;
                    }
                    transferred_bytes = transferred_bytes.saturating_add(n as u64);
                    let t = Instant::now();
                    active_duration += t.saturating_duration_since(last_tick);
                    last_tick = t;
                    emit_state(
                        "running",
                        false,
                        &current_item,
                        completed_items,
                        transferred_bytes,
                        active_duration,
                        None,
                        &completed_folder_paths,
                        None,
                    );
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    extract_err = Some(format!(
                        "Ошибка распаковки «{entry_display_name}»: {e}"
                    ));
                    entry_failed = true;
                    break;
                }
            }
        }
        let _ = out_file.flush();
        drop(out_file);

        if entry_failed {
            let _ = fs::remove_file(&temp_entry_path);
            break;
        }

        if replace_existing {
            if let Err(e) = remove_path_permanently(&out_path) {
                let _ = fs::remove_file(&temp_entry_path);
                extract_err = Some(e);
                break;
            }
        }

        if let Err(e) = fs::rename(&temp_entry_path, &out_path) {
            let _ = fs::remove_file(&temp_entry_path);
            extract_err = Some(format!(
                "Не удалось сохранить файл «{}»: {e}",
                out_path.display()
            ));
            break;
        }

        {
            let mut cache = lock_unpoisoned(thumbnail_cache());
            cache.invalidate_path(&out_path.to_string_lossy());
        }

        wrote_any_entry = true;
        completed_items += 1;
        emit_state(
            "running",
            false,
            &current_item,
            completed_items,
            transferred_bytes,
            active_duration,
            None,
            &completed_folder_paths,
            None,
        );
    }

    folder_sizes.invalidate_path_and_ancestors(&target_dir);
    let final_now = Instant::now();
    active_duration += final_now.saturating_duration_since(last_tick);

    if was_canceled {
        if !wrote_any_entry {
            let _ = fs::remove_dir(&dest_dir_path);
        }
        emit_state(
            "canceled",
            true,
            &current_item,
            completed_items,
            transferred_bytes,
            active_duration,
            None,
            if wrote_any_entry { &completed_folder_paths } else { &[] },
            None,
        );
    } else if let Some(err) = extract_err {
        if !wrote_any_entry {
            let _ = fs::remove_dir(&dest_dir_path);
        }
        emit_state(
            "error",
            true,
            &current_item,
            completed_items,
            transferred_bytes,
            active_duration,
            None,
            if wrote_any_entry { &completed_folder_paths } else { &[] },
            Some(err),
        );
    } else {
        emit_state(
            "completed",
            true,
            &current_item,
            total_items.max(1),
            total_bytes.max(transferred_bytes),
            active_duration,
            None,
            &completed_folder_paths,
            None,
        );
    }
}

/// Launches an executable or script elevated via Windows UAC (`ShellExecuteW` `"runas"`).
pub fn fs_run_as_admin(path: &str) -> Result<(), String> {
    if normalize_virtual_location(path).is_some() {
        return Err("Запуск от имени администратора недоступен для виртуального раздела".to_string());
    }
    let norm = normalize_windows_path(path)?;
    if !Path::new(&norm).exists() {
        return Err(format!("Элемент не найден: {norm}"));
    }
    if !is_executable_or_script_path(&norm) {
        return Err(
            "Запуск от имени администратора доступен только для исполняемых файлов и скриптов"
                .to_string(),
        );
    }
    let _com = ExplorerComGuard::init_sta();
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    let verb = wide("runas");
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
        let last_err = unsafe { GetLastError() };
        if last_err == ERROR_CANCELLED {
            return Err("Запуск от имени администратора отменён".to_string());
        }
        return Err(format_shell_execute_error(code, &norm));
    }
    Ok(())
}

fn probe_detected_editors() -> &'static [DetectedEditorEntry] {
    DETECTED_EDITORS_CACHE
        .get_or_init(|| {
            let local_app_data = std::env::var("LOCALAPPDATA").unwrap_or_default();
            let program_files =
                std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
            let program_files_x86 = std::env::var("ProgramFiles(x86)")
                .unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());
            let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());

            let specs: Vec<(&'static str, &'static str, Vec<String>, bool, bool)> = vec![
                (
                    "editor:vscode",
                    "Открыть в VS Code",
                    vec![
                        format!(r"{local_app_data}\Programs\Microsoft VS Code\Code.exe"),
                        format!(r"{program_files}\Microsoft VS Code\Code.exe"),
                    ],
                    true,
                    true,
                ),
                (
                    "editor:cursor",
                    "Открыть в Cursor",
                    vec![
                        format!(r"{local_app_data}\Programs\cursor\Cursor.exe"),
                        format!(r"{local_app_data}\Programs\Cursor\Cursor.exe"),
                        format!(r"{program_files}\Cursor\Cursor.exe"),
                    ],
                    true,
                    true,
                ),
                (
                    "editor:notepadpp",
                    "Открыть в Notepad++",
                    vec![
                        format!(r"{program_files}\Notepad++\notepad++.exe"),
                        format!(r"{program_files_x86}\Notepad++\notepad++.exe"),
                    ],
                    false,
                    true,
                ),
                (
                    "editor:notepad",
                    "Открыть в Блокноте",
                    vec![format!(r"{windir}\System32\notepad.exe")],
                    false,
                    true,
                ),
            ];

            let mut out = Vec::new();
            for (id, label, candidates, supports_folder, supports_file) in specs {
                if let Some(found) = candidates
                    .into_iter()
                    .find(|p| !p.starts_with('\\') && Path::new(p).is_file())
                {
                    out.push(DetectedEditorEntry {
                        id,
                        label,
                        exe_path: found,
                        supports_folder,
                        supports_file,
                    });
                }
            }
            out
        })
        .as_slice()
}

fn build_detected_editor_verbs(is_dir: bool, ext: &str) -> Vec<ContextShellVerb> {
    let editors = probe_detected_editors();
    let mut out = Vec::new();
    for ed in editors {
        if is_dir {
            if !ed.supports_folder {
                continue;
            }
        } else {
            if !ed.supports_file || !is_code_or_text_extension(ext) {
                continue;
            }
        }
        out.push(ContextShellVerb {
            id: ed.id.to_string(),
            label: ed.label.to_string(),
            verb: Some(ed.id.to_string()),
            command: Some(ed.exe_path.clone()),
            source: "editor".to_string(),
            icon_data: None,
        });
    }
    out
}

fn read_reg_string_value(root: HKEY, subkey: &str, value_name: Option<&str>) -> Option<String> {
    let sub_w = wide(subkey);
    let mut hkey = HKEY::default();
    let open_ok = unsafe {
        RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_ok()
    };
    if !open_ok {
        return None;
    }
    let _guard = RegKeyGuard(hkey);
    read_reg_string_from_open_key(hkey, value_name)
}

fn read_reg_string_from_open_key(hkey: HKEY, value_name: Option<&str>) -> Option<String> {
    let val_w = value_name.map(wide);
    let val_ptr = val_w
        .as_ref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or_else(PCWSTR::null);
    let mut bytes_len = 0u32;
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let probe = unsafe {
        RegGetValueW(
            hkey,
            PCWSTR::null(),
            val_ptr,
            flags,
            None,
            None,
            Some(&mut bytes_len),
        )
    };
    if probe.is_err() || bytes_len == 0 || bytes_len > 8192 {
        return None;
    }
    let mut buf = vec![0u16; (bytes_len as usize).div_ceil(2) + 1];
    let read_res = unsafe {
        RegGetValueW(
            hkey,
            PCWSTR::null(),
            val_ptr,
            flags,
            None,
            Some(buf.as_mut_ptr() as *mut std::ffi::c_void),
            Some(&mut bytes_len),
        )
    };
    if read_res.is_err() {
        return None;
    }
    let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..nul]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn reg_value_exists(hkey: HKEY, value_name: &str) -> bool {
    let val_w = wide(value_name);
    let mut bytes_len = 0u32;
    unsafe {
        RegGetValueW(
            hkey,
            PCWSTR::null(),
            PCWSTR(val_w.as_ptr()),
            RRF_RT_ANY,
            None,
            None,
            Some(&mut bytes_len),
        )
        .is_ok()
    }
}

fn collect_registry_shell_verbs_at(
    root: HKEY,
    shell_subkey: &str,
    out: &mut Vec<ContextShellVerb>,
    seen_labels: &mut HashSet<String>,
) {
    let sub_w = wide(shell_subkey);
    let mut shell_key = HKEY::default();
    if unsafe { RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut shell_key).is_err() }
    {
        return;
    }
    let _shell_guard = RegKeyGuard(shell_key);

    let mut index = 0u32;
    let mut name_buf = [0u16; 256];
    loop {
        if out.len() >= CONTEXT_SHELL_VERB_MAX * 2 || index >= 64 {
            break;
        }
        let mut name_len = name_buf.len() as u32;
        let res = unsafe {
            RegEnumKeyExW(
                shell_key,
                index,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            )
        };
        index += 1;
        if res.is_err() {
            break;
        }
        let verb_key_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if verb_key_name.trim().is_empty() {
            continue;
        }

        let verb_w = wide(&verb_key_name);
        let mut vkey = HKEY::default();
        if unsafe { RegOpenKeyExW(shell_key, PCWSTR(verb_w.as_ptr()), 0, KEY_READ, &mut vkey).is_err() }
        {
            continue;
        }
        let _vguard = RegKeyGuard(vkey);

        if reg_value_exists(vkey, "LegacyDisable")
            || reg_value_exists(vkey, "ProgrammaticAccessOnly")
            || reg_value_exists(vkey, "Extended")
        {
            continue;
        }

        let cmd_sub_w = wide("command");
        let mut ckey = HKEY::default();
        if unsafe { RegOpenKeyExW(vkey, PCWSTR(cmd_sub_w.as_ptr()), 0, KEY_READ, &mut ckey).is_err() }
        {
            continue;
        }
        let _cguard = RegKeyGuard(ckey);
        let Some(command) = read_reg_string_from_open_key(ckey, None) else {
            continue;
        };

        let raw_label = read_reg_string_from_open_key(vkey, Some("MUIVerb"))
            .or_else(|| read_reg_string_from_open_key(vkey, None))
            .unwrap_or_else(|| verb_key_name.clone());
        let label = parse_mui_verb_label(&raw_label);
        if !filter_shell_verb_candidate(&label, Some(&verb_key_name)) {
            continue;
        }
        let dedup_key = label.to_lowercase();
        if !seen_labels.insert(dedup_key) {
            continue;
        }

        out.push(ContextShellVerb {
            id: format!("reg:{}:{}", shell_subkey.to_lowercase(), verb_key_name.to_lowercase()),
            label,
            verb: Some(verb_key_name),
            command: Some(command),
            source: "registry".to_string(),
            icon_data: None,
        });
    }
}

fn collect_registry_verbs_for_background() -> Vec<ContextShellVerb> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    collect_registry_shell_verbs_at(
        HKEY_CLASSES_ROOT,
        r"Directory\Background\shell",
        &mut out,
        &mut seen,
    );
    collect_registry_shell_verbs_at(
        HKEY_CURRENT_USER,
        r"Software\Classes\Directory\Background\shell",
        &mut out,
        &mut seen,
    );
    out
}

fn collect_registry_verbs_for_target(is_dir: bool, ext: &str) -> Vec<ContextShellVerb> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if is_dir {
        collect_registry_shell_verbs_at(HKEY_CLASSES_ROOT, r"Directory\shell", &mut out, &mut seen);
        collect_registry_shell_verbs_at(
            HKEY_CURRENT_USER,
            r"Software\Classes\Directory\shell",
            &mut out,
            &mut seen,
        );
        return out;
    }

    if !ext.is_empty() {
        let dot_ext = format!(".{ext}");
        // Resolve UserChoice ProgID first (Win11 default handler), then HKCR\.ext default ProgID
        let user_choice_key = format!(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{dot_ext}\UserChoice"
        );
        let prog_id = read_reg_string_value(HKEY_CURRENT_USER, &user_choice_key, Some("ProgId"))
            .or_else(|| read_reg_string_value(HKEY_CLASSES_ROOT, &dot_ext, None));
        if let Some(pid) = prog_id {
            collect_registry_shell_verbs_at(
                HKEY_CLASSES_ROOT,
                &format!(r"{pid}\shell"),
                &mut out,
                &mut seen,
            );
        }
        collect_registry_shell_verbs_at(
            HKEY_CLASSES_ROOT,
            &format!(r"SystemFileAssociations\{dot_ext}\shell"),
            &mut out,
            &mut seen,
        );
    }

    collect_registry_shell_verbs_at(HKEY_CLASSES_ROOT, r"*\shell", &mut out, &mut seen);
    out
}

fn enumerate_open_with_apps_for_ext(ext: &str) -> Vec<OpenWithApp> {
    if ext.is_empty() {
        return Vec::new();
    }
    let dot_ext = format!(".{ext}");
    let ext_w = wide(&dot_ext);

    let mut apps = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut seen_names = HashSet::new();

    for filter in [ASSOC_FILTER_RECOMMENDED, ASSOC_FILTER_NONE] {
        if apps.len() >= CONTEXT_OPEN_WITH_MAX {
            break;
        }
        let Ok(enumerator) = (unsafe { SHAssocEnumHandlers(PCWSTR(ext_w.as_ptr()), filter) })
        else {
            continue;
        };

        loop {
            if apps.len() >= CONTEXT_OPEN_WITH_MAX {
                break;
            }
            let mut batch: [Option<IAssocHandler>; 8] = Default::default();
            let mut fetched = 0u32;
            let res = unsafe { enumerator.Next(&mut batch, Some(&mut fetched)) };
            if fetched == 0 {
                break;
            }
            for handler in batch.into_iter().take(fetched as usize).flatten() {
                if apps.len() >= CONTEXT_OPEN_WITH_MAX {
                    break;
                }
                let raw_id = unsafe { handler.GetName().ok() }
                    .and_then(pwstr_to_string_and_free)
                    .unwrap_or_default();
                let ui_name = unsafe { handler.GetUIName().ok() }
                    .and_then(pwstr_to_string_and_free)
                    .unwrap_or_default();
                if raw_id.is_empty() || ui_name.is_empty() {
                    continue;
                }
                let id_key = raw_id.to_lowercase();
                let name_key = ui_name.to_lowercase();
                if !seen_ids.insert(id_key) || !seen_names.insert(name_key) {
                    continue;
                }
                let recommended = unsafe { handler.IsRecommended() } == S_OK;
                let exe_path = if Path::new(&raw_id).is_file() {
                    Some(raw_id.clone())
                } else {
                    let mut icon_loc = PWSTR::null();
                    let mut icon_idx = 0i32;
                    if unsafe { handler.GetIconLocation(&mut icon_loc, &mut icon_idx).is_ok() } {
                        pwstr_to_string_and_free(icon_loc)
                            .filter(|p| p.to_ascii_lowercase().ends_with(".exe") && Path::new(p).is_file())
                    } else {
                        None
                    }
                };
                let icon_data = exe_path
                    .as_deref()
                    .and_then(|p| extract_shell_thumbnail(p, 20, false));
                apps.push(OpenWithApp {
                    id: raw_id,
                    name: ui_name,
                    exe_path,
                    icon_data,
                    recommended,
                });
            }
            if res.is_err() || (fetched as usize) < 8 {
                break;
            }
        }
    }

    apps.sort_by(|a, b| {
        b.recommended
            .cmp(&a.recommended)
            .then_with(|| natural_cmp(&a.name, &b.name))
    });
    apps.truncate(CONTEXT_OPEN_WITH_MAX);
    apps
}

struct HMenuGuard(HMENU);

impl Drop for HMenuGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                let _ = DestroyMenu(self.0);
            }
        }
    }
}

struct HwndGuard(HWND);

impl Drop for HwndGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}

fn bind_shell_context_menu_for_paths(
    normalized_paths: &[String],
    dir_path: Option<&str>,
    owner_hwnd: HWND,
) -> Result<IContextMenu, String> {
    if !normalized_paths.is_empty() {
        let mut pidls = PidlListGuard(Vec::with_capacity(normalized_paths.len()));
        for path in normalized_paths {
            let w = wide(path);
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            unsafe {
                SHParseDisplayName(PCWSTR(w.as_ptr()), None::<&IBindCtx>, &mut pidl, 0, None)
                    .map_err(|e| format!("Не удалось открыть объект оболочки ({path}): {e}"))?;
            }
            if pidl.is_null() {
                return Err(format!("Не удалось разрешить PIDL для «{path}»"));
            }
            pidls.0.push(pidl);
        }
        let const_ptrs: Vec<*const ITEMIDLIST> =
            pidls.0.iter().map(|&p| p as *const ITEMIDLIST).collect();
        let array = unsafe {
            SHCreateShellItemArrayFromIDLists(&const_ptrs)
                .map_err(|e| format!("Не удалось собрать список объектов оболочки: {e}"))?
        };
        return unsafe {
            array
                .BindToHandler::<_, IContextMenu>(None, &BHID_SFUIObject)
                .map_err(|e| format!("Не удалось получить контекстное меню Windows: {e}"))
        };
    }

    let dir = dir_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Не указана папка для системного меню".to_string())?;
    let dir_w = wide(dir);
    let item: IShellItem = unsafe {
        SHCreateItemFromParsingName(PCWSTR(dir_w.as_ptr()), None)
            .map_err(|e| format!("Не удалось открыть папку в оболочке ({dir}): {e}"))?
    };
    let folder: IShellFolder = unsafe {
        item.BindToHandler(None, &BHID_SFObject)
            .map_err(|e| format!("Не удалось получить интерфейс папки Windows: {e}"))?
    };
    unsafe {
        folder
            .CreateViewObject::<_, IContextMenu>(owner_hwnd)
            .map_err(|e| format!("Не удалось получить меню фона папки Windows: {e}"))
    }
}

fn query_icontextmenu_canonical_verb(cm: &IContextMenu, cmd_offset: u32) -> Option<String> {
    let mut buf = [0u16; 256];
    let ok = unsafe {
        cm.GetCommandString(
            cmd_offset as usize,
            GCS_VERBW,
            None,
            PSTR(buf.as_mut_ptr() as *mut u8),
            buf.len() as u32,
        )
        .is_ok()
    };
    if !ok {
        return None;
    }
    let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..nul]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

const CONTEXT_MULTI_PROBE_MAX_PATHS: usize = 16;

fn probe_dynamic_icontextmenu_verbs_with_timeout(
    target_paths: Vec<String>,
    dir_path: Option<String>,
) -> (Vec<ContextShellVerb>, bool) {
    let (tx, rx) = mpsc::sync_channel::<Vec<ContextShellVerb>>(1);
    let _ = thread::Builder::new()
        .name("explorer-shell-probe".to_string())
        .spawn(move || {
            let com = ExplorerComGuard::init_sta();
            if !com.is_usable() {
                let _ = tx.send(Vec::new());
                return;
            }
            let Ok(cm) = bind_shell_context_menu_for_paths(
                &target_paths,
                dir_path.as_deref(),
                HWND::default(),
            ) else {
                let _ = tx.send(Vec::new());
                return;
            };
            let Ok(hmenu) = (unsafe { CreatePopupMenu() }) else {
                let _ = tx.send(Vec::new());
                return;
            };
            let _menu_guard = HMenuGuard(hmenu);
            if unsafe {
                cm.QueryContextMenu(hmenu, 0, 1, 0x7FFF, CMF_NORMAL | CMF_EXPLORE)
                    .is_err()
            } {
                let _ = tx.send(Vec::new());
                return;
            }

            let count = unsafe { GetMenuItemCount(hmenu) };
            let mut verbs = Vec::new();
            let mut seen = HashSet::new();
            for pos in 0..count.max(0) {
                if verbs.len() >= CONTEXT_SHELL_VERB_MAX {
                    break;
                }
                let mut text_buf = [0u16; 256];
                let mut mii = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_ID | MIIM_FTYPE | MIIM_STATE | MIIM_STRING | MIIM_SUBMENU,
                    dwTypeData: PWSTR(text_buf.as_mut_ptr()),
                    cch: text_buf.len() as u32,
                    ..Default::default()
                };
                if unsafe { GetMenuItemInfoW(hmenu, pos as u32, true, &mut mii).is_err() } {
                    continue;
                }
                if (mii.fType.0 & MFT_SEPARATOR.0) != 0
                    || (mii.fState.0 & MFS_DISABLED.0) != 0
                    || !mii.hSubMenu.0.is_null()
                    || mii.wID < 1
                {
                    continue;
                }
                let raw_label = String::from_utf16_lossy(
                    &text_buf[..(mii.cch as usize).min(text_buf.len())],
                );
                let label = parse_mui_verb_label(&raw_label);
                let cmd_offset = mii.wID.saturating_sub(1);
                let canonical = query_icontextmenu_canonical_verb(&cm, cmd_offset);
                if !filter_shell_verb_candidate(&label, canonical.as_deref()) {
                    continue;
                }
                if !seen.insert(label.to_lowercase()) {
                    continue;
                }
                verbs.push(ContextShellVerb {
                    id: format!(
                        "shell:{}",
                        canonical
                            .as_deref()
                            .unwrap_or(&label)
                            .to_lowercase()
                    ),
                    label,
                    verb: canonical,
                    command: None,
                    source: "shell".to_string(),
                    icon_data: None,
                });
            }
            let _ = tx.send(verbs);
        });

    match rx.recv_timeout(Duration::from_millis(CONTEXT_SHELL_PROBE_TIMEOUT_MS)) {
        Ok(verbs) => (verbs, false),
        Err(mpsc::RecvTimeoutError::Timeout) => (Vec::new(), true),
        Err(mpsc::RecvTimeoutError::Disconnected) => (Vec::new(), false),
    }
}

impl ExplorerRuntimeServices {
    /// Non-blocking hydration of Open With apps, detected editors, and deduplicated Shell handlers
    /// (called on `tokio::spawn_blocking` after the custom 1-level menu has already rendered).
    pub fn fs_get_context_menu_extras(
        &self,
        paths: Vec<String>,
        dir_path: Option<String>,
    ) -> ContextMenuExtras {
        // Empty-canvas hydration (Directory\Background\shell + folder editors + background IContextMenu)
        if paths.is_empty() {
            let Some(raw_dir) = dir_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty() && normalize_virtual_location(s).is_none())
            else {
                return ContextMenuExtras::default();
            };
            let Ok(dir_norm) = normalize_windows_path(raw_dir) else {
                return ContextMenuExtras::default();
            };
            if !Path::new(&dir_norm).is_dir() {
                return ContextMenuExtras::default();
            }

            let editors = build_detected_editor_verbs(true, "");
            let cache_key = "bg".to_string();
            if let Some((cached_open_with, cached_verbs)) =
                lock_unpoisoned(&self.context_extras_cache).get(&cache_key)
            {
                return ContextMenuExtras {
                    open_with: cached_open_with,
                    editors,
                    shell_verbs: cached_verbs,
                    from_cache: true,
                };
            }

            let _com = ExplorerComGuard::init_sta();
            let mut shell_verbs: Vec<ContextShellVerb> = Vec::new();
            let mut seen_labels: HashSet<String> = editors
                .iter()
                .map(|e| e.label.to_lowercase())
                .collect();

            for v in collect_registry_verbs_for_background() {
                if shell_verbs.len() >= CONTEXT_SHELL_VERB_MAX {
                    break;
                }
                if seen_labels.insert(v.label.to_lowercase()) {
                    shell_verbs.push(v);
                }
            }

            let mut timed_out = false;
            if shell_verbs.len() < CONTEXT_SHELL_VERB_MAX {
                let (probed, probe_timed_out) =
                    probe_dynamic_icontextmenu_verbs_with_timeout(Vec::new(), Some(dir_norm));
                timed_out = probe_timed_out;
                for v in probed {
                    if shell_verbs.len() >= CONTEXT_SHELL_VERB_MAX {
                        break;
                    }
                    if seen_labels.insert(v.label.to_lowercase()) {
                        shell_verbs.push(v);
                    }
                }
            }

            if !timed_out {
                lock_unpoisoned(&self.context_extras_cache).put(
                    cache_key,
                    Vec::new(),
                    shell_verbs.clone(),
                );
            }

            return ContextMenuExtras {
                open_with: Vec::new(),
                editors,
                shell_verbs,
                from_cache: false,
            };
        }

        let mut normalized = Vec::with_capacity(paths.len());
        for raw in &paths {
            if normalize_virtual_location(raw).is_some() {
                continue;
            }
            if let Ok(norm) = normalize_windows_path(raw) {
                if fs::symlink_metadata(&norm).is_ok() {
                    normalized.push(norm);
                }
            }
        }
        if normalized.is_empty() {
            return ContextMenuExtras::default();
        }

        let single_path = if normalized.len() == 1 {
            Some(normalized[0].as_str())
        } else {
            None
        };
        let is_dir = single_path
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.is_dir())
            .unwrap_or(false);
        let ext = if let Some(p) = single_path {
            if is_dir {
                String::new()
            } else {
                Path::new(p)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default()
            }
        } else {
            String::new()
        };

        let editors = if single_path.is_some() {
            build_detected_editor_verbs(is_dir, &ext)
        } else {
            Vec::new()
        };

        let cache_key = if single_path.is_some() {
            if is_dir {
                "dir".to_string()
            } else {
                format!("file:.{ext}")
            }
        } else {
            "multi".to_string()
        };

        if let Some((cached_open_with, cached_verbs)) =
            lock_unpoisoned(&self.context_extras_cache).get(&cache_key)
        {
            return ContextMenuExtras {
                open_with: cached_open_with,
                editors,
                shell_verbs: cached_verbs,
                from_cache: true,
            };
        }

        let _com = ExplorerComGuard::init_sta();

        let open_with = if single_path.is_some() && !is_dir && !ext.is_empty() {
            enumerate_open_with_apps_for_ext(&ext)
        } else {
            Vec::new()
        };

        let mut shell_verbs: Vec<ContextShellVerb> = Vec::new();
        let mut seen_labels: HashSet<String> = editors
            .iter()
            .map(|e| e.label.to_lowercase())
            .collect();
        let mut timed_out = false;

        if let Some(p) = single_path {
            for v in collect_registry_verbs_for_target(is_dir, &ext) {
                if shell_verbs.len() >= CONTEXT_SHELL_VERB_MAX {
                    break;
                }
                if seen_labels.insert(v.label.to_lowercase()) {
                    shell_verbs.push(v);
                }
            }
            if shell_verbs.len() < CONTEXT_SHELL_VERB_MAX {
                let (probed, probe_timed_out) =
                    probe_dynamic_icontextmenu_verbs_with_timeout(vec![p.to_string()], None);
                timed_out = probe_timed_out;
                for v in probed {
                    if shell_verbs.len() >= CONTEXT_SHELL_VERB_MAX {
                        break;
                    }
                    if seen_labels.insert(v.label.to_lowercase()) {
                        shell_verbs.push(v);
                    }
                }
            }
        } else {
            let probe_paths: Vec<String> = normalized
                .iter()
                .take(CONTEXT_MULTI_PROBE_MAX_PATHS)
                .cloned()
                .collect();
            let (probed, probe_timed_out) =
                probe_dynamic_icontextmenu_verbs_with_timeout(probe_paths, None);
            timed_out = probe_timed_out;
            for v in probed {
                if shell_verbs.len() >= CONTEXT_SHELL_VERB_MAX {
                    break;
                }
                if seen_labels.insert(v.label.to_lowercase()) {
                    shell_verbs.push(v);
                }
            }
        }

        if !timed_out {
            lock_unpoisoned(&self.context_extras_cache).put(
                cache_key,
                open_with.clone(),
                shell_verbs.clone(),
            );
        }

        ContextMenuExtras {
            open_with,
            editors,
            shell_verbs,
            from_cache: false,
        }
    }
}

/// Opens a file with a specific OS `IAssocHandler` returned by `fs_get_context_menu_extras`,
/// falling back to `ShellExecuteW` with the resolved executable path if needed.
pub fn fs_open_with_app(req: OpenWithInvokeRequest) -> Result<(), String> {
    if normalize_virtual_location(&req.path).is_some() {
        return Err("Открытие в другом приложении недоступно для виртуального раздела".to_string());
    }
    let norm = normalize_windows_path(&req.path)?;
    if !Path::new(&norm).exists() {
        return Err(format!("Файл не найден: {norm}"));
    }
    let _com = ExplorerComGuard::init_sta();
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }

    let ext = Path::new(&norm)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if !ext.is_empty() && !req.app_id.trim().is_empty() {
        let dot_ext = format!(".{ext}");
        let ext_w = wide(&dot_ext);
        if let Ok(enumerator) =
            unsafe { SHAssocEnumHandlers(PCWSTR(ext_w.as_ptr()), ASSOC_FILTER_NONE) }
        {
            loop {
                let mut batch: [Option<IAssocHandler>; 8] = Default::default();
                let mut fetched = 0u32;
                let res = unsafe { enumerator.Next(&mut batch, Some(&mut fetched)) };
                if fetched == 0 {
                    break;
                }
                for handler in batch.into_iter().take(fetched as usize).flatten() {
                    let name = unsafe { handler.GetName().ok() }
                        .and_then(pwstr_to_string_and_free)
                        .unwrap_or_default();
                    if name.eq_ignore_ascii_case(&req.app_id) {
                        let data_obj = create_shell_data_object(&[norm.clone()])?;
                        if unsafe { handler.Invoke(&data_obj) }.is_ok() {
                            return Ok(());
                        }
                    }
                }
                if res.is_err() || (fetched as usize) < 8 {
                    break;
                }
            }
        }
    }

    if let Some(ref exe) = req.exe_path {
        if Path::new(exe).is_file() {
            std::process::Command::new(exe)
                .arg(&norm)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Не удалось запустить приложение «{exe}»: {e}"))?;
            return Ok(());
        }
    }

    Err("Выбранное приложение больше недоступно".to_string())
}

/// Opens the native Windows `SHOpenWithDialog` ("Выбрать другое приложение…") on the STA main thread.
pub fn open_with_dialog_on_sta(owner_hwnd_raw: isize, path: String) -> Result<(), String> {
    let _com = ExplorerComGuard::init_sta();
    let owner_hwnd = HWND(owner_hwnd_raw as *mut std::ffi::c_void);
    if normalize_virtual_location(&path).is_some() {
        return Err("Выбор приложения недоступен для виртуального раздела".to_string());
    }
    let norm = normalize_windows_path(&path)?;
    let meta = fs::metadata(&norm).map_err(|e| format!("Файл не найден ({norm}): {e}"))?;
    if meta.is_dir() {
        return Err("Диалог «Открыть с помощью» доступен только для файлов".to_string());
    }
    let file_w = wide(&norm);
    let info = OPENASINFO {
        pcszFile: PCWSTR(file_w.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
    };
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        match SHOpenWithDialog(owner_hwnd, &info) {
            Ok(()) => Ok(()),
            Err(e) if e.code().0 == HRESULT_WIN32_CANCELLED => Ok(()),
            Err(e) => Err(format!("Не удалось открыть окно «Открыть с помощью»: {e}")),
        }
    }
}

fn expand_windows_env_vars(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var_name = &after[..end];
            if !var_name.is_empty() {
                if let Ok(val) = std::env::var(var_name) {
                    out.push_str(&val);
                } else {
                    out.push('%');
                    out.push_str(var_name);
                    out.push('%');
                }
            }
            rest = &after[end + 1..];
        } else {
            out.push('%');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn split_unquoted_registry_exe_and_args(trimmed: &str) -> (&str, &str) {
    let low = trimmed.to_ascii_lowercase();
    for ext in [".exe", ".com", ".bat", ".cmd", ".msc"] {
        let mut search_from = 0usize;
        while let Some(rel) = low[search_from..].find(ext) {
            let end = search_from + rel + ext.len();
            let boundary_ok = match trimmed.as_bytes().get(end) {
                None => true,
                Some(b) => b.is_ascii_whitespace(),
            };
            if boundary_ok {
                return (trimmed[..end].trim(), trimmed[end..].trim());
            }
            search_from = end;
        }
    }

    // Fallback: resolve longest whitespace-bounded prefix that exists as a file on disk
    let mut best_end: Option<usize> = None;
    for (idx, ch) in trimmed.char_indices() {
        if ch.is_whitespace() {
            let cand = expand_windows_env_vars(trimmed[..idx].trim());
            if !cand.is_empty() && Path::new(&cand).is_file() {
                best_end = Some(idx);
            }
        }
    }
    if let Some(end) = best_end {
        return (trimmed[..end].trim(), trimmed[end..].trim());
    }

    if let Some(sp) = trimmed.find(char::is_whitespace) {
        (trimmed[..sp].trim(), trimmed[sp..].trim())
    } else {
        (trimmed, "")
    }
}

fn parse_registry_command_line(template: &str, target_path: &str) -> Result<(String, String), String> {
    let trimmed = template.trim();
    if trimmed.is_empty() {
        return Err("Пустая команда Shell-расширения".to_string());
    }
    let (raw_exe, raw_args) = if let Some(after_quote) = trimmed.strip_prefix('"') {
        let close = after_quote
            .find('"')
            .ok_or_else(|| "Некорректная строка команды в реестре".to_string())?;
        (&after_quote[..close], after_quote[close + 1..].trim())
    } else {
        split_unquoted_registry_exe_and_args(trimmed)
    };

    let exe = expand_windows_env_vars(raw_exe);
    if exe.trim().is_empty() {
        return Err("Не удалось определить исполняемый файл команды".to_string());
    }

    let expanded_args = expand_windows_env_vars(raw_args);
    let mut substituted = String::with_capacity(expanded_args.len() + target_path.len() + 4);
    let mut chars = expanded_args.chars().peekable();
    let mut in_quotes = false;
    let mut found_placeholder = false;

    while let Some(ch) = chars.next() {
        if ch == '"' {
            in_quotes = !in_quotes;
            substituted.push(ch);
            continue;
        }
        if ch == '%' {
            if let Some(&next) = chars.peek() {
                if matches!(next, '1' | 'L' | 'l' | 'V' | 'v' | 'W' | '*') {
                    chars.next();
                    found_placeholder = true;
                    if in_quotes {
                        substituted.push_str(target_path);
                    } else {
                        substituted.push('"');
                        substituted.push_str(target_path);
                        substituted.push('"');
                    }
                    continue;
                }
            }
        }
        substituted.push(ch);
    }

    let final_args = if found_placeholder {
        substituted
    } else if expanded_args.is_empty() {
        format!("\"{target_path}\"")
    } else {
        format!("{expanded_args} \"{target_path}\"")
    };

    Ok((exe, final_args))
}

/// Executes an editor or registry command verb on target paths (worker-thread safe).
pub fn fs_invoke_non_com_shell_verb(req: InvokeShellVerbRequest) -> Result<(), String> {
    let mut normalized = Vec::with_capacity(req.paths.len());
    for raw in &req.paths {
        if normalize_virtual_location(raw).is_some() {
            return Err("Действие недоступно для виртуального раздела".to_string());
        }
        let norm = normalize_windows_path(raw)?;
        if fs::symlink_metadata(&norm).is_err() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        normalized.push(norm);
    }
    if normalized.is_empty() {
        if let Some(ref d) = req.dir_path {
            if normalize_virtual_location(d).is_none() {
                normalized.push(normalize_windows_path(d)?);
            }
        }
    }
    if normalized.is_empty() {
        return Err("Не выбраны объекты для действия".to_string());
    }

    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }

    match req.source.as_str() {
        "editor" => {
            let exe = req
                .command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Путь к редактору не указан".to_string())?;
            if !Path::new(exe).is_file() {
                return Err(format!("Редактор не найден: {exe}"));
            }
            std::process::Command::new(exe)
                .args(&normalized)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Не удалось открыть в редакторе: {e}"))
        }
        "registry" => {
            let cmd_tpl = req
                .command
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Команда расширения не указана".to_string())?;
            let (exe, raw_args) = parse_registry_command_line(cmd_tpl, &normalized[0])?;
            let _com = ExplorerComGuard::init_sta();
            let verb_w = wide("open");
            let exe_w = wide(&exe);
            let args_w = wide(&raw_args);
            let work_dir_w = compute_parent_path(&normalized[0]).map(|d| wide(&d));
            let work_dir_ptr = work_dir_w
                .as_ref()
                .map(|w| PCWSTR(w.as_ptr()))
                .unwrap_or_else(PCWSTR::null);
            let code = unsafe {
                ShellExecuteW(
                    HWND::default(),
                    PCWSTR(verb_w.as_ptr()),
                    PCWSTR(exe_w.as_ptr()),
                    PCWSTR(args_w.as_ptr()),
                    work_dir_ptr,
                    SW_SHOW,
                )
                .0 as isize
            };
            if code <= 32 {
                return Err(format_shell_execute_error(code, &exe));
            }
            Ok(())
        }
        _ => Err("Неподдерживаемый источник команды".to_string()),
    }
}

/// Executes a hydrated dynamic `IContextMenu` Shell verb on the STA main thread.
pub fn invoke_shell_verb_on_sta(
    owner_hwnd_raw: isize,
    req: InvokeShellVerbRequest,
) -> Result<(), String> {
    let _com = ExplorerComGuard::init_sta();
    let owner_hwnd = HWND(owner_hwnd_raw as *mut std::ffi::c_void);
    let mut normalized = Vec::with_capacity(req.paths.len());
    for raw in &req.paths {
        if normalize_virtual_location(raw).is_some() {
            return Err("Расширения Windows недоступны для виртуального раздела".to_string());
        }
        let norm = normalize_windows_path(raw)?;
        if fs::symlink_metadata(&norm).is_err() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        normalized.push(norm);
    }
    let dir_norm = req
        .dir_path
        .as_deref()
        .filter(|s| normalize_virtual_location(s).is_none())
        .and_then(|s| normalize_windows_path(s).ok())
        .or_else(|| normalized.first().and_then(|p| compute_parent_path(p)));

    let cm = bind_shell_context_menu_for_paths(&normalized, dir_norm.as_deref(), owner_hwnd)?;
    let hmenu = unsafe { CreatePopupMenu() }
        .map_err(|e| format!("Не удалось создать меню оболочки: {e}"))?;
    let _menu_guard = HMenuGuard(hmenu);

    unsafe {
        cm.QueryContextMenu(hmenu, 0, 1, 0x7FFF, CMF_NORMAL | CMF_EXPLORE)
            .map_err(|e| format!("Не удалось получить список расширений Windows: {e}"))?;
    }

    let wanted_verb = req
        .verb
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let wanted_label = req
        .label
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());

    let mut matched_offset: Option<u32> = None;
    let count = unsafe { GetMenuItemCount(hmenu) };
    for pos in 0..count.max(0) {
        let mut text_buf = [0u16; 256];
        let mut mii = MENUITEMINFOW {
            cbSize: size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_ID | MIIM_FTYPE | MIIM_STATE | MIIM_STRING | MIIM_SUBMENU,
            dwTypeData: PWSTR(text_buf.as_mut_ptr()),
            cch: text_buf.len() as u32,
            ..Default::default()
        };
        if unsafe { GetMenuItemInfoW(hmenu, pos as u32, true, &mut mii).is_err() } {
            continue;
        }
        if (mii.fType.0 & MFT_SEPARATOR.0) != 0 || mii.wID < 1 {
            continue;
        }
        let offset = mii.wID.saturating_sub(1);
        if let Some(ref wv) = wanted_verb {
            if let Some(cand) = query_icontextmenu_canonical_verb(&cm, offset) {
                if cand.to_ascii_lowercase() == *wv {
                    matched_offset = Some(offset);
                    break;
                }
            }
        }
        if matched_offset.is_none() {
            if let Some(ref wl) = wanted_label {
                let raw_l = String::from_utf16_lossy(
                    &text_buf[..(mii.cch as usize).min(text_buf.len())],
                );
                if parse_mui_verb_label(&raw_l).to_lowercase() == *wl {
                    matched_offset = Some(offset);
                    break;
                }
            }
        }
    }

    let Some(offset) = matched_offset else {
        return Err("Выбранное расширение Windows больше недоступно".to_string());
    };

    let dir_w = dir_norm.as_deref().map(wide);
    let ici = CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: SEE_MASK_UNICODE,
        hwnd: owner_hwnd,
        lpVerb: PCSTR(offset as usize as *const u8),
        lpVerbW: PCWSTR(offset as usize as *const u16),
        lpDirectoryW: dir_w
            .as_ref()
            .map(|w| PCWSTR(w.as_ptr()))
            .unwrap_or_else(PCWSTR::null),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        cm.InvokeCommand(&ici as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO)
            .map_err(|e| format!("Не удалось выполнить команду расширения Windows: {e}"))?;
    }
    Ok(())
}

struct NativeCtxHostState {
    cm2: Option<IContextMenu2>,
    cm3: Option<IContextMenu3>,
}

unsafe extern "system" fn native_ctx_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(
        msg,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    ) {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const NativeCtxHostState;
        if !ptr.is_null() {
            let st = &*ptr;
            if let Some(ref cm3) = st.cm3 {
                let mut lres = LRESULT(0);
                if cm3
                    .HandleMenuMsg2(msg, wparam, lparam, Some(&mut lres))
                    .is_ok()
                {
                    return lres;
                }
            } else if msg != WM_MENUCHAR {
                if let Some(ref cm2) = st.cm2 {
                    if cm2.HandleMenuMsg(msg, wparam, lparam).is_ok() {
                        return LRESULT(0);
                    }
                }
            }
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn ensure_native_ctx_host_class(hinstance: HINSTANCE) -> Result<Vec<u16>, String> {
    let class_name = wide("PrismBarNativeCtxHost");
    let ok = *NATIVE_CTX_CLASS_REGISTERED.get_or_init(|| unsafe {
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(native_ctx_host_wnd_proc),
            hInstance: hinstance,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc) != 0
    });
    if !ok {
        return Err("Не удалось зарегистрировать окно системного меню Windows".to_string());
    }
    Ok(class_name)
}

/// Displays the full native Windows Shell context menu (`IContextMenu` / `IContextMenu2` /
/// `IContextMenu3` + `TrackPopupMenuEx`) on the live STA main thread via a short-lived hidden
/// top-level `WS_POPUP` helper window owned by `owner_hwnd` (never `HWND_MESSAGE`).
pub fn show_native_context_menu_on_sta(
    owner_hwnd_raw: isize,
    req: NativeMenuRequest,
) -> Result<NativeMenuResult, String> {
    let _com = ExplorerComGuard::init_sta();
    let owner_hwnd = HWND(owner_hwnd_raw as *mut std::ffi::c_void);
    if NATIVE_CTX_MENU_ACTIVE
        .compare_exchange(false, true, AtomicOrdering::AcqRel, AtomicOrdering::Acquire)
        .is_err()
    {
        return Ok(NativeMenuResult {
            invoked: false,
            verb: None,
            canceled: true,
        });
    }
    struct ActiveMenuGuard;
    impl Drop for ActiveMenuGuard {
        fn drop(&mut self) {
            NATIVE_CTX_MENU_ACTIVE.store(false, AtomicOrdering::Release);
        }
    }
    let _active_guard = ActiveMenuGuard;

    let mut normalized_paths = Vec::with_capacity(req.paths.len());
    let mut seen = HashSet::new();
    for raw in &req.paths {
        if normalize_virtual_location(raw).is_some() {
            return Err("Системное меню Windows недоступно для виртуальных разделов".to_string());
        }
        let norm = normalize_windows_path(raw)?;
        if fs::symlink_metadata(&norm).is_err() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        if seen.insert(norm.to_lowercase()) {
            normalized_paths.push(norm);
        }
    }

    let dir_norm = if !req.dir_path.trim().is_empty() {
        if normalize_virtual_location(&req.dir_path).is_some() {
            return Err("Системное меню Windows недоступно для виртуальных разделов".to_string());
        }
        let d = normalize_windows_path(&req.dir_path)?;
        if !Path::new(&d).is_dir() {
            return Err(format!("Папка не найдена: {d}"));
        }
        d
    } else if let Some(first) = normalized_paths.first() {
        compute_parent_path(first).unwrap_or_else(|| first.clone())
    } else {
        return Err("Не указана папка для системного меню Windows".to_string());
    };

    let hinstance: HINSTANCE = unsafe {
        GetModuleHandleW(PCWSTR::null())
            .map(HINSTANCE::from)
            .unwrap_or_default()
    };
    let class_name = ensure_native_ctx_host_class(hinstance)?;
    let helper_hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            owner_hwnd,
            None,
            hinstance,
            None,
        )
        .map_err(|e| format!("Не удалось создать вспомогательное окно меню: {e}"))?
    };
    let _hwnd_guard = HwndGuard(helper_hwnd);

    let cm = bind_shell_context_menu_for_paths(&normalized_paths, Some(&dir_norm), helper_hwnd)?;
    let hmenu = unsafe { CreatePopupMenu() }
        .map_err(|e| format!("Не удалось создать системное меню Windows: {e}"))?;
    let _menu_guard = HMenuGuard(hmenu);

    let flags = CMF_NORMAL | CMF_EXPLORE | if req.extended { CMF_EXTENDEDVERBS } else { 0 };
    unsafe {
        cm.QueryContextMenu(hmenu, 0, 1, 0x7FFF, flags)
            .map_err(|e| format!("Не удалось заполнить системное меню Windows: {e}"))?;
    }

    let host_state = Box::new(NativeCtxHostState {
        cm2: cm.cast::<IContextMenu2>().ok(),
        cm3: cm.cast::<IContextMenu3>().ok(),
    });
    struct UserDataClearGuard(HWND);
    impl Drop for UserDataClearGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = SetWindowLongPtrW(self.0, GWLP_USERDATA, 0);
            }
        }
    }
    unsafe {
        SetWindowLongPtrW(
            helper_hwnd,
            GWLP_USERDATA,
            (&*host_state as *const NativeCtxHostState) as isize,
        );
    }
    let _ud_guard = UserDataClearGuard(helper_hwnd);

    let mut pt = POINT::default();
    let got_cursor = unsafe { GetCursorPos(&mut pt).is_ok() };
    if !got_cursor {
        if let (Some(cx), Some(cy)) = (req.x, req.y) {
            pt = POINT { x: cx, y: cy };
            if !owner_hwnd.0.is_null() {
                unsafe {
                    let _ = ClientToScreen(owner_hwnd, &mut pt);
                }
            }
        }
    }

    let cmd = unsafe {
        let _ = SetForegroundWindow(helper_hwnd);
        let picked = TrackPopupMenuEx(
            hmenu,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            pt.x,
            pt.y,
            helper_hwnd,
            None,
        );
        let _ = PostMessageW(helper_hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        picked.0
    };

    drop(_ud_guard);
    drop(host_state);

    if cmd <= 0 {
        return Ok(NativeMenuResult {
            invoked: false,
            verb: None,
            canceled: true,
        });
    }

    let offset = (cmd as u32).saturating_sub(1);
    let verb = query_icontextmenu_canonical_verb(&cm, offset);
    let dir_w = wide(&dir_norm);
    let ici = CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
        hwnd: if owner_hwnd.0.is_null() {
            helper_hwnd
        } else {
            owner_hwnd
        },
        lpVerb: PCSTR(offset as usize as *const u8),
        lpVerbW: PCWSTR(offset as usize as *const u16),
        lpDirectoryW: PCWSTR(dir_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: pt,
        ..Default::default()
    };

    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        cm.InvokeCommand(&ici as *const CMINVOKECOMMANDINFOEX as *const CMINVOKECOMMANDINFO)
            .map_err(|e| format!("Не удалось выполнить системную команду Windows: {e}"))?;
    }

    Ok(NativeMenuResult {
        invoked: true,
        verb,
        canceled: false,
    })
}

// ======================= STORY 2.5: QUICKLOOK & PRISMQL PROTOCOL (AD-10) =======================

pub const PRISMQL_MAX_ACTIVE_TOKENS: usize = 8;
pub const PRISMQL_MAX_RANGE_CHUNK: u64 = 2 * 1024 * 1024;
pub const PRISMQL_TEXT_MAX_BYTES: usize = 2 * 1024 * 1024;
pub const PRISMQL_MAX_FULL_GET_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickLookTokenEntry {
    pub path: String,
    pub kind: String,
    pub mime: String,
    pub size_bytes: u64,
    pub created_seq: u64,
}

pub struct QuickLookTokenStore {
    entries: HashMap<String, QuickLookTokenEntry>,
    seq: u64,
    capacity: usize,
}

impl QuickLookTokenStore {
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            seq: 0,
            capacity: capacity.max(1),
        }
    }

    pub fn mint(
        &mut self,
        path: String,
        kind: &str,
        mime: &str,
        size_bytes: u64,
    ) -> Result<String, String> {
        let mut raw = [0u8; 16];
        getrandom::fill(&mut raw)
            .map_err(|e| format!("Не удалось сгенерировать токен быстрого просмотра: {e}"))?;
        let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw);
        while self.entries.len() >= self.capacity {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.created_seq)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.seq = self.seq.wrapping_add(1);
        self.entries.insert(
            token.clone(),
            QuickLookTokenEntry {
                path,
                kind: kind.to_string(),
                mime: mime.to_string(),
                size_bytes,
                created_seq: self.seq,
            },
        );
        Ok(token)
    }

    pub fn resolve(&self, token: &str) -> Option<QuickLookTokenEntry> {
        self.entries.get(token).cloned()
    }

    pub fn revoke(&mut self, token: Option<&str>) {
        match token.map(str::trim).filter(|s| !s.is_empty()) {
            Some(tok) => {
                self.entries.remove(tok);
            }
            None => {
                self.entries.clear();
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickLookSession {
    pub token: Option<String>,
    pub url: Option<String>,
    pub kind: String,
    pub mime: String,
    pub name: String,
    pub path: String,
    pub parent_path: Option<String>,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub is_readonly: bool,
    pub is_virtual: bool,
    pub extension: String,
    pub category: String,
    pub size_bytes: u64,
    pub created_ms: u64,
    pub modified_ms: u64,
    pub direct_child_count: Option<usize>,
    pub language: Option<String>,
    pub text_content: Option<String>,
    pub text_truncated: bool,
    pub text_bytes_read: u64,
    pub cached_sha256: Option<Sha256Result>,
    pub cached_folder_size: Option<FolderSizeUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrismQlHttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl PrismQlHttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpRangeError {
    Malformed,
    Unsatisfiable,
}

/// Classifies an entry into one of QuickLook's 5 v1 categories (`image`, `video`, `audio`, `pdf`, `text`,
/// `folder`, `binary`) and returns its safe MIME type.
pub fn classify_quicklook_kind_and_mime(
    is_dir: bool,
    ext: &str,
    name: &str,
) -> (&'static str, &'static str) {
    if is_dir {
        return ("folder", "inode/directory");
    }
    let ext_low = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    match ext_low.as_str() {
        // Images (SVG rendered strictly via <img> + Content-Security-Policy: sandbox)
        "png" => ("image", "image/png"),
        "jpg" | "jpeg" => ("image", "image/jpeg"),
        "webp" => ("image", "image/webp"),
        "gif" => ("image", "image/gif"),
        "svg" => ("image", "image/svg+xml"),
        "bmp" => ("image", "image/bmp"),
        "ico" => ("image", "image/x-icon"),
        "avif" => ("image", "image/avif"),
        // Video
        "mp4" | "m4v" => ("video", "video/mp4"),
        "webm" => ("video", "video/webm"),
        "mkv" => ("video", "video/x-matroska"),
        "mov" => ("video", "video/quicktime"),
        // Audio
        "mp3" => ("audio", "audio/mpeg"),
        "wav" => ("audio", "audio/wav"),
        "flac" => ("audio", "audio/flac"),
        "ogg" | "opus" => ("audio", "audio/ogg"),
        "m4a" | "aac" => ("audio", "audio/mp4"),
        // PDF (rendered via locally bundled pdfjs-dist onto <canvas>)
        "pdf" => ("pdf", "application/pdf"),
        // Text / Code / Config
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "json" | "jsonc" | "toml"
        | "yaml" | "yml" | "css" | "scss" | "sass" | "less" | "html" | "htm" | "xml" | "md"
        | "markdown" | "mdx" | "mkd" | "txt" | "log" | "csv" | "tsv" | "ini" | "cfg" | "conf" | "env"
        | "py" | "pyw" | "go" | "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "java" | "kt"
        | "kts" | "swift" | "rb" | "php" | "sql" | "sh" | "bash" | "zsh" | "ps1" | "bat"
        | "cmd" | "lua" | "vue" | "svelte" | "zig" | "dart" | "r" | "lock" | "gitignore"
        | "gitattributes" | "editorconfig" | "dockerfile" | "makefile" | "cmake" | "gradle"
        | "properties" | "reg" => ("text", "text/plain; charset=utf-8"),
        "" => {
            let low_name = name.trim().to_ascii_lowercase();
            if matches!(
                low_name.as_str(),
                "dockerfile"
                    | "makefile"
                    | "readme"
                    | "license"
                    | "licence"
                    | "changelog"
                    | "authors"
                    | "notice"
                    | ".gitignore"
                    | ".gitattributes"
                    | ".editorconfig"
                    | ".env"
                    | ".npmrc"
                    | ".prettierrc"
                    | ".eslintrc"
            ) {
                ("text", "text/plain; charset=utf-8")
            } else {
                ("binary", "application/octet-stream")
            }
        }
        _ => ("binary", "application/octet-stream"),
    }
}

pub fn detect_code_language(ext: &str, name: &str) -> &'static str {
    let ext_low = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    match ext_low.as_str() {
        "rs" => "rust",
        "ts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "jsx",
        "json" | "jsonc" => "json",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "css" | "scss" | "sass" | "less" => "css",
        "html" | "htm" | "xml" => "html",
        "md" | "markdown" | "mdx" | "mkd" => "markdown",
        "py" | "pyw" => "python",
        "go" => "go",
        "c" | "h" | "cpp" | "hpp" | "cc" => "cpp",
        "cs" => "csharp",
        "java" | "kt" | "kts" => "java",
        "sql" => "sql",
        "sh" | "bash" | "zsh" => "shell",
        "ps1" => "powershell",
        "bat" | "cmd" => "batch",
        "ini" | "cfg" | "conf" | "env" | "properties" | "editorconfig" => "ini",
        "" => {
            let low = name.trim().to_ascii_lowercase();
            match low.as_str() {
                "dockerfile" => "shell",
                "makefile" => "shell",
                ".env" | ".editorconfig" | ".npmrc" => "ini",
                _ => "plaintext",
            }
        }
        _ => "plaintext",
    }
}

/// Strictly extracts an opaque base64url token from a `prismql` request URI path (`/<token>`).
/// Rejects raw filesystem paths, drive letters, path traversal (`..`), percent-encoding, and nested segments.
pub fn extract_prismql_token_from_uri_path(raw_uri_path: &str) -> Option<&str> {
    let rest = raw_uri_path.strip_prefix('/')?;
    if rest.len() < 16 || rest.len() > 64 {
        return None;
    }
    if rest
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        Some(rest)
    } else {
        None
    }
}

/// Parses a single RFC 9110 byte range (`bytes=start-end`, `bytes=start-`, `bytes=-suffix`)
/// and clamps the resulting inclusive `(start, end)` chunk strictly to `<= max_chunk` bytes.
pub fn parse_single_http_range(
    range_header: &str,
    total_len: u64,
    max_chunk: u64,
) -> Result<(u64, u64), HttpRangeError> {
    let trimmed = range_header.trim();
    let spec = trimmed
        .strip_prefix("bytes=")
        .or_else(|| {
            if trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("bytes=") {
                Some(&trimmed[6..])
            } else {
                None
            }
        })
        .ok_or(HttpRangeError::Malformed)?
        .trim();
    if spec.is_empty() || spec.contains(',') {
        return Err(HttpRangeError::Malformed);
    }
    let (start_str, end_str) = spec.split_once('-').ok_or(HttpRangeError::Malformed)?;
    let start_str = start_str.trim();
    let end_str = end_str.trim();

    if total_len == 0 {
        return Err(HttpRangeError::Unsatisfiable);
    }

    let eff_max = max_chunk.max(1);

    if start_str.is_empty() {
        if end_str.is_empty() {
            return Err(HttpRangeError::Malformed);
        }
        let suffix: u64 = end_str.parse().map_err(|_| HttpRangeError::Malformed)?;
        if suffix == 0 {
            return Err(HttpRangeError::Unsatisfiable);
        }
        let clamped_suffix = suffix.min(total_len);
        let start = total_len - clamped_suffix;
        let max_end = start.saturating_add(eff_max - 1);
        let end = (total_len - 1).min(max_end);
        return Ok((start, end));
    }

    let start: u64 = start_str.parse().map_err(|_| HttpRangeError::Malformed)?;
    if start >= total_len {
        return Err(HttpRangeError::Unsatisfiable);
    }

    let raw_end = if end_str.is_empty() {
        total_len - 1
    } else {
        let parsed: u64 = end_str.parse().map_err(|_| HttpRangeError::Malformed)?;
        if parsed < start {
            return Err(HttpRangeError::Malformed);
        }
        parsed.min(total_len - 1)
    };

    let max_end = start.saturating_add(eff_max - 1);
    let end = raw_end.min(max_end);
    Ok((start, end))
}

/// Resolves an explicit local Tauri origin for `Access-Control-Allow-Origin` (`AD-10 §2` — never `*`).
pub fn resolve_prismql_cors_origin(origin_header: Option<&str>) -> &'static str {
    if let Some(raw) = origin_header.map(str::trim) {
        if raw.eq_ignore_ascii_case("http://tauri.localhost") {
            return "http://tauri.localhost";
        }
        if raw.eq_ignore_ascii_case("https://tauri.localhost") {
            return "https://tauri.localhost";
        }
        if raw.eq_ignore_ascii_case("tauri://localhost") {
            return "tauri://localhost";
        }
        if raw.eq_ignore_ascii_case("http://localhost:1420") {
            return "http://localhost:1420";
        }
        if raw.eq_ignore_ascii_case("http://127.0.0.1:1420") {
            return "http://127.0.0.1:1420";
        }
    }
    if cfg!(debug_assertions) {
        "http://localhost:1420"
    } else {
        "http://tauri.localhost"
    }
}

/// Reads up to `max_bytes` (`PRISMQL_TEXT_MAX_BYTES = 2 MiB`) non-lockingly (`WIN_FILE_SHARE_ALL`)
/// before UTF-8 decoding, cleanly trimming multi-byte UTF-8 boundaries and demoting binary/NUL files.
/// Returns `(text_content, truncated, is_binary, bytes_read)`.
pub fn read_non_locking_quicklook_text(
    path: &Path,
    total_size_bytes: u64,
    max_bytes: usize,
) -> Result<(Option<String>, bool, bool, u64), String> {
    let mut file =
        open_file_non_locking(path).map_err(|e| format!("Не удалось открыть файл: {e}"))?;
    let cap_plus_one = max_bytes.saturating_add(1);
    let initial_cap = (total_size_bytes.min(cap_plus_one as u64) as usize).min(256 * 1024);
    let mut buf = Vec::with_capacity(initial_cap);
    let mut scratch = [0u8; 64 * 1024];
    while buf.len() < cap_plus_one {
        let remain = cap_plus_one - buf.len();
        let to_read = remain.min(scratch.len());
        match file.read(&mut scratch[..to_read]) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&scratch[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("Ошибка чтения файла: {e}")),
        }
    }
    if buf.is_empty() {
        return Ok((Some(String::new()), false, false, 0));
    }
    let hit_cap = buf.len() > max_bytes;
    let slice_len = buf.len().min(max_bytes);
    if buf[..slice_len].contains(&0) {
        return Ok((None, false, true, 0));
    }

    let candidate = match std::str::from_utf8(&buf[..slice_len]) {
        Ok(s) => s,
        Err(err) => {
            if err.error_len().is_none() && err.valid_up_to() > 0 {
                match std::str::from_utf8(&buf[..err.valid_up_to()]) {
                    Ok(s) => s,
                    Err(_) => return Ok((None, false, true, 0)),
                }
            } else {
                return Ok((None, false, true, 0));
            }
        }
    };

    // Inspect up to the first 64 KiB for excessive non-whitespace control characters
    let mut ctrl_count = 0usize;
    let mut total_chars = 0usize;
    for ch in candidate.chars().take(65_536) {
        total_chars += 1;
        let code = ch as u32;
        if (code < 0x20 && !matches!(ch, '\n' | '\r' | '\t')) || code == 0x7F {
            ctrl_count += 1;
        }
    }
    if total_chars > 0 && ctrl_count * 10 > total_chars {
        return Ok((None, false, true, 0));
    }

    let truncated = hit_cap || total_size_bytes > max_bytes as u64;
    let bytes_read = candidate.len() as u64;
    Ok((Some(candidate.to_string()), truncated, false, bytes_read))
}

fn prismql_base_headers(cors_origin: &'static str) -> Vec<(String, String)> {
    vec![
        ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
        ("Cache-Control".to_string(), "no-store".to_string()),
        (
            "Access-Control-Allow-Origin".to_string(),
            cors_origin.to_string(),
        ),
        ("Vary".to_string(), "Origin".to_string()),
        (
            "Access-Control-Allow-Methods".to_string(),
            "GET, HEAD, OPTIONS".to_string(),
        ),
        (
            "Access-Control-Allow-Headers".to_string(),
            "Range, Content-Type".to_string(),
        ),
        (
            "Access-Control-Expose-Headers".to_string(),
            "Accept-Ranges, Content-Length, Content-Range, Content-Type".to_string(),
        ),
    ]
}

fn read_exact_or_eof(file: &mut fs::File, max_len: usize) -> std::io::Result<Vec<u8>> {
    let mut out = vec![0u8; max_len];
    let mut total = 0usize;
    while total < max_len {
        match file.read(&mut out[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    out.truncate(total);
    Ok(out)
}

impl ExplorerRuntimeServices {
    pub fn quicklook_open(&self, path: &str) -> Result<QuickLookSession, String> {
        if self.suspended.load(AtomicOrdering::Acquire) {
            return Err("Быстрый просмотр отменён".to_string());
        }
        if let Some(virtual_uri) = normalize_virtual_location(path) {
            let name = match virtual_uri {
                VIRTUAL_NEWTAB_URI => "Новая вкладка",
                VIRTUAL_RECENT_URI => "Недавние",
                VIRTUAL_TRASH_URI => "Корзина",
                VIRTUAL_NETWORK_URI => "Сеть",
                _ => "Раздел",
            };
            return Ok(QuickLookSession {
                token: None,
                url: None,
                kind: "folder".to_string(),
                mime: "inode/directory".to_string(),
                name: name.to_string(),
                path: virtual_uri.to_string(),
                parent_path: None,
                is_dir: true,
                is_hidden: false,
                is_readonly: true,
                is_virtual: true,
                extension: String::new(),
                category: "folder".to_string(),
                size_bytes: 0,
                created_ms: 0,
                modified_ms: 0,
                direct_child_count: None,
                language: None,
                text_content: None,
                text_truncated: false,
                text_bytes_read: 0,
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
        let (category, _has_preview) = classify_entry(is_dir, &extension);
        let parent_path = compute_parent_path(&norm);
        let (base_kind, mime) = classify_quicklook_kind_and_mime(is_dir, &extension, &name);

        if base_kind == "folder" {
            let direct_child_count = fs::read_dir(p).ok().map(|it| it.take(50_000).count());
            let cached_folder_size = self.folder_sizes.get_cached(&norm, modified_ms);
            return Ok(QuickLookSession {
                token: None,
                url: None,
                kind: "folder".to_string(),
                mime: mime.to_string(),
                name,
                path: norm,
                parent_path,
                is_dir: true,
                is_hidden,
                is_readonly,
                is_virtual: false,
                extension,
                category: category.to_string(),
                size_bytes: 0,
                created_ms,
                modified_ms,
                direct_child_count,
                language: None,
                text_content: None,
                text_truncated: false,
                text_bytes_read: 0,
                cached_sha256: None,
                cached_folder_size,
            });
        }

        let cached_sha256 = self.get_cached_sha256(&norm);

        if base_kind == "text" {
            let (text_content, text_truncated, is_binary, text_bytes_read) =
                read_non_locking_quicklook_text(p, size_bytes, PRISMQL_TEXT_MAX_BYTES)?;
            if is_binary {
                return Ok(QuickLookSession {
                    token: None,
                    url: None,
                    kind: "binary".to_string(),
                    mime: "application/octet-stream".to_string(),
                    name,
                    path: norm,
                    parent_path,
                    is_dir: false,
                    is_hidden,
                    is_readonly,
                    is_virtual: false,
                    extension,
                    category: category.to_string(),
                    size_bytes,
                    created_ms,
                    modified_ms,
                    direct_child_count: None,
                    language: None,
                    text_content: None,
                    text_truncated: false,
                    text_bytes_read: 0,
                    cached_sha256,
                    cached_folder_size: None,
                });
            }
            let language = detect_code_language(&extension, &name).to_string();
            return Ok(QuickLookSession {
                token: None,
                url: None,
                kind: "text".to_string(),
                mime: mime.to_string(),
                name,
                path: norm,
                parent_path,
                is_dir: false,
                is_hidden,
                is_readonly,
                is_virtual: false,
                extension,
                category: category.to_string(),
                size_bytes,
                created_ms,
                modified_ms,
                direct_child_count: None,
                language: Some(language),
                text_content,
                text_truncated,
                text_bytes_read,
                cached_sha256,
                cached_folder_size: None,
            });
        }

        if matches!(base_kind, "image" | "video" | "audio" | "pdf") {
            let token = {
                let mut store = lock_unpoisoned(&self.quicklook);
                if self.suspended.load(AtomicOrdering::Acquire) {
                    return Err("Быстрый просмотр отменён".to_string());
                }
                store.mint(norm.clone(), base_kind, mime, size_bytes)?
            };
            let url = format!("http://prismql.localhost/{token}");
            return Ok(QuickLookSession {
                token: Some(token),
                url: Some(url),
                kind: base_kind.to_string(),
                mime: mime.to_string(),
                name,
                path: norm,
                parent_path,
                is_dir: false,
                is_hidden,
                is_readonly,
                is_virtual: false,
                extension,
                category: category.to_string(),
                size_bytes,
                created_ms,
                modified_ms,
                direct_child_count: None,
                language: None,
                text_content: None,
                text_truncated: false,
                text_bytes_read: 0,
                cached_sha256,
                cached_folder_size: None,
            });
        }

        Ok(QuickLookSession {
            token: None,
            url: None,
            kind: "binary".to_string(),
            mime: mime.to_string(),
            name,
            path: norm,
            parent_path,
            is_dir: false,
            is_hidden,
            is_readonly,
            is_virtual: false,
            extension,
            category: category.to_string(),
            size_bytes,
            created_ms,
            modified_ms,
            direct_child_count: None,
            language: None,
            text_content: None,
            text_truncated: false,
            text_bytes_read: 0,
            cached_sha256,
            cached_folder_size: None,
        })
    }

    pub fn quicklook_close(&self, token: Option<&str>) {
        lock_unpoisoned(&self.quicklook).revoke(token);
    }

    #[cfg(test)]
    pub fn quicklook_active_token_count(&self) -> usize {
        lock_unpoisoned(&self.quicklook).len()
    }

    /// Serves a token-gated `prismql` HTTP request (`OPTIONS`, `HEAD`, `GET` `200`/`206`/`416`/`404`).
    /// Opens files non-lockingly (`WIN_FILE_SHARE_ALL`) and caps every Range chunk strictly at `<= 2 MiB`.
    pub fn handle_prismql_request(
        &self,
        method: &str,
        uri_path: &str,
        range_header: Option<&str>,
        origin_header: Option<&str>,
    ) -> PrismQlHttpResponse {
        let cors_origin = resolve_prismql_cors_origin(origin_header);

        if method.eq_ignore_ascii_case("OPTIONS") {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse {
                status: 204,
                headers,
                body: Vec::new(),
            };
        }

        let is_head = method.eq_ignore_ascii_case("HEAD");
        let is_get = method.eq_ignore_ascii_case("GET");
        if !is_head && !is_get {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Allow".to_string(), "GET, HEAD, OPTIONS".to_string()));
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse {
                status: 405,
                headers,
                body: Vec::new(),
            };
        }

        let Some(token) = extract_prismql_token_from_uri_path(uri_path) else {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse {
                status: 404,
                headers,
                body: Vec::new(),
            };
        };

        let Some(entry) = lock_unpoisoned(&self.quicklook).resolve(token) else {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse {
                status: 404,
                headers,
                body: Vec::new(),
            };
        };

        let Ok(mut file) = open_file_non_locking(Path::new(&entry.path)) else {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse {
                status: 404,
                headers,
                body: Vec::new(),
            };
        };
        let Ok(meta) = file.metadata() else {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse {
                status: 404,
                headers,
                body: Vec::new(),
            };
        };
        if meta.is_dir() {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse {
                status: 404,
                headers,
                body: Vec::new(),
            };
        }

        let total_len = meta.len();
        let mut headers = prismql_base_headers(cors_origin);
        headers.push(("Content-Type".to_string(), entry.mime.clone()));
        headers.push(("Accept-Ranges".to_string(), "bytes".to_string()));
        if entry.mime == "image/svg+xml" {
            headers.push(("Content-Security-Policy".to_string(), "sandbox".to_string()));
        }

        if is_head {
            headers.push(("Content-Length".to_string(), total_len.to_string()));
            return PrismQlHttpResponse {
                status: 200,
                headers,
                body: Vec::new(),
            };
        }

        if let Some(range_val) = range_header.map(str::trim).filter(|s| !s.is_empty()) {
            let Ok((start, end)) =
                parse_single_http_range(range_val, total_len, PRISMQL_MAX_RANGE_CHUNK)
            else {
                headers.push((
                    "Content-Range".to_string(),
                    format!("bytes */{total_len}"),
                ));
                headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse {
                    status: 416,
                    headers,
                    body: Vec::new(),
                };
            };

            let chunk_len = (end - start + 1) as usize;
            if file.seek(SeekFrom::Start(start)).is_err() {
                let mut err_headers = prismql_base_headers(cors_origin);
                err_headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse {
                    status: 404,
                    headers: err_headers,
                    body: Vec::new(),
                };
            }
            let Ok(body) = read_exact_or_eof(&mut file, chunk_len) else {
                let mut err_headers = prismql_base_headers(cors_origin);
                err_headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse {
                    status: 404,
                    headers: err_headers,
                    body: Vec::new(),
                };
            };
            if body.is_empty() {
                headers.push((
                    "Content-Range".to_string(),
                    format!("bytes */{total_len}"),
                ));
                headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse {
                    status: 416,
                    headers,
                    body: Vec::new(),
                };
            }
            let actual_end = start + body.len() as u64 - 1;
            headers.push((
                "Content-Range".to_string(),
                format!("bytes {start}-{actual_end}/{total_len}"),
            ));
            headers.push(("Content-Length".to_string(), body.len().to_string()));
            return PrismQlHttpResponse {
                status: 206,
                headers,
                body,
            };
        }

        // Un-ranged GET: strictly cap large video/audio (> 2 MiB) or oversized assets (> 64 MiB) to 206 <= 2 MiB
        let is_streaming_media = entry.kind == "video" || entry.kind == "audio";
        if (is_streaming_media && total_len > PRISMQL_MAX_RANGE_CHUNK)
            || total_len > PRISMQL_MAX_FULL_GET_BYTES
        {
            let cap_len = total_len.min(PRISMQL_MAX_RANGE_CHUNK) as usize;
            let Ok(body) = read_exact_or_eof(&mut file, cap_len) else {
                let mut err_headers = prismql_base_headers(cors_origin);
                err_headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse {
                    status: 404,
                    headers: err_headers,
                    body: Vec::new(),
                };
            };
            if body.is_empty() {
                headers.push((
                    "Content-Range".to_string(),
                    format!("bytes */{total_len}"),
                ));
                headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse {
                    status: 416,
                    headers,
                    body: Vec::new(),
                };
            }
            let actual_end = body.len().saturating_sub(1) as u64;
            headers.push((
                "Content-Range".to_string(),
                format!("bytes 0-{actual_end}/{total_len}"),
            ));
            headers.push(("Content-Length".to_string(), body.len().to_string()));
            return PrismQlHttpResponse {
                status: 206,
                headers,
                body,
            };
        }

        let Ok(body) = read_exact_or_eof(&mut file, total_len as usize) else {
            let mut err_headers = prismql_base_headers(cors_origin);
            err_headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse {
                status: 404,
                headers: err_headers,
                body: Vec::new(),
            };
        };
        headers.push(("Content-Length".to_string(), body.len().to_string()));
        PrismQlHttpResponse {
            status: 200,
            headers,
            body,
        }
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

        // Extract thumbnail for image file while skipping folders & generic text/doc/pdf files
        let vis_str = visible_png.to_string_lossy().to_string();
        let txt_str = hidden_txt.to_string_lossy().to_string();
        let root_str = root.to_string_lossy().to_string();
        let mut req = vec![vis_str.clone(), txt_str.clone(), root_str.clone()];
        for i in 0..60 {
            req.push(format!("{}\\missing_{i}.txt", root.to_string_lossy()));
        }
        let thumbs = get_file_thumbnails(req, 512);
        let uri = thumbs
            .get(&vis_str)
            .expect("real PNG should return thumbnail data URI");
        assert!(uri.starts_with("data:image/png;base64,"));
        assert!(
            !thumbs.contains_key(&root_str),
            "folders must be skipped by get_file_thumbnails so Obsidian FolderSvg never flickers"
        );
        assert!(
            !thumbs.contains_key(&txt_str),
            "plain text files must be skipped by get_file_thumbnails"
        );

        let tagged = list_entries_by_paths(
            vec![
                vis_str.to_lowercase(),
                txt_str.clone(),
                "relative\\escape.txt".to_string(),
                root.join("nonexistent.txt").to_string_lossy().to_string(),
            ],
            "name",
            "asc",
            "Красный",
            false,
        );
        assert_eq!(tagged.current_path, "Красный");
        assert_eq!(tagged.entries.len(), 1);
        assert_eq!(tagged.entries[0].name, "sample.png");
        let tagged_with_hidden = list_entries_by_paths(
            vec![vis_str.clone(), txt_str.clone()],
            "name",
            "asc",
            "Красный",
            true,
        );
        assert_eq!(tagged_with_hidden.entries.len(), 2);
        assert_eq!(classify_entry(false, "pdf"), ("document", false));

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
        assert_eq!(size_of::<DROPFILES>(), 20);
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
        assert!(list_subfolders(VIRTUAL_NEWTAB_URI, false).unwrap().is_empty());
        assert!(list_subfolders(VIRTUAL_RECENT_URI, false).unwrap().is_empty());
        assert!(list_subfolders(VIRTUAL_TRASH_URI, false).unwrap().is_empty());
        assert!(list_subfolders(VIRTUAL_NETWORK_URI, false).unwrap().is_empty());

        // Smart New Tab virtual URI resolves safely without errors
        assert_eq!(
            normalize_virtual_location("EXPLORER://NewTab/"),
            Some(VIRTUAL_NEWTAB_URI)
        );
        let newtab_listing = list_directory(VIRTUAL_NEWTAB_URI, None, None, false).unwrap();
        assert_eq!(newtab_listing.current_path, VIRTUAL_NEWTAB_URI);
        assert!(newtab_listing.entries.is_empty());
        assert_eq!(newtab_listing.breadcrumbs[0].name, "Новая вкладка");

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
        let other_win_flag = Arc::new(AtomicBool::new(false));
        {
            let mut active = lock_unpoisoned(&services.search.active);
            active.insert(
                "explorer:cancel-search-id".to_string(),
                ("explorer".to_string(), Arc::clone(&cancel_flag)),
            );
            active.insert(
                "explorer-2:other-search".to_string(),
                ("explorer-2".to_string(), Arc::clone(&other_win_flag)),
            );
        }
        services.search.cancel_for_owner("explorer", None);
        assert!(cancel_flag.load(AtomicOrdering::Acquire));
        assert!(
            !other_win_flag.load(AtomicOrdering::Acquire),
            "cancelling explorer searches must not cancel explorer-2 searches"
        );
        {
            let mut active = lock_unpoisoned(&services.search.active);
            active.remove("explorer:cancel-search-id");
            active.remove("explorer-2:other-search");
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

    #[test]
    fn story24_zip_slip_validation_and_malicious_archive_rejection() {
        // Direct unit checks on sanitize_zip_entry_relative_path
        assert_eq!(
            sanitize_zip_entry_relative_path("docs/readme.md").unwrap(),
            Some(PathBuf::from("docs").join("readme.md"))
        );
        assert_eq!(
            sanitize_zip_entry_relative_path(r"nested\sub\file.txt").unwrap(),
            Some(PathBuf::from("nested").join("sub").join("file.txt"))
        );
        assert_eq!(sanitize_zip_entry_relative_path(".").unwrap(), None);
        assert_eq!(sanitize_zip_entry_relative_path("./").unwrap(), None);
        assert_eq!(sanitize_zip_entry_relative_path(r".\").unwrap(), None);
        assert_eq!(
            sanitize_zip_entry_relative_path("./docs/ok.txt").unwrap(),
            Some(PathBuf::from("docs").join("ok.txt"))
        );
        for bad in [
            "../evil.txt",
            "a/../../evil.txt",
            "/etc/passwd",
            r"\Windows\win.ini",
            r"C:\evil.txt",
            "C:evil.txt",
            "sub/CON.txt",
            "sub/nul",
            "bad\0name.txt",
            "",
        ] {
            assert!(
                sanitize_zip_entry_relative_path(bad).is_err(),
                "Zip-Slip / unsafe path `{bad}` MUST be rejected"
            );
        }

        // End-to-end malicious archive with `../escape.txt` MUST abort before writing anything
        let root = unique_test_dir("story24_zipslip");
        let target_dir = root.join("extract_here");
        fs::create_dir_all(&target_dir).unwrap();
        let bad_zip = root.join("malicious.zip");
        {
            let file = fs::File::create(&bad_zip).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.start_file("../escape.txt", opts).unwrap();
            writer.write_all(b"pwned").unwrap();
            writer.finish().unwrap();
        }

        let services = ExplorerRuntimeServices::new();
        let start_res = services.transfers.start_zip_extract(
            ZipExtractRequest {
                archive_path: bad_zip.to_string_lossy().to_string(),
                target_dir: Some(target_dir.to_string_lossy().to_string()),
            },
            |_| {},
        );
        assert!(
            start_res.is_err(),
            "malicious Zip-Slip archive MUST be rejected upfront before extracting any file"
        );
        assert!(
            !root.join("escape.txt").exists(),
            "escaped file MUST NOT exist on disk"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story24_zip_compress_extract_roundtrip_conflicts_and_corrupt_rejection() {
        let root = unique_test_dir("story24_zip_rt");
        let src = root.join("src");
        let sub = src.join("sub");
        let empty_dir = sub.join("empty_sub");
        let out_dir = root.join("out");
        fs::create_dir_all(&empty_dir).unwrap();
        fs::create_dir_all(&out_dir).unwrap();

        let alpha = src.join("alpha.txt");
        let beta = sub.join("beta.md");
        fs::write(&alpha, "hello-obsidian-zip").unwrap();
        fs::write(&beta, "# nested payload").unwrap();

        let services = Arc::new(ExplorerRuntimeServices::new());

        // 1) Compress single file -> alpha.zip, then compress again -> alpha (2).zip
        let (tx1, rx1) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_zip_compress(
                ZipCompressRequest {
                    sources: vec![alpha.to_string_lossy().to_string()],
                    target_dir: None,
                    archive_name: None,
                },
                move |ev| {
                    let _ = tx1.send(ev);
                },
            )
            .unwrap();
        let mut zip1_path = String::new();
        while let Ok(ev) = rx1.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "completed" {
                assert_eq!(ev.operation, "zip");
                zip1_path = ev.completed_paths[0].clone();
                break;
            }
        }
        assert!(zip1_path.ends_with("alpha.zip"));
        assert!(Path::new(&zip1_path).is_file());

        let (tx2, rx2) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_zip_compress(
                ZipCompressRequest {
                    sources: vec![alpha.to_string_lossy().to_string()],
                    target_dir: None,
                    archive_name: None,
                },
                move |ev| {
                    let _ = tx2.send(ev);
                },
            )
            .unwrap();
        let mut zip2_path = String::new();
        while let Ok(ev) = rx2.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "completed" {
                zip2_path = ev.completed_paths[0].clone();
                break;
            }
        }
        assert!(zip2_path.ends_with("alpha (2).zip"));

        // 2) Compress multi-select (file + folder with nested file & empty dir) -> parent folder name `src.zip`
        let (tx3, rx3) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_zip_compress(
                ZipCompressRequest {
                    sources: vec![
                        alpha.to_string_lossy().to_string(),
                        sub.to_string_lossy().to_string(),
                    ],
                    target_dir: None,
                    archive_name: None,
                },
                move |ev| {
                    let _ = tx3.send(ev);
                },
            )
            .unwrap();
        let mut bundle_zip = String::new();
        while let Ok(ev) = rx3.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "completed" {
                bundle_zip = ev.completed_paths[0].clone();
                break;
            }
        }
        assert!(bundle_zip.ends_with("src.zip"));

        // 3) Extract multi-entry flat archive (`src.zip`) into out_dir -> MUST create dedicated `src/` subfolder
        let (tx4, rx4) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_zip_extract(
                ZipExtractRequest {
                    archive_path: bundle_zip.clone(),
                    target_dir: Some(out_dir.to_string_lossy().to_string()),
                },
                move |ev| {
                    let _ = tx4.send(ev);
                },
            )
            .unwrap();
        let mut extracted_bundle_paths = Vec::new();
        while let Ok(ev) = rx4.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "completed" {
                assert_eq!(ev.operation, "unzip");
                extracted_bundle_paths = ev.completed_paths;
                break;
            }
        }
        assert_eq!(extracted_bundle_paths.len(), 1);
        assert!(
            !out_dir.join("alpha.txt").exists(),
            "loose archive files MUST NOT dump directly into parent directory"
        );
        let extracted_src_dir = out_dir.join("src");
        assert!(extracted_src_dir.is_dir());
        assert_eq!(
            fs::read_to_string(extracted_src_dir.join("alpha.txt")).unwrap(),
            "hello-obsidian-zip"
        );
        assert_eq!(
            fs::read_to_string(extracted_src_dir.join("sub").join("beta.md")).unwrap(),
            "# nested payload"
        );
        assert!(extracted_src_dir.join("sub").join("empty_sub").is_dir());

        // 4) Single loose-file archive (`alpha.zip`) extracts into `alpha/`, and re-extract deduplicates to `alpha (2)/`
        let (tx5, rx5) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_zip_extract(
                ZipExtractRequest {
                    archive_path: zip1_path.clone(),
                    target_dir: Some(out_dir.to_string_lossy().to_string()),
                },
                move |ev| {
                    let _ = tx5.send(ev);
                },
            )
            .unwrap();
        let mut first_alpha_paths = Vec::new();
        while let Ok(ev) = rx5.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "completed" {
                first_alpha_paths = ev.completed_paths;
                break;
            }
        }
        assert_eq!(first_alpha_paths.len(), 1);
        assert!(out_dir.join("alpha").join("alpha.txt").is_file());
        assert!(!out_dir.join("alpha.txt").exists());

        let (tx5b, rx5b) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_zip_extract(
                ZipExtractRequest {
                    archive_path: zip1_path.clone(),
                    target_dir: Some(out_dir.to_string_lossy().to_string()),
                },
                move |ev| {
                    let _ = tx5b.send(ev);
                },
            )
            .unwrap();
        let mut second_alpha_paths = Vec::new();
        while let Ok(ev) = rx5b.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "completed" {
                second_alpha_paths = ev.completed_paths;
                break;
            }
        }
        assert_eq!(second_alpha_paths.len(), 1);
        assert!(second_alpha_paths[0].ends_with("alpha (2)"));
        assert!(out_dir.join("alpha (2)").join("alpha.txt").is_file());

        // 4b) Intra-archive duplicate entry inside a single ZIP still resolves conflicts via keep_both without deadlock
        let dup_zip = root.join("dup_inside.zip");
        {
            let zf = fs::File::create(&dup_zip).unwrap();
            let mut writer = zip::ZipWriter::new(zf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.start_file("same.txt", opts).unwrap();
            writer.write_all(b"first").unwrap();
            writer.start_file("SAME.TXT", opts).unwrap();
            writer.write_all(b"second").unwrap();
            writer.finish().unwrap();
        }
        let svc_cb = Arc::clone(&services);
        let (tx5c, rx5c) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_zip_extract(
                ZipExtractRequest {
                    archive_path: dup_zip.to_string_lossy().to_string(),
                    target_dir: Some(out_dir.to_string_lossy().to_string()),
                },
                move |ev| {
                    if ev.status == "conflict" {
                        svc_cb
                            .transfers
                            .resolve_conflict(&ev.job_id, "keep_both", false)
                            .unwrap();
                    }
                    let _ = tx5c.send(ev);
                },
            )
            .unwrap();
        let mut saw_conflict = false;
        let mut completed_conflict = false;
        while let Ok(ev) = rx5c.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "conflict" {
                saw_conflict = true;
            } else if ev.status == "completed" {
                completed_conflict = true;
                break;
            }
        }
        assert!(saw_conflict);
        assert!(completed_conflict);
        assert!(out_dir.join("dup_inside").join("same.txt").is_file());
        assert!(out_dir.join("dup_inside").join("same (2).txt").is_file());

        // 5) Corrupt non-ZIP file is rejected cleanly
        let bad_file = root.join("corrupt.zip");
        fs::write(&bad_file, b"not-a-valid-zip-header").unwrap();
        assert!(services
            .transfers
            .start_zip_extract(
                ZipExtractRequest {
                    archive_path: bad_file.to_string_lossy().to_string(),
                    target_dir: Some(out_dir.to_string_lossy().to_string()),
                },
                |_| {}
            )
            .is_err());

        // 6) Virtual URIs & drive roots rejected upfront
        assert!(services
            .transfers
            .start_zip_compress(
                ZipCompressRequest {
                    sources: vec![VIRTUAL_RECENT_URI.to_string()],
                    target_dir: None,
                    archive_name: None,
                },
                |_| {}
            )
            .is_err());
        assert!(services
            .transfers
            .start_zip_compress(
                ZipCompressRequest {
                    sources: vec![r"C:\".to_string()],
                    target_dir: None,
                    archive_name: None,
                },
                |_| {}
            )
            .is_err());
        assert!(fs_run_as_admin(VIRTUAL_RECENT_URI).is_err());
        assert!(fs_run_as_admin(&alpha.to_string_lossy()).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story24_verb_filtering_mui_parsing_and_executable_classifier() {
        assert!(is_executable_or_script_path("app.exe"));
        assert!(is_executable_or_script_path("setup.MSI"));
        assert!(is_executable_or_script_path("build.ps1"));
        assert!(is_executable_or_script_path("run.bat"));
        assert!(is_executable_or_script_path("run.cmd"));
        assert!(is_executable_or_script_path("launcher.lnk"));
        assert!(!is_executable_or_script_path("readme.md"));
        assert!(!is_executable_or_script_path("archive.zip"));

        assert_eq!(parse_mui_verb_label("&Open with &Code"), "Open with Code");
        assert_eq!(parse_mui_verb_label("Edit && View"), "Edit & View");

        // Built-in duplicated verbs must be filtered out
        assert!(!filter_shell_verb_candidate("Открыть", Some("open")));
        assert!(!filter_shell_verb_candidate("Copy", Some("copy")));
        assert!(!filter_shell_verb_candidate("Свойства", Some("properties")));
        assert!(!filter_shell_verb_candidate("Извлечь все…", Some("extract")));
        assert!(!filter_shell_verb_candidate("Закрепить на панели задач", None));

        // Third-party verbs (PDFelement, 7-Zip, Git Bash Here) pass through
        assert!(filter_shell_verb_candidate(
            "Редактировать в Wondershare PDFelement",
            Some("pdfelement.edit")
        ));
        assert!(filter_shell_verb_candidate("7-Zip", Some("7zip")));
        assert!(filter_shell_verb_candidate("Git Bash Here", Some("git_shell")));
    }

    #[test]
    fn story24_reparse_guard_dot_zip_entry_and_registry_command_parser() {
        // 1) Reparse guard skips directories (junction loops) ONLY, never regular OneDrive Files On-Demand
        assert!(!should_skip_zip_reparse_entry(false, WIN_FILE_ATTRIBUTE_REPARSE_POINT));
        assert!(should_skip_zip_reparse_entry(true, WIN_FILE_ATTRIBUTE_REPARSE_POINT));
        assert!(!should_skip_zip_reparse_entry(true, 0));

        // Guard against producing empty archive when all sources are skipped
        let root = unique_test_dir("story24_review_fixes");
        let f = root.join("skipme.zip");
        fs::write(&f, b"x").unwrap();
        let f_norm = normalize_windows_path(&f.to_string_lossy()).unwrap();
        assert!(collect_zip_compress_plan(&[f_norm.clone()], &[f_norm.to_lowercase()]).is_err());

        // 2) Standard ZIP archive containing standalone "./" root directory entry extracts cleanly
        let dot_zip = root.join("with_dot.zip");
        let dot_out = root.join("dot_out");
        fs::create_dir_all(&dot_out).unwrap();
        {
            let zf = fs::File::create(&dot_zip).unwrap();
            let mut writer = zip::ZipWriter::new(zf);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.add_directory("./", opts).unwrap();
            writer.start_file("./nested/ok.txt", opts).unwrap();
            writer.write_all(b"dot-entry-ok").unwrap();
            writer.finish().unwrap();
        }
        let services = ExplorerRuntimeServices::new();
        let (tx, rx) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_zip_extract(
                ZipExtractRequest {
                    archive_path: dot_zip.to_string_lossy().to_string(),
                    target_dir: Some(dot_out.to_string_lossy().to_string()),
                },
                move |ev| {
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
        assert!(completed, "ZIP containing standalone './' root dir entry must extract cleanly");
        assert_eq!(
            fs::read_to_string(dot_out.join("nested").join("ok.txt")).unwrap(),
            "dot-entry-ok"
        );

        // 3) parse_registry_command_line handles unquoted spaced exes, spaced targets, env vars, and literal %V/%L paths
        let (exe1, args1) = parse_registry_command_line(
            r"C:\Program Files\Git\git-bash.exe --cd=%V",
            r"D:\My Projects\App 2",
        )
        .unwrap();
        assert_eq!(exe1, r"C:\Program Files\Git\git-bash.exe");
        assert_eq!(args1, r#"--cd="D:\My Projects\App 2""#);

        let (exe2, args2) = parse_registry_command_line(
            r#""C:\Program Files\App\tool.exe" --open "%1" --log "%L""#,
            r"D:\Work\100%V_%L\report 1.pdf",
        )
        .unwrap();
        assert_eq!(exe2, r"C:\Program Files\App\tool.exe");
        assert_eq!(
            args2,
            r#"--open "D:\Work\100%V_%L\report 1.pdf" --log "D:\Work\100%V_%L\report 1.pdf""#
        );

        let (exe3, args3) = parse_registry_command_line(
            r"%SystemRoot%\System32\notepad.exe %1",
            r"C:\Temp\my file.txt",
        )
        .unwrap();
        assert!(exe3.to_ascii_lowercase().ends_with(r"\system32\notepad.exe"));
        assert!(!exe3.contains("%SystemRoot%"));
        assert_eq!(args3, r#""C:\Temp\my file.txt""#);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story25_quicklook_token_store_csprng_lru_eviction_and_revocation() {
        let mut store = QuickLookTokenStore::new(PRISMQL_MAX_ACTIVE_TOKENS);
        assert_eq!(PRISMQL_MAX_ACTIVE_TOKENS, 8);
        assert!(store.is_empty());

        let mut tokens = Vec::new();
        for i in 0..10 {
            let tok = store
                .mint(
                    format!(r"C:\tmp\media_{i}.png"),
                    "image",
                    "image/png",
                    1024 + i as u64,
                )
                .expect("CSPRNG mint must succeed");
            assert_eq!(tok.len(), 22, "128-bit base64url no-pad token must be 22 chars");
            assert!(
                extract_prismql_token_from_uri_path(&format!("/{tok}")).is_some(),
                "minted token must satisfy strict URI token syntax"
            );
            assert!(!tokens.contains(&tok), "CSPRNG tokens must be unique");
            tokens.push(tok);
        }

        // Bounded at max = 8 active tokens; oldest 2 evicted
        assert_eq!(store.len(), 8);
        assert!(store.resolve(&tokens[0]).is_none());
        assert!(store.resolve(&tokens[1]).is_none());
        for tok in &tokens[2..] {
            assert!(store.resolve(tok).is_some());
        }

        // Targeted single-token revocation
        store.revoke(Some(&tokens[2]));
        assert!(store.resolve(&tokens[2]).is_none());
        assert_eq!(store.len(), 7);

        // Full revocation
        store.revoke(None);
        assert!(store.is_empty());

        // ExplorerRuntimeServices::suspend_all clears active QuickLook tokens immediately
        let root = unique_test_dir("story25_tokens");
        let img = root.join("sample.png");
        fs::write(&img, b"\x89PNG\r\n\x1a\n1234").unwrap();
        let services = ExplorerRuntimeServices::new();
        let session = services.quicklook_open(&img.to_string_lossy()).unwrap();
        let tok = session.token.clone().expect("image must mint token");
        assert_eq!(
            session.url.as_deref(),
            Some(format!("http://prismql.localhost/{tok}").as_str())
        );
        assert_eq!(services.quicklook_active_token_count(), 1);
        services.suspend_all();
        assert_eq!(services.quicklook_active_token_count(), 0);
        let after_hide =
            services.handle_prismql_request("GET", &format!("/{tok}"), None, Some("http://tauri.localhost"));
        assert_eq!(after_hide.status, 404);
        // While suspended (after SW_HIDE), quicklook_open must fail and mint 0 tokens
        assert!(
            services.quicklook_open(&img.to_string_lossy()).is_err(),
            "quicklook_open must reject while ExplorerRuntimeServices is suspended"
        );
        assert_eq!(
            services.quicklook_active_token_count(),
            0,
            "quicklook_open must mint 0 tokens while suspended"
        );
        services.resume();
        let after_resume = services.quicklook_open(&img.to_string_lossy()).unwrap();
        assert!(after_resume.token.is_some());
        assert_eq!(services.quicklook_active_token_count(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story25_prismql_security_raw_paths_traversal_cors_and_svg_sandbox() {
        // Strict URI token extractor rejects raw paths, traversal, encoding, nested slashes
        for bad in [
            "",
            "/",
            "/short",
            "/C:\\Windows\\win.ini",
            "/../secret_token_123456",
            "/..%2fsecret_token_123456",
            "/valid_token_123456/nested",
            "/token.with.dot.123456",
            "/token with spaces 1234",
        ] {
            assert!(
                extract_prismql_token_from_uri_path(bad).is_none(),
                "must reject unsafe prismql URI path `{bad}`"
            );
        }

        // Scoped CORS origin resolution never returns '*'
        assert_eq!(
            resolve_prismql_cors_origin(Some("http://tauri.localhost")),
            "http://tauri.localhost"
        );
        assert_eq!(
            resolve_prismql_cors_origin(Some("http://localhost:1420")),
            "http://localhost:1420"
        );
        assert_ne!(resolve_prismql_cors_origin(Some("https://evil.example")), "*");
        assert_ne!(
            resolve_prismql_cors_origin(Some("https://evil.example")),
            "https://evil.example"
        );

        let root = unique_test_dir("story25_security");
        let svg = root.join("icon.svg");
        fs::write(&svg, br#"<svg xmlns="http://www.w3.org/2000/svg"></svg>"#).unwrap();

        let services = ExplorerRuntimeServices::new();
        let sess = services.quicklook_open(&svg.to_string_lossy()).unwrap();
        assert_eq!(sess.kind, "image");
        assert_eq!(sess.mime, "image/svg+xml");
        let tok = sess.token.as_ref().unwrap();

        // OPTIONS preflight returns 204 with explicit scoped CORS
        let opt = services.handle_prismql_request(
            "OPTIONS",
            &format!("/{tok}"),
            None,
            Some("http://tauri.localhost"),
        );
        assert_eq!(opt.status, 204);
        assert_eq!(opt.header("Access-Control-Allow-Origin"), Some("http://tauri.localhost"));
        assert_eq!(opt.header("X-Content-Type-Options"), Some("nosniff"));

        // SVG GET includes Content-Security-Policy: sandbox + nosniff + no-store
        let res = services.handle_prismql_request(
            "GET",
            &format!("/{tok}"),
            None,
            Some("http://tauri.localhost"),
        );
        assert_eq!(res.status, 200);
        assert_eq!(res.header("Content-Type"), Some("image/svg+xml"));
        assert_eq!(res.header("Content-Security-Policy"), Some("sandbox"));
        assert_eq!(res.header("X-Content-Type-Options"), Some("nosniff"));
        assert_eq!(res.header("Cache-Control"), Some("no-store"));
        assert_eq!(res.header("Accept-Ranges"), Some("bytes"));

        // Raw filesystem path request always 404s cleanly
        let raw_path_res = services.handle_prismql_request(
            "GET",
            &format!("/{}", svg.to_string_lossy()),
            None,
            Some("http://tauri.localhost"),
        );
        assert_eq!(raw_path_res.status, 404);
        assert_eq!(raw_path_res.header("X-Content-Type-Options"), Some("nosniff"));
        assert!(raw_path_res.body.is_empty());

        // Unsupported method returns 405
        let post_res = services.handle_prismql_request("POST", &format!("/{tok}"), None, None);
        assert_eq!(post_res.status, 405);

        // Revoking via quicklook_close makes subsequent request 404
        services.quicklook_close(Some(tok));
        let revoked_res = services.handle_prismql_request("GET", &format!("/{tok}"), None, None);
        assert_eq!(revoked_res.status, 404);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story25_prismql_bounded_range_streaming_and_non_locking_access() {
        // Pure RFC 9110 Range parser tests including 20 GiB open-ended cap <= 2 MiB
        let twenty_gib = 20u64 * 1024 * 1024 * 1024;
        assert_eq!(
            parse_single_http_range("bytes=0-", twenty_gib, PRISMQL_MAX_RANGE_CHUNK),
            Ok((0, PRISMQL_MAX_RANGE_CHUNK - 1))
        );
        assert_eq!(
            parse_single_http_range("bytes=1024-2047", 10_000, PRISMQL_MAX_RANGE_CHUNK),
            Ok((1024, 2047))
        );
        assert_eq!(
            parse_single_http_range("bytes=-512", 10_000, PRISMQL_MAX_RANGE_CHUNK),
            Ok((9_488, 9_999))
        );
        assert_eq!(
            parse_single_http_range("bytes=999999999-", 10_000, PRISMQL_MAX_RANGE_CHUNK),
            Err(HttpRangeError::Unsatisfiable)
        );
        assert_eq!(
            parse_single_http_range("bytes=0-10, 20-30", 10_000, PRISMQL_MAX_RANGE_CHUNK),
            Err(HttpRangeError::Malformed)
        );

        let root = unique_test_dir("story25_range");
        // Create a 2.5 MiB deterministic video payload to exercise the 2 MiB hard chunk cap
        let media_size: usize = (PRISMQL_MAX_RANGE_CHUNK as usize) + 512 * 1024;
        let mut payload = vec![0u8; media_size];
        for (idx, b) in payload.iter_mut().enumerate() {
            *b = (idx % 251) as u8;
        }
        let video_path = root.join("clip.mp4");
        fs::write(&video_path, &payload).unwrap();

        let services = ExplorerRuntimeServices::new();
        let sess = services.quicklook_open(&video_path.to_string_lossy()).unwrap();
        assert_eq!(sess.kind, "video");
        assert_eq!(sess.mime, "video/mp4");
        let tok = sess.token.as_ref().unwrap();
        let uri = format!("/{tok}");

        // HEAD returns 200 + full Content-Length + empty body
        let head = services.handle_prismql_request("HEAD", &uri, None, Some("http://tauri.localhost"));
        assert_eq!(head.status, 200);
        assert_eq!(head.header("Accept-Ranges"), Some("bytes"));
        assert_eq!(head.header("Content-Length"), Some(media_size.to_string().as_str()));
        assert!(head.body.is_empty());

        // Open-ended Range: bytes=0- clamps strictly to <= 2 MiB
        let open_r = services.handle_prismql_request(
            "GET",
            &uri,
            Some("bytes=0-"),
            Some("http://tauri.localhost"),
        );
        assert_eq!(open_r.status, 206);
        assert_eq!(open_r.body.len() as u64, PRISMQL_MAX_RANGE_CHUNK);
        assert_eq!(
            open_r.header("Content-Range"),
            Some(format!("bytes 0-{}/{media_size}", PRISMQL_MAX_RANGE_CHUNK - 1).as_str())
        );
        assert_eq!(open_r.body.as_slice(), &payload[..PRISMQL_MAX_RANGE_CHUNK as usize]);

        // Bounded Range: bytes=1024-2047
        let mid_r = services.handle_prismql_request(
            "GET",
            &uri,
            Some("bytes=1024-2047"),
            Some("http://tauri.localhost"),
        );
        assert_eq!(mid_r.status, 206);
        assert_eq!(mid_r.body.len(), 1024);
        assert_eq!(mid_r.body.as_slice(), &payload[1024..=2047]);

        // Suffix Range: bytes=-512
        let suf_r = services.handle_prismql_request(
            "GET",
            &uri,
            Some("bytes=-512"),
            Some("http://tauri.localhost"),
        );
        assert_eq!(suf_r.status, 206);
        assert_eq!(suf_r.body.len(), 512);
        assert_eq!(suf_r.body.as_slice(), &payload[media_size - 512..]);

        // Out-of-bounds Range -> 416 with bytes */<total>
        let oob = services.handle_prismql_request(
            "GET",
            &uri,
            Some("bytes=999999999-"),
            Some("http://tauri.localhost"),
        );
        assert_eq!(oob.status, 416);
        assert_eq!(
            oob.header("Content-Range"),
            Some(format!("bytes */{media_size}").as_str())
        );

        // Un-ranged GET on > 2 MiB video returns 206 capped at <= 2 MiB (no full-RAM buffering)
        let unranged = services.handle_prismql_request("GET", &uri, None, None);
        assert_eq!(unranged.status, 206);
        assert_eq!(unranged.body.len() as u64, PRISMQL_MAX_RANGE_CHUNK);

        // Non-locking access: keep a non-locking handle open while renaming the file on disk
        let hold = open_file_non_locking(&video_path).unwrap();
        let renamed = root.join("clip_renamed.mp4");
        fs::rename(&video_path, &renamed)
            .expect("WIN_FILE_SHARE_ALL must permit concurrent rename while previewing");
        drop(hold);

        // Original path now missing -> prismql returns clean 404
        let gone = services.handle_prismql_request("GET", &uri, Some("bytes=0-15"), None);
        assert_eq!(gone.status, 404);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story25_quicklook_text_truncation_binary_demotion_and_sha256_reuse() {
        let root = unique_test_dir("story25_text_and_meta");

        // 1) Large UTF-8 file (> 2 MiB) with 2-byte Cyrillic chars straddling 2 MiB boundary
        let big_rs = root.join("big.rs");
        let mut big_bytes = Vec::with_capacity(PRISMQL_TEXT_MAX_BYTES + 2048);
        // Push 1 ASCII byte so every 2-byte 'Ж' (0xD0 0x96) straddles even boundary 2_097_152
        big_bytes.push(b'/');
        while big_bytes.len() < PRISMQL_TEXT_MAX_BYTES + 1024 {
            big_bytes.extend_from_slice("Ж".as_bytes());
        }
        fs::write(&big_rs, &big_bytes).unwrap();

        let services = ExplorerRuntimeServices::new();
        let big_sess = services.quicklook_open(&big_rs.to_string_lossy()).unwrap();
        assert_eq!(big_sess.kind, "text");
        assert_eq!(big_sess.language.as_deref(), Some("rust"));
        assert!(big_sess.text_truncated, "> 2 MiB text must flag text_truncated");
        assert!(big_sess.text_bytes_read <= PRISMQL_TEXT_MAX_BYTES as u64);
        assert!(big_sess.text_bytes_read >= (PRISMQL_TEXT_MAX_BYTES as u64) - 4);
        assert!(big_sess.token.is_none());
        let txt = big_sess.text_content.as_deref().unwrap();
        assert!(txt.starts_with("/Ж"));

        // 2) Binary / NUL-byte file disguised with .txt extension demotes cleanly to binary
        let fake_txt = root.join("fake.txt");
        fs::write(&fake_txt, b"header\0\x01\x02\x03binarypayload").unwrap();
        let fake_sess = services.quicklook_open(&fake_txt.to_string_lossy()).unwrap();
        assert_eq!(fake_sess.kind, "binary");
        assert!(fake_sess.text_content.is_none());

        // 3) Reuses Story 2.2 cached SHA-256 without recomputation
        let bin_file = root.join("app.bin");
        fs::write(&bin_file, b"obsidian-binary-payload").unwrap();
        let sha = services
            .compute_file_sha256(&bin_file.to_string_lossy(), None)
            .unwrap();
        let bin_sess = services.quicklook_open(&bin_file.to_string_lossy()).unwrap();
        assert_eq!(bin_sess.kind, "binary");
        assert_eq!(
            bin_sess.cached_sha256.as_ref().map(|s| s.hash.as_str()),
            Some(sha.hash.as_str())
        );

        // 4) Folder & virtual URI summaries
        let folder_sess = services.quicklook_open(&root.to_string_lossy()).unwrap();
        assert_eq!(folder_sess.kind, "folder");
        assert_eq!(folder_sess.direct_child_count, Some(3));
        assert!(!folder_sess.is_virtual);

        let virt_sess = services.quicklook_open(VIRTUAL_TRASH_URI).unwrap();
        assert_eq!(virt_sess.kind, "folder");
        assert!(virt_sess.is_virtual);
        assert!(virt_sess.token.is_none());
        assert!(virt_sess.cached_sha256.is_none());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn story26_compute_transfer_speed_eta_handles_zero_tiny_normal_and_done() {
        // Zero or <= 5ms active duration or zero transferred bytes yield (0, None)
        assert_eq!(compute_transfer_speed_eta(0, 10_000, Duration::from_secs(2)), (0, None));
        assert_eq!(compute_transfer_speed_eta(1024, 10_000, Duration::ZERO), (0, None));
        assert_eq!(
            compute_transfer_speed_eta(1024, 10_000, Duration::from_millis(5)),
            (0, None)
        );
        // Sub-1 byte/sec truncates to 0 speed -> (0, None) without divide-by-zero
        assert_eq!(
            compute_transfer_speed_eta(1, 10_000, Duration::from_secs(10)),
            (0, None)
        );
        // Exact division: 500 B in 1s with 500 B remaining -> 500 B/s, ETA 1s
        assert_eq!(
            compute_transfer_speed_eta(500, 1000, Duration::from_secs(1)),
            (500, Some(1))
        );
        // Ceiling division: 500 B in 1s with 501 B remaining -> 500 B/s, ETA 2s
        assert_eq!(
            compute_transfer_speed_eta(500, 1001, Duration::from_secs(1)),
            (500, Some(2))
        );
        // Completed or over-transferred bytes saturate remaining to 0 -> ETA 0s
        assert_eq!(
            compute_transfer_speed_eta(2048, 2048, Duration::from_secs(2)),
            (1024, Some(0))
        );
        assert_eq!(
            compute_transfer_speed_eta(4096, 2048, Duration::from_secs(2)),
            (2048, Some(0))
        );
    }

    #[test]
    fn external_url_validation_and_mdx_mkd_markdown_detection() {
        assert_eq!(
            validate_external_url("https://prismbar.dev/docs?a=1#top").unwrap(),
            "https://prismbar.dev/docs?a=1#top"
        );
        assert_eq!(
            validate_external_url("http://localhost:5173").unwrap(),
            "http://localhost:5173"
        );
        assert_eq!(
            validate_external_url("mailto:team@example.com").unwrap(),
            "mailto:team@example.com"
        );
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("file:///C:/Windows/win.ini").is_err());
        assert!(validate_external_url("https://example.com\n--evil").is_err());
        assert!(validate_external_url("https://example.com\"foo").is_err());
        assert!(validate_external_url("   ").is_err());

        assert_eq!(classify_quicklook_kind_and_mime(false, "mdx", "guide.mdx").0, "text");
        assert_eq!(classify_quicklook_kind_and_mime(false, "mkd", "guide.mkd").0, "text");
        assert_eq!(detect_code_language("mdx", "guide.mdx"), "markdown");
        assert_eq!(detect_code_language("mkd", "guide.mkd"), "markdown");
    }

    #[test]
    fn archive_extract_folder_stem_and_smart_single_root_plan() {
        // Stem parsing handles compound & single extensions + invalid/reserved names
        assert_eq!(archive_extract_folder_stem("downloads.zip"), "downloads");
        assert_eq!(archive_extract_folder_stem("backup.tar.gz"), "backup");
        assert_eq!(archive_extract_folder_stem("backup.TAR.BZ2"), "backup");
        assert_eq!(archive_extract_folder_stem("release.2026.tar.xz"), "release.2026");
        assert_eq!(archive_extract_folder_stem("pack.7z"), "pack");
        assert_eq!(archive_extract_folder_stem("mod.rar"), "mod");
        assert_eq!(archive_extract_folder_stem("CON.zip"), "Архив");
        assert_eq!(archive_extract_folder_stem(".zip"), "Архив");

        // Flat multi-file archive -> dedicated stem subfolder, no unwrap
        let flat = plan_archive_extract_layout(
            "photos.zip",
            &[
                (Some(PathBuf::from("a.png")), false),
                (Some(PathBuf::from("b.png")), false),
            ],
        );
        assert_eq!(flat.desired_folder_name, "photos");
        assert_eq!(flat.strip_single_root, None);
        assert!(!flat.skip_macosx);

        // Single loose file -> MUST still create subfolder (never dump loose file into parent)
        let single_file = plan_archive_extract_layout(
            "notes.zip",
            &[(Some(PathBuf::from("readme.txt")), false)],
        );
        assert_eq!(single_file.desired_folder_name, "notes");
        assert_eq!(single_file.strip_single_root, None);

        // Single top-level folder -> smart unwrap to avoid `foo/foo/` double-nesting
        let wrapped = plan_archive_extract_layout(
            "bundle.zip",
            &[
                (Some(PathBuf::from("my-app")), true),
                (Some(PathBuf::from("my-app").join("index.html")), false),
                (Some(PathBuf::from("my-app").join("assets").join("logo.svg")), false),
            ],
        );
        assert_eq!(wrapped.desired_folder_name, "my-app");
        assert_eq!(wrapped.strip_single_root.as_deref(), Some("my-app"));
        assert!(!wrapped.skip_macosx);

        // Single top-level folder + macOS `__MACOSX` sidecar -> unwrap and skip `__MACOSX`
        let with_macosx = plan_archive_extract_layout(
            "mac_bundle.zip",
            &[
                (Some(PathBuf::from("AppDir").join("run.exe")), false),
                (Some(PathBuf::from("__MACOSX").join("AppDir").join("._run.exe")), false),
            ],
        );
        assert_eq!(with_macosx.desired_folder_name, "AppDir");
        assert_eq!(with_macosx.strip_single_root.as_deref(), Some("AppDir"));
        assert!(with_macosx.skip_macosx);

        // Multiple top-level folders -> dedicated stem subfolder
        let multi_dir = plan_archive_extract_layout(
            "multi.zip",
            &[
                (Some(PathBuf::from("dirA").join("a.txt")), false),
                (Some(PathBuf::from("dirB").join("b.txt")), false),
            ],
        );
        assert_eq!(multi_dir.desired_folder_name, "multi");
        assert_eq!(multi_dir.strip_single_root, None);
    }

    #[test]
    fn archive_extract_smart_unwrap_dedup_macosx_and_tar_gz() {
        let root = unique_test_dir("archive_smart_extract");
        let downloads = root.join("Downloads");
        fs::create_dir_all(&downloads).unwrap();

        // 1) ZIP with single root folder + `__MACOSX` sidecar -> extracts to `Downloads\MyApp\...` (no double nesting, no `__MACOSX`)
        let wrapped_zip = downloads.join("MyApp-v2.zip");
        {
            let f = fs::File::create(&wrapped_zip).unwrap();
            let mut w = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            w.add_directory("MyApp/", opts).unwrap();
            w.start_file("MyApp/app.txt", opts).unwrap();
            w.write_all(b"v2-payload").unwrap();
            w.start_file("__MACOSX/MyApp/._app.txt", opts).unwrap();
            w.write_all(b"mac-fork").unwrap();
            w.finish().unwrap();
        }

        let services = ExplorerRuntimeServices::new();
        let (tx1, rx1) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_zip_extract(
                ZipExtractRequest {
                    archive_path: wrapped_zip.to_string_lossy().to_string(),
                    target_dir: None,
                },
                move |ev| {
                    let _ = tx1.send(ev);
                },
            )
            .unwrap();
        let mut first_completed = Vec::new();
        while let Ok(ev) = rx1.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "completed" {
                first_completed = ev.completed_paths;
                break;
            }
        }
        assert_eq!(first_completed.len(), 1);
        assert!(first_completed[0].ends_with("MyApp"));
        assert_eq!(
            fs::read_to_string(downloads.join("MyApp").join("app.txt")).unwrap(),
            "v2-payload"
        );
        assert!(
            !downloads.join("MyApp").join("MyApp").exists(),
            "smart unwrap MUST NOT double-nest MyApp/MyApp"
        );
        assert!(
            !downloads.join("__MACOSX").exists(),
            "__MACOSX sidecar MUST NOT litter Downloads"
        );

        // 2) Extracting the same single-root archive again deduplicates to `MyApp (2)` without double-nesting
        let (tx2, rx2) = mpsc::channel::<TransferProgressEvent>();
        services
            .transfers
            .start_zip_extract(
                ZipExtractRequest {
                    archive_path: wrapped_zip.to_string_lossy().to_string(),
                    target_dir: None,
                },
                move |ev| {
                    let _ = tx2.send(ev);
                },
            )
            .unwrap();
        let mut second_completed = Vec::new();
        while let Ok(ev) = rx2.recv_timeout(Duration::from_secs(5)) {
            if ev.status == "completed" {
                second_completed = ev.completed_paths;
                break;
            }
        }
        assert_eq!(second_completed.len(), 1);
        assert!(second_completed[0].ends_with("MyApp (2)"));
        assert_eq!(
            fs::read_to_string(downloads.join("MyApp (2)").join("app.txt")).unwrap(),
            "v2-payload"
        );
        assert!(!downloads.join("MyApp (2)").join("MyApp").exists());

        // 3) `.tar.gz` with loose files -> creates `tar_pack/` folder cleanly (via built-in Windows tar.exe)
        let tar_src = root.join("tar_src");
        fs::create_dir_all(&tar_src).unwrap();
        fs::write(tar_src.join("one.txt"), "1").unwrap();
        fs::write(tar_src.join("two.txt"), "2").unwrap();
        let tar_gz = downloads.join("tar_pack.tar.gz");
        let tar_exe = resolve_windows_tar_exe();
        let created_tar = std::process::Command::new(&tar_exe)
            .arg("-czf")
            .arg(&tar_gz)
            .arg("-C")
            .arg(&tar_src)
            .arg("one.txt")
            .arg("two.txt")
            .creation_flags(0x0800_0000)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if created_tar {
            let (tx3, rx3) = mpsc::channel::<TransferProgressEvent>();
            services
                .transfers
                .start_zip_extract(
                    ZipExtractRequest {
                        archive_path: tar_gz.to_string_lossy().to_string(),
                        target_dir: None,
                    },
                    move |ev| {
                        let _ = tx3.send(ev);
                    },
                )
                .unwrap();
            let mut tar_completed = Vec::new();
            while let Ok(ev) = rx3.recv_timeout(Duration::from_secs(10)) {
                if ev.status == "completed" {
                    tar_completed = ev.completed_paths;
                    break;
                }
            }
            assert_eq!(tar_completed.len(), 1);
            assert!(tar_completed[0].ends_with("tar_pack"));
            assert!(!downloads.join("one.txt").exists(), "tar.gz MUST NOT dump loose files into Downloads");
            assert_eq!(fs::read_to_string(downloads.join("tar_pack").join("one.txt")).unwrap(), "1");
            assert_eq!(fs::read_to_string(downloads.join("tar_pack").join("two.txt")).unwrap(), "2");
        }

        // 4) Raw tar listing Zip-Slip validation rejects traversal and absolute paths
        assert!(validate_raw_tar_listing_line("../evil.txt").is_err());
        assert!(validate_raw_tar_listing_line("sub/../../evil.txt").is_err());
        assert!(validate_raw_tar_listing_line("/etc/passwd").is_err());
        assert!(validate_raw_tar_listing_line(r"C:\Windows\win.ini").is_err());
        assert!(validate_raw_tar_listing_line("safe/sub/file.txt").is_ok());

        let _ = fs::remove_dir_all(&root);
    }
}
