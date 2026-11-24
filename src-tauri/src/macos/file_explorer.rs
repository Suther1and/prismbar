use ignore::WalkState;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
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

/// Lists a directory on macOS, hiding dotfiles and `.DS_Store` unless `show_hidden` is true.
pub fn list_directory(
    path: &str,
    sort_by: Option<&str>,
    sort_dir: Option<&str>,
    show_hidden: bool,
) -> Result<DirectoryListing, String> {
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
                    (low, (sw != low).then_some(sw))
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
            return Ok(ItemInspectorDetails {
                name,
                path: norm,
                parent_path,
                is_dir: true,
                is_hidden: is_hidden_posix_name(&name),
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
        Ok(ItemInspectorDetails {
            name,
            path: norm,
            parent_path,
            is_dir: false,
            is_hidden: is_hidden_posix_name(&name),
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
