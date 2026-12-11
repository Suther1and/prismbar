//! Standalone companion app detection, data import, graceful stop, reversible autostart
//! handoff, and revert for WinDropper and Screenshotter (Blueprint §1.8, D2).
//!
//! Safety invariants:
//! - Detection (`detect_companion`) is strictly read-only and never modifies running processes,
//!   registry keys, scheduled tasks, or standalone data files.
//! - History migration strictly **copies** (never moves or deletes) standalone PNGs.
//! - Autostart disable/enable is 100% reversible (`StartupApproved` / Task `Enabled`).
//! - All config changes execute as ONE atomic `AD-4` mutation via `mutate_config_and_emit_crate`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

use crate::elevated_helper::{HelperRpcRequest, HelperRuntime};
use crate::locks_startup::{
    clean_display_windows_path, collect_startup_entries_raw, execute_startup_toggle_local,
    parse_startup_entry_id, StartupEntryId,
};
use crate::screenshotter::settings_import::parse_screenshotter_import;
use crate::screenshotter::{self, history, imagefmt, ScreenshotsService};
use crate::tools_config::{
    apply_screenshot_patch, CompanionStatus, HandoffOptions, HandoffReport, ImportPreview,
    ScreenshotSettings, ScreenshotSettingsPatch, StartupRef, ToolId, WindowSnapSettings,
};
use crate::window_snap::identity::extract_basename_lower;
use crate::window_snap::ini_import::{
    default_windropper_ini_path, parse_windropper_ini_bytes_with_running, IniImportData,
};
use crate::window_snap::WindowSnapService;
use crate::{windows_tracker, AppState};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
use windows::core::{Interface, BSTR, PWSTR, VARIANT};
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{CloseHandle, BOOL, FILETIME, HANDLE, HWND, LPARAM, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
#[cfg(target_os = "windows")]
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::TaskScheduler::{
    IExecAction, IRegisteredTask, ITaskFolder, ITaskService, TaskScheduler, TASK_ACTION_EXEC,
    TASK_ACTION_TYPE,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetExitCodeProcess, GetProcessTimes, OpenProcess,
    QueryFullProcessImageNameW, TerminateProcess, CREATE_NO_WINDOW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
};

#[cfg(target_os = "windows")]
const STILL_ACTIVE_EXIT_CODE: u32 = 259;

const WINDROPPER_EXE_NAME: &str = "windropper.exe";
const SCREENSHOTTER_EXE_NAME: &str = "screenshotter.exe";
const SCREENSHOTTER_APPDATA_DIR: &str = "com.loki2.screenshotter";

#[cfg(target_os = "windows")]
struct HandleGuard(HANDLE);

#[cfg(target_os = "windows")]
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn target_exe_name_lower(tool: ToolId) -> &'static str {
    match tool {
        ToolId::WindowSnap => WINDROPPER_EXE_NAME,
        ToolId::Screenshots => SCREENSHOTTER_EXE_NAME,
    }
}

fn companion_display_name(tool: ToolId) -> &'static str {
    match tool {
        ToolId::WindowSnap => "WinDropper",
        ToolId::Screenshots => "Screenshotter",
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn strip_outer_quotes(raw: &str) -> String {
    let trimmed = raw.trim();
    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(trimmed);
    clean_display_windows_path(unquoted)
}

/// Pure matcher determining whether a Windows startup entry (`folder:*`, `reg:*`, `task:*`)
/// belongs to standalone WinDropper or Screenshotter (checking name, path, executable, and args).
pub fn matches_companion_startup_entry_with_args(
    tool: ToolId,
    id: &str,
    name: &str,
    source_location: &str,
    target_path: &str,
    args: &str,
) -> bool {
    let name_lc = name.trim().to_ascii_lowercase();
    let loc_lc = source_location.trim().to_ascii_lowercase();
    let id_lc = id.trim().to_ascii_lowercase();
    let args_lc = args.trim().to_ascii_lowercase();
    let target_clean = strip_outer_quotes(target_path);
    let target_base = extract_basename_lower(&target_clean);

    match tool {
        ToolId::WindowSnap => {
            target_base.as_deref() == Some(WINDROPPER_EXE_NAME)
                || name_lc == "windropper"
                || name_lc.starts_with("windropper-")
                || name_lc.starts_with("windropper_")
                || loc_lc.starts_with(r"\windropper")
                || loc_lc.contains(r"\windropper\")
                || loc_lc.contains(r"\windropper-")
                || id_lc == "reg:hkcu:windropper"
                || id_lc.starts_with(r"task:\windropper")
                || args_lc.contains(WINDROPPER_EXE_NAME)
        }
        ToolId::Screenshots => {
            target_base.as_deref() == Some(SCREENSHOTTER_EXE_NAME)
                || name_lc == "screenshotter"
                || name_lc.starts_with("screenshotter-")
                || name_lc.starts_with("screenshotter_")
                || loc_lc.starts_with(r"\screenshotter")
                || loc_lc.contains(r"\screenshotter\")
                || loc_lc.contains(r"\screenshotter-")
                || id_lc == "reg:hkcu:screenshotter"
                || id_lc.starts_with(r"task:\screenshotter")
                || args_lc.contains(SCREENSHOTTER_EXE_NAME)
        }
    }
}

/// Pure matcher determining whether a Windows startup entry (`folder:*`, `reg:*`, `task:*`)
/// belongs to standalone WinDropper or Screenshotter.
pub fn matches_companion_startup_entry(
    tool: ToolId,
    id: &str,
    name: &str,
    source_location: &str,
    target_path: &str,
) -> bool {
    matches_companion_startup_entry_with_args(tool, id, name, source_location, target_path, "")
}

/// Pure resolver choosing standalone Screenshotter's active data directory:
/// 1. Portable mode `<exe_dir>\data` (if `settings.json` or `history\` exists beside any detected exe).
/// 2. Standard roaming dir `%APPDATA%\com.loki2.screenshotter` (if `settings.json` or `history\` exists).
pub fn resolve_screenshotter_data_dir(
    exe_candidates: &[String],
    roaming_appdata: Option<&Path>,
) -> Option<PathBuf> {
    for candidate in exe_candidates {
        let cleaned = strip_outer_quotes(candidate);
        if cleaned.is_empty() {
            continue;
        }
        if let Some(exe_dir) = Path::new(&cleaned).parent() {
            let portable = exe_dir.join("data");
            if portable.join("settings.json").is_file() || portable.join("history").is_dir() {
                return Some(portable);
            }
        }
    }

    if let Some(roaming) = roaming_appdata {
        let std_dir = roaming.join(SCREENSHOTTER_APPDATA_DIR);
        if std_dir.join("settings.json").is_file() || std_dir.join("history").is_dir() {
            return Some(std_dir);
        }
    }

    None
}

// ======================= PROCESS SCANNING (READ-ONLY) =======================

#[cfg(target_os = "windows")]
fn query_process_image_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let _guard = HandleGuard(handle);
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .is_ok()
            && len > 0
        {
            let raw = String::from_utf16_lossy(&buf[..len as usize]);
            let cleaned = clean_display_windows_path(&raw);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn scan_running_companion_processes(tool: ToolId) -> (Vec<u32>, Option<String>) {
    let target_name = target_exe_name_lower(tool);
    let own_pid = unsafe { GetCurrentProcessId() };
    let mut pids = Vec::new();
    let mut exe_path: Option<String> = None;

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return (pids, exe_path);
        };
        let _guard = HandleGuard(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                if pid != 0 && pid != own_pid {
                    let nul = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                    if name.eq_ignore_ascii_case(target_name) {
                        pids.push(pid);
                        if exe_path.is_none() {
                            exe_path = query_process_image_path(pid);
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
    }

    pids.sort_unstable();
    pids.dedup();
    (pids, exe_path)
}

#[cfg(not(target_os = "windows"))]
fn scan_running_companion_processes(_tool: ToolId) -> (Vec<u32>, Option<String>) {
    (Vec::new(), None)
}

/// Fast process-only check whether the standalone companion (`Windropper.exe` / `Screenshotter.exe`)
/// is currently running (avoids COM Task Scheduler / disk parsing during hot toggle paths).
pub fn has_running_companion(tool: ToolId) -> bool {
    !scan_running_companion_processes(tool).0.is_empty()
}

#[cfg(target_os = "windows")]
fn collect_all_running_exe_paths() -> Vec<String> {
    let mut paths = Vec::new();
    let mut seen = HashSet::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return paths;
        };
        let _guard = HandleGuard(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                if let Some(p) = query_process_image_path(entry.th32ProcessID) {
                    let low = p.to_ascii_lowercase();
                    if seen.insert(low) {
                        paths.push(p);
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
    }
    paths
}

#[cfg(not(target_os = "windows"))]
fn collect_all_running_exe_paths() -> Vec<String> {
    Vec::new()
}

// ======================= AUTOSTART INSPECTION (READ-ONLY) =======================

const TASK_ENUM_HIDDEN_FLAG: i32 = 1;
const MAX_COMPANION_TASK_FOLDER_DEPTH: usize = 6;

fn is_skipped_windows_task_folder(path: &str) -> bool {
    let lc = path.trim().to_ascii_lowercase();
    lc == r"\microsoft\windows" || lc.starts_with(r"\microsoft\windows\")
}

#[cfg(target_os = "windows")]
unsafe fn inspect_registered_companion_task(
    tool: ToolId,
    task: &IRegisteredTask,
) -> Option<(StartupRef, Option<String>)> {
    let task_path = task.Path().map(|b| b.to_string()).unwrap_or_default();
    if task_path.is_empty() {
        return None;
    }
    let task_name = task.Name().map(|b| b.to_string()).unwrap_or_default();
    let mut exec_path = String::new();
    let mut exec_args = String::new();
    let mut matched_by_action = false;

    if let Ok(def) = task.Definition() {
        if let Ok(actions) = def.Actions() {
            let mut act_count = 0i32;
            let _ = actions.Count(&mut act_count);
            for ai in 1..=act_count {
                if let Ok(action) = actions.get_Item(ai) {
                    let mut act_type = TASK_ACTION_TYPE::default();
                    if action.Type(&mut act_type).is_ok() && act_type == TASK_ACTION_EXEC {
                        if let Ok(exec) = action.cast::<IExecAction>() {
                            let mut p = BSTR::new();
                            let cleaned = if exec.Path(&mut p).is_ok() {
                                strip_outer_quotes(&p.to_string())
                            } else {
                                String::new()
                            };
                            let mut a = BSTR::new();
                            let args_str = if exec.Arguments(&mut a).is_ok() {
                                a.to_string().trim().to_string()
                            } else {
                                String::new()
                            };
                            if exec_path.is_empty() && !cleaned.is_empty() {
                                exec_path = cleaned.clone();
                                exec_args = args_str.clone();
                            }
                            let id_probe = format!("task:{task_path}");
                            if matches_companion_startup_entry_with_args(
                                tool,
                                &id_probe,
                                &task_name,
                                &task_path,
                                &cleaned,
                                &args_str,
                            ) {
                                if !cleaned.is_empty() {
                                    exec_path = cleaned;
                                }
                                exec_args = args_str;
                                matched_by_action = true;
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    let id = format!("task:{task_path}");
    if !matched_by_action
        && !matches_companion_startup_entry_with_args(
            tool,
            &id,
            &task_name,
            &task_path,
            &exec_path,
            &exec_args,
        )
    {
        return None;
    }

    let enabled = task.Enabled().map(|v| v.as_bool()).unwrap_or(true);
    Some((
        StartupRef {
            id,
            source: "task_scheduler".to_string(),
            enabled,
        },
        (!exec_path.is_empty()).then_some(exec_path),
    ))
}

#[cfg(target_os = "windows")]
unsafe fn walk_companion_tasks_recursive(
    tool: ToolId,
    folder: &ITaskFolder,
    depth: usize,
    seen: &mut HashSet<String>,
    out: &mut Vec<(StartupRef, Option<String>)>,
) {
    if depth > MAX_COMPANION_TASK_FOLDER_DEPTH {
        return;
    }
    let folder_path = folder
        .Path()
        .map(|b| b.to_string())
        .unwrap_or_else(|_| "\\".to_string());
    if is_skipped_windows_task_folder(&folder_path) {
        return;
    }

    // TASK_ENUM_HIDDEN (1) ensures hidden elevated admin-startup tasks are never skipped.
    if let Ok(tasks) = folder.GetTasks(TASK_ENUM_HIDDEN_FLAG) {
        let count = tasks.Count().unwrap_or(0);
        for i in 1..=count {
            let Ok(task) = tasks.get_Item(&VARIANT::from(i)) else {
                continue;
            };
            if let Some((task_ref, task_exe)) = inspect_registered_companion_task(tool, &task) {
                let id_low = task_ref.id.to_ascii_lowercase();
                if seen.insert(id_low) {
                    out.push((task_ref, task_exe));
                }
            }
        }
    }

    if let Ok(subfolders) = folder.GetFolders(0) {
        let count = subfolders.Count().unwrap_or(0);
        for i in 1..=count {
            if let Ok(sub) = subfolders.get_Item(&VARIANT::from(i)) {
                walk_companion_tasks_recursive(tool, &sub, depth + 1, seen, out);
            }
        }
    }
}

/// Full Task Scheduler scan (recursive outside `\Microsoft\Windows\*`, including hidden tasks)
/// catching standalone WinDropper / Screenshotter tasks regardless of trigger type.
/// Designed to run both locally (Medium-IL) and inside High-IL `ElevatedHelper` via RPC
/// so admin-startup tasks with restricted ACLs (such as `\Windropper-<SID>`) are always found.
/// Always uses RAII `ComGuard` (`AD-5`).
#[cfg(target_os = "windows")]
pub fn scan_companion_tasks_local(tool: ToolId) -> Vec<(StartupRef, Option<String>)> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let com = windows_tracker::ComGuard::init_sta();
    if !com.is_usable() {
        return out;
    }

    unsafe {
        let Ok(service): Result<ITaskService, _> =
            CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)
        else {
            return out;
        };
        if service
            .Connect(
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
                &VARIANT::default(),
            )
            .is_err()
        {
            return out;
        }
        let Ok(root) = service.GetFolder(&BSTR::from("\\")) else {
            return out;
        };
        walk_companion_tasks_recursive(tool, &root, 0, &mut seen, &mut out);

        // Direct fallback lookup for Windropper's deterministic per-SID admin-startup task name
        // (`\Windropper-<SID>`) in case directory enumeration skips an ACL-restricted entry.
        if tool == ToolId::WindowSnap {
            if let Ok(sid) = crate::elevated_helper::current_user_sid_string() {
                let candidate = format!("Windropper-{sid}");
                if let Ok(task) = root.GetTask(&BSTR::from(candidate)) {
                    if let Some((task_ref, task_exe)) =
                        inspect_registered_companion_task(tool, &task)
                    {
                        let id_low = task_ref.id.to_ascii_lowercase();
                        if seen.insert(id_low) {
                            out.push((task_ref, task_exe));
                        }
                    }
                }
            }
        }
    }

    out
}

#[cfg(not(target_os = "windows"))]
pub fn scan_companion_tasks_local(_tool: ToolId) -> Vec<(StartupRef, Option<String>)> {
    Vec::new()
}

fn detect_companion_autostart_with_helper(
    tool: ToolId,
    helper: Option<&Arc<HelperRuntime>>,
) -> (Vec<StartupRef>, Vec<String>) {
    let mut refs: Vec<StartupRef> = Vec::new();
    let mut exe_candidates: Vec<String> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    let (entries, _, _) = collect_startup_entries_raw();
    for entry in entries {
        if !matches_companion_startup_entry_with_args(
            tool,
            &entry.id,
            &entry.name,
            &entry.source_location,
            &entry.target_path,
            &entry.args,
        ) {
            continue;
        }
        let id_low = entry.id.to_ascii_lowercase();
        if seen_ids.insert(id_low) {
            refs.push(StartupRef {
                id: entry.id,
                source: entry.source_detail,
                enabled: entry.enabled,
            });
        }
        let target = strip_outer_quotes(&entry.target_path);
        if !target.is_empty() && !exe_candidates.iter().any(|p: &String| p.eq_ignore_ascii_case(&target)) {
            exe_candidates.push(target);
        }
    }

    for (task_ref, task_exe) in scan_companion_tasks_local(tool) {
        let id_low = task_ref.id.to_ascii_lowercase();
        if seen_ids.insert(id_low) {
            refs.push(task_ref);
        }
        if let Some(exe) = task_exe {
            if !exe.is_empty() && !exe_candidates.iter().any(|p| p.eq_ignore_ascii_case(&exe)) {
                exe_candidates.push(exe);
            }
        }
    }

    // High-IL Task Scheduler scan catches elevated admin-startup tasks (e.g. `\Windropper-<SID>`)
    // that Windows hides from Medium-IL COM callers.
    if let Some(h) = helper {
        if let Ok(elevated_tasks) = h.scan_companion_tasks(tool) {
            for entry in elevated_tasks {
                let id_low = entry.id.to_ascii_lowercase();
                if let Some(existing) = refs.iter_mut().find(|r| r.id.eq_ignore_ascii_case(&entry.id)) {
                    existing.enabled = entry.enabled;
                } else if seen_ids.insert(id_low) {
                    refs.push(StartupRef {
                        id: entry.id,
                        source: "task_scheduler".to_string(),
                        enabled: entry.enabled,
                    });
                }
                if let Some(exe) = entry.exe_path {
                    let clean = strip_outer_quotes(&exe);
                    if !clean.is_empty()
                        && !exe_candidates.iter().any(|p| p.eq_ignore_ascii_case(&clean))
                    {
                        exe_candidates.push(clean);
                    }
                }
            }
        }
    }

    (refs, exe_candidates)
}

// ======================= DATA DISCOVERY & PREVIEW =======================

fn read_windropper_ini_data() -> Option<IniImportData> {
    let path = default_windropper_ini_path()?;
    let bytes = std::fs::read(&path).ok()?;
    let running_paths = collect_all_running_exe_paths();
    let running_refs: Vec<&str> = running_paths.iter().map(String::as_str).collect();
    Some(parse_windropper_ini_bytes_with_running(&bytes, &running_refs))
}

struct ScreenshotterDataSnapshot {
    history_dir: PathBuf,
    settings_patch: Option<ScreenshotSettingsPatch>,
    preview: ImportPreview,
}

fn inspect_screenshotter_data(exe_candidates: &[String]) -> Option<ScreenshotterDataSnapshot> {
    let roaming = dirs::config_dir();
    let data_dir = resolve_screenshotter_data_dir(exe_candidates, roaming.as_deref())?;
    let history_dir = data_dir.join("history");
    let history_count = history::history_count_in(&history_dir);

    let settings_path = data_dir.join("settings.json");
    if let Ok(raw) = std::fs::read_to_string(&settings_path) {
        if let Ok((preview, patch)) = parse_screenshotter_import(&raw, history_count) {
            return Some(ScreenshotterDataSnapshot {
                history_dir,
                settings_patch: Some(patch),
                preview,
            });
        }
    }

    if history_count > 0 || settings_path.is_file() {
        return Some(ScreenshotterDataSnapshot {
            history_dir,
            settings_patch: None,
            preview: ImportPreview {
                presets: 0,
                exclusions: 0,
                learned: 0,
                history_items: history_count,
                hotkey: None,
            },
        });
    }

    None
}

/// Strictly read-only standalone companion detector (Blueprint §1.8, D2).
/// Inspects running processes, HKCU/HKLM/Folder/Task Scheduler autostart entries (including High-IL
/// tasks when `helper` is connected), and live data files (`settings.ini` / `settings.json` + history).
pub fn detect_companion_with_helper(
    tool: ToolId,
    helper: Option<&Arc<HelperRuntime>>,
) -> CompanionStatus {
    let (running_pids, running_exe) = scan_running_companion_processes(tool);
    let (autostart, autostart_exes) = detect_companion_autostart_with_helper(tool, helper);

    let mut exe_candidates: Vec<String> = Vec::new();
    if let Some(ref running) = running_exe {
        exe_candidates.push(running.clone());
    }
    for cand in &autostart_exes {
        if !exe_candidates.iter().any(|p| p.eq_ignore_ascii_case(cand)) {
            exe_candidates.push(cand.clone());
        }
    }

    let preferred_exe = running_exe.or_else(|| {
        autostart_exes
            .iter()
            .find(|p| Path::new(p).is_file())
            .cloned()
            .or_else(|| autostart_exes.into_iter().next())
    });

    let (data_found, preview) = match tool {
        ToolId::WindowSnap => match read_windropper_ini_data() {
            Some(data) => (true, data.preview()),
            None => (false, ImportPreview::default()),
        },
        ToolId::Screenshots => match inspect_screenshotter_data(&exe_candidates) {
            Some(snap) => (true, snap.preview),
            None => (false, ImportPreview::default()),
        },
    };

    CompanionStatus {
        tool,
        running_pids,
        exe_path: preferred_exe,
        autostart,
        data_found,
        preview,
    }
}

/// Strictly read-only standalone companion detector (Medium-IL local scan only).
pub fn detect_companion(tool: ToolId) -> CompanionStatus {
    detect_companion_with_helper(tool, None)
}

/// Alias kept for W0 `tools_commands.rs` compatibility.
pub fn detect_companion_status(tool: ToolId) -> CompanionStatus {
    detect_companion(tool)
}

// ======================= PURE IMPORT & HISTORY COPY HELPERS =======================

/// Merges parsed WinDropper INI data into PrismBar `WindowSnapSettings`, returning
/// `(imported_presets, imported_exclusions, imported_learned)`.
pub fn apply_windropper_ini_to_settings(
    settings: &mut WindowSnapSettings,
    data: &IniImportData,
) -> (usize, usize, usize) {
    let mut imported_presets = 0usize;
    for (k, v) in &data.presets {
        settings.presets.insert(k.clone(), v.clone());
        imported_presets += 1;
    }

    let mut imported_exclusions = 0usize;
    for (k, v) in &data.exclusions {
        settings.exclusions.insert(k.clone(), v.clone());
        imported_exclusions += 1;
    }

    let mut imported_learned = 0usize;
    for (k, v) in &data.learned {
        settings.learned.insert(k.clone(), v.clone());
        imported_learned += 1;
    }

    if let Some(gap) = data.gap_px {
        settings.gap_px = gap;
    }
    if let Some(rem) = data.remember_sizes {
        settings.remember_sizes = rem;
    }
    if let Some(mag) = data.center_magnet {
        settings.center_magnet = mag;
    }

    settings.normalize();
    (imported_presets, imported_exclusions, imported_learned)
}

/// Applies parsed standalone Screenshotter settings patch into PrismBar `ScreenshotSettings`.
pub fn apply_screenshotter_import_to_settings(
    settings: &mut ScreenshotSettings,
    patch: ScreenshotSettingsPatch,
) -> Result<bool, String> {
    apply_screenshot_patch(settings, patch)
}

/// Copies PNG files from standalone Screenshotter's `history` folder into PrismBar's `history`
/// folder (NEVER moving or deleting source files!) and copies/generates 360px cached thumbnails.
/// Idempotent: skips files already present in `dst_history`.
pub fn copy_screenshotter_history_in(
    src_history: &Path,
    dst_history: &Path,
) -> Result<usize, String> {
    if !src_history.is_dir() {
        return Ok(0);
    }
    std::fs::create_dir_all(dst_history)
        .map_err(|e| format!("Не удалось создать папку истории PrismBar: {e}"))?;
    let src_thumbs = src_history.join("thumbs");
    let dst_thumbs = dst_history.join("thumbs");
    let _ = std::fs::create_dir_all(&dst_thumbs);

    let rd = std::fs::read_dir(src_history)
        .map_err(|e| format!("Не удалось прочитать папку истории Screenshotter: {e}"))?;

    let mut copied = 0usize;
    for entry in rd.flatten() {
        let src_path = entry.path();
        if !src_path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !history::is_safe_history_name(&name) {
            continue;
        }
        let dst_path = dst_history.join(&name);
        if dst_path.exists() {
            continue;
        }
        if std::fs::copy(&src_path, &dst_path).is_err() {
            continue;
        }
        copied += 1;

        // Copy existing valid thumb or generate a 360px thumb (best-effort).
        let dst_thumb = dst_thumbs.join(&name);
        if !dst_thumb.exists() {
            let src_thumb = src_thumbs.join(&name);
            let copied_thumb = std::fs::read(&src_thumb)
                .ok()
                .filter(|b| imagefmt::parse_png_dimensions(b).is_some())
                .is_some_and(|b| std::fs::write(&dst_thumb, b).is_ok());

            if !copied_thumb {
                if let Ok(full_bytes) = std::fs::read(&dst_path) {
                    if let Ok((w, h, rgba)) = imagefmt::decode_png_rgba(&full_bytes) {
                        if let Ok(thumb) = imagefmt::encode_thumbnail_png(
                            w,
                            h,
                            &rgba,
                            history::HISTORY_THUMB_MAX_EDGE,
                        ) {
                            let _ = std::fs::write(&dst_thumb, thumb);
                        }
                    }
                }
            }
        }
    }

    Ok(copied)
}

// ======================= PROCESS STOP & AUTOSTART TOGGLE (LIVE HANDOFF ONLY) =======================

/// Pure verifier ensuring an opened process's image path (when readable) still matches the
/// companion executable basename (`H4` TOCTOU defense).
pub fn verify_pinned_exe_matches(tool: ToolId, image_path: Option<&str>) -> bool {
    match image_path {
        Some(path) => {
            let clean = strip_outer_quotes(path);
            extract_basename_lower(&clean).as_deref() == Some(target_exe_name_lower(tool))
        }
        None => true,
    }
}

/// Pure filter computing the exact autostart entry IDs to re-enable during `revert_handoff` (`M4`):
/// strictly limited to IDs that PrismBar itself disabled during handoff and skips any entry
/// already enabled. Pre-existing user-disabled entries are NEVER touched.
pub fn select_autostart_ids_to_reenable(
    recorded_disabled: &[String],
    current_autostart: &[StartupRef],
) -> Vec<String> {
    let mut out = Vec::new();
    for id in recorded_disabled {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            continue;
        }
        if out.iter().any(|existing: &String| existing.eq_ignore_ascii_case(trimmed)) {
            continue;
        }
        let already_enabled = current_autostart
            .iter()
            .any(|e| e.id.eq_ignore_ascii_case(trimmed) && e.enabled);
        if !already_enabled {
            out.push(trimmed.to_string());
        }
    }
    out
}

#[cfg(target_os = "windows")]
struct PinnedCompanionProcess {
    pid: u32,
    create_time: u64,
    exe_path: Option<String>,
    can_terminate: bool,
    handle: HandleGuard,
}

#[cfg(target_os = "windows")]
fn query_handle_create_time(handle: HANDLE) -> Option<u64> {
    unsafe {
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_ok() {
            Some(((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64))
        } else {
            None
        }
    }
}

#[cfg(target_os = "windows")]
fn query_handle_image_path(handle: HANDLE) -> Option<String> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .is_ok()
            && len > 0
        {
            let raw = String::from_utf16_lossy(&buf[..len as usize]);
            let cleaned = clean_display_windows_path(&raw);
            if !cleaned.is_empty() {
                return Some(cleaned);
            }
        }
    }
    None
}

/// Scans and pins all currently running companion processes by holding an open Win32 process
/// handle + verified `create_time` + image path (`H4`). While held, the Windows kernel cannot
/// recycle any pinned PID, eliminating PID-reuse termination races.
#[cfg(target_os = "windows")]
fn scan_and_pin_companion_processes(tool: ToolId) -> Vec<PinnedCompanionProcess> {
    let target_name = target_exe_name_lower(tool);
    let own_pid = unsafe { GetCurrentProcessId() };
    let mut seen_pids = HashSet::new();
    let mut pinned = Vec::new();

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return pinned;
        };
        let _snap_guard = HandleGuard(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let pid = entry.th32ProcessID;
                if pid != 0 && pid != own_pid {
                    let nul = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..nul]);
                    if name.eq_ignore_ascii_case(target_name) && seen_pids.insert(pid) {
                        let open_res = OpenProcess(
                            PROCESS_QUERY_LIMITED_INFORMATION
                                | PROCESS_SYNCHRONIZE
                                | PROCESS_TERMINATE,
                            false,
                            pid,
                        )
                        .map(|h| (h, true))
                        .or_else(|_| {
                            OpenProcess(
                                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                                false,
                                pid,
                            )
                            .map(|h| (h, false))
                        });

                        if let Ok((handle, can_terminate)) = open_res {
                            let guard = HandleGuard(handle);
                            let create_time = query_handle_create_time(guard.0).unwrap_or(0);
                            let exe_path = query_handle_image_path(guard.0);
                            if verify_pinned_exe_matches(tool, exe_path.as_deref()) {
                                pinned.push(PinnedCompanionProcess {
                                    pid,
                                    create_time,
                                    exe_path,
                                    can_terminate,
                                    handle: guard,
                                });
                            }
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
    }

    pinned.sort_by_key(|p| p.pid);
    pinned
}

#[cfg(target_os = "windows")]
fn is_pinned_alive(proc: &PinnedCompanionProcess) -> bool {
    unsafe {
        let mut code = 0u32;
        GetExitCodeProcess(proc.handle.0, &mut code).is_ok() && code == STILL_ACTIVE_EXIT_CODE
    }
}

#[cfg(target_os = "windows")]
fn wait_for_pinned_exit(procs: &mut Vec<PinnedCompanionProcess>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        procs.retain(is_pinned_alive);
        if procs.is_empty() || Instant::now() >= deadline {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(target_os = "windows")]
fn post_wm_close_to_pinned(proc: &PinnedCompanionProcess) {
    // Re-verify process is still alive with the exact pinned create_time before posting WM_CLOSE.
    if !is_pinned_alive(proc) {
        return;
    }
    if proc.create_time != 0 && query_handle_create_time(proc.handle.0) != Some(proc.create_time) {
        return;
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let target = lparam.0 as u32;
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == target {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        BOOL(1)
    }

    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(proc.pid as isize));
    }
}

#[cfg(target_os = "windows")]
fn terminate_pinned_local(proc: &PinnedCompanionProcess) -> Result<(), String> {
    if !proc.can_terminate {
        return Err(format!("Нет прав PROCESS_TERMINATE для PID {}", proc.pid));
    }
    unsafe {
        TerminateProcess(proc.handle.0, 0)
            .map_err(|e| format!("TerminateProcess({}): {e}", proc.pid))
    }
}

#[cfg(target_os = "windows")]
fn stop_companion_processes(
    tool: ToolId,
    fallback_exe_path: Option<&str>,
    helper: &Arc<HelperRuntime>,
    warnings: &mut Vec<String>,
) -> Vec<u32> {
    let mut remaining = scan_and_pin_companion_processes(tool);
    if remaining.is_empty() {
        return Vec::new();
    }

    let initial_pids: Vec<u32> = remaining.iter().map(|p| p.pid).collect();
    let exe_path: Option<String> = remaining
        .iter()
        .find_map(|p| p.exe_path.clone())
        .or_else(|| fallback_exe_path.map(str::to_string));

    match tool {
        ToolId::WindowSnap => {
            // 1. Graceful CLI exit: `"<exe>" --exit`
            if let Some(ref exe) = exe_path.filter(|p| Path::new(p).is_file()) {
                let _ = std::process::Command::new(exe)
                    .arg("--exit")
                    .creation_flags(CREATE_NO_WINDOW.0)
                    .spawn();
                wait_for_pinned_exit(&mut remaining, Duration::from_millis(1200));
            }
            // 2. Graceful WM_CLOSE fallback (pinned handles guarantee zero PID reuse)
            if !remaining.is_empty() {
                for proc in &remaining {
                    post_wm_close_to_pinned(proc);
                }
                wait_for_pinned_exit(&mut remaining, Duration::from_millis(800));
            }
            // 3. Pinned-handle TerminateProcess fallback after ~2s (Helper verified by create_time if elevated)
            if !remaining.is_empty() {
                for proc in &remaining {
                    if terminate_pinned_local(proc).is_err() {
                        let _ = helper.call(HelperRpcRequest::KillPid {
                            pid: proc.pid,
                            expected_create_time: proc.create_time,
                        });
                    }
                }
                wait_for_pinned_exit(&mut remaining, Duration::from_millis(600));
            }
        }
        ToolId::Screenshots => {
            // Screenshotter typically runs elevated -> prefer Helper KillPid with exact create_time (`H4`)!
            let helper_connected = helper.status().connected;
            if helper_connected {
                for proc in &remaining {
                    let _ = helper.call(HelperRpcRequest::KillPid {
                        pid: proc.pid,
                        expected_create_time: proc.create_time,
                    });
                }
                wait_for_pinned_exit(&mut remaining, Duration::from_millis(1200));
            }
            // Fallback for non-elevated instances
            if !remaining.is_empty() {
                for proc in &remaining {
                    post_wm_close_to_pinned(proc);
                }
                wait_for_pinned_exit(&mut remaining, Duration::from_millis(500));
            }
            if !remaining.is_empty() {
                for proc in &remaining {
                    let _ = terminate_pinned_local(proc);
                }
                wait_for_pinned_exit(&mut remaining, Duration::from_millis(500));
            }
        }
    }

    let alive_set: HashSet<u32> = remaining.iter().map(|p| p.pid).collect();
    let stopped: Vec<u32> = initial_pids
        .iter()
        .copied()
        .filter(|pid| !alive_set.contains(pid))
        .collect();

    if !remaining.is_empty() {
        let name = companion_display_name(tool);
        let pid_list = remaining
            .iter()
            .map(|p| p.pid.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        warnings.push(format!(
            "Не удалось остановить процесс {name} (PID: {pid_list}) — подключите помощник с правами администратора или закройте вручную"
        ));
    }

    stopped
}

#[cfg(not(target_os = "windows"))]
fn stop_companion_processes(
    _tool: ToolId,
    _fallback_exe_path: Option<&str>,
    _helper: &Arc<HelperRuntime>,
    _warnings: &mut Vec<String>,
) -> Vec<u32> {
    Vec::new()
}

fn toggle_companion_autostart_entry(
    entry_id: &str,
    enabled: bool,
    helper: &Arc<HelperRuntime>,
) -> Result<(), String> {
    let parsed = parse_startup_entry_id(entry_id)?;
    match parsed {
        StartupEntryId::RegHkcu(_) | StartupEntryId::FolderUser(_) => {
            execute_startup_toggle_local(&parsed, enabled)
                .map_err(|e| format!("{entry_id}: {}", e.into_action_result(None).message))
        }
        StartupEntryId::Task(_)
        | StartupEntryId::RegHklm(_)
        | StartupEntryId::RegHklm32(_)
        | StartupEntryId::FolderSystem(_) => {
            if helper.status().connected {
                if helper
                    .toggle_system_startup(entry_id.to_string(), enabled)
                    .is_ok()
                {
                    return Ok(());
                }
            }
            execute_startup_toggle_local(&parsed, enabled)
                .map_err(|e| format!("{entry_id}: {}", e.into_action_result(None).message))
        }
    }
}

// ======================= LIVE HANDOFF & REVERT =======================

/// Executes the full standalone -> PrismBar handoff (Blueprint §1.8, D2):
/// 1. Detect standalone processes, autostart entries, and live data files.
/// 2. Optionally copy Screenshotter history PNGs (never deleting/moving source files).
/// 3. Optionally stop running standalone process(es).
/// 4. Optionally disable standalone autostart entries reversibly.
/// 5. Atomically persist imported settings + `enabled = true` + `migrated_from_standalone` +
///    `standalone_exe_path` in ONE `AD-4` config mutation and start the PrismBar service.
pub fn execute_handoff(
    tool: ToolId,
    opts: HandoffOptions,
    app: &AppHandle,
    helper: &Arc<HelperRuntime>,
) -> Result<HandoffReport, String> {
    let status = detect_companion_with_helper(tool, Some(helper));
    let mut report = HandoffReport::empty(tool);

    let mut exe_candidates: Vec<String> = Vec::new();
    if let Some(ref exe) = status.exe_path {
        exe_candidates.push(exe.clone());
    }
    let (_, autostart_exes) = detect_companion_autostart_with_helper(tool, Some(helper));
    for cand in autostart_exes {
        if !exe_candidates.iter().any(|p| p.eq_ignore_ascii_case(&cand)) {
            exe_candidates.push(cand);
        }
    }

    // 1. Read standalone data read-only BEFORE config mutation
    let windropper_ini = if tool == ToolId::WindowSnap && opts.import_data {
        read_windropper_ini_data()
    } else {
        None
    };

    let shot_data = if tool == ToolId::Screenshots && (opts.import_data || opts.import_history) {
        inspect_screenshotter_data(&exe_candidates)
    } else {
        None
    };

    // 2. Stop running standalone process(es) FIRST via freshly pinned handles (`H4`)
    //    so PIDs cannot go stale across unbounded history copy and files aren't mutated mid-copy.
    if opts.stop_running {
        report.stopped_pids = stop_companion_processes(
            tool,
            status.exe_path.as_deref(),
            helper,
            &mut report.warnings,
        );
    }

    // 3. Copy Screenshotter history PNGs (strictly copy — never move/delete!)
    if tool == ToolId::Screenshots && opts.import_history {
        if let Some(ref snap) = shot_data {
            match copy_screenshotter_history_in(&snap.history_dir, &history::history_dir()) {
                Ok(copied) => report.imported_history = copied,
                Err(err) => report
                    .warnings
                    .push(format!("Не удалось скопировать историю скриншотов: {err}")),
            }
        }
    }

    // 4. Reversibly disable standalone autostart entries
    if opts.disable_autostart {
        for entry in &status.autostart {
            if !entry.enabled {
                continue;
            }
            match toggle_companion_autostart_entry(&entry.id, false, helper) {
                Ok(()) => report.disabled_autostart.push(entry.id.clone()),
                Err(err) => report.warnings.push(format!(
                    "Не удалось отключить автозапуск {}: {err}",
                    entry.id
                )),
            }
        }
        // Fallback for Windropper's deterministic elevated admin-startup task (`\Windropper-<SID>`)
        // in case an older ElevatedHelper without `ScanCompanionTasks` is connected.
        if tool == ToolId::WindowSnap && helper.status().connected {
            if let Ok(sid) = crate::elevated_helper::current_user_sid_string() {
                let sid_task_id = format!(r"task:\Windropper-{sid}");
                let already_handled = status
                    .autostart
                    .iter()
                    .any(|e| e.id.eq_ignore_ascii_case(&sid_task_id))
                    || report
                        .disabled_autostart
                        .iter()
                        .any(|id| id.eq_ignore_ascii_case(&sid_task_id));
                if !already_handled && toggle_companion_autostart_entry(&sid_task_id, false, helper).is_ok() {
                    report.disabled_autostart.push(sid_task_id);
                }
            }
        }
    }

    // 5. ONE atomic AD-4 config mutation applying imported data + enabling tool + exact handoff metadata
    let now_ts = now_unix_secs();
    let detected_exe = status.exe_path.clone();
    let disabled_autostart_snapshot = report.disabled_autostart.clone();
    let shot_patch = if opts.import_data {
        shot_data.and_then(|s| s.settings_patch)
    } else {
        None
    };

    let mut imported_presets = 0usize;
    let mut imported_exclusions = 0usize;
    let mut imported_learned = 0usize;
    let mut patch_warning: Option<String> = None;

    let st = app.state::<AppState>();
    let mutation_res = crate::mutate_config_and_emit_crate(app, &st, |cfg| {
        match tool {
            ToolId::WindowSnap => {
                if let Some(ref ini) = windropper_ini {
                    let (p, e, l) = apply_windropper_ini_to_settings(&mut cfg.window_snap, ini);
                    imported_presets = p;
                    imported_exclusions = e;
                    imported_learned = l;
                }
                cfg.window_snap.enabled = true;
                cfg.window_snap.migrated_from_standalone = Some(now_ts);
                if detected_exe.is_some() {
                    cfg.window_snap.standalone_exe_path = detected_exe.clone();
                }
                cfg.window_snap.handoff_disabled_autostart = disabled_autostart_snapshot.clone();
                cfg.window_snap.normalize();
            }
            ToolId::Screenshots => {
                if let Some(patch) = shot_patch.clone() {
                    if let Err(err) =
                        apply_screenshotter_import_to_settings(&mut cfg.screenshots, patch)
                    {
                        patch_warning = Some(err);
                    }
                }
                cfg.screenshots.enabled = true;
                cfg.screenshots.migrated_from_standalone = Some(now_ts);
                if detected_exe.is_some() {
                    cfg.screenshots.standalone_exe_path = detected_exe.clone();
                }
                cfg.screenshots.handoff_disabled_autostart = disabled_autostart_snapshot.clone();
                cfg.screenshots.normalize();
            }
        }
        true
    });

    let (updated, _) = match mutation_res {
        Ok(res) => res,
        Err(err) => {
            // Rollback side effects cleanly on config persistence failure (`M4`):
            // re-enable every autostart entry we disabled and relaunch standalone if we stopped it.
            for entry_id in &report.disabled_autostart {
                let _ = toggle_companion_autostart_entry(entry_id, true, helper);
            }
            if !report.stopped_pids.is_empty() {
                if let Some(ref exe) = detected_exe.as_deref().filter(|p| Path::new(p).is_file()) {
                    let _ = windows_tracker::launch_target_with_args(exe, None, false);
                }
            }
            return Err(err);
        }
    };

    report.imported_presets = imported_presets;
    report.imported_exclusions = imported_exclusions;
    report.imported_learned = imported_learned;
    if let Some(warn) = patch_warning {
        report
            .warnings
            .push(format!("Часть настроек не перенесена: {warn}"));
    }

    // 6. Start / reconfigure PrismBar tool with live conflict check
    match tool {
        ToolId::WindowSnap => {
            let still_running = has_running_companion(ToolId::WindowSnap);
            WindowSnapService::reconfigure_with_conflict(&updated.window_snap, still_running);
        }
        ToolId::Screenshots => {
            ScreenshotsService::reconfigure(&updated.screenshots);
        }
    }

    report.ok = true;
    Ok(report)
}

/// Reverts a previous standalone handoff:
/// 1. Disables PrismBar tool and clears `migrated_from_standalone` atomically (`AD-4`).
/// 2. Stops the PrismBar service (and destroys lazy `screenshot_editor` for Screenshots).
/// 3. Re-enables all disabled standalone autostart entries reversibly.
/// 4. Launches `standalone_exe_path` detached if present and not already running.
pub fn revert_handoff(
    tool: ToolId,
    app: &AppHandle,
    helper: &Arc<HelperRuntime>,
) -> Result<HandoffReport, String> {
    let mut report = HandoffReport::empty(tool);
    let st = app.state::<AppState>();

    let mut saved_exe_path: Option<String> = None;
    let mut saved_disabled_autostart: Vec<String> = Vec::new();
    let _ = crate::mutate_config_and_emit_crate(app, &st, |cfg| {
        match tool {
            ToolId::WindowSnap => {
                saved_exe_path = cfg.window_snap.standalone_exe_path.clone();
                saved_disabled_autostart =
                    std::mem::take(&mut cfg.window_snap.handoff_disabled_autostart);
                cfg.window_snap.enabled = false;
                cfg.window_snap.migrated_from_standalone = None;
                cfg.window_snap.normalize();
            }
            ToolId::Screenshots => {
                saved_exe_path = cfg.screenshots.standalone_exe_path.clone();
                saved_disabled_autostart =
                    std::mem::take(&mut cfg.screenshots.handoff_disabled_autostart);
                cfg.screenshots.enabled = false;
                cfg.screenshots.migrated_from_standalone = None;
                cfg.screenshots.normalize();
            }
        }
        true
    })?;

    // Stop PrismBar module immediately
    match tool {
        ToolId::WindowSnap => {
            WindowSnapService::stop();
        }
        ToolId::Screenshots => {
            ScreenshotsService::stop();
            screenshotter::store::ShotStore::global().clear();
            crate::tools_commands::destroy_screenshot_editor_window(app);
        }
    }

    // Re-enable ONLY the exact autostart entries that PrismBar disabled during handoff (`M4`)
    // so pre-existing user-disabled entries are never unexpectedly re-enabled.
    let status = detect_companion_with_helper(tool, Some(helper));
    let to_reenable = select_autostart_ids_to_reenable(&saved_disabled_autostart, &status.autostart);
    for entry_id in to_reenable {
        match toggle_companion_autostart_entry(&entry_id, true, helper) {
            Ok(()) => report.disabled_autostart.push(entry_id),
            Err(err) => report.warnings.push(format!(
                "Не удалось вернуть автозапуск {entry_id}: {err}"
            )),
        }
    }

    // Launch standalone executable detached if present and not already running
    let launch_exe = saved_exe_path
        .filter(|p| Path::new(p).is_file())
        .or_else(|| status.exe_path.filter(|p| Path::new(p).is_file()));

    if status.running_pids.is_empty() {
        if let Some(exe) = launch_exe {
            if let Err(err) = windows_tracker::launch_target_with_args(&exe, None, false) {
                report.warnings.push(format!(
                    "Не удалось запустить {}: {err}",
                    companion_display_name(tool)
                ));
            }
        } else {
            report.warnings.push(format!(
                "Исполняемый файл {} не найден для автоматического запуска",
                companion_display_name(tool)
            ));
        }
    }

    report.ok = true;
    Ok(report)
}

/// Post-handoff healing executed when `ElevatedHelper` connects: if a tool is already enabled
/// and migrated from standalone (`migrated_from_standalone.is_some()`), scans via High-IL helper
/// for any still-enabled standalone autostart tasks (such as Windropper's elevated
/// `\Windropper-<SID>` Task Scheduler entry missed by earlier Medium-IL scans), disables them
/// reversibly, and appends their IDs to `handoff_disabled_autostart` via an atomic `AD-4` edit.
pub fn heal_migrated_companion_autostart(app: &AppHandle, helper: &Arc<HelperRuntime>) {
    let st = app.state::<AppState>();
    let (snap_migrated, shot_migrated) = {
        let cfg = crate::config::lock_unpoisoned(&st.config);
        (
            cfg.window_snap.enabled && cfg.window_snap.migrated_from_standalone.is_some(),
            cfg.screenshots.enabled && cfg.screenshots.migrated_from_standalone.is_some(),
        )
    };

    for (tool, should_heal) in [
        (ToolId::WindowSnap, snap_migrated),
        (ToolId::Screenshots, shot_migrated),
    ] {
        if !should_heal {
            continue;
        }
        let (entries, _) = detect_companion_autostart_with_helper(tool, Some(helper));
        let mut newly_disabled: Vec<String> = Vec::new();
        for entry in entries {
            if !entry.enabled {
                continue;
            }
            if toggle_companion_autostart_entry(&entry.id, false, helper).is_ok() {
                newly_disabled.push(entry.id);
            }
        }
        // Fallback for Windropper's deterministic elevated admin-startup task (`\Windropper-<SID>`)
        // if an older ElevatedHelper without `ScanCompanionTasks` is currently connected.
        if tool == ToolId::WindowSnap && helper.status().connected {
            if let Ok(sid) = crate::elevated_helper::current_user_sid_string() {
                let sid_task_id = format!(r"task:\Windropper-{sid}");
                let already_recorded = {
                    let cfg = crate::config::lock_unpoisoned(&st.config);
                    cfg.window_snap
                        .handoff_disabled_autostart
                        .iter()
                        .any(|id| id.eq_ignore_ascii_case(&sid_task_id))
                } || newly_disabled
                    .iter()
                    .any(|id| id.eq_ignore_ascii_case(&sid_task_id));
                if !already_recorded
                    && toggle_companion_autostart_entry(&sid_task_id, false, helper).is_ok()
                {
                    newly_disabled.push(sid_task_id);
                }
            }
        }
        if newly_disabled.is_empty() {
            continue;
        }
        let _ = crate::mutate_config_and_emit_crate(app, &st, move |cfg| {
            let list = match tool {
                ToolId::WindowSnap => &mut cfg.window_snap.handoff_disabled_autostart,
                ToolId::Screenshots => &mut cfg.screenshots.handoff_disabled_autostart,
            };
            let mut changed = false;
            for id in &newly_disabled {
                if !list.iter().any(|existing| existing.eq_ignore_ascii_case(id)) {
                    list.push(id.clone());
                    changed = true;
                }
            }
            if changed {
                match tool {
                    ToolId::WindowSnap => {
                        cfg.window_snap.normalize();
                    }
                    ToolId::Screenshots => {
                        cfg.screenshots.normalize();
                    }
                }
            }
            changed
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools_config::{HotkeyBinding, LearnedSize, SnapPreset};
    use std::collections::BTreeMap;

    fn make_temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "prismbar-companion-mig-{tag}-{}-{}",
            std::process::id(),
            now_unix_secs()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn startup_entry_matcher_distinguishes_windropper_and_screenshotter() {
        assert!(matches_companion_startup_entry(
            ToolId::WindowSnap,
            "reg:hkcu:Windropper",
            "Windropper",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            r"C:\Users\demo\AppData\Local\Programs\Windropper\Windropper.exe",
        ));
        assert!(matches_companion_startup_entry(
            ToolId::WindowSnap,
            r"task:\Windropper-S-1-5-21-1001",
            "Windropper-S-1-5-21-1001",
            r"\Windropper-S-1-5-21-1001",
            r"C:\Users\demo\AppData\Local\Programs\Windropper\Windropper.exe",
        ));
        assert!(!matches_companion_startup_entry(
            ToolId::WindowSnap,
            r"task:\Screenshotter",
            "Screenshotter",
            r"\Screenshotter",
            r"C:\Tools\Screenshotter\Screenshotter.exe",
        ));

        assert!(matches_companion_startup_entry(
            ToolId::Screenshots,
            r"task:\Screenshotter",
            "Screenshotter",
            r"\Screenshotter",
            r"C:\Tools\Screenshotter\Screenshotter.exe",
        ));
        assert!(!matches_companion_startup_entry(
            ToolId::Screenshots,
            "reg:hkcu:Steam",
            "Steam",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            r"D:\Steam\steam.exe",
        ));
        assert!(matches_companion_startup_entry_with_args(
            ToolId::WindowSnap,
            r"task:\Tools\CustomLauncher",
            "CustomLauncher",
            r"\Tools\CustomLauncher",
            r"C:\Windows\System32\cmd.exe",
            r#"/c "C:\Users\demo\AppData\Local\Programs\Windropper\Windropper.exe" --silent"#,
        ));
        assert!(matches_companion_startup_entry(
            ToolId::WindowSnap,
            r"task:\Apps\Windropper\Autostart",
            "Autostart",
            r"\Apps\Windropper\Autostart",
            "",
        ));
        assert!(is_skipped_windows_task_folder(r"\Microsoft\Windows"));
        assert!(is_skipped_windows_task_folder(r"\Microsoft\Windows\Defrag"));
        assert!(!is_skipped_windows_task_folder(r"\"));
        assert!(!is_skipped_windows_task_folder(r"\PrismBar"));
    }

    #[test]
    fn screenshotter_data_dir_prefers_portable_over_roaming() {
        let root = make_temp_dir("shot-dirs");
        let exe_dir = root.join("portable_app");
        let portable_data = exe_dir.join("data");
        let roaming = root.join("roaming");
        let roaming_data = roaming.join(SCREENSHOTTER_APPDATA_DIR);

        std::fs::create_dir_all(&portable_data).unwrap();
        std::fs::create_dir_all(&roaming_data).unwrap();
        std::fs::write(portable_data.join("settings.json"), r#"{"hotkey":"Home"}"#).unwrap();
        std::fs::write(roaming_data.join("settings.json"), r#"{"hotkey":"F6"}"#).unwrap();

        let exe = exe_dir.join("Screenshotter.exe").to_string_lossy().into_owned();
        let resolved = resolve_screenshotter_data_dir(&[exe], Some(&roaming)).expect("portable");
        assert_eq!(resolved, portable_data);

        // Without portable data, falls back to roaming AppData
        let missing_exe = root
            .join("other_dir")
            .join("Screenshotter.exe")
            .to_string_lossy()
            .into_owned();
        let fallback =
            resolve_screenshotter_data_dir(&[missing_exe], Some(&roaming)).expect("roaming");
        assert_eq!(fallback, roaming_data);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn windropper_ini_and_screenshotter_import_merge_cleanly() {
        let mut snap = WindowSnapSettings::default();
        let mut presets = BTreeMap::new();
        presets.insert(
            "exe:claude.exe".to_string(),
            SnapPreset {
                display_name: "Claude".to_string(),
                x_bp: 1500,
                y_bp: 500,
                w_bp: 7000,
                h_bp: 9000,
                saved_at: 100,
            },
        );
        let mut exclusions = BTreeMap::new();
        exclusions.insert("exe:game.exe".to_string(), "Game".to_string());
        let mut learned = BTreeMap::new();
        learned.insert(
            "exe:code.exe".to_string(),
            LearnedSize {
                display_name: "VS Code".to_string(),
                w_bp: 6500,
                h_bp: 9200,
                tall: true,
            },
        );
        let ini = IniImportData {
            presets,
            learned,
            exclusions,
            gap_px: Some(12),
            remember_sizes: Some(true),
            center_magnet: Some(false),
        };

        let (p, e, l) = apply_windropper_ini_to_settings(&mut snap, &ini);
        assert_eq!((p, e, l), (1, 1, 1));
        assert_eq!(snap.gap_px, 12);
        assert!(!snap.center_magnet);
        assert!(snap.presets.contains_key("exe:claude.exe"));
        assert!(snap.exclusions.contains_key("exe:game.exe"));
        assert!(snap.learned.contains_key("exe:code.exe"));

        let (_, patch) = parse_screenshotter_import(
            r#"{"hotkey":"F6","afterSelect":"edit","uploadTtl":"72h","historyLimit":250}"#,
            9,
        )
        .expect("parse shot json");
        let mut shot = ScreenshotSettings::default();
        assert!(apply_screenshotter_import_to_settings(&mut shot, patch).expect("apply patch"));
        assert_eq!(
            shot.hotkey,
            HotkeyBinding {
                vk: 0x75,
                ctrl: false,
                alt: false,
                shift: false,
                win: false
            }
        );
        assert_eq!(shot.after_select, "edit");
        assert_eq!(shot.upload_ttl, "72h");
        assert_eq!(shot.history_limit, 250);
    }

    #[test]
    fn copy_screenshotter_history_copies_without_deleting_sources_and_is_idempotent() {
        let root = make_temp_dir("hist-copy");
        let src = root.join("src_history");
        let dst = root.join("dst_history");
        std::fs::create_dir_all(&src).unwrap();

        let rgba = vec![200u8; 8 * 8 * 4];
        let png = imagefmt::encode_png_fast(8, 8, &rgba).expect("encode png");
        let src_file = src.join("2026-12-10 12-00-00.png");
        std::fs::write(&src_file, &png).unwrap();
        // Hidden dotfile must be ignored
        std::fs::write(src.join(".ignored.png"), &png).unwrap();

        let first = copy_screenshotter_history_in(&src, &dst).expect("first copy");
        assert_eq!(first, 1);
        assert!(src_file.is_file(), "source PNG must NEVER be moved or deleted");
        assert!(dst.join("2026-12-10 12-00-00.png").is_file());
        assert!(dst.join("thumbs").join("2026-12-10 12-00-00.png").is_file());

        // Second pass skips existing files cleanly
        let second = copy_screenshotter_history_in(&src, &dst).expect("second copy");
        assert_eq!(second, 0);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn read_only_detect_companion_smoke() {
        // Strictly read-only smoke test: never stops processes or modifies autostart/files.
        let snap = detect_companion(ToolId::WindowSnap);
        assert_eq!(snap.tool, ToolId::WindowSnap);
        eprintln!(
            "[W3 read-only smoke] WinDropper: pids={:?} exe={:?} autostart={:?} data_found={} preview={:?}",
            snap.running_pids, snap.exe_path, snap.autostart, snap.data_found, snap.preview
        );
        let shot = detect_companion(ToolId::Screenshots);
        assert_eq!(shot.tool, ToolId::Screenshots);
        eprintln!(
            "[W3 read-only smoke] Screenshotter: pids={:?} exe={:?} autostart={:?} data_found={} preview={:?}",
            shot.running_pids, shot.exe_path, shot.autostart, shot.data_found, shot.preview
        );
    }

    #[test]
    fn revert_selects_only_handoff_disabled_entries_and_preserves_user_disabled() {
        let current = vec![
            StartupRef {
                id: "reg:hkcu:Windropper".to_string(),
                source: "HKCU Run".to_string(),
                enabled: false,
            },
            StartupRef {
                id: r"task:\Windropper-UserDisabled".to_string(),
                source: "Task Scheduler".to_string(),
                enabled: false,
            },
            StartupRef {
                id: r"task:\Windropper-AlreadyReenabled".to_string(),
                source: "Task Scheduler".to_string(),
                enabled: true,
            },
        ];
        let recorded = vec![
            "reg:hkcu:Windropper".to_string(),
            r"task:\Windropper-AlreadyReenabled".to_string(),
        ];
        let chosen = select_autostart_ids_to_reenable(&recorded, &current);
        assert_eq!(chosen, vec!["reg:hkcu:Windropper".to_string()]);
    }

    #[test]
    fn pinned_exe_verifier_rejects_mismatched_reused_process_image() {
        assert!(verify_pinned_exe_matches(
            ToolId::WindowSnap,
            Some(r"C:\Users\demo\windropper\dist\Windropper.exe")
        ));
        assert!(!verify_pinned_exe_matches(
            ToolId::WindowSnap,
            Some(r"C:\Windows\System32\notepad.exe")
        ));
        assert!(verify_pinned_exe_matches(
            ToolId::Screenshots,
            Some(r"C:\Tools\Screenshotter\Screenshotter.exe")
        ));
        assert!(!verify_pinned_exe_matches(
            ToolId::Screenshots,
            Some(r"C:\Tools\Windropper\Windropper.exe")
        ));
    }
}
