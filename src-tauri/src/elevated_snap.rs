//! Elevated Helper RPC DTOs, strict High-IL target validation, Window Snap RPC handlers,
//! squared-corner cleanup registry, helper-side LL-hook decision tables, and medium-side
//! typed client wrapper (`AD-11`, Blueprint §1.5 / §2.5 / D9).
//!
//! # Security & Concurrency Invariants
//! - **Closed allow-list:** Every window RPC strictly validates `IsWindow`, root top-level
//!   (`GA_ROOT`), visibility, PID equality, protected PIDs (kernel / helper / UI / watchdog),
//!   process creation time (anti-HWND-reuse), forbidden shell & PrismBar overlay classes,
//!   and sane virtual-desktop rect bounds.
//! - **Hook isolation (`AD-3`):** `decide_helper_mouse` and `decide_helper_key` perform zero
//!   blocking calls, zero locks, and zero allocations. They act ONLY when `snap_mode != 0`
//!   (set exclusively for elevated drag targets) OR when `fg_elevated == true` (for
//!   screenshot hotkey/session), ensuring Medium-IL and High-IL hooks never double-consume
//!   the same input. `Ctrl+Alt+Shift+Esc` ALWAYS passes through untouched.
//! - **Broken-pipe cleanup:** Every corner squared by `handle_snap_window` is tracked in
//!   `HELPER_CORNER_REGISTRY` with its original `DWM_WINDOW_CORNER_PREFERENCE` and restored
//!   automatically by `restore_all_helper_corners()` when the pipe disconnects or shuts down.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::elevated_helper::{
    validate_target_pid, HelperError, HelperRelayAction, HelperRuntime, HelperStatusSnapshot,
};
use crate::native_input::{
    self, decide_mouse, HookVerdict, MouseModeState, NativeInputEvent, NativeInputKind,
    NativeModifiers, SwallowedVkSet, LLKHF_INJECTED_MASK, MSG_KEYDOWN, MSG_KEYUP, MSG_LBUTTONUP,
    MSG_SYSKEYDOWN, MSG_SYSKEYUP, NATIVE_FLAG_KEY_UP, SNAP_MODE_OFF, SNAP_MODE_PREVIEW,
    VK_ESCAPE_CODE, VK_S_CODE,
};
use crate::tools_config::{HotkeyBinding, HOTKEY_PACKED_ENABLED_BIT};

#[cfg(target_os = "windows")]
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use std::mem::size_of;
#[cfg(target_os = "windows")]
use std::time::Duration;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWCP_DONOTROUND, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_VISIBLE_FRAME_BORDER_THICKNESS, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWM_WINDOW_CORNER_PREFERENCE,
};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetSystemMetrics,
    GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, IsZoomed, SendMessageTimeoutW, SetWindowPlacement, SetWindowPos,
    ShowWindowAsync, GA_ROOT, GWL_STYLE, MINMAXINFO, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, SW_RESTORE, WINDOWPLACEMENT,
    WINDOWPLACEMENT_FLAGS, WM_GETMINMAXINFO, WM_NCHITTEST, WPF_ASYNCWINDOWPLACEMENT,
    WPF_RESTORETOMAXIMIZED, WPF_SETMINPOSITION, WS_THICKFRAME,
};

// ======================= CONSTANTS =======================

pub const DWMWCP_DEFAULT_U32: u32 = 0;
pub const DWMWCP_DONOTROUND_U32: u32 = 1;
pub const DWMWCP_ROUND_U32: u32 = 2;
pub const DWMWCP_ROUNDSMALL_U32: u32 = 3;

/// Maximum number of entries accepted in a single `RestoreWindowCorners` RPC batch.
pub const MAX_RESTORE_CORNERS_BATCH: usize = 256;

/// Target rect dimensions and span may never exceed `4×` virtual desktop bounds.
pub const SNAP_RECT_MAX_VIRTUAL_MULTIPLIER: i64 = 4;

/// Maximum per-edge invisible DWM frame compensation offset (px) to guard against glitched metrics.
const MAX_BORDER_COMPENSATION_PX: i32 = 128;

/// Safe `WINDOWPLACEMENT.flags` mask (`WPF_SETMINPOSITION | WPF_RESTORETOMAXIMIZED | WPF_ASYNCWINDOWPLACEMENT`).
const SAFE_WPF_FLAGS_MASK: u32 = 0x0007;
const WPF_ASYNCWINDOWPLACEMENT_U32: u32 = 0x0004;

/// Timeout for `SendMessageTimeoutW(WM_NCHITTEST)` on the helper RPC worker thread (Blueprint §1.5).
#[cfg(target_os = "windows")]
const HELPER_NCHITTEST_TIMEOUT_MS: u32 = 25;

/// Timeout for `SendMessageTimeoutW(WM_GETMINMAXINFO)` on the helper RPC worker thread (Blueprint §1.5).
#[cfg(target_os = "windows")]
const HELPER_MINMAXINFO_TIMEOUT_MS: u32 = 30;

/// Shell and PrismBar native overlay window classes strictly rejected by all elevated snap RPCs.
pub const FORBIDDEN_SNAP_CLASSES: &[&str] = &[
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Progman",
    "WorkerW",
    "PrismBar.SnapOverlay",
    "PrismBar.ShotOverlay",
    "PrismBar.ShotChip",
    "PrismBar.ToolsMsg",
];

// ======================= CLOSED-ALLOW-LIST WIRE DTOs =======================

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SnapRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SnapTargetInfo {
    pub frame: SnapRect,
    pub outer: SnapRect,
    pub min_w: i32,
    pub min_h: i32,
    pub border_px: i32,
    pub corner_pref: u32,
    pub zoomed: bool,
    pub iconic: bool,
    pub thick_frame: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_test: Option<i32>,
    pub create_time: u64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SnapApplied {
    pub actual_frame: SnapRect,
    pub restored_from_maximized: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CornerEntry {
    pub hwnd: isize,
    pub expected_pid: u32,
    pub expected_create_time: u64,
    pub pref: u32,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlacementDto {
    pub show_cmd: u32,
    pub normal: SnapRect,
    pub min_pos: (i32, i32),
    pub max_pos: (i32, i32),
    pub flags: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HelperProtectedPids {
    pub helper_pid: u32,
    pub ui_pid: u32,
    pub watchdog_pid: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HelperNativeHookDecision {
    pub swallow: bool,
    pub action: Option<HelperRelayAction>,
}

/// Snapshot of observed Win32 target properties passed into the pure target validator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapTargetProbe {
    pub hwnd: isize,
    pub is_window: bool,
    pub is_root: bool,
    pub is_visible: bool,
    pub actual_pid: u32,
    pub actual_create_time: Option<u64>,
    pub class_name: String,
}

/// Confirmed target identity returned by `validate_snap_target`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidatedSnapTarget {
    pub hwnd: isize,
    pub pid: u32,
    pub create_time: u64,
}

// ======================= PURE TARGET VALIDATION & GEOMETRY MATH =======================

/// Returns `true` if `class_name` is a protected Windows shell class or PrismBar native overlay class.
pub fn is_forbidden_snap_class(class_name: &str) -> bool {
    let trimmed = class_name.trim();
    FORBIDDEN_SNAP_CLASSES
        .iter()
        .any(|forbidden| trimmed.eq_ignore_ascii_case(forbidden))
}

/// Returns `true` if `pref` is a valid `DWM_WINDOW_CORNER_PREFERENCE` (`0..=3`).
#[inline]
pub const fn is_valid_corner_pref(pref: u32) -> bool {
    pref <= DWMWCP_ROUNDSMALL_U32
}

/// Validates that `rect` has positive dimensions and stays within `4×` virtual desktop bounds.
pub fn validate_snap_rect(rect: SnapRect, virtual_desktop: SnapRect) -> Result<(), HelperError> {
    if rect.w <= 0 || rect.h <= 0 {
        return Err(HelperError::InvalidRequest(format!(
            "Некорректные размеры целевого прямоугольника: {}x{}",
            rect.w, rect.h
        )));
    }

    let vd_w = if virtual_desktop.w > 0 {
        virtual_desktop.w as i64
    } else {
        1920
    };
    let vd_h = if virtual_desktop.h > 0 {
        virtual_desktop.h as i64
    } else {
        1080
    };
    let vd_x = virtual_desktop.x as i64;
    let vd_y = virtual_desktop.y as i64;

    let max_w = vd_w.saturating_mul(SNAP_RECT_MAX_VIRTUAL_MULTIPLIER);
    let max_h = vd_h.saturating_mul(SNAP_RECT_MAX_VIRTUAL_MULTIPLIER);
    if (rect.w as i64) > max_w || (rect.h as i64) > max_h {
        return Err(HelperError::InvalidRequest(format!(
            "Размеры окна {}x{} превышают допустимый предел ({max_w}x{max_h})",
            rect.w, rect.h
        )));
    }

    let rx = rect.x as i64;
    let ry = rect.y as i64;
    let r_right = rx.saturating_add(rect.w as i64);
    let r_bottom = ry.saturating_add(rect.h as i64);
    if r_right > i32::MAX as i64 || r_bottom > i32::MAX as i64 {
        return Err(HelperError::InvalidRequest(
            "Координаты окна выходят за диапазон i32".to_string(),
        ));
    }

    let min_x = vd_x.saturating_sub(max_w);
    let max_x = vd_x.saturating_add(vd_w).saturating_add(max_w);
    let min_y = vd_y.saturating_sub(max_h);
    let max_y = vd_y.saturating_add(vd_h).saturating_add(max_h);
    if rx < min_x || r_right > max_x || ry < min_y || r_bottom > max_y {
        return Err(HelperError::InvalidRequest(format!(
            "Координаты окна ({}, {}, {}x{}) выходят за допустимые пределы виртуального рабочего стола",
            rect.x, rect.y, rect.w, rect.h
        )));
    }

    Ok(())
}

/// Validates a `PlacementDto` for safe undo application and returns sanitized `WINDOWPLACEMENT.flags`
/// (always including `WPF_ASYNCWINDOWPLACEMENT` to prevent cross-process deadlock on hung windows).
pub fn validate_placement_dto(
    placement: &PlacementDto,
    virtual_desktop: SnapRect,
) -> Result<u32, HelperError> {
    validate_snap_rect(placement.normal, virtual_desktop)?;

    // Allow SW_SHOWNORMAL (1) ..= SW_RESTORE (9); reject SW_HIDE (0) and unknown codes.
    if !(1..=9).contains(&placement.show_cmd) {
        return Err(HelperError::InvalidRequest(format!(
            "Недопустимое значение showCmd для восстановления окна: {}",
            placement.show_cmd
        )));
    }

    Ok((placement.flags & SAFE_WPF_FLAGS_MASK) | WPF_ASYNCWINDOWPLACEMENT_U32)
}

/// Pure strict target validator shared between live Win32 checks and unit tests.
///
/// Enforces:
/// - valid window handle (`hwnd != 0 && is_window`)
/// - top-level root (`GA_ROOT == hwnd`)
/// - visible (`IsWindowVisible`)
/// - `expected_pid != 0 && actual_pid == expected_pid`
/// - PID not kernel/helper/UI/watchdog (`validate_target_pid`)
/// - class not a Windows shell or PrismBar native overlay class
/// - process creation time matches `expected_create_time` when non-zero (anti-HWND-reuse)
/// - optional target `SnapRect` within `4×` virtual desktop bounds
pub fn validate_snap_target_probe(
    probe: &SnapTargetProbe,
    expected_pid: u32,
    expected_create_time: u64,
    protected: HelperProtectedPids,
    target_rect: Option<(SnapRect, SnapRect)>,
) -> Result<ValidatedSnapTarget, HelperError> {
    if probe.hwnd == 0 || !probe.is_window {
        return Err(HelperError::InvalidRequest(
            "Целевое окно больше не существует".to_string(),
        ));
    }
    if !probe.is_root {
        return Err(HelperError::InvalidRequest(
            "Привязка разрешена только для корневого окна верхнего уровня".to_string(),
        ));
    }
    if !probe.is_visible {
        return Err(HelperError::InvalidRequest(
            "Целевое окно невидимо".to_string(),
        ));
    }
    if probe.actual_pid == 0 || expected_pid == 0 {
        return Err(HelperError::InvalidRequest(
            "Отсутствует корректный PID целевого окна".to_string(),
        ));
    }

    // Check protected PIDs BEFORE PID mismatch so attempts to probe/modify protected processes
    // always surface SelfProtected clearly.
    validate_target_pid(
        probe.actual_pid,
        protected.helper_pid,
        protected.ui_pid,
        protected.watchdog_pid,
    )?;
    validate_target_pid(
        expected_pid,
        protected.helper_pid,
        protected.ui_pid,
        protected.watchdog_pid,
    )?;

    if probe.actual_pid != expected_pid {
        return Err(HelperError::InvalidRequest(format!(
            "PID целевого окна ({}) не совпадает с ожидаемым ({expected_pid})",
            probe.actual_pid
        )));
    }

    if is_forbidden_snap_class(&probe.class_name) {
        return Err(HelperError::SelfProtected(format!(
            "Системное или служебное окно '{}' защищено от изменения",
            probe.class_name
        )));
    }

    let actual_ct = probe.actual_create_time.unwrap_or(0);
    if expected_create_time != 0 && (actual_ct == 0 || actual_ct != expected_create_time) {
        return Err(HelperError::InvalidRequest(
            "Время создания процесса не совпадает с ожидаемым (HWND мог быть переиспользован)"
                .to_string(),
        ));
    }

    if let Some((rect, virtual_desktop)) = target_rect {
        validate_snap_rect(rect, virtual_desktop)?;
    }

    Ok(ValidatedSnapTarget {
        hwnd: probe.hwnd,
        pid: probe.actual_pid,
        create_time: actual_ct,
    })
}

/// Computes the outer `SetWindowPos` rect needed so the visible `DWMWA_EXTENDED_FRAME_BOUNDS`
/// lands exactly on `target_frame`, compensating for invisible DWM drop-shadow resize borders.
pub fn compute_compensated_outer_rect(
    target_frame: SnapRect,
    current_outer: SnapRect,
    current_frame: SnapRect,
) -> SnapRect {
    let left = (current_frame.x as i64 - current_outer.x as i64)
        .clamp(-MAX_BORDER_COMPENSATION_PX as i64, MAX_BORDER_COMPENSATION_PX as i64);
    let top = (current_frame.y as i64 - current_outer.y as i64)
        .clamp(-MAX_BORDER_COMPENSATION_PX as i64, MAX_BORDER_COMPENSATION_PX as i64);
    let right = ((current_outer.x as i64 + current_outer.w as i64)
        - (current_frame.x as i64 + current_frame.w as i64))
        .clamp(-MAX_BORDER_COMPENSATION_PX as i64, MAX_BORDER_COMPENSATION_PX as i64);
    let bottom = ((current_outer.y as i64 + current_outer.h as i64)
        - (current_frame.y as i64 + current_frame.h as i64))
        .clamp(-MAX_BORDER_COMPENSATION_PX as i64, MAX_BORDER_COMPENSATION_PX as i64);

    let x = (target_frame.x as i64 - left).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    let y = (target_frame.y as i64 - top).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    let w = (target_frame.w as i64 + left + right).clamp(1, i32::MAX as i64) as i32;
    let h = (target_frame.h as i64 + top + bottom).clamp(1, i32::MAX as i64) as i32;

    SnapRect { x, y, w, h }
}

// ======================= SQUARED-CORNER REGISTRY (BROKEN-PIPE CLEANUP) =======================

/// In-memory helper registry tracking original `DWM_WINDOW_CORNER_PREFERENCE` values for
/// every window whose corners the elevated helper squared, enabling deterministic cleanup on
/// `RestoreWindowCorners`, `ERROR_BROKEN_PIPE`, or helper shutdown.
#[derive(Debug, Default, Clone)]
pub struct HelperCornerRegistry {
    entries: Vec<CornerEntry>,
}

impl HelperCornerRegistry {
    /// Records an original corner preference for `(hwnd, expected_pid, expected_create_time)`.
    ///
    /// Deduplication rules:
    /// - Same `(hwnd, expected_pid, expected_create_time)`: preserves the ORIGINAL stored `pref`
    ///   (never overwrites it with `DWMWCP_DONOTROUND` on repeated snaps) and returns `false`.
    /// - Same `hwnd` with a DIFFERENT `(pid, create_time)` (reused HWND): replaces the stale
    ///   entry with the fresh identity and returns `true`.
    /// - Invalid entries (`hwnd == 0`, `expected_pid == 0`, or `pref > 3`): ignored, returns `false`.
    pub fn record(&mut self, entry: CornerEntry) -> bool {
        if entry.hwnd == 0 || entry.expected_pid == 0 || !is_valid_corner_pref(entry.pref) {
            return false;
        }
        if let Some(existing) = self.entries.iter_mut().find(|e| e.hwnd == entry.hwnd) {
            if existing.expected_pid == entry.expected_pid
                && existing.expected_create_time == entry.expected_create_time
            {
                return false;
            }
            *existing = entry;
            return true;
        }
        self.entries.push(entry);
        true
    }

    pub fn contains_identity(&self, hwnd: isize, pid: u32, create_time: u64) -> bool {
        self.entries.iter().any(|e| {
            e.hwnd == hwnd && e.expected_pid == pid && e.expected_create_time == create_time
        })
    }

    pub fn remove_hwnd(&mut self, hwnd: isize) -> Option<CornerEntry> {
        let pos = self.entries.iter().position(|e| e.hwnd == hwnd)?;
        Some(self.entries.swap_remove(pos))
    }

    pub fn drain_all(&mut self) -> Vec<CornerEntry> {
        std::mem::take(&mut self.entries)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[CornerEntry] {
        &self.entries
    }
}

static HELPER_CORNER_REGISTRY: OnceLock<Mutex<HelperCornerRegistry>> = OnceLock::new();

fn helper_corner_registry() -> &'static Mutex<HelperCornerRegistry> {
    HELPER_CORNER_REGISTRY.get_or_init(|| Mutex::new(HelperCornerRegistry::default()))
}

// ======================= HELPER-SIDE RELAY STATE & HOOK DECISION TABLES =======================

static HELPER_SNAP_MODE: AtomicU8 = AtomicU8::new(SNAP_MODE_OFF);
static HELPER_SHOT_HOTKEY: AtomicU32 = AtomicU32::new(0);
static HELPER_SHOT_SESSION_ACTIVE: AtomicBool = AtomicBool::new(false);
static HELPER_SHOT_SESSION_STARTED_MS: AtomicU64 = AtomicU64::new(0);
static HELPER_SHOT_SKIP_FULLSCREEN: AtomicBool = AtomicBool::new(false);

static HELPER_HOOK_MODS_MASK: AtomicU8 = AtomicU8::new(0);
static HELPER_SHOT_SWALLOWED_DOWNS: [AtomicU64; 4] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

/// Safety TTL for `HELPER_SHOT_SESSION_ACTIVE` (5 min + 10 s grace, `M2`) so a dropped relay
/// frame can never leave the helper LL hook capturing keyboard input indefinitely.
const HELPER_SHOT_SESSION_TTL_MS: u64 = 310_000;

static HELPER_LATCH_SWALLOW_RBUTTONUP: AtomicBool = AtomicBool::new(false);
static HELPER_LATCH_SWALLOW_MBUTTONUP: AtomicBool = AtomicBool::new(false);
static HELPER_LATCH_SWALLOW_HOTKEY_VK: AtomicU16 = AtomicU16::new(0);
static HELPER_HOTKEY_CURRENTLY_DOWN: AtomicBool = AtomicBool::new(false);
static HELPER_LATCH_SWALLOW_ESC_UP: AtomicBool = AtomicBool::new(false);
static HELPER_LATCH_SWALLOW_SAVE_PRESET_UP: AtomicBool = AtomicBool::new(false);

/// Medium-side cache of the last helper `snap_mode` pushed via `SnapHelperClient`,
/// allowing `sync_elevated_snap_mode` and `sync_screenshot_relay_from_atomics` to coexist
/// without overwriting each other's fields in `SetElevatedHookRelay`.
static DESIRED_HELPER_SNAP_MODE: AtomicU8 = AtomicU8::new(SNAP_MODE_OFF);

#[inline]
fn helper_tick_ms() -> u64 {
    #[cfg(target_os = "windows")]
    unsafe {
        windows::Win32::System::SystemInformation::GetTickCount64()
    }
    #[cfg(not(target_os = "windows"))]
    {
        0
    }
}

/// Updates helper-owned physical modifier bitmask on EVERY non-injected LL keystroke BEFORE any
/// swallow verdict (`C1`/`H2`).
#[inline]
pub fn update_helper_hook_modifier_state(msg: u32, vk: u16, flags: u32) {
    if (flags & LLKHF_INJECTED_MASK) != 0 {
        return;
    }
    let bit = native_input::modifier_mask_for_vk(vk);
    if bit == 0 {
        return;
    }
    if msg == MSG_KEYDOWN || msg == MSG_SYSKEYDOWN {
        HELPER_HOOK_MODS_MASK.fetch_or(bit, Ordering::AcqRel);
    } else if msg == MSG_KEYUP || msg == MSG_SYSKEYUP {
        HELPER_HOOK_MODS_MASK.fetch_and(!bit, Ordering::AcqRel);
    }
}

#[inline]
pub fn current_helper_hook_modifiers() -> NativeModifiers {
    native_input::modifiers_from_physical_mask(HELPER_HOOK_MODS_MASK.load(Ordering::Acquire))
}

#[inline]
fn clear_helper_shot_swallowed_downs() {
    for w in &HELPER_SHOT_SWALLOWED_DOWNS {
        w.store(0, Ordering::Release);
    }
}

#[inline]
fn load_helper_shot_swallowed_downs() -> SwallowedVkSet {
    SwallowedVkSet {
        words: [
            HELPER_SHOT_SWALLOWED_DOWNS[0].load(Ordering::Acquire),
            HELPER_SHOT_SWALLOWED_DOWNS[1].load(Ordering::Acquire),
            HELPER_SHOT_SWALLOWED_DOWNS[2].load(Ordering::Acquire),
            HELPER_SHOT_SWALLOWED_DOWNS[3].load(Ordering::Acquire),
        ],
    }
}

#[inline]
fn has_any_helper_shot_swallowed_downs() -> bool {
    (HELPER_SHOT_SWALLOWED_DOWNS[0].load(Ordering::Relaxed)
        | HELPER_SHOT_SWALLOWED_DOWNS[1].load(Ordering::Relaxed)
        | HELPER_SHOT_SWALLOWED_DOWNS[2].load(Ordering::Relaxed)
        | HELPER_SHOT_SWALLOWED_DOWNS[3].load(Ordering::Relaxed))
        != 0
}

#[inline]
fn check_helper_shot_session_active_with_ttl() -> bool {
    if !HELPER_SHOT_SESSION_ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    let started = HELPER_SHOT_SESSION_STARTED_MS.load(Ordering::Acquire);
    if started != 0 {
        let now = helper_tick_ms();
        if now.saturating_sub(started) > HELPER_SHOT_SESSION_TTL_MS {
            HELPER_SHOT_SESSION_ACTIVE.store(false, Ordering::Release);
            HELPER_SHOT_SESSION_STARTED_MS.store(0, Ordering::Release);
            HELPER_HOOK_MODS_MASK.store(0, Ordering::Release);
            clear_helper_shot_swallowed_downs();
            return false;
        }
    }
    true
}

/// Returns `true` when `vk` matches the configured Screenshots hotkey VK (used by helper LL hook
/// to avoid calling `OpenProcess` on ordinary typing, `M1`).
#[inline]
pub fn is_helper_shot_hotkey_vk(vk: u16) -> bool {
    let packed = HELPER_SHOT_HOTKEY.load(Ordering::Relaxed);
    (packed & HOTKEY_PACKED_ENABLED_BIT) != 0 && (packed & 0xFFFF) as u16 == vk
}

/// Live-OS RPC entrypoint used by `elevated_helper.rs`: verifies physical `VK_LBUTTON` is still
/// held before arming helper `snap_mode != OFF` so a delayed RPC after mouse release can never
/// leave elevated snap hooks armed (`L2`).
pub fn set_helper_relay_tools_state_live(
    snap_mode: u8,
    screenshot_hotkey: u32,
    screenshot_session_active: bool,
    screenshot_skip_fullscreen: bool,
) {
    let mut effective_snap = snap_mode;
    #[cfg(target_os = "windows")]
    if effective_snap != SNAP_MODE_OFF {
        let lbtn_down = unsafe {
            (windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x01) as u16 & 0x8000)
                != 0
        };
        if !lbtn_down {
            effective_snap = SNAP_MODE_OFF;
        }
    }
    set_helper_relay_tools_state(
        effective_snap,
        screenshot_hotkey,
        screenshot_session_active,
        screenshot_skip_fullscreen,
    );
}

/// Updates helper-side tool relay atomics from `SetElevatedHookRelay`.
/// Intentionally preserves in-flight up-event latches so mode transitions mid-click or
/// mid-keystroke never leak unmatched button-up / key-up events to elevated apps.
pub fn set_helper_relay_tools_state(
    snap_mode: u8,
    screenshot_hotkey: u32,
    screenshot_session_active: bool,
    screenshot_skip_fullscreen: bool,
) {
    HELPER_SNAP_MODE.store(snap_mode, Ordering::Release);
    HELPER_SHOT_HOTKEY.store(screenshot_hotkey, Ordering::Release);
    let prev_shot = HELPER_SHOT_SESSION_ACTIVE.swap(screenshot_session_active, Ordering::AcqRel);
    // HIGH-1: Reset helper hook modifier mask on every SHOT_SESSION boundary so modifiers
    // can never stick across Secure Desktop (`Win+L`, `Ctrl+Alt+Del`, UAC) outside a session.
    if screenshot_session_active != prev_shot || !screenshot_session_active {
        HELPER_HOOK_MODS_MASK.store(0, Ordering::Release);
    }
    if screenshot_session_active {
        if !prev_shot {
            clear_helper_shot_swallowed_downs();
        }
        HELPER_SHOT_SESSION_STARTED_MS.store(helper_tick_ms(), Ordering::Release);
    } else {
        HELPER_SHOT_SESSION_STARTED_MS.store(0, Ordering::Release);
    }
    HELPER_SHOT_SKIP_FULLSCREEN.store(screenshot_skip_fullscreen, Ordering::Release);
}

/// Clears all helper-side tool relay state AND all up-event latches on pipe disconnect / shutdown.
pub fn reset_helper_relay_tools_state() {
    HELPER_SNAP_MODE.store(SNAP_MODE_OFF, Ordering::Release);
    HELPER_SHOT_HOTKEY.store(0, Ordering::Release);
    HELPER_SHOT_SESSION_ACTIVE.store(false, Ordering::Release);
    HELPER_SHOT_SESSION_STARTED_MS.store(0, Ordering::Release);
    HELPER_SHOT_SKIP_FULLSCREEN.store(false, Ordering::Release);
    HELPER_HOOK_MODS_MASK.store(0, Ordering::Release);
    clear_helper_shot_swallowed_downs();
    HELPER_LATCH_SWALLOW_RBUTTONUP.store(false, Ordering::Release);
    HELPER_LATCH_SWALLOW_MBUTTONUP.store(false, Ordering::Release);
    HELPER_LATCH_SWALLOW_HOTKEY_VK.store(0, Ordering::Release);
    HELPER_HOTKEY_CURRENTLY_DOWN.store(false, Ordering::Release);
    HELPER_LATCH_SWALLOW_ESC_UP.store(false, Ordering::Release);
    HELPER_LATCH_SWALLOW_SAVE_PRESET_UP.store(false, Ordering::Release);
}

#[inline]
pub fn has_active_helper_tools_relay() -> bool {
    HELPER_SNAP_MODE.load(Ordering::Relaxed) != SNAP_MODE_OFF
        || check_helper_shot_session_active_with_ttl()
        || (HELPER_SHOT_HOTKEY.load(Ordering::Relaxed) & HOTKEY_PACKED_ENABLED_BIT) != 0
        || HELPER_LATCH_SWALLOW_HOTKEY_VK.load(Ordering::Relaxed) != 0
        || HELPER_LATCH_SWALLOW_ESC_UP.load(Ordering::Relaxed)
        || HELPER_LATCH_SWALLOW_SAVE_PRESET_UP.load(Ordering::Relaxed)
        || has_any_helper_shot_swallowed_downs()
}

#[inline]
pub fn has_active_helper_mouse_tools_relay() -> bool {
    HELPER_SNAP_MODE.load(Ordering::Relaxed) != SNAP_MODE_OFF
        || check_helper_shot_session_active_with_ttl()
        || HELPER_LATCH_SWALLOW_RBUTTONUP.load(Ordering::Relaxed)
        || HELPER_LATCH_SWALLOW_MBUTTONUP.load(Ordering::Relaxed)
}

#[inline]
fn native_event_to_relay_action(evt: NativeInputEvent) -> HelperRelayAction {
    match evt.kind {
        NativeInputKind::ShotHotkey => HelperRelayAction::TriggerScreenshot,
        other => HelperRelayAction::NativeInput {
            kind: other as u8,
            vk: evt.vk,
            flags: evt.flags,
            x: evt.x,
            y: evt.y,
            delta: evt.delta,
        },
    }
}

/// Pure state container for `decide_helper_mouse_stateful` (mirrors `MouseModeState`).
pub type HelperMouseRelayState = MouseModeState;

/// Pure, zero-blocking helper `WH_MOUSE_LL` decision function.
///
/// Acts ONLY when `state.snap_mode != 0` (set exclusively while dragging an elevated window)
/// OR when `state.shot_session == true` (swallowing `WM_MOUSEWHEEL` cleanly so whichever hook
/// runs first consumes the wheel once and the other never sees it) OR to finish swallowing a
/// previously latched `RBUTTONUP`/`MBUTTONUP`.
pub fn decide_helper_mouse_stateful(
    state: &mut HelperMouseRelayState,
    msg: u32,
    x: i32,
    y: i32,
    wheel: i16,
    injected: bool,
) -> HelperNativeHookDecision {
    let (verdict, maybe_evt) = decide_mouse(state, msg, x, y, wheel, injected);
    HelperNativeHookDecision {
        swallow: verdict == HookVerdict::Swallow,
        action: maybe_evt.map(native_event_to_relay_action),
    }
}

/// Helper-side `WH_MOUSE_LL` call-out wired into `elevated_helper.rs`.
/// Acts ONLY when `snap_mode != 0`, `screenshot_session_active`, or finishing a latched up-event.
pub fn decide_helper_mouse(
    msg: u32,
    x: i32,
    y: i32,
    wheel: i16,
    injected: bool,
) -> HelperNativeHookDecision {
    let mut state = HelperMouseRelayState {
        snap_mode: HELPER_SNAP_MODE.load(Ordering::Acquire),
        shot_session: check_helper_shot_session_active_with_ttl(),
        swallow_rbutton_up: HELPER_LATCH_SWALLOW_RBUTTONUP.load(Ordering::Acquire),
        swallow_mbutton_up: HELPER_LATCH_SWALLOW_MBUTTONUP.load(Ordering::Acquire),
    };
    let prev_r = state.swallow_rbutton_up;
    let prev_m = state.swallow_mbutton_up;

    let decision = decide_helper_mouse_stateful(&mut state, msg, x, y, wheel, injected);

    if state.swallow_rbutton_up != prev_r {
        HELPER_LATCH_SWALLOW_RBUTTONUP.store(state.swallow_rbutton_up, Ordering::Release);
    }
    if state.swallow_mbutton_up != prev_m {
        HELPER_LATCH_SWALLOW_MBUTTONUP.store(state.swallow_mbutton_up, Ordering::Release);
    }
    // M2 / L1 self-heal: disarm helper snap_mode immediately on physical LBUTTONUP.
    if msg == MSG_LBUTTONUP && state.snap_mode != SNAP_MODE_OFF && !injected {
        HELPER_SNAP_MODE.store(SNAP_MODE_OFF, Ordering::Release);
    }
    decision
}

/// Pure state container for `decide_helper_key_stateful`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HelperKeyRelayState {
    pub snap_mode: u8,
    pub shot_hotkey: u32,
    pub shot_session: bool,
    pub shot_skip_fullscreen: bool,
    pub swallowed_hotkey_vk: u16,
    pub hotkey_held: bool,
    pub swallowed_esc_up: bool,
    pub swallowed_save_preset_up: bool,
    pub shot_swallowed_downs: SwallowedVkSet,
}

/// Pure, zero-blocking helper `WH_KEYBOARD_LL` decision function with lazy fullscreen probing.
///
/// Exact precedence:
/// 1. Non-key messages & injected keys -> `Pass`.
/// 2. `Ctrl+Alt+Shift+Esc` -> ALWAYS `Pass` (emergency native taskbar recovery).
/// 3. Matched key-up for a previously swallowed hotkey down -> `Swallow` + clear latch.
/// 4. Matched key-up for a previously swallowed Snap preview `Esc` down -> `Swallow` + clear latch.
/// 5. `fg_elevated && shot_session` -> `Swallow` + `NativeInput(ShotKey)`.
/// 6. `snap_mode == SNAP_MODE_PREVIEW && vk == VK_ESCAPE` -> `Swallow` + `NativeInput(SnapEsc)` on down
///    (does NOT require `fg_elevated` because `HELPER_SNAP_MODE` is strictly non-zero ONLY for
///    elevated drag targets while Medium-IL `SNAP_MODE == 0`).
/// 7. `fg_elevated` + configured `shot_hotkey` match (non-repeat, exact modifiers, `!alttab_active`,
///    respects `shot_skip_fullscreen && probe_fg_fullscreen()`) -> `Swallow` + `TriggerScreenshot`.
/// 8. Everything else (including medium foreground with `snap_mode == 0`) -> `Pass`.
#[allow(clippy::too_many_arguments)]
pub fn decide_helper_key_with_fullscreen_probe<F>(
    state: &mut HelperKeyRelayState,
    msg: u32,
    vk: u16,
    flags: u32,
    fg_elevated: bool,
    mods: NativeModifiers,
    alttab_active: bool,
    probe_fg_fullscreen: F,
) -> HelperNativeHookDecision
where
    F: FnOnce() -> bool,
{
    let is_down = msg == MSG_KEYDOWN || msg == MSG_SYSKEYDOWN;
    let is_up = msg == MSG_KEYUP || msg == MSG_SYSKEYUP;
    if !is_down && !is_up {
        return HelperNativeHookDecision::default();
    }
    if (flags & LLKHF_INJECTED_MASK) != 0 {
        return HelperNativeHookDecision::default();
    }

    // (1) Emergency native taskbar restore (`C1`/`HIGH-2`): NEVER swallowed.
    // When an elevated tool session (`shot_session` or `snap_mode`) is active, immediately clear
    // the session state and relay `EmergencyRestore` so both the elevated hook and Medium-IL
    // overlays/shell escape immediately even when `Ctrl`/`Alt`/`Shift` DOWNs were swallowed.
    if vk == VK_ESCAPE_CODE && mods.ctrl && mods.alt && mods.shift {
        if is_down && (state.shot_session || state.snap_mode != SNAP_MODE_OFF) {
            state.shot_session = false;
            state.snap_mode = SNAP_MODE_OFF;
            state.swallowed_esc_up = false;
            state.swallowed_save_preset_up = false;
            state.shot_swallowed_downs.clear();
            return HelperNativeHookDecision {
                swallow: false,
                action: Some(HelperRelayAction::EmergencyRestore),
            };
        }
        return HelperNativeHookDecision::default();
    }

    // (2) Matched key-up for a previously swallowed screenshot hotkey down.
    if is_up && state.swallowed_hotkey_vk != 0 && vk == state.swallowed_hotkey_vk {
        state.swallowed_hotkey_vk = 0;
        state.hotkey_held = false;
        return HelperNativeHookDecision {
            swallow: true,
            action: None,
        };
    }

    // (3) Matched key-up for a previously swallowed Snap preview Esc down.
    if is_up && state.swallowed_esc_up && vk == VK_ESCAPE_CODE {
        state.swallowed_esc_up = false;
        return HelperNativeHookDecision {
            swallow: true,
            action: None,
        };
    }

    // (3b) Matched key-up for a previously swallowed Snap preview S (save preset) down.
    if is_up && state.swallowed_save_preset_up && vk == VK_S_CODE {
        state.swallowed_save_preset_up = false;
        return HelperNativeHookDecision {
            swallow: true,
            action: None,
        };
    }

    // (4) Active screenshot session while foreground is elevated -> capture all keys non-activatingly.
    // Swallow key-UP ONLY if its matching key-DOWN was swallowed during this session (`H1`).
    if fg_elevated && state.shot_session {
        let ev_flags = mods.to_flags_bits() | if is_up { NATIVE_FLAG_KEY_UP } else { 0 };
        let swallow = if is_down {
            state.shot_swallowed_downs.mark_down(vk);
            true
        } else {
            state.shot_swallowed_downs.take_if_down(vk)
        };
        return HelperNativeHookDecision {
            swallow,
            action: Some(HelperRelayAction::NativeInput {
                kind: NativeInputKind::ShotKey as u8,
                vk,
                flags: ev_flags,
                x: 0,
                y: 0,
                delta: 0,
            }),
        };
    }

    // Finish swallowing unmatched key-UPs for keys held down when a screenshot session ended.
    if is_up && state.shot_swallowed_downs.take_if_down(vk) {
        return HelperNativeHookDecision {
            swallow: true,
            action: None,
        };
    }

    // (5) Elevated Window Snap preview dismissal on Esc.
    if state.snap_mode == SNAP_MODE_PREVIEW && vk == VK_ESCAPE_CODE {
        if is_down {
            state.swallowed_esc_up = true;
            return HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::NativeInput {
                    kind: NativeInputKind::SnapEsc as u8,
                    vk,
                    flags: mods.to_flags_bits(),
                    x: 0,
                    y: 0,
                    delta: 0,
                }),
            };
        }
        return HelperNativeHookDecision {
            swallow: true,
            action: None,
        };
    }

    // (5b) Elevated Window Snap preview save preset on bare S (non-repeat down, no ctrl/alt/win).
    if state.snap_mode == SNAP_MODE_PREVIEW
        && vk == VK_S_CODE
        && !mods.ctrl
        && !mods.alt
        && !mods.win
    {
        if is_down {
            if state.swallowed_save_preset_up {
                return HelperNativeHookDecision {
                    swallow: true,
                    action: None,
                };
            }
            state.swallowed_save_preset_up = true;
            return HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::NativeInput {
                    kind: NativeInputKind::SnapSavePreset as u8,
                    vk,
                    flags: mods.to_flags_bits(),
                    x: 0,
                    y: 0,
                    delta: 0,
                }),
            };
        }
    }

    // (6) Screenshot hotkey over an elevated foreground window.
    if fg_elevated {
        if let Some(hk) = HotkeyBinding::from_packed_u32(state.shot_hotkey) {
            if vk == hk.vk {
                if is_up && state.hotkey_held {
                    state.hotkey_held = false;
                    return HelperNativeHookDecision::default();
                }
                if is_down
                    && !alttab_active
                    && mods.ctrl == hk.ctrl
                    && mods.alt == hk.alt
                    && mods.shift == hk.shift
                    && mods.win == hk.win
                {
                    if state.hotkey_held {
                        return HelperNativeHookDecision {
                            swallow: true,
                            action: None,
                        };
                    }
                    if state.shot_skip_fullscreen && probe_fg_fullscreen() {
                        return HelperNativeHookDecision::default();
                    }
                    state.hotkey_held = true;
                    state.swallowed_hotkey_vk = vk;
                    return HelperNativeHookDecision {
                        swallow: true,
                        action: Some(HelperRelayAction::TriggerScreenshot),
                    };
                }
            }
        }
    }

    HelperNativeHookDecision::default()
}

/// Convenience pure wrapper taking an explicit `fg_fullscreen: bool` (ideal for unit tests).
#[allow(clippy::too_many_arguments)]
pub fn decide_helper_key_stateful(
    state: &mut HelperKeyRelayState,
    msg: u32,
    vk: u16,
    flags: u32,
    fg_elevated: bool,
    mods: NativeModifiers,
    alttab_active: bool,
    fg_fullscreen: bool,
) -> HelperNativeHookDecision {
    decide_helper_key_with_fullscreen_probe(
        state,
        msg,
        vk,
        flags,
        fg_elevated,
        mods,
        alttab_active,
        || fg_fullscreen,
    )
}

/// Pure classifier determining whether a foreground window snapshot represents a fullscreen app/game
/// (aligned with `coordinator::classify_fullscreen_for_monitor` without cross-process IPC).
#[allow(clippy::too_many_arguments)]
pub fn classify_helper_fg_fullscreen(
    visible: bool,
    iconic: bool,
    zoomed: bool,
    class_name: &str,
    style: u32,
    win_rect: SnapRect,
    mon_rect: SnapRect,
    work_rect: SnapRect,
) -> bool {
    if !visible || iconic || mon_rect.w <= 0 || mon_rect.h <= 0 {
        return false;
    }
    if is_forbidden_snap_class(class_name)
        || class_name.eq_ignore_ascii_case("MultitaskingViewFrame")
    {
        return false;
    }

    let win_right = (win_rect.x as i64).saturating_add(win_rect.w as i64);
    let win_bottom = (win_rect.y as i64).saturating_add(win_rect.h as i64);
    let mon_right = (mon_rect.x as i64).saturating_add(mon_rect.w as i64);
    let mon_bottom = (mon_rect.y as i64).saturating_add(mon_rect.h as i64);
    let covers_monitor = (win_rect.x as i64) <= (mon_rect.x as i64)
        && (win_rect.y as i64) <= (mon_rect.y as i64)
        && win_right >= mon_right
        && win_bottom >= mon_bottom;
    if !covers_monitor {
        return false;
    }

    const WS_CAPTION_BITS: u32 = 0x00C0_0000;
    const WS_THICKFRAME_BIT: u32 = 0x0004_0000;
    let has_caption = (style & WS_CAPTION_BITS) == WS_CAPTION_BITS;
    let has_thickframe = (style & WS_THICKFRAME_BIT) != 0;
    if !has_caption && !has_thickframe {
        return true;
    }

    let has_reserved_appbar = work_rect.w > 0 && work_rect.h > 0 && work_rect != mon_rect;
    if class_name.eq_ignore_ascii_case("ApplicationFrameWindow") {
        return !zoomed || has_reserved_appbar;
    }

    has_reserved_appbar && covers_monitor
}

/// Non-blocking in-kernel `win32k` fullscreen probe invoked lazily ONLY when the exact
/// screenshot hotkey is pressed with `skip_fullscreen = true`.
/// Checks strictly `GetForegroundWindow()` (never background monitors in Z-order) and returns
/// `false` for Desktop/shell classes or windows owned by `exclude_pid` (when non-zero).
pub fn is_foreground_fullscreen_fast_excluding_pid(exclude_pid: u32) -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        if exclude_pid != 0 {
            let mut fg_pid = 0u32;
            GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            if fg_pid == exclude_pid {
                return false;
            }
        }
        let visible = IsWindowVisible(fg).as_bool();
        let iconic = IsIconic(fg).as_bool();
        if !visible || iconic {
            return false;
        }
        let zoomed = IsZoomed(fg).as_bool();
        // Zero-allocation stack class-name read (`M1`/`L5`: no heap String inside LL hook).
        let mut class_utf16 = [0u16; 128];
        let class_len = GetClassNameW(fg, &mut class_utf16).max(0) as usize;
        let mut class_ascii = [0u8; 128];
        let mut ascii_len = 0usize;
        for &u in &class_utf16[..class_len.min(128)] {
            class_ascii[ascii_len] = if u <= 0x7F { u as u8 } else { b'?' };
            ascii_len += 1;
        }
        let class_name = std::str::from_utf8(&class_ascii[..ascii_len]).unwrap_or("");
        let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
        let mut wr = RECT::default();
        if GetWindowRect(fg, &mut wr).is_err() {
            return false;
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }
        classify_helper_fg_fullscreen(
            visible,
            iconic,
            zoomed,
            class_name,
            style,
            rect_from_win32(wr),
            rect_from_win32(mi.rcMonitor),
            rect_from_win32(mi.rcWork),
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = exclude_pid;
        false
    }
}

fn is_foreground_fullscreen_fast() -> bool {
    is_foreground_fullscreen_fast_excluding_pid(0)
}

/// Helper-side `WH_KEYBOARD_LL` call-out wired into `elevated_helper.rs`.
/// Acts ONLY when `snap_mode != 0`, `fg_elevated == true`, or finishing a latched key-up.
/// Always passes `Ctrl+Alt+Shift+Esc`.
#[allow(clippy::too_many_arguments)]
pub fn decide_helper_key(
    msg: u32,
    vk: u16,
    flags: u32,
    fg_elevated: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
    win: bool,
    alttab_active: bool,
) -> HelperNativeHookDecision {
    let shot_session = check_helper_shot_session_active_with_ttl();
    // HIGH-1: Track swallowed physical modifiers ONLY while `HELPER_SHOT_SESSION_ACTIVE` is true
    // so missed key-UPs on Secure Desktop (`Win+L`, `Ctrl+Alt+Del`, UAC) never break hotkeys.
    if shot_session {
        update_helper_hook_modifier_state(msg, vk, flags);
    }

    let mut state = HelperKeyRelayState {
        snap_mode: HELPER_SNAP_MODE.load(Ordering::Acquire),
        shot_hotkey: HELPER_SHOT_HOTKEY.load(Ordering::Acquire),
        shot_session,
        shot_skip_fullscreen: HELPER_SHOT_SKIP_FULLSCREEN.load(Ordering::Acquire),
        swallowed_hotkey_vk: HELPER_LATCH_SWALLOW_HOTKEY_VK.load(Ordering::Acquire),
        hotkey_held: HELPER_HOTKEY_CURRENTLY_DOWN.load(Ordering::Acquire),
        swallowed_esc_up: HELPER_LATCH_SWALLOW_ESC_UP.load(Ordering::Acquire),
        swallowed_save_preset_up: HELPER_LATCH_SWALLOW_SAVE_PRESET_UP.load(Ordering::Acquire),
        shot_swallowed_downs: load_helper_shot_swallowed_downs(),
    };
    let prev_latched_vk = state.swallowed_hotkey_vk;
    let prev_held = state.hotkey_held;
    let prev_esc_up = state.swallowed_esc_up;
    let prev_save_preset_up = state.swallowed_save_preset_up;
    let prev_swallowed = state.shot_swallowed_downs;

    let mods = if shot_session {
        let hook_mods = current_helper_hook_modifiers();
        NativeModifiers {
            ctrl: ctrl || hook_mods.ctrl,
            alt: alt || hook_mods.alt,
            shift: shift || hook_mods.shift,
            win: win || hook_mods.win,
        }
    } else {
        NativeModifiers {
            ctrl,
            alt,
            shift,
            win,
        }
    };

    let decision = decide_helper_key_with_fullscreen_probe(
        &mut state,
        msg,
        vk,
        flags,
        fg_elevated,
        mods,
        alttab_active,
        is_foreground_fullscreen_fast,
    );

    if matches!(decision.action, Some(HelperRelayAction::EmergencyRestore)) {
        // HIGH-2: immediately release elevated helper capture state so keyboard over elevated
        // foreground is never trapped waiting for Medium-IL round-trip or TTL expiry.
        HELPER_SHOT_SESSION_ACTIVE.store(false, Ordering::Release);
        HELPER_SHOT_SESSION_STARTED_MS.store(0, Ordering::Release);
        HELPER_SNAP_MODE.store(SNAP_MODE_OFF, Ordering::Release);
        HELPER_HOOK_MODS_MASK.store(0, Ordering::Release);
        clear_helper_shot_swallowed_downs();
        HELPER_LATCH_SWALLOW_ESC_UP.store(false, Ordering::Release);
        HELPER_LATCH_SWALLOW_SAVE_PRESET_UP.store(false, Ordering::Release);
        return decision;
    }

    if state.swallowed_hotkey_vk != prev_latched_vk {
        HELPER_LATCH_SWALLOW_HOTKEY_VK.store(state.swallowed_hotkey_vk, Ordering::Release);
    }
    if state.hotkey_held != prev_held {
        HELPER_HOTKEY_CURRENTLY_DOWN.store(state.hotkey_held, Ordering::Release);
    }
    if state.swallowed_esc_up != prev_esc_up {
        HELPER_LATCH_SWALLOW_ESC_UP.store(state.swallowed_esc_up, Ordering::Release);
    }
    if state.swallowed_save_preset_up != prev_save_preset_up {
        HELPER_LATCH_SWALLOW_SAVE_PRESET_UP
            .store(state.swallowed_save_preset_up, Ordering::Release);
    }
    if state.shot_swallowed_downs != prev_swallowed {
        for (i, &w) in state.shot_swallowed_downs.words.iter().enumerate() {
            if w != prev_swallowed.words[i] {
                HELPER_SHOT_SWALLOWED_DOWNS[i].store(w, Ordering::Release);
            }
        }
    }
    decision
}

// ======================= WIN32 HELPER INTERNALS =======================

#[cfg(target_os = "windows")]
struct ScopedProcessHandle(HANDLE);

#[cfg(target_os = "windows")]
impl Drop for ScopedProcessHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

#[cfg(target_os = "windows")]
#[inline]
fn rect_from_win32(r: RECT) -> SnapRect {
    SnapRect {
        x: r.left,
        y: r.top,
        w: r.right.saturating_sub(r.left),
        h: r.bottom.saturating_sub(r.top),
    }
}

#[cfg(target_os = "windows")]
fn virtual_desktop_rect() -> SnapRect {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        SnapRect { x, y, w, h }
    }
}

#[cfg(target_os = "windows")]
unsafe fn read_window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = GetClassNameW(hwnd, &mut buf);
    if len > 0 {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    }
}

#[cfg(target_os = "windows")]
fn query_process_create_time(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let _guard = ScopedProcessHandle(handle);
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user).is_err() {
            return None;
        }
        let packed = ((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64);
        if packed == 0 {
            None
        } else {
            Some(packed)
        }
    }
}

#[cfg(target_os = "windows")]
fn probe_live_window(hwnd_raw: isize) -> SnapTargetProbe {
    if hwnd_raw == 0 {
        return SnapTargetProbe {
            hwnd: 0,
            is_window: false,
            is_root: false,
            is_visible: false,
            actual_pid: 0,
            actual_create_time: None,
            class_name: String::new(),
        };
    }
    unsafe {
        let h = HWND(hwnd_raw as *mut _);
        let is_window = IsWindow(h).as_bool();
        if !is_window {
            return SnapTargetProbe {
                hwnd: hwnd_raw,
                is_window: false,
                is_root: false,
                is_visible: false,
                actual_pid: 0,
                actual_create_time: None,
                class_name: String::new(),
            };
        }
        let is_root = GetAncestor(h, GA_ROOT) == h;
        let is_visible = IsWindowVisible(h).as_bool();
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let class_name = read_window_class_name(h);
        let actual_create_time = query_process_create_time(pid);
        SnapTargetProbe {
            hwnd: hwnd_raw,
            is_window,
            is_root,
            is_visible,
            actual_pid: pid,
            actual_create_time,
            class_name,
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn query_window_rects(hwnd: HWND) -> Result<(SnapRect, SnapRect), HelperError> {
    let mut outer_r = RECT::default();
    GetWindowRect(hwnd, &mut outer_r)
        .map_err(|e| HelperError::IoError(format!("GetWindowRect failed: {e}")))?;
    let outer = rect_from_win32(outer_r);

    let mut frame_r = RECT::default();
    let frame = if DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut frame_r as *mut RECT as *mut c_void,
        size_of::<RECT>() as u32,
    )
    .is_ok()
        && frame_r.right > frame_r.left
        && frame_r.bottom > frame_r.top
    {
        rect_from_win32(frame_r)
    } else {
        outer
    };
    Ok((outer, frame))
}

#[cfg(target_os = "windows")]
unsafe fn query_window_corner_pref(hwnd: HWND) -> Option<u32> {
    let mut pref = DWM_WINDOW_CORNER_PREFERENCE(0);
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &mut pref as *mut DWM_WINDOW_CORNER_PREFERENCE as *mut c_void,
        size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
    )
    .ok()?;
    let raw = pref.0 as u32;
    if is_valid_corner_pref(raw) {
        Some(raw)
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
unsafe fn set_window_corner_pref(hwnd: HWND, pref: u32) -> bool {
    if !is_valid_corner_pref(pref) {
        return false;
    }
    let val = DWM_WINDOW_CORNER_PREFERENCE(pref as i32);
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &val as *const DWM_WINDOW_CORNER_PREFERENCE as *const c_void,
        size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
    )
    .is_ok()
}

/// Validates a live Win32 target window against all `AD-11` / Blueprint §1.5 security invariants.
pub fn validate_snap_target(
    hwnd: isize,
    expected_pid: u32,
    expected_create_time: u64,
    protected: HelperProtectedPids,
    target_rect: Option<SnapRect>,
) -> Result<ValidatedSnapTarget, HelperError> {
    #[cfg(target_os = "windows")]
    {
        let probe = probe_live_window(hwnd);
        let rect_pair = target_rect.map(|r| (r, virtual_desktop_rect()));
        validate_snap_target_probe(
            &probe,
            expected_pid,
            expected_create_time,
            protected,
            rect_pair,
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (
            hwnd,
            expected_pid,
            expected_create_time,
            protected,
            target_rect,
        );
        Err(HelperError::HelperUnavailable(
            "Elevated Window Snap поддерживается только в Windows".to_string(),
        ))
    }
}

// ======================= CLOSED-ALLOW-LIST HELPER RPC HANDLERS =======================

/// Handles `HelperRpcRequest::QuerySnapTarget` strictly on the helper RPC worker thread
/// (NEVER inside an LL hook). Queries DWM extended/outer bounds, min track size via
/// `SendMessageTimeoutW(WM_GETMINMAXINFO, 30ms)`, cursor hit-test via
/// `SendMessageTimeoutW(WM_NCHITTEST, 25ms)`, corner pref, border thickness, and process creation time.
pub fn handle_query_snap_target(
    hwnd: isize,
    expected_pid: u32,
    protected: HelperProtectedPids,
) -> Result<SnapTargetInfo, HelperError> {
    let target = validate_snap_target(hwnd, expected_pid, 0, protected, None)?;

    #[cfg(target_os = "windows")]
    unsafe {
        let h = HWND(target.hwnd as *mut _);
        let (outer, frame) = query_window_rects(h)?;
        let zoomed = IsZoomed(h).as_bool();
        let iconic = IsIconic(h).as_bool();
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        let thick_frame = (style & WS_THICKFRAME.0) != 0;

        let mut border_raw: u32 = 1;
        let _ = DwmGetWindowAttribute(
            h,
            DWMWA_VISIBLE_FRAME_BORDER_THICKNESS,
            &mut border_raw as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        );
        let border_px = (border_raw as i32).clamp(0, 16);
        let corner_pref = query_window_corner_pref(h).unwrap_or(DWMWCP_DEFAULT_U32);

        // Query WM_GETMINMAXINFO with SMTO_ABORTIFHUNG (30ms) on the RPC worker thread.
        let mut mmi = MINMAXINFO::default();
        let mut mmi_res: usize = 0;
        let mmi_ok = SendMessageTimeoutW(
            h,
            WM_GETMINMAXINFO,
            WPARAM(0),
            LPARAM(&mut mmi as *mut MINMAXINFO as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            HELPER_MINMAXINFO_TIMEOUT_MS,
            Some(&mut mmi_res),
        )
        .0 != 0;
        let (min_w, min_h) = if mmi_ok && mmi.ptMinTrackSize.x > 0 && mmi.ptMinTrackSize.y > 0 {
            (
                (mmi.ptMinTrackSize.x - (outer.w - frame.w)).max(1),
                (mmi.ptMinTrackSize.y - (outer.h - frame.h)).max(1),
            )
        } else {
            (1, 1)
        };

        // Query WM_NCHITTEST at the current physical cursor position (25ms, SMTO_ABORTIFHUNG).
        let mut pt = POINT::default();
        let hit_test = if GetCursorPos(&mut pt).is_ok() {
            let packed_pt =
                ((pt.x as i16 as u16 as u32) | ((pt.y as i16 as u16 as u32) << 16)) as usize;
            let mut hit_res: usize = 0;
            let hit_ok = SendMessageTimeoutW(
                h,
                WM_NCHITTEST,
                WPARAM(0),
                LPARAM(packed_pt as isize),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                HELPER_NCHITTEST_TIMEOUT_MS,
                Some(&mut hit_res),
            )
            .0 != 0;
            if hit_ok {
                Some((hit_res as isize) as i32)
            } else {
                None
            }
        } else {
            None
        };

        Ok(SnapTargetInfo {
            frame,
            outer,
            min_w,
            min_h,
            border_px,
            corner_pref,
            zoomed,
            iconic,
            thick_frame,
            hit_test,
            create_time: target.create_time,
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = target;
        Err(HelperError::HelperUnavailable(
            "QuerySnapTarget поддерживается только в Windows".to_string(),
        ))
    }
}

/// Handles `HelperRpcRequest::SnapWindow`: validates target & rect, restores maximized windows
/// via `ShowWindowAsync(SW_RESTORE)` when requested, compensates DWM invisible borders, applies
/// `SetWindowPos(SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS)`, optionally squares corners
/// while recording the original preference for broken-pipe cleanup, and reads back `actual_frame`.
#[allow(clippy::too_many_arguments)]
pub fn handle_snap_window(
    hwnd: isize,
    expected_pid: u32,
    expected_create_time: u64,
    frame: SnapRect,
    restore_if_maximized: bool,
    square_corners: bool,
    protected: HelperProtectedPids,
) -> Result<SnapApplied, HelperError> {
    let target = validate_snap_target(
        hwnd,
        expected_pid,
        expected_create_time,
        protected,
        Some(frame),
    )?;

    #[cfg(target_os = "windows")]
    unsafe {
        let h = HWND(target.hwnd as *mut _);
        let mut restored_from_maximized = false;

        if restore_if_maximized && IsZoomed(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
            restored_from_maximized = true;
            // Give the target UI thread a tiny settle window (<= 20ms total) so DWM frame metrics
            // transition from maximized borders to normal borders before SetWindowPos.
            for _ in 0..4 {
                if !IsZoomed(h).as_bool() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            if !IsWindow(h).as_bool() {
                return Err(HelperError::InvalidRequest(
                    "Окно было закрыто во время восстановления из развёрнутого состояния"
                        .to_string(),
                ));
            }
        }

        let (current_outer, current_frame) = query_window_rects(h)?;
        let compensated = compute_compensated_outer_rect(frame, current_outer, current_frame);

        SetWindowPos(
            h,
            HWND::default(),
            compensated.x,
            compensated.y,
            compensated.w,
            compensated.h,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        )
        .map_err(|e| HelperError::IoError(format!("SetWindowPos failed: {e}")))?;

        if square_corners {
            let already_tracked = {
                let reg = helper_corner_registry()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                reg.contains_identity(target.hwnd, target.pid, target.create_time)
            };
            let orig_pref = if already_tracked {
                None
            } else {
                query_window_corner_pref(h)
            };
            if set_window_corner_pref(h, DWMWCP_DONOTROUND.0 as u32) {
                if let Some(pref) = orig_pref {
                    let mut reg = helper_corner_registry()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    reg.record(CornerEntry {
                        hwnd: target.hwnd,
                        expected_pid: target.pid,
                        expected_create_time: target.create_time,
                        pref,
                    });
                }
            }
        }

        let (_outer_after, actual_frame) = query_window_rects(h)?;
        Ok(SnapApplied {
            actual_frame,
            restored_from_maximized,
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (target, restore_if_maximized, square_corners);
        Err(HelperError::HelperUnavailable(
            "SnapWindow поддерживается только в Windows".to_string(),
        ))
    }
}

/// Restores a single validated `CornerEntry` if the live window still matches identity and is
/// currently squared (`DWMWCP_DONOTROUND`). Returns `Err(HelperError::SelfProtected)` if an
/// entry attempts to touch a protected PID or forbidden window class.
#[cfg(target_os = "windows")]
fn restore_single_corner_entry(
    entry: &CornerEntry,
    protected: Option<HelperProtectedPids>,
) -> Result<(), HelperError> {
    if !is_valid_corner_pref(entry.pref) {
        return Err(HelperError::InvalidRequest(format!(
            "Недопустимое значение DWM corner preference: {}",
            entry.pref
        )));
    }
    if entry.expected_pid == 0 {
        return Err(HelperError::InvalidRequest(
            "Отсутствует expectedPid для восстановления скругления окна".to_string(),
        ));
    }
    if let Some(p) = protected {
        validate_target_pid(entry.expected_pid, p.helper_pid, p.ui_pid, p.watchdog_pid)?;
    }

    let probe = probe_live_window(entry.hwnd);
    if !probe.is_window {
        return Ok(());
    }
    if is_forbidden_snap_class(&probe.class_name) {
        return Err(HelperError::SelfProtected(format!(
            "Системное или служебное окно '{}' защищено от изменения",
            probe.class_name
        )));
    }
    if let Some(p) = protected {
        validate_target_pid(probe.actual_pid, p.helper_pid, p.ui_pid, p.watchdog_pid)?;
    }
    if !probe.is_root || probe.actual_pid != entry.expected_pid {
        return Ok(());
    }
    if entry.expected_create_time != 0
        && probe.actual_create_time != Some(entry.expected_create_time)
    {
        return Ok(());
    }

    unsafe {
        let h = HWND(entry.hwnd as *mut _);
        if query_window_corner_pref(h) == Some(DWMWCP_DONOTROUND.0 as u32) {
            let _ = set_window_corner_pref(h, entry.pref);
        }
    }
    Ok(())
}

/// Handles `HelperRpcRequest::RestoreWindowCorners`: restores original
/// `DWMWA_WINDOW_CORNER_PREFERENCE` on validated windows (strictly when identity matches and
/// current pref is still `DWMWCP_DONOTROUND`) and removes them from the helper registry.
pub fn handle_restore_window_corners(
    entries: &[CornerEntry],
    protected: HelperProtectedPids,
) -> Result<(), HelperError> {
    if entries.len() > MAX_RESTORE_CORNERS_BATCH {
        return Err(HelperError::InvalidRequest(format!(
            "Слишком большой пакет RestoreWindowCorners: {} (максимум {MAX_RESTORE_CORNERS_BATCH})",
            entries.len()
        )));
    }
    for entry in entries {
        if !is_valid_corner_pref(entry.pref) {
            return Err(HelperError::InvalidRequest(format!(
                "Недопустимое значение DWM corner preference: {}",
                entry.pref
            )));
        }
        if entry.expected_pid == 0 {
            return Err(HelperError::InvalidRequest(
                "Отсутствует expectedPid в RestoreWindowCorners".to_string(),
            ));
        }
        validate_target_pid(
            entry.expected_pid,
            protected.helper_pid,
            protected.ui_pid,
            protected.watchdog_pid,
        )?;
    }

    #[cfg(target_os = "windows")]
    {
        // Restore every valid entry in the batch without `?`-short-circuiting on a single error (`L4`).
        let mut first_err: Option<HelperError> = None;
        for entry in entries {
            match restore_single_corner_entry(entry, Some(protected)) {
                Ok(()) => {
                    let mut reg = helper_corner_registry()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    reg.remove_hwnd(entry.hwnd);
                }
                Err(err) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                    }
                }
            }
        }
        if let Some(err) = first_err {
            return Err(err);
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let mut reg = helper_corner_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for entry in entries {
            reg.remove_hwnd(entry.hwnd);
        }
        Ok(())
    }
}

/// Handles `HelperRpcRequest::SetWindowPlacementSafe`: validates target and `PlacementDto`, then
/// applies `SetWindowPlacement` cleanly (with `WPF_ASYNCWINDOWPLACEMENT`) for undo on elevated windows.
pub fn handle_set_window_placement_safe(
    hwnd: isize,
    expected_pid: u32,
    expected_create_time: u64,
    placement: &PlacementDto,
    protected: HelperProtectedPids,
) -> Result<(), HelperError> {
    let target = validate_snap_target(
        hwnd,
        expected_pid,
        expected_create_time,
        protected,
        Some(placement.normal),
    )?;

    #[cfg(target_os = "windows")]
    {
        let safe_flags = validate_placement_dto(placement, virtual_desktop_rect())?;
        let allowed_mask =
            WPF_SETMINPOSITION.0 | WPF_RESTORETOMAXIMIZED.0 | WPF_ASYNCWINDOWPLACEMENT.0;
        let wp = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            flags: WINDOWPLACEMENT_FLAGS(
                (safe_flags & allowed_mask) | WPF_ASYNCWINDOWPLACEMENT.0,
            ),
            showCmd: placement.show_cmd,
            ptMinPosition: POINT {
                x: placement.min_pos.0,
                y: placement.min_pos.1,
            },
            ptMaxPosition: POINT {
                x: placement.max_pos.0,
                y: placement.max_pos.1,
            },
            rcNormalPosition: RECT {
                left: placement.normal.x,
                top: placement.normal.y,
                right: placement.normal.x.saturating_add(placement.normal.w),
                bottom: placement.normal.y.saturating_add(placement.normal.h),
            },
        };
        unsafe { SetWindowPlacement(HWND(target.hwnd as *mut _), &wp) }
            .map_err(|e| HelperError::IoError(format!("SetWindowPlacement failed: {e}")))?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (target, placement);
        Err(HelperError::HelperUnavailable(
            "SetWindowPlacementSafe поддерживается только в Windows".to_string(),
        ))
    }
}

/// Restores every window corner preference currently tracked by the helper process.
/// Invoked automatically on `ERROR_BROKEN_PIPE` / client disconnect / helper shutdown.
pub fn restore_all_helper_corners() {
    let drained = {
        let mut reg = helper_corner_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        reg.drain_all()
    };

    #[cfg(target_os = "windows")]
    {
        for entry in &drained {
            let _ = restore_single_corner_entry(entry, None);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = drained;
    }
}

// ======================= MEDIUM-SIDE TYPED CLIENT WRAPPER =======================

/// Typed Medium-IL facade over `HelperRuntime` for Wave-2 `snap-engine` (B1) and
/// `shot-engine` (B2) callers.
#[derive(Clone)]
pub struct SnapHelperClient {
    runtime: Arc<HelperRuntime>,
}

impl SnapHelperClient {
    pub fn new(runtime: Arc<HelperRuntime>) -> Self {
        Self { runtime }
    }

    pub fn runtime(&self) -> &Arc<HelperRuntime> {
        &self.runtime
    }

    pub fn status(&self) -> HelperStatusSnapshot {
        self.runtime.status()
    }

    pub fn is_ready(&self) -> bool {
        let st = self.runtime.status();
        st.connected && !st.version_mismatch
    }

    pub fn query_snap_target(
        &self,
        hwnd: isize,
        expected_pid: u32,
    ) -> Result<SnapTargetInfo, HelperError> {
        if hwnd == 0 || expected_pid == 0 {
            return Err(HelperError::InvalidRequest(
                "QuerySnapTarget требует ненулевые hwnd и expectedPid".to_string(),
            ));
        }
        self.runtime.query_snap_target(hwnd, expected_pid)
    }

    pub fn snap_window(
        &self,
        hwnd: isize,
        expected_pid: u32,
        expected_create_time: u64,
        frame: SnapRect,
        restore_if_maximized: bool,
        square_corners: bool,
    ) -> Result<SnapApplied, HelperError> {
        if hwnd == 0 || expected_pid == 0 || frame.w <= 0 || frame.h <= 0 {
            return Err(HelperError::InvalidRequest(
                "SnapWindow требует корректные hwnd, expectedPid и положительные размеры frame"
                    .to_string(),
            ));
        }
        self.runtime.snap_window(
            hwnd,
            expected_pid,
            expected_create_time,
            frame,
            restore_if_maximized,
            square_corners,
        )
    }

    pub fn restore_window_corners(&self, entries: Vec<CornerEntry>) -> Result<(), HelperError> {
        if entries.is_empty() {
            return Ok(());
        }
        self.runtime.restore_window_corners(entries)
    }

    pub fn set_window_placement_safe(
        &self,
        hwnd: isize,
        expected_pid: u32,
        expected_create_time: u64,
        placement: PlacementDto,
    ) -> Result<(), HelperError> {
        if hwnd == 0
            || expected_pid == 0
            || placement.normal.w <= 0
            || placement.normal.h <= 0
        {
            return Err(HelperError::InvalidRequest(
                "SetWindowPlacementSafe требует корректные hwnd, expectedPid и placement.normal"
                    .to_string(),
            ));
        }
        self.runtime
            .set_window_placement_safe(hwnd, expected_pid, expected_create_time, placement)
    }

    /// Synchronizes all 4 Native Tools helper hook-relay fields in a single coalesced RPC.
    pub fn sync_tools_relay_state(
        &self,
        snap_mode: u8,
        screenshot_hotkey: u32,
        screenshot_session_active: bool,
        screenshot_skip_fullscreen: bool,
    ) {
        DESIRED_HELPER_SNAP_MODE.store(snap_mode, Ordering::Release);
        self.runtime.sync_tools_hook_relay(
            snap_mode,
            screenshot_hotkey,
            screenshot_session_active,
            screenshot_skip_fullscreen,
        );
    }

    /// Alias preserving W0 method name (`sync_tools_hook_relay` == `sync_tools_relay_state`).
    pub fn sync_tools_hook_relay(
        &self,
        snap_mode: u8,
        screenshot_hotkey: u32,
        screenshot_session_active: bool,
        screenshot_skip_fullscreen: bool,
    ) {
        self.sync_tools_relay_state(
            snap_mode,
            screenshot_hotkey,
            screenshot_session_active,
            screenshot_skip_fullscreen,
        );
    }

    /// Convenience helper for `snap-engine` (B1): updates only the helper's `snap_mode` while
    /// preserving the current Screenshots relay atomics (read under lock) via the non-blocking
    /// coalesced relay worker (`M2`).
    pub fn sync_elevated_snap_mode(&self, snap_mode: u8) {
        DESIRED_HELPER_SNAP_MODE.store(snap_mode, Ordering::Release);
        self.runtime
            .sync_tools_hook_relay_coalesced(Some(snap_mode), true);
    }

    /// Convenience helper for `shot-engine` (B2): pushes the current `native_input` Screenshots
    /// relay atomics (read under lock) to the helper via the non-blocking coalesced relay worker (`M2`).
    pub fn sync_screenshot_relay_from_atomics(&self) {
        self.runtime.sync_tools_hook_relay_coalesced(None, true);
    }
}

// ======================= COMPREHENSIVE UNIT TESTS =======================

/// Process-wide test lock serializing unit tests across `elevated_snap` and `elevated_helper`
/// that mutate the global `HELPER_*` relay tool atomics (`reset_helper_relay_tools_state`,
/// `set_helper_relay_tools_state*`, and `ElevatedRelayHooks::disable_relay`).
#[cfg(test)]
pub(crate) static HELPER_RELAY_TOOLS_TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_input::{
        MSG_LBUTTONUP, MSG_MBUTTONDOWN, MSG_MBUTTONUP, MSG_MOUSEMOVE, MSG_MOUSEWHEEL,
        MSG_RBUTTONDOWN, MSG_RBUTTONUP, NATIVE_FLAG_CTRL, NATIVE_FLAG_SHIFT, SNAP_MODE_ARMED,
    };

    const VK_HOME: u16 = 0x24;
    const VK_PRINTSCREEN: u16 = 0x2C;
    const VK_S: u16 = 0x53;
    const VK_A: u16 = 0x41;

    fn sample_protected() -> HelperProtectedPids {
        HelperProtectedPids {
            helper_pid: 1000,
            ui_pid: 2000,
            watchdog_pid: 3000,
        }
    }

    fn sample_vd() -> SnapRect {
        SnapRect {
            x: -1440,
            y: 0,
            w: 5280,
            h: 2560,
        }
    }

    fn valid_probe() -> SnapTargetProbe {
        SnapTargetProbe {
            hwnd: 0x000A_1234,
            is_window: true,
            is_root: true,
            is_visible: true,
            actual_pid: 4242,
            actual_create_time: Some(133_700_000_000_000_000),
            class_name: "Chrome_WidgetWin_1".to_string(),
        }
    }

    // ---- 1. Pure Validation Tests ----

    #[test]
    fn validate_probe_accepts_valid_target_and_rect() {
        let probe = valid_probe();
        let target_rect = SnapRect {
            x: -1440,
            y: 0,
            w: 1440,
            h: 1280,
        };
        let res = validate_snap_target_probe(
            &probe,
            4242,
            133_700_000_000_000_000,
            sample_protected(),
            Some((target_rect, sample_vd())),
        )
        .expect("valid target must succeed");
        assert_eq!(
            res,
            ValidatedSnapTarget {
                hwnd: 0x000A_1234,
                pid: 4242,
                create_time: 133_700_000_000_000_000,
            }
        );

        // expected_create_time == 0 is allowed for QuerySnapTarget initial discovery.
        let res_query =
            validate_snap_target_probe(&probe, 4242, 0, sample_protected(), None).expect("query");
        assert_eq!(res_query.create_time, 133_700_000_000_000_000);
    }

    #[test]
    fn validate_probe_rejects_null_dead_child_and_invisible_windows() {
        let base = valid_probe();

        let mut null_hwnd = base.clone();
        null_hwnd.hwnd = 0;
        assert!(matches!(
            validate_snap_target_probe(&null_hwnd, 4242, 0, sample_protected(), None),
            Err(HelperError::InvalidRequest(_))
        ));

        let mut dead = base.clone();
        dead.is_window = false;
        assert!(matches!(
            validate_snap_target_probe(&dead, 4242, 0, sample_protected(), None),
            Err(HelperError::InvalidRequest(_))
        ));

        let mut child = base.clone();
        child.is_root = false;
        assert!(matches!(
            validate_snap_target_probe(&child, 4242, 0, sample_protected(), None),
            Err(HelperError::InvalidRequest(_))
        ));

        let mut hidden = base.clone();
        hidden.is_visible = false;
        assert!(matches!(
            validate_snap_target_probe(&hidden, 4242, 0, sample_protected(), None),
            Err(HelperError::InvalidRequest(_))
        ));
    }

    #[test]
    fn validate_probe_rejects_self_ui_watchdog_kernel_and_mismatched_pids() {
        let protected = sample_protected();
        for forbidden_pid in [4u32, protected.helper_pid, protected.ui_pid, protected.watchdog_pid] {
            let mut probe = valid_probe();
            probe.actual_pid = forbidden_pid;
            assert!(
                matches!(
                    validate_snap_target_probe(&probe, forbidden_pid, 0, protected, None),
                    Err(HelperError::SelfProtected(_))
                ),
                "protected PID {forbidden_pid} must be rejected with SelfProtected"
            );
        }

        // PID 0 (actual or expected) rejected as InvalidRequest
        let mut zero_actual = valid_probe();
        zero_actual.actual_pid = 0;
        assert!(matches!(
            validate_snap_target_probe(&zero_actual, 4242, 0, protected, None),
            Err(HelperError::InvalidRequest(_))
        ));
        assert!(matches!(
            validate_snap_target_probe(&valid_probe(), 0, 0, protected, None),
            Err(HelperError::InvalidRequest(_))
        ));

        // PID mismatch rejected
        assert!(matches!(
            validate_snap_target_probe(&valid_probe(), 9999, 0, protected, None),
            Err(HelperError::InvalidRequest(_))
        ));
    }

    #[test]
    fn validate_probe_rejects_shell_and_prismbar_overlay_classes() {
        let protected = sample_protected();
        let forbidden_cases = [
            "Shell_TrayWnd",
            "shell_traywnd",
            "Shell_SecondaryTrayWnd",
            "Progman",
            "WorkerW",
            "PrismBar.SnapOverlay",
            "PrismBar.ShotOverlay",
            "PrismBar.ShotChip",
            "PrismBar.ToolsMsg",
            "prismbar.snapoverlay",
        ];
        for cls in forbidden_cases {
            let mut probe = valid_probe();
            probe.class_name = cls.to_string();
            assert!(
                is_forbidden_snap_class(cls),
                "class {cls} must be classified as forbidden"
            );
            assert!(
                matches!(
                    validate_snap_target_probe(&probe, 4242, 0, protected, None),
                    Err(HelperError::SelfProtected(_))
                ),
                "class {cls} must be rejected with SelfProtected"
            );
        }
    }

    #[test]
    fn validate_probe_enforces_creation_time_anti_hwnd_reuse_guard() {
        let protected = sample_protected();
        let probe = valid_probe();

        // Mismatched creation time -> reject
        assert!(matches!(
            validate_snap_target_probe(&probe, 4242, 999_999_999, protected, None),
            Err(HelperError::InvalidRequest(_))
        ));

        // Unreadable creation time when caller supplied an expected_create_time -> reject
        let mut missing_ct = probe.clone();
        missing_ct.actual_create_time = None;
        assert!(matches!(
            validate_snap_target_probe(
                &missing_ct,
                4242,
                133_700_000_000_000_000,
                protected,
                None
            ),
            Err(HelperError::InvalidRequest(_))
        ));
    }

    #[test]
    fn validate_snap_rect_rejects_zero_negative_and_oversized_rects() {
        let vd = sample_vd(); // (-1440, 0, 5280, 2560) -> max 4x = 21120 x 10240

        // Valid multi-monitor negative coordinate rect
        assert!(validate_snap_rect(
            SnapRect {
                x: -1440,
                y: 0,
                w: 1440,
                h: 2560,
            },
            vd
        )
        .is_ok());

        // Zero / negative dimensions
        for bad in [
            SnapRect { x: 0, y: 0, w: 0, h: 500 },
            SnapRect { x: 0, y: 0, w: 500, h: 0 },
            SnapRect { x: 0, y: 0, w: -100, h: 500 },
            SnapRect { x: 0, y: 0, w: 500, h: -1 },
            // Oversized (> 4x virtual desktop)
            SnapRect { x: 0, y: 0, w: 5280 * 4 + 1, h: 1000 },
            SnapRect { x: 0, y: 0, w: 1000, h: 2560 * 4 + 1 },
            // Wildly out-of-bounds coordinates
            SnapRect { x: 500_000, y: 0, w: 800, h: 600 },
            SnapRect { x: 0, y: -500_000, w: 800, h: 600 },
            SnapRect { x: i32::MAX - 10, y: 0, w: 100, h: 100 },
        ] {
            assert!(
                matches!(validate_snap_rect(bad, vd), Err(HelperError::InvalidRequest(_))),
                "rect {bad:?} must be rejected"
            );
        }
    }

    #[test]
    fn validate_placement_dto_filters_show_cmd_and_forces_async_flag() {
        let vd = sample_vd();
        let good = PlacementDto {
            show_cmd: 1, // SW_SHOWNORMAL
            normal: SnapRect {
                x: 100,
                y: 50,
                w: 1200,
                h: 900,
            },
            min_pos: (-1, -1),
            max_pos: (-1, -1),
            flags: 0x02 | 0xFF00, // WPF_RESTORETOMAXIMIZED + stray high bits
        };
        let sanitized = validate_placement_dto(&good, vd).expect("valid placement");
        assert_eq!(sanitized, 0x02 | WPF_ASYNCWINDOWPLACEMENT_U32);

        // SW_HIDE (0) and unknown show_cmd rejected
        for bad_cmd in [0u32, 10, 99] {
            let mut bad = good;
            bad.show_cmd = bad_cmd;
            assert!(matches!(
                validate_placement_dto(&bad, vd),
                Err(HelperError::InvalidRequest(_))
            ));
        }

        // Invalid normal rect rejected
        let mut bad_rect = good;
        bad_rect.normal.w = 0;
        assert!(matches!(
            validate_placement_dto(&bad_rect, vd),
            Err(HelperError::InvalidRequest(_))
        ));
    }

    #[test]
    fn compensated_outer_rect_accounts_for_dwm_invisible_borders() {
        // Typical Win11 window with 7px left/right/bottom shadow and 0px top shadow
        let current_outer = SnapRect {
            x: 93,
            y: 50,
            w: 1014,
            h: 807,
        };
        let current_frame = SnapRect {
            x: 100,
            y: 50,
            w: 1000,
            h: 800,
        };
        let target_frame = SnapRect {
            x: -1440,
            y: 0,
            w: 1440,
            h: 1280,
        };
        let compensated =
            compute_compensated_outer_rect(target_frame, current_outer, current_frame);
        assert_eq!(
            compensated,
            SnapRect {
                x: -1447,
                y: 0,
                w: 1454,
                h: 1287,
            }
        );

        // Borderless window (outer == frame) leaves target unchanged
        let borderless =
            compute_compensated_outer_rect(target_frame, current_frame, current_frame);
        assert_eq!(borderless, target_frame);
    }

    // ---- 2. Pure Helper Hook Decision Table Tests ----

    #[test]
    fn helper_key_medium_foreground_always_passes_when_snap_off() {
        let hk = HotkeyBinding {
            vk: VK_HOME,
            ctrl: false,
            alt: false,
            shift: false,
            win: false,
        }
        .to_packed_u32();
        let mut s = HelperKeyRelayState {
            snap_mode: SNAP_MODE_OFF,
            shot_hotkey: hk,
            shot_session: true,
            shot_skip_fullscreen: false,
            ..Default::default()
        };

        // Even with shot_session=true and matching hotkey, medium fg MUST Pass to Medium hook!
        for (msg, vk) in [
            (MSG_KEYDOWN, VK_HOME),
            (MSG_KEYDOWN, VK_ESCAPE_CODE),
            (MSG_KEYDOWN, VK_A),
            (MSG_KEYUP, VK_A),
        ] {
            let dec = decide_helper_key_stateful(
                &mut s,
                msg,
                vk,
                0,
                false, // medium foreground!
                NativeModifiers::default(),
                false,
                false,
            );
            assert_eq!(dec, HelperNativeHookDecision::default());
        }
    }

    #[test]
    fn helper_key_elevated_fg_hotkey_triggers_screenshot_with_repeat_and_up_latch() {
        let hk = HotkeyBinding {
            vk: VK_S,
            ctrl: true,
            alt: false,
            shift: true,
            win: false,
        }
        .to_packed_u32();
        let mut s = HelperKeyRelayState {
            shot_hotkey: hk,
            shot_skip_fullscreen: true,
            ..Default::default()
        };
        let mods_cs = NativeModifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };

        // Wrong modifiers -> Pass
        assert_eq!(
            decide_helper_key_stateful(
                &mut s,
                MSG_KEYDOWN,
                VK_S,
                0,
                true,
                NativeModifiers::default(),
                false,
                false,
            ),
            HelperNativeHookDecision::default()
        );

        // During Alt+Tab -> Pass
        assert_eq!(
            decide_helper_key_stateful(&mut s, MSG_KEYDOWN, VK_S, 0, true, mods_cs, true, false),
            HelperNativeHookDecision::default()
        );

        // Fullscreen + skip_fullscreen=true -> Pass
        assert_eq!(
            decide_helper_key_stateful(&mut s, MSG_KEYDOWN, VK_S, 0, true, mods_cs, false, true),
            HelperNativeHookDecision::default()
        );

        // Normal elevated fg -> Swallow + TriggerScreenshot
        let down =
            decide_helper_key_stateful(&mut s, MSG_KEYDOWN, VK_S, 0, true, mods_cs, false, false);
        assert_eq!(
            down,
            HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::TriggerScreenshot),
            }
        );

        // Auto-repeat while held -> Swallow without double trigger
        let repeat =
            decide_helper_key_stateful(&mut s, MSG_KEYDOWN, VK_S, 0, true, mods_cs, false, false);
        assert_eq!(
            repeat,
            HelperNativeHookDecision {
                swallow: true,
                action: None,
            }
        );

        // Key-up swallowed & clears latch (even if fg_elevated already changed!)
        let up =
            decide_helper_key_stateful(&mut s, MSG_KEYUP, VK_S, 0, false, mods_cs, false, false);
        assert_eq!(
            up,
            HelperNativeHookDecision {
                swallow: true,
                action: None,
            }
        );
        assert_eq!(s.swallowed_hotkey_vk, 0);
        assert!(!s.hotkey_held);

        // With skip_fullscreen=false, fullscreen still triggers!
        s.shot_skip_fullscreen = false;
        let fs_allowed =
            decide_helper_key_stateful(&mut s, MSG_KEYDOWN, VK_S, 0, true, mods_cs, false, true);
        assert_eq!(
            fs_allowed,
            HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::TriggerScreenshot),
            }
        );
    }

    #[test]
    fn helper_key_elevated_fg_shot_session_swallows_and_relays_native_input() {
        let mut s = HelperKeyRelayState {
            shot_session: true,
            ..Default::default()
        };
        let mods = NativeModifiers {
            ctrl: true,
            shift: true,
            ..Default::default()
        };

        let down =
            decide_helper_key_stateful(&mut s, MSG_KEYDOWN, VK_A, 0, true, mods, false, false);
        assert_eq!(
            down,
            HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::NativeInput {
                    kind: NativeInputKind::ShotKey as u8,
                    vk: VK_A,
                    flags: NATIVE_FLAG_CTRL | NATIVE_FLAG_SHIFT,
                    x: 0,
                    y: 0,
                    delta: 0,
                }),
            }
        );

        let up = decide_helper_key_stateful(&mut s, MSG_KEYUP, VK_A, 0, true, mods, false, false);
        assert_eq!(
            up,
            HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::NativeInput {
                    kind: NativeInputKind::ShotKey as u8,
                    vk: VK_A,
                    flags: NATIVE_FLAG_CTRL | NATIVE_FLAG_SHIFT | NATIVE_FLAG_KEY_UP,
                    x: 0,
                    y: 0,
                    delta: 0,
                }),
            }
        );

        // Injected keys always Pass
        let injected = decide_helper_key_stateful(
            &mut s,
            MSG_KEYDOWN,
            VK_A,
            LLKHF_INJECTED_MASK,
            true,
            mods,
            false,
            false,
        );
        assert_eq!(injected, HelperNativeHookDecision::default());
    }

    #[test]
    fn helper_key_snap_preview_esc_and_emergency_combo_always_pass() {
        let emergency_mods = NativeModifiers {
            ctrl: true,
            alt: true,
            shift: true,
            win: false,
        };

        // 1. Ctrl+Alt+Shift+Esc MUST Pass (`swallow == false`) in EVERY active state; on key-DOWN
        // while `shot_session || snap_mode != OFF`, it clears active session state and relays
        // `EmergencyRestore` (`HIGH-2`).
        for shot_session in [false, true] {
            for snap_mode in [SNAP_MODE_OFF, SNAP_MODE_ARMED, SNAP_MODE_PREVIEW] {
                for fg_elevated in [false, true] {
                    for msg in [MSG_KEYDOWN, MSG_KEYUP, MSG_SYSKEYDOWN, MSG_SYSKEYUP] {
                        let mut s = HelperKeyRelayState {
                            snap_mode,
                            shot_session,
                            shot_hotkey: HotkeyBinding {
                                vk: VK_PRINTSCREEN,
                                ..Default::default()
                            }
                            .to_packed_u32(),
                            swallowed_esc_up: true,
                            ..Default::default()
                        };
                        let dec = decide_helper_key_stateful(
                            &mut s,
                            msg,
                            VK_ESCAPE_CODE,
                            0,
                            fg_elevated,
                            emergency_mods,
                            false,
                            false,
                        );
                        let active = shot_session || snap_mode != SNAP_MODE_OFF;
                        let is_down = msg == MSG_KEYDOWN || msg == MSG_SYSKEYDOWN;
                        assert!(
                            !dec.swallow,
                            "Ctrl+Alt+Shift+Esc must NEVER swallow (shot={shot_session}, snap={snap_mode}, elev={fg_elevated}, msg={msg:#x})"
                        );
                        if active && is_down {
                            assert_eq!(dec.action, Some(HelperRelayAction::EmergencyRestore));
                            assert!(!s.shot_session);
                            assert_eq!(s.snap_mode, SNAP_MODE_OFF);
                        } else {
                            assert_eq!(dec.action, None);
                        }
                    }
                }
            }
        }

        // 2. snap_mode=2 (PREVIEW) plain Esc -> Swallow + NativeInput(SnapEsc) + latch Esc up
        let mut s = HelperKeyRelayState {
            snap_mode: SNAP_MODE_PREVIEW,
            ..Default::default()
        };
        let esc_down = decide_helper_key_stateful(
            &mut s,
            MSG_KEYDOWN,
            VK_ESCAPE_CODE,
            0,
            false, // works even if fg_elevated momentarily flickers because HELPER_SNAP_MODE==2 is exclusive to elevated drag
            NativeModifiers::default(),
            false,
            false,
        );
        assert_eq!(
            esc_down,
            HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::NativeInput {
                    kind: NativeInputKind::SnapEsc as u8,
                    vk: VK_ESCAPE_CODE,
                    flags: 0,
                    x: 0,
                    y: 0,
                    delta: 0,
                }),
            }
        );
        assert!(s.swallowed_esc_up);

        // Even after preview exits (snap_mode -> 1), matching Esc up is still swallowed cleanly.
        s.snap_mode = SNAP_MODE_ARMED;
        let esc_up = decide_helper_key_stateful(
            &mut s,
            MSG_KEYUP,
            VK_ESCAPE_CODE,
            0,
            false,
            NativeModifiers::default(),
            false,
            false,
        );
        assert_eq!(
            esc_up,
            HelperNativeHookDecision {
                swallow: true,
                action: None,
            }
        );
        assert!(!s.swallowed_esc_up);
    }

    #[test]
    fn helper_mouse_snap_armed_preview_and_shot_session_matrix() {
        // snap_mode = 0 & shot_session = false -> everything Pass
        let mut s = HelperMouseRelayState::default();
        for msg in [
            MSG_MOUSEMOVE,
            MSG_RBUTTONDOWN,
            MSG_RBUTTONUP,
            MSG_MBUTTONDOWN,
            MSG_MBUTTONUP,
            MSG_MOUSEWHEEL,
            MSG_LBUTTONUP,
        ] {
            assert_eq!(
                decide_helper_mouse_stateful(&mut s, msg, 100, 200, 120, false),
                HelperNativeHookDecision::default()
            );
        }

        // snap_mode = 1 (ARMED): RMB down -> Swallow + NativeInput(SnapRightDown), LBUTTONUP -> Pass + SnapLeftUp; MMB/Wheel -> Pass
        s.snap_mode = SNAP_MODE_ARMED;
        assert_eq!(
            decide_helper_mouse_stateful(&mut s, MSG_MOUSEWHEEL, 10, 20, 120, false),
            HelperNativeHookDecision::default()
        );
        assert_eq!(
            decide_helper_mouse_stateful(&mut s, MSG_MBUTTONDOWN, 10, 20, 0, false),
            HelperNativeHookDecision::default()
        );
        assert_eq!(
            decide_helper_mouse_stateful(&mut s, MSG_RBUTTONDOWN, 300, 400, 0, false),
            HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::NativeInput {
                    kind: NativeInputKind::SnapRightDown as u8,
                    vk: 0,
                    flags: 0,
                    x: 300,
                    y: 400,
                    delta: 0,
                }),
            }
        );
        assert!(s.swallow_rbutton_up);
        assert_eq!(
            decide_helper_mouse_stateful(&mut s, MSG_LBUTTONUP, 310, 410, 0, false),
            HelperNativeHookDecision {
                swallow: false,
                action: Some(HelperRelayAction::NativeInput {
                    kind: NativeInputKind::SnapLeftUp as u8,
                    vk: 0,
                    flags: 0,
                    x: 310,
                    y: 410,
                    delta: 0,
                }),
            }
        );
        // Transition to disarmed still swallows latched RBUTTONUP
        s.snap_mode = SNAP_MODE_OFF;
        assert_eq!(
            decide_helper_mouse_stateful(&mut s, MSG_RBUTTONUP, 300, 400, 0, false),
            HelperNativeHookDecision {
                swallow: true,
                action: None,
            }
        );
        assert!(!s.swallow_rbutton_up);

        // snap_mode = 2 (PREVIEW): Wheel + MMB -> Swallow + NativeInput
        s.snap_mode = SNAP_MODE_PREVIEW;
        assert_eq!(
            decide_helper_mouse_stateful(&mut s, MSG_MOUSEWHEEL, 500, 600, -120, false),
            HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::NativeInput {
                    kind: NativeInputKind::SnapWheel as u8,
                    vk: 0,
                    flags: 0,
                    x: 500,
                    y: 600,
                    delta: -120,
                }),
            }
        );
        assert_eq!(
            decide_helper_mouse_stateful(&mut s, MSG_MBUTTONDOWN, 510, 610, 0, false),
            HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::NativeInput {
                    kind: NativeInputKind::SnapMiddleDown as u8,
                    vk: 0,
                    flags: 0,
                    x: 510,
                    y: 610,
                    delta: 0,
                }),
            }
        );
        assert_eq!(
            decide_helper_mouse_stateful(&mut s, MSG_MBUTTONUP, 510, 610, 0, false),
            HelperNativeHookDecision {
                swallow: true,
                action: None,
            }
        );
        // Injected mouse events always Pass
        assert_eq!(
            decide_helper_mouse_stateful(&mut s, MSG_MOUSEWHEEL, 500, 600, 120, true),
            HelperNativeHookDecision::default()
        );

        // shot_session = true: Wheel -> Swallow + ShotWheel; clicks -> Pass (overlay receives clicks)
        let mut shot_s = HelperMouseRelayState {
            shot_session: true,
            ..Default::default()
        };
        assert_eq!(
            decide_helper_mouse_stateful(&mut shot_s, MSG_MOUSEWHEEL, 700, 800, 120, false),
            HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::NativeInput {
                    kind: NativeInputKind::ShotWheel as u8,
                    vk: 0,
                    flags: 0,
                    x: 700,
                    y: 800,
                    delta: 120,
                }),
            }
        );
        assert_eq!(
            decide_helper_mouse_stateful(&mut shot_s, MSG_RBUTTONDOWN, 700, 800, 0, false),
            HelperNativeHookDecision::default()
        );
    }

    #[test]
    fn atomic_helper_hook_entrypoints_preserve_latches_and_reset_cleanly() {
        let _guard = HELPER_RELAY_TOOLS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_helper_relay_tools_state();
        assert!(!has_active_helper_tools_relay());
        assert!(!has_active_helper_mouse_tools_relay());

        // Arm elevated snap -> RMB down latches RBUTTONUP -> disarm -> RBUTTONUP still active & swallowed
        set_helper_relay_tools_state(SNAP_MODE_ARMED, 0, false, true);
        assert!(has_active_helper_tools_relay());
        assert!(has_active_helper_mouse_tools_relay());
        let r_down = decide_helper_mouse(MSG_RBUTTONDOWN, 120, 240, 0, false);
        assert!(r_down.swallow);
        assert!(matches!(
            r_down.action,
            Some(HelperRelayAction::NativeInput { kind: 1, .. })
        ));

        set_helper_relay_tools_state(SNAP_MODE_OFF, 0, false, true);
        assert!(has_active_helper_mouse_tools_relay());
        let r_up = decide_helper_mouse(MSG_RBUTTONUP, 120, 240, 0, false);
        assert_eq!(
            r_up,
            HelperNativeHookDecision {
                swallow: true,
                action: None,
            }
        );
        assert!(!has_active_helper_mouse_tools_relay());

        // Screenshot hotkey down -> session enabled before key-up -> key-up still swallowed by hotkey latch
        let home_hk = HotkeyBinding::default().to_packed_u32();
        set_helper_relay_tools_state(SNAP_MODE_OFF, home_hk, false, false);
        let hk_down = decide_helper_key(
            MSG_KEYDOWN,
            VK_HOME,
            0,
            true,
            false,
            false,
            false,
            false,
            false,
        );
        assert_eq!(
            hk_down,
            HelperNativeHookDecision {
                swallow: true,
                action: Some(HelperRelayAction::TriggerScreenshot),
            }
        );
        set_helper_relay_tools_state(SNAP_MODE_OFF, home_hk, true, false);
        let hk_up = decide_helper_key(
            MSG_KEYUP,
            VK_HOME,
            0,
            true,
            false,
            false,
            false,
            false,
            false,
        );
        assert_eq!(
            hk_up,
            HelperNativeHookDecision {
                swallow: true,
                action: None,
            }
        );

        reset_helper_relay_tools_state();
        assert!(!has_active_helper_tools_relay());
        assert!(!has_active_helper_mouse_tools_relay());
    }

    #[test]
    fn classify_helper_fg_fullscreen_handles_borderless_maximized_uwp_and_shell() {
        let mon = SnapRect {
            x: 0,
            y: 0,
            w: 3840,
            h: 2160,
        };
        let work_with_bar = SnapRect {
            x: 0,
            y: 0,
            w: 3840,
            h: 2108,
        };
        const WS_CAPTION_BITS: u32 = 0x00C0_0000;
        const WS_THICKFRAME_BIT: u32 = 0x0004_0000;

        // Borderless fullscreen game -> true
        assert!(classify_helper_fg_fullscreen(
            true,
            false,
            false,
            "UnrealWindow",
            0x8000_0000, // WS_POPUP
            mon,
            mon,
            work_with_bar
        ));

        // Desktop Progman/WorkerW -> false
        assert!(!classify_helper_fg_fullscreen(
            true,
            false,
            false,
            "Progman",
            0x8000_0000,
            mon,
            mon,
            work_with_bar
        ));

        // Normal maximized window stopping at work area -> false
        assert!(!classify_helper_fg_fullscreen(
            true,
            false,
            true,
            "Chrome_WidgetWin_1",
            WS_CAPTION_BITS | WS_THICKFRAME_BIT,
            work_with_bar,
            mon,
            work_with_bar
        ));

        // Secondary monitor maximized normal window (work == mon) with caption -> false
        assert!(!classify_helper_fg_fullscreen(
            true,
            false,
            true,
            "Chrome_WidgetWin_1",
            WS_CAPTION_BITS | WS_THICKFRAME_BIT,
            mon,
            mon,
            mon
        ));

        // UWP ApplicationFrameWindow in fullscreen covering past AppBar -> true
        assert!(classify_helper_fg_fullscreen(
            true,
            false,
            true,
            "ApplicationFrameWindow",
            WS_CAPTION_BITS | WS_THICKFRAME_BIT,
            mon,
            mon,
            work_with_bar
        ));
    }

    // ---- 3. Corner Registry Deduplication & Cleanup Tests ----

    #[test]
    fn corner_registry_deduplicates_preserves_original_pref_and_drains_cleanly() {
        let mut reg = HelperCornerRegistry::default();
        assert!(reg.is_empty());

        // Invalid entries ignored
        assert!(!reg.record(CornerEntry {
            hwnd: 0,
            expected_pid: 100,
            expected_create_time: 1,
            pref: DWMWCP_ROUND_U32,
        }));
        assert!(!reg.record(CornerEntry {
            hwnd: 0x100,
            expected_pid: 0,
            expected_create_time: 1,
            pref: DWMWCP_ROUND_U32,
        }));
        assert!(!reg.record(CornerEntry {
            hwnd: 0x100,
            expected_pid: 100,
            expected_create_time: 1,
            pref: 99,
        }));
        assert!(reg.is_empty());

        // First square stores original pref (DWMWCP_ROUND)
        assert!(reg.record(CornerEntry {
            hwnd: 0x100,
            expected_pid: 500,
            expected_create_time: 1111,
            pref: DWMWCP_ROUND_U32,
        }));
        assert_eq!(reg.len(), 1);
        assert!(reg.contains_identity(0x100, 500, 1111));

        // Re-snapping same window MUST NOT overwrite original pref with DWMWCP_DONOTROUND
        assert!(!reg.record(CornerEntry {
            hwnd: 0x100,
            expected_pid: 500,
            expected_create_time: 1111,
            pref: DWMWCP_DONOTROUND_U32,
        }));
        assert_eq!(reg.len(), 1);
        assert_eq!(reg.entries()[0].pref, DWMWCP_ROUND_U32);

        // Reused HWND with new identity replaces stale entry
        assert!(reg.record(CornerEntry {
            hwnd: 0x100,
            expected_pid: 777,
            expected_create_time: 2222,
            pref: DWMWCP_DEFAULT_U32,
        }));
        assert_eq!(reg.len(), 1);
        assert!(reg.contains_identity(0x100, 777, 2222));
        assert_eq!(reg.entries()[0].pref, DWMWCP_DEFAULT_U32);

        // Second window added, then first removed, then drain_all cleans remainder
        assert!(reg.record(CornerEntry {
            hwnd: 0x200,
            expected_pid: 888,
            expected_create_time: 3333,
            pref: DWMWCP_ROUNDSMALL_U32,
        }));
        assert_eq!(reg.len(), 2);

        let removed = reg.remove_hwnd(0x100).expect("removed 0x100");
        assert_eq!(removed.expected_pid, 777);
        assert_eq!(reg.len(), 1);

        let drained = reg.drain_all();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0].hwnd, 0x200);
        assert!(reg.is_empty());
    }

    // ---- 4. Handler Defensive Rejections ----

    #[test]
    fn rpc_handlers_reject_invalid_targets_and_batches_safely() {
        let protected = sample_protected();

        assert!(matches!(
            handle_query_snap_target(0, 4242, protected),
            Err(HelperError::InvalidRequest(_))
        ));
        assert!(matches!(
            handle_snap_window(
                0,
                4242,
                1,
                SnapRect {
                    x: 0,
                    y: 0,
                    w: 800,
                    h: 600,
                },
                true,
                false,
                protected
            ),
            Err(HelperError::InvalidRequest(_))
        ));
        assert!(matches!(
            handle_set_window_placement_safe(
                0,
                4242,
                1,
                &PlacementDto {
                    show_cmd: 1,
                    normal: SnapRect {
                        x: 0,
                        y: 0,
                        w: 800,
                        h: 600,
                    },
                    min_pos: (-1, -1),
                    max_pos: (-1, -1),
                    flags: 0,
                },
                protected
            ),
            Err(HelperError::InvalidRequest(_))
        ));

        // RestoreWindowCorners: empty batch succeeds, protected PID / bad pref / oversized batch rejected
        assert!(handle_restore_window_corners(&[], protected).is_ok());
        assert!(matches!(
            handle_restore_window_corners(
                &[CornerEntry {
                    hwnd: 0x1234,
                    expected_pid: protected.helper_pid,
                    expected_create_time: 1,
                    pref: DWMWCP_DEFAULT_U32,
                }],
                protected
            ),
            Err(HelperError::SelfProtected(_))
        ));
        assert!(matches!(
            handle_restore_window_corners(
                &[CornerEntry {
                    hwnd: 0x1234,
                    expected_pid: 4242,
                    expected_create_time: 1,
                    pref: 99,
                }],
                protected
            ),
            Err(HelperError::InvalidRequest(_))
        ));
        let oversized = vec![
            CornerEntry {
                hwnd: 0x1234,
                expected_pid: 4242,
                expected_create_time: 1,
                pref: DWMWCP_DEFAULT_U32,
            };
            MAX_RESTORE_CORNERS_BATCH + 1
        ];
        assert!(matches!(
            handle_restore_window_corners(&oversized, protected),
            Err(HelperError::InvalidRequest(_))
        ));
    }

    #[test]
    fn helper_key_fullscreen_probe_is_lazy_and_only_called_on_matching_elevated_hotkey() {
        let hk = HotkeyBinding::default().to_packed_u32(); // Home, no mods
        let mut s = HelperKeyRelayState {
            shot_hotkey: hk,
            shot_skip_fullscreen: true,
            ..Default::default()
        };

        let mut probes = 0usize;
        // Non-matching key on elevated fg -> probe MUST NOT run
        let _ = decide_helper_key_with_fullscreen_probe(
            &mut s,
            MSG_KEYDOWN,
            VK_A,
            0,
            true,
            NativeModifiers::default(),
            false,
            || {
                probes += 1;
                true
            },
        );
        assert_eq!(probes, 0);

        // Matching key on medium fg -> probe MUST NOT run
        let _ = decide_helper_key_with_fullscreen_probe(
            &mut s,
            MSG_KEYDOWN,
            VK_HOME,
            0,
            false,
            NativeModifiers::default(),
            false,
            || {
                probes += 1;
                true
            },
        );
        assert_eq!(probes, 0);

        // Matching key on elevated fg with skip_fullscreen=false -> probe MUST NOT run
        s.shot_skip_fullscreen = false;
        let dec = decide_helper_key_with_fullscreen_probe(
            &mut s,
            MSG_KEYDOWN,
            VK_HOME,
            0,
            true,
            NativeModifiers::default(),
            false,
            || {
                probes += 1;
                true
            },
        );
        assert_eq!(probes, 0);
        assert_eq!(dec.action, Some(HelperRelayAction::TriggerScreenshot));

        // Release latch, enable skip_fullscreen=true -> probe runs exactly once and skips trigger
        let _ = decide_helper_key_stateful(
            &mut s,
            MSG_KEYUP,
            VK_HOME,
            0,
            true,
            NativeModifiers::default(),
            false,
            false,
        );
        s.shot_skip_fullscreen = true;
        let dec_fs = decide_helper_key_with_fullscreen_probe(
            &mut s,
            MSG_KEYDOWN,
            VK_HOME,
            0,
            true,
            NativeModifiers::default(),
            false,
            || {
                probes += 1;
                true
            },
        );
        assert_eq!(probes, 1);
        assert_eq!(dec_fs, HelperNativeHookDecision::default());
    }

    #[test]
    fn snap_helper_client_validates_inputs_and_handles_disconnected_runtime_cleanly() {
        let rt = HelperRuntime::new("3.5.0", 0);
        let client = SnapHelperClient::new(rt);
        assert!(!client.is_ready());
        assert!(!client.status().connected);

        // Empty restore batch short-circuits even when helper is disconnected
        assert!(client.restore_window_corners(Vec::new()).is_ok());

        // Invalid client inputs fast-fail with InvalidRequest before pipe call
        assert!(matches!(
            client.query_snap_target(0, 1234),
            Err(HelperError::InvalidRequest(_))
        ));
        assert!(matches!(
            client.query_snap_target(0x100, 0),
            Err(HelperError::InvalidRequest(_))
        ));
        assert!(matches!(
            client.snap_window(
                0x100,
                1234,
                1,
                SnapRect {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 500,
                },
                true,
                false
            ),
            Err(HelperError::InvalidRequest(_))
        ));
        assert!(matches!(
            client.set_window_placement_safe(
                0x100,
                1234,
                1,
                PlacementDto {
                    show_cmd: 1,
                    normal: SnapRect {
                        x: 0,
                        y: 0,
                        w: -10,
                        h: 500,
                    },
                    min_pos: (0, 0),
                    max_pos: (0, 0),
                    flags: 0,
                }
            ),
            Err(HelperError::InvalidRequest(_))
        ));

        // Valid inputs against disconnected runtime cleanly report HelperUnavailable
        assert!(matches!(
            client.query_snap_target(0x100, 1234),
            Err(HelperError::HelperUnavailable(_))
        ));

        // Relay sync helpers work safely when disconnected and preserve DESIRED_HELPER_SNAP_MODE
        client.sync_tools_relay_state(SNAP_MODE_ARMED, 0, false, true);
        assert_eq!(DESIRED_HELPER_SNAP_MODE.load(Ordering::Acquire), SNAP_MODE_ARMED);
        client.sync_screenshot_relay_from_atomics();
        assert_eq!(DESIRED_HELPER_SNAP_MODE.load(Ordering::Acquire), SNAP_MODE_ARMED);
        client.sync_elevated_snap_mode(SNAP_MODE_OFF);
        assert_eq!(DESIRED_HELPER_SNAP_MODE.load(Ordering::Acquire), SNAP_MODE_OFF);
    }

    #[test]
    fn helper_modifier_mask_scoped_to_shot_session_and_emergency_restore_escapes_elevated() {
        let _guard = HELPER_RELAY_TOOLS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_helper_relay_tools_state();

        let home_hk = HotkeyBinding::default().to_packed_u32();
        set_helper_relay_tools_state(SNAP_MODE_OFF, home_hk, false, false);

        // HIGH-1: Outside SHOT_SESSION, Win+L / Ctrl+Alt+Del DOWNs without UPs must NOT touch
        // HELPER_HOOK_MODS_MASK, and plain Home hotkey over elevated foreground still fires.
        let _ = decide_helper_key(MSG_KEYDOWN, 0x5B, 0, true, false, false, false, true, false); // VK_LWIN
        let _ = decide_helper_key(MSG_KEYDOWN, 0xA2, 0, true, true, false, false, false, false); // VK_LCONTROL
        let _ = decide_helper_key(MSG_KEYDOWN, 0xA4, 0, true, false, true, false, false, false); // VK_LMENU
        assert_eq!(
            current_helper_hook_modifiers(),
            NativeModifiers::default(),
            "HELPER_HOOK_MODS_MASK must stay 0 outside HELPER_SHOT_SESSION_ACTIVE"
        );
        let home_dec = decide_helper_key(
            MSG_KEYDOWN,
            VK_HOME,
            0,
            true,
            false,
            false,
            false,
            false,
            false,
        );
        assert_eq!(home_dec.action, Some(HelperRelayAction::TriggerScreenshot));
        let _ = decide_helper_key(MSG_KEYUP, VK_HOME, 0, true, false, false, false, false, false);

        // HIGH-2: During active HELPER_SHOT_SESSION_ACTIVE over elevated foreground, swallowed
        // Ctrl + Alt + Shift DOWNs (OS async mods all false) + Esc DOWN MUST clear all elevated
        // session atomics and relay EmergencyRestore without swallowing Esc!
        set_helper_relay_tools_state(SNAP_MODE_OFF, home_hk, true, false);
        assert!(check_helper_shot_session_active_with_ttl());

        let c = decide_helper_key(MSG_KEYDOWN, 0xA2, 0, true, false, false, false, false, false);
        assert!(c.swallow);
        let a = decide_helper_key(MSG_KEYDOWN, 0xA4, 0, true, false, false, false, false, false);
        assert!(a.swallow);
        let s = decide_helper_key(MSG_KEYDOWN, 0xA0, 0, true, false, false, false, false, false);
        assert!(s.swallow);
        assert_eq!(
            current_helper_hook_modifiers(),
            NativeModifiers {
                ctrl: true,
                alt: true,
                shift: true,
                win: false,
            }
        );

        let esc = decide_helper_key(
            MSG_KEYDOWN,
            VK_ESCAPE_CODE,
            0,
            true,
            false, // OS GetAsyncKeyState sees 0 because Ctrl/Alt/Shift were swallowed!
            false,
            false,
            false,
            false,
        );
        assert!(!esc.swallow, "EmergencyRestore Esc must not be swallowed");
        assert_eq!(esc.action, Some(HelperRelayAction::EmergencyRestore));
        assert!(
            !HELPER_SHOT_SESSION_ACTIVE.load(Ordering::Acquire),
            "HELPER_SHOT_SESSION_ACTIVE must be cleared immediately on EmergencyRestore"
        );
        assert_eq!(HELPER_SNAP_MODE.load(Ordering::Acquire), SNAP_MODE_OFF);
        assert_eq!(current_helper_hook_modifiers(), NativeModifiers::default());
        assert!(!has_any_helper_shot_swallowed_downs());

        reset_helper_relay_tools_state();
    }

    #[test]
    fn helper_snap_preview_bare_s_relays_snap_save_preset_non_repeat_and_latches_up() {
        let mut s = HelperKeyRelayState {
            snap_mode: SNAP_MODE_PREVIEW,
            ..Default::default()
        };

        // Bare S down during elevated Snap preview swallows + relays SnapSavePreset
        let dec = decide_helper_key_stateful(
            &mut s,
            MSG_KEYDOWN,
            VK_S_CODE,
            0,
            false,
            NativeModifiers::default(),
            false,
            false,
        );
        assert!(dec.swallow);
        assert_eq!(
            dec.action,
            Some(HelperRelayAction::NativeInput {
                kind: NativeInputKind::SnapSavePreset as u8,
                vk: VK_S_CODE,
                flags: 0,
                x: 0,
                y: 0,
                delta: 0,
            })
        );
        assert!(s.swallowed_save_preset_up);

        // Repeat down while held is swallowed without re-emitting
        let rep = decide_helper_key_stateful(
            &mut s,
            MSG_KEYDOWN,
            VK_S_CODE,
            0,
            false,
            NativeModifiers::default(),
            false,
            false,
        );
        assert!(rep.swallow);
        assert_eq!(rep.action, None);

        // Matched UP is swallowed cleanly even after snap_mode drops to OFF
        s.snap_mode = SNAP_MODE_OFF;
        let up = decide_helper_key_stateful(
            &mut s,
            MSG_KEYUP,
            VK_S_CODE,
            0,
            false,
            NativeModifiers::default(),
            false,
            false,
        );
        assert!(up.swallow);
        assert_eq!(up.action, None);
        assert!(!s.swallowed_save_preset_up);

        // Ctrl+S during preview passes through untouched
        s.snap_mode = SNAP_MODE_PREVIEW;
        let ctrl_s = decide_helper_key_stateful(
            &mut s,
            MSG_KEYDOWN,
            VK_S_CODE,
            0,
            false,
            NativeModifiers {
                ctrl: true,
                ..Default::default()
            },
            false,
            false,
        );
        assert!(!ctrl_s.swallow);
        assert_eq!(ctrl_s.action, None);
    }
}
