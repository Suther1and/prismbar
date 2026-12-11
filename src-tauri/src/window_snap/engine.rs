//! Pure Window Snap gesture state machine over the mockable [`SnapPlatform`] trait
//! (Blueprint §2.2, §2.9).
//!
//! States: `Disabled`, `Conflict`, `Idle`, `Armed`, `Preview`, `Placing`.
//! Zero direct Win32 calls live in this module — every OS, Helper, and DirectComposition
//! interaction goes through [`SnapPlatform`], enabling deterministic verification across
//! all 14 Blueprint scenarios.
//!
//! Owned by Wave-2 worker `snap-engine` (B1).

use std::collections::VecDeque;

use crate::coordinator::PixelRect;
use crate::elevated_snap::PlacementDto;
use crate::native_input::{SNAP_MODE_ARMED, SNAP_MODE_OFF, SNAP_MODE_PREVIEW};
use crate::tools_config::{
    LastWindowSummary, LearnedSize, SnapPreset, WindowSnapSettings,
};

use super::geometry::{
    adjust_preset_width_live, dpi_scale, effective_gap, is_portrait_tiled_seam, is_portrait_work,
    limit, move_hit, picked, place_detailed, pixel_rect_from_xywh, rect_error,
    rect_to_learned_size, rect_to_snap_preset, tile_frame, wheel_adjust_width, PickerLayout,
    PlaceInput, SnapMode,
};
use super::identity::AppIdentity;
use super::presets::PresetStore;

/// Maximum number of identity-checked undo entries retained in memory.
pub const UNDO_HISTORY_MAX: usize = 12;
/// Settle delay after mouse release before issuing `SetWindowPos` / `SnapWindow` (ms).
pub const SETTLE_DELAY_MS: u64 = 55;
/// Settle delay for `center_last_window` after `SW_RESTORE` (ms).
pub const CENTER_SETTLE_DELAY_MS: u64 = 80;
/// Polling interval during placement verification (ms).
pub const VERIFY_INTERVAL_MS: u64 = 35;
/// Minimum elapsed settle time before accepting `rect_error == 0` (ms).
pub const VERIFY_MIN_SETTLED_MS: u64 = 180;
/// Elapsed time at which a single retry is issued if placement has not landed (ms).
pub const VERIFY_RETRY_MS: u64 = 250;
/// Maximum verification window before applying title-reachability correction or finalizing (ms).
pub const VERIFY_TIMEOUT_MS: u64 = 700;
/// Maximum `SW_RESTORE` retries when un-maximizing a target window.
pub const MAX_RESTORE_ATTEMPTS: u8 = 6;
/// Safety timer cadence while armed/previewing (`VK_LBUTTON` up or window died).
pub const SAFETY_TIMER_INTERVAL_MS: u64 = 250;
/// Standard Win32 mouse wheel notch (`WHEEL_DELTA`).
pub const WHEEL_DELTA: i32 = 120;
/// 4th HUD picker segment index (`Запомнить` / `Обновить` / `Сохранено`).
pub const PICKER_SAVE_SEGMENT: u8 = 3;
/// Duration of the accent-tinted `Сохранено` flash on segment 3 after pressing `S` (ms).
pub const SAVE_FLASH_DURATION_MS: u64 = 900;
/// `SW_SHOWMAXIMIZED` Win32 `showCmd`.
pub const SW_SHOWMAXIMIZED_U32: u32 = 3;
/// `SW_SHOWMINIMIZED` Win32 `showCmd`.
pub const SW_SHOWMINIMIZED_U32: u32 = 2;

/// Primary state machine states for Window Snap.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SnapEngineState {
    #[default]
    Disabled,
    Idle,
    Armed,
    Preview,
    Placing,
    Conflict,
}

/// Target dispatch route chosen once off-hook on `MOVESIZESTART` / quick action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetRoute {
    /// Medium-IL external window (direct Win32 + medium `SNAP_MODE`).
    MediumExternal,
    /// High-IL elevated external window (Helper RPC + helper `snap_mode` ONLY).
    ElevatedExternal,
    /// Own PrismBar desktop window (`explorer*`, `task_manager`, `screenshot_editor`)
    /// routed via `crate::apply_external_desktop_bounds`.
    OwnDesktop { label: String },
}

/// Physical-pixel monitor metrics used for geometry, HUD sizing, and refresh pacing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapMonitor {
    pub hmonitor: isize,
    pub desk: PixelRect,
    pub work: PixelRect,
    pub dpi: u32,
    pub scale: f32,
    pub text_scale: f32,
    pub refresh_hz: f32,
    pub adapter_luid: i64,
}

impl SnapMonitor {
    pub fn new(hmonitor: isize, desk: PixelRect, work: PixelRect, dpi: u32) -> Self {
        let safe_dpi = if dpi == 0 { 96 } else { dpi };
        Self {
            hmonitor,
            desk,
            work,
            dpi: safe_dpi,
            scale: safe_dpi as f32 / 96.0,
            text_scale: 1.0,
            refresh_hz: 60.0,
            adapter_luid: 0,
        }
    }
}

/// Identity-verified window snapshot used for anti-HWND-reuse verification and undo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowSnapshot {
    pub hwnd: isize,
    pub pid: u32,
    pub tid: u32,
    pub create_time: u64,
    pub bounds: PixelRect,
    pub placement: PlacementDto,
    pub route: TargetRoute,
    pub zoomed: bool,
}

impl WindowSnapshot {
    #[inline]
    pub fn was_maximized_or_minimized(&self) -> bool {
        self.placement.show_cmd == SW_SHOWMAXIMIZED_U32
            || self.placement.show_cmd == SW_SHOWMINIMIZED_U32
            || self.zoomed
    }
}

/// Off-hook probe gathered at `MOVESIZESTART` (locally or via Helper `QuerySnapTarget`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetProbe {
    pub snapshot: WindowSnapshot,
    pub identity: AppIdentity,
    pub min_w: i32,
    pub min_h: i32,
    pub border_px: i32,
    pub resizable: bool,
    pub hit_test: i32,
    pub dpi: u32,
}

/// Synchronous or asynchronous result from [`SnapPlatform::query_target`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetQueryOutcome {
    Ready(TargetProbe),
    PendingAsync(u64),
    Rejected,
}

/// Description of the preview scene sent from [`SnapEngine`] to [`SnapPlatform::render_overlay`].
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayFrameSpec {
    pub monitor: SnapMonitor,
    pub target_rect: PixelRect,
    pub show_picker: bool,
    pub picker_layout: Option<PickerLayout>,
    pub picker_labels: [String; 4],
    pub selected_segment: u8,
    pub hovered_action_segment: bool,
    pub save_flash_active: bool,
    pub discrete_jump: bool,
}

/// RAII scope guard guaranteeing hook/overlay arming state is reset on early exit or panic unwind.
pub struct RaiiArm {
    active: bool,
    disarm_fn: Box<dyn FnOnce() + Send>,
}

impl RaiiArm {
    pub fn new<F: FnOnce() + Send + 'static>(disarm_fn: F) -> Self {
        Self {
            active: true,
            disarm_fn: Box::new(disarm_fn),
        }
    }

    pub fn disarm(mut self) {
        self.run_once();
    }

    fn run_once(&mut self) {
        if self.active {
            self.active = false;
            let f = std::mem::replace(&mut self.disarm_fn, Box::new(|| {}));
            f();
        }
    }
}

impl Drop for RaiiArm {
    fn drop(&mut self) {
        self.run_once();
    }
}

/// Mockable OS/Helper/Overlay abstraction consumed by [`SnapEngine`].
pub trait SnapPlatform {
    fn cursor_pos(&self) -> Option<(i32, i32)>;
    fn is_lbutton_down(&self) -> bool;
    fn is_window_alive(&self, hwnd: isize) -> bool;
    fn window_frame(&self, hwnd: isize) -> Option<PixelRect>;
    fn is_window_zoomed(&self, hwnd: isize) -> bool;
    fn is_window_iconic(&self, hwnd: isize) -> bool;
    fn same_window(&self, snap: &WindowSnapshot) -> bool;

    fn is_eligible(&self, hwnd: isize, allow_own_desktop: bool) -> bool;
    fn classify_route(&self, hwnd: isize) -> Option<TargetRoute>;
    fn resolve_identity(&self, hwnd: isize) -> AppIdentity;
    fn helper_ready(&self) -> bool;

    fn monitor_at_point(&self, x: i32, y: i32) -> Option<SnapMonitor>;
    fn monitor_for_window(&self, hwnd: isize) -> Option<SnapMonitor>;
    fn monitor_for_rect(&self, rect: PixelRect) -> Option<SnapMonitor>;

    fn query_target(
        &mut self,
        hwnd: isize,
        route: &TargetRoute,
        cursor_pt: (i32, i32),
    ) -> TargetQueryOutcome;

    fn snapshot_window(&self, hwnd: isize, route: &TargetRoute) -> Option<WindowSnapshot>;

    /// Measures HUD picker layout for the given monitor and 4 segment labels.
    fn measure_picker_layout(&mut self, monitor: &SnapMonitor, labels: &[String; 4]) -> PickerLayout;

    /// Monotonic millisecond clock used for transient HUD flash states (`Сохранено`).
    fn monotonic_ms(&self) -> u64 {
        0
    }

    /// Current UNIX timestamp in seconds (used for `SnapPreset.saved_at`).
    fn unix_timestamp_secs(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    /// Updates medium-IL `SNAP_MODE`. MUST NEVER be called for `ElevatedExternal` targets.
    fn set_medium_snap_mode(&mut self, mode: u8);
    /// Updates High-IL helper `snap_mode`. MUST NEVER be called for `MediumExternal` / `OwnDesktop`.
    fn set_helper_snap_mode(&mut self, mode: u8);
    /// Updates `NATIVE_OVERLAY_SESSION_ACTIVE`.
    fn set_overlay_session_active(&mut self, active: bool);

    /// Renders/updates the DirectComposition overlay (invoked ONLY when state/theme changed).
    fn render_overlay(&mut self, spec: &OverlayFrameSpec);
    /// Advances any active ease-out overlay animation without triggering a full state recompute.
    fn tick_overlay_animation(&mut self) {}
    /// Hides the DirectComposition overlay immediately.
    fn hide_overlay(&mut self);
    /// Lazily warms GPU/DComp resources on drag start.
    fn warm_overlay(&mut self, _monitor: &SnapMonitor) {}

    /// Issues an async un-maximize (`SW_RESTORE`) for a window.
    fn restore_window(&mut self, snap: &WindowSnapshot) -> bool;

    /// Applies physical target bounds to `snap` via its [`TargetRoute`].
    fn apply_bounds(
        &mut self,
        snap: &WindowSnapshot,
        target: PixelRect,
        restore_if_maximized: bool,
        square_corners: bool,
    ) -> Result<(), String>;

    /// Restores a previous `WINDOWPLACEMENT` (used by undo for maximized/minimized windows).
    fn restore_window_placement(&mut self, snap: &WindowSnapshot) -> Result<(), String>;

    /// Squares window corners (portrait seam tiling) and journals to `recovery.rs`.
    fn square_corners(&mut self, snap: &WindowSnapshot);
    /// Restores squared window corners for `hwnd` (and clears journal entry).
    fn restore_corners(&mut self, hwnd: isize, route: &TargetRoute);
    /// Restores every tracked squared corner (disable / stop).
    fn restore_all_corners(&mut self);

    /// Invoked after verified landscape placement when a new learned size should be persisted.
    fn on_size_learned(&mut self, _key: String, _learned: LearnedSize) {}
    /// Invoked when the user saves or updates a per-app preset directly from Preview (HUD segment 3 or `S`).
    fn on_preset_saved(&mut self, _key: String, _preset: SnapPreset) {}
    /// Invoked for optional diagnostic notices (e.g., app enforced min-size).
    fn on_notice(&mut self, _message: String) {}
}

/// Formats the 4 measured HUD pill segment labels (zero emoji, zero inline hint copy).
pub fn format_picker_labels(
    display_name: &str,
    has_saved_preset: bool,
    save_flashing: bool,
) -> [String; 4] {
    let trimmed = display_name.trim();
    let short = truncate_chars(trimmed, 20);
    let first = if has_saved_preset {
        if short.is_empty() {
            "Мой вариант".to_string()
        } else {
            format!("Мой вариант · {short}")
        }
    } else if !short.is_empty() {
        short
    } else {
        "Для приложения".to_string()
    };
    let action = if save_flashing {
        "Сохранено".to_string()
    } else if has_saved_preset {
        "Обновить".to_string()
    } else {
        "Запомнить".to_string()
    };
    [
        first,
        "Неполная высота".to_string(),
        "Полная высота".to_string(),
        action,
    ]
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[derive(Debug, Clone)]
struct TrackedWindow {
    hwnd: isize,
    identity: AppIdentity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PendingQuery {
    request_id: u64,
    hwnd: isize,
    cursor_pt: (i32, i32),
}

#[derive(Debug, Clone)]
struct ActiveDrag {
    snapshot: WindowSnapshot,
    identity: AppIdentity,
    min_w: i32,
    min_h: i32,
    border_px: i32,
    resizable: bool,
    monitor: SnapMonitor,
    cursor_pt: (i32, i32),
    placement_pt: (i32, i32),
    desired_w: i32,
    desired_h: i32,
    comfortable_h: i32,
    mode: SnapMode,
    has_saved_preset: bool,
    using_profile: bool,
    profile_target: PixelRect,
    live_profile: PixelRect,
    picker_labels: [String; 4],
    picker_layout: PickerLayout,
    hovered_choice: Option<u8>,
    save_frozen_target: Option<PixelRect>,
    saved_flash_until_ms: Option<u64>,
    live_bounds_at_preview: PixelRect,
    preview_modified_by_user: bool,
    target: PixelRect,
    wheel_remainder: i32,
    last_snapped_center_x: bool,
    last_portrait_top: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PlacingPhase {
    WaitingSettle { delay_ms: u64 },
    Verifying,
}

#[derive(Debug, Clone)]
struct PendingPlacement {
    before: WindowSnapshot,
    physical_target: PixelRect,
    work: PixelRect,
    identity: AppIdentity,
    mode: SnapMode,
    resizable: bool,
    square_corners: bool,
    started_ms: u64,
    phase: PlacingPhase,
    retried: bool,
    correction: bool,
    restore_attempts: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RenderedCache {
    hmonitor: isize,
    target_rect: PixelRect,
    show_picker: bool,
    picker_rect: Option<PixelRect>,
    selected_segment: u8,
    hovered_action_segment: bool,
    save_flash_active: bool,
    labels: [String; 4],
    theme_revision: u64,
}

/// Tracked arming state so `disarm_all()` clears ONLY the route that was armed (and guarantees
/// medium `SNAP_MODE` is never touched during an elevated drag).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct ArmedRouteState {
    medium_mode: u8,
    helper_mode: u8,
    overlay_active: bool,
}

/// Pure Window Snap runtime state machine.
pub struct SnapEngine<P: SnapPlatform> {
    pub platform: P,
    pub state: SnapEngineState,
    settings: WindowSnapSettings,
    standalone_conflict: bool,
    armed_route: ArmedRouteState,
    pending_query: Option<PendingQuery>,
    drag: Option<ActiveDrag>,
    pending: Option<PendingPlacement>,
    apply_timer_request: Option<u64>,
    history: VecDeque<WindowSnapshot>,
    last_window: Option<TrackedWindow>,
    last_rendered: Option<RenderedCache>,
    theme_revision: u64,
}

impl<P: SnapPlatform> SnapEngine<P> {
    pub fn new(platform: P) -> Self {
        Self {
            platform,
            state: SnapEngineState::Disabled,
            settings: WindowSnapSettings::default(),
            standalone_conflict: false,
            armed_route: ArmedRouteState::default(),
            pending_query: None,
            drag: None,
            pending: None,
            apply_timer_request: None,
            history: VecDeque::with_capacity(UNDO_HISTORY_MAX),
            last_window: None,
            last_rendered: None,
            theme_revision: 0,
        }
    }

    pub fn settings(&self) -> &WindowSnapSettings {
        &self.settings
    }

    pub fn state(&self) -> SnapEngineState {
        self.state
    }

    pub fn standalone_conflict(&self) -> bool {
        self.standalone_conflict
    }

    pub fn preview_bounds(&self) -> Option<PixelRect> {
        if self.state == SnapEngineState::Preview {
            self.drag.as_ref().map(|d| d.target)
        } else {
            None
        }
    }

    pub fn picker_layout(&self) -> Option<PickerLayout> {
        if self.state == SnapEngineState::Preview {
            self.drag.as_ref().map(|d| d.picker_layout)
        } else {
            None
        }
    }

    pub fn selected_segment(&self) -> Option<u8> {
        if self.state == SnapEngineState::Preview {
            self.drag.as_ref().map(Self::compute_selected_segment)
        } else {
            None
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.history.len()
    }

    pub fn last_window_summary(&self) -> Option<LastWindowSummary> {
        let tracked = self.last_window.as_ref()?;
        if !self.platform.is_window_alive(tracked.hwnd) {
            return None;
        }
        Some(LastWindowSummary {
            key: tracked.identity.primary.clone(),
            display_name: tracked.identity.display_name.clone(),
            icon_key: None,
            exe_basename: tracked.identity.exe_basename.clone(),
        })
    }

    /// Returns desired frame tick rate (Hz) while `Preview` is active, else `None`.
    pub fn needs_frame_timer_hz(&self) -> Option<f32> {
        if self.state == SnapEngineState::Preview {
            let hz = self
                .drag
                .as_ref()
                .map(|d| d.monitor.refresh_hz)
                .unwrap_or(60.0);
            Some(hz.clamp(30.0, 240.0))
        } else {
            None
        }
    }

    /// Returns `true` while the 250ms safety timer should run.
    pub fn needs_safety_timer(&self) -> bool {
        matches!(self.state, SnapEngineState::Armed | SnapEngineState::Preview)
            || self.pending_query.is_some()
    }

    /// Pops any newly scheduled `Placing` settle/restore delay (ms) for `TIMER_APPLY_ID`.
    pub fn take_apply_timer_request(&mut self) -> Option<u64> {
        self.apply_timer_request.take()
    }

    /// Returns `true` while `TIMER_VERIFY_ID` (35ms) should run.
    pub fn needs_verify_timer(&self) -> bool {
        matches!(
            self.pending.as_ref().map(|p| p.phase),
            Some(PlacingPhase::Verifying)
        )
    }

    /// Configures settings & standalone conflict state, transitioning between `Disabled`,
    /// `Conflict`, and `Idle` cleanly.
    pub fn configure(&mut self, mut cfg: WindowSnapSettings, standalone_conflict: bool) {
        cfg.normalize();
        self.settings = cfg;
        self.standalone_conflict = standalone_conflict;

        if !self.settings.enabled {
            self.disarm_all();
            self.pending = None;
            self.apply_timer_request = None;
            self.state = SnapEngineState::Disabled;
            return;
        }

        if self.standalone_conflict {
            self.disarm_all();
            self.pending = None;
            self.apply_timer_request = None;
            self.state = SnapEngineState::Conflict;
            return;
        }

        if matches!(
            self.state,
            SnapEngineState::Disabled | SnapEngineState::Conflict
        ) {
            self.state = SnapEngineState::Idle;
        }
    }

    /// Disables the engine, disarms every hook/overlay flag, and restores all squared corners.
    pub fn disable(&mut self) {
        self.settings.enabled = false;
        self.disarm_all();
        self.pending = None;
        self.apply_timer_request = None;
        self.platform.restore_all_corners();
        self.state = SnapEngineState::Disabled;
    }

    /// Emergency dismissal (`Ctrl+Alt+Shift+Esc`, session lock, display change).
    pub fn emergency_dismiss(&mut self) {
        self.disarm_all();
        self.pending = None;
        self.apply_timer_request = None;
        if self.settings.enabled && !self.standalone_conflict {
            self.state = SnapEngineState::Idle;
        } else if !self.settings.enabled {
            self.state = SnapEngineState::Disabled;
        } else {
            self.state = SnapEngineState::Conflict;
        }
    }

    /// Unconditionally disarms active hook modes (strictly respecting which route was armed),
    /// clears `NATIVE_OVERLAY_SESSION_ACTIVE`, hides the overlay, and clears drag state.
    pub fn disarm_all(&mut self) {
        self.pending_query = None;
        self.drag = None;
        self.last_rendered = None;

        if self.armed_route.medium_mode != SNAP_MODE_OFF {
            self.armed_route.medium_mode = SNAP_MODE_OFF;
            self.platform.set_medium_snap_mode(SNAP_MODE_OFF);
        }
        if self.armed_route.helper_mode != SNAP_MODE_OFF {
            self.armed_route.helper_mode = SNAP_MODE_OFF;
            self.platform.set_helper_snap_mode(SNAP_MODE_OFF);
        }
        if self.armed_route.overlay_active {
            self.armed_route.overlay_active = false;
            self.platform.set_overlay_session_active(false);
        }
        self.platform.hide_overlay();
    }

    /// Handles `WM_DISPLAYCHANGE` / monitor topology changes: cancels active preview cleanly.
    pub fn on_display_changed(&mut self) {
        if matches!(
            self.state,
            SnapEngineState::Armed | SnapEngineState::Preview | SnapEngineState::Placing
        ) {
            self.emergency_dismiss();
        }
    }

    /// Handles `WM_APP_THEME`: forces immediate overlay repaint if `Preview` is visible.
    pub fn on_theme_changed(&mut self, revision: u64) {
        self.theme_revision = revision;
        if self.state == SnapEngineState::Preview {
            if let Some(pt) = self.platform.cursor_pos() {
                self.update_preview_at(pt, false, true);
            } else if let Some(pt) = self.drag.as_ref().map(|d| d.cursor_pt) {
                self.update_preview_at(pt, false, true);
            }
        }
    }

    /// Tracks the last eligible foreground window (`EVENT_SYSTEM_FOREGROUND`) so quick actions
    /// work without manual focus-juggling. PrismBar shell chrome & overlays are ignored.
    pub fn on_foreground_changed(&mut self, hwnd: isize) {
        if hwnd == 0 || !self.platform.is_eligible(hwnd, self.settings.snap_own_windows) {
            return;
        }
        let identity = self.platform.resolve_identity(hwnd);
        if identity.primary.is_empty() {
            return;
        }
        self.last_window = Some(TrackedWindow { hwnd, identity });
    }

    /// Handles `EVENT_SYSTEM_MOVESIZESTART(hwnd)`.
    pub fn on_movesize_start(&mut self, hwnd: isize, now_ms: u64) {
        let _ = now_ms;
        if !self.is_operational() {
            return;
        }
        if hwnd == 0 || !self.platform.is_lbutton_down() {
            return;
        }
        if !self.platform.is_eligible(hwnd, self.settings.snap_own_windows) {
            return;
        }
        let Some(route) = self.platform.classify_route(hwnd) else {
            return;
        };

        if matches!(route, TargetRoute::ElevatedExternal)
            && (!self.settings.elevated_windows || !self.platform.helper_ready())
        {
            // Helper unavailable or elevated snapping disabled: leave native drag untouched.
            return;
        }

        // Restoring any previously squared portrait-tile corners on drag start keeps rounded
        // corners natural whenever the user drags a tiled window away (even without RMB).
        self.platform.restore_corners(hwnd, &route);

        let cursor_pt = match self.platform.cursor_pos() {
            Some(pt) => pt,
            None => return,
        };

        match self.platform.query_target(hwnd, &route, cursor_pt) {
            TargetQueryOutcome::Ready(probe) => {
                self.complete_arm_from_probe(probe, cursor_pt);
            }
            TargetQueryOutcome::PendingAsync(request_id) => {
                self.pending_query = Some(PendingQuery {
                    request_id,
                    hwnd,
                    cursor_pt,
                });
            }
            TargetQueryOutcome::Rejected => {}
        }
    }

    /// Completes an asynchronous elevated `QuerySnapTarget` RPC posted back from the worker.
    pub fn on_elevated_query_complete(
        &mut self,
        request_id: u64,
        hwnd: isize,
        probe: Option<TargetProbe>,
    ) {
        let Some(pending) = self.pending_query else {
            return;
        };
        if pending.request_id != request_id || pending.hwnd != hwnd {
            return;
        }
        self.pending_query = None;

        if !self.is_operational() || !self.platform.is_lbutton_down() {
            return;
        }
        if !self.platform.is_window_alive(hwnd) {
            return;
        }
        if let Some(probe) = probe {
            self.complete_arm_from_probe(probe, pending.cursor_pt);
        }
    }

    /// Handles an asynchronous elevated `SnapWindow` RPC failure so `Placing` aborts cleanly.
    pub fn on_elevated_apply_failed(&mut self, hwnd: isize, message: String) {
        let Some(pending) = self.pending.as_ref() else {
            return;
        };
        if pending.before.hwnd != hwnd {
            return;
        }
        let route = pending.before.route.clone();
        let squared = pending.square_corners;
        self.pending = None;
        self.apply_timer_request = None;
        if squared {
            self.platform.restore_corners(hwnd, &route);
        }
        self.platform.on_notice(message);
        if self.is_operational() {
            self.state = SnapEngineState::Idle;
        }
    }

    fn complete_arm_from_probe(&mut self, probe: TargetProbe, cursor_pt: (i32, i32)) {
        if !move_hit(
            probe.hit_test,
            probe.snapshot.bounds,
            cursor_pt.0,
            cursor_pt.1,
            probe.dpi,
        ) {
            return;
        }

        let store = PresetStore::new(&self.settings);
        if store.is_excluded(&probe.identity) {
            return;
        }

        // Update tracked last eligible window.
        if !probe.identity.primary.is_empty() {
            self.last_window = Some(TrackedWindow {
                hwnd: probe.snapshot.hwnd,
                identity: probe.identity.clone(),
            });
        }

        // Cancel any previous drag or in-flight placement cleanly.
        self.disarm_all();
        self.pending = None;
        self.apply_timer_request = None;

        let monitor = match self
            .platform
            .monitor_at_point(cursor_pt.0, cursor_pt.1)
            .or_else(|| self.platform.monitor_for_window(probe.snapshot.hwnd))
        {
            Some(m) => m,
            None => return,
        };

        let mut drag = self.build_active_drag(probe, monitor, cursor_pt);
        // Compute initial target so it is ready immediately on RMB.
        let place_res = self.compute_drag_target(&drag);
        drag.target = place_res.rect;
        drag.last_snapped_center_x = place_res.snapped_center_x;
        drag.last_portrait_top = if place_res.is_portrait {
            Some(place_res.effective_mode == SnapMode::PortraitTop)
        } else {
            None
        };

        let route = drag.snapshot.route.clone();
        self.platform.warm_overlay(&monitor);
        self.drag = Some(drag);
        self.set_route_snap_mode(&route, SNAP_MODE_ARMED);
        self.state = SnapEngineState::Armed;
    }

    fn build_active_drag(
        &mut self,
        probe: TargetProbe,
        monitor: SnapMonitor,
        cursor_pt: (i32, i32),
    ) -> ActiveDrag {
        let store = PresetStore::new(&self.settings);
        let init = store.resolve_initial_session(
            &probe.identity,
            monitor.work,
            probe.snapshot.bounds,
            probe.min_w,
            probe.min_h,
            probe.resizable,
            monitor.dpi,
        );
        let picker_labels =
            format_picker_labels(&probe.identity.display_name, init.has_saved_preset, false);
        let picker_layout = self
            .platform
            .measure_picker_layout(&monitor, &picker_labels);

        ActiveDrag {
            live_bounds_at_preview: probe.snapshot.bounds,
            preview_modified_by_user: false,
            snapshot: probe.snapshot,
            identity: probe.identity,
            min_w: probe.min_w,
            min_h: probe.min_h,
            border_px: probe.border_px,
            resizable: probe.resizable,
            monitor,
            cursor_pt,
            placement_pt: cursor_pt,
            desired_w: init.desired_w,
            desired_h: init.desired_h,
            comfortable_h: init.comfortable_h,
            mode: init.mode,
            has_saved_preset: init.has_saved_preset,
            using_profile: init.has_saved_preset,
            profile_target: init.preset_rect,
            live_profile: init.preset_rect,
            picker_labels,
            picker_layout,
            hovered_choice: None,
            save_frozen_target: None,
            saved_flash_until_ms: None,
            target: init.preset_rect,
            wheel_remainder: 0,
            last_snapped_center_x: false,
            last_portrait_top: None,
        }
    }

    fn reinit_drag_for_monitor(
        &mut self,
        new_monitor: SnapMonitor,
        cursor_pt: (i32, i32),
        live_bounds_override: Option<PixelRect>,
        reset_modified: bool,
    ) {
        let (identity, prev_live_bounds, min_w, min_h, resizable) = match self.drag.as_ref() {
            Some(d) => (
                d.identity.clone(),
                live_bounds_override.unwrap_or(d.live_bounds_at_preview),
                d.min_w,
                d.min_h,
                d.resizable,
            ),
            None => return,
        };

        let store = PresetStore::new(&self.settings);
        let init = store.resolve_initial_session(
            &identity,
            new_monitor.work,
            prev_live_bounds,
            min_w,
            min_h,
            resizable,
            new_monitor.dpi,
        );
        let picker_labels =
            format_picker_labels(&identity.display_name, init.has_saved_preset, false);
        let picker_layout = self
            .platform
            .measure_picker_layout(&new_monitor, &picker_labels);
        let clamped_live = Self::clamp_rect_to_work(prev_live_bounds, new_monitor.work);

        if let Some(drag) = self.drag.as_mut() {
            drag.monitor = new_monitor;
            drag.cursor_pt = cursor_pt;
            drag.placement_pt = cursor_pt;
            drag.desired_w = init.desired_w;
            drag.desired_h = init.desired_h;
            drag.comfortable_h = init.comfortable_h;
            drag.mode = init.mode;
            drag.has_saved_preset = init.has_saved_preset;
            drag.using_profile = init.has_saved_preset;
            drag.profile_target = init.preset_rect;
            drag.live_profile = init.preset_rect;
            drag.picker_labels = picker_labels;
            drag.picker_layout = picker_layout;
            drag.hovered_choice = None;
            drag.save_frozen_target = None;
            drag.saved_flash_until_ms = None;
            drag.live_bounds_at_preview = clamped_live;
            if reset_modified {
                drag.preview_modified_by_user = false;
            }
            drag.wheel_remainder = 0;
            drag.last_snapped_center_x = false;
            drag.last_portrait_top = None;
        }
    }

    /// Handles `NativeInputKind::SnapRightDown`:
    /// - In `Armed` -> enters `Preview` (`SNAP_MODE=2` or helper `snap_mode=2`, overlay active).
    /// - In `Preview` -> cancels back to `Armed` cleanly.
    pub fn on_right_down(&mut self) {
        if !self.is_operational() {
            return;
        }
        match self.state {
            SnapEngineState::Armed => {
                let Some((route, cur_mon)) = self
                    .drag
                    .as_ref()
                    .map(|d| (d.snapshot.route.clone(), d.monitor))
                else {
                    return;
                };
                let pt = self
                    .platform
                    .cursor_pos()
                    .or_else(|| self.drag.as_ref().map(|d| d.cursor_pt))
                    .unwrap_or((0, 0));

                let live_bounds = self
                    .drag
                    .as_ref()
                    .and_then(|d| self.platform.window_frame(d.snapshot.hwnd))
                    .filter(|r| r.width() > 0 && r.height() > 0)
                    .or_else(|| self.drag.as_ref().map(|d| d.snapshot.bounds));

                let target_mon = self
                    .platform
                    .monitor_at_point(pt.0, pt.1)
                    .unwrap_or(cur_mon);
                self.reinit_drag_for_monitor(target_mon, pt, live_bounds, true);

                self.last_rendered = None;
                self.state = SnapEngineState::Preview;
                self.set_route_snap_mode(&route, SNAP_MODE_PREVIEW);
                self.set_overlay_session_active_tracked(true);
                self.update_preview_at(pt, false, true);
            }
            SnapEngineState::Preview => {
                self.cancel_preview_to_armed();
            }
            _ => {}
        }
    }

    /// Handles `NativeInputKind::SnapMiddleDown` (cancels `Preview` back to `Armed`).
    pub fn on_middle_down(&mut self) {
        if self.state == SnapEngineState::Preview {
            self.cancel_preview_to_armed();
        }
    }

    /// Handles `NativeInputKind::SnapEsc` (cancels `Preview` back to `Armed`).
    pub fn on_esc(&mut self) {
        if self.state == SnapEngineState::Preview {
            self.cancel_preview_to_armed();
        }
    }

    fn cancel_preview_to_armed(&mut self) {
        if self.state != SnapEngineState::Preview {
            return;
        }
        let route = self.drag.as_ref().map(|d| d.snapshot.route.clone());
        if let Some(drag) = self.drag.as_mut() {
            drag.hovered_choice = None;
            drag.save_frozen_target = None;
            drag.saved_flash_until_ms = None;
            drag.preview_modified_by_user = false;
            drag.wheel_remainder = 0;
        }
        self.last_rendered = None;
        self.set_overlay_session_active_tracked(false);
        self.platform.hide_overlay();
        if let Some(route) = route {
            self.set_route_snap_mode(&route, SNAP_MODE_ARMED);
            self.state = SnapEngineState::Armed;
        } else {
            self.disarm_all();
            self.state = SnapEngineState::Idle;
        }
    }

    /// Handles `NativeInputKind::SnapWheel(delta)` while in `Preview`.
    /// Adjusts width by `±80 * scale` on landscape resizable windows; NEVER overwrites saved presets.
    pub fn on_wheel(&mut self, delta: i32) {
        if self.state != SnapEngineState::Preview {
            return;
        }
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        if !drag.resizable || is_portrait_work(drag.monitor.work) {
            return;
        }
        drag.wheel_remainder = drag.wheel_remainder.saturating_add(delta);
        let steps = drag.wheel_remainder / WHEEL_DELTA;
        drag.wheel_remainder %= WHEEL_DELTA;
        if steps == 0 {
            return;
        }

        let scale = dpi_scale(drag.monitor.dpi);
        let base_w = drag.save_frozen_target.map_or(drag.desired_w, |r| r.width());
        let next_w = wheel_adjust_width(
            base_w,
            steps,
            drag.monitor.work,
            self.settings.gap_px as i32,
            scale,
        );
        drag.desired_w = next_w;
        drag.preview_modified_by_user = true;
        if let Some(frozen) = drag.save_frozen_target {
            drag.save_frozen_target = Some(adjust_preset_width_live(
                frozen,
                next_w,
                drag.min_w,
                drag.monitor.work,
            ));
        }
        if drag.using_profile {
            drag.live_profile =
                adjust_preset_width_live(drag.live_profile, next_w, drag.min_w, drag.monitor.work);
        }
        let pt = self.platform.cursor_pos().unwrap_or(drag.cursor_pt);
        self.update_preview_at(pt, true, false);
    }

    /// Clamps a window's actual visible bounds into `work` so saving an un-modified resized window
    /// preserves its real user-adjusted width/height/position without spilling off-monitor.
    fn clamp_rect_to_work(rect: PixelRect, work: PixelRect) -> PixelRect {
        let work_w = work.width().max(1);
        let work_h = work.height().max(1);
        let w = rect.width().clamp(1, work_w);
        let h = rect.height().clamp(1, work_h);
        let max_left = work.right - w;
        let max_top = work.bottom - h;
        let left = rect.left.clamp(work.left, max_left);
        let top = rect.top.clamp(work.top, max_top);
        PixelRect::new(left, top, left + w, top + h)
    }

    /// Resolves what rect `Запомнить` / `Обновить` (`S` or HUD segment 3) should persist:
    /// - If the user actively tuned the preview frame (wheel or segment 1/2), save `drag.target`.
    /// - If the user manually resized/positioned the window and entered Preview solely to save it
    ///   (`!preview_modified_by_user`), save the window's actual current bounds (`live_bounds_at_preview`)
    ///   so pressing `Запомнить` / `Обновить` never snaps their resized window back to an older preset!
    fn resolve_save_target(drag: &ActiveDrag) -> PixelRect {
        if drag.preview_modified_by_user {
            drag.target
        } else {
            Self::clamp_rect_to_work(drag.live_bounds_at_preview, drag.monitor.work)
        }
    }

    /// Handles `NativeInputKind::SnapSavePreset` (`S` key pressed during `SNAP_MODE_PREVIEW`):
    /// immediately saves the resolved target (actual resized window bounds if preview wasn't tuned,
    /// or the tuned preview frame otherwise) as the canonical `SnapPreset` for this app, updates
    /// segment 0 live to `Мой вариант · <App>`, and activates the ~900 ms `Сохранено` flash.
    pub fn on_save_preset(&mut self) {
        if self.state != SnapEngineState::Preview {
            return;
        }
        let Some((target, monitor, identity, cursor_pt)) = self.drag.as_ref().map(|d| {
            (
                Self::resolve_save_target(d),
                d.monitor,
                d.identity.clone(),
                d.cursor_pt,
            )
        }) else {
            return;
        };
        if is_portrait_work(monitor.work) || identity.primary.is_empty() {
            return;
        }

        let preset = rect_to_snap_preset(
            target,
            monitor.work,
            identity.display_name.clone(),
            self.platform.unix_timestamp_secs(),
        );
        let key = identity.primary.clone();
        self.settings.presets.insert(key.clone(), preset.clone());
        self.platform.on_preset_saved(key, preset);

        let now_ms = self.platform.monotonic_ms();
        let next_labels = format_picker_labels(&identity.display_name, true, true);
        let next_layout = self.platform.measure_picker_layout(&monitor, &next_labels);
        let eff_gap = effective_gap(monitor.work, self.settings.gap_px as i32);

        if let Some(drag) = self.drag.as_mut() {
            drag.has_saved_preset = true;
            drag.using_profile = true;
            drag.profile_target = target;
            drag.live_profile = target;
            drag.desired_w = target.width();
            drag.desired_h = target.height();
            drag.mode = if target.height() >= monitor.work.height() - eff_gap * 2 {
                SnapMode::Full
            } else {
                SnapMode::Partial
            };
            drag.save_frozen_target = None;
            drag.saved_flash_until_ms = Some(now_ms.saturating_add(SAVE_FLASH_DURATION_MS));
            drag.picker_labels = next_labels;
            drag.picker_layout = next_layout;
        }

        self.update_preview_at(cursor_pt, false, true);
    }

    /// High-resolution waitable timer tick during `Preview`: polls cursor, switches monitors on
    /// monitor hop, updates HUD hover, and re-renders DComp ONLY on target/segment/theme change.
    pub fn on_frame_tick(&mut self) {
        if self.state != SnapEngineState::Preview {
            return;
        }
        let Some(hwnd) = self.drag.as_ref().map(|d| d.snapshot.hwnd) else {
            return;
        };
        if !self.platform.is_window_alive(hwnd) {
            self.disarm_all();
            self.state = SnapEngineState::Idle;
            return;
        }
        if let Some(pt) = self.platform.cursor_pos() {
            self.update_preview_at(pt, false, false);
        } else {
            self.platform.tick_overlay_animation();
        }
    }

    fn update_preview_at(
        &mut self,
        cursor_pt: (i32, i32),
        mut discrete_jump: bool,
        force_redraw: bool,
    ) {
        if self.state != SnapEngineState::Preview {
            return;
        }
        let Some(cur_hmon) = self.drag.as_ref().map(|d| d.monitor.hmonitor) else {
            return;
        };

        // Seamless monitor hop: re-initialize defaults/presets/HUD layout for the new monitor.
        if let Some(mon) = self.platform.monitor_at_point(cursor_pt.0, cursor_pt.1) {
            if mon.hmonitor != cur_hmon {
                self.reinit_drag_for_monitor(mon, cursor_pt, None, false);
                self.last_rendered = None;
                discrete_jump = true;
            }
        }

        // Expire transient 900ms `Сохранено` flash cleanly back to `Обновить`.
        let now_ms = self.platform.monotonic_ms();
        let flash_expired = self
            .drag
            .as_ref()
            .is_some_and(|d| d.saved_flash_until_ms.is_some_and(|until| now_ms >= until));
        if flash_expired {
            if let Some((mon, next_labels)) = self.drag.as_mut().map(|d| {
                d.saved_flash_until_ms = None;
                let labels =
                    format_picker_labels(&d.identity.display_name, d.has_saved_preset, false);
                d.picker_labels = labels.clone();
                (d.monitor, labels)
            }) {
                let next_layout = self.platform.measure_picker_layout(&mon, &next_labels);
                if let Some(d) = self.drag.as_mut() {
                    d.picker_layout = next_layout;
                }
            }
        }

        let gap_px = self.settings.gap_px as i32;
        let center_magnet = self.settings.center_magnet;

        let (spec, cache_key) = {
            let Some(drag) = self.drag.as_mut() else {
                return;
            };
            drag.cursor_pt = cursor_pt;
            let work = drag.monitor.work;
            let portrait = is_portrait_work(work);
            let show_picker = drag.resizable && !portrait;

            if show_picker && drag.picker_layout.rect.contains(cursor_pt.0, cursor_pt.1) {
                match picked(&drag.picker_layout, cursor_pt.0, cursor_pt.1) {
                    Some(PICKER_SAVE_SEGMENT) => {
                        // Freeze at the resolved save target: actual resized window bounds when
                        // the user didn't tune the preview frame, or the tuned preview target
                        // otherwise — so hovering `Запомнить`/`Обновить` shows exactly what will save!
                        if drag.save_frozen_target.is_none() {
                            drag.save_frozen_target = Some(Self::resolve_save_target(drag));
                        }
                        drag.hovered_choice = Some(PICKER_SAVE_SEGMENT);
                    }
                    Some(seg) => {
                        drag.save_frozen_target = None;
                        if drag.hovered_choice != Some(seg) {
                            discrete_jump = true;
                            match seg {
                                0 => {
                                    drag.using_profile = true;
                                    drag.live_profile = drag.profile_target;
                                    drag.desired_w = drag.profile_target.width();
                                    drag.desired_h = drag.profile_target.height();
                                    let eff_gap = effective_gap(work, gap_px);
                                    drag.mode = if drag.profile_target.height()
                                        >= work.height() - eff_gap * 2
                                    {
                                        SnapMode::Full
                                    } else {
                                        SnapMode::Partial
                                    };
                                }
                                1 => {
                                    drag.preview_modified_by_user = true;
                                    drag.using_profile = false;
                                    drag.mode = SnapMode::Partial;
                                    drag.desired_h = drag.comfortable_h;
                                    // Stable centered placement while hovering the top picker segments.
                                    drag.placement_pt = (
                                        work.left + work.width() / 2,
                                        work.top + work.height() / 2,
                                    );
                                }
                                _ => {
                                    drag.preview_modified_by_user = true;
                                    drag.using_profile = false;
                                    drag.mode = SnapMode::Full;
                                    drag.desired_h = drag.comfortable_h;
                                    drag.placement_pt = (
                                        work.left + work.width() / 2,
                                        work.top + work.height() / 2,
                                    );
                                }
                            }
                            drag.hovered_choice = Some(seg);
                        }
                    }
                    None => {
                        // Inside picker padding/gaps (including divider before segment 3): keep
                        // placement_pt / frozen target stable so target never jumps to top edge.
                        if drag.hovered_choice == Some(PICKER_SAVE_SEGMENT) {
                            drag.hovered_choice = None;
                        }
                    }
                }
            } else {
                drag.hovered_choice = None;
                drag.save_frozen_target = None;
                drag.placement_pt = cursor_pt;
            }

            let target = if let Some(frozen) = drag.save_frozen_target {
                frozen
            } else {
                let res = place_detailed(&PlaceInput {
                    work,
                    current: drag.snapshot.bounds,
                    cursor_x: drag.placement_pt.0,
                    cursor_y: drag.placement_pt.1,
                    desired_w: drag.desired_w,
                    desired_h: drag.desired_h,
                    min_w: drag.min_w,
                    min_h: drag.min_h,
                    resizable: drag.resizable,
                    gap_px,
                    center_magnet,
                    dpi: drag.monitor.dpi,
                    // On portrait monitors, follow cursor_y dynamically (top vs bottom half).
                    mode: if portrait {
                        if drag.placement_pt.1 < work.top + work.height() / 2 {
                            SnapMode::PortraitTop
                        } else {
                            SnapMode::PortraitBottom
                        }
                    } else {
                        drag.mode
                    },
                });
                if portrait {
                    drag.mode = res.effective_mode;
                }

                if res.snapped_center_x != drag.last_snapped_center_x {
                    discrete_jump = true;
                    drag.last_snapped_center_x = res.snapped_center_x;
                }
                if portrait {
                    let top_now = res.effective_mode == SnapMode::PortraitTop;
                    if drag.last_portrait_top.is_some_and(|prev| prev != top_now) {
                        discrete_jump = true;
                    }
                    drag.last_portrait_top = Some(top_now);
                } else {
                    drag.last_portrait_top = None;
                }

                if show_picker && drag.using_profile {
                    drag.live_profile
                } else {
                    res.rect
                }
            };

            drag.target = target;
            let selected_segment = Self::compute_selected_segment(drag);
            let hovered_action_segment =
                show_picker && drag.hovered_choice == Some(PICKER_SAVE_SEGMENT);
            let save_flash_active = drag.saved_flash_until_ms.is_some();

            let spec = OverlayFrameSpec {
                monitor: drag.monitor,
                target_rect: target,
                show_picker,
                picker_layout: show_picker.then_some(drag.picker_layout),
                picker_labels: drag.picker_labels.clone(),
                selected_segment,
                hovered_action_segment,
                save_flash_active,
                discrete_jump,
            };
            let cache_key = RenderedCache {
                hmonitor: drag.monitor.hmonitor,
                target_rect: target,
                show_picker,
                picker_rect: show_picker.then_some(drag.picker_layout.rect),
                selected_segment,
                hovered_action_segment,
                save_flash_active,
                labels: drag.picker_labels.clone(),
                theme_revision: self.theme_revision,
            };
            (spec, cache_key)
        };

        if !force_redraw && self.last_rendered.as_ref() == Some(&cache_key) {
            self.platform.tick_overlay_animation();
            return;
        }
        self.last_rendered = Some(cache_key);
        self.platform.render_overlay(&spec);
    }

    fn compute_drag_target(&self, drag: &ActiveDrag) -> super::geometry::PlaceResult {
        let work = drag.monitor.work;
        let portrait = is_portrait_work(work);
        place_detailed(&PlaceInput {
            work,
            current: drag.snapshot.bounds,
            cursor_x: drag.placement_pt.0,
            cursor_y: drag.placement_pt.1,
            desired_w: drag.desired_w,
            desired_h: drag.desired_h,
            min_w: drag.min_w,
            min_h: drag.min_h,
            resizable: drag.resizable,
            gap_px: self.settings.gap_px as i32,
            center_magnet: self.settings.center_magnet,
            dpi: drag.monitor.dpi,
            mode: if portrait {
                if drag.placement_pt.1 < work.top + work.height() / 2 {
                    SnapMode::PortraitTop
                } else {
                    SnapMode::PortraitBottom
                }
            } else {
                drag.mode
            },
        })
    }

    fn compute_selected_segment(drag: &ActiveDrag) -> u8 {
        if drag.using_profile {
            0
        } else if drag.mode == SnapMode::Full {
            2
        } else {
            1
        }
    }

    /// Handles `NativeInputKind::SnapLeftUp`.
    pub fn on_left_up(&mut self, now_ms: u64) {
        self.pending_query = None;
        let Some(hwnd) = self.drag.as_ref().map(|d| d.snapshot.hwnd) else {
            return;
        };
        self.finish_drag(hwnd, now_ms);
    }

    /// Handles `EVENT_SYSTEM_MOVESIZEEND(hwnd)`.
    pub fn on_movesize_end(&mut self, hwnd: isize, now_ms: u64) {
        if self.pending_query.is_some_and(|p| p.hwnd == hwnd) {
            self.pending_query = None;
        }
        self.finish_drag(hwnd, now_ms);
    }

    /// 250ms safety timer guarding against missed `LBUTTONUP` / `MOVESIZEEND` or window destruction.
    pub fn on_safety_timer(&mut self, now_ms: u64) {
        if let Some(pq) = self.pending_query {
            if !self.platform.is_lbutton_down() || !self.platform.is_window_alive(pq.hwnd) {
                self.pending_query = None;
            }
        }
        let Some(hwnd) = self.drag.as_ref().map(|d| d.snapshot.hwnd) else {
            return;
        };
        if !self.platform.is_window_alive(hwnd) {
            self.disarm_all();
            if self.is_operational() {
                self.state = SnapEngineState::Idle;
            }
            return;
        }
        if !self.platform.is_lbutton_down() {
            self.finish_drag(hwnd, now_ms);
        }
    }

    fn finish_drag(&mut self, hwnd: isize, now_ms: u64) {
        let Some(active_hwnd) = self.drag.as_ref().map(|d| d.snapshot.hwnd) else {
            return;
        };
        if hwnd != active_hwnd {
            return;
        }

        let was_preview = self.state == SnapEngineState::Preview;
        let drag = self.drag.take();
        // Always disarm hook atomics and hide overlay immediately on drag completion.
        self.disarm_all();

        if !was_preview {
            if self.is_operational() {
                self.state = SnapEngineState::Idle;
            }
            return;
        }

        let Some(drag) = drag else {
            if self.is_operational() {
                self.state = SnapEngineState::Idle;
            }
            return;
        };

        if !self.platform.same_window(&drag.snapshot) {
            if self.is_operational() {
                self.state = SnapEngineState::Idle;
            }
            return;
        }

        // Releasing LMB while hovering segment 3 (`Запомнить` / `Обновить`) persists the resolved
        // save target (actual resized window bounds if preview wasn't tuned, else `drag.target`)
        // AND keeps/snaps the window at that exact saved rect.
        let final_target = if drag.hovered_choice == Some(PICKER_SAVE_SEGMENT)
            && drag.resizable
            && !is_portrait_work(drag.monitor.work)
            && !drag.identity.primary.is_empty()
        {
            let save_rect = Self::resolve_save_target(&drag);
            let preset = rect_to_snap_preset(
                save_rect,
                drag.monitor.work,
                drag.identity.display_name.clone(),
                self.platform.unix_timestamp_secs(),
            );
            let key = drag.identity.primary.clone();
            self.settings.presets.insert(key.clone(), preset.clone());
            self.platform.on_preset_saved(key, preset);
            save_rect
        } else {
            drag.target
        };

        self.begin_placement(
            drag.snapshot,
            final_target,
            drag.monitor.work,
            drag.identity,
            drag.mode,
            drag.border_px,
            drag.resizable,
            SETTLE_DELAY_MS,
            now_ms,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn begin_placement(
        &mut self,
        before: WindowSnapshot,
        logical_target: PixelRect,
        work: PixelRect,
        identity: AppIdentity,
        mode: SnapMode,
        border_px: i32,
        resizable: bool,
        settle_delay_ms: u64,
        now_ms: u64,
    ) {
        let physical_target = tile_frame(logical_target, work, border_px, resizable);
        let square_corners = is_portrait_tiled_seam(logical_target, work, resizable);

        // Medium/Own targets square corners immediately via DWM + crash-recovery journal.
        // Elevated targets pass `square_corners: true` atomically in `SnapWindow`.
        if square_corners && before.route != TargetRoute::ElevatedExternal {
            self.platform.square_corners(&before);
        }

        self.pending = Some(PendingPlacement {
            before,
            physical_target,
            work,
            identity,
            mode,
            resizable,
            square_corners,
            started_ms: now_ms,
            phase: PlacingPhase::WaitingSettle {
                delay_ms: settle_delay_ms,
            },
            retried: false,
            correction: false,
            restore_attempts: 0,
        });
        self.apply_timer_request = Some(settle_delay_ms);
        self.state = SnapEngineState::Placing;
    }

    /// Handles `TIMER_APPLY_ID` (55ms/80ms settle + up to 6× un-maximize `SW_RESTORE` retries).
    pub fn on_apply_timer(&mut self, now_ms: u64) {
        if self.state != SnapEngineState::Placing {
            return;
        }
        let Some(pending) = self.pending.as_mut() else {
            if self.is_operational() {
                self.state = SnapEngineState::Idle;
            }
            return;
        };
        if !matches!(pending.phase, PlacingPhase::WaitingSettle { .. }) {
            return;
        }
        if !self.platform.same_window(&pending.before) {
            self.pending = None;
            if self.is_operational() {
                self.state = SnapEngineState::Idle;
            }
            return;
        }

        let hwnd = pending.before.hwnd;
        let is_zoomed = self.platform.is_window_zoomed(hwnd);
        let is_iconic = self.platform.is_window_iconic(hwnd);

        // Medium / Own desktop windows use up to 6× async SW_RESTORE retries before SetWindowPos.
        // Elevated windows pass `restore_if_maximized: is_zoomed` directly to Helper `SnapWindow`.
        if pending.before.route != TargetRoute::ElevatedExternal && (is_zoomed || is_iconic) {
            pending.restore_attempts = pending.restore_attempts.saturating_add(1);
            if pending.restore_attempts > MAX_RESTORE_ATTEMPTS {
                let route = pending.before.route.clone();
                let squared = pending.square_corners;
                self.pending = None;
                if squared {
                    self.platform.restore_corners(hwnd, &route);
                }
                self.platform
                    .on_notice("Окно не разрешило выйти из развёрнутого состояния.".to_string());
                if self.is_operational() {
                    self.state = SnapEngineState::Idle;
                }
                return;
            }
            let snap_clone = pending.before.clone();
            let _ = self.platform.restore_window(&snap_clone);
            pending.phase = PlacingPhase::WaitingSettle {
                delay_ms: SETTLE_DELAY_MS,
            };
            self.apply_timer_request = Some(SETTLE_DELAY_MS);
            return;
        }

        if pending.before.route == TargetRoute::ElevatedExternal && is_iconic {
            let route = pending.before.route.clone();
            let squared = pending.square_corners;
            self.pending = None;
            if squared {
                self.platform.restore_corners(hwnd, &route);
            }
            if self.is_operational() {
                self.state = SnapEngineState::Idle;
            }
            return;
        }

        let snap_clone = pending.before.clone();
        let target = pending.physical_target;
        let square_corners = pending.square_corners;

        match self
            .platform
            .apply_bounds(&snap_clone, target, is_zoomed, square_corners)
        {
            Ok(()) => {
                pending.started_ms = now_ms;
                pending.phase = PlacingPhase::Verifying;
            }
            Err(err) => {
                let route = pending.before.route.clone();
                self.pending = None;
                if square_corners {
                    self.platform.restore_corners(hwnd, &route);
                }
                self.platform.on_notice(err);
                if self.is_operational() {
                    self.state = SnapEngineState::Idle;
                }
            }
        }
    }

    /// Handles `TIMER_VERIFY_ID` (every 35ms up to 700ms):
    /// - Verifies `rect_error == 0` after 180ms settle -> pushes undo & learns landscape size.
    /// - Re-issues once after 250ms if `rect_error > 4px` (or `> 0px` cross-DPI border drift).
    /// - Applies title-reachability correction if the app clamped its bounds off-screen.
    pub fn on_verify_timer(&mut self, now_ms: u64) {
        if self.state != SnapEngineState::Placing {
            return;
        }
        let Some(pending) = self.pending.as_mut() else {
            if self.is_operational() {
                self.state = SnapEngineState::Idle;
            }
            return;
        };
        if pending.phase != PlacingPhase::Verifying {
            return;
        }
        if !self.platform.same_window(&pending.before) {
            self.pending = None;
            if self.is_operational() {
                self.state = SnapEngineState::Idle;
            }
            return;
        }

        let hwnd = pending.before.hwnd;
        let Some(actual) = self.platform.window_frame(hwnd) else {
            self.pending = None;
            if self.is_operational() {
                self.state = SnapEngineState::Idle;
            }
            return;
        };

        let err = rect_error(actual, pending.physical_target);
        let elapsed = now_ms.saturating_sub(pending.started_ms);

        // Verified cleanly after settle window.
        if err == 0 && elapsed >= VERIFY_MIN_SETTLED_MS {
            let finished = self.pending.take().unwrap();
            self.finalize_verified_placement(finished, actual, true);
            return;
        }

        // Single retry after 250ms when placement did not land cleanly.
        if !pending.retried && elapsed >= VERIFY_RETRY_MS && err > 0 {
            pending.retried = true;
            let snap_clone = pending.before.clone();
            let target = pending.physical_target;
            let square = pending.square_corners;
            let zoomed = self.platform.is_window_zoomed(hwnd);
            let _ = self
                .platform
                .apply_bounds(&snap_clone, target, zoomed, square);
            return;
        }

        if elapsed < VERIFY_TIMEOUT_MS {
            return;
        }

        // Timeout reached (700ms): accept small <= 2px DPI rounding tolerance as verified.
        if err <= 2 {
            let finished = self.pending.take().unwrap();
            self.finalize_verified_placement(finished, actual, true);
            return;
        }

        // Keep title bar reachable if an app enforced a minimum size that pushed it off-screen.
        if !pending.correction
            && (actual.top < pending.work.top || actual.left + 80 > pending.work.right)
        {
            pending.correction = true;
            pending.started_ms = now_ms;
            let safe_x = limit(actual.left, pending.work.left, pending.work.right - 80);
            let safe_y = actual.top.max(pending.work.top);
            let corrected = pixel_rect_from_xywh(safe_x, safe_y, actual.width(), actual.height());
            pending.physical_target = corrected;
            let snap_clone = pending.before.clone();
            let _ = self
                .platform
                .apply_bounds(&snap_clone, corrected, false, false);
            return;
        }

        // App enforced its own min size with reachable title: record undo, skip learning.
        let finished = self.pending.take().unwrap();
        self.finalize_verified_placement(finished, actual, false);
        self.platform.on_notice(
            "Окно ограничило изменение размера. Его заголовок оставлен доступным.".to_string(),
        );
    }

    fn finalize_verified_placement(
        &mut self,
        finished: PendingPlacement,
        actual: PixelRect,
        allow_learn: bool,
    ) {
        self.push_undo(finished.before);

        if allow_learn
            && self.settings.remember_sizes
            && finished.resizable
            && !is_portrait_work(finished.work)
            && finished.identity.stable
            && !finished.identity.primary.is_empty()
        {
            let learned = rect_to_learned_size(
                actual,
                finished.work,
                finished.identity.display_name.clone(),
                finished.mode == SnapMode::Full,
            );
            self.settings
                .learned
                .insert(finished.identity.primary.clone(), learned.clone());
            self.platform
                .on_size_learned(finished.identity.primary, learned);
        }

        if self.is_operational() {
            self.state = SnapEngineState::Idle;
        }
    }

    fn push_undo(&mut self, before: WindowSnapshot) {
        if self.history.len() >= UNDO_HISTORY_MAX {
            self.history.pop_front();
        }
        self.history.push_back(before);
    }

    /// Undoes the most recent placement whose window still passes `same_window` identity check.
    pub fn undo_last(&mut self) -> Result<(), String> {
        self.disarm_all();
        self.pending = None;
        self.apply_timer_request = None;
        if self.is_operational() {
            self.state = SnapEngineState::Idle;
        }

        while let Some(snap) = self.history.pop_back() {
            if !self.platform.same_window(&snap) {
                continue;
            }
            self.platform.restore_corners(snap.hwnd, &snap.route);

            if snap.was_maximized_or_minimized() {
                self.platform.restore_window_placement(&snap)?;
            } else {
                let mut bounds = snap.bounds;
                if let Some(mon) = self.platform.monitor_for_rect(bounds) {
                    let w = bounds.width();
                    let h = bounds.height();
                    let x = limit(bounds.left, mon.work.left, mon.work.right - w);
                    let y = limit(bounds.top, mon.work.top, mon.work.bottom - h);
                    bounds = pixel_rect_from_xywh(x, y, w, h);
                }
                self.platform.apply_bounds(&snap, bounds, false, false)?;
            }
            return Ok(());
        }

        Err("Нет действия размещения для отмены".to_string())
    }

    /// Saves the current frame & position of the last tracked eligible window as a per-app preset.
    pub fn save_preset_for_last_window(&mut self, now_unix: u64) -> Result<(String, SnapPreset), String> {
        let Some(hwnd) = self.last_window.as_ref().map(|w| w.hwnd) else {
            return Err("Нет активного окна для сохранения варианта".to_string());
        };
        self.save_preset_for_hwnd(hwnd, now_unix)
    }

    /// Saves the current frame & position of an explicit `hwnd` as a per-app preset.
    pub fn save_preset_for_hwnd(
        &mut self,
        hwnd: isize,
        now_unix: u64,
    ) -> Result<(String, SnapPreset), String> {
        if hwnd == 0 || !self.platform.is_eligible(hwnd, self.settings.snap_own_windows) {
            return Err("Нет активного окна для сохранения варианта".to_string());
        }
        let identity = self.platform.resolve_identity(hwnd);
        if identity.primary.is_empty() {
            return Err("Не удалось определить приложение выбранного окна".to_string());
        }
        if PresetStore::new(&self.settings).is_excluded(&identity) {
            return Err("Это приложение находится в списке исключений".to_string());
        }
        let Some(mon) = self.platform.monitor_for_window(hwnd) else {
            return Err("Не удалось определить монитор выбранного окна".to_string());
        };
        if is_portrait_work(mon.work) {
            return Err(
                "На вертикальном мониторе используются две половины. Сохрани вариант на горизонтальном мониторе."
                    .to_string(),
            );
        }
        let Some(frame) = self.platform.window_frame(hwnd) else {
            return Err("Не удалось прочитать положение выбранного окна".to_string());
        };
        let preset = rect_to_snap_preset(frame, mon.work, identity.display_name, now_unix);
        self.settings
            .presets
            .insert(identity.primary.clone(), preset.clone());
        Ok((identity.primary, preset))
    }

    /// Places the last tracked eligible window at the center (or its saved preset) on its monitor.
    pub fn center_last_window(&mut self, now_ms: u64) -> Result<(), String> {
        if !self.is_operational() {
            return Err("Привязка окон сейчас неактивна".to_string());
        }
        let Some(hwnd) = self.last_window.as_ref().map(|w| w.hwnd) else {
            return Err("Нет активного окна для размещения".to_string());
        };
        if !self.platform.is_eligible(hwnd, self.settings.snap_own_windows) {
            return Err("Нет активного окна для размещения".to_string());
        }
        let Some(route) = self.platform.classify_route(hwnd) else {
            return Err("Нет активного окна для размещения".to_string());
        };
        if matches!(route, TargetRoute::ElevatedExternal)
            && (!self.settings.elevated_windows || !self.platform.helper_ready())
        {
            return Err("Для окна администратора нужен подключённый помощник PrismBar".to_string());
        }
        let identity = self.platform.resolve_identity(hwnd);
        if PresetStore::new(&self.settings).is_excluded(&identity) {
            return Err("Это приложение находится в списке исключений".to_string());
        }
        let Some(snapshot) = self.platform.snapshot_window(hwnd, &route) else {
            return Err("Не удалось получить состояние окна".to_string());
        };
        let Some(mon) = self.platform.monitor_for_window(hwnd) else {
            return Err("Не удалось определить монитор окна".to_string());
        };

        // Probe min size / resizability via local snapshot or fallback defaults.
        let (min_w, min_h, border_px, resizable) = match self.platform.query_target(
            hwnd,
            &route,
            (
                mon.work.left + mon.work.width() / 2,
                mon.work.top + mon.work.height() / 2,
            ),
        ) {
            TargetQueryOutcome::Ready(p) => (p.min_w, p.min_h, p.border_px, p.resizable),
            _ => (1, 1, 1, true),
        };

        let store = PresetStore::new(&self.settings);
        let init = store.resolve_initial_session(
            &identity,
            mon.work,
            snapshot.bounds,
            min_w,
            min_h,
            resizable,
            mon.dpi,
        );

        let center_x = mon.work.left + mon.work.width() / 2;
        let center_y = mon.work.top + mon.work.height() / 2;
        let target = if init.has_saved_preset && !is_portrait_work(mon.work) {
            init.preset_rect
        } else {
            place_detailed(&PlaceInput {
                work: mon.work,
                current: snapshot.bounds,
                cursor_x: center_x,
                cursor_y: center_y,
                desired_w: init.desired_w,
                desired_h: init.desired_h,
                min_w,
                min_h,
                resizable,
                gap_px: self.settings.gap_px as i32,
                center_magnet: self.settings.center_magnet,
                dpi: mon.dpi,
                mode: init.mode,
            })
            .rect
        };

        self.disarm_all();
        self.platform.restore_corners(hwnd, &route);
        if route != TargetRoute::ElevatedExternal && self.platform.is_window_zoomed(hwnd) {
            let _ = self.platform.restore_window(&snapshot);
        }

        self.begin_placement(
            snapshot,
            target,
            mon.work,
            identity,
            init.mode,
            border_px,
            resizable,
            CENTER_SETTLE_DELAY_MS,
            now_ms,
        );
        Ok(())
    }

    /// Excludes the last tracked eligible window from Window Snap and returns `(key, display_name)`.
    pub fn exclude_last_window(&mut self) -> Result<(String, String), String> {
        let Some(summary) = self.last_window_summary() else {
            return Err("Нет последнего активного окна для исключения".to_string());
        };
        let label = if summary.display_name.trim().is_empty() {
            summary.key.clone()
        } else {
            summary.display_name.clone()
        };
        self.settings
            .exclusions
            .insert(summary.key.clone(), label.clone());
        Ok((summary.key, label))
    }

    /// Clears all automatically learned window sizes in memory.
    pub fn reset_learned(&mut self) {
        self.settings.learned.clear();
    }

    #[inline]
    fn is_operational(&self) -> bool {
        self.settings.enabled && !self.standalone_conflict
    }

    fn set_route_snap_mode(&mut self, route: &TargetRoute, mode: u8) {
        match route {
            TargetRoute::ElevatedExternal => {
                // Strictly never touch medium SNAP_MODE for elevated targets!
                if self.armed_route.helper_mode != mode {
                    self.armed_route.helper_mode = mode;
                    self.platform.set_helper_snap_mode(mode);
                }
            }
            TargetRoute::MediumExternal | TargetRoute::OwnDesktop { .. } => {
                // Strictly never touch helper snap_mode for medium/own targets!
                if self.armed_route.medium_mode != mode {
                    self.armed_route.medium_mode = mode;
                    self.platform.set_medium_snap_mode(mode);
                }
            }
        }
    }

    fn set_overlay_session_active_tracked(&mut self, active: bool) {
        if self.armed_route.overlay_active != active {
            self.armed_route.overlay_active = active;
            self.platform.set_overlay_session_active(active);
        }
    }
}

impl<P: SnapPlatform> Drop for SnapEngine<P> {
    fn drop(&mut self) {
        self.disarm_all();
    }
}

#[cfg(test)]
mod engine_scenarios {
    use super::*;
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
    use std::sync::Arc;

    use crate::window_snap::geometry::{picker_layout_widths, pixel_rect_to_snap_rect};

    const HTCAPTION: i32 = 2;
    const HTLEFT: i32 = 10;

    #[derive(Clone)]
    struct FakeWindow {
        hwnd: isize,
        pid: u32,
        tid: u32,
        create_time: u64,
        frame: PixelRect,
        min_w: i32,
        min_h: i32,
        border_px: i32,
        resizable: bool,
        hit_test: i32,
        dpi: u32,
        zoomed: bool,
        iconic: bool,
        alive: bool,
        eligible: bool,
        route: TargetRoute,
        identity: AppIdentity,
        /// Optional override simulating a delayed/clamped window on first apply.
        apply_override: Option<PixelRect>,
        restore_clears_after: u8,
        restore_calls: u8,
    }

    impl FakeWindow {
        fn standard(hwnd: isize, name: &str, exe: &str, frame: PixelRect) -> Self {
            Self {
                hwnd,
                pid: 1000 + hwnd as u32,
                tid: 2000 + hwnd as u32,
                create_time: 55_000 + hwnd as u64,
                frame,
                min_w: 320,
                min_h: 240,
                border_px: 2,
                resizable: true,
                hit_test: HTCAPTION,
                dpi: 96,
                zoomed: false,
                iconic: false,
                alive: true,
                eligible: true,
                route: TargetRoute::MediumExternal,
                identity: AppIdentity {
                    primary: format!("exe:{exe}"),
                    fallback: None,
                    display_name: name.to_string(),
                    exe_basename: exe.to_string(),
                    aumid: None,
                    stable: true,
                },
                apply_override: None,
                restore_clears_after: 1,
                restore_calls: 0,
            }
        }
    }

    struct SharedAtomics {
        medium_mode: AtomicU8,
        helper_mode: AtomicU8,
        overlay_active: AtomicBool,
    }

    impl Default for SharedAtomics {
        fn default() -> Self {
            Self {
                medium_mode: AtomicU8::new(0),
                helper_mode: AtomicU8::new(0),
                overlay_active: AtomicBool::new(false),
            }
        }
    }

    struct FakePlatform {
        cursor: (i32, i32),
        lbutton_down: bool,
        helper_ready: bool,
        windows: HashMap<isize, FakeWindow>,
        monitors: Vec<SnapMonitor>,
        atomics: Arc<SharedAtomics>,
        medium_mode_log: Vec<u8>,
        helper_mode_log: Vec<u8>,
        overlay_active_log: Vec<bool>,
        render_log: Vec<OverlayFrameSpec>,
        hide_count: usize,
        apply_calls: Vec<(isize, PixelRect, bool, bool)>,
        placement_restore_calls: Vec<(isize, PlacementDto)>,
        squared_corners: Vec<isize>,
        restored_corners: Vec<isize>,
        restore_all_corners_count: usize,
        learned_events: Vec<(String, LearnedSize)>,
        saved_preset_events: Vec<(String, SnapPreset)>,
        notices: Vec<String>,
        clock_ms: u64,
        async_elevated_queries: bool,
        next_req_id: u64,
    }

    impl FakePlatform {
        fn new_landscape() -> Self {
            let mon = SnapMonitor::new(
                1,
                PixelRect::new(0, 0, 3840, 1600),
                PixelRect::new(0, 0, 3840, 1548),
                96,
            );
            Self {
                cursor: (1920, 400),
                lbutton_down: true,
                helper_ready: true,
                windows: HashMap::new(),
                monitors: vec![mon],
                atomics: Arc::new(SharedAtomics::default()),
                medium_mode_log: Vec::new(),
                helper_mode_log: Vec::new(),
                overlay_active_log: Vec::new(),
                render_log: Vec::new(),
                hide_count: 0,
                apply_calls: Vec::new(),
                placement_restore_calls: Vec::new(),
                squared_corners: Vec::new(),
                restored_corners: Vec::new(),
                restore_all_corners_count: 0,
                learned_events: Vec::new(),
                saved_preset_events: Vec::new(),
                notices: Vec::new(),
                clock_ms: 1_000,
                async_elevated_queries: false,
                next_req_id: 1,
            }
        }

        fn add_window(&mut self, w: FakeWindow) {
            self.windows.insert(w.hwnd, w);
        }

        fn make_snapshot(w: &FakeWindow) -> WindowSnapshot {
            WindowSnapshot {
                hwnd: w.hwnd,
                pid: w.pid,
                tid: w.tid,
                create_time: w.create_time,
                bounds: w.frame,
                placement: PlacementDto {
                    show_cmd: if w.zoomed {
                        SW_SHOWMAXIMIZED_U32
                    } else if w.iconic {
                        SW_SHOWMINIMIZED_U32
                    } else {
                        1
                    },
                    normal: pixel_rect_to_snap_rect(w.frame),
                    min_pos: (0, 0),
                    max_pos: (0, 0),
                    flags: 0,
                },
                route: w.route.clone(),
                zoomed: w.zoomed,
            }
        }
    }

    impl SnapPlatform for FakePlatform {
        fn cursor_pos(&self) -> Option<(i32, i32)> {
            Some(self.cursor)
        }

        fn is_lbutton_down(&self) -> bool {
            self.lbutton_down
        }

        fn is_window_alive(&self, hwnd: isize) -> bool {
            self.windows.get(&hwnd).is_some_and(|w| w.alive)
        }

        fn window_frame(&self, hwnd: isize) -> Option<PixelRect> {
            self.windows.get(&hwnd).filter(|w| w.alive).map(|w| w.frame)
        }

        fn is_window_zoomed(&self, hwnd: isize) -> bool {
            self.windows.get(&hwnd).is_some_and(|w| w.zoomed)
        }

        fn is_window_iconic(&self, hwnd: isize) -> bool {
            self.windows.get(&hwnd).is_some_and(|w| w.iconic)
        }

        fn same_window(&self, snap: &WindowSnapshot) -> bool {
            self.windows.get(&snap.hwnd).is_some_and(|w| {
                w.alive && w.pid == snap.pid && w.tid == snap.tid && w.create_time == snap.create_time
            })
        }

        fn is_eligible(&self, hwnd: isize, allow_own_desktop: bool) -> bool {
            self.windows.get(&hwnd).is_some_and(|w| {
                if !w.alive || !w.eligible {
                    return false;
                }
                if matches!(w.route, TargetRoute::OwnDesktop { .. }) && !allow_own_desktop {
                    return false;
                }
                true
            })
        }

        fn classify_route(&self, hwnd: isize) -> Option<TargetRoute> {
            self.windows
                .get(&hwnd)
                .filter(|w| w.alive)
                .map(|w| w.route.clone())
        }

        fn resolve_identity(&self, hwnd: isize) -> AppIdentity {
            self.windows
                .get(&hwnd)
                .map(|w| w.identity.clone())
                .unwrap_or_default()
        }

        fn helper_ready(&self) -> bool {
            self.helper_ready
        }

        fn monitor_at_point(&self, x: i32, y: i32) -> Option<SnapMonitor> {
            self.monitors
                .iter()
                .find(|m| m.desk.contains(x, y))
                .or_else(|| self.monitors.first())
                .copied()
        }

        fn monitor_for_window(&self, hwnd: isize) -> Option<SnapMonitor> {
            let f = self.window_frame(hwnd)?;
            self.monitor_for_rect(f)
        }

        fn monitor_for_rect(&self, rect: PixelRect) -> Option<SnapMonitor> {
            let cx = rect.left + rect.width() / 2;
            let cy = rect.top + rect.height() / 2;
            self.monitor_at_point(cx, cy)
        }

        fn query_target(
            &mut self,
            hwnd: isize,
            route: &TargetRoute,
            _cursor_pt: (i32, i32),
        ) -> TargetQueryOutcome {
            if self.async_elevated_queries && matches!(route, TargetRoute::ElevatedExternal) {
                let id = self.next_req_id;
                self.next_req_id += 1;
                return TargetQueryOutcome::PendingAsync(id);
            }
            let Some(w) = self.windows.get(&hwnd).filter(|w| w.alive) else {
                return TargetQueryOutcome::Rejected;
            };
            TargetQueryOutcome::Ready(TargetProbe {
                snapshot: Self::make_snapshot(w),
                identity: w.identity.clone(),
                min_w: w.min_w,
                min_h: w.min_h,
                border_px: w.border_px,
                resizable: w.resizable,
                hit_test: w.hit_test,
                dpi: w.dpi,
            })
        }

        fn snapshot_window(&self, hwnd: isize, _route: &TargetRoute) -> Option<WindowSnapshot> {
            self.windows
                .get(&hwnd)
                .filter(|w| w.alive)
                .map(Self::make_snapshot)
        }

        fn measure_picker_layout(
            &mut self,
            monitor: &SnapMonitor,
            _labels: &[String; 4],
        ) -> PickerLayout {
            let w = (220.0 * monitor.scale).round() as i32;
            let action_w = (140.0 * monitor.scale).round() as i32;
            picker_layout_widths(monitor.work, &[w, w, w, action_w], monitor.scale)
        }

        fn monotonic_ms(&self) -> u64 {
            self.clock_ms
        }

        fn unix_timestamp_secs(&self) -> u64 {
            1_700_000_000
        }

        fn set_medium_snap_mode(&mut self, mode: u8) {
            self.atomics.medium_mode.store(mode, Ordering::Release);
            self.medium_mode_log.push(mode);
        }

        fn set_helper_snap_mode(&mut self, mode: u8) {
            self.atomics.helper_mode.store(mode, Ordering::Release);
            self.helper_mode_log.push(mode);
        }

        fn set_overlay_session_active(&mut self, active: bool) {
            self.atomics.overlay_active.store(active, Ordering::Release);
            self.overlay_active_log.push(active);
        }

        fn render_overlay(&mut self, spec: &OverlayFrameSpec) {
            self.render_log.push(spec.clone());
        }

        fn hide_overlay(&mut self) {
            self.hide_count += 1;
        }

        fn restore_window(&mut self, snap: &WindowSnapshot) -> bool {
            if let Some(w) = self.windows.get_mut(&snap.hwnd) {
                w.restore_calls += 1;
                if w.restore_calls >= w.restore_clears_after {
                    w.zoomed = false;
                    w.iconic = false;
                }
                return true;
            }
            false
        }

        fn apply_bounds(
            &mut self,
            snap: &WindowSnapshot,
            target: PixelRect,
            restore_if_maximized: bool,
            square_corners: bool,
        ) -> Result<(), String> {
            self.apply_calls
                .push((snap.hwnd, target, restore_if_maximized, square_corners));
            if let Some(w) = self.windows.get_mut(&snap.hwnd) {
                if restore_if_maximized {
                    w.zoomed = false;
                }
                if square_corners && !self.squared_corners.contains(&snap.hwnd) {
                    self.squared_corners.push(snap.hwnd);
                }
                w.frame = w.apply_override.take().unwrap_or(target);
            }
            Ok(())
        }

        fn restore_window_placement(&mut self, snap: &WindowSnapshot) -> Result<(), String> {
            self.placement_restore_calls
                .push((snap.hwnd, snap.placement));
            if let Some(w) = self.windows.get_mut(&snap.hwnd) {
                w.zoomed = snap.placement.show_cmd == SW_SHOWMAXIMIZED_U32;
                w.frame = snap.bounds;
            }
            Ok(())
        }

        fn square_corners(&mut self, snap: &WindowSnapshot) {
            if !self.squared_corners.contains(&snap.hwnd) {
                self.squared_corners.push(snap.hwnd);
            }
        }

        fn restore_corners(&mut self, hwnd: isize, _route: &TargetRoute) {
            self.restored_corners.push(hwnd);
            self.squared_corners.retain(|&h| h != hwnd);
        }

        fn restore_all_corners(&mut self) {
            self.restore_all_corners_count += 1;
            self.squared_corners.clear();
        }

        fn on_size_learned(&mut self, key: String, learned: LearnedSize) {
            self.learned_events.push((key, learned));
        }

        fn on_preset_saved(&mut self, key: String, preset: SnapPreset) {
            self.saved_preset_events.push((key, preset));
        }

        fn on_notice(&mut self, message: String) {
            self.notices.push(message);
        }
    }

    fn enabled_engine(plat: FakePlatform) -> SnapEngine<FakePlatform> {
        let mut eng = SnapEngine::new(plat);
        let mut cfg = WindowSnapSettings::default();
        cfg.enabled = true;
        eng.configure(cfg, false);
        eng
    }

    // Scenario 1: plain drag -> no preview, no placement
    #[test]
    fn scenario_01_plain_drag_produces_no_preview_and_no_placement() {
        let mut plat = FakePlatform::new_landscape();
        plat.add_window(FakeWindow::standard(
            10,
            "Notepad",
            "notepad.exe",
            PixelRect::new(200, 200, 1200, 900),
        ));
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(10, 100);
        assert_eq!(eng.state(), SnapEngineState::Armed);
        assert_eq!(eng.platform.atomics.medium_mode.load(Ordering::Acquire), SNAP_MODE_ARMED);
        assert!(eng.platform.render_log.is_empty());

        eng.platform.lbutton_down = false;
        eng.on_left_up(250);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        assert_eq!(eng.platform.atomics.medium_mode.load(Ordering::Acquire), SNAP_MODE_OFF);
        assert!(eng.platform.apply_calls.is_empty());
        assert!(!eng.can_undo());

        // Resize edge hit (HTLEFT) must not even arm.
        eng.platform.windows.get_mut(&10).unwrap().hit_test = HTLEFT;
        eng.platform.lbutton_down = true;
        eng.on_movesize_start(10, 300);
        assert_eq!(eng.state(), SnapEngineState::Idle);
    }

    // Scenario 2: RMB during armed drag -> enters Preview, renders overlay, sets atomics
    #[test]
    fn scenario_02_rmb_enters_preview_and_renders_only_on_change() {
        let mut plat = FakePlatform::new_landscape();
        plat.add_window(FakeWindow::standard(
            11,
            "Chrome",
            "chrome.exe",
            PixelRect::new(100, 100, 1600, 1000),
        ));
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(11, 100);
        assert_eq!(eng.state(), SnapEngineState::Armed);
        eng.on_right_down();
        assert_eq!(eng.state(), SnapEngineState::Preview);
        assert_eq!(eng.platform.atomics.medium_mode.load(Ordering::Acquire), SNAP_MODE_PREVIEW);
        assert!(eng.platform.atomics.overlay_active.load(Ordering::Acquire));
        assert_eq!(eng.platform.render_log.len(), 1);
        assert!(eng.platform.render_log[0].show_picker);

        // Stationary cursor tick MUST NOT trigger redundant DComp redraws!
        eng.on_frame_tick();
        eng.on_frame_tick();
        assert_eq!(eng.platform.render_log.len(), 1);

        // Moving cursor outside center magnet updates target and triggers redraw.
        eng.platform.cursor = (900, 700);
        eng.on_frame_tick();
        assert_eq!(eng.platform.render_log.len(), 2);

        // Theme change forces immediate repaint.
        eng.on_theme_changed(99);
        assert_eq!(eng.platform.render_log.len(), 3);
    }

    // Scenario 3: Wheel adjusts width by ±80 * scale on landscape resizable only
    #[test]
    fn scenario_03_wheel_adjusts_width_scaled_by_dpi() {
        let mut plat = FakePlatform::new_landscape();
        plat.monitors[0].dpi = 144; // 1.5x scale -> ±120px per notch
        plat.monitors[0].scale = 1.5;
        plat.add_window(FakeWindow::standard(
            12,
            "Notepad",
            "notepad.exe",
            PixelRect::new(100, 100, 1300, 900),
        ));
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(12, 100);
        eng.on_right_down();
        let w0 = eng.preview_bounds().unwrap().width();

        // Sub-notch delta accumulates without stepping until 120.
        eng.on_wheel(60);
        assert_eq!(eng.preview_bounds().unwrap().width(), w0);
        eng.on_wheel(60);
        assert_eq!(eng.preview_bounds().unwrap().width(), w0 + 120);

        // Negative notch shrinks by 120.
        eng.on_wheel(-120);
        assert_eq!(eng.preview_bounds().unwrap().width(), w0);

        // Fixed-size window ignores wheel.
        eng.disarm_all();
        eng.state = SnapEngineState::Idle;
        let mut fixed = FakeWindow::standard(13, "Calc", "calc.exe", PixelRect::new(0, 0, 500, 600));
        fixed.resizable = false;
        eng.platform.add_window(fixed);
        eng.on_movesize_start(13, 200);
        eng.on_right_down();
        assert_eq!(eng.preview_bounds().unwrap().width(), 500);
        eng.on_wheel(240);
        assert_eq!(eng.preview_bounds().unwrap().width(), 500);
    }

    // Scenario 4: Hovering HUD segment 2 («Полная высота») switches to full height
    #[test]
    fn scenario_04_hover_segment_2_switches_to_full_height() {
        let mut plat = FakePlatform::new_landscape();
        plat.add_window(FakeWindow::standard(
            14,
            "Notepad",
            "notepad.exe",
            PixelRect::new(100, 100, 1200, 800),
        ));
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(14, 100);
        eng.on_right_down();
        assert_eq!(eng.selected_segment(), Some(1)); // Partial default for Notepad
        assert_eq!(eng.preview_bounds().unwrap().height(), 1210);

        let picker = eng.picker_layout().unwrap();
        let seg2 = picker.segments[2];
        eng.platform.cursor = (seg2.left + seg2.width() / 2, seg2.top + seg2.height() / 2);
        eng.on_frame_tick();

        assert_eq!(eng.selected_segment(), Some(2));
        assert_eq!(eng.preview_bounds().unwrap().height(), 1548); // Full work height
    }

    // Scenario 5: Stable X across hovering HUD segments 1 and 2 (and across gap between them)
    #[test]
    fn scenario_05_stable_x_across_hud_segment_hover() {
        let mut plat = FakePlatform::new_landscape();
        plat.add_window(FakeWindow::standard(
            15,
            "Notepad",
            "notepad.exe",
            PixelRect::new(100, 100, 1200, 800),
        ));
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(15, 100);
        eng.on_right_down();
        let picker = eng.picker_layout().unwrap();

        // Hover left side of segment 1
        let seg1 = picker.segments[1];
        let seg2 = picker.segments[2];
        eng.platform.cursor = (seg1.left + 10, seg1.top + 10);
        eng.on_frame_tick();
        let x_seg1_left = eng.preview_bounds().unwrap().left;

        // Glide to right side of segment 1 -> X MUST stay identical!
        eng.platform.cursor = (seg1.right - 10, seg1.top + 10);
        eng.on_frame_tick();
        assert_eq!(eng.preview_bounds().unwrap().left, x_seg1_left);

        // Glide across gap between segment 1 and segment 2 -> X and Y MUST NOT jump to top edge!
        eng.platform.cursor = (seg1.right + 1, seg1.top + 10);
        eng.on_frame_tick();
        assert_eq!(eng.preview_bounds().unwrap().left, x_seg1_left);

        // Enter segment 2 -> height expands to Full, X remains strictly identical!
        eng.platform.cursor = (seg2.left + seg2.width() / 2, seg2.top + 10);
        eng.on_frame_tick();
        assert_eq!(eng.preview_bounds().unwrap().left, x_seg1_left);
        assert_eq!(eng.preview_bounds().unwrap().height(), 1548);
    }

    // Scenario 6: 2nd RMB / MMB / Esc cancels Preview cleanly back to Armed
    #[test]
    fn scenario_06_second_rmb_mmb_and_esc_cancel_preview_back_to_armed() {
        let mut plat = FakePlatform::new_landscape();
        plat.add_window(FakeWindow::standard(
            16,
            "Chrome",
            "chrome.exe",
            PixelRect::new(100, 100, 1600, 1000),
        ));
        let mut eng = enabled_engine(plat);
        eng.on_movesize_start(16, 100);

        // Cancel via 2nd RMB
        eng.on_right_down();
        assert_eq!(eng.state(), SnapEngineState::Preview);
        eng.on_right_down();
        assert_eq!(eng.state(), SnapEngineState::Armed);
        assert_eq!(eng.platform.atomics.medium_mode.load(Ordering::Acquire), SNAP_MODE_ARMED);
        assert!(!eng.platform.atomics.overlay_active.load(Ordering::Acquire));

        // Re-enter Preview, cancel via MMB
        eng.on_right_down();
        assert_eq!(eng.state(), SnapEngineState::Preview);
        eng.on_middle_down();
        assert_eq!(eng.state(), SnapEngineState::Armed);
        assert!(!eng.platform.atomics.overlay_active.load(Ordering::Acquire));

        // Re-enter Preview, cancel via Esc
        eng.on_right_down();
        assert_eq!(eng.state(), SnapEngineState::Preview);
        eng.on_esc();
        assert_eq!(eng.state(), SnapEngineState::Armed);
        assert!(!eng.platform.atomics.overlay_active.load(Ordering::Acquire));

        // Release after cancel -> Idle, zero placement!
        eng.platform.lbutton_down = false;
        eng.on_left_up(500);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        assert!(eng.platform.apply_calls.is_empty());
    }

    // Scenario 7: Release -> Placing -> SW_RESTORE retry -> retry at 250ms if err > 4 -> verified + learned
    #[test]
    fn scenario_07_release_places_retries_unmaximize_verifies_and_learns() {
        let mut plat = FakePlatform::new_landscape();
        let mut win = FakeWindow::standard(
            17,
            "Chrome",
            "chrome.exe",
            PixelRect::new(100, 100, 1800, 1000),
        );
        win.zoomed = true;
        win.restore_clears_after = 2; // requires 2 SW_RESTORE attempts
        // Simulate first SetWindowPos lagging 25px off so 250ms retry fires once!
        win.apply_override = Some(PixelRect::new(750, 25, 3130, 1573));
        plat.add_window(win);
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(17, 1000);
        eng.on_right_down();
        let expected_target = eng.preview_bounds().unwrap();

        eng.platform.lbutton_down = false;
        eng.on_left_up(1100);
        assert_eq!(eng.state(), SnapEngineState::Placing);
        assert_eq!(eng.take_apply_timer_request(), Some(SETTLE_DELAY_MS));

        // Apply attempt 1: still zoomed -> issues SW_RESTORE and reschedules 55ms
        eng.on_apply_timer(1155);
        assert_eq!(eng.take_apply_timer_request(), Some(SETTLE_DELAY_MS));
        assert!(eng.platform.apply_calls.is_empty());

        // Apply attempt 2: still zoomed until restore_calls == 2 -> clears zoomed, reschedules
        eng.on_apply_timer(1210);
        assert_eq!(eng.take_apply_timer_request(), Some(SETTLE_DELAY_MS));

        // Apply attempt 3: un-maximized -> issues SetWindowPos (override leaves >4px error!)
        eng.on_apply_timer(1265);
        assert!(eng.needs_verify_timer());
        assert_eq!(eng.platform.apply_calls.len(), 1);

        // Verify at +180ms: still >4px error, not yet 250ms -> no retry yet
        eng.on_verify_timer(1450);
        assert_eq!(eng.state(), SnapEngineState::Placing);
        assert_eq!(eng.platform.apply_calls.len(), 1);

        // Verify at +255ms: error > 4px -> re-issues SetWindowPos ONCE!
        eng.on_verify_timer(1520);
        assert_eq!(eng.platform.apply_calls.len(), 2);
        assert_eq!(eng.platform.window_frame(17), Some(expected_target));

        // Next verify tick -> error == 0 and elapsed >= 180 -> verified, undo pushed, size learned!
        eng.on_verify_timer(1555);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        assert!(!eng.needs_verify_timer());
        assert!(eng.can_undo());
        assert_eq!(eng.platform.learned_events.len(), 1);
        assert_eq!(eng.platform.learned_events[0].0, "exe:chrome.exe");
    }

    // Scenario 8: Undo restores previous bounds (and placement for maximized windows)
    #[test]
    fn scenario_08_undo_restores_previous_bounds_and_maximized_placement() {
        let mut plat = FakePlatform::new_landscape();
        let orig = PixelRect::new(150, 120, 1350, 920);
        plat.add_window(FakeWindow::standard(18, "Notepad", "notepad.exe", orig));
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(18, 100);
        eng.on_right_down();
        eng.platform.lbutton_down = false;
        eng.on_left_up(200);
        eng.on_apply_timer(255);
        eng.on_verify_timer(440);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        assert_ne!(eng.platform.window_frame(18), Some(orig));
        assert!(eng.can_undo());

        eng.undo_last().expect("undo_last");
        assert_eq!(eng.platform.window_frame(18), Some(orig));
        assert!(!eng.can_undo());
        assert!(eng.undo_last().is_err());

        // Maximized window undo uses restore_window_placement
        let mut max_win = FakeWindow::standard(19, "Code", "code.exe", PixelRect::new(0, 0, 3840, 1548));
        max_win.zoomed = true;
        max_win.restore_clears_after = 1;
        eng.platform.add_window(max_win);
        eng.platform.lbutton_down = true;
        eng.on_movesize_start(19, 600);
        eng.on_right_down();
        eng.platform.lbutton_down = false;
        eng.on_left_up(700);
        eng.on_apply_timer(755);
        eng.on_apply_timer(810);
        eng.on_verify_timer(1000);
        eng.undo_last().expect("undo maximized");
        assert_eq!(eng.platform.placement_restore_calls.len(), 1);
        assert_eq!(eng.platform.placement_restore_calls[0].0, 19);
    }

    // Scenario 9: Pause / disable / conflict clears active session & atomics
    #[test]
    fn scenario_09_pause_disable_and_conflict_clear_session_and_atomics() {
        let mut plat = FakePlatform::new_landscape();
        plat.add_window(FakeWindow::standard(
            20,
            "Chrome",
            "chrome.exe",
            PixelRect::new(100, 100, 1600, 1000),
        ));
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(20, 100);
        eng.on_right_down();
        assert_eq!(eng.state(), SnapEngineState::Preview);

        // Standalone conflict immediately disarms and transitions to Conflict.
        let cfg = eng.settings().clone();
        eng.configure(cfg.clone(), true);
        assert_eq!(eng.state(), SnapEngineState::Conflict);
        assert_eq!(eng.platform.atomics.medium_mode.load(Ordering::Acquire), SNAP_MODE_OFF);
        assert!(!eng.platform.atomics.overlay_active.load(Ordering::Acquire));

        // While in Conflict, MOVESIZESTART is ignored.
        eng.on_movesize_start(20, 200);
        assert_eq!(eng.state(), SnapEngineState::Conflict);

        // Resolving conflict returns to Idle; disabling restores all corners.
        eng.configure(cfg, false);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        eng.disable();
        assert_eq!(eng.state(), SnapEngineState::Disabled);
        assert_eq!(eng.platform.restore_all_corners_count, 1);
    }

    // Scenario 10: Portrait top/bottom exact halves + corner squaring & journal restore
    #[test]
    fn scenario_10_portrait_top_bottom_and_corner_squaring() {
        let mut plat = FakePlatform::new_landscape();
        plat.monitors[0] = SnapMonitor::new(
            2,
            PixelRect::new(0, 0, 1440, 2560),
            PixelRect::new(0, 0, 1440, 2509), // odd height: top 1254, bottom 1255
            96,
        );
        plat.cursor = (720, 300); // top half
        let mut win = FakeWindow::standard(
            21,
            "Telegram",
            "telegram.exe",
            PixelRect::new(100, 100, 1100, 900),
        );
        win.border_px = 3;
        plat.add_window(win);
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(21, 100);
        eng.on_right_down();
        assert!(!eng.platform.render_log.last().unwrap().show_picker);
        assert_eq!(eng.preview_bounds(), Some(PixelRect::new(0, 0, 1440, 1254)));

        // Move cursor to bottom half -> exact bottom half (1255px)
        eng.platform.cursor = (720, 2000);
        eng.on_frame_tick();
        assert_eq!(eng.preview_bounds(), Some(PixelRect::new(0, 1254, 1440, 2509)));

        // Commit -> tile_frame extends top seam by border_px=3 (1251..2509) & squares corners!
        eng.platform.lbutton_down = false;
        eng.on_left_up(200);
        assert!(eng.platform.squared_corners.contains(&21));
        eng.on_apply_timer(255);
        assert_eq!(
            eng.platform.apply_calls.last().unwrap().1,
            PixelRect::new(0, 1251, 1440, 2509)
        );
        eng.on_verify_timer(450);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        // Portrait placements MUST NOT learn landscape sizes.
        assert!(eng.platform.learned_events.is_empty());

        // Subsequent drag restores squared corners.
        eng.platform.lbutton_down = true;
        eng.on_movesize_start(21, 600);
        assert!(eng.platform.restored_corners.contains(&21));
        assert!(!eng.platform.squared_corners.contains(&21));
    }

    // Scenario 11: Saved preset loads on RMB & wheel adjusts live width WITHOUT overwriting preset
    #[test]
    fn scenario_11_preset_loads_and_wheel_never_overwrites_saved_preset() {
        let mut plat = FakePlatform::new_landscape();
        plat.add_window(FakeWindow::standard(
            22,
            "Claude",
            "claude.exe",
            PixelRect::new(50, 50, 1400, 900),
        ));
        let mut eng = SnapEngine::new(plat);
        let mut cfg = WindowSnapSettings::default();
        cfg.enabled = true;
        let saved = SnapPreset {
            display_name: "Claude".to_string(),
            x_bp: 2500,
            y_bp: 0,
            w_bp: 5000, // 1920px on 3840 work width
            h_bp: 10000,
            saved_at: 1234,
        };
        cfg.presets.insert("exe:claude.exe".to_string(), saved.clone());
        eng.configure(cfg, false);

        eng.on_movesize_start(22, 100);
        eng.on_right_down();
        assert_eq!(eng.selected_segment(), Some(0));
        assert_eq!(eng.preview_bounds(), Some(PixelRect::new(960, 0, 2880, 1548)));

        // Wheel adjusts live preview width (+80px) without mutating stored preset!
        eng.on_wheel(120);
        assert_eq!(eng.preview_bounds().unwrap().width(), 2000);
        assert_eq!(eng.settings().presets.get("exe:claude.exe"), Some(&saved));

        // Hover segment 1 then back to segment 0 -> reloads untouched original preset!
        let picker = eng.picker_layout().unwrap();
        let seg1 = picker.segments[1];
        let seg0 = picker.segments[0];
        eng.platform.cursor = (seg1.left + 10, seg1.top + 10);
        eng.on_frame_tick();
        assert_eq!(eng.selected_segment(), Some(1));

        eng.platform.cursor = (seg0.left + 10, seg0.top + 10);
        eng.on_frame_tick();
        assert_eq!(eng.selected_segment(), Some(0));
        assert_eq!(eng.preview_bounds(), Some(PixelRect::new(960, 0, 2880, 1548)));
    }

    // Scenario 12: Monitor hop re-initializes geometry, DPI, and HUD layout seamlessly
    #[test]
    fn scenario_12_monitor_hop_reinitializes_for_target_monitor() {
        let mut plat = FakePlatform::new_landscape();
        // Add portrait monitor on the right of the landscape monitor
        plat.monitors.push(SnapMonitor::new(
            2,
            PixelRect::new(3840, 0, 5280, 2560),
            PixelRect::new(3840, 0, 5280, 2508),
            120,
        ));
        plat.cursor = (1920, 500);
        plat.add_window(FakeWindow::standard(
            23,
            "Notepad",
            "notepad.exe",
            PixelRect::new(200, 200, 1200, 900),
        ));
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(23, 100);
        eng.on_right_down();
        assert!(eng.platform.render_log.last().unwrap().show_picker);
        assert_eq!(eng.platform.render_log.last().unwrap().monitor.hmonitor, 1);

        // Drag cursor onto portrait monitor 2 (upper half)
        eng.platform.cursor = (4500, 400);
        eng.on_frame_tick();
        let last = eng.platform.render_log.last().unwrap();
        assert_eq!(last.monitor.hmonitor, 2);
        assert!(!last.show_picker);
        assert_eq!(last.target_rect, PixelRect::new(3840, 0, 5280, 1254));
        assert!(last.discrete_jump);

        // Hop back onto landscape monitor 1
        eng.platform.cursor = (1920, 600);
        eng.on_frame_tick();
        let last2 = eng.platform.render_log.last().unwrap();
        assert_eq!(last2.monitor.hmonitor, 1);
        assert!(last2.show_picker);
    }

    // Scenario 13: Elevated route NEVER touches medium SNAP_MODE; unavailable helper skips arming
    #[test]
    fn scenario_13_elevated_route_isolated_from_medium_snap_mode() {
        let mut plat = FakePlatform::new_landscape();
        let mut elev = FakeWindow::standard(
            24,
            "Task Manager",
            "taskmgr.exe",
            PixelRect::new(200, 200, 1400, 1000),
        );
        elev.route = TargetRoute::ElevatedExternal;
        plat.add_window(elev);

        // When helper is unavailable, elevated drag MUST NOT arm!
        plat.helper_ready = false;
        let mut eng = enabled_engine(plat);
        eng.on_movesize_start(24, 100);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        assert!(eng.platform.medium_mode_log.is_empty());
        assert!(eng.platform.helper_mode_log.is_empty());

        // When helper IS ready (testing async elevated query completion too!):
        eng.platform.helper_ready = true;
        eng.platform.async_elevated_queries = true;
        eng.on_movesize_start(24, 200);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        assert!(eng.needs_safety_timer());

        let w = eng.platform.windows.get(&24).unwrap();
        let probe = TargetProbe {
            snapshot: FakePlatform::make_snapshot(w),
            identity: w.identity.clone(),
            min_w: w.min_w,
            min_h: w.min_h,
            border_px: w.border_px,
            resizable: w.resizable,
            hit_test: w.hit_test,
            dpi: w.dpi,
        };
        eng.on_elevated_query_complete(1, 24, Some(probe));
        assert_eq!(eng.state(), SnapEngineState::Armed);
        assert_eq!(eng.platform.helper_mode_log, vec![SNAP_MODE_ARMED]);
        assert!(eng.platform.medium_mode_log.is_empty());

        // RMB -> Preview updates helper mode ONLY
        eng.on_right_down();
        assert_eq!(eng.state(), SnapEngineState::Preview);
        assert_eq!(eng.platform.helper_mode_log, vec![SNAP_MODE_ARMED, SNAP_MODE_PREVIEW]);
        assert!(eng.platform.medium_mode_log.is_empty());

        // Release -> disarms helper mode ONLY
        eng.platform.lbutton_down = false;
        eng.on_left_up(300);
        assert_eq!(
            eng.platform.helper_mode_log,
            vec![SNAP_MODE_ARMED, SNAP_MODE_PREVIEW, SNAP_MODE_OFF]
        );
        assert!(eng.platform.medium_mode_log.is_empty());
        assert_eq!(eng.platform.atomics.medium_mode.load(Ordering::Acquire), SNAP_MODE_OFF);
    }

    // Scenario 14: Drop / RaiiArm clears atomics on early exit AND panic unwind
    #[test]
    fn scenario_14_raii_arm_and_engine_drop_clear_atomics_on_panic_and_early_exit() {
        // Test RaiiArm on panic unwind
        let flag = Arc::new(AtomicU8::new(SNAP_MODE_PREVIEW));
        let flag_clone = Arc::clone(&flag);
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _guard = RaiiArm::new(move || {
                flag_clone.store(SNAP_MODE_OFF, Ordering::Release);
            });
            panic!("simulated failure while armed");
        }));
        assert!(res.is_err());
        assert_eq!(flag.load(Ordering::Acquire), SNAP_MODE_OFF);

        // Test SnapEngine Drop while in Preview (medium route) on panic unwind
        let mut plat = FakePlatform::new_landscape();
        let atomics = Arc::clone(&plat.atomics);
        plat.add_window(FakeWindow::standard(
            25,
            "Chrome",
            "chrome.exe",
            PixelRect::new(100, 100, 1600, 1000),
        ));
        let res2 = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let mut eng = enabled_engine(plat);
            eng.on_movesize_start(25, 100);
            eng.on_right_down();
            assert_eq!(eng.state(), SnapEngineState::Preview);
            assert_eq!(eng.platform.atomics.medium_mode.load(Ordering::Acquire), SNAP_MODE_PREVIEW);
            assert!(eng.platform.atomics.overlay_active.load(Ordering::Acquire));
            panic!("simulated unwind during preview");
        }));
        assert!(res2.is_err());
        assert_eq!(atomics.medium_mode.load(Ordering::Acquire), SNAP_MODE_OFF);
        assert_eq!(atomics.helper_mode.load(Ordering::Acquire), SNAP_MODE_OFF);
        assert!(!atomics.overlay_active.load(Ordering::Acquire));
    }

    // Bonus Scenario 15: Last-window tracking + quick actions (save preset, center, exclude, reset learned)
    #[test]
    fn scenario_15_last_window_tracking_and_quick_actions() {
        let mut plat = FakePlatform::new_landscape();
        plat.add_window(FakeWindow::standard(
            30,
            "Obsidian",
            "obsidian.exe",
            PixelRect::new(400, 100, 2400, 1300),
        ));
        let mut eng = enabled_engine(plat);

        eng.on_foreground_changed(30);
        let summary = eng.last_window_summary().expect("tracked last window");
        assert_eq!(summary.key, "exe:obsidian.exe");
        assert_eq!(summary.display_name, "Obsidian");

        let (key, preset) = eng.save_preset_for_last_window(1700000000).expect("save preset");
        assert_eq!(key, "exe:obsidian.exe");
        assert_eq!(preset.display_name, "Obsidian");
        assert!(eng.settings().presets.contains_key("exe:obsidian.exe"));

        eng.center_last_window(500).expect("center last");
        assert_eq!(eng.state(), SnapEngineState::Placing);
        assert_eq!(eng.take_apply_timer_request(), Some(CENTER_SETTLE_DELAY_MS));
        eng.on_apply_timer(580);
        eng.on_verify_timer(770);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        assert!(eng.can_undo());

        let (excl_key, excl_name) = eng.exclude_last_window().expect("exclude last");
        assert_eq!(excl_key, "exe:obsidian.exe");
        assert_eq!(excl_name, "Obsidian");
        assert!(eng.settings().exclusions.contains_key("exe:obsidian.exe"));

        eng.reset_learned();
        assert!(eng.settings().learned.is_empty());
    }

    // Bonus Scenario 16: Safety timer (250ms) disarms if VK_LBUTTON released or window destroyed
    #[test]
    fn scenario_16_safety_timer_disarms_on_missed_lbutton_up_or_destroyed_window() {
        let mut plat = FakePlatform::new_landscape();
        plat.add_window(FakeWindow::standard(
            31,
            "Notepad",
            "notepad.exe",
            PixelRect::new(200, 200, 1200, 900),
        ));
        let mut eng = enabled_engine(plat);

        // Destroyed window mid-preview -> disarms cleanly back to Idle without placement
        eng.on_movesize_start(31, 100);
        eng.on_right_down();
        assert_eq!(eng.state(), SnapEngineState::Preview);
        assert!(eng.needs_safety_timer());
        eng.platform.windows.get_mut(&31).unwrap().alive = false;
        eng.on_safety_timer(350);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        assert_eq!(eng.platform.atomics.medium_mode.load(Ordering::Acquire), SNAP_MODE_OFF);
        assert!(!eng.platform.atomics.overlay_active.load(Ordering::Acquire));
        assert!(eng.platform.apply_calls.is_empty());

        // Missed LBUTTONUP while Armed -> safety timer disarms cleanly to Idle
        eng.platform.windows.get_mut(&31).unwrap().alive = true;
        eng.platform.lbutton_down = true;
        eng.on_movesize_start(31, 500);
        assert_eq!(eng.state(), SnapEngineState::Armed);
        eng.platform.lbutton_down = false;
        eng.on_safety_timer(750);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        assert_eq!(eng.platform.atomics.medium_mode.load(Ordering::Acquire), SNAP_MODE_OFF);
    }

    // Bonus Scenario 17: Unstable temp-dir executable is snapped & undoable, NEVER learned
    #[test]
    fn scenario_17_unstable_temp_identity_is_never_learned() {
        let mut plat = FakePlatform::new_landscape();
        let mut temp_win = FakeWindow::standard(
            32,
            "Installer",
            "setup.exe",
            PixelRect::new(200, 200, 1200, 900),
        );
        temp_win.identity.stable = false;
        plat.add_window(temp_win);
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(32, 100);
        eng.on_right_down();
        eng.platform.lbutton_down = false;
        eng.on_left_up(200);
        eng.on_apply_timer(255);
        eng.on_verify_timer(440);
        assert_eq!(eng.state(), SnapEngineState::Idle);
        assert!(eng.can_undo());
        assert!(eng.platform.learned_events.is_empty());
        assert!(eng.settings().learned.is_empty());
    }

    // Scenario 18: Hovering HUD segment 3 (`Запомнить`/`Обновить`) freezes drag.target;
    // releasing LMB on segment 3 snaps window AND saves canonical SnapPreset!
    #[test]
    fn scenario_18_hover_segment_3_freezes_target_and_release_snaps_and_saves_preset() {
        let mut plat = FakePlatform::new_landscape();
        plat.cursor = (900, 774); // off-center horizontally, middle vertically (outside top 16% band)
        plat.add_window(FakeWindow::standard(
            33,
            "Telegram",
            "telegram.exe",
            PixelRect::new(200, 200, 1400, 1000),
        ));
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(33, 100);
        eng.on_right_down();
        assert_eq!(eng.state(), SnapEngineState::Preview);
        assert_eq!(eng.platform.render_log.last().unwrap().picker_labels[3], "Запомнить");
        assert!(!eng.platform.render_log.last().unwrap().hovered_action_segment);

        // Adjust width with wheel (+2 notches = +160px) at positioned location (900, 774).
        eng.on_wheel(240);
        let positioned_target = eng.preview_bounds().unwrap();
        assert_eq!(positioned_target.top, (1548 - 1210) / 2); // vertically centered, NOT top edge!

        // Hover segment 3 (`Запомнить`, y = 12..56 inside top 16% edge-snap band!)
        let picker = eng.picker_layout().unwrap();
        let seg3 = picker.segments[3];
        eng.platform.cursor = (seg3.left + seg3.width() / 2, seg3.top + seg3.height() / 2);
        eng.on_frame_tick();

        // Target MUST stay frozen at positioned_target (zero jump to top edge or seg3 X)!
        assert_eq!(eng.preview_bounds(), Some(positioned_target));
        assert!(eng.platform.render_log.last().unwrap().hovered_action_segment);

        // Moving inside segment 3 keeps target frozen.
        eng.platform.cursor = (seg3.right - 4, seg3.top + 4);
        eng.on_frame_tick();
        assert_eq!(eng.preview_bounds(), Some(positioned_target));

        // Moving away from pill resumes live cursor tracking cleanly.
        eng.platform.cursor = (2800, 774);
        eng.on_frame_tick();
        let moved_target = eng.preview_bounds().unwrap();
        assert_ne!(moved_target.left, positioned_target.left);
        assert!(!eng.platform.render_log.last().unwrap().hovered_action_segment);

        // Hover segment 3 again -> freezes moved_target, then release LMB -> snaps & saves!
        eng.platform.cursor = (seg3.left + seg3.width() / 2, seg3.top + seg3.height() / 2);
        eng.on_frame_tick();
        assert_eq!(eng.preview_bounds(), Some(moved_target));
        assert!(eng.platform.render_log.last().unwrap().hovered_action_segment);

        eng.platform.lbutton_down = false;
        eng.on_left_up(250);
        assert_eq!(eng.state(), SnapEngineState::Placing);
        assert_eq!(eng.platform.saved_preset_events.len(), 1);
        let (saved_key, saved_preset) = &eng.platform.saved_preset_events[0];
        assert_eq!(saved_key, "exe:telegram.exe");
        assert_eq!(saved_preset.display_name, "Telegram");
        assert_eq!(
            crate::window_snap::geometry::snap_preset_to_rect(saved_preset, eng.platform.monitors[0].work),
            moved_target
        );
        assert_eq!(eng.settings().presets.get("exe:telegram.exe"), Some(saved_preset));

        // Complete placement -> window snapped to the exact saved target!
        eng.on_apply_timer(305);
        assert_eq!(eng.platform.apply_calls.last().unwrap().1, moved_target);
        eng.on_verify_timer(500);
        assert_eq!(eng.state(), SnapEngineState::Idle);

        // Next drag shows `Мой вариант · Telegram` on segment 0 and `Обновить` on segment 3!
        eng.platform.lbutton_down = true;
        eng.platform.cursor = (1920, 600);
        eng.on_movesize_start(33, 600);
        eng.on_right_down();
        let spec = eng.platform.render_log.last().unwrap();
        assert_eq!(spec.picker_labels[0], "Мой вариант · Telegram");
        assert_eq!(spec.picker_labels[3], "Обновить");
        assert_eq!(eng.selected_segment(), Some(0));
    }

    // Scenario 19: `S` hotkey (`SnapSavePreset`) saves live, updates segment 0 to `Мой вариант · <App>`,
    // and flashes `Сохранено` on segment 3 for ~900ms before returning to `Обновить`!
    #[test]
    fn scenario_19_save_preset_hotkey_saves_live_updates_segment_0_and_flashes_saved() {
        let mut plat = FakePlatform::new_landscape();
        plat.cursor = (1100, 774);
        plat.clock_ms = 5_000;
        plat.add_window(FakeWindow::standard(
            34,
            "Notion",
            "notion.exe",
            PixelRect::new(150, 150, 1350, 950),
        ));
        let mut eng = enabled_engine(plat);

        eng.on_movesize_start(34, 100);
        eng.on_right_down();
        eng.on_wheel(120); // +80px width
        let target_before_s = eng.preview_bounds().unwrap();
        assert_eq!(eng.platform.render_log.last().unwrap().picker_labels[0], "Notion");
        assert_eq!(eng.platform.render_log.last().unwrap().picker_labels[3], "Запомнить");
        assert!(!eng.platform.render_log.last().unwrap().save_flash_active);

        // Press `S` without moving mouse -> saves immediately, updates segment 0 live, flashes `Сохранено`!
        eng.on_save_preset();
        assert_eq!(eng.state(), SnapEngineState::Preview);
        assert_eq!(eng.preview_bounds(), Some(target_before_s));
        assert_eq!(eng.selected_segment(), Some(0));
        assert_eq!(eng.platform.saved_preset_events.len(), 1);
        assert_eq!(eng.platform.saved_preset_events[0].0, "exe:notion.exe");
        assert_eq!(
            crate::window_snap::geometry::snap_preset_to_rect(
                &eng.platform.saved_preset_events[0].1,
                eng.platform.monitors[0].work,
            ),
            target_before_s
        );
        let flash_spec = eng.platform.render_log.last().unwrap();
        assert_eq!(flash_spec.picker_labels[0], "Мой вариант · Notion");
        assert_eq!(flash_spec.picker_labels[3], "Сохранено");
        assert!(flash_spec.save_flash_active);

        // At +500ms (< 900ms): still flashing `Сохранено`.
        eng.platform.clock_ms = 5_500;
        eng.on_frame_tick();
        let mid_spec = eng.platform.render_log.last().unwrap();
        assert_eq!(mid_spec.picker_labels[3], "Сохранено");
        assert!(mid_spec.save_flash_active);

        // At +900ms: flash expires cleanly -> segment 3 returns to `Обновить`!
        let renders_before_expire = eng.platform.render_log.len();
        eng.platform.clock_ms = 5_900;
        eng.on_frame_tick();
        assert_eq!(eng.platform.render_log.len(), renders_before_expire + 1);
        let post_spec = eng.platform.render_log.last().unwrap();
        assert_eq!(post_spec.picker_labels[0], "Мой вариант · Notion");
        assert_eq!(post_spec.picker_labels[3], "Обновить");
        assert!(!post_spec.save_flash_active);
    }

    // Scenario 20: User manually enlarges an app that already has an older preset, enters Preview
    // (without wheel/segment tuning), saves via `S` or segment 3, and releases LMB -> window keeps
    // its NEW enlarged bounds and overwrites the old preset (never snaps back to the old size!).
    #[test]
    fn scenario_20_save_after_manual_resize_preserves_and_saves_new_enlarged_bounds() {
        let mut plat = FakePlatform::new_landscape();
        let enlarged = PixelRect::new(140, 40, 2940, 1480);
        plat.cursor = (1500, 60);
        plat.clock_ms = 8_000;
        plat.add_window(FakeWindow::standard(35, "Chrome", "chrome.exe", enlarged));
        let mut eng = enabled_engine(plat);

        // Pre-existing SMALLER saved preset for Chrome.
        let old_rect = PixelRect::new(1000, 150, 2200, 1200);
        let old_preset = rect_to_snap_preset(old_rect, eng.platform.monitors[0].work, "Chrome".into(), 100);
        let mut cfg = eng.settings().clone();
        cfg.presets.insert("exe:chrome.exe".to_string(), old_preset);
        eng.configure(cfg, false);

        // Enter Preview and press `S` without tuning wheel -> must save & keep `enlarged`, NOT `old_rect`!
        eng.on_movesize_start(35, 100);
        eng.on_right_down();
        assert_eq!(eng.preview_bounds(), Some(old_rect)); // initial preview shows old preset
        eng.on_save_preset();
        assert_eq!(eng.preview_bounds(), Some(enlarged));
        assert_eq!(eng.platform.render_log.last().unwrap().picker_labels[3], "Сохранено");

        eng.platform.lbutton_down = false;
        eng.on_left_up(250);
        eng.on_apply_timer(305);
        assert_eq!(eng.platform.apply_calls.last().unwrap().1, enlarged);
        let saved = eng.settings().presets.get("exe:chrome.exe").expect("updated preset");
        let saved_rect = crate::window_snap::geometry::snap_preset_to_rect(saved, eng.platform.monitors[0].work);
        assert!((saved_rect.width() - enlarged.width()).abs() <= 2);
        assert!((saved_rect.height() - enlarged.height()).abs() <= 2);
    }
}
