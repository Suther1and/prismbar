//! Physical-pixel display snapshot, DPI / TextScale scaling, and DXGI scan-out rotation math
//! (Blueprint §1.4).
//!
//! Process is Per-Monitor-V2 DPI aware: all monitor coordinates, work areas, and overlay
//! geometries are physical desktop pixels. Chrome dimensions scale by `scale = dpi / 96.0`;
//! text dimensions scale by `scale * text_scale` (honoring Windows Accessibility
//! `HKCU\Software\Microsoft\Accessibility\TextScaleFactor`).

use std::collections::HashMap;
use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_ROTATE180,
    DXGI_MODE_ROTATION_ROTATE270, DXGI_MODE_ROTATION_ROTATE90,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, DEVMODEW, DMDO_180, DMDO_270,
    DMDO_90, ENUM_CURRENT_SETTINGS, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

use super::device_pool::{adapters_with_outputs, AdapterKey};
use crate::coordinator::PixelRect;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Rotation {
    #[default]
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

impl Rotation {
    pub const IDENTITY: Self = Self::Deg0;
    pub const ROTATE_90: Self = Self::Deg90;
    pub const ROTATE_180: Self = Self::Deg180;
    pub const ROTATE_270: Self = Self::Deg270;

    pub const ALL: [Self; 4] = [Self::Deg0, Self::Deg90, Self::Deg180, Self::Deg270];

    pub fn from_dxgi(rot: DXGI_MODE_ROTATION) -> Self {
        match rot {
            r if r == DXGI_MODE_ROTATION_ROTATE90 => Self::Deg90,
            r if r == DXGI_MODE_ROTATION_ROTATE180 => Self::Deg180,
            r if r == DXGI_MODE_ROTATION_ROTATE270 => Self::Deg270,
            r if r == DXGI_MODE_ROTATION_IDENTITY => Self::Deg0,
            _ => Self::Deg0,
        }
    }

    pub const fn is_swapped_axes(self) -> bool {
        matches!(self, Self::Deg90 | Self::Deg270)
    }

    /// Returns desktop-oriented `(width, height)` corresponding to a scan-out texture `(tex_w, tex_h)`.
    pub const fn desk_size_from_tex(self, tex_w: u32, tex_h: u32) -> (u32, u32) {
        if self.is_swapped_axes() {
            (tex_h, tex_w)
        } else {
            (tex_w, tex_h)
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayInfo {
    pub hmonitor: isize,
    pub desk: PixelRect,
    pub work: PixelRect,
    pub dpi: u32,
    pub scale: f32,
    pub text_scale: f32,
    pub rotation: Rotation,
    pub adapter: AdapterKey,
    pub refresh_hz: f32,
}

impl DisplayInfo {
    pub const fn is_portrait(&self) -> bool {
        (self.desk.bottom - self.desk.top) > (self.desk.right - self.desk.left)
    }

    /// Combined DPI * Accessibility TextScale multiplier.
    pub fn effective_text_scale(&self) -> f32 {
        self.scale * self.text_scale
    }
}

/// Scales a logical chrome dimension (padding, border, handle, bar height) to physical pixels.
pub fn chrome_px(logical: f32, d: &DisplayInfo) -> f32 {
    logical * d.scale
}

/// Scales a logical text size to physical pixels, honoring Windows Accessibility `TextScaleFactor`.
pub fn text_px(logical: f32, d: &DisplayInfo) -> f32 {
    logical * d.scale * d.text_scale
}

/// Pure helper parsing Windows `TextScaleFactor` registry DWORD (`100..=225` %) into `1.0..=2.25`.
pub fn parse_text_scale_percent(raw: Option<u32>) -> f32 {
    crate::win_shell::parse_text_scale_factor(raw) as f32
}

/// Direct2D transform matrix mapping scan-out texture space `[0..tex_w] × [0..tex_h]` into
/// monitor-local desktop pixel space `[0..desk_w] × [0..desk_h]`.
pub fn tex_to_desk_matrix(rot: Rotation, tex_w: u32, tex_h: u32) -> Matrix3x2 {
    let w = tex_w as f32;
    let h = tex_h as f32;
    match rot {
        Rotation::Deg0 => Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: 0.0,
            M32: 0.0,
        },
        Rotation::Deg90 => Matrix3x2 {
            M11: 0.0,
            M12: 1.0,
            M21: -1.0,
            M22: 0.0,
            M31: h,
            M32: 0.0,
        },
        Rotation::Deg180 => Matrix3x2 {
            M11: -1.0,
            M12: 0.0,
            M21: 0.0,
            M22: -1.0,
            M31: w,
            M32: h,
        },
        Rotation::Deg270 => Matrix3x2 {
            M11: 0.0,
            M12: -1.0,
            M21: 1.0,
            M22: 0.0,
            M31: 0.0,
            M32: w,
        },
    }
}

/// Applies a Direct2D row-vector `Matrix3x2` to `(x, y)`.
pub fn apply_matrix_point(m: &Matrix3x2, x: f32, y: f32) -> (f32, f32) {
    (
        x * m.M11 + y * m.M21 + m.M31,
        x * m.M12 + y * m.M22 + m.M32,
    )
}

/// Maps a monitor-local desktop rectangle `local` into scan-out texture coordinates
/// clamped to `[0..tex_w] × [0..tex_h]`.
pub fn desk_rect_to_tex(rot: Rotation, local: PixelRect, tex_w: u32, tex_h: u32) -> PixelRect {
    let tw = tex_w as i32;
    let th = tex_h as i32;
    let (l, t, r, b) = match rot {
        Rotation::Deg0 => (local.left, local.top, local.right, local.bottom),
        Rotation::Deg90 => (local.top, th - local.right, local.bottom, th - local.left),
        Rotation::Deg180 => (
            tw - local.right,
            th - local.bottom,
            tw - local.left,
            th - local.top,
        ),
        Rotation::Deg270 => (tw - local.bottom, local.left, tw - local.top, local.right),
    };
    PixelRect::new(
        l.min(r).clamp(0, tw),
        t.min(b).clamp(0, th),
        l.max(r).clamp(0, tw),
        t.max(b).clamp(0, th),
    )
}

/// Exact inverse of `desk_rect_to_tex`: maps a scan-out texture rectangle back into
/// monitor-local desktop coordinates clamped to `[0..desk_w] × [0..desk_h]`.
pub fn tex_rect_to_desk(rot: Rotation, tex_rect: PixelRect, tex_w: u32, tex_h: u32) -> PixelRect {
    let tw = tex_w as i32;
    let th = tex_h as i32;
    let (dw, dh) = rot.desk_size_from_tex(tex_w, tex_h);
    let (dw, dh) = (dw as i32, dh as i32);
    let (l, t, r, b) = match rot {
        Rotation::Deg0 => (tex_rect.left, tex_rect.top, tex_rect.right, tex_rect.bottom),
        Rotation::Deg90 => (
            th - tex_rect.bottom,
            tex_rect.left,
            th - tex_rect.top,
            tex_rect.right,
        ),
        Rotation::Deg180 => (
            tw - tex_rect.right,
            th - tex_rect.bottom,
            tw - tex_rect.left,
            th - tex_rect.top,
        ),
        Rotation::Deg270 => (
            tex_rect.top,
            tw - tex_rect.right,
            tex_rect.bottom,
            tw - tex_rect.left,
        ),
    };
    PixelRect::new(
        l.min(r).clamp(0, dw),
        t.min(b).clamp(0, dh),
        l.max(r).clamp(0, dw),
        t.max(b).clamp(0, dh),
    )
}

/// Maps a desktop-local pixel index `(desk_x, desk_y)` in `[0..desk_w) × [0..desk_h)` to its
/// source scan-out texture pixel index `(tex_x, tex_y)` in `[0..tex_w) × [0..tex_h)`.
///
/// Equivalent to `desk_rect_to_tex(rot, 1x1 pixel at (desk_x, desk_y), tex_w, tex_h)`.
pub fn unrotate_coord(
    rot: Rotation,
    desk_x: u32,
    desk_y: u32,
    tex_w: u32,
    tex_h: u32,
) -> (u32, u32) {
    if tex_w == 0 || tex_h == 0 {
        return (0, 0);
    }
    match rot {
        Rotation::Deg0 => (desk_x.min(tex_w - 1), desk_y.min(tex_h - 1)),
        Rotation::Deg90 => (
            desk_y.min(tex_w - 1),
            (tex_h - 1).saturating_sub(desk_x.min(tex_h - 1)),
        ),
        Rotation::Deg180 => (
            (tex_w - 1).saturating_sub(desk_x.min(tex_w - 1)),
            (tex_h - 1).saturating_sub(desk_y.min(tex_h - 1)),
        ),
        Rotation::Deg270 => (
            (tex_w - 1).saturating_sub(desk_y.min(tex_w - 1)),
            desk_x.min(tex_h - 1),
        ),
    }
}

/// Exact discrete inverse of `unrotate_coord`: maps a scan-out texture pixel `(tex_x, tex_y)`
/// into monitor-local desktop pixel coordinates `(desk_x, desk_y)`.
pub fn rotate_coord_to_desk(
    rot: Rotation,
    tex_x: u32,
    tex_y: u32,
    tex_w: u32,
    tex_h: u32,
) -> (u32, u32) {
    if tex_w == 0 || tex_h == 0 {
        return (0, 0);
    }
    let tx = tex_x.min(tex_w - 1);
    let ty = tex_y.min(tex_h - 1);
    match rot {
        Rotation::Deg0 => (tx, ty),
        Rotation::Deg90 => ((tex_h - 1).saturating_sub(ty), tx),
        Rotation::Deg180 => (
            (tex_w - 1).saturating_sub(tx),
            (tex_h - 1).saturating_sub(ty),
        ),
        Rotation::Deg270 => (ty, (tex_w - 1).saturating_sub(tx)),
    }
}

/// Maps a pixel `(dst_x, dst_y)` inside a desktop-oriented cropped selection `desk_local_rect`
/// to local coordinates `(src_x, src_y)` inside a staging texture holding only `tex_rect`
/// (`tex_rect = desk_rect_to_tex(rot, desk_local_rect, tex_w, tex_h)`).
pub fn unrotate_subrect_coord(
    rot: Rotation,
    dst_x: u32,
    dst_y: u32,
    desk_local_rect: PixelRect,
    tex_rect: PixelRect,
    tex_w: u32,
    tex_h: u32,
) -> (u32, u32) {
    let dx = (desk_local_rect.left.max(0) as u32).saturating_add(dst_x);
    let dy = (desk_local_rect.top.max(0) as u32).saturating_add(dst_y);
    let (tx, ty) = unrotate_coord(rot, dx, dy, tex_w, tex_h);
    let sx = tx.saturating_sub(tex_rect.left.max(0) as u32);
    let sy = ty.saturating_sub(tex_rect.top.max(0) as u32);
    (sx, sy)
}

/// Queries the DWM compositor refresh rate via `DwmGetCompositionTimingInfo`.
pub fn dwm_composition_refresh_hz() -> Option<f32> {
    unsafe {
        let mut timing = DWM_TIMING_INFO {
            cbSize: size_of::<DWM_TIMING_INFO>() as u32,
            ..Default::default()
        };
        if DwmGetCompositionTimingInfo(HWND::default(), &mut timing).is_ok()
            && timing.rateRefresh.uiDenominator > 0
            && timing.rateRefresh.uiNumerator > 0
        {
            let hz = timing.rateRefresh.uiNumerator as f32 / timing.rateRefresh.uiDenominator as f32;
            if hz.is_finite() && (15.0..=1000.0).contains(&hz) {
                return Some(hz);
            }
        }
        None
    }
}

/// Captures a fresh snapshot of all active physical monitors, including DPI, Windows
/// `TextScaleFactor`, DXGI adapter/rotation mapping, and per-monitor refresh rate.
pub fn snapshot_displays() -> Vec<DisplayInfo> {
    let text_scale = crate::win_shell::windows_text_scale_factor() as f32;
    let dwm_hz = dwm_composition_refresh_hz().unwrap_or(60.0);

    // Map HMONITOR -> (AdapterKey, Rotation) from DXGI enumeration.
    let mut dxgi_by_mon: HashMap<isize, (AdapterKey, Rotation)> = HashMap::new();
    for adapter in adapters_with_outputs() {
        for out in adapter.outputs {
            if out.hmonitor != 0 {
                dxgi_by_mon.insert(out.hmonitor, (out.adapter, out.rotation));
            }
        }
    }

    let mut raw_monitors: Vec<HMONITOR> = Vec::new();
    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rc: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let list = &mut *(data.0 as *mut Vec<HMONITOR>);
        list.push(hmon);
        BOOL(1)
    }

    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_proc),
            LPARAM(&mut raw_monitors as *mut Vec<HMONITOR> as isize),
        );
    }

    let mut displays = Vec::with_capacity(raw_monitors.len());
    for hmon in raw_monitors {
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        let ok = unsafe {
            GetMonitorInfoW(hmon, &mut mi.monitorInfo as *mut MONITORINFO).as_bool()
        };
        if !ok {
            continue;
        }

        let r = mi.monitorInfo.rcMonitor;
        let w = mi.monitorInfo.rcWork;
        let desk = PixelRect::new(r.left, r.top, r.right, r.bottom);
        let work = PixelRect::new(w.left, w.top, w.right, w.bottom);

        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let dpi = unsafe {
            if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
                && dpi_x >= 48
            {
                dpi_x
            } else {
                96
            }
        };
        let scale = dpi as f32 / 96.0;

        let (dm_hz, dm_rot) = query_devmode_refresh_and_rotation(&mi.szDevice);
        let hmon_raw = hmon.0 as isize;
        let (adapter, rotation) = dxgi_by_mon
            .get(&hmon_raw)
            .copied()
            .unwrap_or((AdapterKey(0), dm_rot));

        let refresh_hz = dm_hz.unwrap_or(dwm_hz).clamp(24.0, 1000.0);

        displays.push(DisplayInfo {
            hmonitor: hmon_raw,
            desk,
            work,
            dpi,
            scale,
            text_scale,
            rotation,
            adapter,
            refresh_hz,
        });
    }

    displays
}

fn query_devmode_refresh_and_rotation(device_name_utf16: &[u16]) -> (Option<f32>, Rotation) {
    unsafe {
        let mut dm = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if !EnumDisplaySettingsW(
            PCWSTR(device_name_utf16.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut dm,
        )
        .as_bool()
        {
            return (None, Rotation::Deg0);
        }

        let hz = if dm.dmDisplayFrequency > 1 && dm.dmDisplayFrequency <= 1000 {
            Some(dm.dmDisplayFrequency as f32)
        } else {
            None
        };

        let orient = dm.Anonymous1.Anonymous2.dmDisplayOrientation;
        let rot = match orient {
            o if o == DMDO_90 => Rotation::Deg90,
            o if o == DMDO_180 => Rotation::Deg180,
            o if o == DMDO_270 => Rotation::Deg270,
            _ => Rotation::Deg0,
        };
        (hz, rot)
    }
}

pub fn display_at_point(displays: &[DisplayInfo], x: i32, y: i32) -> Option<&DisplayInfo> {
    displays.iter().find(|d| d.desk.contains(x, y))
}

pub fn display_by_hmonitor(displays: &[DisplayInfo], hmonitor: isize) -> Option<&DisplayInfo> {
    displays.iter().find(|d| d.hmonitor == hmonitor)
}

pub fn primary_display(displays: &[DisplayInfo]) -> Option<&DisplayInfo> {
    displays
        .iter()
        .find(|d| d.desk.contains(0, 0))
        .or_else(|| displays.first())
}

pub fn virtual_desktop_bounds(displays: &[DisplayInfo]) -> PixelRect {
    let Some(first) = displays.first() else {
        return PixelRect::new(0, 0, 0, 0);
    };
    let mut left = first.desk.left;
    let mut top = first.desk.top;
    let mut right = first.desk.right;
    let mut bottom = first.desk.bottom;
    for d in &displays[1..] {
        left = left.min(d.desk.left);
        top = top.min(d.desk.top);
        right = right.max(d.desk.right);
        bottom = bottom.max(d.desk.bottom);
    }
    PixelRect::new(left, top, right, bottom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_display(dpi: u32, text_scale: f32) -> DisplayInfo {
        DisplayInfo {
            hmonitor: 1,
            desk: PixelRect::new(0, 0, 2560, 1440),
            work: PixelRect::new(0, 0, 2560, 1380),
            dpi,
            scale: dpi as f32 / 96.0,
            text_scale,
            rotation: Rotation::Deg0,
            adapter: AdapterKey(1),
            refresh_hz: 144.0,
        }
    }

    #[test]
    fn mixed_dpi_and_text_scale_helpers() {
        // 100% DPI (96), TextScale 100%, 150%, 225%
        let d100 = sample_display(96, 1.0);
        let d150 = sample_display(96, 1.5);
        let d225 = sample_display(96, 2.25);

        assert!((chrome_px(12.0, &d100) - 12.0).abs() < 1e-5);
        assert!((chrome_px(12.0, &d225) - 12.0).abs() < 1e-5); // chrome ignores TextScale
        assert!((text_px(12.0, &d100) - 12.0).abs() < 1e-5);
        assert!((text_px(12.0, &d150) - 18.0).abs() < 1e-5);
        assert!((text_px(12.0, &d225) - 27.0).abs() < 1e-5);

        // 150% DPI (144) * 150% TextScale = 2.25x text, 1.5x chrome
        let d_hi = sample_display(144, 1.5);
        assert!((chrome_px(10.0, &d_hi) - 15.0).abs() < 1e-5);
        assert!((text_px(12.0, &d_hi) - 27.0).abs() < 1e-5);

        // 200% DPI (192) * 225% TextScale = 4.5x text, 2.0x chrome
        let d_4k = sample_display(192, 2.25);
        assert!((chrome_px(8.0, &d_4k) - 16.0).abs() < 1e-5);
        assert!((text_px(12.0, &d_4k) - 54.0).abs() < 1e-5);

        assert!((parse_text_scale_percent(None) - 1.0).abs() < 1e-5);
        assert!((parse_text_scale_percent(Some(100)) - 1.0).abs() < 1e-5);
        assert!((parse_text_scale_percent(Some(150)) - 1.5).abs() < 1e-5);
        assert!((parse_text_scale_percent(Some(225)) - 2.25).abs() < 1e-5);
        assert!((parse_text_scale_percent(Some(999)) - 2.25).abs() < 1e-5);
    }

    #[test]
    fn rotation_matrix_corners_exact_all_four_orientations() {
        let (tw, th) = (2560u32, 1440u32);
        for rot in Rotation::ALL {
            let m = tex_to_desk_matrix(rot, tw, th);
            let (dw, dh) = rot.desk_size_from_tex(tw, th);
            let tex_corners = [
                (0.0f32, 0.0f32),
                (tw as f32, 0.0),
                (0.0, th as f32),
                (tw as f32, th as f32),
            ];
            let mut mapped: Vec<(i32, i32)> = tex_corners
                .iter()
                .map(|&(x, y)| {
                    let (dx, dy) = apply_matrix_point(&m, x, y);
                    (dx.round() as i32, dy.round() as i32)
                })
                .collect();
            mapped.sort();
            let mut expected = vec![
                (0, 0),
                (dw as i32, 0),
                (0, dh as i32),
                (dw as i32, dh as i32),
            ];
            expected.sort();
            assert_eq!(
                mapped, expected,
                "texture corners did not map onto exact desktop corners for {rot:?}"
            );
        }
    }

    #[test]
    fn rotation_rect_roundtrip_and_matrix_agreement() {
        let (tw, th) = (2560u32, 1440u32);
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next_u32 = || -> u32 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as u32
        };

        for rot in Rotation::ALL {
            let (dw, dh) = rot.desk_size_from_tex(tw, th);
            let m = tex_to_desk_matrix(rot, tw, th);

            // Exact full-screen round-trip
            let full = PixelRect::new(0, 0, dw as i32, dh as i32);
            let tex_full = desk_rect_to_tex(rot, full, tw, th);
            assert_eq!(tex_full, PixelRect::new(0, 0, tw as i32, th as i32));
            assert_eq!(tex_rect_to_desk(rot, tex_full, tw, th), full);

            // Corner 1x1 pixels and 200 deterministic random rects
            let mut rects = vec![
                PixelRect::new(0, 0, 1, 1),
                PixelRect::new(dw as i32 - 1, 0, dw as i32, 1),
                PixelRect::new(0, dh as i32 - 1, 1, dh as i32),
                PixelRect::new(dw as i32 - 1, dh as i32 - 1, dw as i32, dh as i32),
            ];
            for _ in 0..200 {
                let x0 = (next_u32() % dw) as i32;
                let x1 = (next_u32() % dw) as i32;
                let y0 = (next_u32() % dh) as i32;
                let y1 = (next_u32() % dh) as i32;
                let l = x0.min(x1);
                let r = x0.max(x1).max(l + 1).min(dw as i32);
                let t = y0.min(y1);
                let b = y0.max(y1).max(t + 1).min(dh as i32);
                rects.push(PixelRect::new(l, t, r, b));
            }

            for rect in rects {
                let tex = desk_rect_to_tex(rot, rect, tw, th);
                assert!(tex.left >= 0 && tex.right <= tw as i32);
                assert!(tex.top >= 0 && tex.bottom <= th as i32);
                assert_eq!(
                    tex.width() * tex.height(),
                    rect.width() * rect.height(),
                    "area mismatch for {rot:?} rect={rect:?}"
                );
                // Round-trip rect exactness
                let back = tex_rect_to_desk(rot, tex, tw, th);
                assert_eq!(back, rect, "rect roundtrip failed for {rot:?}");

                // Verify D2D matrix maps the 4 corners of `tex` onto the exact bounding box of `rect`
                let pts = [
                    apply_matrix_point(&m, tex.left as f32, tex.top as f32),
                    apply_matrix_point(&m, tex.right as f32, tex.top as f32),
                    apply_matrix_point(&m, tex.left as f32, tex.bottom as f32),
                    apply_matrix_point(&m, tex.right as f32, tex.bottom as f32),
                ];
                let min_x = pts.iter().map(|p| p.0.round() as i32).min().unwrap();
                let max_x = pts.iter().map(|p| p.0.round() as i32).max().unwrap();
                let min_y = pts.iter().map(|p| p.1.round() as i32).min().unwrap();
                let max_y = pts.iter().map(|p| p.1.round() as i32).max().unwrap();
                assert_eq!(
                    PixelRect::new(min_x, min_y, max_x, max_y),
                    rect,
                    "D2D matrix disagrees with desk_rect_to_tex for {rot:?}"
                );
            }
        }
    }

    #[test]
    fn unrotate_coord_bijection_and_pixel_center_equivalence() {
        let (tw, th) = (193u32, 107u32); // odd prime dimensions catch off-by-one bugs!
        for rot in Rotation::ALL {
            let (dw, dh) = rot.desk_size_from_tex(tw, th);
            let m = tex_to_desk_matrix(rot, tw, th);

            // Sample corners + dense grid
            let sample_xs = [0, 1, 2, dw / 2, dw - 2, dw - 1];
            let sample_ys = [0, 1, 2, dh / 2, dh - 2, dh - 1];
            for &dx in &sample_xs {
                for &dy in &sample_ys {
                    let (tx, ty) = unrotate_coord(rot, dx, dy, tw, th);
                    assert!(tx < tw && ty < th);

                    // Exact bijection with rotate_coord_to_desk
                    let (back_x, back_y) = rotate_coord_to_desk(rot, tx, ty, tw, th);
                    assert_eq!((back_x, back_y), (dx, dy), "bijection failed for {rot:?}");

                    // Exact agreement with 1x1 desk_rect_to_tex
                    let r = desk_rect_to_tex(
                        rot,
                        PixelRect::new(dx as i32, dy as i32, dx as i32 + 1, dy as i32 + 1),
                        tw,
                        th,
                    );
                    assert_eq!((r.left as u32, r.top as u32), (tx, ty));
                    assert_eq!((r.width(), r.height()), (1, 1));

                    // Exact agreement with D2D matrix on pixel centers (tx + 0.5, ty + 0.5)
                    let (mx, my) = apply_matrix_point(&m, tx as f32 + 0.5, ty as f32 + 0.5);
                    assert!(
                        (mx - (dx as f32 + 0.5)).abs() < 1e-4
                            && (my - (dy as f32 + 0.5)).abs() < 1e-4,
                        "pixel center mismatch for {rot:?}: ({mx},{my}) vs ({dx}.5,{dy}.5)"
                    );
                }
            }

            // Verify unrotate_subrect_coord stays strictly in bounds of the cropped staging rect
            let crop = PixelRect::new(11, 17, (dw as i32 - 9).max(12), (dh as i32 - 13).max(18));
            let tex_crop = desk_rect_to_tex(rot, crop, tw, th);
            for dst_y in [0, (crop.height() as u32) / 2, crop.height() as u32 - 1] {
                for dst_x in [0, (crop.width() as u32) / 2, crop.width() as u32 - 1] {
                    let (sx, sy) = unrotate_subrect_coord(rot, dst_x, dst_y, crop, tex_crop, tw, th);
                    assert!(sx < tex_crop.width() as u32, "sx out of bounds for {rot:?}");
                    assert!(sy < tex_crop.height() as u32, "sy out of bounds for {rot:?}");
                }
            }
        }
    }

    #[test]
    fn live_snapshot_displays_has_valid_primary() {
        let displays = snapshot_displays();
        assert!(!displays.is_empty(), "expected at least one display");
        let prim = primary_display(&displays).expect("primary display");
        assert!(prim.desk.width() > 0 && prim.desk.height() > 0);
        assert!(prim.dpi >= 96);
        assert!((1.0..=2.25).contains(&prim.text_scale));
        assert!(prim.refresh_hz >= 24.0);
    }
}
