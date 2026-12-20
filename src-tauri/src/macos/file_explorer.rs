use base64::Engine;
use ignore::WalkState;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use sysinfo::Disks;

use crate::macos::bridge_ffi;

pub const THUMBNAIL_CACHE_CAPACITY: usize = 256;
pub const MAX_THUMBNAIL_BATCH: usize = 48;
pub const MIN_THUMBNAIL_SIZE: u32 = 16;
pub const MAX_THUMBNAIL_SIZE: u32 = 128;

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

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ThumbCacheKey {
    norm_path: String,
    modified_ms: u64,
    size: u32,
}

struct ThumbEntry {
    uri: String,
    last_used: u64,
}

struct ThumbnailLruCache {
    capacity: usize,
    tick: u64,
    entries: HashMap<ThumbCacheKey, ThumbEntry>,
}

impl ThumbnailLruCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            tick: 0,
            entries: HashMap::with_capacity(capacity.max(1)),
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn get(&mut self, key: &ThumbCacheKey) -> Option<String> {
        let now = self.next_tick();
        if let Some(entry) = self.entries.get_mut(key) {
            entry.last_used = now;
            return Some(entry.uri.clone());
        }
        None
    }

    fn put(&mut self, key: ThumbCacheKey, uri: String) {
        let now = self.next_tick();
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.uri = uri;
            entry.last_used = now;
            return;
        }
        while self.entries.len() >= self.capacity {
            let lru = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            if let Some(evict) = lru {
                self.entries.remove(&evict);
            } else {
                break;
            }
        }
        self.entries.insert(
            key,
            ThumbEntry {
                uri,
                last_used: now,
            },
        );
    }

    fn invalidate_path(&mut self, norm_path: &str) {
        self.entries.retain(|k, _| k.norm_path != norm_path);
    }
}

static THUMBNAIL_CACHE: OnceLock<Mutex<ThumbnailLruCache>> = OnceLock::new();

fn thumbnail_cache() -> &'static Mutex<ThumbnailLruCache> {
    THUMBNAIL_CACHE.get_or_init(|| Mutex::new(ThumbnailLruCache::new(THUMBNAIL_CACHE_CAPACITY)))
}

fn lock_unpoisoned<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn home_dir_string() -> String {
    dirs::home_dir()
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("/"))
        .to_string_lossy()
        .to_string()
}

/// Normalizes a POSIX path using an explicit `home_dir` (`~` / empty -> `home_dir`,
/// collapses `//`, resolves `.`/`..`, preserves `/` root, strips trailing `/`).
pub fn normalize_posix_path_with_home(raw: &str, home_dir: &str) -> Result<String, String> {
    if raw.contains('\0') || raw.contains('\r') || raw.contains('\n') {
        return Err("Путь содержит недопустимые управляющие символы".to_string());
    }
    let trimmed = raw.trim();
    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(trimmed)
        .trim();

    let expanded = if unquoted.is_empty() || unquoted == "~" {
        home_dir.to_string()
    } else if let Some(rest) = unquoted.strip_prefix("~/") {
        let base = home_dir.trim_end_matches('/');
        if base.is_empty() {
            format!("/{rest}")
        } else {
            format!("{base}/{rest}")
        }
    } else {
        unquoted.to_string()
    };

    if !expanded.starts_with('/') {
        return Err(format!("Путь должен быть абсолютным (начинаться с /): {raw}"));
    }

    let mut stack: Vec<&str> = Vec::new();
    for seg in expanded.split('/') {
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
        Ok("/".to_string())
    } else {
        Ok(format!("/{}", stack.join("/")))
    }
}

/// Normalizes a POSIX path (`~` or empty expands to `$HOME`).
pub fn normalize_posix_path(raw: &str) -> Result<String, String> {
    normalize_posix_path_with_home(raw, &home_dir_string())
}

/// Computes parent directory path for a normalized POSIX path (`/` -> `None`).
pub fn compute_posix_parent_path(norm: &str) -> Option<String> {
    let trimmed = norm.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return None;
    }
    let idx = trimmed.rfind('/')?;
    if idx == 0 {
        Some("/".to_string())
    } else {
        Some(trimmed[..idx].to_string())
    }
}

/// Builds clickable breadcrumbs starting with `{ name: "Mac", path: "/" }`.
pub fn build_posix_breadcrumbs(norm: &str) -> Vec<BreadcrumbPart> {
    let mut out = vec![BreadcrumbPart {
        name: "Mac".to_string(),
        path: "/".to_string(),
    }];
    let trimmed = norm.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return out;
    }
    let mut acc = String::new();
    for seg in trimmed.trim_start_matches('/').split('/') {
        if seg.is_empty() {
            continue;
        }
        acc.push('/');
        acc.push_str(seg);
        out.push(BreadcrumbPart {
            name: seg.to_string(),
            path: acc.clone(),
        });
    }
    out
}

/// Validates a single POSIX file/folder name (forbids empty, `.`, `..`, `/`, NUL, control chars).
pub fn validate_posix_filename(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Имя не может быть пустым".to_string());
    }
    if trimmed == "." || trimmed == ".." {
        return Err("Недопустимое имя файла или папки".to_string());
    }
    if trimmed.len() > 255 {
        return Err("Имя слишком длинное (максимум 255 байт)".to_string());
    }
    for ch in trimmed.chars() {
        if ch == '/' || ch == '\0' || (ch as u32) < 0x20 {
            return Err("Имя содержит запрещённый символ".to_string());
        }
    }
    Ok(trimmed.to_string())
}

fn is_app_bundle_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".app")
}

/// Classifies an entry into `(category, has_preview)`.
pub fn classify_entry(is_dir: bool, ext: &str) -> (&'static str, bool) {
    if is_dir {
        return ("folder", false);
    }
    match ext {
        "app" => ("app", true),
        "pkg" | "command" | "workflow" => ("app", false),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "icns" | "svg" | "tif"
        | "tiff" | "heic" | "heif" | "avif" | "psd" | "raw" | "dng" | "cr2" | "nef" | "arw" => {
            ("image", true)
        }
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" => ("video", true),
        "flv" | "mpeg" | "mpg" | "m2ts" | "mts" | "3gp" => ("video", false),
        "mp3" | "wav" | "flac" | "ogg" | "aac" | "m4a" | "wma" | "opus" | "aiff" | "caf"
        | "m4r" | "mid" | "midi" => ("audio", false),
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "iso" | "dmg" | "tgz" => {
            ("archive", false)
        }
        "pdf" => ("document", true),
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "rtf"
        | "txt" | "md" | "csv" | "epub" | "djvu" | "pages" | "numbers" | "key" => {
            ("document", false)
        }
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "py" | "pyw" | "go" | "c" | "h"
        | "cpp" | "hpp" | "cc" | "cs" | "java" | "kt" | "kts" | "swift" | "m" | "mm" | "rb"
        | "php" | "html" | "htm" | "css" | "scss" | "sass" | "less" | "json" | "jsonc"
        | "toml" | "yaml" | "yml" | "xml" | "plist" | "sql" | "sh" | "bash" | "zsh" | "lua"
        | "r" | "dart" | "vue" | "svelte" | "zig" | "lock" | "ini" | "cfg" | "conf" | "env"
        | "gitignore" | "dockerfile" => ("code", false),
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

fn is_hidden_posix_name(name: &str) -> bool {
    name.starts_with('.') || name == "Icon\r"
}

fn build_file_entry(
    name: String,
    path: String,
    meta_opt: Option<&fs::Metadata>,
    fallback_is_dir: bool,
) -> FileEntry {
    let raw_is_dir = meta_opt.map(|m| m.is_dir()).unwrap_or(fallback_is_dir);
    let is_app_bundle = raw_is_dir && is_app_bundle_name(&name);
    // Treat macOS `.app` bundles as launchable items rather than traversable directories.
    let is_dir = raw_is_dir && !is_app_bundle;
    let is_hidden = is_hidden_posix_name(&name);
    let size_bytes = if raw_is_dir {
        0
    } else {
        meta_opt.map(|m| m.len()).unwrap_or(0)
    };
    let modified_ms = meta_opt.map(metadata_modified_ms).unwrap_or(0);
    let extension = if is_dir {
        String::new()
    } else if is_app_bundle {
        "app".to_string()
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

/// Enumerates `/` (`Mac` / `Macintosh HD`) and mounted `/Volumes/*` drives via `sysinfo::Disks`.
pub fn list_drives() -> Vec<DriveEntry> {
    let disks = Disks::new_with_refreshed_list();
    let mut seen_mounts = HashSet::new();
    let mut out = Vec::new();

    for disk in disks.list() {
        let mount = disk.mount_point().to_string_lossy().to_string();
        if mount == "/" {
            if seen_mounts.insert(mount) {
                out.push(DriveEntry {
                    letter: "Mac".to_string(),
                    path: "/".to_string(),
                    label: "Macintosh HD".to_string(),
                    total_bytes: disk.total_space(),
                    free_bytes: disk.available_space(),
                    drive_type: "fixed".to_string(),
                    is_removable: false,
                });
            }
            continue;
        }
        if let Some(vol_name) = mount.strip_prefix("/Volumes/") {
            if vol_name.is_empty() || vol_name.contains('/') {
                continue;
            }
            if seen_mounts.insert(mount.clone()) {
                let raw_name = disk.name().to_string_lossy().trim().to_string();
                let label = if raw_name.is_empty() || raw_name.starts_with("disk") {
                    vol_name.to_string()
                } else {
                    raw_name
                };
                let removable = disk.is_removable();
                out.push(DriveEntry {
                    letter: vol_name.to_string(),
                    path: mount,
                    label,
                    total_bytes: disk.total_space(),
                    free_bytes: disk.available_space(),
                    drive_type: if removable {
                        "removable".to_string()
                    } else {
                        "fixed".to_string()
                    },
                    is_removable: removable,
                });
            }
        }
    }

    out.sort_by(|a, b| {
        (a.path != "/")
            .cmp(&(b.path != "/"))
            .then_with(|| natural_cmp(&a.label, &b.label))
    });
    out
}

/// Lists standard existing macOS user roots (`Дом`, `Рабочий стол`, `Загрузки`, `Документы`, `Программы`, `iCloud Drive`).
pub fn list_quick_roots() -> Vec<QuickRoot> {
    let home = dirs::home_dir().or_else(|| std::env::var_os("HOME").map(PathBuf::from));
    let icloud = home
        .as_ref()
        .map(|h| h.join("Library/Mobile Documents/com~apple~CloudDocs"));

    let candidates = [
        ("home", "Дом", "home", home.clone()),
        (
            "desktop",
            "Рабочий стол",
            "desktop",
            dirs::desktop_dir().or_else(|| home.as_ref().map(|h| h.join("Desktop"))),
        ),
        (
            "downloads",
            "Загрузки",
            "downloads",
            dirs::download_dir().or_else(|| home.as_ref().map(|h| h.join("Downloads"))),
        ),
        (
            "documents",
            "Документы",
            "documents",
            dirs::document_dir().or_else(|| home.as_ref().map(|h| h.join("Documents"))),
        ),
        (
            "apps",
            "Программы",
            "apps",
            Some(PathBuf::from("/Applications")),
        ),
        ("cloud", "iCloud Drive", "cloud", icloud),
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
        let Ok(norm) = normalize_posix_path(&p.to_string_lossy()) else {
            continue;
        };
        if seen.insert(norm.clone()) {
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

fn list_virtual_recent(
    sort_by: Option<&str>,
    sort_dir: Option<&str>,
    show_hidden: bool,
) -> DirectoryListing {
    let home = dirs::home_dir().or_else(|| std::env::var_os("HOME").map(PathBuf::from));
    let roots = [
        dirs::desktop_dir().or_else(|| home.as_ref().map(|h| h.join("Desktop"))),
        dirs::download_dir().or_else(|| home.as_ref().map(|h| h.join("Downloads"))),
        dirs::document_dir().or_else(|| home.as_ref().map(|h| h.join("Documents"))),
    ];
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for root in roots.into_iter().flatten() {
        let Ok(read_iter) = fs::read_dir(&root) else {
            continue;
        };
        for item in read_iter.flatten() {
            let name = item.file_name().to_string_lossy().to_string();
            if name.is_empty() || name == "." || name == ".." {
                continue;
            }
            if !show_hidden && (is_hidden_posix_name(&name) || name == ".DS_Store") {
                continue;
            }
            let path_buf = item.path();
            let path_str = path_buf.to_string_lossy().to_string();
            if !seen.insert(path_str.clone()) {
                continue;
            }
            let meta_opt = fs::metadata(&path_buf)
                .ok()
                .or_else(|| fs::symlink_metadata(&path_buf).ok());
            let fallback_is_dir = item.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
            let built = build_file_entry(name, path_str, meta_opt.as_ref(), fallback_is_dir);
            if !built.is_dir {
                entries.push(built);
            }
        }
    }
    let eff_sort_by = sort_by.unwrap_or("date");
    let eff_sort_dir = sort_dir.unwrap_or("desc");
    sort_entries(&mut entries, Some(eff_sort_by), Some(eff_sort_dir));
    entries.truncate(120);
    let total_count = entries.len();
    DirectoryListing {
        current_path: "explorer://recent".to_string(),
        parent_path: None,
        breadcrumbs: vec![BreadcrumbPart {
            name: "Недавние".to_string(),
            path: "explorer://recent".to_string(),
        }],
        entries,
        total_count,
        drives: list_drives(),
        quick_roots: list_quick_roots(),
    }
}

fn list_virtual_trash(
    sort_by: Option<&str>,
    sort_dir: Option<&str>,
    show_hidden: bool,
) -> DirectoryListing {
    let home = dirs::home_dir().or_else(|| std::env::var_os("HOME").map(PathBuf::from));
    let mut entries = Vec::new();
    if let Some(trash_dir) = home.map(|h| h.join(".Trash")) {
        if let Ok(read_iter) = fs::read_dir(&trash_dir) {
            for item in read_iter.flatten() {
                let name = item.file_name().to_string_lossy().to_string();
                if name.is_empty() || name == "." || name == ".." {
                    continue;
                }
                if !show_hidden && name == ".DS_Store" {
                    continue;
                }
                let path_buf = item.path();
                let path_str = path_buf.to_string_lossy().to_string();
                let meta_opt = fs::symlink_metadata(&path_buf).ok();
                let fallback_is_dir = item.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
                entries.push(build_file_entry(
                    name,
                    path_str,
                    meta_opt.as_ref(),
                    fallback_is_dir,
                ));
            }
        }
    }
    sort_entries(&mut entries, sort_by, sort_dir);
    let total_count = entries.len();
    DirectoryListing {
        current_path: "explorer://trash".to_string(),
        parent_path: None,
        breadcrumbs: vec![BreadcrumbPart {
            name: "Корзина".to_string(),
            path: "explorer://trash".to_string(),
        }],
        entries,
        total_count,
        drives: list_drives(),
        quick_roots: list_quick_roots(),
    }
}

fn list_virtual_network(
    sort_by: Option<&str>,
    sort_dir: Option<&str>,
    show_hidden: bool,
) -> DirectoryListing {
    let mut entries = Vec::new();
    if let Ok(read_iter) = fs::read_dir("/Volumes") {
        for item in read_iter.flatten() {
            let name = item.file_name().to_string_lossy().to_string();
            if name.is_empty() || name == "." || name == ".." {
                continue;
            }
            if !show_hidden && (is_hidden_posix_name(&name) || name == ".DS_Store") {
                continue;
            }
            let path_buf = item.path();
            // Skip symlink pointing to root volume `/` so `/Volumes` shows mounted/network volumes cleanly.
            if let Ok(target) = fs::read_link(&path_buf) {
                if target == Path::new("/") {
                    continue;
                }
            }
            let path_str = path_buf.to_string_lossy().to_string();
            let meta_opt = fs::metadata(&path_buf)
                .ok()
                .or_else(|| fs::symlink_metadata(&path_buf).ok());
            entries.push(build_file_entry(name, path_str, meta_opt.as_ref(), true));
        }
    }
    sort_entries(&mut entries, sort_by, sort_dir);
    let total_count = entries.len();
    DirectoryListing {
        current_path: "explorer://network".to_string(),
        parent_path: None,
        breadcrumbs: vec![BreadcrumbPart {
            name: "Сеть".to_string(),
            path: "explorer://network".to_string(),
        }],
        entries,
        total_count,
        drives: list_drives(),
        quick_roots: list_quick_roots(),
    }
}

/// Lists entries for an explicit set of tagged POSIX paths, returning a virtual `DirectoryListing`.
pub fn list_entries_by_paths(
    paths: Vec<String>,
    sort_by: &str,
    sort_dir: &str,
    tag_label: &str,
    show_hidden: bool,
) -> DirectoryListing {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for raw in paths {
        let Ok(norm) = normalize_posix_path(&raw) else {
            continue;
        };
        if !seen.insert(norm.clone()) {
            continue;
        }
        let p = Path::new(&norm);
        if !p.exists() {
            continue;
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| norm.clone());
        if !show_hidden && is_hidden_posix_name(&name) {
            continue;
        }
        let meta_opt = fs::metadata(p).ok().or_else(|| fs::symlink_metadata(p).ok());
        let fallback_is_dir = meta_opt.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        entries.push(build_file_entry(
            name,
            norm,
            meta_opt.as_ref(),
            fallback_is_dir,
        ));
    }
    sort_entries(&mut entries, Some(sort_by), Some(sort_dir));
    let total_count = entries.len();
    let label = if tag_label.trim().is_empty() {
        "Тег".to_string()
    } else {
        tag_label.trim().to_string()
    };
    DirectoryListing {
        current_path: format!("tag:{}", label.to_lowercase()),
        parent_path: None,
        breadcrumbs: vec![BreadcrumbPart {
            name: label,
            path: "tag:active".to_string(),
        }],
        entries,
        total_count,
        drives: list_drives(),
        quick_roots: list_quick_roots(),
    }
}

/// Resolves an `open_location` request into `(directory_path, optional_select_file_path)` for
/// Obsidian Explorer on macOS. Preserves virtual `explorer://` / `tag:` URIs as-is, and maps
/// regular files to their parent folder with `select_file` pointing to the file.
pub fn resolve_open_location_target(
    raw_path: &str,
    select_file: Option<&str>,
) -> Result<(String, Option<String>), String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        let home = dirs::home_dir()
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/"));
        return Ok((home.to_string_lossy().to_string(), None));
    }
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("explorer://") || low.starts_with("tag:") {
        return Ok((trimmed.to_string(), None));
    }

    let norm = normalize_posix_path(trimmed)?;
    let explicit_sel = select_file
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|sel| {
            let p = Path::new(sel);
            if p.is_absolute() || sel.starts_with('~') {
                normalize_posix_path(sel).ok()
            } else {
                let joined = Path::new(&norm).join(p);
                normalize_posix_path(&joined.to_string_lossy()).ok()
            }
        });

    let p = Path::new(&norm);
    if p.exists() && (!p.is_dir() || is_app_bundle_name(&norm)) {
        let parent = compute_posix_parent_path(&norm).unwrap_or_else(|| "/".to_string());
        return Ok((parent, Some(norm)));
    }
    Ok((norm, explicit_sel))
}

/// Opens an external `http://` or `https://` URL using macOS `/usr/bin/open`.
pub fn open_external_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("Поддерживаются только http:// и https:// ссылки".to_string());
    }
    if trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
        return Err("Некорректные символы в URL".to_string());
    }
    let status = Command::new("/usr/bin/open")
        .arg(trimmed)
        .status()
        .map_err(|e| format!("Не удалось открыть ссылку: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("Не удалось открыть ссылку в браузере".to_string())
    }
}

/// Lists a directory on macOS, hiding dotfiles and `.DS_Store` unless `show_hidden` is true.
pub fn list_directory(
    path: &str,
    sort_by: Option<&str>,
    sort_dir: Option<&str>,
    show_hidden: bool,
) -> Result<DirectoryListing, String> {
    let trimmed_low = path.trim().to_ascii_lowercase();
    let trimmed_virt = trimmed_low.trim_end_matches('/');
    match trimmed_virt {
        "explorer://recent" => return Ok(list_virtual_recent(sort_by, sort_dir, show_hidden)),
        "explorer://trash" => return Ok(list_virtual_trash(sort_by, sort_dir, show_hidden)),
        "explorer://network" => return Ok(list_virtual_network(sort_by, sort_dir, show_hidden)),
        _ => {}
    }

    let current_path = normalize_posix_path(path)?;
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
        if !show_hidden && (is_hidden_posix_name(&name) || name == ".DS_Store") {
            continue;
        }

        let child_path = if current_path == "/" {
            format!("/{name}")
        } else {
            format!("{current_path}/{name}")
        };

        // Follow firmlinks/symlinks for `.app` bundles (e.g. Safari.app), fallback to symlink_metadata.
        let meta_opt = fs::metadata(&child_path)
            .ok()
            .or_else(|| fs::symlink_metadata(&child_path).ok());
        let fallback_is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
        let built = build_file_entry(name, child_path, meta_opt.as_ref(), fallback_is_dir);

        entries.push(built);
    }

    sort_entries(&mut entries, sort_by, sort_dir);
    let total_count = entries.len();
    let parent_path = compute_posix_parent_path(&current_path);
    let breadcrumbs = build_posix_breadcrumbs(&current_path);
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

/// Fetches QuickLook thumbnails / native icons for up to 48 paths, backed by a 256-entry LRU cache.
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
        is_app_bundle: bool,
        try_thumbnail: bool,
    }

    let mut prepared = Vec::with_capacity(paths.len().min(MAX_THUMBNAIL_BATCH));
    for raw_path in paths.into_iter().take(MAX_THUMBNAIL_BATCH) {
        let Ok(norm_path) = normalize_posix_path(&raw_path) else {
            continue;
        };
        let Ok(meta) = fs::metadata(&norm_path).or_else(|_| fs::symlink_metadata(&norm_path)) else {
            continue;
        };
        let raw_is_dir = meta.is_dir();
        let is_app_bundle = raw_is_dir && is_app_bundle_name(&norm_path);
        let is_dir = raw_is_dir && !is_app_bundle;
        let modified_ms = metadata_modified_ms(&meta);
        let ext = if is_dir {
            String::new()
        } else if is_app_bundle {
            "app".to_string()
        } else {
            Path::new(&norm_path)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default()
        };
        let (_, try_thumbnail) = classify_entry(is_dir, &ext);
        if !is_app_bundle && !try_thumbnail {
            continue;
        }
        let key = ThumbCacheKey {
            norm_path: norm_path.clone(),
            modified_ms,
            size: clamped_size,
        };
        prepared.push(PendingItem {
            raw_path,
            norm_path,
            key,
            is_app_bundle,
            try_thumbnail,
        });
    }

    if prepared.is_empty() {
        return out;
    }

    let mut misses = Vec::new();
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

    let mut computed = Vec::new();
    let mut seen_keys: HashMap<ThumbCacheKey, String> = HashMap::new();
    for item in misses {
        if let Some(existing_uri) = seen_keys.get(&item.key) {
            out.insert(item.raw_path, existing_uri.clone());
            continue;
        }
        let uri_opt = if item.is_app_bundle {
            bridge_ffi::icon_png_for_path(&item.norm_path, clamped_size as i32)
        } else {
            bridge_ffi::thumbnail_png_for_path(&item.norm_path, clamped_size as i32)
        };
        if let Some(uri) = uri_opt {
            seen_keys.insert(item.key.clone(), uri.clone());
            out.insert(item.raw_path, uri.clone());
            computed.push((item.key, uri));
        }
    }

    if !computed.is_empty() {
        let mut cache = lock_unpoisoned(thumbnail_cache());
        for (key, uri) in computed {
            cache.put(key, uri);
        }
    }

    out
}

/// Opens a file, folder, or `.app` bundle via macOS `open`.
pub fn fs_open_item(path: &str) -> Result<(), String> {
    let norm = normalize_posix_path(path)?;
    if !Path::new(&norm).exists() {
        return Err(format!("Элемент не найден: {norm}"));
    }
    Command::new("open")
        .arg(&norm)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Не удалось открыть «{norm}»: {e}"))
}

/// Creates a new directory under `parent_path`.
pub fn fs_create_folder(parent_path: &str, name: &str) -> Result<FileEntry, String> {
    let parent_norm = normalize_posix_path(parent_path)?;
    let parent = Path::new(&parent_norm);
    if !parent.is_dir() {
        return Err(format!("Родительская папка не найдена: {parent_norm}"));
    }

    let valid_name = validate_posix_filename(name)?;
    let target_path = parent.join(&valid_name);
    if target_path.exists() || fs::symlink_metadata(&target_path).is_ok() {
        return Err(format!("Элемент «{valid_name}» уже существует"));
    }

    fs::create_dir(&target_path)
        .map_err(|e| format!("Не удалось создать папку «{valid_name}»: {e}"))?;

    let target_norm = if parent_norm == "/" {
        format!("/{valid_name}")
    } else {
        format!("{parent_norm}/{valid_name}")
    };
    let meta = fs::metadata(&target_path).ok();
    Ok(build_file_entry(valid_name, target_norm, meta.as_ref(), true))
}

/// Renames a file, folder, or `.app` bundle within its parent directory.
pub fn fs_rename_item(path: &str, new_name: &str) -> Result<FileEntry, String> {
    let src_norm = normalize_posix_path(path)?;
    if src_norm == "/" {
        return Err("Нельзя переименовать корневой раздел".to_string());
    }
    let src_path = Path::new(&src_norm);
    if fs::symlink_metadata(src_path).is_err() {
        return Err(format!("Элемент не найден: {src_norm}"));
    }

    let valid_name = validate_posix_filename(new_name)?;
    let parent = src_path
        .parent()
        .ok_or_else(|| "Не удалось определить родительскую папку".to_string())?;
    let parent_norm = normalize_posix_path(&parent.to_string_lossy())?;
    let dst_norm = if parent_norm == "/" {
        format!("/{valid_name}")
    } else {
        format!("{parent_norm}/{valid_name}")
    };
    let dst_path = Path::new(&dst_norm);

    let src_name = src_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if src_name == valid_name {
        let meta = fs::metadata(src_path)
            .ok()
            .or_else(|| fs::symlink_metadata(src_path).ok());
        let is_dir = src_path.is_dir();
        return Ok(build_file_entry(valid_name, dst_norm, meta.as_ref(), is_dir));
    }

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

/// Copies file URLs into the macOS general pasteboard (`NSPasteboard`).
pub fn fs_copy_files_to_clipboard(paths: Vec<String>) -> Result<(), String> {
    if paths.is_empty() {
        return Err("Не выбраны файлы для копирования".to_string());
    }
    let mut verified = Vec::with_capacity(paths.len());
    for raw in &paths {
        let norm = normalize_posix_path(raw)?;
        if fs::symlink_metadata(&norm).is_err() && !Path::new(&norm).exists() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        verified.push(norm);
    }
    bridge_ffi::clipboard_set_files(&verified)
}

/// Safely moves files/folders/bundles into macOS Trash via `NSFileManager`.
pub fn fs_trash_items(paths: Vec<String>) -> Result<usize, String> {
    if paths.is_empty() {
        return Err("Не выбраны элементы для удаления".to_string());
    }
    let mut unique_paths = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    for raw in &paths {
        let norm = normalize_posix_path(raw)?;
        if norm == "/" {
            return Err("Нельзя удалить корневой раздел /".to_string());
        }
        if fs::symlink_metadata(&norm).is_err() && !Path::new(&norm).exists() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        if seen.insert(norm.clone()) {
            unique_paths.push(norm);
        }
    }

    let mut trashed = 0usize;
    for p in &unique_paths {
        bridge_ffi::trash_item(p)?;
        trashed += 1;
    }

    {
        let mut cache = lock_unpoisoned(thumbnail_cache());
        for p in &unique_paths {
            cache.invalidate_path(p);
        }
    }

    Ok(trashed)
}

/// Reveals a file, folder, or `.app` bundle in macOS Finder (`open -R`).
pub fn fs_open_in_explorer(path: &str) -> Result<(), String> {
    let norm = normalize_posix_path(path)?;
    let p = Path::new(&norm);
    if !p.exists() && fs::symlink_metadata(p).is_err() {
        return Err(format!("Элемент не найден: {norm}"));
    }
    Command::new("open")
        .arg("-R")
        .arg(&norm)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Не удалось открыть Finder: {e}"))
}

pub fn list_subfolders(path: &str, show_hidden: bool) -> Result<Vec<BreadcrumbPart>, String> {
    if path.trim().to_ascii_lowercase().starts_with("explorer://") {
        return Ok(Vec::new());
    }
    let current_path = normalize_posix_path(path)?;
    let dir_path = Path::new(&current_path);
    if !dir_path.is_dir() {
        return Err(format!("Папка не найдена: {current_path}"));
    }
    let read_iter = fs::read_dir(dir_path)
        .map_err(|e| format!("Не удалось открыть папку «{current_path}»: {e}"))?;
    let mut folders = Vec::new();
    for item in read_iter.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        if !show_hidden && (is_hidden_posix_name(&name) || name == ".DS_Store") {
            continue;
        }
        let child_path = if current_path == "/" {
            format!("/{name}")
        } else {
            format!("{current_path}/{name}")
        };
        let is_dir = fs::metadata(&child_path)
            .map(|m| m.is_dir())
            .unwrap_or(false)
            && !is_app_bundle_name(&name);
        if is_dir {
            folders.push(BreadcrumbPart {
                name,
                path: child_path,
            });
        }
    }
    folders.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    folders.truncate(256);
    Ok(folders)
}

pub fn eject_drive(path: &str) -> Result<(), String> {
    let norm = normalize_posix_path(path)?;
    if !norm.starts_with("/Volumes/") {
        return Err("Безопасное извлечение доступно только для съёмных дисков".to_string());
    }
    let status = Command::new("diskutil")
        .arg("eject")
        .arg(&norm)
        .status()
        .map_err(|e| format!("Не удалось извлечь диск: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("Не удалось безопасно извлечь диск — закройте открытые файлы".to_string())
    }
}

// ======================= STORY 2.2 SHARED RUNTIME SERVICES (macOS PARITY) =======================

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

fn is_virtual_uri(raw: &str) -> bool {
    raw.trim().to_ascii_lowercase().starts_with("explorer://")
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
    norm_path: String,
    size_bytes: u64,
    modified_ms: u64,
}

#[derive(Debug, Clone)]
struct Sha256CacheEntry {
    hash: String,
    last_used: u64,
}

struct Sha256LruCache {
    capacity: usize,
    tick: u64,
    entries: HashMap<Sha256CacheKey, Sha256CacheEntry>,
}

impl Sha256LruCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            tick: 0,
            entries: HashMap::with_capacity(capacity.max(1)),
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn get(&mut self, key: &Sha256CacheKey) -> Option<String> {
        let tick = self.next_tick();
        if let Some(e) = self.entries.get_mut(key) {
            e.last_used = tick;
            Some(e.hash.clone())
        } else {
            None
        }
    }

    fn put(&mut self, key: Sha256CacheKey, hash: String) {
        let tick = self.next_tick();
        self.entries
            .retain(|k, _| k.norm_path != key.norm_path || k == &key);
        if let Some(e) = self.entries.get_mut(&key) {
            e.hash = hash;
            e.last_used = tick;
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

fn read_bounded_text_preview(path: &Path, total_size_bytes: u64) -> (Option<String>, bool, bool) {
    let Ok(mut file) = fs::File::open(path) else {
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
    let candidate = &buf[..slice_len];
    let text = match std::str::from_utf8(candidate) {
        Ok(s) => s,
        Err(err) if err.error_len().is_none() && err.valid_up_to() > 0 => {
            match std::str::from_utf8(&buf[..err.valid_up_to()]) {
                Ok(s) => s,
                Err(_) => return (None, false, true),
            }
        }
        Err(_) => return (None, false, true),
    };
    let truncated =
        read_len > INSPECTOR_TEXT_PREVIEW_MAX_BYTES || total_size_bytes > INSPECTOR_TEXT_PREVIEW_MAX_BYTES as u64;
    (Some(text.to_string()), truncated, false)
}

fn swap_ru_en_layout(raw: &str) -> String {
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

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct FolderSizeCacheKey {
    norm_path: String,
    modified_ms: u64,
}

#[derive(Debug, Clone)]
struct FolderSizeCacheEntry {
    size_bytes: u64,
    item_count: usize,
    truncated: bool,
    last_used: u64,
}

struct FolderSizeLruCache {
    capacity: usize,
    tick: u64,
    entries: HashMap<FolderSizeCacheKey, FolderSizeCacheEntry>,
}

impl FolderSizeLruCache {
    fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            tick: 0,
            entries: HashMap::with_capacity(capacity.max(1)),
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn get(&mut self, key: &FolderSizeCacheKey) -> Option<(u64, usize, bool)> {
        let tick = self.next_tick();
        if let Some(e) = self.entries.get_mut(key) {
            e.last_used = tick;
            Some((e.size_bytes, e.item_count, e.truncated))
        } else {
            None
        }
    }

    fn put(&mut self, key: FolderSizeCacheKey, size_bytes: u64, item_count: usize, truncated: bool) {
        let tick = self.next_tick();
        self.entries
            .retain(|k, _| k.norm_path != key.norm_path || k == &key);
        if let Some(e) = self.entries.get_mut(&key) {
            e.size_bytes = size_bytes;
            e.item_count = item_count;
            e.truncated = truncated;
            e.last_used = tick;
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
            self.entries.retain(|k, _| k.norm_path != cur);
            cursor = compute_posix_parent_path(&cur);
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
            norm_path: norm_path.to_string(),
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
                format!("fsize-{}", self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1)
            });

        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut active = lock_unpoisoned(&self.active);
            if self.suspended.load(AtomicOrdering::Acquire) {
                return Err("Подсчёт размера папок отменён: окно скрыто".to_string());
            }
            let scope_prefix = req_id
                .split(':')
                .next()
                .filter(|p| matches!(*p, "list" | "inspector"));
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
                for raw in paths {
                    if cancel.load(AtomicOrdering::Acquire) {
                        break;
                    }
                    if is_virtual_uri(&raw) {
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
                    let norm = match normalize_posix_path(&raw) {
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
                        norm_path: norm.clone(),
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
                    let mut stack: Vec<PathBuf> = Vec::new();
                    let mut first_iter = Some(root_iter);
                    'walk: loop {
                        if cancel.load(AtomicOrdering::Acquire) {
                            break 'walk;
                        }
                        let iter = if let Some(it) = first_iter.take() {
                            it
                        } else if let Some(dir) = stack.pop() {
                            match fs::read_dir(&dir) {
                                Ok(it) => it,
                                Err(_) => continue,
                            }
                        } else {
                            break 'walk;
                        };
                        for entry in iter.flatten() {
                            if (item_count & 63) == 0 && cancel.load(AtomicOrdering::Acquire) {
                                break 'walk;
                            }
                            item_count += 1;
                            if item_count >= MAX_FOLDER_SIZE_ENTRIES {
                                truncated = true;
                                break 'walk;
                            }
                            if entry.file_type().map(|ft| ft.is_symlink()).unwrap_or(false) {
                                continue;
                            }
                            if let Ok(m) = entry.metadata() {
                                if m.is_dir() {
                                    stack.push(entry.path());
                                } else {
                                    total_bytes = total_bytes.saturating_add(m.len());
                                }
                            }
                        }
                    }

                    if cancel.load(AtomicOrdering::Acquire) {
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
        if is_virtual_uri(root_path) {
            return Err("Поиск по подпапкам недоступен в виртуальных разделах".to_string());
        }
        let root_norm = normalize_posix_path(root_path)?;
        if !Path::new(&root_norm).is_dir() {
            return Err(format!("Папка не найдена: {root_norm}"));
        }

        let sid = search_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                format!("search-{}", self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1)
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

        let terms: Arc<Vec<(String, Option<String>)>> = Arc::new(
            filter
                .query
                .split_whitespace()
                .filter(|s| !s.is_empty())
                .map(|t| {
                    let low = t.to_lowercase();
                    let sw = swap_ru_en_layout(&low);
                    let swapped = (sw != low).then_some(sw);
                    (low, swapped)
                })
                .collect(),
        );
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
        let now_ms = now_unix_ms();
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
        let show_hidden = filter.show_hidden;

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
                let walk_trunc = Arc::clone(&truncated);
                let walk_matched = Arc::clone(&matched_count);
                let walk_scanned = Arc::clone(&scanned_count);
                let walk_root = root_norm.clone();
                let walk_terms = Arc::clone(&terms);

                let walker = thread::spawn(move || {
                    let mut builder = ignore::WalkBuilder::new(&walk_root);
                    builder
                        .standard_filters(false)
                        .hidden(false)
                        .parents(false)
                        .follow_links(false)
                        .threads(2);
                    let root_arc = Arc::new(walk_root);
                    builder.build_parallel().run(|| {
                        let tx_l = tx.clone();
                        let cancel_l = Arc::clone(&walk_cancel);
                        let trunc_l = Arc::clone(&walk_trunc);
                        let matched_l = Arc::clone(&walk_matched);
                        let scanned_l = Arc::clone(&walk_scanned);
                        let root_l = Arc::clone(&root_arc);
                        let terms_l = Arc::clone(&walk_terms);
                        let cat_l = category.clone();
                        let size_l = size_preset.clone();
                        Box::new(move |dent_res| {
                            if cancel_l.load(AtomicOrdering::Acquire) {
                                return WalkState::Quit;
                            }
                            let Ok(dent) = dent_res else {
                                return WalkState::Continue;
                            };
                            if dent.depth() == 0 {
                                return WalkState::Continue;
                            }
                            scanned_l.fetch_add(1, AtomicOrdering::Relaxed);
                            let name = dent.file_name().to_string_lossy().to_string();
                            if !show_hidden && is_hidden_posix_name(&name) {
                                if dent.file_type().map(|ft| ft.is_dir()).unwrap_or(false) {
                                    return WalkState::Skip;
                                }
                                return WalkState::Continue;
                            }
                            let path_str = dent.path().to_string_lossy().to_string();
                            let meta = dent.metadata().ok();
                            let fallback_dir = dent.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
                            let entry = build_file_entry(name, path_str.clone(), meta.as_ref(), fallback_dir);
                            if let Some(c) = cat_l.as_deref() {
                                if (c == "folder" && !entry.is_dir)
                                    || (c != "folder" && (entry.is_dir || entry.category != c))
                                {
                                    return WalkState::Continue;
                                }
                            }
                            if let Some(sp) = size_l.as_deref() {
                                if entry.is_dir {
                                    return WalkState::Continue;
                                }
                                let sz = entry.size_bytes;
                                let ok = match sp {
                                    "tiny" => sz < 100 * 1024,
                                    "small" => (100 * 1024..1024 * 1024).contains(&sz),
                                    "medium" => (1024 * 1024..50 * 1024 * 1024).contains(&sz),
                                    "large" => sz >= 50 * 1024 * 1024,
                                    _ => true,
                                };
                                if !ok {
                                    return WalkState::Continue;
                                }
                            }
                            if let Some(cutoff) = min_modified_ms {
                                if entry.modified_ms < cutoff {
                                    return WalkState::Continue;
                                }
                            }
                            let name_low = entry.name.to_lowercase();
                            for (term, alt) in terms_l.iter() {
                                if !name_low.contains(term.as_str())
                                    && !alt.as_deref().is_some_and(|sw| name_low.contains(sw))
                                {
                                    return WalkState::Continue;
                                }
                            }
                            let res = matched_l.fetch_update(
                                AtomicOrdering::AcqRel,
                                AtomicOrdering::Acquire,
                                |c| if c >= MAX_SEARCH_HITS { None } else { Some(c + 1) },
                            );
                            if res.is_err() {
                                trunc_l.store(true, AtomicOrdering::Release);
                                cancel_l.store(true, AtomicOrdering::Release);
                                return WalkState::Quit;
                            }
                            let rel = compute_posix_parent_path(&path_str)
                                .unwrap_or_default()
                                .strip_prefix(root_l.as_str())
                                .unwrap_or("")
                                .trim_start_matches('/')
                                .to_string();
                            let _ = tx_l.send(ExplorerSearchMatch {
                                entry,
                                relative_dir: rel,
                            });
                            WalkState::Continue
                        })
                    });
                });

                let mut batch = Vec::with_capacity(SEARCH_BATCH_SIZE);
                let mut delivered = 0usize;
                let mut last_flush = Instant::now();
                let interval = Duration::from_millis(SEARCH_BATCH_INTERVAL_MS);
                loop {
                    if cancel.load(AtomicOrdering::Acquire) {
                        break;
                    }
                    match rx.recv_timeout(interval) {
                        Ok(m) => {
                            if cancel.load(AtomicOrdering::Acquire) {
                                break;
                            }
                            batch.push(m);
                            if batch.len() >= SEARCH_BATCH_SIZE || last_flush.elapsed() >= interval {
                                if cancel.load(AtomicOrdering::Acquire) {
                                    break;
                                }
                                delivered += batch.len();
                                emit(ExplorerSearchBatchEvent {
                                    search_id: sid_thread.clone(),
                                    root_path: root_norm.clone(),
                                    matches: std::mem::take(&mut batch),
                                    total_matched: delivered,
                                    scanned_count: scanned_count.load(AtomicOrdering::Relaxed),
                                    done: false,
                                    truncated: truncated.load(AtomicOrdering::Acquire),
                                    canceled: false,
                                    error: None,
                                });
                                last_flush = Instant::now();
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if cancel.load(AtomicOrdering::Acquire) {
                                break;
                            }
                            if !batch.is_empty() {
                                delivered += batch.len();
                                emit(ExplorerSearchBatchEvent {
                                    search_id: sid_thread.clone(),
                                    root_path: root_norm.clone(),
                                    matches: std::mem::take(&mut batch),
                                    total_matched: delivered,
                                    scanned_count: scanned_count.load(AtomicOrdering::Relaxed),
                                    done: false,
                                    truncated: truncated.load(AtomicOrdering::Acquire),
                                    canceled: false,
                                    error: None,
                                });
                            }
                            last_flush = Instant::now();
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
                let _ = walker.join();
                let is_trunc = truncated.load(AtomicOrdering::Acquire);
                let is_canc = cancel.load(AtomicOrdering::Acquire) && !is_trunc;
                if !is_canc {
                    delivered += batch.len();
                }
                emit(ExplorerSearchBatchEvent {
                    search_id: sid_thread,
                    root_path: root_norm,
                    matches: if is_canc { Vec::new() } else { batch },
                    total_matched: delivered,
                    scanned_count: scanned_count.load(AtomicOrdering::Relaxed),
                    done: true,
                    truncated: is_trunc,
                    canceled: is_canc,
                    error: None,
                });
            })
            .map_err(|e| format!("Не удалось запустить поиск: {e}"))?;

        Ok(sid)
    }
}

enum WatcherControl {
    Changed {
        dirs: Vec<String>,
        items: Vec<String>,
    },
    Stop,
}

#[derive(Default)]
struct WatcherRuntime {
    watched: Arc<Mutex<HashSet<String>>>,
    watcher: Option<RecommendedWatcher>,
    tx: Option<mpsc::Sender<WatcherControl>>,
    join: Option<JoinHandle<()>>,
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

    pub fn clear(&self) {
        let join = {
            let mut rt = lock_unpoisoned(&self.runtime);
            let _ = rt.watcher.take();
            if let Some(tx) = rt.tx.take() {
                let _ = tx.send(WatcherControl::Stop);
            }
            lock_unpoisoned(&rt.watched).clear();
            rt.join.take()
        };
        if let Some(h) = join {
            let _ = h.join();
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
        let mut desired = HashSet::new();
        for raw in paths {
            if desired.len() >= MAX_WATCHED_PATHS {
                break;
            }
            if is_virtual_uri(&raw) {
                continue;
            }
            if let Ok(norm) = normalize_posix_path(&raw) {
                if Path::new(&norm).is_dir() {
                    desired.insert(norm);
                }
            }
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
            let (tx, rx) = mpsc::channel::<WatcherControl>();
            let tx_cb = tx.clone();
            let watched_cb = Arc::clone(&rt.watched);
            let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
                let Ok(ev) = res else { return };
                if matches!(ev.kind, EventKind::Access(_)) {
                    return;
                }
                let snap = lock_unpoisoned(&watched_cb).clone();
                let mut dirs = Vec::new();
                let mut items = Vec::new();
                for p in &ev.paths {
                    if let Ok(norm) = normalize_posix_path(&p.to_string_lossy()) {
                        items.push(norm.clone());
                        if snap.contains(&norm) {
                            dirs.push(norm.clone());
                        }
                        if let Some(par) = compute_posix_parent_path(&norm) {
                            if snap.contains(&par) {
                                dirs.push(par);
                            }
                        }
                    }
                }
                if !dirs.is_empty() {
                    let _ = tx_cb.send(WatcherControl::Changed { dirs, items });
                }
            })
            .map_err(|e| format!("watcher init: {e}"))?;

            let join = thread::spawn(move || {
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
                    let start = Instant::now();
                    loop {
                        let elapsed = start.elapsed();
                        if elapsed >= max_burst {
                            break;
                        }
                        match rx.recv_timeout(debounce.min(max_burst - elapsed)) {
                            Ok(WatcherControl::Changed { dirs, items }) => {
                                pending_dirs.extend(dirs);
                                pending_items.extend(items);
                            }
                            Ok(WatcherControl::Stop)
                            | Err(mpsc::RecvTimeoutError::Disconnected) => return,
                            Err(mpsc::RecvTimeoutError::Timeout) => break,
                        }
                    }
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
                    paths_vec.sort();
                    on_change(ExplorerFsChangedEvent {
                        paths: paths_vec,
                        timestamp_ms: now_unix_ms(),
                    });
                }
            });
            rt.watcher = Some(watcher);
            rt.tx = Some(tx);
            rt.join = Some(join);
        }

        let current = lock_unpoisoned(&rt.watched).clone();
        let watcher = rt.watcher.as_mut().expect("watcher");
        for old in current.difference(&desired) {
            let _ = watcher.unwatch(Path::new(old));
        }
        let mut active = HashSet::new();
        for p in desired {
            if current.contains(&p) || watcher.watch(Path::new(&p), RecursiveMode::NonRecursive).is_ok() {
                active.insert(p);
            }
        }
        let count = active.len();
        *lock_unpoisoned(&rt.watched) = active;
        if count == 0 {
            drop(rt);
            self.clear();
        }
        Ok(count)
    }
}

pub struct ExplorerRuntimeServices {
    sha256_cache: Mutex<Sha256LruCache>,
    sha256_active: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    sha256_seq: AtomicU64,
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

    pub fn get_cached_sha256(&self, path: &str) -> Option<Sha256Result> {
        if is_virtual_uri(path) {
            return None;
        }
        let norm = normalize_posix_path(path).ok()?;
        let meta = fs::metadata(&norm).ok()?;
        if meta.is_dir() {
            return None;
        }
        let size_bytes = meta.len();
        let modified_ms = metadata_modified_ms(&meta);
        let key = Sha256CacheKey {
            norm_path: norm.clone(),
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
        if is_virtual_uri(path) {
            return Err("Хеш SHA-256 недоступен для виртуальных разделов".to_string());
        }
        let norm = normalize_posix_path(path)?;
        let meta = fs::metadata(&norm).map_err(|e| format!("Файл не найден: {e}"))?;
        if meta.is_dir() {
            return Err("SHA-256 вычисляется только для файлов, не для папок".to_string());
        }
        let size_bytes = meta.len();
        let modified_ms = metadata_modified_ms(&meta);
        let key = Sha256CacheKey {
            norm_path: norm.clone(),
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
                format!("sha-{}", self.sha256_seq.fetch_add(1, AtomicOrdering::Relaxed) + 1)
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
        let mut file = fs::File::open(&norm).map_err(|e| format!("Не удалось открыть файл: {e}"))?;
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
                Err(e) => return Err(format!("Ошибка чтения файла: {e}")),
            }
        }
        if cancel.load(AtomicOrdering::Acquire) || self.suspended.load(AtomicOrdering::Acquire) {
            return Err("Вычисление SHA-256 отменено".to_string());
        }
        let hash = format_hex_lower(hasher.finalize().as_slice());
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
        if is_virtual_uri(path) {
            let trimmed = path.trim().to_ascii_lowercase();
            let name = match trimmed.as_str() {
                "explorer://recent" => "Недавние",
                "explorer://trash" => "Корзина",
                "explorer://network" => "Сеть",
                _ => "Раздел",
            };
            return Ok(ItemInspectorDetails {
                name: name.to_string(),
                path: trimmed,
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
        let norm = normalize_posix_path(path)?;
        let p = Path::new(&norm);
        let meta = fs::metadata(p).map_err(|e| format!("Элемент не найден: {e}"))?;
        let raw_is_dir = meta.is_dir();
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| norm.clone());
        let is_app = raw_is_dir && is_app_bundle_name(&name);
        let is_dir = raw_is_dir && !is_app;
        let extension = if is_dir {
            String::new()
        } else if is_app {
            "app".to_string()
        } else {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default()
        };
        let (category, has_preview) = classify_entry(is_dir, &extension);
        let modified_ms = metadata_modified_ms(&meta);
        let created_ms = metadata_created_ms(&meta);
        let parent_path = compute_posix_parent_path(&norm);
        if is_dir {
            let direct_child_count = fs::read_dir(p).ok().map(|it| it.take(50_000).count());
            let cached_folder_size = self.folder_sizes.get_cached(&norm, modified_ms);
            let is_hidden = is_hidden_posix_name(&name);
            return Ok(ItemInspectorDetails {
                name,
                path: norm,
                parent_path,
                is_dir: true,
                is_hidden,
                is_readonly: meta.permissions().readonly(),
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
        let size_bytes = meta.len();
        let cached_sha256 = self.get_cached_sha256(&norm);
        let (text_preview, text_truncated, is_binary) =
            if !matches!(category, "image" | "video" | "audio" | "archive" | "app") && extension != "pdf" {
                read_bounded_text_preview(p, size_bytes)
            } else {
                (None, false, true)
            };
        let is_hidden = is_hidden_posix_name(&name);
        Ok(ItemInspectorDetails {
            name,
            path: norm,
            parent_path,
            is_dir: false,
            is_hidden,
            is_readonly: meta.permissions().readonly(),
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

    pub fn fs_batch_rename(&self, pairs: Vec<BatchRenamePair>) -> Result<BatchRenameResult, String> {
        let res = execute_two_phase_batch_rename_posix(pairs)?;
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
            let label = format!("Пакетное переименование ({})", undo_pairs.len());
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
        if paths.len() == 1 && is_virtual_uri(&paths[0]) {
            let trimmed = paths[0].trim().to_ascii_lowercase();
            return Ok(ItemPropertiesDetails {
                paths: vec![trimmed.clone()],
                is_multi: false,
                is_virtual: true,
                name: trimmed,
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

        let mut normalized = Vec::with_capacity(paths.len());
        let mut seen = HashSet::new();
        for raw in &paths {
            let norm = normalize_posix_path(raw)?;
            if seen.insert(norm.clone()) {
                normalized.push(norm);
            }
        }
        if normalized.len() == 1 {
            let norm = normalized[0].clone();
            let p = Path::new(&norm);
            let meta = fs::metadata(p).map_err(|e| format!("Элемент не найден: {e}"))?;
            let is_dir = meta.is_dir() && !is_app_bundle_name(&norm);
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_string)
                .unwrap_or_else(|| norm.clone());
            let ext = if is_dir {
                String::new()
            } else {
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default()
            };
            let (category, _) = classify_entry(is_dir, &ext);
            let modified_ms = metadata_modified_ms(&meta);
            let created_ms = metadata_created_ms(&meta);
            let accessed_ms = meta
                .accessed()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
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
                paths: vec![norm.clone()],
                is_multi: false,
                is_virtual: false,
                name: name.clone(),
                parent_path: compute_posix_parent_path(&norm),
                is_dir,
                item_count: 1,
                file_count: usize::from(!is_dir),
                folder_count: usize::from(is_dir),
                total_size_bytes: if is_dir { 0 } else { meta.len() },
                created_ms,
                modified_ms,
                accessed_ms,
                extension: ext,
                category: category.to_string(),
                is_hidden: is_hidden_posix_name(&name),
                is_hidden_mixed: false,
                is_readonly: meta.permissions().readonly(),
                is_readonly_mixed: false,
                is_system: false,
                is_archive: false,
                cached_sha256,
                cached_folder_size,
            });
        }

        let mut file_count = 0usize;
        let mut folder_count = 0usize;
        let mut total_size_bytes = 0u64;
        let mut latest_modified = 0u64;
        let mut ro_true = 0usize;
        let mut ro_false = 0usize;
        for norm in &normalized {
            let meta = fs::metadata(norm).map_err(|e| format!("Элемент не найден: {e}"))?;
            if meta.is_dir() && !is_app_bundle_name(norm) {
                folder_count += 1;
            } else {
                file_count += 1;
                total_size_bytes = total_size_bytes.saturating_add(meta.len());
            }
            if meta.permissions().readonly() {
                ro_true += 1;
            } else {
                ro_false += 1;
            }
            latest_modified = latest_modified.max(metadata_modified_ms(&meta));
        }
        let count = normalized.len();
        Ok(ItemPropertiesDetails {
            paths: normalized,
            is_multi: true,
            is_virtual: false,
            name: format!("Выбрано объектов: {count}"),
            parent_path: None,
            is_dir: file_count == 0 && folder_count > 0,
            item_count: count,
            file_count,
            folder_count,
            total_size_bytes,
            created_ms: 0,
            modified_ms: latest_modified,
            accessed_ms: 0,
            extension: String::new(),
            category: "multi".to_string(),
            is_hidden: false,
            is_hidden_mixed: false,
            is_readonly: ro_true > 0 && ro_false == 0,
            is_readonly_mixed: ro_true > 0 && ro_false > 0,
            is_system: false,
            is_archive: false,
            cached_sha256: None,
            cached_folder_size: None,
        })
    }
}

// ======================= STORY 2.3 FILE OPS (macOS PARITY) =======================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileClipboardState {
    pub paths: Vec<String>,
    pub operation: String,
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TransferRequest {
    pub sources: Vec<String>,
    pub target_dir: String,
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
    pub operation: String,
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

static MAC_CLIPBOARD_STATE: OnceLock<Mutex<FileClipboardState>> = OnceLock::new();
static MAC_BATCH_SEQ: AtomicU64 = AtomicU64::new(0);

fn mac_clipboard_state() -> &'static Mutex<FileClipboardState> {
    MAC_CLIPBOARD_STATE.get_or_init(|| {
        Mutex::new(FileClipboardState {
            paths: Vec::new(),
            operation: "none".to_string(),
        })
    })
}

pub fn fs_create_file(
    parent_path: &str,
    name: &str,
    content: Option<&str>,
) -> Result<FileEntry, String> {
    let parent_norm = normalize_posix_path(parent_path)?;
    let parent = Path::new(&parent_norm);
    if !parent.is_dir() {
        return Err(format!("Родительская папка не найдена: {parent_norm}"));
    }
    let valid_name = validate_posix_filename(name)?;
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
                .map_err(|e| format!("Не удалось записать файл: {e}"))?;
        }
    }
    drop(file);
    let target_norm = if parent_norm == "/" {
        format!("/{valid_name}")
    } else {
        format!("{parent_norm}/{valid_name}")
    };
    let meta = fs::metadata(&target_path).ok();
    Ok(build_file_entry(valid_name, target_norm, meta.as_ref(), false))
}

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
        return Err("Не выбраны файлы для буфера обмена".to_string());
    }
    let mut verified = Vec::with_capacity(paths.len());
    for raw in &paths {
        let norm = normalize_posix_path(raw)?;
        if fs::symlink_metadata(&norm).is_err() && !Path::new(&norm).exists() {
            return Err(format!("Элемент не найден: {norm}"));
        }
        verified.push(norm);
    }
    bridge_ffi::clipboard_set_files(&verified)?;
    let st = FileClipboardState {
        paths: verified,
        operation: op_norm.to_string(),
    };
    *lock_unpoisoned(mac_clipboard_state()) = st.clone();
    Ok(st)
}

pub fn fs_get_clipboard_files() -> Result<FileClipboardState, String> {
    Ok(lock_unpoisoned(mac_clipboard_state()).clone())
}

pub fn fs_clear_clipboard_if_cut() -> Result<bool, String> {
    let mut st = lock_unpoisoned(mac_clipboard_state());
    if st.operation == "cut" {
        st.paths.clear();
        st.operation = "none".to_string();
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn fs_delete_permanent(paths: Vec<String>, confirmed: bool) -> Result<usize, String> {
    if !confirmed {
        return Err("Необратимое удаление требует явного подтверждения пользователя".to_string());
    }
    if paths.is_empty() {
        return Err("Не выбраны элементы для удаления".to_string());
    }
    let mut deleted = 0usize;
    for raw in &paths {
        let norm = normalize_posix_path(raw)?;
        if norm == "/" {
            return Err("Нельзя удалить корневой раздел /".to_string());
        }
        let p = Path::new(&norm);
        let meta = fs::symlink_metadata(p).map_err(|_| format!("Элемент не найден: {norm}"))?;
        if meta.is_dir() && !meta.file_type().is_symlink() {
            fs::remove_dir_all(p)
                .map_err(|e| format!("Не удалось удалить папку «{norm}»: {e}"))?;
        } else {
            fs::remove_file(p)
                .map_err(|e| format!("Не удалось удалить файл «{norm}»: {e}"))?;
        }
        lock_unpoisoned(thumbnail_cache()).invalidate_path(&norm);
        deleted += 1;
    }
    Ok(deleted)
}

#[derive(Debug, Clone)]
pub struct UndoRenamePair {
    pub old_path: String,
    pub new_path: String,
}

#[derive(Debug, Clone)]
pub struct UndoMovePair {
    pub from_path: String,
    pub to_path: String,
}

#[derive(Debug, Clone)]
pub enum UndoEntry {
    Rename {
        label: String,
        pairs: Vec<UndoRenamePair>,
    },
    Move {
        label: String,
        pairs: Vec<UndoMovePair>,
    },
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
        let mut g = lock_unpoisoned(&self.entries);
        g.push(entry);
        if g.len() > 32 {
            let extra = g.len() - 32;
            g.drain(0..extra);
        }
    }

    pub fn status(&self) -> UndoStatus {
        let g = lock_unpoisoned(&self.entries);
        let label = g.last().map(|e| match e {
            UndoEntry::Rename { label, .. } | UndoEntry::Move { label, .. } => label.clone(),
        });
        UndoStatus {
            can_undo: !g.is_empty(),
            depth: g.len(),
            label,
        }
    }

    pub fn undo_last(&self) -> Result<UndoResult, String> {
        let Some(entry) = lock_unpoisoned(&self.entries).pop() else {
            return Ok(UndoResult {
                undone: false,
                label: None,
                restored_paths: Vec::new(),
                affected_dirs: Vec::new(),
                remaining: 0,
            });
        };
        let mut restored = Vec::new();
        let mut affected = HashSet::new();
        let label = match &entry {
            UndoEntry::Rename { label, pairs } => {
                let rev: Vec<BatchRenamePair> = pairs
                    .iter()
                    .filter_map(|p| {
                        let name = Path::new(&p.old_path).file_name()?.to_str()?.to_string();
                        Some(BatchRenamePair {
                            old_path: p.new_path.clone(),
                            new_name: name,
                        })
                    })
                    .collect();
                let res = execute_two_phase_batch_rename_posix(rev)?;
                for p in &res.new_paths {
                    self.folder_sizes.invalidate_path_and_ancestors(p);
                    if let Some(par) = compute_posix_parent_path(p) {
                        affected.insert(par);
                    }
                    restored.push(p.clone());
                }
                label.clone()
            }
            UndoEntry::Move { label, pairs } => {
                for pair in pairs {
                    if Path::new(&pair.from_path).exists() {
                        return Err(format!("Путь уже занят: {}", pair.from_path));
                    }
                    fs::rename(&pair.to_path, &pair.from_path)
                        .map_err(|e| format!("Не удалось вернуть файл: {e}"))?;
                    self.folder_sizes.invalidate_path_and_ancestors(&pair.to_path);
                    self.folder_sizes.invalidate_path_and_ancestors(&pair.from_path);
                    if let Some(par) = compute_posix_parent_path(&pair.from_path) {
                        affected.insert(par);
                    }
                    restored.push(pair.from_path.clone());
                }
                label.clone()
            }
        };
        let remaining = lock_unpoisoned(&self.entries).len();
        Ok(UndoResult {
            undone: true,
            label: Some(label),
            restored_paths: restored,
            affected_dirs: affected.into_iter().collect(),
            remaining,
        })
    }
}

fn execute_two_phase_batch_rename_posix(
    pairs: Vec<BatchRenamePair>,
) -> Result<BatchRenameResult, String> {
    if pairs.is_empty() {
        return Err("Список элементов для переименования пуст".to_string());
    }
    let mut active = Vec::new();
    let mut seen_old = HashSet::new();
    let mut seen_new = HashSet::new();
    for pair in pairs {
        let old_norm = normalize_posix_path(&pair.old_path)?;
        if old_norm == "/" {
            return Err("Нельзя переименовать корневой раздел".to_string());
        }
        if fs::symlink_metadata(&old_norm).is_err() {
            return Err(format!("Элемент не найден: {old_norm}"));
        }
        let valid = validate_posix_filename(&pair.new_name)?;
        let parent = compute_posix_parent_path(&old_norm)
            .ok_or_else(|| "Не удалось определить родительскую папку".to_string())?;
        let new_norm = if parent == "/" {
            format!("/{valid}")
        } else {
            format!("{parent}/{valid}")
        };
        if !seen_old.insert(old_norm.clone()) || !seen_new.insert(new_norm.clone()) {
            return Err(format!("Конфликт имён: «{valid}»"));
        }
        if old_norm != new_norm {
            active.push((old_norm, new_norm, valid, parent));
        }
    }
    // Pre-validate against existing non-participating entries on disk
    for (_, new_p, valid, _) in &active {
        if !seen_old.contains(new_p) && fs::symlink_metadata(new_p).is_ok() {
            return Err(format!("Элемент «{valid}» уже существует"));
        }
    }

    let seq = MAC_BATCH_SEQ.fetch_add(1, AtomicOrdering::Relaxed) + 1;
    let pid = std::process::id();
    let mut staged: Vec<(String, String)> = Vec::with_capacity(active.len());
    for (idx, (old_p, _, _, parent)) in active.iter().enumerate() {
        let tmp = if parent == "/" {
            format!("/.__prismbar_ren_{pid}_{seq}_{idx}")
        } else {
            format!("{parent}/.__prismbar_ren_{pid}_{seq}_{idx}")
        };
        if let Err(e) = fs::rename(old_p, &tmp) {
            for (orig, t) in staged.iter().rev() {
                let _ = fs::rename(t, orig);
            }
            return Err(format!("Ошибка переименования: {e}"));
        }
        staged.push((old_p.clone(), tmp));
    }

    let mut committed: Vec<(String, String)> = Vec::with_capacity(active.len());
    let mut renamed = Vec::with_capacity(active.len());
    let mut old_paths = Vec::with_capacity(active.len());
    let mut new_paths = Vec::with_capacity(active.len());
    for (idx, (old_p, new_p, valid, _)) in active.into_iter().enumerate() {
        let tmp = &staged[idx].1;
        if let Err(e) = fs::rename(tmp, &new_p) {
            for (orig, t) in staged[idx..].iter().rev() {
                let _ = fs::rename(t, orig);
            }
            for (orig, dst) in committed.iter().rev() {
                let _ = fs::rename(dst, orig);
            }
            return Err(format!("Ошибка переименования: {e}"));
        }
        committed.push((old_p.clone(), new_p.clone()));
        let meta = fs::metadata(&new_p).ok();
        let is_dir = Path::new(&new_p).is_dir();
        renamed.push(build_file_entry(valid, new_p.clone(), meta.as_ref(), is_dir));
        old_paths.push(old_p);
        new_paths.push(new_p);
    }
    Ok(BatchRenameResult {
        renamed,
        old_paths,
        new_paths,
    })
}

struct MacTransferControl {
    state: Mutex<(bool, bool, bool, Option<(String, bool)>)>,
    cvar: Condvar,
}

impl MacTransferControl {
    fn is_canceled(&self) -> bool {
        lock_unpoisoned(&self.state).1
    }

    fn wait_if_paused(&self) -> bool {
        let mut st = lock_unpoisoned(&self.state);
        if st.1 {
            return true;
        }
        while st.0 && !st.1 {
            st = self.cvar.wait(st).unwrap_or_else(|e| e.into_inner());
        }
        st.1
    }

    fn prepare_conflict(&self) {
        let mut st = lock_unpoisoned(&self.state);
        st.2 = true;
        st.3 = None;
    }

    fn wait_for_conflict_decision(&self) -> (String, bool) {
        let mut st = lock_unpoisoned(&self.state);
        loop {
            if st.1 {
                st.2 = false;
                return ("cancel".to_string(), false);
            }
            if let Some(resp) = st.3.take() {
                st.2 = false;
                return resp;
            }
            st = self.cvar.wait(st).unwrap_or_else(|e| e.into_inner());
        }
    }
}

fn posix_remove_path(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Элемент не найден «{}»: {e}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        fs::remove_file(path).map_err(|e| format!("Не удалось удалить «{}»: {e}", path.display()))
    } else {
        fs::remove_dir_all(path)
            .map_err(|e| format!("Не удалось удалить папку «{}»: {e}", path.display()))
    }
}

fn posix_copy_tree(
    src: &Path,
    dst: &Path,
    ctrl: &MacTransferControl,
) -> Result<bool, String> {
    if ctrl.wait_if_paused() {
        return Ok(false);
    }
    let meta = fs::symlink_metadata(src)
        .map_err(|e| format!("Не удалось прочитать «{}»: {e}", src.display()))?;
    if meta.file_type().is_symlink() {
        #[cfg(unix)]
        if let Ok(target) = fs::read_link(src) {
            if std::os::unix::fs::symlink(&target, dst).is_ok() {
                return Ok(true);
            }
        }
        if meta.is_dir() {
            fs::create_dir_all(dst)
                .map_err(|e| format!("Не удалось создать папку «{}»: {e}", dst.display()))?;
            return Ok(true);
        }
    }
    if meta.is_dir() {
        fs::create_dir_all(dst)
            .map_err(|e| format!("Не удалось создать папку «{}»: {e}", dst.display()))?;
        let iter = fs::read_dir(src)
            .map_err(|e| format!("Нет доступа к папке «{}»: {e}", src.display()))?;
        for entry_res in iter {
            if ctrl.wait_if_paused() {
                return Ok(false);
            }
            let entry = entry_res.map_err(|e| format!("Ошибка чтения папки: {e}"))?;
            if !posix_copy_tree(&entry.path(), &dst.join(entry.file_name()), ctrl)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    let mut reader = fs::File::open(src)
        .map_err(|e| format!("Не удалось открыть «{}»: {e}", src.display()))?;
    let mut writer = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(dst)
        .map_err(|e| format!("Не удалось создать «{}»: {e}", dst.display()))?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        if ctrl.wait_if_paused() {
            drop(writer);
            let _ = fs::remove_file(dst);
            return Ok(false);
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(e) = writer.write_all(&buf[..n]) {
                    drop(writer);
                    let _ = fs::remove_file(dst);
                    return Err(format!("Ошибка записи «{}»: {e}", dst.display()));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                drop(writer);
                let _ = fs::remove_file(dst);
                return Err(format!("Ошибка чтения «{}»: {e}", src.display()));
            }
        }
    }
    let _ = writer.flush();
    Ok(true)
}

fn posix_unique_child(target_dir: &str, name: &str, is_dir: bool) -> String {
    let (stem, ext) = if !is_dir {
        if let Some(dot) = name.rfind('.') {
            if dot > 0 && dot < name.len() - 1 {
                (&name[..dot], &name[dot..])
            } else {
                (name, "")
            }
        } else {
            (name, "")
        }
    } else {
        (name, "")
    };
    for i in 2usize..10_000 {
        let cand = format!("{stem} ({i}){ext}");
        let full = if target_dir == "/" {
            format!("/{cand}")
        } else {
            format!("{target_dir}/{cand}")
        };
        if fs::symlink_metadata(&full).is_err() {
            return full;
        }
    }
    if target_dir == "/" {
        format!("/{name}")
    } else {
        format!("{target_dir}/{name}")
    }
}

pub struct ExplorerTransferManager {
    jobs: Arc<Mutex<HashMap<String, Arc<MacTransferControl>>>>,
    seq: AtomicU64,
    undo: Arc<ExplorerUndoStack>,
    folder_sizes: Arc<ExplorerFolderSizeManager>,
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
        }
    }

    pub fn pause_transfer(&self, job_id: &str, paused: bool) -> Result<(), String> {
        let ctrl = lock_unpoisoned(&self.jobs)
            .get(job_id)
            .cloned()
            .ok_or_else(|| format!("Операция не найдена: {job_id}"))?;
        lock_unpoisoned(&ctrl.state).0 = paused;
        ctrl.cvar.notify_all();
        Ok(())
    }

    pub fn cancel_transfer(&self, job_id: &str) -> Result<(), String> {
        let ctrl = lock_unpoisoned(&self.jobs)
            .get(job_id)
            .cloned()
            .ok_or_else(|| format!("Операция не найдена: {job_id}"))?;
        let mut s = lock_unpoisoned(&ctrl.state);
        s.1 = true;
        s.0 = false;
        ctrl.cvar.notify_all();
        Ok(())
    }

    pub fn resolve_conflict(
        &self,
        job_id: &str,
        action: &str,
        apply_to_all: bool,
    ) -> Result<(), String> {
        let ctrl = lock_unpoisoned(&self.jobs)
            .get(job_id)
            .cloned()
            .ok_or_else(|| format!("Операция не найдена: {job_id}"))?;
        let mut s = lock_unpoisoned(&ctrl.state);
        if action.eq_ignore_ascii_case("cancel") {
            s.1 = true;
        } else {
            s.3 = Some((action.to_string(), apply_to_all));
        }
        ctrl.cvar.notify_all();
        Ok(())
    }

    pub fn start_transfer<F>(&self, req: TransferRequest, emit: F) -> Result<String, String>
    where
        F: Fn(TransferProgressEvent) + Send + Sync + 'static,
    {
        if req.sources.is_empty() {
            return Err("Не выбраны объекты для переноса".to_string());
        }
        let target_dir = normalize_posix_path(&req.target_dir)?;
        if !Path::new(&target_dir).is_dir() {
            return Err(format!("Папка назначения не найдена: {target_dir}"));
        }
        let op = if req.mode.eq_ignore_ascii_case("copy") {
            "copy".to_string()
        } else {
            "move".to_string()
        };
        let job_id = format!("xfer-{}", self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1);
        let ctrl = Arc::new(MacTransferControl {
            state: Mutex::new((false, false, false, None)),
            cvar: Condvar::new(),
        });
        lock_unpoisoned(&self.jobs).insert(job_id.clone(), Arc::clone(&ctrl));
        let jobs = Arc::clone(&self.jobs);
        let undo = Arc::clone(&self.undo);
        let fsize = Arc::clone(&self.folder_sizes);
        let jid = job_id.clone();
        let sources = req.sources;
        thread::spawn(move || {
            let mut completed_paths = Vec::new();
            let mut moved = Vec::new();
            let mut affected_dirs = HashSet::new();
            affected_dirs.insert(target_dir.clone());
            let mut err_out = None;
            let mut was_canceled = false;
            let mut apply_all: Option<String> = None;
            let total_items = sources.len();

            for (idx, raw) in sources.iter().enumerate() {
                if ctrl.wait_if_paused() || ctrl.is_canceled() {
                    was_canceled = true;
                    break;
                }
                let Ok(src) = normalize_posix_path(raw) else {
                    continue;
                };
                let Ok(src_meta) = fs::symlink_metadata(&src) else {
                    err_out = Some(format!("Исходный элемент не найден: {src}"));
                    break;
                };
                if let Some(sp) = compute_posix_parent_path(&src) {
                    affected_dirs.insert(sp);
                }
                let is_dir = src_meta.is_dir();
                let name = Path::new(&src)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("item")
                    .to_string();
                let mut dst = if target_dir == "/" {
                    format!("/{name}")
                } else {
                    format!("{target_dir}/{name}")
                };

                let mut replace_existing = false;
                if fs::symlink_metadata(&dst).is_ok() {
                    if op == "move" && src == dst {
                        continue;
                    }
                    let decision = if let Some(ref d) = apply_all {
                        d.clone()
                    } else {
                        let dst_meta = fs::symlink_metadata(&dst).ok();
                        let conflict = TransferConflictInfo {
                            source_path: src.clone(),
                            target_path: dst.clone(),
                            item_name: name.clone(),
                            is_dir,
                            source_size: if is_dir { 0 } else { src_meta.len() },
                            target_size: dst_meta
                                .as_ref()
                                .map(|m| if m.is_dir() { 0 } else { m.len() })
                                .unwrap_or(0),
                            source_modified_ms: 0,
                            target_modified_ms: 0,
                            remaining_items: total_items.saturating_sub(idx),
                        };
                        ctrl.prepare_conflict();
                        emit(TransferProgressEvent {
                            job_id: jid.clone(),
                            operation: op.clone(),
                            status: "conflict".to_string(),
                            visible: true,
                            current_item: name.clone(),
                            source_dir: compute_posix_parent_path(&src).unwrap_or_default(),
                            target_dir: target_dir.clone(),
                            total_items,
                            completed_items: completed_paths.len(),
                            total_bytes: 0,
                            transferred_bytes: 0,
                            speed_bytes_per_sec: 0,
                            eta_seconds: None,
                            conflict: Some(conflict),
                            completed_paths: completed_paths.clone(),
                            affected_dirs: affected_dirs.iter().cloned().collect(),
                            error: None,
                        });
                        let (dec, all) = ctrl.wait_for_conflict_decision();
                        if all && !dec.eq_ignore_ascii_case("cancel") {
                            apply_all = Some(dec.clone());
                        }
                        dec
                    };
                    match decision.to_lowercase().as_str() {
                        "cancel" => {
                            was_canceled = true;
                            break;
                        }
                        "skip" => continue,
                        "keep_both" => {
                            dst = posix_unique_child(&target_dir, &name, is_dir);
                        }
                        "replace" => {
                            replace_existing = true;
                        }
                        _ => continue,
                    }
                }

                if op == "move" {
                    let mut staged_bak: Option<String> = None;
                    let mut can_rename = true;
                    if replace_existing {
                        let bak = format!(
                            "{target_dir}/.__prismbar_bak_{}_{}_{}",
                            std::process::id(),
                            jid,
                            idx
                        );
                        if fs::rename(&dst, &bak).is_ok() {
                            staged_bak = Some(bak);
                        } else {
                            can_rename = false;
                        }
                    }
                    if can_rename && fs::rename(&src, &dst).is_ok() {
                        if let Some(bak) = staged_bak.take() {
                            let _ = posix_remove_path(Path::new(&bak));
                        }
                        moved.push(UndoMovePair {
                            from_path: src.clone(),
                            to_path: dst.clone(),
                        });
                    } else {
                        if let Some(bak) = staged_bak.take() {
                            let _ = fs::rename(&bak, &dst);
                        }
                        if replace_existing {
                            if let Err(e) = posix_remove_path(Path::new(&dst)) {
                                err_out = Some(e);
                                break;
                            }
                        }
                        match posix_copy_tree(Path::new(&src), Path::new(&dst), &ctrl) {
                            Ok(true) => {
                                if let Err(e) = posix_remove_path(Path::new(&src)) {
                                    err_out = Some(e);
                                    break;
                                }
                                moved.push(UndoMovePair {
                                    from_path: src.clone(),
                                    to_path: dst.clone(),
                                });
                            }
                            Ok(false) => {
                                was_canceled = true;
                                break;
                            }
                            Err(e) => {
                                err_out = Some(e);
                                break;
                            }
                        }
                    }
                } else {
                    if replace_existing {
                        if let Err(e) = posix_remove_path(Path::new(&dst)) {
                            err_out = Some(e);
                            break;
                        }
                    }
                    match posix_copy_tree(Path::new(&src), Path::new(&dst), &ctrl) {
                        Ok(true) => {}
                        Ok(false) => {
                            was_canceled = true;
                            break;
                        }
                        Err(e) => {
                            err_out = Some(e);
                            break;
                        }
                    }
                }
                fsize.invalidate_path_and_ancestors(&src);
                fsize.invalidate_path_and_ancestors(&dst);
                completed_paths.push(dst);
            }
            if !moved.is_empty() {
                undo.push(UndoEntry::Move {
                    label: format!("Перемещение ({})", moved.len()),
                    pairs: moved,
                });
            }
            emit(TransferProgressEvent {
                job_id: jid.clone(),
                operation: op,
                status: if was_canceled {
                    "canceled".to_string()
                } else if err_out.is_some() {
                    "error".to_string()
                } else {
                    "completed".to_string()
                },
                visible: false,
                current_item: String::new(),
                source_dir: String::new(),
                target_dir: target_dir.clone(),
                total_items,
                completed_items: completed_paths.len(),
                total_bytes: 0,
                transferred_bytes: 0,
                speed_bytes_per_sec: 0,
                eta_seconds: None,
                conflict: None,
                completed_paths,
                affected_dirs: affected_dirs.into_iter().collect(),
                error: err_out,
            });
            lock_unpoisoned(&jobs).remove(&jid);
        });
        Ok(job_id)
    }
}

pub fn fs_set_attributes(
    paths: Vec<String>,
    _hidden: Option<bool>,
    readonly: Option<bool>,
) -> Result<usize, String> {
    if paths.is_empty() {
        return Err("Не выбраны объекты".to_string());
    }
    let mut count = 0usize;
    if let Some(ro) = readonly {
        for raw in &paths {
            let norm = normalize_posix_path(raw)?;
            let mut perms = fs::metadata(&norm)
                .map_err(|e| format!("Элемент не найден: {e}"))?
                .permissions();
            perms.set_readonly(ro);
            fs::set_permissions(&norm, perms)
                .map_err(|e| format!("Не удалось изменить права: {e}"))?;
            count += 1;
        }
    }
    Ok(count)
}

pub fn open_native_properties_macos(_paths: Vec<String>) -> Result<(), String> {
    Err("Системные свойства Windows доступны только на Windows".to_string())
}

pub fn start_outbound_drag_macos(_paths: Vec<String>) -> Result<String, String> {
    Ok("unsupported".to_string())
}

// ---------------------------------------------------------------------------
// Story 2.4: Context Menu Extras, ZIP Compress/Extract & Shell Fallback (macOS)
// ---------------------------------------------------------------------------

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

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    #[serde(default)]
    pub extended: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NativeMenuResult {
    pub invoked: bool,
    pub verb: Option<String>,
    pub canceled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZipCompressRequest {
    pub sources: Vec<String>,
    #[serde(default)]
    pub target_dir: Option<String>,
    #[serde(default)]
    pub archive_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZipExtractRequest {
    pub archive_path: String,
    #[serde(default)]
    pub target_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvokeShellVerbRequest {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenWithInvokeRequest {
    pub path: String,
    pub app_id: String,
    #[serde(default)]
    pub exe_path: Option<String>,
}

const MAC_COMPOUND_ARCHIVE_SUFFIXES: &[&str] = &[
    ".tar.gz",
    ".tar.bz2",
    ".tar.xz",
    ".tar.zst",
    ".tar.lz",
    ".tar.lzma",
    ".tar.br",
];

const MAC_SINGLE_ARCHIVE_SUFFIXES: &[&str] = &[
    ".zip", ".7z", ".rar", ".tar", ".tgz", ".tbz", ".tbz2", ".txz", ".tzst", ".gz", ".bz2",
    ".xz", ".zst", ".cbz", ".jar", ".war", ".apk", ".whl",
];

fn mac_archive_extract_folder_stem(archive_name: &str) -> String {
    let trimmed = archive_name.trim();
    let lower = trimmed.to_ascii_lowercase();
    let mut stripped = trimmed;
    let mut matched = false;
    for suffix in MAC_COMPOUND_ARCHIVE_SUFFIXES {
        if lower.ends_with(suffix) && trimmed.len() >= suffix.len() {
            stripped = &trimmed[..trimmed.len() - suffix.len()];
            matched = true;
            break;
        }
    }
    if !matched {
        for suffix in MAC_SINGLE_ARCHIVE_SUFFIXES {
            if lower.ends_with(suffix) && trimmed.len() >= suffix.len() {
                stripped = &trimmed[..trimmed.len() - suffix.len()];
                break;
            }
        }
    }
    let cleaned = stripped.trim().trim_end_matches(['.', ' ']);
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." || cleaned.contains('/') {
        "Архив".to_string()
    } else {
        cleaned.to_string()
    }
}

fn mac_is_tar_handled_archive(archive_path: &str) -> bool {
    let low = archive_path.trim().to_ascii_lowercase();
    MAC_COMPOUND_ARCHIVE_SUFFIXES.iter().any(|s| low.ends_with(s))
        || [
            ".tar", ".tgz", ".tbz", ".tbz2", ".txz", ".tzst", ".7z", ".rar",
        ]
        .iter()
        .any(|s| low.ends_with(s))
}

fn mac_posix_unique_folder(target_dir: &str, desired_name: &str) -> String {
    let first = if target_dir == "/" {
        format!("/{desired_name}")
    } else {
        format!("{target_dir}/{desired_name}")
    };
    if fs::symlink_metadata(&first).is_err() {
        first
    } else {
        posix_unique_child(target_dir, desired_name, true)
    }
}

fn mac_plan_single_root(
    archive_name: &str,
    entries: &[(Option<PathBuf>, bool)],
) -> (String, Option<String>, bool) {
    let fallback_stem = mac_archive_extract_folder_stem(archive_name);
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
        if first_str.eq_ignore_ascii_case("__MACOSX") {
            saw_macosx = true;
            continue;
        }
        saw_non_macosx = true;
        let has_nested = comps.next().is_some();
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
            return (root_name.clone(), Some(root_name), saw_macosx);
        }
    }
    (fallback_stem, None, false)
}

fn mac_verify_tree_confined(dir: &Path, canonical_root: &Path) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("Не удалось проверить распакованные файлы: {e}"))?;
    for item in entries {
        let item = item.map_err(|e| format!("Ошибка чтения распакованного файла: {e}"))?;
        let p = item.path();
        let meta = fs::symlink_metadata(&p)
            .map_err(|e| format!("Не удалось проверить атрибуты файла: {e}"))?;
        if meta.file_type().is_symlink() {
            let resolved = fs::canonicalize(&p).map_err(|_| {
                "Архив содержит небезопасную ссылку за пределы папки (Zip-Slip)".to_string()
            })?;
            if !resolved.starts_with(canonical_root) {
                return Err(
                    "Архив содержит небезопасную ссылку за пределы папки (Zip-Slip)".to_string(),
                );
            }
            continue;
        }
        if meta.is_dir() {
            let resolved = fs::canonicalize(&p).map_err(|_| {
                "Архив содержит небезопасный путь (Zip-Slip)".to_string()
            })?;
            if !resolved.starts_with(canonical_root) {
                return Err("Архив содержит небезопасный путь (Zip-Slip)".to_string());
            }
            mac_verify_tree_confined(&p, canonical_root)?;
        }
    }
    Ok(())
}

fn sanitize_posix_zip_rel(raw_name: &str) -> Result<Option<PathBuf>, String> {
    if raw_name.is_empty() {
        return Err("Архив содержит запись с пустым путём".to_string());
    }
    if raw_name.contains('\0') {
        return Err("Архив содержит небезопасный путь".to_string());
    }
    let normalized = raw_name.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err("Архив содержит абсолютный путь".to_string());
    }
    let trimmed = normalized.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Архив содержит пустой путь".to_string());
    }
    let mut out = PathBuf::new();
    let mut saw_dot = false;
    for seg in trimmed.split('/') {
        if seg.is_empty() {
            continue;
        }
        if seg == ".." {
            return Err("Архив содержит путь выхода за пределы каталога".to_string());
        }
        if seg == "." {
            saw_dot = true;
            continue;
        }
        out.push(seg);
    }
    if out.as_os_str().is_empty() {
        if saw_dot {
            return Ok(None);
        }
        return Err("Архив содержит пустой путь".to_string());
    }
    Ok(Some(out))
}

impl ExplorerTransferManager {
    pub fn start_zip_compress<F>(&self, req: ZipCompressRequest, emit: F) -> Result<String, String>
    where
        F: Fn(TransferProgressEvent) + Send + Sync + 'static,
    {
        if req.sources.is_empty() {
            return Err("Не выбраны объекты для сжатия".to_string());
        }
        let mut sources = Vec::new();
        for raw in &req.sources {
            if is_virtual_uri(raw) {
                return Err("Сжатие недоступно для виртуальных разделов".to_string());
            }
            let norm = normalize_posix_path(raw)?;
            if norm == "/" {
                return Err("Нельзя сжать корневой каталог".to_string());
            }
            sources.push(norm);
        }
        let parent_dir = match req.target_dir {
            Some(ref d) if !d.trim().is_empty() => normalize_posix_path(d)?,
            _ => compute_posix_parent_path(&sources[0])
                .ok_or_else(|| "Не удалось определить папку назначения".to_string())?,
        };
        let base_stem = if sources.len() == 1 {
            let p = Path::new(&sources[0]);
            if p.is_dir() {
                p.file_name().and_then(|s| s.to_str()).unwrap_or("archive").to_string()
            } else {
                p.file_stem().and_then(|s| s.to_str()).unwrap_or("archive").to_string()
            }
        } else {
            Path::new(&parent_dir)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("archive")
                .to_string()
        };
        let requested_name = if let Some(raw_name) = req
            .archive_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let clean = validate_posix_filename(raw_name)?;
            if clean.to_ascii_lowercase().ends_with(".zip") {
                clean
            } else {
                format!("{clean}.zip")
            }
        } else {
            format!("{base_stem}.zip")
        };
        let mut final_path = if parent_dir == "/" {
            format!("/{requested_name}")
        } else {
            format!("{parent_dir}/{requested_name}")
        };
        if fs::symlink_metadata(&final_path).is_ok() {
            final_path = posix_unique_child(&parent_dir, &requested_name, false);
        }

        let job_id = format!("zip-{}", self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1);
        let ctrl = Arc::new(MacTransferControl {
            state: Mutex::new((false, false, false, None)),
            cvar: Condvar::new(),
        });
        lock_unpoisoned(&self.jobs).insert(job_id.clone(), Arc::clone(&ctrl));
        let jobs = Arc::clone(&self.jobs);
        let jid = job_id.clone();
        let fsize = Arc::clone(&self.folder_sizes);
        thread::spawn(move || {
            let pid = std::process::id();
            let temp_path = if parent_dir == "/" {
                format!("/.__prismbar_zip_{pid}_{jid}.tmp")
            } else {
                format!("{parent_dir}/.__prismbar_zip_{pid}_{jid}.tmp")
            };
            let mut was_canceled = false;
            let mut added_any = false;
            let res: Result<(), String> = (|| {
                let file = fs::File::create(&temp_path)
                    .map_err(|e| format!("Не удалось создать архив: {e}"))?;
                let mut writer = zip::ZipWriter::new(file);
                let opts = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated);
                for src in &sources {
                    if ctrl.wait_if_paused() || ctrl.is_canceled() {
                        was_canceled = true;
                        return Ok(());
                    }
                    if src == &temp_path || src == &final_path {
                        continue;
                    }
                    let p = Path::new(src);
                    let meta = fs::symlink_metadata(p)
                        .map_err(|e| format!("Исходный объект не найден ({src}): {e}"))?;
                    if meta.file_type().is_symlink() {
                        continue;
                    }
                    let root_name = p
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("item")
                        .to_string();
                    if meta.is_dir() {
                        let mut stack = vec![(p.to_path_buf(), root_name)];
                        while let Some((dir, rel)) = stack.pop() {
                            if ctrl.wait_if_paused() || ctrl.is_canceled() {
                                was_canceled = true;
                                return Ok(());
                            }
                            let _ = writer.add_directory(format!("{rel}/"), opts);
                            added_any = true;
                            if let Ok(rd) = fs::read_dir(&dir) {
                                for entry in rd.flatten() {
                                    if ctrl.wait_if_paused() || ctrl.is_canceled() {
                                        was_canceled = true;
                                        return Ok(());
                                    }
                                    if entry.file_type().map(|ft| ft.is_symlink()).unwrap_or(false) {
                                        continue;
                                    }
                                    let child = entry.path();
                                    let child_str = child.to_string_lossy();
                                    if child_str == temp_path || child_str == final_path {
                                        continue;
                                    }
                                    let cname = entry.file_name().to_string_lossy().to_string();
                                    let child_rel = format!("{rel}/{cname}");
                                    if child.is_dir() {
                                        stack.push((child, child_rel));
                                    } else if let Ok(mut f) = fs::File::open(&child) {
                                        writer
                                            .start_file(&child_rel, opts)
                                            .map_err(|e| format!("Ошибка записи ZIP: {e}"))?;
                                        std::io::copy(&mut f, &mut writer)
                                            .map_err(|e| format!("Ошибка сжатия: {e}"))?;
                                        added_any = true;
                                    }
                                }
                            }
                        }
                    } else {
                        let mut f = fs::File::open(p)
                            .map_err(|e| format!("Не удалось открыть файл: {e}"))?;
                        writer
                            .start_file(&root_name, opts)
                            .map_err(|e| format!("Ошибка записи ZIP: {e}"))?;
                        std::io::copy(&mut f, &mut writer)
                            .map_err(|e| format!("Ошибка сжатия: {e}"))?;
                        added_any = true;
                    }
                }
                if !added_any {
                    return Err("Нет доступных файлов или папок для сжатия в ZIP-архив".to_string());
                }
                writer
                    .finish()
                    .map_err(|e| format!("Не удалось завершить архив: {e}"))?;
                fs::rename(&temp_path, &final_path)
                    .map_err(|e| format!("Не удалось сохранить архив: {e}"))?;
                Ok(())
            })();
            if was_canceled || res.is_err() {
                let _ = fs::remove_file(&temp_path);
            }
            fsize.invalidate_path_and_ancestors(&parent_dir);
            let status = if was_canceled {
                "canceled"
            } else if res.is_ok() {
                "completed"
            } else {
                "error"
            };
            emit(TransferProgressEvent {
                job_id: jid.clone(),
                operation: "zip".to_string(),
                status: status.to_string(),
                visible: false,
                current_item: String::new(),
                source_dir: parent_dir.clone(),
                target_dir: parent_dir.clone(),
                total_items: sources.len(),
                completed_items: if status == "completed" { sources.len() } else { 0 },
                total_bytes: 0,
                transferred_bytes: 0,
                speed_bytes_per_sec: 0,
                eta_seconds: None,
                conflict: None,
                completed_paths: if status == "completed" {
                    vec![final_path]
                } else {
                    Vec::new()
                },
                affected_dirs: vec![parent_dir],
                error: if was_canceled { None } else { res.err() },
            });
            lock_unpoisoned(&jobs).remove(&jid);
        });
        Ok(job_id)
    }

    pub fn start_zip_extract<F>(&self, req: ZipExtractRequest, emit: F) -> Result<String, String>
    where
        F: Fn(TransferProgressEvent) + Send + Sync + 'static,
    {
        if is_virtual_uri(&req.archive_path) {
            return Err("Распаковка недоступна для виртуального раздела".to_string());
        }
        let archive_norm = normalize_posix_path(&req.archive_path)?;
        let target_dir = match req.target_dir {
            Some(ref d) if !d.trim().is_empty() => normalize_posix_path(d)?,
            _ => compute_posix_parent_path(&archive_norm)
                .ok_or_else(|| "Не удалось определить папку назначения".to_string())?,
        };
        let archive_file_name = Path::new(&archive_norm)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Архив")
            .to_string();
        let job_id = format!("unzip-{}", self.seq.fetch_add(1, AtomicOrdering::Relaxed) + 1);
        let ctrl = Arc::new(MacTransferControl {
            state: Mutex::new((false, false, false, None)),
            cvar: Condvar::new(),
        });
        lock_unpoisoned(&self.jobs).insert(job_id.clone(), Arc::clone(&ctrl));
        let jobs = Arc::clone(&self.jobs);
        let jid = job_id.clone();
        let fsize = Arc::clone(&self.folder_sizes);
        thread::spawn(move || {
            let pid = std::process::id();
            let mut extracted_count = 0usize;
            let mut completed_paths: Vec<String> = Vec::new();
            let mut was_canceled = false;
            let mut apply_all: Option<String> = None;
            let res: Result<(), String> = (|| {
                if mac_is_tar_handled_archive(&archive_norm) {
                    let list_out = std::process::Command::new("/usr/bin/tar")
                        .arg("-tf")
                        .arg(&archive_norm)
                        .output()
                        .map_err(|e| format!("Не удалось запустить распаковщик архивов: {e}"))?;
                    if !list_out.status.success() {
                        return Err("Повреждённый или неподдерживаемый архив".to_string());
                    }
                    let listing = String::from_utf8_lossy(&list_out.stdout);
                    let mut entry_count = 0usize;
                    for line in listing.lines() {
                        if line.contains('\0') {
                            return Err("Архив содержит небезопасный путь (Zip-Slip)".to_string());
                        }
                        let t = line.trim_end_matches(['\r', '\n']);
                        if t.trim().is_empty() {
                            continue;
                        }
                        entry_count += 1;
                        if entry_count > 100_000 {
                            return Err(
                                "Архив содержит слишком много записей для безопасной распаковки"
                                    .to_string(),
                            );
                        }
                        if t.starts_with('/')
                            || t.starts_with('\\')
                            || t.split(|c| c == '/' || c == '\\').any(|s| s == "..")
                        {
                            return Err("Архив содержит небезопасный путь (Zip-Slip)".to_string());
                        }
                    }
                    let staging_path = if target_dir == "/" {
                        format!("/.__prismbar_extract_{pid}_{jid}")
                    } else {
                        format!("{target_dir}/.__prismbar_extract_{pid}_{jid}")
                    };
                    fs::create_dir_all(&staging_path)
                        .map_err(|e| format!("Ошибка создания папки распаковки: {e}"))?;
                    let stage_res: Result<String, String> = (|| {
                        let extract_out = std::process::Command::new("/usr/bin/tar")
                            .arg("-xf")
                            .arg(&archive_norm)
                            .arg("-C")
                            .arg(&staging_path)
                            .output()
                            .map_err(|e| format!("Не удалось распаковать архив: {e}"))?;
                        if !extract_out.status.success() {
                            return Err("Повреждённый или неподдерживаемый архив".to_string());
                        }
                        let canonical_staging = fs::canonicalize(&staging_path)
                            .map_err(|e| format!("Папка распаковки недоступна: {e}"))?;
                        mac_verify_tree_confined(Path::new(&staging_path), &canonical_staging)?;

                        let mut top_entries: Vec<(String, PathBuf, bool)> = Vec::new();
                        for entry in fs::read_dir(&staging_path)
                            .map_err(|e| format!("Ошибка чтения папки распаковки: {e}"))?
                        {
                            let entry = entry.map_err(|e| format!("Ошибка чтения папки: {e}"))?;
                            let name = entry.file_name().to_string_lossy().to_string();
                            let path = entry.path();
                            let is_dir = fs::symlink_metadata(&path)
                                .map(|m| m.is_dir())
                                .unwrap_or(false);
                            top_entries.push((name, path, is_dir));
                        }
                        let non_macosx: Vec<&(String, PathBuf, bool)> = top_entries
                            .iter()
                            .filter(|(n, _, _)| !n.eq_ignore_ascii_case("__MACOSX"))
                            .collect();
                        if non_macosx.len() == 1 && non_macosx[0].2 {
                            let dest = mac_posix_unique_folder(&target_dir, &non_macosx[0].0);
                            fs::rename(&non_macosx[0].1, &dest).map_err(|e| {
                                format!("Ошибка перемещения распакованной папки: {e}")
                            })?;
                            let _ = fs::remove_dir_all(&staging_path);
                            Ok(dest)
                        } else {
                            let stem = mac_archive_extract_folder_stem(&archive_file_name);
                            let dest = mac_posix_unique_folder(&target_dir, &stem);
                            fs::rename(&staging_path, &dest).map_err(|e| {
                                format!("Ошибка сохранения распакованной папки: {e}")
                            })?;
                            Ok(dest)
                        }
                    })();
                    let final_dest = match stage_res {
                        Ok(dest) => dest,
                        Err(err) => {
                            let _ = fs::remove_dir_all(&staging_path);
                            return Err(err);
                        }
                    };
                    extracted_count = entry_count.max(1);
                    completed_paths.push(final_dest);
                    return Ok(());
                }

                let file = fs::File::open(&archive_norm)
                    .map_err(|e| format!("Не удалось открыть архив: {e}"))?;
                let mut archive = zip::ZipArchive::new(file)
                    .map_err(|e| format!("Повреждённый или неподдерживаемый ZIP-архив: {e}"))?;
                let total_entries = archive.len();
                let mut rels: Vec<(usize, Option<PathBuf>, bool, u64)> =
                    Vec::with_capacity(total_entries);
                let mut plan_input: Vec<(Option<PathBuf>, bool)> =
                    Vec::with_capacity(total_entries);
                for idx in 0..total_entries {
                    let entry = archive
                        .by_index(idx)
                        .map_err(|e| format!("Ошибка чтения ZIP: {e}"))?;
                    if entry.enclosed_name().is_none() {
                        return Err("Архив содержит небезопасный путь (Zip-Slip)".to_string());
                    }
                    let raw_name = entry
                        .name()
                        .map_err(|e| format!("Ошибка чтения имени ZIP: {e}"))?;
                    let rel = sanitize_posix_zip_rel(raw_name.as_ref())?;
                    if rel.is_none() && !entry.is_dir() {
                        return Err("Архив содержит некорректный путь".to_string());
                    }
                    plan_input.push((rel.clone(), entry.is_dir()));
                    rels.push((idx, rel, entry.is_dir(), entry.size()));
                }
                let (desired_folder, strip_root, skip_macosx) =
                    mac_plan_single_root(&archive_file_name, &plan_input);
                let dest_folder_path = mac_posix_unique_folder(&target_dir, &desired_folder);
                fs::create_dir_all(&dest_folder_path)
                    .map_err(|e| format!("Ошибка создания папки распаковки: {e}"))?;

                let mut wrote_any = false;
                for (pos, (idx, rel_opt, is_dir, entry_size)) in rels.into_iter().enumerate() {
                    if ctrl.wait_if_paused() || ctrl.is_canceled() {
                        was_canceled = true;
                        if !wrote_any {
                            let _ = fs::remove_dir(&dest_folder_path);
                        }
                        return Ok(());
                    }
                    let Some(raw_rel) = rel_opt else {
                        continue;
                    };
                    let first_seg = raw_rel
                        .components()
                        .next()
                        .map(|c| c.as_os_str().to_string_lossy().to_string())
                        .unwrap_or_default();
                    if skip_macosx && first_seg.eq_ignore_ascii_case("__MACOSX") {
                        continue;
                    }
                    let rel = if let Some(ref root_prefix) = strip_root {
                        if first_seg.to_lowercase() == root_prefix.to_lowercase() {
                            let stripped: PathBuf = raw_rel.components().skip(1).collect();
                            if stripped.as_os_str().is_empty() {
                                continue;
                            }
                            stripped
                        } else {
                            raw_rel
                        }
                    } else {
                        raw_rel
                    };

                    let mut out_path = Path::new(&dest_folder_path).join(&rel);
                    if is_dir {
                        let _ = fs::create_dir_all(&out_path);
                        wrote_any = true;
                        continue;
                    }
                    let parent = out_path
                        .parent()
                        .unwrap_or_else(|| Path::new(&dest_folder_path))
                        .to_path_buf();
                    fs::create_dir_all(&parent)
                        .map_err(|e| format!("Ошибка создания папки: {e}"))?;

                    let mut replace_existing = false;
                    if fs::symlink_metadata(&out_path).is_ok() {
                        let item_name = out_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file")
                            .to_string();
                        let decision = if let Some(ref d) = apply_all {
                            d.clone()
                        } else {
                            let dst_meta = fs::symlink_metadata(&out_path).ok();
                            let conflict = TransferConflictInfo {
                                source_path: format!("{archive_norm}/{}", rel.display()),
                                target_path: out_path.to_string_lossy().to_string(),
                                item_name: item_name.clone(),
                                is_dir: false,
                                source_size: entry_size,
                                target_size: dst_meta
                                    .as_ref()
                                    .map(|m| if m.is_dir() { 0 } else { m.len() })
                                    .unwrap_or(0),
                                source_modified_ms: 0,
                                target_modified_ms: 0,
                                remaining_items: total_entries.saturating_sub(pos),
                            };
                            ctrl.prepare_conflict();
                            emit(TransferProgressEvent {
                                job_id: jid.clone(),
                                operation: "unzip".to_string(),
                                status: "conflict".to_string(),
                                visible: true,
                                current_item: item_name.clone(),
                                source_dir: target_dir.clone(),
                                target_dir: target_dir.clone(),
                                total_items: total_entries,
                                completed_items: extracted_count,
                                total_bytes: 0,
                                transferred_bytes: 0,
                                speed_bytes_per_sec: 0,
                                eta_seconds: None,
                                conflict: Some(conflict),
                                completed_paths: vec![dest_folder_path.clone()],
                                affected_dirs: vec![target_dir.clone()],
                                error: None,
                            });
                            let (dec, all) = ctrl.wait_for_conflict_decision();
                            if all && !dec.eq_ignore_ascii_case("cancel") {
                                apply_all = Some(dec.clone());
                            }
                            dec
                        };
                        match decision.to_lowercase().as_str() {
                            "cancel" => {
                                was_canceled = true;
                                return Ok(());
                            }
                            "skip" => continue,
                            "keep_both" => {
                                let parent_str = parent.to_string_lossy().to_string();
                                out_path = PathBuf::from(posix_unique_child(
                                    &parent_str,
                                    &item_name,
                                    false,
                                ));
                            }
                            "replace" => {
                                replace_existing = true;
                            }
                            _ => continue,
                        }
                    }

                    let tmp_path = parent.join(format!(".__prismbar_unzip_{pid}_{jid}_{idx}.tmp"));
                    let write_res: Result<(), String> = (|| {
                        let mut entry = archive
                            .by_index(idx)
                            .map_err(|e| format!("Ошибка чтения ZIP: {e}"))?;
                        let mut out_file = fs::File::create(&tmp_path)
                            .map_err(|e| format!("Ошибка создания файла: {e}"))?;
                        std::io::copy(&mut entry, &mut out_file)
                            .map_err(|e| format!("Ошибка распаковки файла: {e}"))?;
                        out_file
                            .flush()
                            .map_err(|e| format!("Ошибка записи файла: {e}"))?;
                        Ok(())
                    })();
                    if let Err(e) = write_res {
                        let _ = fs::remove_file(&tmp_path);
                        return Err(e);
                    }
                    if replace_existing && fs::symlink_metadata(&out_path).is_ok() {
                        let _ = posix_remove_path(&out_path);
                    }
                    if let Err(e) = fs::rename(&tmp_path, &out_path) {
                        let _ = fs::remove_file(&tmp_path);
                        return Err(format!("Ошибка сохранения файла: {e}"));
                    }
                    wrote_any = true;
                    extracted_count += 1;
                }
                completed_paths.push(dest_folder_path);
                Ok(())
            })();
            fsize.invalidate_path_and_ancestors(&target_dir);
            let status = if was_canceled {
                "canceled"
            } else if res.is_ok() {
                "completed"
            } else {
                "error"
            };
            emit(TransferProgressEvent {
                job_id: jid.clone(),
                operation: "unzip".to_string(),
                status: status.to_string(),
                visible: false,
                current_item: String::new(),
                source_dir: target_dir.clone(),
                target_dir: target_dir.clone(),
                total_items: extracted_count.max(1),
                completed_items: extracted_count,
                total_bytes: 0,
                transferred_bytes: 0,
                speed_bytes_per_sec: 0,
                eta_seconds: None,
                conflict: None,
                completed_paths,
                affected_dirs: vec![target_dir],
                error: if was_canceled { None } else { res.err() },
            });
            lock_unpoisoned(&jobs).remove(&jid);
        });
        Ok(job_id)
    }
}

pub fn fs_run_as_admin(_path: &str) -> Result<(), String> {
    Err("Запуск от имени администратора поддерживается только на Windows".to_string())
}

pub fn fs_get_context_menu_extras(
    _paths: Vec<String>,
    _dir_path: Option<String>,
) -> Result<ContextMenuExtras, String> {
    Ok(ContextMenuExtras::default())
}

pub fn fs_open_with_app(req: OpenWithInvokeRequest) -> Result<(), String> {
    let norm = normalize_posix_path(&req.path)?;
    if let Some(app) = req.exe_path.as_deref().filter(|s| !s.trim().is_empty()) {
        Command::new("open")
            .args(["-a", app, &norm])
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Не удалось открыть файл: {e}"))
    } else {
        Command::new("open")
            .arg(&norm)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Не удалось открыть файл: {e}"))
    }
}

pub fn open_with_dialog_macos(_path: String) -> Result<(), String> {
    Err("Системный диалог «Открыть с помощью» Windows доступен только на Windows".to_string())
}

pub fn fs_invoke_shell_verb_macos(_req: InvokeShellVerbRequest) -> Result<(), String> {
    Err("Расширения контекстного меню Windows доступны только на Windows".to_string())
}

pub fn show_native_context_menu_macos(_req: NativeMenuRequest) -> Result<NativeMenuResult, String> {
    Err("Системное контекстное меню Windows доступно только на Windows".to_string())
}

// ======================= STORY 2.5: QUICKLOOK & PRISMQL PROTOCOL (macOS PARITY) =======================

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpRangeError {
    Malformed,
    Unsatisfiable,
}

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
        "png" => ("image", "image/png"),
        "jpg" | "jpeg" => ("image", "image/jpeg"),
        "webp" => ("image", "image/webp"),
        "gif" => ("image", "image/gif"),
        "svg" => ("image", "image/svg+xml"),
        "bmp" => ("image", "image/bmp"),
        "ico" => ("image", "image/x-icon"),
        "avif" => ("image", "image/avif"),
        "mp4" | "m4v" => ("video", "video/mp4"),
        "webm" => ("video", "video/webm"),
        "mkv" => ("video", "video/x-matroska"),
        "mov" => ("video", "video/quicktime"),
        "mp3" => ("audio", "audio/mpeg"),
        "wav" => ("audio", "audio/wav"),
        "flac" => ("audio", "audio/flac"),
        "ogg" | "opus" => ("audio", "audio/ogg"),
        "m4a" | "aac" => ("audio", "audio/mp4"),
        "pdf" => ("pdf", "application/pdf"),
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "json" | "jsonc" | "toml"
        | "yaml" | "yml" | "css" | "scss" | "sass" | "less" | "html" | "htm" | "xml" | "md"
        | "markdown" | "txt" | "log" | "csv" | "tsv" | "ini" | "cfg" | "conf" | "env"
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
        "md" | "markdown" => "markdown",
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
        "" => match name.trim().to_ascii_lowercase().as_str() {
            "dockerfile" | "makefile" => "shell",
            ".env" | ".editorconfig" | ".npmrc" => "ini",
            _ => "plaintext",
        },
        _ => "plaintext",
    }
}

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

pub fn parse_single_http_range(
    range_header: &str,
    total_len: u64,
    max_chunk: u64,
) -> Result<(u64, u64), HttpRangeError> {
    let trimmed = range_header.trim();
    let spec = if trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("bytes=") {
        trimmed[6..].trim()
    } else {
        return Err(HttpRangeError::Malformed);
    };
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
        let end = (total_len - 1).min(start.saturating_add(eff_max - 1));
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
    Ok((start, raw_end.min(start.saturating_add(eff_max - 1))))
}

pub fn resolve_prismql_cors_origin(origin_header: Option<&str>) -> &'static str {
    if let Some(raw) = origin_header.map(str::trim) {
        if raw.eq_ignore_ascii_case("tauri://localhost") {
            return "tauri://localhost";
        }
        if raw.eq_ignore_ascii_case("http://tauri.localhost") {
            return "http://tauri.localhost";
        }
        if raw.eq_ignore_ascii_case("https://tauri.localhost") {
            return "https://tauri.localhost";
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
        "tauri://localhost"
    }
}

fn read_quicklook_text_posix(
    path: &Path,
    total_size_bytes: u64,
    max_bytes: usize,
) -> Result<(Option<String>, bool, bool, u64), String> {
    let mut file = fs::File::open(path).map_err(|e| format!("Не удалось открыть файл: {e}"))?;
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
    Ok((Some(candidate.to_string()), truncated, false, candidate.len() as u64))
}

fn prismql_base_headers(cors_origin: &'static str) -> Vec<(String, String)> {
    vec![
        ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
        ("Cache-Control".to_string(), "no-store".to_string()),
        ("Access-Control-Allow-Origin".to_string(), cors_origin.to_string()),
        ("Vary".to_string(), "Origin".to_string()),
        ("Access-Control-Allow-Methods".to_string(), "GET, HEAD, OPTIONS".to_string()),
        ("Access-Control-Allow-Headers".to_string(), "Range, Content-Type".to_string()),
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
        if is_virtual_uri(path) {
            let trimmed = path.trim().to_ascii_lowercase();
            let name = match trimmed.as_str() {
                "explorer://recent" => "Недавние",
                "explorer://trash" => "Корзина",
                "explorer://network" => "Сеть",
                _ => "Раздел",
            };
            return Ok(QuickLookSession {
                token: None,
                url: None,
                kind: "folder".to_string(),
                mime: "inode/directory".to_string(),
                name: name.to_string(),
                path: trimmed,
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
        let norm = normalize_posix_path(path)?;
        let p = Path::new(&norm);
        let meta = fs::metadata(p).map_err(|e| format!("Элемент не найден: {e}"))?;
        let raw_is_dir = meta.is_dir();
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| norm.clone());
        let is_app = raw_is_dir && is_app_bundle_name(&name);
        let is_dir = raw_is_dir && !is_app;
        let extension = if is_dir {
            String::new()
        } else if is_app {
            "app".to_string()
        } else {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default()
        };
        let (category, _has_preview) = classify_entry(is_dir, &extension);
        let modified_ms = metadata_modified_ms(&meta);
        let created_ms = metadata_created_ms(&meta);
        let parent_path = compute_posix_parent_path(&norm);
        let is_hidden = is_hidden_posix_name(&name);
        let is_readonly = meta.permissions().readonly();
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

        let size_bytes = meta.len();
        let cached_sha256 = self.get_cached_sha256(&norm);

        if base_kind == "text" {
            let (text_content, text_truncated, is_binary, text_bytes_read) =
                read_quicklook_text_posix(p, size_bytes, PRISMQL_TEXT_MAX_BYTES)?;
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
            let url = format!("prismql://localhost/{token}");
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
            return PrismQlHttpResponse { status: 204, headers, body: Vec::new() };
        }
        let is_head = method.eq_ignore_ascii_case("HEAD");
        let is_get = method.eq_ignore_ascii_case("GET");
        if !is_head && !is_get {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Allow".to_string(), "GET, HEAD, OPTIONS".to_string()));
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse { status: 405, headers, body: Vec::new() };
        }
        let Some(token) = extract_prismql_token_from_uri_path(uri_path) else {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse { status: 404, headers, body: Vec::new() };
        };
        let Some(entry) = lock_unpoisoned(&self.quicklook).resolve(token) else {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse { status: 404, headers, body: Vec::new() };
        };
        let Ok(mut file) = fs::File::open(&entry.path) else {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse { status: 404, headers, body: Vec::new() };
        };
        let Ok(meta) = file.metadata() else {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse { status: 404, headers, body: Vec::new() };
        };
        if meta.is_dir() {
            let mut headers = prismql_base_headers(cors_origin);
            headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse { status: 404, headers, body: Vec::new() };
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
            return PrismQlHttpResponse { status: 200, headers, body: Vec::new() };
        }
        if let Some(range_val) = range_header.map(str::trim).filter(|s| !s.is_empty()) {
            let Ok((start, end)) =
                parse_single_http_range(range_val, total_len, PRISMQL_MAX_RANGE_CHUNK)
            else {
                headers.push(("Content-Range".to_string(), format!("bytes */{total_len}")));
                headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse { status: 416, headers, body: Vec::new() };
            };
            let chunk_len = (end - start + 1) as usize;
            if file.seek(SeekFrom::Start(start)).is_err() {
                let mut err_headers = prismql_base_headers(cors_origin);
                err_headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse { status: 404, headers: err_headers, body: Vec::new() };
            }
            let Ok(body) = read_exact_or_eof(&mut file, chunk_len) else {
                let mut err_headers = prismql_base_headers(cors_origin);
                err_headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse { status: 404, headers: err_headers, body: Vec::new() };
            };
            if body.is_empty() {
                headers.push(("Content-Range".to_string(), format!("bytes */{total_len}")));
                headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse { status: 416, headers, body: Vec::new() };
            }
            let actual_end = start + body.len() as u64 - 1;
            headers.push((
                "Content-Range".to_string(),
                format!("bytes {start}-{actual_end}/{total_len}"),
            ));
            headers.push(("Content-Length".to_string(), body.len().to_string()));
            return PrismQlHttpResponse { status: 206, headers, body };
        }
        let is_streaming_media = entry.kind == "video" || entry.kind == "audio";
        if (is_streaming_media && total_len > PRISMQL_MAX_RANGE_CHUNK)
            || total_len > PRISMQL_MAX_FULL_GET_BYTES
        {
            let cap_len = total_len.min(PRISMQL_MAX_RANGE_CHUNK) as usize;
            let Ok(body) = read_exact_or_eof(&mut file, cap_len) else {
                let mut err_headers = prismql_base_headers(cors_origin);
                err_headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse { status: 404, headers: err_headers, body: Vec::new() };
            };
            if body.is_empty() {
                headers.push(("Content-Range".to_string(), format!("bytes */{total_len}")));
                headers.push(("Content-Length".to_string(), "0".to_string()));
                return PrismQlHttpResponse { status: 416, headers, body: Vec::new() };
            }
            let actual_end = body.len().saturating_sub(1) as u64;
            headers.push((
                "Content-Range".to_string(),
                format!("bytes 0-{actual_end}/{total_len}"),
            ));
            headers.push(("Content-Length".to_string(), body.len().to_string()));
            return PrismQlHttpResponse { status: 206, headers, body };
        }
        let Ok(body) = read_exact_or_eof(&mut file, total_len as usize) else {
            let mut err_headers = prismql_base_headers(cors_origin);
            err_headers.push(("Content-Length".to_string(), "0".to_string()));
            return PrismQlHttpResponse { status: 404, headers: err_headers, body: Vec::new() };
        };
        headers.push(("Content-Length".to_string(), body.len().to_string()));
        PrismQlHttpResponse { status: 200, headers, body }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_posix_paths_and_tilde() {
        assert_eq!(
            normalize_posix_path_with_home("", "/Users/alex").unwrap(),
            "/Users/alex"
        );
        assert_eq!(
            normalize_posix_path_with_home("~", "/Users/alex").unwrap(),
            "/Users/alex"
        );
        assert_eq!(
            normalize_posix_path_with_home("~/Desktop//Work/", "/Users/alex").unwrap(),
            "/Users/alex/Desktop/Work"
        );
        assert_eq!(
            normalize_posix_path_with_home("///", "/Users/alex").unwrap(),
            "/"
        );
        assert_eq!(
            normalize_posix_path_with_home("/Users/alex/docs/../pics/", "/Users/alex").unwrap(),
            "/Users/alex/pics"
        );
        assert_eq!(
            normalize_posix_path_with_home("/../../", "/Users/alex").unwrap(),
            "/"
        );
        assert!(normalize_posix_path_with_home("relative/path", "/Users/alex").is_err());
    }

    #[test]
    fn computes_parents_and_breadcrumbs() {
        assert_eq!(compute_posix_parent_path("/"), None);
        assert_eq!(compute_posix_parent_path("/Users").as_deref(), Some("/"));
        assert_eq!(
            compute_posix_parent_path("/Users/alex/Desktop").as_deref(),
            Some("/Users/alex")
        );

        assert_eq!(
            build_posix_breadcrumbs("/"),
            vec![BreadcrumbPart {
                name: "Mac".into(),
                path: "/".into()
            }]
        );
        assert_eq!(
            build_posix_breadcrumbs("/Users/alex/Desktop"),
            vec![
                BreadcrumbPart {
                    name: "Mac".into(),
                    path: "/".into()
                },
                BreadcrumbPart {
                    name: "Users".into(),
                    path: "/Users".into()
                },
                BreadcrumbPart {
                    name: "alex".into(),
                    path: "/Users/alex".into()
                },
                BreadcrumbPart {
                    name: "Desktop".into(),
                    path: "/Users/alex/Desktop".into()
                },
            ]
        );
    }

    #[test]
    fn validates_posix_filenames() {
        assert_eq!(validate_posix_filename("  Notes.md ").unwrap(), "Notes.md");
        assert!(validate_posix_filename("").is_err());
        assert!(validate_posix_filename(".").is_err());
        assert!(validate_posix_filename("..").is_err());
        assert!(validate_posix_filename("a/b").is_err());
        assert!(validate_posix_filename("bad\0name").is_err());
    }

    #[test]
    fn treats_app_bundles_as_launchable_items_not_dirs() {
        let entry = build_file_entry(
            "Safari.app".to_string(),
            "/Applications/Safari.app".to_string(),
            None,
            true,
        );
        assert!(!entry.is_dir);
        assert_eq!(entry.category, "app");
        assert_eq!(entry.extension, "app");
        assert!(entry.has_preview);
    }

    #[test]
    fn natural_sorting_places_dirs_before_files_and_sorts_numbers() {
        let mut entries = vec![
            build_file_entry("file10.txt".into(), "/file10.txt".into(), None, false),
            build_file_entry("file2.txt".into(), "/file2.txt".into(), None, false),
            build_file_entry("Docs".into(), "/Docs".into(), None, true),
        ];
        sort_entries(&mut entries, None, None);
        assert_eq!(entries[0].name, "Docs");
        assert_eq!(entries[1].name, "file2.txt");
        assert_eq!(entries[2].name, "file10.txt");
    }

    #[test]
    fn date_sort_interleaves_dirs_and_files_chronologically() {
        let mut old_dir = build_file_entry("OldFolder".into(), "/OldFolder".into(), None, true);
        old_dir.modified_ms = 100;
        let mut new_file = build_file_entry("NewFile.txt".into(), "/NewFile.txt".into(), None, false);
        new_file.modified_ms = 300;
        let mut new_dir = build_file_entry("NewFolder".into(), "/NewFolder".into(), None, true);
        new_dir.modified_ms = 250;
        let mut older_file =
            build_file_entry("OlderFile.txt".into(), "/OlderFile.txt".into(), None, false);
        older_file.modified_ms = 150;

        let mut entries = vec![old_dir, new_file, new_dir, older_file];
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
    fn get_file_thumbnails_skips_plain_dirs_and_text_files() {
        let uniq = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("testbar_mac_thumb_skip_{uniq}"));
        let txt = dir.join("note.txt");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&txt, b"hello").unwrap();

        let res = get_file_thumbnails(
            vec![
                dir.to_string_lossy().to_string(),
                txt.to_string_lossy().to_string(),
            ],
            48,
        );
        assert!(res.is_empty());

        let _ = fs::remove_file(&txt);
        let _ = fs::remove_dir(&dir);
    }
}
