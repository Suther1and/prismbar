// The macOS system snapshot builds one large `serde_json::json!` literal.
#![recursion_limit = "256"]

#[cfg(target_os = "windows")]
pub mod apps_indexer;
#[cfg(target_os = "windows")]
pub mod audio;
#[cfg(target_os = "windows")]
pub mod backdrop;
#[cfg(target_os = "windows")]
pub mod battery;
pub mod config;
pub mod tools_config;
#[cfg(target_os = "windows")]
pub mod companion_migration;
#[cfg(target_os = "windows")]
pub mod coordinator;
#[cfg(target_os = "windows")]
pub mod default_explorer;
#[cfg(target_os = "windows")]
pub mod dwm_thumbs;
#[cfg(target_os = "windows")]
pub mod elevated_helper;
#[cfg(target_os = "windows")]
pub mod elevated_snap;
#[cfg(target_os = "windows")]
pub mod file_explorer;
#[cfg(target_os = "windows")]
pub mod icon_cache;
#[cfg(target_os = "windows")]
pub mod locks_startup;
#[cfg(target_os = "windows")]
pub mod media;
#[cfg(target_os = "windows")]
pub mod native_gfx;
#[cfg(target_os = "windows")]
pub mod native_input;
#[cfg(target_os = "windows")]
pub mod network_monitor;
#[cfg(target_os = "windows")]
pub mod quick_toggles;
#[cfg(target_os = "windows")]
pub mod screenshotter;
#[cfg(target_os = "windows")]
pub mod sensors;
#[cfg(target_os = "windows")]
pub mod system_widgets;
#[cfg(target_os = "windows")]
pub mod telemetry;
pub mod theme_profile;
#[cfg(target_os = "windows")]
pub mod tools_commands;
#[cfg(target_os = "windows")]
pub mod tray_menu_session;
#[cfg(target_os = "windows")]
pub mod tray_spy;
pub mod updater;
#[cfg(target_os = "windows")]
pub mod weather;
#[cfg(target_os = "windows")]
pub mod win_shell;
#[cfg(target_os = "windows")]
pub mod window_snap;
#[cfg(target_os = "windows")]
pub mod windows_tracker;

#[path = "macos/command_tap.rs"]
pub mod mac_command_tap;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "macos")]
pub fn run(_hide_native: bool) {
    macos::app::run();
}

#[cfg(all(test, target_os = "windows"))]
pub(crate) static WIN32_TOPMOST_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(target_os = "windows")]
mod windows_desktop {
    use super::*;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use apps_indexer::{IndexedApp, IndexedFile, SteamGame};
use audio::{AudioMasterState, AudioPeaksSnapshot, AudioState};
use backdrop::{BackdropInsets, BackdropStyle};
use config::{
    lock_unpoisoned, AltTabSettingsPatch, ClipboardSettings, ClipboardSettingsPatch, CustomSpace,
    HotkeySettingsPatch, OsdSettingsPatch, PinItem, PinnedClipboardImageMeta, SpaceHeaderWidget,
    TaskManagerSettingsPatch, TestBarConfig,
};
use coordinator::{
    AltTabSession, AltTabSessionPayload, BarMode, ClipboardAnchorMode, CoordinatorActions,
    FlyoutKind, HotkeyEventSource, HotkeyRelayKind, LockTarget, ModalPickerGuard, OsdCategory,
    OsdPayload, OsdPosition, OsdSessionState, PendingHandoff, PixelRect, ResizeEdge,
    ShellWindowState, TaskManagerHotkeyAction, WindowCoordinator, CLIPBOARD_ROOT_PAD_LOGICAL,
    DOCK_APPBAR_LOGICAL_HEIGHT, EDGE_APPBAR_LOGICAL_HEIGHT, FLYOUT_ROOT_PAD_LOGICAL,
    OSD_ROOT_PAD_LOGICAL, START_ROOT_PAD_LOGICAL,
};
use elevated_helper::{
    HelperError, HelperProcessDetailsPayload, HelperPushEvent, HelperRelayAction, HelperRpcRequest,
    HelperRpcResult, HelperRuntime, HelperStatusSnapshot, SafeProcessPriority,
};
use icon_cache::IconCache;
use media::{MediaOsdDecision, MediaState};
use network_monitor::NetworkSnapshot;
use quick_toggles::QuickTogglesState;
use system_widgets::{
    ClipboardEntry, ClipboardVaultStats, NetworkInfo, PeripheralBattery, SessionAlert, TrayAppItem,
};
use telemetry::{
    CollectorService, ProcessActionErrorCode, ProcessActionResult, ProcessDetailsSnapshot,
    TaskManagerProcessesSnapshot, TelemetryState, UnifiedTelemetrySnapshot,
};
use theme_profile::{
    ResolvedTokens, ThemePatch, ThemeProfile, ThemeRecoveryNotice, ThemeService, ThemeWatchEvent,
    ThemeWatcherHandle,
};
use win_shell::{
    AltTabDirection, ExplorerRestartReport, OsdLockKeyKind, ShellAppBarEvent, ShellHookEvent,
    WatchdogArgs,
};
use windows_tracker::{AppWindowGroup, JumpListItem};

const DOCK_BAR_LOGICAL_HEIGHT: f64 = 58.0;
const DOCK_TOP_PAD_LOGICAL: f64 = 16.0;
const DOCK_SIDE_PAD_LOGICAL: f64 = 16.0;
const DOCK_BOTTOM_PAD_LOGICAL: f64 = 9.0;
const DOCK_WINDOW_LOGICAL_HEIGHT: f64 =
    DOCK_TOP_PAD_LOGICAL + DOCK_BAR_LOGICAL_HEIGHT + DOCK_BOTTOM_PAD_LOGICAL; // 83px
const DOCK_HORIZONTAL_PADDING_LOGICAL: i32 = (2.0 * DOCK_SIDE_PAD_LOGICAL) as i32; // 32px (16px L + 16px R)
const DOCK_MIN_CONTENT_WIDTH_LOGICAL: i32 = 110;
const SECONDARY_DOCK_DEFAULT_CONTENT_WIDTH_LOGICAL: i32 = 160;
const START_DEFAULT_LOGICAL_WIDTH: f64 = 1140.0 + 2.0 * START_ROOT_PAD_LOGICAL; // 1188px (24px shadow pad)
const START_DEFAULT_LOGICAL_HEIGHT: f64 = 680.0 + 2.0 * START_ROOT_PAD_LOGICAL; // 728px (24px shadow pad)
const FLYOUT_ROOT_PAD_TOTAL_LOGICAL: f64 = 2.0 * FLYOUT_ROOT_PAD_LOGICAL; // 32px (16px shadow pad on all 4 sides)
const FLYOUT_EXIT_ANIM_MS: u64 = 130;
const START_EXIT_ANIM_MS: u64 = 135;
const TASKBAR_HIDE_ANIM_MS: u64 = 120;
const TASKBAR_SHOW_ANIM_MS: u32 = 160;
const TASKBAR_GLIDE_OFFSET_PX: f32 = 14.0;
const TASKBAR_GLIDE_SCALE: f32 = 0.97;
const REDUCED_MOTION_CROSSFADE_MS: u64 = 80;
const EXIT_FALLBACK_HEADROOM_MS: u64 = 45;
const MOTION_NONE_EXIT_FALLBACK_MS: u64 = 35;

/// Computes taskbar DComp `(show_ms, hide_ms, glide_offset_px, glide_scale)` honoring
/// `theme.json` `motion.preset`, `motionDurationScale`, and OS `SPI_GETCLIENTAREAANIMATION`.
fn resolve_taskbar_motion_params(
    motion_preset: &str,
    motion_duration_scale: f64,
    os_animations_enabled: bool,
) -> (u32, u64, f32, f32) {
    if motion_preset.eq_ignore_ascii_case("none") {
        return (0, 0, 0.0, 1.0);
    }
    if !os_animations_enabled {
        return (
            REDUCED_MOTION_CROSSFADE_MS as u32,
            REDUCED_MOTION_CROSSFADE_MS,
            0.0,
            1.0,
        );
    }
    let scale = if motion_duration_scale.is_finite() {
        motion_duration_scale.clamp(0.25, 4.0)
    } else {
        1.0
    };
    let show_ms = ((TASKBAR_SHOW_ANIM_MS as f64) * scale).round().max(40.0) as u32;
    let hide_ms = ((TASKBAR_HIDE_ANIM_MS as f64) * scale).round().max(40.0) as u64;
    (show_ms, hide_ms, TASKBAR_GLIDE_OFFSET_PX, TASKBAR_GLIDE_SCALE)
}

/// Computes the Rust safety-net timeout before forcing `commit_pending_surface_exit` when
/// waiting for frontend `surfaceExitAck`, ensuring slower `motion.speedScale` animations
/// (e.g. `0.5x` -> `2.0x` duration) are never cut off mid-flight.
fn compute_exit_fallback_ms(
    base_ms: u64,
    motion_preset: &str,
    motion_duration_scale: f64,
    os_animations_enabled: bool,
) -> u64 {
    if motion_preset.eq_ignore_ascii_case("none") {
        return MOTION_NONE_EXIT_FALLBACK_MS;
    }
    if !os_animations_enabled {
        return REDUCED_MOTION_CROSSFADE_MS + EXIT_FALLBACK_HEADROOM_MS;
    }
    let scale = if motion_duration_scale.is_finite() {
        motion_duration_scale.clamp(0.25, 4.0)
    } else {
        1.0
    };
    ((base_ms as f64) * scale).round().max(40.0) as u64 + EXIT_FALLBACK_HEADROOM_MS
}
const PREVIEW_GLIDE_DURATION_MS: u64 = 115;
const PERIODIC_REINDEX_INTERVAL_SECS: u64 = 15 * 60;
const MAX_ICON_SOURCES_ENTRIES: usize = 2048;
const MAX_JUMP_LIST_CACHE_ENTRIES: usize = 128;

static MONOTONIC_EPOCH: OnceLock<std::time::Instant> = OnceLock::new();

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StartStateEvent {
    pub open: bool,
    pub gen: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monitor: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub immediate: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fullscreen_overlay: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StartShownEvent {
    pub open: bool,
    pub gen: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monitor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FlyoutHideEvent {
    pub gen: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TaskbarVisibilityEvent {
    pub visible: bool,
    pub gen: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct ActiveSurfaceMetrics {
    pub gen: u64,
    pub rect: PixelRect,
    pub scale_factor: f64,
    pub bottom_anchor_y: i32,
    pub monitor_top: i32,
    pub max_h_logical: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct PendingSurfaceExit {
    pub gen: u64,
}

/// Tracks the exact last-delivered payloads sent to the hidden/visible `"start"` WebView so
/// repeated `Win` presses skip serializing & emitting unchanged JSON payloads on frame 0.
#[derive(Debug, Default, Clone)]
pub struct StartSentSnapshot {
    pub config_rev: Option<u64>,
    pub(crate) windows_fp: Option<WindowsFingerprint>,
    pub clips_sig: Option<u64>,
    pub media_sig: Option<u64>,
    pub audio: Option<AudioState>,
}

#[derive(Debug)]
struct TmPollerState {
    active: bool,
    poll_interval_ms: u32,
    force_tick_seq: u64,
    stopped: bool,
}

/// Condvar-parked telemetry scheduler for `task_manager` (`AD-9` §5, `AD-14` §1):
/// parks completely idle with ZERO polling when hidden or paused (`poll_interval_ms == 0`).
pub struct TaskManagerPollerControl {
    state: Mutex<TmPollerState>,
    wake: Condvar,
}

impl TaskManagerPollerControl {
    fn new(initial_poll_interval_ms: u32) -> Self {
        Self {
            state: Mutex::new(TmPollerState {
                active: false,
                poll_interval_ms: config::normalize_tm_poll_interval_ms(initial_poll_interval_ms),
                force_tick_seq: 0,
                stopped: false,
            }),
            wake: Condvar::new(),
        }
    }

    fn set_active(&self, active: bool) {
        let mut g = lock_unpoisoned(&self.state);
        let changed = g.active != active;
        g.active = active;
        if active {
            g.force_tick_seq = g.force_tick_seq.wrapping_add(1);
        }
        if changed || active {
            self.wake.notify_all();
        }
    }

    fn set_poll_interval_ms(&self, ms: u32) {
        let mut g = lock_unpoisoned(&self.state);
        g.poll_interval_ms = config::normalize_tm_poll_interval_ms(ms);
        self.wake.notify_all();
    }

    fn request_immediate_tick(&self) {
        let mut g = lock_unpoisoned(&self.state);
        g.force_tick_seq = g.force_tick_seq.wrapping_add(1);
        self.wake.notify_all();
    }

    fn stop(&self) {
        let mut g = lock_unpoisoned(&self.state);
        g.active = false;
        g.stopped = true;
        self.wake.notify_all();
    }

    fn wait_next_tick(&self, last_force_seq: &mut u64) -> Option<u32> {
        let mut g = lock_unpoisoned(&self.state);
        loop {
            if g.stopped {
                return None;
            }
            if !g.active {
                g = self.wake.wait(g).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            if g.force_tick_seq != *last_force_seq {
                *last_force_seq = g.force_tick_seq;
                return Some(g.poll_interval_ms);
            }
            if g.poll_interval_ms == 0 {
                g = self.wake.wait(g).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let interval_ms = g.poll_interval_ms;
            let (next_g, wait_res) = self
                .wake
                .wait_timeout(g, std::time::Duration::from_millis(interval_ms as u64))
                .unwrap_or_else(|e| e.into_inner());
            g = next_g;
            if g.stopped {
                return None;
            }
            if !g.active {
                continue;
            }
            if g.force_tick_seq != *last_force_seq {
                *last_force_seq = g.force_tick_seq;
                return Some(g.poll_interval_ms);
            }
            if wait_res.timed_out() && g.poll_interval_ms > 0 {
                return Some(g.poll_interval_ms);
            }
        }
    }
}

pub struct AppState {
    pub config: Mutex<TestBarConfig>,
    pub theme: Arc<Mutex<ThemeService>>,
    pub theme_watcher: Mutex<Option<ThemeWatcherHandle>>,
    pub icon_cache: Mutex<IconCache>,
    pub icon_sources: Mutex<HashMap<String, String>>,
    pub last_window_groups: Mutex<Vec<AppWindowGroup>>,
    pub cached_tray_apps: Mutex<Vec<TrayAppItem>>,
    pub tray_cache_warmed: Arc<AtomicBool>,
    pub jump_list_cache: Mutex<HashMap<String, Vec<JumpListItem>>>,
    pub last_audio_state: Mutex<Option<AudioState>>,
    pub installed_apps: Mutex<Vec<IndexedApp>>,
    pub indexed_files: Mutex<Vec<IndexedFile>>,
    pub steam_games: Mutex<Vec<SteamGame>>,
    pub hide_native: bool,
    pub coordinator: Mutex<WindowCoordinator>,
    pub overlay_open: Arc<AtomicBool>,
    pub fullscreen_suppressed: Arc<AtomicBool>,
    pub secondary_fullscreen_suppressed: Arc<AtomicBool>,
    pub taskbar_content_width: Mutex<i32>,
    pub secondary_taskbar_content_width: Mutex<Option<i32>>,
    pub secondary_taskbar_visible: Arc<AtomicBool>,
    pub primary_taskbar_raster_dpi: AtomicU32,
    pub secondary_taskbar_raster_dpi: AtomicU32,
    pub last_flyout_req: Mutex<Option<FlyoutRequest>>,
    pub last_flyout_bounds: Mutex<Option<(FlyoutKind, PixelRect)>>,
    pub active_start_metrics: Mutex<Option<ActiveSurfaceMetrics>>,
    pub active_flyout_metrics: Mutex<Option<ActiveSurfaceMetrics>>,
    pub last_start_rect: Mutex<Option<PixelRect>>,
    pub last_emitted_start_surface: Mutex<coordinator::StartSurfaceStateDto>,
    pub start_sent: Mutex<StartSentSnapshot>,
    pub flyout_sent_audio: Mutex<Option<AudioState>>,
    pub flyout_sent_media_sig: Mutex<Option<u64>>,
    pub pending_start_exit: Mutex<Option<PendingSurfaceExit>>,
    pub pending_flyout_exit: Mutex<Option<PendingSurfaceExit>>,
    pub flyout_anim_gen: Arc<AtomicU64>,
    pub start_anim_gen: Arc<AtomicU64>,
    pub taskbar_anim_gen: Arc<AtomicU64>,
    pub secondary_taskbar_anim_gen: Arc<AtomicU64>,
    pub start_backdrop_shown_gen: Arc<AtomicU64>,
    pub flyout_backdrop_shown_gen: Arc<AtomicU64>,
    pub flyout_glide_gen: Arc<AtomicU64>,
    pub frameless_resize_gen: Arc<AtomicU64>,
    pub dpi_override: AtomicU32,
    pub last_external_fg: Arc<AtomicIsize>,
    pub suppress_native_start_auto_open_until_ms: Arc<AtomicU64>,
    pub index_refresh_running: Arc<AtomicBool>,
    pub start_hydration_running: Arc<AtomicBool>,
    pub explorer_services: Arc<file_explorer::ExplorerRuntimeServices>,
    pub helper: Arc<HelperRuntime>,
    pub tm_poller: Arc<TaskManagerPollerControl>,
    pub lock_scans: Arc<locks_startup::LockScanCoordinator>,
    pub alttab_session: Mutex<AltTabSession>,
    pub osd_session: Mutex<OsdSessionState>,
    pub osd_monitor_is_primary: Arc<AtomicBool>,
    pub osd_layout_hint_ms: Arc<AtomicU64>,
    pub osd_last_layout: Mutex<(isize, String)>,
    pub osd_last_volume_push_ms: Arc<AtomicU64>,
    pub osd_volume_step_seq: Arc<AtomicU64>,
    pub osd_media_pending_seq: Arc<AtomicU64>,
    pub alttab_prev_fg: Arc<AtomicIsize>,
    pub overlay_prev_fg: Arc<AtomicIsize>,
    pub clipboard_prev_fg: Arc<AtomicIsize>,
    pub clipboard_open_seq: Arc<AtomicU64>,
    pub clipboard_opened_at_ms: Arc<AtomicU64>,
    pub clipboard_dismissed_at_ms: Arc<AtomicU64>,
    pub clipboard_sent_sig: Mutex<Option<u64>>,
    pub explorer_handoff_acks: Mutex<HashMap<String, std::sync::mpsc::SyncSender<bool>>>,
    pub explorer_handoff_seq: AtomicU64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardHudState {
    pub entries: Vec<ClipboardEntry>,
    pub paused: bool,
    pub stats: ClipboardVaultStats,
    pub settings: ClipboardSettings,
    pub open_seq: u64,
    #[serde(default)]
    pub visible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WindowVisibilityEvent {
    pub label: String,
    pub visible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AltTabCloseResult {
    pub closed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub session: AltTabSessionPayload,
}

impl AppState {
    fn current_theme_snapshot(&self) -> ThemeProfile {
        lock_unpoisoned(&self.theme).snapshot()
    }

    fn current_backdrop_style_and_tokens(&self) -> (BackdropStyle, ResolvedTokens) {
        let profile = self.current_theme_snapshot();
        let style = BackdropStyle::from_theme(&profile);
        (style, profile.resolved_tokens)
    }

    fn sync_overlay_flag(&self, coord: &WindowCoordinator) {
        let overlay_open = coord.has_open_overlay();
        self.overlay_open.store(overlay_open, Ordering::Release);
        win_shell::set_overlay_open_hint(overlay_open);
        self.fullscreen_suppressed
            .store(coord.is_primary_fullscreen(), Ordering::Release);
        self.secondary_fullscreen_suppressed
            .store(coord.is_secondary_fullscreen(), Ordering::Release);
    }

    fn set_dpi_override(&self, dpi: u32) {
        self.dpi_override.store(dpi, Ordering::Release);
    }

    fn clear_dpi_override(&self) {
        self.dpi_override.store(0, Ordering::Release);
    }

    fn current_dpi_override(&self) -> Option<u32> {
        let dpi = self.dpi_override.load(Ordering::Acquire);
        (dpi > 0).then_some(dpi)
    }

    fn register_icon_sources(&self, sources: Vec<(String, String)>) {
        if sources.is_empty() {
            return;
        }
        let mut map = lock_unpoisoned(&self.icon_sources);
        if map.len() + sources.len() > MAX_ICON_SOURCES_ENTRIES {
            map.clear();
        }
        for (k, src) in sources {
            if !k.is_empty() && !src.is_empty() {
                map.insert(k, src);
            }
        }
    }
}

fn capture_external_foreground_hwnd(state: &AppState) -> isize {
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsWindow,
    };
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && IsWindow(fg).as_bool() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, Some(&mut pid));
            if pid != 0 && pid != GetCurrentProcessId() {
                let raw = fg.0 as isize;
                if !win_shell::is_hwnd_native_start_menu_raw(raw) {
                    state.last_external_fg.store(raw, Ordering::Release);
                    return raw;
                }
            }
        }
    }
    state.last_external_fg.load(Ordering::Acquire)
}

/// Captures the currently active desktop window (either an external app or one of PrismBar's own
/// desktop windows such as Explorer/Task Manager, strictly excluding shell overlays & native Start)
/// so dismissing Start, Flyout, or Alt+Tab can hand focus back cleanly when the overlay still owns it.
fn capture_previous_desktop_foreground_hwnd(app: &AppHandle, st: &AppState) -> isize {
    let excluded = excluded_shell_overlay_hwnds(app);
    let live_fg = win_shell::current_foreground_hwnd();
    if live_fg != 0
        && !excluded.contains(&live_fg)
        && !win_shell::is_hwnd_native_start_menu_raw(live_fg)
        && win_shell::is_valid_focusable_window(live_fg)
    {
        return live_fg;
    }
    let last_desktop = windows_tracker::last_desktop_foreground_hwnd();
    if last_desktop != 0
        && !excluded.contains(&last_desktop)
        && !win_shell::is_hwnd_native_start_menu_raw(last_desktop)
        && win_shell::is_valid_focusable_window(last_desktop)
    {
        return last_desktop;
    }
    let last_ext = st.last_external_fg.load(Ordering::Acquire);
    if last_ext != 0
        && !excluded.contains(&last_ext)
        && !win_shell::is_hwnd_native_start_menu_raw(last_ext)
        && win_shell::is_valid_focusable_window(last_ext)
    {
        return last_ext;
    }
    0
}

/// Restores foreground focus to `saved_fg_slot` ONLY when `overlay_label` STILL holds foreground
/// right before `SW_HIDE`, preventing dismissed overlays from dropping focus to hidden windows or
/// the wrong desktop window without ever interfering when the user clicked into another app.
fn restore_focus_if_overlay_foreground(
    app: &AppHandle,
    overlay_label: &str,
    saved_fg_slot: &AtomicIsize,
) {
    let saved = saved_fg_slot.swap(0, Ordering::AcqRel);
    if saved == 0 || !is_overlay_still_foreground(app, overlay_label) {
        return;
    }
    let excluded = excluded_shell_overlay_hwnds(app);
    if excluded.contains(&saved)
        || win_shell::is_hwnd_native_start_menu_raw(saved)
        || !win_shell::is_valid_focusable_window(saved)
    {
        return;
    }
    win_shell::allow_set_foreground_any();
    if windows_tracker::lookup_own_desktop_window(saved).is_some() {
        win_shell::force_focus_window(saved);
    } else {
        windows_tracker::focus_or_toggle_window(saved, false);
    }
}

fn build_pid_to_hwnd_map(groups: &[AppWindowGroup]) -> HashMap<u32, isize> {
    let mut map = HashMap::new();
    for g in groups {
        for w in &g.windows {
            if w.pid != 0 && w.hwnd != 0 {
                if w.is_active {
                    map.insert(w.pid, w.hwnd);
                } else {
                    map.entry(w.pid).or_insert(w.hwnd);
                }
            }
        }
    }
    map
}

fn sample_audio_state_with_icon_sources(state: &AppState) -> AudioState {
    let aud = match audio::get_audio_state_with_icons_mutex(&state.icon_cache) {
        Ok((aud, sources)) => {
            state.register_icon_sources(sources);
            aud
        }
        Err(_) => audio::get_audio_state(),
    };
    *lock_unpoisoned(&state.last_audio_state) = Some(aud.clone());
    aud
}

/// Computes exact compact 6-column Tray Overflow card logical height matching `flyoutLogic.ts`.
fn compute_tray_flyout_height_logical(app_count: usize) -> i32 {
    let rows = ((app_count + 5) / 6).max(1) as i32;
    let grid_h = (rows * 34 + (rows - 1).max(0) * 4).min(224);
    (grid_h + 50).max(128)
}

/// Refreshes `state.cached_tray_apps` from Win11 `NotifyIconSettings` + live Session-1 processes,
/// emitting `tray-updated` to `"flyout"` whenever `emit_on_change` is true and the snapshot changed.
fn refresh_cached_tray_apps(app: &AppHandle, emit_on_change: bool) -> Vec<TrayAppItem> {
    let st = app.state::<AppState>();
    let open_groups = {
        let cached = lock_unpoisoned(&st.last_window_groups).clone();
        if cached.is_empty() {
            let (fresh, sources) =
                windows_tracker::list_open_window_groups_cached_with_sources(&st.icon_cache);
            st.register_icon_sources(sources);
            *lock_unpoisoned(&st.last_window_groups) = fresh.clone();
            fresh
        } else {
            cached
        }
    };
    let hidden_keys = lock_unpoisoned(&st.config).hidden_tray_keys.clone();
    let (tray_items, tray_sources) =
        system_widgets::list_tray_background_apps_filtered_with_open_mutex(
            &st.icon_cache,
            &open_groups,
            &hidden_keys,
        );
    st.register_icon_sources(tray_sources);

    let changed = {
        let mut slot = lock_unpoisoned(&st.cached_tray_apps);
        let was_warmed = st.tray_cache_warmed.swap(true, Ordering::AcqRel);
        let diff = !was_warmed || *slot != tray_items;
        if diff {
            *slot = tray_items.clone();
        }
        diff
    };
    if emit_on_change && changed {
        let _ = app.emit_to("flyout", "tray-updated", &tray_items);
        // The panel shows pinned tray icons, so it follows the same changes.
        let _ = app.emit_to("taskbar", "tray-updated", &tray_items);
    }
    tray_items
}

fn jump_list_cache_key(exe_path: &str, aumid: Option<&str>) -> String {
    let exe_norm = exe_path.trim().to_ascii_lowercase();
    let aumid_norm = aumid
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    format!("{exe_norm}\0{aumid_norm}")
}

/// Exact Path 1 DComp backdrop insets and dynamic `radiusProfile` corner radius for `taskbar` / `taskbar-secondary`.
fn taskbar_backdrop_insets_and_radius(
    bar_mode: &str,
    sf: f64,
    tokens: &ResolvedTokens,
) -> (BackdropInsets, f32) {
    let sf = if sf.is_finite() && sf > 0.0 { sf } else { 1.0 };
    if BarMode::from_config_str(bar_mode) == BarMode::Edge {
        (BackdropInsets::ZERO, 0.0)
    } else {
        let side = (DOCK_SIDE_PAD_LOGICAL * sf).round() as i32;
        let top = (DOCK_TOP_PAD_LOGICAL * sf).round() as i32;
        let bottom = (DOCK_BOTTOM_PAD_LOGICAL * sf).round() as i32;
        (
            BackdropInsets::new(side, top, side, bottom),
            (tokens.radius_modal_px as f64 * sf) as f32,
        )
    }
}

/// Exact Path 1 DComp backdrop insets and dynamic `radiusProfile` corner radius for `start`.
fn start_backdrop_insets_and_radius(sf: f64, tokens: &ResolvedTokens) -> (BackdropInsets, f32) {
    let sf = if sf.is_finite() && sf > 0.0 { sf } else { 1.0 };
    let pad = (START_ROOT_PAD_LOGICAL * sf).round() as i32;
    (
        BackdropInsets::uniform(pad),
        (tokens.radius_chassis_px as f64 * sf) as f32,
    )
}

/// Exact Path 1 DComp backdrop insets and dynamic `radiusProfile` corner radius for `flyout` (`--radius-lg`).
fn flyout_backdrop_insets_and_radius(
    _kind: FlyoutKind,
    sf: f64,
    tokens: &ResolvedTokens,
) -> (BackdropInsets, f32) {
    let sf = if sf.is_finite() && sf > 0.0 { sf } else { 1.0 };
    let pad = (FLYOUT_ROOT_PAD_LOGICAL * sf).round() as i32;
    (
        BackdropInsets::uniform(pad),
        (tokens.radius_lg_px as f64 * sf) as f32,
    )
}

/// Synchronizes native DComp backdrop material (Matte/Blur/Mica/Acrylic, continuous opacity,
/// theme-matched `bgCanvas` fallback) AND dynamic `radiusProfile` corner radii across all 4
/// PrismBar shell windows synchronously (`<= 150 ms`).
fn sync_backdrop_for_theme(app: &AppHandle, profile: &ThemeProfile) {
    native_gfx::theme_bridge::publish(&profile.resolved_tokens, profile.revision);
    let style = BackdropStyle::from_theme(profile);
    let tokens = &profile.resolved_tokens;
    let st = app.state::<AppState>();
    let bar_mode = lock_unpoisoned(&st.config).bar_mode.clone();

    backdrop::set_backdrop_style(style);

    let tb_sf = primary_taskbar_scale_factor(app);
    let (_, tb_radius) = taskbar_backdrop_insets_and_radius(&bar_mode, tb_sf, tokens);
    backdrop::update_surface_radius("taskbar", tb_radius);

    if let Some(sec_mon) = win_shell::secondary_monitor_rects().into_iter().next() {
        let sec_sf = (sec_mon.dpi.max(96) as f64) / 96.0;
        let (_, sec_radius) = taskbar_backdrop_insets_and_radius(&bar_mode, sec_sf, tokens);
        backdrop::update_surface_radius("taskbar-secondary", sec_radius);
    }

    let start_sf = lock_unpoisoned(&st.active_start_metrics)
        .map(|m| m.scale_factor)
        .unwrap_or_else(|| scale_factor(app));
    let (_, start_radius) = start_backdrop_insets_and_radius(start_sf, tokens);
    backdrop::update_surface_radius("start", start_radius);

    let fly_sf = lock_unpoisoned(&st.active_flyout_metrics)
        .map(|m| m.scale_factor)
        .unwrap_or_else(|| scale_factor(app));
    let fly_kind = lock_unpoisoned(&st.coordinator)
        .active_flyout()
        .unwrap_or(FlyoutKind::Tray);
    let (_, fly_radius) = flyout_backdrop_insets_and_radius(fly_kind, fly_sf, tokens);
    backdrop::update_surface_radius("flyout", fly_radius);

    let text_scale = win_shell::windows_text_scale_factor();
    for label in coordinator::DESKTOP_WINDOW_LABELS
        .iter()
        .chain(coordinator::SECONDARY_EXPLORER_WINDOW_LABELS.iter())
        .chain(std::iter::once(&coordinator::SCREENSHOT_EDITOR_LABEL))
    {
        let Some(hwnd) = app.get_webview_window(label).and_then(|w| win_hwnd(&w)) else {
            continue;
        };
        let is_max = win_shell::is_window_zoomed(hwnd)
            || lock_unpoisoned(&st.coordinator)
                .shell_window_state(label)
                .is_some_and(|ws| ws.maximized);
        let sf = win_shell::monitor_work_area_for_hwnd(hwnd)
            .map(|m| coordinator::compute_effective_scale(m.dpi, text_scale))
            .unwrap_or_else(|| scale_factor(app));
        let radius = if is_max {
            0.0
        } else {
            (tokens.radius_chassis_px as f64 * sf) as f32
        };
        backdrop::update_surface_radius(label, radius);
        win_shell::sync_desktop_window_rounded_region(hwnd, radius);
    }

    for label in coordinator::OVERLAY_WINDOW_LABELS {
        if backdrop::is_backdrop_excluded_label(label) {
            continue;
        }
        let sf = app
            .get_webview_window(label)
            .and_then(|w| win_hwnd(&w))
            .and_then(win_shell::monitor_work_area_for_hwnd)
            .map(|m| coordinator::compute_effective_scale(m.dpi, text_scale))
            .unwrap_or_else(|| scale_factor(app));
        let radius = (tokens.radius_lg_px as f64 * sf) as f32;
        backdrop::update_surface_radius(label, radius);
    }
}

/// Neutralizes Windows Accessibility `TextScaleFactor` on a WebView2 window by disabling
/// automatic monitor scale detection and locking `RasterizationScale` strictly to `dpi / 96.0`.
fn set_webview_rasterization_scale(win: &WebviewWindow, scale: f64) {
    let clamped = if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.5, 4.0)
    } else {
        1.0
    };
    let _ = win.with_webview(move |wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller3;
        use windows_core_wv2::Interface;
        if let Ok(ctrl3) = wv.controller().cast::<ICoreWebView2Controller3>() {
            let _ = ctrl3.SetShouldDetectMonitorScaleChanges(false);
            let _ = ctrl3.SetRasterizationScale(clamped);
        }
    });
}

fn ensure_taskbar_dpi_only_scale(win: &WebviewWindow, cache: &AtomicU32, dpi: u32) {
    let effective_dpi = dpi.max(96);
    if cache.swap(effective_dpi, Ordering::AcqRel) != effective_dpi {
        set_webview_rasterization_scale(win, effective_dpi as f64 / 96.0);
    }
}

/// Switches a WebView2 window's memory usage target level between `LOW` (when hidden) and
/// `NORMAL` (when visible) via `ICoreWebView2_19::SetMemoryUsageTargetLevel`, aggressively
/// trimming Chromium/V8 heap on idle overlays without destroying pre-warmed state (AD-1).
fn set_webview_memory_low(win: &WebviewWindow, low: bool) {
    let _ = win.with_webview(move |wv| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows_core_wv2::Interface;
        if let Ok(core) = wv.controller().CoreWebView2() {
            if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
                let level = if low {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
                } else {
                    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
                };
                let _ = core19.SetMemoryUsageTargetLevel(level);
            }
        }
    });
}

/// Synchronizes `ICoreWebView2Controller::SetIsVisible` with Win32 `SW_HIDE` / `SW_SHOWNOACTIVATE`
/// so hidden `osd` and fullscreen-suppressed taskbars stop submitting `msedgewebview2.exe`
/// DirectComposition visuals into DWM (preventing `DISPLAYSURFACE_REJECTCANDIDATE` over games).
fn set_webview_controller_visible(win: &WebviewWindow, visible: bool) {
    let _ = win.with_webview(move |wv| unsafe {
        let _ = wv.controller().SetIsVisible(visible);
    });
}

fn cancel_flyout_glide(state: &AppState) {
    state.flyout_glide_gen.fetch_add(1, Ordering::AcqRel);
    win_shell::cancel_window_x_glide();
}

/// Smoothly glides the Preview flyout AND its DComp underlay horizontally in lockstep on DWM vblank.
fn glide_flyout_with_backdrop(
    glide_gen: Arc<AtomicU64>,
    hwnd_raw: isize,
    from_x: i32,
    to_x: i32,
    y: i32,
    duration_ms: u64,
) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::DwmFlush;
    use windows::Win32::UI::WindowsAndMessaging::{
        IsWindow, IsWindowVisible, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    };

    let my_gen = glide_gen.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    win_shell::cancel_window_x_glide();
    if hwnd_raw == 0 {
        return;
    }
    if duration_ms == 0 || from_x == to_x {
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            if IsWindow(hwnd).as_bool() {
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    to_x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        backdrop::sync_position("flyout", hwnd_raw, to_x, y);
        return;
    }

    let duration_f = duration_ms.clamp(1, 1000) as f64;
    std::thread::spawn(move || unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        let started = std::time::Instant::now();
        let mut last_x = from_x;
        loop {
            if glide_gen.load(Ordering::Acquire) != my_gen {
                break;
            }
            if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
                break;
            }
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            let progress = (elapsed_ms / duration_f).min(1.0);
            let cur_x = win_shell::interpolate_glide_x(from_x, to_x, progress);
            if cur_x != last_x || progress >= 1.0 {
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    cur_x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
                backdrop::sync_position("flyout", hwnd_raw, cur_x, y);
                last_x = cur_x;
            }
            if progress >= 1.0 {
                break;
            }
            if DwmFlush().is_err() {
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
        }
    });
}

/// Double-lock against cross-monitor clobbering: emit the complete `all_groups` snapshot to every
/// targeted webview (`taskbar`, `taskbar-secondary`, `start`, `flyout`) while JS listeners are
/// strictly window-scoped (`getCurrentWebviewWindow().listen`) and each `TaskbarView` filters
/// strictly for its own monitor via `filterGroupsForMonitor(groups, monitor)`.
fn emit_windows_to_targets(app: &AppHandle, targets: &[&str], all_groups: &[AppWindowGroup]) {
    let mut start_sent = false;
    for &target in targets {
        if target == "start" {
            start_sent = true;
        }
        let _ = app.emit_to(target, "windows-updated", all_groups);
    }
    if start_sent {
        let fp = compute_windows_fingerprint(all_groups);
        lock_unpoisoned(&app.state::<AppState>().start_sent).windows_fp = Some(fp);
    }
}

fn hash_clipboard_entries(entries: &[ClipboardEntry]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    entries.len().hash(&mut h);
    for e in entries {
        e.id.hash(&mut h);
        e.tag.hash(&mut h);
        e.pinned.hash(&mut h);
        e.text.hash(&mut h);
        e.kind.hash(&mut h);
        e.color.hash(&mut h);
        e.created_at_ms.hash(&mut h);
        e.has_rich_format.hash(&mut h);
        e.image_width.hash(&mut h);
        e.image_height.hash(&mut h);
        e.image_bytes.hash(&mut h);
        e.image_hash.hash(&mut h);
    }
    h.finish()
}

fn hash_media_state(media: &MediaState) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    media.has_session.hash(&mut h);
    media.is_playing.hash(&mut h);
    media.title.hash(&mut h);
    media.artist.hash(&mut h);
    media.source.hash(&mut h);
    media.active_session_id.hash(&mut h);
    media.can_seek.hash(&mut h);
    ((media.position_sec * 2.0).round() as i64).hash(&mut h);
    ((media.duration_sec * 2.0).round() as i64).hash(&mut h);
    media.thumbnail.as_deref().map(str::len).hash(&mut h);
    media.thumbnail.as_deref().and_then(|s| s.get(..48)).hash(&mut h);
    media.sessions.len().hash(&mut h);
    for s in &media.sessions {
        s.id.hash(&mut h);
        s.app_name.hash(&mut h);
        s.title.hash(&mut h);
        s.artist.hash(&mut h);
        s.is_playing.hash(&mut h);
        s.is_current.hash(&mut h);
    }
    h.finish()
}

fn emit_start_config_if_dirty(app: &AppHandle, state: &AppState, cfg: &TestBarConfig) {
    let dirty = {
        let mut sent = lock_unpoisoned(&state.start_sent);
        if sent.config_rev == Some(cfg.revision) {
            false
        } else {
            sent.config_rev = Some(cfg.revision);
            true
        }
    };
    if dirty {
        let _ = app.emit_to("start", "config-updated", cfg);
    }
}

fn emit_start_windows_if_dirty(app: &AppHandle, state: &AppState, groups: &[AppWindowGroup]) {
    let fp = compute_windows_fingerprint(groups);
    let dirty = {
        let mut sent = lock_unpoisoned(&state.start_sent);
        if sent.windows_fp.as_ref() == Some(&fp) {
            false
        } else {
            sent.windows_fp = Some(fp);
            true
        }
    };
    if dirty {
        let _ = app.emit_to("start", "windows-updated", groups);
    }
}

fn emit_start_clips_if_dirty(app: &AppHandle, state: &AppState, clips: &[ClipboardEntry]) {
    let sig = hash_clipboard_entries(clips);
    let dirty = {
        let mut sent = lock_unpoisoned(&state.start_sent);
        if sent.clips_sig == Some(sig) {
            false
        } else {
            sent.clips_sig = Some(sig);
            true
        }
    };
    if dirty {
        let _ = app.emit_to("start", "clipboard-updated", clips);
    }
}

fn emit_clipboard_hud_if_dirty(app: &AppHandle, state: &AppState, clips: &[ClipboardEntry]) {
    let sig = hash_clipboard_entries(clips);
    let dirty = {
        let mut sent = lock_unpoisoned(&state.clipboard_sent_sig);
        if *sent == Some(sig) {
            false
        } else {
            *sent = Some(sig);
            true
        }
    };
    if dirty {
        let _ = app.emit_to("clipboard", "clipboard-updated", clips);
    }
}

fn emit_clipboard_updates_if_visible(app: &AppHandle, state: &AppState, clips: &[ClipboardEntry]) {
    let (start_vis, hud_vis) = {
        let coord = lock_unpoisoned(&state.coordinator);
        (
            should_emit_start_clipboard_update(&coord),
            coord.is_window_visible("clipboard"),
        )
    };
    if start_vis {
        emit_start_clips_if_dirty(app, state, clips);
    }
    if hud_vis {
        emit_clipboard_hud_if_dirty(app, state, clips);
    }
}

fn emit_start_media_if_dirty(app: &AppHandle, state: &AppState, media: &MediaState) {
    let sig = hash_media_state(media);
    let dirty = {
        let mut sent = lock_unpoisoned(&state.start_sent);
        if sent.media_sig == Some(sig) {
            false
        } else {
            sent.media_sig = Some(sig);
            true
        }
    };
    if dirty {
        let _ = app.emit_to("start", "media-updated", media);
    }
}

fn emit_start_audio_if_dirty(app: &AppHandle, state: &AppState, aud: &AudioState) {
    let dirty = {
        let mut sent = lock_unpoisoned(&state.start_sent);
        if sent.audio.as_ref().is_some_and(|prev| prev.structurally_eq(aud)) {
            false
        } else {
            sent.audio = Some(aud.clone());
            true
        }
    };
    if dirty {
        let _ = app.emit_to("start", "audio-mixer-updated", aud);
    }
}

fn emit_flyout_audio_if_dirty(app: &AppHandle, state: &AppState, aud: &AudioState) {
    let dirty = {
        let mut sent = lock_unpoisoned(&state.flyout_sent_audio);
        if sent.as_ref().is_some_and(|prev| prev.structurally_eq(aud)) {
            false
        } else {
            *sent = Some(aud.clone());
            true
        }
    };
    if dirty {
        let _ = app.emit_to("flyout", "audio-mixer-updated", aud);
    }
}

fn emit_flyout_media_if_dirty(app: &AppHandle, state: &AppState, media: &MediaState) {
    let sig = hash_media_state(media);
    let dirty = {
        let mut sent = lock_unpoisoned(&state.flyout_sent_media_sig);
        if *sent == Some(sig) {
            false
        } else {
            *sent = Some(sig);
            true
        }
    };
    if dirty {
        let _ = app.emit_to("flyout", "media-updated", media);
    }
}

fn sample_telemetry_with_icon_sources(state: &AppState) -> TelemetryState {
    let pid_to_hwnd = {
        let groups = lock_unpoisoned(&state.last_window_groups);
        build_pid_to_hwnd_map(&groups)
    };
    let (telem, sources) = CollectorService::sample_legacy_telemetry(&state.icon_cache, &pid_to_hwnd);
    state.register_icon_sources(sources);
    telem
}

#[derive(Default)]
struct SensorPollCache {
    nvme: Option<(std::time::Instant, Vec<sensors::NvmeDriveTemp>)>,
    acpi: Option<(std::time::Instant, Option<f32>)>,
    tier2: Option<(std::time::Instant, Option<sensors::Tier2BridgeReading>)>,
    tier3_status: Option<(std::time::Instant, sensors::Tier3SensorStatusInfo)>,
    tier3_cpu: Option<(std::time::Instant, Option<(f32, String)>)>,
}

static SENSOR_POLL_CACHE: OnceLock<Mutex<SensorPollCache>> = OnceLock::new();

fn invalidate_sensor_poll_cache() {
    if let Some(lock) = SENSOR_POLL_CACHE.get() {
        *lock_unpoisoned(lock) = SensorPollCache::default();
    }
}

fn sample_sensor_layer_cached(
    state: &AppState,
    force_refresh: bool,
) -> sensors::SensorLayerSnapshot {
    let requested_tier = {
        let cfg = lock_unpoisoned(&state.config);
        sensors::SensorTierMode::parse(&cfg.task_manager.sensor_tier)
    };
    let helper_ready = helper_ready_for_rpc(state);
    let cache_lock = SENSOR_POLL_CACHE.get_or_init(|| Mutex::new(SensorPollCache::default()));

    let (need_nvme, cached_nvme, need_acpi, cached_acpi, need_t2, cached_t2, need_t3_st, cached_t3_st) = {
        let g = lock_unpoisoned(cache_lock);
        let need_nvme = helper_ready
            && (force_refresh
                || g.nvme
                    .as_ref()
                    .is_none_or(|(at, _)| at.elapsed() >= std::time::Duration::from_secs(5)));
        let need_acpi = force_refresh
            || g.acpi
                .as_ref()
                .is_none_or(|(at, _)| at.elapsed() >= std::time::Duration::from_secs(2));
        let need_t2 = requested_tier != sensors::SensorTierMode::Tier1
            && (force_refresh
                || g.tier2
                    .as_ref()
                    .is_none_or(|(at, _)| at.elapsed() >= std::time::Duration::from_millis(900)));
        let need_t3_st = helper_ready
            && (force_refresh
                || g.tier3_status
                    .as_ref()
                    .is_none_or(|(at, _)| at.elapsed() >= std::time::Duration::from_secs(8)));
        (
            need_nvme,
            if helper_ready {
                g.nvme.as_ref().map(|(_, v)| v.clone()).unwrap_or_default()
            } else {
                Vec::new()
            },
            need_acpi,
            g.acpi.as_ref().and_then(|(_, v)| *v),
            need_t2,
            g.tier2.as_ref().and_then(|(_, v)| v.clone()),
            need_t3_st,
            if helper_ready {
                g.tier3_status
                    .as_ref()
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default()
            } else {
                sensors::Tier3SensorStatusInfo::default()
            },
        )
    };

    let nvme_temps = if !helper_ready {
        Vec::new()
    } else if need_nvme {
        state
            .helper
            .read_nvme_temps_if_connected()
            .into_iter()
            .map(|r| sensors::NvmeDriveTemp {
                drive_index: r.drive_index,
                model: if r.model.is_empty() {
                    format!("NVMe #{}", r.drive_index)
                } else {
                    r.model
                },
                temp_c: r.temp_c,
            })
            .collect()
    } else {
        cached_nvme
    };

    let acpi_cpu = if need_acpi {
        sensors::probe_acpi_cpu_temp()
    } else {
        cached_acpi
    };

    let tier2_reading = if requested_tier == sensors::SensorTierMode::Tier1 {
        None
    } else if need_t2 {
        sensors::probe_tier2_bridges()
    } else {
        cached_t2
    };

    let tier3_status = if need_t3_st {
        if helper_ready {
            state
                .helper
                .manage_tier3_sensor(elevated_helper::Tier3SensorAction::Status, Vec::new())
                .unwrap_or_default()
        } else {
            sensors::Tier3SensorStatusInfo::default()
        }
    } else {
        cached_t3_st
    };

    let tier3_cpu = if requested_tier == sensors::SensorTierMode::Tier3
        && helper_ready
        && tier3_status.active
    {
        let need_t3_cpu = {
            let g = lock_unpoisoned(cache_lock);
            force_refresh
                || g.tier3_cpu
                    .as_ref()
                    .is_none_or(|(at, _)| at.elapsed() >= std::time::Duration::from_millis(850))
        };
        if need_t3_cpu {
            let read = state.helper.read_tier3_cpu_temp_if_connected();
            lock_unpoisoned(cache_lock).tier3_cpu = Some((std::time::Instant::now(), read.clone()));
            read
        } else {
            lock_unpoisoned(cache_lock)
                .tier3_cpu
                .as_ref()
                .and_then(|(_, v)| v.clone())
        }
    } else {
        None
    };

    {
        let mut g = lock_unpoisoned(cache_lock);
        let now = std::time::Instant::now();
        if !helper_ready {
            g.nvme = None;
            g.tier3_cpu = None;
            g.tier3_status = None;
        } else if need_nvme {
            g.nvme = Some((now, nvme_temps.clone()));
        }
        if need_acpi {
            g.acpi = Some((now, acpi_cpu));
        }
        if need_t2 {
            g.tier2 = Some((now, tier2_reading.clone()));
        }
        if helper_ready && need_t3_st {
            g.tier3_status = Some((now, tier3_status.clone()));
        }
    }

    sensors::assemble_sensor_layer_snapshot(
        requested_tier,
        acpi_cpu,
        nvme_temps,
        tier2_reading,
        tier3_cpu,
        tier3_status,
    )
}

fn sample_unified_telemetry_with_icon_sources(
    state: &AppState,
    min_interval: std::time::Duration,
    force_sensors: bool,
) -> UnifiedTelemetrySnapshot {
    let pid_to_hwnd = {
        let groups = lock_unpoisoned(&state.last_window_groups);
        build_pid_to_hwnd_map(&groups)
    };
    let sensor_snap = sample_sensor_layer_cached(state, force_sensors);
    let (snap, sources) = CollectorService::sample_unified_with_sensors(
        &state.icon_cache,
        &pid_to_hwnd,
        min_interval,
        sensor_snap,
    );
    state.register_icon_sources(sources);
    snap
}

fn sample_processes_with_icon_sources(
    state: &AppState,
    min_interval: std::time::Duration,
) -> TaskManagerProcessesSnapshot {
    let helper_status = state.helper.status();
    let etw_rates = state.helper.etw_net_rates_snapshot();
    let own_pid = telemetry::current_process_pid();
    let watchdog_pid = win_shell::watchdog_pid();
    let (snap, sources) = CollectorService::sample_processes(
        min_interval,
        etw_rates.as_ref(),
        own_pid,
        helper_status.helper_pid,
        watchdog_pid,
    );
    // Register lazy (icon_key, exe_path) pairs only — zero eager SHGetFileInfoW extraction across 300+ rows.
    state.register_icon_sources(sources);
    snap
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn monotonic_ms() -> u64 {
    MONOTONIC_EPOCH
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
}

fn win_hwnd(win: &WebviewWindow) -> Option<isize> {
    win.hwnd().ok().map(|h| h.0 as isize)
}

fn is_overlay_still_foreground(app: &AppHandle, label: &str) -> bool {
    app.get_webview_window(label)
        .and_then(|w| win_hwnd(&w))
        .is_some_and(win_shell::is_foreground_window_or_child)
}

fn current_hotkey_and_osd_relay_mask() -> u32 {
    let mut mask = win_shell::hotkey_router_mask();
    if win_shell::osd_swallow_volume_keys() {
        mask |= win_shell::HOTKEY_MASK_OSD_SWALLOW_VOLUME;
    }
    mask
}

fn teardown_alttab_helper_and_thumbs(st: &AppState, dispatch_helper_sync: bool) {
    dwm_thumbs::hide_and_clear();
    lock_unpoisoned(&st.alttab_session).close();
    let was_helper_owned = win_shell::take_alttab_helper_owns_session();
    win_shell::clear_alttab_session_active();
    if was_helper_owned {
        let relay_gen = st.helper.mark_alttab_relay_active(false);
        if dispatch_helper_sync {
            let helper_clone = Arc::clone(&st.helper);
            let mask = current_hotkey_and_osd_relay_mask();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                helper_clone.sync_hotkey_relay_if_gen(mask, false, relay_gen);
            });
        }
    }
}

/// Idempotent full shell teardown shared across exit, restart/update, AppBar abort, and emergency restore (`AD-2`, `AD-12`).
fn shutdown_shell_subsystems(app: &AppHandle, wait_helper: bool) {
    static SHELL_SHUTDOWN_DONE: AtomicBool = AtomicBool::new(false);
    if SHELL_SHUTDOWN_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let st = app.state::<AppState>();
    tools_commands::shutdown();
    st.tm_poller.stop();
    if wait_helper {
        // AD-11 §1: gracefully shut down Elevated Helper and wait <= 2s before binary replacement
        let _ = st
            .helper
            .shutdown_helper_and_wait(std::time::Duration::from_secs(2));
    } else {
        st.helper.detach_and_stop_relay();
    }
    quick_toggles::shutdown();
    system_widgets::stop_brightness_watcher();
    dwm_thumbs::shutdown();
    backdrop::shutdown();
    default_explorer::stop_open_folder_pipe_server();
    default_explorer::unregister_default_file_manager();
    tray_spy::stop_tray_spy();
    win_shell::stop_shell_hook_thread();
    if st.hide_native {
        win_shell::restore_native_taskbar();
    }
}

/// Shared emergency recovery routine (`Ctrl+Alt+Shift+Esc`, `AD-2`) invoked from both the
/// Medium-IL shell hook and the Elevated Helper relay (`HIGH-2`).
fn trigger_emergency_restore(app: &AppHandle) {
    tools_commands::emergency_dismiss_all();
    default_explorer::unregister_default_file_manager();
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        shutdown_shell_subsystems(&h, false);
        h.exit(0);
    });
}

fn primary_taskbar_dpi(app: &AppHandle) -> u32 {
    app.state::<AppState>()
        .current_dpi_override()
        .unwrap_or_else(win_shell::primary_monitor_dpi)
        .max(96)
}

/// DPI-only scale factor for `taskbar` (neutralizes Windows Accessibility `TextScaleFactor`).
fn primary_taskbar_scale_factor(app: &AppHandle) -> f64 {
    effective_taskbar_dpi_scale(
        app.state::<AppState>().current_dpi_override(),
        win_shell::primary_monitor_dpi() as f64 / 96.0,
    )
}

/// Effective scale factor for `start` and `flyout` (preserves Windows Accessibility `TextScaleFactor`).
fn scale_factor(app: &AppHandle) -> f64 {
    let dpi_override = app.state::<AppState>().current_dpi_override();
    let fallback_sf = win_shell::primary_monitor_dpi() as f64 / 96.0;
    let text_scale = win_shell::windows_text_scale_factor();
    effective_taskbar_scale_factor(dpi_override, fallback_sf, text_scale)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowItemDigest {
    hwnd: isize,
    title: String,
    is_active: bool,
    is_minimized: bool,
    is_topmost: bool,
    monitor: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowGroupDigest {
    key: String,
    name: String,
    aumid: Option<String>,
    icon_key: Option<String>,
    is_active: bool,
    windows: Vec<WindowItemDigest>,
}

pub(crate) type WindowsFingerprint = Vec<WindowGroupDigest>;

fn compute_windows_fingerprint(groups: &[AppWindowGroup]) -> WindowsFingerprint {
    groups
        .iter()
        .map(|g| WindowGroupDigest {
            key: g.key.clone(),
            name: g.name.clone(),
            aumid: g.aumid.clone(),
            icon_key: g.icon_key.clone(),
            is_active: g.is_active,
            windows: g
                .windows
                .iter()
                .map(|w| WindowItemDigest {
                    hwnd: w.hwnd,
                    title: w.title.clone(),
                    is_active: w.is_active,
                    is_minimized: w.is_minimized,
                    is_topmost: w.is_topmost,
                    monitor: w.monitor.clone(),
                })
                .collect(),
        })
        .collect()
}

fn diff_window_update_targets_with_secondary(
    last_fp: &mut Option<WindowsFingerprint>,
    groups: &[AppWindowGroup],
    coord: &WindowCoordinator,
    secondary_taskbar_visible: bool,
) -> Option<Vec<&'static str>> {
    let fp = compute_windows_fingerprint(groups);
    if last_fp.as_ref() == Some(&fp) {
        return None;
    }
    *last_fp = Some(fp);
    Some(coord.windows_update_targets_with_secondary(secondary_taskbar_visible))
}

#[cfg(test)]
fn diff_window_update_targets(
    last_fp: &mut Option<WindowsFingerprint>,
    groups: &[AppWindowGroup],
    coord: &WindowCoordinator,
) -> Option<Vec<&'static str>> {
    diff_window_update_targets_with_secondary(last_fp, groups, coord, false)
}

/// Diff-gates lightweight `audio-master-updated` emissions and targets ONLY visible surfaces (AD-6).
fn diff_audio_master_targets(
    last: &mut Option<AudioMasterState>,
    current: &AudioMasterState,
    coord: &WindowCoordinator,
    secondary_taskbar_visible: bool,
) -> Option<Vec<&'static str>> {
    if last.as_ref() == Some(current) {
        return None;
    }
    *last = Some(current.clone());
    Some(coord.audio_master_targets_with_secondary(secondary_taskbar_visible))
}

/// Diff-gates full `audio-mixer-updated` emissions and targets ONLY `"start"` / `"flyout(sound)"` (AD-6).
/// Returns `None` without advancing `last` when no mixer-capable surface is visible.
fn diff_audio_mixer_targets(
    last: &mut Option<AudioState>,
    current: &AudioState,
    coord: &WindowCoordinator,
) -> Option<Vec<&'static str>> {
    let targets = coord.audio_mixer_targets();
    if targets.is_empty() {
        *last = None;
        return None;
    }
    if last.as_ref().is_some_and(|prev| prev.structurally_eq(current)) {
        return None;
    }
    *last = Some(current.clone());
    Some(targets)
}

fn emit_audio_state_targeted(app: &AppHandle, audio_state: &AudioState) {
    let st = app.state::<AppState>();
    let sec_vis = st.secondary_taskbar_visible.load(Ordering::Acquire);
    let (master_targets, mixer_targets) = {
        let coord = lock_unpoisoned(&st.coordinator);
        (
            coord.audio_master_targets_with_secondary(sec_vis),
            coord.audio_mixer_targets(),
        )
    };
    let master = audio_state.to_master_state();
    for target in master_targets {
        let _ = app.emit_to(target, "audio-master-updated", &master);
    }
    for target in mixer_targets {
        if target == "start" {
            lock_unpoisoned(&st.start_sent).audio = Some(audio_state.clone());
        } else if target == "flyout" {
            *lock_unpoisoned(&st.flyout_sent_audio) = Some(audio_state.clone());
        }
        let _ = app.emit_to(target, "audio-mixer-updated", audio_state);
    }
}

fn emit_session_alerts_if_calendar_open(app: &AppHandle) {
    let is_cal = lock_unpoisoned(&app.state::<AppState>().coordinator).active_flyout()
        == Some(FlyoutKind::Calendar);
    if is_cal {
        let alerts = system_widgets::get_session_alerts();
        let _ = app.emit_to("flyout", "session-alerts-updated", &alerts);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SlowPollPlan {
    poll_media: bool,
    poll_telemetry: bool,
    poll_peripherals: bool,
    enforce_hide_native: bool,
}

/// Pure gating policy for hidden-window slow-poller suppression (AD-6, NFR-03):
/// Start-only live widgets (`media`, `telemetry`, `peripherals`) are ONLY polled and emitted
/// while the `start` window is actually visible.
fn should_poll_start_widgets(coord: &WindowCoordinator) -> bool {
    coord.is_start_visible()
}

/// Clipboard listener stays active continuously in Rust, but only emits `clipboard-updated`
/// over IPC when `"start"` is currently visible (show-time hydration pushes the full vault).
fn should_emit_start_clipboard_update(coord: &WindowCoordinator) -> bool {
    coord.is_start_visible()
}

fn plan_slow_poll_tick(coord: &WindowCoordinator, tick: u64, hide_native: bool) -> SlowPollPlan {
    let start_visible = should_poll_start_widgets(coord);
    SlowPollPlan {
        poll_media: start_visible,
        poll_telemetry: start_visible && tick % 2 == 0,
        poll_peripherals: start_visible && tick % 10 == 0,
        enforce_hide_native: hide_native && tick % 10 == 0,
    }
}

fn emit_start_surface_state_if_changed(
    app: &AppHandle,
    state: &AppState,
    next: coordinator::StartSurfaceStateDto,
) {
    let changed = {
        let mut slot = lock_unpoisoned(&state.last_emitted_start_surface);
        if *slot == next {
            false
        } else {
            *slot = next.clone();
            true
        }
    };
    if changed {
        let _ = app.emit("start-surface-state", &next);
    }
}

fn dispatch_coordinator<F>(
    app: &AppHandle,
    flyout_req: Option<&FlyoutRequest>,
    transition: F,
) -> CoordinatorActions
where
    F: FnOnce(&mut WindowCoordinator) -> CoordinatorActions,
{
    let state = app.state::<AppState>();
    let (actions, next_surface) = {
        let mut coord = lock_unpoisoned(&state.coordinator);
        let act = transition(&mut coord);
        state.sync_overlay_flag(&coord);
        (act, coord.start_surface_state())
    };
    apply_coordinator_actions(app, &actions, flyout_req);
    emit_start_surface_state_if_changed(app, &state, next_surface);
    actions
}

#[cfg(test)]
fn apply_fullscreen_snapshot(
    state: &AppState,
    hint_entering: Option<bool>,
    snap: &win_shell::FullscreenSnapshot,
) -> CoordinatorActions {
    let mut coord = lock_unpoisoned(&state.coordinator);
    let act = match hint_entering {
        Some(entering) => coord.on_appbar_fullscreen_hint(
            entering,
            snap.notification_state,
            snap.foreground.as_ref(),
            snap.primary_monitor,
        ),
        None => coord.reevaluate_fullscreen(
            snap.notification_state,
            snap.foreground.as_ref(),
            snap.primary_monitor,
        ),
    };
    state.sync_overlay_flag(&coord);
    act
}

fn reevaluate_fullscreen(app: &AppHandle, _hint_entering: Option<bool>) -> CoordinatorActions {
    let (per_mon, fg_is_own) = win_shell::detect_fullscreen_per_monitor_with_fg();
    let state = app.state::<AppState>();
    let (actions, next_surface) = {
        let mut coord = lock_unpoisoned(&state.coordinator);
        let act = coord.reevaluate_fullscreen_per_monitor_with_fg(per_mon, fg_is_own, monotonic_ms());
        state.sync_overlay_flag(&coord);
        (act, coord.start_surface_state())
    };
    apply_coordinator_actions(app, &actions, None);
    emit_start_surface_state_if_changed(app, &state, next_surface);
    reconcile_idle_osd_and_fullscreen_surfaces(
        app,
        actions.taskbar_visible.is_none(),
        actions.secondary_taskbar_visible.is_none(),
    );
    actions
}

fn active_shell_window_rects(app: &AppHandle) -> Vec<PixelRect> {
    let st = app.state::<AppState>();
    let (start_active, flyout_active) = {
        let coord = lock_unpoisoned(&st.coordinator);
        (coord.is_start_visible(), coord.is_flyout_visible())
    };
    let secondary_visible = st.secondary_taskbar_visible.load(Ordering::Acquire);
    let mut rects = Vec::with_capacity(4);
    for (label, include) in [
        ("taskbar", true),
        ("taskbar-secondary", secondary_visible),
        ("start", start_active),
        ("flyout", flyout_active),
    ] {
        if !include {
            continue;
        }
        if let Some(win) = app.get_webview_window(label) {
            if let Some(hwnd) = win_hwnd(&win) {
                if let Some(r) = win_shell::get_window_pixel_rect(hwnd) {
                    rects.push(r);
                }
            }
        }
    }
    rects
}

fn is_cursor_on_taskbar_surface(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let (show_primary, show_secondary) = {
        let coord = lock_unpoisoned(&st.coordinator);
        (
            coord.should_show_taskbar(),
            coord.should_show_secondary_taskbar() && st.secondary_taskbar_visible.load(Ordering::Acquire),
        )
    };
    let mut rects = Vec::with_capacity(2);
    for (label, include) in [
        ("taskbar", show_primary),
        ("taskbar-secondary", show_secondary),
    ] {
        if !include {
            continue;
        }
        if let Some(win) = app.get_webview_window(label) {
            if let Some(hwnd) = win_hwnd(&win) {
                if let Some(r) = win_shell::get_window_pixel_rect(hwnd) {
                    rects.push(r);
                }
            }
        }
    }
    win_shell::is_cursor_in_any_rect(&rects)
}

fn is_focus_or_cursor_on_shell_surface(
    app: &AppHandle,
    include_preview_flyout: bool,
    include_start: bool,
) -> bool {
    let st = app.state::<AppState>();
    let (start_vis, active_flyout, show_primary, show_secondary) = {
        let coord = lock_unpoisoned(&st.coordinator);
        (
            coord.is_start_visible(),
            coord.active_flyout(),
            coord.should_show_taskbar(),
            coord.should_show_secondary_taskbar() && st.secondary_taskbar_visible.load(Ordering::Acquire),
        )
    };
    let include_flyout = include_preview_flyout && active_flyout == Some(FlyoutKind::Preview);
    let mut hwnds = Vec::with_capacity(4);
    let mut rects = Vec::with_capacity(4);
    for (label, include) in [
        ("taskbar", show_primary),
        ("taskbar-secondary", show_secondary),
        ("flyout", include_flyout),
        ("start", include_start && start_vis),
    ] {
        if !include {
            continue;
        }
        if let Some(win) = app.get_webview_window(label) {
            if let Some(hwnd) = win_hwnd(&win) {
                hwnds.push(hwnd);
                if let Some(r) = win_shell::get_window_pixel_rect(hwnd) {
                    rects.push(r);
                }
            }
        }
    }
    win_shell::is_foreground_hwnd_any(&hwnds)
        || (win_shell::is_any_mouse_button_down() && win_shell::is_cursor_in_any_rect(&rects))
}

/// DPI-only scale factor (used by `taskbar` & `taskbar-secondary` where `TextScaleFactor` is neutralized).
fn effective_taskbar_dpi_scale(dpi_override: Option<u32>, fallback_sf: f64) -> f64 {
    if let Some(dpi) = dpi_override.filter(|&d| d > 0) {
        dpi as f64 / 96.0
    } else if fallback_sf.is_finite() && fallback_sf > 0.0 {
        fallback_sf
    } else {
        1.0
    }
}

/// Effective scale factor including Windows Accessibility `TextScaleFactor` (used by `start` & `flyout`).
fn effective_taskbar_scale_factor(
    dpi_override: Option<u32>,
    fallback_sf: f64,
    text_scale: f64,
) -> f64 {
    let base_dpi_sf = effective_taskbar_dpi_scale(dpi_override, fallback_sf);
    let ts = if text_scale.is_finite() && text_scale > 0.0 {
        text_scale.clamp(1.0, 2.25)
    } else {
        1.0
    };
    base_dpi_sf * ts
}

fn compute_taskbar_bounds(
    mon: win_shell::MonitorRect,
    sf: f64,
    bar_mode: &str,
    logical_content_w: i32,
) -> PixelRect {
    let sf = if sf.is_finite() && sf > 0.0 { sf } else { 1.0 };
    let mon_w = mon.width.max(0);
    let mon_h = mon.height.max(0);
    if BarMode::from_config_str(bar_mode) == BarMode::Edge {
        let h = ((DOCK_BAR_LOGICAL_HEIGHT * sf).round() as i32).clamp(0, mon_h);
        PixelRect::new(mon.left, mon.bottom - h, mon.left + mon_w, mon.bottom)
    } else {
        // Dock mode: unconstrained capsule width + 32px (16px left + 16px right) transparent shadow padding;
        // 80px logical height = 16px top + 52px locked bar + 12px bottom float (AD-8 §4).
        let desired_w = ((logical_content_w.clamp(DOCK_MIN_CONTENT_WIDTH_LOGICAL, 2400)
            + DOCK_HORIZONTAL_PADDING_LOGICAL) as f64
            * sf)
            .round() as i32;
        let max_w = (mon_w - 16).max(0);
        let w = desired_w.clamp(0, max_w);
        let h = ((DOCK_WINDOW_LOGICAL_HEIGHT * sf).round() as i32).clamp(0, mon_h);
        let x = mon.left + (mon_w - w) / 2;
        let y = mon.bottom - h;
        PixelRect::new(x, y, x + w, y + h)
    }
}

/// Computes physical screen bounds for a secondary monitor taskbar using that monitor's
/// pure physical DPI (`dpi / 96.0`, neutralizing Windows Accessibility `TextScaleFactor`),
/// clamped cleanly within `mon.width - 16`.
pub fn compute_secondary_taskbar_bounds(
    mon: win_shell::MonitorRect,
    _text_scale: f64,
    bar_mode: &str,
    logical_content_w: i32,
) -> PixelRect {
    let sf = (mon.dpi.max(96) as f64) / 96.0;
    compute_taskbar_bounds(mon, sf, bar_mode, logical_content_w)
}

fn compute_start_bounds(mon: win_shell::MonitorRect, sf: f64) -> PixelRect {
    let sf = if sf.is_finite() && sf > 0.0 { sf } else { 1.0 };
    let tb_sf = (mon.dpi.max(96) as f64) / 96.0;
    let mon_w = mon.width.max(0);
    let mon_h = mon.height.max(0);
    let avail_w = ((mon_w as f64 / sf) - 24.0).max(320.0);
    let avail_h = ((mon_h as f64 / sf) - 80.0).max(320.0);
    let logical_w = avail_w.min(START_DEFAULT_LOGICAL_WIDTH);
    let logical_h = avail_h.min(START_DEFAULT_LOGICAL_HEIGHT);
    let max_w_px = (mon_w - 16).max(0);
    let max_h_px = (mon_h - 16).max(0);
    let w_px = ((logical_w * sf).round() as i32).clamp(0, max_w_px);
    let h_px = ((logical_h * sf).round() as i32).clamp(0, max_h_px);
    // Keep outer HWND bottom strictly above the taskbar button band (0px click overlap)
    // while floating cleanly above the 58px + 9px Dock (67px).
    let bar_gap = (61.0 * tb_sf).round() as i32;
    let x_px = mon.left + (mon_w - w_px) / 2;
    let y_px = (mon.bottom - bar_gap - h_px).max(mon.top + 8);
    PixelRect::new(x_px, y_px, x_px + w_px, y_px + h_px)
}

/// Applies Win32 HWND bounds and topmost Z-order in a single atomic `SetWindowPos` call
/// without activating or forcing hidden windows visible (AD-1).
fn apply_webview_bounds(_win: &WebviewWindow, hwnd: isize, x: i32, y: i32, w: i32, h: i32) {
    let w_clamped = w.max(1);
    let h_clamped = h.max(1);
    win_shell::set_window_bounds_atomic(hwnd, x, y, w_clamped, h_clamped, true);
}

#[derive(Debug, Clone)]
struct TaskbarLayoutInput {
    bar_mode: String,
    backdrop_style: BackdropStyle,
    resolved_tokens: ResolvedTokens,
    logical_content_w: i32,
    dpi_override: Option<u32>,
}

fn read_taskbar_layout_if_allowed(state: &AppState) -> Option<TaskbarLayoutInput> {
    if !lock_unpoisoned(&state.coordinator).should_apply_taskbar_bounds() {
        return None;
    }
    let bar_mode = lock_unpoisoned(&state.config).bar_mode.clone();
    let (backdrop_style, resolved_tokens) = state.current_backdrop_style_and_tokens();
    let logical_content_w = *lock_unpoisoned(&state.taskbar_content_width);
    Some(TaskbarLayoutInput {
        bar_mode,
        backdrop_style,
        resolved_tokens,
        logical_content_w,
        dpi_override: state.current_dpi_override(),
    })
}

#[cfg(test)]
fn plan_taskbar_bounds_update(
    state: &AppState,
    mon: win_shell::MonitorRect,
    fallback_sf: f64,
    _text_scale: f64,
) -> Option<PixelRect> {
    let input = read_taskbar_layout_if_allowed(state)?;
    let sf = effective_taskbar_dpi_scale(input.dpi_override, fallback_sf);
    Some(compute_taskbar_bounds(
        mon,
        sf,
        &input.bar_mode,
        input.logical_content_w,
    ))
}

fn position_taskbar_window(app: &AppHandle) {
    let st = app.state::<AppState>();
    let Some(input) = read_taskbar_layout_if_allowed(&st) else {
        return;
    };
    let Some(tb) = app.get_webview_window("taskbar") else { return };
    let Some(hwnd) = win_hwnd(&tb) else { return };
    let dpi = primary_taskbar_dpi(app);
    ensure_taskbar_dpi_only_scale(&tb, &st.primary_taskbar_raster_dpi, dpi);
    let sf = effective_taskbar_dpi_scale(input.dpi_override, dpi as f64 / 96.0);
    let mon = win_shell::primary_monitor_rect();

    let rect = compute_taskbar_bounds(mon, sf, &input.bar_mode, input.logical_content_w);

    // Never force visibility here so fullscreen suppression cannot leak on bounds updates.
    apply_webview_bounds(&tb, hwnd, rect.left, rect.top, rect.width(), rect.height());
    let (insets, radius) =
        taskbar_backdrop_insets_and_radius(&input.bar_mode, sf, &input.resolved_tokens);
    let visible_now = win_shell::is_window_visible(hwnd);
    backdrop::attach_or_sync(
        "taskbar",
        hwnd,
        rect,
        insets,
        radius,
        input.backdrop_style,
        visible_now,
    );
}

fn resolve_secondary_taskbar_content_width(state: &AppState) -> i32 {
    lock_unpoisoned(&state.secondary_taskbar_content_width)
        .unwrap_or(SECONDARY_DOCK_DEFAULT_CONTENT_WIDTH_LOGICAL)
}

fn position_secondary_taskbar_window(app: &AppHandle) {
    let st = app.state::<AppState>();
    if !lock_unpoisoned(&st.coordinator).should_apply_secondary_taskbar_bounds() {
        return;
    }
    let (bar_mode, sec_mode) = {
        let cfg = lock_unpoisoned(&st.config);
        (cfg.bar_mode.clone(), cfg.secondary_taskbar_mode.clone())
    };
    let (backdrop_style, resolved_tokens) = st.current_backdrop_style_and_tokens();
    if sec_mode != config::SECONDARY_TASKBAR_MODE_TESTBAR {
        return;
    }
    let Some(sec_mon) = win_shell::secondary_monitor_rects().into_iter().next() else {
        return;
    };
    let Some(tb2) = app.get_webview_window("taskbar-secondary") else {
        return;
    };
    let Some(hwnd) = win_hwnd(&tb2) else { return };
    ensure_taskbar_dpi_only_scale(&tb2, &st.secondary_taskbar_raster_dpi, sec_mon.dpi);
    let logical_w = resolve_secondary_taskbar_content_width(&st);
    let sf = (sec_mon.dpi.max(96) as f64) / 96.0;
    let rect = compute_secondary_taskbar_bounds(sec_mon, 1.0, &bar_mode, logical_w);
    apply_webview_bounds(&tb2, hwnd, rect.left, rect.top, rect.width(), rect.height());
    let (insets, radius) = taskbar_backdrop_insets_and_radius(&bar_mode, sf, &resolved_tokens);
    let visible_now = win_shell::is_window_visible(hwnd);
    backdrop::attach_or_sync(
        "taskbar-secondary",
        hwnd,
        rect,
        insets,
        radius,
        backdrop_style,
        visible_now,
    );
}

fn sync_secondary_taskbar(app: &AppHandle) {
    let st = app.state::<AppState>();
    let (cfg_snapshot, bar_mode, sec_mode) = {
        let cfg = lock_unpoisoned(&st.config);
        (
            cfg.clone(),
            cfg.bar_mode.clone(),
            cfg.secondary_taskbar_mode.clone(),
        )
    };
    let theme_snapshot = st.current_theme_snapshot();
    let backdrop_style = BackdropStyle::from_theme(&theme_snapshot);
    win_shell::apply_secondary_taskbar_mode_to_native(&sec_mode, st.hide_native);

    let Some(tb2) = app.get_webview_window("taskbar-secondary") else {
        st.secondary_taskbar_visible.store(false, Ordering::Release);
        backdrop::set_visible("taskbar-secondary", false);
        return;
    };
    let Some(hwnd) = win_hwnd(&tb2) else {
        st.secondary_taskbar_visible.store(false, Ordering::Release);
        backdrop::set_visible("taskbar-secondary", false);
        return;
    };

    let sec_allowed = lock_unpoisoned(&st.coordinator).should_show_secondary_taskbar();
    let sec_mon = win_shell::secondary_monitor_rects().into_iter().next();
    if sec_mode == config::SECONDARY_TASKBAR_MODE_TESTBAR && sec_allowed {
        if let Some(mon) = sec_mon {
            ensure_taskbar_dpi_only_scale(&tb2, &st.secondary_taskbar_raster_dpi, mon.dpi);
            let logical_w = resolve_secondary_taskbar_content_width(&st);
            let sf = (mon.dpi.max(96) as f64) / 96.0;
            let rect = compute_secondary_taskbar_bounds(mon, 1.0, &bar_mode, logical_w);
            apply_webview_bounds(&tb2, hwnd, rect.left, rect.top, rect.width(), rect.height());
            let was_visible = st.secondary_taskbar_visible.swap(true, Ordering::AcqRel);
            if !was_visible {
                set_webview_memory_low(&tb2, false);
            }
            set_webview_controller_visible(&tb2, true);
            win_shell::set_window_visible(hwnd, true, true);
            let (insets, radius) =
                taskbar_backdrop_insets_and_radius(&bar_mode, sf, &theme_snapshot.resolved_tokens);
            backdrop::attach_or_sync(
                "taskbar-secondary",
                hwnd,
                rect,
                insets,
                radius,
                backdrop_style,
                true,
            );
            backdrop::sync_z_order("taskbar-secondary", hwnd);
            if !was_visible {
                let win_snap = lock_unpoisoned(&st.last_window_groups).clone();
                let (start_open, start_gen, start_mon, start_fs_overlay) = {
                    let c = lock_unpoisoned(&st.coordinator);
                    (
                        c.is_start_open(),
                        c.start_anim_gen(),
                        c.start_target_monitor().map(str::to_string),
                        c.is_any_fullscreen_overlay_active(),
                    )
                };
                let _ = app.emit_to("taskbar-secondary", "theme-updated", &theme_snapshot);
                let _ = app.emit_to("taskbar-secondary", "config-updated", &cfg_snapshot);
                let _ = app.emit_to("taskbar-secondary", "windows-updated", &win_snap);
                let _ = app.emit_to(
                    "taskbar-secondary",
                    "start-state",
                    StartStateEvent {
                        open: start_open,
                        gen: start_gen,
                        monitor: start_mon,
                        immediate: false,
                        fullscreen_overlay: start_open && start_fs_overlay,
                    },
                );
            }
            return;
        }
    }

    let was_vis = st.secondary_taskbar_visible.swap(false, Ordering::AcqRel);
    backdrop::set_visible("taskbar-secondary", false);
    set_webview_controller_visible(&tb2, false);
    win_shell::set_window_visible(hwnd, false, true);
    if was_vis {
        set_webview_memory_low(&tb2, true);
    }
}

fn resolve_start_monitor_and_scale(
    app: &AppHandle,
    monitor: Option<&str>,
) -> (win_shell::MonitorRect, f64, Option<String>) {
    if monitor == Some("secondary") {
        if let Some(sec_mon) = win_shell::secondary_monitor_rects().into_iter().next() {
            let text_scale = win_shell::windows_text_scale_factor();
            let sec_sf = coordinator::compute_effective_scale(sec_mon.dpi, text_scale);
            return (sec_mon, sec_sf, Some("secondary".to_string()));
        }
    }
    (
        win_shell::primary_monitor_rect(),
        scale_factor(app),
        Some("primary".to_string()),
    )
}

fn position_start_window_on_monitor(
    app: &AppHandle,
    win: &WebviewWindow,
    hwnd: isize,
    monitor: Option<&str>,
) -> (PixelRect, f64, i32, Option<String>) {
    let (mon, sf, resolved_monitor) = resolve_start_monitor_and_scale(app, monitor);
    let rect = compute_start_bounds(mon, sf);
    apply_webview_bounds(win, hwnd, rect.left, rect.top, rect.width(), rect.height());
    *lock_unpoisoned(&app.state::<AppState>().last_start_rect) = Some(rect);
    (rect, sf, mon.top, resolved_monitor)
}

#[derive(Debug, Clone, Copy)]
struct ComputedFlyoutLayout {
    rect: PixelRect,
    scale_factor: f64,
    anchor_origin_x: f64,
    bottom_anchor_y: i32,
    monitor_top: i32,
    max_h_logical: f64,
}

fn compute_flyout_max_height_logical(mon_h: i32, sf: f64) -> f64 {
    let sf = if sf.is_finite() && sf > 0.0 { sf } else { 1.0 };
    ((mon_h.max(0) as f64 / sf) - 88.0).clamp(240.0, 620.0)
}

fn compute_flyout_anchor_origin_x(
    anchor_screen_x_px: i32,
    win_left_px: i32,
    total_w_logical: f64,
    sf: f64,
) -> f64 {
    let sf = if sf.is_finite() && sf > 0.0 { sf } else { 1.0 };
    let rel = (anchor_screen_x_px - win_left_px) as f64 / sf;
    let pad = FLYOUT_ROOT_PAD_LOGICAL;
    let max_x = (total_w_logical - pad).max(pad);
    rel.clamp(pad, max_x)
}

fn compute_flyout_layout(app: &AppHandle, req: &FlyoutRequest) -> ComputedFlyoutLayout {
    let use_secondary = req.monitor.as_deref() == Some("secondary");
    let (mon, sf, tb_sf, tb_label) = if use_secondary {
        if let Some(sec_mon) = win_shell::secondary_monitor_rects().into_iter().next() {
            let text_scale = win_shell::windows_text_scale_factor();
            let sec_tb_sf = (sec_mon.dpi.max(96) as f64) / 96.0;
            let sec_sf = coordinator::compute_effective_scale(sec_mon.dpi, text_scale);
            (sec_mon, sec_sf, sec_tb_sf, "taskbar-secondary")
        } else {
            (
                win_shell::primary_monitor_rect(),
                scale_factor(app),
                primary_taskbar_scale_factor(app),
                "taskbar",
            )
        }
    } else {
        (
            win_shell::primary_monitor_rect(),
            scale_factor(app),
            primary_taskbar_scale_factor(app),
            "taskbar",
        )
    };

    let anchor_screen_x_px = if !req.anchor_x_logical.is_finite() {
        mon.left + mon.width / 2
    } else if req.anchor_in_taskbar {
        if let Some(tb) = app.get_webview_window(tb_label) {
            let pos = tb.outer_position().map(|p| p.x).unwrap_or(mon.left);
            // Taskbar WebView2 uses DPI-only `tb_sf` (TextScaleFactor neutralized).
            pos + (req.anchor_x_logical * tb_sf).round() as i32
        } else {
            mon.left + mon.width / 2
        }
    } else {
        mon.left + (req.anchor_x_logical * sf).round() as i32
    };

    let max_h_logical = compute_flyout_max_height_logical(mon.height, sf);
    let req_w = req.width.clamp(1, 2000) as f64;
    let req_h = (req.height as f64).clamp(48.0, max_h_logical);
    let total_w_logical = req_w + FLYOUT_ROOT_PAD_TOTAL_LOGICAL;
    let total_h_logical = req_h + FLYOUT_ROOT_PAD_TOTAL_LOGICAL;
    let w_px = (total_w_logical * sf).round() as i32;
    let h_px = (total_h_logical * sf).round() as i32;
    let is_edge =
        BarMode::from_config_str(&lock_unpoisoned(&app.state::<AppState>().config).bar_mode)
            == BarMode::Edge;
    let taskbar_top_px = (if is_edge {
        EDGE_APPBAR_LOGICAL_HEIGHT
    } else {
        DOCK_APPBAR_LOGICAL_HEIGHT
    }) as f64
        * tb_sf;
    let desired_air_gap_px = match req.kind {
        FlyoutKind::Preview => 6.0 * tb_sf,
        _ => 10.0 * tb_sf,
    };
    let flyout_pad_px = FLYOUT_ROOT_PAD_LOGICAL * sf;
    let max_bezel_overlap_px = if is_edge { 5.0 * tb_sf } else { 6.0 * tb_sf };
    let bezel_overlap_px = (flyout_pad_px - desired_air_gap_px).clamp(0.0, max_bezel_overlap_px);
    let bar_gap = (taskbar_top_px - bezel_overlap_px).round() as i32;

    let mut x_px = anchor_screen_x_px - w_px / 2;
    x_px = x_px.clamp(mon.left + 8, (mon.right - w_px - 8).max(mon.left + 8));
    let bottom_anchor_y = mon.bottom - bar_gap;
    let y_px = (bottom_anchor_y - h_px).max(mon.top + 8);
    let anchor_origin_x =
        compute_flyout_anchor_origin_x(anchor_screen_x_px, x_px, total_w_logical, sf);

    ComputedFlyoutLayout {
        rect: PixelRect::new(x_px, y_px, x_px + w_px, y_px + h_px),
        scale_factor: sf,
        anchor_origin_x,
        bottom_anchor_y,
        monitor_top: mon.top,
        max_h_logical,
    }
}

fn position_flyout_window(
    app: &AppHandle,
    win: &WebviewWindow,
    hwnd: isize,
    req: &FlyoutRequest,
) -> ComputedFlyoutLayout {
    let layout = compute_flyout_layout(app, req);
    apply_webview_bounds(
        win,
        hwnd,
        layout.rect.left,
        layout.rect.top,
        layout.rect.width(),
        layout.rect.height(),
    );
    layout
}

/// Clean fast-resize handler for `surface_commit_ack`: windows are shown immediately at 0ms
/// (zero Paint-Sync stall!), and when the frontend reports a `measured_height` differing by
/// >2px we atomically resize the HWND while keeping its bottom edge anchored.
fn apply_surface_measured_height(
    app: &AppHandle,
    surface: &str,
    gen: u64,
    measured_height: Option<f64>,
) {
    let st = app.state::<AppState>();
    // Never prematurely reveal the flyout backdrop on `surface_commit_ack` — wait for
    // `animate_surface_in` so the flyout opens in ONE synchronized spring at exact final height
    // (backed by the 160ms safety fallback so it can never remain hidden).
    let Some(mh) = measured_height.filter(|h| h.is_finite()) else {
        return;
    };
    let (backdrop_style, resolved_tokens) = st.current_backdrop_style_and_tokens();
    match surface {
        "start" => {
            if mh < 240.0 || st.start_anim_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            if !lock_unpoisoned(&st.coordinator).is_start_visible() {
                return;
            }
            let metrics = {
                let slot = lock_unpoisoned(&st.active_start_metrics);
                slot.filter(|m| m.gen == gen)
            };
            let Some(mut m) = metrics else { return };
            let new_h = ((mh.clamp(240.0, m.max_h_logical) + 2.0 * START_ROOT_PAD_LOGICAL)
                * m.scale_factor)
                .round() as i32;
            if (new_h - m.rect.height()).abs() <= 2 {
                return;
            }
            let new_y = (m.bottom_anchor_y - new_h).max(m.monitor_top + 8);
            let new_rect = PixelRect::new(m.rect.left, new_y, m.rect.right, new_y + new_h);
            m.rect = new_rect;
            *lock_unpoisoned(&st.active_start_metrics) = Some(m);
            *lock_unpoisoned(&st.last_start_rect) = Some(new_rect);
            if let Some(win) = app.get_webview_window("start") {
                if let Some(hwnd) = win_hwnd(&win) {
                    apply_webview_bounds(
                        &win,
                        hwnd,
                        new_rect.left,
                        new_rect.top,
                        new_rect.width(),
                        new_rect.height(),
                    );
                    let (insets, radius) =
                        start_backdrop_insets_and_radius(m.scale_factor, &resolved_tokens);
                    let shown = st.start_backdrop_shown_gen.load(Ordering::SeqCst) == gen;
                    backdrop::attach_or_sync(
                        "start",
                        hwnd,
                        new_rect,
                        insets,
                        radius,
                        backdrop_style,
                        shown,
                    );
                }
            }
        }
        "flyout" => {
            if mh < 36.0 || st.flyout_anim_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            let Some(kind) = lock_unpoisoned(&st.coordinator).active_flyout() else {
                return;
            };
            let metrics = {
                let slot = lock_unpoisoned(&st.active_flyout_metrics);
                slot.filter(|m| m.gen == gen)
            };
            let Some(mut m) = metrics else { return };
            let clamped_h = mh.clamp(48.0, m.max_h_logical);
            let new_h = ((clamped_h + FLYOUT_ROOT_PAD_TOTAL_LOGICAL) * m.scale_factor)
                .round() as i32;
            if new_h == m.rect.height() {
                return;
            }
            let new_y = (m.bottom_anchor_y - new_h).max(m.monitor_top + 8);
            let new_rect = PixelRect::new(m.rect.left, new_y, m.rect.right, new_y + new_h);
            m.rect = new_rect;
            *lock_unpoisoned(&st.active_flyout_metrics) = Some(m);
            *lock_unpoisoned(&st.last_flyout_bounds) = Some((kind, new_rect));
            if let Some(req) = lock_unpoisoned(&st.last_flyout_req).as_mut() {
                req.height = clamped_h.round() as i32;
            }
            if let Some(fly) = app.get_webview_window("flyout") {
                if let Some(hwnd) = win_hwnd(&fly) {
                    if tray_menu_session::is_active() {
                        win_shell::set_window_bounds_atomic(
                            hwnd,
                            new_rect.left,
                            new_rect.top,
                            new_rect.width().max(1),
                            new_rect.height().max(1),
                            false,
                        );
                    } else {
                        apply_webview_bounds(
                            &fly,
                            hwnd,
                            new_rect.left,
                            new_rect.top,
                            new_rect.width(),
                            new_rect.height(),
                        );
                    }
                    let (insets, radius) =
                        flyout_backdrop_insets_and_radius(kind, m.scale_factor, &resolved_tokens);
                    let shown = st.flyout_backdrop_shown_gen.load(Ordering::SeqCst) == gen;
                    backdrop::attach_or_sync(
                        "flyout",
                        hwnd,
                        new_rect,
                        insets,
                        radius,
                        backdrop_style,
                        shown,
                    );
                }
            }
        }
        _ => {}
    }
}

fn schedule_post_close_fullscreen_check(app: &AppHandle) {
    let h_fs = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        let h = h_fs.clone();
        let _ = h_fs.run_on_main_thread(move || {
            let st = h.state::<AppState>();
            if !lock_unpoisoned(&st.coordinator).has_open_overlay() {
                let _ = reevaluate_fullscreen(&h, None);
            }
        });
    });
}

fn commit_pending_surface_exit(app: &AppHandle, surface: &str, gen: u64) {
    let st = app.state::<AppState>();
    match surface {
        "start" => {
            let pending = {
                let mut slot = lock_unpoisoned(&st.pending_start_exit);
                if slot.as_ref().is_some_and(|p| p.gen == gen) {
                    slot.take()
                } else {
                    None
                }
            };
            if pending.is_none() || st.start_anim_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            if lock_unpoisoned(&st.coordinator).is_start_visible() {
                return;
            }
            backdrop::set_visible("start", false);
            restore_focus_if_overlay_foreground(app, "start", &st.overlay_prev_fg);
            if let Some(win) = app.get_webview_window("start") {
                if let Some(hwnd) = win_hwnd(&win) {
                    win_shell::set_window_visible(hwnd, false, true);
                    win_shell::set_window_hit_transparent(hwnd, false);
                }
                set_webview_memory_low(&win, true);
            }
            let _ = app.emit_to(
                "start",
                "window-visibility",
                WindowVisibilityEvent {
                    label: "start".to_string(),
                    visible: false,
                },
            );
            schedule_post_close_fullscreen_check(app);
        }
        "flyout" => {
            let pending = {
                let mut slot = lock_unpoisoned(&st.pending_flyout_exit);
                if slot.as_ref().is_some_and(|p| p.gen == gen) {
                    slot.take()
                } else {
                    None
                }
            };
            if pending.is_none() || st.flyout_anim_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            if lock_unpoisoned(&st.coordinator).is_flyout_visible() {
                return;
            }
            backdrop::set_visible("flyout", false);
            win_shell::set_flyout_non_activating(false);
            restore_focus_if_overlay_foreground(app, "flyout", &st.overlay_prev_fg);
            if let Some(fly) = app.get_webview_window("flyout") {
                if let Some(hwnd) = win_hwnd(&fly) {
                    win_shell::set_window_visible(hwnd, false, true);
                    win_shell::set_window_hit_transparent(hwnd, false);
                    // Restore HWND_TOPMOST on hidden flyout + backdrop if a tray menu session
                    // previously demoted them while the overflow menu was open.
                    win_shell::set_window_topmost_noactivate(hwnd, true);
                    backdrop::set_topmost("flyout", hwnd, true);
                }
                set_webview_memory_low(&fly, true);
            }
            let _ = app.emit_to(
                "flyout",
                "window-visibility",
                WindowVisibilityEvent {
                    label: "flyout".to_string(),
                    visible: false,
                },
            );
            schedule_post_close_fullscreen_check(app);
        }
        _ => {}
    }
}

fn apply_taskbar_visibility_action<FPos, FVis>(
    taskbar_visible: Option<bool>,
    reposition: FPos,
    set_visible: FVis,
) where
    FPos: FnOnce(),
    FVis: FnOnce(bool),
{
    if let Some(tb_vis) = taskbar_visible {
        if tb_vis {
            reposition();
        }
        set_visible(tb_vis);
    }
}

fn embed_tray_apps_into_payload(payload: &mut serde_json::Value, tray_apps: &[TrayAppItem]) {
    let serialized = serde_json::to_value(tray_apps).unwrap_or(serde_json::Value::Array(vec![]));
    match payload {
        serde_json::Value::Object(map) => {
            map.insert("trayApps".to_string(), serialized);
        }
        _ => {
            let mut map = serde_json::Map::new();
            map.insert("trayApps".to_string(), serialized);
            *payload = serde_json::Value::Object(map);
        }
    }
}

fn embed_jump_list_into_payload(payload: &mut serde_json::Value, items: &[JumpListItem]) {
    let serialized = serde_json::to_value(items).unwrap_or(serde_json::Value::Array(vec![]));
    match payload {
        serde_json::Value::Object(map) => {
            map.insert("jumpList".to_string(), serialized);
        }
        _ => {
            let mut map = serde_json::Map::new();
            map.insert("jumpList".to_string(), serialized);
            *payload = serde_json::Value::Object(map);
        }
    }
}

fn apply_coordinator_actions(
    app: &AppHandle,
    actions: &CoordinatorActions,
    flyout_req: Option<&FlyoutRequest>,
) {
    let st = app.state::<AppState>();
    let (motion_preset, motion_duration_scale) = {
        let profile = lock_unpoisoned(&st.theme).snapshot();
        (
            profile.motion.preset,
            profile.resolved_tokens.motion_duration_scale,
        )
    };
    let os_animations_enabled = win_shell::client_area_animations_enabled();
    let flyout_exit_fallback_ms = compute_exit_fallback_ms(
        FLYOUT_EXIT_ANIM_MS,
        &motion_preset,
        motion_duration_scale,
        os_animations_enabled,
    );
    let start_exit_fallback_ms = compute_exit_fallback_ms(
        START_EXIT_ANIM_MS,
        &motion_preset,
        motion_duration_scale,
        os_animations_enabled,
    );
    let (tb_show_ms, tb_hide_ms, tb_glide_offset_px, tb_glide_scale) =
        resolve_taskbar_motion_params(
            &motion_preset,
            motion_duration_scale,
            os_animations_enabled,
        );

    // 1. Hide / preempt outgoing surfaces first (with click-through exit or immediate atomic preemption)
    let hide_flyout_now = actions.hide_flyout_immediate
        || (actions.flyout_visible == Some(false)
            && (actions.start_visible == Some(true)
                || actions.taskbar_visible == Some(false)
                || actions.secondary_taskbar_visible == Some(false)));

    if hide_flyout_now {
        tray_menu_session::cancel_session();
        *lock_unpoisoned(&st.last_flyout_req) = None;
        *lock_unpoisoned(&st.last_flyout_bounds) = None;
        *lock_unpoisoned(&st.active_flyout_metrics) = None;
        *lock_unpoisoned(&st.pending_flyout_exit) = None;
        cancel_flyout_glide(&st);
        let hide_gen = actions
            .flyout_anim_gen
            .unwrap_or_else(|| st.flyout_anim_gen.fetch_add(1, Ordering::SeqCst) + 1);
        st.flyout_anim_gen.store(hide_gen, Ordering::SeqCst);
        backdrop::set_visible("flyout", false);
        let _ = app.emit("flyout-hide-immediate", FlyoutHideEvent { gen: hide_gen });
        win_shell::set_flyout_non_activating(false);
        if actions.start_visible != Some(true) {
            restore_focus_if_overlay_foreground(app, "flyout", &st.overlay_prev_fg);
        }
        if let Some(fly) = app.get_webview_window("flyout") {
            if let Some(hwnd) = win_hwnd(&fly) {
                win_shell::set_window_visible(hwnd, false, true);
                win_shell::set_window_hit_transparent(hwnd, false);
                backdrop::set_topmost("flyout", hwnd, true);
            }
            set_webview_memory_low(&fly, true);
        }
        let _ = app.emit_to(
            "flyout",
            "window-visibility",
            WindowVisibilityEvent {
                label: "flyout".to_string(),
                visible: false,
            },
        );
        schedule_post_close_fullscreen_check(app);
    } else if actions.flyout_visible == Some(false) {
        tray_menu_session::cancel_session();
        *lock_unpoisoned(&st.last_flyout_req) = None;
        *lock_unpoisoned(&st.last_flyout_bounds) = None;
        *lock_unpoisoned(&st.active_flyout_metrics) = None;
        cancel_flyout_glide(&st);
        let hide_gen = actions
            .flyout_anim_gen
            .unwrap_or_else(|| st.flyout_anim_gen.fetch_add(1, Ordering::SeqCst) + 1);
        st.flyout_anim_gen.store(hide_gen, Ordering::SeqCst);
        *lock_unpoisoned(&st.pending_flyout_exit) = Some(PendingSurfaceExit { gen: hide_gen });

        win_shell::set_flyout_non_activating(true);
        if let Some(fly) = app.get_webview_window("flyout") {
            if let Some(hwnd) = win_hwnd(&fly) {
                win_shell::set_window_hit_transparent(hwnd, true);
            }
        }
        if actions.emit_flyout_hide {
            let _ = app.emit("flyout-hide", FlyoutHideEvent { gen: hide_gen });
        }

        let h_hide = app.clone();
        let anim_gen = Arc::clone(&st.flyout_anim_gen);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(flyout_exit_fallback_ms)).await;
            if anim_gen.load(Ordering::SeqCst) != hide_gen {
                return;
            }
            let h = h_hide.clone();
            let _ = h_hide.run_on_main_thread(move || {
                commit_pending_surface_exit(&h, "flyout", hide_gen);
            });
        });
    }

    let hide_start_now = actions.hide_start_immediate
        || (actions.start_visible == Some(false)
            && (actions.flyout_visible == Some(true)
                || actions.taskbar_visible == Some(false)
                || actions.secondary_taskbar_visible == Some(false)));

    if hide_start_now {
        st.suppress_native_start_auto_open_until_ms
            .store(monotonic_ms().saturating_add(450), Ordering::Release);
        *lock_unpoisoned(&st.active_start_metrics) = None;
        *lock_unpoisoned(&st.pending_start_exit) = None;
        let hide_gen = actions
            .start_anim_gen
            .unwrap_or_else(|| st.start_anim_gen.fetch_add(1, Ordering::SeqCst) + 1);
        st.start_anim_gen.store(hide_gen, Ordering::SeqCst);
        backdrop::set_visible("start", false);
        let _ = app.emit(
            "start-state",
            StartStateEvent {
                open: false,
                gen: hide_gen,
                monitor: None,
                immediate: true,
                fullscreen_overlay: false,
            },
        );
        if actions.flyout_visible != Some(true) {
            restore_focus_if_overlay_foreground(app, "start", &st.overlay_prev_fg);
        }
        if let Some(win) = app.get_webview_window("start") {
            if let Some(hwnd) = win_hwnd(&win) {
                win_shell::set_window_visible(hwnd, false, true);
                win_shell::set_window_hit_transparent(hwnd, false);
            }
            set_webview_memory_low(&win, true);
        }
        let _ = app.emit_to(
            "start",
            "window-visibility",
            WindowVisibilityEvent {
                label: "start".to_string(),
                visible: false,
            },
        );
        schedule_post_close_fullscreen_check(app);
    } else if actions.start_visible == Some(false) {
        st.suppress_native_start_auto_open_until_ms
            .store(monotonic_ms().saturating_add(450), Ordering::Release);
        *lock_unpoisoned(&st.active_start_metrics) = None;
        let hide_gen = actions
            .start_anim_gen
            .unwrap_or_else(|| st.start_anim_gen.fetch_add(1, Ordering::SeqCst) + 1);
        st.start_anim_gen.store(hide_gen, Ordering::SeqCst);
        *lock_unpoisoned(&st.pending_start_exit) = Some(PendingSurfaceExit { gen: hide_gen });

        if let Some(win) = app.get_webview_window("start") {
            if let Some(hwnd) = win_hwnd(&win) {
                win_shell::set_window_hit_transparent(hwnd, true);
            }
        }
        if actions.emit_start_state == Some(false) {
            let _ = app.emit(
                "start-state",
                StartStateEvent {
                    open: false,
                    gen: hide_gen,
                    monitor: None,
                    immediate: false,
                    fullscreen_overlay: false,
                },
            );
        }

        let h_hide = app.clone();
        let anim_gen = Arc::clone(&st.start_anim_gen);
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(start_exit_fallback_ms)).await;
            if anim_gen.load(Ordering::SeqCst) != hide_gen {
                return;
            }
            let h = h_hide.clone();
            let _ = h_hide.run_on_main_thread(move || {
                commit_pending_surface_exit(&h, "start", hide_gen);
            });
        });
    }

    // 2. Per-monitor taskbar visibility (runs synchronously BEFORE Start show for atomic fullscreen overlay)
    apply_taskbar_visibility_action(
        actions.taskbar_visible,
        || position_taskbar_window(app),
        |tb_vis| {
            let gen = st.taskbar_anim_gen.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
            if tb_vis {
                if let Some(tb) = app.get_webview_window("taskbar") {
                    set_webview_memory_low(&tb, false);
                    set_webview_controller_visible(&tb, true);
                    if let Some(hwnd) = win_hwnd(&tb) {
                        win_shell::set_window_hit_transparent(hwnd, false);
                        win_shell::set_window_visible(hwnd, true, true);
                        backdrop::sync_z_order("taskbar", hwnd);
                        backdrop::animate_in(
                            "taskbar",
                            tb_show_ms,
                            tb_glide_offset_px,
                            tb_glide_scale,
                        );
                    }
                }
                let _ = app.emit_to(
                    "taskbar",
                    "taskbar-visibility",
                    TaskbarVisibilityEvent { visible: true, gen },
                );
            } else {
                hide_osd_if_on_suppressed_monitor(app);
                hide_clipboard_if_on_suppressed_monitor(app, true);
                if let Some(tb) = app.get_webview_window("taskbar") {
                    if let Some(hwnd) = win_hwnd(&tb) {
                        win_shell::set_window_hit_transparent(hwnd, true);
                    }
                }
                let _ = app.emit_to(
                    "taskbar",
                    "taskbar-visibility",
                    TaskbarVisibilityEvent { visible: false, gen },
                );
                if tb_hide_ms == 0 {
                    backdrop::set_visible("taskbar", false);
                    if let Some(tb) = app.get_webview_window("taskbar") {
                        set_webview_controller_visible(&tb, false);
                        if let Some(hwnd) = win_hwnd(&tb) {
                            win_shell::set_window_visible(hwnd, false, true);
                            win_shell::set_window_hit_transparent(hwnd, false);
                        }
                        set_webview_memory_low(&tb, true);
                    }
                } else {
                    backdrop::animate_out(
                        "taskbar",
                        tb_hide_ms as u32,
                        tb_glide_offset_px,
                        tb_glide_scale,
                    );
                    let h_hide = app.clone();
                    let anim_gen = Arc::clone(&st.taskbar_anim_gen);
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(tb_hide_ms + 10)).await;
                        if anim_gen.load(Ordering::SeqCst) != gen {
                            return;
                        }
                        let h = h_hide.clone();
                        let _ = h_hide.run_on_main_thread(move || {
                            let st_inner = h.state::<AppState>();
                            if st_inner.taskbar_anim_gen.load(Ordering::SeqCst) != gen {
                                return;
                            }
                            backdrop::set_visible("taskbar", false);
                            if let Some(tb) = h.get_webview_window("taskbar") {
                                set_webview_controller_visible(&tb, false);
                                if let Some(hwnd) = win_hwnd(&tb) {
                                    win_shell::set_window_visible(hwnd, false, true);
                                    win_shell::set_window_hit_transparent(hwnd, false);
                                }
                                set_webview_memory_low(&tb, true);
                            }
                        });
                    });
                }
            }
        },
    );

    if let Some(sec_vis) = actions.secondary_taskbar_visible {
        let gen = st
            .secondary_taskbar_anim_gen
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        if sec_vis {
            if let Some(tb2) = app.get_webview_window("taskbar-secondary") {
                set_webview_memory_low(&tb2, false);
                set_webview_controller_visible(&tb2, true);
                if let Some(hwnd) = win_hwnd(&tb2) {
                    win_shell::set_window_hit_transparent(hwnd, false);
                }
            }
            sync_secondary_taskbar(app);
            if st.secondary_taskbar_visible.load(Ordering::Acquire) {
                backdrop::animate_in(
                    "taskbar-secondary",
                    tb_show_ms,
                    tb_glide_offset_px,
                    tb_glide_scale,
                );
                let _ = app.emit_to(
                    "taskbar-secondary",
                    "taskbar-visibility",
                    TaskbarVisibilityEvent { visible: true, gen },
                );
            }
        } else {
            hide_osd_if_on_suppressed_monitor(app);
            hide_clipboard_if_on_suppressed_monitor(app, false);
            let was_vis = st.secondary_taskbar_visible.swap(false, Ordering::AcqRel);
            if let Some(tb2) = app.get_webview_window("taskbar-secondary") {
                if let Some(hwnd) = win_hwnd(&tb2) {
                    win_shell::set_window_hit_transparent(hwnd, true);
                }
            }
            let _ = app.emit_to(
                "taskbar-secondary",
                "taskbar-visibility",
                TaskbarVisibilityEvent { visible: false, gen },
            );
            if tb_hide_ms == 0 {
                backdrop::set_visible("taskbar-secondary", false);
                if let Some(tb2) = app.get_webview_window("taskbar-secondary") {
                    set_webview_controller_visible(&tb2, false);
                    if let Some(hwnd) = win_hwnd(&tb2) {
                        win_shell::set_window_visible(hwnd, false, true);
                        win_shell::set_window_hit_transparent(hwnd, false);
                    }
                    if was_vis {
                        set_webview_memory_low(&tb2, true);
                    }
                }
            } else {
                backdrop::animate_out(
                    "taskbar-secondary",
                    tb_hide_ms as u32,
                    tb_glide_offset_px,
                    tb_glide_scale,
                );
                let h_hide = app.clone();
                let anim_gen = Arc::clone(&st.secondary_taskbar_anim_gen);
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(tb_hide_ms + 10)).await;
                    if anim_gen.load(Ordering::SeqCst) != gen {
                        return;
                    }
                    let h = h_hide.clone();
                    let _ = h_hide.run_on_main_thread(move || {
                        let st_inner = h.state::<AppState>();
                        if st_inner.secondary_taskbar_anim_gen.load(Ordering::SeqCst) != gen {
                            return;
                        }
                        backdrop::set_visible("taskbar-secondary", false);
                        if let Some(tb2) = h.get_webview_window("taskbar-secondary") {
                            set_webview_controller_visible(&tb2, false);
                            if let Some(hwnd) = win_hwnd(&tb2) {
                                win_shell::set_window_visible(hwnd, false, true);
                                win_shell::set_window_hit_transparent(hwnd, false);
                            }
                            if was_vis {
                                set_webview_memory_low(&tb2, true);
                            }
                        }
                    });
                });
            }
        }
    }

    // 3. Zero-Lag Start Menu Open: pre-hydrate cached data (including audio) -> SW_SHOW -> emit `start-shown`
    if actions.start_visible == Some(true) {
        win_shell::clear_foreground_elevated_state();
        capture_external_foreground_hwnd(&st);
        let prev_fg = capture_previous_desktop_foreground_hwnd(app, &st);
        if prev_fg != 0 {
            st.overlay_prev_fg.store(prev_fg, Ordering::Release);
        }
        *lock_unpoisoned(&st.pending_start_exit) = None;
        let show_gen = actions
            .start_anim_gen
            .unwrap_or_else(|| st.start_anim_gen.fetch_add(1, Ordering::SeqCst) + 1);
        st.start_anim_gen.store(show_gen, Ordering::SeqCst);

        let target_mon_req = actions.start_target_monitor.as_deref();
        let (mon, sf, resolved_monitor) = resolve_start_monitor_and_scale(app, target_mon_req);
        let rect = compute_start_bounds(mon, sf);
        let (backdrop_style, resolved_tokens) = st.current_backdrop_style_and_tokens();
        let (start_insets, start_radius) = start_backdrop_insets_and_radius(sf, &resolved_tokens);

        *lock_unpoisoned(&st.active_start_metrics) = Some(ActiveSurfaceMetrics {
            gen: show_gen,
            rect,
            scale_factor: sf,
            bottom_anchor_y: rect.bottom,
            monitor_top: mon.top,
            max_h_logical: 960.0,
        });

        let start_win = app.get_webview_window("start");
        let start_hwnd = start_win.as_ref().and_then(win_hwnd);
        if let Some(win) = &start_win {
            set_webview_memory_low(win, false);
        }
        let _ = app.emit_to(
            "start",
            "window-visibility",
            WindowVisibilityEvent {
                label: "start".to_string(),
                visible: true,
            },
        );
        if let (Some(win), Some(hwnd)) = (&start_win, start_hwnd) {
            win_shell::set_window_hit_transparent(hwnd, false);
            let bounds_changed = {
                let mut slot = lock_unpoisoned(&st.last_start_rect);
                if *slot == Some(rect) {
                    false
                } else {
                    *slot = Some(rect);
                    true
                }
            };
            if bounds_changed {
                apply_webview_bounds(win, hwnd, rect.left, rect.top, rect.width(), rect.height());
            }
            // Arm underlay hidden; `animate_surface_in` reveals it on the exact visible rAF frame.
            backdrop::attach_or_sync(
                "start",
                hwnd,
                rect,
                start_insets,
                start_radius,
                backdrop_style,
                false,
            );
        }

        // Emit start-state and dirty-gated cached hydration BEFORE SW_SHOW (0 redundant JSON when unchanged!)
        let (primary_fs_overlay, secondary_fs_overlay, should_show_primary, should_show_secondary) = {
            let coord = lock_unpoisoned(&st.coordinator);
            (
                coord.is_fullscreen_overlay_active(),
                coord.is_secondary_fullscreen_overlay_active(),
                coord.should_show_taskbar(),
                coord.should_show_secondary_taskbar(),
            )
        };
        let start_fs_overlay = if resolved_monitor.as_deref() == Some("secondary") {
            secondary_fs_overlay
        } else {
            primary_fs_overlay
        };
        let _ = app.emit(
            "start-state",
            StartStateEvent {
                open: true,
                gen: show_gen,
                monitor: resolved_monitor.clone(),
                immediate: false,
                fullscreen_overlay: start_fs_overlay,
            },
        );
        let cfg_snapshot = lock_unpoisoned(&st.config).clone();
        let win_snapshot = lock_unpoisoned(&st.last_window_groups).clone();
        let clips_snapshot = system_widgets::get_clipboard_history();
        let media_snapshot = media::get_media_snapshot();
        let cached_audio = lock_unpoisoned(&st.last_audio_state).clone();
        emit_start_config_if_dirty(app, &st, &cfg_snapshot);
        emit_start_windows_if_dirty(app, &st, &win_snapshot);
        emit_start_clips_if_dirty(app, &st, &clips_snapshot);
        emit_start_media_if_dirty(app, &st, &media_snapshot);
        if let Some(ref aud_cached) = cached_audio {
            emit_start_audio_if_dirty(app, &st, aud_cached);
        }

        if let (Some(win), Some(hwnd)) = (&start_win, start_hwnd) {
            win_shell::set_window_visible(hwnd, true, false);
            let _ = win.set_focus();
        }

        // After Start takes foreground focus (demoting any fullscreen game out of DWM's
        // fullscreen topmost band), re-assert HWND_TOPMOST on revealed taskbar(s) so mouse
        // hover and clicks always hit the taskbar cleanly above the game.
        // Skip topmost re-assertion while a native DirectComposition tool overlay session is active.
        let allow_topmost_reassert =
            !native_input::NATIVE_OVERLAY_SESSION_ACTIVE.load(Ordering::Relaxed);
        if allow_topmost_reassert
            && (actions.taskbar_visible == Some(true) || primary_fs_overlay)
            && should_show_primary
        {
            if let Some(tb) = app.get_webview_window("taskbar") {
                if let Some(tb_hwnd) = win_hwnd(&tb) {
                    win_shell::set_window_hit_transparent(tb_hwnd, false);
                    win_shell::ensure_window_topmost_noactivate(tb_hwnd);
                    backdrop::sync_z_order("taskbar", tb_hwnd);
                }
            }
        }
        if allow_topmost_reassert
            && (actions.secondary_taskbar_visible == Some(true) || secondary_fs_overlay)
            && should_show_secondary
        {
            if let Some(tb2) = app.get_webview_window("taskbar-secondary") {
                if let Some(tb2_hwnd) = win_hwnd(&tb2) {
                    win_shell::set_window_hit_transparent(tb2_hwnd, false);
                    win_shell::ensure_window_topmost_noactivate(tb2_hwnd);
                    backdrop::sync_z_order("taskbar-secondary", tb2_hwnd);
                }
            }
        }

        // Strictly AFTER SW_SHOW: trigger StartView's post-visible double-rAF WAAPI + DComp spring!
        let _ = app.emit_to(
            "start",
            "start-shown",
            StartShownEvent {
                open: true,
                gen: show_gen,
                monitor: resolved_monitor,
            },
        );

        // Safety net (Tokio timer wheel — 0 OS threads spawned): ensure Start underlay never stays invisible
        if let Some(hwnd) = start_hwnd {
            let h_guard = app.clone();
            let anim_gen = Arc::clone(&st.start_anim_gen);
            let shown_gen = Arc::clone(&st.start_backdrop_shown_gen);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(160)).await;
                if anim_gen.load(Ordering::SeqCst) == show_gen
                    && shown_gen.load(Ordering::SeqCst) != show_gen
                    && lock_unpoisoned(&h_guard.state::<AppState>().coordinator).is_start_visible()
                {
                    shown_gen.store(show_gen, Ordering::SeqCst);
                    backdrop::set_visible("start", true);
                    backdrop::sync_z_order("start", hwnd);
                }
            });
        }

        // Single-flight coalesced Start hydration: never stacks parallel audio/media/telemetry/BT scans
        // across rapid `Win` key presses, and cancels immediately if Start closes or gen advances.
        if st
            .start_hydration_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let h_hyd = app.clone();
            let hyd_flag = Arc::clone(&st.start_hydration_running);
            let anim_gen = Arc::clone(&st.start_anim_gen);
            let _ = tauri::async_runtime::spawn_blocking(move || {
                struct HydGuard(Arc<AtomicBool>);
                impl Drop for HydGuard {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::Release);
                    }
                }
                let _guard = HydGuard(hyd_flag);
                let still_current = |st_hyd: &AppState| -> bool {
                    anim_gen.load(Ordering::SeqCst) == show_gen
                        && lock_unpoisoned(&st_hyd.coordinator).is_start_visible()
                };

                let st_hyd = h_hyd.state::<AppState>();
                if !still_current(&st_hyd) {
                    return;
                }
                let aud = sample_audio_state_with_icon_sources(&st_hyd);
                if still_current(&st_hyd) {
                    emit_start_audio_if_dirty(&h_hyd, &st_hyd, &aud);
                    let _ = h_hyd.emit_to("start", "audio-master-updated", &aud.to_master_state());
                } else {
                    return;
                }

                let med = media::poll_media_state();
                if still_current(&st_hyd) {
                    emit_start_media_if_dirty(&h_hyd, &st_hyd, &med);
                } else {
                    return;
                }

                let tel = sample_telemetry_with_icon_sources(&st_hyd);
                if still_current(&st_hyd) {
                    let _ = h_hyd.emit_to("start", "telemetry-updated", &tel);
                } else {
                    return;
                }

                let periphs = system_widgets::get_peripheral_batteries();
                if still_current(&st_hyd) {
                    let _ = h_hyd.emit_to("start", "peripherals-updated", &periphs);
                }
            });
        }
    }

    // 4. Zero-Lag Instant Show + Preview Horizontal Glide for Flyout
    if actions.flyout_visible == Some(true) {
        tray_menu_session::cancel_session();
        *lock_unpoisoned(&st.pending_flyout_exit) = None;
        cancel_flyout_glide(&st);
        let show_gen = actions
            .flyout_anim_gen
            .unwrap_or_else(|| st.flyout_anim_gen.fetch_add(1, Ordering::SeqCst) + 1);
        st.flyout_anim_gen.store(show_gen, Ordering::SeqCst);
        let non_activating = actions.flyout_non_activating.unwrap_or(false);
        if !non_activating {
            let prev_fg = capture_previous_desktop_foreground_hwnd(app, &st);
            if prev_fg != 0 {
                st.overlay_prev_fg.store(prev_fg, Ordering::Release);
            }
        }

        if let Some(req) = flyout_req {
            let mut enriched = req.clone();
            if req.kind == FlyoutKind::Tray {
                let cached_tray = lock_unpoisoned(&st.cached_tray_apps).clone();
                let tray_warmed = st.tray_cache_warmed.load(Ordering::Acquire);
                if tray_warmed || !cached_tray.is_empty() {
                    let behind_chevron = {
                        let cfg = lock_unpoisoned(&st.config);
                        config::tray_overflow_count(
                            &cfg,
                            cached_tray.iter().map(|a| (a.exe_path.as_str(), a.promoted)),
                        )
                    };
                    enriched.height = compute_tray_flyout_height_logical(behind_chevron);
                    embed_tray_apps_into_payload(&mut enriched.payload, &cached_tray);
                }
            } else if req.kind == FlyoutKind::Weather {
                let has_payload_weather = enriched
                    .payload
                    .get("weather")
                    .and_then(|v| v.get("available"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if !has_payload_weather {
                    let (city_opt, lat_opt, lon_opt) = {
                        let cfg = lock_unpoisoned(&st.config);
                        let trimmed = cfg.taskbar_widgets.weather_city.trim();
                        let city = (!trimmed.is_empty()).then(|| trimmed.to_string());
                        (
                            city,
                            cfg.taskbar_widgets.weather_lat,
                            cfg.taskbar_widgets.weather_lon,
                        )
                    };
                    if let Some((snap, _fresh)) =
                        weather::get_cached_weather(city_opt.as_deref(), lat_opt, lon_opt)
                    {
                        if let Ok(val) = serde_json::to_value(&snap) {
                            if let Some(obj) = enriched.payload.as_object_mut() {
                                obj.insert("weather".to_string(), val);
                            } else {
                                enriched.payload = serde_json::json!({ "weather": val });
                            }
                        }
                    }
                }
            } else if req.kind == FlyoutKind::ContextApp {
                let target = enriched
                    .payload
                    .get("target")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let aumid = enriched.payload.get("aumid").and_then(|v| v.as_str());
                let key = jump_list_cache_key(target, aumid);
                if let Some(cached_jl) = lock_unpoisoned(&st.jump_list_cache).get(&key).cloned() {
                    embed_jump_list_into_payload(&mut enriched.payload, &cached_jl);
                }
            }

            let layout = compute_flyout_layout(app, &enriched);
            enriched.gen = show_gen;
            enriched.anchor_origin_x = Some(layout.anchor_origin_x);
            *lock_unpoisoned(&st.last_flyout_req) = Some(enriched.clone());

            let (backdrop_style, resolved_tokens) = st.current_backdrop_style_and_tokens();
            let (fly_insets, fly_radius) =
                flyout_backdrop_insets_and_radius(req.kind, layout.scale_factor, &resolved_tokens);

            let fly_win = app.get_webview_window("flyout");
            let fly_hwnd = fly_win.as_ref().and_then(win_hwnd);
            if let Some(fly) = &fly_win {
                set_webview_memory_low(fly, false);
            }
            let _ = app.emit_to(
                "flyout",
                "window-visibility",
                WindowVisibilityEvent {
                    label: "flyout".to_string(),
                    visible: true,
                },
            );
            let was_visible =
                fly_hwnd.is_some_and(|hwnd| win_shell::get_window_pixel_rect(hwnd).is_some());
            let prev_bounds = *lock_unpoisoned(&st.last_flyout_bounds);

            let is_same_width_preview_scrub = was_visible
                && req.kind == FlyoutKind::Preview
                && matches!(
                    prev_bounds,
                    Some((FlyoutKind::Preview, prev_rect))
                        if (layout.rect.width() - prev_rect.width()).abs() <= 2
                            && (layout.rect.height() - prev_rect.height()).abs() <= 2
                );

            *lock_unpoisoned(&st.active_flyout_metrics) = Some(ActiveSurfaceMetrics {
                gen: show_gen,
                rect: layout.rect,
                scale_factor: layout.scale_factor,
                bottom_anchor_y: layout.bottom_anchor_y,
                monitor_top: layout.monitor_top,
                max_h_logical: layout.max_h_logical,
            });
            *lock_unpoisoned(&st.last_flyout_bounds) = Some((req.kind, layout.rect));

            let cached_audio_for_sound = if req.kind == FlyoutKind::Sound {
                lock_unpoisoned(&st.last_audio_state).clone()
            } else {
                None
            };

            if is_same_width_preview_scrub {
                st.flyout_backdrop_shown_gen.store(show_gen, Ordering::SeqCst);
                if let (Some(hwnd), Some((_, prev_rect))) = (fly_hwnd, prev_bounds) {
                    win_shell::set_flyout_non_activating(non_activating);
                    win_shell::set_window_hit_transparent(hwnd, false);
                    glide_flyout_with_backdrop(
                        Arc::clone(&st.flyout_glide_gen),
                        hwnd,
                        prev_rect.left,
                        layout.rect.left,
                        layout.rect.top,
                        PREVIEW_GLIDE_DURATION_MS,
                    );
                }
                if actions.emit_flyout_show {
                    let _ = app.emit("flyout-show", &enriched);
                }
            } else {
                if let (Some(fly), Some(hwnd)) = (&fly_win, fly_hwnd) {
                    win_shell::set_flyout_non_activating(non_activating);
                    win_shell::set_window_hit_transparent(hwnd, false);
                    apply_webview_bounds(
                        fly,
                        hwnd,
                        layout.rect.left,
                        layout.rect.top,
                        layout.rect.width(),
                        layout.rect.height(),
                    );
                    // Keep backdrop visible across in-place OSD / kind switches; arm hidden on cold open.
                    backdrop::attach_or_sync(
                        "flyout",
                        hwnd,
                        layout.rect,
                        fly_insets,
                        fly_radius,
                        backdrop_style,
                        was_visible,
                    );
                    if was_visible {
                        st.flyout_backdrop_shown_gen.store(show_gen, Ordering::SeqCst);
                    }
                }
                if req.kind == FlyoutKind::Sound {
                    if let Some(ref aud_cached) = cached_audio_for_sound {
                        emit_flyout_audio_if_dirty(app, &st, aud_cached);
                    }
                    let media_snap = media::get_media_snapshot();
                    emit_flyout_media_if_dirty(app, &st, &media_snap);
                }
                if actions.emit_flyout_show {
                    let _ = app.emit("flyout-show", &enriched);
                }
                if let (Some(fly), Some(hwnd)) = (&fly_win, fly_hwnd) {
                    win_shell::set_window_visible(hwnd, true, non_activating);
                    backdrop::set_topmost("flyout", hwnd, true);
                    if !non_activating {
                        let _ = fly.set_focus();
                    }
                    if was_visible {
                        backdrop::sync_z_order("flyout", hwnd);
                    } else {
                        let h_guard = app.clone();
                        let anim_gen = Arc::clone(&st.flyout_anim_gen);
                        let shown_gen = Arc::clone(&st.flyout_backdrop_shown_gen);
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_millis(160)).await;
                            if anim_gen.load(Ordering::SeqCst) == show_gen
                                && shown_gen.load(Ordering::SeqCst) != show_gen
                                && lock_unpoisoned(&h_guard.state::<AppState>().coordinator)
                                    .is_flyout_visible()
                            {
                                shown_gen.store(show_gen, Ordering::SeqCst);
                                backdrop::set_visible("flyout", true);
                                backdrop::sync_z_order("flyout", hwnd);
                            }
                        });
                    }
                }
            }

            // Hydrate Flyout immediately on hidden -> visible transition (AD-6)
            let snapshot = lock_unpoisoned(&st.last_window_groups).clone();
            let _ = app.emit_to("flyout", "windows-updated", &snapshot);
            match req.kind {
                FlyoutKind::Tray => {
                    let h_tray = app.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        let _ = refresh_cached_tray_apps(&h_tray, true);
                    });
                }
                FlyoutKind::Sound => {
                    let h_aud = app.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        let st_aud = h_aud.state::<AppState>();
                        let aud = sample_audio_state_with_icon_sources(&st_aud);
                        if lock_unpoisoned(&st_aud.coordinator).active_flyout()
                            == Some(FlyoutKind::Sound)
                        {
                            emit_flyout_audio_if_dirty(&h_aud, &st_aud, &aud);
                            let _ = h_aud.emit_to(
                                "flyout",
                                "audio-master-updated",
                                &aud.to_master_state(),
                            );
                        }
                        let med = media::poll_media_state();
                        if lock_unpoisoned(&st_aud.coordinator).active_flyout()
                            == Some(FlyoutKind::Sound)
                        {
                            emit_flyout_media_if_dirty(&h_aud, &st_aud, &med);
                        }
                        let net = system_widgets::get_network_info();
                        if lock_unpoisoned(&st_aud.coordinator).active_flyout()
                            == Some(FlyoutKind::Sound)
                        {
                            let _ = h_aud.emit_to("flyout", "network-updated", &net);
                        }
                    });
                }
                FlyoutKind::Calendar => {
                    let alerts = system_widgets::get_session_alerts();
                    let _ = app.emit_to("flyout", "session-alerts-updated", &alerts);
                }
                FlyoutKind::Weather => {
                    let (city_opt, lat_opt, lon_opt) = {
                        let cfg = lock_unpoisoned(&st.config);
                        let trimmed = cfg.taskbar_widgets.weather_city.trim();
                        let city = (!trimmed.is_empty()).then(|| trimmed.to_string());
                        (
                            city,
                            cfg.taskbar_widgets.weather_lat,
                            cfg.taskbar_widgets.weather_lon,
                        )
                    };
                    let has_fresh_cache = matches!(
                        weather::get_cached_weather(city_opt.as_deref(), lat_opt, lon_opt),
                        Some((_, true))
                    );
                    if !has_fresh_cache {
                        let h_weather = app.clone();
                        let _ = tauri::async_runtime::spawn_blocking(move || {
                            let snap = weather::get_weather(
                                city_opt.as_deref(),
                                lat_opt,
                                lon_opt,
                                false,
                            );
                            let st_w = h_weather.state::<AppState>();
                            if lock_unpoisoned(&st_w.coordinator).active_flyout()
                                == Some(FlyoutKind::Weather)
                            {
                                let _ = h_weather.emit_to("flyout", "weather-updated", &snap);
                            }
                            if snap.available {
                                let _ = h_weather.emit_to("taskbar", "weather-updated", &snap);
                                let _ = h_weather.emit_to("start", "weather-updated", &snap);
                            }
                        });
                    }
                }
                FlyoutKind::Battery => {
                    let h_bat = app.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        let periphs = battery::get_peripheral_batteries();
                        let st_b = h_bat.state::<AppState>();
                        if lock_unpoisoned(&st_b.coordinator).active_flyout()
                            == Some(FlyoutKind::Battery)
                        {
                            let _ = h_bat.emit_to("flyout", "peripherals-updated", &periphs);
                        }
                    });
                }
                _ => {}
            }
        }
    }
}

fn close_start_and_flyout_with_focus(
    app: &AppHandle,
    close_start: bool,
    close_flyout: bool,
    restore_prev_focus: bool,
) {
    let state = app.state::<AppState>();
    if !restore_prev_focus {
        state.overlay_prev_fg.store(0, Ordering::Release);
    }
    let now = monotonic_ms();
    let (start_act, flyout_act, next_surface) = {
        let mut coord = lock_unpoisoned(&state.coordinator);
        let s = if close_start {
            coord.request_toggle_start(Some(false), now)
        } else {
            CoordinatorActions::default()
        };
        let f = if close_flyout {
            coord.request_close_flyout()
        } else {
            CoordinatorActions::default()
        };
        state.sync_overlay_flag(&coord);
        (s, f, coord.start_surface_state())
    };
    apply_coordinator_actions(app, &start_act, None);
    apply_coordinator_actions(app, &flyout_act, None);
    emit_start_surface_state_if_changed(app, &state, next_surface);
}

/// Closes Start and/or Flyout for an intentional transition (app launch, Explorer/Task Manager open,
/// tray action, Win+X). Clears `overlay_prev_fg` so the 140 ms exit fade never yanks foreground
/// focus back to the previous app while the newly launched target is spawning.
fn close_start_and_flyout(app: &AppHandle, close_start: bool, close_flyout: bool) {
    close_start_and_flyout_with_focus(app, close_start, close_flyout, false);
}

/// Immediately hides Start Menu, Flyout, and their DComp blur underlays with zero exit animation
/// delay (including cancelling any in-flight exit timers) so stale surfaces never linger behind `alttab`.
/// Always clears `overlay_prev_fg` because callers immediately activate another target/surface.
fn close_start_and_flyout_immediate(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.overlay_prev_fg.store(0, Ordering::Release);
    let (start_act, flyout_act, next_surface) = {
        let mut coord = lock_unpoisoned(&state.coordinator);
        let s = coord.hide_start_immediate();
        let f = coord.hide_flyout_immediate();
        state.sync_overlay_flag(&coord);
        (s, f, coord.start_surface_state())
    };
    apply_coordinator_actions(app, &start_act, None);
    apply_coordinator_actions(app, &flyout_act, None);
    emit_start_surface_state_if_changed(app, &state, next_surface);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlyoutRequest {
    pub kind: FlyoutKind,
    pub anchor_x_logical: f64, // relative to taskbar window left, or screen logical X
    pub anchor_in_taskbar: bool,
    pub width: i32,
    pub height: i32,
    #[serde(default)]
    pub no_activate: bool,
    #[serde(default)]
    pub monitor: Option<String>,
    #[serde(default)]
    pub payload: serde_json::Value,
    #[serde(default)]
    pub gen: u64,
    #[serde(default)]
    pub anchor_origin_x: Option<f64>,
}

/// Atomically repairs any broken/empty app pin targets across all pin lists using the latest
/// indexed installed apps & live open window groups, persisting and emitting `config-updated`
/// ONLY if at least one pin actually changed.
fn maybe_heal_broken_pins(app: &AppHandle) {
    let st = app.state::<AppState>();
    let (apps, groups) = (
        lock_unpoisoned(&st.installed_apps).clone(),
        lock_unpoisoned(&st.last_window_groups).clone(),
    );
    let _ = mutate_config_and_emit(app, &st, |cfg| {
        config::heal_broken_pins(cfg, &apps, &groups)
    });
}

fn run_background_index_refresh(app: &AppHandle) {
    let st = app.state::<AppState>();
    if st
        .index_refresh_running
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    struct ResetGuard(Arc<AtomicBool>);
    impl Drop for ResetGuard {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let _reset = ResetGuard(Arc::clone(&st.index_refresh_running));

    let apps = apps_indexer::scan_installed_apps_cached(&st.icon_cache, Some(&st.icon_sources));
    *lock_unpoisoned(&st.installed_apps) = apps.clone();
    let _ = app.emit_to("start", "apps-indexed", &apps);
    maybe_heal_broken_pins(app);

    let games = apps_indexer::scan_games_lightweight();
    *lock_unpoisoned(&st.steam_games) = games.clone();
    let _ = app.emit_to("start", "games-indexed", &games);

    let files = apps_indexer::scan_user_files();
    *lock_unpoisoned(&st.indexed_files) = files.clone();
    let _ = app.emit_to("start", "files-indexed", &files);
}

fn emit_media_to_visible_surfaces(app: &AppHandle, st: &MediaState) {
    let app_state = app.state::<AppState>();
    let (start_vis, sound_vis) = {
        let coord = lock_unpoisoned(&app_state.coordinator);
        (
            coord.is_start_visible(),
            coord.active_flyout() == Some(FlyoutKind::Sound),
        )
    };
    if start_vis {
        emit_start_media_if_dirty(app, &app_state, st);
    }
    if sound_vis {
        emit_flyout_media_if_dirty(app, &app_state, st);
    }
    let taskbar_media_enabled = lock_unpoisoned(&app_state.config)
        .taskbar_widgets
        .left_widgets
        .iter()
        .any(|id| id == "media");
    if taskbar_media_enabled {
        let _ = app.emit_to("taskbar", "media-updated", st);
    }
}

// ======================= CONFIG TRANSACTION AUTHORITY =======================

fn normalize_bump_and_save(
    candidate: &mut TestBarConfig,
    path: &std::path::Path,
) -> Result<(), String> {
    config::normalize_and_migrate(candidate);
    candidate.revision = candidate
        .revision
        .checked_add(1)
        .ok_or_else(|| "config revision overflow".to_string())?;
    config::save_config_to(path, candidate)
}

fn mutate_config_at<F>(
    config_mutex: &Mutex<TestBarConfig>,
    path: &std::path::Path,
    mutate: F,
) -> Result<(TestBarConfig, bool), String>
where
    F: FnOnce(&mut TestBarConfig) -> bool,
{
    let mut guard = lock_unpoisoned(config_mutex);
    let mut candidate = guard.clone();
    if !mutate(&mut candidate) {
        return Ok((guard.clone(), false));
    }
    normalize_bump_and_save(&mut candidate, path)?;
    *guard = candidate.clone();
    Ok((candidate, true))
}

fn mutate_config_with_emitter<F, FEmit>(
    config_mutex: &Mutex<TestBarConfig>,
    path: &std::path::Path,
    mutate: F,
    emit: FEmit,
) -> Result<(TestBarConfig, bool), String>
where
    F: FnOnce(&mut TestBarConfig) -> bool,
    FEmit: FnOnce(&TestBarConfig),
{
    let (updated, changed) = mutate_config_at(config_mutex, path, mutate)?;
    if changed {
        emit(&updated);
    }
    Ok((updated, changed))
}

fn mutate_config_and_emit<F>(
    app: &AppHandle,
    state: &AppState,
    mutate: F,
) -> Result<(TestBarConfig, bool), String>
where
    F: FnOnce(&mut TestBarConfig) -> bool,
{
    let path = config::config_path();
    mutate_config_with_emitter(&state.config, &path, mutate, |updated| {
        lock_unpoisoned(&state.start_sent).config_rev = Some(updated.revision);
        let _ = app.emit("config-updated", updated);
    })
}

pub(crate) fn mutate_config_and_emit_crate<F>(
    app: &AppHandle,
    state: &AppState,
    mutate: F,
) -> Result<(TestBarConfig, bool), String>
where
    F: FnOnce(&mut TestBarConfig) -> bool,
{
    mutate_config_and_emit(app, state, mutate)
}

#[derive(Debug, Default)]
struct SettingsRevealState {
    reveal_gen: u64,
    awaiting_ack: bool,
    pending_rect: Option<PixelRect>,
    pending_maximized: bool,
    last_section: Option<String>,
}

static SETTINGS_REVEAL: OnceLock<Mutex<SettingsRevealState>> = OnceLock::new();

fn settings_reveal_state() -> &'static Mutex<SettingsRevealState> {
    SETTINGS_REVEAL.get_or_init(|| Mutex::new(SettingsRevealState::default()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsNavigateEvent {
    section: Option<String>,
    nonce: u64,
}

fn sanitize_settings_section_query(section: Option<&str>) -> Option<String> {
    let trimmed = section?.trim();
    if trimmed.is_empty() {
        return None;
    }
    let clean: String = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-'))
        .take(48)
        .collect();
    if clean.is_empty() {
        None
    } else {
        Some(clean)
    }
}

pub(crate) fn ensure_settings_window_main_thread(
    app: &AppHandle,
    initial_section: Option<&str>,
) -> Result<(WebviewWindow, isize, bool), String> {
    let label = coordinator::SETTINGS_WINDOW_LABEL;
    if let Some(win) = app.get_webview_window(label) {
        let hwnd = win_hwnd(&win)
            .ok_or_else(|| "Окно настроек не имеет Win32 HWND".to_string())?;
        // Ensure desktop styling, borderless subclass, and taskbar registration once per HWND
        // (covers pre-warmed `settings` from `tauri.conf.json` without re-triggering
        // `SWP_FRAMECHANGED` while the window is already live and styled).
        if !win_shell::is_desktop_window_styled(hwnd) {
            let aot = lock_unpoisoned(&app.state::<AppState>().config)
                .shell_windows
                .get(label)
                .is_some_and(|s| s.always_on_top);
            win_shell::style_desktop_window(hwnd, label, aot);
        }
        windows_tracker::register_own_desktop_window(
            hwnd,
            label,
            desktop_window_group_key(label),
            desktop_window_display_name(label),
        );
        return Ok((win, hwnd, false));
    }

    let url = match sanitize_settings_section_query(initial_section) {
        Some(sec) => format!("index.html?view=settings&section={sec}"),
        None => "index.html?view=settings".to_string(),
    };

    let win = tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::App(url.into()))
        .title(desktop_window_display_name(label))
        .inner_size(1060.0, 700.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .visible(false)
        .focused(false)
        .skip_taskbar(false)
        .build()
        .map_err(|e| format!("Не удалось создать окно настроек: {e}"))?;

    let Some(hwnd) = win_hwnd(&win) else {
        let _ = win.destroy();
        return Err("Окно настроек не имеет Win32 HWND".to_string());
    };

    win_shell::style_desktop_window(hwnd, label, false);
    windows_tracker::register_own_desktop_window(
        hwnd,
        label,
        desktop_window_group_key(label),
        desktop_window_display_name(label),
    );
    win_shell::set_desktop_window_topmost(hwnd, false);

    let h_close = app.clone();
    win.on_window_event(move |ev| match ev {
        tauri::WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let h = h_close.clone();
            let _ = h_close.run_on_main_thread(move || {
                let _ = hide_shell_window_internal(&h, label);
            });
        }
        tauri::WindowEvent::Focused(true) => {
            windows_tracker::record_window_mru(hwnd);
        }
        _ => {}
    });

    let st = app.state::<AppState>();
    let latest_theme = st.current_theme_snapshot();
    let cfg_snap = lock_unpoisoned(&st.config).clone();
    let _ = app.emit_to(label, "theme-updated", &latest_theme);
    let _ = app.emit_to(label, "config-updated", &cfg_snap);

    Ok((win, hwnd, true))
}

pub(crate) fn commit_reveal_settings_window_main_thread(
    app: &AppHandle,
    rect: PixelRect,
    maximized: bool,
) {
    let label = coordinator::SETTINGS_WINDOW_LABEL;
    let st = app.state::<AppState>();
    let still_open = lock_unpoisoned(&st.coordinator).is_window_visible(label);
    if !still_open {
        return;
    }
    let Some(win) = app.get_webview_window(label) else {
        return;
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return;
    };
    let aot = lock_unpoisoned(&st.coordinator)
        .shell_window_state(label)
        .is_some_and(|s| s.always_on_top);
    win_shell::set_desktop_window_visible(hwnd, true, aot);
    if !maximized {
        win_shell::set_window_bounds_atomic(
            hwnd,
            rect.left,
            rect.top,
            rect.width(),
            rect.height(),
            aot,
        );
    }
    let _ = win_shell::bring_desktop_window_to_foreground_verified(hwnd, aot);
    let _ = win.set_focus();
    windows_tracker::record_window_mru(hwnd);
    backdrop::set_visible(label, true);
    backdrop::sync_z_order(label, hwnd);
    let _ = app.emit_to(
        label,
        "window-visibility",
        WindowVisibilityEvent {
            label: label.to_string(),
            visible: true,
        },
    );
    let _ = emit_shell_window_state(app, &st, label);
}

pub(crate) fn show_settings_window_main_thread(
    app: &AppHandle,
    section: Option<String>,
    toggle: bool,
) -> Result<(), String> {
    let label = coordinator::SETTINGS_WINDOW_LABEL;
    let resolved_section = sanitize_settings_section_query(section.as_deref());

    // Close Start and Flyout immediately so Settings opens cleanly without Start flashing behind it.
    close_start_and_flyout_immediate(app);

    let st = app.state::<AppState>();
    let currently_visible = lock_unpoisoned(&st.coordinator).is_window_visible(label);
    let existing_hwnd = app.get_webview_window(label).and_then(|w| win_hwnd(&w));
    let existing_iconic = existing_hwnd.is_some_and(win_shell::is_window_iconic);
    let existing_foreground =
        existing_hwnd.is_some_and(win_shell::is_desktop_window_visible_and_foreground);

    // Toggle-close only for generic Settings toggle (`resolved_section.is_none()`); explicit section
    // deep links (e.g. Style Studio, Screenshots, Window Snap) always navigate & focus cleanly.
    if toggle && resolved_section.is_none() && currently_visible && !existing_iconic && existing_foreground {
        let _ = hide_shell_window_internal(app, label);
        return Ok(());
    }

    let (win, hwnd, was_newly_created) =
        ensure_settings_window_main_thread(app, resolved_section.as_deref())?;
    let monitors = current_monitors_for_host();
    let text_scale = win_shell::windows_text_scale_factor();
    let saved = lock_unpoisoned(&st.config).shell_windows.get(label).cloned();
    let resolved_bounds = coordinator::resolve_desktop_window_bounds(
        saved.as_ref(),
        desktop_window_default_size(label),
        &monitors,
        text_scale,
    );
    let rect = resolved_bounds.rect_px;
    let effective_scale = resolved_bounds.effective_scale;
    let aot = saved.as_ref().is_some_and(|s| s.always_on_top);
    let maximized = resolved_bounds.maximized;
    let restore_rect = if maximized {
        saved.as_ref().map(|s| {
            let mut unmax = s.clone();
            unmax.maximized = false;
            coordinator::resolve_desktop_window_bounds(
                Some(&unmax),
                desktop_window_default_size(label),
                &monitors,
                text_scale,
            )
            .rect_px
        })
    } else {
        Some(rect)
    };

    {
        let mut coord = lock_unpoisoned(&st.coordinator);
        if let Some(sec) = resolved_section.as_ref() {
            coord.queue_pending_handoff(
                label,
                PendingHandoff::OpenSettingsSection {
                    section: sec.clone(),
                },
            );
        }
        let _ = coord.show_shell_window(label);
        let _ = coord.set_shell_window_always_on_top(label, aot);
        let _ = coord.set_shell_window_maximized(label, maximized, restore_rect);
    }

    let already_live_visible = currently_visible && !existing_iconic && !was_newly_created;

    let nav_nonce = {
        let mut rs = lock_unpoisoned(settings_reveal_state());
        rs.reveal_gen = rs.reveal_gen.wrapping_add(1);
        rs.last_section = resolved_section.clone();
        if already_live_visible {
            rs.awaiting_ack = false;
            rs.pending_rect = None;
            rs.pending_maximized = false;
        } else {
            rs.awaiting_ack = true;
            rs.pending_rect = Some(rect);
            rs.pending_maximized = maximized;
        }
        rs.reveal_gen
    };

    if !already_live_visible {
        win_shell::clear_iconic_while_hidden(hwnd);
        win_shell::restore_zoomed_window(hwnd);
        win_shell::set_window_bounds_atomic(
            hwnd,
            rect.left,
            rect.top,
            rect.width(),
            rect.height(),
            aot,
        );
        win_shell::set_desktop_window_topmost(hwnd, aot);
        sync_shell_window_backdrop(app, label, hwnd, rect, effective_scale, false, maximized);
        backdrop::set_topmost(label, hwnd, aot);
        set_webview_memory_low(&win, false);
    }

    let latest_theme = st.current_theme_snapshot();
    let cfg_snap = lock_unpoisoned(&st.config).clone();
    let _ = app.emit_to(label, "theme-updated", &latest_theme);
    let _ = app.emit_to(label, "config-updated", &cfg_snap);
    let _ = app.emit_to(
        label,
        "window-visibility",
        WindowVisibilityEvent {
            label: label.to_string(),
            visible: true,
        },
    );
    let _ = emit_shell_window_state(app, &st, label);
    let _ = app.emit_to(
        label,
        "settings-navigate",
        SettingsNavigateEvent {
            section: resolved_section,
            nonce: nav_nonce,
        },
    );

    if already_live_visible {
        let _ = win_shell::bring_desktop_window_to_foreground_verified(hwnd, aot);
        let _ = win.set_focus();
        windows_tracker::record_window_mru(hwnd);
        backdrop::sync_z_order(label, hwnd);
        return Ok(());
    }

    let fallback_ms = if was_newly_created { 550 } else { 150 };
    let h_fallback = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(fallback_ms)).await;
        let to_reveal = {
            let mut rs = lock_unpoisoned(settings_reveal_state());
            if rs.reveal_gen == nav_nonce && rs.awaiting_ack {
                rs.awaiting_ack = false;
                rs.pending_rect.take().map(|r| (r, rs.pending_maximized))
            } else {
                None
            }
        };
        if let Some((reveal_rect, reveal_max)) = to_reveal {
            let h_main = h_fallback.clone();
            let _ = h_fallback.run_on_main_thread(move || {
                commit_reveal_settings_window_main_thread(&h_main, reveal_rect, reveal_max);
            });
        }
    });

    Ok(())
}

#[tauri::command]
fn settings_ready_ack(app: AppHandle, nonce: u64) {
    let to_reveal = {
        let mut rs = lock_unpoisoned(settings_reveal_state());
        if rs.awaiting_ack && (nonce == 0 || nonce == rs.reveal_gen) {
            rs.awaiting_ack = false;
            rs.pending_rect.take().map(|r| (r, rs.pending_maximized))
        } else {
            None
        }
    };
    if let Some((rect, maximized)) = to_reveal {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            commit_reveal_settings_window_main_thread(&h, rect, maximized);
        });
    }
}

pub(crate) fn open_settings_section_crate(
    app: &AppHandle,
    _state: &AppState,
    section: String,
    toggle: bool,
) {
    let resolved = {
        let trimmed = section.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };
    let h = app.clone();
    tauri::async_runtime::spawn(async move {
        let h_main = h.clone();
        let _ = h.run_on_main_thread(move || {
            let _ = show_settings_window_main_thread(&h_main, resolved, toggle);
        });
    });
}

pub(crate) fn emit_clipboard_updates_if_visible_crate(
    app: &AppHandle,
    state: &AppState,
    clips: &[ClipboardEntry],
) {
    emit_clipboard_updates_if_visible(app, state, clips);
}

pub(crate) fn ensure_screenshot_editor_window_main_thread(
    app: &AppHandle,
) -> Result<(WebviewWindow, isize), String> {
    let label = coordinator::SCREENSHOT_EDITOR_LABEL;
    if let Some(win) = app.get_webview_window(label) {
        let hwnd = win_hwnd(&win)
            .ok_or_else(|| "Окно редактора скриншотов не имеет Win32 HWND".to_string())?;
        return Ok((win, hwnd));
    }

    let win = tauri::WebviewWindowBuilder::new(
        app,
        label,
        tauri::WebviewUrl::App("index.html?view=screenshot_editor".into()),
    )
    .title(desktop_window_display_name(label))
    .inner_size(960.0, 680.0)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .resizable(false)
    .visible(false)
    .focused(false)
    .skip_taskbar(false)
    .build()
    .map_err(|e| format!("Не удалось создать окно редактора скриншотов: {e}"))?;

    let Some(hwnd) = win_hwnd(&win) else {
        let _ = win.destroy();
        return Err("Окно редактора скриншотов не имеет Win32 HWND".to_string());
    };

    win_shell::style_desktop_window(hwnd, label, false);
    windows_tracker::register_own_desktop_window(
        hwnd,
        label,
        desktop_window_group_key(label),
        desktop_window_display_name(label),
    );
    win_shell::set_desktop_window_topmost(hwnd, false);

    let h_close = app.clone();
    win.on_window_event(move |ev| match ev {
        tauri::WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let h = h_close.clone();
            let _ = h_close.run_on_main_thread(move || {
                let _ = hide_shell_window_internal(&h, label);
            });
        }
        tauri::WindowEvent::Focused(true) => {
            windows_tracker::record_window_mru(hwnd);
        }
        _ => {}
    });

    let st = app.state::<AppState>();
    let latest_theme = st.current_theme_snapshot();
    let cfg_snap = lock_unpoisoned(&st.config).clone();
    let _ = app.emit_to(label, "theme-updated", &latest_theme);
    let _ = app.emit_to(label, "config-updated", &cfg_snap);

    Ok((win, hwnd))
}

pub(crate) fn show_screenshot_editor_main_thread(
    app: &AppHandle,
    desired_rect: Option<PixelRect>,
    handoff: PendingHandoff,
    emit_event: (&str, serde_json::Value),
) -> Result<isize, String> {
    let label = coordinator::SCREENSHOT_EDITOR_LABEL;
    let (win, hwnd) = ensure_screenshot_editor_window_main_thread(app)?;
    let st = app.state::<AppState>();
    let monitors = current_monitors_for_host();
    let text_scale = win_shell::windows_text_scale_factor();

    let (rect, effective_scale) = if let Some(explicit_rect) = desired_rect {
        let cx = explicit_rect.left + explicit_rect.width() / 2;
        let cy = explicit_rect.top + explicit_rect.height() / 2;
        let mon = monitors
            .iter()
            .find(|m| {
                cx >= m.monitor_rect.left
                    && cx < m.monitor_rect.right
                    && cy >= m.monitor_rect.top
                    && cy < m.monitor_rect.bottom
            })
            .cloned()
            .unwrap_or_else(|| active_monitor_for_overlay(&monitors));
        let sf = coordinator::compute_effective_scale(mon.dpi, text_scale);
        (explicit_rect, sf)
    } else {
        let saved = lock_unpoisoned(&st.config).shell_windows.get(label).cloned();
        let resolved = coordinator::resolve_desktop_window_bounds(
            saved.as_ref(),
            desktop_window_default_size(label),
            &monitors,
            text_scale,
        );
        (resolved.rect_px, resolved.effective_scale)
    };

    let is_session_open = matches!(handoff, PendingHandoff::OpenScreenshot { .. });
    let session_id_for_ack = match &handoff {
        PendingHandoff::OpenScreenshot { session_id } => Some(session_id.clone()),
        _ => None,
    };

    {
        let mut coord = lock_unpoisoned(&st.coordinator);
        coord.queue_pending_handoff(label, handoff);
        let _ = coord.show_shell_window(label);
        let _ = coord.set_shell_window_always_on_top(label, false);
        let _ = coord.set_shell_window_maximized(label, false, Some(rect));
    }

    // Hide & clear iconic/zoomed state BEFORE positioning/sizing so the user never sees a stale
    // previous screenshot, an iconic `(-32000,-32000)` stuck window, or a big->small resize jump.
    if is_session_open {
        backdrop::set_visible(label, false);
        win_shell::set_desktop_window_visible(hwnd, false, false);
    }
    win_shell::clear_iconic_while_hidden(hwnd);
    win_shell::restore_zoomed_window(hwnd);
    win_shell::set_window_bounds_atomic(
        hwnd,
        rect.left,
        rect.top,
        rect.width(),
        rect.height(),
        false,
    );
    win_shell::set_desktop_window_topmost(hwnd, false);
    sync_shell_window_backdrop(app, label, hwnd, rect, effective_scale, false, false);
    backdrop::set_topmost(label, hwnd, false);
    set_webview_memory_low(&win, false);

    let latest_theme = st.current_theme_snapshot();
    let cfg_snap = lock_unpoisoned(&st.config).clone();
    let _ = app.emit_to(label, "theme-updated", &latest_theme);
    let _ = app.emit_to(label, "config-updated", &cfg_snap);
    let _ = app.emit_to(
        label,
        "window-visibility",
        WindowVisibilityEvent {
            label: label.to_string(),
            visible: true,
        },
    );
    let _ = emit_shell_window_state(app, &st, label);

    if is_session_open {
        let _ = tools_commands::arm_screenshot_editor_reveal_ack(app, session_id_for_ack, rect);
        let _ = app.emit_to(label, emit_event.0, emit_event.1);
    } else {
        tools_commands::clear_screenshot_editor_reveal_ack();
        let _ = app.emit_to(label, emit_event.0, emit_event.1);
        commit_reveal_screenshot_editor_main_thread(app, rect);
    }
    Ok(hwnd)
}

pub(crate) fn commit_reveal_screenshot_editor_main_thread(app: &AppHandle, rect: PixelRect) {
    let label = coordinator::SCREENSHOT_EDITOR_LABEL;
    let st = app.state::<AppState>();
    let still_open = lock_unpoisoned(&st.coordinator).is_window_visible(label);
    if !still_open {
        return;
    }
    let Some(win) = app.get_webview_window(label) else {
        return;
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return;
    };
    // Surface cleanly above fullscreen/borderless games (e.g. PoE 2) without leaving
    // the editor pinned topmost afterwards (`AD-9`, `AD-11`).
    win_shell::bring_desktop_window_over_fullscreen(hwnd, false);
    // Re-assert exact bounds in case SW_RESTORE from iconic modified placement.
    win_shell::set_window_bounds_atomic(
        hwnd,
        rect.left,
        rect.top,
        rect.width(),
        rect.height(),
        false,
    );
    backdrop::set_visible(label, true);
    backdrop::sync_z_order(label, hwnd);
    let _ = win.set_focus();
    windows_tracker::record_window_mru(hwnd);
}

pub(crate) fn destroy_screenshot_editor_window_main_thread(app: &AppHandle) {
    let label = coordinator::SCREENSHOT_EDITOR_LABEL;
    backdrop::set_visible(label, false);
    backdrop::detach(label);
    if let Some(win) = app.get_webview_window(label) {
        if let Some(hwnd) = win_hwnd(&win) {
            windows_tracker::clear_last_desktop_foreground_if(hwnd);
            windows_tracker::unregister_own_desktop_window(hwnd);
        }
        let st = app.state::<AppState>();
        lock_unpoisoned(&st.coordinator).remove_dynamic_shell_window(label);
        let _ = win.destroy();
    }
}

pub(crate) fn reveal_file_in_obsidian_explorer_crate(
    app: &AppHandle,
    file_path: &std::path::Path,
) -> Result<(), String> {
    let raw = file_path.to_string_lossy().into_owned();
    let (resolved_dir, resolved_select) =
        file_explorer::resolve_open_location_target(&raw, None)?;
    let open_req_id = {
        let st = app.state::<AppState>();
        let seq = st.explorer_handoff_seq.fetch_add(1, Ordering::Relaxed);
        format!("open-{seq}")
    };
    let handoff = PendingHandoff::OpenLocation {
        path: resolved_dir,
        select_file: resolved_select,
        request_id: Some(open_req_id),
    };
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    let h = app.clone();
    app.run_on_main_thread(move || {
        let res = open_location_in_explorer_main_thread(&h, handoff, false);
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Не удалось переключиться в главный поток: {e}"))?;
    rx.recv_timeout(std::time::Duration::from_secs(3))
        .map_err(|_| "Не удалось открыть Obsidian Explorer".to_string())?
}

pub(crate) fn hide_screenshot_editor_window_crate(app: &AppHandle) {
    let _ = hide_shell_window_internal(app, coordinator::SCREENSHOT_EDITOR_LABEL);
}

/// Applies externally snapped physical pixel bounds `(left, top, right, bottom)` to an own
/// PrismBar desktop window (`explorer*`, `task_manager`, `screenshot_editor`) on the main thread
/// without adding `WS_THICKFRAME` (`AD-1` / `AD-9`).
pub fn apply_external_desktop_bounds(
    app: &AppHandle,
    label: &str,
    rect: (i32, i32, i32, i32),
) -> Result<PixelRect, String> {
    let st = app.state::<AppState>();
    let px = lock_unpoisoned(&st.coordinator).apply_external_bounds(label, rect)?;
    st.frameless_resize_gen.fetch_add(1, Ordering::AcqRel);
    if let Some(win) = app.get_webview_window(label) {
        if let Some(hwnd) = win_hwnd(&win) {
            if win_shell::is_window_zoomed(hwnd) {
                win_shell::restore_zoomed_window(hwnd);
            }
            let aot = lock_unpoisoned(&st.coordinator)
                .shell_window_state(label)
                .is_some_and(|s| s.always_on_top);
            win_shell::set_window_bounds_atomic(
                hwnd,
                px.left,
                px.top,
                px.width(),
                px.height(),
                aot,
            );
            let text_scale = win_shell::windows_text_scale_factor();
            let sf = win_shell::monitor_work_area_for_hwnd(hwnd)
                .map(|m| coordinator::compute_effective_scale(m.dpi, text_scale))
                .unwrap_or_else(|| scale_factor(app));
            sync_shell_window_backdrop(app, label, hwnd, px, sf, true, false);
            let _ = emit_shell_window_state(app, &st, label);
            persist_desktop_window_bounds(app, label);
        }
    }
    Ok(px)
}

fn apply_autostart_transaction<FReg>(
    config_mutex: &Mutex<TestBarConfig>,
    path: &std::path::Path,
    enable: bool,
    mut apply_registry: FReg,
) -> Result<(TestBarConfig, bool), String>
where
    FReg: FnMut(bool) -> Result<(), String>,
{
    let mut guard = lock_unpoisoned(config_mutex);
    let prev_enabled = guard.autostart;
    apply_registry(enable)?;
    if prev_enabled == enable {
        return Ok((guard.clone(), false));
    }
    let mut candidate = guard.clone();
    candidate.autostart = enable;
    if let Err(err) = normalize_bump_and_save(&mut candidate, path) {
        let _ = apply_registry(prev_enabled);
        return Err(err);
    }
    *guard = candidate.clone();
    Ok((candidate, true))
}

// ======================= TAURI IPC COMMANDS =======================

/// Tri-state IPC argument distinguishing omitted (`Unset` -> keep unchanged),
/// explicit JSON `null` (`Null` -> clear), and a provided value (`Value(T)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatchArg<T> {
    Unset,
    Null,
    Value(T),
}

impl<T> PatchArg<T> {
    pub fn into_double_option(self) -> Option<Option<T>> {
        match self {
            PatchArg::Unset => None,
            PatchArg::Null => Some(None),
            PatchArg::Value(v) => Some(Some(v)),
        }
    }
}

impl<'de, T: serde::de::DeserializeOwned, R: tauri::Runtime> tauri::ipc::CommandArg<'de, R>
    for PatchArg<T>
{
    fn from_command(
        command: tauri::ipc::CommandItem<'de, R>,
    ) -> Result<Self, tauri::ipc::InvokeError> {
        let name = command.name;
        let arg = command.key;
        match command.message.payload() {
            tauri::ipc::InvokeBody::Json(v) => match v.get(arg) {
                None => Ok(PatchArg::Unset),
                Some(serde_json::Value::Null) => Ok(PatchArg::Null),
                Some(val) => T::deserialize(val)
                    .map(PatchArg::Value)
                    .map_err(|e| tauri::Error::InvalidArgs(name, arg, e).into()),
            },
            tauri::ipc::InvokeBody::Raw(_) => Err(tauri::Error::InvalidArgs(
                name,
                arg,
                serde::de::Error::custom("expected json body"),
            )
            .into()),
        }
    }
}

#[tauri::command]
fn get_config(state: State<AppState>) -> TestBarConfig {
    lock_unpoisoned(&state.config).clone()
}

#[tauri::command]
fn set_bar_mode(
    app: AppHandle,
    state: State<AppState>,
    mode: String,
) -> Result<TestBarConfig, String> {
    let target_mode = if mode == "edge" { "edge" } else { "dock" };
    let path = config::config_path();
    let (updated, changed) = mutate_config_at(&state.config, &path, |cfg| {
        if cfg.bar_mode == target_mode {
            return false;
        }
        cfg.bar_mode = target_mode.to_string();
        true
    })?;
    if changed {
        if state.hide_native {
            win_shell::update_appbar_mode(BarMode::from_config_str(&updated.bar_mode));
        }
        position_taskbar_window(&app);
        sync_secondary_taskbar(&app);
        let actions = lock_unpoisoned(&state.coordinator).on_taskbar_bounds_updated();
        apply_coordinator_actions(&app, &actions, None);
        lock_unpoisoned(&state.start_sent).config_rev = Some(updated.revision);
        let _ = app.emit("config-updated", &updated);
    }
    Ok(updated)
}

#[tauri::command]
fn set_secondary_taskbar_mode(
    app: AppHandle,
    state: State<AppState>,
    mode: String,
) -> Result<TestBarConfig, String> {
    let target_mode = config::validate_secondary_taskbar_mode(&mode)?;
    let path = config::config_path();
    let (updated, changed) = mutate_config_at(&state.config, &path, |cfg| {
        if cfg.secondary_taskbar_mode == target_mode {
            return false;
        }
        cfg.secondary_taskbar_mode = target_mode.to_string();
        true
    })?;
    sync_secondary_taskbar(&app);
    if changed {
        lock_unpoisoned(&state.start_sent).config_rev = Some(updated.revision);
        let _ = app.emit("config-updated", &updated);
    }
    Ok(updated)
}

#[tauri::command]
fn set_autostart(
    app: AppHandle,
    state: State<AppState>,
    enable: bool,
) -> Result<TestBarConfig, String> {
    let path = config::config_path();
    let (updated, changed) =
        apply_autostart_transaction(&state.config, &path, enable, config::set_windows_autostart)?;
    if changed {
        lock_unpoisoned(&state.start_sent).config_rev = Some(updated.revision);
        let _ = app.emit("config-updated", &updated);
    }
    Ok(updated)
}

#[tauri::command]
fn resize_taskbar_dock(
    app: AppHandle,
    state: State<AppState>,
    logical_width: i32,
    monitor: Option<String>,
) {
    if monitor.as_deref() == Some("secondary") {
        *lock_unpoisoned(&state.secondary_taskbar_content_width) = Some(logical_width);
        position_secondary_taskbar_window(&app);
        return;
    }
    *lock_unpoisoned(&state.taskbar_content_width) = logical_width;
    position_taskbar_window(&app);
    let actions = lock_unpoisoned(&state.coordinator).on_taskbar_bounds_updated();
    apply_coordinator_actions(&app, &actions, None);
}

#[tauri::command]
fn toggle_start(app: AppHandle, force: Option<bool>, monitor: Option<String>) {
    dispatch_coordinator(&app, None, |coord| {
        coord.request_toggle_start_on_monitor(force, monitor, monotonic_ms())
    });
}

#[tauri::command]
fn get_start_surface_state(state: State<AppState>) -> coordinator::StartSurfaceStateDto {
    lock_unpoisoned(&state.coordinator).start_surface_state()
}

#[tauri::command]
fn sync_start_surface_mode(
    app: AppHandle,
    state: State<AppState>,
    mode: String,
    settings_section: Option<String>,
) {
    let parsed_mode = match mode.trim().to_ascii_lowercase().as_str() {
        "settings" => coordinator::StartSurfaceMode::Settings {
            section: settings_section
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
        },
        "style_studio" => coordinator::StartSurfaceMode::StyleStudio {
            origin: "start".to_string(),
        },
        _ => coordinator::StartSurfaceMode::Spaces,
    };
    let next_surface = {
        let mut coord = lock_unpoisoned(&state.coordinator);
        if coord.sync_start_surface_mode(parsed_mode) {
            Some(coord.start_surface_state())
        } else {
            None
        }
    };
    if let Some(surface) = next_surface {
        emit_start_surface_state_if_changed(&app, &state, surface);
    }
}

#[tauri::command]
async fn open_start_settings(app: AppHandle, toggle: Option<bool>) {
    let should_toggle = toggle.unwrap_or(true);
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let _ = show_settings_window_main_thread(&h, None, should_toggle);
    });
}

#[tauri::command]
async fn open_style_studio(
    app: AppHandle,
    _origin: Option<String>,
    toggle: Option<bool>,
) {
    let should_toggle = toggle.unwrap_or(true);
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let _ = show_settings_window_main_thread(&h, Some("appearance".to_string()), should_toggle);
    });
}

#[tauri::command]
fn consume_pending_handoff(state: State<AppState>, label: String) -> Option<PendingHandoff> {
    lock_unpoisoned(&state.coordinator).consume_pending_handoff(label.trim())
}

#[tauri::command]
fn ack_explorer_handoff(state: State<AppState>, request_id: String, ok: bool) {
    let key = request_id.trim();
    if key.is_empty() {
        return;
    }
    if let Some(tx) = lock_unpoisoned(&state.explorer_handoff_acks).remove(key) {
        let _ = tx.send(ok);
    }
}

fn desktop_window_display_name(label: &str) -> &'static str {
    if coordinator::is_explorer_window_label(label) {
        "Obsidian Explorer"
    } else if label == "task_manager" {
        "Obsidian Task Manager"
    } else if label == coordinator::SCREENSHOT_EDITOR_LABEL {
        "Скриншоты"
    } else if label == coordinator::SETTINGS_WINDOW_LABEL {
        "Настройки PrismBar"
    } else {
        "PrismBar"
    }
}

fn desktop_window_group_key(label: &str) -> &'static str {
    if coordinator::is_explorer_window_label(label) {
        "prismbar:explorer"
    } else if label == "task_manager" {
        "prismbar:task_manager"
    } else if label == coordinator::SCREENSHOT_EDITOR_LABEL {
        "prismbar:screenshot_editor"
    } else if label == coordinator::SETTINGS_WINDOW_LABEL {
        "prismbar:settings"
    } else {
        "prismbar:window"
    }
}

fn desktop_window_default_size(label: &str) -> (f64, f64) {
    if coordinator::is_explorer_window_label(label) {
        (1180.0, 760.0)
    } else if label == "task_manager" {
        (1120.0, 720.0)
    } else if label == coordinator::SCREENSHOT_EDITOR_LABEL {
        (960.0, 680.0)
    } else if label == coordinator::SETTINGS_WINDOW_LABEL {
        (1060.0, 700.0)
    } else {
        (980.0, 680.0)
    }
}

fn emit_to_all_explorer_windows<S: serde::Serialize + Clone>(
    app: &AppHandle,
    event: &str,
    payload: &S,
) {
    let _ = app.emit_to("explorer", event, payload);
    for &lbl in coordinator::SECONDARY_EXPLORER_WINDOW_LABELS {
        if app.get_webview_window(lbl).is_some() {
            let _ = app.emit_to(lbl, event, payload);
        }
    }
}

fn resolve_active_explorer_label(app: &AppHandle) -> &'static str {
    let fg = win_shell::foreground_window_hwnd();
    if fg != 0 {
        for &lbl in coordinator::SECONDARY_EXPLORER_WINDOW_LABELS {
            if let Some(win) = app.get_webview_window(lbl) {
                if win_hwnd(&win) == Some(fg) {
                    return lbl;
                }
            }
        }
    }
    "explorer"
}

fn current_monitors_for_host() -> Vec<coordinator::MonitorWorkArea> {
    let list = win_shell::enumerate_monitors_with_work_area();
    if !list.is_empty() {
        return list;
    }
    let primary = win_shell::primary_monitor_rect();
    vec![coordinator::MonitorWorkArea {
        id: "PRIMARY".to_string(),
        work_area: PixelRect::new(primary.left, primary.top, primary.right, primary.bottom),
        monitor_rect: PixelRect::new(primary.left, primary.top, primary.right, primary.bottom),
        dpi: primary.dpi.max(96),
        is_primary: true,
    }]
}

fn active_monitor_for_overlay(monitors: &[coordinator::MonitorWorkArea]) -> coordinator::MonitorWorkArea {
    if let Some((cx, cy)) = win_shell::current_cursor_pos() {
        if let Some(found) = monitors.iter().find(|m| m.monitor_rect.contains(cx, cy)) {
            return found.clone();
        }
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .cloned()
        .unwrap_or_else(|| coordinator::MonitorWorkArea {
            id: "PRIMARY".to_string(),
            work_area: PixelRect::new(0, 0, 1920, 1080),
            monitor_rect: PixelRect::new(0, 0, 1920, 1080),
            dpi: 96,
            is_primary: true,
        })
}

fn compute_overlay_window_rect(
    label: &str,
    mon: &coordinator::MonitorWorkArea,
    text_scale: f64,
) -> (PixelRect, f64) {
    if label == "osd" {
        return coordinator::compute_osd_window_rect(OsdPosition::BottomCenter, false, mon, text_scale);
    }
    if label == "clipboard" {
        return coordinator::compute_clipboard_window_rect(
            ClipboardAnchorMode::Center,
            None,
            mon,
            text_scale,
        );
    }
    if label == "alttab" {
        let (rect, sf, _) = coordinator::compute_alttab_overlay_rect(0, false, mon, text_scale);
        return (rect, sf);
    }
    let sf = coordinator::compute_effective_scale(mon.dpi, text_scale);
    let wa = mon.work_area;
    let wa_w = wa.width().max(320);
    let wa_h = wa.height().max(240);
    let w = ((420.0 * sf).round() as i32).clamp(160, (wa_w - 16).max(160));
    let h = ((320.0 * sf).round() as i32).clamp(64, (wa_h - 16).max(64));
    let x = wa.left + (wa_w - w) / 2;
    let y = wa.top + (wa_h - h) / 2;
    (PixelRect::new(x, y, x + w, y + h), sf)
}

fn sync_shell_window_backdrop(
    app: &AppHandle,
    label: &str,
    hwnd: isize,
    rect: PixelRect,
    sf: f64,
    visible: bool,
    maximized: bool,
) {
    if backdrop::is_backdrop_excluded_label(label) {
        return;
    }
    let st = app.state::<AppState>();
    let (style, tokens) = st.current_backdrop_style_and_tokens();
    let is_desktop = coordinator::is_desktop_window_label(label);
    let insets = if is_desktop {
        BackdropInsets::ZERO
    } else if label == "osd" || label == "clipboard" {
        // Dedicated `osd` and `clipboard` overlays sit inside matching 16px logical shadow gutters.
        let pad = if label == "osd" {
            OSD_ROOT_PAD_LOGICAL
        } else {
            CLIPBOARD_ROOT_PAD_LOGICAL
        };
        BackdropInsets::uniform((pad * sf).round() as i32)
    } else {
        BackdropInsets::uniform((6.0 * sf).round() as i32)
    };
    let radius = if maximized {
        0.0
    } else if is_desktop {
        (tokens.radius_chassis_px as f64 * sf) as f32
    } else {
        (tokens.radius_lg_px as f64 * sf) as f32
    };
    if is_desktop {
        win_shell::set_desktop_window_corner_preference(hwnd, !maximized && radius >= 4.0);
        win_shell::sync_desktop_window_rounded_region(hwnd, radius);
    }
    backdrop::attach_or_sync(label, hwnd, rect, insets, radius, style, visible);
}

fn rect_intersects_any_monitor(
    rect: PixelRect,
    monitors: &[coordinator::MonitorWorkArea],
) -> bool {
    monitors.iter().any(|m| {
        let overlap_w = rect.right.min(m.work_area.right) - rect.left.max(m.work_area.left);
        let overlap_h = rect.bottom.min(m.work_area.bottom) - rect.top.max(m.work_area.top);
        overlap_w >= 100 && overlap_h >= 100
    })
}

fn emit_shell_window_state(app: &AppHandle, state: &AppState, label: &str) -> ShellWindowState {
    let ws = lock_unpoisoned(&state.coordinator)
        .shell_window_state(label)
        .unwrap_or_else(|| ShellWindowState {
            label: label.to_string(),
            visible: false,
            maximized: false,
            always_on_top: coordinator::is_overlay_window_label(label),
            idle_suspended: true,
        });
    let _ = app.emit_to(label, "shell-window-state", &ws);
    ws
}

fn persist_desktop_window_bounds(app: &AppHandle, label: &str) {
    if !coordinator::is_desktop_window_label(label)
        || coordinator::is_secondary_explorer_window_label(label)
    {
        return;
    }
    let Some(win) = app.get_webview_window(label) else {
        return;
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return;
    };
    let Some(current_rect) = win_shell::get_window_pixel_rect(hwnd) else {
        return;
    };
    let st = app.state::<AppState>();
    let (maximized, always_on_top, restore_rect) = {
        let coord = lock_unpoisoned(&st.coordinator);
        let ws = coord.shell_window_state(label);
        (
            ws.as_ref().is_some_and(|s| s.maximized) || win_shell::is_window_zoomed(hwnd),
            ws.as_ref().is_some_and(|s| s.always_on_top),
            coord.shell_window_restore_rect(label),
        )
    };
    let rect_to_save = if maximized {
        restore_rect.unwrap_or(current_rect)
    } else {
        current_rect
    };
    let monitors = current_monitors_for_host();
    let mon = win_shell::monitor_work_area_for_hwnd(hwnd)
        .or_else(|| {
            let cx = rect_to_save.left + rect_to_save.width() / 2;
            let cy = rect_to_save.top + rect_to_save.height() / 2;
            monitors
                .iter()
                .find(|m| m.monitor_rect.contains(cx, cy))
                .cloned()
        })
        .unwrap_or_else(|| active_monitor_for_overlay(&monitors));
    let text_scale = win_shell::windows_text_scale_factor();
    let saved = coordinator::capture_saved_window_bounds(
        rect_to_save,
        &mon,
        text_scale,
        maximized,
        always_on_top,
    );
    let label_owned = label.to_string();
    let _ = mutate_config_and_emit(app, &st, move |cfg| {
        config::set_shell_window_bounds(cfg, &label_owned, saved.clone()).unwrap_or(false)
    });
}

fn sync_task_manager_etw_desired(state: &AppState) {
    let visible = lock_unpoisoned(&state.coordinator).is_window_visible("task_manager");
    let poll_ms = lock_unpoisoned(&state.config).task_manager.poll_interval_ms;
    let helper_st = state.helper.status();
    let want_etw = visible && poll_ms != 0 && !helper_st.version_mismatch;
    state.helper.set_desired_etw_active(want_etw);
    let helper_clone = Arc::clone(&state.helper);
    let _ = tauri::async_runtime::spawn_blocking(move || {
        helper_clone.reconcile_etw_active();
    });
}

fn show_shell_window_internal(app: &AppHandle, label: &str) -> Result<ShellWindowState, String> {
    if !coordinator::is_desktop_window_label(label) && !coordinator::is_overlay_window_label(label) {
        return Err(format!("Unsupported managed shell window label: {label}"));
    }
    if label == "clipboard" {
        return open_clipboard_hud_internal(app);
    }
    // `osd` is strictly driven by `trigger_osd_internal` with an auto-hide timer and fullscreen
    // suppression — never show an empty persistent `PrismBar OSD` topmost window via generic show.
    if label == "osd" {
        let st = app.state::<AppState>();
        if !lock_unpoisoned(&st.osd_session).is_visible() {
            force_hide_osd(app);
        }
        return Ok(emit_shell_window_state(app, &st, "osd"));
    }
    let Some(win) = app.get_webview_window(label) else {
        return Err(format!("Shell window `{label}` is not registered"));
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return Err(format!("Shell window `{label}` has no Win32 HWND"));
    };

    let st = app.state::<AppState>();
    let text_scale = win_shell::windows_text_scale_factor();
    let monitors = current_monitors_for_host();
    let latest_theme = st.current_theme_snapshot();

    if coordinator::is_desktop_window_label(label) {
        let saved = lock_unpoisoned(&st.config).shell_windows.get(label).cloned();
        let saved_aot = saved.as_ref().is_some_and(|s| s.always_on_top);
        let default_size = desktop_window_default_size(label);
        let resolved = coordinator::resolve_desktop_window_bounds(
            saved.as_ref(),
            default_size,
            &monitors,
            text_scale,
        );
        let restore_rect = if resolved.maximized {
            let mut unmax_saved = saved.clone();
            if let Some(ref mut sb) = unmax_saved {
                sb.maximized = false;
            }
            coordinator::resolve_desktop_window_bounds(
                unmax_saved.as_ref(),
                default_size,
                &monitors,
                text_scale,
            )
            .rect_px
        } else {
            resolved.rect_px
        };
        {
            let mut coord = lock_unpoisoned(&st.coordinator);
            let _ = coord.show_shell_window(label);
            let _ = coord.set_shell_window_always_on_top(label, saved_aot);
            let _ = coord.set_shell_window_maximized(
                label,
                resolved.maximized,
                Some(restore_rect),
            );
        }
        if coordinator::is_explorer_window_label(label) {
            st.explorer_services.resume();
        } else if label == "task_manager" {
            st.tm_poller.set_active(true);
            sync_task_manager_etw_desired(&st);
            let cfg_snap = lock_unpoisoned(&st.config).clone();
            let helper_snap = st.helper.status();
            let _ = app.emit_to("task_manager", "config-updated", &cfg_snap);
            let _ = app.emit_to("task_manager", "helper-status-updated", &helper_snap);
        }
        win_shell::restore_zoomed_window(hwnd);
        win_shell::set_window_bounds_atomic(
            hwnd,
            resolved.rect_px.left,
            resolved.rect_px.top,
            resolved.rect_px.width(),
            resolved.rect_px.height(),
            saved_aot,
        );
        win_shell::set_desktop_window_topmost(hwnd, saved_aot);
        sync_shell_window_backdrop(
            app,
            label,
            hwnd,
            resolved.rect_px,
            resolved.effective_scale,
            false,
            resolved.maximized,
        );
        backdrop::set_topmost(label, hwnd, saved_aot);
        set_webview_memory_low(&win, false);
        let _ = app.emit_to(label, "theme-updated", &latest_theme);
        let _ = app.emit_to(
            label,
            "window-visibility",
            WindowVisibilityEvent {
                label: label.to_string(),
                visible: true,
            },
        );
        let ws = emit_shell_window_state(app, &st, label);
        st.overlay_prev_fg.store(0, Ordering::Release);
        if label == "task_manager" || coordinator::is_explorer_window_label(label) {
            win_shell::bring_desktop_window_over_fullscreen(hwnd, saved_aot);
        } else {
            win_shell::set_desktop_window_visible(hwnd, true, saved_aot);
        }
        backdrop::set_visible(label, true);
        backdrop::sync_z_order(label, hwnd);
        let _ = win.set_focus();
        windows_tracker::record_window_mru(hwnd);
        if resolved.fell_back_to_primary {
            persist_desktop_window_bounds(app, label);
        }
        Ok(ws)
    } else {
        let mon = active_monitor_for_overlay(&monitors);
        let (rect, sf) = compute_overlay_window_rect(label, &mon, text_scale);
        {
            let mut coord = lock_unpoisoned(&st.coordinator);
            let _ = coord.show_shell_window(label);
            st.sync_overlay_flag(&coord);
        }
        win_shell::set_window_bounds_atomic(
            hwnd,
            rect.left,
            rect.top,
            rect.width(),
            rect.height(),
            true,
        );
        sync_shell_window_backdrop(app, label, hwnd, rect, sf, false, false);
        set_webview_memory_low(&win, false);
        let _ = app.emit_to(label, "theme-updated", &latest_theme);
        let _ = app.emit_to(
            label,
            "window-visibility",
            WindowVisibilityEvent {
                label: label.to_string(),
                visible: true,
            },
        );
        let ws = emit_shell_window_state(app, &st, label);
        let no_activate = label == "osd";
        win_shell::set_window_visible(hwnd, true, no_activate);
        if !backdrop::is_backdrop_excluded_label(label) {
            backdrop::set_visible(label, true);
            backdrop::sync_z_order(label, hwnd);
        }
        if !no_activate {
            let _ = win.set_focus();
        }
        Ok(ws)
    }
}

fn hide_shell_window_internal(app: &AppHandle, label: &str) -> Result<ShellWindowState, String> {
    if !coordinator::is_desktop_window_label(label) && !coordinator::is_overlay_window_label(label) {
        return Err(format!("Unsupported managed shell window label: {label}"));
    }
    let st = app.state::<AppState>();
    if coordinator::is_desktop_window_label(label) {
        st.frameless_resize_gen.fetch_add(1, Ordering::AcqRel);
    }
    if label == "alttab" {
        teardown_alttab_helper_and_thumbs(&st, true);
        let _ = app.emit_to("alttab", "alttab-hide", ());
    } else if label == "osd" {
        let gen = lock_unpoisoned(&st.osd_session).force_hide();
        let _ = app.emit_to("osd", "osd-hidden", OsdGenEvent { gen });
    } else if label == "clipboard" {
        st.clipboard_prev_fg.store(0, Ordering::Release);
        *lock_unpoisoned(&st.clipboard_sent_sig) = None;
        let _ = app.emit_to("clipboard", "clipboard-hide", ());
    }
    let any_explorer_still_vis = {
        let mut coord = lock_unpoisoned(&st.coordinator);
        if label == "alttab" {
            coord.clear_alttab_step_dedup();
        }
        let _ = coord.hide_shell_window(label);
        st.sync_overlay_flag(&coord);
        coord.any_explorer_window_visible()
    };
    if coordinator::is_explorer_window_label(label) {
        if !any_explorer_still_vis {
            st.explorer_services.suspend_all();
        } else {
            let services = Arc::clone(&st.explorer_services);
            let win_lbl = label.to_string();
            let h = app.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                services.release_window_services(&win_lbl, move |ev| {
                    emit_to_all_explorer_windows(&h, "explorer-fs-changed", &ev);
                });
            });
        }
    } else if label == "task_manager" {
        st.tm_poller.set_active(false);
        telemetry::clear_performance_history();
        sync_task_manager_etw_desired(&st);
        let helper_scan_ids = st.lock_scans.cancel_all();
        if !helper_scan_ids.is_empty() {
            let helper_clone = Arc::clone(&st.helper);
            let _ = tauri::async_runtime::spawn_blocking(move || {
                for id in helper_scan_ids {
                    helper_clone.cancel_file_lock_scan(id);
                }
            });
        }
    }
    let _ = app.emit_to(
        label,
        "window-visibility",
        WindowVisibilityEvent {
            label: label.to_string(),
            visible: false,
        },
    );
    let ws = emit_shell_window_state(app, &st, label);
    if label == "clipboard" {
        st.clipboard_dismissed_at_ms
            .store(monotonic_ms(), Ordering::Release);
    }
    if label == coordinator::SETTINGS_WINDOW_LABEL {
        {
            let mut rs = lock_unpoisoned(settings_reveal_state());
            rs.awaiting_ack = false;
            rs.pending_rect = None;
        }
        if let Some(win) = app.get_webview_window(label) {
            if win_hwnd(&win).is_some_and(|h| !win_shell::is_window_iconic(h)) {
                persist_desktop_window_bounds(app, label);
            }
        }
    }
    if !backdrop::is_backdrop_excluded_label(label) {
        backdrop::set_visible(label, false);
    }
    if let Some(win) = app.get_webview_window(label) {
        if label == "osd" {
            set_webview_controller_visible(&win, false);
        }
        let closed_hwnd = win_hwnd(&win);
        if let Some(hwnd) = closed_hwnd {
            if coordinator::is_desktop_window_label(label) {
                windows_tracker::clear_last_desktop_foreground_if(hwnd);
                win_shell::set_desktop_window_visible(hwnd, false, true);
            } else {
                win_shell::set_window_visible(hwnd, false, true);
            }
        }
        if coordinator::is_secondary_explorer_window_label(label) {
            if let Some(hwnd) = closed_hwnd {
                windows_tracker::unregister_own_desktop_window(hwnd);
            }
            lock_unpoisoned(&st.coordinator).remove_dynamic_shell_window(label);
            let _ = win.destroy();
        } else {
            set_webview_memory_low(&win, true);
        }
    }
    if label == coordinator::SCREENSHOT_EDITOR_LABEL {
        tools_commands::on_screenshot_editor_hidden(app);
    }
    Ok(ws)
}

const CLIPBOARD_DISMISS_DEBOUNCE_MS: u64 = 180;

fn excluded_shell_overlay_hwnds(app: &AppHandle) -> Vec<isize> {
    let mut hwnds = Vec::with_capacity(8);
    for label in [
        "taskbar",
        "taskbar-secondary",
        "start",
        "flyout",
        "alttab",
        "osd",
        "clipboard",
    ] {
        if let Some(win) = app.get_webview_window(label) {
            if let Some(h) = win_hwnd(&win) {
                hwnds.push(h);
            }
        }
    }
    hwnds
}

fn build_clipboard_hud_state(state: &AppState) -> ClipboardHudState {
    let entries = system_widgets::get_clipboard_history();
    let paused = system_widgets::is_clipboard_paused();
    let stats = system_widgets::get_clipboard_vault_stats();
    let settings = lock_unpoisoned(&state.config).clipboard.clone();
    let open_seq = state.clipboard_open_seq.load(Ordering::Acquire);
    let visible = lock_unpoisoned(&state.coordinator).is_window_visible("clipboard");
    ClipboardHudState {
        entries,
        paused,
        stats,
        settings,
        open_seq,
        visible,
    }
}

fn open_clipboard_hud_internal(app: &AppHandle) -> Result<ShellWindowState, String> {
    let Some(win) = app.get_webview_window("clipboard") else {
        return Err("Shell window `clipboard` is not registered".to_string());
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return Err("Shell window `clipboard` has no Win32 HWND".to_string());
    };
    let st = app.state::<AppState>();

    // Record `previous_foreground_hwnd` strictly BEFORE showing `clipboard` (`AD-14` §1).
    let excluded = excluded_shell_overlay_hwnds(app);
    let live_fg = win_shell::current_foreground_hwnd();
    let captured_prev = if live_fg != 0
        && !excluded.contains(&live_fg)
        && !win_shell::is_hwnd_native_start_menu_raw(live_fg)
    {
        live_fg
    } else {
        st.last_external_fg.load(Ordering::Acquire)
    };
    st.clipboard_prev_fg.store(captured_prev, Ordering::Release);
    st.overlay_prev_fg.store(0, Ordering::Release);
    close_start_and_flyout_immediate(app);

    let monitors = current_monitors_for_host();
    let cursor_px = win_shell::current_cursor_pos();
    let mon = active_monitor_for_overlay(&monitors);
    let text_scale = win_shell::windows_text_scale_factor();
    let anchor_mode = {
        let cfg = lock_unpoisoned(&st.config);
        ClipboardAnchorMode::from_config_str(&cfg.clipboard.anchor_mode)
    };
    let (rect, sf) =
        coordinator::compute_clipboard_window_rect(anchor_mode, cursor_px, &mon, text_scale);
    let latest_theme = st.current_theme_snapshot();

    let open_seq = st.clipboard_open_seq.fetch_add(1, Ordering::AcqRel) + 1;
    st.clipboard_opened_at_ms
        .store(monotonic_ms(), Ordering::Release);
    windows_tracker::clear_last_desktop_foreground();
    {
        let mut coord = lock_unpoisoned(&st.coordinator);
        let _ = coord.show_shell_window("clipboard");
        st.sync_overlay_flag(&coord);
    }

    win_shell::set_window_bounds_atomic(
        hwnd,
        rect.left,
        rect.top,
        rect.width(),
        rect.height(),
        true,
    );
    sync_shell_window_backdrop(app, "clipboard", hwnd, rect, sf, false, false);
    set_webview_memory_low(&win, false);

    let mut hud_state = build_clipboard_hud_state(&st);
    hud_state.open_seq = open_seq;
    let sig = hash_clipboard_entries(&hud_state.entries);
    *lock_unpoisoned(&st.clipboard_sent_sig) = Some(sig);

    let _ = app.emit_to("clipboard", "theme-updated", &latest_theme);
    let _ = app.emit_to(
        "clipboard",
        "window-visibility",
        WindowVisibilityEvent {
            label: "clipboard".to_string(),
            visible: true,
        },
    );
    let ws = emit_shell_window_state(app, &st, "clipboard");
    let _ = app.emit_to("clipboard", "clipboard-show", &hud_state);

    win_shell::set_window_visible(hwnd, true, false);
    backdrop::set_visible("clipboard", true);
    backdrop::sync_z_order("clipboard", hwnd);
    let _ = win.set_focus();
    Ok(ws)
}

fn close_clipboard_hud_internal(app: &AppHandle, restore_focus: bool) -> Result<(), String> {
    let st = app.state::<AppState>();
    let was_visible = lock_unpoisoned(&st.coordinator).is_window_visible("clipboard");
    let prev_fg = st.clipboard_prev_fg.swap(0, Ordering::AcqRel);
    if !was_visible {
        return Ok(());
    }
    if restore_focus && prev_fg != 0 {
        let excluded = excluded_shell_overlay_hwnds(app);
        if !excluded.contains(&prev_fg) {
            // Grant foreground activation permission and hand focus back BEFORE hiding `clipboard`
            // so PrismBar still owns foreground when `AllowSetForegroundWindow` + `SetForegroundWindow` run.
            win_shell::allow_set_foreground_any();
            windows_tracker::focus_or_toggle_window(prev_fg, false);
        }
    }
    let _ = hide_shell_window_internal(app, "clipboard")?;
    Ok(())
}

fn handle_clipboard_toggle(app: &AppHandle) {
    let visible = lock_unpoisoned(&app.state::<AppState>().coordinator).is_window_visible("clipboard");
    if visible {
        let _ = close_clipboard_hud_internal(app, true);
    } else {
        let _ = open_clipboard_hud_internal(app);
    }
}

fn handle_clipboard_global_mouse_down(app: &AppHandle, x: i32, y: i32) -> bool {
    let st = app.state::<AppState>();
    let open = lock_unpoisoned(&st.coordinator).is_window_visible("clipboard");
    if !open {
        return false;
    }
    let inside = app
        .get_webview_window("clipboard")
        .and_then(|w| win_hwnd(&w))
        .and_then(win_shell::get_window_pixel_rect)
        .is_some_and(|r| r.contains(x, y));
    if inside {
        return true;
    }
    let opened_at = st.clipboard_opened_at_ms.load(Ordering::Acquire);
    if monotonic_ms().saturating_sub(opened_at) >= CLIPBOARD_DISMISS_DEBOUNCE_MS {
        let _ = hide_shell_window_internal(app, "clipboard");
    }
    false
}

fn relocate_visible_desktop_windows_on_display_change(app: &AppHandle) {
    let st = app.state::<AppState>();
    let visible_labels = lock_unpoisoned(&st.coordinator).visible_desktop_window_labels();
    if visible_labels.is_empty() {
        return;
    }
    let monitors = current_monitors_for_host();
    let text_scale = win_shell::windows_text_scale_factor();
    for label in visible_labels {
        let Some(win) = app.get_webview_window(label) else {
            continue;
        };
        let Some(hwnd) = win_hwnd(&win) else {
            continue;
        };
        let saved = lock_unpoisoned(&st.config).shell_windows.get(label).cloned();
        let saved_aot = saved.as_ref().is_some_and(|s| s.always_on_top);
        let default_size = desktop_window_default_size(label);
        let resolved = coordinator::resolve_desktop_window_bounds(
            saved.as_ref(),
            default_size,
            &monitors,
            text_scale,
        );
        if resolved.maximized || resolved.fell_back_to_primary {
            let mut unmax_saved = saved.clone();
            if let Some(ref mut sb) = unmax_saved {
                sb.maximized = false;
            }
            let safe_restore = coordinator::resolve_desktop_window_bounds(
                unmax_saved.as_ref(),
                default_size,
                &monitors,
                text_scale,
            )
            .rect_px;
            let mut coord = lock_unpoisoned(&st.coordinator);
            let _ = coord.set_shell_window_maximized(label, resolved.maximized, Some(safe_restore));
        }
        win_shell::restore_zoomed_window(hwnd);
        win_shell::set_window_bounds_atomic(
            hwnd,
            resolved.rect_px.left,
            resolved.rect_px.top,
            resolved.rect_px.width(),
            resolved.rect_px.height(),
            saved_aot,
        );
        sync_shell_window_backdrop(
            app,
            label,
            hwnd,
            resolved.rect_px,
            resolved.effective_scale,
            true,
            resolved.maximized,
        );
        backdrop::sync_z_order(label, hwnd);
        if resolved.fell_back_to_primary {
            persist_desktop_window_bounds(app, label);
        }
    }
}

#[tauri::command]
fn start_frameless_resize(
    app: AppHandle,
    state: State<AppState>,
    label: String,
    edge: ResizeEdge,
) -> Result<(), String> {
    if !coordinator::is_desktop_window_label(&label) {
        return Err(format!(
            "Frameless resize is only supported on desktop windows, got `{label}`"
        ));
    }
    let Some(win) = app.get_webview_window(&label) else {
        return Err(format!("Window `{label}` not found"));
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return Err(format!("Window `{label}` has no HWND"));
    };
    let native_zoomed = win_shell::is_window_zoomed(hwnd);
    if native_zoomed {
        win_shell::restore_zoomed_window(hwnd);
    }
    let Some(start_rect) = win_shell::get_window_pixel_rect(hwnd) else {
        return Err("Unable to read window bounds".to_string());
    };
    let Some((start_cx, start_cy)) = win_shell::current_cursor_pos() else {
        return Err("Unable to read cursor position".to_string());
    };

    let (is_aot, was_max) = {
        let mut coord = lock_unpoisoned(&state.coordinator);
        let ws = coord.shell_window_state(&label);
        let was_max = ws.as_ref().is_some_and(|s| s.maximized) || native_zoomed;
        let is_aot = ws.as_ref().is_some_and(|s| s.always_on_top);
        if was_max {
            let _ = coord.set_shell_window_maximized(&label, false, None);
        }
        (is_aot, was_max)
    };
    let monitors = current_monitors_for_host();
    let mon = win_shell::monitor_work_area_for_hwnd(hwnd)
        .unwrap_or_else(|| active_monitor_for_overlay(&monitors));
    let text_scale = win_shell::windows_text_scale_factor();
    let effective_scale = (mon.dpi.max(96) as f64 / 96.0) * text_scale.clamp(1.0, 2.25);

    if was_max {
        let (_, tokens) = state.current_backdrop_style_and_tokens();
        let radius = (tokens.radius_chassis_px as f64 * effective_scale) as f32;
        backdrop::update_surface_radius(&label, radius);
        win_shell::set_desktop_window_corner_preference(hwnd, radius >= 4.0);
        win_shell::sync_desktop_window_rounded_region(hwnd, radius);
        let _ = emit_shell_window_state(&app, &state, &label);
    }

    let my_gen = state
        .frameless_resize_gen
        .fetch_add(1, Ordering::AcqRel)
        .wrapping_add(1);
    let resize_gen = Arc::clone(&state.frameless_resize_gen);
    let h = app.clone();
    let label_owned = label.clone();

    std::thread::Builder::new()
        .name(format!("prismbar-resize-{label}"))
        .spawn(move || {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::Graphics::Dwm::DwmFlush;
            use windows::Win32::UI::WindowsAndMessaging::IsWindow;

            let mut last_rect = start_rect;
            while resize_gen.load(Ordering::Acquire) == my_gen
                && win_shell::is_primary_mouse_button_down()
            {
                let alive = unsafe { IsWindow(HWND(hwnd as *mut core::ffi::c_void)).as_bool() };
                if !alive {
                    break;
                }
                if let Some((cx, cy)) = win_shell::current_cursor_pos() {
                    let next_rect = coordinator::compute_frameless_resize_rect(
                        start_rect,
                        (start_cx, start_cy),
                        (cx, cy),
                        edge,
                        effective_scale,
                        Some(mon.work_area),
                    );
                    if next_rect != last_rect {
                        win_shell::set_window_bounds_atomic(
                            hwnd,
                            next_rect.left,
                            next_rect.top,
                            next_rect.width(),
                            next_rect.height(),
                            is_aot,
                        );
                        backdrop::sync_bounds(&label_owned, hwnd, next_rect);
                        last_rect = next_rect;
                    }
                }
                let flushed = unsafe { DwmFlush().is_ok() };
                if !flushed {
                    std::thread::sleep(std::time::Duration::from_millis(4));
                }
            }

            if last_rect != start_rect {
                let h_commit = h.clone();
                let lbl = label_owned.clone();
                let _ = h.run_on_main_thread(move || {
                    persist_desktop_window_bounds(&h_commit, &lbl);
                });
            }
        })
        .map_err(|e| format!("Failed to spawn resize thread: {e}"))?;

    Ok(())
}

#[tauri::command]
fn show_shell_window(app: AppHandle, label: String) -> Result<ShellWindowState, String> {
    show_shell_window_internal(&app, label.trim())
}

#[tauri::command]
fn hide_shell_window(app: AppHandle, label: String) -> Result<ShellWindowState, String> {
    hide_shell_window_internal(&app, label.trim())
}

#[tauri::command]
fn minimize_shell_window(app: AppHandle, label: String) -> Result<(), String> {
    let lbl = label.trim();
    if !coordinator::is_desktop_window_label(lbl) {
        return Err(format!("Cannot minimize non-desktop window `{lbl}`"));
    }
    let Some(win) = app.get_webview_window(lbl) else {
        return Err(format!("Window `{lbl}` not found"));
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return Err(format!("Window `{lbl}` has no HWND"));
    };
    backdrop::set_visible(lbl, false);
    win_shell::minimize_window(hwnd);
    Ok(())
}

fn apply_desktop_maximize_state(
    app: &AppHandle,
    lbl: &str,
    want_maximized: bool,
) -> Result<ShellWindowState, String> {
    if !coordinator::is_desktop_window_label(lbl) {
        return Err(format!("Cannot maximize non-desktop window `{lbl}`"));
    }
    let Some(win) = app.get_webview_window(lbl) else {
        return Err(format!("Window `{lbl}` not found"));
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return Err(format!("Window `{lbl}` has no HWND"));
    };

    let state = app.state::<AppState>();
    state.frameless_resize_gen.fetch_add(1, Ordering::AcqRel);
    let monitors = current_monitors_for_host();
    let mon = win_shell::monitor_work_area_for_hwnd(hwnd)
        .unwrap_or_else(|| active_monitor_for_overlay(&monitors));
    let text_scale = win_shell::windows_text_scale_factor();
    let sf = (mon.dpi.max(96) as f64 / 96.0) * text_scale.clamp(1.0, 2.25);

    let native_zoomed = win_shell::is_window_zoomed(hwnd);
    let (was_max, is_aot, saved_restore) = {
        let coord = lock_unpoisoned(&state.coordinator);
        let ws = coord.shell_window_state(lbl);
        (
            ws.as_ref().is_some_and(|s| s.maximized) || native_zoomed,
            ws.as_ref().is_some_and(|s| s.always_on_top),
            coord.shell_window_restore_rect(lbl),
        )
    };

    if want_maximized && !was_max {
        let current_rect = win_shell::get_window_pixel_rect(hwnd);
        {
            let mut coord = lock_unpoisoned(&state.coordinator);
            let _ = coord.set_shell_window_maximized(lbl, true, current_rect);
        }
        let target = mon.work_area;
        win_shell::set_window_bounds_atomic(
            hwnd,
            target.left,
            target.top,
            target.width(),
            target.height(),
            is_aot,
        );
        sync_shell_window_backdrop(app, lbl, hwnd, target, sf, true, true);
        backdrop::sync_z_order(lbl, hwnd);
    } else if !want_maximized && was_max {
        if native_zoomed {
            win_shell::restore_zoomed_window(hwnd);
        }
        let mut fallback_saved = lock_unpoisoned(&state.config).shell_windows.get(lbl).cloned();
        if let Some(ref mut sb) = fallback_saved {
            sb.maximized = false;
        }
        let target = saved_restore
            .filter(|r| rect_intersects_any_monitor(*r, &monitors))
            .unwrap_or_else(|| {
                coordinator::resolve_desktop_window_bounds(
                    fallback_saved.as_ref(),
                    desktop_window_default_size(lbl),
                    &monitors,
                    text_scale,
                )
                .rect_px
            });
        {
            let mut coord = lock_unpoisoned(&state.coordinator);
            let _ = coord.set_shell_window_maximized(lbl, false, Some(target));
        }
        win_shell::set_window_bounds_atomic(
            hwnd,
            target.left,
            target.top,
            target.width(),
            target.height(),
            is_aot,
        );
        sync_shell_window_backdrop(app, lbl, hwnd, target, sf, true, false);
        backdrop::sync_z_order(lbl, hwnd);
    }

    persist_desktop_window_bounds(app, lbl);
    Ok(emit_shell_window_state(app, &state, lbl))
}

#[tauri::command]
fn toggle_maximize_shell_window(
    app: AppHandle,
    state: State<AppState>,
    label: String,
) -> Result<ShellWindowState, String> {
    let lbl = label.trim();
    let native_zoomed = app
        .get_webview_window(lbl)
        .and_then(|w| win_hwnd(&w))
        .is_some_and(win_shell::is_window_zoomed);
    let was_max = native_zoomed
        || lock_unpoisoned(&state.coordinator)
            .shell_window_state(lbl)
            .is_some_and(|s| s.maximized);
    apply_desktop_maximize_state(&app, lbl, !was_max)
}

fn apply_desktop_always_on_top(
    app: &AppHandle,
    lbl: &str,
    enabled: bool,
) -> Result<ShellWindowState, String> {
    if !coordinator::is_desktop_window_label(lbl) {
        return Err(format!(
            "Always-on-top toggle is only supported on desktop windows, got `{lbl}`"
        ));
    }
    let Some(win) = app.get_webview_window(lbl) else {
        return Err(format!("Window `{lbl}` not found"));
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return Err(format!("Window `{lbl}` has no HWND"));
    };

    let state = app.state::<AppState>();
    {
        let mut coord = lock_unpoisoned(&state.coordinator);
        let _ = coord.set_shell_window_always_on_top(lbl, enabled);
    }
    win_shell::set_desktop_window_topmost(hwnd, enabled);
    backdrop::set_topmost(lbl, hwnd, enabled);
    persist_desktop_window_bounds(app, lbl);
    Ok(emit_shell_window_state(app, &state, lbl))
}

#[tauri::command]
fn set_shell_window_always_on_top(
    app: AppHandle,
    _state: State<AppState>,
    label: String,
    enabled: bool,
) -> Result<ShellWindowState, String> {
    apply_desktop_always_on_top(&app, label.trim(), enabled)
}

#[tauri::command]
fn get_shell_window_state(
    state: State<AppState>,
    label: String,
) -> Result<ShellWindowState, String> {
    let lbl = label.trim();
    if !coordinator::SHELL_WINDOW_LABELS.contains(&lbl)
        && !coordinator::is_managed_shell_window_label(lbl)
    {
        return Err(format!("Unknown shell window label: `{lbl}`"));
    }
    let coord = lock_unpoisoned(&state.coordinator);
    Ok(coord
        .shell_window_state(lbl)
        .unwrap_or_else(|| ShellWindowState {
            label: lbl.to_string(),
            visible: lbl == "taskbar",
            maximized: false,
            always_on_top: !coordinator::is_desktop_window_label(lbl),
            idle_suspended: lbl != "taskbar",
        }))
}

#[tauri::command]
fn set_hotkey_settings(
    app: AppHandle,
    state: State<AppState>,
    patch: HotkeySettingsPatch,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, move |cfg| {
        config::set_hotkey_settings(cfg, patch.clone())
    })?;
    let mask = win_shell::hotkey_mask_from_settings(&updated.hotkeys);
    win_shell::set_hotkey_router_mask(mask);
    let relay_mask = current_hotkey_and_osd_relay_mask();
    let helper_clone = Arc::clone(&state.helper);
    let alttab_active = win_shell::is_alttab_helper_owns_session();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        helper_clone.sync_hotkey_relay(relay_mask, alttab_active);
    });
    Ok(updated)
}

#[tauri::command]
fn set_alttab_settings(
    app: AppHandle,
    state: State<AppState>,
    patch: AltTabSettingsPatch,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, move |cfg| {
        config::set_alttab_settings(cfg, patch.clone())
    })?;
    if updated.alttab.compact_mode {
        dwm_thumbs::hide_and_clear();
    }
    Ok(updated)
}

fn format_alttab_helper_error(err: HelperError) -> String {
    match err {
        HelperError::AccessDenied(_) | HelperError::PplProtected(_) => {
            "Окно защищено системой — закрытие недоступно".to_string()
        }
        HelperError::SelfProtected(_) => {
            "Системное окно PrismBar нельзя закрыть из переключателя".to_string()
        }
        HelperError::VersionMismatch { .. } => {
            "Требуется обновить Привилегированный помощник".to_string()
        }
        HelperError::HelperUnavailable(_) => {
            "Окно запущено от имени администратора — включите Привилегированный помощник"
                .to_string()
        }
        other => other.to_russian_message(),
    }
}

fn reveal_alttab_overlay_if_pending(app: &AppHandle, session_id: u64) {
    let st = app.state::<AppState>();
    let (revealed_now, rect_opt, compact_mode, has_live_window) = {
        let mut sess = lock_unpoisoned(&st.alttab_session);
        let ok = sess.mark_revealed(session_id, monotonic_ms());
        let rect = sess.overlay_rect_px();
        let compact = sess.compact_mode();
        let has_live = sess.items().iter().any(|w| !w.is_minimized);
        (ok, rect, compact, has_live)
    };
    if !revealed_now {
        return;
    }
    let Some(win) = app.get_webview_window("alttab") else {
        return;
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return;
    };
    {
        let mut coord = lock_unpoisoned(&st.coordinator);
        let _ = coord.show_shell_window("alttab");
        st.sync_overlay_flag(&coord);
    }
    let _ = app.emit_to(
        "alttab",
        "window-visibility",
        WindowVisibilityEvent {
            label: "alttab".to_string(),
            visible: true,
        },
    );
    let _ = emit_shell_window_state(app, &st, "alttab");
    win_shell::set_window_visible(hwnd, true, false);
    if let Some(rect) = rect_opt {
        if !compact_mode && has_live_window {
            dwm_thumbs::show_behind(hwnd, rect);
        } else {
            dwm_thumbs::hide_and_clear();
        }
    }
    let _ = win.set_focus();
}

fn handle_alttab_step(
    app: &AppHandle,
    source: HotkeyEventSource,
    reverse: bool,
    relay_event_id: Option<u64>,
) {
    let st = app.state::<AppState>();
    let accepted = lock_unpoisoned(&st.coordinator).accept_hotkey_event(
        source,
        HotkeyRelayKind::AltTabStep { reverse },
        relay_event_id,
        monotonic_ms(),
    );
    if !accepted {
        return;
    }

    let already_active = lock_unpoisoned(&st.alttab_session).is_active();

    if already_active {
        let payload = lock_unpoisoned(&st.alttab_session).step(reverse);
        // Pressing a 2nd Tab before the 110ms delay cancels quick-switch waiting and reveals immediately.
        reveal_alttab_overlay_if_pending(app, payload.session_id);
        let _ = app.emit_to("alttab", "alttab-show", &payload);
        return;
    }

    // Fresh Alt+Tab open: keep both `alttab` and `alttab-thumbs` hidden for `ALTTAB_REVEAL_DELAY_MS`
    // (110ms) while WebView renders & pre-binds live DWM thumbnails in the background (`AD-12`).
    // Quick switches committed before 110ms focus MRU#2 with zero visual flash!
    if source == HotkeyEventSource::ElevatedHelperRelay {
        win_shell::set_alttab_helper_owns_session(true);
        let _ = st.helper.mark_alttab_relay_active(true);
    }
    let captured_prev = capture_previous_desktop_foreground_hwnd(app, &st);
    st.alttab_prev_fg.store(captured_prev, Ordering::Release);
    st.overlay_prev_fg.store(0, Ordering::Release);
    close_start_and_flyout_immediate(app);

    let settings = lock_unpoisoned(&st.config).alttab.clone();
    let monitors = current_monitors_for_host();
    let active_mon = active_monitor_for_overlay(&monitors);
    let mon_filter = settings
        .current_monitor_only
        .then_some(active_mon.id.as_str());
    let (items, icon_sources) =
        windows_tracker::list_alttab_windows_mru_with_sources(&st.icon_cache, mon_filter);
    if !settings.current_monitor_only {
        let live_hwnds: std::collections::HashSet<isize> =
            items.iter().map(|w| w.hwnd).collect();
        dwm_thumbs::prune_fallback_thumbnails(&live_hwnds);
    }
    st.register_icon_sources(icon_sources);
    let text_scale = win_shell::windows_text_scale_factor();
    let (rect, sf, columns) = coordinator::compute_alttab_overlay_rect(
        items.len(),
        settings.compact_mode,
        &active_mon,
        text_scale,
    );

    let opened_at_ms = monotonic_ms();
    let payload = lock_unpoisoned(&st.alttab_session).open(
        items,
        reverse,
        columns,
        settings.compact_mode,
        settings.current_monitor_only,
        active_mon.id.clone(),
        rect,
        sf,
        opened_at_ms,
    );

    let Some(win) = app.get_webview_window("alttab") else {
        return;
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return;
    };

    let latest_theme = st.current_theme_snapshot();
    win_shell::set_window_bounds_atomic(
        hwnd,
        rect.left,
        rect.top,
        rect.width(),
        rect.height(),
        true,
    );
    set_webview_memory_low(&win, false);
    let has_live_window = payload.items.iter().any(|w| !w.is_minimized);
    if settings.compact_mode || !has_live_window {
        dwm_thumbs::hide_and_clear();
    }
    let _ = app.emit_to("alttab", "theme-updated", &latest_theme);
    let _ = app.emit_to("alttab", "alttab-show", &payload);

    let target_session_id = payload.session_id;
    let h_reveal = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(
            coordinator::ALTTAB_REVEAL_DELAY_MS,
        ))
        .await;
        let h_main = h_reveal.clone();
        let _ = h_reveal.run_on_main_thread(move || {
            reveal_alttab_overlay_if_pending(&h_main, target_session_id);
        });
    });
}

fn handle_alttab_navigate(
    app: &AppHandle,
    source: HotkeyEventSource,
    direction: AltTabDirection,
    relay_event_id: Option<u64>,
) {
    let st = app.state::<AppState>();
    let accepted = lock_unpoisoned(&st.coordinator).accept_hotkey_event(
        source,
        HotkeyRelayKind::AltTabNavigate,
        relay_event_id,
        monotonic_ms(),
    );
    if !accepted {
        return;
    }
    let payload = lock_unpoisoned(&st.alttab_session).navigate(direction);
    if let Some(payload) = payload {
        reveal_alttab_overlay_if_pending(app, payload.session_id);
        let _ = app.emit_to("alttab", "alttab-show", &payload);
    }
}

fn handle_alttab_commit(
    app: &AppHandle,
    source: Option<HotkeyEventSource>,
    relay_event_id: Option<u64>,
    explicit_hwnd: Option<isize>,
) {
    let st = app.state::<AppState>();
    if let Some(src) = source {
        let accepted = lock_unpoisoned(&st.coordinator).accept_hotkey_event(
            src,
            HotkeyRelayKind::AltTabCommit,
            relay_event_id,
            monotonic_ms(),
        );
        if !accepted {
            return;
        }
    }

    let (was_active, selected_hwnd) = {
        let sess = lock_unpoisoned(&st.alttab_session);
        (sess.is_active(), sess.selected_hwnd())
    };
    let target_hwnd = explicit_hwnd.filter(|&h| h != 0).or(selected_hwnd);

    if !was_active && !lock_unpoisoned(&st.coordinator).is_window_visible("alttab") {
        return;
    }

    // Tear down DWM thumbnails, authoritative session, and cross-source step dedup FIRST so any
    // focus-loss event triggered by handing foreground to `target_hwnd` is ignored cleanly,
    // while `alttab` still holds foreground to grant `SetForegroundWindow` permission reliably.
    // When Helper itself originated this commit, Helper's hook thread already cleared
    // `HELPER_RELAY_ALTTAB_ACTIVE = false` synchronously — consume helper ownership here so
    // `hide_shell_window_internal("alttab")` does not spawn a redundant `SetElevatedHookRelay(false)` RPC.
    st.alttab_prev_fg.store(0, Ordering::Release);
    lock_unpoisoned(&st.coordinator).clear_alttab_step_dedup();
    teardown_alttab_helper_and_thumbs(
        &st,
        source != Some(HotkeyEventSource::ElevatedHelperRelay),
    );

    if let Some(hwnd) = target_hwnd {
        let own_desktop = windows_tracker::lookup_own_desktop_window(hwnd);
        win_shell::allow_set_foreground_any();
        if let Some(own) = own_desktop {
            let always_on_top = lock_unpoisoned(&st.coordinator)
                .shell_window_state(&own.label)
                .is_some_and(|s| s.always_on_top);
            // Synchronous restore + fullscreen-safe surfacing ensures own desktop windows
            // (`explorer`, `task_manager`, `settings`) reliably gain foreground focus.
            win_shell::bring_desktop_window_over_fullscreen(hwnd, always_on_top);
            windows_tracker::record_window_mru(hwnd);
            if let Some(rect) = win_shell::get_desktop_visible_pixel_rect(hwnd) {
                backdrop::sync_bounds(&own.label, hwnd, rect);
            }
            backdrop::set_visible(&own.label, true);
            backdrop::sync_z_order(&own.label, hwnd);
        } else {
            let helper_for_focus = Arc::clone(&st.helper);
            let helper_ok = helper_ready_for_rpc(&st);
            let outcome = if helper_ok {
                windows_tracker::focus_or_toggle_window_ex(
                    hwnd,
                    false,
                    Some(&|target_hwnd| helper_for_focus.focus_window(target_hwnd).is_ok()),
                )
            } else {
                windows_tracker::focus_or_toggle_window_ex(hwnd, false, None)
            };
            if outcome == windows_tracker::FocusWindowOutcome::Activated {
                windows_tracker::record_window_mru(hwnd);
            }
        }
    }

    let _ = hide_shell_window_internal(app, "alttab");
    let _ = reevaluate_fullscreen(app, None);
}

fn handle_alttab_cancel(
    app: &AppHandle,
    source: Option<HotkeyEventSource>,
    relay_event_id: Option<u64>,
) {
    let st = app.state::<AppState>();
    if let Some(src) = source {
        let accepted = lock_unpoisoned(&st.coordinator).accept_hotkey_event(
            src,
            HotkeyRelayKind::AltTabCancel,
            relay_event_id,
            monotonic_ms(),
        );
        if !accepted {
            return;
        }
    }
    lock_unpoisoned(&st.coordinator).clear_alttab_step_dedup();
    // Helper-originated cancel already cleared `HELPER_RELAY_ALTTAB_ACTIVE = false` synchronously
    // on Helper's hook thread — consume helper ownership here to avoid a redundant teardown RPC.
    let from_helper = source == Some(HotkeyEventSource::ElevatedHelperRelay);
    if from_helper {
        let _ = win_shell::take_alttab_helper_owns_session();
        let _ = st.helper.mark_alttab_relay_active(false);
    }
    let active = lock_unpoisoned(&st.alttab_session).is_active()
        || lock_unpoisoned(&st.coordinator).is_window_visible("alttab");
    if active {
        restore_focus_if_overlay_foreground(app, "alttab", &st.alttab_prev_fg);
        let _ = hide_shell_window_internal(app, "alttab");
    } else {
        st.alttab_prev_fg.store(0, Ordering::Release);
        teardown_alttab_helper_and_thumbs(&st, !from_helper);
    }
}

fn handle_alttab_global_mouse_down(app: &AppHandle, x: i32, y: i32) -> bool {
    let st = app.state::<AppState>();
    let alttab_open = lock_unpoisoned(&st.coordinator).is_window_visible("alttab")
        || lock_unpoisoned(&st.alttab_session).is_active();
    if !alttab_open {
        return false;
    }
    let inside_alttab = app
        .get_webview_window("alttab")
        .and_then(|w| win_hwnd(&w))
        .and_then(win_shell::get_window_pixel_rect)
        .is_some_and(|r| r.contains(x, y));
    if !inside_alttab {
        handle_alttab_cancel(app, None, None);
    }
    true
}

#[tauri::command]
fn get_alttab_state(state: State<AppState>) -> AltTabSessionPayload {
    lock_unpoisoned(&state.alttab_session).snapshot()
}

#[tauri::command]
async fn sync_alttab_thumbnails(
    app: AppHandle,
    session_id: u64,
    viewport_width: f64,
    viewport_height: f64,
    slots: Vec<dwm_thumbs::AltTabThumbSlot>,
) -> Result<Vec<dwm_thumbs::AltTabThumbSyncResult>, String> {
    let (expected_epoch, should_hide_inactive) = {
        let state = app.state::<AppState>();
        let sess = lock_unpoisoned(&state.alttab_session);
        if !sess.is_active() || sess.compact_mode() {
            (None, true)
        } else if sess.session_id() != session_id {
            // Stale call from an earlier session: do NOT hide the newer active session's thumbs.
            (None, false)
        } else {
            (Some(dwm_thumbs::current_epoch()), false)
        }
    };
    let Some(expected_epoch) = expected_epoch else {
        if should_hide_inactive {
            dwm_thumbs::hide_and_clear();
        }
        return Ok(Vec::new());
    };
    let Some(alttab_hwnd) = app.get_webview_window("alttab").and_then(|w| win_hwnd(&w)) else {
        return Ok(Vec::new());
    };
    tauri::async_runtime::spawn_blocking(move || {
        dwm_thumbs::sync_slots_allow_hidden(
            alttab_hwnd,
            expected_epoch,
            viewport_width,
            viewport_height,
            slots,
        )
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
fn alttab_select(state: State<AppState>, hwnd: isize) -> AltTabSessionPayload {
    let mut sess = lock_unpoisoned(&state.alttab_session);
    let _ = sess.select_hwnd(hwnd);
    sess.snapshot()
}

#[tauri::command]
fn alttab_commit(app: AppHandle, hwnd: Option<isize>) -> Result<(), String> {
    let h = app.clone();
    app.run_on_main_thread(move || {
        handle_alttab_commit(&h, None, None, hwnd);
    })
    .map_err(|e| format!("failed to commit alttab on main thread: {e}"))
}

#[tauri::command]
fn alttab_cancel(app: AppHandle) -> Result<(), String> {
    let h = app.clone();
    app.run_on_main_thread(move || {
        handle_alttab_cancel(&h, None, None);
    })
    .map_err(|e| format!("failed to cancel alttab on main thread: {e}"))
}

fn helper_soft_close_window(st: &AppState, hwnd: isize) -> Option<Result<(), HelperError>> {
    if !helper_ready_for_rpc(st) {
        return None;
    }
    Some(
        st.helper
            .call(HelperRpcRequest::SoftCloseWindow { hwnd })
            .map(|_| ()),
    )
}

fn close_target_hwnd_with_helper_fallback(app: &AppHandle, hwnd: isize) -> Result<(), String> {
    match windows_tracker::try_close_window(hwnd) {
        Ok(()) => Ok(()),
        Err(code) if code == windows::Win32::Foundation::ERROR_ACCESS_DENIED.0 => {
            let st = app.state::<AppState>();
            match helper_soft_close_window(&st, hwnd) {
                Some(Ok(())) => Ok(()),
                Some(Err(err)) => Err(format_alttab_helper_error(err)),
                None => Err(
                    "Окно запущено от имени администратора — включите Привилегированный помощник"
                        .to_string(),
                ),
            }
        }
        Err(_) => Err("Не удалось отправить запрос на закрытие окна".to_string()),
    }
}

#[tauri::command]
async fn alttab_close_window(app: AppHandle, hwnd: isize) -> Result<AltTabCloseResult, String> {
    if hwnd == 0 {
        let snap = lock_unpoisoned(&app.state::<AppState>().alttab_session).snapshot();
        return Ok(AltTabCloseResult {
            closed: false,
            error: Some("Окно не найдено".to_string()),
            session: snap,
        });
    }

    let expected_session_id = {
        let state = app.state::<AppState>();
        let sess = lock_unpoisoned(&state.alttab_session);
        if !sess.is_active() {
            return Ok(AltTabCloseResult {
                closed: false,
                error: None,
                session: sess.snapshot(),
            });
        }
        sess.session_id()
    };

    // 1. Own-process desktop window (`explorer`, `task_manager`): hide via WindowCoordinator (AD-9 §2)
    if let Some(own) = windows_tracker::lookup_own_desktop_window(hwnd) {
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let h = app.clone();
        let own_label = own.label.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = hide_shell_window_internal(&h, &own_label);
            let _ = tx.send(());
        });
        let _ = rx.await;
    } else if windows_tracker::is_own_process_hwnd(hwnd) {
        let snap = lock_unpoisoned(&app.state::<AppState>().alttab_session).snapshot();
        return Ok(AltTabCloseResult {
            closed: false,
            error: Some("Системное окно PrismBar нельзя закрыть из переключателя".to_string()),
            session: snap,
        });
    } else {
        // 2. Normal external window -> try `WM_CLOSE`; on UIPI `ERROR_ACCESS_DENIED` fall back to Helper
        let app_bg = app.clone();
        let close_outcome: Result<(), String> =
            tauri::async_runtime::spawn_blocking(move || {
                close_target_hwnd_with_helper_fallback(&app_bg, hwnd)
            })
            .await
            .map_err(|e| format!("task join error: {e}"))?;

        if let Err(err_msg) = close_outcome {
            let snap = lock_unpoisoned(&app.state::<AppState>().alttab_session).snapshot();
            return Ok(AltTabCloseResult {
                closed: false,
                error: Some(err_msg),
                session: snap,
            });
        }
    }

    // 3. Window closed/hidden cleanly: unregister its thumbnail, prune MRU, update session & layout
    dwm_thumbs::unregister_target(hwnd);
    dwm_thumbs::remove_fallback_thumbnail(hwnd);
    windows_tracker::remove_window_mru(hwnd);

    let (tx, rx) = tokio::sync::oneshot::channel::<AltTabSessionPayload>();
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let st = h.state::<AppState>();
        let (matched, is_empty, compact, mon_id, item_count, stale_snap) = {
            let mut sess = lock_unpoisoned(&st.alttab_session);
            if !sess.is_active() || sess.session_id() != expected_session_id {
                (false, false, false, String::new(), 0, Some(sess.snapshot()))
            } else if !sess.remove_hwnd(hwnd) {
                (false, false, false, String::new(), 0, Some(sess.snapshot()))
            } else {
                (
                    true,
                    sess.items().is_empty(),
                    sess.compact_mode(),
                    sess.active_monitor_id().to_string(),
                    sess.items().len(),
                    None,
                )
            }
        };

        if !matched {
            if let Some(snap) = stale_snap {
                let _ = tx.send(snap);
            }
            return;
        }

        if is_empty {
            let _ = hide_shell_window_internal(&h, "alttab");
            let snap = lock_unpoisoned(&st.alttab_session).snapshot();
            let _ = tx.send(snap);
            return;
        }

        let monitors = current_monitors_for_host();
        let target_mon = monitors
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(&mon_id))
            .cloned()
            .unwrap_or_else(|| active_monitor_for_overlay(&monitors));
        let text_scale = win_shell::windows_text_scale_factor();
        let (rect, sf, cols) =
            coordinator::compute_alttab_overlay_rect(item_count, compact, &target_mon, text_scale);

        let snap = {
            let mut sess = lock_unpoisoned(&st.alttab_session);
            sess.update_layout(cols, rect, sf);
            sess.snapshot()
        };

        if let Some(alttab_hwnd) = h.get_webview_window("alttab").and_then(|w| win_hwnd(&w)) {
            win_shell::set_window_bounds_atomic(
                alttab_hwnd,
                rect.left,
                rect.top,
                rect.width(),
                rect.height(),
                true,
            );
            let has_live_window = snap.items.iter().any(|w| !w.is_minimized);
            if !compact && has_live_window {
                dwm_thumbs::show_behind(alttab_hwnd, rect);
            } else {
                dwm_thumbs::hide_and_clear();
            }
        }
        let _ = h.emit_to("alttab", "alttab-show", &snap);
        let _ = tx.send(snap);
    });

    let session = rx
        .await
        .unwrap_or_else(|_| lock_unpoisoned(&app.state::<AppState>().alttab_session).snapshot());
    Ok(AltTabCloseResult {
        closed: true,
        error: None,
        session,
    })
}

const TIMESTAMP_NONE: u64 = u64::MAX;

/// Pure recency check guarded by `TIMESTAMP_NONE` (`u64::MAX`) so startup timestamps (`monotonic_ms() == 0`)
/// never collide with uninitialized atomic slots.
fn is_recent_timestamp_ms(last_ms: u64, now_ms: u64, window_ms: u64) -> bool {
    last_ms != TIMESTAMP_NONE && now_ms >= last_ms && now_ms - last_ms <= window_ms
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct OsdGenEvent {
    gen: u64,
}

/// Pure OSD entrance motion calculation (`(enter_ms, backdrop_offset_y_px, backdrop_from_scale)`):
/// - `motion.preset == "none"` -> `(0, 0.0, 1.0)` (instant snap)
/// - `reduced_motion == true` -> `(80, 0.0, 1.0)` (opacity-only fade matching `osdReducedFadeIn`)
/// - Normal motion -> `(scaled_180_ms, ±8.0 * sf, 0.97)` matching `osdEnterBottom` / `osdEnterTop`
fn compute_osd_enter_motion(
    profile: &ThemeProfile,
    reduced_motion: bool,
    is_top: bool,
    sf: f64,
) -> (u32, f32, f32) {
    if profile.motion.preset.eq_ignore_ascii_case("none") {
        return (0, 0.0, 1.0);
    }
    if reduced_motion {
        return (80, 0.0, 1.0);
    }
    let scale = if profile.resolved_tokens.motion_duration_scale.is_finite() {
        profile.resolved_tokens.motion_duration_scale.clamp(0.25, 4.0)
    } else {
        1.0
    };
    let enter_ms = (180.0 * scale).round().clamp(60.0, 360.0) as u32;
    let offset_y = (if is_top { -8.0 } else { 8.0 }) * sf as f32;
    (enter_ms, offset_y, 0.97)
}

/// Pure OSD exit motion calculation (`(exit_ms, backdrop_offset_y_px, backdrop_to_scale)`):
/// - `motion.preset == "none"` -> `(0, 0.0, 1.0)` (instant hide, zero travel/scale)
/// - `reduced_motion == true` -> `(80, 0.0, 1.0)` (opacity-only fade matching CSS reduced-motion)
/// - Normal motion -> `(scaled_140_ms, ±5.0 * sf, 0.98)` matching `.osd-capsule[data-phase="exiting"]`
fn compute_osd_exit_motion(
    profile: &ThemeProfile,
    reduced_motion: bool,
    is_top: bool,
    sf: f64,
) -> (u64, f32, f32) {
    if profile.motion.preset.eq_ignore_ascii_case("none") {
        return (0, 0.0, 1.0);
    }
    if reduced_motion {
        return (80, 0.0, 1.0);
    }
    let scale = if profile.resolved_tokens.motion_duration_scale.is_finite() {
        profile.resolved_tokens.motion_duration_scale.clamp(0.25, 4.0)
    } else {
        1.0
    };
    let exit_ms = (140.0 * scale).round().clamp(40.0, 280.0) as u64;
    let offset_y = (if is_top { -5.0 } else { 5.0 }) * sf as f32;
    (exit_ms, offset_y, 0.98)
}

fn osd_category_allowed(settings: &config::OsdSettings, category: OsdCategory) -> bool {
    if !settings.enabled {
        return false;
    }
    match category {
        OsdCategory::Volume => settings.volume,
        OsdCategory::Brightness => settings.brightness,
        OsdCategory::Layout => settings.layout,
        OsdCategory::LockKeys => settings.lock_keys,
        OsdCategory::Media => settings.media,
    }
}

fn build_volume_osd_payload(level: u32, muted: bool) -> OsdPayload {
    OsdPayload {
        gen: 0,
        category: OsdCategory::Volume,
        level: Some(level.min(100)),
        muted,
        label: "Громкость".to_string(),
        value: None,
        active: None,
        lock_key: None,
        thumbnail: None,
        source: None,
        position: OsdPosition::BottomCenter,
    }
}

fn build_brightness_osd_payload(level: u32) -> OsdPayload {
    OsdPayload {
        gen: 0,
        category: OsdCategory::Brightness,
        level: Some(level.min(100)),
        muted: false,
        label: "Яркость".to_string(),
        value: None,
        active: None,
        lock_key: None,
        thumbnail: None,
        source: None,
        position: OsdPosition::BottomCenter,
    }
}

fn build_layout_osd_payload(code: &str) -> OsdPayload {
    let trimmed = code.trim();
    let display = if trimmed.is_empty() {
        "EN".to_string()
    } else {
        trimmed.to_ascii_uppercase()
    };
    OsdPayload {
        gen: 0,
        category: OsdCategory::Layout,
        level: None,
        muted: false,
        label: "Раскладка".to_string(),
        value: Some(display),
        active: None,
        lock_key: None,
        thumbnail: None,
        source: None,
        position: OsdPosition::BottomCenter,
    }
}

fn build_lock_key_osd_payload(kind: OsdLockKeyKind, active: bool) -> OsdPayload {
    let (label, key_id) = match kind {
        OsdLockKeyKind::CapsLock => ("Caps Lock", "caps"),
        OsdLockKeyKind::NumLock => ("Num Lock", "num"),
    };
    OsdPayload {
        gen: 0,
        category: OsdCategory::LockKeys,
        level: None,
        muted: false,
        label: label.to_string(),
        value: Some(if active { "Вкл" } else { "Выкл" }.to_string()),
        active: Some(active),
        lock_key: Some(key_id.to_string()),
        thumbnail: None,
        source: None,
        position: OsdPosition::BottomCenter,
    }
}

fn build_media_osd_payload(media_st: &MediaState) -> OsdPayload {
    let title = coordinator::normalize_media_osd_title(&media_st.title);
    let artist = (!media_st.artist.trim().is_empty()).then(|| media_st.artist.trim().to_string());
    let source = (!media_st.source.trim().is_empty()).then(|| media_st.source.trim().to_string());
    OsdPayload {
        gen: 0,
        category: OsdCategory::Media,
        level: None,
        muted: false,
        label: title,
        value: artist,
        active: Some(media_st.is_playing),
        lock_key: None,
        thumbnail: media_st.thumbnail.clone(),
        source,
        position: OsdPosition::BottomCenter,
    }
}

/// Shows or updates the dedicated non-activating click-through `osd` overlay (`AD-13`).
/// MUST be invoked on the main GUI thread; strictly uses `SW_SHOWNOACTIVATE` (never `set_focus`)
/// and never reveals any `WS_EX_TOPMOST` OSD/backdrop surface on a fullscreen-suppressed monitor.
fn trigger_osd_internal(app: &AppHandle, mut payload: OsdPayload, respect_config: bool) {
    let st = app.state::<AppState>();
    let osd_cfg = lock_unpoisoned(&st.config).osd.clone();
    if respect_config && !osd_category_allowed(&osd_cfg, payload.category) {
        return;
    }
    payload.position = OsdPosition::from_config_str(&osd_cfg.position);

    let monitors = current_monitors_for_host();
    // Target the monitor hosting the active foreground app (not blindly the cursor monitor, which
    // may drift to another display while playing a game) and check BOTH cached coordinator state
    // AND a live fullscreen snapshot so OSD never pops over fullscreen or borderless games.
    let mon = win_shell::monitor_work_area_for_foreground_external()
        .unwrap_or_else(|| active_monitor_for_overlay(&monitors));

    let cached_suppressed = lock_unpoisoned(&st.coordinator)
        .is_monitor_fullscreen_suppressed(mon.is_primary);
    let (live_fs, fg_is_own) = win_shell::detect_fullscreen_per_monitor_with_fg();
    let live_suppressed = !fg_is_own
        && if mon.is_primary {
            live_fs.primary
        } else {
            live_fs.secondary
        };
    let suppressed_on_mon = cached_suppressed || live_suppressed;
    if suppressed_on_mon {
        // Never show OSD over a fullscreen / borderless-fullscreen game (breaks DirectFlip / MPO).
        let osd_currently_visible = lock_unpoisoned(&st.osd_session).is_visible()
            || app
                .get_webview_window("osd")
                .and_then(|w| win_hwnd(&w))
                .is_some_and(win_shell::is_window_visible);
        if osd_currently_visible {
            force_hide_osd(app);
        }
        return;
    }

    let Some(win) = app.get_webview_window("osd") else {
        return;
    };
    let Some(hwnd) = win_hwnd(&win) else {
        return;
    };
    win_shell::ensure_osd_non_activating_click_through(hwnd);

    let is_media = payload.category == OsdCategory::Media;
    let is_top = matches!(
        payload.position,
        OsdPosition::TopCenter | OsdPosition::TopRight
    );
    let text_scale = win_shell::windows_text_scale_factor();
    let (rect, sf) = coordinator::compute_osd_window_rect(payload.position, is_media, &mon, text_scale);
    let latest_theme = st.current_theme_snapshot();
    let reduced = !win_shell::client_area_animations_enabled();
    let (est_exit_ms, _, _) = compute_osd_exit_motion(&latest_theme, reduced, is_top, sf);

    let (was_visible, was_exiting, committed, duration_ms) = {
        let mut sess = lock_unpoisoned(&st.osd_session);
        let was_vis = sess.is_visible();
        let was_exit = sess.is_exiting();
        let (c, dur) = sess.show(payload);
        let deadline = monotonic_ms()
            .saturating_add(dur)
            .saturating_add(est_exit_ms)
            .saturating_add(500);
        sess.set_hide_deadline_ms(c.gen, deadline);
        (was_vis, was_exit, c, dur)
    };
    st.osd_monitor_is_primary
        .store(mon.is_primary, Ordering::Release);

    {
        let mut coord = lock_unpoisoned(&st.coordinator);
        let _ = coord.show_shell_window("osd");
    }

    let hwnd_visible_now = win_shell::is_window_visible(hwnd);
    win_shell::set_window_bounds_atomic(hwnd, rect.left, rect.top, rect.width(), rect.height(), true);
    sync_shell_window_backdrop(
        app,
        "osd",
        hwnd,
        rect,
        sf,
        was_visible && !was_exiting && hwnd_visible_now,
        false,
    );
    set_webview_memory_low(&win, false);
    set_webview_controller_visible(&win, true);

    let _ = app.emit_to("osd", "theme-updated", &latest_theme);
    let _ = app.emit_to(
        "osd",
        "window-visibility",
        WindowVisibilityEvent {
            label: "osd".to_string(),
            visible: true,
        },
    );
    let _ = app.emit_to("osd", "osd-show", &committed);

    // Strictly SW_SHOWNOACTIVATE — never call win.set_focus() or SetForegroundWindow (AD-13).
    if !was_visible || was_exiting || !hwnd_visible_now {
        win_shell::set_window_visible(hwnd, true, true);
        let (enter_ms, enter_offset_y, enter_from_scale) =
            compute_osd_enter_motion(&latest_theme, reduced, is_top, sf);
        backdrop::animate_in("osd", enter_ms, enter_offset_y, enter_from_scale);
    }
    backdrop::sync_z_order("osd", hwnd);

    let app_timer = app.clone();
    let gen = committed.gen;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(duration_ms)).await;
        // Serialize begin-hide + backdrop::animate_out on the main GUI thread so a concurrent
        // `gen + 1` show can never interleave `set_visible(true)` ahead of a stale `animate_out`.
        let h_begin = app_timer.clone();
        let _ = app_timer.run_on_main_thread(move || {
            let (should_begin, exit_ms, offset_y, to_scale) = {
                let st = h_begin.state::<AppState>();
                let begin = lock_unpoisoned(&st.osd_session).begin_hide_if_gen(gen);
                if begin {
                    let profile = st.current_theme_snapshot();
                    let reduced = !win_shell::client_area_animations_enabled();
                    let (ms, oy, sc) = compute_osd_exit_motion(&profile, reduced, is_top, sf);
                    (true, ms, oy, sc)
                } else {
                    (false, 0, 0.0, 1.0)
                }
            };
            if !should_begin {
                return;
            }
            if exit_ms == 0 {
                hide_osd_if_gen(&h_begin, gen);
                return;
            }
            backdrop::animate_out("osd", exit_ms as u32, offset_y, to_scale);
            let _ = h_begin.emit_to("osd", "osd-hide", OsdGenEvent { gen });
            let h_after = h_begin.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(exit_ms)).await;
                let h_hide = h_after.clone();
                let _ = h_after.run_on_main_thread(move || {
                    hide_osd_if_gen(&h_hide, gen);
                });
            });
        });
    });
}

fn update_media_osd_thumbnail_in_place(app: &AppHandle, title: String, thumbnail: String) {
    let st = app.state::<AppState>();
    let updated = lock_unpoisoned(&st.osd_session).update_media_thumbnail_in_place(&title, thumbnail);
    if let Some(payload) = updated {
        let _ = app.emit_to("osd", "osd-show", &payload);
    }
}

fn finish_osd_window_hide(app: &AppHandle, gen: u64) {
    let st = app.state::<AppState>();
    {
        let mut coord = lock_unpoisoned(&st.coordinator);
        let _ = coord.hide_shell_window("osd");
    }
    let _ = app.emit_to("osd", "osd-hidden", OsdGenEvent { gen });
    let _ = app.emit_to(
        "osd",
        "window-visibility",
        WindowVisibilityEvent {
            label: "osd".to_string(),
            visible: false,
        },
    );
    backdrop::set_visible("osd", false);
    if let Some(win) = app.get_webview_window("osd") {
        set_webview_controller_visible(&win, false);
        if let Some(hwnd) = win_hwnd(&win) {
            win_shell::set_window_visible(hwnd, false, true);
        }
        set_webview_memory_low(&win, true);
    }
}

fn hide_osd_if_gen(app: &AppHandle, gen: u64) {
    let st = app.state::<AppState>();
    if !lock_unpoisoned(&st.osd_session).complete_hide_if_gen(gen) {
        return;
    }
    finish_osd_window_hide(app, gen);
}

fn force_hide_osd(app: &AppHandle) {
    let st = app.state::<AppState>();
    let gen = lock_unpoisoned(&st.osd_session).force_hide();
    finish_osd_window_hide(app, gen);
}

fn osd_overlaps_suppressed_monitor(app: &AppHandle, st: &AppState) -> bool {
    let (pri_sup, sec_sup) = {
        let coord = lock_unpoisoned(&st.coordinator);
        (
            coord.is_monitor_fullscreen_suppressed(true),
            coord.is_monitor_fullscreen_suppressed(false),
        )
    };
    if !pri_sup && !sec_sup {
        return false;
    }
    if let Some(osd_rect) = app
        .get_webview_window("osd")
        .and_then(|w| win_hwnd(&w))
        .and_then(win_shell::get_window_pixel_rect)
    {
        if pri_sup && osd_rect.intersects(win_shell::primary_monitor_rect().to_pixel_rect()) {
            return true;
        }
        if sec_sup
            && win_shell::secondary_monitor_rects()
                .into_iter()
                .any(|m| osd_rect.intersects(m.to_pixel_rect()))
        {
            return true;
        }
        return false;
    }
    let on_primary = st.osd_monitor_is_primary.load(Ordering::Acquire);
    (on_primary && pri_sup) || (!on_primary && sec_sup)
}

fn hide_osd_if_on_suppressed_monitor(app: &AppHandle) {
    let st = app.state::<AppState>();
    let osd_active_or_visible = {
        let sess = lock_unpoisoned(&st.osd_session);
        sess.is_visible() || sess.is_exiting()
    } || app
        .get_webview_window("osd")
        .and_then(|w| win_hwnd(&w))
        .is_some_and(win_shell::is_window_visible);
    if osd_active_or_visible && osd_overlaps_suppressed_monitor(app, &st) {
        force_hide_osd(app);
    }
}

fn hide_clipboard_if_on_suppressed_monitor(app: &AppHandle, primary_monitor: bool) {
    let st = app.state::<AppState>();
    if !lock_unpoisoned(&st.coordinator).is_window_visible("clipboard") {
        return;
    }
    let Some(clip_rect) = app
        .get_webview_window("clipboard")
        .and_then(|w| win_hwnd(&w))
        .and_then(win_shell::get_window_pixel_rect)
    else {
        return;
    };
    let intersects = if primary_monitor {
        clip_rect.intersects(win_shell::primary_monitor_rect().to_pixel_rect())
    } else {
        win_shell::secondary_monitor_rects()
            .into_iter()
            .any(|m| clip_rect.intersects(m.to_pixel_rect()))
    };
    if intersects {
        let _ = close_clipboard_hud_internal(app, false);
    }
}

/// Fast lock-light probe run by background watchers to detect a stray idle OSD HWND or expired
/// OSD timer without unnecessary main-thread wakeups.
fn osd_needs_idle_or_fullscreen_reconcile(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    let now = monotonic_ms();
    let (sess_active, sess_stale) = {
        let sess = lock_unpoisoned(&st.osd_session);
        (sess.is_visible() || sess.is_exiting(), sess.is_stale_at(now))
    };
    if sess_stale {
        return true;
    }
    let hwnd_vis = app
        .get_webview_window("osd")
        .and_then(|w| win_hwnd(&w))
        .is_some_and(win_shell::is_window_visible);
    if !sess_active && hwnd_vis {
        return true;
    }
    (sess_active || hwnd_vis) && osd_overlaps_suppressed_monitor(app, &st)
}

/// Main-thread reconciliation guaranteeing:
/// 1. Idle `PrismBar OSD` + its `TestBarDCompBackdrop` always stay `SW_HIDE` (`IsWindowVisible == false`).
/// 2. No `WS_EX_TOPMOST` PrismBar surface (`taskbar`, `taskbar-secondary`, `osd`) remains visible
///    on a fullscreen-suppressed monitor.
fn reconcile_idle_osd_and_fullscreen_surfaces(
    app: &AppHandle,
    enforce_primary_taskbar_hidden: bool,
    enforce_secondary_taskbar_hidden: bool,
) {
    let st = app.state::<AppState>();
    let now = monotonic_ms();
    let (sess_active, sess_stale, cur_gen) = {
        let sess = lock_unpoisoned(&st.osd_session);
        (
            sess.is_visible() || sess.is_exiting(),
            sess.is_stale_at(now),
            sess.current_gen(),
        )
    };
    if sess_stale {
        force_hide_osd(app);
    } else if !sess_active {
        let hwnd_vis = app
            .get_webview_window("osd")
            .and_then(|w| win_hwnd(&w))
            .is_some_and(win_shell::is_window_visible);
        if hwnd_vis {
            finish_osd_window_hide(app, cur_gen);
        }
    } else if osd_overlaps_suppressed_monitor(app, &st) {
        force_hide_osd(app);
    }

    let (pri_sup, sec_sup) = {
        let coord = lock_unpoisoned(&st.coordinator);
        (
            coord.is_monitor_fullscreen_suppressed(true),
            coord.is_monitor_fullscreen_suppressed(false),
        )
    };
    if enforce_primary_taskbar_hidden && pri_sup {
        if let Some(tb) = app.get_webview_window("taskbar") {
            if let Some(hwnd) = win_hwnd(&tb) {
                if win_shell::is_window_visible(hwnd) {
                    backdrop::set_visible("taskbar", false);
                    set_webview_controller_visible(&tb, false);
                    win_shell::set_window_visible(hwnd, false, true);
                    win_shell::set_window_hit_transparent(hwnd, false);
                    set_webview_memory_low(&tb, true);
                }
            }
        }
    }
    if enforce_secondary_taskbar_hidden && sec_sup {
        if let Some(tb2) = app.get_webview_window("taskbar-secondary") {
            if let Some(hwnd) = win_hwnd(&tb2) {
                if win_shell::is_window_visible(hwnd) {
                    st.secondary_taskbar_visible.store(false, Ordering::Release);
                    backdrop::set_visible("taskbar-secondary", false);
                    set_webview_controller_visible(&tb2, false);
                    win_shell::set_window_visible(hwnd, false, true);
                    win_shell::set_window_hit_transparent(hwnd, false);
                    set_webview_memory_low(&tb2, true);
                }
            }
        }
    }
}

fn check_keyboard_layout_and_maybe_osd(app: &AppHandle, force_osd: bool) {
    let st = app.state::<AppState>();
    let (cur_code, layout_changed, should_osd) = {
        // Hold `osd_last_layout` across sampling so concurrent `h_fast`, `OsdLayoutHint` probes,
        // and `switch_keyboard_layout` tasks strictly serialize and never roll back stale samples.
        let mut guard = lock_unpoisoned(&st.osd_last_layout);
        let (cur_hwnd, cur_code) = system_widgets::get_keyboard_layout_with_hwnd();
        let (prev_hwnd, prev_code) = guard.clone();
        *guard = (cur_hwnd, cur_code.clone());
        let layout_changed = cur_code != prev_code;
        let hint_recent = is_recent_timestamp_ms(
            st.osd_layout_hint_ms.load(Ordering::Acquire),
            monotonic_ms(),
            450,
        );
        let should_osd = (force_osd && !cur_code.is_empty())
            || system_widgets::should_trigger_layout_osd(
                prev_hwnd,
                &prev_code,
                cur_hwnd,
                &cur_code,
                hint_recent,
            );
        if should_osd {
            // Consume the layout-hint window immediately so a subsequent cross-window focus switch
            // within 450 ms cannot inherit `hint_recent == true` and flash a spurious Layout OSD.
            st.osd_layout_hint_ms.store(TIMESTAMP_NONE, Ordering::Release);
        }
        (cur_code, layout_changed, should_osd)
    };
    if layout_changed {
        let _ = app.emit("layout-updated", &cur_code);
    }
    if should_osd {
        let h = app.clone();
        let code_owned = cur_code;
        let _ = app.run_on_main_thread(move || {
            trigger_osd_internal(&h, build_layout_osd_payload(&code_owned), true);
        });
    }
}

#[tauri::command]
fn get_osd_state(state: State<AppState>) -> Option<OsdPayload> {
    lock_unpoisoned(&state.osd_session).current_visible_payload()
}

fn handle_start_hotkey_trigger(
    app: &AppHandle,
    source: HotkeyEventSource,
    relay_event_id: Option<u64>,
) {
    let st = app.state::<AppState>();
    let accepted = lock_unpoisoned(&st.coordinator).accept_hotkey_event(
        source,
        HotkeyRelayKind::ToggleStart,
        relay_event_id,
        monotonic_ms(),
    );
    if !accepted {
        return;
    }
    dispatch_coordinator(app, None, |coord| {
        coord.request_toggle_start(None, monotonic_ms())
    });
}

fn handle_osd_volume_step(
    app: &AppHandle,
    source: HotkeyEventSource,
    delta: i32,
    relay_event_id: Option<u64>,
) {
    let st = app.state::<AppState>();
    let accepted = lock_unpoisoned(&st.coordinator).accept_hotkey_event(
        source,
        HotkeyRelayKind::OsdVolumeStep,
        relay_event_id,
        monotonic_ms(),
    );
    if !accepted {
        return;
    }
    let my_seq = st
        .osd_volume_step_seq
        .fetch_add(1, Ordering::AcqRel)
        .wrapping_add(1);
    let h = app.clone();
    tauri::async_runtime::spawn(async move {
        let res = tauri::async_runtime::spawn_blocking(move || {
            let master = if delta == 0 {
                audio::toggle_master_mute()?
            } else {
                audio::step_master_volume(delta)?
            };
            if !master.available {
                return Ok::<Option<audio::AudioMasterState>, String>(None);
            }
            let h_main = h.clone();
            let lvl = master.master_volume;
            let is_muted = master.master_muted;
            let st_ref = h.state::<AppState>();
            st_ref
                .osd_last_volume_push_ms
                .store(monotonic_ms(), Ordering::Release);
            let _ = h.run_on_main_thread(move || {
                let st_main = h_main.state::<AppState>();
                if st_main.osd_volume_step_seq.load(Ordering::Acquire) != my_seq {
                    return;
                }
                if lock_unpoisoned(&st_main.coordinator).active_flyout() != Some(FlyoutKind::Sound)
                {
                    trigger_osd_internal(&h_main, build_volume_osd_payload(lvl, is_muted), true);
                }
            });
            let needs_full_mixer = !lock_unpoisoned(&st_ref.coordinator)
                .audio_mixer_targets()
                .is_empty();
            if needs_full_mixer {
                let audio_st = sample_audio_state_with_icon_sources(&st_ref);
                emit_audio_state_targeted(&h, &audio_st);
            }
            Ok(Some(master))
        })
        .await;
        let _ = res;
    });
}

#[tauri::command]
fn set_osd_settings(
    app: AppHandle,
    state: State<AppState>,
    patch: OsdSettingsPatch,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, move |cfg| {
        config::set_osd_settings(cfg, patch.clone())
    })?;
    win_shell::set_osd_swallow_volume_keys(updated.osd.enabled && updated.osd.volume);
    let relay_mask = current_hotkey_and_osd_relay_mask();
    let helper_clone = Arc::clone(&state.helper);
    let alttab_active = win_shell::is_alttab_helper_owns_session();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        helper_clone.sync_hotkey_relay(relay_mask, alttab_active);
    });
    if !updated.osd.enabled {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            force_hide_osd(&h);
        });
    }
    Ok(updated)
}

#[tauri::command]
async fn trigger_osd_preview(app: AppHandle, category: OsdCategory) -> Result<(), String> {
    let payload = tauri::async_runtime::spawn_blocking(move || match category {
        OsdCategory::Volume => {
            let m = audio::get_audio_master_state();
            let lvl = if m.available { m.master_volume } else { 68 };
            build_volume_osd_payload(lvl, m.available && m.master_muted)
        }
        OsdCategory::Brightness => {
            let lvl = system_widgets::read_display_brightness_pct(win_shell::active_monitor_hmonitor())
                .unwrap_or(80);
            build_brightness_osd_payload(lvl)
        }
        OsdCategory::Layout => {
            let code = system_widgets::get_keyboard_layout_code();
            build_layout_osd_payload(&code)
        }
        OsdCategory::LockKeys => {
            let active = win_shell::is_lock_key_active(win_shell::VK_CAPS_LOCK_CODE);
            build_lock_key_osd_payload(OsdLockKeyKind::CapsLock, active)
        }
        OsdCategory::Media => {
            let media_st = media::get_media_state();
            if media_st.has_session {
                build_media_osd_payload(&media_st)
            } else {
                OsdPayload {
                    gen: 0,
                    category: OsdCategory::Media,
                    level: None,
                    muted: false,
                    label: "Resonance".to_string(),
                    value: Some("HOME".to_string()),
                    active: Some(true),
                    lock_key: None,
                    thumbnail: None,
                    source: Some("PrismBar".to_string()),
                    position: OsdPosition::BottomCenter,
                }
            }
        }
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?;

    let h = app.clone();
    app.run_on_main_thread(move || {
        trigger_osd_internal(&h, payload, false);
    })
    .map_err(|e| format!("failed to show osd preview on main thread: {e}"))
}

fn normalize_tm_section(raw: Option<&str>) -> String {
    match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("performance") => "performance".to_string(),
        Some("startup") => "startup".to_string(),
        Some("locks") => "locks".to_string(),
        _ => "processes".to_string(),
    }
}

fn normalize_tm_subsystem(raw: Option<&str>) -> Option<String> {
    match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("cpu") => Some("cpu".to_string()),
        Some("ram") => Some("ram".to_string()),
        Some("gpu") => Some("gpu".to_string()),
        Some("disk") => Some("disk".to_string()),
        Some("net") => Some("net".to_string()),
        _ => None,
    }
}

fn handle_task_manager_hotkey_trigger(
    app: &AppHandle,
    source: HotkeyEventSource,
    relay_event_id: Option<u64>,
) {
    let st = app.state::<AppState>();
    let repeat_hides = lock_unpoisoned(&st.config).task_manager.repeat_press_hides;
    let is_minimized = app
        .get_webview_window("task_manager")
        .and_then(|w| w.hwnd().ok())
        .map(|h| win_shell::is_window_iconic(h.0 as isize))
        .unwrap_or(false);
    let action = {
        let mut coord = lock_unpoisoned(&st.coordinator);
        if !coord.accept_hotkey_event(
            source,
            HotkeyRelayKind::ToggleTaskManager,
            relay_event_id,
            monotonic_ms(),
        ) {
            return;
        }
        if is_minimized {
            TaskManagerHotkeyAction::Show
        } else {
            coord.decide_task_manager_hotkey_action(repeat_hides)
        }
    };
    match action {
        TaskManagerHotkeyAction::Show | TaskManagerHotkeyAction::Focus => {
            close_start_and_flyout(app, true, true);
            let _ = show_shell_window_internal(app, "task_manager");
        }
        TaskManagerHotkeyAction::Hide => {
            let _ = hide_shell_window_internal(app, "task_manager");
        }
    }
}

fn open_task_manager_on_main(
    app: &AppHandle,
    section: Option<String>,
    subsystem: Option<String>,
) -> Result<(), String> {
    let norm_sec = normalize_tm_section(section.as_deref());
    let norm_sub = normalize_tm_subsystem(subsystem.as_deref());
    let handoff = PendingHandoff::OpenTaskManagerSection {
        section: norm_sec,
        subsystem: norm_sub,
    };
    {
        let st = app.state::<AppState>();
        let mut coord = lock_unpoisoned(&st.coordinator);
        coord.queue_pending_handoff("task_manager", handoff.clone());
    }
    close_start_and_flyout(app, true, true);
    show_shell_window_internal(app, "task_manager")?;
    let _ = app.emit_to("task_manager", "tm-open-section", &handoff);
    Ok(())
}

#[tauri::command]
async fn open_task_manager(
    app: AppHandle,
    section: Option<String>,
    subsystem: Option<String>,
) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    let h = app.clone();
    app.run_on_main_thread(move || {
        let res = open_task_manager_on_main(&h, section, subsystem);
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Не удалось открыть Obsidian Task Manager: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .map_err(|_| "Не удалось открыть Obsidian Task Manager".to_string())?
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn open_native_task_manager() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| system_widgets::execute_winx_action("task_manager"))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn set_task_manager_settings(
    app: AppHandle,
    state: State<AppState>,
    patch: TaskManagerSettingsPatch,
) -> Result<TestBarConfig, String> {
    let sensor_tier_changed = patch.sensor_tier.is_some();
    let (updated, _) = mutate_config_and_emit(&app, &state, move |cfg| {
        config::set_task_manager_settings(cfg, patch.clone())
    })?;
    state
        .tm_poller
        .set_poll_interval_ms(updated.task_manager.poll_interval_ms);
    if sensor_tier_changed {
        invalidate_sensor_poll_cache();
        state.tm_poller.request_immediate_tick();
    }
    sync_task_manager_etw_desired(&state);
    Ok(updated)
}

#[tauri::command]
async fn get_unified_telemetry(
    app: AppHandle,
    force_refresh: Option<bool>,
) -> Result<UnifiedTelemetrySnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let force = force_refresh.unwrap_or(false);
        let ttl = if force {
            std::time::Duration::ZERO
        } else {
            std::time::Duration::from_millis(450)
        };
        let snap = sample_unified_telemetry_with_icon_sources(&state, ttl, force);
        if lock_unpoisoned(&state.coordinator).is_window_visible("task_manager")
            && telemetry::get_performance_history_snapshot().is_empty()
        {
            telemetry::push_performance_history(snap.clone());
        }
        snap
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
fn get_performance_history() -> Vec<UnifiedTelemetrySnapshot> {
    telemetry::get_performance_history_snapshot()
}

#[tauri::command]
async fn reset_network_session(app: AppHandle) -> Result<NetworkSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let snap = network_monitor::reset_network_session();
        app.state::<AppState>().tm_poller.request_immediate_tick();
        snap
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn get_sensor_layer_status(app: AppHandle) -> Result<sensors::SensorLayerSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        sample_sensor_layer_cached(&state, true)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn install_tier3_sensor(app: AppHandle) -> Result<sensors::Tier3SensorStatusInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if !helper_ready_for_rpc(&state) {
            return Err(
                "Для установки модуля PawnIO требуется запущенный Привилегированный помощник"
                    .to_string(),
            );
        }
        // Medium-IL downloads pinned official PawnIO v2.2.0 & PawnIO.Modules v0.2.12 via HTTPS WinHTTP
        let artifacts = sensors::download_tier3_artifacts_to_temp()?;
        let paths = vec![
            artifacts.setup_path.to_string_lossy().to_string(),
            artifacts.modules_zip_path.to_string_lossy().to_string(),
        ];
        // Elevated Helper copies into admin-ACL staging, re-verifies SHA-256 + WinVerifyTrust, installs silently
        let status = state
            .helper
            .manage_tier3_sensor(elevated_helper::Tier3SensorAction::Install, paths)
            .map_err(|e| e.to_russian_message())?;
        drop(artifacts);

        if status.active || status.installed {
            let _ = mutate_config_and_emit(&app, &state, |cfg| {
                config::set_task_manager_settings(
                    cfg,
                    TaskManagerSettingsPatch {
                        sensor_tier: Some("tier3".to_string()),
                        ..Default::default()
                    },
                )
            });
        }
        invalidate_sensor_poll_cache();
        state.tm_poller.request_immediate_tick();
        Ok(status)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn uninstall_tier3_sensor(app: AppHandle) -> Result<sensors::Tier3SensorStatusInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if !helper_ready_for_rpc(&state) {
            return Err(
                "Для удаления модуля PawnIO требуется запущенный Привилегированный помощник"
                    .to_string(),
            );
        }
        let status = state
            .helper
            .manage_tier3_sensor(elevated_helper::Tier3SensorAction::Uninstall, Vec::new())
            .map_err(|e| e.to_russian_message())?;
        let _ = mutate_config_and_emit(&app, &state, |cfg| {
            config::set_task_manager_settings(
                cfg,
                TaskManagerSettingsPatch {
                    sensor_tier: Some("tier2".to_string()),
                    ..Default::default()
                },
            )
        });
        invalidate_sensor_poll_cache();
        state.tm_poller.request_immediate_tick();
        Ok(status)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

fn helper_error_to_action_result(err: HelperError) -> ProcessActionResult {
    match err {
        HelperError::PplProtected(_) => ProcessActionResult::err(
            ProcessActionErrorCode::PplProtected,
            "Защищено ядром Windows / античитом",
        ),
        HelperError::SelfProtected(msg) => {
            ProcessActionResult::err(ProcessActionErrorCode::SelfProtected, msg)
        }
        HelperError::AccessDenied(msg) => {
            ProcessActionResult::err(ProcessActionErrorCode::AccessDenied, msg)
        }
        HelperError::HelperUnavailable(msg) => {
            ProcessActionResult::err(ProcessActionErrorCode::HelperUnavailable, msg)
        }
        HelperError::InvalidRequest(msg) => {
            ProcessActionResult::err(ProcessActionErrorCode::InvalidRequest, msg)
        }
        other => ProcessActionResult::err(
            ProcessActionErrorCode::IoError,
            other.to_russian_message(),
        ),
    }
}

fn helper_ready_for_rpc(state: &AppState) -> bool {
    let st = state.helper.status();
    st.connected && !st.version_mismatch
}

fn query_process_details_combined(
    state: &AppState,
    pid: u32,
) -> Result<ProcessDetailsSnapshot, String> {
    let own_pid = telemetry::current_process_pid();
    let helper_status = state.helper.status();
    let watchdog_pid = win_shell::watchdog_pid();
    let mut details =
        telemetry::query_process_details_local(pid, own_pid, helper_status.helper_pid, watchdog_pid)?;

    if helper_status.connected && !helper_status.version_mismatch {
        if let Ok(HelperRpcResult::ProcessDetails(val)) =
            state.helper.call(HelperRpcRequest::QueryProcessDetails { pid })
        {
            if let Ok(elev) = serde_json::from_value::<HelperProcessDetailsPayload>(val) {
                if elev.exe_path.as_deref().is_some_and(|s| !s.is_empty()) {
                    details.exe_path = elev.exe_path;
                }
                if elev.command_line.as_deref().is_some_and(|s| !s.is_empty()) {
                    details.command_line = elev.command_line;
                }
                if elev.working_dir.as_deref().is_some_and(|s| !s.is_empty()) {
                    details.working_dir = elev.working_dir;
                }
                if elev.priority.is_some() {
                    details.priority = elev.priority;
                }
                if elev.parent_pid.is_some() {
                    details.parent_pid = elev.parent_pid;
                }
                if elev.threads > 0 {
                    details.threads = elev.threads;
                }
                if elev.handles > 0 {
                    details.handles = elev.handles;
                }
                if elev.uptime_secs.is_some() {
                    details.uptime_secs = elev.uptime_secs;
                }
                if elev.elevated.is_some() {
                    details.elevated = elev.elevated;
                }
                details.is_suspended = elev.suspended;
                details.is_ppl = elev.is_ppl;
            }
        }
    }
    Ok(details)
}

#[tauri::command]
async fn get_task_manager_processes(
    app: AppHandle,
    force_refresh: Option<bool>,
) -> Result<TaskManagerProcessesSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let ttl = if force_refresh.unwrap_or(false) {
            std::time::Duration::ZERO
        } else {
            std::time::Duration::from_millis(450)
        };
        sample_processes_with_icon_sources(&state, ttl)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn get_process_details(
    app: AppHandle,
    pid: u32,
) -> Result<ProcessDetailsSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        query_process_details_combined(&state, pid)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn tm_soft_close_process(
    app: AppHandle,
    pid: u32,
    hwnd: Option<isize>,
) -> Result<ProcessActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let own_pid = telemetry::current_process_pid();
        let helper_pid = state.helper.status().helper_pid.unwrap_or(0);
        let watchdog_pid = win_shell::watchdog_pid();

        let target_hwnd = hwnd.filter(|&h| h != 0).or_else(|| {
            windows_tracker::enumerate_window_process_meta()
                .get(&pid)
                .map(|m| m.hwnd)
        });
        let Some(hwnd_val) = target_hwnd else {
            return ProcessActionResult::err(
                ProcessActionErrorCode::InvalidRequest,
                "У процесса нет видимого окна",
            );
        };

        let local = telemetry::soft_close_process_window_local(
            pid,
            hwnd_val,
            own_pid,
            helper_pid,
            watchdog_pid,
        );
        if local.ok || local.error_code != Some(ProcessActionErrorCode::AccessDenied) {
            return local;
        }
        match helper_soft_close_window(&state, hwnd_val) {
            Some(Ok(())) => ProcessActionResult::success(
                format!("Запрос мягкого закрытия отправлен (PID {pid})"),
                vec![pid],
            ),
            Some(Err(err)) => helper_error_to_action_result(err),
            None => local,
        }
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn tm_kill_process(app: AppHandle, pid: u32) -> Result<ProcessActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let own_pid = telemetry::current_process_pid();
        let helper_pid = state.helper.status().helper_pid.unwrap_or(0);
        let watchdog_pid = win_shell::watchdog_pid();

        let local = telemetry::kill_process_pid_local(pid, own_pid, helper_pid, watchdog_pid);
        let result = if local.ok
            || local.error_code != Some(ProcessActionErrorCode::AccessDenied)
        {
            local
        } else if helper_ready_for_rpc(&state) {
            match state.helper.call(HelperRpcRequest::KillPid {
                pid,
                expected_create_time: 0,
            }) {
                Ok(_) => {
                    CollectorService::invalidate();
                    ProcessActionResult::success(format!("Процесс PID {pid} снят"), vec![pid])
                }
                Err(err) => helper_error_to_action_result(err),
            }
        } else {
            local
        };

        if result.ok {
            CollectorService::invalidate();
            state.tm_poller.request_immediate_tick();
        }
        result
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn tm_kill_process_tree(
    app: AppHandle,
    pid: u32,
    extra_pids: Option<Vec<u32>>,
) -> Result<ProcessActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let own_pid = telemetry::current_process_pid();
        let helper_pid = state.helper.status().helper_pid.unwrap_or(0);
        let watchdog_pid = win_shell::watchdog_pid();
        let extras = extra_pids.unwrap_or_default();

        let local = telemetry::kill_process_tree_local(
            pid,
            &extras,
            own_pid,
            helper_pid,
            watchdog_pid,
        );
        let result = if local.ok
            || local.error_code != Some(ProcessActionErrorCode::AccessDenied)
        {
            local
        } else if helper_ready_for_rpc(&state) {
            let mut roots = vec![pid];
            for e in extras {
                if e != 0 && !roots.contains(&e) {
                    roots.push(e);
                }
            }
            let mut affected = Vec::new();
            let mut first_err: Option<ProcessActionResult> = None;
            for rpid in roots {
                match state.helper.call(HelperRpcRequest::KillTree { pid: rpid }) {
                    Ok(_) => affected.push(rpid),
                    Err(err) => {
                        if first_err.is_none() {
                            first_err = Some(helper_error_to_action_result(err));
                        }
                    }
                }
            }
            if !affected.is_empty() {
                CollectorService::invalidate();
                ProcessActionResult::success(
                    format!("Дерево процессов снято (корней: {})", affected.len()),
                    affected,
                )
            } else {
                first_err.unwrap_or(local)
            }
        } else {
            local
        };

        if result.ok {
            CollectorService::invalidate();
            state.tm_poller.request_immediate_tick();
        }
        result
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn tm_suspend_resume_process(
    app: AppHandle,
    pid: u32,
    suspend: bool,
) -> Result<ProcessActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let own_pid = telemetry::current_process_pid();
        let helper_pid = state.helper.status().helper_pid.unwrap_or(0);
        let watchdog_pid = win_shell::watchdog_pid();

        let local =
            telemetry::suspend_resume_local(pid, suspend, own_pid, helper_pid, watchdog_pid);
        let result = if local.ok
            || local.error_code != Some(ProcessActionErrorCode::AccessDenied)
        {
            local
        } else if helper_ready_for_rpc(&state) {
            match state
                .helper
                .call(HelperRpcRequest::SuspendResume { pid, suspend })
            {
                Ok(_) => ProcessActionResult::success(
                    if suspend {
                        format!("Процесс PID {pid} приостановлен")
                    } else {
                        format!("Процесс PID {pid} возобновлён")
                    },
                    vec![pid],
                ),
                Err(err) => helper_error_to_action_result(err),
            }
        } else {
            local
        };

        if result.ok {
            CollectorService::invalidate();
            state.tm_poller.request_immediate_tick();
        }
        result
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn tm_set_process_priority(
    app: AppHandle,
    pid: u32,
    priority: SafeProcessPriority,
) -> Result<ProcessActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let own_pid = telemetry::current_process_pid();
        let helper_pid = state.helper.status().helper_pid.unwrap_or(0);
        let watchdog_pid = win_shell::watchdog_pid();

        let local =
            telemetry::set_priority_local(pid, priority, own_pid, helper_pid, watchdog_pid);
        let result = if local.ok
            || local.error_code != Some(ProcessActionErrorCode::AccessDenied)
        {
            local
        } else if helper_ready_for_rpc(&state) {
            match state
                .helper
                .call(HelperRpcRequest::SetPriority { pid, priority })
            {
                Ok(_) => ProcessActionResult::success(
                    format!("Приоритет процесса PID {pid} обновлён"),
                    vec![pid],
                ),
                Err(err) => helper_error_to_action_result(err),
            }
        } else {
            local
        };

        if result.ok {
            CollectorService::invalidate();
            state.tm_poller.request_immediate_tick();
        }
        result
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

/// Restarts a process by snapshotting its executable/cmdline/working-dir first, terminating it
/// (via local or Elevated Helper if needed), awaiting exit (`<= 2 s`), and relaunching STRICTLY
/// at Medium IL inside PrismBar core so user apps/games never inherit admin privileges (`AD-11`).
#[tauri::command]
async fn tm_restart_process(app: AppHandle, pid: u32) -> Result<ProcessActionResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let own_pid = telemetry::current_process_pid();
        let helper_pid = state.helper.status().helper_pid.unwrap_or(0);
        let watchdog_pid = win_shell::watchdog_pid();

        if pid == 0
            || pid == 4
            || pid == own_pid
            || (helper_pid != 0 && pid == helper_pid)
            || (watchdog_pid != 0 && pid == watchdog_pid)
        {
            return ProcessActionResult::err(
                ProcessActionErrorCode::SelfProtected,
                "Нельзя перезапускать защищённый системный процесс PrismBar",
            );
        }

        let details = match query_process_details_combined(&state, pid) {
            Ok(d) => d,
            Err(msg) => {
                return ProcessActionResult::err(ProcessActionErrorCode::AccessDenied, msg);
            }
        };
        let Some(exe_path) = details
            .exe_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
        else {
            return ProcessActionResult::err(
                ProcessActionErrorCode::AccessDenied,
                "Путь к исполняемому файлу недоступен для перезапуска",
            );
        };

        let kill_local = telemetry::kill_process_pid_local(pid, own_pid, helper_pid, watchdog_pid);
        let killed = if kill_local.ok {
            true
        } else if kill_local.error_code == Some(ProcessActionErrorCode::AccessDenied)
            && helper_ready_for_rpc(&state)
        {
            match state.helper.call(HelperRpcRequest::KillPid {
                pid,
                expected_create_time: 0,
            }) {
                Ok(_) => true,
                Err(err) => return helper_error_to_action_result(err),
            }
        } else {
            return kill_local;
        };

        if killed {
            let _ = telemetry::wait_for_process_exit(pid, std::time::Duration::from_secs(2));
        }

        // Launch strictly at Medium IL in PrismBar core (NEVER via Elevated Helper!)
        match telemetry::restart_process_medium_il(
            &exe_path,
            details.command_line.as_deref(),
            details.working_dir.as_deref(),
        ) {
            Ok(new_pid) => {
                CollectorService::invalidate();
                state.tm_poller.request_immediate_tick();
                let mut affected = vec![pid];
                if new_pid != 0 {
                    affected.push(new_pid);
                }
                ProcessActionResult::success(
                    format!("Процесс «{}» перезапущен", details.name),
                    affected,
                )
            }
            Err(msg) => ProcessActionResult::err(ProcessActionErrorCode::IoError, msg),
        }
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn restart_windows_explorer(app: AppHandle) -> Result<ExplorerRestartReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let hide_native = app.state::<AppState>().hide_native;
        let report = win_shell::restart_windows_explorer_safe(hide_native)?;
        CollectorService::invalidate();
        app.state::<AppState>().tm_poller.request_immediate_tick();
        Ok(report)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn get_helper_status(state: State<AppState>) -> HelperStatusSnapshot {
    state.helper.status()
}

#[tauri::command]
async fn register_elevated_helper(app: AppHandle) -> Result<HelperStatusSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let next = st.helper.register_via_uac()?;
        let _ = app.emit_to("task_manager", "helper-status-updated", &next);
        if next.connected && !next.version_mismatch {
            st.tm_poller.request_immediate_tick();
        }
        Ok(next)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn run_elevated_helper_once(app: AppHandle) -> Result<HelperStatusSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let next = st.helper.run_once_via_uac()?;
        let _ = app.emit_to("task_manager", "helper-status-updated", &next);
        if next.connected && !next.version_mismatch {
            st.tm_poller.request_immediate_tick();
        }
        Ok(next)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn unregister_elevated_helper(app: AppHandle) -> Result<HelperStatusSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let next = st.helper.unregister_via_uac()?;
        let _ = app.emit_to("task_manager", "helper-status-updated", &next);
        Ok(next)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn reconnect_elevated_helper(app: AppHandle) -> Result<HelperStatusSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let next = st.helper.reconnect_or_start_task();
        let _ = app.emit_to("task_manager", "helper-status-updated", &next);
        if next.connected && !next.version_mismatch {
            st.tm_poller.request_immediate_tick();
        }
        next
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn focus_process(app: AppHandle, pid: u32) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    let h = app.clone();
    app.run_on_main_thread(move || {
        let handoff = PendingHandoff::FocusProcess { pid };
        {
            let st = h.state::<AppState>();
            lock_unpoisoned(&st.coordinator).queue_pending_handoff("task_manager", handoff.clone());
        }
        close_start_and_flyout(&h, true, true);
        let res = show_shell_window_internal(&h, "task_manager").map(|_| ());
        if res.is_ok() {
            let _ = h.emit_to("task_manager", "tm-focus-process", &handoff);
        }
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Не удалось перейти к процессу: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .map_err(|_| "Не удалось перейти к процессу".to_string())?
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn inspect_lock(app: AppHandle, target: LockTarget) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    let h = app.clone();
    app.run_on_main_thread(move || {
        let handoff = PendingHandoff::InspectLock { target };
        {
            let st = h.state::<AppState>();
            lock_unpoisoned(&st.coordinator).queue_pending_handoff("task_manager", handoff.clone());
        }
        close_start_and_flyout(&h, true, true);
        let res = show_shell_window_internal(&h, "task_manager").map(|_| ());
        if res.is_ok() {
            let _ = h.emit_to("task_manager", "tm-inspect-lock", &handoff);
        }
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Не удалось открыть Инспектор блокировок: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .map_err(|_| "Не удалось открыть Инспектор блокировок".to_string())?
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

fn enrich_lock_holders(state: &AppState, holders: &mut [locks_startup::LockHolder]) {
    if holders.is_empty() {
        return;
    }
    let own_pid = telemetry::current_process_pid();
    let helper_pid = state.helper.status().helper_pid.unwrap_or(0);
    let watchdog_pid = win_shell::watchdog_pid();

    let window_by_pid: HashMap<u32, isize> = {
        let groups = lock_unpoisoned(&state.last_window_groups);
        let mut map = HashMap::new();
        for g in groups.iter() {
            for w in &g.windows {
                if w.pid != 0 && w.hwnd != 0 {
                    map.entry(w.pid).or_insert(w.hwnd);
                }
            }
        }
        map
    };

    let mut icon_sources: Vec<(String, String)> = Vec::new();
    for h in holders.iter_mut() {
        if h.pid == 4 {
            h.is_critical = true;
        }
        if h.pid == own_pid
            || (helper_pid != 0 && h.pid == helper_pid)
            || (watchdog_pid != 0 && h.pid == watchdog_pid)
        {
            h.is_self_protected = true;
        }
        if let Some(ref exe) = h.exe_path {
            if !exe.trim().is_empty() {
                let key = h
                    .icon_key
                    .clone()
                    .unwrap_or_else(|| icon_cache::path_icon_key(exe));
                h.icon_key = Some(key.clone());
                icon_sources.push((key, exe.clone()));
            }
        }
        if let Some(&hwnd) = window_by_pid.get(&h.pid) {
            h.has_visible_window = true;
            if h.hwnd.is_none() {
                h.hwnd = Some(hwnd);
            }
        }
    }
    state.register_icon_sources(icon_sources);
}

#[tauri::command]
async fn tm_start_lock_scan(
    app: AppHandle,
    target: LockTarget,
    timeout_ms: Option<u32>,
) -> Result<locks_startup::LockScanStartResult, String> {
    let validated_target = match target {
        LockTarget::Port(p) => {
            if p == 0 {
                return Err("Укажите корректный номер порта от 1 до 65535".to_string());
            }
            LockTarget::Port(p)
        }
        LockTarget::Path(raw) => locks_startup::parse_lock_target_input(&raw)?,
    };

    let normalized_target = locks_startup::format_normalized_target(&validated_target);
    let clamped_timeout = locks_startup::clamp_scan_timeout_ms(timeout_ms);

    let st = app.state::<AppState>();
    // Cancel any previous in-flight local or Helper lock scan so streams never interleave
    let prev_helper_ids = st.lock_scans.cancel_all();
    if !prev_helper_ids.is_empty() {
        let helper_cancel = Arc::clone(&st.helper);
        let _ = tauri::async_runtime::spawn_blocking(move || {
            for id in prev_helper_ids {
                helper_cancel.cancel_file_lock_scan(id);
            }
        });
    }

    let scan_id = st.lock_scans.allocate_scan_id();
    let helper_status = st.helper.status();
    let helper_ready = helper_status.connected && !helper_status.version_mismatch;
    let use_helper = helper_ready && matches!(validated_target, LockTarget::Path(_));

    if use_helper {
        st.lock_scans.register_helper_scan(
            scan_id,
            validated_target.clone(),
            normalized_target.clone(),
        );
        let helper_start = Arc::clone(&st.helper);
        let target_rpc = validated_target.clone();
        let rpc_res = tauri::async_runtime::spawn_blocking(move || {
            helper_start.start_file_lock_scan(scan_id, target_rpc, Some(clamped_timeout))
        })
        .await
        .map_err(|e| format!("task join error: {e}"))?;

        if rpc_res.is_ok() {
            return Ok(locks_startup::LockScanStartResult {
                scan_id,
                target: validated_target,
                normalized_target,
                elevated_scan: true,
            });
        }
        // Helper disconnected or timed out starting scan — remove metadata & seamlessly fall back locally
        st.lock_scans.remove_helper_scan(scan_id);
    }

    let cancel_flag = st.lock_scans.register_local_scan(scan_id);
    let own_pid = telemetry::current_process_pid();
    let helper_pid = helper_status.helper_pid.unwrap_or(0);
    let watchdog_pid = win_shell::watchdog_pid();
    let protected_pids = [own_pid, helper_pid, watchdog_pid];
    let target_bg = validated_target.clone();
    let app_bg = app.clone();
    let coord_bg = Arc::clone(&st.lock_scans);

    let _ = std::thread::Builder::new()
        .name(format!("prismbar-lock-scan-local-{scan_id}"))
        .spawn(move || {
            locks_startup::run_lock_scan_streaming(
                scan_id,
                target_bg,
                Some(clamped_timeout),
                &cancel_flag,
                &protected_pids,
                |mut ev| {
                    let st_inner = app_bg.state::<AppState>();
                    enrich_lock_holders(&st_inner, &mut ev.holders);
                    let _ = app_bg.emit_to("task_manager", "tm-lock-progress", &ev);
                },
            );
            coord_bg.finish_local_scan(scan_id);
        });

    Ok(locks_startup::LockScanStartResult {
        scan_id,
        target: validated_target,
        normalized_target,
        elevated_scan: locks_startup::is_current_process_elevated(),
    })
}

#[tauri::command]
async fn tm_cancel_lock_scan(app: AppHandle, scan_id: Option<u64>) -> Result<(), String> {
    let st = app.state::<AppState>();
    let helper_ids: Vec<u64> = match scan_id {
        Some(id) => {
            if st.lock_scans.cancel_scan(id) {
                vec![id]
            } else {
                Vec::new()
            }
        }
        None => st.lock_scans.cancel_all(),
    };
    if !helper_ids.is_empty() {
        let helper_clone = Arc::clone(&st.helper);
        let _ = tauri::async_runtime::spawn_blocking(move || {
            for id in helper_ids {
                helper_clone.cancel_file_lock_scan(id);
            }
        })
        .await;
    }
    Ok(())
}

async fn run_task_manager_modal_picker<F>(
    app: AppHandle,
    pick: F,
) -> Result<Option<String>, String>
where
    F: FnOnce() -> Option<String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _modal_guard = ModalPickerGuard::acquire(&state.coordinator);
        let picked = pick();
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            let visible = lock_unpoisoned(&h.state::<AppState>().coordinator)
                .is_window_visible("task_manager");
            if visible {
                if let Some(win) = h.get_webview_window("task_manager") {
                    let _ = win.set_focus();
                }
            }
        });
        picked
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn tm_pick_lock_target(app: AppHandle, kind: String) -> Result<Option<String>, String> {
    run_task_manager_modal_picker(app, move || locks_startup::pick_lock_target_dialog(&kind)).await
}

// ======================= STORY 3.5: 4-SOURCE STARTUP MANAGER IPC =======================

const STARTUP_SYSTEM_ACCESS_DENIED_MSG: &str =
    "Отказано в доступе системой (объект защищён правами SYSTEM / TrustedInstaller)";

fn map_helper_err_to_startup_result(
    err: HelperError,
    entry_id: Option<String>,
) -> locks_startup::StartupActionResult {
    let elevation_required = matches!(
        err,
        HelperError::HelperUnavailable(_) | HelperError::VersionMismatch { .. }
    );
    let (error_code, message) = match &err {
        HelperError::AccessDenied(_) => (
            "access_denied",
            STARTUP_SYSTEM_ACCESS_DENIED_MSG.to_string(),
        ),
        HelperError::HelperUnavailable(_) | HelperError::VersionMismatch { .. } => {
            ("helper_unavailable", err.to_russian_message())
        }
        HelperError::InvalidRequest(_) => ("invalid_request", err.to_russian_message()),
        _ => ("io_error", err.to_russian_message()),
    };
    locks_startup::StartupActionResult {
        ok: false,
        elevation_required,
        error_code: Some(error_code.to_string()),
        message,
        entry_id,
    }
}

fn map_local_startup_err(
    err: locks_startup::StartupOpError,
    entry_id: Option<String>,
    is_elevated: bool,
) -> locks_startup::StartupActionResult {
    let mut res = err.into_action_result(entry_id);
    if is_elevated && res.elevation_required {
        res.elevation_required = false;
        res.message = STARTUP_SYSTEM_ACCESS_DENIED_MSG.to_string();
    }
    res
}

fn summarize_clean_broken_startup_results(
    cleaned_ids: Vec<String>,
    remaining_system_ids: Vec<String>,
    failed_count: usize,
    first_error: Option<String>,
    elevation_required: bool,
) -> locks_startup::StartupCleanBrokenResult {
    let cleaned_count = cleaned_ids.len();
    let remaining_count = remaining_system_ids.len();

    let message = if cleaned_count > 0 && failed_count > 0 && remaining_count > 0 {
        format!(
            "Очищено записей: {cleaned_count} · не удалось удалить: {failed_count} · ещё {remaining_count} требуют прав администратора"
        )
    } else if cleaned_count > 0 && failed_count > 0 {
        match first_error.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(err) => format!(
                "Очищено записей: {cleaned_count} · не удалось удалить: {failed_count} ({err})"
            ),
            None => format!("Очищено записей: {cleaned_count} · не удалось удалить: {failed_count}"),
        }
    } else if cleaned_count > 0 && remaining_count > 0 {
        format!(
            "Очищено записей: {cleaned_count} · ещё {remaining_count} требуют прав администратора"
        )
    } else if cleaned_count > 0 {
        format!("Очищено битых записей: {cleaned_count}")
    } else if elevation_required && remaining_count > 0 {
        if failed_count > 0 {
            format!(
                "Для очистки системных битых записей ({remaining_count}) требуются права администратора · не удалось удалить: {failed_count}"
            )
        } else {
            format!(
                "Для очистки системных битых записей ({remaining_count}) требуются права администратора"
            )
        }
    } else if failed_count > 0 {
        let detail = first_error
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("неизвестная ошибка");
        format!("Не удалось очистить битые записи ({failed_count}): {detail}")
    } else {
        "Битых записей для очистки не найдено".to_string()
    };

    let ok = cleaned_count > 0 || (!elevation_required && failed_count == 0);

    locks_startup::StartupCleanBrokenResult {
        ok,
        cleaned_count,
        cleaned_ids,
        remaining_system_ids,
        elevation_required,
        message,
    }
}

fn dispatch_startup_toggle_blocking(
    helper: &HelperRuntime,
    id: &str,
    enabled: bool,
) -> locks_startup::StartupActionResult {
    let parsed = match locks_startup::parse_startup_entry_id(id) {
        Ok(p) => p,
        Err(msg) => {
            return locks_startup::StartupActionResult {
                ok: false,
                elevation_required: false,
                error_code: Some("invalid_request".to_string()),
                message: msg,
                entry_id: Some(id.to_string()),
            };
        }
    };
    let helper_status = helper.status();
    let helper_ready = helper_status.connected && !helper_status.version_mismatch;
    let is_elevated = locks_startup::is_current_process_elevated();

    let action_ok_msg = if enabled {
        "Запись автозагрузки включена"
    } else {
        "Запись автозагрузки отключена (обратимо)"
    };

    if parsed.is_system_scope() {
        if helper_ready {
            return match helper.toggle_system_startup(id.to_string(), enabled) {
                Ok(()) => locks_startup::StartupActionResult {
                    ok: true,
                    elevation_required: false,
                    error_code: None,
                    message: action_ok_msg.to_string(),
                    entry_id: Some(id.to_string()),
                },
                Err(err) => map_helper_err_to_startup_result(err, Some(id.to_string())),
            };
        }
        if is_elevated {
            return match locks_startup::execute_startup_toggle_local(&parsed, enabled) {
                Ok(()) => locks_startup::StartupActionResult {
                    ok: true,
                    elevation_required: false,
                    error_code: None,
                    message: action_ok_msg.to_string(),
                    entry_id: Some(id.to_string()),
                },
                Err(err) => map_local_startup_err(err, Some(id.to_string()), true),
            };
        }
        return locks_startup::StartupActionResult {
            ok: false,
            elevation_required: true,
            error_code: Some("access_denied".to_string()),
            message: "Требуются права администратора для изменения системной автозагрузки"
                .to_string(),
            entry_id: Some(id.to_string()),
        };
    }

    if matches!(parsed, locks_startup::StartupEntryId::Task(_)) {
        if helper_ready {
            return match helper.toggle_system_startup(id.to_string(), enabled) {
                Ok(()) => locks_startup::StartupActionResult {
                    ok: true,
                    elevation_required: false,
                    error_code: None,
                    message: action_ok_msg.to_string(),
                    entry_id: Some(id.to_string()),
                },
                Err(err) => map_helper_err_to_startup_result(err, Some(id.to_string())),
            };
        }
        return match locks_startup::execute_startup_toggle_local(&parsed, enabled) {
            Ok(()) => locks_startup::StartupActionResult {
                ok: true,
                elevation_required: false,
                error_code: None,
                message: action_ok_msg.to_string(),
                entry_id: Some(id.to_string()),
            },
            Err(err) => map_local_startup_err(err, Some(id.to_string()), is_elevated),
        };
    }

    match locks_startup::execute_startup_toggle_local(&parsed, enabled) {
        Ok(()) => locks_startup::StartupActionResult {
            ok: true,
            elevation_required: false,
            error_code: None,
            message: action_ok_msg.to_string(),
            entry_id: Some(id.to_string()),
        },
        Err(err) => map_local_startup_err(err, Some(id.to_string()), is_elevated),
    }
}

fn dispatch_startup_manage_blocking(
    helper: &HelperRuntime,
    id: &str,
    action: elevated_helper::SystemStartupManageAction,
    args: Option<String>,
) -> locks_startup::StartupActionResult {
    let parsed = match locks_startup::parse_startup_entry_id(id) {
        Ok(p) => p,
        Err(msg) => {
            return locks_startup::StartupActionResult {
                ok: false,
                elevation_required: false,
                error_code: Some("invalid_request".to_string()),
                message: msg,
                entry_id: Some(id.to_string()),
            };
        }
    };
    let helper_status = helper.status();
    let helper_ready = helper_status.connected && !helper_status.version_mismatch;
    let is_elevated = locks_startup::is_current_process_elevated();

    let ok_msg = match action {
        elevated_helper::SystemStartupManageAction::Delete => "Запись автозагрузки удалена",
        elevated_helper::SystemStartupManageAction::EditArgs => "Аргументы запуска обновлены",
    };

    if parsed.is_system_scope() {
        if helper_ready {
            return match helper.manage_system_startup(id.to_string(), action, args) {
                Ok(()) => locks_startup::StartupActionResult {
                    ok: true,
                    elevation_required: false,
                    error_code: None,
                    message: ok_msg.to_string(),
                    entry_id: Some(id.to_string()),
                },
                Err(err) => map_helper_err_to_startup_result(err, Some(id.to_string())),
            };
        }
        if is_elevated {
            return match locks_startup::execute_startup_manage_local(&parsed, action, args.as_deref()) {
                Ok(()) => locks_startup::StartupActionResult {
                    ok: true,
                    elevation_required: false,
                    error_code: None,
                    message: ok_msg.to_string(),
                    entry_id: Some(id.to_string()),
                },
                Err(err) => map_local_startup_err(err, Some(id.to_string()), true),
            };
        }
        return locks_startup::StartupActionResult {
            ok: false,
            elevation_required: true,
            error_code: Some("access_denied".to_string()),
            message: "Требуются права администратора для изменения системной автозагрузки"
                .to_string(),
            entry_id: Some(id.to_string()),
        };
    }

    if matches!(parsed, locks_startup::StartupEntryId::Task(_)) && helper_ready {
        return match helper.manage_system_startup(id.to_string(), action, args) {
            Ok(()) => locks_startup::StartupActionResult {
                ok: true,
                elevation_required: false,
                error_code: None,
                message: ok_msg.to_string(),
                entry_id: Some(id.to_string()),
            },
            Err(err) => map_helper_err_to_startup_result(err, Some(id.to_string())),
        };
    }

    match locks_startup::execute_startup_manage_local(&parsed, action, args.as_deref()) {
        Ok(()) => locks_startup::StartupActionResult {
            ok: true,
            elevation_required: false,
            error_code: None,
            message: ok_msg.to_string(),
            entry_id: Some(id.to_string()),
        },
        Err(err) => map_local_startup_err(err, Some(id.to_string()), is_elevated),
    }
}

#[tauri::command]
async fn tm_list_startup_entries(
    app: AppHandle,
) -> Result<locks_startup::StartupListSnapshot, String> {
    let (mut entries, user_startup_folder, common_startup_folder) =
        tauri::async_runtime::spawn_blocking(locks_startup::collect_startup_entries_raw)
            .await
            .map_err(|e| format!("task join error: {e}"))?;

    let current_ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
    let st = app.state::<AppState>();

    let mut new_ids_set = std::collections::HashSet::new();
    let mut baseline_initialized = true;
    let _ = mutate_config_and_emit(&app, &st, |cfg| {
        let (new_ids, changed) = config::reconcile_startup_baseline(
            &mut cfg.task_manager.startup_baseline,
            &current_ids,
        );
        baseline_initialized = cfg.task_manager.startup_baseline.initialized;
        new_ids_set = new_ids;
        changed
    });

    let mut icon_sources: Vec<(String, String)> = Vec::new();
    let mut new_count = 0usize;
    let mut broken_count = 0usize;
    for entry in &mut entries {
        if new_ids_set.contains(&entry.id.to_lowercase()) {
            entry.is_new = true;
            new_count += 1;
        }
        if entry.is_broken {
            broken_count += 1;
        }
        if let Some(ref key) = entry.icon_key {
            let src = if entry.can_open_location && !entry.target_path.is_empty() {
                Some(entry.target_path.clone())
            } else {
                entry.entry_file_path.clone()
            };
            if let Some(src_path) = src {
                icon_sources.push((key.clone(), src_path));
            }
        }
    }
    st.register_icon_sources(icon_sources);

    let helper_status = st.helper.status();
    let elevated_ready = (helper_status.connected && !helper_status.version_mismatch)
        || locks_startup::is_current_process_elevated();
    let collected_at_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    Ok(locks_startup::StartupListSnapshot {
        entries,
        user_startup_folder,
        common_startup_folder,
        new_count,
        broken_count,
        baseline_initialized,
        elevated_ready,
        collected_at_ms,
    })
}

#[tauri::command]
async fn tm_toggle_startup_entry(
    app: AppHandle,
    id: String,
    enabled: bool,
) -> Result<locks_startup::StartupActionResult, String> {
    let helper = Arc::clone(&app.state::<AppState>().helper);
    tauri::async_runtime::spawn_blocking(move || {
        dispatch_startup_toggle_blocking(&helper, &id, enabled)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn tm_add_startup_program(
    app: AppHandle,
    path: String,
) -> Result<locks_startup::StartupActionResult, String> {
    let add_res = tauri::async_runtime::spawn_blocking(move || {
        locks_startup::add_startup_program_to_user_folder(&path)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?;

    match add_res {
        Ok((new_id, display_name)) => {
            let st = app.state::<AppState>();
            let id_for_cfg = new_id.clone();
            let _ = mutate_config_and_emit(&app, &st, |cfg| {
                config::record_known_startup_id(&mut cfg.task_manager.startup_baseline, &id_for_cfg)
            });
            Ok(locks_startup::StartupActionResult {
                ok: true,
                elevation_required: false,
                error_code: None,
                message: format!("Добавлено в автозагрузку: {display_name}"),
                entry_id: Some(new_id),
            })
        }
        Err(msg) => Ok(locks_startup::StartupActionResult {
            ok: false,
            elevation_required: false,
            error_code: Some("invalid_request".to_string()),
            message: msg,
            entry_id: None,
        }),
    }
}

#[tauri::command]
async fn tm_pick_startup_program(app: AppHandle) -> Result<Option<String>, String> {
    run_task_manager_modal_picker(app, locks_startup::pick_startup_program_dialog).await
}

#[tauri::command]
async fn tm_edit_startup_args(
    app: AppHandle,
    id: String,
    args: String,
) -> Result<locks_startup::StartupActionResult, String> {
    let helper = Arc::clone(&app.state::<AppState>().helper);
    tauri::async_runtime::spawn_blocking(move || {
        dispatch_startup_manage_blocking(
            &helper,
            &id,
            elevated_helper::SystemStartupManageAction::EditArgs,
            Some(args),
        )
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn tm_delete_startup_entry(
    app: AppHandle,
    id: String,
) -> Result<locks_startup::StartupActionResult, String> {
    let helper = Arc::clone(&app.state::<AppState>().helper);
    let id_exec = id.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        dispatch_startup_manage_blocking(
            &helper,
            &id_exec,
            elevated_helper::SystemStartupManageAction::Delete,
            None,
        )
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?;

    if res.ok {
        let st = app.state::<AppState>();
        let _ = mutate_config_and_emit(&app, &st, |cfg| {
            config::remove_known_startup_id(&mut cfg.task_manager.startup_baseline, &id)
        });
    }
    Ok(res)
}

#[tauri::command]
async fn tm_clean_broken_startup_entries(
    app: AppHandle,
    ids: Vec<String>,
) -> Result<locks_startup::StartupCleanBrokenResult, String> {
    let helper = Arc::clone(&app.state::<AppState>().helper);
    let (cleaned_ids, remaining_system_ids, failed_count, first_error, elevation_required) =
        tauri::async_runtime::spawn_blocking(move || {
            let mut cleaned = Vec::new();
            let mut remaining_sys = Vec::new();
            let mut failed_count = 0usize;
            let mut first_error: Option<String> = None;
            let mut elev_needed = false;
            for id in ids {
                let res = dispatch_startup_manage_blocking(
                    &helper,
                    &id,
                    elevated_helper::SystemStartupManageAction::Delete,
                    None,
                );
                if res.ok {
                    cleaned.push(id);
                } else if res.elevation_required {
                    elev_needed = true;
                    remaining_sys.push(id);
                } else {
                    failed_count += 1;
                    if first_error.is_none() && !res.message.trim().is_empty() {
                        first_error = Some(res.message);
                    }
                }
            }
            (cleaned, remaining_sys, failed_count, first_error, elev_needed)
        })
        .await
        .map_err(|e| format!("task join error: {e}"))?;

    if !cleaned_ids.is_empty() {
        let st = app.state::<AppState>();
        let to_prune = cleaned_ids.clone();
        let _ = mutate_config_and_emit(&app, &st, |cfg| {
            let mut changed = false;
            for id in &to_prune {
                if config::remove_known_startup_id(&mut cfg.task_manager.startup_baseline, id) {
                    changed = true;
                }
            }
            changed
        });
    }

    Ok(summarize_clean_broken_startup_results(
        cleaned_ids,
        remaining_system_ids,
        failed_count,
        first_error,
        elevation_required,
    ))
}

#[tauri::command]
fn tm_acknowledge_startup_new(
    app: AppHandle,
    state: State<AppState>,
    ids: Option<Vec<String>>,
) -> Result<usize, String> {
    let mut remaining = 0usize;
    let _ = mutate_config_and_emit(&app, &state, |cfg| {
        let changed = config::acknowledge_startup_new_ids(
            &mut cfg.task_manager.startup_baseline,
            ids.as_deref(),
        );
        remaining = cfg.task_manager.startup_baseline.pending_new_ids.len();
        changed
    })?;
    Ok(remaining)
}

#[tauri::command]
async fn tm_open_startup_source(app: AppHandle, id: String) -> Result<(), String> {
    let parsed = locks_startup::parse_startup_entry_id(&id)?;
    match parsed {
        locks_startup::StartupEntryId::FolderUser(file_name) => {
            let folder = tauri::async_runtime::spawn_blocking(|| {
                locks_startup::get_startup_folder_path(false)
            })
            .await
            .map_err(|e| format!("task join error: {e}"))??;
            let file_path = std::path::PathBuf::from(&folder)
                .join(&file_name)
                .to_string_lossy()
                .to_string();
            open_location(app, folder, Some(file_path)).await
        }
        locks_startup::StartupEntryId::FolderSystem(file_name) => {
            let folder = tauri::async_runtime::spawn_blocking(|| {
                locks_startup::get_startup_folder_path(true)
            })
            .await
            .map_err(|e| format!("task join error: {e}"))??;
            let file_path = std::path::PathBuf::from(&folder)
                .join(&file_name)
                .to_string_lossy()
                .to_string();
            open_location(app, folder, Some(file_path)).await
        }
        locks_startup::StartupEntryId::RegHkcu(_) => {
            tauri::async_runtime::spawn_blocking(|| {
                locks_startup::open_registry_key_in_regedit(
                    r"Computer\HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run",
                )
            })
            .await
            .map_err(|e| format!("task join error: {e}"))?
        }
        locks_startup::StartupEntryId::RegHklm(_) => {
            tauri::async_runtime::spawn_blocking(|| {
                locks_startup::open_registry_key_in_regedit(
                    r"Computer\HKEY_LOCAL_MACHINE\Software\Microsoft\Windows\CurrentVersion\Run",
                )
            })
            .await
            .map_err(|e| format!("task join error: {e}"))?
        }
        locks_startup::StartupEntryId::RegHklm32(_) => {
            tauri::async_runtime::spawn_blocking(|| {
                locks_startup::open_registry_key_in_regedit(
                    r"Computer\HKEY_LOCAL_MACHINE\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
                )
            })
            .await
            .map_err(|e| format!("task join error: {e}"))?
        }
        locks_startup::StartupEntryId::Task(_) => {
            tauri::async_runtime::spawn_blocking(locks_startup::open_task_scheduler_mmc)
                .await
                .map_err(|e| format!("task join error: {e}"))?
        }
    }
}

#[tauri::command]
async fn tm_open_startup_folder(app: AppHandle, scope: String) -> Result<(), String> {
    let system_scope = scope.trim().eq_ignore_ascii_case("system");
    let folder = tauri::async_runtime::spawn_blocking(move || {
        locks_startup::get_startup_folder_path(system_scope)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))??;
    open_location(app, folder, None).await
}

#[tauri::command]
fn open_flyout(app: AppHandle, mut req: FlyoutRequest) {
    req.no_activate = req.kind.is_non_activating();
    let monitor = req.monitor.clone();
    // A tray request naming one icon asks for that icon's menu.
    let for_item = req.kind == FlyoutKind::Tray && req.payload.get("ctxItem").is_some();
    dispatch_coordinator(&app, Some(&req), |coord| {
        if for_item {
            coord.request_show_flyout_on_monitor(req.kind, monitor.as_deref(), monotonic_ms())
        } else {
            coord.request_open_flyout_on_monitor(req.kind, monitor.as_deref(), monotonic_ms())
        }
    });
}

#[tauri::command]
fn surface_commit_ack(app: AppHandle, surface: String, gen: u64, measured_height: Option<f64>) {
    apply_surface_measured_height(&app, &surface, gen, measured_height);
}

#[tauri::command]
fn surface_exit_ack(app: AppHandle, surface: String, gen: u64) {
    commit_pending_surface_exit(&app, &surface, gen);
}

#[tauri::command]
fn get_backdrop_mode() -> &'static str {
    if backdrop::is_active() {
        "dcomp"
    } else {
        "none"
    }
}

/// Atomically claims the one-shot DComp entrance animation for `gen`.
/// Returns `false` if the surface is hidden, `gen` is stale, or the backdrop for `gen` was
/// already shown (e.g. in-place preview horizontal glide, repeated OSD tick, or duplicate call).
fn claim_backdrop_enter_gen(
    current_anim_gen: &AtomicU64,
    shown_gen: &AtomicU64,
    gen: u64,
    is_visible: bool,
) -> bool {
    if !is_visible || current_anim_gen.load(Ordering::SeqCst) != gen {
        return false;
    }
    shown_gen.swap(gen, Ordering::SeqCst) != gen
}

#[tauri::command]
fn animate_surface_in(
    app: AppHandle,
    state: State<AppState>,
    surface: String,
    gen: u64,
    duration_ms: u32,
    offset_y: f32,
    from_scale: f32,
) {
    // Always run TestBar's crisp DComp spring entrance regardless of Windows'
    // `SPI_GETCLIENTAREAANIMATION` setting (still honors explicit `duration_ms == 0`).
    match surface.as_str() {
        "start" => {
            let is_vis = lock_unpoisoned(&state.coordinator).is_start_visible();
            if !claim_backdrop_enter_gen(
                &state.start_anim_gen,
                &state.start_backdrop_shown_gen,
                gen,
                is_vis,
            ) {
                return;
            }
            let sf = lock_unpoisoned(&state.active_start_metrics)
                .map(|m| m.scale_factor)
                .unwrap_or_else(|| scale_factor(&app));
            backdrop::animate_in("start", duration_ms, offset_y * sf as f32, from_scale);
        }
        "flyout" => {
            let is_vis = lock_unpoisoned(&state.coordinator).is_flyout_visible();
            if !claim_backdrop_enter_gen(
                &state.flyout_anim_gen,
                &state.flyout_backdrop_shown_gen,
                gen,
                is_vis,
            ) {
                return;
            }
            let sf = lock_unpoisoned(&state.active_flyout_metrics)
                .map(|m| m.scale_factor)
                .unwrap_or_else(|| scale_factor(&app));
            backdrop::animate_in("flyout", duration_ms, offset_y * sf as f32, from_scale);
        }
        _ => {}
    }
}

#[tauri::command]
fn animate_surface_out(
    app: AppHandle,
    state: State<AppState>,
    surface: String,
    gen: u64,
    duration_ms: u32,
    offset_y: f32,
    to_scale: f32,
) {
    // Always run TestBar's DComp exit transition regardless of Windows'
    // `SPI_GETCLIENTAREAANIMATION` setting (still honors explicit `duration_ms == 0`).
    match surface.as_str() {
        "start" => {
            if state.start_anim_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            let sf = lock_unpoisoned(&state.active_start_metrics)
                .map(|m| m.scale_factor)
                .unwrap_or_else(|| scale_factor(&app));
            backdrop::animate_out("start", duration_ms, offset_y * sf as f32, to_scale);
        }
        "flyout" => {
            if state.flyout_anim_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            let sf = lock_unpoisoned(&state.active_flyout_metrics)
                .map(|m| m.scale_factor)
                .unwrap_or_else(|| scale_factor(&app));
            backdrop::animate_out("flyout", duration_ms, offset_y * sf as f32, to_scale);
        }
        _ => {}
    }
}

#[tauri::command]
fn dismiss_overlays(app: AppHandle) {
    close_start_and_flyout_with_focus(&app, true, true, true);
}

#[tauri::command]
fn resize_flyout(app: AppHandle, state: State<AppState>, width: Option<i32>, height: i32) {
    let active_kind = lock_unpoisoned(&state.coordinator).active_flyout();
    let Some(kind) = active_kind else {
        return;
    };
    let updated_req = {
        let mut slot = lock_unpoisoned(&state.last_flyout_req);
        let Some(req) = slot.as_mut() else {
            return;
        };
        if let Some(w) = width {
            req.width = w.clamp(120, 1200);
        }
        req.height = height.clamp(48, 620);
        req.clone()
    };
    let (backdrop_style, resolved_tokens) = state.current_backdrop_style_and_tokens();
    if let Some(fly) = app.get_webview_window("flyout") {
        if let Some(hwnd) = win_hwnd(&fly) {
            let layout = if tray_menu_session::is_active() {
                let l = compute_flyout_layout(&app, &updated_req);
                win_shell::set_window_bounds_atomic(
                    hwnd,
                    l.rect.left,
                    l.rect.top,
                    l.rect.width().max(1),
                    l.rect.height().max(1),
                    false,
                );
                l
            } else {
                position_flyout_window(&app, &fly, hwnd, &updated_req)
            };
            *lock_unpoisoned(&state.last_flyout_bounds) = Some((kind, layout.rect));
            if let Some(metrics) = lock_unpoisoned(&state.active_flyout_metrics).as_mut() {
                metrics.rect = layout.rect;
                metrics.bottom_anchor_y = layout.bottom_anchor_y;
                metrics.monitor_top = layout.monitor_top;
                metrics.max_h_logical = layout.max_h_logical;
            }
            let (insets, radius) =
                flyout_backdrop_insets_and_radius(kind, layout.scale_factor, &resolved_tokens);
            let shown = state.flyout_backdrop_shown_gen.load(Ordering::SeqCst)
                == state.flyout_anim_gen.load(Ordering::SeqCst);
            backdrop::attach_or_sync(
                "flyout",
                hwnd,
                layout.rect,
                insets,
                radius,
                backdrop_style,
                shown,
            );
        }
    }
}

#[tauri::command]
fn close_flyout(app: AppHandle) {
    dispatch_coordinator(&app, None, |coord| coord.request_close_flyout());
}

#[tauri::command]
fn close_osd(app: AppHandle) {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        force_hide_osd(&h);
    });
}

#[tauri::command]
fn close_preview_if_outside(app: AppHandle, state: State<AppState>) {
    let is_preview =
        lock_unpoisoned(&state.coordinator).active_flyout() == Some(FlyoutKind::Preview);
    if !is_preview {
        return;
    }
    let Some(fly) = app.get_webview_window("flyout") else { return };
    let Some(hwnd_raw) = win_hwnd(&fly) else { return };
    if win_shell::is_cursor_near_window(hwnd_raw, 6, 6, 18) {
        return;
    }
    let keep_fs_overlay = is_cursor_on_taskbar_surface(&app);
    dispatch_coordinator(&app, None, |coord| {
        coord.request_close_preview_ex(keep_fs_overlay)
    });
}

#[tauri::command]
async fn get_open_windows(
    app: AppHandle,
    monitor: Option<String>,
) -> Result<Vec<AppWindowGroup>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (groups, sources) =
            windows_tracker::list_open_window_groups_cached_with_sources(&state.icon_cache);
        state.register_icon_sources(sources);
        *lock_unpoisoned(&state.last_window_groups) = groups.clone();
        match monitor.as_deref() {
            Some(mon) if !mon.trim().is_empty() => {
                windows_tracker::filter_window_groups_for_monitor(&groups, mon)
            }
            _ => groups,
        }
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn get_icons(app: AppHandle, keys: Vec<String>) -> Result<HashMap<String, String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut resolved = lock_unpoisoned(&state.icon_cache).get_batch(&keys);
        let missing: Vec<(String, String)> = {
            let sources = lock_unpoisoned(&state.icon_sources);
            keys.iter()
                .filter(|k| !k.is_empty() && !resolved.contains_key(*k))
                .filter_map(|k| sources.get(k).map(|src| (k.clone(), src.clone())))
                .collect()
        };
        for (key, src) in missing {
            if let Some(uri) =
                windows_tracker::extract_icon_for_path_cached(&src, &state.icon_cache)
            {
                resolved.insert(key, uri);
            }
        }
        resolved
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[derive(Debug, Clone, Default)]
struct PinIconLookupHint {
    title: String,
    icon_key: String,
    match_exe: Option<String>,
    match_aumid: Option<String>,
}

fn collect_pin_hints_for_target(cfg: &TestBarConfig, target: &str) -> Vec<PinIconLookupHint> {
    let needle = target.trim();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hints = Vec::new();
    let lists: [&[PinItem]; 8] = [
        &cfg.taskbar_pins,
        &cfg.personal_pins,
        &cfg.personal_links,
        &cfg.work_folders,
        &cfg.work_apps,
        &cfg.studio_pins,
        &cfg.studio_tools,
        &cfg.game_launchers,
    ];
    for list in lists {
        for pin in list {
            if pin.target.trim().eq_ignore_ascii_case(needle) {
                hints.push(PinIconLookupHint {
                    title: pin.title.clone(),
                    icon_key: pin.icon_key.clone(),
                    match_exe: pin.match_exe.clone(),
                    match_aumid: pin.match_aumid.clone(),
                });
            }
        }
    }
    for sp in &cfg.spaces {
        for pin in &sp.items {
            if pin.target.trim().eq_ignore_ascii_case(needle) {
                hints.push(PinIconLookupHint {
                    title: pin.title.clone(),
                    icon_key: pin.icon_key.clone(),
                    match_exe: pin.match_exe.clone(),
                    match_aumid: pin.match_aumid.clone(),
                });
            }
        }
    }
    for sp in &cfg.custom_spaces {
        for pin in &sp.items {
            if pin.target.trim().eq_ignore_ascii_case(needle) {
                hints.push(PinIconLookupHint {
                    title: pin.title.clone(),
                    icon_key: pin.icon_key.clone(),
                    match_exe: pin.match_exe.clone(),
                    match_aumid: pin.match_aumid.clone(),
                });
            }
        }
    }
    hints
}

fn extract_exe_basename_lower(path: &str) -> Option<String> {
    let norm = path.trim().trim_matches('"').replace('/', "\\");
    if norm.is_empty() || norm.contains("://") {
        return None;
    }
    let file_name = norm.rsplit('\\').next().unwrap_or(&norm).trim();
    let low = file_name.to_lowercase();
    if low.ends_with(".exe") && low.len() > 4 {
        Some(low)
    } else {
        None
    }
}

fn extract_target_stem_lower(target: &str) -> String {
    let t = target.trim().trim_matches('"');
    let low = t.to_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        let after = low
            .split_once("://")
            .map(|(_, r)| r)
            .unwrap_or(&low)
            .split('/')
            .next()
            .unwrap_or("");
        if after.contains("music.yandex") {
            return "ymusic".to_string();
        }
        if after.contains("claude.ai") {
            return "claude".to_string();
        }
        if after.contains("figma.com") {
            return "figma".to_string();
        }
        return after
            .strip_prefix("www.")
            .unwrap_or(after)
            .split('.')
            .next()
            .unwrap_or("")
            .to_string();
    }
    if low.starts_with("steam://") {
        return "steam".to_string();
    }
    if low.starts_with("ms-screenclip:") {
        return "snipping".to_string();
    }
    let norm = t.replace('/', "\\");
    let base = norm.rsplit('\\').next().unwrap_or(&norm);
    base.strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .or_else(|| base.strip_suffix(".lnk"))
        .or_else(|| base.strip_suffix(".LNK"))
        .unwrap_or(base)
        .trim()
        .to_lowercase()
}

fn is_brand_icon_key(key: &str) -> bool {
    matches!(
        key,
        "spark"
            | "claude"
            | "yandex"
            | "ymusic"
            | "discord"
            | "telegram"
            | "obsidian"
            | "steam"
            | "figma"
            | "photoshop"
            | "lightroom"
            | "obs"
            | "zen"
            | "vscode"
            | "cursor"
            | "antigravity"
            | "battlenet"
            | "unity"
            | "wiztree"
    )
}

fn expand_app_aliases(token: &str, out: &mut Vec<String>) {
    match token {
        "wt" | "windowsterminal" | "терминал" | "windows terminal" => {
            for a in ["windows terminal", "терминал", "windowsterminal"] {
                out.push(a.to_string());
            }
        }
        "spark" | "sparkdesktop" | "spark mail" => {
            for a in ["spark", "spark mail", "spark desktop", "sparkdesktop"] {
                out.push(a.to_string());
            }
        }
        "claude" | "anthropicclaude" => {
            for a in ["claude", "anthropicclaude"] {
                out.push(a.to_string());
            }
        }
        "yandex" | "яндекс" | "яндекс браузер" | "yandex browser" | "browser" => {
            for a in ["яндекс браузер", "yandex browser", "yandex", "яндекс"] {
                out.push(a.to_string());
            }
        }
        "ymusic" | "я.музыка" | "яндекс музыка" | "yandex music" | "yandexmusic" => {
            for a in ["яндекс музыка", "yandex music", "yandexmusic"] {
                out.push(a.to_string());
            }
        }
        "discord" => {
            out.push("discord".to_string());
        }
        "snipping" | "ножницы" => {
            for a in ["ножницы", "snipping tool", "screensketch"] {
                out.push(a.to_string());
            }
        }
        _ => {}
    }
}

/// Matches a pin target (e.g. bare exe name, WindowsApps alias, Squirrel Update.exe, UWP app,
/// or web fallback like `https://claude.ai`) against indexed installed apps (`state.installed_apps`),
/// returning the best reloadable icon source (`shell:AppsFolder\<AUMID>` or real `.lnk`/`.exe`).
fn find_matching_indexed_app_icon_source(
    target: &str,
    hints: &[PinIconLookupHint],
    installed_apps: &[IndexedApp],
) -> Option<String> {
    if installed_apps.is_empty() {
        return None;
    }

    let mut target_exes: Vec<String> = Vec::new();
    let mut target_aumids: Vec<String> = Vec::new();
    let mut exact_names: Vec<String> = Vec::new();
    let mut alias_tokens: Vec<String> = Vec::new();

    if let Some(exe) = extract_exe_basename_lower(target) {
        if exe != "update.exe" {
            target_exes.push(exe);
        }
    }
    let stem = extract_target_stem_lower(target);
    if !stem.is_empty() && stem != "update" {
        exact_names.push(stem.clone());
        expand_app_aliases(&stem, &mut alias_tokens);
    }

    // If target path contains parent app folder name (e.g. `...\Discord\Update.exe` or
    // `...\SparkDesktop\SparkDesktop.exe`), capture that folder name as an extra signal.
    let norm_target = target.trim().trim_matches('"').replace('/', "\\");
    if let Some(parent_name) = std::path::Path::new(&norm_target)
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_lowercase())
    {
        if !matches!(
            parent_name.as_str(),
            "" | "application" | "bin" | "64bit" | "windowsapps" | "system32" | "windows" | "programs"
        ) {
            exact_names.push(parent_name.clone());
            expand_app_aliases(&parent_name, &mut alias_tokens);
        }
    }

    for h in hints {
        if let Some(ref a) = h.match_aumid {
            let clean = a.trim().to_lowercase();
            if !clean.is_empty() {
                target_aumids.push(clean);
            }
        }
        if let Some(ref e) = h.match_exe {
            let clean = e.trim().to_lowercase();
            if !clean.is_empty() && clean != "update.exe" {
                target_exes.push(clean.clone());
                let estem = clean.strip_suffix(".exe").unwrap_or(&clean);
                expand_app_aliases(estem, &mut alias_tokens);
            }
        }
        let title_low = h.title.trim().to_lowercase();
        if !title_low.is_empty() {
            exact_names.push(title_low.clone());
            expand_app_aliases(&title_low, &mut alias_tokens);
        }
        let ik = h.icon_key.trim().to_lowercase();
        if is_brand_icon_key(&ik) {
            exact_names.push(ik.clone());
            expand_app_aliases(&ik, &mut alias_tokens);
        }
    }

    let wants_music = exact_names
        .iter()
        .chain(alias_tokens.iter())
        .any(|t| t.contains("музык") || t.contains("music") || t == "ymusic");
    let wants_yandex_browser = !wants_music
        && (target_exes.iter().any(|e| e == "browser.exe")
            || exact_names
                .iter()
                .chain(alias_tokens.iter())
                .any(|t| t.contains("yandex") || t.contains("яндекс")));

    let mut best_score: i32 = 0;
    let mut best_source: Option<String> = None;

    for app in installed_apps {
        let app_name_low = app.name.trim().to_lowercase();
        let app_aumid_low = app
            .aumid
            .as_deref()
            .map(|s| s.trim().to_lowercase())
            .unwrap_or_default();
        let app_exe_base = extract_exe_basename_lower(&app.target);
        let app_target_stem = extract_target_stem_lower(&app.target);

        let app_is_music =
            app_name_low.contains("музык") || app_name_low.contains("music") || app_target_stem.contains("music");
        if wants_yandex_browser && app_is_music {
            continue;
        }
        if wants_music && !app_is_music && (app_name_low.contains("yandex") || app_name_low.contains("яндекс")) {
            continue;
        }

        let mut score: i32 = 0;

        // 1. Exact AUMID match
        if !app_aumid_low.is_empty() && target_aumids.iter().any(|a| a == &app_aumid_low) {
            score = score.max(120);
        }

        // 2. Exact .exe filename match (ignoring generic launcher stubs like update.exe)
        if let Some(ref app_exe) = app_exe_base {
            if app_exe != "update.exe" && target_exes.iter().any(|e| e == app_exe) {
                score = score.max(100);
            }
        }

        // 3. Exact display name match
        if exact_names.iter().any(|n| n == &app_name_low)
            || alias_tokens.iter().any(|a| a == &app_name_low)
        {
            score = score.max(92);
        }

        // 4. Strong AUMID package token match (e.g. Microsoft.WindowsTerminal, Claude, Readdle.Spark)
        if !app_aumid_low.is_empty() {
            for tok in alias_tokens.iter().chain(exact_names.iter()) {
                if tok.len() >= 4 && !tok.contains(' ') && app_aumid_low.contains(tok.as_str()) {
                    score = score.max(85);
                }
            }
        }

        // 5. Prefix / word-level match on display name or target stem
        for tok in alias_tokens.iter().chain(exact_names.iter()) {
            if tok.len() < 3 {
                continue;
            }
            if app_name_low == *tok
                || app_name_low.starts_with(&format!("{tok} "))
                || app_name_low.ends_with(&format!(" {tok}"))
                || app_target_stem == *tok
            {
                score = score.max(76);
            } else if tok.len() >= 5
                && (app_name_low.contains(tok.as_str()) || app_target_stem.contains(tok.as_str()))
            {
                score = score.max(68);
            }
        }

        if score < 65 {
            continue;
        }
        // Slight tie-breaker favoring packaged UWP apps (`shell:AppsFolder\<aumid>`) for crisp 96px tiles
        if app.aumid.is_some() {
            score += 2;
        }
        if score > best_score {
            best_score = score;
            best_source = if let Some(ref aumid) = app.aumid {
                if aumid.to_ascii_lowercase().starts_with("shell:appsfolder\\") {
                    Some(aumid.clone())
                } else {
                    Some(format!("shell:AppsFolder\\{aumid}"))
                }
            } else if !app.target.trim().is_empty() {
                Some(app.target.clone())
            } else {
                None
            };
        }
    }

    best_source
}

fn find_matching_running_group_icon_source(
    target: &str,
    hints: &[PinIconLookupHint],
    groups: &[AppWindowGroup],
) -> Option<String> {
    let mut want_exes: Vec<String> = Vec::new();
    if let Some(exe) = extract_exe_basename_lower(target) {
        if exe != "update.exe" {
            want_exes.push(exe);
        }
    }
    for h in hints {
        if let Some(ref e) = h.match_exe {
            let low = e.trim().to_lowercase();
            if !low.is_empty() && low != "update.exe" {
                want_exes.push(low);
            }
        }
    }
    for g in groups {
        if let Some(ref aumid) = g.aumid {
            if hints.iter().any(|h| {
                h.match_aumid
                    .as_deref()
                    .is_some_and(|ma| ma.eq_ignore_ascii_case(aumid))
            }) {
                return Some(format!("shell:AppsFolder\\{aumid}"));
            }
        }
        if let Some(g_exe) = extract_exe_basename_lower(&g.exe_path) {
            if want_exes.iter().any(|w| w == &g_exe) {
                if let Some(ref aumid) = g.aumid {
                    return Some(format!("shell:AppsFolder\\{aumid}"));
                }
                if !g.exe_path.trim().is_empty() {
                    return Some(g.exe_path.clone());
                }
            }
        }
    }
    None
}

fn icon_cache_key_for_source(src: &str) -> String {
    let low = src.trim().to_ascii_lowercase();
    if low.starts_with("shell:appsfolder\\") {
        icon_cache::aumid_key(src)
    } else if low.starts_with("ms-settings:") {
        icon_cache::aumid_key(windows_tracker::WINDOWS_SETTINGS_AUMID)
    } else {
        icon_cache::path_icon_key(src)
    }
}

#[tauri::command]
async fn resolve_pin_icons(
    app: AppHandle,
    targets: Vec<String>,
) -> Result<HashMap<String, String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut out = HashMap::new();
        let mut seen = std::collections::HashSet::new();
        let mut new_sources = Vec::new();
        let mut needs_index_lookup: Vec<(String, bool)> = Vec::new();

        for raw in targets {
            let trimmed = raw.trim();
            if trimmed.is_empty() || !seen.insert(trimmed.to_string()) {
                continue;
            }
            let low = trimmed.to_ascii_lowercase();
            let is_winapps_alias = windows_tracker::is_windows_apps_execution_alias(trimmed);
            let is_ms_settings = low.starts_with("ms-settings:");
            let is_uri_scheme = trimmed.contains("://")
                || (low.starts_with("ms-") && !is_ms_settings)
                || low.starts_with("mailto:");

            // Prefer UWP / installed_apps match FIRST for 0-byte WindowsApps aliases (e.g. wt.exe)
            // and URL fallbacks (e.g. https://claude.ai when Claude Desktop is installed) so they
            // never get stuck with a blank/missing icon.
            if is_winapps_alias || is_uri_scheme {
                needs_index_lookup.push((trimmed.to_string(), is_winapps_alias));
                continue;
            }

            if let Some(uri) =
                windows_tracker::extract_icon_for_path_cached(trimmed, &state.icon_cache)
            {
                let key = icon_cache_key_for_source(trimmed);
                let registered_src = if is_ms_settings {
                    windows_tracker::WINDOWS_SETTINGS_AUMID.to_string()
                } else {
                    trimmed.to_string()
                };
                new_sources.push((key, registered_src));
                out.insert(trimmed.to_string(), uri);
            } else {
                needs_index_lookup.push((trimmed.to_string(), false));
            }
        }

        if !needs_index_lookup.is_empty() {
            // If startup background app indexing is still running and installed_apps is empty,
            // wait briefly (on this blocking worker thread) so UWP/Squirrel/bare pins resolve on first paint.
            if lock_unpoisoned(&state.installed_apps).is_empty() {
                for _ in 0..30 {
                    if !lock_unpoisoned(&state.installed_apps).is_empty()
                        || !state.index_refresh_running.load(Ordering::Acquire)
                    {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }

            let apps_snap = lock_unpoisoned(&state.installed_apps).clone();
            let cfg_snap = lock_unpoisoned(&state.config).clone();
            let groups_snap = lock_unpoisoned(&state.last_window_groups).clone();

            for (trimmed, is_winapps_alias) in needs_index_lookup {
                let hints = collect_pin_hints_for_target(&cfg_snap, &trimmed);
                let matched_source =
                    find_matching_indexed_app_icon_source(&trimmed, &hints, &apps_snap)
                        .or_else(|| {
                            find_matching_running_group_icon_source(&trimmed, &hints, &groups_snap)
                        });

                if let Some(src) = matched_source {
                    if let Some(uri) =
                        windows_tracker::extract_icon_for_path_cached(&src, &state.icon_cache)
                    {
                        let key = icon_cache_key_for_source(&src);
                        new_sources.push((key, src));
                        out.insert(trimmed, uri);
                        continue;
                    }
                }

                // Last-resort direct extraction for WindowsApps alias if no indexed UWP match existed
                if is_winapps_alias {
                    if let Some(uri) =
                        windows_tracker::extract_icon_for_path_cached(&trimmed, &state.icon_cache)
                    {
                        let key = icon_cache_key_for_source(&trimmed);
                        new_sources.push((key, trimmed.clone()));
                        out.insert(trimmed, uri);
                    }
                }
            }
        }

        state.register_icon_sources(new_sources);
        out
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn get_jump_list(
    app: AppHandle,
    exe_path: String,
    aumid: Option<String>,
) -> Result<Vec<JumpListItem>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let items = windows_tracker::get_jump_list(&exe_path, aumid.as_deref());
        let key = jump_list_cache_key(&exe_path, aumid.as_deref());
        let st = app.state::<AppState>();
        let mut cache = lock_unpoisoned(&st.jump_list_cache);
        if cache.len() >= MAX_JUMP_LIST_CACHE_ENTRIES && !cache.contains_key(&key) {
            cache.clear();
        }
        cache.insert(key, items.clone());
        items
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn get_window_thumbnail(hwnd: isize) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let thumb = windows_tracker::capture_window_thumbnail(hwnd, 440, 260);
        if let Some(ref data_url) = thumb {
            dwm_thumbs::cache_fallback_thumbnail(hwnd, data_url);
        }
        thumb
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn focus_window(app: AppHandle, hwnd: isize, toggle_minimize: bool) -> Result<(), String> {
    // Clicking any taskbar app while Start Menu, an interactive Flyout, or the Clipboard HUD is
    // open (or was just dismissed on WM_LBUTTONDOWN of this same click) must focus that app —
    // NEVER falsely minimize the app underneath!
    const MODAL_CLICK_DISMISS_GRACE_MS: u64 = 500;
    let now_ms = monotonic_ms();
    let shell_modal_blocking_minimize = {
        let st = app.state::<AppState>();
        let clip_dismissed_at = st.clipboard_dismissed_at_ms.load(Ordering::Acquire);
        let clip_just_dismissed =
            clip_dismissed_at > 0 && now_ms.saturating_sub(clip_dismissed_at) <= MODAL_CLICK_DISMISS_GRACE_MS;
        let coord = lock_unpoisoned(&st.coordinator);
        coord.is_start_open()
            || coord
                .active_flyout()
                .is_some_and(|f| f != coordinator::FlyoutKind::Preview)
            || coord.was_non_preview_modal_dismissed_within(now_ms, MODAL_CLICK_DISMISS_GRACE_MS)
            || coord.is_window_visible("clipboard")
            || clip_just_dismissed
    };
    let effective_toggle = toggle_minimize && !shell_modal_blocking_minimize;

    if let Some(own) = windows_tracker::lookup_own_desktop_window(hwnd) {
        // Own-process desktop windows (`explorer`, `task_manager`) live on the main GUI thread:
        // close preview/Start/Flyout BEFORE focusing or minimizing so SW_HIDE never steals focus
        // after activation (`145ff4bb`), and execute synchronously on the main thread so
        // `ShowWindow(SW_MINIMIZE)` and `backdrop::set_visible` never race with `ShowWindowAsync`.
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            let should_min =
                windows_tracker::should_minimize_on_taskbar_toggle(hwnd, effective_toggle);
            h.state::<AppState>()
                .overlay_prev_fg
                .store(0, Ordering::Release);
            close_start_and_flyout_immediate(&h);
            if should_min {
                windows_tracker::clear_last_desktop_foreground_if(hwnd);
                win_shell::minimize_window(hwnd);
                backdrop::set_visible(&own.label, false);
            } else {
                let (aot, coord_max) = {
                    let st = h.state::<AppState>();
                    let coord = lock_unpoisoned(&st.coordinator);
                    let ws = coord.shell_window_state(&own.label);
                    (
                        ws.as_ref().is_some_and(|s| s.always_on_top),
                        ws.as_ref().is_some_and(|s| s.maximized),
                    )
                };
                win_shell::bring_desktop_window_over_fullscreen(hwnd, aot);
                windows_tracker::record_window_mru(hwnd);
                let maximized = coord_max || win_shell::is_window_zoomed(hwnd);
                if let Some(rect) = win_shell::get_desktop_visible_pixel_rect(hwnd) {
                    let sf = win_shell::monitor_work_area_for_hwnd(hwnd)
                        .map(|m| {
                            coordinator::compute_effective_scale(
                                m.dpi,
                                win_shell::windows_text_scale_factor(),
                            )
                        })
                        .unwrap_or_else(|| scale_factor(&h));
                    sync_shell_window_backdrop(&h, &own.label, hwnd, rect, sf, true, maximized);
                    backdrop::sync_z_order(&own.label, hwnd);
                } else {
                    backdrop::set_visible(&own.label, true);
                    backdrop::sync_z_order(&own.label, hwnd);
                }
            }
            let _ = reevaluate_fullscreen(&h, None);
        });
        return Ok(());
    }

    // Close preview / Start / Flyout BEFORE calling `focus_or_toggle_window_ex` (`145ff4bb`):
    // grant `AllowSetForegroundWindow` while our Start/Flyout still holds the foreground lock so
    // the target app activates cleanly on Click 1 instead of racing with post-focus `SW_HIDE`.
    let has_shell_overlay = {
        let st = app.state::<AppState>();
        let coord = lock_unpoisoned(&st.coordinator);
        coord.is_start_open() || coord.active_flyout().is_some()
    };
    if has_shell_overlay {
        let (closed_tx, closed_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let h_pre = app.clone();
        if app
            .run_on_main_thread(move || {
                unsafe {
                    let mut target_pid = 0u32;
                    let target_h = windows::Win32::Foundation::HWND(hwnd as *mut _);
                    if windows::Win32::UI::WindowsAndMessaging::IsWindow(target_h).as_bool() {
                        windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(
                            target_h,
                            Some(&mut target_pid),
                        );
                    }
                    if target_pid != 0 {
                        let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                            target_pid,
                        );
                    }
                    let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                        windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
                    );
                }
                h_pre
                    .state::<AppState>()
                    .overlay_prev_fg
                    .store(0, Ordering::Release);
                close_start_and_flyout_immediate(&h_pre);
                let _ = closed_tx.send(());
            })
            .is_ok()
        {
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let _ = closed_rx.recv_timeout(std::time::Duration::from_millis(250));
            })
            .await;
        }
    }

    let helper_for_focus = Arc::clone(&app.state::<AppState>().helper);
    tauri::async_runtime::spawn_blocking(move || {
        let outcome = windows_tracker::focus_or_toggle_window_ex(
            hwnd,
            effective_toggle,
            Some(&|target_hwnd| helper_for_focus.focus_window(target_hwnd).is_ok()),
        );
        if outcome == windows_tracker::FocusWindowOutcome::Activated {
            windows_tracker::record_window_mru(hwnd);
        }
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?;
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let _ = reevaluate_fullscreen(&h, None);
    });
    Ok(())
}

#[tauri::command]
fn close_window_hwnd(app: AppHandle, hwnd: isize) {
    // Own-window lifecycle protection (AD-9 §2): closing a PrismBar desktop window from
    // taskbar preview/context menu hides it via WindowCoordinator instead of sending WM_CLOSE.
    if let Some(own) = windows_tracker::lookup_own_desktop_window(hwnd) {
        let h = app.clone();
        let label = own.label;
        let _ = app.run_on_main_thread(move || {
            let _ = hide_shell_window_internal(&h, &label);
        });
        return;
    }
    if windows_tracker::is_own_process_hwnd(hwnd) {
        return;
    }
    windows_tracker::close_window(hwnd);
}

#[tauri::command]
async fn snap_window(app: AppHandle, hwnd: isize, zone: String) -> Result<(), String> {
    if let Some(own) = windows_tracker::lookup_own_desktop_window(hwnd) {
        let zone_low = zone.trim().to_ascii_lowercase();
        if zone_low == "maximize" || zone_low == "restore" {
            let want_max = zone_low == "maximize";
            let h = app.clone();
            let label = own.label;
            let _ = app.run_on_main_thread(move || {
                let _ = apply_desktop_maximize_state(&h, &label, want_max);
            });
            return Ok(());
        }
        let label_for_snap = own.label.clone();
        let res = tauri::async_runtime::spawn_blocking(move || {
            windows_tracker::snap_window(hwnd, &zone)
        })
        .await
        .map_err(|e| format!("task join error: {e}"))?;
        if res.is_ok() {
            let h = app.clone();
            let _ = app.run_on_main_thread(move || {
                let st = h.state::<AppState>();
                {
                    let mut coord = lock_unpoisoned(&st.coordinator);
                    let _ = coord.set_shell_window_maximized(&label_for_snap, false, None);
                }
                if let Some(rect) = win_shell::get_window_pixel_rect(hwnd) {
                    let sf = win_shell::monitor_work_area_for_hwnd(hwnd)
                        .map(|m| {
                            (m.dpi.max(96) as f64 / 96.0)
                                * win_shell::windows_text_scale_factor().clamp(1.0, 2.25)
                        })
                        .unwrap_or_else(|| scale_factor(&h));
                    sync_shell_window_backdrop(&h, &label_for_snap, hwnd, rect, sf, true, false);
                    backdrop::sync_z_order(&label_for_snap, hwnd);
                }
                persist_desktop_window_bounds(&h, &label_for_snap);
                let _ = emit_shell_window_state(&h, &st, &label_for_snap);
            });
        }
        return res;
    }
    tauri::async_runtime::spawn_blocking(move || windows_tracker::snap_window(hwnd, &zone))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn toggle_window_topmost(app: AppHandle, hwnd: isize) -> Result<bool, String> {
    if let Some(own) = windows_tracker::lookup_own_desktop_window(hwnd) {
        let next_aot = {
            let st = app.state::<AppState>();
            let cur = lock_unpoisoned(&st.coordinator)
                .shell_window_state(&own.label)
                .is_some_and(|s| s.always_on_top);
            !cur
        };
        let h = app.clone();
        let label = own.label;
        let _ = app.run_on_main_thread(move || {
            let _ = apply_desktop_always_on_top(&h, &label, next_aot);
        });
        return Ok(next_aot);
    }
    tauri::async_runtime::spawn_blocking(move || windows_tracker::toggle_window_topmost(hwnd))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn minimize_other_windows(keep_hwnd: isize) -> Result<u32, String> {
    tauri::async_runtime::spawn_blocking(move || {
        windows_tracker::minimize_other_windows(keep_hwnd)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

fn hide_visible_own_desktop_windows(app: &AppHandle) {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let labels = lock_unpoisoned(&h.state::<AppState>().coordinator)
            .visible_desktop_window_labels();
        for lbl in labels {
            let _ = hide_shell_window_internal(&h, &lbl);
        }
    });
}

#[tauri::command]
async fn kill_process_pid(app: AppHandle, pid: u32) -> Result<(), String> {
    let own_pid = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
    if pid == own_pid {
        hide_visible_own_desktop_windows(&app);
        return Ok(());
    }
    tauri::async_runtime::spawn_blocking(move || windows_tracker::terminate_process_by_pid(pid))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn kill_process_group(app: AppHandle, pids: Vec<u32>) -> Result<(), String> {
    let own_pid = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
    let mut external_pids = Vec::with_capacity(pids.len());
    let mut matched_own = false;
    for pid in pids {
        if pid == own_pid {
            matched_own = true;
        } else {
            external_pids.push(pid);
        }
    }
    if matched_own {
        hide_visible_own_desktop_windows(&app);
    }
    if external_pids.is_empty() {
        return Ok(());
    }
    tauri::async_runtime::spawn_blocking(move || telemetry::kill_process_group(&external_pids))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn launch_item(
    app: AppHandle,
    target: String,
    args: Option<String>,
    as_admin: bool,
    close_start: bool,
) -> Result<(), String> {
    win_shell::allow_set_foreground_any();
    let low_target = target.trim().to_ascii_lowercase();
    if low_target == "explorer.exe"
        || low_target.ends_with("\\explorer.exe")
        || low_target.ends_with("/explorer.exe")
    {
        win_shell::mark_native_explorer_bypass();
    }
    app.state::<AppState>()
        .overlay_prev_fg
        .store(0, Ordering::Release);
    let launch_res = tauri::async_runtime::spawn_blocking(move || {
        windows_tracker::launch_target_with_args(&target, args.as_deref(), as_admin)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?;
    if close_start {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = reevaluate_fullscreen(&h, None);
            close_start_and_flyout(&h, true, true);
        });
    }
    launch_res
}

#[tauri::command]
async fn launch_new_window(
    app: AppHandle,
    exe_path: String,
    args: Option<String>,
    close_start: Option<bool>,
) -> Result<(), String> {
    let low_exe = exe_path.trim().to_ascii_lowercase();
    let is_explorer_exe = low_exe == "explorer.exe"
        || low_exe == "prismbar:explorer"
        || low_exe.ends_with("\\explorer.exe")
        || low_exe.ends_with("/explorer.exe");
    if is_explorer_exe {
        let win_e_on = lock_unpoisoned(&app.state::<AppState>().config).hotkeys.win_e;
        if win_e_on {
            open_new_explorer_window(app, None, None).await?;
            return Ok(());
        }
        win_shell::mark_native_explorer_bypass();
    }
    app.state::<AppState>()
        .overlay_prev_fg
        .store(0, Ordering::Release);
    win_shell::allow_set_foreground_any();
    let launch_res = tauri::async_runtime::spawn_blocking(move || {
        windows_tracker::launch_new_window_instance(&exe_path, args.as_deref())
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?;
    let should_close_start = close_start.unwrap_or(false);
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let _ = reevaluate_fullscreen(&h, None);
        close_start_and_flyout(&h, should_close_start, true);
    });
    launch_res
}

#[tauri::command]
async fn launch_combo(app: AppHandle, targets: Vec<String>) -> Result<(), String> {
    let has_target = targets.iter().any(|t| !t.trim().is_empty());
    if has_target {
        app.state::<AppState>()
            .overlay_prev_fg
            .store(0, Ordering::Release);
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            close_start_and_flyout(&h, true, false);
        });
    }
    tauri::async_runtime::spawn_blocking(move || windows_tracker::launch_combo_targets(&targets))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

fn open_location_in_explorer_main_thread_verified(
    h: &AppHandle,
    handoff: PendingHandoff,
    close_shell_overlays: bool,
) -> Result<(isize, bool, bool), String> {
    if close_shell_overlays {
        close_start_and_flyout(h, true, true);
    }
    let target_label = resolve_active_explorer_label(h);
    {
        let st = h.state::<AppState>();
        lock_unpoisoned(&st.coordinator).queue_pending_handoff(target_label, handoff.clone());
    }
    let ws = show_shell_window_internal(h, target_label)?;
    let _ = h.emit_to(target_label, "explorer-open-location", &handoff);
    let hwnd = h
        .get_webview_window(target_label)
        .and_then(|w| win_hwnd(&w))
        .ok_or_else(|| "Окно Obsidian Explorer не имеет Win32 HWND".to_string())?;
    let fg_verified = if win_shell::is_desktop_window_visible_and_foreground(hwnd) {
        true
    } else {
        win_shell::bring_desktop_window_to_foreground_verified(hwnd, ws.always_on_top)
    };
    Ok((hwnd, ws.always_on_top, fg_verified))
}

fn open_location_in_explorer_main_thread(
    h: &AppHandle,
    handoff: PendingHandoff,
    close_shell_overlays: bool,
) -> Result<(), String> {
    open_location_in_explorer_main_thread_verified(h, handoff, close_shell_overlays).map(|_| ())
}

fn should_win_e_open_new_explorer_window(
    primary_visible: bool,
    primary_foreground: bool,
    secondary_foreground: bool,
) -> bool {
    primary_visible && (primary_foreground || secondary_foreground)
}

fn handle_win_e_open_explorer(app: &AppHandle) {
    let primary_visible = lock_unpoisoned(&app.state::<AppState>().coordinator)
        .is_window_visible("explorer");
    let primary_fg = app
        .get_webview_window("explorer")
        .and_then(|w| win_hwnd(&w))
        .is_some_and(win_shell::is_desktop_window_visible_and_foreground);
    let secondary_fg = coordinator::SECONDARY_EXPLORER_WINDOW_LABELS.iter().any(|&lbl| {
        app.get_webview_window(lbl)
            .and_then(|w| win_hwnd(&w))
            .is_some_and(win_shell::is_desktop_window_visible_and_foreground)
    });
    if should_win_e_open_new_explorer_window(primary_visible, primary_fg, secondary_fg) {
        let _ = open_new_explorer_window_main_thread(app, None);
    } else {
        let _ = show_shell_window_internal(app, "explorer");
    }
}

fn open_new_explorer_window_main_thread(
    app: &AppHandle,
    handoff: Option<PendingHandoff>,
) -> Result<String, String> {
    close_start_and_flyout(app, true, true);
    let st = app.state::<AppState>();
    let primary_visible = lock_unpoisoned(&st.coordinator).is_window_visible("explorer");
    if !primary_visible {
        if let Some(ref ho) = handoff {
            lock_unpoisoned(&st.coordinator).queue_pending_handoff("explorer", ho.clone());
        }
        show_shell_window_internal(app, "explorer")?;
        if let Some(ref ho) = handoff {
            let _ = app.emit_to("explorer", "explorer-open-location", ho);
        }
        return Ok("explorer".to_string());
    }

    let Some(slot) = coordinator::SECONDARY_EXPLORER_WINDOW_LABELS
        .iter()
        .copied()
        .find(|&lbl| app.get_webview_window(lbl).is_none())
    else {
        // All 8 slots active -> bring primary Explorer to front and open path as a tab there
        if let Some(ho) = handoff {
            open_location_in_explorer_main_thread(app, ho, false)?;
        } else {
            let _ = show_shell_window_internal(app, "explorer");
        }
        return Ok("explorer".to_string());
    };

    let url = format!("index.html?view=explorer&label={slot}");
    let win = tauri::WebviewWindowBuilder::new(app, slot, tauri::WebviewUrl::App(url.into()))
        .title("Obsidian Explorer")
        .inner_size(1180.0, 760.0)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .visible(false)
        .focused(false)
        .skip_taskbar(false)
        .build()
        .map_err(|e| format!("Не удалось создать новое окно Obsidian Explorer: {e}"))?;

    let Some(hwnd) = win_hwnd(&win) else {
        let _ = win.destroy();
        return Err("Новое окно Obsidian Explorer не имеет Win32 HWND".to_string());
    };

    let monitors = current_monitors_for_host();
    let text_scale = win_shell::windows_text_scale_factor();
    let saved_primary = lock_unpoisoned(&st.config)
        .shell_windows
        .get("explorer")
        .cloned();
    let base_resolved = coordinator::resolve_desktop_window_bounds(
        saved_primary.as_ref(),
        desktop_window_default_size(slot),
        &monitors,
        text_scale,
    );
    let slot_idx = coordinator::SECONDARY_EXPLORER_WINDOW_LABELS
        .iter()
        .position(|&s| s == slot)
        .unwrap_or(0) as i32
        + 1;
    let step = (30.0 * base_resolved.effective_scale).round() as i32;
    let mut rect = base_resolved.rect_px;
    let mon = win_shell::monitor_work_area_for_hwnd(hwnd)
        .unwrap_or_else(|| active_monitor_for_overlay(&monitors));
    let wa = mon.work_area;
    let w = rect.width().min(wa.width().max(320));
    let h_px = rect.height().min(wa.height().max(240));
    let max_left = (wa.right - w).max(wa.left);
    let max_top = (wa.bottom - h_px).max(wa.top);
    let offset_left = (rect.left + step * slot_idx).clamp(wa.left, max_left);
    let offset_top = (rect.top + step * slot_idx).clamp(wa.top, max_top);
    rect = PixelRect::new(offset_left, offset_top, offset_left + w, offset_top + h_px);

    win_shell::style_desktop_window(hwnd, slot, false);
    windows_tracker::register_own_desktop_window(
        hwnd,
        slot,
        desktop_window_group_key(slot),
        desktop_window_display_name(slot),
    );
    win_shell::set_window_bounds_atomic(hwnd, rect.left, rect.top, rect.width(), rect.height(), false);
    win_shell::set_desktop_window_topmost(hwnd, false);

    {
        let mut coord = lock_unpoisoned(&st.coordinator);
        let _ = coord.show_shell_window(slot);
        let _ = coord.set_shell_window_always_on_top(slot, false);
        let _ = coord.set_shell_window_maximized(slot, false, Some(rect));
        if let Some(ho) = handoff {
            coord.queue_pending_handoff(slot, ho);
        }
    }
    st.explorer_services.resume();

    sync_shell_window_backdrop(app, slot, hwnd, rect, base_resolved.effective_scale, false, false);
    backdrop::set_topmost(slot, hwnd, false);
    set_webview_memory_low(&win, false);
    let latest_theme = st.current_theme_snapshot();
    let _ = app.emit_to(slot, "theme-updated", &latest_theme);
    let _ = app.emit_to(
        slot,
        "window-visibility",
        WindowVisibilityEvent {
            label: slot.to_string(),
            visible: true,
        },
    );
    let _ = emit_shell_window_state(app, &st, slot);

    let h_close = app.clone();
    win.on_window_event(move |ev| match ev {
        tauri::WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            let h = h_close.clone();
            let _ = h_close.run_on_main_thread(move || {
                let _ = hide_shell_window_internal(&h, slot);
            });
        }
        tauri::WindowEvent::Focused(true) => {
            windows_tracker::record_window_mru(hwnd);
        }
        _ => {}
    });

    win_shell::set_desktop_window_visible(hwnd, true, false);
    backdrop::set_visible(slot, true);
    backdrop::sync_z_order(slot, hwnd);
    let _ = win.set_focus();
    windows_tracker::record_window_mru(hwnd);
    Ok(slot.to_string())
}

#[tauri::command]
async fn open_new_explorer_window(
    app: AppHandle,
    path: Option<String>,
    select_file: Option<String>,
) -> Result<String, String> {
    let open_req_id = {
        let st = app.state::<AppState>();
        let seq = st.explorer_handoff_seq.fetch_add(1, Ordering::Relaxed);
        format!("open-{seq}")
    };
    let handoff = if let Some(raw_path) = path.filter(|p| !p.trim().is_empty()) {
        let trimmed = raw_path.trim().to_string();
        if trimmed.to_ascii_lowercase().starts_with("explorer://")
            || trimmed.to_ascii_lowercase().starts_with("tag:")
        {
            Some(PendingHandoff::OpenLocation {
                path: trimmed,
                select_file: None,
                request_id: Some(open_req_id),
            })
        } else {
            let (resolved_dir, resolved_select) = tauri::async_runtime::spawn_blocking(move || {
                file_explorer::resolve_open_location_target(&trimmed, select_file.as_deref())
            })
            .await
            .map_err(|e| format!("task join error: {e}"))??;
            Some(PendingHandoff::OpenLocation {
                path: resolved_dir,
                select_file: resolved_select,
                request_id: Some(open_req_id),
            })
        }
    } else {
        None
    };

    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<String, String>>(1);
    let h = app.clone();
    app.run_on_main_thread(move || {
        let res = open_new_explorer_window_main_thread(&h, handoff);
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Не удалось переключиться в главный поток: {e}"))?;

    tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(std::time::Duration::from_secs(4))
            .map_err(|_| "Не удалось открыть новое окно Obsidian Explorer".to_string())?
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn open_location(
    app: AppHandle,
    path: String,
    select_file: Option<String>,
) -> Result<(), String> {
    let open_req_id = {
        let st = app.state::<AppState>();
        let seq = st.explorer_handoff_seq.fetch_add(1, Ordering::Relaxed);
        format!("open-{seq}")
    };
    let trimmed = path.trim().to_string();
    let handoff = if trimmed.to_ascii_lowercase().starts_with("explorer://")
        || trimmed.to_ascii_lowercase().starts_with("tag:")
    {
        PendingHandoff::OpenLocation {
            path: trimmed,
            select_file: None,
            request_id: Some(open_req_id),
        }
    } else {
        let (resolved_dir, resolved_select) = tauri::async_runtime::spawn_blocking(move || {
            file_explorer::resolve_open_location_target(&trimmed, select_file.as_deref())
        })
        .await
        .map_err(|e| format!("task join error: {e}"))??;

        PendingHandoff::OpenLocation {
            path: resolved_dir,
            select_file: resolved_select,
            request_id: Some(open_req_id),
        }
    };

    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    let h = app.clone();
    app.run_on_main_thread(move || {
        let res = open_location_in_explorer_main_thread(&h, handoff, true);
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Не удалось переключиться в главный поток: {e}"))?;

    tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .map_err(|_| "Не удалось открыть Obsidian Explorer".to_string())?
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn open_terminal_at(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || windows_tracker::open_in_terminal(&path))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn get_installed_apps(state: State<AppState>) -> Vec<IndexedApp> {
    lock_unpoisoned(&state.installed_apps).clone()
}

#[tauri::command]
fn get_indexed_files(state: State<AppState>) -> Vec<IndexedFile> {
    lock_unpoisoned(&state.indexed_files).clone()
}

#[tauri::command]
async fn search_user_paths(
    query: String,
    limit: Option<usize>,
) -> Result<Vec<IndexedFile>, String> {
    let lim = limit.unwrap_or(30).clamp(1, 100);
    tauri::async_runtime::spawn_blocking(move || apps_indexer::search_user_paths(&query, lim))
        .await
        .map_err(|e| format!("task join error: {e}"))
}

fn normalize_game_frecency_target(raw: &str) -> String {
    let low = raw.trim().to_ascii_lowercase();
    let stripped = low.strip_prefix("target:").unwrap_or(&low);
    stripped.replace('\\', "/")
}

#[tauri::command]
fn get_steam_games(state: State<AppState>) -> Vec<SteamGame> {
    let mut games = lock_unpoisoned(&state.steam_games).clone();
    let frecency = lock_unpoisoned(&state.config).frecency.clone();
    if !frecency.is_empty() {
        let lower_frecency: std::collections::HashMap<String, u64> = frecency
            .iter()
            .fold(std::collections::HashMap::new(), |mut acc, (k, v)| {
                let kl = k.trim().to_ascii_lowercase();
                acc.entry(kl.clone())
                    .and_modify(|ms| *ms = (*ms).max(v.last_used_ms))
                    .or_insert(v.last_used_ms);
                let norm = normalize_game_frecency_target(&kl);
                if !norm.is_empty() && norm != kl {
                    acc.entry(norm)
                        .and_modify(|ms| *ms = (*ms).max(v.last_used_ms))
                        .or_insert(v.last_used_ms);
                }
                acc
            });
        for g in &mut games {
            let key_id = format!("game:{}", g.app_id.trim().to_ascii_lowercase());
            let key_target = g.target.trim().to_ascii_lowercase();
            let norm_target = normalize_game_frecency_target(&g.target);
            let mut best_ms = 0u64;
            if let Some(&ms) = lower_frecency.get(&key_id) {
                best_ms = best_ms.max(ms);
            }
            if let Some(&ms) = lower_frecency.get(&key_target) {
                best_ms = best_ms.max(ms);
            }
            if let Some(&ms) = lower_frecency.get(&norm_target) {
                best_ms = best_ms.max(ms);
            }
            if best_ms > 0 {
                g.last_played = g.last_played.max(best_ms / 1000);
            }
        }
        apps_indexer::sort_games_by_recent(&mut games);
    }
    games
}

#[tauri::command]
async fn load_game_cover(cover_path: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || apps_indexer::load_game_cover_data(&cover_path))
        .await
        .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn refresh_indexes(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        run_background_index_refresh(&app);
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn add_pin(
    app: AppHandle,
    space: String,
    mut item: PinItem,
) -> Result<TestBarConfig, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let force_combo = config::should_force_combo(&space, &item.kind);
        config::normalize_pin(&mut item, force_combo);

        // Resolve icon into unified IconCache & register icon_sources; NEVER store inline base64 icon_data in config.json!
        let target_trimmed = item.target.trim().to_string();
        if (item.kind == "app" || item.kind == "file") && !target_trimmed.is_empty() {
            let low = target_trimmed.to_ascii_lowercase();
            let is_ms_settings = low.starts_with("ms-settings:");
            let is_resolvable = target_trimmed.contains(":\\")
                || target_trimmed.starts_with("\\\\")
                || low.starts_with("shell:appsfolder\\")
                || is_ms_settings;
            if is_resolvable {
                let key = icon_cache_key_for_source(&target_trimmed);
                if windows_tracker::extract_icon_for_path_cached(&target_trimmed, &state.icon_cache)
                    .is_some()
                {
                    let source_to_register = if is_ms_settings {
                        windows_tracker::WINDOWS_SETTINGS_AUMID.to_string()
                    } else {
                        target_trimmed
                    };
                    state.register_icon_sources(vec![(key.clone(), source_to_register)]);
                    if item.icon_key.trim().is_empty()
                        || item.icon_key == "app"
                        || item.icon_key == "file"
                        || item.icon_key == "settings"
                    {
                        item.icon_key = key;
                    }
                }
            }
        }
        if item.custom_icon.as_deref() != Some("custom_image") {
            item.icon_data = None;
        } else {
            item.icon_data = item
                .icon_data
                .as_deref()
                .and_then(config::sanitize_custom_icon_data);
        }

        let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
            config::add_pin_to_space(cfg, &space, item)
        })?;
        Ok(updated)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn update_pin(
    app: AppHandle,
    state: State<AppState>,
    space: String,
    pin_id: String,
    title: Option<String>,
    target: Option<String>,
    args: Option<String>,
    alt_action: Option<String>,
    alt_label: Option<String>,
    custom_icon: PatchArg<String>,
    custom_color: PatchArg<String>,
    icon_data: PatchArg<String>,
    tile_size: PatchArg<String>,
    section: PatchArg<String>,
    run_as_admin: Option<bool>,
) -> Result<TestBarConfig, String> {
    let custom_icon_opt = custom_icon.into_double_option();
    let custom_color_opt = custom_color.into_double_option();
    let icon_data_opt = icon_data.into_double_option();
    let tile_size_opt = tile_size.into_double_option();
    let section_opt = section.into_double_option();
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::update_pin_v2(
            cfg,
            &space,
            &pin_id,
            title.clone(),
            target.clone(),
            args.clone(),
            alt_action.clone(),
            alt_label.clone(),
            custom_icon_opt.clone(),
            custom_color_opt.clone(),
            icon_data_opt.clone(),
            tile_size_opt.clone(),
            section_opt.clone(),
            run_as_admin,
        ) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn remove_pin(
    app: AppHandle,
    state: State<AppState>,
    space: String,
    item_id: String,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::remove_pin_from_space(cfg, &space, &item_id)
    })?;
    Ok(updated)
}

#[tauri::command]
fn reorder_pins(
    app: AppHandle,
    state: State<AppState>,
    space: String,
    from_idx: usize,
    to_idx: usize,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::reorder_pins_in_space(cfg, &space, from_idx, to_idx)
    })?;
    Ok(updated)
}

#[tauri::command]
fn move_pin_in_space(
    app: AppHandle,
    state: State<AppState>,
    space: String,
    from_id: String,
    to_id: Option<String>,
    target_section: Option<String>,
) -> Result<TestBarConfig, String> {
    if let Some(ref sec) = target_section {
        config::validate_tile_section(sec)?;
    }
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::reorder_pins_by_id(
            cfg,
            &space,
            &from_id,
            to_id.as_deref(),
            target_section.as_deref(),
        )
    })?;
    Ok(updated)
}

fn sanitize_custom_space_accent(
    accent_hex: Option<&str>,
    accent_rgb: Option<&str>,
) -> (String, String) {
    config::sanitize_accent_hex_rgb(accent_hex, accent_rgb)
}

#[tauri::command]
fn add_custom_space(
    app: AppHandle,
    state: State<AppState>,
    name: String,
    accent_hex: Option<String>,
    accent_rgb: Option<String>,
    widget_preset: Option<String>,
) -> Result<TestBarConfig, String> {
    let clean = name.trim().to_string();
    if clean.is_empty() {
        return Err("Пустое название".to_string());
    }
    let preset = match widget_preset {
        Some(ref p) if !p.trim().is_empty() => config::validate_widget_preset(p)?.to_string(),
        _ => config::default_widget_preset(),
    };
    let (hex, rgb) = sanitize_custom_space_accent(accent_hex.as_deref(), accent_rgb.as_deref());
    let id = format!("custom-{}", now_ms());
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        cfg.custom_spaces.push(CustomSpace {
            id,
            name: clean,
            accent_hex: hex,
            accent_rgb: rgb,
            widget_preset: preset,
            items: vec![],
        });
        true
    })?;
    Ok(updated)
}

#[tauri::command]
fn update_custom_space(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    name: Option<String>,
    accent: Option<String>,
    accent_hex: Option<String>,
    accent_rgb: Option<String>,
    widget_preset: Option<String>,
) -> Result<TestBarConfig, String> {
    let eff_hex = accent_hex.or_else(|| {
        accent
            .as_deref()
            .map(str::trim)
            .filter(|a| a.starts_with('#'))
            .map(str::to_string)
    });
    let eff_rgb = accent_rgb.or_else(|| {
        accent
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty() && !a.starts_with('#'))
            .map(str::to_string)
    });
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::update_custom_space(
            cfg,
            &id,
            name.clone(),
            eff_hex.clone(),
            eff_rgb.clone(),
            widget_preset.clone(),
        ) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn delete_custom_space(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::delete_custom_space(cfg, &id)
    })?;
    Ok(updated)
}

#[tauri::command]
fn create_space(
    app: AppHandle,
    state: State<AppState>,
    name: String,
    template: Option<String>,
    accent_hex: Option<String>,
    accent_rgb: Option<String>,
    widgets: Option<Vec<String>>,
) -> Result<TestBarConfig, String> {
    let tpl = template.unwrap_or_else(|| "blank".to_string());
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::create_space_from_template(
            cfg,
            name.clone(),
            &tpl,
            accent_hex.clone(),
            accent_rgb.clone(),
            widgets.clone(),
        ) {
            Ok(_) => true,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn update_space(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    name: Option<String>,
    accent_hex: Option<String>,
    accent_rgb: Option<String>,
    layout_kind: Option<String>,
    show_hero_row: Option<bool>,
    widgets: Option<Vec<String>>,
    bottom_section_title: PatchArg<String>,
) -> Result<TestBarConfig, String> {
    let bottom_title_opt = bottom_section_title.into_double_option();
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::update_space_config(
            cfg,
            &id,
            name.clone(),
            accent_hex.clone(),
            accent_rgb.clone(),
            layout_kind.clone(),
            show_hero_row,
            widgets.clone(),
            bottom_title_opt.clone(),
        ) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn delete_space(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<TestBarConfig, String> {
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::delete_space_by_id(cfg, &id) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn reorder_spaces(
    app: AppHandle,
    state: State<AppState>,
    ordered_ids: Vec<String>,
) -> Result<TestBarConfig, String> {
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::reorder_spaces_by_ids(cfg, ordered_ids.clone()) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn set_space_widgets(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    widgets: Vec<String>,
) -> Result<TestBarConfig, String> {
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::set_space_widgets_by_id(cfg, &id, widgets.clone()) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn set_space_widget_layout(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    widgets: Vec<String>,
    header_widgets: Vec<SpaceHeaderWidget>,
) -> Result<TestBarConfig, String> {
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::set_space_widget_layout_in_config(
            cfg,
            &id,
            widgets.clone(),
            header_widgets.clone(),
        ) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn set_taskbar_widgets(
    app: AppHandle,
    state: State<AppState>,
    show_weather: Option<bool>,
    show_batteries: Option<bool>,
    show_telemetry: Option<bool>,
    left_widgets: Option<Vec<String>>,
    widgets_position: Option<String>,
    weather_city: Option<String>,
    weather_lat: PatchArg<f64>,
    weather_lon: PatchArg<f64>,
    weather_units: Option<String>,
) -> Result<TestBarConfig, String> {
    let lat_patch = weather_lat.into_double_option();
    let lon_patch = weather_lon.into_double_option();
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        let mut next = cfg.taskbar_widgets.clone();
        if let Some(ref lw) = left_widgets {
            match config::validate_taskbar_widget_list(lw) {
                Ok(clean) => {
                    next.left_widgets = clean;
                    config::sync_legacy_taskbar_booleans_from_left_widgets(&mut next);
                }
                Err(err) => {
                    inner_err = Some(err);
                    return false;
                }
            }
        } else {
            if let Some(v) = show_weather {
                next.show_weather = v;
                config::apply_taskbar_widget_boolean_to_left_widgets(
                    &mut next.left_widgets,
                    "weather",
                    v,
                );
            }
            if let Some(v) = show_batteries {
                next.show_batteries = v;
                config::apply_taskbar_widget_boolean_to_left_widgets(
                    &mut next.left_widgets,
                    "batteries",
                    v,
                );
            }
            if let Some(v) = show_telemetry {
                next.show_telemetry = v;
                config::apply_taskbar_widget_boolean_to_left_widgets(
                    &mut next.left_widgets,
                    "telemetry",
                    v,
                );
            }
        }
        if let Some(ref pos) = widgets_position {
            next.widgets_position = pos.clone();
        }
        if let Some(ref city) = weather_city {
            next.weather_city = city.clone();
        }
        if let Some(lat) = lat_patch {
            next.weather_lat = lat;
        }
        if let Some(lon) = lon_patch {
            next.weather_lon = lon;
        }
        if let Some(ref units) = weather_units {
            next.weather_units = units.clone();
        }
        match config::set_taskbar_widgets(cfg, next) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn add_game_combo(
    app: AppHandle,
    state: State<AppState>,
    name: String,
    subtitle: Option<String>,
    accent: Option<String>,
    steps: Vec<String>,
) -> Result<TestBarConfig, String> {
    let id = format!("combo-{}", now_ms());
    let sub = subtitle.unwrap_or_default();
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::add_game_combo(
            cfg,
            id.clone(),
            name.clone(),
            sub.clone(),
            accent.clone(),
            steps.clone(),
        ) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn update_game_combo(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    name: Option<String>,
    subtitle: Option<String>,
    accent: Option<String>,
    steps: Option<Vec<String>>,
) -> Result<TestBarConfig, String> {
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::update_game_combo(
            cfg,
            &id,
            name.clone(),
            subtitle.clone(),
            accent.clone(),
            steps.clone(),
        ) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn delete_game_combo(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::delete_game_combo(cfg, &id)
    })?;
    Ok(updated)
}

#[tauri::command]
fn add_featured_game(
    app: AppHandle,
    state: State<AppState>,
    mut item: config::FeaturedGameItem,
) -> Result<TestBarConfig, String> {
    if item.id.trim().is_empty() {
        item.id = format!("fgame-{}", now_ms());
    }
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::add_featured_game(cfg, item.clone()) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn update_featured_game(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    name: Option<String>,
    target: Option<String>,
    args: Option<String>,
    launcher: Option<String>,
    cover_path: Option<String>,
    cover_data: Option<String>,
    clear_cover: Option<bool>,
    accent_rgb: Option<String>,
) -> Result<TestBarConfig, String> {
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::update_featured_game(
            cfg,
            &id,
            name.clone(),
            target.clone(),
            args.clone(),
            launcher.clone(),
            cover_path.clone(),
            cover_data.clone(),
            clear_cover.unwrap_or(false),
            accent_rgb.clone(),
        ) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn remove_featured_game(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::remove_featured_game(cfg, &id)
    })?;
    Ok(updated)
}

#[tauri::command]
fn reorder_featured_games(
    app: AppHandle,
    state: State<AppState>,
    from_idx: usize,
    to_idx: usize,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::reorder_featured_games(cfg, from_idx, to_idx)
    })?;
    Ok(updated)
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PickedGameCover {
    cover_path: String,
    preview_data: String,
}

#[tauri::command]
async fn pick_game_cover_image(app: AppHandle) -> Result<Option<PickedGameCover>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _modal_guard = ModalPickerGuard::acquire(&state.coordinator);
        let picked = rfd::FileDialog::new()
            .set_title("Выбери обложку игры")
            .add_filter("Изображения", &["png", "jpg", "jpeg", "webp"])
            .pick_file();
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            refocus_start_if_open(&h, &h.state::<AppState>());
        });
        let Some(path) = picked else {
            return Ok(None);
        };
        let path_str = path.to_string_lossy().to_string();
        let preview_data = apps_indexer::load_game_cover_data(&path_str).ok_or_else(|| {
            "Не удалось загрузить обложку (поддерживаются PNG/JPG/WebP до 1.8 МБ)".to_string()
        })?;

        // Persist a local copy inside PrismBar's data dir so `config.json` stores only a tiny
        // `coverPath` string (never bloating config backups past the 4 MiB import limit).
        let raw_bytes = std::fs::read(&path)
            .map_err(|e| format!("Не удалось прочитать файл обложки: {e}"))?;
        let mut h_val: u64 = 0xcbf29ce484222325;
        for &b in &raw_bytes {
            h_val ^= b as u64;
            h_val = h_val.wrapping_mul(0x100000001b3);
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.trim().to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp"))
            .unwrap_or_else(|| "png".to_string());
        let covers_dir = config::config_path()
            .parent()
            .map(|p| p.join("game-covers"))
            .unwrap_or_else(|| std::env::temp_dir().join("prismbar-game-covers"));
        std::fs::create_dir_all(&covers_dir)
            .map_err(|e| format!("Не удалось создать папку обложек: {e}"))?;
        let dest = covers_dir.join(format!("cover-{h_val:016x}.{ext}"));
        std::fs::write(&dest, &raw_bytes)
            .map_err(|e| format!("Не удалось сохранить копию обложки: {e}"))?;

        Ok(Some(PickedGameCover {
            cover_path: dest.to_string_lossy().to_string(),
            preview_data,
        }))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn get_theme_profile(state: State<AppState>) -> ThemeProfile {
    lock_unpoisoned(&state.theme).snapshot()
}

#[tauri::command]
fn update_theme_profile(
    app: AppHandle,
    state: State<AppState>,
    patch: ThemePatch,
) -> Result<ThemeProfile, String> {
    let updated = lock_unpoisoned(&state.theme).apply_patch(patch)?;
    sync_backdrop_for_theme(&app, &updated);
    let _ = app.emit("theme-updated", &updated);
    Ok(updated)
}

#[tauri::command]
fn reset_theme_profile(
    app: AppHandle,
    state: State<AppState>,
) -> Result<ThemeProfile, String> {
    let updated = lock_unpoisoned(&state.theme).reset_to_defaults()?;
    sync_backdrop_for_theme(&app, &updated);
    let _ = app.emit("theme-updated", &updated);
    Ok(updated)
}

#[tauri::command]
fn sync_theme_profile(
    app: AppHandle,
    state: State<AppState>,
) -> Result<ThemeProfile, String> {
    let updated = lock_unpoisoned(&state.theme).sync_ecosystem_snapshot()?;
    sync_backdrop_for_theme(&app, &updated);
    let _ = app.emit("theme-updated", &updated);
    Ok(updated)
}

#[tauri::command]
fn save_theme_preset(
    app: AppHandle,
    state: State<AppState>,
    name: String,
    overwrite_id: Option<String>,
) -> Result<ThemeProfile, String> {
    let updated = lock_unpoisoned(&state.theme).save_preset(name, overwrite_id)?;
    sync_backdrop_for_theme(&app, &updated);
    let _ = app.emit("theme-updated", &updated);
    Ok(updated)
}

#[tauri::command]
fn apply_theme_preset(
    app: AppHandle,
    state: State<AppState>,
    preset_id: String,
) -> Result<ThemeProfile, String> {
    let updated = lock_unpoisoned(&state.theme).apply_preset(preset_id)?;
    sync_backdrop_for_theme(&app, &updated);
    let _ = app.emit("theme-updated", &updated);
    Ok(updated)
}

#[tauri::command]
fn rename_theme_preset(
    app: AppHandle,
    state: State<AppState>,
    preset_id: String,
    name: String,
) -> Result<ThemeProfile, String> {
    let updated = lock_unpoisoned(&state.theme).rename_preset(preset_id, name)?;
    let _ = app.emit("theme-updated", &updated);
    Ok(updated)
}

#[tauri::command]
fn delete_theme_preset(
    app: AppHandle,
    state: State<AppState>,
    preset_id: String,
) -> Result<ThemeProfile, String> {
    let updated = lock_unpoisoned(&state.theme).delete_preset(preset_id)?;
    let _ = app.emit("theme-updated", &updated);
    Ok(updated)
}

#[tauri::command]
fn import_theme_profile_json(
    app: AppHandle,
    state: State<AppState>,
    raw: String,
) -> Result<ThemeProfile, String> {
    let updated = lock_unpoisoned(&state.theme).import_json_str(&raw)?;
    sync_backdrop_for_theme(&app, &updated);
    let _ = app.emit("theme-updated", &updated);
    Ok(updated)
}

#[tauri::command]
async fn export_theme_profile_dialog(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _modal_guard = ModalPickerGuard::acquire(&state.coordinator);
        let theme_snapshot = lock_unpoisoned(&state.theme).snapshot();
        let picked = rfd::FileDialog::new()
            .set_title("Экспорт профиля темы PrismBar")
            .add_filter("JSON", &["json"])
            .set_file_name("prismbar-theme.json")
            .save_file();
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            refocus_start_if_open(&h, &h.state::<AppState>());
        });
        let Some(path) = picked else {
            return Ok(None);
        };
        let payload = theme_profile::export_theme_json(&theme_snapshot)?;
        std::fs::write(&path, payload)
            .map_err(|e| format!("Не удалось записать профиль темы: {e}"))?;
        Ok(Some(path.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn import_theme_profile_dialog(app: AppHandle) -> Result<Option<ThemeProfile>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _modal_guard = ModalPickerGuard::acquire(&state.coordinator);
        let picked = rfd::FileDialog::new()
            .set_title("Импорт профиля темы PrismBar")
            .add_filter("JSON", &["json"])
            .pick_file();
        let h_refocus = app.clone();
        let _ = app.run_on_main_thread(move || {
            refocus_start_if_open(&h_refocus, &h_refocus.state::<AppState>());
        });
        let Some(path) = picked else {
            return Ok(None);
        };
        let raw = theme_profile::read_theme_import_file(&path)?;
        let updated = lock_unpoisoned(&state.theme).import_json_str(&raw)?;
        let h_sync = app.clone();
        let snapshot_for_sync = updated.clone();
        let _ = app.run_on_main_thread(move || {
            sync_backdrop_for_theme(&h_sync, &snapshot_for_sync);
        });
        let _ = app.emit("theme-updated", &updated);
        Ok(Some(updated))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn consume_theme_recovery_notice(state: State<AppState>) -> Option<ThemeRecoveryNotice> {
    lock_unpoisoned(&state.theme).consume_recovery_notice()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn set_appearance_settings(
    app: AppHandle,
    state: State<AppState>,
    glass_depth: Option<String>,
    theme_preset: Option<String>,
    accent_mode: Option<String>,
    accent_hex: Option<String>,
    accent_rgb: Option<String>,
    surface_gradients: Option<bool>,
    _hover_glow: Option<bool>,
    clock_show_seconds: Option<bool>,
    clock_show_weekday: Option<bool>,
    clock_date_format: Option<String>,
    clock_layout: Option<String>,
    start_remember_space: Option<bool>,
    default_tile_size: Option<String>,
    reset_visuals: Option<bool>,
) -> Result<TestBarConfig, String> {
    let reset_vis = reset_visuals.unwrap_or(false);
    let has_visual_update = reset_vis
        || glass_depth.is_some()
        || theme_preset.is_some()
        || accent_mode.is_some()
        || accent_hex.is_some()
        || accent_rgb.is_some()
        || surface_gradients.is_some();

    if has_visual_update {
        let updated_theme = lock_unpoisoned(&state.theme).apply_legacy_bridge_patch(
            glass_depth,
            theme_preset,
            accent_mode,
            accent_hex,
            accent_rgb,
            surface_gradients,
            reset_vis,
        )?;
        sync_backdrop_for_theme(&app, &updated_theme);
        let _ = app.emit("theme-updated", &updated_theme);
    }

    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        let patch = config::AppearancePatch {
            clock_show_seconds,
            clock_show_weekday,
            clock_date_format: clock_date_format.clone(),
            clock_layout: clock_layout.clone(),
            start_remember_space,
            default_tile_size: default_tile_size.clone(),
        };
        match config::set_appearance_settings_ext(cfg, patch) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn save_quick_notes_text(
    app: AppHandle,
    state: State<AppState>,
    text: String,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::set_quick_notes_text(cfg, &text)
    })?;
    Ok(updated)
}

#[tauri::command]
fn add_quick_todo(
    app: AppHandle,
    state: State<AppState>,
    text: String,
) -> Result<TestBarConfig, String> {
    let id = format!("todo-{}", now_ms());
    let mut inner_err: Option<String> = None;
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        match config::add_quick_todo(cfg, id.clone(), &text) {
            Ok(changed) => changed,
            Err(err) => {
                inner_err = Some(err);
                false
            }
        }
    })?;
    if let Some(err) = inner_err {
        return Err(err);
    }
    Ok(updated)
}

#[tauri::command]
fn toggle_quick_todo(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<TestBarConfig, String> {
    let (updated, _) =
        mutate_config_and_emit(&app, &state, |cfg| config::toggle_quick_todo(cfg, &id))?;
    Ok(updated)
}

#[tauri::command]
fn delete_quick_todo(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<TestBarConfig, String> {
    let (updated, _) =
        mutate_config_and_emit(&app, &state, |cfg| config::delete_quick_todo(cfg, &id))?;
    Ok(updated)
}

#[tauri::command]
fn clear_done_quick_todos(app: AppHandle, state: State<AppState>) -> Result<TestBarConfig, String> {
    let (updated, _) =
        mutate_config_and_emit(&app, &state, config::clear_done_quick_todos)?;
    Ok(updated)
}

#[tauri::command]
fn hide_tray_app(
    app: AppHandle,
    state: State<AppState>,
    key: String,
) -> Result<TestBarConfig, String> {
    let (updated, changed) =
        mutate_config_and_emit(&app, &state, |cfg| config::hide_tray_key(cfg, &key))?;
    if changed {
        let h = app.clone();
        std::thread::spawn(move || {
            let _ = refresh_cached_tray_apps(&h, true);
        });
    }
    Ok(updated)
}

#[tauri::command]
fn restore_tray_app(
    app: AppHandle,
    state: State<AppState>,
    key: String,
) -> Result<TestBarConfig, String> {
    let (updated, changed) =
        mutate_config_and_emit(&app, &state, |cfg| config::restore_tray_key(cfg, &key))?;
    if changed {
        let h = app.clone();
        std::thread::spawn(move || {
            let _ = refresh_cached_tray_apps(&h, true);
        });
    }
    Ok(updated)
}

#[tauri::command]
fn restore_all_tray_apps(
    app: AppHandle,
    state: State<AppState>,
) -> Result<TestBarConfig, String> {
    let (updated, changed) =
        mutate_config_and_emit(&app, &state, config::restore_all_tray_keys)?;
    if changed {
        let h = app.clone();
        std::thread::spawn(move || {
            let _ = refresh_cached_tray_apps(&h, true);
        });
    }
    Ok(updated)
}

#[tauri::command]
fn hide_battery_device(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::hide_battery_device(cfg, &id)
    })?;
    Ok(updated)
}

#[tauri::command]
fn restore_battery_device(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::restore_battery_device(cfg, &id)
    })?;
    Ok(updated)
}

#[tauri::command]
fn restore_all_battery_devices(
    app: AppHandle,
    state: State<AppState>,
) -> Result<TestBarConfig, String> {
    let (updated, _) =
        mutate_config_and_emit(&app, &state, config::restore_all_battery_devices)?;
    Ok(updated)
}

#[tauri::command]
fn record_frecency(
    app: AppHandle,
    state: State<AppState>,
    item_id: String,
) -> Result<TestBarConfig, String> {
    let ts = now_ms();
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::record_frecency(cfg, &item_id, ts)
    })?;
    Ok(updated)
}

fn refocus_start_if_open(app: &AppHandle, state: &AppState) {
    if lock_unpoisoned(&state.coordinator).is_start_open() {
        if let Some(win) = app.get_webview_window("start") {
            if let Some(hwnd) = win_hwnd(&win) {
                win_shell::force_focus_window(hwnd);
                backdrop::sync_z_order("start", hwnd);
            }
            let _ = win.set_focus();
        }
    }
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _modal_guard = ModalPickerGuard::acquire(&state.coordinator);
        let picked = apps_indexer::pick_folder_dialog();
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            refocus_start_if_open(&h, &h.state::<AppState>());
        });
        picked
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn pick_file(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _modal_guard = ModalPickerGuard::acquire(&state.coordinator);
        let picked = apps_indexer::pick_file_dialog();
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            refocus_start_if_open(&h, &h.state::<AppState>());
        });
        picked
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

fn load_custom_icon_image_data_uri(path: &std::path::Path) -> Result<String, String> {
    let path_str = path.to_string_lossy().to_string();
    let mut thumbs = file_explorer::get_file_thumbnails(vec![path_str.clone()], 64);
    if let Some(uri) = thumbs.remove(&path_str) {
        if let Some(valid) = config::sanitize_custom_icon_data(&uri) {
            return Ok(valid);
        }
    }

    let is_png = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if is_png {
        if let Ok(bytes) = std::fs::read(path) {
            const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
            if bytes.len() <= 92 * 1024 && bytes.starts_with(PNG_MAGIC) {
                let b64 =
                    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &bytes);
                let uri = format!("data:image/png;base64,{b64}");
                if let Some(valid) = config::sanitize_custom_icon_data(&uri) {
                    return Ok(valid);
                }
            }
        }
    }

    Err("Не удалось загрузить изображение иконки (максимум 128 КБ)".to_string())
}

#[tauri::command]
async fn pick_custom_icon_image(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _modal_guard = ModalPickerGuard::acquire(&state.coordinator);
        let picked = rfd::FileDialog::new()
            .set_title("Выбери изображение для иконки")
            .add_filter("Изображения", &["png", "jpg", "jpeg", "webp", "ico", "bmp"])
            .pick_file();
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            refocus_start_if_open(&h, &h.state::<AppState>());
        });
        let Some(path) = picked else {
            return Ok(None);
        };
        load_custom_icon_image_data_uri(&path).map(Some)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn export_config_dialog(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _modal_guard = ModalPickerGuard::acquire(&state.coordinator);
        let cfg_snapshot = lock_unpoisoned(&state.config).clone();
        let picked = rfd::FileDialog::new()
            .set_title("Экспорт конфигурации PrismBar")
            .add_filter("JSON", &["json"])
            .set_file_name("prismbar-config.json")
            .save_file();
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            refocus_start_if_open(&h, &h.state::<AppState>());
        });
        let Some(path) = picked else {
            return Ok(None);
        };
        let payload = config::export_config_json(&cfg_snapshot)?;
        std::fs::write(&path, payload)
            .map_err(|e| format!("Не удалось записать файл конфигурации: {e}"))?;
        Ok(Some(path.to_string_lossy().to_string()))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn import_config_dialog(app: AppHandle) -> Result<Option<TestBarConfig>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _modal_guard = ModalPickerGuard::acquire(&state.coordinator);
        let picked = rfd::FileDialog::new()
            .set_title("Импорт конфигурации PrismBar")
            .add_filter("JSON", &["json"])
            .pick_file();
        let h_refocus = app.clone();
        let _ = app.run_on_main_thread(move || {
            refocus_start_if_open(&h_refocus, &h_refocus.state::<AppState>());
        });
        let Some(path) = picked else {
            return Ok(None);
        };
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| format!("Не удалось прочитать файл конфигурации: {e}"))?;
        let imported = config::import_config_json(&raw)?;
        let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
            let prev_rev = cfg.revision;
            *cfg = imported;
            // Preserve strictly monotonic revision across imports so frontend revision gates accept it
            cfg.revision = prev_rev;
            true
        })?;
        let _ = system_widgets::configure_clipboard_vault(&updated.clipboard);
        let _ = system_widgets::hydrate_pinned_clipboard(&updated.pinned_clipboard);
        media::set_ignored_media_apps(updated.ignored_media_apps.clone());
        let clips = system_widgets::hydrate_pinned_clipboard_images(&updated.pinned_clipboard_images);
        emit_clipboard_updates_if_visible(&app, &state, &clips);
        let h_sync = app.clone();
        let bar_mode = updated.bar_mode.clone();
        let theme_snapshot = state.current_theme_snapshot();
        let hide_native = state.hide_native;
        let _ = app.run_on_main_thread(move || {
            sync_backdrop_for_theme(&h_sync, &theme_snapshot);
            if hide_native {
                win_shell::update_appbar_mode(BarMode::from_config_str(&bar_mode));
            }
            position_taskbar_window(&h_sync);
            sync_secondary_taskbar(&h_sync);
        });
        Ok(Some(updated))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn get_audio_state(app: AppHandle) -> Result<AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        sample_audio_state_with_icon_sources(&state)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn get_audio_peaks() -> Result<AudioPeaksSnapshot, String> {
    tauri::async_runtime::spawn_blocking(audio::get_audio_peaks)
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn get_audio_master_state() -> Result<AudioMasterState, String> {
    tauri::async_runtime::spawn_blocking(audio::get_audio_master_state)
        .await
        .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn set_master_volume(
    app: AppHandle,
    volume: u32,
    muted: Option<bool>,
    show_osd: Option<bool>,
) -> Result<AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let sound_open = lock_unpoisoned(&app.state::<AppState>().coordinator).active_flyout()
            == Some(FlyoutKind::Sound);
        let want_osd = show_osd.unwrap_or(!sound_open) && !sound_open;
        let prev = audio::get_audio_master_state();
        let ctx = if want_osd {
            audio::PRISMBAR_VOLUME_EVENT_CTX_OSD
        } else {
            audio::PRISMBAR_VOLUME_EVENT_CTX_SILENT
        };
        audio::set_master_volume_with_context(volume, muted, Some(ctx))?;
        let st = sample_audio_state_with_icon_sources(&app.state::<AppState>());
        emit_audio_state_targeted(&app, &st);
        // At 0%/100% clamp boundaries WASAPI may skip `OnNotify` when scalar/mute didn't change:
        // show the dedicated Volume OSD directly so taskbar wheel scrolling still gives feedback.
        if want_osd
            && prev.available
            && prev.master_volume == st.master_volume
            && prev.master_muted == st.master_muted
        {
            app.state::<AppState>()
                .osd_last_volume_push_ms
                .store(monotonic_ms(), Ordering::Release);
            let h = app.clone();
            let lvl = st.master_volume;
            let is_muted = st.master_muted;
            let _ = app.run_on_main_thread(move || {
                if lock_unpoisoned(&h.state::<AppState>().coordinator).active_flyout()
                    != Some(FlyoutKind::Sound)
                {
                    trigger_osd_internal(&h, build_volume_osd_payload(lvl, is_muted), true);
                }
            });
        }
        Ok(st)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn set_mic_muted(app: AppHandle, muted: bool) -> Result<AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        audio::set_mic_muted(muted)?;
        let st = sample_audio_state_with_icon_sources(&app.state::<AppState>());
        emit_audio_state_targeted(&app, &st);
        Ok(st)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn set_session_volume(
    app: AppHandle,
    pid: u32,
    pids: Option<Vec<u32>>,
    app_key: Option<String>,
    volume: u32,
    muted: Option<bool>,
) -> Result<AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        audio::set_session_volume_for_app(
            pid,
            pids.as_deref(),
            app_key.as_deref(),
            volume,
            muted,
        )?;
        let st = sample_audio_state_with_icon_sources(&app.state::<AppState>());
        emit_audio_state_targeted(&app, &st);
        Ok(st)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

/// Strictly clamps a WASAPI per-app session volume scalar into `0.0..=1.0` (non-finite -> `0.0`).
/// Removes any `> 1.0` heuristic so `0.01` always maps to 1% and never collides with `1.0` (100%).
fn normalize_session_volume_scalar(v: f32) -> f32 {
    if !v.is_finite() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

#[tauri::command]
async fn set_session_state(
    app: AppHandle,
    app_key: String,
    volume: Option<f32>,
    muted: Option<bool>,
    pid: Option<u32>,
    pids: Option<Vec<u32>>,
) -> Result<AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let normalized_vol = volume.map(normalize_session_volume_scalar);
        if pid.unwrap_or(0) != 0 || pids.as_ref().is_some_and(|p| !p.is_empty()) {
            let vol_pct = normalized_vol.map(|s| (s * 100.0).round() as u32);
            audio::set_session_state_for_app_pct(
                pid.unwrap_or(0),
                pids.as_deref(),
                (!app_key.trim().is_empty()).then_some(app_key.as_str()),
                vol_pct,
                muted,
            )?;
        } else {
            audio::set_session_state_for_app(&app_key, normalized_vol, muted)?;
        }
        let st = sample_audio_state_with_icon_sources(&app.state::<AppState>());
        emit_audio_state_targeted(&app, &st);
        Ok(st)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn set_audio_device(app: AppHandle, device_id: String) -> Result<AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = audio::set_default_audio_device(&device_id) {
            let _ = system_widgets::push_session_alert(
                "warn",
                "Ошибка переключения звука",
                Some(err.clone()),
            );
            emit_session_alerts_if_calendar_open(&app);
            return Err(err);
        }
        let st = sample_audio_state_with_icon_sources(&app.state::<AppState>());
        emit_audio_state_targeted(&app, &st);
        Ok(st)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn set_input_device(app: AppHandle, device_id: String) -> Result<AudioState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = audio::set_default_input_device(&device_id) {
            let _ = system_widgets::push_session_alert(
                "warn",
                "Ошибка переключения микрофона",
                Some(err.clone()),
            );
            emit_session_alerts_if_calendar_open(&app);
            return Err(err);
        }
        let st = sample_audio_state_with_icon_sources(&app.state::<AppState>());
        emit_audio_state_targeted(&app, &st);
        Ok(st)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn get_media_state() -> Result<MediaState, String> {
    tauri::async_runtime::spawn_blocking(media::get_media_state)
        .await
        .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn media_action(app: AppHandle, action: String) -> Result<MediaState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = media::media_action(&action)?;
        emit_media_to_visible_surfaces(&app, &st);
        Ok(st)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn seek_media(app: AppHandle, position_sec: f64) -> Result<MediaState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = media::seek_media(position_sec)?;
        emit_media_to_visible_surfaces(&app, &st);
        Ok(st)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn select_media_session(app: AppHandle, session_id: String) -> Result<MediaState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = media::select_media_session(session_id)?;
        emit_media_to_visible_surfaces(&app, &st);
        Ok(st)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn dismiss_media_session(
    app: AppHandle,
    session_id: Option<String>,
) -> Result<MediaState, String> {
    let app_for_hide = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let st = media::dismiss_media_session(session_id)?;
        emit_media_to_visible_surfaces(&app, &st);
        Ok::<MediaState, String>(st)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))??;

    // Immediately clear any visible Media OSD if this session was showing there
    let h = app_for_hide.clone();
    let _ = app_for_hide.run_on_main_thread(move || {
        let is_media_osd = lock_unpoisoned(&h.state::<AppState>().osd_session)
            .current_visible_payload()
            .is_some_and(|p| p.category == OsdCategory::Media);
        if is_media_osd {
            force_hide_osd(&h);
        }
    });
    Ok(res)
}

#[tauri::command]
async fn ignore_media_app(app: AppHandle, app_id: String) -> Result<Vec<String>, String> {
    let updated_list = {
        let state = app.state::<AppState>();
        let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
            config::ignore_media_app(cfg, &app_id)
        })?;
        updated.ignored_media_apps
    };
    media::set_ignored_media_apps(updated_list.clone());

    let app_for_refresh = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let st = media::refresh_media_state_now().unwrap_or_else(|_| media::get_media_snapshot());
        emit_media_to_visible_surfaces(&app_for_refresh, &st);
    })
    .await;

    // Immediately dismiss any visible Media OSD when silencing a media source
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        let is_media_osd = lock_unpoisoned(&h.state::<AppState>().osd_session)
            .current_visible_payload()
            .is_some_and(|p| p.category == OsdCategory::Media);
        if is_media_osd {
            force_hide_osd(&h);
        }
    });

    Ok(updated_list)
}

#[tauri::command]
async fn unignore_media_app(app: AppHandle, app_id: String) -> Result<Vec<String>, String> {
    let updated_list = {
        let state = app.state::<AppState>();
        let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
            config::unignore_media_app(cfg, &app_id)
        })?;
        updated.ignored_media_apps
    };
    media::set_ignored_media_apps(updated_list.clone());

    let app_for_refresh = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let st = media::refresh_media_state_now().unwrap_or_else(|_| media::get_media_snapshot());
        emit_media_to_visible_surfaces(&app_for_refresh, &st);
    })
    .await;

    Ok(updated_list)
}

#[tauri::command]
async fn get_telemetry(app: AppHandle) -> Result<TelemetryState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        sample_telemetry_with_icon_sources(&state)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
fn get_clipboard_history() -> Vec<ClipboardEntry> {
    system_widgets::get_clipboard_history()
}

#[tauri::command]
fn get_clipboard_hud_state(state: State<AppState>) -> ClipboardHudState {
    build_clipboard_hud_state(&state)
}

#[tauri::command]
async fn get_clipboard_image(id: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || system_widgets::get_clipboard_image_thumbnail(&id))
        .await
        .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    system_widgets::write_clipboard_text(&text)
}

#[tauri::command]
async fn copy_clipboard_item(id: String, plain_text: Option<bool>) -> Result<(), String> {
    let plain = plain_text.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || system_widgets::copy_clipboard_item_by_id(&id, plain))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

fn toggle_image_clip_pin(
    app: &AppHandle,
    state: &State<AppState>,
    before_entry: &ClipboardEntry,
    target_pinned: bool,
) -> Vec<ClipboardEntry> {
    let id = &before_entry.id;
    if target_pinned {
        let meta = PinnedClipboardImageMeta {
            id: id.clone(),
            hash: before_entry.image_hash.clone().unwrap_or_default(),
            width: before_entry.image_width.unwrap_or(1),
            height: before_entry.image_height.unwrap_or(1),
            byte_size: before_entry.image_bytes.unwrap_or(0),
            created_at_ms: before_entry.created_at_ms,
            label: Some(before_entry.text.clone()),
        };
        let persist_ok = system_widgets::get_clipboard_image_png_bytes(id)
            .ok_or_else(|| "PNG data unavailable".to_string())
            .and_then(|png| system_widgets::save_pinned_image_file(id, &png))
            .and_then(|()| {
                mutate_config_and_emit(app, state, |cfg| {
                    config::set_pinned_clipboard_image(cfg, meta.clone(), true)
                })
                .map(|_| ())
            });
        if persist_ok.is_ok() {
            let (applied, list) = system_widgets::set_clipboard_pin_atomic(id, true, None, true);
            if applied.is_none() {
                // Entry vanished concurrently before vault commit — clean up persisted artifacts.
                let _ = mutate_config_and_emit(app, state, |cfg| {
                    config::remove_pinned_clipboard_image_by_id(cfg, id)
                });
                system_widgets::delete_pinned_image_file(id);
            }
            list
        } else {
            system_widgets::delete_pinned_image_file(id);
            system_widgets::get_clipboard_history()
        }
    } else {
        // Read PNG bytes from RAM or disk BEFORE removing disk file or mutating vault.
        let restored_png = system_widgets::get_clipboard_image_png_bytes(id);
        let unpin_ok = mutate_config_and_emit(app, state, |cfg| {
            config::remove_pinned_clipboard_image_by_id(cfg, id)
        });
        if unpin_ok.is_ok() {
            let (_, list) = system_widgets::set_clipboard_pin_atomic(id, false, restored_png, false);
            system_widgets::delete_pinned_image_file(id);
            list
        } else {
            system_widgets::get_clipboard_history()
        }
    }
}

fn toggle_text_clip_pin(
    app: &AppHandle,
    state: &State<AppState>,
    before_entry: &ClipboardEntry,
    target_pinned: bool,
) -> Vec<ClipboardEntry> {
    let text = before_entry.text.clone();
    if mutate_config_and_emit(app, state, |cfg| {
        config::set_pinned_clipboard(cfg, &text, target_pinned)
    })
    .is_ok()
    {
        let (applied, list) =
            system_widgets::set_clipboard_pin_atomic(&before_entry.id, target_pinned, None, false);
        if applied.is_none() && target_pinned {
            let _ = mutate_config_and_emit(app, state, |cfg| {
                config::set_pinned_clipboard(cfg, &text, false)
            });
        }
        list
    } else {
        system_widgets::get_clipboard_history()
    }
}

#[tauri::command]
fn toggle_clip_pin(app: AppHandle, state: State<AppState>, id: String) -> Vec<ClipboardEntry> {
    let Some(before_entry) = system_widgets::get_clipboard_entry(&id) else {
        return system_widgets::get_clipboard_history();
    };
    let target_pinned = !before_entry.pinned;

    // Drive disk + config mutations strictly from `before_entry` / `target_pinned` so unpinning
    // an entry that gets evicted by `enforce_limits()` (due to >max_entries pins or tight RAM cap)
    // still removes its persisted pin metadata and disk PNG without leaving zombie pins or 0-byte cards.
    let list = if before_entry.kind == "image" {
        toggle_image_clip_pin(&app, &state, &before_entry, target_pinned)
    } else {
        toggle_text_clip_pin(&app, &state, &before_entry, target_pinned)
    };

    emit_clipboard_updates_if_visible(&app, &state, &list);
    list
}

#[tauri::command]
fn delete_clipboard_entry(
    app: AppHandle,
    state: State<AppState>,
    id: String,
) -> Vec<ClipboardEntry> {
    let removed_entry = system_widgets::get_clipboard_entry(&id);
    let list = system_widgets::delete_clipboard_entry(&id);
    if let Some(entry) = removed_entry {
        if entry.pinned {
            if entry.kind == "image" {
                let _ = mutate_config_and_emit(&app, &state, |cfg| {
                    config::remove_pinned_clipboard_image_by_id(cfg, &entry.id)
                });
                system_widgets::delete_pinned_image_file(&entry.id);
            } else {
                let text = entry.text;
                let _ = mutate_config_and_emit(&app, &state, |cfg| {
                    config::set_pinned_clipboard(cfg, &text, false)
                });
            }
        }
    }
    emit_clipboard_updates_if_visible(&app, &state, &list);
    list
}

#[tauri::command]
fn set_clipboard_paused(app: AppHandle, state: State<AppState>, paused: bool) -> bool {
    let next = system_widgets::set_clipboard_paused(paused);
    let (start_vis, hud_vis) = {
        let coord = lock_unpoisoned(&state.coordinator);
        (coord.is_start_visible(), coord.is_window_visible("clipboard"))
    };
    if start_vis {
        let _ = app.emit_to("start", "clipboard-paused-updated", next);
    }
    if hud_vis {
        let _ = app.emit_to("clipboard", "clipboard-paused-updated", next);
    }
    next
}

#[tauri::command]
fn get_clipboard_paused() -> bool {
    system_widgets::is_clipboard_paused()
}

#[tauri::command]
fn close_clipboard_hud(app: AppHandle, restore_focus: Option<bool>) -> Result<(), String> {
    let h = app.clone();
    let restore = restore_focus.unwrap_or(true);
    app.run_on_main_thread(move || {
        let _ = close_clipboard_hud_internal(&h, restore);
    })
    .map_err(|e| format!("failed to close clipboard HUD on main thread: {e}"))
}

#[tauri::command]
fn set_clipboard_settings(
    app: AppHandle,
    state: State<AppState>,
    patch: ClipboardSettingsPatch,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, |cfg| {
        config::set_clipboard_settings(cfg, patch.clone())
    })?;
    let clips = system_widgets::configure_clipboard_vault(&updated.clipboard);
    emit_clipboard_updates_if_visible(&app, &state, &clips);
    Ok(updated)
}

#[tauri::command]
async fn paste_clipboard_entry(app: AppHandle, text: String) -> Result<(), String> {
    let target_hwnd = app.state::<AppState>().last_external_fg.load(Ordering::Acquire);
    let (hide_tx, hide_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let h = app.clone();
    let dispatch_res = app.run_on_main_thread(move || {
        dispatch_coordinator(&h, None, |coord| coord.hide_start_immediate());
        let _ = hide_tx.send(());
    });
    if dispatch_res.is_err() {
        // Main thread unavailable; avoid blocking on channel forever
        drop(hide_rx);
        return tauri::async_runtime::spawn_blocking(move || {
            system_widgets::paste_clipboard_text(target_hwnd, &text)
        })
        .await
        .map_err(|e| format!("task join error: {e}"))?;
    }
    tauri::async_runtime::spawn_blocking(move || {
        // Wait deterministically for main-thread SW_HIDE of Start before restoring target & pasting
        let _ = hide_rx.recv_timeout(std::time::Duration::from_millis(250));
        system_widgets::paste_clipboard_text(target_hwnd, &text)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn paste_clipboard_item(
    app: AppHandle,
    id: String,
    plain_text: Option<bool>,
) -> Result<(), String> {
    let plain = plain_text.unwrap_or(false);
    let (target_hwnd, was_hud_open) = {
        let st = app.state::<AppState>();
        let hud_open = lock_unpoisoned(&st.coordinator).is_window_visible("clipboard");
        let prev = if hud_open {
            let p = st.clipboard_prev_fg.load(Ordering::Acquire);
            if p != 0 {
                p
            } else {
                st.last_external_fg.load(Ordering::Acquire)
            }
        } else {
            st.last_external_fg.load(Ordering::Acquire)
        };
        (prev, hud_open)
    };
    let (hide_tx, hide_rx) = std::sync::mpsc::sync_channel::<Vec<isize>>(1);
    let h = app.clone();
    let dispatch_res = app.run_on_main_thread(move || {
        let excluded = excluded_shell_overlay_hwnds(&h);
        if was_hud_open {
            let _ = hide_shell_window_internal(&h, "clipboard");
        }
        if lock_unpoisoned(&h.state::<AppState>().coordinator).is_start_visible() {
            dispatch_coordinator(&h, None, |coord| coord.hide_start_immediate());
        }
        let _ = hide_tx.send(excluded);
    });
    let excluded = if dispatch_res.is_ok() {
        tauri::async_runtime::spawn_blocking(move || {
            hide_rx
                .recv_timeout(std::time::Duration::from_millis(250))
                .unwrap_or_default()
        })
        .await
        .unwrap_or_default()
    } else {
        Vec::new()
    };
    tauri::async_runtime::spawn_blocking(move || {
        system_widgets::paste_clipboard_item_by_id(target_hwnd, &excluded, &id, plain)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn clear_unpinned_clips(app: AppHandle, state: State<AppState>) -> Vec<ClipboardEntry> {
    let list = system_widgets::clear_unpinned_clipboard();
    emit_clipboard_updates_if_visible(&app, &state, &list);
    list
}

#[tauri::command]
fn get_keyboard_layout() -> String {
    system_widgets::get_keyboard_layout_code()
}

#[tauri::command]
async fn switch_keyboard_layout(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let final_code = {
            let st = app.state::<AppState>();
            let mut guard = lock_unpoisoned(&st.osd_last_layout);
            let code = system_widgets::switch_keyboard_layout();
            let (hwnd, resolved) = system_widgets::get_keyboard_layout_with_hwnd();
            let final_code = if code.trim().is_empty() { resolved } else { code };
            *guard = (hwnd, final_code.clone());
            st.osd_layout_hint_ms.store(TIMESTAMP_NONE, Ordering::Release);
            final_code
        };
        let _ = app.emit("layout-updated", &final_code);
        let h = app.clone();
        let osd_code = final_code.clone();
        let _ = app.run_on_main_thread(move || {
            trigger_osd_internal(&h, build_layout_osd_payload(&osd_code), true);
        });
        final_code
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn get_peripherals() -> Result<Vec<PeripheralBattery>, String> {
    tauri::async_runtime::spawn_blocking(system_widgets::get_peripheral_batteries)
        .await
        .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn get_peripheral_batteries() -> Result<Vec<battery::PeripheralBattery>, String> {
    tauri::async_runtime::spawn_blocking(battery::get_peripheral_batteries)
        .await
        .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn refresh_peripheral_batteries(
    app: AppHandle,
) -> Result<Vec<battery::PeripheralBattery>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let list = battery::refresh_peripheral_batteries();
        let _ = app.emit_to("start", "peripherals-updated", &list);
        let _ = app.emit_to("flyout", "peripherals-updated", &list);
        list
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn list_directory(
    path: String,
    sort_by: Option<String>,
    sort_dir: Option<String>,
    show_hidden: Option<bool>,
) -> Result<file_explorer::DirectoryListing, String> {
    tauri::async_runtime::spawn_blocking(move || {
        file_explorer::list_directory(
            &path,
            sort_by.as_deref(),
            sort_dir.as_deref(),
            show_hidden.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn list_tagged_entries(
    paths: Vec<String>,
    sort_by: Option<String>,
    sort_dir: Option<String>,
    tag_label: Option<String>,
    show_hidden: Option<bool>,
) -> Result<file_explorer::DirectoryListing, String> {
    tauri::async_runtime::spawn_blocking(move || {
        file_explorer::list_entries_by_paths(
            paths,
            sort_by.as_deref().unwrap_or("name"),
            sort_dir.as_deref().unwrap_or("asc"),
            tag_label.as_deref().unwrap_or("Тег"),
            show_hidden.unwrap_or(false),
        )
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn get_file_thumbnails(
    paths: Vec<String>,
    size: Option<u32>,
) -> Result<HashMap<String, String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        file_explorer::get_file_thumbnails(paths, size.unwrap_or(48))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn fs_open_item(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || file_explorer::fs_open_item(&path))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn open_external_url(url: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || file_explorer::open_external_url(&url))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_create_folder(
    state: State<'_, AppState>,
    parent_path: String,
    name: String,
) -> Result<file_explorer::FileEntry, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || {
        let created = file_explorer::fs_create_folder(&parent_path, &name)?;
        services.folder_sizes.invalidate_path_and_ancestors(&created.path);
        Ok(created)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_create_file(
    state: State<'_, AppState>,
    parent_path: String,
    name: String,
    content: Option<String>,
) -> Result<file_explorer::FileEntry, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || {
        let created = file_explorer::fs_create_file(&parent_path, &name, content.as_deref())?;
        services.folder_sizes.invalidate_path_and_ancestors(&created.path);
        Ok(created)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_rename_item(
    state: State<'_, AppState>,
    path: String,
    new_name: String,
) -> Result<file_explorer::FileEntry, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || {
        let old_norm = file_explorer::normalize_windows_path(&path)?;
        let entry = file_explorer::fs_rename_item(&old_norm, &new_name)?;
        if entry.path != old_norm {
            services.record_single_rename(old_norm, entry.path.clone(), &entry.name);
        }
        Ok(entry)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_copy_files_to_clipboard(paths: Vec<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        file_explorer::fs_copy_files_to_clipboard(paths)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_set_clipboard_files(
    paths: Vec<String>,
    operation: String,
) -> Result<file_explorer::FileClipboardState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        file_explorer::fs_set_clipboard_files(paths, &operation)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_get_clipboard_files() -> Result<file_explorer::FileClipboardState, String> {
    tauri::async_runtime::spawn_blocking(file_explorer::fs_get_clipboard_files)
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_clear_clipboard_if_cut() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(file_explorer::fs_clear_clipboard_if_cut)
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_trash_items(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<usize, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || {
        let records = file_explorer::fs_trash_items_with_records(paths)?;
        let count = records.len();
        services.record_trashed_records(&records);
        Ok(count)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_delete_permanent(
    state: State<'_, AppState>,
    paths: Vec<String>,
    confirmed: bool,
) -> Result<usize, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || {
        let count = file_explorer::fs_delete_permanent(paths.clone(), confirmed)?;
        for p in &paths {
            if let Ok(norm) = file_explorer::normalize_windows_path(p) {
                services.folder_sizes.invalidate_path_and_ancestors(&norm);
            }
        }
        Ok(count)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_undo_last(state: State<'_, AppState>) -> Result<file_explorer::UndoResult, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || services.undo_last())
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn fs_get_undo_status(state: State<AppState>) -> file_explorer::UndoStatus {
    state.explorer_services.undo_status()
}

#[tauri::command]
fn fs_start_transfer(
    app: AppHandle,
    state: State<AppState>,
    request: file_explorer::TransferRequest,
) -> Result<String, String> {
    let h = app.clone();
    state
        .explorer_services
        .transfers
        .start_transfer(request, move |ev| {
            emit_to_all_explorer_windows(&h, "explorer-transfer-progress", &ev);
        })
}

#[tauri::command]
fn fs_pause_transfer(
    state: State<AppState>,
    job_id: String,
    paused: bool,
) -> Result<(), String> {
    state
        .explorer_services
        .transfers
        .pause_transfer(&job_id, paused)
}

#[tauri::command]
fn fs_cancel_transfer(state: State<AppState>, job_id: String) -> Result<(), String> {
    state.explorer_services.transfers.cancel_transfer(&job_id)
}

#[tauri::command]
fn fs_resolve_transfer_conflict(
    state: State<AppState>,
    job_id: String,
    action: String,
    apply_to_all: bool,
) -> Result<(), String> {
    state
        .explorer_services
        .transfers
        .resolve_conflict(&job_id, &action, apply_to_all)
}

#[tauri::command]
async fn fs_batch_rename(
    state: State<'_, AppState>,
    pairs: Vec<file_explorer::BatchRenamePair>,
) -> Result<file_explorer::BatchRenameResult, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || services.fs_batch_rename(pairs))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_get_properties(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<file_explorer::ItemPropertiesDetails, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || services.fs_get_properties(paths))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_set_attributes(
    paths: Vec<String>,
    hidden: Option<bool>,
    readonly: Option<bool>,
) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        file_explorer::fs_set_attributes(paths, hidden, readonly)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

async fn run_on_sta_main_thread<T, F>(
    app: &AppHandle,
    modal_guard: bool,
    interrupted_msg: &'static str,
    work: F,
) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let h = app.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let st = h.state::<AppState>();
        let _modal_guard = modal_guard.then(|| ModalPickerGuard::acquire(&st.coordinator));
        let res = work();
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Не удалось переключиться на главный STA-поток: {e}"))?;
    rx.await.map_err(|_| interrupted_msg.to_string())?
}

#[tauri::command]
async fn fs_open_native_properties(app: AppHandle, paths: Vec<String>) -> Result<(), String> {
    run_on_sta_main_thread(
        &app,
        false,
        "Запрос системных свойств прерван",
        move || file_explorer::open_native_properties_on_sta(paths),
    )
    .await
}

#[tauri::command]
async fn fs_start_outbound_drag(app: AppHandle, paths: Vec<String>) -> Result<String, String> {
    run_on_sta_main_thread(
        &app,
        false,
        "Системное перетаскивание прервано",
        move || file_explorer::start_outbound_ole_drag_on_sta(paths),
    )
    .await
}

#[tauri::command]
fn fs_compress_to_zip(
    app: AppHandle,
    state: State<AppState>,
    request: file_explorer::ZipCompressRequest,
) -> Result<String, String> {
    let h = app.clone();
    state
        .explorer_services
        .transfers
        .start_zip_compress(request, move |ev| {
            emit_to_all_explorer_windows(&h, "explorer-transfer-progress", &ev);
        })
}

#[tauri::command]
fn fs_extract_zip(
    app: AppHandle,
    state: State<AppState>,
    request: file_explorer::ZipExtractRequest,
) -> Result<String, String> {
    let h = app.clone();
    state
        .explorer_services
        .transfers
        .start_zip_extract(request, move |ev| {
            emit_to_all_explorer_windows(&h, "explorer-transfer-progress", &ev);
        })
}

#[tauri::command]
async fn fs_run_as_admin(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || file_explorer::fs_run_as_admin(&path))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_get_context_menu_extras(
    state: State<'_, AppState>,
    paths: Vec<String>,
    dir_path: Option<String>,
) -> Result<file_explorer::ContextMenuExtras, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || {
        services.fs_get_context_menu_extras(paths, dir_path)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn fs_open_with_app(
    request: file_explorer::OpenWithInvokeRequest,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || file_explorer::fs_open_with_app(request))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn fs_open_with_dialog(
    app: AppHandle,
    window: WebviewWindow,
    path: String,
) -> Result<(), String> {
    let owner_hwnd = win_hwnd(&window).unwrap_or(0);
    run_on_sta_main_thread(
        &app,
        true,
        "Диалог «Открыть с помощью» прерван",
        move || file_explorer::open_with_dialog_on_sta(owner_hwnd, path),
    )
    .await
}

#[tauri::command]
async fn fs_invoke_shell_verb(
    app: AppHandle,
    window: WebviewWindow,
    request: file_explorer::InvokeShellVerbRequest,
) -> Result<(), String> {
    if request.source == "shell" {
        let owner_hwnd = win_hwnd(&window).unwrap_or(0);
        run_on_sta_main_thread(
            &app,
            false,
            "Команда расширения Windows прервана",
            move || file_explorer::invoke_shell_verb_on_sta(owner_hwnd, request),
        )
        .await
    } else {
        tauri::async_runtime::spawn_blocking(move || {
            file_explorer::fs_invoke_non_com_shell_verb(request)
        })
        .await
        .map_err(|e| format!("task join error: {e}"))?
    }
}

#[tauri::command]
async fn fs_show_native_context_menu(
    app: AppHandle,
    window: WebviewWindow,
    request: file_explorer::NativeMenuRequest,
) -> Result<file_explorer::NativeMenuResult, String> {
    let owner_hwnd = win_hwnd(&window).unwrap_or(0);
    run_on_sta_main_thread(
        &app,
        true,
        "Системное меню Windows прервано",
        move || file_explorer::show_native_context_menu_on_sta(owner_hwnd, request),
    )
    .await
}

#[tauri::command]
async fn fs_open_in_explorer(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || file_explorer::fs_open_in_explorer(&path))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn list_subfolders(
    path: String,
    show_hidden: Option<bool>,
) -> Result<Vec<file_explorer::BreadcrumbPart>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        file_explorer::list_subfolders(&path, show_hidden.unwrap_or(false))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn eject_drive(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || file_explorer::eject_drive(&path))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn save_explorer_session(
    app: AppHandle,
    state: State<AppState>,
    patch: config::ExplorerSessionPatch,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, move |cfg| {
        config::set_explorer_session(cfg, patch.clone())
    })?;
    Ok(updated)
}

#[tauri::command]
fn set_explorer_restore_tabs(
    app: AppHandle,
    state: State<AppState>,
    enabled: bool,
) -> Result<(), String> {
    let _ = mutate_config_and_emit(&app, &state, move |cfg| {
        config::set_explorer_restore_tabs(cfg, enabled)
    })?;
    Ok(())
}

#[tauri::command]
fn mutate_explorer_shared_state(
    app: AppHandle,
    state: State<AppState>,
    mutation: config::ExplorerSharedMutation,
) -> Result<TestBarConfig, String> {
    let (updated, _) = mutate_config_and_emit(&app, &state, move |cfg| {
        config::apply_explorer_shared_mutation(cfg, mutation.clone())
    })?;
    Ok(updated)
}

#[tauri::command]
async fn fs_compute_sha256(
    state: State<'_, AppState>,
    path: String,
    request_id: Option<String>,
) -> Result<file_explorer::Sha256Result, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || {
        services.compute_file_sha256(&path, request_id.as_deref())
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn fs_cancel_sha256(
    window: tauri::WebviewWindow,
    state: State<AppState>,
    request_id: Option<String>,
) -> Result<(), String> {
    state
        .explorer_services
        .cancel_sha256_for_owner(window.label(), request_id.as_deref());
    Ok(())
}

#[tauri::command]
async fn fs_get_item_inspector(
    state: State<'_, AppState>,
    path: String,
) -> Result<file_explorer::ItemInspectorDetails, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || services.get_item_inspector_details(&path))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn quicklook_open(
    state: State<'_, AppState>,
    path: String,
) -> Result<file_explorer::QuickLookSession, String> {
    let services = Arc::clone(&state.explorer_services);
    tauri::async_runtime::spawn_blocking(move || services.quicklook_open(&path))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn quicklook_close(state: State<AppState>, token: Option<String>) -> Result<(), String> {
    state.explorer_services.quicklook_close(token.as_deref());
    Ok(())
}

#[tauri::command]
async fn explorer_set_watched_paths(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<usize, String> {
    let win_label = window.label().to_string();
    let (any_visible, this_visible) = {
        let coord = lock_unpoisoned(&state.coordinator);
        (
            coord.any_explorer_window_visible(),
            coord.is_window_visible(&win_label),
        )
    };
    let services = Arc::clone(&state.explorer_services);
    if !any_visible {
        tauri::async_runtime::spawn_blocking(move || {
            services.watcher.clear();
            Ok(0)
        })
        .await
        .map_err(|e| format!("task join error: {e}"))?
    } else {
        let h = app.clone();
        let effective_paths = if this_visible { paths } else { Vec::new() };
        tauri::async_runtime::spawn_blocking(move || {
            services.set_watched_paths_for_window(&win_label, effective_paths, move |ev| {
                emit_to_all_explorer_windows(&h, "explorer-fs-changed", &ev);
            })
        })
        .await
        .map_err(|e| format!("task join error: {e}"))?
    }
}

#[tauri::command]
fn explorer_start_search(
    app: AppHandle,
    window: tauri::WebviewWindow,
    state: State<AppState>,
    root_path: String,
    filter: file_explorer::ExplorerSearchFilter,
    search_id: Option<String>,
) -> Result<String, String> {
    let h = app.clone();
    let target_label = window.label().to_string();
    let emit_label = target_label.clone();
    state.explorer_services.search.start_search_for_owner(
        &target_label,
        &root_path,
        filter,
        search_id,
        move |batch| {
            let _ = h.emit_to(&emit_label, "explorer-search-batch", &batch);
        },
    )
}

#[tauri::command]
fn explorer_cancel_search(
    window: tauri::WebviewWindow,
    state: State<AppState>,
    search_id: Option<String>,
) -> Result<(), String> {
    state
        .explorer_services
        .search
        .cancel_for_owner(window.label(), search_id.as_deref());
    Ok(())
}

#[tauri::command]
fn explorer_compute_folder_sizes(
    app: AppHandle,
    state: State<AppState>,
    paths: Vec<String>,
    request_id: Option<String>,
) -> Result<String, String> {
    let h = app.clone();
    state
        .explorer_services
        .folder_sizes
        .start_compute(paths, request_id, move |update| {
            emit_to_all_explorer_windows(&h, "explorer-folder-size", &update);
        })
}

#[tauri::command]
fn explorer_cancel_folder_sizes(
    window: tauri::WebviewWindow,
    state: State<AppState>,
    request_id: Option<String>,
) -> Result<(), String> {
    state
        .explorer_services
        .folder_sizes
        .cancel_for_owner(window.label(), request_id.as_deref());
    Ok(())
}

#[tauri::command]
async fn get_weather(
    app: AppHandle,
    city: Option<String>,
    lat: Option<f64>,
    lon: Option<f64>,
    force: Option<bool>,
) -> Result<weather::WeatherSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let has_explicit_city = city
            .as_deref()
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        let has_explicit_coords =
            lat.is_some_and(f64::is_finite) && lon.is_some_and(f64::is_finite);
        let (eff_city, eff_lat, eff_lon) = if has_explicit_city || has_explicit_coords {
            (city, lat, lon)
        } else {
            let st = app.state::<AppState>();
            let cfg = lock_unpoisoned(&st.config);
            let trimmed = cfg.taskbar_widgets.weather_city.trim();
            let c_opt = (!trimmed.is_empty()).then(|| trimmed.to_string());
            (
                c_opt,
                cfg.taskbar_widgets.weather_lat,
                cfg.taskbar_widgets.weather_lon,
            )
        };
        let snap =
            weather::get_weather(eff_city.as_deref(), eff_lat, eff_lon, force.unwrap_or(false));
        if snap.available && !has_explicit_city && !has_explicit_coords {
            let _ = app.emit_to("flyout", "weather-updated", &snap);
            let _ = app.emit_to("start", "weather-updated", &snap);
        }
        snap
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn search_weather_cities(query: String) -> Result<Vec<weather::WeatherCityOption>, String> {
    tauri::async_runtime::spawn_blocking(move || weather::search_weather_cities(&query))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn get_tray_apps(app: AppHandle) -> Result<Vec<TrayAppItem>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let (open_groups, win_sources) =
            windows_tracker::list_open_window_groups_cached_with_sources(&state.icon_cache);
        state.register_icon_sources(win_sources);
        *lock_unpoisoned(&state.last_window_groups) = open_groups;

        // One path updates the cache and tells every window, so a fetch by one of them can never
        // leave the others looking at an older list.
        refresh_cached_tray_apps(&app, true)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn activate_tray_app(
    app: AppHandle,
    hwnd: Option<isize>,
    exe_path: String,
    tray_icon_id: Option<String>,
    pid: Option<u32>,
    name: Option<String>,
    double_click: Option<bool>,
) -> Result<(), String> {
    let cursor = unsafe {
        let mut pt = windows::Win32::Foundation::POINT::default();
        if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    };
    let (close_tx, close_rx) = tokio::sync::oneshot::channel::<()>();
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        close_start_and_flyout(&h, false, true);
        let _ = close_tx.send(());
    });
    let _ = close_rx.await;

    let app_for_helper = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let action = if double_click.unwrap_or(false) {
            tray_spy::TrayClickAction::LeftDoubleClick
        } else {
            tray_spy::TrayClickAction::LeftClick
        };
        let target_pid = pid.unwrap_or(0);
        let own_pid = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
        let fg_before = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 as isize };
        let mut dispatched = false;
        if tray_icon_id.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            match tray_spy::dispatch_live_tray_action(
                tray_icon_id.as_deref(),
                target_pid,
                &exe_path,
                name.as_deref().unwrap_or(""),
                action,
                cursor,
            ) {
                tray_spy::TrayActionDispatchResult::Delivered => {
                    dispatched = true;
                }
                tray_spy::TrayActionDispatchResult::NeedsElevatedHelper {
                    hwnd: target_hwnd,
                    expected_pid,
                    callback_msg,
                    uid,
                    version,
                    cursor_x,
                    cursor_y,
                    action,
                } => {
                    let helper = Arc::clone(&app_for_helper.state::<AppState>().helper);
                    if helper
                        .invoke_tray_callback(
                            target_hwnd,
                            expected_pid,
                            callback_msg,
                            uid,
                            version,
                            cursor_x,
                            cursor_y,
                            action,
                        )
                        .is_ok()
                    {
                        dispatched = true;
                    }
                }
                tray_spy::TrayActionDispatchResult::Failed(_)
                | tray_spy::TrayActionDispatchResult::NotFound => {}
            }
        }
        if dispatched {
            if double_click.unwrap_or(false) {
                return Ok(());
            }
            // Give apps that react to single-click (popups/panels like Wispr Flow, VPNs, Telegram)
            // a brief moment to claim foreground; if the app ignores single-click (like Discord/Steam),
            // gracefully restore/activate its main window so single-clicking in PrismBar always works.
            std::thread::sleep(std::time::Duration::from_millis(120));
            let (fg_after, fg_pid) = unsafe {
                let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
                let mut fpid = 0u32;
                if !fg.0.is_null() {
                    windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(fg, Some(&mut fpid));
                }
                (fg.0 as isize, fpid)
            };
            let target_claimed_focus = (target_pid != 0 && fg_pid == target_pid)
                || (fg_after != 0 && fg_after != fg_before && fg_pid != 0 && fg_pid != own_pid);
            if target_claimed_focus {
                return Ok(());
            }
        }
        system_widgets::activate_tray_app(hwnd, &exe_path)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn pin_tray_icon(
    app: AppHandle,
    state: State<AppState>,
    key: String,
    order: Vec<String>,
) -> Result<TestBarConfig, String> {
    let (updated, _) =
        mutate_config_and_emit(&app, &state, |cfg| config::pin_tray_key(cfg, &key, &order))?;
    Ok(updated)
}

#[tauri::command]
fn unpin_tray_icon(
    app: AppHandle,
    state: State<AppState>,
    key: String,
) -> Result<TestBarConfig, String> {
    let (updated, _) =
        mutate_config_and_emit(&app, &state, |cfg| config::unpin_tray_key(cfg, &key))?;
    Ok(updated)
}

/// A tray icon dragged out of the `^` window: that window captures the pointer, so the panel
/// learns where the cursor is from here. Returns whether the cursor is over the panel.
#[tauri::command]
fn tray_drag_to_taskbar(app: AppHandle, key: String, phase: String) -> bool {
    let Some(rect) = app
        .get_webview_window("taskbar")
        .and_then(|w| win_hwnd(&w))
        .and_then(win_shell::get_window_pixel_rect)
    else {
        return false;
    };
    let Some((cx, cy)) = win_shell::current_cursor_pos() else {
        return false;
    };
    let over = cx >= rect.left && cx < rect.right && cy >= rect.top && cy < rect.bottom;
    let _ = app.emit_to(
        "taskbar",
        "tray-drag",
        serde_json::json!({
            "key": key,
            "phase": phase,
            "over": over,
            "x": cx - rect.left,
        }),
    );
    over
}

#[tauri::command]
async fn end_tray_app_task(pids: Vec<u32>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || system_widgets::end_tray_app_task(&pids))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn open_native_windows_tray(app: AppHandle) -> Result<(), String> {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        close_start_and_flyout(&h, false, true);
    });
    tauri::async_runtime::spawn_blocking(system_widgets::trigger_native_tray_overflow)
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrayIconLocalRect {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

#[tauri::command]
async fn open_tray_app_native_menu(
    app: AppHandle,
    name: String,
    initial_tooltip: Option<String>,
    exe_path: String,
    pid: u32,
    tray_icon_id: Option<String>,
    icon_local_rect: Option<TrayIconLocalRect>,
) -> Result<bool, String> {
    let _ = initial_tooltip;
    // Capture cursor position immediately while still on the right-clicked tray icon.
    let cursor = unsafe {
        let mut pt = windows::Win32::Foundation::POINT::default();
        if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    };

    let app_for_dispatch = app.clone();
    let tray_id_clone = tray_icon_id.clone();
    let exe_clone = exe_path.clone();
    let name_clone = name.clone();

    // First verify TraySpy has a live callback & resolve validated `(target_hwnd, target_pid)`
    // BEFORE altering flyout Z-order so non-live icons open PrismBar's own menu in-place with
    // zero flicker or closing.
    let live_target = tauri::async_runtime::spawn_blocking(move || {
        tray_spy::resolve_live_icon_target(
            tray_id_clone.as_deref(),
            pid,
            &exe_clone,
            &name_clone,
        )
    })
    .await
    .unwrap_or(None);

    let Some((target_hwnd, target_pid)) = live_target else {
        return Ok(false);
    };

    let from_overflow = lock_unpoisoned(&app.state::<AppState>().coordinator).active_flyout()
        == Some(FlyoutKind::Tray);

    let exe_for_pids = exe_path.clone();
    let (target_pids, pre_baseline) = tauri::async_runtime::spawn_blocking(move || {
        let pids = tray_spy::collect_related_tray_pids(target_pid, &exe_for_pids);
        let baseline = if from_overflow {
            Some(tray_spy::snapshot_tray_popup_baseline_for_pids(&pids))
        } else {
            None
        };
        (pids, baseline)
    })
    .await
    .unwrap_or_else(|_| (vec![target_pid], None));

    if from_overflow {
        // Best-path Architecture A2:
        // 1. Keep `^` open & topmost before dispatch (ZERO cross-thread SetWindowPos / zero 250ms
        //    Main Thread lockup!). Native `#32768` & WPF/WinUI popups render above `^` naturally.
        // 2. Grant foreground directly from UI thread while `flyout` is foreground, then dispatch
        //    callback directly from Medium-IL (falling back to Helper ONLY on `ERROR_ACCESS_DENIED`).
        // 3. Only if `tray_menu_session` detects a non-topmost target popup (e.g. Qt/Telegram),
        //    reactively demote `flyout` asynchronously (non-blocking) and restore topmost on exit.
        let session_gen = tray_menu_session::begin_session();
        let baseline = pre_baseline.unwrap_or_else(|| {
            tray_spy::snapshot_tray_popup_baseline_for_pids(&target_pids)
        });

        let (prep_tx, prep_rx) =
            std::sync::mpsc::sync_channel::<(isize, PixelRect)>(1);
        let h_prep = app.clone();
        let cursor_for_prep = cursor;
        if app
            .run_on_main_thread(move || {
                let st = h_prep.state::<AppState>();
                let fly_hwnd = h_prep
                    .get_webview_window("flyout")
                    .and_then(|w| win_hwnd(&w))
                    .unwrap_or(0);
                let fly_rect = if fly_hwnd != 0 {
                    win_shell::get_window_pixel_rect(fly_hwnd)
                } else {
                    None
                }
                .or_else(|| lock_unpoisoned(&st.last_flyout_bounds).map(|(_, r)| r))
                .unwrap_or_else(|| PixelRect::new(0, 0, 0, 0));

                // Compute exact physical screen rect of the clicked icon for `Shell_NotifyIconGetRect`
                // (`dwData == 3`, used by Electron `tray.getBounds()`), accounting for effective_scale.
                let eff_scale = lock_unpoisoned(&st.active_flyout_metrics)
                    .map(|m| m.scale_factor)
                    .filter(|s| s.is_finite() && *s > 0.25)
                    .unwrap_or(1.0);
                if let Some(loc) = icon_local_rect.filter(|r| {
                    r.left.is_finite()
                        && r.top.is_finite()
                        && r.right.is_finite()
                        && r.bottom.is_finite()
                        && r.right > r.left
                        && r.bottom > r.top
                        && fly_rect.width() > 0
                }) {
                    let pl = fly_rect.left + (loc.left * eff_scale).round() as i32;
                    let pt = fly_rect.top + (loc.top * eff_scale).round() as i32;
                    let pr = fly_rect.left + (loc.right * eff_scale).round() as i32;
                    let pb = fly_rect.top + (loc.bottom * eff_scale).round() as i32;
                    tray_spy::set_active_tray_icon_rect(pl, pt, pr, pb, None);
                } else if let Some((cx, cy)) = cursor_for_prep {
                    tray_spy::set_active_tray_icon_rect(
                        cx.saturating_sub(17),
                        cy.saturating_sub(17),
                        cx.saturating_add(17),
                        cy.saturating_add(17),
                        None,
                    );
                }

                let _ = win_shell::grant_tray_foreground_no_show(target_hwnd, target_pid);
                let _ = prep_tx.send((fly_hwnd, fly_rect));
            })
            .is_err()
        {
            tray_menu_session::abort_session_if_gen(session_gen);
            return Ok(false);
        }

        let prep = tauri::async_runtime::spawn_blocking(move || {
            prep_rx.recv_timeout(std::time::Duration::from_millis(250)).ok()
        })
        .await
        .ok()
        .flatten();

        let Some((fly_hwnd, fly_rect)) = prep else {
            let _ = tray_menu_session::abort_session_if_gen(session_gen);
            return Ok(false);
        };

        let dispatched = tauri::async_runtime::spawn_blocking(move || {
            let t_dispatch = win_shell::monotonic_tick_ms();

            let posted_ok = match tray_spy::dispatch_live_tray_action(
                tray_icon_id.as_deref(),
                pid,
                &exe_path,
                &name,
                tray_spy::TrayClickAction::RightClick,
                cursor,
            ) {
                tray_spy::TrayActionDispatchResult::Delivered => true,
                tray_spy::TrayActionDispatchResult::NeedsElevatedHelper {
                    hwnd,
                    expected_pid,
                    callback_msg,
                    uid,
                    version,
                    cursor_x,
                    cursor_y,
                    action,
                } => {
                    let helper = Arc::clone(&app_for_dispatch.state::<AppState>().helper);
                    helper
                        .invoke_tray_callback(
                            hwnd,
                            expected_pid,
                            callback_msg,
                            uid,
                            version,
                            cursor_x,
                            cursor_y,
                            action,
                        )
                        .is_ok()
                }
                tray_spy::TrayActionDispatchResult::Failed(_)
                | tray_spy::TrayActionDispatchResult::NotFound => false,
            };

            if !posted_ok {
                let _ = tray_menu_session::abort_session_if_gen(session_gen);
                return Ok(false);
            }

            let flyout_was_demoted = Arc::new(AtomicBool::new(false));
            let demoted_for_react = Arc::clone(&flyout_was_demoted);
            let h_demote = app_for_dispatch.clone();
            let h_end = app_for_dispatch.clone();
            tray_menu_session::spawn_menu_watcher(
                tray_menu_session::TrayMenuWatchParams {
                    gen: session_gen,
                    target_pids,
                    target_hwnd,
                    fly_hwnd,
                    fly_rect,
                    baseline,
                    t_dispatch,
                },
                move || {
                    if fly_hwnd == 0 {
                        return;
                    }
                    demoted_for_react.store(true, Ordering::Release);
                    let h = h_demote.clone();
                    let _ = h_demote.run_on_main_thread(move || {
                        if !tray_menu_session::is_active() {
                            return;
                        }
                        if lock_unpoisoned(&h.state::<AppState>().coordinator).active_flyout()
                            == Some(FlyoutKind::Tray)
                        {
                            win_shell::set_window_topmost_noactivate(fly_hwnd, false);
                            backdrop::set_topmost("flyout", fly_hwnd, false);
                        }
                    });
                },
                move |outcome| {
                    let h = h_end.clone();
                    let was_demoted = flyout_was_demoted.load(Ordering::Acquire);
                    let _ = h_end.run_on_main_thread(move || {
                        if tray_menu_session::is_active() {
                            return;
                        }
                        let still_tray =
                            lock_unpoisoned(&h.state::<AppState>().coordinator).active_flyout()
                                == Some(FlyoutKind::Tray);
                        if !still_tray {
                            return;
                        }
                        match outcome {
                            tray_menu_session::MenuEndOutcome::KeepTrayOpen => {
                                if was_demoted && fly_hwnd != 0 {
                                    win_shell::set_window_topmost_noactivate(fly_hwnd, true);
                                    backdrop::set_topmost("flyout", fly_hwnd, true);
                                }
                            }
                            tray_menu_session::MenuEndOutcome::CloseTrayNoFocusRestore => {
                                close_start_and_flyout(&h, false, true);
                            }
                        }
                    });
                },
            );

            Ok(true)
        })
        .await
        .unwrap_or(Ok(false));

        return dispatched;
    }

    // `!from_overflow` (`TrayPins` directly on taskbar): close any open Start/Flyout first,
    // transfer foreground via helper / `force_focus_window`, and post the live tray callback.
    if let Some((cx, cy)) = cursor {
        tray_spy::set_active_tray_icon_rect(
            cx.saturating_sub(16),
            cy.saturating_sub(16),
            cx.saturating_add(16),
            cy.saturating_add(16),
            Some(5_000),
        );
    }
    {
        let (prep_tx, prep_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let h_prep = app.clone();
        if app
            .run_on_main_thread(move || {
                close_start_and_flyout_immediate(&h_prep);
                let _ = win_shell::grant_tray_foreground_no_show(target_hwnd, target_pid);
                let _ = prep_tx.send(());
            })
            .is_ok()
        {
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let _ = prep_rx.recv_timeout(std::time::Duration::from_millis(200));
            })
            .await;
        }
    }

    let dispatched = tauri::async_runtime::spawn_blocking(move || {
        let helper = Arc::clone(&app_for_dispatch.state::<AppState>().helper);

        let posted_ok = match tray_spy::dispatch_live_tray_action(
            tray_icon_id.as_deref(),
            pid,
            &exe_path,
            &name,
            tray_spy::TrayClickAction::RightClick,
            cursor,
        ) {
            tray_spy::TrayActionDispatchResult::Delivered => true,
            tray_spy::TrayActionDispatchResult::NeedsElevatedHelper {
                hwnd,
                expected_pid,
                callback_msg,
                uid,
                version,
                cursor_x,
                cursor_y,
                action,
            } => helper
                .invoke_tray_callback(
                    hwnd,
                    expected_pid,
                    callback_msg,
                    uid,
                    version,
                    cursor_x,
                    cursor_y,
                    action,
                )
                .is_ok(),
            tray_spy::TrayActionDispatchResult::Failed(_)
            | tray_spy::TrayActionDispatchResult::NotFound => false,
        };

        Ok(posted_ok)
    })
    .await
    .unwrap_or(Ok(false));

    dispatched
}

#[tauri::command]
async fn empty_recycle_bin() -> Result<QuickTogglesState, String> {
    tauri::async_runtime::spawn_blocking(quick_toggles::empty_recycle_bin_and_refresh)
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn open_screen_snip(app: AppHandle) -> Result<(), String> {
    let builtin_enabled = {
        let st = app.state::<AppState>();
        let enabled = lock_unpoisoned(&st.config).screenshots.enabled;
        enabled
    };
    if builtin_enabled {
        let h = app.clone();
        let _ = app.run_on_main_thread(move || {
            close_start_and_flyout(&h, true, true);
        });
        return tools_commands::trigger_builtin_screenshot(&app, tools_config::CaptureMode::Region);
    }
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        close_start_and_flyout(&h, true, true);
    });
    std::thread::sleep(std::time::Duration::from_millis(120));
    tauri::async_runtime::spawn_blocking(system_widgets::open_screen_snip)
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn trigger_screenshot(app: AppHandle) -> Result<(), String> {
    open_screen_snip(app).await
}

#[tauri::command]
async fn get_network_snapshot(probe_ping: Option<bool>) -> Result<NetworkSnapshot, String> {
    let do_probe = probe_ping.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || CollectorService::sample_network(do_probe))
        .await
        .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn get_quick_toggles_state() -> Result<QuickTogglesState, String> {
    tauri::async_runtime::spawn_blocking(quick_toggles::get_quick_toggles_state)
        .await
        .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
async fn set_keep_awake(enable: bool) -> Result<QuickTogglesState, String> {
    tauri::async_runtime::spawn_blocking(move || quick_toggles::set_keep_awake(enable))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn set_power_plan(plan: String) -> Result<QuickTogglesState, String> {
    tauri::async_runtime::spawn_blocking(move || quick_toggles::set_power_plan(&plan))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn get_session_alerts() -> Vec<SessionAlert> {
    system_widgets::get_session_alerts()
}

#[tauri::command]
fn clear_session_alerts(app: AppHandle) -> Vec<SessionAlert> {
    let list = system_widgets::clear_session_alerts();
    let _ = app.emit_to("flyout", "session-alerts-updated", &list);
    list
}

#[tauri::command]
async fn open_windows_notifications(app: AppHandle) -> Result<(), String> {
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        close_start_and_flyout(&h, false, true);
    });
    tauri::async_runtime::spawn_blocking(system_widgets::open_windows_notifications)
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
async fn get_network_info() -> Result<NetworkInfo, String> {
    tauri::async_runtime::spawn_blocking(system_widgets::get_network_info)
        .await
        .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
fn power_action(action: String) -> Result<(), String> {
    system_widgets::system_power_action(&action)
}

#[tauri::command]
async fn run_winx_action(app: AppHandle, action: String) -> Result<(), String> {
    let action_trimmed = action.trim();
    let (win_e_on, tm_on) = {
        let st = app.state::<AppState>();
        let cfg = lock_unpoisoned(&st.config);
        (cfg.hotkeys.win_e, cfg.hotkeys.ctrl_shift_esc)
    };
    let route_to_obsidian_explorer = action_trimmed.eq_ignore_ascii_case("explorer") && win_e_on;
    let route_to_obsidian_tm = action_trimmed.eq_ignore_ascii_case("task_manager") && tm_on;

    if route_to_obsidian_explorer {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
        let h = app.clone();
        app.run_on_main_thread(move || {
            close_start_and_flyout(&h, true, true);
            let res = show_shell_window_internal(&h, "explorer").map(|_| ());
            let _ = tx.send(res);
        })
        .map_err(|e| format!("Не удалось открыть Obsidian Explorer: {e}"))?;
        return tauri::async_runtime::spawn_blocking(move || {
            rx.recv_timeout(std::time::Duration::from_secs(3))
                .map_err(|_| "Не удалось открыть Obsidian Explorer".to_string())?
        })
        .await
        .map_err(|e| format!("task join error: {e}"))?;
    }

    if route_to_obsidian_tm {
        return open_task_manager(app, Some("processes".to_string()), None).await;
    }

    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        close_start_and_flyout(&h, true, true);
    });
    if action == "desktop" {
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    }
    tauri::async_runtime::spawn_blocking(move || system_widgets::execute_winx_action(&action))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
fn restore_windows_taskbar_and_exit(app: AppHandle) {
    shutdown_shell_subsystems(&app, false);
    app.exit(0);
}

#[tauri::command]
async fn get_icon_for_path(app: AppHandle, path: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        windows_tracker::extract_icon_for_path_cached(&path, &state.icon_cache)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
fn get_app_version(app: AppHandle) -> String {
    updater::current_app_version(&app)
}

#[tauri::command]
async fn check_for_updates(app: AppHandle) -> Result<updater::UpdateCheckResult, String> {
    updater::check_for_updates(&app).await
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    let app_for_cleanup = app.clone();
    updater::download_and_install_update(&app, move || {
        shutdown_shell_subsystems(&app_for_cleanup, true);
    })
    .await
}

pub fn run_watchdog_mode(args: WatchdogArgs) {
    win_shell::run_watchdog(args);
}

pub fn run_helper_cli_mode(cli: elevated_helper::HelperCli) -> i32 {
    elevated_helper::run_helper_cli(cli)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaintenanceCli {
    NotMaintenance,
    PrepareUpdate,
    UninstallCleanup,
}

/// Parses installer/uninstaller maintenance flags (`--prepare-update`, `--uninstall-cleanup`)
/// before WebView2 initialization so NSIS hooks execute cleanly in milliseconds.
pub fn parse_maintenance_cli_args(args: &[String]) -> MaintenanceCli {
    for arg in args.iter().skip(1) {
        if arg == "--uninstall-cleanup" {
            return MaintenanceCli::UninstallCleanup;
        }
        if arg == "--prepare-update" {
            return MaintenanceCli::PrepareUpdate;
        }
    }
    MaintenanceCli::NotMaintenance
}

fn stop_running_prismbar_and_helper() {
    if default_explorer::request_graceful_exit_running_prismbar() {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while std::time::Instant::now() < deadline {
            if let Ok(Some(guard)) = win_shell::SingleInstanceGuard::acquire() {
                drop(guard);
                // Give companion --watchdog time to observe the clean-exit event and exit.
                std::thread::sleep(std::time::Duration::from_millis(150));
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
    let _ = elevated_helper::shutdown_helper_and_wait(std::time::Duration::from_secs(2));
}

/// Terminates every other process running from this exact executable (hung UI, companion
/// watchdog). Used on full uninstall so nothing can re-hide the taskbar after restoration.
fn terminate_other_instances_of_current_exe() {
    let Ok(self_exe) = std::env::current_exe() else {
        return;
    };
    let want = elevated_helper::normalize_canonical_exe_path(&self_exe.to_string_lossy());
    let mut system = sysinfo::System::new();
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    for (pid, process) in system.processes() {
        let same_exe = process.exe().is_some_and(|exe| {
            elevated_helper::normalize_canonical_exe_path(&exe.to_string_lossy()) == want
        });
        if same_exe && pid.as_u32() != std::process::id() && process.kill() {
            let _ = process.wait();
        }
    }
}

/// `--uninstall-cleanup` exit code: the elevated helper task survived (UAC was declined).
/// `nsis/hooks.nsh` offers a retry on this value.
pub const UNINSTALL_EXIT_HELPER_STILL_REGISTERED: i32 = 2;

pub fn run_maintenance_cli_mode(mode: MaintenanceCli) -> i32 {
    match mode {
        MaintenanceCli::NotMaintenance => 0,
        MaintenanceCli::PrepareUpdate => {
            stop_running_prismbar_and_helper();
            0
        }
        MaintenanceCli::UninstallCleanup => {
            stop_running_prismbar_and_helper();
            // A hung instance that ignored the graceful exit must die BEFORE restoration,
            // otherwise it can re-hide the taskbar and then be killed by NSIS with its watchdog.
            terminate_other_instances_of_current_exe();
            default_explorer::unregister_default_file_manager();
            let _ = config::set_windows_autostart(false);
            let helper_registered = || {
                elevated_helper::query_helper_task_state()
                    != elevated_helper::HelperTaskRegistrationState::Absent
            };
            let mut code = 0;
            if helper_registered() {
                let _ = elevated_helper::launch_self_elevated("--unregister-helper", true);
                if helper_registered() {
                    code = UNINSTALL_EXIT_HELPER_STILL_REGISTERED;
                }
            }
            win_shell::restore_native_taskbar_if_hidden();
            code
        }
    }
}

pub fn run(hide_native: bool) {
    // Acquire single-instance mutex BEFORE any shell mutation, work-area capture,
    // panic hook installation, or watchdog spawning (AD-2).
    let _single_instance = match win_shell::SingleInstanceGuard::acquire() {
        Ok(Some(guard)) => guard,
        Ok(None) | Err(_) => return,
    };

    if hide_native {
        win_shell::ensure_process_dpi_aware();
        let captured_wa =
            win_shell::capture_and_persist_original_workarea().map(|snap| snap.work_area);
        win_shell::install_panic_restore_hook();
        win_shell::spawn_watchdog(captured_wa);
    }

    // Load or migrate Ecosystem Theme Profile (`%APPDATA%\ObsidianShell\theme.json`) BEFORE
    // `config::load_config()` so first-run migration reads legacy visual fields prior to rewrite (AD-8).
    let initial_theme_service = ThemeService::load_or_init();
    if let Some(notice) = initial_theme_service.peek_recovery_notice() {
        let _ = system_widgets::push_session_alert(
            "warn",
            "Профиль темы восстановлен",
            Some(notice.message.clone()),
        );
    }
    let initial_backdrop_style = BackdropStyle::from_theme(&initial_theme_service.snapshot());
    let theme_service = Arc::new(Mutex::new(initial_theme_service));

    let initial_cfg = config::load_config();
    media::set_ignored_media_apps(initial_cfg.ignored_media_apps.clone());
    let initial_autostart = initial_cfg.autostart;
    let initial_clipboard_settings = initial_cfg.clipboard.clone();
    let initial_pinned_clipboard = initial_cfg.pinned_clipboard.clone();
    let initial_pinned_clipboard_images = initial_cfg.pinned_clipboard_images.clone();
    let initial_hotkeys = initial_cfg.hotkeys.clone();
    let initial_tm_poll_ms = initial_cfg.task_manager.poll_interval_ms;
    let initial_hotkey_mask = win_shell::hotkey_mask_from_settings(&initial_hotkeys);
    let initial_osd_swallow = initial_cfg.osd.enabled && initial_cfg.osd.volume;
    win_shell::set_keep_native_secondary_taskbar(
        win_shell::secondary_native_taskbar_should_stay_visible(&initial_cfg.secondary_taskbar_mode),
    );
    win_shell::set_hotkey_router_mask(initial_hotkey_mask);
    win_shell::set_osd_swallow_volume_keys(initial_osd_swallow);
    let initial_relay_mask = current_hotkey_and_osd_relay_mask();
    let helper_runtime = HelperRuntime::new(elevated_helper::HELPER_VERSION, initial_relay_mask);
    let tm_poller = Arc::new(TaskManagerPollerControl::new(initial_tm_poll_ms));

    let overlay_open = Arc::new(AtomicBool::new(false));
    let fullscreen_suppressed = Arc::new(AtomicBool::new(false));
    let secondary_fullscreen_suppressed = Arc::new(AtomicBool::new(false));
    let secondary_taskbar_visible = Arc::new(AtomicBool::new(false));
    let tray_cache_warmed = Arc::new(AtomicBool::new(false));
    let flyout_anim_gen = Arc::new(AtomicU64::new(0));
    let start_anim_gen = Arc::new(AtomicU64::new(0));
    let taskbar_anim_gen = Arc::new(AtomicU64::new(0));
    let secondary_taskbar_anim_gen = Arc::new(AtomicU64::new(0));
    let start_backdrop_shown_gen = Arc::new(AtomicU64::new(u64::MAX));
    let flyout_backdrop_shown_gen = Arc::new(AtomicU64::new(u64::MAX));
    let flyout_glide_gen = Arc::new(AtomicU64::new(0));
    let frameless_resize_gen = Arc::new(AtomicU64::new(0));
    let last_external_fg = Arc::new(AtomicIsize::new(0));
    let suppress_native_start_auto_open_until_ms =
        Arc::new(AtomicU64::new(monotonic_ms().saturating_add(2000)));
    let index_refresh_running = Arc::new(AtomicBool::new(false));
    let start_hydration_running = Arc::new(AtomicBool::new(false));
    win_shell::set_overlay_open_hint(false);
    let theme_for_watcher = Arc::clone(&theme_service);
    let app_state = AppState {
        config: Mutex::new(initial_cfg),
        theme: theme_service,
        theme_watcher: Mutex::new(None),
        icon_cache: Mutex::new(IconCache::default()),
        icon_sources: Mutex::new(HashMap::new()),
        last_window_groups: Mutex::new(Vec::new()),
        cached_tray_apps: Mutex::new(Vec::new()),
        tray_cache_warmed: Arc::clone(&tray_cache_warmed),
        jump_list_cache: Mutex::new(HashMap::new()),
        last_audio_state: Mutex::new(None),
        installed_apps: Mutex::new(Vec::new()),
        indexed_files: Mutex::new(Vec::new()),
        steam_games: Mutex::new(Vec::new()),
        hide_native,
        coordinator: Mutex::new(WindowCoordinator::new()),
        overlay_open: Arc::clone(&overlay_open),
        fullscreen_suppressed: Arc::clone(&fullscreen_suppressed),
        secondary_fullscreen_suppressed: Arc::clone(&secondary_fullscreen_suppressed),
        taskbar_content_width: Mutex::new(620),
        secondary_taskbar_content_width: Mutex::new(None),
        secondary_taskbar_visible: Arc::clone(&secondary_taskbar_visible),
        primary_taskbar_raster_dpi: AtomicU32::new(0),
        secondary_taskbar_raster_dpi: AtomicU32::new(0),
        last_flyout_req: Mutex::new(None),
        last_flyout_bounds: Mutex::new(None),
        active_start_metrics: Mutex::new(None),
        active_flyout_metrics: Mutex::new(None),
        last_start_rect: Mutex::new(None),
        last_emitted_start_surface: Mutex::new(coordinator::StartSurfaceStateDto::default()),
        start_sent: Mutex::new(StartSentSnapshot::default()),
        flyout_sent_audio: Mutex::new(None),
        flyout_sent_media_sig: Mutex::new(None),
        pending_start_exit: Mutex::new(None),
        pending_flyout_exit: Mutex::new(None),
        flyout_anim_gen: Arc::clone(&flyout_anim_gen),
        start_anim_gen: Arc::clone(&start_anim_gen),
        taskbar_anim_gen: Arc::clone(&taskbar_anim_gen),
        secondary_taskbar_anim_gen: Arc::clone(&secondary_taskbar_anim_gen),
        start_backdrop_shown_gen: Arc::clone(&start_backdrop_shown_gen),
        flyout_backdrop_shown_gen: Arc::clone(&flyout_backdrop_shown_gen),
        flyout_glide_gen: Arc::clone(&flyout_glide_gen),
        frameless_resize_gen: Arc::clone(&frameless_resize_gen),
        dpi_override: AtomicU32::new(0),
        last_external_fg: Arc::clone(&last_external_fg),
        suppress_native_start_auto_open_until_ms: Arc::clone(
            &suppress_native_start_auto_open_until_ms,
        ),
        index_refresh_running: Arc::clone(&index_refresh_running),
        start_hydration_running: Arc::clone(&start_hydration_running),
        explorer_services: Arc::new(file_explorer::ExplorerRuntimeServices::new()),
        helper: Arc::clone(&helper_runtime),
        tm_poller: Arc::clone(&tm_poller),
        lock_scans: Arc::new(locks_startup::LockScanCoordinator::new()),
        alttab_session: Mutex::new(AltTabSession::new()),
        osd_session: Mutex::new(OsdSessionState::new()),
        osd_monitor_is_primary: Arc::new(AtomicBool::new(true)),
        osd_layout_hint_ms: Arc::new(AtomicU64::new(TIMESTAMP_NONE)),
        osd_last_layout: Mutex::new(system_widgets::get_keyboard_layout_with_hwnd()),
        osd_last_volume_push_ms: Arc::new(AtomicU64::new(TIMESTAMP_NONE)),
        osd_volume_step_seq: Arc::new(AtomicU64::new(0)),
        osd_media_pending_seq: Arc::new(AtomicU64::new(0)),
        alttab_prev_fg: Arc::new(AtomicIsize::new(0)),
        overlay_prev_fg: Arc::new(AtomicIsize::new(0)),
        clipboard_prev_fg: Arc::new(AtomicIsize::new(0)),
        clipboard_open_seq: Arc::new(AtomicU64::new(0)),
        clipboard_opened_at_ms: Arc::new(AtomicU64::new(0)),
        clipboard_dismissed_at_ms: Arc::new(AtomicU64::new(0)),
        clipboard_sent_sig: Mutex::new(None),
        explorer_handoff_acks: Mutex::new(HashMap::new()),
        explorer_handoff_seq: AtomicU64::new(1),
    };
    let explorer_for_prismql = Arc::clone(&app_state.explorer_services);

    let app = tauri::Builder::default()
        // Critical Windows 11 + tao invariant (`tauri-apps/wry#1761`): tao's default
        // `DeviceEventFilter::Unfocused` registers foreground Raw Input (`RegisterRawInputDevices`)
        // for keyboards/mice, which causes Windows to skip our process's own `WH_KEYBOARD_LL` hook
        // whenever `start` or `flyout` has focus — leaking `VK_LWIN` straight to native Windows Start.
        // `DeviceEventFilter::Always` maps to `RIDEV_REMOVE` so `WH_KEYBOARD_LL` fires 100% reliably
        // even while PrismBar's own WebView2 overlays hold foreground focus.
        .device_event_filter(tauri::DeviceEventFilter::Always)
        .register_asynchronous_uri_scheme_protocol("prismql", move |_ctx, req, responder| {
            let services = Arc::clone(&explorer_for_prismql);
            let method = req.method().as_str().to_string();
            let uri_path = req.uri().path().to_string();
            let range_header = req
                .headers()
                .get("range")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let origin_header = req
                .headers()
                .get("origin")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            tauri::async_runtime::spawn_blocking(move || {
                let res = services.handle_prismql_request(
                    &method,
                    &uri_path,
                    range_header.as_deref(),
                    origin_header.as_deref(),
                );
                let mut builder = tauri::http::Response::builder().status(res.status);
                for (k, v) in res.headers {
                    builder = builder.header(k, v);
                }
                let http_resp = builder.body(res.body).unwrap_or_else(|_| {
                    tauri::http::Response::builder()
                        .status(500)
                        .body(Vec::new())
                        .expect("empty 500 response")
                });
                responder.respond(http_resp);
            });
        })
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(|window, event| {
            let lbl = window.label();
            if lbl == coordinator::SCREENSHOT_EDITOR_LABEL {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let app = window.app_handle().clone();
                    let h = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        hide_screenshot_editor_window_crate(&h);
                    });
                }
            }
        })
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            get_config,
            get_theme_profile,
            update_theme_profile,
            reset_theme_profile,
            sync_theme_profile,
            save_theme_preset,
            apply_theme_preset,
            rename_theme_preset,
            delete_theme_preset,
            import_theme_profile_json,
            export_theme_profile_dialog,
            import_theme_profile_dialog,
            consume_theme_recovery_notice,
            set_bar_mode,
            set_secondary_taskbar_mode,
            set_autostart,
            set_appearance_settings,
            resize_taskbar_dock,
            toggle_start,
            get_start_surface_state,
            sync_start_surface_mode,
            open_start_settings,
            open_style_studio,
            settings_ready_ack,
            consume_pending_handoff,
            ack_explorer_handoff,
            start_frameless_resize,
            show_shell_window,
            hide_shell_window,
            minimize_shell_window,
            toggle_maximize_shell_window,
            set_shell_window_always_on_top,
            get_shell_window_state,
            set_hotkey_settings,
            set_alttab_settings,
            get_alttab_state,
            sync_alttab_thumbnails,
            alttab_select,
            alttab_commit,
            alttab_cancel,
            alttab_close_window,
            get_osd_state,
            set_osd_settings,
            trigger_osd_preview,
            open_task_manager,
            open_native_task_manager,
            set_task_manager_settings,
            get_unified_telemetry,
            get_performance_history,
            reset_network_session,
            get_sensor_layer_status,
            install_tier3_sensor,
            uninstall_tier3_sensor,
            get_task_manager_processes,
            get_process_details,
            tm_soft_close_process,
            tm_kill_process,
            tm_kill_process_tree,
            tm_suspend_resume_process,
            tm_set_process_priority,
            tm_restart_process,
            restart_windows_explorer,
            get_helper_status,
            register_elevated_helper,
            run_elevated_helper_once,
            unregister_elevated_helper,
            reconnect_elevated_helper,
            focus_process,
            inspect_lock,
            tm_start_lock_scan,
            tm_cancel_lock_scan,
            tm_pick_lock_target,
            tm_list_startup_entries,
            tm_toggle_startup_entry,
            tm_add_startup_program,
            tm_pick_startup_program,
            tm_edit_startup_args,
            tm_delete_startup_entry,
            tm_clean_broken_startup_entries,
            tm_acknowledge_startup_new,
            tm_open_startup_source,
            tm_open_startup_folder,
            open_flyout,
            surface_commit_ack,
            surface_exit_ack,
            get_backdrop_mode,
            animate_surface_in,
            animate_surface_out,
            dismiss_overlays,
            resize_flyout,
            close_flyout,
            close_osd,
            close_preview_if_outside,
            get_open_windows,
            get_icons,
            resolve_pin_icons,
            get_jump_list,
            get_window_thumbnail,
            focus_window,
            close_window_hwnd,
            snap_window,
            toggle_window_topmost,
            minimize_other_windows,
            kill_process_pid,
            kill_process_group,
            launch_item,
            launch_new_window,
            open_new_explorer_window,
            launch_combo,
            open_location,
            open_terminal_at,
            get_installed_apps,
            get_indexed_files,
            get_steam_games,
            load_game_cover,
            refresh_indexes,
            add_pin,
            update_pin,
            remove_pin,
            reorder_pins,
            move_pin_in_space,
            add_custom_space,
            update_custom_space,
            delete_custom_space,
            create_space,
            update_space,
            delete_space,
            reorder_spaces,
            set_space_widgets,
            set_space_widget_layout,
            set_taskbar_widgets,
            save_quick_notes_text,
            add_quick_todo,
            toggle_quick_todo,
            delete_quick_todo,
            clear_done_quick_todos,
            add_game_combo,
            update_game_combo,
            delete_game_combo,
            add_featured_game,
            update_featured_game,
            remove_featured_game,
            reorder_featured_games,
            pick_game_cover_image,
            hide_tray_app,
            restore_tray_app,
            restore_all_tray_apps,
            hide_battery_device,
            restore_battery_device,
            restore_all_battery_devices,
            record_frecency,
            pick_folder,
            pick_file,
            pick_custom_icon_image,
            export_config_dialog,
            import_config_dialog,
            get_audio_state,
            get_audio_peaks,
            get_audio_master_state,
            set_master_volume,
            set_mic_muted,
            set_session_volume,
            set_session_state,
            set_audio_device,
            set_input_device,
            get_media_state,
            media_action,
            seek_media,
            select_media_session,
            dismiss_media_session,
            get_telemetry,
            get_clipboard_history,
            get_clipboard_hud_state,
            get_clipboard_image,
            copy_to_clipboard,
            copy_clipboard_item,
            toggle_clip_pin,
            delete_clipboard_entry,
            set_clipboard_paused,
            get_clipboard_paused,
            close_clipboard_hud,
            set_clipboard_settings,
            paste_clipboard_entry,
            paste_clipboard_item,
            clear_unpinned_clips,
            get_keyboard_layout,
            switch_keyboard_layout,
            get_peripherals,
            get_peripheral_batteries,
            refresh_peripheral_batteries,
            list_directory,
            list_tagged_entries,
            get_file_thumbnails,
            fs_open_item,
            open_external_url,
            fs_create_folder,
            fs_create_file,
            fs_rename_item,
            fs_copy_files_to_clipboard,
            fs_set_clipboard_files,
            fs_get_clipboard_files,
            fs_clear_clipboard_if_cut,
            fs_trash_items,
            fs_delete_permanent,
            fs_undo_last,
            fs_get_undo_status,
            fs_start_transfer,
            fs_pause_transfer,
            fs_cancel_transfer,
            fs_resolve_transfer_conflict,
            fs_batch_rename,
            fs_get_properties,
            fs_set_attributes,
            fs_open_native_properties,
            fs_start_outbound_drag,
            fs_compress_to_zip,
            fs_extract_zip,
            fs_run_as_admin,
            fs_get_context_menu_extras,
            fs_open_with_app,
            fs_open_with_dialog,
            fs_invoke_shell_verb,
            fs_show_native_context_menu,
            fs_open_in_explorer,
            list_subfolders,
            eject_drive,
            save_explorer_session,
            set_explorer_restore_tabs,
            mutate_explorer_shared_state,
            search_user_paths,
            ignore_media_app,
            unignore_media_app,
            fs_compute_sha256,
            fs_cancel_sha256,
            fs_get_item_inspector,
            quicklook_open,
            quicklook_close,
            explorer_set_watched_paths,
            explorer_start_search,
            explorer_cancel_search,
            explorer_compute_folder_sizes,
            explorer_cancel_folder_sizes,
            get_weather,
            search_weather_cities,
            get_tray_apps,
            pin_tray_icon,
            unpin_tray_icon,
            tray_drag_to_taskbar,
            activate_tray_app,
            end_tray_app_task,
            open_native_windows_tray,
            open_tray_app_native_menu,
            empty_recycle_bin,
            open_screen_snip,
            trigger_screenshot,
            get_network_snapshot,
            get_quick_toggles_state,
            set_keep_awake,
            set_power_plan,
            get_session_alerts,
            clear_session_alerts,
            open_windows_notifications,
            get_network_info,
            power_action,
            run_winx_action,
            restore_windows_taskbar_and_exit,
            get_icon_for_path,
            get_app_version,
            check_for_updates,
            install_update,
            tools_commands::get_companion_status,
            tools_commands::enable_tool_with_handoff,
            tools_commands::revert_companion_handoff,
            tools_commands::set_window_snap_settings,
            tools_commands::get_window_snap_status,
            tools_commands::window_snap_save_preset_for_last_window,
            tools_commands::window_snap_save_preset_for_hwnd,
            tools_commands::window_snap_delete_preset,
            tools_commands::window_snap_set_exclusion,
            tools_commands::window_snap_exclude_last_window,
            tools_commands::window_snap_exclude_hwnd,
            tools_commands::window_snap_reset_learned,
            tools_commands::window_snap_undo_last,
            tools_commands::window_snap_center_last_window,
            tools_commands::set_screenshot_settings,
            tools_commands::set_screenshot_hotkey,
            tools_commands::get_screenshot_status,
            tools_commands::screenshot_capture,
            tools_commands::get_screenshot_pixels,
            tools_commands::screenshot_export,
            tools_commands::screenshot_ocr,
            tools_commands::screenshot_history_list,
            tools_commands::screenshot_history_thumb,
            tools_commands::screenshot_history_action,
            tools_commands::screenshot_history_clear,
            tools_commands::open_screenshot_gallery,
            tools_commands::close_screenshot_editor,
            tools_commands::screenshot_editor_ready,
            tools_commands::open_settings_section,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            backdrop::set_backdrop_style(initial_backdrop_style);
            {
                let initial_theme_snap = lock_unpoisoned(&app.state::<AppState>().theme).snapshot();
                native_gfx::theme_bridge::publish(
                    &initial_theme_snap.resolved_tokens,
                    initial_theme_snap.revision,
                );
            }
            tools_commands::init(&handle);

            // Live 40ms-debounced watcher on %APPDATA%\ObsidianShell\theme.json (AD-8)
            let h_theme = handle.clone();
            if let Ok(watcher) = theme_profile::start_theme_watcher(
                Arc::clone(&theme_for_watcher),
                move |ev| match ev {
                    ThemeWatchEvent::Updated(profile) => {
                        sync_backdrop_for_theme(&h_theme, &profile);
                        let _ = h_theme.emit("theme-updated", &profile);
                    }
                    ThemeWatchEvent::Recovered { profile, notice } => {
                        sync_backdrop_for_theme(&h_theme, &profile);
                        let _ = h_theme.emit("theme-updated", &profile);
                        let _ = system_widgets::push_session_alert(
                            "warn",
                            "Профиль темы восстановлен",
                            Some(notice.message.clone()),
                        );
                        emit_session_alerts_if_calendar_open(&h_theme);
                        let _ = h_theme.emit_to("start", "theme-recovery-notice", &notice);
                    }
                },
            ) {
                *lock_unpoisoned(&app.state::<AppState>().theme_watcher) = Some(watcher);
            }

            // Style & subclass all 4 pre-warmed transparent borderless shell windows
            if let Some(tb) = app.get_webview_window("taskbar") {
                if let Some(hwnd) = win_hwnd(&tb) {
                    windows_tracker::register_taskbar_chrome_hwnd(hwnd);
                    win_shell::style_overlay_window(hwnd, true);
                    win_shell::install_overlay_borderless_subclass(hwnd);
                    ensure_taskbar_dpi_only_scale(
                        &tb,
                        &app.state::<AppState>().primary_taskbar_raster_dpi,
                        primary_taskbar_dpi(&handle),
                    );
                    let mode = lock_unpoisoned(&app.state::<AppState>().config).bar_mode.clone();
                    if hide_native {
                        win_shell::hide_native_taskbar();
                        let h_appbar = handle.clone();
                        if let Err(err) = win_shell::start_appbar_message_window(
                            BarMode::from_config_str(&mode),
                            move |ev| {
                                let h = h_appbar.clone();
                                let _ = h_appbar.run_on_main_thread(move || match ev {
                                    ShellAppBarEvent::FullscreenHint(entering) => {
                                        let _ = reevaluate_fullscreen(&h, Some(entering));
                                    }
                                    ShellAppBarEvent::DwmCompositionChanged => {
                                        for label in [
                                            "taskbar",
                                            "taskbar-secondary",
                                            "start",
                                            "flyout",
                                            "alttab",
                                            "osd",
                                            "clipboard",
                                        ] {
                                            if let Some(win) = h.get_webview_window(label) {
                                                if let Some(w_hwnd) = win_hwnd(&win) {
                                                    win_shell::reapply_overlay_dwm_attributes(w_hwnd);
                                                    if label == "osd" {
                                                        win_shell::ensure_osd_non_activating_click_through(w_hwnd);
                                                    }
                                                }
                                            }
                                        }
                                        backdrop::recover_after_dwm_reset();
                                        let _ = reevaluate_fullscreen(&h, None);
                                    }
                                    ShellAppBarEvent::PositionChanged
                                    | ShellAppBarEvent::TaskbarCreated
                                    | ShellAppBarEvent::DisplayChanged
                                    | ShellAppBarEvent::DpiChanged(_) => {
                                        match ev {
                                            ShellAppBarEvent::DpiChanged(dpi) => {
                                                let st = h.state::<AppState>();
                                                st.set_dpi_override(dpi);
                                                st.primary_taskbar_raster_dpi.store(0, Ordering::Release);
                                                st.secondary_taskbar_raster_dpi.store(0, Ordering::Release);
                                                *lock_unpoisoned(&st.last_start_rect) = None;
                                            }
                                            ShellAppBarEvent::DisplayChanged => {
                                                let st = h.state::<AppState>();
                                                st.clear_dpi_override();
                                                st.primary_taskbar_raster_dpi.store(0, Ordering::Release);
                                                st.secondary_taskbar_raster_dpi.store(0, Ordering::Release);
                                                *lock_unpoisoned(&st.last_start_rect) = None;
                                            }
                                            ShellAppBarEvent::TaskbarCreated => {
                                                let st = h.state::<AppState>();
                                                st.suppress_native_start_auto_open_until_ms.store(
                                                    monotonic_ms().saturating_add(2000),
                                                    Ordering::Release,
                                                );
                                                let _ = system_widgets::push_session_alert(
                                                    "info",
                                                    "Проводник перезапущен",
                                                    Some("Панель PrismBar и рабочая область восстановлены".to_string()),
                                                );
                                                emit_session_alerts_if_calendar_open(&h);
                                                let helper_restart = Arc::clone(&st.helper);
                                                std::thread::spawn(move || {
                                                    std::thread::sleep(std::time::Duration::from_millis(850));
                                                    tray_spy::start_tray_spy_with_existing_callback();
                                                    std::thread::sleep(std::time::Duration::from_millis(200));
                                                    let _ = helper_restart.broadcast_taskbar_created();
                                                });
                                            }
                                            _ => {}
                                        }
                                        if matches!(
                                            ev,
                                            ShellAppBarEvent::DisplayChanged
                                                | ShellAppBarEvent::DpiChanged(_)
                                                | ShellAppBarEvent::TaskbarCreated
                                        ) {
                                            let _ = win_shell::request_reinstall_keyboard_hook_if_idle(
                                                monotonic_ms(),
                                            );
                                        }
                                        let actions = reevaluate_fullscreen(&h, None);
                                        // If fullscreen just exited, apply_coordinator_actions already
                                        // repositioned the taskbar with the latest DPI/mode/width before showing it.
                                        if actions.taskbar_visible != Some(true) {
                                            position_taskbar_window(&h);
                                        } else {
                                            let _ = win_shell::request_reinstall_keyboard_hook_if_idle(
                                                monotonic_ms(),
                                            );
                                        }
                                        if actions.secondary_taskbar_visible != Some(true) {
                                            sync_secondary_taskbar(&h);
                                        }
                                        if matches!(
                                            ev,
                                            ShellAppBarEvent::DisplayChanged
                                                | ShellAppBarEvent::DpiChanged(_)
                                        ) {
                                            relocate_visible_desktop_windows_on_display_change(&h);
                                        }
                                    }
                                });
                            },
                        ) {
                            shutdown_shell_subsystems(&handle, false);
                            return Err(err.into());
                        }
                        let h_tray_spy = handle.clone();
                        tray_spy::start_tray_spy(move || {
                            let _ = refresh_cached_tray_apps(&h_tray_spy, true);
                        });
                        let helper_initial = Arc::clone(&app.state::<AppState>().helper);
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(240));
                            let _ = helper_initial.broadcast_taskbar_created();
                        });
                    }
                    let _ = reevaluate_fullscreen(&handle, None);
                    position_taskbar_window(&handle);
                    if lock_unpoisoned(&app.state::<AppState>().coordinator).should_show_taskbar() {
                        set_webview_controller_visible(&tb, true);
                        win_shell::set_window_visible(hwnd, true, true);
                        backdrop::set_visible("taskbar", true);
                        backdrop::sync_z_order("taskbar", hwnd);
                    } else {
                        backdrop::set_visible("taskbar", false);
                        set_webview_controller_visible(&tb, false);
                        win_shell::set_window_visible(hwnd, false, true);
                        set_webview_memory_low(&tb, true);
                    }
                }
                let h_blur = handle.clone();
                tb.on_window_event(move |ev| {
                    if let tauri::WindowEvent::Focused(false) = ev {
                        let _ = win_shell::refresh_foreground_elevated_state();
                        let moved_to_shell =
                            is_focus_or_cursor_on_shell_surface(&h_blur, true, true);
                        dispatch_coordinator(&h_blur, None, |coord| {
                            coord.on_taskbar_focus_lost(moved_to_shell)
                        });
                    }
                });
            }

            if let Some(tb2) = app.get_webview_window("taskbar-secondary") {
                if let Some(hwnd) = win_hwnd(&tb2) {
                    windows_tracker::register_taskbar_chrome_hwnd(hwnd);
                    win_shell::style_overlay_window(hwnd, true);
                    win_shell::install_overlay_borderless_subclass(hwnd);
                    if let Some(sec_mon) = win_shell::secondary_monitor_rects().into_iter().next() {
                        ensure_taskbar_dpi_only_scale(
                            &tb2,
                            &app.state::<AppState>().secondary_taskbar_raster_dpi,
                            sec_mon.dpi,
                        );
                    }
                }
                set_webview_memory_low(&tb2, true);
                let h_blur = handle.clone();
                tb2.on_window_event(move |ev| {
                    if let tauri::WindowEvent::Focused(false) = ev {
                        let _ = win_shell::refresh_foreground_elevated_state();
                        let moved_to_shell =
                            is_focus_or_cursor_on_shell_surface(&h_blur, true, true);
                        dispatch_coordinator(&h_blur, None, |coord| {
                            coord.on_taskbar_focus_lost(moved_to_shell)
                        });
                    }
                });
            }
            sync_secondary_taskbar(&handle);

            if let Some(start_win) = app.get_webview_window("start") {
                if let Some(hwnd) = win_hwnd(&start_win) {
                    win_shell::style_overlay_window(hwnd, false);
                    win_shell::install_overlay_borderless_subclass(hwnd);
                    let _ = position_start_window_on_monitor(&handle, &start_win, hwnd, None);
                }
                set_webview_memory_low(&start_win, true);
                let h_blur = handle.clone();
                start_win.on_window_event(move |ev| match ev {
                    tauri::WindowEvent::Focused(true) => {
                        windows_tracker::clear_last_desktop_foreground();
                    }
                    tauri::WindowEvent::Focused(false) => {
                        let _ = win_shell::refresh_foreground_elevated_state();
                        let moved_to_shell =
                            is_focus_or_cursor_on_shell_surface(&h_blur, true, false);
                        dispatch_coordinator(&h_blur, None, |coord| {
                            coord.on_start_focus_lost_ex(monotonic_ms(), moved_to_shell)
                        });
                    }
                    _ => {}
                });
            }

            if let Some(fly_win) = app.get_webview_window("flyout") {
                if let Some(hwnd) = win_hwnd(&fly_win) {
                    win_shell::style_overlay_window(hwnd, false);
                    win_shell::install_overlay_borderless_subclass(hwnd);
                    win_shell::install_flyout_noactivate_subclass(hwnd);
                }
                set_webview_memory_low(&fly_win, true);
                let h_blur = handle.clone();
                fly_win.on_window_event(move |ev| match ev {
                    tauri::WindowEvent::Focused(true) => {
                        tray_menu_session::on_flyout_focused_true();
                        let is_interactive = {
                            let st = h_blur.state::<AppState>();
                            let coord = lock_unpoisoned(&st.coordinator);
                            coord
                                .active_flyout()
                                .is_some_and(|f| f != coordinator::FlyoutKind::Preview)
                        };
                        if is_interactive {
                            windows_tracker::clear_last_desktop_foreground();
                        }
                    }
                    tauri::WindowEvent::Focused(false) => {
                        if system_widgets::is_native_tray_probe_in_progress()
                            || tray_menu_session::should_suppress_flyout_blur()
                        {
                            return;
                        }
                        let _ = win_shell::refresh_foreground_elevated_state();
                        let moved_to_taskbar =
                            is_focus_or_cursor_on_shell_surface(&h_blur, false, false);
                        dispatch_coordinator(&h_blur, None, |coord| {
                            coord.on_flyout_focus_lost_ex(monotonic_ms(), moved_to_taskbar)
                        });
                    }
                    _ => {}
                });
            }

            // Persist monitor-relative desktop window geometry when native drag moves finish (AD-9 §1)
            let h_drag_commit = handle.clone();
            win_shell::set_desktop_bounds_commit_handler(move |label, _hwnd| {
                let h = h_drag_commit.clone();
                let _ = h_drag_commit.run_on_main_thread(move || {
                    persist_desktop_window_bounds(&h, label);
                });
            });
            let h_zoom_sync = handle.clone();
            win_shell::set_desktop_zoom_change_handler(move |label, hwnd, zoomed| {
                let h = h_zoom_sync.clone();
                let _ = h_zoom_sync.run_on_main_thread(move || {
                    if win_shell::is_window_zoomed(hwnd) != zoomed {
                        return;
                    }
                    let st = h.state::<AppState>();
                    {
                        let mut coord = lock_unpoisoned(&st.coordinator);
                        let _ = coord.set_shell_window_maximized(label, zoomed, None);
                    }
                    let (_, tokens) = st.current_backdrop_style_and_tokens();
                    let text_scale = win_shell::windows_text_scale_factor();
                    let sf = win_shell::monitor_work_area_for_hwnd(hwnd)
                        .map(|m| coordinator::compute_effective_scale(m.dpi, text_scale))
                        .unwrap_or_else(|| scale_factor(&h));
                    let radius = if zoomed {
                        0.0
                    } else {
                        (tokens.radius_chassis_px as f64 * sf) as f32
                    };
                    backdrop::update_surface_radius(label, radius);
                    win_shell::set_desktop_window_corner_preference(hwnd, !zoomed && radius >= 4.0);
                    win_shell::sync_desktop_window_rounded_region(hwnd, radius);
                    let _ = emit_shell_window_state(&h, &st, label);
                });
            });

            // Style, subclass, allowlist, & pre-warm PrismBar 2.0 desktop windows (`explorer`, `task_manager`)
            let setup_monitors = current_monitors_for_host();
            let setup_text_scale = win_shell::windows_text_scale_factor();
            for &desktop_label in coordinator::DESKTOP_WINDOW_LABELS {
                if let Some(win) = app.get_webview_window(desktop_label) {
                    if let Some(hwnd) = win_hwnd(&win) {
                        let saved = lock_unpoisoned(&app.state::<AppState>().config)
                            .shell_windows
                            .get(desktop_label)
                            .cloned();
                        let saved_aot = saved.as_ref().is_some_and(|s| s.always_on_top);
                        let resolved = coordinator::resolve_desktop_window_bounds(
                            saved.as_ref(),
                            desktop_window_default_size(desktop_label),
                            &setup_monitors,
                            setup_text_scale,
                        );
                        win_shell::style_desktop_window(hwnd, desktop_label, saved_aot);
                        windows_tracker::register_own_desktop_window(
                            hwnd,
                            desktop_label,
                            desktop_window_group_key(desktop_label),
                            desktop_window_display_name(desktop_label),
                        );
                        win_shell::set_window_bounds_atomic(
                            hwnd,
                            resolved.rect_px.left,
                            resolved.rect_px.top,
                            resolved.rect_px.width(),
                            resolved.rect_px.height(),
                            saved_aot,
                        );
                        sync_shell_window_backdrop(
                            &handle,
                            desktop_label,
                            hwnd,
                            resolved.rect_px,
                            resolved.effective_scale,
                            false,
                            resolved.maximized,
                        );
                    }
                    set_webview_memory_low(&win, true);
                    let desktop_hwnd_for_mru = win_hwnd(&win).unwrap_or(0);
                    let h_close = handle.clone();
                    win.on_window_event(move |ev| match ev {
                        tauri::WindowEvent::CloseRequested { api, .. } => {
                            api.prevent_close();
                            let h = h_close.clone();
                            let _ = h_close.run_on_main_thread(move || {
                                let _ = hide_shell_window_internal(&h, desktop_label);
                            });
                        }
                        tauri::WindowEvent::Focused(true) => {
                            if desktop_hwnd_for_mru != 0 {
                                windows_tracker::record_window_mru(desktop_hwnd_for_mru);
                            }
                        }
                        _ => {}
                    });
                }
            }

            // Style & pre-warm PrismBar 2.0 overlays (`alttab`, `osd`, `clipboard`) — `alttab` excluded from backdrop (AD-12)
            let _ = dwm_thumbs::prewarm();
            let primary_mon = active_monitor_for_overlay(&setup_monitors);
            for &overlay_label in coordinator::OVERLAY_WINDOW_LABELS {
                if let Some(win) = app.get_webview_window(overlay_label) {
                    if let Some(hwnd) = win_hwnd(&win) {
                        if overlay_label == "osd" {
                            // Manage `osd` styles strictly via `style_osd_window` (never via
                            // `win.set_ignore_cursor_events(true)`, which posts an async tao
                            // `apply_diff` that overwrites `GWL_STYLE` / `GWL_EXSTYLE` back to
                            // `WS_CAPTION | WS_SYSMENU | WS_EX_WINDOWEDGE` after setup finishes).
                            win_shell::style_osd_window(hwnd);
                        } else {
                            win_shell::style_overlay_window(hwnd, false);
                            win_shell::install_overlay_borderless_subclass(hwnd);
                        }
                        let (rect, sf) =
                            compute_overlay_window_rect(overlay_label, &primary_mon, setup_text_scale);
                        win_shell::set_window_bounds_atomic(
                            hwnd,
                            rect.left,
                            rect.top,
                            rect.width(),
                            rect.height(),
                            true,
                        );
                        sync_shell_window_backdrop(&handle, overlay_label, hwnd, rect, sf, false, false);
                        // Explicitly guarantee pre-warmed overlays (`osd`, `alttab`, `clipboard`) start
                        // truly hidden (`SW_HIDE`, `IsWindowVisible == false`) with detached DComp brush.
                        if !backdrop::is_backdrop_excluded_label(overlay_label) {
                            backdrop::set_visible(overlay_label, false);
                        }
                        if overlay_label == "osd" {
                            set_webview_controller_visible(&win, false);
                        }
                        win_shell::set_window_visible(hwnd, false, true);
                    }
                    set_webview_memory_low(&win, true);
                    let h_close = handle.clone();
                    win.on_window_event(move |ev| match ev {
                        tauri::WindowEvent::CloseRequested { api, .. } => {
                            api.prevent_close();
                            let h = h_close.clone();
                            let _ = h_close.run_on_main_thread(move || {
                                let _ = hide_shell_window_internal(&h, overlay_label);
                            });
                        }
                        tauri::WindowEvent::Focused(true) if overlay_label == "osd" => {
                            // Paranoid defense-in-depth: `osd` must NEVER hold foreground focus.
                            // If Windows or WebView2 somehow activates it, hand focus straight back.
                            let h = h_close.clone();
                            let _ = h_close.run_on_main_thread(move || {
                                if let Some(osd_hwnd) =
                                    h.get_webview_window("osd").and_then(|w| win_hwnd(&w))
                                {
                                    win_shell::ensure_osd_non_activating_click_through(osd_hwnd);
                                }
                                let st = h.state::<AppState>();
                                let restore_target = {
                                    let last_d = windows_tracker::last_desktop_foreground_hwnd();
                                    if last_d != 0 && win_shell::is_valid_focusable_window(last_d) {
                                        last_d
                                    } else {
                                        st.last_external_fg.load(Ordering::Acquire)
                                    }
                                };
                                if restore_target != 0
                                    && win_shell::is_valid_focusable_window(restore_target)
                                    && !excluded_shell_overlay_hwnds(&h).contains(&restore_target)
                                {
                                    win_shell::allow_set_foreground_any();
                                    windows_tracker::focus_or_toggle_window(restore_target, false);
                                }
                            });
                        }
                        tauri::WindowEvent::Focused(false) if overlay_label == "alttab" => {
                            let h = h_close.clone();
                            let _ = h_close.run_on_main_thread(move || {
                                let st = h.state::<AppState>();
                                let now = monotonic_ms();
                                if !lock_unpoisoned(&st.alttab_session)
                                    .should_cancel_on_focus_lost(now)
                                {
                                    return;
                                }
                                // Skip only when foreground still belongs to `alttab` itself (or its
                                // embedded WebView2 child HWND). Spurious blur during commit is already
                                // skipped because `handle_alttab_commit` closes `alttab_session` first.
                                if is_overlay_still_foreground(&h, "alttab") {
                                    return;
                                }
                                handle_alttab_cancel(&h, None, None);
                            });
                        }
                        tauri::WindowEvent::Focused(false) if overlay_label == "clipboard" => {
                            let h = h_close.clone();
                            let _ = h_close.run_on_main_thread(move || {
                                let st = h.state::<AppState>();
                                if !lock_unpoisoned(&st.coordinator).is_window_visible("clipboard") {
                                    return;
                                }
                                let opened_at = st.clipboard_opened_at_ms.load(Ordering::Acquire);
                                if monotonic_ms().saturating_sub(opened_at)
                                    < CLIPBOARD_DISMISS_DEBOUNCE_MS
                                {
                                    return;
                                }
                                if is_overlay_still_foreground(&h, "clipboard") {
                                    return;
                                }
                                let _ = hide_shell_window_internal(&h, "clipboard");
                            });
                        }
                        _ => {}
                    });
                }
            }

            // Zero-flash default file manager Named Pipe receiver + HKCU registration sync
            let h_open_pipe = handle.clone();
            default_explorer::start_open_folder_pipe_server(move |req| {
                if req.graceful_exit {
                    let h = h_open_pipe.clone();
                    h_open_pipe
                        .run_on_main_thread(move || {
                            shutdown_shell_subsystems(&h, true);
                            h.exit(0);
                        })
                        .map_err(|e| format!("run_on_main_thread failed: {e}"))?;
                    return Ok(());
                }
                let trimmed = req.path.trim().to_string();
                let resolved = if trimmed.to_ascii_lowercase().starts_with("explorer://")
                    || trimmed.to_ascii_lowercase().starts_with("tag:")
                {
                    Ok((trimmed, None))
                } else {
                    file_explorer::resolve_open_location_target(
                        &trimmed,
                        req.select_file.as_deref(),
                    )
                };
                let (dir, select_file) = resolved?;
                let pipe_req_id = {
                    let st = h_open_pipe.state::<AppState>();
                    let seq = st.explorer_handoff_seq.fetch_add(1, Ordering::Relaxed);
                    format!("pipe-{seq}")
                };
                let (tx, rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
                let h = h_open_pipe.clone();
                let handoff = PendingHandoff::OpenLocation {
                    path: dir,
                    select_file,
                    request_id: Some(pipe_req_id),
                };
                h_open_pipe
                    .run_on_main_thread(move || {
                        let res = open_location_in_explorer_main_thread(&h, handoff, false)
                            .map(|_| ());
                        let _ = tx.send(res);
                    })
                    .map_err(|e| format!("run_on_main_thread failed: {e}"))?;
                rx.recv_timeout(std::time::Duration::from_millis(900))
                    .map_err(|_| "Timed out waiting for Explorer open".to_string())?
            });
            {
                let win_e_enabled = lock_unpoisoned(&app.state::<AppState>().config)
                    .hotkeys
                    .win_e;
                default_explorer::sync_default_file_manager_registration(win_e_enabled);
            }

            // Centralized non-blocking global hotkey router (AD-11), click-outside & Ctrl+Alt+Shift+Esc emergency restore.
            // Dispatch off the low-level hook thread onto the main GUI thread.
            let h_hook = handle.clone();
            let hook_overlay_open = Arc::clone(&overlay_open);
            win_shell::start_shell_hook_thread(move |ev| match ev {
                ShellHookEvent::ToggleStart => {
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        handle_start_hotkey_trigger(&h, HotkeyEventSource::LocalMediumIl, None);
                    });
                }
                ShellHookEvent::OpenWinXMenu => {
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        let already_winx = lock_unpoisoned(&h.state::<AppState>().coordinator)
                            .active_flyout()
                            == Some(FlyoutKind::ContextStart);
                        if already_winx {
                            dispatch_coordinator(&h, None, |coord| coord.request_close_flyout());
                        } else {
                            let req = FlyoutRequest {
                                kind: FlyoutKind::ContextStart,
                                anchor_x_logical: 42.0,
                                anchor_in_taskbar: true,
                                width: 280,
                                height: 446,
                                no_activate: false,
                                monitor: Some("primary".to_string()),
                                payload: serde_json::json!({}),
                                gen: 0,
                                anchor_origin_x: None,
                            };
                            dispatch_coordinator(&h, Some(&req), |coord| {
                                coord.request_open_flyout_on_monitor(
                                    FlyoutKind::ContextStart,
                                    Some("primary"),
                                    monotonic_ms(),
                                )
                            });
                        }
                    });
                }
                ShellHookEvent::OpenExplorer => {
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        handle_win_e_open_explorer(&h);
                    });
                }
                ShellHookEvent::NativeExplorerChildProcess(child_pid) => {
                    let h = h_hook.clone();
                    let _ = std::thread::Builder::new()
                        .name("prismbar-explorer-fastselect".to_string())
                        .spawn(move || {
                            let Some((parent_dir, exact_target)) =
                                win_shell::inspect_child_explorer_select_pid(child_pid)
                            else {
                                return;
                            };
                            let Ok((resolved_dir, resolved_select)) =
                                file_explorer::resolve_open_location_target(
                                    &parent_dir,
                                    Some(&exact_target),
                                )
                            else {
                                return;
                            };
                            // CRITICAL (`2e09dac1`): pre-record fast-select WITH target path BEFORE
                            // dispatching to UI thread so a racing `NativeExplorerOpened` waits for
                            // our real HWND instead of emitting a wiping `select_file: None` handoff!
                            win_shell::record_recent_fast_select_with_target(
                                &resolved_dir,
                                resolved_select.as_deref(),
                                0,
                                false,
                            );
                            let fast_req_id = {
                                let st = h.state::<AppState>();
                                let seq = st.explorer_handoff_seq.fetch_add(1, Ordering::Relaxed);
                                format!("fastselect-{seq}")
                            };
                            let handoff = PendingHandoff::OpenLocation {
                                path: resolved_dir.clone(),
                                select_file: resolved_select.clone(),
                                request_id: Some(fast_req_id),
                            };
                            let (ui_tx, ui_rx) =
                                std::sync::mpsc::sync_channel::<Result<(isize, bool, bool), String>>(
                                    1,
                                );
                            let h_ui = h.clone();
                            if h.run_on_main_thread(move || {
                                let res = open_location_in_explorer_main_thread_verified(
                                    &h_ui, handoff, false,
                                );
                                let _ = ui_tx.send(res);
                            })
                            .is_err()
                            {
                                win_shell::clear_pending_fast_select(&resolved_dir);
                                return;
                            }
                            if let Ok(Ok((explorer_hwnd, saved_aot, _))) =
                                ui_rx.recv_timeout(std::time::Duration::from_secs(2))
                            {
                                win_shell::record_recent_fast_select_with_target(
                                    &resolved_dir,
                                    resolved_select.as_deref(),
                                    explorer_hwnd,
                                    saved_aot,
                                );
                            } else {
                                win_shell::clear_pending_fast_select(&resolved_dir);
                            }
                        });
                }
                ShellHookEvent::NativeExplorerOpened(hwnd_raw) => {
                    static IN_FLIGHT_NATIVE_EXPLORERS: std::sync::OnceLock<
                        Mutex<std::collections::HashSet<isize>>,
                    > = std::sync::OnceLock::new();
                    let inflight = IN_FLIGHT_NATIVE_EXPLORERS
                        .get_or_init(|| Mutex::new(std::collections::HashSet::new()));
                    {
                        let mut g = lock_unpoisoned(inflight);
                        if !g.insert(hwnd_raw) {
                            return;
                        }
                    }
                    let h = h_hook.clone();
                    let spawn_res = std::thread::Builder::new()
                        .name("prismbar-explorer-intercept".to_string())
                        .spawn(move || {
                            struct InFlightGuard {
                                set: &'static Mutex<std::collections::HashSet<isize>>,
                                hwnd: isize,
                            }
                            impl Drop for InFlightGuard {
                                fn drop(&mut self) {
                                    lock_unpoisoned(self.set).remove(&self.hwnd);
                                }
                            }
                            struct AckSlotGuard {
                                app: AppHandle,
                                req_id: String,
                            }
                            impl Drop for AckSlotGuard {
                                fn drop(&mut self) {
                                    let st = self.app.state::<AppState>();
                                    lock_unpoisoned(&st.explorer_handoff_acks).remove(&self.req_id);
                                }
                            }

                            struct UnveilGuard {
                                hwnd: isize,
                                keep_veiled: bool,
                            }
                            impl Drop for UnveilGuard {
                                fn drop(&mut self) {
                                    if !self.keep_veiled {
                                        win_shell::unveil_native_explorer_hwnd(self.hwnd);
                                    }
                                }
                            }

                            let _inflight_guard = InFlightGuard {
                                set: inflight,
                                hwnd: hwnd_raw,
                            };
                            let mut unveil_guard = UnveilGuard {
                                hwnd: hwnd_raw,
                                keep_veiled: false,
                            };

                            let Some(target) = win_shell::inspect_native_explorer_hwnd(hwnd_raw) else {
                                return;
                            };
                            let expected_location = target.location_class.clone();

                            // Validate and normalize intercepted paths through the exact same
                            // resolver used by `open_location` before attempting handoff.
                            let trimmed_path = target.path.trim().to_string();
                            let (resolved_dir, resolved_select) = if trimmed_path
                                .to_ascii_lowercase()
                                .starts_with("explorer://")
                                || trimmed_path.to_ascii_lowercase().starts_with("tag:")
                            {
                                (trimmed_path, None)
                            } else {
                                match file_explorer::resolve_open_location_target(
                                    &trimmed_path,
                                    target.select_file.as_deref(),
                                ) {
                                    Ok(pair) => pair,
                                    Err(_) => {
                                        win_shell::mark_native_explorer_hwnd_allowed(hwnd_raw);
                                        return;
                                    }
                                }
                            };

                            // Fast-select deduplication: if the child `explorer.exe /select`
                            // launcher ALREADY opened and highlighted this exact location in
                            // Obsidian Explorer ~600ms ago, simply keep Obsidian Explorer in
                            // front and close the trailing invisible `CabinetWClass` without
                            // opening a duplicate tab or reloading the directory!
                            if let Some((fast_hwnd, fast_aot)) =
                                win_shell::consume_recent_fast_select_wait(&resolved_dir, 600)
                            {
                                let mut fg_ok =
                                    win_shell::is_desktop_window_visible_and_foreground(fast_hwnd);
                                if !fg_ok {
                                    let (fg_tx, fg_rx) = std::sync::mpsc::sync_channel::<bool>(1);
                                    if h.run_on_main_thread(move || {
                                        let ok = win_shell::bring_desktop_window_to_foreground_verified(
                                            fast_hwnd, fast_aot,
                                        );
                                        let _ = fg_tx.send(ok);
                                    })
                                    .is_ok()
                                    {
                                        fg_ok = fg_rx
                                            .recv_timeout(std::time::Duration::from_millis(600))
                                            .unwrap_or(false);
                                    }
                                }
                                if fg_ok
                                    && win_shell::close_native_explorer_hwnd_if_matching(
                                        hwnd_raw,
                                        &expected_location,
                                        fast_hwnd,
                                    )
                                {
                                    unveil_guard.keep_veiled = true;
                                    let _ = h.run_on_main_thread(move || {
                                        if !win_shell::is_desktop_window_visible_and_foreground(
                                            fast_hwnd,
                                        ) {
                                            let _ = win_shell::bring_desktop_window_to_foreground_verified(
                                                fast_hwnd, fast_aot,
                                            );
                                        }
                                    });
                                    return;
                                }
                            }

                            let req_id = {
                                let st = h.state::<AppState>();
                                let seq = st.explorer_handoff_seq.fetch_add(1, Ordering::Relaxed);
                                format!("intercept-{seq}")
                            };
                            let (ack_tx, ack_rx) = std::sync::mpsc::sync_channel::<bool>(1);
                            {
                                let st = h.state::<AppState>();
                                lock_unpoisoned(&st.explorer_handoff_acks)
                                    .insert(req_id.clone(), ack_tx);
                            }
                            let _ack_guard = AckSlotGuard {
                                app: h.clone(),
                                req_id: req_id.clone(),
                            };

                            let handoff = PendingHandoff::OpenLocation {
                                path: resolved_dir,
                                select_file: resolved_select,
                                request_id: Some(req_id),
                            };

                            let ui_cancelled = Arc::new(AtomicBool::new(false));
                            let ui_cancelled_main = Arc::clone(&ui_cancelled);
                            let (ui_tx, ui_rx) =
                                std::sync::mpsc::sync_channel::<Result<(isize, bool, bool), String>>(1);
                            let h_ui = h.clone();
                            let dispatched = h.run_on_main_thread(move || {
                                if ui_cancelled_main.load(Ordering::Acquire) {
                                    return;
                                }
                                let res = open_location_in_explorer_main_thread_verified(
                                    &h_ui, handoff, false,
                                );
                                let _ = ui_tx.send(res);
                            });

                            let ui_res = if dispatched.is_ok() {
                                match ui_rx.recv_timeout(std::time::Duration::from_secs(2)) {
                                    Ok(Ok(val)) => Some(val),
                                    Ok(Err(_)) => None,
                                    Err(_) => {
                                        // Prevent late-running main-thread closure from opening a tab after timeout (M4).
                                        ui_cancelled.store(true, Ordering::Release);
                                        None
                                    }
                                }
                            } else {
                                ui_cancelled.store(true, Ordering::Release);
                                None
                            };

                            let Some((explorer_hwnd, saved_aot, initial_fg_ok)) = ui_res else {
                                win_shell::mark_native_explorer_hwnd_allowed(hwnd_raw);
                                return;
                            };

                            // Transactional gate 1: wait for Obsidian Explorer frontend to confirm
                            // committed active tab, fresh listing, and requested selection (H1-H3).
                            let frontend_acked = ack_rx
                                .recv_timeout(std::time::Duration::from_millis(2500))
                                .unwrap_or(false);
                            if !frontend_acked {
                                win_shell::mark_native_explorer_hwnd_allowed(hwnd_raw);
                                return;
                            }

                            // Transactional gate 2: confirm Obsidian Explorer HWND is genuinely
                            // visible, uncloaked, restored, and foreground (retrying once on main
                            // thread if native Explorer momentarily raced for foreground).
                            let mut fg_verified = initial_fg_ok
                                && win_shell::is_desktop_window_visible_and_foreground(explorer_hwnd);
                            if !fg_verified {
                                let fg_cancelled = Arc::new(AtomicBool::new(false));
                                let fg_cancelled_main = Arc::clone(&fg_cancelled);
                                let (fg_tx, fg_rx) = std::sync::mpsc::sync_channel::<bool>(1);
                                let fg_dispatched = h.run_on_main_thread(move || {
                                    if fg_cancelled_main.load(Ordering::Acquire) {
                                        return;
                                    }
                                    let ok = win_shell::bring_desktop_window_to_foreground_verified(
                                        explorer_hwnd,
                                        saved_aot,
                                    );
                                    let _ = fg_tx.send(ok);
                                });
                                fg_verified = if fg_dispatched.is_ok() {
                                    match fg_rx.recv_timeout(std::time::Duration::from_millis(800)) {
                                        Ok(ok) => ok,
                                        Err(_) => {
                                            fg_cancelled.store(true, Ordering::Release);
                                            false
                                        }
                                    }
                                } else {
                                    fg_cancelled.store(true, Ordering::Release);
                                    false
                                };
                            }

                            // Transactional gate 3 (H4/H5/M4): revalidate source location, single-tab
                            // state, AND replacement foreground readiness immediately before closing.
                            // On ANY refusal or close failure, mark HWND allowed terminally so the
                            // reconciler never loops or steals focus again!
                            if fg_verified {
                                let closed = win_shell::close_native_explorer_hwnd_if_matching(
                                    hwnd_raw,
                                    &expected_location,
                                    explorer_hwnd,
                                );
                                if closed {
                                    unveil_guard.keep_veiled = true;
                                    let _ = h.run_on_main_thread(move || {
                                        if !win_shell::is_desktop_window_visible_and_foreground(
                                            explorer_hwnd,
                                        ) {
                                            let _ = win_shell::bring_desktop_window_to_foreground_verified(
                                                explorer_hwnd,
                                                saved_aot,
                                            );
                                        }
                                    });
                                } else {
                                    win_shell::mark_native_explorer_hwnd_allowed(hwnd_raw);
                                }
                            } else {
                                win_shell::mark_native_explorer_hwnd_allowed(hwnd_raw);
                            }
                        });
                    if spawn_res.is_err() {
                        // Clean up immediately if worker thread creation failed (L1).
                        lock_unpoisoned(inflight).remove(&hwnd_raw);
                    }
                }
                ShellHookEvent::ToggleTaskManager => {
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        handle_task_manager_hotkey_trigger(&h, HotkeyEventSource::LocalMediumIl, None);
                    });
                }
                ShellHookEvent::ToggleClipboard => {
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        handle_clipboard_toggle(&h);
                    });
                }
                ShellHookEvent::AltTabStep { reverse } => {
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        handle_alttab_step(&h, HotkeyEventSource::LocalMediumIl, reverse, None);
                    });
                }
                ShellHookEvent::AltTabNavigate(direction) => {
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        handle_alttab_navigate(
                            &h,
                            HotkeyEventSource::LocalMediumIl,
                            direction,
                            None,
                        );
                    });
                }
                ShellHookEvent::AltTabCommit => {
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        handle_alttab_commit(&h, Some(HotkeyEventSource::LocalMediumIl), None, None);
                    });
                }
                ShellHookEvent::AltTabCancel => {
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        handle_alttab_cancel(&h, Some(HotkeyEventSource::LocalMediumIl), None);
                    });
                }
                ShellHookEvent::LockWorkstation => {
                    win_shell::lock_workstation();
                }
                ShellHookEvent::OsdVolumeStep(delta) => {
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        handle_osd_volume_step(&h, HotkeyEventSource::LocalMediumIl, delta, None);
                    });
                }
                ShellHookEvent::OsdVolumeKey => {
                    let h = h_hook.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(45)).await;
                        let recent_push = is_recent_timestamp_ms(
                            h.state::<AppState>()
                                .osd_last_volume_push_ms
                                .load(Ordering::Acquire),
                            monotonic_ms(),
                            79,
                        );
                        if recent_push {
                            return;
                        }
                        if let Ok(master) =
                            tauri::async_runtime::spawn_blocking(audio::get_audio_master_state)
                                .await
                        {
                            if !master.available {
                                return;
                            }
                            let h_main = h.clone();
                            let _ = h.run_on_main_thread(move || {
                                if lock_unpoisoned(&h_main.state::<AppState>().coordinator)
                                    .active_flyout()
                                    != Some(FlyoutKind::Sound)
                                {
                                    trigger_osd_internal(
                                        &h_main,
                                        build_volume_osd_payload(
                                            master.master_volume,
                                            master.master_muted,
                                        ),
                                        true,
                                    );
                                }
                            });
                        }
                    });
                }
                ShellHookEvent::OsdLockKey(kind) => {
                    let h = h_hook.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                        let vk = match kind {
                            OsdLockKeyKind::CapsLock => win_shell::VK_CAPS_LOCK_CODE,
                            OsdLockKeyKind::NumLock => win_shell::VK_NUM_LOCK_CODE,
                        };
                        let active = win_shell::is_lock_key_active(vk);
                        let h_main = h.clone();
                        let _ = h.run_on_main_thread(move || {
                            trigger_osd_internal(
                                &h_main,
                                build_lock_key_osd_payload(kind, active),
                                true,
                            );
                        });
                    });
                }
                ShellHookEvent::OsdLayoutHint { allow_cross_window } => {
                    let h = h_hook.clone();
                    let hint_ts = if allow_cross_window {
                        let ts = monotonic_ms();
                        h.state::<AppState>()
                            .osd_layout_hint_ms
                            .store(ts, Ordering::Release);
                        Some(ts)
                    } else {
                        None
                    };
                    tauri::async_runtime::spawn(async move {
                        for delay_ms in [65u64, 110u64] {
                            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
                            let h_chk = h.clone();
                            let _ = tauri::async_runtime::spawn_blocking(move || {
                                check_keyboard_layout_and_maybe_osd(&h_chk, false);
                            })
                            .await;
                        }
                        if let Some(ts) = hint_ts {
                            let _ = h.state::<AppState>().osd_layout_hint_ms.compare_exchange(
                                ts,
                                TIMESTAMP_NONE,
                                Ordering::AcqRel,
                                Ordering::Acquire,
                            );
                        }
                    });
                }
                ShellHookEvent::NativeStartSuppressed(start_menu_hwnd) => {
                    static LAST_NATIVE_START_TAKEOVER_MS: AtomicU64 = AtomicU64::new(0);
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        let now = monotonic_ms();
                        let _ = win_shell::request_reinstall_keyboard_hook(now);
                        let st = h.state::<AppState>();
                        let native_start_active = win_shell::is_foreground_native_start_menu()
                            || win_shell::is_hwnd_native_start_menu_visible_uncloaked(
                                start_menu_hwnd,
                            );
                        if lock_unpoisoned(&st.coordinator).is_start_open() {
                            if native_start_active {
                                let start_hwnd = h
                                    .get_webview_window("start")
                                    .and_then(|w| win_hwnd(&w))
                                    .unwrap_or(0);
                                win_shell::dismiss_native_start_menu(start_menu_hwnd, start_hwnd);
                            }
                            refocus_start_if_open(&h, &st);
                        } else if native_start_active
                            && now
                                >= st
                                    .suppress_native_start_auto_open_until_ms
                                    .load(Ordering::Acquire)
                        {
                            let prev_takeover =
                                LAST_NATIVE_START_TAKEOVER_MS.load(Ordering::Acquire);
                            let within_debounce =
                                prev_takeover != 0 && now.saturating_sub(prev_takeover) < 350;
                            if !within_debounce {
                                LAST_NATIVE_START_TAKEOVER_MS.store(now, Ordering::Release);
                                // Native Start Menu actually uncloaked/took foreground (e.g. Windows
                                // dropped WH_KEYBOARD_LL during a fullscreen/sleep transition or an
                                // elevated window bypassed Medium-IL hook): heal hook and replace cleanly.
                                dispatch_coordinator(&h, None, |coord| {
                                    coord.request_toggle_start(Some(true), now)
                                });
                            }
                            let start_hwnd = h
                                .get_webview_window("start")
                                .and_then(|w| win_hwnd(&w))
                                .unwrap_or(0);
                            win_shell::dismiss_native_start_menu(start_menu_hwnd, start_hwnd);
                            // Deferred guard catches StartMenuExperienceHost finishing its uncloak/
                            // focus steal a few ms after EVENT_OBJECT_UNCLOAKED, without letting
                            // our own Start window receive the fallback Escape tap.
                            let h_refocus = h.clone();
                            tauri::async_runtime::spawn(async move {
                                tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                                let h_inner = h_refocus.clone();
                                let _ = h_refocus.run_on_main_thread(move || {
                                    if win_shell::is_foreground_native_start_menu()
                                        || win_shell::is_hwnd_native_start_menu_visible_uncloaked(
                                            start_menu_hwnd,
                                        )
                                    {
                                        let sh = h_inner
                                            .get_webview_window("start")
                                            .and_then(|w| win_hwnd(&w))
                                            .unwrap_or(0);
                                        win_shell::dismiss_native_start_menu(start_menu_hwnd, sh);
                                    }
                                    refocus_start_if_open(&h_inner, &h_inner.state::<AppState>());
                                });
                            });
                        } else {
                            let stored = st.last_external_fg.load(Ordering::Acquire);
                            let fallback = if stored == start_menu_hwnd { 0 } else { stored };
                            win_shell::dismiss_native_start_menu(start_menu_hwnd, fallback);
                        }
                    });
                }
                ShellHookEvent::GlobalMouseDown(x, y) => {
                    if !hook_overlay_open.load(Ordering::Acquire)
                        || system_widgets::is_native_tray_probe_in_progress()
                        || tray_menu_session::is_active()
                    {
                        return;
                    }
                    let h = h_hook.clone();
                    let _ = h_hook.run_on_main_thread(move || {
                        if system_widgets::is_native_tray_probe_in_progress()
                            || tray_menu_session::is_active()
                        {
                            return;
                        }
                        if handle_alttab_global_mouse_down(&h, x, y) {
                            return;
                        }
                        if handle_clipboard_global_mouse_down(&h, x, y) {
                            return;
                        }
                        let rects = active_shell_window_rects(&h);
                        dispatch_coordinator(&h, None, |coord| {
                            coord.on_global_mouse_down(x, y, &rects, monotonic_ms())
                        });
                    });
                }
                ShellHookEvent::EmergencyRestore => {
                    trigger_emergency_restore(&h_hook);
                }
            });

            // Isolated Elevated Helper pipe client, auto-reconnect, & elevated hotkey relay dispatch (AD-11)
            let h_helper_push = handle.clone();
            let h_helper_status = handle.clone();
            let prev_helper_conn: Mutex<(bool, Option<u32>)> = Mutex::new((false, None));
            let helper_for_setup = Arc::clone(&app.state::<AppState>().helper);
            helper_for_setup.set_callbacks(
                move |push_ev| match push_ev {
                    HelperPushEvent::HotkeyRelay { event_id, action } => {
                        match action {
                            HelperRelayAction::TriggerScreenshot => {
                                let _ = native_input::dispatch_native_input_event(
                                    native_input::NativeInputEvent::shot_hotkey(),
                                );
                                return;
                            }
                            HelperRelayAction::EmergencyRestore => {
                                trigger_emergency_restore(&h_helper_push);
                                return;
                            }
                            HelperRelayAction::NativeInput {
                                kind,
                                vk,
                                flags,
                                x,
                                y,
                                delta,
                            } => {
                                if let Some(parsed_kind) =
                                    native_input::NativeInputKind::from_u8(kind)
                                {
                                    let _ = native_input::dispatch_native_input_event(
                                        native_input::NativeInputEvent {
                                            kind: parsed_kind,
                                            vk,
                                            flags,
                                            x,
                                            y,
                                            delta,
                                        },
                                    );
                                }
                                return;
                            }
                            _ => {}
                        }
                        let h = h_helper_push.clone();
                        let _ = h_helper_push.run_on_main_thread(move || match action {
                            HelperRelayAction::TriggerScreenshot
                            | HelperRelayAction::EmergencyRestore
                            | HelperRelayAction::NativeInput { .. } => {}
                            HelperRelayAction::ToggleStart => {
                                handle_start_hotkey_trigger(
                                    &h,
                                    HotkeyEventSource::ElevatedHelperRelay,
                                    Some(event_id),
                                );
                            }
                            HelperRelayAction::OpenWinXMenu => {
                                let already_winx = lock_unpoisoned(&h.state::<AppState>().coordinator)
                                    .active_flyout()
                                    == Some(FlyoutKind::ContextStart);
                                if already_winx {
                                    dispatch_coordinator(&h, None, |coord| coord.request_close_flyout());
                                } else {
                                    let req = FlyoutRequest {
                                        kind: FlyoutKind::ContextStart,
                                        anchor_x_logical: 42.0,
                                        anchor_in_taskbar: true,
                                        width: 280,
                                        height: 446,
                                        no_activate: false,
                                        monitor: Some("primary".to_string()),
                                        payload: serde_json::json!({}),
                                        gen: 0,
                                        anchor_origin_x: None,
                                    };
                                    dispatch_coordinator(&h, Some(&req), |coord| {
                                        coord.request_open_flyout_on_monitor(
                                            FlyoutKind::ContextStart,
                                            Some("primary"),
                                            monotonic_ms(),
                                        )
                                    });
                                }
                            }
                            HelperRelayAction::OpenExplorer => {
                                handle_win_e_open_explorer(&h);
                            }
                            HelperRelayAction::ToggleClipboard => {
                                handle_clipboard_toggle(&h);
                            }
                            HelperRelayAction::ToggleTaskManager => {
                                handle_task_manager_hotkey_trigger(
                                    &h,
                                    HotkeyEventSource::ElevatedHelperRelay,
                                    Some(event_id),
                                );
                            }
                            HelperRelayAction::OsdVolumeStep { delta } => {
                                handle_osd_volume_step(
                                    &h,
                                    HotkeyEventSource::ElevatedHelperRelay,
                                    delta,
                                    Some(event_id),
                                );
                            }
                            HelperRelayAction::AltTabStep { reverse } => {
                                handle_alttab_step(
                                    &h,
                                    HotkeyEventSource::ElevatedHelperRelay,
                                    reverse,
                                    Some(event_id),
                                );
                            }
                            HelperRelayAction::AltTabNavigate { direction } => {
                                handle_alttab_navigate(
                                    &h,
                                    HotkeyEventSource::ElevatedHelperRelay,
                                    direction,
                                    Some(event_id),
                                );
                            }
                            HelperRelayAction::AltTabCommit => {
                                handle_alttab_commit(
                                    &h,
                                    Some(HotkeyEventSource::ElevatedHelperRelay),
                                    Some(event_id),
                                    None,
                                );
                            }
                            HelperRelayAction::AltTabCancel => {
                                handle_alttab_cancel(
                                    &h,
                                    Some(HotkeyEventSource::ElevatedHelperRelay),
                                    Some(event_id),
                                );
                            }
                        });
                    }
                    HelperPushEvent::FileLockPartial {
                        scan_id,
                        done,
                        holders,
                        progress_pct,
                        elapsed_ms,
                        scanned_handles,
                        timed_out,
                        canceled,
                        phase,
                        partial_due_to_permissions,
                        error,
                    } => {
                        let st = h_helper_push.state::<AppState>();
                        let mut parsed_holders: Vec<locks_startup::LockHolder> = holders
                            .into_iter()
                            .filter_map(|v| serde_json::from_value(v).ok())
                            .collect();
                        enrich_lock_holders(&st, &mut parsed_holders);
                        if let Some((target, normalized_target, fallback_elapsed)) =
                            st.lock_scans.update_helper_scan_progress(scan_id, done, &parsed_holders)
                        {
                            let effective_phase = if !phase.is_empty() {
                                phase
                            } else if error.is_some() {
                                "error".to_string()
                            } else if canceled {
                                "canceled".to_string()
                            } else if timed_out {
                                "timeout".to_string()
                            } else if done {
                                "done".to_string()
                            } else {
                                "handles".to_string()
                            };
                            let ev = locks_startup::LockScanProgressEvent {
                                scan_id,
                                target,
                                normalized_target,
                                done,
                                timed_out,
                                canceled,
                                elevated_scan: true,
                                partial_due_to_permissions,
                                progress_pct: if done { 100 } else { progress_pct },
                                elapsed_ms: if elapsed_ms > 0 {
                                    elapsed_ms
                                } else {
                                    fallback_elapsed
                                },
                                scanned_handles,
                                phase: effective_phase,
                                holders: parsed_holders,
                                error,
                            };
                            let _ = h_helper_push.emit_to("task_manager", "tm-lock-progress", &ev);
                        }
                    }
                    HelperPushEvent::EtwNetTick { .. } => {
                        // Cached inside HelperRuntime.etw_rates and merged on each tm-processes-tick.
                    }
                },
                move |status| {
                    let st = h_helper_status.state::<AppState>();
                    let (is_new_connection, conn_changed) = {
                        let mut prev = lock_unpoisoned(&prev_helper_conn);
                        let cur = (status.connected, status.helper_pid);
                        let changed = prev.0 != cur.0 || prev.1 != cur.1;
                        let fresh = status.connected && (!prev.0 || prev.1 != status.helper_pid);
                        *prev = cur;
                        (fresh, changed)
                    };
                    if conn_changed {
                        invalidate_sensor_poll_cache();
                    }
                    if !status.connected || status.version_mismatch {
                        win_shell::set_alttab_helper_owns_session(false);
                        let interrupted = st.lock_scans.drain_helper_scans_on_disconnect();
                        for meta in interrupted {
                            let ev = locks_startup::LockScanProgressEvent {
                                scan_id: meta.scan_id,
                                target: meta.target,
                                normalized_target: meta.normalized_target,
                                done: true,
                                timed_out: false,
                                canceled: false,
                                elevated_scan: true,
                                partial_due_to_permissions: false,
                                progress_pct: 100,
                                elapsed_ms: meta.started_at.elapsed().as_millis() as u64,
                                scanned_handles: 0,
                                phase: "error".to_string(),
                                holders: meta.holders,
                                error: Some(
                                    "Связь с привилегированным помощником прервана во время сканирования"
                                        .to_string(),
                                ),
                            };
                            let _ = h_helper_status.emit_to("task_manager", "tm-lock-progress", &ev);
                        }
                    }
                    if is_new_connection {
                        lock_unpoisoned(&st.coordinator).reset_helper_relay_session();
                        sync_task_manager_etw_desired(&st);
                        if !status.version_mismatch {
                            let h_heal = h_helper_status.clone();
                            let helper_heal = Arc::clone(&st.helper);
                            tauri::async_runtime::spawn_blocking(move || {
                                companion_migration::heal_migrated_companion_autostart(
                                    &h_heal,
                                    &helper_heal,
                                );
                            });
                        }
                        if !status.version_mismatch && tray_spy::is_tray_spy_running() {
                            let helper_bcast = Arc::clone(&st.helper);
                            tauri::async_runtime::spawn_blocking(move || {
                                // Brief settle so TraySpy message pump is ready before High-IL broadcast.
                                std::thread::sleep(std::time::Duration::from_millis(180));
                                let _ = helper_bcast.broadcast_taskbar_created();
                            });
                        }
                        if lock_unpoisoned(&st.coordinator).is_window_visible("task_manager")
                            && !status.version_mismatch
                        {
                            st.tm_poller.request_immediate_tick();
                        }
                    }
                    let _ = h_helper_status.emit_to("task_manager", "helper-status-updated", &status);
                },
            );
            helper_for_setup.start_reconnect_worker();

            // Condvar-parked Task Manager unified telemetry emitter (ZERO polling when hidden/paused)
            let h_tm = handle.clone();
            let tm_poller_bg = Arc::clone(&app.state::<AppState>().tm_poller);
            let _ = std::thread::Builder::new()
                .name("prismbar-tm-poller".to_string())
                .spawn(move || {
                    let mut last_force_seq = 0u64;
                    while let Some(interval_ms) = tm_poller_bg.wait_next_tick(&mut last_force_seq) {
                        let st = h_tm.state::<AppState>();
                        if !lock_unpoisoned(&st.coordinator).is_window_visible("task_manager") {
                            continue;
                        }
                        let ttl_ms = if interval_ms == 0 {
                            450
                        } else {
                            (interval_ms as u64).saturating_sub(80).max(200)
                        };
                        let snap = sample_unified_telemetry_with_icon_sources(
                            &st,
                            std::time::Duration::from_millis(ttl_ms),
                            false,
                        );
                        telemetry::push_performance_history(snap.clone());
                        let procs_snap = sample_processes_with_icon_sources(
                            &st,
                            std::time::Duration::from_millis(ttl_ms),
                        );
                        if lock_unpoisoned(&st.coordinator).is_window_visible("task_manager") {
                            let _ = h_tm.emit_to("task_manager", "tm-telemetry-tick", &snap);
                            let _ = h_tm.emit_to("task_manager", "tm-processes-tick", &procs_snap);
                        }
                    }
                });

            // Event-driven WASAPI master volume/mute push watcher (AD-5, AD-13, 0% idle CPU)
            let h_audio_osd = handle.clone();
            audio::set_volume_change_callback(move |ev| {
                let st = h_audio_osd.state::<AppState>();
                let sec_vis = st.secondary_taskbar_visible.load(Ordering::Acquire);
                let (master_targets, sound_open) = {
                    let coord = lock_unpoisoned(&st.coordinator);
                    (
                        coord.audio_master_targets_with_secondary(sec_vis),
                        coord.active_flyout() == Some(FlyoutKind::Sound),
                    )
                };
                if !master_targets.is_empty() {
                    for target in master_targets {
                        let _ = h_audio_osd.emit_to(target, "audio-master-updated", &ev.master);
                    }
                }
                if !ev.silent_ctx {
                    st.osd_last_volume_push_ms
                        .store(monotonic_ms(), Ordering::Release);
                    if !sound_open {
                        let h = h_audio_osd.clone();
                        let _ = h_audio_osd.run_on_main_thread(move || {
                            if lock_unpoisoned(&h.state::<AppState>().coordinator).active_flyout()
                                != Some(FlyoutKind::Sound)
                            {
                                trigger_osd_internal(
                                    &h,
                                    build_volume_osd_payload(ev.volume_pct, ev.muted),
                                    true,
                                );
                            }
                        });
                    }
                }
            });
            audio::start_volume_watcher();

            // Event-driven WMI display brightness watcher (exits cleanly at 0% CPU on unsupported desktops)
            let h_bright_osd = handle.clone();
            system_widgets::start_brightness_watcher(move |level_pct| {
                let h = h_bright_osd.clone();
                let _ = h_bright_osd.run_on_main_thread(move || {
                    trigger_osd_internal(&h, build_brightness_osd_payload(level_pct), true);
                });
            });

            // Dedicated MTA WinRT SMTC worker thread with push CurrentSessionChanged / MediaPropertiesChanged (AD-5, AD-13)
            let h_media_osd = handle.clone();
            media::set_media_change_callback(move |prev, next, baseline_ready| {
                emit_media_to_visible_surfaces(&h_media_osd, &next);
                let st_media = h_media_osd.state::<AppState>();
                if !next.has_session || !next.is_playing {
                    // Playback stopped/paused/cleared: cancel any pending settle check and dismiss
                    // any currently visible Media OSD so stale overlays never linger when silent.
                    st_media
                        .osd_media_pending_seq
                        .fetch_add(1, Ordering::AcqRel);
                    let h = h_media_osd.clone();
                    let _ = h_media_osd.run_on_main_thread(move || {
                        let is_media_osd = lock_unpoisoned(&h.state::<AppState>().osd_session)
                            .current_visible_payload()
                            .is_some_and(|p| p.category == OsdCategory::Media);
                        if is_media_osd {
                            force_hide_osd(&h);
                        }
                    });
                    return;
                }
                match media::should_trigger_media_osd(baseline_ready, &prev, &next) {
                    MediaOsdDecision::Ignore => {}
                    MediaOsdDecision::ShowTrack => {
                        let pending_seq = st_media
                            .osd_media_pending_seq
                            .fetch_add(1, Ordering::AcqRel)
                            .wrapping_add(1);
                        let h = h_media_osd.clone();
                        let candidate = next;
                        tauri::async_runtime::spawn(async move {
                            // Brief 220ms settle window filters out transient tab-switch / page-load
                            // / muted-autoplay SMTC `Playing` blips while also letting late cover art land.
                            tokio::time::sleep(std::time::Duration::from_millis(220)).await;
                            let st_chk = h.state::<AppState>();
                            if st_chk.osd_media_pending_seq.load(Ordering::Acquire) != pending_seq {
                                return;
                            }
                            let settled = media::get_media_snapshot();
                            if !media::should_confirm_settled_media_osd(&candidate, &settled) {
                                return;
                            }
                            let h_main = h.clone();
                            let _ = h.run_on_main_thread(move || {
                                let st_main = h_main.state::<AppState>();
                                if st_main.osd_media_pending_seq.load(Ordering::Acquire)
                                    != pending_seq
                                {
                                    return;
                                }
                                if lock_unpoisoned(&st_main.coordinator).active_flyout()
                                    != Some(FlyoutKind::Sound)
                                {
                                    trigger_osd_internal(
                                        &h_main,
                                        build_media_osd_payload(&settled),
                                        true,
                                    );
                                }
                            });
                        });
                    }
                    MediaOsdDecision::UpdateThumbnailInPlace => {
                        if let Some(thumb) = next.thumbnail {
                            let h = h_media_osd.clone();
                            let title = next.title;
                            let _ = h_media_osd.run_on_main_thread(move || {
                                update_media_osd_thumbnail_in_place(&h, title, thumb);
                            });
                        }
                    }
                }
            });
            media::start_media_worker();

            // Pre-warm AudioState, Win11 NotifyIconSettings Tray cache, auto-migrate autostart to fast
            // Task Scheduler logon trigger in release builds, & auto-heal broken pins at startup.
            let h_warm = handle.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                if !cfg!(debug_assertions) && initial_autostart {
                    let _ = config::set_windows_autostart(true);
                }
                let st = h_warm.state::<AppState>();
                let _ = sample_audio_state_with_icon_sources(&st);
                let _ = refresh_cached_tray_apps(&h_warm, true);
                maybe_heal_broken_pins(&h_warm);
            });

            // Live Clipboard History listener: hydrates persisted text + PNG image pins at startup,
            // stays continuously active even while Start & Clipboard HUD are hidden, and gates IPC
            // emission strictly to visible views (`AD-6`, `AD-14` §1).
            let h_clip = handle.clone();
            system_widgets::start_clipboard_listener(
                &initial_clipboard_settings,
                &initial_pinned_clipboard,
                &initial_pinned_clipboard_images,
                move |entries| {
                    let st_clip = h_clip.state::<AppState>();
                    emit_clipboard_updates_if_visible(&h_clip, &st_clip, &entries);
                },
            );

            // Async background app (Start .lnk + UWP), lightweight games (Steam/Epic/GOG), & user files indexer
            // Runs at startup and repeats cleanly every 15 minutes so new installs/downloads appear automatically.
            let h_idx = handle.clone();
            std::thread::spawn(move || loop {
                run_background_index_refresh(&h_idx);
                std::thread::sleep(std::time::Duration::from_secs(PERIODIC_REINDEX_INTERVAL_SECS));
            });

            // Dedicated ~16ms-coalesced fullscreen watcher woken immediately by top-level
            // EVENT_OBJECT_LOCATIONCHANGE / foreground / window events (no 500ms ABN delay!).
            let h_fs = handle.clone();
            let fs_watch_primary = Arc::clone(&fullscreen_suppressed);
            let fs_watch_secondary = Arc::clone(&secondary_fullscreen_suppressed);
            let _ = std::thread::Builder::new()
                .name("prismbar-fullscreen-watcher".to_string())
                .spawn(move || {
                    let mut fs_seq = win_shell::current_fullscreen_activity_seq();
                    loop {
                        let woken = win_shell::wait_for_fullscreen_activity_or_timeout(
                            &mut fs_seq,
                            std::time::Duration::from_millis(1500),
                        );
                        if woken {
                            std::thread::sleep(std::time::Duration::from_millis(16));
                            fs_seq = win_shell::current_fullscreen_activity_seq();
                        }
                        let (fs, fg_is_own) = win_shell::detect_fullscreen_per_monitor_with_fg();
                        let fs_changed = !fg_is_own
                            && (fs.primary != fs_watch_primary.load(Ordering::Acquire)
                                || fs.secondary != fs_watch_secondary.load(Ordering::Acquire));
                        if fs_changed {
                            let h = h_fs.clone();
                            let _ = h_fs.run_on_main_thread(move || {
                                let _ = reevaluate_fullscreen(&h, None);
                            });
                        } else if osd_needs_idle_or_fullscreen_reconcile(&h_fs) {
                            let h = h_fs.clone();
                            let _ = h_fs.run_on_main_thread(move || {
                                reconcile_idle_osd_and_fullscreen_surfaces(&h, false, false);
                            });
                        }
                    }
                });

            // Event-driven desktop monitor: wakes immediately (~40ms coalesced) on OS foreground,
            // window create/destroy/show/hide/minimize events, and falls back to a low-overhead
            // 2.5s idle safety tick for keyboard layout, native taskbar guard, and fullscreen sync.
            let h_fast = handle.clone();
            let fast_fs_primary = Arc::clone(&fullscreen_suppressed);
            let fast_fs_secondary = Arc::clone(&secondary_fullscreen_suppressed);
            std::thread::spawn(move || {
                let mut last_windows_fp: Option<WindowsFingerprint> = None;
                let mut desktop_seq = win_shell::current_desktop_activity_seq();
                let mut last_fg_was_lock_screen = false;
                loop {
                    let _ = win_shell::refresh_foreground_elevated_state();
                    // Detect lock-screen / Winlogon secure desktop unlock transition and self-heal
                    // WH_KEYBOARD_LL without churning LIFO hook order ahead of elevated_helper on idle.
                    let now_ms = monotonic_ms();
                    let fg_is_lock = win_shell::is_foreground_lock_screen();
                    let just_unlocked = last_fg_was_lock_screen && !fg_is_lock;
                    last_fg_was_lock_screen = fg_is_lock;
                    if just_unlocked {
                        let _ = win_shell::request_reinstall_keyboard_hook_if_idle(now_ms);
                    }
                    let (groups, win_sources) = {
                        let st = h_fast.state::<AppState>();
                        capture_external_foreground_hwnd(&st);
                        windows_tracker::list_open_window_groups_cached_with_sources(&st.icon_cache)
                    };
                    let targets = {
                        let st = h_fast.state::<AppState>();
                        st.register_icon_sources(win_sources);
                        let sec_vis = st.secondary_taskbar_visible.load(Ordering::Acquire);
                        let coord = lock_unpoisoned(&st.coordinator);
                        let maybe_targets = diff_window_update_targets_with_secondary(
                            &mut last_windows_fp,
                            &groups,
                            &coord,
                            sec_vis,
                        );
                        if maybe_targets.is_some() {
                            *lock_unpoisoned(&st.last_window_groups) = groups.clone();
                        }
                        maybe_targets
                    };
                    if let Some(targets) = targets {
                        emit_windows_to_targets(&h_fast, &targets, &groups);
                    }

                    check_keyboard_layout_and_maybe_osd(&h_fast, false);

                    if hide_native
                        && !win_shell::is_restore_in_progress()
                        && !system_widgets::is_native_tray_temp_reveal_active()
                    {
                        win_shell::ensure_native_taskbar_hidden_if_needed();
                        win_shell::ensure_appbar_registered_if_needed();
                    }

                    let (fs, fg_is_own) = win_shell::detect_fullscreen_per_monitor_with_fg();
                    if !fg_is_own
                        && (fs.primary != fast_fs_primary.load(Ordering::Acquire)
                            || fs.secondary != fast_fs_secondary.load(Ordering::Acquire))
                    {
                        let h = h_fast.clone();
                        let _ = h_fast.run_on_main_thread(move || {
                            let _ = reevaluate_fullscreen(&h, None);
                        });
                    }

                    let woken = win_shell::wait_for_desktop_activity_or_timeout(
                        &mut desktop_seq,
                        std::time::Duration::from_millis(2500),
                    );
                    if woken {
                        std::thread::sleep(std::time::Duration::from_millis(40));
                        desktop_seq = win_shell::current_desktop_activity_seq();
                    }
                }
            });

            // Slower poller for split audio (diff-gated, visible-surface targeted with icon_sources),
            // diff-gated network info, 5s cached tray refresh, and hidden-window-gated Start/Sound widgets.
            let h_slow = handle.clone();
            std::thread::spawn(move || {
                let mut tick = 0u64;
                let mut last_audio_master: Option<AudioMasterState> = None;
                let mut last_audio_mixer: Option<AudioState> = None;
                let mut last_media: Option<MediaState> = None;
                let mut last_periphs: Option<Vec<PeripheralBattery>> = None;
                let mut last_network: Option<NetworkInfo> = None;
                loop {
                    let (mixer_needed, sound_flyout_open, slow_plan) = {
                        let st = h_slow.state::<AppState>();
                        let coord = lock_unpoisoned(&st.coordinator);
                        (
                            !coord.audio_mixer_targets().is_empty(),
                            coord.active_flyout() == Some(FlyoutKind::Sound),
                            plan_slow_poll_tick(&coord, tick, hide_native),
                        )
                    };

                    if mixer_needed {
                        let audio_st = sample_audio_state_with_icon_sources(&h_slow.state::<AppState>());
                        let master = audio_st.to_master_state();
                        let (master_targets, mixer_targets) = {
                            let st = h_slow.state::<AppState>();
                            let sec_vis = st.secondary_taskbar_visible.load(Ordering::Acquire);
                            let coord = lock_unpoisoned(&st.coordinator);
                            (
                                diff_audio_master_targets(
                                    &mut last_audio_master,
                                    &master,
                                    &coord,
                                    sec_vis,
                                ),
                                diff_audio_mixer_targets(&mut last_audio_mixer, &audio_st, &coord),
                            )
                        };
                        if let Some(targets) = master_targets {
                            for target in targets {
                                let _ = h_slow.emit_to(target, "audio-master-updated", &master);
                            }
                        }
                        if let Some(targets) = mixer_targets {
                            let st_slow = h_slow.state::<AppState>();
                            for target in targets {
                                if target == "start" {
                                    emit_start_audio_if_dirty(&h_slow, &st_slow, &audio_st);
                                } else if target == "flyout" {
                                    emit_flyout_audio_if_dirty(&h_slow, &st_slow, &audio_st);
                                } else {
                                    let _ = h_slow.emit_to(target, "audio-mixer-updated", &audio_st);
                                }
                            }
                        }
                    } else {
                        last_audio_mixer = None;
                        let master = audio::get_audio_master_state();
                        let master_targets = {
                            let st = h_slow.state::<AppState>();
                            let sec_vis = st.secondary_taskbar_visible.load(Ordering::Acquire);
                            let coord = lock_unpoisoned(&st.coordinator);
                            diff_audio_master_targets(
                                &mut last_audio_master,
                                &master,
                                &coord,
                                sec_vis,
                            )
                        };
                        if let Some(targets) = master_targets {
                            for target in targets {
                                let _ = h_slow.emit_to(target, "audio-master-updated", &master);
                            }
                        }
                    }

                    if tick % 3 == 0 {
                        let net = system_widgets::get_network_info();
                        if last_network.as_ref() != Some(&net) {
                            last_network = Some(net.clone());
                            let flyout_vis = lock_unpoisoned(&h_slow.state::<AppState>().coordinator)
                                .is_flyout_visible();
                            let _ = h_slow.emit_to("taskbar", "network-updated", &net);
                            if flyout_vis {
                                let _ = h_slow.emit_to("flyout", "network-updated", &net);
                            }
                        }
                    }

                    if tick % 6 == 0 {
                        // ~9.6s idle background tray cache refresh (diff-only emit `tray-updated` to flyout;
                        // tray also refreshes immediately on open and metadata is cached in system_widgets.rs)
                        let _ = refresh_cached_tray_apps(&h_slow, true);
                    }

                    if slow_plan.poll_media || sound_flyout_open {
                        let media_st = media::poll_media_state();
                        if last_media.as_ref() != Some(&media_st) {
                            last_media = Some(media_st.clone());
                            emit_media_to_visible_surfaces(&h_slow, &media_st);
                        }
                    } else {
                        last_media = None;
                    }

                    if !slow_plan.poll_media {
                        last_periphs = None;
                    }

                    if slow_plan.poll_telemetry {
                        let telem = sample_telemetry_with_icon_sources(&h_slow.state::<AppState>());
                        if should_poll_start_widgets(
                            &lock_unpoisoned(&h_slow.state::<AppState>().coordinator),
                        ) {
                            let _ = h_slow.emit_to("start", "telemetry-updated", &telem);
                        }
                    }

                    if slow_plan.poll_peripherals {
                        let periphs = system_widgets::get_peripheral_batteries();
                        if last_periphs.as_ref() != Some(&periphs)
                            && should_poll_start_widgets(
                                &lock_unpoisoned(&h_slow.state::<AppState>().coordinator),
                            )
                        {
                            last_periphs = Some(periphs.clone());
                            let _ = h_slow.emit_to("start", "peripherals-updated", &periphs);
                        }
                    }

                    if slow_plan.enforce_hide_native
                        && !win_shell::is_restore_in_progress()
                        && !system_widgets::is_native_tray_temp_reveal_active()
                    {
                        win_shell::hide_native_taskbar();
                    }

                    tick += 1;
                    std::thread::sleep(std::time::Duration::from_millis(1600));
                }
            });

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error building PrismBar");

    app.run(move |app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            shutdown_shell_subsystems(app_handle, false);
        }
    });

    drop(_single_instance);
}

#[cfg(test)]
mod integration_tests {
    use super::*;

    #[test]
    fn real_windows_subsystems_probe_cleanly() {
        let telem = telemetry::get_telemetry();
        assert!(telem.ram_total_gb > 0.0);
        println!(
            "Telemetry OK: CPU={} ({}%), RAM={}/{} GB, GPU={} ({}C, VRAM={}/{} GB)",
            telem.cpu_name, telem.cpu_pct, telem.ram_used_gb, telem.ram_total_gb,
            telem.gpu_name, telem.gpu_temp_c, telem.vram_used_gb, telem.vram_total_gb
        );

        let aud = audio::get_audio_state();
        let master = audio::get_audio_master_state();
        assert_eq!(aud.master_volume, master.master_volume);
        println!("Audio OK: vol={}%, muted={}, devices={}, sessions={}", aud.master_volume, aud.master_muted, aud.devices.len(), aud.sessions.len());

        let cache = Mutex::new(IconCache::default());
        let wins = windows_tracker::list_open_window_groups_cached(&cache);
        println!("Windows OK: {} groups", wins.len());

        let tray = system_widgets::list_tray_background_apps_cached(&cache, &wins);
        let tray_with_icons = tray.iter().filter(|t| t.icon_key.is_some()).count();
        println!("Tray OK: {} background apps ({} with cached icon_key)", tray.len(), tray_with_icons);

        let games = apps_indexer::scan_steam_games();
        println!("Steam OK: {} games found", games.len());

        let layout = system_widgets::get_keyboard_layout_code();
        assert!(!layout.is_empty());
        println!("Layout OK: {}", layout);
    }

    fn make_test_app_state(bar_mode: &str, width: i32) -> AppState {
        let mut cfg = TestBarConfig::default();
        cfg.bar_mode = bar_mode.to_string();
        AppState {
            config: Mutex::new(cfg),
            theme: Arc::new(Mutex::new(ThemeService::in_memory_default_for_tests())),
            theme_watcher: Mutex::new(None),
            explorer_services: Arc::new(file_explorer::ExplorerRuntimeServices::new()),
            helper: HelperRuntime::new(elevated_helper::HELPER_VERSION, win_shell::HOTKEY_MASK_DEFAULT),
            tm_poller: Arc::new(TaskManagerPollerControl::new(config::TM_POLL_INTERVAL_DEFAULT_MS)),
            lock_scans: Arc::new(locks_startup::LockScanCoordinator::new()),
            alttab_session: Mutex::new(AltTabSession::new()),
            osd_session: Mutex::new(OsdSessionState::new()),
            osd_monitor_is_primary: Arc::new(AtomicBool::new(true)),
            osd_layout_hint_ms: Arc::new(AtomicU64::new(TIMESTAMP_NONE)),
            osd_last_layout: Mutex::new((0, String::new())),
            osd_last_volume_push_ms: Arc::new(AtomicU64::new(TIMESTAMP_NONE)),
            osd_volume_step_seq: Arc::new(AtomicU64::new(0)),
            osd_media_pending_seq: Arc::new(AtomicU64::new(0)),
            alttab_prev_fg: Arc::new(AtomicIsize::new(0)),
            overlay_prev_fg: Arc::new(AtomicIsize::new(0)),
            clipboard_prev_fg: Arc::new(AtomicIsize::new(0)),
            clipboard_open_seq: Arc::new(AtomicU64::new(0)),
            clipboard_opened_at_ms: Arc::new(AtomicU64::new(0)),
            clipboard_dismissed_at_ms: Arc::new(AtomicU64::new(0)),
            clipboard_sent_sig: Mutex::new(None),
            icon_cache: Mutex::new(IconCache::default()),
            icon_sources: Mutex::new(HashMap::new()),
            last_window_groups: Mutex::new(Vec::new()),
            cached_tray_apps: Mutex::new(Vec::new()),
            tray_cache_warmed: Arc::new(AtomicBool::new(false)),
            jump_list_cache: Mutex::new(HashMap::new()),
            last_audio_state: Mutex::new(None),
            installed_apps: Mutex::new(Vec::new()),
            indexed_files: Mutex::new(Vec::new()),
            steam_games: Mutex::new(Vec::new()),
            hide_native: false,
            coordinator: Mutex::new(WindowCoordinator::new()),
            overlay_open: Arc::new(AtomicBool::new(false)),
            fullscreen_suppressed: Arc::new(AtomicBool::new(false)),
            secondary_fullscreen_suppressed: Arc::new(AtomicBool::new(false)),
            taskbar_content_width: Mutex::new(width),
            secondary_taskbar_content_width: Mutex::new(None),
            secondary_taskbar_visible: Arc::new(AtomicBool::new(false)),
            primary_taskbar_raster_dpi: AtomicU32::new(0),
            secondary_taskbar_raster_dpi: AtomicU32::new(0),
            last_flyout_req: Mutex::new(None),
            last_flyout_bounds: Mutex::new(None),
            active_start_metrics: Mutex::new(None),
            active_flyout_metrics: Mutex::new(None),
            last_start_rect: Mutex::new(None),
            last_emitted_start_surface: Mutex::new(coordinator::StartSurfaceStateDto::default()),
            start_sent: Mutex::new(StartSentSnapshot::default()),
            flyout_sent_audio: Mutex::new(None),
            flyout_sent_media_sig: Mutex::new(None),
            pending_start_exit: Mutex::new(None),
            pending_flyout_exit: Mutex::new(None),
            flyout_anim_gen: Arc::new(AtomicU64::new(0)),
            start_anim_gen: Arc::new(AtomicU64::new(0)),
            taskbar_anim_gen: Arc::new(AtomicU64::new(0)),
            secondary_taskbar_anim_gen: Arc::new(AtomicU64::new(0)),
            start_backdrop_shown_gen: Arc::new(AtomicU64::new(u64::MAX)),
            flyout_backdrop_shown_gen: Arc::new(AtomicU64::new(u64::MAX)),
            flyout_glide_gen: Arc::new(AtomicU64::new(0)),
            frameless_resize_gen: Arc::new(AtomicU64::new(0)),
            dpi_override: AtomicU32::new(0),
            last_external_fg: Arc::new(AtomicIsize::new(0)),
            suppress_native_start_auto_open_until_ms: Arc::new(AtomicU64::new(0)),
            index_refresh_running: Arc::new(AtomicBool::new(false)),
            start_hydration_running: Arc::new(AtomicBool::new(false)),
            explorer_handoff_acks: Mutex::new(HashMap::new()),
            explorer_handoff_seq: AtomicU64::new(1),
        }
    }

    #[test]
    fn taskbar_bounds_suppressed_during_fullscreen_and_repositioned_on_exit() {
        let mon_rect = PixelRect::new(0, 0, 1920, 1080);
        let mon = win_shell::MonitorRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
            width: 1920,
            height: 1080,
            dpi: 96,
        };
        let borderless_game = coordinator::ForegroundWindowInfo {
            visible: true,
            is_own_process: false,
            class_name: "UnrealWindow".to_string(),
            style: 0x9000_0000,
            rect: mon_rect,
        };
        let state = make_test_app_state("dock", 620);

        // Normal desktop: bounds update allowed with initial Dock width 620 (+ 32px transparent margin = 652, 83px height = 16 + 58 + 9)
        let initial_bounds = plan_taskbar_bounds_update(&state, mon, 1.0, 1.0)
            .expect("bounds should apply on normal desktop");
        assert_eq!(initial_bounds.width(), 652);
        assert_eq!(initial_bounds.height(), 83);
        assert_eq!(initial_bounds.bottom, 1080);

        // Enter fullscreen -> bounds updates must be suppressed (None)
        let fs_snap = win_shell::FullscreenSnapshot {
            notification_state: coordinator::NotificationState::AcceptsNotifications,
            foreground: Some(borderless_game),
            primary_monitor: mon_rect,
        };
        let enter_act = apply_fullscreen_snapshot(&state, None, &fs_snap);
        assert_eq!(enter_act.taskbar_visible, Some(false));
        assert!(state.fullscreen_suppressed.load(Ordering::Acquire));
        assert_eq!(plan_taskbar_bounds_update(&state, mon, 1.0, 1.0), None);

        // Simulate resize_taskbar_dock and set_bar_mode mutations while suppressed
        *state.taskbar_content_width.lock().unwrap() = 840;
        assert_eq!(plan_taskbar_bounds_update(&state, mon, 1.0, 1.0), None);
        state.config.lock().unwrap().bar_mode = "edge".to_string();
        assert_eq!(plan_taskbar_bounds_update(&state, mon, 1.0, 1.0), None);

        // Exit fullscreen -> taskbar_visible == Some(true) and bounds reflect latest Edge mode (58px locked height)
        let desktop_snap = win_shell::FullscreenSnapshot {
            notification_state: coordinator::NotificationState::AcceptsNotifications,
            foreground: None,
            primary_monitor: mon_rect,
        };
        let exit_act = apply_fullscreen_snapshot(&state, None, &desktop_snap);
        assert_eq!(exit_act.taskbar_visible, Some(true));
        assert!(!state.fullscreen_suppressed.load(Ordering::Acquire));

        let restored_edge = plan_taskbar_bounds_update(&state, mon, 1.0, 1.0)
            .expect("bounds should apply on fullscreen exit");
        assert_eq!(restored_edge, PixelRect::new(0, 1080 - 58, 1920, 1080));

        // Switch back to dock -> reflects recorded logical width 840 (+ 32 shadow margin = 872, 83px height)
        state.config.lock().unwrap().bar_mode = "dock".to_string();
        let restored_dock = plan_taskbar_bounds_update(&state, mon, 1.0, 1.0)
            .expect("bounds should apply in dock mode");
        assert_eq!(restored_dock.width(), 872);
        assert_eq!(restored_dock.height(), 83);
    }

    #[test]
    fn abn_fullscreenapp_hint_reevaluates_via_single_authority_and_syncs_state() {
        let mon_rect = PixelRect::new(0, 0, 1920, 1080);
        let mon = win_shell::MonitorRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
            width: 1920,
            height: 1080,
            dpi: 96,
        };
        let maximized_app = coordinator::ForegroundWindowInfo {
            visible: true,
            is_own_process: false,
            class_name: "Chrome_WidgetWin_1".to_string(),
            style: coordinator::WS_CAPTION_FLAG | coordinator::WS_THICKFRAME_FLAG,
            rect: mon_rect,
        };
        let state = make_test_app_state("dock", 620);

        // ABN_FULLSCREENAPP(true) over maximized desktop app keeps taskbar visible & bounds active
        let max_snap = win_shell::FullscreenSnapshot {
            notification_state: coordinator::NotificationState::Busy,
            foreground: Some(maximized_app.clone()),
            primary_monitor: mon_rect,
        };
        let act_max = apply_fullscreen_snapshot(&state, Some(true), &max_snap);
        assert_eq!(act_max, CoordinatorActions::default());
        assert!(!state.fullscreen_suppressed.load(Ordering::Acquire));
        assert!(plan_taskbar_bounds_update(&state, mon, 1.0, 1.0).is_some());

        // ABN_FULLSCREENAPP(false) while D3D fullscreen is active still suppresses taskbar
        let d3d_snap = win_shell::FullscreenSnapshot {
            notification_state: coordinator::NotificationState::RunningD3dFullScreen,
            foreground: Some(maximized_app.clone()),
            primary_monitor: mon_rect,
        };
        let act_d3d = apply_fullscreen_snapshot(&state, Some(false), &d3d_snap);
        assert_eq!(act_d3d.taskbar_visible, Some(false));
        assert!(state.fullscreen_suppressed.load(Ordering::Acquire));
        assert_eq!(plan_taskbar_bounds_update(&state, mon, 1.0, 1.0), None);

        // ABN_FULLSCREENAPP(true) once D3D exits back to maximized app restores taskbar
        let act_restore = apply_fullscreen_snapshot(&state, Some(true), &max_snap);
        assert_eq!(act_restore.taskbar_visible, Some(true));
        assert!(!state.fullscreen_suppressed.load(Ordering::Acquire));
        assert!(plan_taskbar_bounds_update(&state, mon, 1.0, 1.0).is_some());
    }

    #[test]
    fn apply_taskbar_visibility_action_repositions_before_showing_and_skips_on_hide() {
        let trace = std::cell::RefCell::new(Vec::new());
        apply_taskbar_visibility_action(
            None,
            || trace.borrow_mut().push("reposition"),
            |_| trace.borrow_mut().push("visible"),
        );
        assert!(trace.borrow().is_empty());

        apply_taskbar_visibility_action(
            Some(false),
            || trace.borrow_mut().push("reposition"),
            |v| trace.borrow_mut().push(if v { "show" } else { "hide" }),
        );
        assert_eq!(*trace.borrow(), vec!["hide"]);

        trace.borrow_mut().clear();
        apply_taskbar_visibility_action(
            Some(true),
            || trace.borrow_mut().push("reposition"),
            |v| trace.borrow_mut().push(if v { "show" } else { "hide" }),
        );
        assert_eq!(*trace.borrow(), vec!["reposition", "show"]);
    }

    #[test]
    fn dpi_changed_during_fullscreen_persists_until_exit_and_bounds_guard_narrow_and_invalid_sf() {
        let mon_rect = PixelRect::new(0, 0, 2560, 1440);
        let mon = win_shell::MonitorRect {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
            width: 2560,
            height: 1440,
            dpi: 96,
        };
        let state = make_test_app_state("dock", 620);

        // Enter fullscreen
        let fs_snap = win_shell::FullscreenSnapshot {
            notification_state: coordinator::NotificationState::RunningD3dFullScreen,
            foreground: None,
            primary_monitor: mon_rect,
        };
        assert_eq!(
            apply_fullscreen_snapshot(&state, None, &fs_snap).taskbar_visible,
            Some(false)
        );

        // DpiChanged(144 = 150%) arrives while fullscreen-suppressed: persisted but bounds stay suppressed
        state.set_dpi_override(144);
        assert_eq!(state.current_dpi_override(), Some(144));
        assert_eq!(plan_taskbar_bounds_update(&state, mon, 1.0, 1.0), None);

        // Exit fullscreen: bounds immediately use persisted 144 DPI (1.5x), not stale fallback 1.0x
        let desktop_snap = win_shell::FullscreenSnapshot {
            notification_state: coordinator::NotificationState::AcceptsNotifications,
            foreground: None,
            primary_monitor: mon_rect,
        };
        assert_eq!(
            apply_fullscreen_snapshot(&state, None, &desktop_snap).taskbar_visible,
            Some(true)
        );
        let restored = plan_taskbar_bounds_update(&state, mon, 1.0, 1.0)
            .expect("bounds should apply on fullscreen exit");
        // (620 + 32) * 1.5 = 978, height = 83 * 1.5 = 125 (124.5 -> 125)
        assert_eq!(restored.width(), 978);
        assert_eq!(restored.height(), 125);

        // DisplayChanged clears dpi_override so fallback scale_factor applies again
        state.clear_dpi_override();
        assert_eq!(state.current_dpi_override(), None);
        let after_display_change = plan_taskbar_bounds_update(&state, mon, 1.25, 1.0).unwrap();
        // (620 + 32) * 1.25 = 815, height = 83 * 1.25 = 104 (103.75 -> 104)
        assert_eq!(after_display_change.width(), 815);
        assert_eq!(after_display_change.height(), 104);

        // Narrow monitors (< 16px) and non-finite/non-positive scale factors never invert bounds
        let narrow = win_shell::MonitorRect {
            left: 0,
            top: 0,
            right: 10,
            bottom: 40,
            width: 10,
            height: 40,
            dpi: 96,
        };
        for bad_sf in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, -2.0] {
            let dock = compute_taskbar_bounds(narrow, bad_sf, "dock", 620);
            assert!(dock.width() >= 0 && dock.right >= dock.left);
            assert!(dock.height() >= 0 && dock.bottom >= dock.top);
            assert_eq!(dock.width(), 0);
            assert_eq!(dock.height(), 40);

            let edge = compute_taskbar_bounds(narrow, bad_sf, "edge", 620);
            assert_eq!(edge.width(), 10);
            assert_eq!(edge.height(), 40);
        }

        // Valid HiDPI 200% (sf = 2.0) and 225% (sf = 2.25) on normal monitor -> 58*2=116px, 58*2.25=131px Edge
        let hidpi_edge = compute_taskbar_bounds(mon, 2.0, "edge", 620);
        assert_eq!(hidpi_edge, PixelRect::new(0, 1440 - 116, 2560, 1440));
        let hidpi_225_edge = compute_taskbar_bounds(mon, 2.25, "edge", 620);
        assert_eq!(hidpi_225_edge, PixelRect::new(0, 1440 - 131, 2560, 1440));
        let hidpi_225_dock = compute_taskbar_bounds(mon, 2.25, "dock", 620);
        // 83 * 2.25 = 186.75 -> 187
        assert_eq!(hidpi_225_dock.height(), 187);
    }

    #[test]
    fn effective_scale_with_text_scale_factor_and_start_dock_bounds() {
        // Overlay scale (Start & Flyout) preserves TextScaleFactor: 96 DPI (1.0) * 140% = 1.4
        let eff_140 = effective_taskbar_scale_factor(Some(96), 1.0, 1.4);
        assert!((eff_140 - 1.4).abs() < 1e-9);
        assert!((effective_taskbar_scale_factor(None, 1.0, 1.4) - 1.4).abs() < 1e-9);
        assert!((effective_taskbar_scale_factor(Some(144), 1.0, 1.4) - 2.1).abs() < 1e-9);
        // Clamping out-of-range text scale factors
        assert!((effective_taskbar_scale_factor(Some(96), 1.0, 0.5) - 1.0).abs() < 1e-9);
        assert!((effective_taskbar_scale_factor(Some(96), 1.0, 4.0) - 2.25).abs() < 1e-9);
        assert!((effective_taskbar_scale_factor(Some(96), 1.0, f64::NAN) - 1.0).abs() < 1e-9);

        let mon_1440 = win_shell::MonitorRect {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
            width: 2560,
            height: 1440,
            dpi: 96,
        };
        let state = make_test_app_state("dock", 620);
        // Taskbar neutralizes TextScaleFactor=1.4 -> stays pure DPI 1.0x: (620 + 32) = 652, height = 83
        let dock_140 = plan_taskbar_bounds_update(&state, mon_1440, 1.0, 1.4).unwrap();
        assert_eq!(dock_140.width(), 652);
        assert_eq!(dock_140.height(), 83);

        // Start bounds at 1.0x on 1920x1080 -> full 1188x728 logical (1140x680 + 24px shadow pad on all 4 sides)
        let mon_1080 = win_shell::MonitorRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
            width: 1920,
            height: 1080,
            dpi: 96,
        };
        let start_100 = compute_start_bounds(mon_1080, 1.0);
        assert_eq!(start_100.width(), 1188);
        assert_eq!(start_100.height(), 728);
        assert!(start_100.left >= mon_1080.left && start_100.right <= mon_1080.right);
        assert!(start_100.top >= mon_1080.top && start_100.bottom <= mon_1080.bottom);

        // Start bounds at 1.4x on 2560x1440 -> full 1188x728 scaled cleanly (Start keeps TextScaleFactor!)
        let start_1440_140 = compute_start_bounds(mon_1440, 1.4);
        assert_eq!(start_1440_140.width(), (1188.0_f64 * 1.4).round() as i32);
        assert_eq!(start_1440_140.height(), (728.0_f64 * 1.4).round() as i32);
        assert!(start_1440_140.top >= mon_1440.top + 8);

        // Start bounds at 1.4x on 1920x1080 -> clamped cleanly inside monitor bounds
        let start_1080_140 = compute_start_bounds(mon_1080, 1.4);
        assert!(start_1080_140.left >= mon_1080.left + 8);
        assert!(start_1080_140.right <= mon_1080.right - 8);
        assert!(start_1080_140.top >= mon_1080.top + 8);
        assert!(start_1080_140.bottom <= mon_1080.bottom);
    }

    #[test]
    fn windows_diff_fingerprint_skips_identical_and_targets_only_visible_windows() {
        let make_sample =
            |title: &str, active: bool, minimized: bool, icon_key: Option<&str>, monitor: &str| {
                vec![AppWindowGroup {
                    key: "c:\\apps\\zen.exe".to_string(),
                    name: "Zen Browser".to_string(),
                    exe_path: r"C:\Apps\zen.exe".to_string(),
                    aumid: None,
                    icon_key: icon_key.map(str::to_string),
                    icon_data: None,
                    is_active: active,
                    windows: vec![windows_tracker::OpenWindowInfo {
                        hwnd: 1001,
                        pid: 42,
                        title: title.to_string(),
                        exe_path: r"C:\Apps\zen.exe".to_string(),
                        exe_name: "Zen Browser".to_string(),
                        aumid: None,
                        is_active: active,
                        is_minimized: minimized,
                        is_topmost: false,
                        monitor: monitor.to_string(),
                    }],
                }]
            };

        let mut coord = WindowCoordinator::new();
        let mut last_fp: Option<WindowsFingerprint> = None;

        // First poll always emits -> only taskbar is visible
        let g1 = make_sample("Tab 1", true, false, Some("exe:aaa"), "primary");
        assert_eq!(
            diff_window_update_targets(&mut last_fp, &g1, &coord),
            Some(vec!["taskbar"])
        );

        // Identical poll -> NO emit (None)
        assert_eq!(diff_window_update_targets(&mut last_fp, &g1, &coord), None);

        // Open Start -> title change emits to taskbar + start (not flyout)
        let _ = coord.request_toggle_start(Some(true), 100);
        let g2 = make_sample("Tab 2", true, false, Some("exe:aaa"), "primary");
        assert_eq!(
            diff_window_update_targets(&mut last_fp, &g2, &coord),
            Some(vec!["taskbar", "start"])
        );
        assert_eq!(diff_window_update_targets(&mut last_fp, &g2, &coord), None);

        // Open Sound flyout (closes Start) -> minimize change emits to taskbar + flyout
        let _ = coord.request_open_flyout(FlyoutKind::Sound, 200);
        let g3 = make_sample("Tab 2", false, true, Some("exe:aaa"), "primary");
        assert_eq!(
            diff_window_update_targets(&mut last_fp, &g3, &coord),
            Some(vec!["taskbar", "flyout"])
        );

        // Icon key change also triggers diff
        let g4 = make_sample("Tab 2", false, true, Some("exe:bbb"), "primary");
        assert_eq!(
            diff_window_update_targets(&mut last_fp, &g4, &coord),
            Some(vec!["taskbar", "flyout"])
        );

        // Secondary taskbar receives windows-updated ONLY when visible
        let g5 = make_sample("Tab 3", false, false, Some("exe:bbb"), "primary");
        assert_eq!(
            diff_window_update_targets_with_secondary(&mut last_fp, &g5, &coord, true),
            Some(vec!["taskbar", "taskbar-secondary", "flyout"])
        );
        // Identical poll skips broadcast even with secondary visible
        assert_eq!(
            diff_window_update_targets_with_secondary(&mut last_fp, &g5, &coord, true),
            None
        );

        // Dragging a window between monitors ("primary" -> "secondary") MUST invalidate fingerprint!
        let g6 = make_sample("Tab 3", false, false, Some("exe:bbb"), "secondary");
        assert_eq!(
            diff_window_update_targets_with_secondary(&mut last_fp, &g6, &coord, true),
            Some(vec!["taskbar", "taskbar-secondary", "flyout"])
        );
    }

    #[test]
    fn compute_secondary_taskbar_bounds_handles_vertical_display2_scaling_and_clamping() {
        // DISPLAY2 vertical 1440x2560 placed right of 4K primary (3840,0 -> 5280,2560), 96 DPI (TextScaleFactor=1.4 neutralized!)
        let display2 = win_shell::MonitorRect {
            left: 3840,
            top: 0,
            right: 5280,
            bottom: 2560,
            width: 1440,
            height: 2560,
            dpi: 96,
        };

        // 1. Compact Option A secondary dock width 160 (+ 32 padding = 192px at 1.0x DPI-only, 83px height)
        let dock_compact = compute_secondary_taskbar_bounds(display2, 1.4, "dock", 160);
        assert_eq!(dock_compact.width(), 192);
        assert_eq!(dock_compact.height(), 83);
        assert_eq!(dock_compact.left, 3840 + (1440 - 192) / 2);
        assert_eq!(dock_compact.right, dock_compact.left + 192);
        assert_eq!(dock_compact.bottom, 2560);
        assert_eq!(dock_compact.top, 2560 - 83);

        // 2. Wide Dock (1600 logical -> 1632px) clamps cleanly to mon.width - 16 = 1424px
        let dock_clamped = compute_secondary_taskbar_bounds(display2, 1.4, "dock", 1600);
        assert_eq!(dock_clamped.width(), 1424);
        assert_eq!(dock_clamped.left, 3840 + 8);
        assert_eq!(dock_clamped.right, 5280 - 8);
        assert_eq!(dock_clamped.bottom, 2560);

        // 3. Edge mode fills exact DISPLAY2 width and uses pure DPI 58px locked bar height (NOT 1.4x!)
        let edge_sec = compute_secondary_taskbar_bounds(display2, 1.4, "edge", 700);
        assert_eq!(edge_sec, PixelRect::new(3840, 2560 - 58, 5280, 2560));

        // 4. Secondary HiDPI monitor (144 DPI = 1.5x, TextScaleFactor=1.2 ignored!), left-of-primary negative coordinates
        let left_hidpi = win_shell::MonitorRect {
            left: -2560,
            top: 0,
            right: 0,
            bottom: 1440,
            width: 2560,
            height: 1440,
            dpi: 144,
        };
        let left_dock = compute_secondary_taskbar_bounds(left_hidpi, 1.2, "dock", 620);
        // (620 + 32) * 1.5 = 978; 83 * 1.5 = 124.5 -> 125
        assert_eq!(left_dock.width(), 978);
        assert_eq!(left_dock.height(), 125);
        assert!(left_dock.left >= -2560 + 8 && left_dock.right <= -8);
        assert_eq!(left_dock.bottom, 1440);
    }

    fn make_lib_temp_dir(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::AtomicU64;
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "testbar-lib-test-{}-{}-{}",
            tag,
            std::process::id(),
            seq
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn transactional_config_mutation_bumps_revision_skips_noops_and_rolls_back_on_save_error() {
        let dir = make_lib_temp_dir("tx-mutate");
        let cfg_path = dir.join("config.json");
        let state = make_test_app_state("dock", 620);

        // 1. Valid mutation bumps revision 0 -> 1 and writes atomically
        let (updated, changed) = mutate_config_at(&state.config, &cfg_path, |cfg| {
            if cfg.bar_mode == "edge" {
                return false;
            }
            cfg.bar_mode = "edge".to_string();
            true
        })
        .expect("valid mutation must succeed");
        assert!(changed);
        assert_eq!(updated.revision, 1);
        assert_eq!(updated.bar_mode, "edge");
        assert!(cfg_path.exists());
        assert_eq!(config::load_config_from(&cfg_path).revision, 1);

        // 2. No-op mutation returns changed = false, keeps revision = 1, and skips disk write
        std::fs::remove_file(&cfg_path).expect("remove file to prove no-op skips write");
        let (same, changed_noop) = mutate_config_at(&state.config, &cfg_path, |cfg| {
            if cfg.bar_mode == "edge" {
                return false;
            }
            cfg.bar_mode = "edge".to_string();
            true
        })
        .expect("no-op mutation must succeed");
        assert!(!changed_noop);
        assert_eq!(same.revision, 1);
        assert!(!cfg_path.exists(), "no-op mutation must skip disk write");

        // 3. Failed disk write (target is a directory) rolls back in-memory state and revision
        let dir_target = dir.join("existing-dir");
        std::fs::create_dir_all(&dir_target).expect("create dir target");
        let err = mutate_config_at(&state.config, &dir_target, |cfg| {
            cfg.bar_mode = "dock".to_string();
            cfg.autostart = true;
            true
        });
        assert!(err.is_err(), "writing over a directory must return Err");

        let in_mem = state.config.lock().unwrap().clone();
        assert_eq!(in_mem.revision, 1, "revision must not advance on failed save");
        assert_eq!(in_mem.bar_mode, "edge", "bar_mode must roll back on failed save");
        assert!(!in_mem.autostart, "autostart must roll back on failed save");

        let tmp_count = std::fs::read_dir(&dir)
            .expect("read_dir")
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(tmp_count, 0, "no .tmp files may remain after failure");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_v0_migration_and_command_mutations_persist_monotonically() {
        let dir = make_lib_temp_dir("v0-e2e");
        let cfg_path = dir.join("config.json");
        let v0_json = r#"{
          "barMode": "dock",
          "autostart": false,
          "taskbarPins": [
            {
              "id": "p-term",
              "kind": "app",
              "name": "Terminal",
              "subtitle": "Shell",
              "target": "C:\\Windows\\System32\\cmd.exe",
              "altAction": "",
              "accentRgb": "52,211,153",
              "iconKey": "warp"
            }
          ],
          "personalPins": [],
          "personalLinks": [],
          "workFolders": [],
          "workApps": [],
          "studioPins": [],
          "studioTools": [],
          "gameLaunchers": [],
          "gameCombos": [
            {
              "id": "g-1",
              "name": "Game Combo",
              "subtitle": "Steam",
              "targets": ["steam://rungameid/730"],
              "accentRgb": "251,113,133"
            }
          ],
          "customSpaces": []
        }"#;
        std::fs::write(&cfg_path, v0_json).expect("write v0");

        let loaded = config::load_config_from(&cfg_path);
        assert_eq!(loaded.schema_version, config::CURRENT_SCHEMA_VERSION);
        assert_eq!(loaded.revision, 0);
        assert_eq!(loaded.taskbar_pins[0].title, "Terminal");
        assert_eq!(loaded.taskbar_pins[0].match_exe.as_deref(), Some("cmd.exe"));
        assert_eq!(loaded.game_combos[0].kind, "combo");

        let cfg_mutex = Mutex::new(loaded);

        // Add clipboard pin -> revision 1
        let (c1, ch1) = mutate_config_at(&cfg_mutex, &cfg_path, |cfg| {
            config::set_pinned_clipboard(cfg, "pinned-snippet", true)
        })
        .expect("pin clip");
        assert!(ch1);
        assert_eq!(c1.revision, 1);
        assert_eq!(c1.pinned_clipboard, vec!["pinned-snippet"]);

        // Duplicate clipboard pin -> no-op, revision stays 1
        let (c2, ch2) = mutate_config_at(&cfg_mutex, &cfg_path, |cfg| {
            config::set_pinned_clipboard(cfg, "pinned-snippet", true)
        })
        .expect("dup clip");
        assert!(!ch2);
        assert_eq!(c2.revision, 1);

        // Add pin to studio_tools -> revision 2
        let (c3, ch3) = mutate_config_at(&cfg_mutex, &cfg_path, |cfg| {
            config::add_pin_to_space(
                cfg,
                "studio_tools",
                PinItem {
                    id: "tool-1".to_string(),
                    kind: "app".to_string(),
                    title: "7-Zip".to_string(),
                    subtitle: "Archive".to_string(),
                    target: r"C:\Program Files\7-Zip\7zFM.exe".to_string(),
                    args: None,
                    alt_action: String::new(),
                    alt_label: None,
                    accent_rgb: "56,189,248".to_string(),
                    icon_key: "disk".to_string(),
                    icon_data: None,
                    match_exe: None,
                    match_aumid: None,
                    combo_targets: None,
                    custom_icon: None,
                    custom_color: None,
                    tile_size: None,
                    section: None,
                    run_as_admin: false,
                },
            )
        })
        .expect("add studio tool");
        assert!(ch3);
        assert_eq!(c3.revision, 2);
        assert_eq!(
            c3.studio_tools[0].match_exe.as_deref(),
            Some("7zfm.exe")
        );

        let disk_cfg = config::load_config_from(&cfg_path);
        assert_eq!(disk_cfg.revision, 2);
        assert_eq!(disk_cfg.pinned_clipboard, vec!["pinned-snippet"]);
        assert_eq!(disk_cfg.studio_tools.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mutate_config_with_emitter_emits_only_on_real_change_and_rejects_revision_overflow() {
        let dir = make_lib_temp_dir("tx-emitter");
        let cfg_path = dir.join("config.json");
        let state = make_test_app_state("dock", 620);

        // 1. Real change emits exactly once with updated revision
        let mut emitted = Vec::new();
        let (c1, ch1) = mutate_config_with_emitter(
            &state.config,
            &cfg_path,
            |cfg| {
                cfg.bar_mode = "edge".to_string();
                true
            },
            |updated| emitted.push(updated.revision),
        )
        .expect("real change");
        assert!(ch1);
        assert_eq!(c1.revision, 1);
        assert_eq!(emitted, vec![1]);

        // 2. No-op emits zero times
        emitted.clear();
        let (_, ch2) = mutate_config_with_emitter(
            &state.config,
            &cfg_path,
            |_| false,
            |updated| emitted.push(updated.revision),
        )
        .expect("no-op");
        assert!(!ch2);
        assert!(emitted.is_empty());

        // 3. Save error emits zero times and rolls back
        emitted.clear();
        let dir_target = dir.join("bad-dir");
        std::fs::create_dir_all(&dir_target).expect("create dir");
        let err = mutate_config_with_emitter(
            &state.config,
            &dir_target,
            |cfg| {
                cfg.bar_mode = "dock".to_string();
                true
            },
            |updated| emitted.push(updated.revision),
        );
        assert!(err.is_err());
        assert!(emitted.is_empty());
        assert_eq!(state.config.lock().unwrap().bar_mode, "edge");

        // 4. u64::MAX revision overflow returns Err and emits zero times
        state.config.lock().unwrap().revision = u64::MAX;
        emitted.clear();
        let overflow = mutate_config_with_emitter(
            &state.config,
            &cfg_path,
            |cfg| {
                cfg.bar_mode = "dock".to_string();
                true
            },
            |updated| emitted.push(updated.revision),
        );
        assert!(overflow.is_err());
        assert!(emitted.is_empty());
        assert_eq!(state.config.lock().unwrap().revision, u64::MAX);
        assert_eq!(state.config.lock().unwrap().bar_mode, "edge");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_autostart_transaction_rolls_back_registry_on_save_failure() {
        let dir = make_lib_temp_dir("autostart-tx");
        let cfg_path = dir.join("config.json");
        let state = make_test_app_state("dock", 620);

        // 1. Successful enable calls registry(true), bumps revision, persists config
        let mut reg_calls = Vec::new();
        let (c1, ch1) = apply_autostart_transaction(&state.config, &cfg_path, true, |en| {
            reg_calls.push(en);
            Ok(())
        })
        .expect("enable autostart");
        assert!(ch1);
        assert!(c1.autostart);
        assert_eq!(c1.revision, 1);
        assert_eq!(reg_calls, vec![true]);

        // 2. No-op enable syncs registry but skips revision bump
        reg_calls.clear();
        let (c2, ch2) = apply_autostart_transaction(&state.config, &cfg_path, true, |en| {
            reg_calls.push(en);
            Ok(())
        })
        .expect("noop autostart");
        assert!(!ch2);
        assert_eq!(c2.revision, 1);
        assert_eq!(reg_calls, vec![true]);

        // 3. Disk failure triggers compensating registry(prev_enabled = true) rollback
        let dir_target = dir.join("dir-fail");
        std::fs::create_dir_all(&dir_target).expect("create dir");
        reg_calls.clear();
        let err = apply_autostart_transaction(&state.config, &dir_target, false, |en| {
            reg_calls.push(en);
            Ok(())
        });
        assert!(err.is_err(), "save over dir must fail");
        assert_eq!(
            reg_calls,
            vec![false, true],
            "failed save must issue compensating rollback call with previous state"
        );
        let in_mem = state.config.lock().unwrap().clone();
        assert!(in_mem.autostart, "in-memory autostart must remain unchanged");
        assert_eq!(in_mem.revision, 1, "revision must remain unchanged");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_full_document_save_config_ipc_command_is_exposed() {
        let src = include_str!("lib.rs");

        // 1. Parse all handler identifiers registered in tauri::generate_handler![...]
        let marker = "tauri::generate_handler![";
        let handler_start = src.find(marker).expect("generate_handler! must exist") + marker.len();
        let handler_tail = &src[handler_start..];
        let handler_end = handler_tail.find("])").expect("end of generate_handler!");
        let handler_block = &handler_tail[..handler_end];

        let handlers: Vec<String> = handler_block
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .flat_map(|line| line.split(','))
            .map(|tok| tok.trim())
            .filter(|tok| !tok.is_empty())
            .map(|tok| tok.rsplit("::").next().unwrap_or(tok).trim().to_string())
            .collect();

        assert!(!handlers.is_empty(), "generate_handler! must list commands");
        assert!(
            !handlers.iter().any(|h| h == "save_config"),
            "generate_handler! must not register a save_config command: {handlers:?}"
        );

        // 2. Inspect every #[tauri::command] parameter list to ensure none accepts TestBarConfig
        let mut cursor = 0usize;
        let mut checked_commands = 0usize;
        while let Some(rel) = src[cursor..].find("#[tauri::command]") {
            let attr_pos = cursor + rel;
            let line_start = src[..attr_pos].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let line_end = src[attr_pos..]
                .find('\n')
                .map(|i| attr_pos + i)
                .unwrap_or(src.len());
            cursor = line_end;
            if src[line_start..line_end].trim() != "#[tauri::command]" {
                continue;
            }
            let after_attr = &src[line_end..];
            let Some(fn_rel) = after_attr.find("fn ") else {
                continue;
            };
            let fn_slice = &after_attr[fn_rel..];
            let Some(open_paren) = fn_slice.find('(') else {
                continue;
            };
            let mut depth = 0usize;
            let mut close_paren = None;
            for (idx, ch) in fn_slice[open_paren..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            close_paren = Some(open_paren + idx);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let close_paren = close_paren.expect("command signature closing paren");
            let fn_name = fn_slice[3..open_paren].trim();
            let params = &fn_slice[open_paren + 1..close_paren];
            assert!(
                !params.contains("TestBarConfig"),
                "#[tauri::command] `{fn_name}` must not accept a full TestBarConfig parameter"
            );
            checked_commands += 1;
        }
        assert!(
            checked_commands >= 10,
            "expected to inspect all tauri commands, found {checked_commands}"
        );
    }

    #[test]
    fn audio_split_diff_gating_targets_only_visible_surfaces_and_skips_unchanged() {
        let mut coord = WindowCoordinator::new();
        let mut last_master: Option<AudioMasterState> = None;
        let mut last_mixer: Option<AudioState> = None;

        let mut full = AudioState {
            available: true,
            master_volume: 52,
            master_muted: false,
            mic_muted: false,
            master_peak: 0.0,
            mic_peak: 0.0,
            devices: vec![audio::AudioDeviceInfo {
                id: "d1".into(),
                name: "Speakers (Realtek)".into(),
                short_name: "Speakers".into(),
                is_default: true,
            }],
            input_devices: vec![],
            sessions: vec![],
        };
        let master1 = full.to_master_state();

        // 1. Idle desktop: first master poll targets taskbar only; mixer is NEVER emitted
        assert_eq!(
            diff_audio_master_targets(&mut last_master, &master1, &coord, false),
            Some(vec!["taskbar"])
        );
        assert_eq!(
            diff_audio_master_targets(&mut last_master, &master1, &coord, false),
            None,
            "identical master state must not re-emit"
        );
        assert_eq!(
            diff_audio_mixer_targets(&mut last_mixer, &full, &coord),
            None,
            "mixer must never emit while Start and Quick Sound are hidden"
        );

        // 2. Open Tray flyout: still no mixer emission, master skips hidden flyout
        let _ = coord.request_open_flyout(FlyoutKind::Tray, 100);
        full.master_volume = 56;
        let master2 = full.to_master_state();
        assert_eq!(
            diff_audio_master_targets(&mut last_master, &master2, &coord, true),
            Some(vec!["taskbar", "taskbar-secondary"])
        );
        assert_eq!(diff_audio_mixer_targets(&mut last_mixer, &full, &coord), None);

        // 3. Open Sound flyout: mixer emits to flyout only; identical poll skips
        let _ = coord.request_open_flyout(FlyoutKind::Sound, 200);
        assert_eq!(
            diff_audio_mixer_targets(&mut last_mixer, &full, &coord),
            Some(vec!["flyout"])
        );
        assert_eq!(
            diff_audio_mixer_targets(&mut last_mixer, &full, &coord),
            None
        );

        // 4. Master change while Sound open targets taskbar + secondary + flyout
        full.master_volume = 60;
        let master3 = full.to_master_state();
        assert_eq!(
            diff_audio_master_targets(&mut last_master, &master3, &coord, true),
            Some(vec!["taskbar", "taskbar-secondary", "flyout"])
        );

        // 5. Open Start (closes Sound): mixer emits to start only
        let _ = coord.request_toggle_start(Some(true), 300);
        assert_eq!(
            diff_audio_mixer_targets(&mut last_mixer, &full, &coord),
            Some(vec!["start"])
        );
        assert_eq!(
            diff_audio_mixer_targets(&mut last_mixer, &full, &coord),
            None
        );
    }

    #[test]
    fn custom_space_accent_sanitization_validates_hex_and_derives_rgb() {
        assert_eq!(
            sanitize_custom_space_accent(Some("#38bdf8"), Some("56, 189, 248")),
            ("#38BDF8".to_string(), "56,189,248".to_string())
        );
        assert_eq!(
            sanitize_custom_space_accent(Some("#34d399"), None),
            ("#34D399".to_string(), "52,211,153".to_string())
        );
        assert_eq!(
            sanitize_custom_space_accent(Some("not-a-color"), Some("999,0,0")),
            ("#A78BFA".to_string(), "167,139,250".to_string())
        );
        assert_eq!(
            sanitize_custom_space_accent(None, None),
            ("#A78BFA".to_string(), "167,139,250".to_string())
        );
    }

    #[test]
    fn hidden_window_slow_poller_suppression_gates_media_telemetry_peripherals_and_clipboard() {
        let mut coord = WindowCoordinator::new();

        // 1. Start hidden (idle desktop): ZERO media/telemetry/peripherals/clipboard IPC
        assert!(!should_poll_start_widgets(&coord));
        assert!(!should_emit_start_clipboard_update(&coord));
        assert_eq!(
            plan_slow_poll_tick(&coord, 0, true),
            SlowPollPlan {
                poll_media: false,
                poll_telemetry: false,
                poll_peripherals: false,
                enforce_hide_native: true,
            }
        );

        // 2. Flyout open (e.g. Sound) while Start stays hidden: still suppresses Start widgets!
        let _ = coord.request_open_flyout(FlyoutKind::Sound, 100);
        assert!(!should_poll_start_widgets(&coord));
        assert!(!should_emit_start_clipboard_update(&coord));
        assert_eq!(
            plan_slow_poll_tick(&coord, 0, false),
            SlowPollPlan {
                poll_media: false,
                poll_telemetry: false,
                poll_peripherals: false,
                enforce_hide_native: false,
            }
        );

        // 3. Start visible: tick 0 polls all three, tick 1 polls media only, tick 2 polls media + telemetry
        let _ = coord.request_toggle_start(Some(true), 200);
        assert!(should_poll_start_widgets(&coord));
        assert!(should_emit_start_clipboard_update(&coord));
        assert_eq!(
            plan_slow_poll_tick(&coord, 0, true),
            SlowPollPlan {
                poll_media: true,
                poll_telemetry: true,
                poll_peripherals: true,
                enforce_hide_native: true,
            }
        );
        assert_eq!(
            plan_slow_poll_tick(&coord, 1, true),
            SlowPollPlan {
                poll_media: true,
                poll_telemetry: false,
                poll_peripherals: false,
                enforce_hide_native: false,
            }
        );
        assert_eq!(
            plan_slow_poll_tick(&coord, 2, true),
            SlowPollPlan {
                poll_media: true,
                poll_telemetry: true,
                poll_peripherals: false,
                enforce_hide_native: false,
            }
        );

        // 4. Closing Start immediately suppresses Start slow-poller widgets again
        let _ = coord.request_toggle_start(Some(false), 300);
        assert!(!should_poll_start_widgets(&coord));
        assert!(!should_emit_start_clipboard_update(&coord));
    }

    #[test]
    fn media_action_ipc_contains_zero_thread_sleep() {
        let src = include_str!("lib.rs");
        let start = src
            .find("fn media_action(")
            .expect("media_action command must exist");
        let tail = &src[start..];
        let end = tail.find("\n#[tauri::command]").unwrap_or(tail.len());
        let body = &tail[..end];
        assert!(
            !body.contains("sleep"),
            "media_action IPC must never call thread::sleep: {body}"
        );
    }

    #[test]
    fn combo_target_parser_supports_uris_quoted_unquoted_args_and_discord_squirrel() {
        let steam = windows_tracker::parse_combo_target("steam://rungameid/730").unwrap();
        assert_eq!(steam.target, "steam://rungameid/730");
        assert_eq!(steam.args, None);

        let quoted = windows_tracker::parse_combo_target(
            r#""C:\Users\Alex\AppData\Local\Discord\Update.exe" --processStart Discord.exe"#,
        )
        .unwrap();
        assert_eq!(
            quoted.target,
            r"C:\Users\Alex\AppData\Local\Discord\Update.exe"
        );
        assert_eq!(quoted.args.as_deref(), Some("--processStart Discord.exe"));

        let unquoted = windows_tracker::parse_combo_target(
            r"C:\Users\Alex Doe\AppData\Local\Discord\Update.exe --processStart Discord.exe",
        )
        .unwrap();
        assert_eq!(
            unquoted.target,
            r"C:\Users\Alex Doe\AppData\Local\Discord\Update.exe"
        );
        assert_eq!(unquoted.args.as_deref(), Some("--processStart Discord.exe"));

        // Legacy bare Discord\Update.exe auto-supplies --processStart Discord.exe
        let bare_discord = windows_tracker::parse_combo_target(
            r"C:\Users\Alex\AppData\Local\Discord\Update.exe",
        )
        .unwrap();
        assert_eq!(
            bare_discord.target,
            r"C:\Users\Alex\AppData\Local\Discord\Update.exe"
        );
        assert_eq!(
            bare_discord.args.as_deref(),
            Some("--processStart Discord.exe")
        );

        assert!(windows_tracker::parse_combo_target("   ").is_err());
    }

    #[test]
    fn paint_sync_anchor_origin_event_shapes_pid_hwnd_map_and_icon_sources_work_cleanly() {
        // 1. Anchor origin X clamps cleanly within [16, total_w - 16] logical px (16px flyout shadow pad)
        assert!((compute_flyout_anchor_origin_x(500, 400, 320.0, 1.0) - 100.0).abs() < 1e-6);
        assert!((compute_flyout_anchor_origin_x(405, 400, 320.0, 1.0) - 16.0).abs() < 1e-6);
        assert!((compute_flyout_anchor_origin_x(999, 400, 320.0, 1.0) - 304.0).abs() < 1e-6);
        assert!((compute_flyout_anchor_origin_x(700, 400, 320.0, 1.5) - 200.0).abs() < 1e-6);

        // 2. StartStateEvent, StartShownEvent, and FlyoutHideEvent serialize in camelCase
        let start_ev = StartStateEvent {
            open: true,
            gen: 7,
            monitor: Some("secondary".to_string()),
            immediate: false,
            fullscreen_overlay: false,
        };
        let start_json = serde_json::to_value(&start_ev).unwrap();
        assert_eq!(start_json["open"], true);
        assert_eq!(start_json["gen"], 7);
        assert_eq!(start_json["monitor"], "secondary");
        assert!(start_json.get("immediate").is_none());

        let shown_ev = StartShownEvent {
            open: true,
            gen: 7,
            monitor: Some("primary".to_string()),
        };
        let shown_json = serde_json::to_value(&shown_ev).unwrap();
        assert_eq!(shown_json["open"], true);
        assert_eq!(shown_json["gen"], 7);
        assert_eq!(shown_json["monitor"], "primary");

        let hide_ev = FlyoutHideEvent { gen: 12 };
        assert_eq!(serde_json::to_value(&hide_ev).unwrap()["gen"], 12);

        // 3. build_pid_to_hwnd_map prefers active window for multi-window PIDs
        let groups = vec![AppWindowGroup {
            key: "code".into(),
            name: "VS Code".into(),
            exe_path: r"C:\Apps\Code.exe".into(),
            aumid: None,
            icon_key: Some("exe:123".into()),
            icon_data: None,
            is_active: true,
            windows: vec![
                windows_tracker::OpenWindowInfo {
                    hwnd: 100,
                    pid: 777,
                    title: "Old".into(),
                    is_active: false,
                    ..Default::default()
                },
                windows_tracker::OpenWindowInfo {
                    hwnd: 200,
                    pid: 777,
                    title: "Active".into(),
                    is_active: true,
                    ..Default::default()
                },
            ],
        }];
        let map = build_pid_to_hwnd_map(&groups);
        assert_eq!(map.get(&777), Some(&200));

        // 4. register_icon_sources stores valid pairs and skips blanks
        let state = make_test_app_state("dock", 620);
        state.register_icon_sources(vec![
            ("exe:abc".into(), r"C:\Apps\Code.exe".into()),
            ("".into(), r"C:\Bad.exe".into()),
            ("exe:empty".into(), "".into()),
        ]);
        let sources = state.icon_sources.lock().unwrap();
        assert_eq!(sources.get("exe:abc").map(String::as_str), Some(r"C:\Apps\Code.exe"));
        assert_eq!(sources.len(), 1);
    }

    #[test]
    fn normalize_session_volume_scalar_clamps_strictly_without_percent_heuristic() {
        assert!((normalize_session_volume_scalar(0.0) - 0.0).abs() < 1e-6);
        assert!((normalize_session_volume_scalar(0.01) - 0.01).abs() < 1e-6);
        assert_eq!((normalize_session_volume_scalar(0.01) * 100.0).round() as u32, 1);
        assert!((normalize_session_volume_scalar(0.5) - 0.5).abs() < 1e-6);
        assert!((normalize_session_volume_scalar(1.0) - 1.0).abs() < 1e-6);
        // No `> 1.0` heuristic: out-of-range values strictly clamp to 1.0, never rescale by /100
        assert!((normalize_session_volume_scalar(2.0) - 1.0).abs() < 1e-6);
        assert!((normalize_session_volume_scalar(50.0) - 1.0).abs() < 1e-6);
        assert!((normalize_session_volume_scalar(-0.25) - 0.0).abs() < 1e-6);
        assert!((normalize_session_volume_scalar(f32::NAN) - 0.0).abs() < 1e-6);
        assert!((normalize_session_volume_scalar(f32::INFINITY) - 0.0).abs() < 1e-6);
        assert!((normalize_session_volume_scalar(f32::NEG_INFINITY) - 0.0).abs() < 1e-6);
    }

    #[test]
    fn pin_icon_fallback_matches_installed_apps_flyout_height_clamp_and_secondary_width_default() {
        // 1. Secondary taskbar Option A content width NEVER inherits primary's 7-pin width (defaults to compact 160px)
        let state = make_test_app_state("dock", 740);
        assert_eq!(
            resolve_secondary_taskbar_content_width(&state),
            SECONDARY_DOCK_DEFAULT_CONTENT_WIDTH_LOGICAL
        );
        *state.taskbar_content_width.lock().unwrap() = 510;
        assert_eq!(
            resolve_secondary_taskbar_content_width(&state),
            SECONDARY_DOCK_DEFAULT_CONTENT_WIDTH_LOGICAL
        );
        *state.secondary_taskbar_content_width.lock().unwrap() = Some(220);
        assert_eq!(resolve_secondary_taskbar_content_width(&state), 220);

        // 2. Flyout max height clamps cleanly in [240, 620] logical px
        assert!((compute_flyout_max_height_logical(1080, 1.0) - 620.0).abs() < 1e-6);
        assert!((compute_flyout_max_height_logical(1440, 1.4) - 620.0).abs() < 1e-6);
        assert!((compute_flyout_max_height_logical(768, 1.25) - 526.4).abs() < 1e-6);
        assert!((compute_flyout_max_height_logical(300, 1.0) - 240.0).abs() < 1e-6);

        // 3. Pin fallback icon matching against installed_apps covers Spark, Claude, Yandex Browser
        //    (without colliding with Yandex Music!), Discord, and Windows Terminal (wt.exe)
        let apps = vec![
            IndexedApp {
                id: "uwp-0".into(),
                name: "Windows Terminal".into(),
                category: "Разработка".into(),
                target: r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into(),
                aumid: Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into()),
                icon_key: Some("aumid:wt".into()),
                icon_data: None,
            },
            IndexedApp {
                id: "uwp-1".into(),
                name: "Spark".into(),
                category: "Общение".into(),
                target: r"shell:AppsFolder\Readdle.SparkDesktop_abc!App".into(),
                aumid: Some("Readdle.SparkDesktop_abc!App".into()),
                icon_key: Some("aumid:spark".into()),
                icon_data: None,
            },
            IndexedApp {
                id: "uwp-2".into(),
                name: "Claude".into(),
                category: "AI".into(),
                target: r"shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude".into(),
                aumid: Some("Claude_pzs8sxrjxfjjc!Claude".into()),
                icon_key: Some("aumid:claude".into()),
                icon_data: None,
            },
            IndexedApp {
                id: "app-0".into(),
                name: "Яндекс Браузер".into(),
                category: "Интернет".into(),
                target: r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Yandex.lnk".into(),
                aumid: None,
                icon_key: Some("file:yandex".into()),
                icon_data: None,
            },
            IndexedApp {
                id: "app-1".into(),
                name: "Яндекс Музыка".into(),
                category: "Медиа".into(),
                target: r"C:\Users\me\AppData\Local\Programs\YandexMusic\Яндекс Музыка.exe".into(),
                aumid: None,
                icon_key: Some("exe:ymusic".into()),
                icon_data: None,
            },
            IndexedApp {
                id: "app-2".into(),
                name: "Discord".into(),
                category: "Общение".into(),
                target: r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Discord Inc\Discord.lnk".into(),
                aumid: None,
                icon_key: Some("file:discord".into()),
                icon_data: None,
            },
        ];

        assert_eq!(
            find_matching_indexed_app_icon_source(
                r"C:\Users\me\AppData\Local\Microsoft\WindowsApps\wt.exe",
                &[PinIconLookupHint {
                    title: "Терминал".into(),
                    icon_key: "warp".into(),
                    match_exe: Some("wt.exe".into()),
                    match_aumid: None,
                }],
                &apps,
            )
            .as_deref(),
            Some(r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")
        );

        assert_eq!(
            find_matching_indexed_app_icon_source(
                "https://claude.ai",
                &[PinIconLookupHint {
                    title: "Claude".into(),
                    icon_key: "claude".into(),
                    match_exe: None,
                    match_aumid: None,
                }],
                &apps,
            )
            .as_deref(),
            Some(r"shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude")
        );

        assert_eq!(
            find_matching_indexed_app_icon_source(
                "Spark",
                &[PinIconLookupHint {
                    title: "Spark Mail".into(),
                    icon_key: "spark".into(),
                    match_exe: None,
                    match_aumid: None,
                }],
                &apps,
            )
            .as_deref(),
            Some(r"shell:AppsFolder\Readdle.SparkDesktop_abc!App")
        );

        assert_eq!(
            find_matching_indexed_app_icon_source(
                "browser.exe",
                &[PinIconLookupHint {
                    title: "Яндекс".into(),
                    icon_key: "yandex".into(),
                    match_exe: Some("browser.exe".into()),
                    match_aumid: None,
                }],
                &apps,
            )
            .as_deref(),
            Some(r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Yandex.lnk")
        );

        assert_eq!(
            find_matching_indexed_app_icon_source(
                "https://music.yandex.ru",
                &[PinIconLookupHint {
                    title: "Я.Музыка".into(),
                    icon_key: "ymusic".into(),
                    match_exe: None,
                    match_aumid: None,
                }],
                &apps,
            )
            .as_deref(),
            Some(r"C:\Users\me\AppData\Local\Programs\YandexMusic\Яндекс Музыка.exe")
        );

        assert_eq!(
            find_matching_indexed_app_icon_source(
                r"C:\Users\me\AppData\Local\Discord\Update.exe",
                &[PinIconLookupHint {
                    title: "Discord".into(),
                    icon_key: "discord".into(),
                    match_exe: Some("discord.exe".into()),
                    match_aumid: None,
                }],
                &apps,
            )
            .as_deref(),
            Some(r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Discord Inc\Discord.lnk")
        );
    }

    #[test]
    fn wave2b_backdrop_insets_tray_height_payload_and_structural_audio_diff() {
        // 1. Path 1 DComp backdrop insets & dynamic `radiusProfile` radii match CSS contract
        let standard = ThemeProfile::default().resolved_tokens;
        let mut sharp_profile = ThemeProfile::default();
        sharp_profile.geometry.radius_profile = "sharp".into();
        sharp_profile.recompute_resolved_tokens_with_os_accent(None);
        let sharp = sharp_profile.resolved_tokens;
        let mut soft_profile = ThemeProfile::default();
        soft_profile.geometry.radius_profile = "soft".into();
        soft_profile.recompute_resolved_tokens_with_os_accent(None);
        let soft = soft_profile.resolved_tokens;

        assert_eq!(
            taskbar_backdrop_insets_and_radius("dock", 1.0, &standard),
            (BackdropInsets::new(16, 16, 16, 9), 16.0)
        );
        assert_eq!(
            taskbar_backdrop_insets_and_radius("dock", 1.0, &sharp),
            (BackdropInsets::new(16, 16, 16, 9), 10.0)
        );
        assert_eq!(
            taskbar_backdrop_insets_and_radius("dock", 1.0, &soft),
            (BackdropInsets::new(16, 16, 16, 9), 20.0)
        );
        assert_eq!(
            taskbar_backdrop_insets_and_radius("edge", 1.5, &soft),
            (BackdropInsets::ZERO, 0.0)
        );
        let (start_insets, start_radius) = start_backdrop_insets_and_radius(1.4, &standard);
        assert_eq!(start_insets, BackdropInsets::uniform(34));
        assert!((start_radius - (20.0 * 1.4_f64) as f32).abs() < 1e-4);
        assert_eq!(start_backdrop_insets_and_radius(1.0, &sharp).1, 14.0);
        assert_eq!(start_backdrop_insets_and_radius(1.0, &soft).1, 24.0);

        for kind in [
            FlyoutKind::Tray,
            FlyoutKind::Calendar,
            FlyoutKind::Weather,
            FlyoutKind::Battery,
            FlyoutKind::Preview,
        ] {
            assert_eq!(
                flyout_backdrop_insets_and_radius(kind, 1.0, &standard),
                (BackdropInsets::uniform(16), 12.0)
            );
            assert_eq!(flyout_backdrop_insets_and_radius(kind, 1.0, &sharp).1, 8.0);
            assert_eq!(flyout_backdrop_insets_and_radius(kind, 1.0, &soft).1, 16.0);
        }

        // 2. Tray flyout initial height matches flyoutLogic.ts computeTrayFlyoutHeight
        assert_eq!(compute_tray_flyout_height_logical(0), 128);
        assert_eq!(compute_tray_flyout_height_logical(6), 128);
        assert_eq!(compute_tray_flyout_height_logical(12), 128);
        assert_eq!(compute_tray_flyout_height_logical(18), 160); // 3 rows = 110 + 50
        assert_eq!(compute_tray_flyout_height_logical(24), 198); // 4 rows = 148 + 50
        assert_eq!(compute_tray_flyout_height_logical(60), 274); // capped at 224 + 50

        // 3. embed_tray_apps_into_payload preserves existing object fields and replaces non-object payloads
        let sample_tray = vec![TrayAppItem {
            id: "steam".into(),
            hwnd: Some(1234),
            pid: 99,
            all_pids: vec![99],
            name: "Steam".into(),
            exe_path: r"C:\Program Files (x86)\Steam\steam.exe".into(),
            icon_key: Some("tray:abc".into()),
            icon_data: None,
            initial_tooltip: Some("Steam".into()),
            tray_icon_id: None,
            promoted: false,
        }];
        let mut obj_payload = serde_json::json!({ "source": "taskbar" });
        embed_tray_apps_into_payload(&mut obj_payload, &sample_tray);
        assert_eq!(obj_payload["source"], "taskbar");
        assert_eq!(obj_payload["trayApps"].as_array().unwrap().len(), 1);
        assert_eq!(obj_payload["trayApps"][0]["name"], "Steam");

        let mut null_payload = serde_json::Value::Null;
        embed_tray_apps_into_payload(&mut null_payload, &sample_tray);
        assert_eq!(null_payload["trayApps"].as_array().unwrap().len(), 1);

        // 4. diff_audio_mixer_targets ignores volatile peak & session is_active jitter (AudioState::structurally_eq)
        let mut coord = WindowCoordinator::new();
        let _ = coord.request_toggle_start(Some(true), 100);
        let mut last_mixer: Option<AudioState> = None;
        let mut aud = AudioState {
            available: true,
            master_volume: 65,
            master_muted: false,
            mic_muted: false,
            master_peak: 0.12,
            mic_peak: 0.04,
            devices: vec![],
            input_devices: vec![],
            sessions: vec![audio::AudioSessionInfo {
                id: "s1".into(),
                pid: 42,
                pids: vec![42],
                name: "Discord".into(),
                volume: 80,
                muted: false,
                is_active: true,
                peak: 0.25,
                icon_key: None,
            }],
        };
        assert_eq!(
            diff_audio_mixer_targets(&mut last_mixer, &aud, &coord),
            Some(vec!["start"])
        );
        // Volatile peak / is_active changes MUST NOT re-emit audio-mixer-updated!
        aud.master_peak = 0.89;
        aud.mic_peak = 0.55;
        aud.sessions[0].peak = 0.91;
        aud.sessions[0].is_active = false;
        assert_eq!(
            diff_audio_mixer_targets(&mut last_mixer, &aud, &coord),
            None
        );
        // Structural volume change MUST re-emit
        aud.sessions[0].volume = 72;
        assert_eq!(
            diff_audio_mixer_targets(&mut last_mixer, &aud, &coord),
            Some(vec!["start"])
        );

        // 5. claim_backdrop_enter_gen suppresses duplicate/in-place scrub & OSD animations
        let anim_gen = AtomicU64::new(5);
        let shown_gen = AtomicU64::new(u64::MAX);
        assert!(!claim_backdrop_enter_gen(&anim_gen, &shown_gen, 4, true)); // stale gen
        assert!(!claim_backdrop_enter_gen(&anim_gen, &shown_gen, 5, false)); // hidden
        assert!(claim_backdrop_enter_gen(&anim_gen, &shown_gen, 5, true)); // cold open -> claims once
        assert!(!claim_backdrop_enter_gen(&anim_gen, &shown_gen, 5, true)); // duplicate -> suppressed
        // In-place scrub/OSD already marks shown_gen == anim_gen -> must NOT re-animate
        anim_gen.store(6, Ordering::SeqCst);
        shown_gen.store(6, Ordering::SeqCst);
        assert!(!claim_backdrop_enter_gen(&anim_gen, &shown_gen, 6, true));

        // 6. Jump list cache key normalization & ContextApp payload embedding
        assert_eq!(
            jump_list_cache_key("  C:\\Program Files\\App.EXE ", Some("App.AUMID")),
            jump_list_cache_key("c:\\program files\\app.exe", Some(" app.aumid "))
        );
        let sample_jl = vec![JumpListItem {
            title: "New Window".into(),
            target: "C:\\app.exe".into(),
            args: Some("--new-window".into()),
            kind: "task".into(),
        }];
        let mut ctx_payload = serde_json::json!({ "target": "C:\\app.exe", "title": "App" });
        embed_jump_list_into_payload(&mut ctx_payload, &sample_jl);
        assert_eq!(ctx_payload["title"], "App");
        assert_eq!(ctx_payload["jumpList"].as_array().unwrap().len(), 1);
        assert_eq!(ctx_payload["jumpList"][0]["title"], "New Window");

        // 7. Wave 7 Start/Flyout dirty-gating hashes are deterministic & change-sensitive
        let clip_a = vec![ClipboardEntry {
            id: "c1".into(),
            tag: "TXT".into(),
            text: "hello".into(),
            color: None,
            pinned: false,
            preview: "hello".into(),
            line_count: 1,
            char_count: 5,
            kind: "text".into(),
            created_at_ms: 1000,
            has_rich_format: false,
            image_width: None,
            image_height: None,
            image_bytes: None,
            image_hash: None,
        }];
        let mut clip_b = clip_a.clone();
        assert_eq!(hash_clipboard_entries(&clip_a), hash_clipboard_entries(&clip_b));
        clip_b[0].pinned = true;
        assert_ne!(hash_clipboard_entries(&clip_a), hash_clipboard_entries(&clip_b));

        let mut med_a = MediaState::default();
        med_a.has_session = true;
        med_a.title = "Track A".into();
        let mut med_b = med_a.clone();
        assert_eq!(hash_media_state(&med_a), hash_media_state(&med_b));
        med_b.title = "Track B".into();
        assert_ne!(hash_media_state(&med_a), hash_media_state(&med_b));
    }

    #[test]
    fn wave3a_patch_arg_pin_hints_spaces_and_custom_icon_loader() {
        assert_eq!(PatchArg::<String>::Unset.into_double_option(), None);
        assert_eq!(PatchArg::<String>::Null.into_double_option(), Some(None));
        assert_eq!(
            PatchArg::Value("terminal".to_string()).into_double_option(),
            Some(Some("terminal".to_string()))
        );
        assert_eq!(PatchArg::<f64>::Null.into_double_option(), Some(None));
        assert_eq!(
            PatchArg::Value(55.75).into_double_option(),
            Some(Some(55.75))
        );

        let mut cfg = TestBarConfig::default();
        cfg.spaces[0].items.push(PinItem {
            id: "sp-custom".into(),
            kind: "app".into(),
            title: "Custom App".into(),
            target: r"C:\Apps\Custom\custom.exe".into(),
            icon_key: "custom-k".into(),
            match_exe: Some("custom.exe".into()),
            ..Default::default()
        });
        let hints = collect_pin_hints_for_target(&cfg, r"C:\Apps\Custom\custom.exe");
        assert!(hints.iter().any(|h| h.icon_key == "custom-k"));

        // Verify load_custom_icon_image_data_uri returns valid data:image/png;base64,... for a tiny PNG
        let dir = make_lib_temp_dir("custom-icon");
        let png_path = dir.join("tiny.png");
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255])
                .unwrap();
        }
        std::fs::write(&png_path, &png_bytes).unwrap();
        let data_uri = load_custom_icon_image_data_uri(&png_path).expect("tiny PNG should load");
        assert!(data_uri.starts_with("data:image/png;base64,"));
        assert!(config::sanitize_custom_icon_data(&data_uri).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tauri_builder_disables_tao_raw_input_so_ll_keyboard_hook_fires_when_start_is_focused() {
        let src = include_str!("lib.rs");
        assert!(
            src.contains(".device_event_filter(tauri::DeviceEventFilter::Always)"),
            "tauri::Builder MUST set DeviceEventFilter::Always so tao's RegisterRawInputDevices does not suppress WH_KEYBOARD_LL when start/flyout is focused on Windows 11"
        );
    }

    #[test]
    fn motion_preset_speed_scale_and_reduced_motion_govern_taskbar_and_exit_fallbacks() {
        // 1. Default fluid_spring at 1.0x speed
        assert_eq!(
            resolve_taskbar_motion_params("fluid_spring", 1.0, true),
            (160, 120, 14.0, 0.97)
        );
        assert_eq!(compute_exit_fallback_ms(135, "fluid_spring", 1.0, true), 180);
        assert_eq!(compute_exit_fallback_ms(130, "fluid_spring", 1.0, true), 175);

        // 2. Slow speedScale (0.5x => motionDurationScale 2.0): fallback never truncates live exit
        assert_eq!(
            resolve_taskbar_motion_params("fluid_spring", 2.0, true),
            (320, 240, 14.0, 0.97)
        );
        assert_eq!(compute_exit_fallback_ms(135, "fluid_spring", 2.0, true), 315);
        assert_eq!(compute_exit_fallback_ms(130, "fluid_spring", 2.0, true), 305);

        // 3. Snappy preset (duration scale 0.65)
        assert_eq!(
            resolve_taskbar_motion_params("snappy", 0.65, true),
            (104, 78, 14.0, 0.97)
        );

        // 4. OS prefers-reduced-motion (SPI_GETCLIENTAREAANIMATION == 0): 80ms opacity-only, zero offset/scale
        assert_eq!(
            resolve_taskbar_motion_params("fluid_spring", 1.0, false),
            (80, 80, 0.0, 1.0)
        );
        assert_eq!(compute_exit_fallback_ms(135, "fluid_spring", 1.0, false), 125);

        // 5. motion.preset == "none": instant 0ms hide/show, zero offset/scale, tight 35ms safety net
        assert_eq!(
            resolve_taskbar_motion_params("none", 1.0, true),
            (0, 0, 0.0, 1.0)
        );
        assert_eq!(compute_exit_fallback_ms(135, "none", 2.0, true), 35);
    }

    #[test]
    fn story14_shell_host_commands_overlay_rects_and_hotkey_router_invariants() {
        let src = include_str!("lib.rs");
        for cmd in [
            "start_frameless_resize",
            "show_shell_window",
            "hide_shell_window",
            "minimize_shell_window",
            "toggle_maximize_shell_window",
            "set_shell_window_always_on_top",
            "get_shell_window_state",
            "set_hotkey_settings",
        ] {
            assert!(
                src.contains(cmd),
                "lib.rs must register Story 1.4 command `{cmd}`"
            );
        }
        assert!(src.contains("api.prevent_close()"));

        // Overlay rect sizing honors dpi * TextScaleFactor and clamps inside work area
        let mon = coordinator::MonitorWorkArea {
            id: r"\\.\DISPLAY1".to_string(),
            work_area: PixelRect::new(0, 0, 1920, 1028),
            monitor_rect: PixelRect::new(0, 0, 1920, 1080),
            dpi: 144, // 1.5x
            is_primary: true,
        };
        for label in coordinator::OVERLAY_WINDOW_LABELS {
            let (rect, sf) = compute_overlay_window_rect(label, &mon, 1.25);
            assert!((sf - 1.875).abs() < 0.001);
            assert!(rect.left >= mon.work_area.left);
            assert!(rect.top >= mon.work_area.top);
            assert!(rect.right <= mon.work_area.right);
            assert!(rect.bottom <= mon.work_area.bottom);
            assert!(rect.width() >= 160 && rect.height() >= 64);
        }

        // HotkeySettings -> router mask mapping matches defaults (including Win+E) & per-chord toggles
        let defaults = config::HotkeySettings::default();
        assert!(defaults.win_e);
        let def_mask = win_shell::hotkey_mask_from_settings(&defaults);
        assert_eq!(def_mask, win_shell::HOTKEY_MASK_DEFAULT);
        assert_ne!(def_mask & win_shell::HOTKEY_MASK_EXPLORER_WIN_E, 0);

        // Story 2.1 Obsidian Explorer commands & handoff wiring
        for cmd in ["list_subfolders", "eject_drive", "save_explorer_session"] {
            assert!(
                src.contains(cmd),
                "lib.rs must register Story 2.1 command `{cmd}`"
            );
        }
        assert!(src.contains("explorer-open-location"));
        assert!(src.contains("PendingHandoff::OpenLocation"));

        let all_on = config::HotkeySettings {
            win_start: true,
            win_x: true,
            win_e: true,
            ctrl_shift_esc: true,
            alt_tab: true,
            win_v: true,
        };
        assert_eq!(
            win_shell::hotkey_mask_from_settings(&all_on),
            win_shell::HOTKEY_MASK_ALL
        );
    }

    #[test]
    fn story22_explorer_runtime_commands_and_sw_hide_suspend_invariants() {
        let src = include_str!("lib.rs");
        for cmd in [
            "fs_compute_sha256",
            "fs_cancel_sha256",
            "fs_get_item_inspector",
            "explorer_set_watched_paths",
            "explorer_start_search",
            "explorer_cancel_search",
            "explorer_compute_folder_sizes",
            "explorer_cancel_folder_sizes",
        ] {
            assert!(
                src.contains(cmd),
                "lib.rs must register Story 2.2 command `{cmd}`"
            );
        }
        assert!(
            src.contains("explorer_services.suspend_all()"),
            "hide_shell_window_internal must synchronously tear down Explorer watchers/search/hash/folder-size workers on SW_HIDE (AD-9 §5)"
        );
        assert!(src.contains("explorer-fs-changed"));
        assert!(src.contains("explorer-search-batch"));
        assert!(src.contains("explorer-folder-size"));
    }

    #[test]
    fn story23_explorer_file_ops_commands_and_safety_invariants() {
        let src = include_str!("lib.rs");
        for cmd in [
            "fs_create_file",
            "fs_set_clipboard_files",
            "fs_get_clipboard_files",
            "fs_clear_clipboard_if_cut",
            "fs_delete_permanent",
            "fs_undo_last",
            "fs_get_undo_status",
            "fs_start_transfer",
            "fs_pause_transfer",
            "fs_cancel_transfer",
            "fs_resolve_transfer_conflict",
            "fs_batch_rename",
            "fs_get_properties",
            "fs_set_attributes",
            "fs_open_native_properties",
            "fs_start_outbound_drag",
        ] {
            assert!(
                src.contains(cmd),
                "lib.rs must register Story 2.3 command `{cmd}`"
            );
        }
        assert!(src.contains("explorer-transfer-progress"));
        assert!(src.contains("open_native_properties_on_sta"));
        assert!(src.contains("start_outbound_ole_drag_on_sta"));
    }

    #[test]
    fn story24_explorer_context_menu_and_zip_invariants() {
        let src = include_str!("lib.rs");
        for cmd in [
            "fs_compress_to_zip",
            "fs_extract_zip",
            "fs_run_as_admin",
            "fs_get_context_menu_extras",
            "fs_open_with_app",
            "fs_open_with_dialog",
            "fs_invoke_shell_verb",
            "fs_show_native_context_menu",
        ] {
            assert!(
                src.contains(cmd),
                "lib.rs must register Story 2.4 command `{cmd}`"
            );
        }
        assert!(src.contains("show_native_context_menu_on_sta"));
        assert!(src.contains("open_with_dialog_on_sta"));
        assert!(src.contains("invoke_shell_verb_on_sta"));
    }

    #[test]
    fn story25_quicklook_protocol_and_csp_invariants() {
        let src = include_str!("lib.rs");
        assert!(src.contains("register_asynchronous_uri_scheme_protocol(\"prismql\""));
        assert!(src.contains("quicklook_open"));
        assert!(src.contains("quicklook_close"));
        assert!(src.contains("handle_prismql_request"));

        let tauri_conf = include_str!("../tauri.conf.json");
        let expected_csp = "default-src 'self'; font-src 'self'; img-src 'self' data: http://prismql.localhost prismql:; media-src 'self' http://prismql.localhost prismql:; connect-src 'self' http://prismql.localhost prismql: http://ipc.localhost https://ipc.localhost ipc:; worker-src 'self' blob:; style-src 'self' 'unsafe-inline'";
        assert!(
            tauri_conf.contains(expected_csp),
            "tauri.conf.json must strictly match AD-10 §4 scoped CSP"
        );

        let main_src = include_str!("main.rs");
        assert!(
            main_src.contains("--disable-extensions"),
            "main.rs must keep --disable-extensions untouched (AD-10 §3)"
        );
        assert!(
            main_src.contains("msPdfOOUI"),
            "main.rs must keep msPdfOOUI disabled (AD-10 §3)"
        );
    }

    #[test]
    fn story31_elevated_helper_task_manager_and_collector_invariants() {
        let src = include_str!("lib.rs");
        for cmd in [
            "open_task_manager",
            "open_native_task_manager",
            "set_task_manager_settings",
            "get_unified_telemetry",
            "get_task_manager_processes",
            "get_process_details",
            "tm_soft_close_process",
            "tm_kill_process",
            "tm_kill_process_tree",
            "tm_suspend_resume_process",
            "tm_set_process_priority",
            "tm_restart_process",
            "restart_windows_explorer",
            "get_helper_status",
            "register_elevated_helper",
            "run_elevated_helper_once",
            "unregister_elevated_helper",
            "reconnect_elevated_helper",
            "focus_process",
            "inspect_lock",
        ] {
            assert!(
                src.contains(cmd),
                "lib.rs must register Story 3.1 command `{cmd}`"
            );
        }
        assert!(src.contains("shutdown_helper_and_wait"));
        assert!(src.contains("stop_etw_if_active"));
        assert!(src.contains("tm_poller.set_active(false)"));
        assert!(src.contains("tm-telemetry-tick"));
        assert!(src.contains("PendingHandoff::OpenTaskManagerSection"));

        let main_src = include_str!("main.rs");
        assert!(main_src.contains("parse_helper_cli_args"));
        assert!(main_src.contains("run_helper_cli_mode"));

        // Default hotkeys now enable Ctrl+Shift+Esc alongside Win / Win+X / Win+E
        let defaults = config::HotkeySettings::default();
        assert!(defaults.ctrl_shift_esc);
        assert_ne!(
            win_shell::hotkey_mask_from_settings(&defaults)
                & win_shell::HOTKEY_MASK_TASK_MANAGER_CTRL_SHIFT_ESC,
            0
        );
    }

    #[test]
    fn task_manager_poller_control_parks_when_hidden_or_paused_and_wakes_immediately_on_show() {
        let poller = Arc::new(TaskManagerPollerControl::new(500));
        let (tx, rx) = std::sync::mpsc::channel::<u32>();
        let bg = Arc::clone(&poller);
        let handle = std::thread::spawn(move || {
            let mut last_seq = 0u64;
            while let Some(interval_ms) = bg.wait_next_tick(&mut last_seq) {
                let _ = tx.send(interval_ms);
            }
        });

        // Hidden by default -> ZERO ticks while parked
        assert!(rx.recv_timeout(std::time::Duration::from_millis(120)).is_err());

        // Showing wakes immediately with a fresh tick
        poller.set_active(true);
        assert_eq!(
            rx.recv_timeout(std::time::Duration::from_millis(250)).ok(),
            Some(500)
        );

        // Pausing (poll_interval_ms = 0) parks cleanly without emitting further ticks
        poller.set_poll_interval_ms(0);
        assert!(rx.recv_timeout(std::time::Duration::from_millis(120)).is_err());

        // Hiding parks cleanly even when poll interval is restored to 500 ms
        poller.set_poll_interval_ms(500);
        poller.set_active(false);
        while rx.try_recv().is_ok() {}
        assert!(rx.recv_timeout(std::time::Duration::from_millis(180)).is_err());

        // Clean shutdown terminates the parked thread immediately
        poller.stop();
        assert!(handle.join().is_ok());
    }

    #[test]
    fn story34_lock_port_inspector_invariants() {
        let src = include_str!("lib.rs");
        for cmd in [
            "tm_start_lock_scan",
            "tm_cancel_lock_scan",
            "tm_pick_lock_target",
        ] {
            assert!(
                src.contains(cmd),
                "lib.rs must register Story 3.4 command `{cmd}`"
            );
        }
        assert!(src.contains("lock_scans.cancel_all()"));
        assert!(src.contains("drain_helper_scans_on_disconnect"));
        assert!(src.contains("tm-lock-progress"));

        let mac_src = include_str!("macos/app.rs");
        for cmd in [
            "tm_start_lock_scan",
            "tm_cancel_lock_scan",
            "tm_pick_lock_target",
        ] {
            assert!(
                mac_src.contains(cmd),
                "macos/app.rs must mirror Story 3.4 command `{cmd}`"
            );
        }
    }

    #[test]
    fn story35_startup_manager_invariants() {
        let src = include_str!("lib.rs");
        let mac_src = include_str!("macos/app.rs");
        let startup_cmds = [
            "tm_list_startup_entries",
            "tm_toggle_startup_entry",
            "tm_add_startup_program",
            "tm_pick_startup_program",
            "tm_edit_startup_args",
            "tm_delete_startup_entry",
            "tm_clean_broken_startup_entries",
            "tm_acknowledge_startup_new",
            "tm_open_startup_source",
            "tm_open_startup_folder",
        ];
        for cmd in startup_cmds {
            assert!(
                src.contains(cmd),
                "lib.rs must register Story 3.5 command `{cmd}`"
            );
            assert!(
                mac_src.contains(cmd),
                "macos/app.rs must mirror Story 3.5 command `{cmd}`"
            );
        }
        assert!(src.contains("reconcile_startup_baseline"));
        assert!(src.contains("acknowledge_startup_new_ids"));
        assert!(src.contains("record_known_startup_id"));
        assert!(src.contains("remove_known_startup_id"));
        assert!(src.contains("open_location(app, folder"));
        assert!(src.contains("ModalPickerGuard::acquire"));
    }

    #[test]
    fn story35_map_helper_err_access_denied_does_not_loop_elevation() {
        let denied = map_helper_err_to_startup_result(
            HelperError::AccessDenied("Protected by SYSTEM".to_string()),
            Some("reg:hklm:ProtectedApp".to_string()),
        );
        assert!(!denied.ok);
        assert!(!denied.elevation_required);
        assert_eq!(denied.error_code.as_deref(), Some("access_denied"));
        assert!(denied.message.contains("SYSTEM"));

        let unavailable = map_helper_err_to_startup_result(
            HelperError::HelperUnavailable("pipe missing".to_string()),
            Some("reg:hklm:App".to_string()),
        );
        assert!(!unavailable.ok);
        assert!(unavailable.elevation_required);
        assert_eq!(unavailable.error_code.as_deref(), Some("helper_unavailable"));

        let mismatch = map_helper_err_to_startup_result(
            HelperError::VersionMismatch {
                helper_version: "1.0.0".to_string(),
                app_version: "2.0.0".to_string(),
            },
            Some("reg:hklm:App".to_string()),
        );
        assert!(!mismatch.ok);
        assert!(mismatch.elevation_required);
        assert_eq!(mismatch.error_code.as_deref(), Some("helper_unavailable"));

        let local_elevated = map_local_startup_err(
            locks_startup::StartupOpError::AccessDenied("raw".to_string()),
            Some("reg:hklm:ProtectedApp".to_string()),
            true,
        );
        assert!(!local_elevated.ok);
        assert!(!local_elevated.elevation_required);
        assert!(local_elevated.message.contains("SYSTEM"));

        let local_standard = map_local_startup_err(
            locks_startup::StartupOpError::AccessDenied("raw".to_string()),
            Some("reg:hklm:ProtectedApp".to_string()),
            false,
        );
        assert!(!local_standard.ok);
        assert!(local_standard.elevation_required);
    }

    #[test]
    fn story35_summarize_clean_broken_startup_results_reports_failures() {
        let all_failed = summarize_clean_broken_startup_results(
            vec![],
            vec![],
            2,
            Some("Файл занят другим процессом".to_string()),
            false,
        );
        assert!(!all_failed.ok);
        assert_eq!(all_failed.cleaned_count, 0);
        assert!(all_failed.message.contains("2"));
        assert!(all_failed.message.contains("Файл занят другим процессом"));

        let partial = summarize_clean_broken_startup_results(
            vec!["folder:user:a.lnk".to_string()],
            vec![],
            1,
            Some("Отказано в доступе".to_string()),
            false,
        );
        assert!(partial.ok);
        assert_eq!(partial.cleaned_count, 1);
        assert!(partial.message.contains("1"));
        assert!(partial.message.contains("не удалось удалить: 1"));

        let elev_only = summarize_clean_broken_startup_results(
            vec![],
            vec!["reg:hklm:Ghost".to_string()],
            0,
            None,
            true,
        );
        assert!(!elev_only.ok);
        assert!(elev_only.elevation_required);
        assert!(elev_only.message.contains("требуются права администратора"));

        let empty = summarize_clean_broken_startup_results(vec![], vec![], 0, None, false);
        assert!(empty.ok);
        assert_eq!(empty.cleaned_count, 0);
        assert_eq!(empty.message, "Битых записей для очистки не найдено");
    }

    #[test]
    fn story41_alttab_commands_shutdown_parity_and_hotkey_default_invariants() {
        let src = include_str!("lib.rs");
        for cmd in [
            "set_alttab_settings",
            "get_alttab_state",
            "sync_alttab_thumbnails",
            "alttab_select",
            "alttab_commit",
            "alttab_cancel",
            "alttab_close_window",
        ] {
            assert!(
                src.contains(cmd),
                "lib.rs must register Story 4.1 Alt+Tab command `{cmd}`"
            );
        }

        // All 6 production teardown paths (`restore_windows_taskbar_and_exit`, `install_update`,
        // AppBar init failure, `graceful_exit` maintenance pipe, `EmergencyRestore`, and
        // `RunEvent::Exit`) funnel through `shutdown_shell_subsystems()`, which tears down
        // `backdrop`, `dwm_thumbs`, and default Explorer registration (`AD-12`).
        let prod_src = src.split("mod integration_tests").next().unwrap_or(src);
        let teardown_body = prod_src
            .split("fn shutdown_shell_subsystems(")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("shutdown_shell_subsystems must exist");
        assert!(teardown_body.contains("SHELL_SHUTDOWN_DONE.swap(true"));
        assert!(teardown_body.contains("backdrop::shutdown();"));
        assert!(teardown_body.contains("dwm_thumbs::shutdown();"));
        assert!(teardown_body.contains("default_explorer::unregister_default_file_manager();"));
        assert_eq!(
            prod_src.matches("shutdown_shell_subsystems(").count(),
            7,
            "every production teardown site must call shutdown_shell_subsystems()"
        );
        assert!(
            prod_src.contains("dwm_thumbs::prune_fallback_thumbnails(&live_hwnds);"),
            "all-monitors Alt+Tab open must prune closed HWNDs from FallbackThumbCache"
        );
        let teardown_alttab_body = prod_src
            .split("fn teardown_alttab_helper_and_thumbs(")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("teardown_alttab_helper_and_thumbs must exist");
        let helper_owned_guard = teardown_alttab_body
            .find("if was_helper_owned")
            .expect("teardown_alttab_helper_and_thumbs must guard relay gen advance on was_helper_owned");
        let mark_inactive_pos = teardown_alttab_body
            .find("mark_alttab_relay_active(false)")
            .expect("teardown_alttab_helper_and_thumbs must mark helper relay inactive");
        assert!(
            helper_owned_guard < mark_inactive_pos,
            "mark_alttab_relay_active(false) must run inside `if was_helper_owned`"
        );

        // `hotkeys.alt_tab` defaults to enabled and matches `HOTKEY_MASK_DEFAULT`
        let defaults = config::HotkeySettings::default();
        assert!(defaults.alt_tab);
        assert_ne!(
            win_shell::HOTKEY_MASK_DEFAULT & win_shell::HOTKEY_MASK_ALTTAB,
            0
        );
        assert_eq!(
            win_shell::hotkey_mask_from_settings(&defaults),
            win_shell::HOTKEY_MASK_DEFAULT
        );
    }

    #[test]
    fn story42_osd_commands_shutdown_and_backdrop_invariants() {
        let src = include_str!("lib.rs");
        for sym in [
            "get_osd_state",
            "set_osd_settings",
            "close_osd",
            "trigger_osd_preview",
            "start_volume_watcher",
            "start_brightness_watcher",
            "OSD_ROOT_PAD_LOGICAL",
        ] {
            assert!(
                src.contains(sym),
                "lib.rs must wire Story 4.2 OSD symbol `{sym}`"
            );
        }

        // Every production teardown site delegates to `shutdown_shell_subsystems`, which stops the WMI brightness watcher
        let prod_src = src.split("mod integration_tests").next().unwrap_or(src);
        let teardown_body = prod_src
            .split("fn shutdown_shell_subsystems(")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("shutdown_shell_subsystems must exist");
        assert!(teardown_body.contains("system_widgets::stop_brightness_watcher();"));
        assert!(teardown_body.contains("dwm_thumbs::shutdown();"));
        assert_eq!(
            prod_src.matches("shutdown_shell_subsystems(").count(),
            7,
            "every production teardown site must call shutdown_shell_subsystems()"
        );

        // Enter & exit motion calculations cover all 3 branches: `none`, `reduced_motion`, and normal spring
        let mut none_profile = ThemeProfile::default();
        none_profile.motion.preset = "none".into();
        none_profile.recompute_resolved_tokens_with_os_accent(None);
        assert_eq!(compute_osd_enter_motion(&none_profile, false, false, 1.5), (0, 0.0, 1.0));
        assert_eq!(compute_osd_enter_motion(&none_profile, true, true, 1.5), (0, 0.0, 1.0));
        assert_eq!(compute_osd_exit_motion(&none_profile, false, false, 1.5), (0, 0.0, 1.0));
        assert_eq!(compute_osd_exit_motion(&none_profile, true, true, 1.5), (0, 0.0, 1.0));

        let normal_profile = ThemeProfile::default();
        assert_eq!(compute_osd_enter_motion(&normal_profile, true, false, 1.5), (80, 0.0, 1.0));
        assert_eq!(compute_osd_enter_motion(&normal_profile, true, true, 1.5), (80, 0.0, 1.0));
        assert_eq!(compute_osd_enter_motion(&normal_profile, false, false, 1.5), (180, 12.0, 0.97));
        assert_eq!(compute_osd_enter_motion(&normal_profile, false, true, 1.5), (180, -12.0, 0.97));
        assert_eq!(compute_osd_exit_motion(&normal_profile, true, false, 1.5), (80, 0.0, 1.0));
        assert_eq!(compute_osd_exit_motion(&normal_profile, true, true, 1.5), (80, 0.0, 1.0));
        assert_eq!(compute_osd_exit_motion(&normal_profile, false, false, 1.5), (140, 7.5, 0.98));
        assert_eq!(compute_osd_exit_motion(&normal_profile, false, true, 1.5), (140, -7.5, 0.98));

        // Category gating respects master toggle and per-category flags
        let mut settings = config::OsdSettings::default();
        assert!(osd_category_allowed(&settings, OsdCategory::Volume));
        assert!(osd_category_allowed(&settings, OsdCategory::Media));
        settings.media = false;
        assert!(!osd_category_allowed(&settings, OsdCategory::Media));
        assert!(osd_category_allowed(&settings, OsdCategory::Volume));
        settings.enabled = false;
        assert!(!osd_category_allowed(&settings, OsdCategory::Volume));

        // Uninitialized sentinel `TIMESTAMP_NONE` must never look recent at startup (`now_ms == 0`)
        assert!(!is_recent_timestamp_ms(TIMESTAMP_NONE, 0, 450));
        assert!(!is_recent_timestamp_ms(TIMESTAMP_NONE, 100, 450));
        assert!(!is_recent_timestamp_ms(500, 400, 450));
        assert!(is_recent_timestamp_ms(0, 0, 450));
        assert!(is_recent_timestamp_ms(100, 550, 450));
        assert!(!is_recent_timestamp_ms(100, 551, 450));
    }

    #[test]
    fn story43_clipboard_hud_commands_backdrop_and_hotkey_default_invariants() {
        let src = include_str!("lib.rs");
        for sym in [
            "get_clipboard_hud_state",
            "get_clipboard_image",
            "copy_clipboard_item",
            "paste_clipboard_item",
            "close_clipboard_hud",
            "set_clipboard_settings",
            "CLIPBOARD_ROOT_PAD_LOGICAL",
            "clipboard-show",
            "clipboard-hide",
            "clipboard_prev_fg",
            "handle_clipboard_toggle",
            "handle_clipboard_global_mouse_down",
        ] {
            assert!(
                src.contains(sym),
                "lib.rs must wire Story 4.3 Clipboard HUD symbol `{sym}`"
            );
        }

        let mac_src = include_str!("macos/app.rs");
        for cmd in [
            "get_clipboard_hud_state",
            "get_clipboard_image",
            "copy_clipboard_item",
            "paste_clipboard_item",
            "close_clipboard_hud",
            "set_clipboard_settings",
        ] {
            assert!(
                mac_src.contains(cmd),
                "macos/app.rs must mirror Story 4.3 command `{cmd}`"
            );
        }

        // `hotkeys.win_v` defaults to enabled and matches `HOTKEY_MASK_DEFAULT == HOTKEY_MASK_ALL`
        let defaults = config::HotkeySettings::default();
        assert!(defaults.win_v);
        assert_ne!(
            win_shell::HOTKEY_MASK_DEFAULT & win_shell::HOTKEY_MASK_CLIPBOARD_WIN_V,
            0
        );
        assert_eq!(
            win_shell::hotkey_mask_from_settings(&defaults),
            win_shell::HOTKEY_MASK_DEFAULT
        );
        assert_eq!(win_shell::HOTKEY_MASK_DEFAULT, win_shell::HOTKEY_MASK_ALL);

        // Focus hygiene & single open path invariants for Clipboard HUD (AD-14)
        let prod_src = src.split("mod integration_tests").next().unwrap_or(src);
        let open_body = prod_src
            .split("fn open_clipboard_hud_internal(")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("open_clipboard_hud_internal must exist");
        let prev_fg_pos = open_body
            .find("st.clipboard_prev_fg.store(")
            .expect("open_clipboard_hud_internal must capture clipboard_prev_fg");
        let dismiss_pos = open_body
            .find("close_start_and_flyout_immediate(app);")
            .expect("open_clipboard_hud_internal must dismiss Start/Flyout immediately");
        assert!(
            prev_fg_pos < dismiss_pos,
            "clipboard_prev_fg must be captured before dismissing Start/Flyout"
        );

        let close_body = prod_src
            .split("fn close_clipboard_hud_internal(")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("close_clipboard_hud_internal must exist");
        let vis_guard_pos = close_body
            .find("is_window_visible(\"clipboard\")")
            .expect("close_clipboard_hud_internal must verify clipboard visibility");
        let swap_pos = close_body
            .find("clipboard_prev_fg.swap(0")
            .expect("close_clipboard_hud_internal must consume clipboard_prev_fg via swap(0");
        let allow_fg_pos = close_body
            .find("win_shell::allow_set_foreground_any();")
            .expect("close_clipboard_hud_internal must grant foreground permission");
        let hide_pos = close_body
            .find("hide_shell_window_internal(app, \"clipboard\")")
            .expect("close_clipboard_hud_internal must hide clipboard window");
        assert!(
            vis_guard_pos < allow_fg_pos && swap_pos < allow_fg_pos && allow_fg_pos < hide_pos,
            "visibility guard, clipboard_prev_fg.swap(0), and focus restore must run before hiding clipboard HUD"
        );
    }

    #[test]
    fn story45_prismbar_2_0_release_verification_security_and_contract_gate() {
        let tauri_conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json"))
                .expect("tauri.conf.json must parse as valid JSON");
        let cap_json: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json"))
                .expect("capabilities/default.json must parse as valid JSON");

        // 1. AD-1: All 10 shell/suite windows declared and non-resizable
        let expected_windows = [
            "taskbar",
            "taskbar-secondary",
            "start",
            "flyout",
            "explorer",
            "task_manager",
            "settings",
            "alttab",
            "osd",
            "clipboard",
        ];
        let windows = tauri_conf["app"]["windows"]
            .as_array()
            .expect("tauri.conf.json app.windows array");
        assert_eq!(windows.len(), expected_windows.len());
        for label in expected_windows {
            let entry = windows
                .iter()
                .find(|w| w["label"].as_str() == Some(label))
                .unwrap_or_else(|| panic!("missing window `{label}` in tauri.conf.json"));
            assert_eq!(
                entry["resizable"].as_bool(),
                Some(false),
                "window `{label}` must stay resizable: false (AD-1)"
            );
        }

        // 2. AD-10 §4: Strict local CSP (no unsafe-eval, no remote origins, exact prismql allowlist)
        let csp = tauri_conf["app"]["security"]["csp"]
            .as_str()
            .expect("app.security.csp string");
        assert_eq!(
            csp,
            "default-src 'self'; font-src 'self'; img-src 'self' data: http://prismql.localhost prismql:; media-src 'self' http://prismql.localhost prismql:; connect-src 'self' http://prismql.localhost prismql: http://ipc.localhost https://ipc.localhost ipc:; worker-src 'self' blob:; style-src 'self' 'unsafe-inline'"
        );
        assert!(!csp.contains("unsafe-eval"));
        assert!(!csp.replace("https://ipc.localhost", "").contains("https://"));

        // 3. Capabilities mirror all 9 windows and omit broad shell command execution
        let cap_windows = cap_json["windows"]
            .as_array()
            .expect("capabilities windows array");
        for label in expected_windows {
            assert!(
                cap_windows.iter().any(|v| v.as_str() == Some(label)),
                "capabilities/default.json must authorize window `{label}`"
            );
        }
        let perms = cap_json["permissions"]
            .as_array()
            .expect("capabilities permissions array");
        for req in [
            "core:default",
            "core:event:default",
            "core:window:default",
            "core:window:allow-start-dragging",
            "core:window:allow-set-always-on-top",
            "core:webview:default",
            "updater:default",
        ] {
            assert!(
                perms.iter().any(|p| p.as_str() == Some(req)),
                "capabilities/default.json missing `{req}`"
            );
        }
        assert!(
            !perms
                .iter()
                .filter_map(|p| p.as_str())
                .any(|p| p.starts_with("shell:")),
            "capabilities/default.json must not grant shell plugin permissions"
        );

        // 4. Critical Win11 hook & security invariants (`DeviceEventFilter::Always`, zero WinRing0)
        let cargo_toml = include_str!("../Cargo.toml").to_ascii_lowercase();
        assert!(!cargo_toml.contains("winring0"));

        let lib_src = include_str!("lib.rs");
        let prod_src = lib_src.split("mod integration_tests").next().unwrap_or(lib_src);
        assert!(prod_src.contains(".device_event_filter(tauri::DeviceEventFilter::Always)"));
        let handler_block = prod_src
            .split("tauri::generate_handler![")
            .nth(1)
            .and_then(|rest| rest.split("])").next())
            .expect("tauri::generate_handler![...] block must exist in prod_src");
        let registered_commands: Vec<&str> = handler_block
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .flat_map(|line| line.split(','))
            .map(|tok| tok.trim())
            .filter(|tok| !tok.is_empty())
            .map(|tok| tok.rsplit("::").next().unwrap_or(tok).trim())
            .collect();
        for cmd in [
            "get_theme_profile",
            "update_theme_profile",
            "sync_theme_profile",
            "list_directory",
            "quicklook_open",
            "open_task_manager",
            "get_task_manager_processes",
            "get_sensor_layer_status",
            "install_tier3_sensor",
            "get_alttab_state",
            "alttab_commit",
            "get_osd_state",
            "trigger_osd_preview",
            "get_clipboard_hud_state",
            "paste_clipboard_item",
        ] {
            assert!(
                registered_commands.contains(&cmd),
                "PrismBar 2.0 release gate requires command `{cmd}` inside tauri::generate_handler!"
            );
        }

        // 5. AD-2 recovery path migrated to PrismBar with TestBar read-fallback retained
        let rec_path = win_shell::recovery_workarea_path();
        assert!(
            rec_path.ends_with(std::path::Path::new("PrismBar").join("recovery-workarea.json")),
            "recovery path must use PrismBar folder, got {:?}",
            rec_path
        );
        let legacy_path = win_shell::legacy_recovery_workarea_path();
        assert!(
            legacy_path.ends_with(std::path::Path::new("TestBar").join("recovery-workarea.json")),
            "legacy fallback path must reference TestBar folder, got {:?}",
            legacy_path
        );
    }

    #[test]
    fn osd_idle_hiding_fullscreen_suppression_and_dwm_recovery_invariants() {
        let src = include_str!("lib.rs");
        let prod_src = src.split("mod integration_tests").next().unwrap_or(src);

        // 1. OSD & fullscreen taskbars synchronize ICoreWebView2Controller::SetIsVisible alongside SW_HIDE
        assert!(prod_src.contains("fn set_webview_controller_visible("));
        assert!(prod_src.contains("wv.controller().SetIsVisible(visible)"));

        // 2. trigger_osd_internal suppresses topmost OSD on fullscreen-suppressed monitors
        let osd_body = prod_src
            .split("fn trigger_osd_internal(")
            .nth(1)
            .and_then(|rest| rest.split("fn update_media_osd_thumbnail_in_place(").next())
            .expect("trigger_osd_internal must exist");
        assert!(
            osd_body.contains("is_monitor_fullscreen_suppressed("),
            "trigger_osd_internal must suppress OSD on fullscreen-suppressed monitors"
        );
        assert!(
            osd_body.contains("set_hide_deadline_ms("),
            "trigger_osd_internal must record a monotonic auto-hide deadline for watchdog reconciliation"
        );
        assert!(
            osd_body.contains("set_webview_controller_visible(&win, true)"),
            "trigger_osd_internal must enable WebView2 controller visibility before showing OSD"
        );

        // 3. finish_osd_window_hide detaches DComp brush, hides WebView2 controller, and SW_HIDE's HWND
        let hide_body = prod_src
            .split("fn finish_osd_window_hide(")
            .nth(1)
            .and_then(|rest| rest.split("fn hide_osd_if_gen(").next())
            .expect("finish_osd_window_hide must exist");
        assert!(hide_body.contains("backdrop::set_visible(\"osd\", false)"));
        assert!(hide_body.contains("set_webview_controller_visible(&win, false)"));
        assert!(hide_body.contains("win_shell::set_window_visible(hwnd, false, true)"));

        // 4. DWM composition reset recovers DComp backdrops and re-applies overlay DWM attributes
        assert!(prod_src.contains("ShellAppBarEvent::DwmCompositionChanged"));
        assert!(prod_src.contains("backdrop::recover_after_dwm_reset()"));
        assert!(prod_src.contains("win_shell::reapply_overlay_dwm_attributes("));
        assert!(prod_src.contains("reconcile_idle_osd_and_fullscreen_surfaces("));
    }

    #[test]
    fn clean_exit_and_nsis_uninstall_cleanup_invariants() {
        let to_vec = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse_maintenance_cli_args(&to_vec(&["prismbar.exe"])),
            MaintenanceCli::NotMaintenance
        );
        assert_eq!(
            parse_maintenance_cli_args(&to_vec(&["prismbar.exe", "--prepare-update"])),
            MaintenanceCli::PrepareUpdate
        );
        assert_eq!(
            parse_maintenance_cli_args(&to_vec(&["prismbar.exe", "--uninstall-cleanup"])),
            MaintenanceCli::UninstallCleanup
        );

        let win_shell_src = include_str!("win_shell.rs");
        let watchdog_body = win_shell_src
            .split("pub fn run_watchdog(")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("run_watchdog must exist");
        assert!(
            watchdog_body.contains("crate::default_explorer::unregister_default_file_manager();"),
            "watchdog recovery must unregister default file manager on abnormal exit"
        );

        let hooks_src = include_str!("../nsis/hooks.nsh");
        assert!(hooks_src.contains("!macro NSIS_HOOK_PREINSTALL"));
        assert!(hooks_src.contains("!macro NSIS_HOOK_PREUNINSTALL"));
        assert!(hooks_src.contains("!macro NSIS_HOOK_POSTUNINSTALL"));
        assert!(hooks_src.contains("--prepare-update"));
        assert!(hooks_src.contains("--uninstall-cleanup"));
        assert!(hooks_src.contains("$UpdateMode"));
        assert!(hooks_src.contains("$APPDATA\\PrismBar"));
        let preinstall = hooks_src
            .split("!macro NSIS_HOOK_PREINSTALL")
            .nth(1)
            .and_then(|rest| rest.split("!macroend").next())
            .expect("preinstall hook must exist");
        assert!(
            preinstall.contains("SemverCompare \"$R0\" \"3.4.0\""),
            "preinstall must never run an old exe that would ignore --prepare-update and hang setup"
        );
        assert!(
            hooks_src.contains("Software\\Classes\\Folder\\shell\\open"),
            "uninstall must drop PrismBar folder commands even when prismbar.exe is missing"
        );
        assert!(hooks_src.contains("IDRETRY prismbar_cleanup"));
        assert!(
            !hooks_src.contains("ObsidianShell"),
            "theme.json is shared with companion apps and must survive uninstall"
        );

        let tauri_conf = include_str!("../tauri.conf.json");
        assert!(
            tauri_conf.contains("\"installerHooks\": \"nsis/hooks.nsh\""),
            "tauri.conf.json must wire nsis/hooks.nsh"
        );
    }

    #[test]
    fn repeated_win_e_policy_and_wave1_ipc_command_registration() {
        // Hidden primary Explorer -> Win+E shows primary
        assert!(!should_win_e_open_new_explorer_window(false, false, false));
        assert!(!should_win_e_open_new_explorer_window(false, true, false));
        // Visible but unfocused primary Explorer -> Win+E brings primary to front
        assert!(!should_win_e_open_new_explorer_window(true, false, false));
        // Visible AND foreground primary (or secondary) Explorer -> Win+E opens a new Explorer window
        assert!(should_win_e_open_new_explorer_window(true, true, false));
        assert!(should_win_e_open_new_explorer_window(true, false, true));

        // Verify all 4 Wave-1 IPC commands are registered in tauri::generate_handler![...]
        let lib_src = include_str!("lib.rs");
        let prod_src = lib_src.split("mod integration_tests").next().unwrap_or(lib_src);
        let handler_block = prod_src
            .split("tauri::generate_handler![")
            .nth(1)
            .and_then(|rest| rest.split("])").next())
            .expect("tauri::generate_handler![...] block must exist");
        let registered: Vec<&str> = handler_block
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .flat_map(|line| line.split(','))
            .map(|tok| tok.trim())
            .filter(|tok| !tok.is_empty())
            .map(|tok| tok.rsplit("::").next().unwrap_or(tok).trim())
            .collect();
        for cmd in [
            "set_explorer_restore_tabs",
            "ignore_media_app",
            "unignore_media_app",
            "search_user_paths",
            "get_companion_status",
            "enable_tool_with_handoff",
            "revert_companion_handoff",
            "set_window_snap_settings",
            "get_window_snap_status",
            "window_snap_save_preset_for_last_window",
            "window_snap_save_preset_for_hwnd",
            "window_snap_delete_preset",
            "window_snap_set_exclusion",
            "window_snap_exclude_last_window",
            "window_snap_exclude_hwnd",
            "window_snap_reset_learned",
            "window_snap_undo_last",
            "window_snap_center_last_window",
            "set_screenshot_settings",
            "set_screenshot_hotkey",
            "get_screenshot_status",
            "screenshot_capture",
            "get_screenshot_pixels",
            "screenshot_export",
            "screenshot_ocr",
            "screenshot_history_list",
            "screenshot_history_thumb",
            "screenshot_history_action",
            "screenshot_history_clear",
            "open_screenshot_gallery",
            "close_screenshot_editor",
            "screenshot_editor_ready",
            "open_settings_section",
            "get_start_surface_state",
            "sync_start_surface_mode",
        ] {
            assert!(
                registered.contains(&cmd),
                "command `{cmd}` must be registered in tauri::generate_handler!"
            );
        }
    }
}
}

#[cfg(target_os = "windows")]
pub use windows_desktop::{
    apply_external_desktop_bounds, compute_secondary_taskbar_bounds, parse_maintenance_cli_args,
    run, run_helper_cli_mode, run_maintenance_cli_mode, run_watchdog_mode, ActiveSurfaceMetrics,
    AppState, FlyoutHideEvent, FlyoutRequest, MaintenanceCli, PatchArg, PendingSurfaceExit,
    StartSentSnapshot, StartShownEvent, StartStateEvent,
};

#[cfg(target_os = "windows")]
pub(crate) use windows_desktop::{
    commit_reveal_screenshot_editor_main_thread, destroy_screenshot_editor_window_main_thread,
    emit_clipboard_updates_if_visible_crate, ensure_screenshot_editor_window_main_thread,
    hide_screenshot_editor_window_crate, mutate_config_and_emit_crate, open_settings_section_crate,
    reveal_file_in_obsidian_explorer_crate, show_screenshot_editor_main_thread,
};
