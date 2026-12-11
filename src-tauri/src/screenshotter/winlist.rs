//! Z-ordered DWM extended-frame window snapshot + higher-Z overlap edge trimming
//! for single-click window capture (Blueprint §3.1, §3.4).

use crate::coordinator::{is_known_overlay_window_class, PixelRect};

/// Minimum window dimension eligible for single-click window hover/capture.
const MIN_WINDOW_SIZE_PX: i32 = 32;
/// Minimum remaining dimension after trimming an edge overlapped by a higher-Z window.
const MIN_TRIMMED_SIZE_PX: i32 = 16;

/// PrismBar's own native overlay/sink window classes that must never appear in capture targets.
pub const PRISM_OVERLAY_CLASSES: &[&str] = &[
    "PrismBar.SnapOverlay",
    "PrismBar.ShotOverlay",
    "PrismBar.ShotChip",
    "PrismBar.ToolsMsg",
    "TestBarDCompBackdrop",
];

/// Per-window visible capture shape shared 1:1 between hover highlighting (`render.rs`)
/// and pixel masking (`commit.rs`) so what the user sees highlighted is pixel-exact to what
/// gets captured (best-path C1).
#[derive(Debug, Clone, PartialEq)]
pub enum WindowCaptureShape {
    /// Rounded rectangle with per-corner physical radii `[TL, TR, BR, BL]` in px.
    RoundedRect { radii_px: [f32; 4] },
    /// Custom non-rectangular `HRGN` (`GetWindowRgn` + `GetRegionData`) in desktop coordinates.
    Region { rects: Vec<PixelRect> },
}

impl WindowCaptureShape {
    pub fn uniform_radius(radius_px: f32) -> Option<Self> {
        if radius_px.is_finite() && radius_px >= 0.5 {
            Some(Self::RoundedRect {
                radii_px: [radius_px; 4],
            })
        } else {
            None
        }
    }

    pub fn hover_radii_px(&self) -> [f32; 4] {
        match self {
            Self::RoundedRect { radii_px } => *radii_px,
            Self::Region { .. } => [0.0; 4],
        }
    }

    /// Adjusts `self` when higher-Z overlap trimming cropped `orig` down to `trimmed`:
    /// any corner touching a trimmed edge gets radius `0.0` so we never round an occluded cut.
    pub fn for_trimmed_rect(&self, orig: PixelRect, trimmed: PixelRect) -> Option<Self> {
        match self {
            Self::RoundedRect { radii_px } => {
                let mut r = *radii_px;
                if trimmed.left > orig.left {
                    r[0] = 0.0; // TL
                    r[3] = 0.0; // BL
                }
                if trimmed.right < orig.right {
                    r[1] = 0.0; // TR
                    r[2] = 0.0; // BR
                }
                if trimmed.top > orig.top {
                    r[0] = 0.0; // TL
                    r[1] = 0.0; // TR
                }
                if trimmed.bottom < orig.bottom {
                    r[2] = 0.0; // BR
                    r[3] = 0.0; // BL
                }
                if r.iter().all(|&v| !v.is_finite() || v < 0.5) {
                    None
                } else {
                    Some(Self::RoundedRect { radii_px: r })
                }
            }
            Self::Region { rects } => {
                let clipped: Vec<PixelRect> = rects
                    .iter()
                    .filter_map(|rc| {
                        let l = rc.left.max(trimmed.left);
                        let t = rc.top.max(trimmed.top);
                        let r = rc.right.min(trimmed.right);
                        let b = rc.bottom.min(trimmed.bottom);
                        (r > l && b > t).then_some(PixelRect::new(l, t, r, b))
                    })
                    .collect();
                if clipped.is_empty() {
                    None
                } else if clipped.len() == 1 && clipped[0] == trimmed {
                    None
                } else {
                    Some(Self::Region { rects: clipped })
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WindowRectItem {
    pub hwnd: isize,
    pub rect: PixelRect,
    pub corner_radius_px: f32,
    pub shape: Option<WindowCaptureShape>,
    pub title: String,
    pub class_name: String,
}

/// Returns `true` for PrismBar overlays, known system/third-party overlays, and desktop wallpaper
/// hosts (`Progman` / `WorkerW`) that must never mask real windows under the cursor.
pub fn is_skipped_window_class(class_name: &str) -> bool {
    PRISM_OVERLAY_CLASSES.contains(&class_name)
        || is_known_overlay_window_class(class_name)
        || matches!(class_name, "Progman" | "WorkerW")
}

/// Counts how many monitors a rectangle overlaps.
pub fn spans_monitors(rect: PixelRect, monitors: &[PixelRect]) -> usize {
    monitors
        .iter()
        .filter(|m| rects_overlap(rect, **m))
        .count()
}

#[inline]
fn rects_overlap(a: PixelRect, b: PixelRect) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

#[inline]
fn rect_area(r: PixelRect) -> i64 {
    r.width() as i64 * r.height() as i64
}

/// Candidate single-edge trims removing higher-Z window `c` from `r` without losing cursor `(x, y)`.
///
/// Only trims windows that reach an outer edge of `r`; a floating window completely inside `r`
/// produces no cuts so we never slice half a browser off for a small floating calculator.
fn trims(r: PixelRect, c: PixelRect, x: i32, y: i32) -> [Option<PixelRect>; 4] {
    let mut out = [None; 4];
    // Left edge overlap
    if c.left <= r.left && c.right > r.left && c.right <= x {
        let cut = PixelRect::new(c.right, r.top, r.right, r.bottom);
        if cut.width() >= MIN_TRIMMED_SIZE_PX && cut.height() >= MIN_TRIMMED_SIZE_PX {
            out[0] = Some(cut);
        }
    }
    // Right edge overlap
    if c.right >= r.right && c.left < r.right && c.left > x {
        let cut = PixelRect::new(r.left, r.top, c.left, r.bottom);
        if cut.width() >= MIN_TRIMMED_SIZE_PX && cut.height() >= MIN_TRIMMED_SIZE_PX {
            out[1] = Some(cut);
        }
    }
    // Top edge overlap
    if c.top <= r.top && c.bottom > r.top && c.bottom <= y {
        let cut = PixelRect::new(r.left, c.bottom, r.right, r.bottom);
        if cut.width() >= MIN_TRIMMED_SIZE_PX && cut.height() >= MIN_TRIMMED_SIZE_PX {
            out[2] = Some(cut);
        }
    }
    // Bottom edge overlap
    if c.bottom >= r.bottom && c.top < r.bottom && c.top > y {
        let cut = PixelRect::new(r.left, r.top, r.right, c.top);
        if cut.width() >= MIN_TRIMMED_SIZE_PX && cut.height() >= MIN_TRIMMED_SIZE_PX {
            out[3] = Some(cut);
        }
    }
    out
}

/// Finds the topmost window containing `(x, y)` and trims any edges overlapped by higher-Z windows,
/// picking the minimum-area-loss cut one step at a time while keeping `(x, y)` inside.
pub fn window_at(windows: &[WindowRectItem], x: i32, y: i32) -> Option<PixelRect> {
    window_item_at(windows, x, y).map(|(_, rect)| rect)
}

/// Same as [`window_at`], also returning the trimmed visible [`WindowCaptureShape`] so hover
/// highlighting and final pixel masking stay 1:1 identical.
pub fn window_capture_at(
    windows: &[WindowRectItem],
    x: i32,
    y: i32,
) -> Option<(PixelRect, Option<WindowCaptureShape>)> {
    let (item, trimmed) = window_item_at(windows, x, y)?;
    let shape = item
        .shape
        .as_ref()
        .and_then(|s| s.for_trimmed_rect(item.rect, trimmed));
    Some((trimmed, shape))
}

/// Same as [`window_at`], also returning a clone of the matched [`WindowRectItem`].
pub fn window_item_at(
    windows: &[WindowRectItem],
    x: i32,
    y: i32,
) -> Option<(WindowRectItem, PixelRect)> {
    let idx = windows.iter().position(|w| w.rect.contains(x, y))?;
    let mut r = windows[idx].rect;
    let above = &windows[..idx];

    let max_steps = above.len().saturating_mul(2).saturating_add(2);
    for _ in 0..max_steps {
        let mut best: Option<PixelRect> = None;
        let mut best_loss = i64::MAX;
        let cur_area = rect_area(r);
        for higher in above {
            if !rects_overlap(r, higher.rect) {
                continue;
            }
            for cut in trims(r, higher.rect, x, y).into_iter().flatten() {
                let loss = cur_area - rect_area(cut);
                if loss < best_loss {
                    best_loss = loss;
                    best = Some(cut);
                }
            }
        }
        let Some(next) = best else {
            break;
        };
        r = next;
    }

    Some((windows[idx].clone(), r))
}

/// Enumerates physical display monitor rectangles on Windows.
pub fn monitor_rects() -> Vec<PixelRect> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
        use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};

        unsafe extern "system" fn on_monitor(
            _h: HMONITOR,
            _dc: HDC,
            rect: *mut RECT,
            lparam: LPARAM,
        ) -> BOOL {
            let out = &mut *(lparam.0 as *mut Vec<PixelRect>);
            let r = *rect;
            out.push(PixelRect::new(r.left, r.top, r.right, r.bottom));
            BOOL(1)
        }

        let mut out = Vec::with_capacity(4);
        unsafe {
            let _ = EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(on_monitor),
                LPARAM(&mut out as *mut Vec<PixelRect> as isize),
            );
        }
        out
    }

    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// Heuristic Win11 rounded-corner radius (physical px) for third-party top-level windows without
/// an explicit `HRGN` or PrismBar surface registration.
pub fn heuristic_win11_corner_radius_px(
    rect: PixelRect,
    work_areas: &[PixelRect],
    is_zoomed: bool,
    has_framed_style: bool,
    dpi: u32,
) -> f32 {
    if is_zoomed || !has_framed_style {
        return 0.0;
    }
    // Check if the window is snapped to >= 2 edges of its monitor work area (e.g. half/quarter snap
    // or maximized-style frameless window) — those render square edges on Windows 11.
    const SNAP_TOL_PX: i32 = 2;
    let cx = rect.left + rect.width() / 2;
    let cy = rect.top + rect.height() / 2;
    if let Some(work) = work_areas.iter().find(|w| w.contains(cx, cy)) {
        let mut snapped_edges = 0u32;
        if (rect.left - work.left).abs() <= SNAP_TOL_PX {
            snapped_edges += 1;
        }
        if (rect.right - work.right).abs() <= SNAP_TOL_PX {
            snapped_edges += 1;
        }
        if (rect.top - work.top).abs() <= SNAP_TOL_PX {
            snapped_edges += 1;
        }
        if (rect.bottom - work.bottom).abs() <= SNAP_TOL_PX {
            snapped_edges += 1;
        }
        if snapped_edges >= 2 {
            return 0.0;
        }
    }
    let scale = (dpi.max(96) as f32) / 96.0;
    8.0 * scale
}

/// Captures a Z-ordered snapshot of visible top-level windows with exact visible bounds & shape
/// (PrismBar `backdrop.rs` surface insets/radii, custom `HRGN`, or DWM extended frame bounds +
/// Win11 rounded corners), skipping cloaked/iconic/mouse-transparent windows and overlays.
pub fn snapshot_windows() -> Vec<WindowRectItem> {
    snapshot_windows_excluding(&[])
}

/// Same as [`snapshot_windows`], additionally skipping any exact HWNDs in `skip_hwnds`.
pub fn snapshot_windows_excluding(skip_hwnds: &[isize]) -> Vec<WindowRectItem> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
        use windows::Win32::Graphics::Dwm::{
            DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
        };
        use windows::Win32::Graphics::Gdi::{
            CreateRectRgn, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW, GetRegionData,
            GetWindowRgn, COMPLEXREGION, HDC, HMONITOR, MONITORINFO, RGNDATA, RGNDATAHEADER,
            SIMPLEREGION,
        };
        use windows::Win32::UI::HiDpi::GetDpiForWindow;
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetWindowLongW, GetWindowRect, GetWindowTextW, IsIconic,
            IsWindowVisible, IsZoomed, GWL_EXSTYLE, GWL_STYLE, WS_CAPTION, WS_EX_TRANSPARENT,
            WS_THICKFRAME,
        };

        struct MonSnap {
            monitors: Vec<PixelRect>,
            work_areas: Vec<PixelRect>,
        }
        unsafe extern "system" fn on_monitor_info(
            hmon: HMONITOR,
            _dc: HDC,
            rect: *mut RECT,
            lparam: LPARAM,
        ) -> BOOL {
            let snap = &mut *(lparam.0 as *mut MonSnap);
            let r = *rect;
            let mon_rect = PixelRect::new(r.left, r.top, r.right, r.bottom);
            snap.monitors.push(mon_rect);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                snap.work_areas.push(PixelRect::new(
                    mi.rcWork.left,
                    mi.rcWork.top,
                    mi.rcWork.right,
                    mi.rcWork.bottom,
                ));
            } else {
                snap.work_areas.push(mon_rect);
            }
            BOOL(1)
        }

        unsafe fn extract_custom_hrgn_shape(
            hwnd: HWND,
            dwm_rect: PixelRect,
        ) -> Option<(PixelRect, Option<WindowCaptureShape>)> {
            let hrgn = CreateRectRgn(0, 0, 0, 0);
            if hrgn.is_invalid() {
                return None;
            }
            let kind = GetWindowRgn(hwnd, hrgn);
            let result = if kind == COMPLEXREGION || kind == SIMPLEREGION {
                let mut wr = RECT::default();
                if GetWindowRect(hwnd, &mut wr).is_ok() {
                    let needed = GetRegionData(hrgn, 0, None);
                    let hdr_sz = std::mem::size_of::<RGNDATAHEADER>() as u32;
                    if needed > hdr_sz && needed <= 64 * 1024 {
                        let mut buf = vec![0u8; needed as usize];
                        let written = GetRegionData(
                            hrgn,
                            needed,
                            Some(buf.as_mut_ptr() as *mut RGNDATA),
                        );
                        if written >= hdr_sz {
                            let hdr = &*(buf.as_ptr() as *const RGNDATAHEADER);
                            let count = hdr.nCount as usize;
                            let rects_bytes = (written as usize).saturating_sub(hdr_sz as usize);
                            let max_count = rects_bytes / std::mem::size_of::<RECT>();
                            let n = count.min(max_count);
                            if n > 0 {
                                let raw_rects = std::slice::from_raw_parts(
                                    buf.as_ptr().add(hdr_sz as usize) as *const RECT,
                                    n,
                                );
                                let mut clipped = Vec::with_capacity(n);
                                let mut min_l = i32::MAX;
                                let mut min_t = i32::MAX;
                                let mut max_r = i32::MIN;
                                let mut max_b = i32::MIN;
                                for rr in raw_rects {
                                    let l = (wr.left + rr.left).max(dwm_rect.left);
                                    let t = (wr.top + rr.top).max(dwm_rect.top);
                                    let r = (wr.left + rr.right).min(dwm_rect.right);
                                    let b = (wr.top + rr.bottom).min(dwm_rect.bottom);
                                    if r > l && b > t {
                                        min_l = min_l.min(l);
                                        min_t = min_t.min(t);
                                        max_r = max_r.max(r);
                                        max_b = max_b.max(b);
                                        clipped.push(PixelRect::new(l, t, r, b));
                                    }
                                }
                                if !clipped.is_empty() && max_r > min_l && max_b > min_t {
                                    let bbox = PixelRect::new(min_l, min_t, max_r, max_b);
                                    if bbox.width() >= MIN_WINDOW_SIZE_PX
                                        && bbox.height() >= MIN_WINDOW_SIZE_PX
                                    {
                                        // Ignore trivial simple regions that match the full window rect.
                                        if kind == SIMPLEREGION && bbox == dwm_rect {
                                            None
                                        } else if clipped.len() == 1 && clipped[0] == bbox {
                                            Some((bbox, None))
                                        } else {
                                            Some((
                                                bbox,
                                                Some(WindowCaptureShape::Region { rects: clipped }),
                                            ))
                                        }
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            let _ = DeleteObject(hrgn);
            result
        }

        struct ScanCtx<'a> {
            out: &'a mut Vec<WindowRectItem>,
            skip_hwnds: &'a [isize],
            monitors: &'a [PixelRect],
            work_areas: &'a [PixelRect],
        }

        unsafe extern "system" fn on_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut ScanCtx<'_>);
            let raw_hwnd = hwnd.0 as isize;

            if ctx.skip_hwnds.contains(&raw_hwnd) {
                return BOOL(1);
            }
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }

            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TRANSPARENT.0) != 0 {
                return BOOL(1);
            }

            let mut cloaked: u32 = 0;
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                return BOOL(1);
            }

            let mut class_buf = [0u16; 256];
            let class_len = GetClassNameW(hwnd, &mut class_buf);
            let class_name = if class_len > 0 {
                String::from_utf16_lossy(&class_buf[..class_len as usize])
            } else {
                String::new()
            };
            if is_skipped_window_class(&class_name) {
                return BOOL(1);
            }

            let mut r = RECT::default();
            let got_dwm = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut r as *mut RECT as *mut core::ffi::c_void,
                std::mem::size_of::<RECT>() as u32,
            )
            .is_ok();
            if !got_dwm && GetWindowRect(hwnd, &mut r).is_err() {
                return BOOL(1);
            }

            let dwm_rect = PixelRect::new(r.left, r.top, r.right, r.bottom);
            if dwm_rect.width() < MIN_WINDOW_SIZE_PX || dwm_rect.height() < MIN_WINDOW_SIZE_PX {
                return BOOL(1);
            }
            if ctx.monitors.len() > 1 && spans_monitors(dwm_rect, ctx.monitors) > 1 {
                return BOOL(1);
            }

            let zoomed = IsZoomed(hwnd).as_bool();

            // 1. PrismBar's own surfaces (`start`, `flyout`, `taskbar`, `explorer`, `settings`, etc.):
            //    strip exact shadow/dock gutters and use exact analytical chassis corner radius!
            let (rect, corner_radius_px, shape) =
                if let Some(ps) = crate::backdrop::prism_surface_shape_for_hwnd(raw_hwnd) {
                    let inset_rect = PixelRect::new(
                        dwm_rect.left + ps.insets.left,
                        dwm_rect.top + ps.insets.top,
                        dwm_rect.right - ps.insets.right,
                        dwm_rect.bottom - ps.insets.bottom,
                    );
                    let visible = if inset_rect.width() >= MIN_WINDOW_SIZE_PX
                        && inset_rect.height() >= MIN_WINDOW_SIZE_PX
                    {
                        inset_rect
                    } else {
                        dwm_rect
                    };
                    let radius = if zoomed { 0.0 } else { ps.corner_radius_px };
                    (visible, radius, WindowCaptureShape::uniform_radius(radius))
                } else if let Some((rgn_rect, rgn_shape)) =
                    extract_custom_hrgn_shape(hwnd, dwm_rect)
                {
                    // 2. Third-party window with an explicit non-rectangular HRGN: rasterize as-is.
                    (rgn_rect, 0.0, rgn_shape)
                } else {
                    // 3. Standard Win11 top-level window: DWM extended frame bounds + 8px*scale radius.
                    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                    let has_framed_style =
                        (style & (WS_CAPTION.0 | WS_THICKFRAME.0)) != 0;
                    let dpi = GetDpiForWindow(hwnd);
                    let radius = heuristic_win11_corner_radius_px(
                        dwm_rect,
                        ctx.work_areas,
                        zoomed,
                        has_framed_style,
                        dpi,
                    );
                    (dwm_rect, radius, WindowCaptureShape::uniform_radius(radius))
                };

            let mut title_buf = [0u16; 256];
            let title_len = GetWindowTextW(hwnd, &mut title_buf);
            let title = if title_len > 0 {
                String::from_utf16_lossy(&title_buf[..title_len as usize])
            } else {
                String::new()
            };

            ctx.out.push(WindowRectItem {
                hwnd: raw_hwnd,
                rect,
                corner_radius_px,
                shape,
                title,
                class_name,
            });
            BOOL(1)
        }

        let mut mon_snap = MonSnap {
            monitors: Vec::with_capacity(4),
            work_areas: Vec::with_capacity(4),
        };
        unsafe {
            let _ = EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(on_monitor_info),
                LPARAM(&mut mon_snap as *mut MonSnap as isize),
            );
        }
        let mut out = Vec::with_capacity(32);
        let mut ctx = ScanCtx {
            out: &mut out,
            skip_hwnds,
            monitors: &mon_snap.monitors,
            work_areas: &mon_snap.work_areas,
        };
        unsafe {
            let _ = EnumWindows(
                Some(on_window),
                LPARAM(&mut ctx as *mut ScanCtx<'_> as isize),
            );
        }
        out
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = skip_hwnds;
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(hwnd: isize, l: i32, t: i32, r: i32, b: i32) -> WindowRectItem {
        WindowRectItem {
            hwnd,
            rect: PixelRect::new(l, t, r, b),
            corner_radius_px: 8.0,
            shape: WindowCaptureShape::uniform_radius(8.0),
            title: format!("Win {hwnd}"),
            class_name: "TestWindowClass".to_string(),
        }
    }

    #[test]
    fn topmost_window_under_cursor_wins() {
        let list = [win(1, 50, 50, 500, 400), win(2, 0, 0, 1920, 1080)];
        assert_eq!(
            window_at(&list, 200, 200),
            Some(PixelRect::new(50, 50, 500, 400))
        );
    }

    #[test]
    fn higher_z_windows_overlapping_edges_are_trimmed_from_all_four_sides() {
        // Left overlap
        let left_case = [win(1, 0, 0, 200, 600), win(2, 100, 100, 800, 500)];
        assert_eq!(
            window_at(&left_case, 400, 300),
            Some(PixelRect::new(200, 100, 800, 500))
        );

        // Right overlap
        let right_case = [win(1, 600, 0, 900, 600), win(2, 100, 100, 800, 500)];
        assert_eq!(
            window_at(&right_case, 400, 300),
            Some(PixelRect::new(100, 100, 600, 500))
        );

        // Top overlap
        let top_case = [win(1, 0, 0, 1000, 220), win(2, 100, 100, 800, 500)];
        assert_eq!(
            window_at(&top_case, 400, 350),
            Some(PixelRect::new(100, 220, 800, 500))
        );

        // Bottom overlap
        let bottom_case = [win(1, 0, 400, 1000, 600), win(2, 100, 100, 800, 500)];
        assert_eq!(
            window_at(&bottom_case, 400, 250),
            Some(PixelRect::new(100, 100, 800, 400))
        );
    }

    #[test]
    fn corner_overlap_chooses_single_cheapest_edge_trim() {
        // Target: 100..900 x 100..600 (800x500 = 400,000)
        // Higher window overlaps bottom-right corner: 800..1000 x 350..700
        // Cutting right edge removes 100x500 = 50,000 px
        // Cutting bottom edge removes 800x250 = 200,000 px
        // Cheapest trim MUST cut right edge only -> 100..800 x 100..600!
        let list = [win(1, 800, 350, 1000, 700), win(2, 100, 100, 900, 600)];
        assert_eq!(
            window_at(&list, 400, 200),
            Some(PixelRect::new(100, 100, 800, 600))
        );
    }

    #[test]
    fn floating_interior_window_does_not_slice_underlying_window() {
        // Small floating calculator strictly inside browser window
        let list = [win(1, 400, 250, 600, 450), win(2, 100, 100, 1000, 700)];
        assert_eq!(
            window_at(&list, 200, 200),
            Some(PixelRect::new(100, 100, 1000, 700))
        );
    }

    #[test]
    fn trim_rejects_cuts_smaller_than_16px_and_keeps_cursor_inside() {
        // Higher window covers almost the whole right side leaving only 10px width on the left
        let list = [win(1, 110, 100, 900, 500), win(2, 100, 100, 800, 500)];
        // Cursor at x=105 -> cutting at x=110 leaves width 10 (<16), so trim is rejected
        let rect = window_at(&list, 105, 250).unwrap();
        assert_eq!(rect, PixelRect::new(100, 100, 800, 500));
        assert!(rect.contains(105, 250));
    }

    #[test]
    fn skipped_window_classes_cover_all_prismbar_overlays_and_desktop() {
        for cls in [
            "PrismBar.SnapOverlay",
            "PrismBar.ShotOverlay",
            "PrismBar.ShotChip",
            "PrismBar.ToolsMsg",
            "TestBarDCompBackdrop",
            "Progman",
            "WorkerW",
        ] {
            assert!(
                is_skipped_window_class(cls),
                "expected {cls} to be skipped"
            );
        }
        assert!(!is_skipped_window_class("Chrome_WidgetWin_1"));
        assert!(!is_skipped_window_class("CabinetWClass"));
        assert!(!is_skipped_window_class("WRY"));
    }

    #[test]
    fn spans_monitors_identifies_multi_monitor_backdrops() {
        let mons = [
            PixelRect::new(0, 0, 3840, 1548),
            PixelRect::new(3840, 0, 5280, 2560),
        ];
        assert_eq!(spans_monitors(PixelRect::new(100, 100, 1200, 900), &mons), 1);
        assert_eq!(spans_monitors(PixelRect::new(0, 0, 5280, 2560), &mons), 2);
        assert_eq!(spans_monitors(PixelRect::new(-500, -500, -100, -100), &mons), 0);
    }

    #[test]
    fn trimmed_window_capture_shape_zeroes_only_occluded_corners_and_heuristics_handle_snapped() {
        // Right edge trimmed -> TR and BR corners become 0, TL and BL keep 8px radius
        let list = [win(1, 600, 0, 900, 600), win(2, 100, 100, 800, 500)];
        let (rect, shape) = window_capture_at(&list, 400, 300).expect("trimmed window");
        assert_eq!(rect, PixelRect::new(100, 100, 600, 500));
        assert_eq!(
            shape,
            Some(WindowCaptureShape::RoundedRect {
                radii_px: [8.0, 0.0, 0.0, 8.0]
            })
        );

        let work = [PixelRect::new(0, 0, 1920, 1040)];
        // Floating window at 150% DPI (144) -> 12px radius
        assert_eq!(
            heuristic_win11_corner_radius_px(
                PixelRect::new(200, 120, 1200, 820),
                &work,
                false,
                true,
                144
            ),
            12.0
        );
        // Maximized or snapped half-screen -> 0px radius
        assert_eq!(
            heuristic_win11_corner_radius_px(
                PixelRect::new(0, 0, 960, 1040),
                &work,
                false,
                true,
                96
            ),
            0.0
        );
        assert_eq!(
            heuristic_win11_corner_radius_px(
                PixelRect::new(200, 120, 1200, 820),
                &work,
                true,
                true,
                96
            ),
            0.0
        );
    }
}
