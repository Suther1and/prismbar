//! Pure WinDropper `settings.ini` parser for standalone migration (Blueprint §1.8).
//!
//! Handles:
//! - UTF-16LE (with or without BOM), UTF-16BE (with BOM), UTF-8 (with or without BOM),
//!   and legacy Windows ANSI (CP_ACP / CP1251 written by Win32 `WritePrivateProfileStringW`)
//! - Joining `[Preset-<hash>-L]` with `[App-<hash>-L].Name` and normalizing to `exe:<lower basename>`
//! - Mapping orphan presets without an `App` twin via the 9 known display names in
//!   WinDropper `platform.h::appName`
//! - Deduplicating multiple path-hashed entries for the same app (preferring hash matching
//!   FNV-1a of lowercased running exe path if provided, else most complete, else first)
//! - Extracting `Excluded=1` -> `exclusions`, `[App-*-L]` W/H/Mode -> `learned`,
//!   and `[General]` Gap/Remember/Magnet preferences
//! - Dropping temporary `moz*` / GUID-like basenames and legacy `-P` portrait sections
//!
//! Owned by Wave-1 worker `snap-core` (A2).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::tools_config::{
    ImportPreview, LearnedSize, SnapPreset, SNAP_BP_MAX, SNAP_BP_MIN_SIZE, WINDOW_SNAP_GAP_MAX_PX,
};

use super::identity::{clean_display_name_from_basename, extract_basename_lower};

/// Parsed migration payload extracted from WinDropper's `%LOCALAPPDATA%\Windropper\settings.ini`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IniImportData {
    pub presets: BTreeMap<String, SnapPreset>,
    pub learned: BTreeMap<String, LearnedSize>,
    pub exclusions: BTreeMap<String, String>,
    pub gap_px: Option<u32>,
    pub remember_sizes: Option<bool>,
    pub center_magnet: Option<bool>,
}

impl IniImportData {
    pub fn preview(&self) -> ImportPreview {
        ImportPreview {
            presets: self.presets.len(),
            exclusions: self.exclusions.len(),
            learned: self.learned.len(),
            history_items: 0,
            hotkey: None,
        }
    }
}

/// Computes the exact 64-bit FNV-1a hash WinDropper (`platform.h::key`) uses over UTF-16
/// code units of the lowercased executable path.
pub fn windropper_fnv1a_u64(path: &str) -> u64 {
    let lower = path.trim().to_lowercase();
    let mut hash: u64 = 14695981039346656037;
    for unit in lower.encode_utf16() {
        hash ^= unit as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    hash
}

/// Formats [`windropper_fnv1a_u64`] as unpadded lowercase hex matching `std::wstringstream << std::hex`.
#[inline]
pub fn windropper_fnv1a_hash(path: &str) -> String {
    format!("{:x}", windropper_fnv1a_u64(path))
}

fn parse_hex_hash(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 16 {
        return None;
    }
    u64::from_str_radix(trimmed, 16).ok()
}

/// Maps the 9 known display names from WinDropper `platform.h::appName` back to their
/// canonical lowercased executable basenames (used for orphan `[Preset-<hash>-L]` sections).
pub fn known_windropper_display_name_to_exe(display_name: &str) -> Option<&'static str> {
    match display_name.trim().to_lowercase().as_str() {
        "проводник" => Some("explorer.exe"),
        "chatgpt" => Some("chatgpt.exe"),
        "claude" => Some("claude.exe"),
        "codex" => Some("codex.exe"),
        "telegram" => Some("telegram.exe"),
        "zen" => Some("zen.exe"),
        "chrome" => Some("chrome.exe"),
        "edge" => Some("msedge.exe"),
        "firefox" => Some("firefox.exe"),
        _ => None,
    }
}

/// Returns `true` if `basename_lower` looks like a transient temporary launcher or GUID
/// (e.g., Firefox's `moz0d395af3-f1a9-47f6-aa45-26ac302313ea`, raw UUIDs, `.tmp` files).
pub fn is_temporary_basename(basename_lower: &str) -> bool {
    let trimmed = basename_lower.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.ends_with(".tmp") {
        return true;
    }

    let stem = trimmed.strip_suffix(".exe").unwrap_or(trimmed);
    let stem = stem.trim_matches(|c| c == '{' || c == '}');
    if stem.is_empty() {
        return true;
    }

    // Firefox / Mozilla temporary updater binaries: `moz` + >= 6 hex/hyphen chars
    if let Some(rest) = stem.strip_prefix("moz") {
        if rest.len() >= 6 && rest.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return true;
        }
    }

    // Standard UUID / GUID shape: 8-4-4-4-12 hex (or truncated GUID >= 14 chars with >= 2 dashes)
    if is_guid_like(stem) {
        return true;
    }

    // Pure long hex token (>= 16 hex digits, e.g. content-addressed temp binary)
    if stem.len() >= 16 && stem.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }

    false
}

fn is_guid_like(stem: &str) -> bool {
    let parts: Vec<&str> = stem.split('-').collect();
    if parts.len() == 5
        && parts[0].len() == 8
        && parts[1].len() == 4
        && parts[2].len() == 4
        && parts[3].len() == 4
        && parts[4].len() == 12
        && parts
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return true;
    }
    // Truncated GUIDs (e.g. WinDropper's 24-char appName truncation on GUIDs)
    if parts.len() >= 3
        && stem.len() >= 14
        && parts[0].len() >= 6
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return true;
    }
    false
}

/// Decodes raw bytes from a WinDropper `settings.ini` file supporting:
/// - UTF-16LE with BOM (`FF FE`)
/// - UTF-16BE with BOM (`FE FF`)
/// - UTF-8 with or without BOM (`EF BB BF`)
/// - UTF-16LE without BOM (detected heuristically from interleaved zero high bytes)
/// - Legacy Windows ANSI codepage (CP_ACP on Windows, CP1251 fallback elsewhere)
pub fn decode_ini_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }

    // UTF-16LE BOM
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        return decode_utf16le(&bytes[2..]);
    }
    // UTF-16BE BOM
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        return decode_utf16be(&bytes[2..]);
    }
    // UTF-8 BOM
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        if let Ok(s) = std::str::from_utf8(&bytes[3..]) {
            return s.to_string();
        }
        return decode_legacy_ansi(&bytes[3..]);
    }

    // Heuristic UTF-16LE without BOM (even byte length with high ratio of zero odd bytes)
    if looks_like_utf16le_no_bom(bytes) {
        return decode_utf16le(bytes);
    }

    // Strict UTF-8 first
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }

    // Legacy ANSI bytes written by Win32 `WritePrivateProfileStringW` on non-UTF16 INI files
    decode_legacy_ansi(bytes)
}

fn decode_utf16le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_utf16be(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

fn looks_like_utf16le_no_bom(bytes: &[u8]) -> bool {
    if bytes.len() < 4 || bytes.len() % 2 != 0 {
        return false;
    }
    let sample_pairs = (bytes.len() / 2).min(128);
    let mut odd_zeros = 0usize;
    let mut even_zeros = 0usize;
    for i in 0..sample_pairs {
        if bytes[i * 2] == 0 {
            even_zeros += 1;
        }
        if bytes[i * 2 + 1] == 0 {
            odd_zeros += 1;
        }
    }
    odd_zeros * 100 >= sample_pairs * 35 && even_zeros * 100 <= sample_pairs * 5
}

fn looks_like_cp1251_cyrillic(bytes: &[u8]) -> bool {
    let mut run = 0usize;
    for &b in bytes {
        if matches!(b, 0xC0..=0xFF | 0xA8 | 0xB8) {
            run += 1;
            if run >= 3 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn decode_legacy_ansi(bytes: &[u8]) -> String {
    if looks_like_cp1251_cyrillic(bytes) {
        return decode_cp1251_fallback(bytes);
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(decoded) = decode_windows_cp_acp(bytes) {
            return decoded;
        }
    }
    decode_cp1251_fallback(bytes)
}

#[cfg(target_os = "windows")]
fn decode_windows_cp_acp(bytes: &[u8]) -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn MultiByteToWideChar(
            code_page: u32,
            flags: u32,
            src: *const u8,
            src_len: i32,
            dst: *mut u16,
            dst_len: i32,
        ) -> i32;
    }

    const CP_ACP: u32 = 0;
    let src_len = i32::try_from(bytes.len()).ok()?;
    let needed = unsafe {
        MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), src_len, std::ptr::null_mut(), 0)
    };
    if needed <= 0 {
        return None;
    }
    let mut wide = vec![0u16; needed as usize];
    let written = unsafe {
        MultiByteToWideChar(
            CP_ACP,
            0,
            bytes.as_ptr(),
            src_len,
            wide.as_mut_ptr(),
            needed,
        )
    };
    if written <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&wide[..written as usize]))
}

/// Pure CP1251 fallback decoder for Cyrillic INI files (e.g. `Проводник`) on non-Windows hosts.
fn decode_cp1251_fallback(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        let ch = match b {
            0x00..=0x7F => b as char,
            0xA8 => 'Ё',
            0xB8 => 'ё',
            0xC0..=0xFF => char::from_u32(0x0410 + (b - 0xC0) as u32).unwrap_or('\u{FFFD}'),
            _ => '\u{FFFD}',
        };
        out.push(ch);
    }
    out
}

#[derive(Debug, Clone)]
struct RawSection {
    name: String,
    order: usize,
    entries: HashMap<String, String>,
}

fn parse_ini_sections(raw: &str) -> Vec<RawSection> {
    let mut sections: Vec<RawSection> = Vec::new();
    let mut current: Option<RawSection> = None;

    for (line_idx, raw_line) in raw.lines().enumerate() {
        let line = if line_idx == 0 {
            raw_line.trim_start_matches('\u{FEFF}').trim()
        } else {
            raw_line.trim()
        };
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            if let Some(sec) = current.take() {
                sections.push(sec);
            }
            let name = line[1..line.len() - 1].trim().to_string();
            current = Some(RawSection {
                name,
                order: sections.len(),
                entries: HashMap::new(),
            });
            continue;
        }
        if let Some(ref mut sec) = current {
            if let Some((k, v)) = line.split_once('=') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim().to_string();
                if !key.is_empty() {
                    sec.entries.insert(key, val);
                }
            }
        }
    }
    if let Some(sec) = current {
        sections.push(sec);
    }
    sections
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionKind<'a> {
    General,
    AppLandscape(&'a str),
    AppExclusion(&'a str),
    PresetLandscape(&'a str),
    Ignored,
}

fn classify_section(name: &str) -> SectionKind<'_> {
    if name.eq_ignore_ascii_case("General") {
        return SectionKind::General;
    }
    // Always drop legacy portrait sections (`-P`)
    if name.len() > 2 && name[name.len() - 2..].eq_ignore_ascii_case("-p") {
        return SectionKind::Ignored;
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(name, "App-") {
        if let Some(hash) = strip_suffix_ignore_ascii_case(rest, "-L") {
            return SectionKind::AppLandscape(hash);
        }
        if !rest.contains('-') {
            return SectionKind::AppExclusion(rest);
        }
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(name, "Preset-") {
        if let Some(hash) = strip_suffix_ignore_ascii_case(rest, "-L") {
            return SectionKind::PresetLandscape(hash);
        }
    }
    SectionKind::Ignored
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn strip_suffix_ignore_ascii_case<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    if s.len() >= suffix.len() && s[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix) {
        Some(&s[..s.len() - suffix.len()])
    } else {
        None
    }
}

fn parse_i32(entries: &HashMap<String, String>, key: &str) -> Option<i32> {
    entries.get(key).and_then(|v| v.trim().parse::<i32>().ok())
}

fn clamp_pos_bp(v: i32) -> u16 {
    v.clamp(0, SNAP_BP_MAX as i32) as u16
}

fn clamp_size_bp(v: i32) -> u16 {
    v.clamp(SNAP_BP_MIN_SIZE as i32, SNAP_BP_MAX as i32) as u16
}

#[derive(Debug, Clone)]
struct PresetCandidate {
    hash: u64,
    order: usize,
    has_app_twin: bool,
    preset: SnapPreset,
}

#[derive(Debug, Clone)]
struct LearnedCandidate {
    hash: u64,
    order: usize,
    has_preset_twin: bool,
    learned: LearnedSize,
}

#[derive(Debug, Clone)]
struct ExclusionCandidate {
    hash: u64,
    order: usize,
    excluded: bool,
    display_name: String,
}

/// Parses WinDropper `settings.ini` text using default deduplication (most complete -> first).
pub fn parse_windropper_ini(raw: &str) -> IniImportData {
    parse_windropper_ini_with_running(raw, &[])
}

/// Decodes raw bytes (UTF-16LE w/ or w/o BOM, UTF-8, Windows ACP) and parses WinDropper INI.
pub fn parse_windropper_ini_bytes(bytes: &[u8]) -> IniImportData {
    let text = decode_ini_bytes(bytes);
    parse_windropper_ini_with_running(&text, &[])
}

/// Decodes raw bytes and parses WinDropper INI while preferring hashes matching currently
/// running executable paths (`FNV-1a(lower(path))`).
pub fn parse_windropper_ini_bytes_with_running(
    bytes: &[u8],
    running_exe_paths: &[&str],
) -> IniImportData {
    let text = decode_ini_bytes(bytes);
    parse_windropper_ini_with_running(&text, running_exe_paths)
}

/// Reads and parses a WinDropper `settings.ini` file from disk.
pub fn load_windropper_ini_file(
    path: &Path,
    running_exe_paths: &[&str],
) -> Result<IniImportData, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Не удалось прочитать {}: {e}", path.display()))?;
    Ok(parse_windropper_ini_bytes_with_running(
        &bytes,
        running_exe_paths,
    ))
}

/// Parses WinDropper `settings.ini` text while preferring hashes matching FNV-1a of any
/// currently running executable path in `running_exe_paths`.
pub fn parse_windropper_ini_with_running(
    raw: &str,
    running_exe_paths: &[&str],
) -> IniImportData {
    let running_hashes: HashSet<u64> = running_exe_paths
        .iter()
        .filter(|p| !p.trim().is_empty())
        .map(|p| windropper_fnv1a_u64(p))
        .collect();

    let sections = parse_ini_sections(raw);
    let mut out = IniImportData::default();

    // Pass 1: collect hash -> basename map from App-* sections, and hash -> preset display name
    // + valid preset hashes so learned entries inherit clean display names and preset preference.
    let mut hash_to_basename: HashMap<u64, String> = HashMap::new();
    let mut hash_to_preset_display: HashMap<u64, String> = HashMap::new();
    let mut valid_preset_hashes: HashSet<u64> = HashSet::new();

    for sec in &sections {
        match classify_section(&sec.name) {
            SectionKind::General => {
                if let Some(gap) = parse_i32(&sec.entries, "gap") {
                    out.gap_px = Some(gap.clamp(0, WINDOW_SNAP_GAP_MAX_PX as i32) as u32);
                }
                if let Some(rem) = parse_i32(&sec.entries, "remember") {
                    out.remember_sizes = Some(rem != 0);
                }
                if let Some(mag) = parse_i32(&sec.entries, "magnet") {
                    out.center_magnet = Some(mag != 0);
                }
            }
            SectionKind::AppLandscape(hash_str) | SectionKind::AppExclusion(hash_str) => {
                if let Some(hash) = parse_hex_hash(hash_str) {
                    if let Some(raw_name) = sec.entries.get("name") {
                        if let Some(base) = extract_basename_lower(raw_name) {
                            hash_to_basename.entry(hash).or_insert(base);
                        }
                    }
                }
            }
            SectionKind::PresetLandscape(hash_str) => {
                if let Some(hash) = parse_hex_hash(hash_str) {
                    let saved = parse_i32(&sec.entries, "saved").unwrap_or(0) != 0;
                    let w = parse_i32(&sec.entries, "w").unwrap_or(0);
                    let h = parse_i32(&sec.entries, "h").unwrap_or(0);
                    if saved && w > 0 && h > 0 {
                        valid_preset_hashes.insert(hash);
                        if let Some(disp) = sec.entries.get("name") {
                            let trimmed = disp.trim();
                            if !trimmed.is_empty() {
                                hash_to_preset_display
                                    .entry(hash)
                                    .or_insert_with(|| trimmed.to_string());
                            }
                        }
                    }
                }
            }
            SectionKind::Ignored => {}
        }
    }

    // Pass 2: gather deduplication candidates keyed by canonical `exe:<lower basename>`.
    let mut preset_candidates: HashMap<String, Vec<PresetCandidate>> = HashMap::new();
    let mut learned_candidates: HashMap<String, Vec<LearnedCandidate>> = HashMap::new();
    let mut exclusion_candidates: HashMap<String, Vec<ExclusionCandidate>> = HashMap::new();

    for sec in &sections {
        match classify_section(&sec.name) {
            SectionKind::PresetLandscape(hash_str) => {
                let Some(hash) = parse_hex_hash(hash_str) else {
                    continue;
                };
                if !valid_preset_hashes.contains(&hash) {
                    continue;
                }
                let raw_display = sec
                    .entries
                    .get("name")
                    .map(|s| s.trim())
                    .unwrap_or_default();

                let (basename, has_app_twin) = if let Some(base) = hash_to_basename.get(&hash) {
                    (base.clone(), true)
                } else if let Some(mapped) = known_windropper_display_name_to_exe(raw_display) {
                    (mapped.to_string(), false)
                } else {
                    // Unrecognized orphan preset: derive `<lower>.exe` if non-empty and non-garbage.
                    let clean = raw_display.to_ascii_lowercase();
                    if clean.is_empty() {
                        continue;
                    }
                    let derived = if clean.ends_with(".exe") {
                        clean
                    } else {
                        format!("{clean}.exe")
                    };
                    (derived, false)
                };

                if is_temporary_basename(&basename) {
                    continue;
                }

                let x = parse_i32(&sec.entries, "x").unwrap_or(0);
                let y = parse_i32(&sec.entries, "y").unwrap_or(0);
                let w = parse_i32(&sec.entries, "w").unwrap_or(0);
                let h = parse_i32(&sec.entries, "h").unwrap_or(0);
                if w <= 0 || h <= 0 {
                    continue;
                }

                let display_name = if !raw_display.is_empty() {
                    raw_display.to_string()
                } else {
                    clean_display_name_from_basename(&basename)
                };
                let mut preset = SnapPreset {
                    display_name,
                    x_bp: clamp_pos_bp(x),
                    y_bp: clamp_pos_bp(y),
                    w_bp: clamp_size_bp(w),
                    h_bp: clamp_size_bp(h),
                    saved_at: 0,
                };
                preset.normalize();

                let key = format!("exe:{basename}");
                preset_candidates.entry(key).or_default().push(PresetCandidate {
                    hash,
                    order: sec.order,
                    has_app_twin,
                    preset,
                });
            }
            SectionKind::AppLandscape(hash_str) => {
                let Some(hash) = parse_hex_hash(hash_str) else {
                    continue;
                };
                let Some(basename) = sec
                    .entries
                    .get("name")
                    .and_then(|s| extract_basename_lower(s))
                    .or_else(|| hash_to_basename.get(&hash).cloned())
                else {
                    continue;
                };
                if is_temporary_basename(&basename) {
                    continue;
                }

                let key = format!("exe:{basename}");
                let display_name = hash_to_preset_display
                    .get(&hash)
                    .cloned()
                    .unwrap_or_else(|| clean_display_name_from_basename(&basename));

                if let Some(excl) = parse_i32(&sec.entries, "excluded") {
                    exclusion_candidates
                        .entry(key.clone())
                        .or_default()
                        .push(ExclusionCandidate {
                            hash,
                            order: sec.order,
                            excluded: excl != 0,
                            display_name: display_name.clone(),
                        });
                }

                let w = parse_i32(&sec.entries, "w").unwrap_or(0);
                let h = parse_i32(&sec.entries, "h").unwrap_or(0);
                if w <= 0 || h <= 0 {
                    continue;
                }
                let tall = parse_i32(&sec.entries, "mode").unwrap_or(0) != 0;
                let mut learned = LearnedSize {
                    display_name,
                    w_bp: clamp_size_bp(w),
                    h_bp: clamp_size_bp(h),
                    tall,
                };
                learned.normalize();

                learned_candidates
                    .entry(key)
                    .or_default()
                    .push(LearnedCandidate {
                        hash,
                        order: sec.order,
                        has_preset_twin: valid_preset_hashes.contains(&hash),
                        learned,
                    });
            }
            SectionKind::AppExclusion(hash_str) => {
                let Some(hash) = parse_hex_hash(hash_str) else {
                    continue;
                };
                let Some(excl) = parse_i32(&sec.entries, "excluded") else {
                    continue;
                };
                let Some(basename) = sec
                    .entries
                    .get("name")
                    .and_then(|s| extract_basename_lower(s))
                    .or_else(|| hash_to_basename.get(&hash).cloned())
                else {
                    continue;
                };
                if is_temporary_basename(&basename) {
                    continue;
                }
                let key = format!("exe:{basename}");
                let display_name = hash_to_preset_display
                    .get(&hash)
                    .cloned()
                    .unwrap_or_else(|| clean_display_name_from_basename(&basename));
                exclusion_candidates
                    .entry(key)
                    .or_default()
                    .push(ExclusionCandidate {
                        hash,
                        order: sec.order,
                        excluded: excl != 0,
                        display_name,
                    });
            }
            SectionKind::General | SectionKind::Ignored => {}
        }
    }

    // Pass 3: deduplicate each canonical key deterministically.
    for (key, mut list) in preset_candidates {
        list.sort_by_key(|c| {
            let running_rank = if running_hashes.contains(&c.hash) { 0u8 } else { 1u8 };
            let twin_rank = if c.has_app_twin { 0u8 } else { 1u8 };
            (running_rank, twin_rank, c.order)
        });
        if let Some(winner) = list.into_iter().next() {
            out.presets.insert(key, winner.preset);
        }
    }

    for (key, mut list) in learned_candidates {
        list.sort_by_key(|c| {
            let running_rank = if running_hashes.contains(&c.hash) { 0u8 } else { 1u8 };
            let preset_rank = if c.has_preset_twin { 0u8 } else { 1u8 };
            (running_rank, preset_rank, c.order)
        });
        if let Some(winner) = list.into_iter().next() {
            out.learned.insert(key, winner.learned);
        }
    }

    for (key, mut list) in exclusion_candidates {
        // Prefer running hash if present; otherwise prefer `excluded == true`, then first.
        list.sort_by_key(|c| {
            let running_rank = if running_hashes.contains(&c.hash) { 0u8 } else { 1u8 };
            let active_rank = if c.excluded { 0u8 } else { 1u8 };
            (running_rank, active_rank, c.order)
        });
        if let Some(winner) = list.into_iter().next() {
            if winner.excluded {
                out.exclusions.insert(key, winner.display_name);
            }
        }
    }

    out
}

/// Default standalone WinDropper settings path: `%LOCALAPPDATA%\Windropper\settings.ini`.
pub fn default_windropper_ini_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("Windropper").join("settings.ini"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Realistic fixture replicating Pavel's live `%LOCALAPPDATA%\Windropper\settings.ini`:
    /// - 13 duplicate `claude.exe` hashes (3 saved presets)
    /// - 8 duplicate `chatgpt.exe` hashes (1 saved preset)
    /// - Temporary Mozilla GUID garbage (`moz0d395af3-f1a9-47f6-aa45-26ac302313ea`)
    /// - Legacy `-P` portrait sections
    /// - Exclusions (`[App-<hash>]` with `Excluded=1` and `Excluded=0`)
    /// - Orphan presets resolved via the 9 known WinDropper display names
    const LIVE_FIXTURE_INI: &str = r#"
[General]
Gap=0
Remember=1
Magnet=1
GeometryVersion=2
[App-ff73d853a2c31db7-L]
Name=chatgpt.exe
W=6424
H=10000
Mode=1
[Preset-ff73d853a2c31db7-L]
Saved=1
Name=ChatGPT
X=2740
Y=19
W=6424
H=10000
[App-4e5462b0bb64b78-L]
Name=chatgpt.exe
W=8073
H=10000
Mode=1
[App-b350481f88c14664-L]
Name=chatgpt.exe
W=6198
H=10000
Mode=1
[App-1705c2db1abb6f78-L]
Name=chatgpt.exe
W=6198
H=10000
Mode=1
[App-fd7d301eb30ad837-L]
Name=chatgpt.exe
W=6198
H=10000
Mode=1
[App-4fc6511e24555c10-L]
Name=chatgpt.exe
W=6198
H=10000
Mode=1
[App-f33c4badc326abcb-L]
Name=chatgpt.exe
W=6198
H=10000
Mode=1
[App-5d973ea5decf1327-L]
Name=chatgpt.exe
W=6198
H=10000
Mode=1
[App-ca384df0b84bd69c-L]
Name=claude.exe
W=6435
H=10000
Mode=1
[Preset-ca384df0b84bd69c-L]
Saved=1
Name=Claude
X=2734
Y=13
W=6435
H=10000
[App-44dd2b3dcecef5c2-L]
Name=claude.exe
W=7656
H=10000
Mode=1
[Preset-44dd2b3dcecef5c2-L]
Saved=1
Name=Claude
X=1706
Y=0
W=7656
H=10000
[App-a60f8ae2e2390feb-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[App-280a36be4e9c39b0-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[App-7703fc347c03fb7f-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[App-18c6eb9b2e45f1fa-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[App-5f2ac922a8ad4699-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[App-8ce6575da0d1c0ea-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[App-8b4f53d95f213362-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[App-29e695efaf99262c-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[App-242275522ad59531-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[Preset-242275522ad59531-L]
Saved=1
Name=Claude
X=2648
Y=26
W=6198
H=10000
[App-6918151780b60fff-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[App-67e9af9e1d2bc2bb-L]
Name=claude.exe
W=6198
H=10000
Mode=1
[App-24dc01728c5bddcd-L]
Name=moz0d395af3-f1a9-47f6-aa45-26ac302313ea
W=4987
H=10000
Mode=1
[Preset-24dc01728c5bddcd-L]
Saved=1
Name=Moz0d395af3-f1a9-47f6-aa
X=2505
Y=0
W=6901
H=10000
[App-deadbeef12345678-L]
Name=0d395af3-f1a9-47f6-aa45-26ac302313ea.exe
W=5000
H=8000
Mode=0
[App-1111222233334444-P]
Name=telegram.exe
W=9833
H=4928
Mode=0
[Preset-440641724be0267e-L]
Saved=1
Name=Проводник
X=4180
Y=1518
W=3810
H=6990
[App-440641724be0267e-L]
Name=explorer.exe
W=3810
H=6993
Mode=0
[Preset-9999aaaabbbbcccc-L]
Saved=1
Name=Edge
X=2000
Y=0
W=6200
H=10000
[App-5555666677778888]
Name=obs64.exe
Excluded=1
[App-7777888899990000]
Name=notepad.exe
Excluded=0
"#;

    #[test]
    fn live_ini_fixture_deduplicates_claude_chatgpt_and_drops_garbage_and_portrait() {
        let data = parse_windropper_ini(LIVE_FIXTURE_INI);

        // 13 claude hashes -> 1 clean canonical preset & learned entry (first preset wins)
        let claude_preset = data.presets.get("exe:claude.exe").expect("claude preset");
        assert_eq!(claude_preset.display_name, "Claude");
        assert_eq!(claude_preset.x_bp, 2734);
        assert_eq!(claude_preset.y_bp, 13);
        assert_eq!(claude_preset.w_bp, 6435);
        assert_eq!(claude_preset.h_bp, 10000);
        assert_eq!(
            data.presets
                .keys()
                .filter(|k| k.contains("claude"))
                .count(),
            1
        );
        assert_eq!(
            data.learned
                .keys()
                .filter(|k| k.contains("claude"))
                .count(),
            1
        );
        let claude_learned = data.learned.get("exe:claude.exe").expect("claude learned");
        assert_eq!(claude_learned.w_bp, 6435);
        assert!(claude_learned.tall);

        // 8 chatgpt hashes -> 1 canonical entry
        let gpt_preset = data.presets.get("exe:chatgpt.exe").expect("chatgpt preset");
        assert_eq!(gpt_preset.w_bp, 6424);
        assert_eq!(
            data.learned
                .keys()
                .filter(|k| k.contains("chatgpt"))
                .count(),
            1
        );

        // Explorer joined cleanly with Cyrillic display name
        let exp = data
            .presets
            .get("exe:explorer.exe")
            .expect("explorer preset");
        assert_eq!(exp.display_name, "Проводник");
        assert_eq!(exp.w_bp, 3810);

        // Orphan preset ("Edge" with no App-* twin) mapped to `exe:msedge.exe`
        let edge = data
            .presets
            .get("exe:msedge.exe")
            .expect("orphan Edge preset");
        assert_eq!(edge.w_bp, 6200);

        // Temp `moz*` and GUID basenames completely dropped
        assert!(!data.presets.keys().any(|k| k.contains("moz")));
        assert!(!data.learned.keys().any(|k| k.contains("moz")));
        assert!(!data.learned.keys().any(|k| k.contains("0d395af3")));

        // Legacy `-P` portrait section dropped (telegram only appeared in `-P`)
        assert!(!data.learned.contains_key("exe:telegram.exe"));

        // Exclusions extracted (`Excluded=1` kept, `Excluded=0` omitted)
        assert_eq!(
            data.exclusions.get("exe:obs64.exe").map(String::as_str),
            Some("Obs64")
        );
        assert!(!data.exclusions.contains_key("exe:notepad.exe"));

        // General preferences parsed
        assert_eq!(data.gap_px, Some(0));
        assert_eq!(data.remember_sizes, Some(true));
        assert_eq!(data.center_magnet, Some(true));

        let preview = data.preview();
        assert_eq!(preview.presets, 4); // chatgpt, claude, explorer, msedge
        assert_eq!(preview.exclusions, 1);
    }

    #[test]
    fn deduplication_prefers_fnv1a_hash_of_running_exe_path() {
        let running_path = r"C:\Users\loki2\AppData\Local\AnthropicClaude\app-1.2.0\Claude.exe";
        let running_hash = windropper_fnv1a_hash(running_path);
        let old_hash = windropper_fnv1a_hash(
            r"C:\Users\loki2\AppData\Local\AnthropicClaude\app-1.0.1\claude.exe",
        );

        let ini = format!(
            "[App-{old_hash}-L]\nName=claude.exe\nW=5000\nH=10000\nMode=1\n\
             [Preset-{old_hash}-L]\nSaved=1\nName=Claude\nX=1000\nY=0\nW=5000\nH=10000\n\
             [App-{running_hash}-L]\nName=claude.exe\nW=7656\nH=10000\nMode=1\n\
             [Preset-{running_hash}-L]\nSaved=1\nName=Claude\nX=1706\nY=0\nW=7656\nH=10000\n"
        );

        // Without running paths: first wins (5000)
        let default_res = parse_windropper_ini(&ini);
        assert_eq!(default_res.presets["exe:claude.exe"].w_bp, 5000);

        // With running path supplied: running hash wins (7656)
        let running_res = parse_windropper_ini_with_running(&ini, &[running_path]);
        assert_eq!(running_res.presets["exe:claude.exe"].w_bp, 7656);
        assert_eq!(running_res.learned["exe:claude.exe"].w_bp, 7656);
    }

    #[test]
    fn decodes_utf16le_with_and_without_bom_utf8_and_cp1251_ini_bytes() {
        let sample = "[Preset-1122334455667788-L]\r\nSaved=1\r\nName=Проводник\r\nX=4180\r\nY=1518\r\nW=3810\r\nH=6990\r\n";

        // 1. UTF-8
        let r_utf8 = parse_windropper_ini_bytes(sample.as_bytes());
        assert_eq!(r_utf8.presets["exe:explorer.exe"].display_name, "Проводник");

        // 2. UTF-16LE with BOM
        let mut utf16_bom = vec![0xFFu8, 0xFEu8];
        for u in sample.encode_utf16() {
            utf16_bom.extend_from_slice(&u.to_le_bytes());
        }
        let r_u16_bom = parse_windropper_ini_bytes(&utf16_bom);
        assert_eq!(
            r_u16_bom.presets["exe:explorer.exe"].display_name,
            "Проводник"
        );

        // 3. UTF-16LE without BOM
        let utf16_nobom = &utf16_bom[2..];
        let r_u16_nobom = parse_windropper_ini_bytes(utf16_nobom);
        assert_eq!(
            r_u16_nobom.presets["exe:explorer.exe"].display_name,
            "Проводник"
        );

        // 4. Legacy CP1251 bytes (exact bytes produced by Win32 WritePrivateProfileStringW)
        let mut cp1251 = b"[Preset-440641724be0267e-L]\r\nSaved=1\r\nName=".to_vec();
        cp1251.extend_from_slice(&[207, 240, 238, 226, 238, 228, 237, 232, 234]); // Проводник
        cp1251.extend_from_slice(b"\r\nX=4180\r\nY=1518\r\nW=3810\r\nH=6990\r\n");
        assert!(looks_like_cp1251_cyrillic(&cp1251));
        assert!(!looks_like_cp1251_cyrillic(b"Name=Caf\xE9\r\n"));
        let r_cp1251 = parse_windropper_ini_bytes(&cp1251);
        assert_eq!(
            r_cp1251.presets["exe:explorer.exe"].display_name,
            "Проводник"
        );
    }

    #[test]
    fn orphan_preset_maps_all_nine_known_windropper_display_names() {
        let cases = [
            ("Проводник", "exe:explorer.exe"),
            ("ChatGPT", "exe:chatgpt.exe"),
            ("Claude", "exe:claude.exe"),
            ("Codex", "exe:codex.exe"),
            ("Telegram", "exe:telegram.exe"),
            ("Zen", "exe:zen.exe"),
            ("Chrome", "exe:chrome.exe"),
            ("Edge", "exe:msedge.exe"),
            ("Firefox", "exe:firefox.exe"),
        ];
        for (idx, (disp, expected_key)) in cases.iter().enumerate() {
            let ini = format!(
                "[Preset-{:x}-L]\nSaved=1\nName={disp}\nX=1000\nY=100\nW=5000\nH=8000\n",
                0x1000_0000u64 + idx as u64
            );
            let parsed = parse_windropper_ini(&ini);
            assert!(
                parsed.presets.contains_key(*expected_key),
                "display name {disp} failed to map to {expected_key}"
            );
        }
    }
}
