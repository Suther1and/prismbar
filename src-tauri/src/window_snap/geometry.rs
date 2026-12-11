//! Pure Window Snap geometry, center magnet, portrait tiling, basis-point math,
//! wheel width adjustment, move-hit classification, and measured HUD picker layout
//! (Blueprint §2.4, §2.9).
//!
//! All coordinates are physical desktop pixels matching `PixelRect` (`left, top, right, bottom`).
//! Owned by Wave-1 worker `snap-core` (A2).

use crate::coordinator::PixelRect;
pub use crate::elevated_snap::SnapRect;
use crate::tools_config::{
    LearnedSize, SnapPreset, SNAP_BP_MAX, SNAP_BP_MIN_SIZE, WINDOW_SNAP_GAP_MAX_PX,
};

/// Comfortable landscape target height at 100% DPI (96 DPI), matching WinDropper 1.3.
pub const COMFORTABLE_HEIGHT_LOGICAL_PX: f32 = 1210.0;
/// Maximum share of landscape work-area height for comfortable/partial mode (`84%`).
pub const COMFORTABLE_HEIGHT_MAX_PCT: i64 = 84;
/// Center magnet half-width at 100% DPI (`±160px`, capped at `5%` of work-area width).
pub const CENTER_MAGNET_LOGICAL_PX: f32 = 160.0;
pub const CENTER_MAGNET_MAX_PCT: i64 = 5;
/// Top/bottom landscape edge snap threshold (`16%` from top or bottom of work area).
pub const EDGE_SNAP_PCT: i64 = 16;
/// Mouse-wheel live width adjustment step at 100% DPI (`±80px`).
pub const WHEEL_WIDTH_STEP_LOGICAL_PX: f32 = 80.0;
/// Minimum wheel-adjusted width at 100% DPI (`min(1000 * scale, 60% workW)`).
pub const WHEEL_MIN_WIDTH_LOGICAL_PX: f32 = 1000.0;
pub const WHEEL_MIN_WIDTH_MAX_PCT: i64 = 60;
/// Measured HUD picker layout logical metrics (Blueprint §2.4).
pub const PICKER_MIN_SEGMENT_LOGICAL_PX: f32 = 220.0;
/// Compact minimum width for the 4th save-action segment (`Запомнить` / `Обновить` / `Сохранено`).
pub const PICKER_ACTION_MIN_SEGMENT_LOGICAL_PX: f32 = 132.0;
pub const PICKER_HEIGHT_LOGICAL_PX: f32 = 44.0;
pub const PICKER_TOP_MARGIN_LOGICAL_PX: f32 = 12.0;
pub const PICKER_PAD_X_LOGICAL_PX: f32 = 6.0;
pub const PICKER_PAD_Y_LOGICAL_PX: f32 = 5.0;
pub const PICKER_SEGMENT_GAP_LOGICAL_PX: f32 = 4.0;
/// Total spacing between segment 2 and segment 3 holding symmetric margin + 1px hairline divider.
pub const PICKER_DIVIDER_GAP_LOGICAL_PX: f32 = 12.0;
/// Portrait tile seam inset clamp (`DWMWA_VISIBLE_FRAME_BORDER_THICKNESS`, `1..=4px`).
pub const TILE_SEAM_INSET_MIN_PX: i32 = 1;
pub const TILE_SEAM_INSET_MAX_PX: i32 = 4;

/// Placement mode for Window Snap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapMode {
    /// User-saved per-app preset or explicit custom bounds.
    Custom,
    /// Landscape comfortable/partial height (`min(1210 * scale, 84% workH)`).
    Partial,
    /// Landscape full work-area height (`workH - 2 * gap`).
    Full,
    /// Portrait exact top half (`workW × floor(workH / 2)`, 0 gap).
    PortraitTop,
    /// Portrait exact bottom half (`workW × ceil(workH / 2)`, 0 gap).
    PortraitBottom,
}

impl SnapMode {
    #[inline]
    pub fn from_tall(tall: bool) -> Self {
        if tall {
            Self::Full
        } else {
            Self::Partial
        }
    }

    #[inline]
    pub fn is_tall(self) -> bool {
        matches!(self, Self::Full)
    }

    #[inline]
    pub fn is_portrait(self) -> bool {
        matches!(self, Self::PortraitTop | Self::PortraitBottom)
    }
}

/// Measured segment dimensions (physical pixels) for the top-center HUD picker.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SegmentMeasure {
    pub width_px: i32,
    pub height_px: i32,
}

/// Resolved HUD picker bounding box, its 4 disjoint segment rectangles
/// (`[Мой вариант / App, Неполная высота, Полная высота, Запомнить/Обновить]`), and the
/// physical X coordinate of the 1px hairline visual divider before segment 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickerLayout {
    pub rect: PixelRect,
    pub segments: [PixelRect; 4],
    pub divider_x: i32,
}

/// Input parameters for [`place`] / [`place_detailed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceInput {
    pub work: PixelRect,
    pub current: PixelRect,
    pub cursor_x: i32,
    pub cursor_y: i32,
    /// Desired width in physical pixels (`<= 0` falls back to `current.width()`).
    pub desired_w: i32,
    /// Desired height in physical pixels (`<= 0` falls back to `comfortable_height` / `current.height()`).
    pub desired_h: i32,
    pub min_w: i32,
    pub min_h: i32,
    pub resizable: bool,
    pub gap_px: i32,
    pub center_magnet: bool,
    pub dpi: u32,
    pub mode: SnapMode,
}

/// Detailed result from [`place_detailed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceResult {
    pub rect: PixelRect,
    pub effective_mode: SnapMode,
    pub is_portrait: bool,
    pub effective_gap_px: i32,
    pub snapped_center_x: bool,
    pub snapped_top_edge: bool,
    pub snapped_bottom_edge: bool,
}

/// Monitor-independent rectangle encoded in work-area basis points (`0..=10000`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PresetBp {
    pub x_bp: u16,
    pub y_bp: u16,
    pub w_bp: u16,
    pub h_bp: u16,
}

/// Safe clamp matching WinDropper's `wd::limit(v, low, high)`: when `high < low`, returns `low`.
#[inline]
pub fn limit(v: i32, low: i32, high: i32) -> i32 {
    v.min(high.max(low)).max(low)
}

/// Safe `i64` clamp returning `low` whenever `high < low`.
#[inline]
fn limit_i64(v: i64, low: i64, high: i64) -> i64 {
    v.min(high.max(low)).max(low)
}

/// Sanitizes a UI scale factor (`dpi / 96.0`), defaulting invalid values to `1.0`.
#[inline]
pub fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale.clamp(0.5, 4.0)
    } else {
        1.0
    }
}

/// Computes DPI scale (`dpi / 96.0`, clamped `[0.5, 4.0]`; `0` -> `1.0`).
#[inline]
pub fn dpi_scale(dpi: u32) -> f32 {
    if dpi == 0 {
        1.0
    } else {
        sanitize_scale(dpi as f32 / 96.0)
    }
}

/// Constructs a `PixelRect` from `(x, y, w, h)` with non-negative dimensions.
#[inline]
pub fn pixel_rect_from_xywh(x: i32, y: i32, w: i32, h: i32) -> PixelRect {
    let w = w.max(0);
    let h = h.max(0);
    PixelRect::new(x, y, x.saturating_add(w), y.saturating_add(h))
}

/// Converts `PixelRect` (`left, top, right, bottom`) to wire `SnapRect` (`x, y, w, h`).
#[inline]
pub fn pixel_rect_to_snap_rect(r: PixelRect) -> SnapRect {
    SnapRect {
        x: r.left,
        y: r.top,
        w: r.width(),
        h: r.height(),
    }
}

/// Converts wire `SnapRect` (`x, y, w, h`) to `PixelRect` (`left, top, right, bottom`).
#[inline]
pub fn snap_rect_to_pixel_rect(r: SnapRect) -> PixelRect {
    pixel_rect_from_xywh(r.x, r.y, r.w, r.h)
}

/// Chebyshev pixel distance between two rectangles (`max(|dx|, |dy|, |dw|, |dh|)`), matching `wd::error`.
#[inline]
pub fn rect_error(a: PixelRect, b: PixelRect) -> i32 {
    let dx = (a.left as i64 - b.left as i64).abs();
    let dy = (a.top as i64 - b.top as i64).abs();
    let dw = (a.width() as i64 - b.width() as i64).abs();
    let dh = (a.height() as i64 - b.height() as i64).abs();
    dx.max(dy).max(dw).max(dh).min(i32::MAX as i64) as i32
}

/// Returns `true` if `work` is a portrait work area (`height > width`).
#[inline]
pub fn is_portrait_work(work: PixelRect) -> bool {
    work.height() > work.width()
}

/// Clamps requested outer gap to `0..=40` and at most `min(workW, workH) / 8` (always `0` in portrait).
#[inline]
pub fn effective_gap(work: PixelRect, gap_px: i32) -> i32 {
    let w = work.width();
    let h = work.height();
    if h > w || w <= 0 || h <= 0 {
        return 0;
    }
    let max_gap = (w.min(h) / 8).min(WINDOW_SNAP_GAP_MAX_PX as i32);
    limit(gap_px, 0, max_gap)
}

/// Comfortable (partial) landscape height: `min(1210 * scale, 84% workH)`.
#[inline]
pub fn comfortable_height(work_h: i32, scale: f32) -> i32 {
    let s = sanitize_scale(scale);
    let scaled = (COMFORTABLE_HEIGHT_LOGICAL_PX * s).round() as i32;
    let pct_cap = ((work_h.max(1) as i64) * COMFORTABLE_HEIGHT_MAX_PCT / 100) as i32;
    scaled.min(pct_cap).max(1)
}

/// Horizontal center magnet capture half-width: `min(160 * scale, 5% workW)`.
#[inline]
pub fn center_magnet_threshold_px(work_w: i32, scale: f32) -> i32 {
    let s = sanitize_scale(scale);
    let scaled = (CENTER_MAGNET_LOGICAL_PX * s).round() as i32;
    let pct_cap = ((work_w.max(0) as i64) * CENTER_MAGNET_MAX_PCT / 100) as i32;
    scaled.min(pct_cap).max(0)
}

/// Adjusts landscape target width by `steps` mouse-wheel notches (`±80 * scale`),
/// clamped to `[min(1000 * scale, 60% workW), workW - 2 * gap]`.
pub fn wheel_adjust_width(
    current_w: i32,
    steps: i32,
    work: PixelRect,
    gap_px: i32,
    scale: f32,
) -> i32 {
    let work_w = work.width().max(1);
    if is_portrait_work(work) {
        return current_w.max(1);
    }
    let s = sanitize_scale(scale);
    let gap = effective_gap(work, gap_px);
    let step_px = (WHEEL_WIDTH_STEP_LOGICAL_PX * s).round().max(1.0) as i32;
    let min_w = ((WHEEL_MIN_WIDTH_LOGICAL_PX * s).round() as i32)
        .min(((work_w as i64) * WHEEL_MIN_WIDTH_MAX_PCT / 100) as i32)
        .max(1);
    let max_w = (work_w - gap * 2).max(1);
    let next = (current_w as i64).saturating_add((steps as i64).saturating_mul(step_px as i64));
    limit_i64(next, min_w.min(max_w) as i64, max_w as i64) as i32
}

/// Applies a live wheel-adjusted width to an active saved preset preview without mutating
/// the stored preset, preserving its vertical placement and centering horizontally around
/// its prior midpoint while clamping within `work`.
pub fn adjust_preset_width_live(
    live_rect: PixelRect,
    new_w: i32,
    min_w: i32,
    work: PixelRect,
) -> PixelRect {
    let work_w = work.width().max(1);
    let w = new_w.max(min_w.max(1));
    let center_x = live_rect.left as i64 + (live_rect.width() as i64) / 2;
    let x = limit_i64(
        center_x - (w as i64) / 2,
        work.left as i64,
        work.left as i64 + work_w as i64 - w as i64,
    ) as i32;
    PixelRect::new(x, live_rect.top, x.saturating_add(w), live_rect.bottom)
}

/// Core Window Snap placement calculation returning full metadata alongside the target rectangle.
pub fn place_detailed(input: &PlaceInput) -> PlaceResult {
    let work = input.work;
    let work_w = work.width().max(1);
    let work_h = work.height().max(1);
    let portrait = work_h > work_w;
    let scale = dpi_scale(input.dpi);
    let gap = effective_gap(work, input.gap_px);

    let portrait_top = match input.mode {
        SnapMode::PortraitTop => true,
        SnapMode::PortraitBottom => false,
        _ => (input.cursor_y as i64) < (work.top as i64 + (work_h as i64) / 2),
    };

    let (mut w, mut h, effective_mode) = if !input.resizable {
        let cur_w = input.current.width().max(1);
        let cur_h = input.current.height().max(1);
        let eff_mode = if portrait {
            if portrait_top {
                SnapMode::PortraitTop
            } else {
                SnapMode::PortraitBottom
            }
        } else {
            input.mode
        };
        (cur_w, cur_h, eff_mode)
    } else if portrait {
        let half_top = work_h / 2;
        let half_h = if portrait_top {
            half_top
        } else {
            work_h - half_top
        };
        let eff_mode = if portrait_top {
            SnapMode::PortraitTop
        } else {
            SnapMode::PortraitBottom
        };
        (work_w, half_h, eff_mode)
    } else {
        let base_w = if input.desired_w > 0 {
            input.desired_w
        } else {
            input.current.width().max(1)
        };
        match input.mode {
            SnapMode::Full => (base_w, (work_h - gap * 2).max(1), SnapMode::Full),
            SnapMode::Custom => {
                let base_h = if input.desired_h > 0 {
                    input.desired_h
                } else {
                    input.current.height().max(1)
                };
                (base_w, base_h, SnapMode::Custom)
            }
            SnapMode::Partial | SnapMode::PortraitTop | SnapMode::PortraitBottom => {
                let base_h = if input.desired_h > 0 {
                    input.desired_h
                } else {
                    comfortable_height(work_h, scale)
                };
                (base_w, base_h, SnapMode::Partial)
            }
        }
    };

    if input.resizable {
        let max_w = (work_w - gap * 2).max(1);
        let max_h = (work_h - gap * 2).max(1);
        w = w.min(max_w).max(input.min_w.max(1));
        h = h.min(max_h).max(input.min_h.max(1));
    }
    w = w.max(1);
    h = h.max(1);

    let mut x = work.left as i64 + ((work_w as i64) - (w as i64)) / 2;
    let mut y = work.top as i64 + ((work_h as i64) - (h as i64)) / 2;
    let mut snapped_center_x = false;
    let mut snapped_top_edge = false;
    let mut snapped_bottom_edge = false;

    if portrait {
        y = if portrait_top {
            work.top as i64 + gap as i64
        } else {
            work.top as i64 + work_h as i64 - gap as i64 - h as i64
        };
    } else {
        let center_x = work.left as i64 + (work_w as i64) / 2;
        let dx = (input.cursor_x as i64 - center_x).abs();
        let magnet_thresh = center_magnet_threshold_px(work_w, scale) as i64;
        if input.center_magnet && dx <= magnet_thresh {
            snapped_center_x = true;
        } else {
            x = input.cursor_x as i64 - (w as i64) / 2;
        }

        let top_band = work.top as i64 + (work_h as i64) * EDGE_SNAP_PCT / 100;
        let bottom_band = work.top as i64 + (work_h as i64) * (100 - EDGE_SNAP_PCT) / 100;
        if (input.cursor_y as i64) < top_band {
            y = work.top as i64 + gap as i64;
            snapped_top_edge = true;
        }
        if (input.cursor_y as i64) > bottom_band {
            y = work.top as i64 + work_h as i64 - gap as i64 - h as i64;
            snapped_bottom_edge = true;
            snapped_top_edge = false;
        }
    }

    // Keep the window within work area (respecting gap) and ensure oversized windows keep
    // their top-left title bar reachable at `(work.left, work.top)`.
    let min_x = work.left as i64 + (gap as i64).min((work_w as i64 - w as i64).max(0));
    let max_x = work.left as i64 + work_w as i64 - gap as i64 - w as i64;
    let min_y = work.top as i64 + (gap as i64).min((work_h as i64 - h as i64).max(0));
    let max_y = work.top as i64 + work_h as i64 - gap as i64 - h as i64;
    x = limit_i64(x, min_x, max_x);
    y = limit_i64(y, min_y, max_y);

    let x_i32 = x.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    let y_i32 = y.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
    PlaceResult {
        rect: pixel_rect_from_xywh(x_i32, y_i32, w, h),
        effective_mode,
        is_portrait: portrait,
        effective_gap_px: gap,
        snapped_center_x,
        snapped_top_edge,
        snapped_bottom_edge,
    }
}

/// Core Window Snap placement calculation returning the target `PixelRect`.
#[inline]
pub fn place(input: &PlaceInput) -> PixelRect {
    place_detailed(input).rect
}

/// Seamless zero-gap portrait tile compensation (`platform.h::tileFrame`, Blueprint §2.4).
///
/// DWM's reported extended frame includes a translucent 1–4 px outline (`DWMWA_VISIBLE_FRAME_BORDER_THICKNESS`).
/// On portrait monitors for full-width resizable top/bottom halves, extends the inner seam edge
/// across the midpoint by `border_px.clamp(1, 4)` so opaque interiors meet seamlessly when paired
/// with `DWMWCP_DONOTROUND`. Non-portrait, non-full-width, or fixed-size targets are returned untouched.
pub fn tile_frame(
    target: PixelRect,
    work: PixelRect,
    border_px: i32,
    resizable: bool,
) -> PixelRect {
    let work_w = work.width();
    let work_h = work.height();
    if !resizable
        || work_h <= work_w
        || target.left != work.left
        || target.right != work.right
    {
        return target;
    }
    let split = work.top + work_h / 2;
    let inset = border_px.clamp(TILE_SEAM_INSET_MIN_PX, TILE_SEAM_INSET_MAX_PX);
    if target.top == work.top && target.bottom == split {
        PixelRect::new(target.left, target.top, target.right, target.bottom + inset)
    } else if target.top == split && target.bottom == work.bottom {
        PixelRect::new(target.left, target.top - inset, target.right, target.bottom)
    } else {
        target
    }
}

/// Returns `true` if `tile_frame` applies a portrait seam inset to `target`.
#[inline]
pub fn is_portrait_tiled_seam(target: PixelRect, work: PixelRect, resizable: bool) -> bool {
    tile_frame(target, work, 1, resizable) != target
}

/// Classifies whether a `WM_NCHITTEST` hit code + press point represents a title-bar move rather
/// than a resize border or caption button (`platform.h::moveHit`).
///
/// Accepts `HTCAPTION` (`2`) directly. Also accepts `HTCLIENT` (`1`), `HTTRANSPARENT` (`-1`),
/// and `HTNOWHERE` (`0`) when the press point lies strictly inside the window's 6-logical-px
/// resize border (handling Windows Explorer's XAML title bar and borderless custom chrome).
pub fn move_hit(
    hit_test: i32,
    bounds: PixelRect,
    pressed_x: i32,
    pressed_y: i32,
    dpi: u32,
) -> bool {
    const HTNOWHERE: i32 = 0;
    const HTCLIENT: i32 = 1;
    const HTCAPTION: i32 = 2;
    const HTTRANSPARENT: i32 = -1;

    if hit_test == HTCAPTION {
        return true;
    }
    if hit_test != HTCLIENT && hit_test != HTTRANSPARENT && hit_test != HTNOWHERE {
        return false;
    }
    let d = if dpi == 0 { 96 } else { dpi } as i64;
    let edge = (((6 * d + 48) / 96) as i32).max(4);
    pressed_x >= bounds.left + edge
        && pressed_x < bounds.right - edge
        && pressed_y >= bounds.top + edge
        && pressed_y < bounds.bottom - edge
}

/// Computes the measured top-center 4-segment HUD picker layout (Blueprint §2.4 + 3.5.1 in-place save).
///
/// - Mode segments (0..=2) minimum width: `220 * scale`
/// - Compact save-action segment (3) minimum width: `132 * scale`, separated by a 1px hairline divider
/// - Height: `44 * scale` (grows if measured text height requires more room at any DPI / TextScale)
/// - Top: `work.top + 12 * scale`, centered horizontally, clamped strictly inside `work`
/// - Independent of the window grab point.
pub fn picker_layout(
    work: PixelRect,
    segments: &[SegmentMeasure; 4],
    scale: f32,
) -> PickerLayout {
    let work_w = work.width().max(1);
    let work_h = work.height().max(1);
    let s = sanitize_scale(scale);

    let min_mode_w = (PICKER_MIN_SEGMENT_LOGICAL_PX * s).round().max(1.0) as i32;
    let min_action_w = (PICKER_ACTION_MIN_SEGMENT_LOGICAL_PX * s)
        .round()
        .max(1.0) as i32;
    let min_pill_h = (PICKER_HEIGHT_LOGICAL_PX * s).round().max(1.0) as i32;
    let top_margin = (PICKER_TOP_MARGIN_LOGICAL_PX * s).round().max(0.0) as i32;
    let mut pad_x = (PICKER_PAD_X_LOGICAL_PX * s).round().max(1.0) as i32;
    let mut pad_y = (PICKER_PAD_Y_LOGICAL_PX * s).round().max(1.0) as i32;
    let mut seg_gap = (PICKER_SEGMENT_GAP_LOGICAL_PX * s).round().max(1.0) as i32;
    let mut divider_gap = (PICKER_DIVIDER_GAP_LOGICAL_PX * s).round().max(3.0) as i32;

    let mut seg_widths = [
        segments[0].width_px.max(min_mode_w),
        segments[1].width_px.max(min_mode_w),
        segments[2].width_px.max(min_mode_w),
        segments[3].width_px.max(min_action_w),
    ];
    let max_measured_h = segments
        .iter()
        .map(|m| m.height_px.max(0))
        .max()
        .unwrap_or(0);
    let desired_h = if max_measured_h > 0 {
        (max_measured_h + pad_y * 2).max(min_pill_h)
    } else {
        min_pill_h
    };
    let pill_h = desired_h.min(work_h).max(1);
    if pill_h <= pad_y * 2 {
        pad_y = ((pill_h - 1) / 2).max(0);
    }

    let raw_inner: i64 = seg_widths[0] as i64
        + seg_widths[1] as i64
        + seg_widths[2] as i64
        + seg_widths[3] as i64;
    let raw_total = raw_inner + (pad_x as i64) * 2 + (seg_gap as i64) * 2 + (divider_gap as i64);
    let pill_w = raw_total.min(work_w as i64).max(1) as i32;

    if raw_total > pill_w as i64 {
        // Compress padding/gaps only if work area is extremely narrow.
        if pill_w < pad_x * 2 + seg_gap * 2 + divider_gap + 4 {
            pad_x = 0;
            seg_gap = 0;
            divider_gap = if pill_w >= 5 { 1 } else { 0 };
        }
        let avail = (pill_w - pad_x * 2 - seg_gap * 2 - divider_gap).max(0);
        if avail == 0 {
            seg_widths = [0, 0, 0, 0];
        } else {
            let sum = raw_inner.max(1);
            let w0 = ((seg_widths[0] as i64 * avail as i64) / sum) as i32;
            let w1 = ((seg_widths[1] as i64 * avail as i64) / sum) as i32;
            let w2 = ((seg_widths[2] as i64 * avail as i64) / sum) as i32;
            let w3 = (avail - w0 - w1 - w2).max(0);
            seg_widths = [w0.max(0), w1.max(0), w2.max(0), w3];
        }
    }

    let pill_x = work.left + (work_w - pill_w) / 2;
    let pill_y = work.top + top_margin.min((work_h - pill_h).max(0));
    let rect = pixel_rect_from_xywh(pill_x, pill_y, pill_w, pill_h);

    let seg_top = rect.top + pad_y;
    let seg_bottom = (rect.bottom - pad_y).max(seg_top + 1).min(rect.bottom);
    let mut cursor_x = rect.left + pad_x;
    let mut out_segments = [PixelRect::new(0, 0, 0, 0); 4];
    let mut divider_x = rect.right;
    for (idx, w) in seg_widths.into_iter().enumerate() {
        let left = cursor_x.min(rect.right);
        let right = (left + w).min(rect.right);
        out_segments[idx] = PixelRect::new(left, seg_top, right, seg_bottom);
        if idx == 2 {
            divider_x = (right + divider_gap / 2).clamp(rect.left, rect.right);
            cursor_x = right + divider_gap;
        } else {
            cursor_x = right + seg_gap;
        }
    }

    PickerLayout {
        rect,
        segments: out_segments,
        divider_x,
    }
}

/// Convenience wrapper over [`picker_layout`] accepting raw segment widths (`&[i32; 4]`).
#[inline]
pub fn picker_layout_widths(
    work: PixelRect,
    segment_widths: &[i32; 4],
    scale: f32,
) -> PickerLayout {
    let measures = [
        SegmentMeasure {
            width_px: segment_widths[0],
            height_px: 0,
        },
        SegmentMeasure {
            width_px: segment_widths[1],
            height_px: 0,
        },
        SegmentMeasure {
            width_px: segment_widths[2],
            height_px: 0,
        },
        SegmentMeasure {
            width_px: segment_widths[3],
            height_px: 0,
        },
    ];
    picker_layout(work, &measures, scale)
}

/// Hit-tests `(x, y)` against the measured HUD picker layout, returning segment index `0`, `1`, `2`, or `3`.
#[inline]
pub fn picked(layout: &PickerLayout, x: i32, y: i32) -> Option<u8> {
    if !layout.rect.contains(x, y) {
        return None;
    }
    for (idx, seg) in layout.segments.iter().enumerate() {
        if seg.contains(x, y) {
            return Some(idx as u8);
        }
    }
    None
}

/// Converts a physical pixel offset/size `px` inside `span` to basis points (`0..=10000`).
#[inline]
pub fn px_to_bp(px: i32, span: i32) -> u16 {
    if span <= 0 || px <= 0 {
        return 0;
    }
    let bp = ((px as i64) * (SNAP_BP_MAX as i64) + (span as i64) / 2) / (span as i64);
    bp.clamp(0, SNAP_BP_MAX as i64) as u16
}

/// Converts a physical pixel size `px` inside `span` to non-zero basis points (`1..=10000`).
#[inline]
pub fn px_to_bp_size(px: i32, span: i32) -> u16 {
    px_to_bp(px, span).clamp(SNAP_BP_MIN_SIZE, SNAP_BP_MAX)
}

/// Converts basis points (`0..=10000`) back to physical pixels inside `span`.
#[inline]
pub fn bp_to_px(bp: u16, span: i32) -> i32 {
    if span <= 0 {
        return 0;
    }
    let clamped = bp.min(SNAP_BP_MAX) as i64;
    ((clamped * (span as i64) + (SNAP_BP_MAX as i64) / 2) / (SNAP_BP_MAX as i64)) as i32
}

/// Encodes a physical rectangle relative to `work` into basis points (`0..=10000`).
pub fn rect_to_preset_bp(rect: PixelRect, work: PixelRect) -> PresetBp {
    let work_w = work.width().max(1);
    let work_h = work.height().max(1);
    PresetBp {
        x_bp: px_to_bp(rect.left - work.left, work_w),
        y_bp: px_to_bp(rect.top - work.top, work_h),
        w_bp: px_to_bp_size(rect.width(), work_w),
        h_bp: px_to_bp_size(rect.height(), work_h),
    }
}

/// Decodes basis points into a physical rectangle clamped inside `work`.
pub fn preset_bp_to_rect(bp: PresetBp, work: PixelRect) -> PixelRect {
    let work_w = work.width().max(1);
    let work_h = work.height().max(1);
    let w = bp_to_px(bp.w_bp.clamp(SNAP_BP_MIN_SIZE, SNAP_BP_MAX), work_w).clamp(1, work_w);
    let h = bp_to_px(bp.h_bp.clamp(SNAP_BP_MIN_SIZE, SNAP_BP_MAX), work_h).clamp(1, work_h);
    let raw_x = work.left + bp_to_px(bp.x_bp.min(SNAP_BP_MAX), work_w);
    let raw_y = work.top + bp_to_px(bp.y_bp.min(SNAP_BP_MAX), work_h);
    let x = limit(raw_x, work.left, work.left + work_w - w);
    let y = limit(raw_y, work.top, work.top + work_h - h);
    pixel_rect_from_xywh(x, y, w, h)
}

/// Converts a stored [`SnapPreset`] into a physical `PixelRect` inside `work`.
#[inline]
pub fn snap_preset_to_rect(preset: &SnapPreset, work: PixelRect) -> PixelRect {
    preset_bp_to_rect(
        PresetBp {
            x_bp: preset.x_bp,
            y_bp: preset.y_bp,
            w_bp: preset.w_bp,
            h_bp: preset.h_bp,
        },
        work,
    )
}

/// Creates a normalized [`SnapPreset`] from a physical `PixelRect` inside `work`.
pub fn rect_to_snap_preset(
    rect: PixelRect,
    work: PixelRect,
    display_name: String,
    saved_at: u64,
) -> SnapPreset {
    let bp = rect_to_preset_bp(rect, work);
    let mut preset = SnapPreset {
        display_name,
        x_bp: bp.x_bp,
        y_bp: bp.y_bp,
        w_bp: bp.w_bp,
        h_bp: bp.h_bp,
        saved_at,
    };
    preset.normalize();
    preset
}

/// Decodes a stored [`LearnedSize`] into physical `(width, height)` for `work`.
#[inline]
pub fn learned_size_to_px(learned: &LearnedSize, work: PixelRect) -> (i32, i32) {
    let work_w = work.width().max(1);
    let work_h = work.height().max(1);
    let w = bp_to_px(learned.w_bp.clamp(SNAP_BP_MIN_SIZE, SNAP_BP_MAX), work_w).clamp(1, work_w);
    let h = bp_to_px(learned.h_bp.clamp(SNAP_BP_MIN_SIZE, SNAP_BP_MAX), work_h).clamp(1, work_h);
    (w, h)
}

/// Encodes a physical `PixelRect` inside `work` into a normalized [`LearnedSize`].
pub fn rect_to_learned_size(
    rect: PixelRect,
    work: PixelRect,
    display_name: String,
    tall: bool,
) -> LearnedSize {
    let work_w = work.width().max(1);
    let work_h = work.height().max(1);
    let mut learned = LearnedSize {
        display_name,
        w_bp: px_to_bp_size(rect.width(), work_w),
        h_bp: px_to_bp_size(rect.height(), work_h),
        tall,
    };
    learned.normalize();
    learned
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic xorshift64 PRNG with fixed seed (zero `rand` crate dependency).
    struct XorShift64 {
        state: u64,
    }

    impl XorShift64 {
        fn new(seed: u64) -> Self {
            Self {
                state: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed },
            }
        }

        fn next_u64(&mut self) -> u64 {
            let mut x = self.state;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.state = x;
            x
        }

        fn range_i32(&mut self, low: i32, high_inclusive: i32) -> i32 {
            let span = (high_inclusive as i64 - low as i64 + 1).max(1) as u64;
            (low as i64 + (self.next_u64() % span) as i64) as i32
        }
    }

    #[test]
    fn deterministic_15000_case_geometry_fuzz() {
        let mut rng = XorShift64::new(0x4901_2A5E_7F3C_9D11);
        let dpis = [96u32, 120, 144, 168, 192];
        let modes = [
            SnapMode::Custom,
            SnapMode::Partial,
            SnapMode::Full,
            SnapMode::PortraitTop,
            SnapMode::PortraitBottom,
        ];

        for case in 0..15_000usize {
            let ax = rng.range_i32(-8000, 8000);
            let ay = rng.range_i32(-4000, 4000);
            let aw = rng.range_i32(640, 7680);
            let ah = rng.range_i32(480, 4320);
            let work = pixel_rect_from_xywh(ax, ay, aw, ah);

            let orig_w = rng.range_i32(120, 3800);
            let orig_h = rng.range_i32(100, 2200);
            let current = pixel_rect_from_xywh(0, 0, orig_w, orig_h);

            let cursor_x = rng.range_i32(ax - 200, ax + aw + 200);
            let cursor_y = rng.range_i32(ay - 200, ay + ah + 200);
            let desired_w = rng.range_i32(0, 7200);
            let desired_h = rng.range_i32(0, 4200);
            // Occasionally force oversized min sizes to stress title-bar reachability.
            let (min_w, min_h) = if case % 37 == 0 {
                (aw + rng.range_i32(50, 600), ah + rng.range_i32(50, 600))
            } else {
                (rng.range_i32(80, 400), rng.range_i32(60, 300))
            };
            let resizable = (rng.next_u64() % 4) != 0;
            // Include out-of-range gaps (negative and > 40) to prove strict 0..=40 clamping.
            let raw_gap = rng.range_i32(-10, 90);
            let center_magnet = (rng.next_u64() % 5) != 0;
            let dpi = dpis[(rng.next_u64() as usize) % dpis.len()];
            let mode = modes[(rng.next_u64() as usize) % modes.len()];

            let input = PlaceInput {
                work,
                current,
                cursor_x,
                cursor_y,
                desired_w,
                desired_h,
                min_w,
                min_h,
                resizable,
                gap_px: raw_gap,
                center_magnet,
                dpi,
                mode,
            };

            let res = place_detailed(&input);
            let r = res.rect;

            // 1. Effective gap clamp strictly 0..=40 (and 0 on portrait)
            assert!(
                res.effective_gap_px >= 0 && res.effective_gap_px <= WINDOW_SNAP_GAP_MAX_PX as i32,
                "case {case}: gap out of 0..=40: {}",
                res.effective_gap_px
            );
            if res.is_portrait {
                assert_eq!(res.effective_gap_px, 0, "case {case}: portrait gap must be 0");
            }

            // 2. Containment or top-left title-bar reachability
            let within = r.left >= work.left
                && r.top >= work.top
                && if r.width() > work.width() {
                    r.left == work.left
                } else {
                    r.right <= work.right
                }
                && if r.height() > work.height() {
                    r.top == work.top
                } else {
                    r.bottom <= work.bottom
                };
            assert!(
                within,
                "case {case}: containment failed: work={work:?} result={r:?} input={input:?}"
            );

            // 3. Fixed-size windows untouched; resizable windows honor min_w / min_h
            if !resizable {
                assert_eq!(
                    (r.width(), r.height()),
                    (orig_w, orig_h),
                    "case {case}: fixed-size window resized"
                );
            } else {
                assert!(
                    r.width() >= min_w && r.height() >= min_h,
                    "case {case}: min size violated: r={r:?} min=({min_w},{min_h})"
                );
            }

            // 3b. Center magnet invariant on landscape monitors
            if !res.is_portrait {
                let scale = dpi_scale(dpi);
                let center_x = work.left as i64 + (work.width() as i64) / 2;
                let dx = (cursor_x as i64 - center_x).abs();
                let thresh = center_magnet_threshold_px(work.width(), scale) as i64;
                assert_eq!(
                    res.snapped_center_x,
                    center_magnet && dx <= thresh,
                    "case {case}: center magnet flag mismatch (dx={dx}, thresh={thresh})"
                );
                if res.snapped_center_x && r.width() <= work.width() - res.effective_gap_px * 2 {
                    assert_eq!(
                        r.left,
                        work.left + (work.width() - r.width()) / 2,
                        "case {case}: magnet-snapped window not centered horizontally"
                    );
                }
            }

            // 4. Portrait full-width halves tile_frame inset check
            let border = rng.range_i32(0, 12);
            let tiled = tile_frame(r, work, border, resizable);
            if !resizable || !res.is_portrait || r.left != work.left || r.right != work.right {
                assert_eq!(
                    tiled, r,
                    "case {case}: tile_frame mutated non-portrait or non-full-width target"
                );
            } else {
                let split = work.top + work.height() / 2;
                let expected_inset = border.clamp(1, 4);
                if r.top == work.top && r.bottom == split {
                    assert_eq!(tiled.top, work.top);
                    assert_eq!(tiled.bottom, split + expected_inset);
                } else if r.top == split && r.bottom == work.bottom {
                    assert_eq!(tiled.top, split - expected_inset);
                    assert_eq!(tiled.bottom, work.bottom);
                } else {
                    assert_eq!(tiled, r);
                }
            }

            // 5. Basis-points round-trip <= 1px for any rectangle contained within work
            if work.covers(r) {
                let bp = rect_to_preset_bp(r, work);
                let decoded = preset_bp_to_rect(bp, work);
                let err = rect_error(r, decoded);
                assert!(
                    err <= 1,
                    "case {case}: bp round-trip error {err} > 1px (work={work:?}, r={r:?}, bp={bp:?}, decoded={decoded:?})"
                );
            }

            // 6. Picker layout stability & hit-test (landscape monitors, all 4 segments + divider)
            if !res.is_portrait && case % 5 == 0 {
                let scale = dpi_scale(dpi);
                let widths = [
                    rng.range_i32(140, 520),
                    rng.range_i32(140, 420),
                    rng.range_i32(140, 420),
                    rng.range_i32(100, 320),
                ];
                let layout = picker_layout_widths(work, &widths, scale);
                assert!(
                    work.covers(layout.rect),
                    "case {case}: picker overflows work: work={work:?}, picker={:?}",
                    layout.rect
                );
                for i in 0..4 {
                    let seg = layout.segments[i];
                    assert!(
                        layout.rect.covers(seg),
                        "case {case}: segment {i} outside picker rect"
                    );
                    if seg.width() > 0 && seg.height() > 0 {
                        let cx = seg.left + seg.width() / 2;
                        let cy = seg.top + seg.height() / 2;
                        assert_eq!(
                            picked(&layout, cx, cy),
                            Some(i as u8),
                            "case {case}: center of segment {i} did not hit-test to {i}"
                        );
                    }
                }
                assert!(layout.segments[0].right <= layout.segments[1].left);
                assert!(layout.segments[1].right <= layout.segments[2].left);
                assert!(layout.segments[2].right <= layout.divider_x);
                assert!(layout.divider_x <= layout.segments[3].left);
                assert!(layout.segments[2].right <= layout.segments[3].left);
            }
        }
    }

    #[test]
    fn portrait_exact_halves_even_and_odd_heights() {
        for height in [2508, 2509] {
            let work = pixel_rect_from_xywh(3840, 0, 1440, height);
            let mut input = PlaceInput {
                work,
                current: pixel_rect_from_xywh(4000, 50, 1100, 900),
                cursor_x: 4560,
                cursor_y: 100,
                desired_w: 700,
                desired_h: 900,
                min_w: 300,
                min_h: 200,
                resizable: true,
                gap_px: 40, // must be forced to 0 in portrait
                center_magnet: true,
                dpi: 144,
                mode: SnapMode::Full,
            };
            let top = place(&input);
            input.cursor_y = height - 100;
            let bottom = place(&input);

            assert_eq!(top, pixel_rect_from_xywh(3840, 0, 1440, 1254));
            assert_eq!(
                bottom,
                pixel_rect_from_xywh(3840, 1254, 1440, height - 1254)
            );
            assert_eq!(top.bottom, bottom.top);
            assert_eq!(bottom.bottom, height);

            // Seamless tile_frame compensation clamps border thickness 1..=4
            let top_tiled_0 = tile_frame(top, work, 0, true);
            let bottom_tiled_0 = tile_frame(bottom, work, 0, true);
            assert_eq!(top_tiled_0.bottom, 1255);
            assert_eq!(bottom_tiled_0.top, 1253);

            let top_tiled_9 = tile_frame(top, work, 9, true);
            let bottom_tiled_9 = tile_frame(bottom, work, 9, true);
            assert_eq!(top_tiled_9.bottom, 1258);
            assert_eq!(bottom_tiled_9.top, 1250);
            assert_eq!(top_tiled_9.top, 0);
            assert_eq!(bottom_tiled_9.bottom, height);

            // Fixed-size windows are untouched by tile_frame
            assert_eq!(tile_frame(top, work, 2, false), top);
        }
    }

    #[test]
    fn landscape_center_magnet_edge_snap_and_comfortable_height() {
        let work = pixel_rect_from_xywh(0, 0, 3840, 1548);
        assert_eq!(comfortable_height(work.height(), 1.0), 1210);
        assert_eq!(center_magnet_threshold_px(work.width(), 1.0), 160);

        let base = PlaceInput {
            work,
            current: pixel_rect_from_xywh(100, 100, 1400, 900),
            cursor_x: 1920 + 155, // inside ±160 magnet
            cursor_y: 774,
            desired_w: 1600,
            desired_h: 0, // triggers comfortable_height = 1210
            min_w: 320,
            min_h: 240,
            resizable: true,
            gap_px: 0,
            center_magnet: true,
            dpi: 96,
            mode: SnapMode::Partial,
        };
        let snapped = place_detailed(&base);
        assert!(snapped.snapped_center_x);
        assert_eq!(snapped.rect.left, (3840 - 1600) / 2);
        assert_eq!(snapped.rect.height(), 1210);

        // Just outside ±160 magnet follows cursor
        let outside = place_detailed(&PlaceInput {
            cursor_x: 1920 + 161,
            ..base
        });
        assert!(!outside.snapped_center_x);
        assert_eq!(outside.rect.left, 1920 + 161 - 800);

        // Top 16% edge snap
        let top_edge = place_detailed(&PlaceInput {
            cursor_y: 200, // 200 < 1548 * 16 / 100 = 247
            gap_px: 12,
            ..base
        });
        assert!(top_edge.snapped_top_edge);
        assert_eq!(top_edge.rect.top, 12);

        // Bottom 16% edge snap
        let bot_edge = place_detailed(&PlaceInput {
            cursor_y: 1400, // 1400 > 1548 * 84 / 100 = 1300
            gap_px: 12,
            ..base
        });
        assert!(bot_edge.snapped_bottom_edge);
        assert_eq!(bot_edge.rect.bottom, 1548 - 12);

        // Full height fills work area minus 2 * gap
        let full = place(&PlaceInput {
            gap_px: 10,
            mode: SnapMode::Full,
            ..base
        });
        assert_eq!(full.height(), 1548 - 20);
        assert_eq!(full.top, 10);
    }

    #[test]
    fn wheel_width_clamping_and_live_preset_adjustment() {
        let work = pixel_rect_from_xywh(0, 0, 3840, 1548);
        assert_eq!(wheel_adjust_width(1400, 1, work, 0, 1.0), 1480);
        assert_eq!(wheel_adjust_width(1400, -1, work, 0, 1.0), 1320);
        // Scaled step at 1.5x = 120px
        assert_eq!(wheel_adjust_width(1800, 1, work, 0, 1.5), 1920);
        // Clamped to upper bound workW - 2*gap
        assert_eq!(wheel_adjust_width(3800, 10, work, 20, 1.0), 3800);
        // Clamped to lower bound min(1000*scale, 60% workW)
        let small = pixel_rect_from_xywh(0, 0, 1200, 800);
        assert_eq!(wheel_adjust_width(800, -10, small, 0, 1.0), 720); // 60% of 1200

        // Live preset adjustment preserves y/h and centers horizontally
        let preset = pixel_rect_from_xywh(400, 120, 1300, 1000);
        let widened = adjust_preset_width_live(preset, 1380, 320, work);
        assert_eq!(widened.width(), 1380);
        assert_eq!(widened.top, 120);
        assert_eq!(widened.height(), 1000);
        assert_eq!(widened.left, 360);
    }

    #[test]
    fn picker_layout_measured_text_scale_and_hit_test() {
        let work = pixel_rect_from_xywh(0, 0, 3840, 1548);
        let layout = picker_layout_widths(work, &[260, 220, 220, 140], 1.0);
        assert_eq!(layout.rect.top, 12);
        assert_eq!(layout.rect.height(), 44);
        assert_eq!(layout.rect.left + layout.rect.width() / 2, 1920);
        for i in 0..3 {
            let seg = layout.segments[i];
            assert!(seg.width() >= 220);
            assert_eq!(
                picked(&layout, seg.left + seg.width() / 2, seg.top + seg.height() / 2),
                Some(i as u8)
            );
        }
        // Compact 4th action segment + hairline divider
        let seg3 = layout.segments[3];
        assert!(seg3.width() >= 132);
        assert!(layout.segments[2].right < layout.divider_x);
        assert!(layout.divider_x < seg3.left);
        assert_eq!(
            picked(&layout, seg3.left + seg3.width() / 2, seg3.top + seg3.height() / 2),
            Some(3)
        );
        // Divider gap itself returns None (neither segment 2 nor segment 3)
        assert_eq!(
            picked(&layout, layout.divider_x, seg3.top + seg3.height() / 2),
            None
        );
        // Outside picker returns None
        assert_eq!(picked(&layout, 10, 10), None);
        assert_eq!(picked(&layout, 1920, layout.rect.bottom), None);

        // TextScale 225% wide measured labels grow picker smoothly and never clip
        let wide_measures = [
            SegmentMeasure {
                width_px: 480,
                height_px: 48,
            },
            SegmentMeasure {
                width_px: 380,
                height_px: 48,
            },
            SegmentMeasure {
                width_px: 360,
                height_px: 48,
            },
            SegmentMeasure {
                width_px: 280,
                height_px: 48,
            },
        ];
        let scaled = picker_layout(work, &wide_measures, 1.5);
        assert!(work.covers(scaled.rect));
        assert!(scaled.segments[0].width() >= 480);
        assert!(scaled.segments[3].width() >= 280);
        assert!(scaled.rect.height() >= 48);
    }

    #[test]
    fn bp_fifty_roundtrips_zero_drift() {
        let work = pixel_rect_from_xywh(0, 0, 3840, 1548);
        let initial = pixel_rect_from_xywh(760, 224, 2320, 1100);
        let mut cur = initial;
        for _ in 0..50 {
            let bp = rect_to_preset_bp(cur, work);
            cur = preset_bp_to_rect(bp, work);
        }
        assert_eq!(cur, initial);
    }

    #[test]
    fn move_hit_matches_explorer_xaml_and_excludes_resize_borders() {
        let bounds = pixel_rect_from_xywh(100, 200, 1400, 1000);
        assert!(move_hit(2, bounds, 800, 220, 96)); // HTCAPTION
        assert!(move_hit(1, bounds, 800, 220, 96)); // HTCLIENT inside Explorer titlebar
        assert!(!move_hit(1, bounds, 102, 220, 96)); // custom 6px left resize border
        assert!(!move_hit(10, bounds, 800, 220, 96)); // HTLEFT
        assert!(!move_hit(20, bounds, 800, 220, 96)); // HTCLOSE
    }
}
