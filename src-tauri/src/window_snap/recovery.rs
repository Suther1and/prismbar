//! Crash-safe squared-corner journal (`%LOCALAPPDATA%\PrismBar\window-snap-corners.json`)
//! with zero Tauri dependencies so `win_shell::run_watchdog` can invoke `restore_from_journal()`
//! directly on abnormal PrismBar exit and on every PrismBar startup (Blueprint §1.7, §2.1).
//!
//! Owned by Wave-2 worker `snap-engine` (B1).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[cfg(target_os = "windows")]
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use std::mem::size_of;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWCP_DONOTROUND, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWM_WINDOW_CORNER_PREFERENCE,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetWindowThreadProcessId, IsWindow, GA_ROOT,
};

/// `DWMWCP_DONOTROUND` numeric value (`DWM_WINDOW_CORNER_PREFERENCE`).
pub const DWMWCP_DONOTROUND_VALUE: u32 = 1;
/// Maximum valid `DWM_WINDOW_CORNER_PREFERENCE` enum value (`DWMWCP_ROUNDSMALL = 3`).
pub const DWMWCP_MAX_VALID_VALUE: u32 = 3;

/// Single persisted entry describing a window whose corners were squared by Window Snap.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CornerJournalEntry {
    pub hwnd: isize,
    pub pid: u32,
    pub create_time: u64,
    pub original_pref: u32,
}

impl CornerJournalEntry {
    #[inline]
    pub const fn is_valid(&self) -> bool {
        self.hwnd != 0 && self.pid != 0 && self.original_pref <= DWMWCP_MAX_VALID_VALUE
    }
}

/// Live window identity and corner state observed during conditional restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveCornerProbe {
    pub exists: bool,
    pub is_root: bool,
    pub pid: u32,
    pub create_time: Option<u64>,
    pub current_pref: Option<u32>,
}

/// Injectable OS abstraction for conditional corner restoration (mocked in unit tests).
pub trait CornerRestoreBackend {
    fn probe(&self, hwnd: isize) -> LiveCornerProbe;
    fn set_corner_pref(&mut self, hwnd: isize, pref: u32) -> bool;
}

static JOURNAL_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn journal_lock() -> &'static Mutex<()> {
    JOURNAL_LOCK.get_or_init(|| Mutex::new(()))
}

/// Canonical corner-recovery journal path: `%LOCALAPPDATA%\PrismBar\window-snap-corners.json`.
pub fn journal_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("PrismBar")
        .join("window-snap-corners.json")
}

/// Pure decision determining whether `entry` should be restored given `probe`.
///
/// Restores ONLY when:
/// 1. `entry` is valid (`hwnd != 0`, `pid != 0`, `original_pref <= 3`).
/// 2. Live window exists and is a top-level root (`GA_ROOT == hwnd`).
/// 3. Live window PID equals `entry.pid`.
/// 4. If `entry.create_time != 0`, live process creation time equals `Some(entry.create_time)`.
/// 5. Current `DWMWA_WINDOW_CORNER_PREFERENCE` is still `DWMWCP_DONOTROUND` (`1`).
/// 6. `entry.original_pref != DWMWCP_DONOTROUND` (restoring square -> square is a no-op).
#[inline]
pub fn should_restore_corner(entry: &CornerJournalEntry, probe: &LiveCornerProbe) -> bool {
    if !entry.is_valid() {
        return false;
    }
    if !probe.exists || !probe.is_root || probe.pid != entry.pid {
        return false;
    }
    if entry.create_time != 0 && probe.create_time != Some(entry.create_time) {
        return false;
    }
    if probe.current_pref != Some(DWMWCP_DONOTROUND_VALUE) {
        return false;
    }
    entry.original_pref != DWMWCP_DONOTROUND_VALUE
}

/// Loads all valid entries from `path`. Missing or unreadable files return an empty list.
pub fn load_journal_at(path: &Path) -> Vec<CornerJournalEntry> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(mut entries) = serde_json::from_slice::<Vec<CornerJournalEntry>>(&bytes) else {
        return Vec::new();
    };
    entries.retain(CornerJournalEntry::is_valid);
    entries
}

/// Atomically writes `entries` to `path` via a sibling `.tmp` file + rename.
/// Removes `path` cleanly when `entries` is empty so normal idle runs leave zero stale files.
pub fn write_journal_atomic_at(path: &Path, entries: &[CornerJournalEntry]) -> Result<(), String> {
    if entries.is_empty() {
        match std::fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => {
                return Err(format!(
                    "Failed to remove empty corner journal {}: {e}",
                    path.display()
                ));
            }
        }
    }

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create corner journal directory {}: {e}",
                    parent.display()
                )
            })?;
        }
    }

    let payload = serde_json::to_vec_pretty(entries)
        .map_err(|e| format!("Failed to serialize corner journal: {e}"))?;

    let tmp_name = format!(
        "{}.tmp",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("window-snap-corners.json")
    );
    let tmp_path = path.with_file_name(tmp_name);

    std::fs::write(&tmp_path, &payload).map_err(|e| {
        format!(
            "Failed to write temporary corner journal {}: {e}",
            tmp_path.display()
        )
    })?;

    if let Err(first_err) = std::fs::rename(&tmp_path, path) {
        // Fallback if target is locked or non-replaceable on an unusual filesystem.
        let _ = std::fs::remove_file(path);
        if let Err(second_err) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!(
                "Failed to replace corner journal {} (first: {first_err}; retry: {second_err})",
                path.display()
            ));
        }
    }

    Ok(())
}

/// Records `entry` in the corner journal at `path`.
///
/// Deduplication invariant:
/// - Same `(hwnd, pid, create_time)`: keeps the ORIGINAL `original_pref` so repeated snaps
///   never overwrite the true pre-snap corner preference with `DWMWCP_DONOTROUND`.
/// - Same `hwnd` with a DIFFERENT `(pid, create_time)` (reused HWND): replaces the stale entry.
pub fn record_squared_corner_at(path: &Path, entry: CornerJournalEntry) -> Result<bool, String> {
    if !entry.is_valid() {
        return Ok(false);
    }
    let _guard = journal_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = load_journal_at(path);
    if let Some(existing) = entries.iter_mut().find(|e| e.hwnd == entry.hwnd) {
        if existing.pid == entry.pid && existing.create_time == entry.create_time {
            return Ok(false);
        }
        *existing = entry;
    } else {
        entries.push(entry);
    }
    write_journal_atomic_at(path, &entries)?;
    Ok(true)
}

/// Removes any entry for `hwnd` from the corner journal at `path`.
pub fn remove_squared_corner_at(path: &Path, hwnd: isize) -> Result<bool, String> {
    if hwnd == 0 {
        return Ok(false);
    }
    let _guard = journal_lock().lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = load_journal_at(path);
    let before = entries.len();
    entries.retain(|e| e.hwnd != hwnd);
    if entries.len() == before {
        return Ok(false);
    }
    write_journal_atomic_at(path, &entries)?;
    Ok(true)
}

/// Restores all journal entries from `path` using `backend`, preserving any entries whose
/// restore attempt failed so a subsequent startup or retry can still recover them (`L8`).
/// Returns the number of windows whose corner preference was actually restored.
pub fn restore_from_journal_at<B: CornerRestoreBackend>(path: &Path, backend: &mut B) -> usize {
    let entries = {
        let _guard = journal_lock().lock().unwrap_or_else(|e| e.into_inner());
        let loaded = load_journal_at(path);
        if loaded.is_empty() {
            // Remove any corrupt or empty leftover file so subsequent startups stay fast.
            let _ = std::fs::remove_file(path);
            return 0;
        }
        loaded
    };

    let mut restored = 0usize;
    let mut failed: Vec<CornerJournalEntry> = Vec::new();
    for entry in &entries {
        let probe = backend.probe(entry.hwnd);
        if should_restore_corner(entry, &probe) {
            if backend.set_corner_pref(entry.hwnd, entry.original_pref) {
                restored += 1;
            } else {
                failed.push(entry.clone());
            }
        }
    }

    {
        let _guard = journal_lock().lock().unwrap_or_else(|e| e.into_inner());
        // Preserve any concurrently newly-recorded entries that weren't in our snapshot,
        // plus any entries whose restore failed above.
        let current = load_journal_at(path);
        let mut remaining = failed;
        for cur in current {
            let was_in_snapshot = entries
                .iter()
                .any(|e| e.hwnd == cur.hwnd && e.pid == cur.pid && e.create_time == cur.create_time);
            if !was_in_snapshot
                && !remaining
                    .iter()
                    .any(|e| e.hwnd == cur.hwnd && e.pid == cur.pid && e.create_time == cur.create_time)
            {
                remaining.push(cur);
            }
        }
        let _ = write_journal_atomic_at(path, &remaining);
    }
    restored
}

/// Queries process creation time (`FILETIME` packed as `u64`) for `pid`.
#[cfg(target_os = "windows")]
pub fn query_process_create_time(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        if handle.is_invalid() {
            return None;
        }
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_ok();
        let _ = CloseHandle(handle);
        if !ok {
            return None;
        }
        Some(((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64))
    }
}

#[cfg(not(target_os = "windows"))]
pub fn query_process_create_time(_pid: u32) -> Option<u64> {
    None
}

/// Queries current `DWMWA_WINDOW_CORNER_PREFERENCE` for `hwnd_raw`.
#[cfg(target_os = "windows")]
pub fn query_window_corner_pref(hwnd_raw: isize) -> Option<u32> {
    if hwnd_raw == 0 {
        return None;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        let mut pref = DWM_WINDOW_CORNER_PREFERENCE::default();
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &mut pref as *mut DWM_WINDOW_CORNER_PREFERENCE as *mut c_void,
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        )
        .ok()?;
        let val = pref.0 as u32;
        (val <= DWMWCP_MAX_VALID_VALUE).then_some(val)
    }
}

#[cfg(not(target_os = "windows"))]
pub fn query_window_corner_pref(_hwnd_raw: isize) -> Option<u32> {
    None
}

/// Sets `DWMWA_WINDOW_CORNER_PREFERENCE` for `hwnd_raw`.
#[cfg(target_os = "windows")]
pub fn set_window_corner_pref(hwnd_raw: isize, pref_u32: u32) -> bool {
    if hwnd_raw == 0 || pref_u32 > DWMWCP_MAX_VALID_VALUE {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut c_void);
        let pref = DWM_WINDOW_CORNER_PREFERENCE(pref_u32 as i32);
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const DWM_WINDOW_CORNER_PREFERENCE as *const c_void,
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        )
        .is_ok()
    }
}

#[cfg(not(target_os = "windows"))]
pub fn set_window_corner_pref(_hwnd_raw: isize, _pref_u32: u32) -> bool {
    false
}

/// Live Win32 implementation of [`CornerRestoreBackend`].
#[derive(Debug, Default)]
pub struct Win32CornerRestoreBackend;

impl CornerRestoreBackend for Win32CornerRestoreBackend {
    fn probe(&self, hwnd_raw: isize) -> LiveCornerProbe {
        #[cfg(target_os = "windows")]
        unsafe {
            if hwnd_raw == 0 {
                return LiveCornerProbe {
                    exists: false,
                    is_root: false,
                    pid: 0,
                    create_time: None,
                    current_pref: None,
                };
            }
            let hwnd = HWND(hwnd_raw as *mut c_void);
            if !IsWindow(hwnd).as_bool() {
                return LiveCornerProbe {
                    exists: false,
                    is_root: false,
                    pid: 0,
                    create_time: None,
                    current_pref: None,
                };
            }
            let is_root = GetAncestor(hwnd, GA_ROOT) == hwnd;
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let create_time = query_process_create_time(pid);
            let current_pref = query_window_corner_pref(hwnd_raw);
            // Sanity assertion: keep constant aligned with Win32 enum definition.
            debug_assert_eq!(DWMWCP_DONOTROUND.0 as u32, DWMWCP_DONOTROUND_VALUE);
            LiveCornerProbe {
                exists: true,
                is_root,
                pid,
                create_time,
                current_pref,
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = hwnd_raw;
            LiveCornerProbe {
                exists: false,
                is_root: false,
                pid: 0,
                create_time: None,
                current_pref: None,
            }
        }
    }

    fn set_corner_pref(&mut self, hwnd: isize, pref: u32) -> bool {
        set_window_corner_pref(hwnd, pref)
    }
}

/// Restores a single entry conditionally on the live Win32 desktop and returns `true` if restored.
pub fn restore_single_entry(entry: &CornerJournalEntry) -> bool {
    let mut backend = Win32CornerRestoreBackend;
    let probe = backend.probe(entry.hwnd);
    if should_restore_corner(entry, &probe) {
        backend.set_corner_pref(entry.hwnd, entry.original_pref)
    } else {
        false
    }
}

/// Records `entry` into the default crash-recovery journal (`%LOCALAPPDATA%\PrismBar\window-snap-corners.json`).
pub fn record_squared_corner(entry: CornerJournalEntry) {
    let _ = record_squared_corner_at(&journal_path(), entry);
}

/// Removes `hwnd` from the default crash-recovery journal.
pub fn remove_squared_corner(hwnd: isize) {
    let _ = remove_squared_corner_at(&journal_path(), hwnd);
}

/// Returns all entries currently persisted in the default crash-recovery journal.
pub fn list_journal_entries() -> Vec<CornerJournalEntry> {
    let _guard = journal_lock().lock().unwrap_or_else(|e| e.into_inner());
    load_journal_at(&journal_path())
}

/// Idempotently restores any windows whose corners were squared by Window Snap before a crash.
/// Safe to call from both `--watchdog` (`win_shell::run_watchdog`) and PrismBar startup.
pub fn restore_from_journal() {
    let mut backend = Win32CornerRestoreBackend;
    let _ = restore_from_journal_at(&journal_path(), &mut backend);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(1);

    fn temp_journal_path(tag: &str) -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "prismbar-snap-recovery-test-{}-{}-{tag}.json",
            std::process::id(),
            id
        ))
    }

    struct FakeCornerBackend {
        probes: HashMap<isize, LiveCornerProbe>,
        restored: Vec<(isize, u32)>,
    }

    impl FakeCornerBackend {
        fn new() -> Self {
            Self {
                probes: HashMap::new(),
                restored: Vec::new(),
            }
        }
    }

    impl CornerRestoreBackend for FakeCornerBackend {
        fn probe(&self, hwnd: isize) -> LiveCornerProbe {
            self.probes.get(&hwnd).copied().unwrap_or(LiveCornerProbe {
                exists: false,
                is_root: false,
                pid: 0,
                create_time: None,
                current_pref: None,
            })
        }

        fn set_corner_pref(&mut self, hwnd: isize, pref: u32) -> bool {
            self.restored.push((hwnd, pref));
            if let Some(p) = self.probes.get_mut(&hwnd) {
                p.current_pref = Some(pref);
            }
            true
        }
    }

    #[test]
    fn journal_round_trip_dedup_and_atomic_persistence() {
        let path = temp_journal_path("roundtrip");
        let tmp_path = path.with_file_name(format!(
            "{}.tmp",
            path.file_name().unwrap().to_str().unwrap()
        ));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&tmp_path);

        let e1 = CornerJournalEntry {
            hwnd: 0x1001,
            pid: 4200,
            create_time: 133_500_000_001,
            original_pref: 2, // DWMWCP_ROUND
        };
        let e2 = CornerJournalEntry {
            hwnd: 0x2002,
            pid: 5300,
            create_time: 133_500_000_002,
            original_pref: 0, // DWMWCP_DEFAULT
        };

        assert!(record_squared_corner_at(&path, e1.clone()).unwrap());
        assert!(record_squared_corner_at(&path, e2.clone()).unwrap());
        // Temp file must not linger after atomic rename.
        assert!(!tmp_path.exists());
        assert!(path.exists());

        // Re-recording the same (hwnd, pid, create_time) MUST keep the original preference!
        let dup_with_square = CornerJournalEntry {
            original_pref: DWMWCP_DONOTROUND_VALUE,
            ..e1.clone()
        };
        assert!(!record_squared_corner_at(&path, dup_with_square).unwrap());
        let loaded = load_journal_at(&path);
        assert_eq!(loaded, vec![e1.clone(), e2.clone()]);

        // Reused HWND (different create_time) replaces the stale entry.
        let reused = CornerJournalEntry {
            hwnd: 0x1001,
            pid: 4200,
            create_time: 133_999_999_999,
            original_pref: 3, // DWMWCP_ROUNDSMALL
        };
        assert!(record_squared_corner_at(&path, reused.clone()).unwrap());
        let loaded = load_journal_at(&path);
        assert_eq!(loaded, vec![reused.clone(), e2.clone()]);

        // Invalid entries are rejected cleanly.
        assert!(!record_squared_corner_at(
            &path,
            CornerJournalEntry {
                hwnd: 0,
                pid: 1,
                create_time: 1,
                original_pref: 0,
            }
        )
        .unwrap());
        assert!(!record_squared_corner_at(
            &path,
            CornerJournalEntry {
                hwnd: 0x9999,
                pid: 1,
                create_time: 1,
                original_pref: 9,
            }
        )
        .unwrap());

        // Removing entries cleans up the file once empty.
        assert!(remove_squared_corner_at(&path, 0x1001).unwrap());
        assert_eq!(load_journal_at(&path), vec![e2]);
        assert!(remove_squared_corner_at(&path, 0x2002).unwrap());
        assert!(!path.exists());
        assert!(load_journal_at(&path).is_empty());
    }

    #[test]
    fn conditional_restore_validates_existence_pid_create_time_and_donotround() {
        let path = temp_journal_path("conditional");
        let _ = std::fs::remove_file(&path);

        let entries = vec![
            // 1. Valid matching window currently squared -> MUST restore to DWMWCP_ROUND (2).
            CornerJournalEntry {
                hwnd: 0x10,
                pid: 100,
                create_time: 1111,
                original_pref: 2,
            },
            // 2. Dead window -> MUST NOT restore.
            CornerJournalEntry {
                hwnd: 0x20,
                pid: 200,
                create_time: 2222,
                original_pref: 0,
            },
            // 3. Mismatched PID -> MUST NOT restore.
            CornerJournalEntry {
                hwnd: 0x30,
                pid: 300,
                create_time: 3333,
                original_pref: 0,
            },
            // 4. Mismatched create_time (HWND reused) -> MUST NOT restore.
            CornerJournalEntry {
                hwnd: 0x40,
                pid: 400,
                create_time: 4444,
                original_pref: 2,
            },
            // 5. Current pref already changed away from DWMWCP_DONOTROUND -> MUST NOT overwrite.
            CornerJournalEntry {
                hwnd: 0x50,
                pid: 500,
                create_time: 5555,
                original_pref: 0,
            },
            // 6. Non-root child window -> MUST NOT restore.
            CornerJournalEntry {
                hwnd: 0x60,
                pid: 600,
                create_time: 6666,
                original_pref: 0,
            },
            // 7. Original pref was already DWMWCP_DONOTROUND -> no-op.
            CornerJournalEntry {
                hwnd: 0x70,
                pid: 700,
                create_time: 7777,
                original_pref: DWMWCP_DONOTROUND_VALUE,
            },
        ];
        write_journal_atomic_at(&path, &entries).unwrap();

        let mut backend = FakeCornerBackend::new();
        backend.probes.insert(
            0x10,
            LiveCornerProbe {
                exists: true,
                is_root: true,
                pid: 100,
                create_time: Some(1111),
                current_pref: Some(DWMWCP_DONOTROUND_VALUE),
            },
        );
        backend.probes.insert(
            0x30,
            LiveCornerProbe {
                exists: true,
                is_root: true,
                pid: 999,
                create_time: Some(3333),
                current_pref: Some(DWMWCP_DONOTROUND_VALUE),
            },
        );
        backend.probes.insert(
            0x40,
            LiveCornerProbe {
                exists: true,
                is_root: true,
                pid: 400,
                create_time: Some(9999),
                current_pref: Some(DWMWCP_DONOTROUND_VALUE),
            },
        );
        backend.probes.insert(
            0x50,
            LiveCornerProbe {
                exists: true,
                is_root: true,
                pid: 500,
                create_time: Some(5555),
                current_pref: Some(2), // Already rounded by app
            },
        );
        backend.probes.insert(
            0x60,
            LiveCornerProbe {
                exists: true,
                is_root: false,
                pid: 600,
                create_time: Some(6666),
                current_pref: Some(DWMWCP_DONOTROUND_VALUE),
            },
        );
        backend.probes.insert(
            0x70,
            LiveCornerProbe {
                exists: true,
                is_root: true,
                pid: 700,
                create_time: Some(7777),
                current_pref: Some(DWMWCP_DONOTROUND_VALUE),
            },
        );

        let count = restore_from_journal_at(&path, &mut backend);
        assert_eq!(count, 1);
        assert_eq!(backend.restored, vec![(0x10, 2)]);
        assert!(!path.exists());

        // Idempotent second call does nothing.
        let count2 = restore_from_journal_at(&path, &mut backend);
        assert_eq!(count2, 0);
        assert_eq!(backend.restored, vec![(0x10, 2)]);
    }
}
