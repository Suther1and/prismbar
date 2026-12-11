//! Local screenshot history storage (`%LOCALAPPDATA%\PrismBar\screenshots\history\`),
//! 360px cached thumbnails (`thumbs\`), and retention pruning by count & age without `chrono`
//! (Blueprint §3.1).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::screenshotter::clipboard::ClipboardWriteResult;
use crate::screenshotter::imagefmt;
use crate::tools_config::{
    HistoryItem, SCREENSHOT_HISTORY_DAYS_MAX, SCREENSHOT_HISTORY_LIMIT_MAX,
    SCREENSHOT_HISTORY_LIMIT_MIN,
};

/// Maximum edge length (pixels) for cached gallery PNG thumbnails.
pub const HISTORY_THUMB_MAX_EDGE: u32 = 360;
const MS_PER_DAY: u64 = 86_400_000;

/// Root history directory: `%LOCALAPPDATA%\PrismBar\screenshots\history`.
pub fn history_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("PrismBar")
        .join("screenshots")
        .join("history")
}

/// Cached 360px PNG thumbnail directory: `%LOCALAPPDATA%\PrismBar\screenshots\history\thumbs`.
pub fn thumbs_dir() -> PathBuf {
    thumbs_dir_in(&history_dir())
}

fn thumbs_dir_in(dir: &Path) -> PathBuf {
    dir.join("thumbs")
}

/// Default manual-save directory (`Pictures\Screenshots`) when `ScreenshotSettings.save_dir` is `None`.
pub fn default_save_dir() -> PathBuf {
    dirs::picture_dir()
        .map(|p| p.join("Screenshots"))
        .unwrap_or_else(history_dir)
}

/// Validates a history filename to prevent path traversal or non-PNG reads.
pub fn is_safe_history_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed != name
        || trimmed.contains(['/', '\\', ':', '\0'])
        || trimmed.contains("..")
    {
        return false;
    }
    Path::new(trimmed)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Formats the current local timestamp as `yyyyMMdd-HHmmss-mmm` using Windows `GetLocalTime`
/// (zero `chrono` dependency).
pub fn format_local_timestamp_now() -> String {
    #[cfg(target_os = "windows")]
    {
        let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!(
            "{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
        )
    }

    #[cfg(not(target_os = "windows"))]
    {
        let ms = current_unix_ms();
        let secs = (ms / 1000) as i64;
        let millis = (ms % 1000) as u32;
        let days = secs.div_euclid(86_400);
        let sod = secs.rem_euclid(86_400) as u32;
        let (y, m, d) = civil_from_days(days);
        let hh = sod / 3600;
        let mm = (sod % 3600) / 60;
        let ss = sod % 60;
        format!("{y:04}{m:02}{d:02}-{hh:02}{mm:02}{ss:02}-{millis:03}")
    }
}

/// Howard Hinnant's exact civil-date to days-since-1970-01-01 conversion.
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

#[cfg(not(target_os = "windows"))]
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y as i32, m as u32, d as u32)
}

fn utc_civil_to_unix_ms(
    year: u16,
    month: u16,
    day: u16,
    hour: u16,
    min: u16,
    sec: u16,
    ms: u16,
) -> Option<u64> {
    if !(1970..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || min > 59
        || sec > 59
        || ms > 999
    {
        return None;
    }
    let days = days_from_civil(year as i32, month as u32, day as u32);
    if days < 0 {
        return None;
    }
    let secs = (days as u64)
        .checked_mul(86_400)?
        .checked_add(hour as u64 * 3600 + min as u64 * 60 + sec as u64)?;
    secs.checked_mul(1000)?.checked_add(ms as u64)
}

fn local_civil_to_unix_ms(
    year: u16,
    month: u16,
    day: u16,
    hour: u16,
    min: u16,
    sec: u16,
    ms: u16,
) -> Option<u64> {
    if !(1970..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || min > 59
        || sec > 59
        || ms > 999
    {
        return None;
    }

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::SYSTEMTIME;
        use windows::Win32::System::Time::TzSpecificLocalTimeToSystemTime;

        let local_st = SYSTEMTIME {
            wYear: year,
            wMonth: month,
            wDayOfWeek: 0,
            wDay: day,
            wHour: hour,
            wMinute: min,
            wSecond: sec,
            wMilliseconds: ms,
        };
        let mut utc_st = SYSTEMTIME::default();
        if unsafe { TzSpecificLocalTimeToSystemTime(None, &local_st, &mut utc_st).is_ok() } {
            if let Some(ts) = utc_civil_to_unix_ms(
                utc_st.wYear,
                utc_st.wMonth,
                utc_st.wDay,
                utc_st.wHour,
                utc_st.wMinute,
                utc_st.wSecond,
                utc_st.wMilliseconds,
            ) {
                return Some(ts);
            }
        }
    }

    utc_civil_to_unix_ms(year, month, day, hour, min, sec, ms)
}

/// Parses a local capture timestamp from either PrismBar's `{yyyyMMdd-HHmmss-mmm}.png`
/// or legacy Screenshotter's `{yyyy-MM-dd HH-mm-ss}.png` filename format into UTC epoch ms.
pub fn parse_filename_timestamp_ms(name: &str) -> Option<u64> {
    let stem = Path::new(name).file_stem()?.to_str()?;

    // PrismBar format: YYYYMMDD-HHMMSS-mmm (optional collision suffix `-2`)
    let bytes = stem.as_bytes();
    if bytes.len() >= 19 && bytes[8] == b'-' && bytes[15] == b'-' {
        let year: u16 = stem.get(0..4)?.parse().ok()?;
        let month: u16 = stem.get(4..6)?.parse().ok()?;
        let day: u16 = stem.get(6..8)?.parse().ok()?;
        let hour: u16 = stem.get(9..11)?.parse().ok()?;
        let min: u16 = stem.get(11..13)?.parse().ok()?;
        let sec: u16 = stem.get(13..15)?.parse().ok()?;
        let ms: u16 = stem.get(16..19)?.parse().ok()?;
        return local_civil_to_unix_ms(year, month, day, hour, min, sec, ms);
    }

    // Legacy Screenshotter format: YYYY-MM-DD HH-MM-SS (optional collision suffix ` (2)`)
    if bytes.len() >= 19
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b' '
        && bytes[13] == b'-'
        && bytes[16] == b'-'
    {
        let year: u16 = stem.get(0..4)?.parse().ok()?;
        let month: u16 = stem.get(5..7)?.parse().ok()?;
        let day: u16 = stem.get(8..10)?.parse().ok()?;
        let hour: u16 = stem.get(11..13)?.parse().ok()?;
        let min: u16 = stem.get(14..16)?.parse().ok()?;
        let sec: u16 = stem.get(17..19)?.parse().ok()?;
        return local_civil_to_unix_ms(year, month, day, hour, min, sec, 0);
    }

    None
}

fn metadata_unix_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .or_else(|_| meta.created())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn unique_png_name(dir: &Path, stamp: &str) -> String {
    let candidate = format!("{stamp}.png");
    if !dir.join(&candidate).exists() {
        return candidate;
    }
    let mut n = 2u32;
    loop {
        let next = format!("{stamp}-{n}.png");
        if !dir.join(&next).exists() {
            return next;
        }
        n = n.saturating_add(1);
    }
}

fn write_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Не удалось создать папку {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.tmp-{}",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("shot"),
        std::process::id()
    );
    let tmp = target.with_file_name(tmp_name);
    std::fs::write(&tmp, bytes).map_err(|e| format!("Не удалось записать файл: {e}"))?;
    if let Err(e) = std::fs::rename(&tmp, target) {
        // Fallback when target already exists on Windows rename semantics.
        let _ = std::fs::remove_file(target);
        if let Err(e2) = std::fs::rename(&tmp, target) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("Не удалось сохранить файл ({e}; {e2})"));
        }
    }
    Ok(())
}

fn collect_all_history_in(dir: &Path) -> Vec<HistoryItem> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_safe_history_name(&name) || name.starts_with('.') {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let created_ms =
            parse_filename_timestamp_ms(&name).unwrap_or_else(|| metadata_unix_ms(&meta));
        let (width, height) = imagefmt::parse_png_dimensions_from_file(&path).unwrap_or((0, 0));
        items.push(HistoryItem {
            name,
            path: path.to_string_lossy().into_owned(),
            created_ms,
            width,
            height,
            size_bytes: meta.len(),
        });
    }
    // Newest first, deterministic tie-breaker by filename descending.
    items.sort_by(|a, b| {
        b.created_ms
            .cmp(&a.created_ms)
            .then_with(|| b.name.cmp(&a.name))
    });
    items
}

/// Lists history items in `dir` newest-first with pagination (`offset`, `limit`).
pub fn list_history_in(dir: &Path, offset: usize, limit: usize) -> Vec<HistoryItem> {
    if limit == 0 {
        return Vec::new();
    }
    let all = collect_all_history_in(dir);
    all.into_iter().skip(offset).take(limit).collect()
}

/// Lists screenshot history items newest-first from `%LOCALAPPDATA%\PrismBar\screenshots\history\`.
pub fn list_history(offset: usize, limit: usize) -> Vec<HistoryItem> {
    list_history_in(&history_dir(), offset, limit)
}

/// Fast count of PNG entries in the default history directory (for `ScreenshotStatus.history_count`).
pub fn history_count() -> usize {
    history_count_in(&history_dir())
}

pub fn history_count_in(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| {
            let p = e.path();
            p.is_file()
                && e.file_name()
                    .to_str()
                    .is_some_and(|n| !n.starts_with('.') && is_safe_history_name(n))
        })
        .count()
}

/// Reads or lazily generates and caches a 360px PNG thumbnail for `name` inside `dir`.
pub fn read_thumb_png_in(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    if !is_safe_history_name(name) {
        return Err("Недопустимое имя файла истории".to_string());
    }
    let t_dir = thumbs_dir_in(dir);
    let thumb_path = t_dir.join(name);
    if let Ok(cached) = std::fs::read(&thumb_path) {
        if imagefmt::parse_png_dimensions(&cached).is_some() {
            return Ok(cached);
        }
    }
    let full_path = dir.join(name);
    let full_bytes =
        std::fs::read(&full_path).map_err(|_| "Миниатюра не найдена".to_string())?;
    let (w, h, rgba) = imagefmt::decode_png_rgba(&full_bytes)?;
    let thumb_bytes = imagefmt::encode_thumbnail_png(w, h, &rgba, HISTORY_THUMB_MAX_EDGE)?;
    let _ = write_file_atomic(&thumb_path, &thumb_bytes);
    Ok(thumb_bytes)
}

/// Reads or lazily generates a 360px PNG thumbnail from the default history directory.
pub fn read_thumb_png(name: &str) -> Result<Vec<u8>, String> {
    read_thumb_png_in(&history_dir(), name)
}

/// Saves PNG bytes into `dir/{yyyyMMdd-HHmmss-mmm}.png`, optionally writes a cached 360px thumb,
/// and applies count/age retention pruning.
pub fn add_history_png_in(
    dir: &Path,
    png_bytes: &[u8],
    limit: u32,
    days: u32,
) -> Result<HistoryItem, String> {
    let (width, height) = imagefmt::parse_png_dimensions(png_bytes)
        .ok_or_else(|| "Некорректные данные PNG для сохранения в историю".to_string())?;
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Не удалось создать папку истории: {e}"))?;
    let stamp = format_local_timestamp_now();
    let name = unique_png_name(dir, &stamp);
    let path = dir.join(&name);
    write_file_atomic(&path, png_bytes)?;

    let created_ms = parse_filename_timestamp_ms(&name).unwrap_or_else(current_unix_ms);
    let item = HistoryItem {
        name,
        path: path.to_string_lossy().into_owned(),
        created_ms,
        width,
        height,
        size_bytes: png_bytes.len() as u64,
    };
    let _ = prune_history_in(dir, limit, days);
    Ok(item)
}

/// Saves PNG bytes into the default history directory and prunes according to `limit` & `days`.
pub fn add_history_png(png_bytes: &[u8], limit: u32, days: u32) -> Result<HistoryItem, String> {
    add_history_png_in(&history_dir(), png_bytes, limit, days)
}

/// Saves PNG bytes into the default history directory AND immediately caches a 360px PNG thumbnail
/// directly from the already-available RGBA pixels (avoids re-decoding the full PNG later).
pub fn add_history_png_with_rgba(
    png_bytes: &[u8],
    width: u32,
    height: u32,
    rgba: &[u8],
    limit: u32,
    days: u32,
) -> Result<HistoryItem, String> {
    add_history_png_with_rgba_in(&history_dir(), png_bytes, width, height, rgba, limit, days)
}

pub fn add_history_png_with_rgba_in(
    dir: &Path,
    png_bytes: &[u8],
    width: u32,
    height: u32,
    rgba: &[u8],
    limit: u32,
    days: u32,
) -> Result<HistoryItem, String> {
    let item = add_history_png_in(dir, png_bytes, limit, days)?;
    if let Ok(thumb) = imagefmt::encode_thumbnail_png(width, height, rgba, HISTORY_THUMB_MAX_EDGE) {
        let _ = write_file_atomic(&thumbs_dir_in(dir).join(&item.name), &thumb);
    }
    Ok(item)
}

/// Reads full PNG bytes of a validated history item from `dir`.
pub fn read_history_png_in(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    if !is_safe_history_name(name) {
        return Err("Недопустимое имя файла истории".to_string());
    }
    std::fs::read(dir.join(name)).map_err(|e| format!("Не удалось прочитать скриншот: {e}"))
}

/// Reads full PNG bytes of a validated history item from the default history directory.
pub fn read_history_png(name: &str) -> Result<Vec<u8>, String> {
    read_history_png_in(&history_dir(), name)
}

/// Resolves the validated on-disk path of an existing history item.
pub fn history_item_path(name: &str) -> Result<PathBuf, String> {
    history_item_path_in(&history_dir(), name)
}

pub fn history_item_path_in(dir: &Path, name: &str) -> Result<PathBuf, String> {
    if !is_safe_history_name(name) {
        return Err("Недопустимое имя файла истории".to_string());
    }
    let path = dir.join(name);
    if !path.is_file() {
        return Err("Файл истории не найден".to_string());
    }
    Ok(path)
}

/// Copies a history item's full PNG to `dest` (e.g. "Save As").
pub fn save_history_item_to(name: &str, dest: &Path) -> Result<PathBuf, String> {
    let bytes = read_history_png(name)?;
    write_file_atomic(dest, &bytes)?;
    Ok(dest.to_path_buf())
}

/// Copies a history item into the Windows clipboard as `"PNG"` + `CF_DIBV5` + `CF_DIB`.
pub fn copy_history_item_to_clipboard(
    owner_hwnd: isize,
    name: &str,
) -> Result<ClipboardWriteResult, String> {
    let png_bytes = read_history_png(name)?;
    crate::screenshotter::clipboard::copy_png_bytes_to_clipboard(owner_hwnd, &png_bytes)
}

/// Saves PNG bytes into an arbitrary user destination directory with a unique local timestamp name.
pub fn save_png_to_dir(dir: &Path, png_bytes: &[u8]) -> Result<PathBuf, String> {
    if imagefmt::parse_png_dimensions(png_bytes).is_none() {
        return Err("Некорректные данные PNG".to_string());
    }
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Не удалось создать папку сохранения: {e}"))?;
    let stamp = format_local_timestamp_now();
    let name = unique_png_name(dir, &stamp);
    let path = dir.join(name);
    write_file_atomic(&path, png_bytes)?;
    Ok(path)
}

/// Deletes a single history item and its cached thumbnail inside `dir`.
pub fn delete_history_item_in(dir: &Path, name: &str) -> Result<(), String> {
    if !is_safe_history_name(name) {
        return Err("Недопустимое имя файла истории".to_string());
    }
    let full = dir.join(name);
    std::fs::remove_file(&full).map_err(|e| format!("Не удалось удалить скриншот: {e}"))?;
    let _ = std::fs::remove_file(thumbs_dir_in(dir).join(name));
    Ok(())
}

/// Deletes a single history item and its cached thumbnail from the default history directory.
pub fn delete_history_item(name: &str) -> Result<(), String> {
    delete_history_item_in(&history_dir(), name)
}

/// Prunes `dir` at explicit `now_ms` (UTC epoch ms) enforcing `limit` (`10..=5000`) and `days`
/// (`0..=3650`, where `0` disables age pruning). Returns the count of deleted screenshots.
pub fn prune_history_in_at(
    dir: &Path,
    limit: u32,
    days: u32,
    now_ms: u64,
) -> Result<usize, String> {
    let keep_limit = limit.clamp(SCREENSHOT_HISTORY_LIMIT_MIN, SCREENSHOT_HISTORY_LIMIT_MAX) as usize;
    let max_days = days.min(SCREENSHOT_HISTORY_DAYS_MAX);
    let max_age_ms = if max_days > 0 {
        Some(max_days as u64 * MS_PER_DAY)
    } else {
        None
    };

    let items = collect_all_history_in(dir);
    let t_dir = thumbs_dir_in(dir);
    let mut removed = 0usize;

    for (idx, item) in items.iter().enumerate() {
        let too_many = idx >= keep_limit;
        let too_old = max_age_ms.is_some_and(|age_limit| {
            item.created_ms > 0 && now_ms.saturating_sub(item.created_ms) > age_limit
        });
        if too_many || too_old {
            if std::fs::remove_file(&item.path).is_ok() {
                removed += 1;
            }
            let _ = std::fs::remove_file(t_dir.join(&item.name));
        }
    }

    // Remove orphaned thumbnails whose parent screenshot no longer exists.
    if let Ok(rd) = std::fs::read_dir(&t_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(fname) = p.file_name() {
                    if !dir.join(fname).exists() {
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
        }
    }

    Ok(removed)
}

/// Prunes `dir` at current wall clock time.
pub fn prune_history_in(dir: &Path, limit: u32, days: u32) -> Result<usize, String> {
    prune_history_in_at(dir, limit, days, current_unix_ms())
}

/// Prunes the default history directory by `history_limit` (`10..=5000`) and `history_days` (`0..=3650`).
pub fn prune_history(limit: u32, days: u32) -> Result<usize, String> {
    prune_history_in(&history_dir(), limit, days)
}

/// Deletes all screenshots and cached thumbnails inside `dir`. Returns removed screenshot count.
pub fn clear_history_in(dir: &Path) -> Result<usize, String> {
    let items = collect_all_history_in(dir);
    let t_dir = thumbs_dir_in(dir);
    let mut removed = 0usize;
    for item in items {
        if std::fs::remove_file(&item.path).is_ok() {
            removed += 1;
        }
        let _ = std::fs::remove_file(t_dir.join(&item.name));
    }
    if let Ok(rd) = std::fs::read_dir(&t_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file() {
                let _ = std::fs::remove_file(&p);
            }
        }
    }
    Ok(removed)
}

/// Deletes all screenshots and cached thumbnails in `%LOCALAPPDATA%\PrismBar\screenshots\history\`.
pub fn clear_history() -> Result<usize, String> {
    clear_history_in(&history_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn make_temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "prismbar-shot-history-test-{}-{}-{n}",
            std::process::id(),
            label
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn sample_png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            rgba.extend_from_slice(&color);
        }
        imagefmt::encode_png_fast(w, h, &rgba).unwrap()
    }

    #[test]
    fn safe_name_validator_blocks_traversal_and_non_png() {
        assert!(is_safe_history_name("20261210-184512-345.png"));
        assert!(is_safe_history_name("2026-08-27 15-04-11 (2).PNG"));
        assert!(!is_safe_history_name(""));
        assert!(!is_safe_history_name("../secret.png"));
        assert!(!is_safe_history_name("sub/shot.png"));
        assert!(!is_safe_history_name("sub\\shot.png"));
        assert!(!is_safe_history_name("C:shot.png"));
        assert!(!is_safe_history_name("notes.txt"));
        assert!(!is_safe_history_name(" leading.png"));
    }

    #[test]
    fn filename_timestamp_parses_prismbar_and_legacy_screenshotter_formats() {
        let a = parse_filename_timestamp_ms("20261210-100000-250.png").expect("prismbar ts");
        let b = parse_filename_timestamp_ms("20261210-100001-250.png").expect("prismbar ts +1s");
        assert_eq!(b - a, 1000);

        let legacy1 = parse_filename_timestamp_ms("2026-08-27 15-04-11.png").expect("legacy ts");
        let legacy2 =
            parse_filename_timestamp_ms("2026-08-27 15-05-11 (2).png").expect("legacy ts +60s");
        assert_eq!(legacy2 - legacy1, 60_000);

        assert_eq!(parse_filename_timestamp_ms("random.png"), None);
    }

    #[test]
    fn add_list_paginate_thumb_delete_and_clear_roundtrip() {
        let dir = make_temp_dir("roundtrip");
        let png_big = sample_png(720, 360, [217, 88, 38, 255]);
        let png_small = sample_png(80, 60, [56, 189, 248, 255]);

        std::fs::write(dir.join("20261201-120000-000.png"), &png_small).unwrap();
        std::fs::write(dir.join("20261205-120000-000.png"), &png_big).unwrap();
        let added = add_history_png_in(&dir, &png_small, 500, 0).expect("add history png");
        assert_eq!((added.width, added.height), (80, 60));
        assert_eq!(history_count_in(&dir), 3);

        // Newest-first ordering & pagination
        let all = list_history_in(&dir, 0, 10);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].name, added.name);
        assert_eq!(all[1].name, "20261205-120000-000.png");
        assert_eq!((all[1].width, all[1].height), (720, 360));
        assert_eq!(all[2].name, "20261201-120000-000.png");

        let page = list_history_in(&dir, 1, 1);
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].name, "20261205-120000-000.png");

        // Lazy thumbnail generation creates 360px cached PNG in thumbs\
        let thumb = read_thumb_png_in(&dir, "20261205-120000-000.png").expect("thumb png");
        assert_eq!(imagefmt::parse_png_dimensions(&thumb), Some((360, 180)));
        assert!(thumbs_dir_in(&dir).join("20261205-120000-000.png").is_file());

        // Delete removes both full PNG and cached thumb
        delete_history_item_in(&dir, "20261205-120000-000.png").expect("delete item");
        assert!(!dir.join("20261205-120000-000.png").exists());
        assert!(!thumbs_dir_in(&dir).join("20261205-120000-000.png").exists());
        assert_eq!(history_count_in(&dir), 2);

        // Clear removes everything remaining
        let cleared = clear_history_in(&dir).expect("clear history");
        assert_eq!(cleared, 2);
        assert_eq!(history_count_in(&dir), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_enforces_clamped_count_limit_and_age_days_and_cleans_thumbs() {
        let dir = make_temp_dir("prune");
        let png = sample_png(16, 16, [20, 20, 24, 255]);

        // Write 14 recent files + 2 very old files (in 2024)
        for i in 0..14u32 {
            let name = format!("20261210-1200{:02}-000.png", i);
            std::fs::write(dir.join(&name), &png).unwrap();
            let _ = read_thumb_png_in(&dir, &name);
        }
        std::fs::write(dir.join("20240101-120000-000.png"), &png).unwrap();
        std::fs::write(dir.join("20240102-120000-000.png"), &png).unwrap();
        // Orphaned thumb
        std::fs::write(thumbs_dir_in(&dir).join("ghost.png"), &png).unwrap();

        let now_ms = parse_filename_timestamp_ms("20261210-130000-000.png").unwrap();

        // Limit=3 clamps up to SCREENSHOT_HISTORY_LIMIT_MIN (10); days=30 drops the 2 old ones too.
        // Total 16 files -> keep 10 newest -> 6 removed!
        let removed = prune_history_in_at(&dir, 3, 30, now_ms).expect("prune");
        assert_eq!(removed, 6);
        let left = list_history_in(&dir, 0, 50);
        assert_eq!(left.len(), 10);
        assert_eq!(left[0].name, "20261210-120013-000.png");
        assert_eq!(left[9].name, "20261210-120004-000.png");
        assert!(!thumbs_dir_in(&dir).join("ghost.png").exists());
        assert!(!thumbs_dir_in(&dir).join("20261210-120000-000.png").exists());

        // Age-only prune: 100 days later with days=30 removes all 10 remaining files.
        let future_ms = now_ms + 100 * MS_PER_DAY;
        let removed_old = prune_history_in_at(&dir, 500, 30, future_ms).expect("prune old");
        assert_eq!(removed_old, 10);
        assert_eq!(history_count_in(&dir), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_with_zero_days_disables_age_eviction() {
        let dir = make_temp_dir("days_zero");
        let png = sample_png(8, 8, [10, 10, 10, 255]);
        std::fs::write(dir.join("20200101-120000-000.png"), &png).unwrap();

        let now_ms = parse_filename_timestamp_ms("20261210-130000-000.png").unwrap();
        let removed = prune_history_in_at(&dir, 500, 0, now_ms).expect("prune days=0");
        assert_eq!(removed, 0);
        assert_eq!(history_count_in(&dir), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
