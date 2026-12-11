//! Canonical app identity resolution for Window Snap (Blueprint §2.3, D8).
//!
//! Priority order:
//! 1. Own PrismBar desktop window (`prismbar:explorer`, `prismbar:task_manager`,
//!    `prismbar:screenshot_editor`)
//! 2. Window AUMID (`SHGetPropertyStoreForWindow` -> `PKEY_AppUserModel_ID`)
//! 3. Packaged process AUMID (`GetApplicationUserModelId`, resolving `ApplicationFrameHost.exe`
//!    child CoreWindow when needed)
//! 4. Normalized executable basename (`exe:<lower basename>`), appending `#<lower class>` for
//!    generic launcher hosts (`javaw.exe`, `python.exe`, `pythonw.exe`, `python3*.exe`,
//!    `electron.exe`, `rundll32.exe`) with `fallback: Some("exe:<lower basename>")`.
//!
//! Versioned install paths (Electron / Squirrel `app-1.0.1\claude.exe` vs `app-1.2.0\claude.exe`)
//! collapse to the exact same canonical identity so app updates never wipe saved presets.
//! Temp-directory executables set `stable = false` so transient launchers are never learned.
//!
//! Owned by Wave-1 worker `snap-core` (A2).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[cfg(target_os = "windows")]
use windows::core::{GUID, PCWSTR, PWSTR};
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::HWND;
#[cfg(target_os = "windows")]
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::CoTaskMemFree;
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetWindowThreadProcessId, IsWindow};

#[cfg(target_os = "windows")]
use crate::windows_tracker::{
    is_application_frame_host, lookup_own_desktop_window, process_aumid, process_exe_path,
    resolve_uwp_core_window_hwnd, ComGuard,
};

/// `PKEY_AppUserModel_ID` (`{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}`, pid 5).
#[cfg(target_os = "windows")]
const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9F4C_2855_9F79_4B39_A8D0_E1D4_2DE1_D5F3),
    pid: 5,
};

const FILE_DESC_CACHE_MAX_ENTRIES: usize = 256;

/// Canonical application identity for preset/learned/exclusion storage and lookup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppIdentity {
    pub primary: String,
    pub fallback: Option<String>,
    pub display_name: String,
    pub exe_basename: String,
    pub aumid: Option<String>,
    pub stable: bool,
}

/// Pure, OS-independent inputs for [`resolve_from_parts`].
#[derive(Debug, Clone, Default)]
pub struct IdentityParts<'a> {
    /// Own PrismBar desktop window `(group_key, display_name)` from `windows_tracker`.
    pub own_desktop: Option<(&'a str, &'a str)>,
    /// Window-level AUMID (`SHGetPropertyStoreForWindow` -> `PKEY_AppUserModel_ID`).
    pub window_aumid: Option<&'a str>,
    /// Packaged process AUMID (`GetApplicationUserModelId`), after UWP child resolution.
    pub process_aumid: Option<&'a str>,
    /// Full executable path (after UWP child resolution if hosted in `ApplicationFrameHost.exe`).
    pub exe_path: Option<&'a str>,
    /// Win32 window class name (`GetClassNameW`).
    pub class_name: Option<&'a str>,
    /// PE version-info `FileDescription` string (`GetFileVersionInfoW`).
    pub file_description: Option<&'a str>,
    /// Additional temp directory roots (e.g. `%TEMP%`, `%TMP%`) to mark as unstable.
    pub temp_dirs: &'a [&'a str],
}

/// Returns `true` if `exe_basename_lower` is a generic runtime/launcher host whose windows
/// represent distinct applications distinguished by window class name (`#<lower class>`).
pub fn is_launcher_host(exe_basename_lower: &str) -> bool {
    matches!(
        exe_basename_lower,
        "javaw.exe" | "python.exe" | "pythonw.exe" | "electron.exe" | "rundll32.exe"
    ) || (exe_basename_lower.starts_with("python3") && exe_basename_lower.ends_with(".exe"))
}

/// Extracts a lowercased file basename from any Windows/POSIX path.
pub fn extract_basename_lower(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let name = trimmed
        .rsplit(|c| c == '\\' || c == '/')
        .next()
        .unwrap_or(trimmed)
        .trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_ascii_lowercase())
    }
}

/// Returns `true` when `exe_path` resides inside a temporary directory (`%TEMP%`, `%TMP%`,
/// `\AppData\Local\Temp\`, `\Windows\Temp\`, or any caller-supplied `temp_dirs`).
pub fn is_temp_exe_path(exe_path: &str, temp_dirs: &[&str]) -> bool {
    let norm = normalize_win_path(exe_path);
    if norm.is_empty() {
        return false;
    }
    if norm.contains("\\appdata\\local\\temp\\") || norm.contains("\\windows\\temp\\") {
        return true;
    }
    for dir in temp_dirs {
        let dir_norm = normalize_win_path(dir);
        let dir_clean = dir_norm.trim_end_matches('\\');
        if dir_clean.is_empty() {
            continue;
        }
        if norm.len() > dir_clean.len()
            && norm.starts_with(dir_clean)
            && norm.as_bytes()[dir_clean.len()] == b'\\'
        {
            return true;
        }
    }
    false
}

fn normalize_win_path(raw: &str) -> String {
    raw.trim()
        .trim_matches('"')
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn clean_opt(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Derives a clean human-readable display name from a basename sans `.exe` (no hardcoded table).
pub fn clean_display_name_from_basename(basename: &str) -> String {
    let trimmed = basename.trim();
    let stem = if trimmed.len() > 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(".exe") {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    };
    let stem = stem.trim();
    if stem.is_empty() {
        return String::new();
    }
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::with_capacity(stem.len());
            for up in first.to_uppercase() {
                out.push(up);
            }
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

/// Pure, deterministic identity resolution from extracted window/process metadata.
pub fn resolve_from_parts(parts: &IdentityParts<'_>) -> AppIdentity {
    let exe_basename = parts
        .exe_path
        .and_then(extract_basename_lower)
        .unwrap_or_default();

    // 1. Own PrismBar desktop windows (`prismbar:explorer`, `prismbar:task_manager`,
    //    `prismbar:screenshot_editor`) keep isolated synthetic identities.
    if let Some((group_key, disp)) = parts.own_desktop {
        let key = group_key.trim().to_ascii_lowercase();
        if !key.is_empty() {
            let display_name = clean_opt(Some(disp)).unwrap_or_else(|| {
                let suffix = key.rsplit(':').next().unwrap_or(&key);
                clean_display_name_from_basename(suffix)
            });
            return AppIdentity {
                primary: key,
                fallback: None,
                display_name,
                exe_basename: if exe_basename.is_empty() {
                    "prismbar.exe".to_string()
                } else {
                    exe_basename
                },
                aumid: None,
                stable: true,
            };
        }
    }

    // 2. AUMID priority: window property store -> packaged process AUMID.
    let aumid = clean_opt(parts.window_aumid).or_else(|| clean_opt(parts.process_aumid));
    let class_lower = clean_opt(parts.class_name).map(|c| c.to_ascii_lowercase());

    let is_uwp_host_exe = exe_basename == "applicationframehost.exe";
    let usable_exe = !exe_basename.is_empty() && !is_uwp_host_exe;

    let (primary, fallback) = if let Some(ref raw_aumid) = aumid {
        let primary = format!("aumid:{}", raw_aumid.to_ascii_lowercase());
        let fallback = if usable_exe {
            Some(format!("exe:{exe_basename}"))
        } else {
            None
        };
        (primary, fallback)
    } else if usable_exe {
        let base_key = format!("exe:{exe_basename}");
        if is_launcher_host(&exe_basename) {
            if let Some(ref cls) = class_lower {
                (format!("{base_key}#{cls}"), Some(base_key))
            } else {
                (base_key, None)
            }
        } else {
            (base_key, None)
        }
    } else if let Some(ref cls) = class_lower {
        (format!("class:{cls}"), None)
    } else {
        (String::new(), None)
    };

    // 3. Display name: PE FileDescription -> clean basename sans `.exe` -> AUMID/class fallback.
    let display_name = clean_opt(parts.file_description)
        .or_else(|| {
            if usable_exe {
                let clean = clean_display_name_from_basename(&exe_basename);
                (!clean.is_empty()).then_some(clean)
            } else {
                None
            }
        })
        .or_else(|| {
            aumid.as_deref().and_then(|a| {
                let tail = a.rsplit('!').next().unwrap_or(a);
                let tail = tail.rsplit('.').next().unwrap_or(tail);
                let clean = clean_display_name_from_basename(tail);
                (!clean.is_empty()).then_some(clean)
            })
        })
        .or_else(|| clean_opt(parts.class_name))
        .unwrap_or_default();

    // 4. Temp-dir stability check: never learn transient temp launchers.
    let in_temp = parts
        .exe_path
        .is_some_and(|p| is_temp_exe_path(p, parts.temp_dirs));
    let stable = !primary.is_empty() && !in_temp;

    AppIdentity {
        primary,
        fallback,
        display_name,
        exe_basename,
        aumid,
        stable,
    }
}

/// Resolves the canonical [`AppIdentity`] of a live Win32 `HWND`.
#[cfg(target_os = "windows")]
pub fn resolve(hwnd_raw: isize) -> AppIdentity {
    if hwnd_raw == 0 {
        return AppIdentity::default();
    }

    // Fast path for registered PrismBar desktop windows (`explorer`, `task_manager`,
    // `screenshot_editor`).
    if let Some(own) = lookup_own_desktop_window(hwnd_raw) {
        let cur_exe = std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().to_string());
        return resolve_from_parts(&IdentityParts {
            own_desktop: Some((&own.group_key, &own.display_name)),
            exe_path: cur_exe.as_deref(),
            ..Default::default()
        });
    }

    let hwnd = HWND(hwnd_raw as *mut _);
    if !unsafe { IsWindow(hwnd).as_bool() } {
        return AppIdentity::default();
    }

    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    let class_name = read_window_class_name(hwnd);
    let mut window_aumid = read_window_aumid(hwnd);
    let mut exe_path = if pid != 0 {
        process_exe_path(pid)
    } else {
        None
    };
    let mut proc_aumid = if pid != 0 { process_aumid(pid) } else { None };

    // Resolve UWP app hosted inside `ApplicationFrameHost.exe` via child CoreWindow.
    if exe_path.as_deref().is_some_and(is_application_frame_host) {
        if let Some((child_hwnd, child_pid)) = resolve_uwp_core_window_hwnd(hwnd, pid) {
            if window_aumid.is_none() {
                window_aumid = read_window_aumid(child_hwnd);
            }
            if let Some(child_aumid) = process_aumid(child_pid) {
                proc_aumid = Some(child_aumid);
            }
            if let Some(child_exe) = process_exe_path(child_pid) {
                exe_path = Some(child_exe);
            }
        }
    }

    let file_description = exe_path
        .as_deref()
        .and_then(read_pe_file_description_cached);

    let temp_owned = collect_system_temp_dirs();
    let temp_refs: Vec<&str> = temp_owned.iter().map(String::as_str).collect();

    resolve_from_parts(&IdentityParts {
        own_desktop: None,
        window_aumid: window_aumid.as_deref(),
        process_aumid: proc_aumid.as_deref(),
        exe_path: exe_path.as_deref(),
        class_name: class_name.as_deref(),
        file_description: file_description.as_deref(),
        temp_dirs: &temp_refs,
    })
}

#[cfg(not(target_os = "windows"))]
pub fn resolve(_hwnd_raw: isize) -> AppIdentity {
    AppIdentity::default()
}

#[cfg(target_os = "windows")]
fn collect_system_temp_dirs() -> Vec<String> {
    let mut dirs = Vec::with_capacity(3);
    for key in ["TEMP", "TMP"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                dirs.push(trimmed.to_string());
            }
        }
    }
    if let Some(s) = std::env::temp_dir().to_str() {
        let trimmed = s.trim();
        if !trimmed.is_empty() && !dirs.iter().any(|d| d.eq_ignore_ascii_case(trimmed)) {
            dirs.push(trimmed.to_string());
        }
    }
    dirs
}

#[cfg(target_os = "windows")]
fn read_window_class_name(hwnd: HWND) -> Option<String> {
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return None;
    }
    let s = String::from_utf16_lossy(&buf[..len as usize]);
    let trimmed = s.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// RAII wrapper freeing a COM task-allocated `PWSTR` (`CoTaskMemFree`).
#[cfg(target_os = "windows")]
struct CoTaskPwstrGuard(PWSTR);

#[cfg(target_os = "windows")]
impl CoTaskPwstrGuard {
    fn into_string(self) -> Option<String> {
        if self.0.is_null() {
            return None;
        }
        let s = unsafe { self.0.to_string().ok() };
        s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
    }
}

#[cfg(target_os = "windows")]
impl Drop for CoTaskPwstrGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CoTaskMemFree(Some(self.0 .0 as *const _));
            }
        }
    }
}

/// Queries `PKEY_AppUserModel_ID` from a window's shell property store (`AD-5` COM-safe).
#[cfg(target_os = "windows")]
fn read_window_aumid(hwnd: HWND) -> Option<String> {
    let _com = ComGuard::init_sta();
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        let pv = store.GetValue(&PKEY_APP_USER_MODEL_ID).ok()?;
        let pstr = PropVariantToStringAlloc(&pv).ok()?;
        CoTaskPwstrGuard(pstr).into_string()
    }
}

#[cfg(target_os = "windows")]
static FILE_DESC_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

#[cfg(target_os = "windows")]
fn read_pe_file_description_cached(exe_path: &str) -> Option<String> {
    let key = normalize_win_path(exe_path);
    if key.is_empty() {
        return None;
    }
    let cache = FILE_DESC_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(&key) {
            return hit.clone();
        }
    }
    let desc = read_pe_file_description(exe_path);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= FILE_DESC_CACHE_MAX_ENTRIES && !guard.contains_key(&key) {
            guard.clear();
        }
        guard.insert(key, desc.clone());
    }
    desc
}

/// Reads PE version-info `FileDescription` via `GetFileVersionInfoW` + `VerQueryValueW`.
#[cfg(target_os = "windows")]
pub fn read_pe_file_description(exe_path: &str) -> Option<String> {
    let wide_path: Vec<u16> = exe_path.encode_utf16().chain(std::iter::once(0)).collect();
    let mut handle = 0u32;
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(wide_path.as_ptr()), Some(&mut handle)) };
    if size == 0 {
        return None;
    }

    let mut buffer = vec![0u8; size as usize];
    unsafe {
        GetFileVersionInfoW(
            PCWSTR(wide_path.as_ptr()),
            0,
            size,
            buffer.as_mut_ptr() as *mut _,
        )
        .ok()?;
    }

    let mut lang_pairs: Vec<(u16, u16)> = Vec::new();
    let trans_query: Vec<u16> = "\\VarFileInfo\\Translation\0".encode_utf16().collect();
    let mut trans_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let mut trans_len = 0u32;
    let has_trans = unsafe {
        VerQueryValueW(
            buffer.as_ptr() as *const _,
            PCWSTR(trans_query.as_ptr()),
            &mut trans_ptr,
            &mut trans_len,
        )
        .as_bool()
    };
    if has_trans && !trans_ptr.is_null() && trans_len >= 4 {
        let count = (trans_len as usize) / 4;
        let words = unsafe { std::slice::from_raw_parts(trans_ptr as *const u16, count * 2) };
        for chunk in words.chunks_exact(2) {
            lang_pairs.push((chunk[0], chunk[1]));
        }
    }

    // Standard English/Russian/neutral fallbacks if translation table is absent or empty.
    for fallback in [
        (0x0409u16, 0x04B0u16),
        (0x0419u16, 0x04B0u16),
        (0x0409u16, 0x04E4u16),
        (0x0000u16, 0x04B0u16),
    ] {
        if !lang_pairs.contains(&fallback) {
            lang_pairs.push(fallback);
        }
    }

    for (lang, cp) in lang_pairs {
        let sub_block = format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription\0");
        let wide_sub: Vec<u16> = sub_block.encode_utf16().collect();
        let mut val_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut val_len = 0u32;
        let ok = unsafe {
            VerQueryValueW(
                buffer.as_ptr() as *const _,
                PCWSTR(wide_sub.as_ptr()),
                &mut val_ptr,
                &mut val_len,
            )
            .as_bool()
        };
        if ok && !val_ptr.is_null() && val_len > 0 {
            let slice =
                unsafe { std::slice::from_raw_parts(val_ptr as *const u16, val_len as usize) };
            let nul_pos = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
            let text = String::from_utf16_lossy(&slice[..nul_pos]);
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squirrel_electron_auto_update_paths_collapse_to_identical_key() {
        let v1 = resolve_from_parts(&IdentityParts {
            exe_path: Some(r"C:\Users\loki2\AppData\Local\AnthropicClaude\app-1.0.1\claude.exe"),
            class_name: Some("Chrome_WidgetWin_1"),
            file_description: Some("Claude"),
            ..Default::default()
        });
        let v2 = resolve_from_parts(&IdentityParts {
            exe_path: Some(r"C:\Users\loki2\AppData\Local\AnthropicClaude\app-1.2.0\Claude.exe"),
            class_name: Some("Chrome_WidgetWin_1"),
            file_description: Some("Claude"),
            ..Default::default()
        });

        assert_eq!(v1.primary, "exe:claude.exe");
        assert_eq!(v1.primary, v2.primary);
        assert_eq!(v1.fallback, None);
        assert_eq!(v1.display_name, "Claude");
        assert_eq!(v1.exe_basename, "claude.exe");
        assert!(v1.stable);
        assert!(v2.stable);

        // Same stability when packaged with AUMID across version folders
        let a1 = resolve_from_parts(&IdentityParts {
            process_aumid: Some("Claude_pzs8sxrjxfjjc!Claude"),
            exe_path: Some(
                r"C:\Program Files\WindowsApps\Claude_1.0.1.0_x64__pzs8sxrjxfjjc\app\claude.exe",
            ),
            file_description: Some("Claude"),
            ..Default::default()
        });
        let a2 = resolve_from_parts(&IdentityParts {
            process_aumid: Some("Claude_pzs8sxrjxfjjc!Claude"),
            exe_path: Some(
                r"C:\Program Files\WindowsApps\Claude_1.2.0.0_x64__pzs8sxrjxfjjc\app\claude.exe",
            ),
            file_description: Some("Claude"),
            ..Default::default()
        });
        assert_eq!(a1.primary, "aumid:claude_pzs8sxrjxfjjc!claude");
        assert_eq!(a1.primary, a2.primary);
        assert_eq!(a1.fallback.as_deref(), Some("exe:claude.exe"));
        assert!(a1.stable);
    }

    #[test]
    fn window_aumid_beats_process_aumid_and_exe() {
        let id = resolve_from_parts(&IdentityParts {
            window_aumid: Some("Microsoft.Chrome.WebApp.ChatGPT"),
            process_aumid: Some("Google.Chrome!App"),
            exe_path: Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            file_description: Some("Google Chrome"),
            ..Default::default()
        });
        assert_eq!(id.primary, "aumid:microsoft.chrome.webapp.chatgpt");
        assert_eq!(id.fallback.as_deref(), Some("exe:chrome.exe"));
        assert_eq!(
            id.aumid.as_deref(),
            Some("Microsoft.Chrome.WebApp.ChatGPT")
        );
        assert_eq!(id.display_name, "Google Chrome");
        assert!(id.stable);
    }

    #[test]
    fn uwp_host_fallback_does_not_leak_applicationframehost() {
        let id = resolve_from_parts(&IdentityParts {
            window_aumid: Some("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            exe_path: Some(r"C:\Windows\System32\ApplicationFrameHost.exe"),
            ..Default::default()
        });
        assert_eq!(
            id.primary,
            "aumid:microsoft.windowscalculator_8wekyb3d8bbwe!app"
        );
        assert_eq!(id.fallback, None);
        assert!(id.stable);
    }

    #[test]
    fn launcher_hosts_append_window_class_with_exe_fallback() {
        for host in [
            r"C:\Program Files\Java\bin\javaw.exe",
            r"C:\Python312\python.exe",
            r"C:\Python312\pythonw.exe",
            r"C:\Python312\python3.12.exe",
            r"C:\dev\node_modules\electron\dist\electron.exe",
            r"C:\Windows\System32\rundll32.exe",
        ] {
            let id = resolve_from_parts(&IdentityParts {
                exe_path: Some(host),
                class_name: Some("SunAwtFrame"),
                ..Default::default()
            });
            let base = extract_basename_lower(host).unwrap();
            assert_eq!(id.primary, format!("exe:{base}#sunawtframe"));
            assert_eq!(id.fallback.as_deref(), Some(format!("exe:{base}").as_str()));
            assert!(id.stable);
        }
    }

    #[test]
    fn own_prismbar_desktop_windows_map_to_synthetic_keys() {
        for (key, name) in [
            ("prismbar:explorer", "Obsidian Explorer"),
            ("prismbar:task_manager", "Obsidian Task Manager"),
            ("prismbar:screenshot_editor", "Скриншоты"),
        ] {
            let id = resolve_from_parts(&IdentityParts {
                own_desktop: Some((key, name)),
                exe_path: Some(r"C:\Program Files\PrismBar\prismbar.exe"),
                ..Default::default()
            });
            assert_eq!(id.primary, key);
            assert_eq!(id.fallback, None);
            assert_eq!(id.display_name, name);
            assert!(id.stable);
        }
    }

    #[test]
    fn temp_directory_executables_mark_unstable() {
        let appdata_temp = resolve_from_parts(&IdentityParts {
            exe_path: Some(r"C:\Users\loki2\AppData\Local\Temp\nsu1234\installer.exe"),
            ..Default::default()
        });
        assert_eq!(appdata_temp.primary, "exe:installer.exe");
        assert!(!appdata_temp.stable);

        let custom_temp = resolve_from_parts(&IdentityParts {
            exe_path: Some(r"D:\ScratchTemp\runner\tool.exe"),
            temp_dirs: &[r"D:\ScratchTemp"],
            ..Default::default()
        });
        assert!(!custom_temp.stable);

        // Prefix-only trap: `D:\ScratchTemp2\app.exe` is NOT inside `D:\ScratchTemp`
        let non_temp = resolve_from_parts(&IdentityParts {
            exe_path: Some(r"D:\ScratchTemp2\app.exe"),
            temp_dirs: &[r"D:\ScratchTemp"],
            ..Default::default()
        });
        assert!(non_temp.stable);
    }

    #[test]
    fn display_name_falls_back_cleanly_without_hardcoded_table() {
        let id = resolve_from_parts(&IdentityParts {
            exe_path: Some(r"C:\Apps\t3 code (nightly).exe"),
            file_description: None,
            ..Default::default()
        });
        assert_eq!(id.display_name, "T3 code (nightly)");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn pe_file_description_reads_real_windows_binary() {
        let explorer = r"C:\Windows\explorer.exe";
        if std::path::Path::new(explorer).exists() {
            let desc = read_pe_file_description(explorer);
            assert!(
                desc.as_deref().is_some_and(|s| !s.is_empty()),
                "expected non-empty PE FileDescription for explorer.exe, got {desc:?}"
            );
        }
    }
}
