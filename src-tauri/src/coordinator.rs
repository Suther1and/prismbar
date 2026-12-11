use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

/// Minimum delay in milliseconds after a focus-loss or click-outside dismissal
/// before the same trigger can re-open the surface (prevents double-toggle).
pub const REOPEN_DEBOUNCE_MS: u64 = 180;

/// Grace window in milliseconds after an outside click or focus-loss dismisses Start
/// during which clicking the matching chrome toggle (Settings gear, Style Studio, etc.)
/// suppresses re-open instead of flashing back open (`#91`).
pub const SURFACE_TOGGLE_DISMISS_GRACE_MS: u64 = 450;

/// Grace window in milliseconds immediately after opening Start during which
/// transient WebView2/Win-key `Focused(false)` jitter does not dismiss Start.
pub const START_OPEN_FOCUS_GRACE_MS: u64 = 200;

/// Grace window in milliseconds immediately after opening an interactive click flyout
/// during which transient WebView2 `Focused(false)` jitter does not dismiss the flyout.
pub const FLYOUT_OPEN_FOCUS_GRACE_MS: u64 = 160;

/// Non-clipped logical shadow root padding for Start, Flyout, and OSD transparent WebView2 windows (AD-1 / AD-13).
pub const START_ROOT_PAD_LOGICAL: f64 = 24.0;
pub const FLYOUT_ROOT_PAD_LOGICAL: f64 = 16.0;
pub const OSD_ROOT_PAD_LOGICAL: f64 = 16.0;
pub const OSD_CAPSULE_WIDTH_LOGICAL: f64 = 248.0;
pub const OSD_CAPSULE_HEIGHT_LOGICAL: f64 = 48.0;
pub const OSD_WINDOW_WIDTH_LOGICAL: f64 = OSD_CAPSULE_WIDTH_LOGICAL + OSD_ROOT_PAD_LOGICAL * 2.0;
pub const OSD_WINDOW_HEIGHT_LOGICAL: f64 = OSD_CAPSULE_HEIGHT_LOGICAL + OSD_ROOT_PAD_LOGICAL * 2.0;
pub const OSD_MEDIA_CAPSULE_WIDTH_LOGICAL: f64 = 288.0;
pub const OSD_MEDIA_CAPSULE_HEIGHT_LOGICAL: f64 = 56.0;
pub const OSD_MEDIA_WINDOW_WIDTH_LOGICAL: f64 =
    OSD_MEDIA_CAPSULE_WIDTH_LOGICAL + OSD_ROOT_PAD_LOGICAL * 2.0;
pub const OSD_MEDIA_WINDOW_HEIGHT_LOGICAL: f64 =
    OSD_MEDIA_CAPSULE_HEIGHT_LOGICAL + OSD_ROOT_PAD_LOGICAL * 2.0;
pub const OSD_AUTO_HIDE_STANDARD_MS: u64 = 1400;
pub const OSD_AUTO_HIDE_MEDIA_MS: u64 = 1800;
pub const OSD_SCREEN_MARGIN_LOGICAL: f64 = 12.0;

/// Win32 `WS_CAPTION` (`WS_BORDER | WS_DLGFRAME`) bitmask.
pub const WS_CAPTION_FLAG: u32 = 0x00C0_0000;
/// Win32 `WS_THICKFRAME` bitmask.
pub const WS_THICKFRAME_FLAG: u32 = 0x0004_0000;

/// Logical reserved AppBar heights (AD-2 & AD-8 §4): 58px taskbar + 9px bottom gap in Dock mode (67px), 58px in Edge mode.
pub const DOCK_APPBAR_LOGICAL_HEIGHT: i32 = 67;
pub const EDGE_APPBAR_LOGICAL_HEIGHT: i32 = 58;

/// Minimum logical dimensions for resizable frameless desktop windows (`explorer`, `task_manager`, `AD-9` §3).
pub const DESKTOP_WINDOW_MIN_WIDTH_LOGICAL: f64 = 780.0;
pub const DESKTOP_WINDOW_MIN_HEIGHT_LOGICAL: f64 = 520.0;
/// Borderless hit-test geometry constants (`AD-9` §3).
pub const BORDERLESS_RESIZE_EDGE_PX: i32 = 6;
pub const BORDERLESS_RESIZE_CORNER_PX: i32 = 10;

/// Canonical 10 pre-warmed WebView2 window labels (`AD-9` §1 + standalone `settings`).
pub const SHELL_WINDOW_LABELS: &[&str] = &[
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
pub const DESKTOP_WINDOW_LABELS: &[&str] = &["explorer", "task_manager", "settings"];
pub const SCREENSHOT_EDITOR_LABEL: &str = "screenshot_editor";
pub const SETTINGS_WINDOW_LABEL: &str = "settings";
pub const SECONDARY_EXPLORER_WINDOW_LABELS: &[&str] = &[
    "explorer-2",
    "explorer-3",
    "explorer-4",
    "explorer-5",
    "explorer-6",
    "explorer-7",
    "explorer-8",
];
pub const OVERLAY_WINDOW_LABELS: &[&str] = &["alttab", "osd", "clipboard"];

pub fn is_explorer_window_label(label: &str) -> bool {
    let trimmed = label.trim();
    trimmed == "explorer" || SECONDARY_EXPLORER_WINDOW_LABELS.contains(&trimmed)
}

pub fn is_secondary_explorer_window_label(label: &str) -> bool {
    SECONDARY_EXPLORER_WINDOW_LABELS.contains(&label.trim())
}

pub fn is_desktop_window_label(label: &str) -> bool {
    let trimmed = label.trim();
    DESKTOP_WINDOW_LABELS.contains(&trimmed)
        || SECONDARY_EXPLORER_WINDOW_LABELS.contains(&trimmed)
        || trimmed == SCREENSHOT_EDITOR_LABEL
        || trimmed == SETTINGS_WINDOW_LABEL
}

pub fn is_overlay_window_label(label: &str) -> bool {
    OVERLAY_WINDOW_LABELS.contains(&label.trim())
}

pub fn is_managed_shell_window_label(label: &str) -> bool {
    is_desktop_window_label(label) || is_overlay_window_label(label)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResizeEdge {
    N,
    S,
    E,
    W,
    #[serde(alias = "nw")]
    Nw,
    #[serde(alias = "ne")]
    Ne,
    #[serde(alias = "sw")]
    Sw,
    #[serde(alias = "se")]
    Se,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorWorkArea {
    pub id: String,
    pub is_primary: bool,
    pub monitor_rect: PixelRect,
    pub work_area: PixelRect,
    pub dpi: u32,
}

impl MonitorWorkArea {
    /// Returns this monitor's usable work area (`work_area` if non-empty, else `monitor_rect`).
    pub fn own_effective_work_area(&self) -> Option<PixelRect> {
        if self.work_area.width() > 0 && self.work_area.height() > 0 {
            Some(self.work_area)
        } else if self.monitor_rect.width() > 0 && self.monitor_rect.height() > 0 {
            Some(self.monitor_rect)
        } else {
            None
        }
    }

    /// Returns this monitor's effective work area, falling back to `1920 x fallback_height`.
    pub fn effective_work_area(&self, fallback_height: i32) -> PixelRect {
        self.own_effective_work_area()
            .unwrap_or_else(|| PixelRect::new(0, 0, 1920, fallback_height))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedWindowBounds {
    pub monitor_id: String,
    pub rect_px: PixelRect,
    pub effective_scale: f64,
    pub maximized: bool,
    pub fell_back_to_primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellWindowState {
    pub label: String,
    pub visible: bool,
    pub maximized: bool,
    pub always_on_top: bool,
    pub idle_suspended: bool,
}

/// Computes the next physical pixel rectangle during custom borderless frameless resizing
/// (`AD-9` §3) without `WS_THICKFRAME`, enforcing minimum logical size `(780, 520) * effective_scale`
/// and anchoring opposite edges cleanly when hitting minimum dimensions.
pub fn compute_frameless_resize_rect(
    start_rect: PixelRect,
    start_cursor: (i32, i32),
    cur_cursor: (i32, i32),
    edge: ResizeEdge,
    effective_scale: f64,
    work_area_clamp: Option<PixelRect>,
) -> PixelRect {
    let sf = if effective_scale.is_finite() && effective_scale > 0.0 {
        effective_scale.clamp(0.5, 4.5)
    } else {
        1.0
    };
    let mut min_w = (DESKTOP_WINDOW_MIN_WIDTH_LOGICAL * sf).round() as i32;
    let mut min_h = (DESKTOP_WINDOW_MIN_HEIGHT_LOGICAL * sf).round() as i32;
    if let Some(wa) = work_area_clamp {
        if wa.width() > 0 {
            min_w = min_w.min(wa.width());
        }
        if wa.height() > 0 {
            min_h = min_h.min(wa.height());
        }
    }
    min_w = min_w.max(320);
    min_h = min_h.max(240);

    let dx = cur_cursor.0.saturating_sub(start_cursor.0);
    let dy = cur_cursor.1.saturating_sub(start_cursor.1);

    let mut left = start_rect.left;
    let mut top = start_rect.top;
    let mut right = start_rect.right;
    let mut bottom = start_rect.bottom;

    let moves_west = matches!(edge, ResizeEdge::W | ResizeEdge::Nw | ResizeEdge::Sw);
    let moves_east = matches!(edge, ResizeEdge::E | ResizeEdge::Ne | ResizeEdge::Se);
    let moves_north = matches!(edge, ResizeEdge::N | ResizeEdge::Nw | ResizeEdge::Ne);
    let moves_south = matches!(edge, ResizeEdge::S | ResizeEdge::Sw | ResizeEdge::Se);

    if moves_west {
        let max_left = right.saturating_sub(min_w);
        left = start_rect.left.saturating_add(dx).min(max_left);
        if let Some(wa) = work_area_clamp {
            left = left.max(wa.left);
        }
    }
    if moves_east {
        let min_right = left.saturating_add(min_w);
        right = start_rect.right.saturating_add(dx).max(min_right);
        if let Some(wa) = work_area_clamp {
            right = right.min(wa.right);
        }
    }
    if moves_north {
        let max_top = bottom.saturating_sub(min_h);
        top = start_rect.top.saturating_add(dy).min(max_top);
        if let Some(wa) = work_area_clamp {
            top = top.max(wa.top);
        }
    }
    if moves_south {
        let min_bottom = top.saturating_add(min_h);
        bottom = start_rect.bottom.saturating_add(dy).max(min_bottom);
        if let Some(wa) = work_area_clamp {
            bottom = bottom.min(wa.bottom);
        }
    }

    // Final invariant guarantee in case start_rect itself was smaller than min_w/min_h
    if right - left < min_w {
        if moves_west {
            left = right.saturating_sub(min_w);
        } else {
            right = left.saturating_add(min_w);
        }
    }
    if bottom - top < min_h {
        if moves_north {
            top = bottom.saturating_sub(min_h);
        } else {
            bottom = top.saturating_add(min_h);
        }
    }

    PixelRect::new(left, top, right, bottom)
}

/// Resolves physical pixel bounds for a frameless desktop window (`explorer` / `task_manager`)
/// across multi-monitor setups and `effective_scale = (dpi / 96.0) * text_scale_factor` (`AD-9` §5),
/// falling back safely centered inside the primary monitor work area if the saved monitor was
/// disconnected or if scaled dimensions exceed the active display.
pub fn resolve_desktop_window_bounds(
    saved: Option<&crate::config::SavedWindowBounds>,
    default_logical_size: (f64, f64),
    monitors: &[MonitorWorkArea],
    text_scale_factor: f64,
) -> ResolvedWindowBounds {
    let fallback_mon = MonitorWorkArea {
        id: "primary".to_string(),
        is_primary: true,
        monitor_rect: PixelRect::new(0, 0, 1920, 1080),
        work_area: PixelRect::new(0, 0, 1920, 1016),
        dpi: 96,
    };

    let primary = monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .unwrap_or(&fallback_mon);

    let (target_mon, fell_back_to_primary) = match saved {
        Some(sb) if !sb.monitor_id.trim().is_empty() => {
            if let Some(found) = monitors
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(sb.monitor_id.trim()))
            {
                (found, false)
            } else {
                (primary, true)
            }
        }
        _ => (primary, false),
    };

    let wa = target_mon
        .own_effective_work_area()
        .unwrap_or(fallback_mon.work_area);

    let sf = compute_effective_scale(target_mon.dpi, text_scale_factor);
    let max_w_px = wa.width().max(320);
    let max_h_px = wa.height().max(240);

    if let Some(sb) = saved {
        if sb.maximized {
            return ResolvedWindowBounds {
                monitor_id: target_mon.id.clone(),
                rect_px: wa,
                effective_scale: sf,
                maximized: true,
                fell_back_to_primary,
            };
        }
    }

    let raw_w_log = saved
        .map(|s| s.width_logical)
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(default_logical_size.0)
        .max(DESKTOP_WINDOW_MIN_WIDTH_LOGICAL);
    let raw_h_log = saved
        .map(|s| s.height_logical)
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(default_logical_size.1)
        .max(DESKTOP_WINDOW_MIN_HEIGHT_LOGICAL);

    let min_w_px = ((DESKTOP_WINDOW_MIN_WIDTH_LOGICAL * sf).round() as i32).min(max_w_px);
    let min_h_px = ((DESKTOP_WINDOW_MIN_HEIGHT_LOGICAL * sf).round() as i32).min(max_h_px);

    let width_px = ((raw_w_log * sf).round() as i32).clamp(min_w_px, max_w_px);
    let height_px = ((raw_h_log * sf).round() as i32).clamp(min_h_px, max_h_px);

    let (left, top) = match saved {
        Some(sb) if !fell_back_to_primary => {
            let off_x = if sb.offset_x_logical.is_finite() {
                (sb.offset_x_logical * sf).round() as i32
            } else {
                (wa.width() - width_px) / 2
            };
            let off_y = if sb.offset_y_logical.is_finite() {
                (sb.offset_y_logical * sf).round() as i32
            } else {
                (wa.height() - height_px) / 2
            };
            let raw_left = wa.left.saturating_add(off_x);
            let raw_top = wa.top.saturating_add(off_y);
            let clamped_left = raw_left.clamp(wa.left, wa.right.saturating_sub(width_px));
            let clamped_top = raw_top.clamp(wa.top, wa.bottom.saturating_sub(height_px));
            (clamped_left, clamped_top)
        }
        _ => (
            wa.left + (wa.width() - width_px) / 2,
            wa.top + (wa.height() - height_px) / 2,
        ),
    };

    ResolvedWindowBounds {
        monitor_id: target_mon.id.clone(),
        rect_px: PixelRect::new(left, top, left + width_px, top + height_px),
        effective_scale: sf,
        maximized: false,
        fell_back_to_primary,
    }
}

/// Converts a physical desktop window rect on `monitor` into monitor-relative logical
/// `SavedWindowBounds` suitable for atomic `config.json` persistence (`AD-9` §5).
pub fn capture_saved_window_bounds(
    rect_px: PixelRect,
    monitor: &MonitorWorkArea,
    text_scale_factor: f64,
    maximized: bool,
    always_on_top: bool,
) -> crate::config::SavedWindowBounds {
    let sf = compute_effective_scale(monitor.dpi, text_scale_factor).max(0.5);
    let wa = monitor.effective_work_area(1080);
    let offset_x_logical = ((rect_px.left - wa.left) as f64 / sf).round();
    let offset_y_logical = ((rect_px.top - wa.top) as f64 / sf).round();
    let width_logical = ((rect_px.width() as f64) / sf)
        .round()
        .max(DESKTOP_WINDOW_MIN_WIDTH_LOGICAL);
    let height_logical = ((rect_px.height() as f64) / sf)
        .round()
        .max(DESKTOP_WINDOW_MIN_HEIGHT_LOGICAL);
    crate::config::SavedWindowBounds {
        monitor_id: monitor.id.clone(),
        offset_x_logical,
        offset_y_logical,
        width_logical,
        height_logical,
        maximized,
        always_on_top,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlyoutKind {
    Preview,
    Tray,
    #[serde(alias = "quick")]
    Sound,
    Calendar,
    Weather,
    Battery,
    Network,
    Telemetry,
    #[serde(alias = "ctx_app")]
    ContextApp,
    #[serde(alias = "ctx_taskbar")]
    ContextBar,
    #[serde(alias = "ctx_start")]
    ContextStart,
}

impl FlyoutKind {
    pub fn is_non_activating(self) -> bool {
        matches!(self, FlyoutKind::Preview)
    }

    pub fn is_interactive_click(self) -> bool {
        !self.is_non_activating()
    }

    pub fn toggles_on_reclick(self) -> bool {
        matches!(
            self,
            FlyoutKind::Tray
                | FlyoutKind::Sound
                | FlyoutKind::Calendar
                | FlyoutKind::Weather
                | FlyoutKind::Battery
                | FlyoutKind::Network
                | FlyoutKind::Telemetry
        )
    }
}

/// Five transient HUD categories rendered by the dedicated non-activating `osd` overlay (`AD-13`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsdCategory {
    Volume,
    Brightness,
    Layout,
    LockKeys,
    Media,
}

/// Screen placement presets for the dedicated `osd` overlay (`AD-13`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OsdPosition {
    #[default]
    BottomCenter,
    TopCenter,
    TopRight,
    BottomRight,
}

impl OsdPosition {
    pub fn from_config_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "top-center" => Self::TopCenter,
            "top-right" => Self::TopRight,
            "bottom-right" => Self::BottomRight,
            _ => Self::BottomCenter,
        }
    }
}

/// Typed payload emitted to the dedicated `osd` WebView2 overlay (`osd-show` / `get_osd_state`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OsdPayload {
    pub gen: u64,
    pub category: OsdCategory,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    #[serde(default)]
    pub muted: bool,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default)]
    pub position: OsdPosition,
}

/// Normalizes an SMTC media track title for OSD display and late-thumbnail matching (`AD-13`).
pub fn normalize_media_osd_title(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "Медиа".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Pure, generation-fenced auto-hide state machine for the dedicated `osd` overlay (`AD-13`).
#[derive(Debug, Clone, Default)]
pub struct OsdSessionState {
    gen: u64,
    visible: bool,
    exiting: bool,
    current: Option<OsdPayload>,
    /// Optional monotonic deadline (ms) after which a visible/exiting OSD session is considered
    /// stale and must be force-hidden by the idle/fullscreen reconciler.
    hide_deadline_ms: Option<u64>,
}

impl OsdSessionState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn auto_hide_duration_ms(category: OsdCategory) -> u64 {
        match category {
            OsdCategory::Media => OSD_AUTO_HIDE_MEDIA_MS,
            _ => OSD_AUTO_HIDE_STANDARD_MS,
        }
    }

    pub fn show(&mut self, mut payload: OsdPayload) -> (OsdPayload, u64) {
        self.gen = self.gen.wrapping_add(1).max(1);
        payload.gen = self.gen;
        if let Some(lvl) = payload.level {
            payload.level = Some(lvl.min(100));
        }
        let duration = Self::auto_hide_duration_ms(payload.category);
        self.visible = true;
        self.exiting = false;
        self.current = Some(payload.clone());
        self.hide_deadline_ms = None;
        (payload, duration)
    }

    /// Records the latest monotonic timestamp (ms) by which this OSD generation must have
    /// completed hiding (auto-hide duration + exit animation + safety margin).
    pub fn set_hide_deadline_ms(&mut self, gen: u64, deadline_ms: u64) {
        if self.gen == gen && (self.visible || self.exiting) {
            self.hide_deadline_ms = Some(deadline_ms);
        }
    }

    /// Returns `true` when an active/exiting OSD session has outlived its expected auto-hide
    /// deadline (guarding against dropped main-thread callbacks or sleep/DWM stalls).
    pub fn is_stale_at(&self, now_ms: u64) -> bool {
        (self.visible || self.exiting)
            && self
                .hide_deadline_ms
                .is_some_and(|deadline| now_ms >= deadline)
    }

    /// Updates a currently visible Media OSD capsule's thumbnail in place without bumping `gen`,
    /// resetting the auto-hide timer, or re-bouncing the capsule.
    pub fn update_media_thumbnail_in_place(
        &mut self,
        title: &str,
        thumbnail: String,
    ) -> Option<OsdPayload> {
        if !self.visible || self.exiting {
            return None;
        }
        let cur = self.current.as_mut()?;
        if cur.category != OsdCategory::Media || cur.label != normalize_media_osd_title(title) {
            return None;
        }
        if cur.thumbnail.as_deref() == Some(thumbnail.as_str()) {
            return None;
        }
        cur.thumbnail = Some(thumbnail);
        Some(cur.clone())
    }

    pub fn begin_hide_if_gen(&mut self, gen: u64) -> bool {
        if self.gen == gen && self.visible && !self.exiting {
            self.exiting = true;
            true
        } else {
            false
        }
    }

    pub fn complete_hide_if_gen(&mut self, gen: u64) -> bool {
        if self.gen == gen && (self.visible || self.exiting) {
            self.visible = false;
            self.exiting = false;
            self.current = None;
            self.hide_deadline_ms = None;
            true
        } else {
            false
        }
    }

    pub fn force_hide(&mut self) -> u64 {
        self.gen = self.gen.wrapping_add(1).max(1);
        self.visible = false;
        self.exiting = false;
        self.current = None;
        self.hide_deadline_ms = None;
        self.gen
    }

    pub fn current_visible_payload(&self) -> Option<OsdPayload> {
        if self.visible && !self.exiting {
            self.current.clone()
        } else {
            None
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn is_exiting(&self) -> bool {
        self.exiting
    }

    pub fn current_gen(&self) -> u64 {
        self.gen
    }
}

/// Computes physical pixel bounds and effective scale for the dedicated `osd` window across
/// `100%–225%` DPI + `TextScaleFactor`, anchored cleanly inside the active monitor work area.
pub fn compute_osd_window_rect(
    position: OsdPosition,
    is_media: bool,
    mon: &MonitorWorkArea,
    text_scale: f64,
) -> (PixelRect, f64) {
    let sf = compute_effective_scale(mon.dpi, text_scale);
    let wa = mon.effective_work_area(1016);
    let wa_w = wa.width().max(160);
    let wa_h = wa.height().max(64);
    let (logical_w, logical_h) = if is_media {
        (OSD_MEDIA_WINDOW_WIDTH_LOGICAL, OSD_MEDIA_WINDOW_HEIGHT_LOGICAL)
    } else {
        (OSD_WINDOW_WIDTH_LOGICAL, OSD_WINDOW_HEIGHT_LOGICAL)
    };
    let w = ((logical_w * sf).round() as i32).clamp(160, wa_w);
    let h = ((logical_h * sf).round() as i32).clamp(64, wa_h);
    let margin = (OSD_SCREEN_MARGIN_LOGICAL * sf).round() as i32;

    let (raw_x, raw_y) = match position {
        OsdPosition::BottomCenter => (wa.left + (wa_w - w) / 2, wa.bottom - h - margin),
        OsdPosition::TopCenter => (wa.left + (wa_w - w) / 2, wa.top + margin),
        OsdPosition::TopRight => (wa.right - w - margin, wa.top + margin),
        OsdPosition::BottomRight => (wa.right - w - margin, wa.bottom - h - margin),
    };

    let max_x = wa.right.saturating_sub(w).max(wa.left);
    let max_y = wa.bottom.saturating_sub(h).max(wa.top);
    let x = raw_x.clamp(wa.left, max_x);
    let y = raw_y.clamp(wa.top, max_y);
    (PixelRect::new(x, y, x + w, y + h), sf)
}

pub const CLIPBOARD_CARD_WIDTH_LOGICAL: f64 = 364.0;
pub const CLIPBOARD_CARD_HEIGHT_LOGICAL: f64 = 488.0;
pub const CLIPBOARD_ROOT_PAD_LOGICAL: f64 = 16.0;
pub const CLIPBOARD_WINDOW_WIDTH_LOGICAL: f64 =
    CLIPBOARD_CARD_WIDTH_LOGICAL + CLIPBOARD_ROOT_PAD_LOGICAL * 2.0; // 396px
pub const CLIPBOARD_WINDOW_HEIGHT_LOGICAL: f64 =
    CLIPBOARD_CARD_HEIGHT_LOGICAL + CLIPBOARD_ROOT_PAD_LOGICAL * 2.0; // 520px
pub const CLIPBOARD_CURSOR_OFFSET_LOGICAL: f64 = 12.0;
pub const CLIPBOARD_SCREEN_MARGIN_LOGICAL: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ClipboardAnchorMode {
    Cursor,
    Center,
}

impl ClipboardAnchorMode {
    pub fn from_config_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "center" => Self::Center,
            _ => Self::Cursor,
        }
    }
}

/// Computes physical pixel bounds and effective scale for the pre-warmed `clipboard` (`Win+V`)
/// overlay (`364×488px` card + `16px` shadow gutter = `396×520px` logical) across `100%–225%`
/// DPI + `TextScaleFactor`, anchored either near the cursor (with smart edge flipping) or
/// centered inside the active monitor work area (`AD-9`, `AD-14`).
pub fn compute_clipboard_window_rect(
    anchor_mode: ClipboardAnchorMode,
    cursor_px: Option<(i32, i32)>,
    mon: &MonitorWorkArea,
    text_scale: f64,
) -> (PixelRect, f64) {
    let sf = compute_effective_scale(mon.dpi, text_scale);
    let wa = mon.effective_work_area(1016);
    let wa_w = wa.width().max(260);
    let wa_h = wa.height().max(260);
    let w = ((CLIPBOARD_WINDOW_WIDTH_LOGICAL * sf).round() as i32).clamp(260, wa_w);
    let h = ((CLIPBOARD_WINDOW_HEIGHT_LOGICAL * sf).round() as i32).clamp(260, wa_h);
    let pad = (CLIPBOARD_ROOT_PAD_LOGICAL * sf).round() as i32;
    let offset = (CLIPBOARD_CURSOR_OFFSET_LOGICAL * sf).round() as i32;
    let margin = (CLIPBOARD_SCREEN_MARGIN_LOGICAL * sf).round() as i32;

    let (raw_x, raw_y) = match (anchor_mode, cursor_px) {
        (ClipboardAnchorMode::Cursor, Some((cx, cy))) => {
            // Default: card top-left offset slightly down-right from cursor.
            // Flip left/up when overflowing monitor work area edges so the cursor never lands off-HUD.
            let right_x = cx.saturating_add(offset).saturating_sub(pad);
            let x = if right_x.saturating_add(w) <= wa.right.saturating_sub(margin) {
                right_x
            } else {
                cx.saturating_sub(offset).saturating_sub(w).saturating_add(pad)
            };
            let below_y = cy.saturating_add(offset).saturating_sub(pad);
            let y = if below_y.saturating_add(h) <= wa.bottom.saturating_sub(margin) {
                below_y
            } else {
                cy.saturating_sub(offset).saturating_sub(h).saturating_add(pad)
            };
            (x, y)
        }
        _ => (wa.left + (wa_w - w) / 2, wa.top + (wa_h - h) / 2),
    };

    let min_x = wa.left.saturating_add(margin).min(wa.right.saturating_sub(w));
    let max_x = wa.right.saturating_sub(w).saturating_sub(margin).max(min_x);
    let min_y = wa.top.saturating_add(margin).min(wa.bottom.saturating_sub(h));
    let max_y = wa.bottom.saturating_sub(h).saturating_sub(margin).max(min_y);
    let x = raw_x.clamp(min_x.max(wa.left), max_x.min(wa.right.saturating_sub(w).max(wa.left)));
    let y = raw_y.clamp(min_y.max(wa.top), max_y.min(wa.bottom.saturating_sub(h).max(wa.top)));
    (PixelRect::new(x, y, x + w, y + h), sf)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TriggerId {
    Start,
    Flyout(FlyoutKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarMode {
    Dock,
    Edge,
}

impl BarMode {
    pub fn from_config_str(s: &str) -> Self {
        if s.eq_ignore_ascii_case("edge") {
            Self::Edge
        } else {
            Self::Dock
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationState {
    NotPresent,
    Busy,
    RunningD3dFullScreen,
    PresentationMode,
    AcceptsNotifications,
    QuietTime,
    App,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PixelRect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub fn covers(self, other: PixelRect) -> bool {
        other.width() > 0
            && other.height() > 0
            && self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }

    pub fn intersection(self, other: PixelRect) -> PixelRect {
        let left = self.left.max(other.left);
        let top = self.top.max(other.top);
        let right = self.right.min(other.right).max(left);
        let bottom = self.bottom.min(other.bottom).max(top);
        PixelRect::new(left, top, right, bottom)
    }

    pub fn intersects(self, other: PixelRect) -> bool {
        let inter = self.intersection(other);
        inter.width() > 0 && inter.height() > 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundWindowInfo {
    pub visible: bool,
    pub is_own_process: bool,
    pub class_name: String,
    pub style: u32,
    pub rect: PixelRect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetailedForegroundWindow {
    pub visible: bool,
    pub is_own_process: bool,
    pub is_maximized: bool,
    pub class_name: String,
    pub style: u32,
    pub window_rect: PixelRect,
    pub extended_rect: PixelRect,
    pub monitor_rect: PixelRect,
    pub work_area_rect: PixelRect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZOrderWindowCandidate {
    pub window: DetailedForegroundWindow,
    pub is_topmost: bool,
    pub is_tool_window: bool,
    pub is_no_activate: bool,
    pub is_transparent: bool,
    pub is_cloaked: bool,
    pub is_layered: bool,
    pub is_no_redirection_bitmap: bool,
    pub is_fully_transparent_alpha: bool,
    pub has_owner: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MonitorFullscreenState {
    pub primary: bool,
    pub secondary: bool,
}

fn is_shell_desktop_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "MultitaskingViewFrame"
    )
}

/// System/IME/GPU/utility transparent overlay window classes that must never trigger fullscreen
/// suppression on their own and must never occlude an underlying fullscreen/borderless game in
/// Z-order scans.
pub fn is_known_overlay_window_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Shell_InputSwitchTopLevelWindow"
            | "Shell_InputSwitchDismissOverlay"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "Xaml_WindowedPopupClass"
            | "ForegroundStaging"
            | "ApplicationManager_DesktopShellWindow"
            | "EdgeUiInputTopWndClass"
            | "NativeHWNDHost"
            | "DummyDWMListenerWindow"
            | "MSCTFIME UI"
            | "IME"
            | "tooltips_class32"
            | "SysShadow"
            | "CEF-OSC-WIDGET"
            | "RTSS"
            | "GDI+ Hook Window Class"
            | "TestBarDCompBackdrop"
            | "PrismBar.SnapOverlay"
            | "PrismBar.ShotOverlay"
            | "PrismBar.ShotChip"
            | "PrismBar.ToolsMsg"
    )
}

/// Single authoritative fullscreen classifier (AD-6).
///
/// Returns `true` ONLY when:
/// - `SHQueryUserNotificationState` reports `QUNS_RUNNING_D3D_FULL_SCREEN` or `QUNS_PRESENTATION_MODE`, OR
/// - The visible foreground window belongs to another non-shell process and covers the entire primary monitor,
///   either without full `WS_CAPTION`/`WS_THICKFRAME` OR as a UWP `ApplicationFrameWindow` covering past the AppBar.
pub fn classify_fullscreen(
    notification_state: NotificationState,
    foreground: Option<&ForegroundWindowInfo>,
    primary_monitor: PixelRect,
) -> bool {
    if matches!(
        notification_state,
        NotificationState::RunningD3dFullScreen | NotificationState::PresentationMode
    ) {
        return true;
    }

    let Some(fg) = foreground else {
        return false;
    };
    if !fg.visible || fg.is_own_process {
        return false;
    }
    if is_shell_desktop_class(&fg.class_name) {
        return false;
    }

    if !fg.rect.covers(primary_monitor) {
        return false;
    }

    // Packaged UWP apps hosted in ApplicationFrameWindow (Netflix, Photos, Movies & TV,
    // Windows Terminal F11) keep WS_CAPTION | WS_THICKFRAME even in true fullscreen;
    // when maximized normally their DWM extended rect stops above the AppBar.
    if fg.class_name == "ApplicationFrameWindow" {
        return true;
    }

    let has_caption = (fg.style & WS_CAPTION_FLAG) == WS_CAPTION_FLAG;
    let has_thickframe = (fg.style & WS_THICKFRAME_FLAG) != 0;
    if has_caption || has_thickframe {
        return false;
    }

    true
}

/// Per-monitor authoritative fullscreen classifier using `DWMWA_EXTENDED_FRAME_BOUNDS` and
/// `MonitorFromWindow` attribution so:
/// - `QUNS_RUNNING_D3D_FULL_SCREEN` / `QUNS_PRESENTATION_MODE` only suppresses the monitor
///   actually hosting the foreground window (never hiding Monitor 1's taskbar when a game is on Monitor 2).
/// - UWP `ApplicationFrameWindow` and borderless engines retaining `WS_CAPTION`/`WS_THICKFRAME`
///   are detected accurately without false-triggering on maximized desktop apps (even on Monitor 2
///   where `work_area_rect == monitor_rect`).
pub fn classify_fullscreen_for_monitor(
    notification_state: NotificationState,
    foreground: Option<&DetailedForegroundWindow>,
    target_monitor: PixelRect,
    is_primary_target: bool,
) -> bool {
    if target_monitor.width() <= 0 || target_monitor.height() <= 0 {
        return false;
    }

    if matches!(
        notification_state,
        NotificationState::RunningD3dFullScreen | NotificationState::PresentationMode
    ) {
        return match foreground {
            Some(fg) if !fg.is_own_process && fg.monitor_rect.width() > 0 => {
                fg.monitor_rect == target_monitor || fg.extended_rect.covers(target_monitor)
            }
            _ => is_primary_target,
        };
    }

    let Some(fg) = foreground else {
        return false;
    };
    if !fg.visible || fg.is_own_process {
        return false;
    }
    if is_shell_desktop_class(&fg.class_name) {
        return false;
    }

    let covers_target = fg.extended_rect.covers(target_monitor);
    if !covers_target {
        return false;
    }

    let has_caption = (fg.style & WS_CAPTION_FLAG) == WS_CAPTION_FLAG;
    let has_thickframe = (fg.style & WS_THICKFRAME_FLAG) != 0;
    if !has_caption && !has_thickframe {
        return true;
    }

    let has_reserved_appbar = fg.work_area_rect.width() > 0
        && fg.work_area_rect.height() > 0
        && fg.work_area_rect != target_monitor;

    // UWP ApplicationFrameWindow in fullscreen covers past reserved work area (primary) or runs un-maximized full-monitor (secondary).
    if fg.class_name == "ApplicationFrameWindow" {
        return !fg.is_maximized || has_reserved_appbar;
    }

    // Borderless games/engines that retain WS_CAPTION/WS_THICKFRAME while covering the entire
    // monitor past the reserved AppBar strip (including maximized or slight-overscan borderless frames).
    has_reserved_appbar && covers_target
}

const MIN_OCCLUDING_WINDOW_DIM_PX: i32 = 100;

/// Returns `true` when a Z-order window candidate is a non-occluding overlay/utility surface
/// (click-through `WS_EX_TRANSPARENT`, `WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE`, 0-alpha layered,
/// known system/HUD class, or frameless layered/DComp/owned utility widget like Wispr Flow Status
/// or Screenshotter) that must neither fake fullscreen nor hide a real fullscreen game beneath it.
fn is_non_occluding_overlay_candidate(cand: &ZOrderWindowCandidate) -> bool {
    let w = &cand.window;
    if !w.visible || cand.is_cloaked || w.is_own_process {
        return true;
    }
    if is_shell_desktop_class(&w.class_name) || is_known_overlay_window_class(&w.class_name) {
        return true;
    }
    if cand.is_tool_window
        || cand.is_transparent
        || cand.is_no_activate
        || cand.is_fully_transparent_alpha
    {
        return true;
    }
    if w.extended_rect.width() <= 1 || w.extended_rect.height() <= 1 {
        return true;
    }

    let has_caption = (w.style & WS_CAPTION_FLAG) == WS_CAPTION_FLAG;
    let has_thickframe = (w.style & WS_THICKFRAME_FLAG) != 0;
    // Frameless transparent/DComp/owned utility overlays (e.g. Electron `transparent: true` /
    // `skipTaskbar: true` widgets such as Wispr Flow `Status` or Screenshotter overlays) lack both
    // `WS_CAPTION` and `WS_THICKFRAME` and use layered, no-redirection-bitmap, or owned-window
    // composition. Real borderless games/video players do not use these overlay styles.
    if !has_caption
        && !has_thickframe
        && (cand.is_layered || cand.is_no_redirection_bitmap || cand.has_owner)
    {
        return true;
    }

    false
}

/// Per-monitor authoritative fullscreen classifier using BOTH foreground/notification state AND
/// top-to-bottom Z-order windows on `target_monitor`.
///
/// Solves multi-monitor focus loss: when a fullscreen video/game runs on Monitor 1 and the user
/// focuses a window on Monitor 2, Monitor 1's topmost real window is still the fullscreen app so
/// Monitor 1's taskbar stays hidden; as soon as a normal non-topmost window is brought above it on
/// Monitor 1 (or the video exits fullscreen/minimizes), Monitor 1's taskbar reappears immediately.
pub fn classify_fullscreen_for_monitor_zorder(
    notification_state: NotificationState,
    foreground: Option<&DetailedForegroundWindow>,
    zorder_windows: &[ZOrderWindowCandidate],
    target_monitor: PixelRect,
    is_primary_target: bool,
) -> bool {
    if target_monitor.width() <= 0 || target_monitor.height() <= 0 {
        return false;
    }

    if classify_fullscreen_for_monitor(
        notification_state,
        foreground,
        target_monitor,
        is_primary_target,
    ) {
        return true;
    }

    for cand in zorder_windows {
        if is_non_occluding_overlay_candidate(cand) {
            continue;
        }
        let w = &cand.window;
        let covers_target = w.extended_rect.covers(target_monitor);
        let overlap = w.extended_rect.intersection(target_monitor);
        if !covers_target && (overlap.width() <= 0 || overlap.height() <= 0) {
            continue;
        }

        if covers_target
            && classify_fullscreen_for_monitor(
                NotificationState::AcceptsNotifications,
                Some(w),
                target_monitor,
                is_primary_target,
            )
        {
            return true;
        }

        // A real non-topmost normal app window materially overlapping `target_monitor`
        // (`>= 100x100px` intersection) sitting above anything below it in Z-order occludes any
        // underlying fullscreen video/game on that monitor.
        // Topmost floating overlays/PiP/HUDs (`is_topmost`), click-through/tool/noactivate/layered
        // utility overlays, offscreen windows, and tiny helper windows (<100px overlap) do NOT
        // occlude fullscreen windows beneath them.
        if !cand.is_topmost
            && overlap.width() >= MIN_OCCLUDING_WINDOW_DIM_PX
            && overlap.height() >= MIN_OCCLUDING_WINDOW_DIM_PX
        {
            return false;
        }
    }

    false
}

/// Computes effective WebView2 / UI scale factor combining monitor DPI scale and
/// Windows Accessibility `TextScaleFactor` (`effective_scale = (dpi / 96.0) * text_scale`).
pub fn compute_effective_scale(dpi: u32, text_scale: f64) -> f64 {
    let dpi_scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
    let ts = if text_scale.is_finite() && text_scale > 0.0 {
        text_scale.clamp(1.0, 2.25)
    } else {
        1.0
    };
    dpi_scale * ts
}

/// Computes the scaled bottom AppBar reservation rect in physical pixels (AD-2)
/// using `effective_scale = (dpi / 96.0) * (text_scale_factor / 100.0)`.
pub fn compute_appbar_rect_scaled(
    primary_monitor: PixelRect,
    effective_scale: f64,
    bar_mode: BarMode,
) -> PixelRect {
    let sf = if effective_scale.is_finite() && effective_scale > 0.0 {
        effective_scale
    } else {
        1.0
    };
    let logical_height = match bar_mode {
        BarMode::Dock => DOCK_APPBAR_LOGICAL_HEIGHT,
        BarMode::Edge => EDGE_APPBAR_LOGICAL_HEIGHT,
    };
    let reserve_px = (((logical_height as f64) * sf).round() as i32)
        .clamp(0, primary_monitor.height());
    PixelRect {
        left: primary_monitor.left,
        top: primary_monitor.bottom - reserve_px,
        right: primary_monitor.right,
        bottom: primary_monitor.bottom,
    }
}

/// Computes the DPI-scaled bottom AppBar reservation rect in physical pixels (AD-2)
/// assuming default 100% `TextScaleFactor`.
pub fn compute_appbar_rect(primary_monitor: PixelRect, dpi: u32, bar_mode: BarMode) -> PixelRect {
    compute_appbar_rect_scaled(primary_monitor, compute_effective_scale(dpi, 1.0), bar_mode)
}

/// Returns the WebView window labels that should receive `windows-updated` broadcasts (AD-6):
/// always `"taskbar"`, plus `"start"` only when visible and `"flyout"` only when visible.
pub fn windows_update_targets(start_visible: bool, flyout_visible: bool) -> Vec<&'static str> {
    windows_update_targets_with_secondary(start_visible, flyout_visible, false)
}

/// Returns the WebView window labels that should receive `windows-updated` broadcasts (AD-6),
/// including `"taskbar-secondary"` only when the secondary monitor taskbar is currently visible.
pub fn windows_update_targets_with_secondary(
    start_visible: bool,
    flyout_visible: bool,
    secondary_taskbar_visible: bool,
) -> Vec<&'static str> {
    let mut targets = Vec::with_capacity(4);
    targets.push("taskbar");
    if secondary_taskbar_visible {
        targets.push("taskbar-secondary");
    }
    if start_visible {
        targets.push("start");
    }
    if flyout_visible {
        targets.push("flyout");
    }
    targets
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CoordinatorActions {
    pub taskbar_visible: Option<bool>,
    pub secondary_taskbar_visible: Option<bool>,
    pub start_visible: Option<bool>,
    pub flyout_visible: Option<bool>,
    pub flyout_non_activating: Option<bool>,
    pub emit_flyout_show: bool,
    pub emit_flyout_hide: bool,
    pub emit_start_state: Option<bool>,
    pub hide_flyout_immediate: bool,
    pub hide_start_immediate: bool,
    pub start_anim_gen: Option<u64>,
    pub flyout_anim_gen: Option<u64>,
    pub start_target_monitor: Option<String>,
}

/// Target selector for `PendingHandoff::InspectLock` (`AD-15` §1).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "targetKind", content = "value", rename_all = "snake_case")]
pub enum LockTarget {
    Path(String),
    Port(u16),
}

/// Typed cross-module handoff stored before showing a target window (`AD-15` §1).
/// Views call `consume_pending_handoff(label)` on mount/show hydration so handoffs never drop.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PendingHandoff {
    OpenStyleStudio {
        origin: String,
    },
    OpenLocation {
        path: String,
        #[serde(rename = "selectFile", default, skip_serializing_if = "Option::is_none")]
        select_file: Option<String>,
        #[serde(rename = "requestId", default, skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
    },
    FocusProcess {
        pid: u32,
    },
    InspectLock {
        target: LockTarget,
    },
    OpenTaskManagerSection {
        section: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subsystem: Option<String>,
    },
    OpenScreenshot {
        #[serde(rename = "sessionId")]
        session_id: String,
    },
    OpenScreenshotsGallery,
    OpenSettingsSection {
        section: String,
    },
}

/// Source of a global hotkey trigger for deduplication between Medium-IL hook and Elevated Helper relay (`AD-11` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyEventSource {
    LocalMediumIl,
    ElevatedHelperRelay,
}

/// Normalized hotkey trigger class participating in cross-source deduplication.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyRelayKind {
    ToggleStart,
    ToggleTaskManager,
    OsdVolumeStep,
    AltTabStep { reverse: bool },
    AltTabNavigate,
    AltTabCommit,
    AltTabCancel,
}

/// Action to take when `Ctrl+Shift+Esc` fires while evaluating current `task_manager` visibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskManagerHotkeyAction {
    Show,
    Hide,
    Focus,
}

/// Cross-source dedup window (ms) preventing duplicate fires when foreground elevation transitions
/// between Medium-IL `WH_KEYBOARD_LL` and Elevated Helper relay.
pub const HOTKEY_RELAY_DEDUP_WINDOW_MS: u64 = 140;
/// Shorter cross-source dedup window (ms) for volume key repeats across elevation switches.
pub const OSD_VOLUME_RELAY_DEDUP_WINDOW_MS: u64 = 60;

#[derive(Debug, Default, Clone)]
pub struct HotkeyRelayDeduplicator {
    last_relay_event_id: u64,
    last_toggle_start: Option<(HotkeyEventSource, u64)>,
    last_toggle_tm: Option<(HotkeyEventSource, u64)>,
    last_osd_volume: Option<(HotkeyEventSource, u64)>,
    last_alttab_step: Option<(HotkeyEventSource, u64)>,
}

impl HotkeyRelayDeduplicator {
    pub fn reset_relay_session(&mut self) {
        self.last_relay_event_id = 0;
    }

    pub fn clear_alttab_step_dedup(&mut self) {
        self.last_alttab_step = None;
    }

    pub fn accept(
        &mut self,
        source: HotkeyEventSource,
        kind: HotkeyRelayKind,
        relay_event_id: Option<u64>,
        now_ms: u64,
    ) -> bool {
        if source == HotkeyEventSource::ElevatedHelperRelay {
            let Some(eid) = relay_event_id else {
                return false;
            };
            if eid == 0 || eid <= self.last_relay_event_id {
                return false;
            }
            self.last_relay_event_id = eid;
        }

        let (slot, window_ms) = match kind {
            HotkeyRelayKind::ToggleStart => (Some(&mut self.last_toggle_start), HOTKEY_RELAY_DEDUP_WINDOW_MS),
            HotkeyRelayKind::ToggleTaskManager => (Some(&mut self.last_toggle_tm), HOTKEY_RELAY_DEDUP_WINDOW_MS),
            HotkeyRelayKind::OsdVolumeStep => (Some(&mut self.last_osd_volume), OSD_VOLUME_RELAY_DEDUP_WINDOW_MS),
            HotkeyRelayKind::AltTabStep { .. } => (Some(&mut self.last_alttab_step), HOTKEY_RELAY_DEDUP_WINDOW_MS),
            HotkeyRelayKind::AltTabNavigate
            | HotkeyRelayKind::AltTabCommit
            | HotkeyRelayKind::AltTabCancel => (None, HOTKEY_RELAY_DEDUP_WINDOW_MS),
        };

        if let Some(slot) = slot {
            if let Some((prev_src, prev_ms)) = *slot {
                if prev_src != source
                    && now_ms >= prev_ms
                    && now_ms.saturating_sub(prev_ms) < window_ms
                {
                    return false;
                }
            }
            *slot = Some((source, now_ms));
        }

        if matches!(
            kind,
            HotkeyRelayKind::AltTabCommit | HotkeyRelayKind::AltTabCancel
        ) {
            self.last_alttab_step = None;
        }

        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ManagedWindowRecord {
    visible: bool,
    maximized: bool,
    always_on_top: bool,
    idle_suspended: bool,
    restore_rect: Option<PixelRect>,
}

impl Default for ManagedWindowRecord {
    fn default() -> Self {
        Self {
            visible: false,
            maximized: false,
            always_on_top: false,
            idle_suspended: true,
            restore_rect: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StartSurfaceMode {
    #[default]
    Spaces,
    Settings {
        section: Option<String>,
    },
    StyleStudio {
        origin: String,
    },
}

impl StartSurfaceMode {
    pub fn mode_str(&self) -> &'static str {
        match self {
            Self::Spaces => "spaces",
            Self::Settings { .. } => "settings",
            Self::StyleStudio { .. } => "style_studio",
        }
    }

    pub fn settings_section(&self) -> Option<String> {
        match self {
            Self::Settings { section } => section.clone(),
            _ => None,
        }
    }

    pub fn matches_toggle_target(&self, target: &Self) -> bool {
        match (self, target) {
            (Self::Spaces, Self::Spaces) => true,
            (Self::StyleStudio { .. }, Self::StyleStudio { .. }) => true,
            (Self::Settings { .. }, Self::Settings { section: None }) => true,
            (Self::Settings { section: cur }, Self::Settings { section: Some(want) }) => {
                match cur {
                    None => true,
                    Some(c) => c.eq_ignore_ascii_case(want),
                }
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartSurfaceToggleOutcome {
    Opened,
    SwitchedInPlace,
    Closed,
    SuppressedRecentDismiss,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StartSurfaceStateDto {
    pub open: bool,
    pub mode: String,
    pub settings_section: Option<String>,
}

impl Default for StartSurfaceStateDto {
    fn default() -> Self {
        Self {
            open: false,
            mode: "spaces".to_string(),
            settings_section: None,
        }
    }
}

/// Pure, Win32-independent state machine managing visibility, focus-loss debounce, fullscreen suppression,
/// managed multi-window lifecycle/idle-suspension, and monotonic animation generations.
#[derive(Debug, Default)]
pub struct WindowCoordinator {
    start_open: bool,
    start_surface_mode: StartSurfaceMode,
    last_dismissed_start_surface: Option<(StartSurfaceMode, u64)>,
    active_flyout: Option<FlyoutKind>,
    fullscreen_suppressed: bool,
    primary_fullscreen: bool,
    secondary_fullscreen: bool,
    fullscreen_overlay_active: bool,
    secondary_fullscreen_overlay_active: bool,
    modal_picker_depth: u32,
    last_dismissed_ms: HashMap<TriggerId, u64>,
    last_start_opened_ms: Option<u64>,
    last_flyout_opened_ms: Option<u64>,
    start_anim_gen: u64,
    flyout_anim_gen: u64,
    start_target_monitor: Option<String>,
    pending_handoffs: HashMap<String, VecDeque<PendingHandoff>>,
    managed_windows: HashMap<String, ManagedWindowRecord>,
    hotkey_relay_dedup: HotkeyRelayDeduplicator,
}

impl WindowCoordinator {
    pub fn new() -> Self {
        let mut coord = Self::default();
        for &label in DESKTOP_WINDOW_LABELS {
            coord.managed_windows.insert(
                label.to_string(),
                ManagedWindowRecord {
                    visible: false,
                    maximized: false,
                    always_on_top: false,
                    idle_suspended: true,
                    restore_rect: None,
                },
            );
        }
        for &label in OVERLAY_WINDOW_LABELS {
            coord.managed_windows.insert(
                label.to_string(),
                ManagedWindowRecord {
                    visible: false,
                    maximized: false,
                    always_on_top: true,
                    idle_suspended: true,
                    restore_rect: None,
                },
            );
        }
        coord
    }

    pub fn show_shell_window(&mut self, label: &str) -> Result<ShellWindowState, String> {
        let norm = label.trim();
        if !is_managed_shell_window_label(norm) {
            return Err(format!("Неизвестное управляемое окно оболочки: '{label}'"));
        }
        let default_topmost = is_overlay_window_label(norm);
        let entry = self
            .managed_windows
            .entry(norm.to_string())
            .or_insert_with(|| ManagedWindowRecord {
                always_on_top: default_topmost,
                ..ManagedWindowRecord::default()
            });
        entry.visible = true;
        entry.idle_suspended = false;
        Ok(ShellWindowState {
            label: norm.to_string(),
            visible: entry.visible,
            maximized: entry.maximized,
            always_on_top: entry.always_on_top,
            idle_suspended: entry.idle_suspended,
        })
    }

    pub fn hide_shell_window(&mut self, label: &str) -> Result<ShellWindowState, String> {
        let norm = label.trim();
        if !is_managed_shell_window_label(norm) {
            return Err(format!("Неизвестное управляемое окно оболочки: '{label}'"));
        }
        let default_topmost = is_overlay_window_label(norm);
        let entry = self
            .managed_windows
            .entry(norm.to_string())
            .or_insert_with(|| ManagedWindowRecord {
                always_on_top: default_topmost,
                ..ManagedWindowRecord::default()
            });
        entry.visible = false;
        entry.idle_suspended = true;
        Ok(ShellWindowState {
            label: norm.to_string(),
            visible: entry.visible,
            maximized: entry.maximized,
            always_on_top: entry.always_on_top,
            idle_suspended: entry.idle_suspended,
        })
    }

    pub fn remove_dynamic_shell_window(&mut self, label: &str) {
        let norm = label.trim();
        if is_secondary_explorer_window_label(norm)
            || norm == SCREENSHOT_EDITOR_LABEL
            || norm == SETTINGS_WINDOW_LABEL
        {
            self.managed_windows.remove(norm);
            self.pending_handoffs.remove(norm);
        }
    }

    /// Applies externally snapped physical pixel bounds `(left, top, right, bottom)` to an own
    /// PrismBar desktop window (`explorer*`, `task_manager`, `screenshot_editor`) without adding
    /// `WS_THICKFRAME` (`AD-1`/`AD-9`). Clears maximized state and updates `restore_rect`.
    pub fn apply_external_bounds(
        &mut self,
        label: &str,
        rect: (i32, i32, i32, i32),
    ) -> Result<PixelRect, String> {
        let norm = label.trim();
        if !is_desktop_window_label(norm) {
            return Err(format!(
                "Внешняя привязка границ поддерживается только для десктопных окон PrismBar (получено: '{label}')"
            ));
        }
        let px = PixelRect::new(rect.0, rect.1, rect.2, rect.3);
        if px.width() <= 0 || px.height() <= 0 {
            return Err(format!(
                "Некорректные внешние границы окна ({},{},{},{}): ширина и высота должны быть > 0",
                rect.0, rect.1, rect.2, rect.3
            ));
        }
        let entry = self
            .managed_windows
            .entry(norm.to_string())
            .or_default();
        entry.maximized = false;
        entry.restore_rect = Some(px);
        Ok(px)
    }

    /// Returns `true` when taskbar/start topmost re-assertion is permitted (skipped while a native
    /// DirectComposition overlay session such as Window Snap or Screenshots is visible).
    pub fn should_reassert_topmost_surfaces(&self) -> bool {
        !crate::native_input::NATIVE_OVERLAY_SESSION_ACTIVE
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    pub fn any_explorer_window_visible(&self) -> bool {
        self.is_window_visible("explorer")
            || SECONDARY_EXPLORER_WINDOW_LABELS
                .iter()
                .any(|&lbl| self.is_window_visible(lbl))
    }

    pub fn set_shell_window_maximized(
        &mut self,
        label: &str,
        maximized: bool,
        restore_rect: Option<PixelRect>,
    ) -> Result<ShellWindowState, String> {
        let norm = label.trim();
        if !is_desktop_window_label(norm) {
            return Err(format!(
                "Разворачивание поддерживается только для explorer и task_manager (получено: '{label}')"
            ));
        }
        let entry = self
            .managed_windows
            .entry(norm.to_string())
            .or_default();
        if restore_rect.is_some() {
            entry.restore_rect = restore_rect;
        }
        entry.maximized = maximized;
        Ok(ShellWindowState {
            label: norm.to_string(),
            visible: entry.visible,
            maximized: entry.maximized,
            always_on_top: entry.always_on_top,
            idle_suspended: entry.idle_suspended,
        })
    }

    pub fn set_shell_window_always_on_top(
        &mut self,
        label: &str,
        always_on_top: bool,
    ) -> Result<ShellWindowState, String> {
        let norm = label.trim();
        if !is_desktop_window_label(norm) {
            return Err(format!(
                "Режим «Поверх всех окон» поддерживается только для explorer и task_manager (получено: '{label}')"
            ));
        }
        let entry = self
            .managed_windows
            .entry(norm.to_string())
            .or_default();
        entry.always_on_top = always_on_top;
        Ok(ShellWindowState {
            label: norm.to_string(),
            visible: entry.visible,
            maximized: entry.maximized,
            always_on_top: entry.always_on_top,
            idle_suspended: entry.idle_suspended,
        })
    }

    pub fn shell_window_state(&self, label: &str) -> Option<ShellWindowState> {
        let norm = label.trim();
        if norm == "start" {
            return Some(ShellWindowState {
                label: "start".to_string(),
                visible: self.start_open,
                maximized: false,
                always_on_top: true,
                idle_suspended: !self.start_open,
            });
        }
        if norm == "flyout" {
            let vis = self.active_flyout.is_some();
            return Some(ShellWindowState {
                label: "flyout".to_string(),
                visible: vis,
                maximized: false,
                always_on_top: true,
                idle_suspended: !vis,
            });
        }
        self.managed_windows.get(norm).map(|r| ShellWindowState {
            label: norm.to_string(),
            visible: r.visible,
            maximized: r.maximized,
            always_on_top: r.always_on_top,
            idle_suspended: r.idle_suspended,
        })
    }

    pub fn shell_window_restore_rect(&self, label: &str) -> Option<PixelRect> {
        self.managed_windows
            .get(label.trim())
            .and_then(|r| r.restore_rect)
    }

    pub fn is_window_visible(&self, label: &str) -> bool {
        match label.trim() {
            "taskbar" => self.should_show_taskbar(),
            "taskbar-secondary" => self.should_show_secondary_taskbar(),
            "start" => self.start_open,
            "flyout" => self.active_flyout.is_some(),
            other => self
                .managed_windows
                .get(other)
                .map(|r| r.visible)
                .unwrap_or(false),
        }
    }

    pub fn is_window_idle_suspended(&self, label: &str) -> bool {
        !self.is_window_visible(label)
    }

    pub fn visible_desktop_window_labels(&self) -> Vec<&'static str> {
        DESKTOP_WINDOW_LABELS
            .iter()
            .chain(SECONDARY_EXPLORER_WINDOW_LABELS.iter())
            .chain(std::iter::once(&SCREENSHOT_EDITOR_LABEL))
            .copied()
            .filter(|lbl| self.is_window_visible(lbl))
            .collect()
    }

    pub fn queue_pending_handoff(&mut self, label: impl Into<String>, handoff: PendingHandoff) {
        const MAX_PENDING_HANDOFFS_PER_WINDOW: usize = 16;
        let queue = self.pending_handoffs.entry(label.into()).or_default();
        match &handoff {
            PendingHandoff::OpenLocation { request_id, .. } => {
                if let Some(req_id) = request_id.as_deref().filter(|s| !s.is_empty()) {
                    if queue.iter().any(|existing| {
                        matches!(
                            existing,
                            PendingHandoff::OpenLocation {
                                request_id: Some(existing_id),
                                ..
                            } if existing_id == req_id
                        )
                    }) {
                        return;
                    }
                }
                while queue.len() >= MAX_PENDING_HANDOFFS_PER_WINDOW {
                    queue.pop_front();
                }
                queue.push_back(handoff);
            }
            _ => {
                queue.clear();
                queue.push_back(handoff);
            }
        }
    }

    pub fn consume_pending_handoff(&mut self, label: &str) -> Option<PendingHandoff> {
        let queue = self.pending_handoffs.get_mut(label)?;
        let item = queue.pop_front();
        if queue.is_empty() {
            self.pending_handoffs.remove(label);
        }
        item
    }

    pub fn peek_pending_handoff(&self, label: &str) -> Option<&PendingHandoff> {
        self.pending_handoffs.get(label).and_then(|q| q.front())
    }

    pub fn reset_helper_relay_session(&mut self) {
        self.hotkey_relay_dedup.reset_relay_session();
    }

    pub fn clear_alttab_step_dedup(&mut self) {
        self.hotkey_relay_dedup.clear_alttab_step_dedup();
    }

    pub fn accept_hotkey_event(
        &mut self,
        source: HotkeyEventSource,
        kind: HotkeyRelayKind,
        relay_event_id: Option<u64>,
        now_ms: u64,
    ) -> bool {
        self.hotkey_relay_dedup
            .accept(source, kind, relay_event_id, now_ms)
    }

    pub fn decide_task_manager_hotkey_action(
        &self,
        repeat_press_hides: bool,
    ) -> TaskManagerHotkeyAction {
        if !self.is_window_visible("task_manager") {
            TaskManagerHotkeyAction::Show
        } else if repeat_press_hides {
            TaskManagerHotkeyAction::Hide
        } else {
            TaskManagerHotkeyAction::Focus
        }
    }

    pub fn is_start_open(&self) -> bool {
        self.start_open
    }

    /// Returns `true` when Start Menu or a non-preview interactive Flyout was dismissed within
    /// `window_ms` of `now_ms`. Prevents taskbar clicks that dismissed a shell modal on
    /// `WM_LBUTTONDOWN` from falsely minimizing the underlying active desktop window on `WM_LBUTTONUP`.
    pub fn was_non_preview_modal_dismissed_within(&self, now_ms: u64, window_ms: u64) -> bool {
        self.last_dismissed_ms.iter().any(|(trigger, dismissed_at)| {
            let is_non_preview_modal = match trigger {
                TriggerId::Start => true,
                TriggerId::Flyout(kind) => *kind != FlyoutKind::Preview,
            };
            is_non_preview_modal
                && now_ms >= *dismissed_at
                && now_ms.saturating_sub(*dismissed_at) <= window_ms
        })
    }

    pub fn is_start_visible(&self) -> bool {
        self.start_open
    }

    pub fn is_flyout_visible(&self) -> bool {
        self.active_flyout.is_some()
    }

    pub fn start_anim_gen(&self) -> u64 {
        self.start_anim_gen
    }

    pub fn flyout_anim_gen(&self) -> u64 {
        self.flyout_anim_gen
    }

    pub fn start_target_monitor(&self) -> Option<&str> {
        self.start_target_monitor.as_deref()
    }

    pub fn start_surface_state(&self) -> StartSurfaceStateDto {
        if self.start_open {
            StartSurfaceStateDto {
                open: true,
                mode: self.start_surface_mode.mode_str().to_string(),
                settings_section: self.start_surface_mode.settings_section(),
            }
        } else {
            StartSurfaceStateDto::default()
        }
    }

    /// Synchronizes the active Start surface mode from explicit user-driven transitions inside
    /// `StartView` (clicking `StartHeader` gear, closing Settings/Style Studio back to Spaces).
    /// Returns `true` if the externally observable `StartSurfaceStateDto` changed.
    pub fn sync_start_surface_mode(&mut self, mode: StartSurfaceMode) -> bool {
        if !self.start_open {
            return false;
        }
        if self.start_surface_mode == mode {
            return false;
        }
        self.start_surface_mode = mode;
        true
    }

    pub fn windows_update_targets(&self) -> Vec<&'static str> {
        windows_update_targets(self.is_start_visible(), self.is_flyout_visible())
    }

    pub fn windows_update_targets_with_secondary(
        &self,
        secondary_taskbar_visible: bool,
    ) -> Vec<&'static str> {
        windows_update_targets_with_secondary(
            self.is_start_visible(),
            self.is_flyout_visible(),
            secondary_taskbar_visible,
        )
    }

    /// Returns visible WebView labels that should receive lightweight `audio-master-updated`
    /// events (AD-6 / AD-13): always `"taskbar"`, `"taskbar-secondary"` when visible, `"start"`
    /// when visible, and `"flyout"` only when showing `Sound`.
    pub fn audio_master_targets_with_secondary(
        &self,
        secondary_taskbar_visible: bool,
    ) -> Vec<&'static str> {
        let mut targets = Vec::with_capacity(4);
        targets.push("taskbar");
        if secondary_taskbar_visible {
            targets.push("taskbar-secondary");
        }
        if self.is_start_visible() {
            targets.push("start");
        }
        if self.active_flyout == Some(FlyoutKind::Sound) {
            targets.push("flyout");
        }
        targets
    }

    /// Returns visible WebView labels that should receive full `audio-mixer-updated`
    /// payloads with devices & per-app sessions (AD-6): ONLY `"start"` when visible and
    /// `"flyout"` when showing `FlyoutKind::Sound`.
    pub fn audio_mixer_targets(&self) -> Vec<&'static str> {
        let mut targets = Vec::with_capacity(2);
        if self.is_start_visible() {
            targets.push("start");
        }
        if self.active_flyout == Some(FlyoutKind::Sound) {
            targets.push("flyout");
        }
        targets
    }

    pub fn active_flyout(&self) -> Option<FlyoutKind> {
        self.active_flyout
    }

    pub fn has_open_overlay(&self) -> bool {
        self.start_open
            || self.active_flyout.is_some()
            || self.fullscreen_overlay_active
            || self.secondary_fullscreen_overlay_active
            || self.is_window_visible("alttab")
            || self.is_window_visible("clipboard")
    }

    pub fn is_any_fullscreen_overlay_active(&self) -> bool {
        self.fullscreen_overlay_active || self.secondary_fullscreen_overlay_active
    }

    pub fn is_fullscreen_suppressed(&self) -> bool {
        self.fullscreen_suppressed
    }

    pub fn is_primary_fullscreen(&self) -> bool {
        self.primary_fullscreen
    }

    pub fn is_secondary_fullscreen(&self) -> bool {
        self.secondary_fullscreen
    }

    pub fn is_fullscreen_overlay_active(&self) -> bool {
        self.fullscreen_overlay_active
    }

    pub fn is_secondary_fullscreen_overlay_active(&self) -> bool {
        self.secondary_fullscreen_overlay_active
    }

    pub fn should_show_taskbar(&self) -> bool {
        !self.primary_fullscreen || self.fullscreen_overlay_active
    }

    pub fn should_show_secondary_taskbar(&self) -> bool {
        !self.secondary_fullscreen || self.secondary_fullscreen_overlay_active
    }

    /// Returns `true` when topmost shell surfaces (such as OSD or dock) on the specified monitor
    /// MUST stay hidden so they never break DWM Independent Flip / DirectFlip over a fullscreen
    /// or borderless-fullscreen game.
    pub fn is_monitor_fullscreen_suppressed(&self, is_primary: bool) -> bool {
        if is_primary {
            self.primary_fullscreen && !self.fullscreen_overlay_active
        } else {
            self.secondary_fullscreen && !self.secondary_fullscreen_overlay_active
        }
    }

    /// Returns `true` only when `taskbar` bounds updates (`SetWindowPos`) may be applied.
    /// While fullscreen suppression is active without an active fullscreen Start/Flyout overlay,
    /// callers must record logical state without touching Win32 window position, Z-order, or visibility.
    pub fn should_apply_taskbar_bounds(&self) -> bool {
        !self.primary_fullscreen || self.fullscreen_overlay_active
    }

    pub fn should_apply_secondary_taskbar_bounds(&self) -> bool {
        !self.secondary_fullscreen || self.secondary_fullscreen_overlay_active
    }

    pub fn is_modal_picker_active(&self) -> bool {
        self.modal_picker_depth > 0
    }

    pub fn begin_modal_picker(&mut self) {
        self.modal_picker_depth = self.modal_picker_depth.saturating_add(1);
    }

    pub fn end_modal_picker(&mut self) {
        self.modal_picker_depth = self.modal_picker_depth.saturating_sub(1);
    }

    fn next_start_gen(&mut self) -> u64 {
        self.start_anim_gen = self.start_anim_gen.wrapping_add(1);
        self.start_anim_gen
    }

    fn next_flyout_gen(&mut self) -> u64 {
        self.flyout_anim_gen = self.flyout_anim_gen.wrapping_add(1);
        self.flyout_anim_gen
    }

    fn is_debounced(&self, trigger: TriggerId, now_ms: u64) -> bool {
        self.last_dismissed_ms
            .get(&trigger)
            .map(|&dismissed_at| now_ms >= dismissed_at && (now_ms - dismissed_at) < REOPEN_DEBOUNCE_MS)
            .unwrap_or(false)
    }

    fn close_start(&mut self, actions: &mut CoordinatorActions) {
        if self.start_open {
            self.start_open = false;
            self.start_surface_mode = StartSurfaceMode::Spaces;
            self.last_start_opened_ms = None;
            let gen = self.next_start_gen();
            actions.start_visible = Some(false);
            actions.emit_start_state = Some(false);
            actions.start_anim_gen = Some(gen);
        }
    }

    fn close_flyout(&mut self, actions: &mut CoordinatorActions) -> Option<FlyoutKind> {
        let closed = self.active_flyout.take()?;
        self.last_flyout_opened_ms = None;
        let gen = self.next_flyout_gen();
        actions.flyout_visible = Some(false);
        actions.emit_flyout_hide = true;
        actions.flyout_anim_gen = Some(gen);
        Some(closed)
    }

    fn close_preview_if_active(&mut self, actions: &mut CoordinatorActions) {
        if self.active_flyout == Some(FlyoutKind::Preview) {
            let _ = self.close_flyout(actions);
            if self.is_any_fullscreen_overlay_active() {
                actions.hide_flyout_immediate = true;
            }
        }
    }

    /// Synchronously hides temporarily revealed fullscreen taskbar(s) when the last overlay
    /// (Start or a Flyout opened from that revealed taskbar) closes.
    fn reconcile_fullscreen_overlay_after_close(&mut self, actions: &mut CoordinatorActions) {
        if !self.start_open && self.active_flyout.is_none() {
            if self.fullscreen_overlay_active {
                self.fullscreen_overlay_active = false;
                if self.primary_fullscreen {
                    actions.taskbar_visible = Some(false);
                }
            }
            if self.secondary_fullscreen_overlay_active {
                self.secondary_fullscreen_overlay_active = false;
                if self.secondary_fullscreen {
                    actions.secondary_taskbar_visible = Some(false);
                }
            }
        }
    }

    /// Immediately cancels any active or exiting flyout animation and instructs the host to `SW_HIDE`.
    pub fn hide_flyout_immediate(&mut self) -> CoordinatorActions {
        let mut actions = CoordinatorActions::default();
        let had_active = self.close_flyout(&mut actions).is_some();
        if !had_active {
            let gen = self.next_flyout_gen();
            actions.flyout_anim_gen = Some(gen);
        }
        actions.hide_flyout_immediate = true;
        self.reconcile_fullscreen_overlay_after_close(&mut actions);
        actions
    }

    /// Immediately cancels any active or exiting Start animation and instructs the host to `SW_HIDE`.
    pub fn hide_start_immediate(&mut self) -> CoordinatorActions {
        let mut actions = CoordinatorActions::default();
        let had_active = self.start_open;
        self.close_start(&mut actions);
        if !had_active {
            let gen = self.next_start_gen();
            actions.start_anim_gen = Some(gen);
        }
        actions.hide_start_immediate = true;
        self.close_preview_if_active(&mut actions);
        self.reconcile_fullscreen_overlay_after_close(&mut actions);
        actions
    }

    /// Toggles Start Menu (explicitly overriding `fullscreen_suppressed` so pressing `Win`
    /// inside fullscreen games/video atomically reveals Start + Taskbar together).
    pub fn request_toggle_start(&mut self, force: Option<bool>, now_ms: u64) -> CoordinatorActions {
        self.request_toggle_start_on_monitor(force, None, now_ms)
    }

    /// Toggles Start Menu targeting an optional monitor (`"primary"` | `"secondary"`),
    /// atomically revealing Start + that monitor's Taskbar together when fullscreen-suppressed
    /// and synchronously hiding both together on close.
    pub fn request_toggle_start_on_monitor(
        &mut self,
        force: Option<bool>,
        monitor: Option<String>,
        now_ms: u64,
    ) -> CoordinatorActions {
        let target = force.unwrap_or(!self.start_open);
        if target == self.start_open {
            if !target && self.is_any_fullscreen_overlay_active() {
                let mut actions = CoordinatorActions::default();
                self.close_preview_if_active(&mut actions);
                self.reconcile_fullscreen_overlay_after_close(&mut actions);
                return actions;
            }
            return CoordinatorActions::default();
        }

        let mut actions = CoordinatorActions::default();
        if target {
            if force.is_none() && self.is_debounced(TriggerId::Start, now_ms) {
                self.close_preview_if_active(&mut actions);
                self.reconcile_fullscreen_overlay_after_close(&mut actions);
                return actions;
            }
            let had_flyout = self.close_flyout(&mut actions).is_some();
            if !had_flyout {
                // Bump flyout_anim_gen even if flyout was mid-exit so stale exit timers cancel immediately
                actions.flyout_anim_gen = Some(self.next_flyout_gen());
            }
            actions.hide_flyout_immediate = true;

            let target_secondary = monitor.as_deref() == Some("secondary");
            if !target_secondary {
                if self.primary_fullscreen && !self.fullscreen_overlay_active {
                    self.fullscreen_overlay_active = true;
                    actions.taskbar_visible = Some(true);
                }
                if self.secondary_fullscreen_overlay_active {
                    self.secondary_fullscreen_overlay_active = false;
                    if self.secondary_fullscreen {
                        actions.secondary_taskbar_visible = Some(false);
                    }
                }
            } else {
                if self.secondary_fullscreen && !self.secondary_fullscreen_overlay_active {
                    self.secondary_fullscreen_overlay_active = true;
                    actions.secondary_taskbar_visible = Some(true);
                }
                if self.fullscreen_overlay_active {
                    self.fullscreen_overlay_active = false;
                    if self.primary_fullscreen {
                        actions.taskbar_visible = Some(false);
                    }
                }
            }

            self.start_open = true;
            self.start_surface_mode = StartSurfaceMode::Spaces;
            self.last_dismissed_start_surface = None;
            self.last_start_opened_ms = Some(now_ms);
            self.start_target_monitor = monitor;
            let gen = self.next_start_gen();
            actions.start_visible = Some(true);
            actions.emit_start_state = Some(true);
            actions.start_anim_gen = Some(gen);
            actions.start_target_monitor = self.start_target_monitor.clone();
        } else {
            self.close_start(&mut actions);
            self.close_preview_if_active(&mut actions);
            self.reconcile_fullscreen_overlay_after_close(&mut actions);
        }
        actions
    }

    /// Unified honest toggle/switch entrypoint for Start sub-surfaces (Settings, specific
    /// Settings sections, Style Studio) across taskbar pins and desktop chrome buttons (`#91`).
    ///
    /// - If Start is open in the matching mode and `toggle == true`: closes Start (`Closed`).
    /// - If Start was just dismissed by outside click or focus-loss within
    ///   `SURFACE_TOGGLE_DISMISS_GRACE_MS` (450ms) from the matching mode and `toggle == true`:
    ///   suppresses reopen (`SuppressedRecentDismiss`) -> zero blink/flash!
    /// - If Start is open in a different mode/section (or `toggle == false`): switches mode in
    ///   place (`SwitchedInPlace`).
    /// - Otherwise opens Start in `target_mode` (`Opened`).
    pub fn request_toggle_start_surface(
        &mut self,
        target_mode: StartSurfaceMode,
        toggle: bool,
        now_ms: u64,
    ) -> (CoordinatorActions, StartSurfaceToggleOutcome) {
        if self.start_open && toggle && self.start_surface_mode.matches_toggle_target(&target_mode) {
            let actions = self.request_toggle_start(Some(false), now_ms);
            self.last_dismissed_start_surface = None;
            return (actions, StartSurfaceToggleOutcome::Closed);
        }

        if !self.start_open && toggle {
            let recently_dismissed_same = self
                .last_dismissed_start_surface
                .as_ref()
                .is_some_and(|(dismissed_mode, dismissed_at)| {
                    now_ms >= *dismissed_at
                        && now_ms.saturating_sub(*dismissed_at) < SURFACE_TOGGLE_DISMISS_GRACE_MS
                        && dismissed_mode.matches_toggle_target(&target_mode)
                });
            if recently_dismissed_same {
                self.last_dismissed_start_surface = None;
                return (
                    CoordinatorActions::default(),
                    StartSurfaceToggleOutcome::SuppressedRecentDismiss,
                );
            }
        }

        if self.start_open {
            self.start_surface_mode = target_mode;
            self.last_dismissed_start_surface = None;
            return (
                CoordinatorActions::default(),
                StartSurfaceToggleOutcome::SwitchedInPlace,
            );
        }

        let actions = self.request_toggle_start(Some(true), now_ms);
        self.start_surface_mode = target_mode;
        self.last_dismissed_start_surface = None;
        (actions, StartSurfaceToggleOutcome::Opened)
    }

    pub fn request_open_flyout(&mut self, kind: FlyoutKind, now_ms: u64) -> CoordinatorActions {
        self.request_open_flyout_on_monitor(kind, None, now_ms)
    }

    pub fn request_open_flyout_on_monitor(
        &mut self,
        kind: FlyoutKind,
        monitor: Option<&str>,
        now_ms: u64,
    ) -> CoordinatorActions {
        self.flyout_request(kind, monitor, now_ms, false)
    }

    /// Shows `kind` even if it is already up or was just dismissed: used when the request names
    /// what to show, so it must not behave like a second click on the opening button.
    pub fn request_show_flyout_on_monitor(
        &mut self,
        kind: FlyoutKind,
        monitor: Option<&str>,
        now_ms: u64,
    ) -> CoordinatorActions {
        self.flyout_request(kind, monitor, now_ms, true)
    }

    fn flyout_request(
        &mut self,
        kind: FlyoutKind,
        monitor: Option<&str>,
        now_ms: u64,
        explicit: bool,
    ) -> CoordinatorActions {
        let (monitor_suppressed, monitor_fullscreen_overlay) = if monitor == Some("secondary") {
            (
                self.secondary_fullscreen && !self.secondary_fullscreen_overlay_active,
                self.secondary_fullscreen && self.secondary_fullscreen_overlay_active,
            )
        } else {
            (
                self.primary_fullscreen && !self.fullscreen_overlay_active,
                self.primary_fullscreen && self.fullscreen_overlay_active,
            )
        };
        if monitor_suppressed {
            return CoordinatorActions::default();
        }

        let mut actions = CoordinatorActions::default();

        if kind.is_non_activating() {
            if let Some(active) = self.active_flyout {
                if active.is_interactive_click() {
                    return actions;
                }
            }
            if kind == FlyoutKind::Preview && self.start_open && !monitor_fullscreen_overlay {
                return actions;
            }
        } else {
            if !explicit && self.active_flyout == Some(kind) && kind.toggles_on_reclick() {
                let _ = self.close_flyout(&mut actions);
                self.reconcile_fullscreen_overlay_after_close(&mut actions);
                return actions;
            }
            if !explicit
                && self.active_flyout.map_or(true, |a| a.is_non_activating())
                && self.is_debounced(TriggerId::Flyout(kind), now_ms)
            {
                self.reconcile_fullscreen_overlay_after_close(&mut actions);
                return actions;
            }
            let had_start = self.start_open;
            self.close_start(&mut actions);
            if !had_start {
                actions.start_anim_gen = Some(self.next_start_gen());
            }
            actions.hide_start_immediate = true;
            self.last_flyout_opened_ms = Some(now_ms);
        }

        self.active_flyout = Some(kind);
        let gen = self.next_flyout_gen();
        actions.flyout_visible = Some(true);
        actions.flyout_non_activating = Some(kind.is_non_activating());
        actions.emit_flyout_show = true;
        actions.flyout_anim_gen = Some(gen);
        actions
    }

    pub fn request_close_flyout(&mut self) -> CoordinatorActions {
        let mut actions = CoordinatorActions::default();
        let _ = self.close_flyout(&mut actions);
        self.reconcile_fullscreen_overlay_after_close(&mut actions);
        actions
    }

    pub fn request_close_preview(&mut self) -> CoordinatorActions {
        self.request_close_preview_ex(false)
    }

    pub fn request_close_preview_ex(&mut self, keep_fullscreen_overlay: bool) -> CoordinatorActions {
        if self.active_flyout != Some(FlyoutKind::Preview) {
            return CoordinatorActions::default();
        }
        let mut actions = CoordinatorActions::default();
        let _ = self.close_flyout(&mut actions);
        if !keep_fullscreen_overlay {
            self.reconcile_fullscreen_overlay_after_close(&mut actions);
        }
        actions
    }

    pub fn on_start_focus_lost(&mut self, now_ms: u64) -> CoordinatorActions {
        self.on_start_focus_lost_ex(now_ms, false)
    }

    /// Dismisses Start on focus loss. When `focus_moved_to_shell` is `true` (clicking a taskbar
    /// icon/widget or Preview card while Start is open over a fullscreen game), preserves the
    /// revealed fullscreen taskbar so `WM_LBUTTONUP` / `onClick` completes instead of making the
    /// taskbar hit-transparent mid-click.
    pub fn on_start_focus_lost_ex(
        &mut self,
        now_ms: u64,
        focus_moved_to_shell: bool,
    ) -> CoordinatorActions {
        if !self.start_open || self.is_modal_picker_active() {
            return CoordinatorActions::default();
        }
        if let Some(opened_at) = self.last_start_opened_ms {
            if now_ms >= opened_at && (now_ms - opened_at) < START_OPEN_FOCUS_GRACE_MS {
                return CoordinatorActions::default();
            }
        }
        let mut actions = CoordinatorActions::default();
        self.last_dismissed_start_surface = Some((self.start_surface_mode.clone(), now_ms));
        self.close_start(&mut actions);
        self.last_dismissed_ms.insert(TriggerId::Start, now_ms);
        if !focus_moved_to_shell {
            if self.active_flyout == Some(FlyoutKind::Preview) {
                let _ = self.close_flyout(&mut actions);
            }
            self.reconcile_fullscreen_overlay_after_close(&mut actions);
        }
        actions
    }

    pub fn on_flyout_focus_lost(&mut self, now_ms: u64) -> CoordinatorActions {
        self.on_flyout_focus_lost_ex(now_ms, false)
    }

    pub fn on_flyout_focus_lost_ex(
        &mut self,
        now_ms: u64,
        focus_moved_to_taskbar: bool,
    ) -> CoordinatorActions {
        if !self.active_flyout.is_some_and(FlyoutKind::is_interactive_click) {
            return CoordinatorActions::default();
        }
        if let Some(opened_at) = self.last_flyout_opened_ms {
            if now_ms >= opened_at && (now_ms - opened_at) < FLYOUT_OPEN_FOCUS_GRACE_MS {
                return CoordinatorActions::default();
            }
        }
        let mut actions = CoordinatorActions::default();
        if let Some(kind) = self.close_flyout(&mut actions) {
            self.last_dismissed_ms
                .insert(TriggerId::Flyout(kind), now_ms);
        }
        if !focus_moved_to_taskbar {
            self.reconcile_fullscreen_overlay_after_close(&mut actions);
        }
        actions
    }

    /// Collapses a temporarily revealed fullscreen taskbar when focus leaves the taskbar to an
    /// external window (e.g. clicking back into the game) while no Start Menu or Flyout is open.
    pub fn on_taskbar_focus_lost(&mut self, focus_moved_to_shell: bool) -> CoordinatorActions {
        if focus_moved_to_shell || self.start_open || self.active_flyout.is_some() {
            return CoordinatorActions::default();
        }
        let mut actions = CoordinatorActions::default();
        self.reconcile_fullscreen_overlay_after_close(&mut actions);
        actions
    }

    pub fn on_global_mouse_down(
        &mut self,
        x: i32,
        y: i32,
        active_shell_rects: &[PixelRect],
        now_ms: u64,
    ) -> CoordinatorActions {
        if !self.has_open_overlay() {
            return CoordinatorActions::default();
        }
        if active_shell_rects.iter().any(|r| r.contains(x, y)) {
            return CoordinatorActions::default();
        }

        let mut actions = CoordinatorActions::default();
        if self.start_open && !self.is_modal_picker_active() {
            self.last_dismissed_start_surface = Some((self.start_surface_mode.clone(), now_ms));
            self.close_start(&mut actions);
            self.last_dismissed_ms.insert(TriggerId::Start, now_ms);
        }
        if let Some(kind) = self.close_flyout(&mut actions) {
            self.last_dismissed_ms
                .insert(TriggerId::Flyout(kind), now_ms);
        }
        self.reconcile_fullscreen_overlay_after_close(&mut actions);
        actions
    }

    /// Updates per-monitor fullscreen suppression independently for primary and secondary displays.
    /// Explicitly opened fullscreen overlays (`fullscreen_overlay_active`) are preserved rather
    /// than force-closed when fullscreen remains/re-asserts active.
    pub fn set_monitor_fullscreen(
        &mut self,
        primary: bool,
        secondary: bool,
        _now_ms: u64,
    ) -> CoordinatorActions {
        if primary == self.primary_fullscreen && secondary == self.secondary_fullscreen {
            return CoordinatorActions::default();
        }

        let mut actions = CoordinatorActions::default();

        if primary != self.primary_fullscreen {
            self.primary_fullscreen = primary;
            self.fullscreen_suppressed = primary;
            if primary {
                if !self.fullscreen_overlay_active {
                    actions.taskbar_visible = Some(false);
                    self.close_start(&mut actions);
                    let _ = self.close_flyout(&mut actions);
                    actions.hide_start_immediate = true;
                    if actions.start_anim_gen.is_none() {
                        actions.start_anim_gen = Some(self.next_start_gen());
                    }
                    actions.hide_flyout_immediate = true;
                    if actions.flyout_anim_gen.is_none() {
                        actions.flyout_anim_gen = Some(self.next_flyout_gen());
                    }
                }
            } else {
                let was_overlay = self.fullscreen_overlay_active;
                self.fullscreen_overlay_active = false;
                if !was_overlay {
                    actions.taskbar_visible = Some(true);
                }
            }
        }

        if secondary != self.secondary_fullscreen {
            self.secondary_fullscreen = secondary;
            if secondary {
                if !self.secondary_fullscreen_overlay_active {
                    actions.secondary_taskbar_visible = Some(false);
                    if self.start_target_monitor.as_deref() == Some("secondary") {
                        self.close_start(&mut actions);
                        actions.hide_start_immediate = true;
                        if actions.start_anim_gen.is_none() {
                            actions.start_anim_gen = Some(self.next_start_gen());
                        }
                    }
                }
            } else {
                let was_overlay = self.secondary_fullscreen_overlay_active;
                self.secondary_fullscreen_overlay_active = false;
                if !was_overlay {
                    actions.secondary_taskbar_visible = Some(true);
                }
            }
        }

        actions
    }

    /// Single-authority per-monitor fullscreen re-evaluation (AD-6).
    pub fn reevaluate_fullscreen_per_monitor(
        &mut self,
        state: MonitorFullscreenState,
        now_ms: u64,
    ) -> CoordinatorActions {
        self.set_monitor_fullscreen(state.primary, state.secondary, now_ms)
    }

    /// Single-authority per-monitor fullscreen re-evaluation that freezes underlying fullscreen
    /// state while TestBar itself owns foreground focus (`fg_is_own_process == true`, e.g. Start
    /// or Flyout open or mid-exit animation), eliminating 650ms poller desync over fullscreen games.
    pub fn reevaluate_fullscreen_per_monitor_with_fg(
        &mut self,
        state: MonitorFullscreenState,
        fg_is_own_process: bool,
        now_ms: u64,
    ) -> CoordinatorActions {
        if fg_is_own_process {
            return CoordinatorActions::default();
        }
        self.set_monitor_fullscreen(state.primary, state.secondary, now_ms)
    }

    pub fn set_fullscreen(&mut self, is_fullscreen: bool) -> CoordinatorActions {
        self.on_fullscreen_changed(is_fullscreen)
    }

    pub fn on_fullscreen_changed(&mut self, is_fullscreen: bool) -> CoordinatorActions {
        self.set_monitor_fullscreen(is_fullscreen, self.secondary_fullscreen, 0)
    }

    /// Single-authority fullscreen re-evaluation (AD-6).
    /// Always classifies via `classify_fullscreen` and transitions suppression state cleanly.
    pub fn reevaluate_fullscreen(
        &mut self,
        notification_state: NotificationState,
        foreground: Option<&ForegroundWindowInfo>,
        primary_monitor: PixelRect,
    ) -> CoordinatorActions {
        let is_fullscreen = classify_fullscreen(notification_state, foreground, primary_monitor);
        self.on_fullscreen_changed(is_fullscreen)
    }

    /// Handles `ABN_FULLSCREENAPP` hints strictly as an immediate trigger to re-evaluate
    /// `classify_fullscreen`, never trusting raw `lparam` (`_hint_entering`) on its own.
    pub fn on_appbar_fullscreen_hint(
        &mut self,
        _hint_entering: bool,
        notification_state: NotificationState,
        foreground: Option<&ForegroundWindowInfo>,
        primary_monitor: PixelRect,
    ) -> CoordinatorActions {
        self.reevaluate_fullscreen(notification_state, foreground, primary_monitor)
    }

    /// Bounds updates (`resize_taskbar_dock`, `set_bar_mode`) must never force
    /// `taskbar` visible when fullscreen suppression is active.
    pub fn on_taskbar_bounds_updated(&self) -> CoordinatorActions {
        CoordinatorActions::default()
    }
}

/// RAII guard that suppresses Start Menu focus-loss dismissal while a native
/// modal file/folder picker dialog is open, guaranteeing cleanup even on panic.
pub struct ModalPickerGuard<'a> {
    coordinator: &'a Mutex<WindowCoordinator>,
}

impl<'a> ModalPickerGuard<'a> {
    pub fn acquire(coordinator: &'a Mutex<WindowCoordinator>) -> Self {
        let mut guard = coordinator.lock().unwrap_or_else(|e| e.into_inner());
        guard.begin_modal_picker();
        drop(guard);
        Self { coordinator }
    }
}

impl Drop for ModalPickerGuard<'_> {
    fn drop(&mut self) {
        let mut guard = self.coordinator.lock().unwrap_or_else(|e| e.into_inner());
        guard.end_modal_picker();
    }
}

// ---------------------------------------------------------------------------
// Authoritative Alt+Tab Window Switcher Session & DPI+TextScale Layout (`AD-12`)
// ---------------------------------------------------------------------------

/// Computes balanced column count for the Alt+Tab window grid (always `1` in compact list mode).
pub fn compute_alttab_grid_columns(
    item_count: usize,
    compact_mode: bool,
    max_cols_fit: usize,
) -> usize {
    if compact_mode || item_count == 0 {
        return 1;
    }
    let max_cols = max_cols_fit.clamp(1, 5);
    match item_count {
        1..=4 => item_count.min(max_cols).max(1),
        5..=6 => 3usize.min(max_cols).max(1),
        7..=8 => 4usize.min(max_cols).max(1),
        _ => max_cols,
    }
}

/// Computes the centered physical pixel rectangle, effective scale factor (`dpi * TextScaleFactor`),
/// and authoritative grid column count for the `alttab` overlay on `monitor`.
pub fn compute_alttab_overlay_rect(
    item_count: usize,
    compact_mode: bool,
    monitor: &MonitorWorkArea,
    text_scale: f64,
) -> (PixelRect, f64, usize) {
    let sf = compute_effective_scale(monitor.dpi, text_scale);
    let wa = monitor.effective_work_area(1080);

    let wa_w = wa.width().max(320);
    let wa_h = wa.height().max(220);
    let max_logical_w = ((wa_w as f64) / sf - 32.0).max(320.0);
    let max_logical_h = ((wa_h as f64) / sf - 32.0).max(200.0);

    // Root outer gutter (16px per side = 32px, matching `--pad-flyout` / `.alttab-root`)
    // + `.alttab-shell` border (1px per side = 2px) + shell padding (16px per side = 32px) + header (36px)
    let outer_gutter = 32.0;
    let shell_border = 2.0;
    let shell_pad = 32.0;
    let header_block = 36.0;

    let (logical_w, logical_h, columns) = if compact_mode {
        let cols = 1usize;
        let w = 500.0_f64.min(max_logical_w).max(320.0);
        let body_h = if item_count == 0 {
            128.0
        } else {
            let row_h = 44.0;
            let gap = 4.0;
            (item_count as f64) * row_h + ((item_count.saturating_sub(1)) as f64) * gap
        };
        let h = (outer_gutter + shell_border + shell_pad + header_block + body_h)
            .min(max_logical_h.min(620.0))
            .max(200.0);
        (w, h, cols)
    } else {
        let card_w = 224.0;
        let card_h = 152.0;
        let gap = 10.0;
        let max_cols_fit = (((max_logical_w - outer_gutter - shell_border - shell_pad + gap)
            / (card_w + gap))
            .floor() as usize)
            .clamp(1, 5);
        let cols = compute_alttab_grid_columns(item_count, false, max_cols_fit);
        let rows = if item_count == 0 {
            1
        } else {
            (item_count + cols - 1) / cols
        };
        let grid_w = if item_count == 0 {
            420.0
        } else {
            (cols as f64) * card_w + ((cols.saturating_sub(1)) as f64) * gap
        };
        let grid_h = if item_count == 0 {
            132.0
        } else {
            (rows as f64) * card_h + ((rows.saturating_sub(1)) as f64) * gap
        };
        let w = (outer_gutter + shell_border + shell_pad + grid_w)
            .min(max_logical_w)
            .max(320.0);
        let h = (outer_gutter + shell_border + shell_pad + header_block + grid_h)
            .min(max_logical_h.min(720.0))
            .max(220.0);
        (w, h, cols)
    };

    let max_w_px = (wa_w - 16).max(240);
    let max_h_px = (wa_h - 16).max(160);
    let w_px = ((logical_w * sf).round() as i32).clamp(240.min(max_w_px), max_w_px);
    let h_px = ((logical_h * sf).round() as i32).clamp(160.min(max_h_px), max_h_px);

    let left = wa.left + (wa_w - w_px) / 2;
    let top = wa.top + (wa_h - h_px) / 2;
    (PixelRect::new(left, top, left + w_px, top + h_px), sf, columns)
}

/// Serializable authoritative Alt+Tab session snapshot pushed to `AltTabView`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AltTabSessionPayload {
    pub active: bool,
    pub session_id: u64,
    pub items: Vec<crate::windows_tracker::AltTabWindowItem>,
    pub selected_index: Option<usize>,
    pub selected_hwnd: Option<isize>,
    pub columns: usize,
    pub compact_mode: bool,
    pub current_monitor_only: bool,
    pub active_monitor_id: String,
}

/// Focus-loss grace window in milliseconds immediately after opening `alttab` so transient
/// WebView2 / elevated-window focus handoff jitter never immediately cancels the switcher.
pub const ALTTAB_OPEN_FOCUS_GRACE_MS: u64 = 160;
/// Delay in milliseconds before visually showing `alttab` & `alttab-thumbs` on the first `Alt+Tab`
/// tap so quick switches (`< 110ms`) commit cleanly with zero visual flash.
pub const ALTTAB_REVEAL_DELAY_MS: u64 = 110;

/// Pure, authoritative Rust state machine for the Window Switcher (`Alt+Tab` / `Alt+Shift+Tab`).
/// Owns MRU items, active selection, grid columns, compact/monitor scope, and directional wrap so
/// even a sub-frame Alt+Tab quick tap commits the exact selected window deterministically (`AD-11`).
#[derive(Debug, Clone)]
pub struct AltTabSession {
    active: bool,
    revealed: bool,
    session_id: u64,
    opened_at_ms: u64,
    items: Vec<crate::windows_tracker::AltTabWindowItem>,
    selected_index: Option<usize>,
    columns: usize,
    compact_mode: bool,
    current_monitor_only: bool,
    active_monitor_id: String,
    overlay_rect_px: Option<PixelRect>,
    effective_scale: f64,
}

impl Default for AltTabSession {
    fn default() -> Self {
        Self::new()
    }
}

impl AltTabSession {
    pub fn new() -> Self {
        Self {
            active: false,
            revealed: false,
            session_id: 0,
            opened_at_ms: 0,
            items: Vec::new(),
            selected_index: None,
            columns: 1,
            compact_mode: false,
            current_monitor_only: false,
            active_monitor_id: String::new(),
            overlay_rect_px: None,
            effective_scale: 1.0,
        }
    }

    pub fn is_revealed(&self) -> bool {
        self.active && self.revealed
    }

    /// Marks `session_id` visually revealed on screen and anchors `opened_at_ms` so the
    /// focus-loss grace covers the reveal transition rather than hidden prewarm time.
    pub fn mark_revealed(&mut self, session_id: u64, now_ms: u64) -> bool {
        if !self.active || self.session_id != session_id || self.revealed {
            return false;
        }
        self.revealed = true;
        self.opened_at_ms = now_ms;
        true
    }

    /// Returns `true` when `WindowEvent::Focused(false)` on `alttab` should cancel the session
    /// (active, already revealed session past the `ALTTAB_OPEN_FOCUS_GRACE_MS` startup grace window).
    pub fn should_cancel_on_focus_lost(&self, now_ms: u64) -> bool {
        if !self.active || !self.revealed {
            return false;
        }
        now_ms >= self.opened_at_ms
            && now_ms.saturating_sub(self.opened_at_ms) >= ALTTAB_OPEN_FOCUS_GRACE_MS
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn session_id(&self) -> u64 {
        self.session_id
    }

    pub fn compact_mode(&self) -> bool {
        self.compact_mode
    }

    pub fn current_monitor_only(&self) -> bool {
        self.current_monitor_only
    }

    pub fn active_monitor_id(&self) -> &str {
        &self.active_monitor_id
    }

    pub fn overlay_rect_px(&self) -> Option<PixelRect> {
        self.overlay_rect_px
    }

    pub fn items(&self) -> &[crate::windows_tracker::AltTabWindowItem] {
        &self.items
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected_index
    }

    pub fn selected_hwnd(&self) -> Option<isize> {
        self.selected_index
            .and_then(|idx| self.items.get(idx))
            .map(|item| item.hwnd)
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    pub fn snapshot(&self) -> AltTabSessionPayload {
        AltTabSessionPayload {
            active: self.active,
            session_id: self.session_id,
            items: self.items.clone(),
            selected_index: self.selected_index,
            selected_hwnd: self.selected_hwnd(),
            columns: self.columns,
            compact_mode: self.compact_mode,
            current_monitor_only: self.current_monitor_only,
            active_monitor_id: self.active_monitor_id.clone(),
        }
    }

    /// Starts a fresh Alt+Tab session with MRU-ordered `items`.
    /// Initial selection: forward -> index `1`, reverse -> `len - 1`, 1 item -> `0`, 0 items -> `None`.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        items: Vec<crate::windows_tracker::AltTabWindowItem>,
        reverse: bool,
        columns: usize,
        compact_mode: bool,
        current_monitor_only: bool,
        active_monitor_id: String,
        overlay_rect_px: PixelRect,
        effective_scale: f64,
        opened_at_ms: u64,
    ) -> AltTabSessionPayload {
        self.session_id = self.session_id.wrapping_add(1).max(1);
        self.opened_at_ms = opened_at_ms;
        self.active = true;
        self.revealed = false;
        self.selected_index = match items.len() {
            0 => None,
            1 => Some(0),
            n => Some(if reverse { n - 1 } else { 1 }),
        };
        self.items = items;
        self.columns = if compact_mode { 1 } else { columns.max(1) };
        self.compact_mode = compact_mode;
        self.current_monitor_only = current_monitor_only;
        self.active_monitor_id = active_monitor_id;
        self.overlay_rect_px = Some(overlay_rect_px);
        self.effective_scale = effective_scale;
        self.snapshot()
    }

    /// Steps selection forward (`Tab`) or backward (`Shift+Tab`) with wrap-around.
    pub fn step(&mut self, reverse: bool) -> AltTabSessionPayload {
        if !self.active {
            return self.snapshot();
        }
        let n = self.items.len();
        self.selected_index = match n {
            0 => None,
            1 => Some(0),
            _ => {
                let cur = self.selected_index.unwrap_or(0).min(n - 1);
                if reverse {
                    Some((cur + n - 1) % n)
                } else {
                    Some((cur + 1) % n)
                }
            }
        };
        self.snapshot()
    }

    /// Moves selection in 2D grid mode (`columns > 1`) or 1-column compact list mode (`columns == 1`).
    pub fn navigate(&mut self, direction: crate::win_shell::AltTabDirection) -> Option<AltTabSessionPayload> {
        if !self.active {
            return None;
        }
        let n = self.items.len();
        if n == 0 {
            self.selected_index = None;
            return Some(self.snapshot());
        }
        if n == 1 {
            self.selected_index = Some(0);
            return Some(self.snapshot());
        }

        let cur = self.selected_index.unwrap_or(0).min(n - 1);
        let cols = if self.compact_mode {
            1
        } else {
            self.columns.max(1)
        };

        let next = match direction {
            crate::win_shell::AltTabDirection::Left => (cur + n - 1) % n,
            crate::win_shell::AltTabDirection::Right => (cur + 1) % n,
            crate::win_shell::AltTabDirection::Up => {
                if cols <= 1 {
                    (cur + n - 1) % n
                } else if cur >= cols {
                    cur - cols
                } else {
                    let last_row = (n - 1) / cols;
                    let col = cur % cols;
                    let candidate = last_row * cols + col;
                    if candidate < n {
                        candidate
                    } else {
                        n - 1
                    }
                }
            }
            crate::win_shell::AltTabDirection::Down => {
                if cols <= 1 {
                    (cur + 1) % n
                } else if cur + cols < n {
                    cur + cols
                } else {
                    let cur_row = cur / cols;
                    let last_row = (n - 1) / cols;
                    if cur_row < last_row {
                        n - 1
                    } else {
                        cur % cols
                    }
                }
            }
        };

        self.selected_index = Some(next);
        Some(self.snapshot())
    }

    /// Updates authoritative selection by hovered/focused HWND.
    pub fn select_hwnd(&mut self, hwnd: isize) -> bool {
        if !self.active || hwnd == 0 {
            return false;
        }
        if let Some(pos) = self.items.iter().position(|w| w.hwnd == hwnd) {
            self.selected_index = Some(pos);
            true
        } else {
            false
        }
    }

    /// Updates layout geometry & columns (e.g. after closing a card in place).
    pub fn update_layout(&mut self, columns: usize, overlay_rect_px: PixelRect, effective_scale: f64) {
        self.columns = if self.compact_mode { 1 } else { columns.max(1) };
        self.overlay_rect_px = Some(overlay_rect_px);
        self.effective_scale = effective_scale;
    }

    /// Removes `hwnd` from the active session and clamps selection cleanly to a neighbor (or `None`).
    /// Returns `true` if `hwnd` was found and removed.
    pub fn remove_hwnd(&mut self, hwnd: isize) -> bool {
        if !self.active || hwnd == 0 {
            return false;
        }
        let Some(pos) = self.items.iter().position(|w| w.hwnd == hwnd) else {
            return false;
        };
        self.items.remove(pos);
        if self.items.is_empty() {
            self.selected_index = None;
        } else if let Some(sel) = self.selected_index {
            if pos < sel {
                self.selected_index = Some(sel - 1);
            } else if pos == sel {
                self.selected_index = Some(sel.min(self.items.len() - 1));
            }
        }
        true
    }

    /// Closes the session and clears active state immediately.
    pub fn close(&mut self) {
        self.active = false;
        self.revealed = false;
        self.items.clear();
        self.selected_index = None;
        self.overlay_rect_px = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon_1080p() -> PixelRect {
        PixelRect::new(0, 0, 1920, 1080)
    }

    #[test]
    fn flyout_kind_serde_canonical_and_legacy_aliases() {
        assert_eq!(
            serde_json::from_str::<FlyoutKind>("\"quick\"").unwrap(),
            FlyoutKind::Sound
        );
        assert_eq!(
            serde_json::from_str::<FlyoutKind>("\"ctx_app\"").unwrap(),
            FlyoutKind::ContextApp
        );
        assert_eq!(
            serde_json::from_str::<FlyoutKind>("\"ctx_taskbar\"").unwrap(),
            FlyoutKind::ContextBar
        );

        let canonical_cases = [
            ("\"preview\"", FlyoutKind::Preview),
            ("\"tray\"", FlyoutKind::Tray),
            ("\"sound\"", FlyoutKind::Sound),
            ("\"calendar\"", FlyoutKind::Calendar),
            ("\"weather\"", FlyoutKind::Weather),
            ("\"battery\"", FlyoutKind::Battery),
            ("\"network\"", FlyoutKind::Network),
            ("\"telemetry\"", FlyoutKind::Telemetry),
            ("\"context_app\"", FlyoutKind::ContextApp),
            ("\"context_bar\"", FlyoutKind::ContextBar),
        ];
        for (raw, expected) in canonical_cases {
            let parsed: FlyoutKind = serde_json::from_str(raw).unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(serde_json::to_string(&expected).unwrap(), raw);
        }

        assert!(serde_json::from_str::<FlyoutKind>("\"osd\"").is_err());
        assert!(serde_json::from_str::<FlyoutKind>("\"unknown_kind\"").is_err());
    }

    #[test]
    fn hover_preview_does_not_preempt_click_flyouts() {
        let click_kinds = [
            FlyoutKind::Tray,
            FlyoutKind::Sound,
            FlyoutKind::Calendar,
            FlyoutKind::Weather,
            FlyoutKind::Battery,
            FlyoutKind::Network,
            FlyoutKind::Telemetry,
            FlyoutKind::ContextApp,
            FlyoutKind::ContextBar,
        ];

        for active_kind in click_kinds {
            let mut coord = WindowCoordinator::new();
            let open_act = coord.request_open_flyout(active_kind, 1000);
            assert_eq!(open_act.flyout_visible, Some(true));
            assert_eq!(open_act.flyout_non_activating, Some(false));
            assert_eq!(coord.active_flyout(), Some(active_kind));

            let preview_act = coord.request_open_flyout(FlyoutKind::Preview, 1050);
            assert_eq!(preview_act, CoordinatorActions::default());
            assert_eq!(coord.active_flyout(), Some(active_kind));
        }
    }

    #[test]
    fn naming_what_to_show_never_toggles_or_debounces_the_flyout() {
        let mut coord = WindowCoordinator::new();
        let _ = coord.request_open_flyout(FlyoutKind::Tray, 500);

        // The `^` window is up: one icon's menu replaces its content instead of closing it.
        let again = coord.request_show_flyout_on_monitor(FlyoutKind::Tray, None, 600);
        assert_eq!(again.flyout_visible, Some(true));
        assert!(again.emit_flyout_show);
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Tray));

        // Just dismissed: the debounce that swallows a plain re-click does not apply either.
        let _ = coord.request_open_flyout(FlyoutKind::Tray, 700);
        assert_eq!(coord.active_flyout(), None);
        let shown = coord.request_show_flyout_on_monitor(FlyoutKind::Tray, None, 710);
        assert_eq!(shown.flyout_visible, Some(true));
    }

    #[test]
    fn preview_non_activating_and_preempted_by_click_flyout() {
        let mut coord = WindowCoordinator::new();

        let prev = coord.request_open_flyout(FlyoutKind::Preview, 500);
        assert_eq!(prev.flyout_visible, Some(true));
        assert_eq!(prev.flyout_non_activating, Some(true));
        assert!(prev.emit_flyout_show);

        let sound = coord.request_open_flyout(FlyoutKind::Sound, 600);
        assert_eq!(sound.flyout_visible, Some(true));
        assert_eq!(sound.flyout_non_activating, Some(false));
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Sound));

        // Re-clicking same toggleable flyout closes it
        let closed = coord.request_open_flyout(FlyoutKind::Sound, 700);
        assert_eq!(closed.flyout_visible, Some(false));
        assert!(closed.emit_flyout_hide);
        assert_eq!(coord.active_flyout(), None);

        // Context menus stay open and reposition on re-request
        let ctx1 = coord.request_open_flyout(FlyoutKind::ContextApp, 900);
        assert!(ctx1.emit_flyout_show);
        let ctx2 = coord.request_open_flyout(FlyoutKind::ContextApp, 950);
        assert!(ctx2.emit_flyout_show);
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::ContextApp));
    }

    #[test]
    fn weather_and_battery_flyouts_are_interactive_and_toggle_on_reclick() {
        for kind in [
            FlyoutKind::Weather,
            FlyoutKind::Battery,
            FlyoutKind::Network,
            FlyoutKind::Telemetry,
        ] {
            assert!(!kind.is_non_activating());
            assert!(kind.is_interactive_click());
            assert!(kind.toggles_on_reclick());

            let mut coord = WindowCoordinator::new();
            let _ = coord.request_toggle_start(Some(true), 100);
            let opened = coord.request_open_flyout(kind, 200);
            assert_eq!(opened.start_visible, Some(false));
            assert_eq!(opened.flyout_visible, Some(true));
            assert_eq!(opened.flyout_non_activating, Some(false));
            assert!(opened.emit_flyout_show);
            assert_eq!(coord.active_flyout(), Some(kind));

            let toggled_off = coord.request_open_flyout(kind, 250);
            assert_eq!(toggled_off.flyout_visible, Some(false));
            assert!(toggled_off.emit_flyout_hide);
            assert_eq!(coord.active_flyout(), None);

            let reopened = coord.request_open_flyout(kind, 300);
            assert_eq!(reopened.flyout_visible, Some(true));
            assert_eq!(coord.active_flyout(), Some(kind));

            let blurred = coord.on_flyout_focus_lost(300 + FLYOUT_OPEN_FOCUS_GRACE_MS);
            assert_eq!(blurred.flyout_visible, Some(false));
            assert_eq!(coord.active_flyout(), None);

            assert_eq!(
                coord.request_open_flyout(kind, 300 + FLYOUT_OPEN_FOCUS_GRACE_MS + 50),
                CoordinatorActions::default()
            );
        }
    }

    #[test]
    fn focus_loss_anti_double_toggle_debounce() {
        let mut coord = WindowCoordinator::new();

        // Start focus-loss debounce
        let opened = coord.request_toggle_start(None, 1000);
        assert_eq!(opened.start_visible, Some(true));
        assert!(coord.is_start_open());

        let dismissed = coord.on_start_focus_lost(2000);
        assert_eq!(dismissed.start_visible, Some(false));
        assert_eq!(dismissed.emit_start_state, Some(false));
        assert!(!coord.is_start_open());

        // Re-click at t + 100ms (< 180ms) is suppressed
        assert_eq!(
            coord.request_toggle_start(None, 2100),
            CoordinatorActions::default()
        );
        assert!(!coord.is_start_open());

        // Re-click at t + 179ms (< 180ms) is still suppressed
        assert_eq!(
            coord.request_toggle_start(None, 2179),
            CoordinatorActions::default()
        );

        // Re-click at t + 180ms succeeds
        let reopened = coord.request_toggle_start(None, 2180);
        assert_eq!(reopened.start_visible, Some(true));
        assert!(coord.is_start_open());

        // Interactive flyout focus-loss debounce (per trigger)
        let sound_open = coord.request_open_flyout(FlyoutKind::Sound, 3000);
        assert_eq!(sound_open.start_visible, Some(false));
        assert_eq!(sound_open.flyout_visible, Some(true));

        let sound_blur = coord.on_flyout_focus_lost(4000);
        assert_eq!(sound_blur.flyout_visible, Some(false));
        assert!(sound_blur.emit_flyout_hide);

        // Re-click Sound at t + 100ms suppressed
        assert_eq!(
            coord.request_open_flyout(FlyoutKind::Sound, 4100),
            CoordinatorActions::default()
        );
        assert_eq!(coord.active_flyout(), None);

        // Different trigger (Calendar) at t + 100ms is NOT blocked by Sound debounce
        let cal = coord.request_open_flyout(FlyoutKind::Calendar, 4100);
        assert_eq!(cal.flyout_visible, Some(true));
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Calendar));
        let _ = coord.request_close_flyout();

        // Sound at t + 180ms succeeds
        let sound_again = coord.request_open_flyout(FlyoutKind::Sound, 4180);
        assert_eq!(sound_again.flyout_visible, Some(true));
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Sound));
    }

    #[test]
    fn modal_picker_guard_suppresses_start_dismissal_and_survives_panic() {
        let mutex = Mutex::new(WindowCoordinator::new());
        {
            let mut c = mutex.lock().unwrap();
            let _ = c.request_toggle_start(Some(true), 100);
            assert!(c.is_start_open());
        }

        // Normal guard lifetime (past 200ms post-open grace window)
        {
            let _guard = ModalPickerGuard::acquire(&mutex);
            let mut c = mutex.lock().unwrap();
            assert!(c.is_modal_picker_active());
            assert_eq!(c.on_start_focus_lost(400), CoordinatorActions::default());
            assert_eq!(
                c.on_global_mouse_down(10, 10, &[PixelRect::new(500, 500, 800, 800)], 410),
                CoordinatorActions::default()
            );
            assert!(c.is_start_open());
        }
        assert!(!mutex.lock().unwrap().is_modal_picker_active());

        // Panic inside guarded scope must still end modal state
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = ModalPickerGuard::acquire(&mutex);
            assert!(mutex.lock().unwrap().is_modal_picker_active());
            panic!("simulated picker panic");
        }));
        assert!(res.is_err());

        let mut c = mutex.lock().unwrap();
        assert!(!c.is_modal_picker_active());
        let dismissed = c.on_start_focus_lost(500);
        assert_eq!(dismissed.start_visible, Some(false));
        assert!(!c.is_start_open());
    }

    #[test]
    fn fullscreen_suppression_hides_surfaces_and_bounds_update_does_not_leak() {
        let mut coord = WindowCoordinator::new();
        let _ = coord.request_toggle_start(Some(true), 100);
        assert!(coord.should_show_taskbar());

        let enter_fs = coord.on_fullscreen_changed(true);
        assert_eq!(enter_fs.taskbar_visible, Some(false));
        assert_eq!(enter_fs.start_visible, Some(false));
        assert_eq!(enter_fs.emit_start_state, Some(false));
        assert!(coord.is_fullscreen_suppressed());
        assert!(!coord.should_show_taskbar());

        // Bounds update while fullscreen suppressed must NOT force taskbar visible
        let bounds_act = coord.on_taskbar_bounds_updated();
        assert_eq!(bounds_act.taskbar_visible, None);
        assert!(!coord.should_show_taskbar());

        // Leaving fullscreen restores taskbar visibility
        let exit_fs = coord.on_fullscreen_changed(false);
        assert_eq!(exit_fs.taskbar_visible, Some(true));
        assert!(!coord.is_fullscreen_suppressed());
        assert!(coord.should_show_taskbar());
    }

    #[test]
    fn global_mouse_down_dismisses_only_when_outside_active_shell_rects() {
        let mut coord = WindowCoordinator::new();
        let taskbar_rect = PixelRect::new(600, 1016, 1320, 1080);
        let start_rect = PixelRect::new(420, 340, 1500, 1000);

        let _ = coord.request_toggle_start(Some(true), 100);

        // Inside start -> ignored
        assert_eq!(
            coord.on_global_mouse_down(500, 500, &[taskbar_rect, start_rect], 150),
            CoordinatorActions::default()
        );
        assert!(coord.is_start_open());

        // Inside taskbar -> ignored
        assert_eq!(
            coord.on_global_mouse_down(700, 1050, &[taskbar_rect, start_rect], 160),
            CoordinatorActions::default()
        );
        assert!(coord.is_start_open());

        // Outside all shell rects -> dismissed + debounced
        let act = coord.on_global_mouse_down(50, 50, &[taskbar_rect, start_rect], 200);
        assert_eq!(act.start_visible, Some(false));
        assert!(!coord.is_start_open());
        assert_eq!(
            coord.request_toggle_start(None, 300),
            CoordinatorActions::default()
        );
    }

    #[test]
    fn classify_fullscreen_strict_matrix() {
        let mon = mon_1080p();

        // Explicit D3D fullscreen and presentation mode always return true
        assert!(classify_fullscreen(
            NotificationState::RunningD3dFullScreen,
            None,
            mon
        ));
        assert!(classify_fullscreen(
            NotificationState::PresentationMode,
            None,
            mon
        ));

        // QUNS_BUSY alone must NOT trigger fullscreen
        assert!(!classify_fullscreen(NotificationState::Busy, None, mon));

        let borderless_game = ForegroundWindowInfo {
            visible: true,
            is_own_process: false,
            class_name: "UnrealWindow".to_string(),
            style: 0x9000_0000, // WS_POPUP | WS_VISIBLE (no WS_CAPTION, no WS_THICKFRAME)
            rect: mon,
        };
        assert!(classify_fullscreen(
            NotificationState::AcceptsNotifications,
            Some(&borderless_game),
            mon
        ));

        // Borderless window with WS_BORDER only (not full WS_CAPTION) is still borderless fullscreen
        let ws_border_only = ForegroundWindowInfo {
            style: 0x0080_0000,
            ..borderless_game.clone()
        };
        assert!(classify_fullscreen(
            NotificationState::AcceptsNotifications,
            Some(&ws_border_only),
            mon
        ));

        // Normal maximized window with WS_CAPTION returns false
        let with_caption = ForegroundWindowInfo {
            style: WS_CAPTION_FLAG,
            ..borderless_game.clone()
        };
        assert!(!classify_fullscreen(
            NotificationState::Busy,
            Some(&with_caption),
            mon
        ));

        // Window with WS_THICKFRAME returns false
        let with_thickframe = ForegroundWindowInfo {
            style: WS_THICKFRAME_FLAG,
            ..borderless_game.clone()
        };
        assert!(!classify_fullscreen(
            NotificationState::AcceptsNotifications,
            Some(&with_thickframe),
            mon
        ));

        // Shell desktop / taskbar windows return false
        for shell_cls in ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
            let shell = ForegroundWindowInfo {
                class_name: shell_cls.to_string(),
                ..borderless_game.clone()
            };
            assert!(!classify_fullscreen(
                NotificationState::AcceptsNotifications,
                Some(&shell),
                mon
            ));
        }

        // Own process returns false
        let own = ForegroundWindowInfo {
            is_own_process: true,
            ..borderless_game.clone()
        };
        assert!(!classify_fullscreen(
            NotificationState::AcceptsNotifications,
            Some(&own),
            mon
        ));

        // Invisible window returns false
        let hidden = ForegroundWindowInfo {
            visible: false,
            ..borderless_game.clone()
        };
        assert!(!classify_fullscreen(
            NotificationState::AcceptsNotifications,
            Some(&hidden),
            mon
        ));

        // Non-covering window returns false
        let partial = ForegroundWindowInfo {
            rect: PixelRect::new(0, 0, 1280, 720),
            ..borderless_game
        };
        assert!(!classify_fullscreen(
            NotificationState::AcceptsNotifications,
            Some(&partial),
            mon
        ));
    }

    #[test]
    fn compute_appbar_rect_scales_across_dpis_and_modes() {
        let mon = mon_1080p();

        // Locked 58px taskbar (67px Dock = 58 + 9 float, 58px Edge) across 100%..=225% DPI
        let cases = [
            (96, BarMode::Dock, 67),
            (120, BarMode::Dock, 84),
            (144, BarMode::Dock, 101),
            (168, BarMode::Dock, 117),
            (192, BarMode::Dock, 134),
            (216, BarMode::Dock, 151),
            (0, BarMode::Dock, 67),
            (96, BarMode::Edge, 58),
            (120, BarMode::Edge, 73),
            (144, BarMode::Edge, 87),
            (168, BarMode::Edge, 102),
            (192, BarMode::Edge, 116),
            (216, BarMode::Edge, 131),
            (0, BarMode::Edge, 58),
        ];

        for (dpi, mode, expected_h) in cases {
            let r = compute_appbar_rect(mon, dpi, mode);
            assert_eq!(r.left, mon.left);
            assert_eq!(r.right, mon.right);
            assert_eq!(r.bottom, mon.bottom);
            assert_eq!(r.top, mon.bottom - expected_h);
            assert_eq!(r.height(), expected_h);
        }
    }

    #[test]
    fn tauri_conf_json_hardening_invariants() {
        let raw = include_str!("../tauri.conf.json");
        let conf: serde_json::Value =
            serde_json::from_str(raw).expect("tauri.conf.json must be valid JSON");

        let windows = conf["app"]["windows"]
            .as_array()
            .expect("app.windows must be an array");
        assert_eq!(windows.len(), 10, "expected exactly 10 pre-warmed PrismBar 2.0 windows (AD-9 §1 + settings)");

        for expected_label in SHELL_WINDOW_LABELS {
            let win = windows
                .iter()
                .find(|w| w["label"].as_str() == Some(*expected_label))
                .unwrap_or_else(|| panic!("missing window '{expected_label}'"));
            assert_eq!(win["resizable"].as_bool(), Some(false), "{expected_label} must have resizable: false");
            assert_eq!(win["decorations"].as_bool(), Some(false), "{expected_label} must have decorations: false");
            assert_eq!(win["transparent"].as_bool(), Some(true), "{expected_label} must have transparent: true");
            assert_eq!(win["shadow"].as_bool(), Some(false), "{expected_label} must have shadow: false");
            assert_eq!(win["visible"].as_bool(), Some(false), "{expected_label} must start pre-warmed visible: false");

            if is_desktop_window_label(expected_label) {
                let expected_dnd = *expected_label != SETTINGS_WINDOW_LABEL;
                assert_eq!(win["dragDropEnabled"].as_bool(), Some(expected_dnd), "{expected_label} desktop window dragDropEnabled mismatch");
                assert_eq!(win["alwaysOnTop"].as_bool(), Some(false), "{expected_label} desktop window must default alwaysOnTop: false");
                assert_eq!(win["skipTaskbar"].as_bool(), Some(false), "{expected_label} desktop window must have skipTaskbar: false");
            } else {
                assert_eq!(win["dragDropEnabled"].as_bool(), Some(false), "{expected_label} shell/overlay window must keep dragDropEnabled: false (AD-1/AD-9)");
                assert_eq!(win["alwaysOnTop"].as_bool(), Some(true), "{expected_label} shell/overlay window must have alwaysOnTop: true");
                assert_eq!(win["skipTaskbar"].as_bool(), Some(true), "{expected_label} shell/overlay window must have skipTaskbar: true");
            }

            if *expected_label == "taskbar" || *expected_label == "taskbar-secondary" {
                assert_eq!(
                    win["height"].as_i64(),
                    Some(83),
                    "{expected_label} must reserve 83px logical height (16 top + 58 locked bar + 9 bottom)"
                );
            }
            if *expected_label == "taskbar-secondary" {
                assert_eq!(
                    win["url"].as_str(),
                    Some("index.html?view=taskbar&monitor=secondary")
                );
            }
        }

        assert_eq!(
            conf["app"]["security"]["csp"].as_str(),
            Some("default-src 'self'; font-src 'self'; img-src 'self' data: http://prismql.localhost prismql:; media-src 'self' http://prismql.localhost prismql:; connect-src 'self' http://prismql.localhost prismql: http://ipc.localhost https://ipc.localhost ipc:; worker-src 'self' blob:; style-src 'self' 'unsafe-inline'")
        );

        // Verify capabilities/default.json grants all 7 required permissions across all 9 labels (AD-9 §1)
        let cap_raw = include_str!("../capabilities/default.json");
        let cap: serde_json::Value =
            serde_json::from_str(cap_raw).expect("capabilities/default.json must be valid JSON");
        let cap_windows: Vec<&str> = cap["windows"]
            .as_array()
            .expect("capabilities windows array")
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        for expected_label in SHELL_WINDOW_LABELS {
            assert!(
                cap_windows.contains(expected_label),
                "capabilities/default.json missing window label '{expected_label}'"
            );
        }
        let cap_perms: Vec<&str> = cap["permissions"]
            .as_array()
            .expect("capabilities permissions array")
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        for perm in [
            "core:default",
            "core:event:default",
            "core:window:default",
            "core:window:allow-start-dragging",
            "core:window:allow-set-always-on-top",
            "core:webview:default",
            "updater:default",
        ] {
            assert!(
                cap_perms.contains(&perm),
                "capabilities/default.json missing permission '{perm}'"
            );
        }
    }

    #[test]
    fn start_toggle_close_preemption_force_and_fullscreen_block() {
        let mut coord = WindowCoordinator::new();

        // Opening Start preempts an active flyout
        let _ = coord.request_open_flyout(FlyoutKind::Sound, 100);
        let open_start = coord.request_toggle_start(None, 200);
        assert_eq!(open_start.flyout_visible, Some(false));
        assert!(open_start.emit_flyout_hide);
        assert_eq!(open_start.start_visible, Some(true));
        assert_eq!(open_start.emit_start_state, Some(true));
        assert!(coord.is_start_open());
        assert_eq!(coord.active_flyout(), None);

        // Closing via None
        let close_none = coord.request_toggle_start(None, 250);
        assert_eq!(close_none.start_visible, Some(false));
        assert_eq!(close_none.emit_start_state, Some(false));
        assert!(!coord.is_start_open());

        // Closing via Some(false)
        let _ = coord.request_toggle_start(Some(true), 300);
        let close_false = coord.request_toggle_start(Some(false), 320);
        assert_eq!(close_false.start_visible, Some(false));
        assert!(!coord.is_start_open());

        // force: Some(true) bypasses anti-double-toggle debounce
        let _ = coord.request_toggle_start(Some(true), 500);
        let _ = coord.on_start_focus_lost(800);
        assert_eq!(
            coord.request_toggle_start(None, 850),
            CoordinatorActions::default()
        );
        let forced = coord.request_toggle_start(Some(true), 850);
        assert_eq!(forced.start_visible, Some(true));
        assert!(coord.is_start_open());

        // Explicit Start toggle overrides fullscreen_suppressed so physical Win key atomically reveals Start + Taskbar
        let _ = coord.on_fullscreen_changed(true);
        assert!(!coord.is_start_open());
        let fs_open = coord.request_toggle_start(None, 2000);
        assert_eq!(fs_open.start_visible, Some(true));
        assert_eq!(fs_open.taskbar_visible, Some(true));
        assert_eq!(fs_open.emit_start_state, Some(true));
        assert!(fs_open.hide_flyout_immediate);
        assert!(coord.is_start_open());

        let fs_close = coord.request_toggle_start(Some(false), 2050);
        assert_eq!(fs_close.start_visible, Some(false));
        assert_eq!(fs_close.taskbar_visible, Some(false));
        assert!(!coord.is_start_open());
    }

    #[test]
    fn flyout_open_start_interaction_debounce_and_fullscreen_block() {
        let mut coord = WindowCoordinator::new();

        // While Start is open, Preview flyout is suppressed; unrelated top-level OSD window is separate.
        let _ = coord.request_toggle_start(Some(true), 100);
        assert_eq!(
            coord.request_open_flyout(FlyoutKind::Preview, 150),
            CoordinatorActions::default()
        );
        assert_eq!(coord.active_flyout(), None);
        assert!(coord.is_start_open());
        let _ = coord.request_toggle_start(Some(false), 170);

        // Transient Preview opening within 180ms after Sound blur (past 160ms grace) does NOT bypass Sound debounce
        let _ = coord.request_open_flyout(FlyoutKind::Sound, 1000);
        let _ = coord.on_flyout_focus_lost(1200);
        let prev = coord.request_open_flyout(FlyoutKind::Preview, 1250);
        assert_eq!(prev.flyout_visible, Some(true));
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Preview));
        assert_eq!(
            coord.request_open_flyout(FlyoutKind::Sound, 1300),
            CoordinatorActions::default()
        );
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Preview));

        // After 180ms window, Sound preempts Preview
        let reopened = coord.request_open_flyout(FlyoutKind::Sound, 1380);
        assert_eq!(reopened.flyout_visible, Some(true));
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Sound));

        // Blocked while fullscreen_suppressed == true
        let _ = coord.on_fullscreen_changed(true);
        assert_eq!(coord.active_flyout(), None);
        for kind in [FlyoutKind::Preview, FlyoutKind::Sound] {
            assert_eq!(
                coord.request_open_flyout(kind, 2000),
                CoordinatorActions::default()
            );
            assert_eq!(coord.active_flyout(), None);
        }
    }

    #[test]
    fn close_preview_and_non_activating_focus_loss() {
        let mut coord = WindowCoordinator::new();

        // request_close_preview closes Preview
        let _ = coord.request_open_flyout(FlyoutKind::Preview, 100);
        assert_eq!(coord.on_flyout_focus_lost(150), CoordinatorActions::default());
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Preview));
        let closed = coord.request_close_preview();
        assert_eq!(closed.flyout_visible, Some(false));
        assert!(closed.emit_flyout_hide);
        assert_eq!(coord.active_flyout(), None);

        // request_close_preview preserves Sound
        let _ = coord.request_open_flyout(FlyoutKind::Sound, 300);
        assert_eq!(coord.request_close_preview(), CoordinatorActions::default());
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Sound));
    }

    #[test]
    fn global_mouse_down_dismisses_flyout_debounces_and_uses_half_open_rect() {
        let mut coord = WindowCoordinator::new();
        let fly_rect = PixelRect::new(100, 100, 300, 300);

        let _ = coord.request_open_flyout(FlyoutKind::Tray, 1000);

        // Half-open boundary: right (300) and bottom (300) are OUTSIDE
        assert!(fly_rect.contains(100, 100));
        assert!(fly_rect.contains(299, 299));
        assert!(!fly_rect.contains(300, 200));
        assert!(!fly_rect.contains(200, 300));

        // Click on exclusive right boundary dismisses Tray and records 180ms debounce
        let act = coord.on_global_mouse_down(300, 200, &[fly_rect], 1100);
        assert_eq!(act.flyout_visible, Some(false));
        assert!(act.emit_flyout_hide);
        assert_eq!(coord.active_flyout(), None);

        assert_eq!(
            coord.request_open_flyout(FlyoutKind::Tray, 1200),
            CoordinatorActions::default()
        );
        let reopened = coord.request_open_flyout(FlyoutKind::Tray, 1280);
        assert_eq!(reopened.flyout_visible, Some(true));
    }

    #[test]
    fn fullscreen_hides_active_flyout_and_deduplicates_repeated_states() {
        let mut coord = WindowCoordinator::new();
        let _ = coord.request_open_flyout(FlyoutKind::Calendar, 100);

        let enter = coord.on_fullscreen_changed(true);
        assert_eq!(enter.taskbar_visible, Some(false));
        assert_eq!(enter.flyout_visible, Some(false));
        assert!(enter.emit_flyout_hide);
        assert_eq!(coord.active_flyout(), None);

        // Repeated true is a noop
        assert_eq!(
            coord.on_fullscreen_changed(true),
            CoordinatorActions::default()
        );

        let exit = coord.on_fullscreen_changed(false);
        assert_eq!(exit.taskbar_visible, Some(true));

        // Repeated false is a noop
        assert_eq!(
            coord.on_fullscreen_changed(false),
            CoordinatorActions::default()
        );
    }

    #[test]
    fn bar_mode_from_config_str_parsing() {
        assert_eq!(BarMode::from_config_str("edge"), BarMode::Edge);
        assert_eq!(BarMode::from_config_str("EDGE"), BarMode::Edge);
        assert_eq!(BarMode::from_config_str("Edge"), BarMode::Edge);
        assert_eq!(BarMode::from_config_str("dock"), BarMode::Dock);
        assert_eq!(BarMode::from_config_str("unknown"), BarMode::Dock);
    }

    #[test]
    fn backward_clock_step_does_not_lock_out_debounce() {
        let mut coord = WindowCoordinator::new();
        let _ = coord.request_toggle_start(Some(true), 1000);
        let _ = coord.on_start_focus_lost(2000);
        assert!(!coord.is_start_open());

        // Clock stepped backward (1500 < 2000) -> must NOT lock out reopening
        let reopened = coord.request_toggle_start(None, 1500);
        assert_eq!(reopened.start_visible, Some(true));
        assert!(coord.is_start_open());
    }

    #[test]
    fn compute_appbar_rect_clamps_to_monitor_height() {
        let short_mon = PixelRect::new(0, 100, 1920, 150); // height = 50
        let r = compute_appbar_rect(short_mon, 384, BarMode::Dock);
        assert_eq!(r.top, short_mon.top);
        assert_eq!(r.bottom, short_mon.bottom);
        assert_eq!(r.height(), short_mon.height());
    }

    #[test]
    fn start_post_open_focus_loss_grace_window() {
        let mut coord = WindowCoordinator::new();
        let _ = coord.request_toggle_start(Some(true), 1000);

        // Transient focus-loss within 200ms grace window is ignored
        assert_eq!(coord.on_start_focus_lost(1050), CoordinatorActions::default());
        assert_eq!(coord.on_start_focus_lost(1199), CoordinatorActions::default());
        assert!(coord.is_start_open());

        // Global click-outside is NOT suppressed by post-open grace window
        let rect = PixelRect::new(500, 500, 900, 900);
        let clicked_out = coord.on_global_mouse_down(10, 10, &[rect], 1050);
        assert_eq!(clicked_out.start_visible, Some(false));
        assert!(!coord.is_start_open());

        // Explicit close is NOT suppressed by post-open grace window
        let _ = coord.request_toggle_start(Some(true), 2000);
        let closed = coord.request_toggle_start(Some(false), 2010);
        assert_eq!(closed.start_visible, Some(false));
        assert!(!coord.is_start_open());

        // Focus-loss at >= 200ms after open dismisses Start
        let _ = coord.request_toggle_start(Some(true), 3000);
        let dismissed = coord.on_start_focus_lost(3200);
        assert_eq!(dismissed.start_visible, Some(false));
        assert!(!coord.is_start_open());
    }

    #[test]
    fn appbar_fullscreen_hint_uses_single_authority_and_gates_bounds() {
        let mon = mon_1080p();
        let maximized_app = ForegroundWindowInfo {
            visible: true,
            is_own_process: false,
            class_name: "Chrome_WidgetWin_1".to_string(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            rect: mon,
        };
        let borderless_game = ForegroundWindowInfo {
            visible: true,
            is_own_process: false,
            class_name: "UnrealWindow".to_string(),
            style: 0x9000_0000,
            rect: mon,
        };

        let mut coord = WindowCoordinator::new();
        assert!(coord.should_apply_taskbar_bounds());

        // ABN_FULLSCREENAPP(true) over a normal maximized desktop app must NOT hide taskbar
        let false_alarm = coord.on_appbar_fullscreen_hint(
            true,
            NotificationState::Busy,
            Some(&maximized_app),
            mon,
        );
        assert_eq!(false_alarm, CoordinatorActions::default());
        assert!(!coord.is_fullscreen_suppressed());
        assert!(coord.should_show_taskbar());
        assert!(coord.should_apply_taskbar_bounds());

        // Open Start before entering true fullscreen
        let _ = coord.request_toggle_start(Some(true), 100);
        assert!(coord.is_start_open());

        // ABN_FULLSCREENAPP(false) while D3D fullscreen is active still enters suppression (ignores raw lparam)
        let d3d_enter = coord.on_appbar_fullscreen_hint(
            false,
            NotificationState::RunningD3dFullScreen,
            Some(&maximized_app),
            mon,
        );
        assert_eq!(d3d_enter.taskbar_visible, Some(false));
        assert_eq!(d3d_enter.start_visible, Some(false));
        assert_eq!(d3d_enter.emit_start_state, Some(false));
        assert!(coord.is_fullscreen_suppressed());
        assert!(!coord.should_show_taskbar());
        assert!(!coord.should_apply_taskbar_bounds());

        // Bounds updates while suppressed remain blocked
        assert_eq!(coord.on_taskbar_bounds_updated(), CoordinatorActions::default());
        assert!(!coord.should_apply_taskbar_bounds());

        // ABN_FULLSCREENAPP(false) while a borderless game is still covering monitor stays suppressed
        let still_fs = coord.on_appbar_fullscreen_hint(
            false,
            NotificationState::AcceptsNotifications,
            Some(&borderless_game),
            mon,
        );
        assert_eq!(still_fs, CoordinatorActions::default());
        assert!(coord.is_fullscreen_suppressed());
        assert!(!coord.should_apply_taskbar_bounds());

        // Exiting to desktop/normal window restores taskbar & bounds updates even if hint claims true
        let exit = coord.on_appbar_fullscreen_hint(
            true,
            NotificationState::AcceptsNotifications,
            Some(&maximized_app),
            mon,
        );
        assert_eq!(exit.taskbar_visible, Some(true));
        assert!(!coord.is_fullscreen_suppressed());
        assert!(coord.should_show_taskbar());
        assert!(coord.should_apply_taskbar_bounds());
    }

    #[test]
    fn startup_reevaluate_fullscreen_suppresses_initial_bounds_and_visibility() {
        let mon = mon_1080p();
        let borderless_game = ForegroundWindowInfo {
            visible: true,
            is_own_process: false,
            class_name: "UnityWndClass".to_string(),
            style: 0x9000_0000,
            rect: mon,
        };

        let mut coord = WindowCoordinator::new();
        let startup_act = coord.reevaluate_fullscreen(
            NotificationState::AcceptsNotifications,
            Some(&borderless_game),
            mon,
        );
        assert_eq!(startup_act.taskbar_visible, Some(false));
        assert!(coord.is_fullscreen_suppressed());
        assert!(!coord.should_show_taskbar());
        assert!(!coord.should_apply_taskbar_bounds());

        // Once game exits, reevaluate_fullscreen restores taskbar
        let exit_act = coord.reevaluate_fullscreen(
            NotificationState::AcceptsNotifications,
            None,
            mon,
        );
        assert_eq!(exit_act.taskbar_visible, Some(true));
        assert!(!coord.is_fullscreen_suppressed());
        assert!(coord.should_show_taskbar());
        assert!(coord.should_apply_taskbar_bounds());
    }

    #[test]
    fn compute_effective_scale_and_scaled_appbar_respect_text_scale_factor() {
        let mon = mon_1080p();

        assert!((compute_effective_scale(96, 1.0) - 1.0).abs() < 1e-9);
        assert!((compute_effective_scale(96, 1.4) - 1.4).abs() < 1e-9);
        assert!((compute_effective_scale(144, 1.4) - 2.1).abs() < 1e-9);
        assert!((compute_effective_scale(0, 1.4) - 1.4).abs() < 1e-9);
        assert!((compute_effective_scale(96, 0.5) - 1.0).abs() < 1e-9);
        assert!((compute_effective_scale(96, 3.0) - 2.25).abs() < 1e-9);
        assert!((compute_effective_scale(96, f64::NAN) - 1.0).abs() < 1e-9);

        // 96 DPI + 140% TextScaleFactor -> Dock 67 * 1.4 = 93.8 -> 94px, Edge 58 * 1.4 = 81.2 -> 81px
        let dock_140 = compute_appbar_rect_scaled(mon, compute_effective_scale(96, 1.4), BarMode::Dock);
        assert_eq!(dock_140.height(), 94);
        assert_eq!(dock_140.top, 1080 - 94);
        assert_eq!(dock_140.bottom, 1080);

        let edge_140 = compute_appbar_rect_scaled(mon, compute_effective_scale(96, 1.4), BarMode::Edge);
        assert_eq!(edge_140.height(), 81);
        assert_eq!(edge_140.top, 1080 - 81);
        assert_eq!(edge_140.bottom, 1080);

        // 225% scaling -> Dock 67 * 2.25 = 150.75 -> 151px, Edge 58 * 2.25 = 130.5 -> 131px
        assert_eq!(compute_appbar_rect_scaled(mon, 2.25, BarMode::Dock).height(), 151);
        assert_eq!(compute_appbar_rect_scaled(mon, 2.25, BarMode::Edge).height(), 131);

        // Invalid effective scale falls back safely to 1.0x
        assert_eq!(compute_appbar_rect_scaled(mon, f64::NAN, BarMode::Dock).height(), 67);
        assert_eq!(compute_appbar_rect_scaled(mon, -1.0, BarMode::Edge).height(), 58);
    }

    #[test]
    fn windows_update_targets_tracks_visible_surfaces_only() {
        let mut coord = WindowCoordinator::new();
        assert!(!coord.is_start_visible());
        assert!(!coord.is_flyout_visible());
        assert_eq!(coord.windows_update_targets(), vec!["taskbar"]);

        let _ = coord.request_toggle_start(Some(true), 100);
        assert!(coord.is_start_visible());
        assert!(!coord.is_flyout_visible());
        assert_eq!(coord.windows_update_targets(), vec!["taskbar", "start"]);

        let _ = coord.request_open_flyout(FlyoutKind::Sound, 200);
        assert!(!coord.is_start_visible());
        assert!(coord.is_flyout_visible());
        assert_eq!(coord.windows_update_targets(), vec!["taskbar", "flyout"]);

        let _ = coord.request_close_flyout();
        assert_eq!(coord.windows_update_targets(), vec!["taskbar"]);
    }

    #[test]
    fn audio_master_and_mixer_targets_respect_ad13_sound_flyout_routing() {
        let mut coord = WindowCoordinator::new();

        // Idle desktop: master -> taskbar (+ secondary if visible); mixer -> empty!
        assert_eq!(coord.audio_master_targets_with_secondary(false), vec!["taskbar"]);
        assert_eq!(
            coord.audio_master_targets_with_secondary(true),
            vec!["taskbar", "taskbar-secondary"]
        );
        assert!(coord.audio_mixer_targets().is_empty());

        // Tray or Calendar open: mixer stays empty, flyout does NOT receive audio spam
        let _ = coord.request_open_flyout(FlyoutKind::Tray, 100);
        assert_eq!(coord.audio_master_targets_with_secondary(false), vec!["taskbar"]);
        assert!(coord.audio_mixer_targets().is_empty());
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Tray));
        let _ = coord.request_close_flyout();

        // Quick Sound open: both master and mixer target flyout
        let _ = coord.request_open_flyout(FlyoutKind::Sound, 300);
        assert_eq!(
            coord.audio_master_targets_with_secondary(true),
            vec!["taskbar", "taskbar-secondary", "flyout"]
        );
        assert_eq!(coord.audio_mixer_targets(), vec!["flyout"]);
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Sound));

        // Start open (closes Sound): mixer targets start only
        let _ = coord.request_toggle_start(Some(true), 400);
        assert_eq!(
            coord.audio_master_targets_with_secondary(false),
            vec!["taskbar", "start"]
        );
        assert_eq!(coord.audio_mixer_targets(), vec!["start"]);
    }

    #[test]
    fn classify_fullscreen_for_monitor_handles_per_monitor_d3d_uwp_and_borderless() {
        let primary = PixelRect::new(0, 0, 1920, 1080);
        let primary_wa = PixelRect::new(0, 0, 1920, 1016);
        let secondary = PixelRect::new(1920, 0, 3840, 1080);

        // 1. D3D exclusive fullscreen on Monitor 2 ONLY suppresses secondary, NOT primary!
        let d3d_on_sec = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: false,
            class_name: "UnrealWindow".into(),
            style: 0x1400_0000,
            window_rect: secondary,
            extended_rect: secondary,
            monitor_rect: secondary,
            work_area_rect: secondary,
        };
        assert!(!classify_fullscreen_for_monitor(
            NotificationState::RunningD3dFullScreen,
            Some(&d3d_on_sec),
            primary,
            true
        ));
        assert!(classify_fullscreen_for_monitor(
            NotificationState::RunningD3dFullScreen,
            Some(&d3d_on_sec),
            secondary,
            false
        ));

        // 2. UWP ApplicationFrameWindow (Netflix / Photos / Terminal F11) keeps WS_CAPTION | WS_THICKFRAME:
        //    - Normally maximized on primary: extended_rect stops at work_area_rect (1016px) -> NOT fullscreen
        let uwp_max_primary = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: true,
            class_name: "ApplicationFrameWindow".into(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            window_rect: PixelRect::new(-8, -8, 1928, 1024),
            extended_rect: primary_wa,
            monitor_rect: primary,
            work_area_rect: primary_wa,
        };
        assert!(!classify_fullscreen_for_monitor(
            NotificationState::AcceptsNotifications,
            Some(&uwp_max_primary),
            primary,
            true
        ));

        //    - Fullscreen on primary: extended_rect covers full monitor (past AppBar) -> FULLSCREEN
        let uwp_fs_primary = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: true,
            class_name: "ApplicationFrameWindow".into(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            window_rect: primary,
            extended_rect: primary,
            monitor_rect: primary,
            work_area_rect: primary_wa,
        };
        assert!(classify_fullscreen_for_monitor(
            NotificationState::AcceptsNotifications,
            Some(&uwp_fs_primary),
            primary,
            true
        ));

        //    - Normally maximized UWP on Monitor 2 (where work_area == monitor_rect): is_maximized=true -> NOT fullscreen
        let uwp_max_secondary = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: true,
            class_name: "ApplicationFrameWindow".into(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            window_rect: PixelRect::new(1912, -8, 3848, 1088),
            extended_rect: secondary,
            monitor_rect: secondary,
            work_area_rect: secondary,
        };
        assert!(!classify_fullscreen_for_monitor(
            NotificationState::AcceptsNotifications,
            Some(&uwp_max_secondary),
            secondary,
            false
        ));

        //    - Fullscreen UWP on Monitor 2: un-maximized covering full monitor -> FULLSCREEN
        let uwp_fs_secondary = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: false,
            class_name: "ApplicationFrameWindow".into(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            window_rect: secondary,
            extended_rect: secondary,
            monitor_rect: secondary,
            work_area_rect: secondary,
        };
        assert!(classify_fullscreen_for_monitor(
            NotificationState::AcceptsNotifications,
            Some(&uwp_fs_secondary),
            secondary,
            false
        ));

        // 3. Borderless game retaining WS_CAPTION covering full primary monitor (including AppBar) -> FULLSCREEN
        let borderless_with_caption = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: false,
            class_name: "UnityWndClass".into(),
            style: WS_CAPTION_FLAG,
            window_rect: primary,
            extended_rect: primary,
            monitor_rect: primary,
            work_area_rect: primary_wa,
        };
        assert!(classify_fullscreen_for_monitor(
            NotificationState::AcceptsNotifications,
            Some(&borderless_with_caption),
            primary,
            true
        ));

        // 4. Maximized Chrome on Monitor 2 (where work_area == monitor_rect) -> NOT fullscreen
        let chrome_max_sec = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: true,
            class_name: "Chrome_WidgetWin_1".into(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            window_rect: PixelRect::new(1912, -8, 3848, 1088),
            extended_rect: secondary,
            monitor_rect: secondary,
            work_area_rect: secondary,
        };
        assert!(!classify_fullscreen_for_monitor(
            NotificationState::AcceptsNotifications,
            Some(&chrome_max_sec),
            secondary,
            false
        ));

        // 5. Legacy classify_fullscreen also detects UWP ApplicationFrameWindow covering primary monitor
        let uwp_legacy = ForegroundWindowInfo {
            visible: true,
            is_own_process: false,
            class_name: "ApplicationFrameWindow".into(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            rect: primary,
        };
        assert!(classify_fullscreen(
            NotificationState::AcceptsNotifications,
            Some(&uwp_legacy),
            primary
        ));
    }

    #[test]
    fn per_monitor_fullscreen_transitions_and_start_override() {
        let mut coord = WindowCoordinator::new();
        assert!(coord.should_show_taskbar());
        assert!(coord.should_show_secondary_taskbar());

        // Secondary enters fullscreen -> ONLY secondary taskbar hides; primary stays visible
        let sec_enter = coord.set_monitor_fullscreen(false, true, 100);
        assert_eq!(sec_enter.taskbar_visible, None);
        assert_eq!(sec_enter.secondary_taskbar_visible, Some(false));
        assert!(!coord.is_primary_fullscreen());
        assert!(coord.is_secondary_fullscreen());
        assert!(coord.should_show_taskbar());
        assert!(!coord.should_show_secondary_taskbar());
        assert!(coord.should_apply_taskbar_bounds());
        assert!(!coord.should_apply_secondary_taskbar_bounds());

        // Flyout on secondary is blocked while secondary is fullscreen, but primary flyout still opens!
        assert_eq!(
            coord.request_open_flyout_on_monitor(FlyoutKind::Sound, Some("secondary"), 120),
            CoordinatorActions::default()
        );
        let primary_flyout =
            coord.request_open_flyout_on_monitor(FlyoutKind::Sound, Some("primary"), 130);
        assert_eq!(primary_flyout.flyout_visible, Some(true));

        // Primary enters fullscreen -> hides primary taskbar and immediately dismisses open flyout
        let pri_enter = coord.set_monitor_fullscreen(true, true, 200);
        assert_eq!(pri_enter.taskbar_visible, Some(false));
        assert_eq!(pri_enter.secondary_taskbar_visible, None);
        assert_eq!(pri_enter.flyout_visible, Some(false));
        assert!(pri_enter.hide_flyout_immediate);
        assert!(pri_enter.hide_start_immediate);

        // Pressing Win inside primary fullscreen atomically opens Start + Taskbar together (Option A)!
        let start_override =
            coord.request_toggle_start_on_monitor(None, Some("primary".into()), 300);
        assert_eq!(start_override.start_visible, Some(true));
        assert_eq!(start_override.taskbar_visible, Some(true));
        assert_eq!(start_override.emit_start_state, Some(true));
        assert_eq!(start_override.start_target_monitor.as_deref(), Some("primary"));
        assert!(start_override.hide_flyout_immediate);
        assert!(coord.is_start_open());
        assert!(coord.is_fullscreen_overlay_active());
        assert!(coord.should_show_taskbar());
        assert!(coord.should_apply_taskbar_bounds());

        // Leaving secondary fullscreen restores only secondary taskbar; primary stays in fullscreen overlay
        let sec_exit = coord.reevaluate_fullscreen_per_monitor(
            MonitorFullscreenState {
                primary: true,
                secondary: false,
            },
            400,
        );
        assert_eq!(sec_exit.taskbar_visible, None);
        assert_eq!(sec_exit.secondary_taskbar_visible, Some(true));
        assert!(coord.should_show_secondary_taskbar());
        assert!(coord.should_show_taskbar());

        // Closing Start atomically hides BOTH Start and primary Taskbar together!
        let start_close = coord.request_toggle_start(Some(false), 450);
        assert_eq!(start_close.start_visible, Some(false));
        assert_eq!(start_close.taskbar_visible, Some(false));
        assert!(!coord.is_start_open());
        assert!(!coord.is_fullscreen_overlay_active());
        assert!(!coord.should_show_taskbar());
    }

    #[test]
    fn fullscreen_option_a_atomic_open_quick_win_win_fg_freeze_and_flyout_handoff() {
        let mut coord = WindowCoordinator::new();

        // 1. Enter primary fullscreen game
        let enter_fs = coord.set_monitor_fullscreen(true, false, 100);
        assert_eq!(enter_fs.taskbar_visible, Some(false));
        assert!(coord.is_primary_fullscreen());
        assert!(!coord.should_show_taskbar());

        // 2. Press Win -> Start + Taskbar open atomically in ONE CoordinatorActions
        let open = coord.request_toggle_start(None, 200);
        assert_eq!(open.start_visible, Some(true));
        assert_eq!(open.taskbar_visible, Some(true));
        assert!(coord.is_start_open());
        assert!(coord.is_fullscreen_overlay_active());
        assert!(coord.should_show_taskbar());
        assert!(coord.should_apply_taskbar_bounds());

        // 3. 650ms poller sees TestBar Start as foreground (fg_is_own_process=true, primary=false) -> FROZEN!
        let frozen = coord.reevaluate_fullscreen_per_monitor_with_fg(
            MonitorFullscreenState {
                primary: false,
                secondary: false,
            },
            true,
            300,
        );
        assert_eq!(frozen, CoordinatorActions::default());
        assert!(coord.is_primary_fullscreen());
        assert!(coord.is_fullscreen_overlay_active());

        // 4. Quick Win-Win close: both Start and Taskbar hide atomically, and poller tick during exit stays frozen!
        let quick_close = coord.request_toggle_start(None, 350);
        assert_eq!(quick_close.start_visible, Some(false));
        assert_eq!(quick_close.taskbar_visible, Some(false));
        assert!(!coord.is_start_open());
        assert!(!coord.is_fullscreen_overlay_active());
        assert!(!coord.should_show_taskbar());

        let mid_exit_poll = coord.reevaluate_fullscreen_per_monitor_with_fg(
            MonitorFullscreenState {
                primary: false,
                secondary: false,
            },
            true,
            400,
        );
        assert_eq!(mid_exit_poll, CoordinatorActions::default());
        assert!(!coord.should_show_taskbar());

        // 5. Re-open Start over fullscreen, then open Sound flyout from the revealed Taskbar:
        //    Start closes, Flyout opens, Taskbar STAYS visible until Flyout closes!
        let open2 = coord.request_toggle_start(None, 600);
        assert_eq!(open2.start_visible, Some(true));
        assert_eq!(open2.taskbar_visible, Some(true));

        let open_sound = coord.request_open_flyout(FlyoutKind::Sound, 650);
        assert_eq!(open_sound.start_visible, Some(false));
        assert_eq!(open_sound.flyout_visible, Some(true));
        assert_eq!(open_sound.taskbar_visible, None, "switching Start -> Sound flyout keeps revealed taskbar");
        assert!(coord.is_fullscreen_overlay_active());

        // Closing Sound flyout (last overlay) atomically hides taskbar back into fullscreen game!
        let close_sound = coord.request_open_flyout(FlyoutKind::Sound, 700);
        assert_eq!(close_sound.flyout_visible, Some(false));
        assert_eq!(close_sound.taskbar_visible, Some(false));
        assert!(!coord.is_fullscreen_overlay_active());
        assert!(!coord.should_show_taskbar());

        // 6. Open Start over fullscreen, then user switches to a normal desktop app:
        //    focus returns to non-fullscreen external app -> immediate re-eval restores Taskbar!
        let open3 = coord.request_toggle_start(None, 900);
        assert_eq!(open3.start_visible, Some(true));
        assert_eq!(open3.taskbar_visible, Some(true));
        let hide3 = coord.hide_start_immediate();
        assert_eq!(hide3.start_visible, Some(false));
        assert_eq!(hide3.taskbar_visible, Some(false));

        let after_app_focus = coord.reevaluate_fullscreen_per_monitor_with_fg(
            MonitorFullscreenState {
                primary: false,
                secondary: false,
            },
            false,
            950,
        );
        assert_eq!(after_app_focus.taskbar_visible, Some(true));
        assert!(!coord.is_primary_fullscreen());
        assert!(coord.should_show_taskbar());
    }

    #[test]
    fn flyout_focus_grace_monotonic_anim_gens_and_immediate_preemption() {
        let mut coord = WindowCoordinator::new();
        assert_eq!(coord.start_anim_gen(), 0);
        assert_eq!(coord.flyout_anim_gen(), 0);

        // Open interactive flyout at t=1000
        let open = coord.request_open_flyout(FlyoutKind::Sound, 1000);
        assert_eq!(open.flyout_visible, Some(true));
        assert!(open.hide_start_immediate);
        let g1 = open.flyout_anim_gen.expect("flyout_anim_gen set on open");
        assert_eq!(g1, 1);

        // Transient WebView2 focus jitter within 160ms grace window is ignored
        assert_eq!(
            coord.on_flyout_focus_lost(1000),
            CoordinatorActions::default()
        );
        assert_eq!(
            coord.on_flyout_focus_lost(1000 + FLYOUT_OPEN_FOCUS_GRACE_MS - 1),
            CoordinatorActions::default()
        );
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Sound));

        // Explicit global outside click STILL dismisses immediately even inside grace window
        let click_out = coord.on_global_mouse_down(50, 50, &[], 1050);
        assert_eq!(click_out.flyout_visible, Some(false));
        assert_eq!(click_out.flyout_anim_gen, Some(2));
        assert_eq!(coord.active_flyout(), None);

        // Re-open after debounce and verify focus-loss succeeds right at FLYOUT_OPEN_FOCUS_GRACE_MS
        let reopen = coord.request_open_flyout(FlyoutKind::Calendar, 1500);
        assert_eq!(reopen.flyout_anim_gen, Some(3));
        let lost = coord.on_flyout_focus_lost(1500 + FLYOUT_OPEN_FOCUS_GRACE_MS);
        assert_eq!(lost.flyout_visible, Some(false));
        assert_eq!(lost.flyout_anim_gen, Some(4));

        // Immediate hide preemption helpers bump generation monotonically even when already closed
        let h_fly = coord.hide_flyout_immediate();
        assert!(h_fly.hide_flyout_immediate);
        assert_eq!(h_fly.flyout_anim_gen, Some(5));

        let s_open = coord.request_toggle_start_on_monitor(Some(true), Some("secondary".into()), 2000);
        assert_eq!(s_open.start_target_monitor.as_deref(), Some("secondary"));
        let sg1 = s_open.start_anim_gen.unwrap();
        let h_start = coord.hide_start_immediate();
        assert!(h_start.hide_start_immediate);
        assert_eq!(h_start.start_visible, Some(false));
        assert!(h_start.start_anim_gen.unwrap() > sg1);
        assert!(!coord.is_start_open());
    }

    #[test]
    fn set_monitor_fullscreen_advances_anim_gens_even_when_surfaces_already_closed() {
        let mut coord = WindowCoordinator::new();
        assert_eq!(coord.start_anim_gen(), 0);
        assert_eq!(coord.flyout_anim_gen(), 0);

        // Entering primary fullscreen while both Start and Flyout are ALREADY closed must still
        // advance both anim_gen counters so AppState and WindowCoordinator never desync.
        let fs_enter = coord.set_monitor_fullscreen(true, false, 1000);
        assert!(fs_enter.hide_start_immediate);
        assert!(fs_enter.hide_flyout_immediate);
        assert_eq!(fs_enter.start_anim_gen, Some(1));
        assert_eq!(fs_enter.flyout_anim_gen, Some(1));
        assert_eq!(coord.start_anim_gen(), 1);
        assert_eq!(coord.flyout_anim_gen(), 1);

        // Subsequent Start open (fullscreen Win override) and Flyout open (after fullscreen exit)
        // emit strictly greater generations without duplicating or regressing gen IDs.
        let start_open = coord.request_toggle_start_on_monitor(
            Some(true),
            Some("secondary".into()),
            1200,
        );
        assert_eq!(start_open.start_anim_gen, Some(2));
        assert_eq!(start_open.flyout_anim_gen, Some(2));

        // Close Start cleanly so start_open == false while start_target_monitor stays Some("secondary")
        let start_close = coord.request_toggle_start(Some(false), 1400);
        assert_eq!(start_close.start_anim_gen, Some(3));
        assert!(!coord.is_start_open());

        // Entering secondary fullscreen when Start was already closed on secondary must also bump start_anim_gen
        let sec_fs_enter = coord.set_monitor_fullscreen(true, true, 1600);
        assert!(sec_fs_enter.hide_start_immediate);
        assert_eq!(sec_fs_enter.start_anim_gen, Some(4));
        assert_eq!(coord.start_anim_gen(), 4);

        // Leave fullscreen and verify Flyout open continues strictly monotonically
        let _ = coord.set_monitor_fullscreen(false, false, 1800);
        let fly_open = coord.request_open_flyout(FlyoutKind::Sound, 2000);
        assert_eq!(fly_open.flyout_anim_gen, Some(3));
        assert!(fly_open.start_anim_gen.unwrap() > 4);
    }

    #[test]
    fn zorder_fullscreen_keeps_primary_suppressed_when_focus_moves_to_secondary_monitor() {
        let mon1 = PixelRect::new(0, 0, 2560, 1440);
        let work1 = PixelRect::new(0, 0, 2560, 1373);
        let mon2 = PixelRect::new(2560, 0, 4480, 1080);

        // User clicked a normal app on Monitor 2 while fullscreen browser video stays open on Monitor 1
        let fg_mon2 = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: true,
            class_name: "Chrome_WidgetWin_1".to_string(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            window_rect: mon2,
            extended_rect: mon2,
            monitor_rect: mon2,
            work_area_rect: mon2,
        };
        let video_mon1 = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: false,
            class_name: "Chrome_WidgetWin_1".to_string(),
            style: 0,
            window_rect: mon1,
            extended_rect: mon1,
            monitor_rect: mon1,
            work_area_rect: work1,
        };
        let topmost_hud_mon1 = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: false,
            class_name: "OverlayWnd".to_string(),
            style: 0,
            window_rect: PixelRect::new(20, 20, 320, 180),
            extended_rect: PixelRect::new(20, 20, 320, 180),
            monitor_rect: mon1,
            work_area_rect: work1,
        };

        let zorder = vec![
            ZOrderWindowCandidate {
                window: topmost_hud_mon1,
                is_topmost: true,
                is_tool_window: false,
                is_no_activate: false,
                is_transparent: false,
                is_cloaked: false,
                is_layered: false,
                is_no_redirection_bitmap: false,
                is_fully_transparent_alpha: false,
                has_owner: false,
            },
            ZOrderWindowCandidate {
                window: fg_mon2.clone(),
                is_topmost: false,
                is_tool_window: false,
                is_no_activate: false,
                is_transparent: false,
                is_cloaked: false,
                is_layered: false,
                is_no_redirection_bitmap: false,
                is_fully_transparent_alpha: false,
                has_owner: false,
            },
            ZOrderWindowCandidate {
                window: video_mon1.clone(),
                is_topmost: false,
                is_tool_window: false,
                is_no_activate: false,
                is_transparent: false,
                is_cloaked: false,
                is_layered: false,
                is_no_redirection_bitmap: false,
                is_fully_transparent_alpha: false,
                has_owner: false,
            },
        ];

        assert!(
            classify_fullscreen_for_monitor_zorder(
                NotificationState::AcceptsNotifications,
                Some(&fg_mon2),
                &zorder,
                mon1,
                true,
            ),
            "Monitor 1 must remain fullscreen-suppressed when focus moves to Monitor 2"
        );
        assert!(
            !classify_fullscreen_for_monitor_zorder(
                NotificationState::AcceptsNotifications,
                Some(&fg_mon2),
                &zorder,
                mon2,
                false,
            ),
            "Monitor 2 with a normal maximized app must NOT be treated as fullscreen"
        );

        // Bringing a normal non-topmost window ABOVE the video on Monitor 1 must restore Monitor 1 taskbar
        let normal_mon1 = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: false,
            class_name: "Notepad".to_string(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            window_rect: PixelRect::new(100, 100, 900, 700),
            extended_rect: PixelRect::new(100, 100, 900, 700),
            monitor_rect: mon1,
            work_area_rect: work1,
        };
        let zorder_occluded = vec![
            ZOrderWindowCandidate {
                window: normal_mon1.clone(),
                is_topmost: false,
                is_tool_window: false,
                is_no_activate: false,
                is_transparent: false,
                is_cloaked: false,
                is_layered: false,
                is_no_redirection_bitmap: false,
                is_fully_transparent_alpha: false,
                has_owner: false,
            },
            ZOrderWindowCandidate {
                window: video_mon1,
                is_topmost: false,
                is_tool_window: false,
                is_no_activate: false,
                is_transparent: false,
                is_cloaked: false,
                is_layered: false,
                is_no_redirection_bitmap: false,
                is_fully_transparent_alpha: false,
                has_owner: false,
            },
        ];
        assert!(
            !classify_fullscreen_for_monitor_zorder(
                NotificationState::AcceptsNotifications,
                Some(&normal_mon1),
                &zorder_occluded,
                mon1,
                true,
            ),
            "Normal window brought above fullscreen video on Monitor 1 must restore taskbar"
        );
    }

    #[test]
    fn zorder_fullscreen_symmetric_secondary_video_with_primary_focus() {
        let mon1 = PixelRect::new(0, 0, 2560, 1440);
        let work1 = PixelRect::new(0, 0, 2560, 1373);
        let mon2 = PixelRect::new(2560, 0, 4480, 1080);

        let fg_mon1 = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: true,
            class_name: "CabinetWClass".to_string(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            window_rect: work1,
            extended_rect: work1,
            monitor_rect: mon1,
            work_area_rect: work1,
        };
        let video_mon2 = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: false,
            class_name: "mpv".to_string(),
            style: 0,
            window_rect: mon2,
            extended_rect: mon2,
            monitor_rect: mon2,
            work_area_rect: mon2,
        };
        let zorder = vec![
            ZOrderWindowCandidate {
                window: fg_mon1.clone(),
                is_topmost: false,
                is_tool_window: false,
                is_no_activate: false,
                is_transparent: false,
                is_cloaked: false,
                is_layered: false,
                is_no_redirection_bitmap: false,
                is_fully_transparent_alpha: false,
                has_owner: false,
            },
            ZOrderWindowCandidate {
                window: video_mon2,
                is_topmost: true,
                is_tool_window: false,
                is_no_activate: false,
                is_transparent: false,
                is_cloaked: false,
                is_layered: false,
                is_no_redirection_bitmap: false,
                is_fully_transparent_alpha: false,
                has_owner: false,
            },
        ];

        assert!(!classify_fullscreen_for_monitor_zorder(
            NotificationState::AcceptsNotifications,
            Some(&fg_mon1),
            &zorder,
            mon1,
            true,
        ));
        assert!(classify_fullscreen_for_monitor_zorder(
            NotificationState::AcceptsNotifications,
            Some(&fg_mon1),
            &zorder,
            mon2,
            false,
        ));
    }

    #[test]
    fn zorder_ignores_transparent_tool_noactivate_layered_and_offscreen_overlays_above_borderless_game() {
        let mon1 = PixelRect::new(0, 0, 3840, 1600);
        let work1 = PixelRect::new(0, 0, 3840, 1533);
        let mon2 = PixelRect::new(3840, 0, 5760, 1080);

        let fg_mon2 = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: true,
            class_name: "Chrome_WidgetWin_1".to_string(),
            style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
            window_rect: mon2,
            extended_rect: mon2,
            monitor_rect: mon2,
            work_area_rect: mon2,
        };
        let overwatch_borderless = DetailedForegroundWindow {
            visible: true,
            is_own_process: false,
            is_maximized: false,
            class_name: "TankWindowClass".to_string(),
            style: 0x1600_0000, // WS_POPUP | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN
            window_rect: mon1,
            extended_rect: mon1,
            monitor_rect: mon1,
            work_area_rect: work1,
        };

        // 1. Click-through WS_EX_TRANSPARENT overlay (e.g. Screenshotter) above game
        let clickthrough_overlay = ZOrderWindowCandidate {
            window: DetailedForegroundWindow {
                visible: true,
                is_own_process: false,
                is_maximized: false,
                class_name: "ScreenshotterOverlay".into(),
                style: 0,
                window_rect: mon1,
                extended_rect: mon1,
                monitor_rect: mon1,
                work_area_rect: work1,
            },
            is_topmost: false,
            is_tool_window: false,
            is_no_activate: false,
            is_transparent: true,
            is_cloaked: false,
            is_layered: true,
            is_no_redirection_bitmap: false,
            is_fully_transparent_alpha: false,
            has_owner: false,
        };

        // 2. Non-topmost frameless Electron layered/owned Status widget (Wispr Flow `Status`)
        let wispr_status_overlay = ZOrderWindowCandidate {
            window: DetailedForegroundWindow {
                visible: true,
                is_own_process: false,
                is_maximized: false,
                class_name: "Chrome_WidgetWin_1".into(),
                style: 0x1600_0000, // frameless popup, no WS_CAPTION/WS_THICKFRAME
                window_rect: PixelRect::new(1720, 1420, 2120, 1540),
                extended_rect: PixelRect::new(1720, 1420, 2120, 1540),
                monitor_rect: mon1,
                work_area_rect: work1,
            },
            is_topmost: false,
            is_tool_window: false,
            is_no_activate: false,
            is_transparent: false,
            is_cloaked: false,
            is_layered: true,
            is_no_redirection_bitmap: false,
            is_fully_transparent_alpha: false,
            has_owner: true,
        };

        // 3. Toolwindow + NoActivate overlay above game
        let tool_noactivate_overlay = ZOrderWindowCandidate {
            window: DetailedForegroundWindow {
                visible: true,
                is_own_process: false,
                is_maximized: false,
                class_name: "UtilityOverlay".into(),
                style: WS_CAPTION_FLAG,
                window_rect: PixelRect::new(100, 100, 600, 400),
                extended_rect: PixelRect::new(100, 100, 600, 400),
                monitor_rect: mon1,
                work_area_rect: work1,
            },
            is_topmost: false,
            is_tool_window: true,
            is_no_activate: true,
            is_transparent: false,
            is_cloaked: false,
            is_layered: false,
            is_no_redirection_bitmap: false,
            is_fully_transparent_alpha: false,
            has_owner: false,
        };

        // 4. Offscreen hidden-by-coords window assigned to mon1 by MONITOR_DEFAULTTONEAREST
        let offscreen_helper = ZOrderWindowCandidate {
            window: DetailedForegroundWindow {
                visible: true,
                is_own_process: false,
                is_maximized: false,
                class_name: "Chrome_WidgetWin_1".into(),
                style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
                window_rect: PixelRect::new(-32000, -32000, -31400, -31600),
                extended_rect: PixelRect::new(-32000, -32000, -31400, -31600),
                monitor_rect: mon1,
                work_area_rect: work1,
            },
            is_topmost: false,
            is_tool_window: false,
            is_no_activate: false,
            is_transparent: false,
            is_cloaked: false,
            is_layered: false,
            is_no_redirection_bitmap: false,
            is_fully_transparent_alpha: false,
            has_owner: false,
        };

        // 5. Known NVIDIA/system overlay class above game
        let nvidia_overlay = ZOrderWindowCandidate {
            window: DetailedForegroundWindow {
                visible: true,
                is_own_process: false,
                is_maximized: false,
                class_name: "CEF-OSC-WIDGET".into(),
                style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
                window_rect: mon1,
                extended_rect: mon1,
                monitor_rect: mon1,
                work_area_rect: work1,
            },
            is_topmost: false,
            is_tool_window: false,
            is_no_activate: false,
            is_transparent: false,
            is_cloaked: false,
            is_layered: false,
            is_no_redirection_bitmap: false,
            is_fully_transparent_alpha: false,
            has_owner: false,
        };

        // 6. Fully transparent (LWA_ALPHA == 0) overlay above game
        let zero_alpha_overlay = ZOrderWindowCandidate {
            window: DetailedForegroundWindow {
                visible: true,
                is_own_process: false,
                is_maximized: false,
                class_name: "HiddenOverlay".into(),
                style: WS_CAPTION_FLAG | WS_THICKFRAME_FLAG,
                window_rect: PixelRect::new(200, 200, 900, 700),
                extended_rect: PixelRect::new(200, 200, 900, 700),
                monitor_rect: mon1,
                work_area_rect: work1,
            },
            is_topmost: false,
            is_tool_window: false,
            is_no_activate: false,
            is_transparent: false,
            is_cloaked: false,
            is_layered: true,
            is_no_redirection_bitmap: false,
            is_fully_transparent_alpha: true,
            has_owner: false,
        };

        // None of those overlays may fake fullscreen on an empty desktop (without the game)
        let overlays_only = vec![
            clickthrough_overlay.clone(),
            wispr_status_overlay.clone(),
            tool_noactivate_overlay.clone(),
            offscreen_helper.clone(),
            nvidia_overlay.clone(),
            zero_alpha_overlay.clone(),
            ZOrderWindowCandidate {
                window: fg_mon2.clone(),
                is_topmost: false,
                is_tool_window: false,
                is_no_activate: false,
                is_transparent: false,
                is_cloaked: false,
                is_layered: false,
                is_no_redirection_bitmap: false,
                is_fully_transparent_alpha: false,
                has_owner: false,
            },
        ];
        assert!(
            !classify_fullscreen_for_monitor_zorder(
                NotificationState::AcceptsNotifications,
                Some(&fg_mon2),
                &overlays_only,
                mon1,
                true,
            ),
            "Transparent/tool/layered/system overlays alone must NEVER trigger false fullscreen"
        );

        // With Overwatch Borderless Fullscreen underneath ALL of those overlays on DISPLAY1,
        // even while focus is on DISPLAY2, DISPLAY1 MUST be classified as fullscreen and DISPLAY2 MUST NOT!
        let mut with_game = overlays_only;
        with_game.push(ZOrderWindowCandidate {
            window: overwatch_borderless,
            is_topmost: false,
            is_tool_window: false,
            is_no_activate: false,
            is_transparent: false,
            is_cloaked: false,
            is_layered: false,
            is_no_redirection_bitmap: false,
            is_fully_transparent_alpha: false,
            has_owner: false,
        });
        assert!(
            classify_fullscreen_for_monitor_zorder(
                NotificationState::AcceptsNotifications,
                Some(&fg_mon2),
                &with_game,
                mon1,
                true,
            ),
            "Borderless game on DISPLAY1 must remain suppressed beneath transparent/tool/layered overlays when focus is on DISPLAY2"
        );
        assert!(
            !classify_fullscreen_for_monitor_zorder(
                NotificationState::AcceptsNotifications,
                Some(&fg_mon2),
                &with_game,
                mon2,
                false,
            ),
            "Non-gaming DISPLAY2 must stay visible and un-suppressed"
        );

        // As soon as the game is minimized/closed (removed from visible Z-order), DISPLAY1 immediately restores
        with_game.pop();
        assert!(
            !classify_fullscreen_for_monitor_zorder(
                NotificationState::AcceptsNotifications,
                Some(&fg_mon2),
                &with_game,
                mon1,
                true,
            ),
            "DISPLAY1 must restore immediately once the game closes or minimizes"
        );
    }

    #[test]
    fn osd_session_deadline_and_monitor_fullscreen_suppression_invariants() {
        let mut sess = OsdSessionState::new();
        assert!(!sess.is_stale_at(10_000));

        let (shown, dur) = sess.show(OsdPayload {
            gen: 0,
            category: OsdCategory::Volume,
            level: Some(50),
            muted: false,
            label: "Громкость".into(),
            value: None,
            active: None,
            lock_key: None,
            thumbnail: None,
            source: None,
            position: OsdPosition::TopCenter,
        });
        sess.set_hide_deadline_ms(shown.gen, 1000 + dur + 500);
        assert!(!sess.is_stale_at(1000 + dur + 499));
        assert!(sess.is_stale_at(1000 + dur + 500));

        // Stale gen deadline update is ignored; completing hide clears deadline
        sess.set_hide_deadline_ms(shown.gen + 99, 50);
        assert!(!sess.is_stale_at(100));
        assert!(sess.complete_hide_if_gen(shown.gen));
        assert!(!sess.is_stale_at(99_999));

        // Monitor fullscreen suppression tracks primary and secondary independently
        let mut coord = WindowCoordinator::new();
        assert!(!coord.is_monitor_fullscreen_suppressed(true));
        assert!(!coord.is_monitor_fullscreen_suppressed(false));

        let _ = coord.set_monitor_fullscreen(true, false, 100);
        assert!(coord.is_monitor_fullscreen_suppressed(true));
        assert!(!coord.is_monitor_fullscreen_suppressed(false));

        // Opening Start over primary fullscreen temporarily lifts suppression on primary only
        let _ = coord.request_toggle_start_on_monitor(Some(true), Some("primary".into()), 200);
        assert!(!coord.is_monitor_fullscreen_suppressed(true));
        let _ = coord.request_toggle_start(Some(false), 300);
        assert!(coord.is_monitor_fullscreen_suppressed(true));
    }

    #[test]
    fn fullscreen_start_overlay_allows_preview_and_preserves_taskbar_across_taskbar_clicks() {
        let mut coord = WindowCoordinator::new();

        // Enter fullscreen game on primary monitor
        let enter_fs = coord.set_monitor_fullscreen(true, false, 100);
        assert_eq!(enter_fs.taskbar_visible, Some(false));

        // Press Win -> Start + Taskbar open atomically
        let open = coord.request_toggle_start(None, 200);
        assert_eq!(open.start_visible, Some(true));
        assert_eq!(open.taskbar_visible, Some(true));
        assert!(coord.is_fullscreen_overlay_active());
        assert!(coord.has_open_overlay());

        // Hovering a running app on the bottom taskbar opens Preview even while Start is open
        let prev = coord.request_open_flyout_on_monitor(FlyoutKind::Preview, Some("primary"), 250);
        assert_eq!(prev.flyout_visible, Some(true));
        assert_eq!(prev.flyout_non_activating, Some(true));
        assert!(coord.is_start_open());
        assert_eq!(coord.active_flyout(), Some(FlyoutKind::Preview));

        // Clicking a taskbar icon (e.g. Explorer) blurs Start onto taskbar on WM_LBUTTONDOWN:
        // Start closes, but taskbar MUST stay visible so WM_LBUTTONUP / onClick fires!
        let blur_to_tb = coord.on_start_focus_lost_ex(500, true);
        assert_eq!(blur_to_tb.start_visible, Some(false));
        assert_eq!(blur_to_tb.taskbar_visible, None);
        assert!(coord.is_fullscreen_overlay_active());
        assert!(coord.should_show_taskbar());
        assert!(coord.has_open_overlay());

        // Closing Preview while cursor moves onto taskbar preserves taskbar
        let close_prev = coord.request_close_preview_ex(true);
        assert_eq!(close_prev.flyout_visible, Some(false));
        assert_eq!(close_prev.taskbar_visible, None);
        assert!(coord.is_fullscreen_overlay_active());
        assert!(coord.has_open_overlay());

        // Clicking Sound button on WM_LBUTTONUP opens Sound flyout over the game
        let sound = coord.request_open_flyout_on_monitor(FlyoutKind::Sound, Some("primary"), 540);
        assert_eq!(sound.flyout_visible, Some(true));
        assert_eq!(sound.taskbar_visible, None);
        assert!(coord.is_fullscreen_overlay_active());

        // Re-clicking Sound button: WM_LBUTTONDOWN blurs Sound onto taskbar (preserving taskbar),
        // then debounced WM_LBUTTONUP reconciles and collapses taskbar back into the game.
        let blur_sound_to_tb = coord.on_flyout_focus_lost_ex(800, true);
        assert_eq!(blur_sound_to_tb.flyout_visible, Some(false));
        assert_eq!(blur_sound_to_tb.taskbar_visible, None);
        assert!(coord.is_fullscreen_overlay_active());
        let debounced_sound =
            coord.request_open_flyout_on_monitor(FlyoutKind::Sound, Some("primary"), 840);
        assert_eq!(debounced_sound.flyout_visible, None);
        assert_eq!(debounced_sound.taskbar_visible, Some(false));
        assert!(!coord.is_fullscreen_overlay_active());

        // Re-open Start over game -> click Start button (blur to taskbar + debounced toggleStart)
        let _ = coord.request_toggle_start(None, 1200);
        let blur_start_btn = coord.on_start_focus_lost_ex(1500, true);
        assert_eq!(blur_start_btn.start_visible, Some(false));
        assert_eq!(blur_start_btn.taskbar_visible, None);
        let debounced_start = coord.request_toggle_start(None, 1550);
        assert_eq!(debounced_start.start_visible, None);
        assert_eq!(debounced_start.taskbar_visible, Some(false));
        assert!(!coord.is_fullscreen_overlay_active());

        // Re-open Start over game -> blur onto taskbar -> click outside (back into game) hides taskbar
        let _ = coord.request_toggle_start(None, 2000);
        let _ = coord.on_start_focus_lost_ex(2300, true);
        assert!(coord.is_fullscreen_overlay_active());
        let outside_click = coord.on_global_mouse_down(50, 50, &[PixelRect::new(400, 1000, 1200, 1080)], 2350);
        assert_eq!(outside_click.taskbar_visible, Some(false));
        assert!(!coord.is_fullscreen_overlay_active());

        // Re-open Start + Preview over game -> blur directly to game hides Start, Preview, and Taskbar
        let _ = coord.request_toggle_start(None, 2800);
        let _ = coord.request_open_flyout_on_monitor(FlyoutKind::Preview, Some("primary"), 2850);
        let blur_to_game = coord.on_start_focus_lost_ex(3100, false);
        assert_eq!(blur_to_game.start_visible, Some(false));
        assert_eq!(blur_to_game.flyout_visible, Some(false));
        assert_eq!(blur_to_game.taskbar_visible, Some(false));
        assert!(!coord.is_fullscreen_overlay_active());

        // Re-open Start + Preview over game -> closing Start via Win/Esc closes Preview & Taskbar too
        let _ = coord.request_toggle_start(None, 3500);
        let _ = coord.request_open_flyout_on_monitor(FlyoutKind::Preview, Some("primary"), 3550);
        let close_via_win = coord.request_toggle_start(None, 3600);
        assert_eq!(close_via_win.start_visible, Some(false));
        assert_eq!(close_via_win.flyout_visible, Some(false));
        assert!(close_via_win.hide_flyout_immediate);
        assert_eq!(close_via_win.taskbar_visible, Some(false));
        assert!(!coord.is_fullscreen_overlay_active());
        assert_eq!(coord.active_flyout(), None);

        // Re-open Start + Preview over game -> click Start button (blur to taskbar + debounced toggleStart)
        // closes Preview AND collapses Taskbar cleanly!
        let _ = coord.request_toggle_start(None, 4000);
        let _ = coord.request_open_flyout_on_monitor(FlyoutKind::Preview, Some("primary"), 4050);
        let _ = coord.on_start_focus_lost_ex(4300, true);
        let debounced_with_preview = coord.request_toggle_start(None, 4350);
        assert_eq!(debounced_with_preview.flyout_visible, Some(false));
        assert!(debounced_with_preview.hide_flyout_immediate);
        assert_eq!(debounced_with_preview.taskbar_visible, Some(false));
        assert!(!coord.is_fullscreen_overlay_active());
    }

    #[test]
    fn pending_handoff_queues_overwrites_and_consumes_once_per_window() {
        let mut coord = WindowCoordinator::new();
        assert_eq!(coord.consume_pending_handoff("start"), None);

        coord.queue_pending_handoff(
            "start",
            PendingHandoff::OpenStyleStudio {
                origin: "explorer".to_string(),
            },
        );
        assert_eq!(
            coord.peek_pending_handoff("start"),
            Some(&PendingHandoff::OpenStyleStudio {
                origin: "explorer".to_string()
            })
        );

        // Later handoff replaces earlier unconsumed handoff for the same window label
        coord.queue_pending_handoff(
            "start",
            PendingHandoff::OpenStyleStudio {
                origin: "task_manager".to_string(),
            },
        );
        assert_eq!(
            coord.consume_pending_handoff("start"),
            Some(PendingHandoff::OpenStyleStudio {
                origin: "task_manager".to_string()
            })
        );
        // Consumed atomically (never replays twice)
        assert_eq!(coord.consume_pending_handoff("start"), None);

        // AD-15 typed handoffs round-trip cleanly
        let lock_handoff = PendingHandoff::InspectLock {
            target: LockTarget::Port(3000),
        };
        coord.queue_pending_handoff("task_manager", lock_handoff.clone());
        assert_eq!(coord.consume_pending_handoff("task_manager"), Some(lock_handoff));

        // Multiple OpenLocation handoffs queue FIFO without overwriting each other
        let h1 = PendingHandoff::OpenLocation {
            path: r"C:\Users\loki2\Downloads".to_string(),
            select_file: Some(r"C:\Users\loki2\Downloads\a.zip".to_string()),
            request_id: Some("intercept-1".to_string()),
        };
        let h2 = PendingHandoff::OpenLocation {
            path: r"C:\Users\loki2\Desktop".to_string(),
            select_file: None,
            request_id: Some("intercept-2".to_string()),
        };
        coord.queue_pending_handoff("explorer", h1.clone());
        coord.queue_pending_handoff("explorer", h1.clone()); // duplicate requestId ignored
        coord.queue_pending_handoff("explorer", h2.clone());
        assert_eq!(coord.consume_pending_handoff("explorer"), Some(h1));
        assert_eq!(coord.consume_pending_handoff("explorer"), Some(h2));
        assert_eq!(coord.consume_pending_handoff("explorer"), None);
    }

    #[test]
    fn frameless_resize_clamps_minimum_bounds_across_all_8_edges_and_dpi_text_scale() {
        let wa = PixelRect::new(0, 0, 2560, 1376);
        let start = PixelRect::new(300, 200, 1500, 950);

        // 150% DPI (144) * 120% TextScaleFactor = 1.8x -> min physical 1404x936
        let sf = compute_effective_scale(144, 1.2);
        assert!((sf - 1.8).abs() < 1e-6);

        // Shrinking from West edge beyond min width anchors right edge at 1500
        let west_shrunk = compute_frameless_resize_rect(
            start,
            (300, 500),
            (1200, 500),
            ResizeEdge::W,
            sf,
            Some(wa),
        );
        assert_eq!(west_shrunk.right, 1500);
        assert_eq!(west_shrunk.width(), (780.0 * sf).round() as i32);

        // Shrinking from North-West corner anchors bottom-right cleanly
        let nw_shrunk = compute_frameless_resize_rect(
            start,
            (300, 200),
            (1300, 900),
            ResizeEdge::Nw,
            1.0,
            Some(wa),
        );
        assert_eq!(nw_shrunk.right, 1500);
        assert_eq!(nw_shrunk.bottom, 950);
        assert_eq!(nw_shrunk.width(), 780);
        assert_eq!(nw_shrunk.height(), 520);

        // Expanding South-East clamps strictly inside monitor work area
        let se_clamped = compute_frameless_resize_rect(
            start,
            (1500, 950),
            (3200, 2000),
            ResizeEdge::Se,
            1.0,
            Some(wa),
        );
        assert_eq!(se_clamped.left, 300);
        assert_eq!(se_clamped.top, 200);
        assert_eq!(se_clamped.right, wa.right);
        assert_eq!(se_clamped.bottom, wa.bottom);

        // Non-finite scale safely falls back to 1.0x
        let nan_edge = compute_frameless_resize_rect(
            start,
            (1500, 500),
            (400, 500),
            ResizeEdge::E,
            f64::NAN,
            Some(wa),
        );
        assert_eq!(nan_edge.width(), 780);
    }

    #[test]
    fn desktop_window_bounds_persist_multi_monitor_scale_and_fallback_on_disconnect() {
        let primary = MonitorWorkArea {
            id: r"\\.\DISPLAY1".to_string(),
            is_primary: true,
            monitor_rect: PixelRect::new(0, 0, 2560, 1440),
            work_area: PixelRect::new(0, 0, 2560, 1376),
            dpi: 144, // 150%
        };
        let secondary = MonitorWorkArea {
            id: r"\\.\DISPLAY2".to_string(),
            is_primary: false,
            monitor_rect: PixelRect::new(2560, 0, 4480, 1080),
            work_area: PixelRect::new(2560, 0, 4480, 1080),
            dpi: 96, // 100%
        };

        // 1. Capture on secondary monitor at 100% DPI * 125% TextScaleFactor -> restores exact bounds
        let saved = capture_saved_window_bounds(
            PixelRect::new(2660, 100, 3910, 850),
            &secondary,
            1.25,
            false,
            true,
        );
        assert_eq!(saved.monitor_id, r"\\.\DISPLAY2");
        assert!(saved.always_on_top);
        let restored = resolve_desktop_window_bounds(
            Some(&saved),
            (1120.0, 720.0),
            &[primary.clone(), secondary.clone()],
            1.25,
        );
        assert!(!restored.fell_back_to_primary);
        assert_eq!(restored.monitor_id, r"\\.\DISPLAY2");
        assert_eq!(restored.rect_px.left, 2660);
        assert_eq!(restored.rect_px.top, 100);
        assert_eq!(restored.rect_px.width(), 1250);
        assert_eq!(restored.rect_px.height(), 750);

        // 2. Disconnect DISPLAY2 -> safely relocates centered inside primary monitor work area!
        let fallback = resolve_desktop_window_bounds(
            Some(&saved),
            (1120.0, 720.0),
            &[primary.clone()],
            1.25,
        );
        assert!(fallback.fell_back_to_primary);
        assert_eq!(fallback.monitor_id, r"\\.\DISPLAY1");
        assert!(primary.work_area.covers(fallback.rect_px));

        // 3. Extreme DPI * TextScaleFactor (150% * 225% = 3.375x) clamps cleanly inside work area without clipping
        let clamped_225 = resolve_desktop_window_bounds(
            Some(&saved),
            (1180.0, 760.0),
            &[primary.clone()],
            2.25,
        );
        assert!(primary.work_area.covers(clamped_225.rect_px));
        assert!(clamped_225.rect_px.width() <= primary.work_area.width());
        assert!(clamped_225.rect_px.height() <= primary.work_area.height());

        // 4. Empty monitor list never panics and yields valid centered rect
        let empty = resolve_desktop_window_bounds(None, (1180.0, 760.0), &[], 1.0);
        assert_eq!(empty.monitor_id, "primary");
        assert!(empty.rect_px.width() >= 780);
        assert!(empty.rect_px.height() >= 520);
    }

    #[test]
    fn managed_shell_window_lifecycle_toggles_idle_suspension_and_rejects_unknown() {
        let mut coord = WindowCoordinator::new();
        assert!(!coord.is_window_visible("explorer"));
        assert!(coord.is_window_idle_suspended("explorer"));
        assert!(!coord.is_window_visible("task_manager"));
        assert!(coord.is_window_idle_suspended("task_manager"));
        assert!(coord.is_window_idle_suspended("alttab"));

        let shown = coord.show_shell_window("explorer").unwrap();
        assert!(shown.visible);
        assert!(!shown.idle_suspended);
        assert!(coord.is_window_visible("explorer"));
        assert_eq!(coord.visible_desktop_window_labels(), vec!["explorer"]);

        let max_st = coord
            .set_shell_window_maximized("explorer", true, Some(PixelRect::new(100, 100, 1280, 860)))
            .unwrap();
        assert!(max_st.maximized);
        assert_eq!(
            coord.shell_window_restore_rect("explorer"),
            Some(PixelRect::new(100, 100, 1280, 860))
        );

        let aot = coord.set_shell_window_always_on_top("task_manager", true).unwrap();
        assert!(aot.always_on_top);

        let hidden = coord.hide_shell_window("explorer").unwrap();
        assert!(!hidden.visible);
        assert!(hidden.idle_suspended);
        assert!(coord.is_window_idle_suspended("explorer"));
        assert!(coord.visible_desktop_window_labels().is_empty());

        assert!(coord.show_shell_window("unknown_window").is_err());
        assert!(coord.set_shell_window_always_on_top("osd", true).is_err());

        // AD-15 §1 PendingHandoff & LockTarget canonical JSON contract round-trip
        let open_loc = PendingHandoff::OpenLocation {
            path: r"C:\Work".to_string(),
            select_file: Some("report.pdf".to_string()),
            request_id: None,
        };
        let open_loc_json = serde_json::to_value(&open_loc).unwrap();
        assert_eq!(open_loc_json["kind"], "open_location");
        assert_eq!(open_loc_json["path"], r"C:\Work");
        assert_eq!(open_loc_json["selectFile"], "report.pdf");
        assert_eq!(
            serde_json::from_value::<PendingHandoff>(open_loc_json).unwrap(),
            open_loc
        );

        let lock_port = PendingHandoff::InspectLock {
            target: LockTarget::Port(8080),
        };
        let lock_port_json = serde_json::to_value(&lock_port).unwrap();
        assert_eq!(lock_port_json["kind"], "inspect_lock");
        assert_eq!(lock_port_json["target"]["targetKind"], "port");
        assert_eq!(lock_port_json["target"]["value"], 8080);
        assert_eq!(
            serde_json::from_value::<PendingHandoff>(lock_port_json).unwrap(),
            lock_port
        );

        let lock_path = PendingHandoff::InspectLock {
            target: LockTarget::Path(r"C:\Temp\app.log".to_string()),
        };
        let lock_path_json = serde_json::to_value(&lock_path).unwrap();
        assert_eq!(lock_path_json["target"]["targetKind"], "path");
        assert_eq!(lock_path_json["target"]["value"], r"C:\Temp\app.log");
        assert_eq!(
            serde_json::from_value::<PendingHandoff>(lock_path_json).unwrap(),
            lock_path
        );

        let open_tm = PendingHandoff::OpenTaskManagerSection {
            section: "performance".to_string(),
            subsystem: Some("gpu".to_string()),
        };
        let open_tm_json = serde_json::to_value(&open_tm).unwrap();
        assert_eq!(open_tm_json["kind"], "open_task_manager_section");
        assert_eq!(open_tm_json["section"], "performance");
        assert_eq!(open_tm_json["subsystem"], "gpu");
        assert_eq!(
            serde_json::from_value::<PendingHandoff>(open_tm_json).unwrap(),
            open_tm
        );
    }

    #[test]
    fn helper_hotkey_relay_dedup_and_task_manager_repeat_press_rules() {
        let mut coord = WindowCoordinator::new();
        assert_eq!(
            coord.decide_task_manager_hotkey_action(true),
            TaskManagerHotkeyAction::Show
        );
        coord.show_shell_window("task_manager").unwrap();
        assert_eq!(
            coord.decide_task_manager_hotkey_action(true),
            TaskManagerHotkeyAction::Hide
        );
        assert_eq!(
            coord.decide_task_manager_hotkey_action(false),
            TaskManagerHotkeyAction::Focus
        );

        // Reject zero or replayed monotonic helper event IDs
        assert!(!coord.accept_hotkey_event(
            HotkeyEventSource::ElevatedHelperRelay,
            HotkeyRelayKind::ToggleTaskManager,
            Some(0),
            1000,
        ));
        assert!(coord.accept_hotkey_event(
            HotkeyEventSource::ElevatedHelperRelay,
            HotkeyRelayKind::ToggleTaskManager,
            Some(1),
            1000,
        ));
        assert!(!coord.accept_hotkey_event(
            HotkeyEventSource::ElevatedHelperRelay,
            HotkeyRelayKind::ToggleTaskManager,
            Some(1),
            1500,
        ));
        // Cross-source local duplicate within 140ms is dropped
        assert!(!coord.accept_hotkey_event(
            HotkeyEventSource::LocalMediumIl,
            HotkeyRelayKind::ToggleTaskManager,
            None,
            1050,
        ));
        // After dedup window, local fires cleanly
        assert!(coord.accept_hotkey_event(
            HotkeyEventSource::LocalMediumIl,
            HotkeyRelayKind::ToggleTaskManager,
            None,
            1200,
        ));
        // Reconnecting helper resets monotonic ID sequence cleanly
        coord.reset_helper_relay_session();
        assert!(coord.accept_hotkey_event(
            HotkeyEventSource::ElevatedHelperRelay,
            HotkeyRelayKind::ToggleTaskManager,
            Some(1),
            1500,
        ));

        // Rapid (< 140ms) cross-source Alt+Tab back-and-forth after Commit or Cancel is NOT dropped
        assert!(coord.accept_hotkey_event(
            HotkeyEventSource::LocalMediumIl,
            HotkeyRelayKind::AltTabStep { reverse: false },
            None,
            2000,
        ));
        assert!(coord.accept_hotkey_event(
            HotkeyEventSource::LocalMediumIl,
            HotkeyRelayKind::AltTabCommit,
            None,
            2040,
        ));
        // Only 60ms after LocalMediumIl step (< 140ms), ElevatedHelperRelay starts new Alt+Tab session
        assert!(
            coord.accept_hotkey_event(
                HotkeyEventSource::ElevatedHelperRelay,
                HotkeyRelayKind::AltTabStep { reverse: false },
                Some(2),
                2060,
            ),
            "AltTabCommit must clear cross-source AltTabStep dedup window"
        );
        // Cancel also clears cross-source AltTabStep dedup window (< 140ms -> LocalMediumIl)
        assert!(coord.accept_hotkey_event(
            HotkeyEventSource::ElevatedHelperRelay,
            HotkeyRelayKind::AltTabCancel,
            Some(3),
            2090,
        ));
        assert!(
            coord.accept_hotkey_event(
                HotkeyEventSource::LocalMediumIl,
                HotkeyRelayKind::AltTabStep { reverse: true },
                None,
                2110,
            ),
            "AltTabCancel must clear cross-source AltTabStep dedup window"
        );
        // Explicit clear_alttab_step_dedup (e.g. hide/mouse-commit/focus-loss) also clears dedup
        coord.clear_alttab_step_dedup();
        assert!(coord.accept_hotkey_event(
            HotkeyEventSource::ElevatedHelperRelay,
            HotkeyRelayKind::AltTabStep { reverse: false },
            Some(4),
            2130,
        ));
    }

    #[test]
    fn alttab_session_selection_navigation_removal_and_overlay_dpi_sizing() {
        use crate::win_shell::AltTabDirection;
        use crate::windows_tracker::AltTabWindowItem;

        let mk = |hwnd: isize| AltTabWindowItem {
            hwnd,
            pid: hwnd as u32,
            title: format!("Window {hwnd}"),
            app_name: format!("App {hwnd}"),
            exe_path: String::new(),
            aumid: None,
            icon_key: None,
            icon_data: None,
            monitor_id: r"\\.\DISPLAY1".to_string(),
            is_active: hwnd == 10,
            is_minimized: false,
            is_own_desktop: false,
            own_label: None,
        };

        let mon = MonitorWorkArea {
            id: r"\\.\DISPLAY1".to_string(),
            is_primary: true,
            monitor_rect: PixelRect::new(0, 0, 1920, 1080),
            work_area: PixelRect::new(0, 0, 1920, 1016),
            dpi: 144, // 1.5x
        };

        // 1. 4 windows: forward -> index 1 (W1), reverse -> index 3 (W3)
        let mut sess = AltTabSession::new();
        assert!(!sess.should_cancel_on_focus_lost(5000));
        let (rect, sf, cols) = compute_alttab_overlay_rect(4, false, &mon, 1.5); // 2.25x effective scale
        assert!((sf - 2.25).abs() < 0.001);
        assert!(rect.left >= mon.work_area.left && rect.right <= mon.work_area.right);
        assert!(rect.top >= mon.work_area.top && rect.bottom <= mon.work_area.bottom);
        assert!(cols >= 1 && cols <= 4);

        // Verify 100% DPI height includes 32px outer gutter + 2px shell border + 32px pad + 36px header + grid
        let mon_1x = MonitorWorkArea { dpi: 96, ..mon.clone() };
        let (rect_1x, _, cols_1x) = compute_alttab_overlay_rect(6, false, &mon_1x, 1.0);
        assert_eq!(cols_1x, 3);
        // 32 (outer) + 2 (border) + 32 (pad) + 36 (header) + (2*152 + 10 = 314) = 416px
        assert_eq!(rect_1x.height(), 416);
        // 32 (outer) + 2 (border) + 32 (pad) + (3*224 + 2*10 = 692) = 758px
        assert_eq!(rect_1x.width(), 758);

        let snap_fwd = sess.open(
            vec![mk(10), mk(20), mk(30), mk(40)],
            false,
            4,
            false,
            false,
            mon.id.clone(),
            rect,
            sf,
            1000,
        );
        assert_eq!(snap_fwd.selected_index, Some(1));
        assert_eq!(snap_fwd.selected_hwnd, Some(20));

        // Focus-loss grace window only engages once revealed on screen (`mark_revealed`)
        assert!(!sess.is_revealed());
        assert!(!sess.should_cancel_on_focus_lost(1000));
        assert!(!sess.should_cancel_on_focus_lost(1000 + ALTTAB_OPEN_FOCUS_GRACE_MS));
        assert!(sess.mark_revealed(snap_fwd.session_id, 1110));
        assert!(sess.is_revealed());
        assert!(!sess.should_cancel_on_focus_lost(1110));
        assert!(!sess.should_cancel_on_focus_lost(1110 + ALTTAB_OPEN_FOCUS_GRACE_MS - 1));
        assert!(sess.should_cancel_on_focus_lost(1110 + ALTTAB_OPEN_FOCUS_GRACE_MS));

        let snap_rev = sess.open(
            vec![mk(10), mk(20), mk(30), mk(40)],
            true,
            4,
            false,
            false,
            mon.id.clone(),
            rect,
            sf,
            2000,
        );
        assert_eq!(snap_rev.selected_index, Some(3));
        assert_eq!(snap_rev.selected_hwnd, Some(40));

        // Step wrap-around forward and reverse
        assert_eq!(sess.step(false).selected_index, Some(0));
        assert_eq!(sess.step(true).selected_index, Some(3));

        // 2. 1 window -> index 0; 0 windows -> None
        let single = sess.open(vec![mk(10)], false, 1, false, false, mon.id.clone(), rect, sf, 2100);
        assert_eq!(single.selected_index, Some(0));
        assert_eq!(single.selected_hwnd, Some(10));
        let empty = sess.open(vec![], false, 1, false, false, mon.id.clone(), rect, sf, 2200);
        assert_eq!(empty.selected_index, None);
        assert_eq!(empty.selected_hwnd, None);

        // 3. Multi-column grid directional navigation (5 items in 3 cols: [0,1,2] / [3,4])
        sess.open(
            vec![mk(1), mk(2), mk(3), mk(4), mk(5)],
            false,
            3,
            false,
            false,
            mon.id.clone(),
            rect,
            sf,
            2300,
        );
        assert_eq!(sess.selected_index(), Some(1));
        assert_eq!(sess.navigate(AltTabDirection::Down).unwrap().selected_index, Some(4));
        assert_eq!(sess.navigate(AltTabDirection::Down).unwrap().selected_index, Some(1));
        assert_eq!(sess.navigate(AltTabDirection::Right).unwrap().selected_index, Some(2));
        // Row 0 col 2 Down clamps to last item (4) in partial last row
        assert_eq!(sess.navigate(AltTabDirection::Down).unwrap().selected_index, Some(4));
        assert_eq!(sess.navigate(AltTabDirection::Up).unwrap().selected_index, Some(1));
        assert_eq!(sess.navigate(AltTabDirection::Left).unwrap().selected_index, Some(0));
        assert_eq!(sess.navigate(AltTabDirection::Left).unwrap().selected_index, Some(4));

        // 4. Compact 1-col list navigation wraps vertically
        let (c_rect, c_sf, c_cols) = compute_alttab_overlay_rect(3, true, &mon, 1.0);
        assert_eq!(c_cols, 1);
        assert!(c_rect.width() > 0 && c_rect.height() > 0);
        sess.open(
            vec![mk(1), mk(2), mk(3)],
            false,
            c_cols,
            true,
            true,
            mon.id.clone(),
            c_rect,
            c_sf,
            2400,
        );
        assert_eq!(sess.selected_index(), Some(1));
        assert_eq!(sess.navigate(AltTabDirection::Down).unwrap().selected_index, Some(2));
        assert_eq!(sess.navigate(AltTabDirection::Down).unwrap().selected_index, Some(0));
        assert_eq!(sess.navigate(AltTabDirection::Up).unwrap().selected_index, Some(2));

        // 5. Hover selection + in-place card removal re-selects neighbor cleanly
        assert!(sess.select_hwnd(2));
        assert_eq!(sess.selected_hwnd(), Some(2));
        assert!(sess.remove_hwnd(2)); // removes index 1 -> clamps to index 1 (hwnd 3)
        assert_eq!(sess.selected_hwnd(), Some(3));
        assert!(sess.remove_hwnd(3)); // removes last -> clamps to index 0 (hwnd 1)
        assert_eq!(sess.selected_hwnd(), Some(1));
        assert!(sess.remove_hwnd(1)); // empty -> None
        assert_eq!(sess.selected_hwnd(), None);
        assert!(sess.items().is_empty());

        // 6. WindowCoordinator::has_open_overlay reports true while alttab is visible (for click-outside cancel)
        let mut coord = WindowCoordinator::new();
        assert!(!coord.has_open_overlay());
        coord.show_shell_window("alttab").unwrap();
        assert!(coord.has_open_overlay());
        coord.hide_shell_window("alttab").unwrap();
        assert!(!coord.has_open_overlay());
    }

    #[test]
    fn osd_session_generation_fencing_late_thumbnail_and_dpi_positioning() {
        let mut sess = OsdSessionState::new();
        assert!(!sess.is_visible());
        assert_eq!(sess.current_visible_payload(), None);

        // 1. Standard Volume OSD uses 1400ms duration and clamps level <= 100
        let (shown, dur) = sess.show(OsdPayload {
            gen: 0,
            category: OsdCategory::Volume,
            level: Some(120),
            muted: false,
            label: "Громкость".into(),
            value: Some("100%".into()),
            active: None,
            lock_key: None,
            thumbnail: None,
            source: None,
            position: OsdPosition::BottomCenter,
        });
        assert_eq!(dur, OSD_AUTO_HIDE_STANDARD_MS);
        assert_eq!(shown.gen, 1);
        assert_eq!(shown.level, Some(100));
        assert!(sess.is_visible());
        assert!(!sess.is_exiting());

        // 2. Begin hide for gen 1, then rapid new trigger cancels hide cleanly!
        assert!(sess.begin_hide_if_gen(1));
        assert!(sess.is_exiting());
        assert_eq!(sess.current_visible_payload(), None);

        let (media_shown, media_dur) = sess.show(OsdPayload {
            gen: 0,
            category: OsdCategory::Media,
            level: None,
            muted: false,
            label: "Midnight City".into(),
            value: Some("M83".into()),
            active: Some(true),
            lock_key: None,
            thumbnail: None,
            source: Some("Spotify".into()),
            position: OsdPosition::TopRight,
        });
        assert_eq!(media_dur, OSD_AUTO_HIDE_MEDIA_MS);
        assert_eq!(media_shown.gen, 2);
        assert!(sess.is_visible());
        assert!(!sess.is_exiting());

        // Stale gen 1 completion MUST be ignored
        assert!(!sess.complete_hide_if_gen(1));
        assert!(sess.is_visible());

        // 3. Late cover art updates visible Media OSD in place WITHOUT bumping gen
        //    (including padded whitespace and empty-title fallback to "Медиа")
        let updated = sess
            .update_media_thumbnail_in_place("  Midnight City  ", "data:image/jpeg;base64,ART".into())
            .expect("late thumbnail should match trimmed title in place");
        assert_eq!(updated.gen, 2);
        assert_eq!(updated.thumbnail.as_deref(), Some("data:image/jpeg;base64,ART"));
        // Mismatched track title or duplicate thumbnail is ignored
        assert!(sess
            .update_media_thumbnail_in_place("Other Track", "data:image/jpeg;base64,X".into())
            .is_none());
        assert!(sess
            .update_media_thumbnail_in_place("Midnight City", "data:image/jpeg;base64,ART".into())
            .is_none());

        // Empty title with non-empty artist normalizes to "Медиа" in both payload and late thumbnail match
        let (untitled_media, _) = sess.show(OsdPayload {
            gen: 0,
            category: OsdCategory::Media,
            level: None,
            muted: false,
            label: normalize_media_osd_title("   "),
            value: Some("Radio Artist".into()),
            active: Some(true),
            lock_key: None,
            thumbnail: None,
            source: Some("Spotify".into()),
            position: OsdPosition::BottomCenter,
        });
        assert_eq!(untitled_media.gen, 3);
        assert_eq!(untitled_media.label, "Медиа");
        let untitled_art = sess
            .update_media_thumbnail_in_place("", "data:image/png;base64,UNTITLED".into())
            .expect("empty raw title should match normalized 'Медиа' label");
        assert_eq!(untitled_art.gen, 3);
        assert_eq!(
            untitled_art.thumbnail.as_deref(),
            Some("data:image/png;base64,UNTITLED")
        );

        // Matching gen 3 completes two-phase hide cleanly
        assert!(sess.begin_hide_if_gen(3));
        assert!(sess.complete_hide_if_gen(3));
        assert!(!sess.is_visible());
        assert_eq!(sess.current_visible_payload(), None);

        // 4. All 4 screen placements across 100%..=225% DPI + TextScaleFactor
        let mon_100 = MonitorWorkArea {
            id: "mon1".into(),
            is_primary: true,
            monitor_rect: PixelRect::new(0, 0, 1920, 1080),
            work_area: PixelRect::new(0, 0, 1920, 1016),
            dpi: 96,
        };
        let (bc, sf1) = compute_osd_window_rect(OsdPosition::BottomCenter, false, &mon_100, 1.0);
        assert!((sf1 - 1.0).abs() < 1e-6);
        assert_eq!(bc.width(), 280);
        assert_eq!(bc.height(), 80);
        assert_eq!(bc.left, (1920 - 280) / 2);
        assert_eq!(bc.bottom, 1016 - 12);

        let (tc, _) = compute_osd_window_rect(OsdPosition::TopCenter, false, &mon_100, 1.0);
        assert_eq!(tc.left, (1920 - 280) / 2);
        assert_eq!(tc.top, 12);

        let (tr, _) = compute_osd_window_rect(OsdPosition::TopRight, true, &mon_100, 1.0);
        assert_eq!(tr.width(), 320);
        assert_eq!(tr.height(), 88);
        assert_eq!(tr.right, 1920 - 12);
        assert_eq!(tr.top, 12);

        let (br, _) = compute_osd_window_rect(OsdPosition::BottomRight, true, &mon_100, 1.0);
        assert_eq!(br.right, 1920 - 12);
        assert_eq!(br.bottom, 1016 - 12);

        // 150% DPI * 1.25 TextScaleFactor = 1.875x effective scale
        let mon_hi = MonitorWorkArea {
            id: "mon_hi".into(),
            is_primary: true,
            monitor_rect: PixelRect::new(0, 0, 3840, 2160),
            work_area: PixelRect::new(0, 0, 3840, 2040),
            dpi: 144,
        };
        let (hi_rect, hi_sf) = compute_osd_window_rect(OsdPosition::BottomCenter, false, &mon_hi, 1.25);
        assert!((hi_sf - 1.875).abs() < 1e-6);
        assert_eq!(hi_rect.width(), (280.0 * 1.875_f64).round() as i32);
        assert_eq!(hi_rect.height(), (80.0 * 1.875_f64).round() as i32);
        assert!(mon_hi.work_area.covers(hi_rect));

        // 225% DPI stays strictly inside monitor work area even on compact 1280x720 display
        let mon_225 = MonitorWorkArea {
            id: "mon_225".into(),
            is_primary: true,
            monitor_rect: PixelRect::new(0, 0, 1280, 720),
            work_area: PixelRect::new(0, 0, 1280, 640),
            dpi: 216,
        };
        let (r225, sf225) = compute_osd_window_rect(OsdPosition::TopRight, true, &mon_225, 1.0);
        assert!((sf225 - 2.25).abs() < 1e-6);
        assert!(mon_225.work_area.covers(r225));

        // Dedicated osd window visibility MUST NOT mark WindowCoordinator::has_open_overlay()
        // so non-activating OSD never triggers click-outside dismissal hooks.
        let mut coord = WindowCoordinator::new();
        coord.show_shell_window("osd").unwrap();
        assert!(coord.is_window_visible("osd"));
        assert!(!coord.has_open_overlay());
    }

    #[test]
    fn story43_clipboard_window_rect_cursor_flip_center_dpi_and_overlay_hook() {
        let mon_100 = MonitorWorkArea {
            id: "mon1".into(),
            is_primary: true,
            monitor_rect: PixelRect::new(0, 0, 1920, 1080),
            work_area: PixelRect::new(0, 0, 1920, 1016),
            dpi: 96,
        };

        // 1. Center anchoring at 100% DPI -> exact 396x520 centered
        let (center_r, sf1) =
            compute_clipboard_window_rect(ClipboardAnchorMode::Center, None, &mon_100, 1.0);
        assert!((sf1 - 1.0).abs() < 1e-6);
        assert_eq!(center_r.width(), 396);
        assert_eq!(center_r.height(), 520);
        assert_eq!(center_r.left, (1920 - 396) / 2);
        assert_eq!(center_r.top, (1016 - 520) / 2);

        // 2. Cursor anchoring in middle -> card opens down-right of cursor
        let (cur_mid, _) = compute_clipboard_window_rect(
            ClipboardAnchorMode::Cursor,
            Some((400, 300)),
            &mon_100,
            1.0,
        );
        assert_eq!(cur_mid.width(), 396);
        assert_eq!(cur_mid.height(), 520);
        assert!(cur_mid.left >= 390 && cur_mid.top >= 290);
        assert!(mon_100.work_area.covers(cur_mid));

        // 3. Cursor near bottom-right corner -> flips cleanly inside work area
        let (cur_br, _) = compute_clipboard_window_rect(
            ClipboardAnchorMode::Cursor,
            Some((1880, 990)),
            &mon_100,
            1.0,
        );
        assert!(mon_100.work_area.covers(cur_br));
        assert!(cur_br.right <= 1920 - 8);
        assert!(cur_br.bottom <= 1016 - 8);
        assert!(cur_br.left < 1880);
        assert!(cur_br.top < 990);

        // 4. 150% DPI * 1.25 TextScaleFactor = 1.875x effective scale on 4K
        let mon_hi = MonitorWorkArea {
            id: "mon_hi".into(),
            is_primary: true,
            monitor_rect: PixelRect::new(0, 0, 3840, 2160),
            work_area: PixelRect::new(0, 0, 3840, 2040),
            dpi: 144,
        };
        let (hi_r, hi_sf) = compute_clipboard_window_rect(
            ClipboardAnchorMode::Cursor,
            Some((1200, 800)),
            &mon_hi,
            1.25,
        );
        assert!((hi_sf - 1.875).abs() < 1e-6);
        assert_eq!(hi_r.width(), (396.0 * 1.875_f64).round() as i32);
        assert_eq!(hi_r.height(), (520.0 * 1.875_f64).round() as i32);
        assert!(mon_hi.work_area.covers(hi_r));

        // 5. 225% DPI on compact 1280x720 work area clamps safely inside work area
        let mon_225 = MonitorWorkArea {
            id: "mon_225".into(),
            is_primary: true,
            monitor_rect: PixelRect::new(0, 0, 1280, 720),
            work_area: PixelRect::new(0, 0, 1280, 640),
            dpi: 216,
        };
        let (r225, sf225) = compute_clipboard_window_rect(
            ClipboardAnchorMode::Cursor,
            Some((1200, 600)),
            &mon_225,
            1.0,
        );
        assert!((sf225 - 2.25).abs() < 1e-6);
        assert!(mon_225.work_area.covers(r225));
        assert!(r225.height() <= 640);

        // 6. Clipboard visibility marks WindowCoordinator::has_open_overlay() for click-outside hook
        let mut coord = WindowCoordinator::new();
        assert!(!coord.has_open_overlay());
        coord.show_shell_window("clipboard").unwrap();
        assert!(coord.has_open_overlay());
        coord.hide_shell_window("clipboard").unwrap();
        assert!(!coord.has_open_overlay());
    }

    #[test]
    fn hotkey_relay_deduplicator_handles_toggle_start_and_osd_volume() {
        let mut dedup = HotkeyRelayDeduplicator::default();
        // Elevated ToggleStart accepted once, duplicate same relay id rejected, cross-source <140ms rejected
        assert!(dedup.accept(
            HotkeyEventSource::ElevatedHelperRelay,
            HotkeyRelayKind::ToggleStart,
            Some(10),
            1000
        ));
        assert!(!dedup.accept(
            HotkeyEventSource::ElevatedHelperRelay,
            HotkeyRelayKind::ToggleStart,
            Some(10),
            1050
        ));
        assert!(!dedup.accept(
            HotkeyEventSource::LocalMediumIl,
            HotkeyRelayKind::ToggleStart,
            None,
            1050
        ));
        assert!(dedup.accept(
            HotkeyEventSource::LocalMediumIl,
            HotkeyRelayKind::ToggleStart,
            None,
            1000 + HOTKEY_RELAY_DEDUP_WINDOW_MS
        ));

        // OsdVolumeStep allows fast same-source key repeats, suppresses cross-source <60ms echo
        assert!(dedup.accept(
            HotkeyEventSource::LocalMediumIl,
            HotkeyRelayKind::OsdVolumeStep,
            None,
            2000
        ));
        assert!(dedup.accept(
            HotkeyEventSource::LocalMediumIl,
            HotkeyRelayKind::OsdVolumeStep,
            None,
            2015
        ));
        assert!(!dedup.accept(
            HotkeyEventSource::ElevatedHelperRelay,
            HotkeyRelayKind::OsdVolumeStep,
            Some(11),
            2040
        ));
        assert!(dedup.accept(
            HotkeyEventSource::ElevatedHelperRelay,
            HotkeyRelayKind::OsdVolumeStep,
            Some(12),
            2015 + OSD_VOLUME_RELAY_DEDUP_WINDOW_MS
        ));
    }

    #[test]
    fn non_preview_modal_dismiss_grace_suppresses_click_race_without_blocking_preview() {
        let mut c = WindowCoordinator::new();
        assert!(!c.was_non_preview_modal_dismissed_within(1000, 500));

        // Open Start at t=1000 and dismiss on focus loss at t=1300 (simulating taskbar WM_LBUTTONDOWN)
        let _ = c.request_toggle_start(None, 1000);
        let _ = c.on_start_focus_lost_ex(1300, true);
        assert!(!c.is_start_open());
        assert!(c.was_non_preview_modal_dismissed_within(1380, 500));
        assert!(c.was_non_preview_modal_dismissed_within(1800, 500));
        assert!(!c.was_non_preview_modal_dismissed_within(1801, 500));

        // Interactive flyout dismissal also triggers the grace window
        let _ = c.request_open_flyout(FlyoutKind::Sound, 2000);
        let _ = c.on_flyout_focus_lost_ex(2300, true);
        assert!(c.was_non_preview_modal_dismissed_within(2400, 500));
        assert!(!c.was_non_preview_modal_dismissed_within(2900, 500));

        // Hover preview flyout must NEVER block second-click minimize toggling
        c.last_dismissed_ms
            .insert(TriggerId::Flyout(FlyoutKind::Preview), 3000);
        assert!(!c.was_non_preview_modal_dismissed_within(3050, 500));
    }

    #[test]
    fn native_tools_seams_overlay_classes_handoffs_and_external_bounds() {
        for cls in [
            "PrismBar.SnapOverlay",
            "PrismBar.ShotOverlay",
            "PrismBar.ShotChip",
            "PrismBar.ToolsMsg",
        ] {
            assert!(
                is_known_overlay_window_class(cls),
                "native overlay class {cls} must be excluded from fullscreen suppression"
            );
        }

        assert!(is_desktop_window_label(SCREENSHOT_EDITOR_LABEL));
        assert!(is_managed_shell_window_label(SCREENSHOT_EDITOR_LABEL));

        let mut c = WindowCoordinator::new();
        let ws = c
            .show_shell_window(SCREENSHOT_EDITOR_LABEL)
            .expect("screenshot_editor show");
        assert!(ws.visible);
        assert!(!ws.always_on_top);
        assert!(c.visible_desktop_window_labels().contains(&SCREENSHOT_EDITOR_LABEL));

        c.queue_pending_handoff(
            SCREENSHOT_EDITOR_LABEL,
            PendingHandoff::OpenScreenshot {
                session_id: "shot-42".to_string(),
            },
        );
        assert_eq!(
            c.consume_pending_handoff(SCREENSHOT_EDITOR_LABEL),
            Some(PendingHandoff::OpenScreenshot {
                session_id: "shot-42".to_string(),
            })
        );

        let snapped = c
            .apply_external_bounds("explorer", (100, 80, 1280, 840))
            .expect("external bounds apply");
        assert_eq!(snapped, PixelRect::new(100, 80, 1280, 840));
        assert_eq!(c.shell_window_restore_rect("explorer"), Some(snapped));
        assert!(c.apply_external_bounds("explorer", (500, 500, 500, 900)).is_err());
        assert!(c.apply_external_bounds("alttab", (0, 0, 800, 600)).is_err());

        c.remove_dynamic_shell_window(SCREENSHOT_EDITOR_LABEL);
        assert!(!c.is_window_visible(SCREENSHOT_EDITOR_LABEL));
    }

    #[test]
    fn start_surface_toggle_eliminates_outside_click_blink_and_switches_modes_honestly() {
        let mut c = WindowCoordinator::new();
        let shot_settings = StartSurfaceMode::Settings {
            section: Some("tools/screenshots".to_string()),
        };
        let snap_settings = StartSurfaceMode::Settings {
            section: Some("tools/window-snap".to_string()),
        };
        let general_settings = StartSurfaceMode::Settings { section: None };
        let style_explorer = StartSurfaceMode::StyleStudio {
            origin: "explorer".to_string(),
        };
        let style_tm = StartSurfaceMode::StyleStudio {
            origin: "task_manager".to_string(),
        };

        // 1. Open Screenshot Editor settings -> Opened, state reflects exact section.
        let (act, outcome) = c.request_toggle_start_surface(shot_settings.clone(), true, 1_000);
        assert_eq!(outcome, StartSurfaceToggleOutcome::Opened);
        assert_eq!(act.start_visible, Some(true));
        assert_eq!(
            c.start_surface_state(),
            StartSurfaceStateDto {
                open: true,
                mode: "settings".to_string(),
                settings_section: Some("tools/screenshots".to_string()),
            }
        );

        // 2. User clicks Screenshot Editor gear while Start is open:
        //    WM_LBUTTONDOWN fires outside shell rects -> dismisses Start at t=2_000!
        let shell_rects = [PixelRect::new(0, 1000, 1920, 1080)];
        let dismissed = c.on_global_mouse_down(900, 120, &shell_rects, 2_000);
        assert_eq!(dismissed.start_visible, Some(false));
        assert!(!c.is_start_open());
        assert_eq!(c.start_surface_state(), StartSurfaceStateDto::default());

        // 3. WM_LBUTTONUP -> React onClick arrives 280ms later (< 450ms grace!):
        //    MUST suppress reopen instead of flashing Start back open!
        let (act, outcome) = c.request_toggle_start_surface(shot_settings.clone(), true, 2_280);
        assert_eq!(outcome, StartSurfaceToggleOutcome::SuppressedRecentDismiss);
        assert_eq!(act, CoordinatorActions::default());
        assert!(!c.is_start_open());

        // 4. Subsequent intentional click opens cleanly!
        let (act, outcome) = c.request_toggle_start_surface(shot_settings.clone(), true, 2_500);
        assert_eq!(outcome, StartSurfaceToggleOutcome::Opened);
        assert_eq!(act.start_visible, Some(true));

        // 5. Clicking a DIFFERENT settings section switches in-place without closing!
        let (act, outcome) = c.request_toggle_start_surface(snap_settings.clone(), true, 3_000);
        assert_eq!(outcome, StartSurfaceToggleOutcome::SwitchedInPlace);
        assert_eq!(act, CoordinatorActions::default());
        assert_eq!(
            c.start_surface_state().settings_section.as_deref(),
            Some("tools/window-snap")
        );

        // 6. Clicking general Settings pin while ANY Settings section is open toggles it OFF!
        let (act, outcome) = c.request_toggle_start_surface(general_settings.clone(), true, 3_500);
        assert_eq!(outcome, StartSurfaceToggleOutcome::Closed);
        assert_eq!(act.start_visible, Some(false));
        assert!(!c.is_start_open());

        // 7. Explicit non-toggling open (`toggle = false`, e.g., Bar RMB menu) NEVER suppresses
        //    even 50ms after a focus-loss dismiss!
        let (_, _) = c.request_toggle_start_surface(general_settings.clone(), true, 4_000);
        let _ = c.on_start_focus_lost(4_500);
        let (act, outcome) = c.request_toggle_start_surface(general_settings.clone(), false, 4_550);
        assert_eq!(outcome, StartSurfaceToggleOutcome::Opened);
        assert_eq!(act.start_visible, Some(true));

        // 8. Style Studio across different origins matches for toggle-off!
        let (_, outcome) = c.request_toggle_start_surface(style_explorer.clone(), true, 5_000);
        assert_eq!(outcome, StartSurfaceToggleOutcome::SwitchedInPlace);
        assert_eq!(c.start_surface_state().mode, "style_studio");
        let (act, outcome) = c.request_toggle_start_surface(style_tm, true, 5_200);
        assert_eq!(outcome, StartSurfaceToggleOutcome::Closed);
        assert_eq!(act.start_visible, Some(false));

        // 9. sync_start_surface_mode tracks user-driven in-Start transitions cleanly.
        let _ = c.request_toggle_start(Some(true), 6_000);
        assert!(c.sync_start_surface_mode(StartSurfaceMode::Settings { section: None }));
        assert_eq!(c.start_surface_state().mode, "settings");
        assert!(!c.sync_start_surface_mode(StartSurfaceMode::Settings { section: None }));
        assert!(c.sync_start_surface_mode(StartSurfaceMode::Spaces));
        assert_eq!(c.start_surface_state().mode, "spaces");
    }
}
