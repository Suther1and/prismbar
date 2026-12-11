//! Direct2D per-monitor Obsidian Layered Glass screenshot overlay scene renderer and
//! click-through confirmation/error chip renderer (`PrismBar.ShotChip`) (Blueprint §3.3, §3.9).
//!
//! Renders at native physical pixels (`96 DPI` target bitmap = 1:1 physical pixels):
//! 1. Frozen GPU `ID3D11Texture2D` bound zero-copy as `ID2D1Bitmap1` via `tex_to_desk_matrix`,
//!    plus a lazily baked 1/4-res GPU GaussianBlur + Saturation backdrop once selection starts.
//! 2. Obsidian dimmed scrim (`NativePalette.scrim`) + `PushAxisAlignedClip` sharp cutout.
//! 3. Window hover or distinct smart-blocks hover highlight (accent glow + outer dark halo).
//! 4. Selection frame (dual-contrast 1px `ink_primary` + 1px outer dark halo + 8 circular handles).
//! 5. Clamped dimension badge outside selection (`"{w} × {h}"`, JetBrains Mono tabular).
//! 6. Idle top pill on cursor monitor only (vector glyphs + `Блоки` / `Блоки · i/n`, `Весь экран`,
//!    `Закрыть`; zero emoji, zero inline tutorial hints, DPI + `TextScaleFactor` measured).
//! 7. Optional full-screen accent-highlighted hairline crosshair (fading smoothly toward edges,
//!    no center shapes or gap) and nearest-neighbor GPU zoom loupe.

use windows::core::Interface;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BORDER_MODE_HARD, D2D1_COLOR_F,
    D2D1_COMPOSITE_MODE_SOURCE_COPY, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_POINT_2F,
    D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, CLSID_D2D1Saturation, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1Geometry,
    ID2D1LinearGradientBrush, ID2D1SolidColorBrush, D2D1_ANTIALIAS_MODE_ALIASED,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_BUFFER_PRECISION_8BPC_UNORM, D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT,
    D2D1_COLOR_SPACE_SRGB, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
    D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PROPERTY_TYPE_ENUM, D2D1_PROPERTY_TYPE_FLOAT, D2D1_ROUNDED_RECT,
    D2D1_SATURATION_PROP_SATURATION, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory5, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGISurface;

use crate::coordinator::PixelRect;
use crate::native_gfx::display_map::{
    chrome_px, desk_rect_to_tex, tex_to_desk_matrix, text_px, DisplayInfo, Rotation,
};
use crate::native_gfx::dwrite_fonts::{
    configure_format_alignment, measure_text_size, FontBank,
};
use crate::native_gfx::theme_bridge::{NativePalette, Rgba};
use crate::native_gfx::GfxError;
use crate::screenshotter::commit::intersect_rect;
use crate::screenshotter::session::{
    hit_test_resize_handle, PillButton, PillLayout, ResizeHandle, SessionPhase,
};

/// Inner accent glow radius (logical px) around the crosshair intersection.
pub const CROSSHAIR_ACCENT_CORE_RADIUS_LOGICAL_PX: f32 = 96.0;
/// Mid falloff radius (logical px) where the accent transitions smoothly to crisp guide lines.
pub const CROSSHAIR_MID_RADIUS_LOGICAL_PX: f32 = 280.0;
/// Outer falloff radius (logical px) toward screen edges (guides remain clearly legible to the edges).
pub const CROSSHAIR_OUTER_RADIUS_LOGICAL_PX: f32 = 640.0;
/// Circular resize handle logical radius (`~4.5 * scale`).
pub const RESIZE_HANDLE_RADIUS_LOGICAL_PX: f32 = 4.5;
/// 1/4-res GPU GaussianBlur standard deviation (~2.2px at 1/4-res ≈ rich frosted backdrop).
pub const BACKDROP_BLUR_SIGMA: f32 = 2.2;
/// Subtle desaturation applied to the blurred backdrop outside the active selection.
pub const BACKDROP_SATURATION: f32 = 0.82;

#[derive(Debug, Clone, Default)]
pub struct ShotRenderState {
    pub phase: SessionPhase,
    pub hover_rect: Option<PixelRect>,
    /// Per-corner physical radii `[TL, TR, BR, BL]` of the hovered window (0 for blocks/monitors).
    pub hover_radii_px: [f32; 4],
    pub selection_rect: Option<PixelRect>,
    pub cursor: (i32, i32),
    pub show_crosshair: bool,
    pub show_loupe: bool,
    pub blocks_active: bool,
    /// 1-based `(index, total)` block nesting depth when smart-blocks mode is active.
    pub blocks_level: Option<(usize, usize)>,
    /// Actively dragged (or hovered) resize handle highlighted in accent color.
    pub active_handle: Option<ResizeHandle>,
    pub hovered_pill_button: Option<PillButton>,
    pub show_idle_pill: bool,
}

/// Formats the smart-blocks button label for the idle top pill (e.g. `Блоки · 2/5`).
pub fn format_blocks_pill_label(
    blocks_active: bool,
    blocks_level: Option<(usize, usize)>,
) -> String {
    if blocks_active {
        if let Some((idx, len)) = blocks_level {
            if len > 0 {
                let shown = idx.clamp(1, len);
                return format!("Блоки · {shown}/{len}");
            }
        }
    }
    "Блоки".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotChipTone {
    Success,
    Error,
}

#[derive(Debug, Default)]
pub struct ShotRenderer;

/// Wraps a captured GPU `ID3D11Texture2D` (`B8G8R8A8_UNORM`) directly as a drawable
/// `ID2D1Bitmap1` on the owning adapter's `ID2D1DeviceContext` (zero copy!).
pub fn bind_frozen_bitmap(
    d2d_ctx: &ID2D1DeviceContext,
    texture: &ID3D11Texture2D,
) -> Result<ID2D1Bitmap1, GfxError> {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_IGNORE,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    unsafe {
        let surface: IDXGISurface = texture
            .cast()
            .map_err(|e| GfxError::from_win32("ID3D11Texture2D::cast<IDXGISurface>", e))?;
        d2d_ctx
            .CreateBitmapFromDxgiSurface(&surface, Some(&props))
            .map_err(|e| {
                GfxError::from_win32("ID2D1DeviceContext::CreateBitmapFromDxgiSurface(frozen)", e)
            })
    }
}

/// Bakes a 1/4-resolution, desktop-oriented GPU GaussianBlur (`sigma=2.2`, `BORDER_MODE_HARD`,
/// `OPTIMIZATION_SPEED`) + Saturation (`0.82`) backdrop from `frozen_bitmap` onto an offscreen
/// `D2D1_BITMAP_OPTIONS_TARGET` bitmap (~0.3 ms ONCE per session).
///
/// MUST be invoked OUTSIDE `BeginDraw` / `EndDraw` on `d2d_ctx`.
pub fn bake_blurred_bitmap(
    d2d_ctx: &ID2D1DeviceContext,
    frozen_bitmap: &ID2D1Bitmap1,
    tex_width: u32,
    tex_height: u32,
    rotation: Rotation,
    desk_w: u32,
    desk_h: u32,
) -> Result<ID2D1Bitmap1, GfxError> {
    let dw = desk_w.max(1);
    let dh = desk_h.max(1);
    let bw = ((dw + 3) / 4).max(1);
    let bh = ((dh + 3) / 4).max(1);

    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    let size = D2D_SIZE_U {
        width: bw,
        height: bh,
    };

    unsafe {
        let down_bmp = d2d_ctx
            .CreateBitmap(size, None, 0, &props)
            .map_err(|e| GfxError::from_win32("CreateBitmap(blur_down)", e))?;
        let out_bmp = d2d_ctx
            .CreateBitmap(size, None, 0, &props)
            .map_err(|e| GfxError::from_win32("CreateBitmap(blur_out)", e))?;

        // Pass 1: Rotate + downsample scan-out texture into 1/4-res desktop-oriented target
        // so GaussianBlur processes only 1/16th of full-monitor pixels.
        let rot = tex_to_desk_matrix(rotation, tex_width, tex_height);
        let sx = bw as f32 / dw as f32;
        let sy = bh as f32 / dh as f32;
        let down_mat = Matrix3x2 {
            M11: rot.M11 * sx,
            M12: rot.M12 * sy,
            M21: rot.M21 * sx,
            M22: rot.M22 * sy,
            M31: rot.M31 * sx,
            M32: rot.M32 * sy,
        };
        let tex_rect = rect_f(0.0, 0.0, tex_width as f32, tex_height as f32);

        d2d_ctx.SetTarget(&down_bmp);
        d2d_ctx.BeginDraw();
        d2d_ctx.SetTransform(&down_mat);
        d2d_ctx.DrawBitmap(
            frozen_bitmap,
            Some(&tex_rect),
            1.0,
            D2D1_INTERPOLATION_MODE_LINEAR,
            Some(&tex_rect),
            None,
        );
        d2d_ctx.SetTransform(&Matrix3x2::identity());
        let end1 = d2d_ctx.EndDraw(None, None);
        d2d_ctx.SetTarget(None);
        end1.map_err(|e| GfxError::from_win32("EndDraw(blur_down)", e))?;

        // Pass 2: CLSID_D2D1GaussianBlur -> CLSID_D2D1Saturation -> out_bmp.
        let blur = d2d_ctx
            .CreateEffect(&CLSID_D2D1GaussianBlur)
            .map_err(|e| GfxError::from_win32("CreateEffect(GaussianBlur)", e))?;
        blur.SetInput(0, &down_bmp, true);
        blur.SetValue(
            D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32,
            D2D1_PROPERTY_TYPE_FLOAT,
            &BACKDROP_BLUR_SIGMA.to_ne_bytes(),
        )
        .map_err(|e| GfxError::from_win32("GaussianBlur::SetValue(sigma)", e))?;
        let opt: u32 = D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED.0 as u32;
        blur.SetValue(
            D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32,
            D2D1_PROPERTY_TYPE_ENUM,
            &opt.to_ne_bytes(),
        )
        .map_err(|e| GfxError::from_win32("GaussianBlur::SetValue(opt)", e))?;
        let border: u32 = D2D1_BORDER_MODE_HARD.0 as u32;
        blur.SetValue(
            D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32,
            D2D1_PROPERTY_TYPE_ENUM,
            &border.to_ne_bytes(),
        )
        .map_err(|e| GfxError::from_win32("GaussianBlur::SetValue(border)", e))?;

        let blur_out = blur
            .GetOutput()
            .map_err(|e| GfxError::from_win32("GaussianBlur::GetOutput", e))?;

        let (_sat_keepalive, final_img) = match d2d_ctx.CreateEffect(&CLSID_D2D1Saturation) {
            Ok(sat) => {
                sat.SetInput(0, &blur_out, true);
                let _ = sat.SetValue(
                    D2D1_SATURATION_PROP_SATURATION.0 as u32,
                    D2D1_PROPERTY_TYPE_FLOAT,
                    &BACKDROP_SATURATION.to_ne_bytes(),
                );
                let out = sat.GetOutput().unwrap_or(blur_out);
                (Some(sat), out)
            }
            Err(_) => (None, blur_out),
        };

        let out_rect = rect_f(0.0, 0.0, bw as f32, bh as f32);
        d2d_ctx.SetTarget(&out_bmp);
        d2d_ctx.BeginDraw();
        d2d_ctx.SetTransform(&Matrix3x2::identity());
        d2d_ctx.DrawImage(
            &final_img,
            None,
            Some(&out_rect),
            D2D1_INTERPOLATION_MODE_LINEAR,
            D2D1_COMPOSITE_MODE_SOURCE_COPY,
        );
        let end2 = d2d_ctx.EndDraw(None, None);
        d2d_ctx.SetTarget(None);
        end2.map_err(|e| GfxError::from_win32("EndDraw(blur_out)", e))?;

        Ok(out_bmp)
    }
}

/// Computes the exact DPI + `TextScaleFactor` measured idle top pill layout in **desktop pixels**
/// for `display`, shared between hit-testing (`session.rs`) and rendering (`render.rs`).
pub fn compute_idle_pill_layout(
    dwrite: &IDWriteFactory5,
    fonts: &FontBank,
    display: &DisplayInfo,
    blocks_label: &str,
) -> Result<PillLayout, GfxError> {
    let mon_w = display.desk.width().max(1) as f32;
    let ui_fmt = fonts.create_ui_format(dwrite, text_px(12.5, display), DWRITE_FONT_WEIGHT_MEDIUM)?;
    configure_format_alignment(
        &ui_fmt,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    )?;

    let labels = [blocks_label, "Весь экран", "Закрыть"];
    let icon_sz = chrome_px(14.0, display) * display.text_scale.sqrt();
    let icon_gap = chrome_px(7.0, display);
    let item_pad_x = chrome_px(12.0, display);
    let inner_pad = chrome_px(5.0, display);
    let item_gap = chrome_px(4.0, display);

    let mut widths = [0.0f32; 3];
    let mut max_th = 0.0f32;
    for (i, label) in labels.iter().enumerate() {
        let (tw, th) = measure_text_size(dwrite, label, &ui_fmt)?;
        widths[i] = item_pad_x * 2.0 + icon_sz + icon_gap + tw;
        max_th = max_th.max(th);
    }

    let item_h = (max_th + chrome_px(12.0, display)).max(chrome_px(32.0, display));
    let natural_inner = widths.iter().sum::<f32>();
    let max_pill_w = (mon_w - chrome_px(24.0, display)).max(chrome_px(200.0, display));
    let mut pill_w = natural_inner + item_gap * 2.0 + inner_pad * 2.0;
    if pill_w > max_pill_w && natural_inner > 1.0 {
        let avail = (max_pill_w - item_gap * 2.0 - inner_pad * 2.0).max(120.0);
        let ratio = avail / natural_inner;
        for w in &mut widths {
            *w *= ratio;
        }
        pill_w = max_pill_w;
    }

    let pill_h = item_h + inner_pad * 2.0;
    let pill_l_local = ((mon_w - pill_w) * 0.5).round();
    let pill_t_local = chrome_px(16.0, display).round();

    let ox = display.desk.left;
    let oy = display.desk.top;

    let mut x = pill_l_local + inner_pad;
    let top = pill_t_local + inner_pad;
    let mut rects = [PixelRect::new(0, 0, 0, 0); 3];
    for i in 0..3 {
        let iw = widths[i];
        rects[i] = PixelRect::new(
            ox + x.round() as i32,
            oy + top.round() as i32,
            ox + (x + iw).round() as i32,
            oy + (top + item_h).round() as i32,
        );
        x += iw + item_gap;
    }

    Ok(PillLayout {
        hmonitor: display.hmonitor,
        pill_rect: PixelRect::new(
            ox + pill_l_local as i32,
            oy + pill_t_local as i32,
            ox + (pill_l_local + pill_w).round() as i32,
            oy + (pill_t_local + pill_h).round() as i32,
        ),
        blocks_rect: rects[0],
        full_rect: rects[1],
        close_rect: rects[2],
    })
}

impl ShotRenderer {
    /// Renders all 7 overlay layers for one physical monitor into the currently active D2D
    /// drawing batch (`OverlaySwapChain::begin_draw` must already have been called).
    #[allow(clippy::too_many_arguments)]
    pub fn render_monitor(
        d2d_ctx: &ID2D1DeviceContext,
        dwrite: &IDWriteFactory5,
        fonts: &FontBank,
        display: &DisplayInfo,
        frozen_bitmap: &ID2D1Bitmap1,
        blurred_bitmap: Option<&ID2D1Bitmap1>,
        tex_width: u32,
        tex_height: u32,
        rotation: Rotation,
        pal: &NativePalette,
        state: &ShotRenderState,
        pill_layout: Option<PillLayout>,
    ) -> Result<(), GfxError> {
        let mon = display.desk;
        let mon_w = mon.width().max(1) as f32;
        let mon_h = mon.height().max(1) as f32;
        let full_rect = rect_f(0.0, 0.0, mon_w, mon_h);

        unsafe {
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            d2d_ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let rot_mat = tex_to_desk_matrix(rotation, tex_width, tex_height);
            let tex_rect = rect_f(0.0, 0.0, tex_width as f32, tex_height as f32);
            let active_sel = state
                .selection_rect
                .filter(|r| r.width() > 0 && r.height() > 0);
            let has_selection = active_sel.is_some();

            // Layer 1: Backdrop.
            // - While selecting/adjusting: pre-baked 1/4-res GPU GaussianBlur + Saturation
            //   (gracefully falling back to crisp frozen_bitmap if effect creation failed).
            // - Idle hover: crisp frozen_bitmap so cursor aiming stays razor-sharp!
            if has_selection {
                if let Some(blur_bmp) = blurred_bitmap {
                    d2d_ctx.SetTransform(&Matrix3x2::identity());
                    d2d_ctx.DrawBitmap(
                        blur_bmp,
                        Some(&full_rect),
                        1.0,
                        D2D1_INTERPOLATION_MODE_LINEAR,
                        None,
                        None,
                    );
                } else {
                    draw_frozen_full(d2d_ctx, frozen_bitmap, &rot_mat, &tex_rect);
                }
            } else {
                draw_frozen_full(d2d_ctx, frozen_bitmap, &rot_mat, &tex_rect);
            }

            // Layer 2: Obsidian dimmed scrim full-monitor -> PushAxisAlignedClip(local_cutout) ->
            // sharp frozen_bitmap inside active cutout -> PopAxisAlignedClip.
            let scrim_brush = brush(d2d_ctx, pal.scrim)?;
            d2d_ctx.FillRectangle(&full_rect, &scrim_brush);

            // Use rounded hover cutout/frame only when all 4 corners are unclipped (`r > 0`);
            // occluded/trimmed windows (where trimmed corners have `0.0`) fall back cleanly to
            // square preview so trimmed edges are never falsely rounded.
            let hover_radius = if !has_selection && !state.blocks_active {
                if state
                    .hover_radii_px
                    .iter()
                    .all(|r| r.is_finite() && *r > 0.0)
                {
                    state
                        .hover_radii_px
                        .iter()
                        .copied()
                        .fold(f32::INFINITY, f32::min)
                } else {
                    0.0
                }
            } else {
                0.0
            };

            let active_global = active_sel.or(state.hover_rect);
            if let Some(cut_inter) = active_global.and_then(|r| intersect_rect(r, mon)) {
                let local_cut = to_local_rect_f(cut_inter, mon);
                let cut_w = local_cut.right - local_cut.left;
                let cut_h = local_cut.bottom - local_cut.top;
                if cut_w > 0.5 && cut_h > 0.5 {
                    let clamped_r = hover_radius.min(cut_w * 0.5).min(cut_h * 0.5);
                    let mut drew_rounded_cut = false;
                    if clamped_r >= 0.5 {
                        if let Ok(factory) = d2d_ctx.GetFactory() {
                            let rr = D2D1_ROUNDED_RECT {
                                rect: local_cut,
                                radiusX: clamped_r,
                                radiusY: clamped_r,
                            };
                            if let Ok(rrect_geom) = factory.CreateRoundedRectangleGeometry(&rr) {
                                if let Ok(mask_geom) = rrect_geom.cast::<ID2D1Geometry>() {
                                    let params = D2D1_LAYER_PARAMETERS1 {
                                        contentBounds: local_cut,
                                        geometricMask: std::mem::ManuallyDrop::new(Some(mask_geom)),
                                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                        maskTransform: Matrix3x2::identity(),
                                        opacity: 1.0,
                                        opacityBrush: std::mem::ManuallyDrop::new(None),
                                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                                    };
                                    d2d_ctx.PushLayer(&params, None);
                                    draw_frozen_full(d2d_ctx, frozen_bitmap, &rot_mat, &tex_rect);
                                    d2d_ctx.PopLayer();
                                    let _ = std::mem::ManuallyDrop::into_inner(params.geometricMask);
                                    let _ = std::mem::ManuallyDrop::into_inner(params.opacityBrush);
                                    drew_rounded_cut = true;
                                }
                            }
                        }
                    }
                    if !drew_rounded_cut {
                        d2d_ctx.PushAxisAlignedClip(&local_cut, D2D1_ANTIALIAS_MODE_ALIASED);
                        draw_frozen_full(d2d_ctx, frozen_bitmap, &rot_mat, &tex_rect);
                        d2d_ctx.PopAxisAlignedClip();
                    }
                }
            }

            // Layer 3: Hover highlight (coarse window vs distinct smart-blocks glow + dark halo).
            if !has_selection {
                if let Some(hr) = state.hover_rect.and_then(|r| intersect_rect(r, mon)) {
                    let lr = to_local_rect_f(hr, mon);
                    if state.blocks_active {
                        draw_smart_block_hover_highlight(d2d_ctx, display, pal, lr)?;
                    } else {
                        let fill = brush(d2d_ctx, pal.accent_soft)?;
                        let halo = brush(d2d_ctx, Rgba::new(0.0, 0.0, 0.0, 0.36))?;
                        let stroke = brush(d2d_ctx, pal.accent)?;
                        let sw = chrome_px(1.5, display).max(1.5);
                        let halo_r = rect_f(
                            lr.left - 0.5,
                            lr.top - 0.5,
                            lr.right + 0.5,
                            lr.bottom + 0.5,
                        );
                        let inset = sw * 0.5;
                        let stroke_r = rect_f(
                            lr.left + inset,
                            lr.top + inset,
                            (lr.right - inset).max(lr.left + inset),
                            (lr.bottom - inset).max(lr.top + inset),
                        );
                        let max_r = ((lr.right - lr.left) * 0.5)
                            .min((lr.bottom - lr.top) * 0.5)
                            .max(0.0);
                        let clamped_r = hover_radius.min(max_r);
                        if clamped_r >= 0.5 {
                            let fill_rr = D2D1_ROUNDED_RECT {
                                rect: lr,
                                radiusX: clamped_r,
                                radiusY: clamped_r,
                            };
                            let halo_rr = D2D1_ROUNDED_RECT {
                                rect: halo_r,
                                radiusX: clamped_r + 0.5,
                                radiusY: clamped_r + 0.5,
                            };
                            let stroke_rr = D2D1_ROUNDED_RECT {
                                rect: stroke_r,
                                radiusX: (clamped_r - inset).max(0.0),
                                radiusY: (clamped_r - inset).max(0.0),
                            };
                            d2d_ctx.FillRoundedRectangle(&fill_rr, &fill);
                            d2d_ctx.DrawRoundedRectangle(&halo_rr, &halo, sw + 1.0, None);
                            d2d_ctx.DrawRoundedRectangle(&stroke_rr, &stroke, sw, None);
                        } else {
                            d2d_ctx.FillRectangle(&lr, &fill);
                            d2d_ctx.DrawRectangle(&halo_r, &halo, sw + 1.0, None);
                            d2d_ctx.DrawRectangle(&stroke_r, &stroke, sw, None);
                        }
                    }
                }
            }

            // Layer 4: Dual-contrast selection frame (1px crisp ink_primary + 1px outer dark halo)
            // + 8 circular resize handles (white fill + dark outer halo, accent fill when active).
            if let Some(sel_global) = active_sel {
                if let Some(sel_inter) = intersect_rect(sel_global, mon) {
                    let lr = to_local_rect_f(sel_inter, mon);
                    let halo_brush = brush(d2d_ctx, Rgba::new(0.0, 0.0, 0.0, 0.42))?;
                    let border_brush = brush(d2d_ctx, pal.ink_primary)?;
                    let halo_rect =
                        rect_f(lr.left - 1.5, lr.top - 1.5, lr.right + 1.5, lr.bottom + 1.5);
                    let crisp_rect =
                        rect_f(lr.left - 0.5, lr.top - 0.5, lr.right + 0.5, lr.bottom + 0.5);
                    d2d_ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    d2d_ctx.DrawRectangle(&halo_rect, &halo_brush, 1.0, None);
                    d2d_ctx.DrawRectangle(&crisp_rect, &border_brush, 1.0, None);
                    d2d_ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

                    // Draw 8 circular resize handles (~4.5 * scale radius) in Adjusting or sizeable Dragging.
                    let show_handles = state.phase == SessionPhase::Adjusting
                        || (sel_global.width() >= 24 && sel_global.height() >= 24);
                    if show_handles {
                        let hovered_handle = state.active_handle.or_else(|| {
                            (state.phase == SessionPhase::Adjusting).then(|| {
                                hit_test_resize_handle(
                                    sel_global,
                                    state.cursor.0,
                                    state.cursor.1,
                                    display.scale,
                                )
                            })?
                        });
                        let base_r = chrome_px(RESIZE_HANDLE_RADIUS_LOGICAL_PX, display).max(4.0);
                        let halo_pad = chrome_px(1.5, display).max(1.25);
                        let ring_sw = chrome_px(1.0, display).max(1.0);
                        let margin = base_r * 2.0 + halo_pad;

                        let halo_fill = brush(d2d_ctx, Rgba::new(0.0, 0.0, 0.0, 0.42))?;
                        let idle_fill = brush(d2d_ctx, pal.ink_primary)?;
                        let idle_ring = brush(d2d_ctx, Rgba::new(0.0, 0.0, 0.0, 0.48))?;
                        let active_fill = brush(d2d_ctx, pal.accent)?;
                        let active_ring = brush(d2d_ctx, pal.ink_primary)?;

                        for handle in ResizeHandle::ALL {
                            let (gx, gy) = handle.center_point(sel_global);
                            let lx = (gx - mon.left) as f32;
                            let ly = (gy - mon.top) as f32;
                            if lx >= -margin
                                && lx <= mon_w + margin
                                && ly >= -margin
                                && ly <= mon_h + margin
                            {
                                let is_active = hovered_handle == Some(handle);
                                let rad = if is_active { base_r * 1.15 } else { base_r };
                                let center = D2D_POINT_2F { x: lx, y: ly };

                                // Soft dark outer halo for legibility on pure-white surfaces.
                                d2d_ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: center,
                                        radiusX: rad + halo_pad,
                                        radiusY: rad + halo_pad,
                                    },
                                    &halo_fill,
                                );
                                let disc = D2D1_ELLIPSE {
                                    point: center,
                                    radiusX: rad,
                                    radiusY: rad,
                                };
                                if is_active {
                                    d2d_ctx.FillEllipse(&disc, &active_fill);
                                    d2d_ctx.DrawEllipse(&disc, &active_ring, ring_sw, None);
                                } else {
                                    d2d_ctx.FillEllipse(&disc, &idle_fill);
                                    d2d_ctx.DrawEllipse(&disc, &idle_ring, ring_sw, None);
                                }
                            }
                        }
                    }
                }

                // Layer 5: Dimension badge outside selection (rendered on the monitor holding
                // the selection's top-left anchor, or the first monitor intersecting it).
                let badge_owner = mon.contains(sel_global.left, sel_global.top)
                    || (intersect_rect(sel_global, mon).is_some()
                        && !rect_contains_anchor_elsewhere(sel_global, mon));
                if badge_owner {
                    if let Some(inter) = intersect_rect(sel_global, mon) {
                        let local_sel = to_local_rect_f(inter, mon);
                        let dims = format!("{} × {}", sel_global.width(), sel_global.height());
                        draw_dimension_badge(
                            d2d_ctx, dwrite, fonts, display, pal, local_sel, &dims, mon_w, mon_h,
                        )?;
                    }
                }
            }

            let cursor_on_this_monitor = mon.contains(state.cursor.0, state.cursor.1);
            let cursor_on_pill = pill_layout
                .filter(|pl| pl.hmonitor == display.hmonitor)
                .is_some_and(|pl| pl.contains_point(state.cursor.0, state.cursor.1));

            // Layer 6: Idle top pill on cursor monitor ONLY (vector glyphs + Russian labels,
            // zero emoji, zero inline hints; shows `Блоки · idx/len` in smart-blocks mode).
            if state.show_idle_pill && cursor_on_this_monitor {
                if let Some(pl) = pill_layout.filter(|p| p.hmonitor == display.hmonitor) {
                    let blocks_label =
                        format_blocks_pill_label(state.blocks_active, state.blocks_level);
                    draw_idle_top_pill(
                        d2d_ctx,
                        dwrite,
                        fonts,
                        display,
                        pal,
                        pl,
                        state.blocks_active,
                        &blocks_label,
                        state.hovered_pill_button,
                    )?;
                }
            }

            // Layer 7a: Optional 1 device-px full-screen hairline crosshair (Variant B):
            // continuous lines through the intersection with zero center shapes/gap,
            // illuminated by the active theme accent near the intersection and fading softly
            // toward the screen edges (hidden over the idle top pill).
            if state.show_crosshair && cursor_on_this_monitor && !cursor_on_pill {
                draw_accent_gradient_crosshair(
                    d2d_ctx,
                    display,
                    pal,
                    (state.cursor.0 - mon.left) as f32 + 0.5,
                    (state.cursor.1 - mon.top) as f32 + 0.5,
                    mon_w,
                    mon_h,
                )?;
            }

            // Layer 7b: Optional nearest-neighbor GPU zoom loupe sampling directly from frozen texture.
            if state.show_loupe && cursor_on_this_monitor && !cursor_on_pill {
                draw_zoom_loupe(
                    d2d_ctx,
                    dwrite,
                    fonts,
                    display,
                    pal,
                    frozen_bitmap,
                    tex_width,
                    tex_height,
                    rotation,
                    state.cursor,
                )?;
            }
        }

        Ok(())
    }
}

/// Measures the exact physical pixel dimensions `(width, height)` for the click-through
/// `PrismBar.ShotChip` confirmation/error toast at `display`'s DPI and `TextScaleFactor`.
pub fn measure_shot_chip_size(
    dwrite: &IDWriteFactory5,
    fonts: &FontBank,
    display: &DisplayInfo,
    message: &str,
) -> Result<(u32, u32), GfxError> {
    let ui_fmt = fonts.create_ui_format(dwrite, text_px(13.0, display), DWRITE_FONT_WEIGHT_MEDIUM)?;
    configure_format_alignment(
        &ui_fmt,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    )?;
    let (tw, th) = measure_text_size(dwrite, message, &ui_fmt)?;
    let icon_sz = chrome_px(14.0, display) * display.text_scale.sqrt();
    let gap = chrome_px(8.0, display);
    let pad_x = chrome_px(16.0, display);
    let pad_y = chrome_px(10.0, display);
    let shadow_margin = chrome_px(8.0, display);

    let pill_w = pad_x * 2.0 + icon_sz + gap + tw;
    let pill_h = (th + pad_y * 2.0).max(chrome_px(38.0, display));
    let total_w = (pill_w + shadow_margin * 2.0).ceil().clamp(120.0, 960.0) as u32;
    let total_h = (pill_h + shadow_margin * 2.0).ceil().clamp(44.0, 240.0) as u32;
    Ok((total_w, total_h))
}

/// Renders the compact click-through Obsidian Layered Glass `PrismBar.ShotChip` toast
/// (e.g. «Скопировано», «Сохранено», «Буфер обмена занят») onto a transparent swapchain.
pub fn render_shot_chip(
    d2d_ctx: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory5,
    fonts: &FontBank,
    display: &DisplayInfo,
    pal: &NativePalette,
    width: u32,
    height: u32,
    message: &str,
    tone: ShotChipTone,
) -> Result<(), GfxError> {
    let w = width as f32;
    let h = height as f32;
    let margin = chrome_px(8.0, display);
    let pill_rect = rect_f(margin, margin, (w - margin).max(margin + 1.0), (h - margin).max(margin + 1.0));
    let radius = chrome_px(pal.radius_lg.max(12.0), display);

    unsafe {
        d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        d2d_ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        d2d_ctx.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));

        draw_soft_elevation_shadow(d2d_ctx, pill_rect, radius, display.scale)?;

        let pill_rr = D2D1_ROUNDED_RECT {
            rect: pill_rect,
            radiusX: radius,
            radiusY: radius,
        };
        let bg = brush(d2d_ctx, pal.bg_elevated.with_alpha(0.95))?;
        let border_color = match tone {
            ShotChipTone::Success => pal.border_strong,
            ShotChipTone::Error => Rgba::new(0.92, 0.36, 0.32, 0.55),
        };
        let border = brush(d2d_ctx, border_color)?;
        d2d_ctx.FillRoundedRectangle(&pill_rr, &bg);
        d2d_ctx.DrawRoundedRectangle(&pill_rr, &border, chrome_px(1.0, display).max(1.0), None);

        let ui_fmt =
            fonts.create_ui_format(dwrite, text_px(13.0, display), DWRITE_FONT_WEIGHT_MEDIUM)?;
        configure_format_alignment(
            &ui_fmt,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        )?;

        let icon_sz = chrome_px(14.0, display) * display.text_scale.sqrt();
        let gap = chrome_px(8.0, display);
        let pad_x = chrome_px(16.0, display);
        let pill_h = pill_rect.bottom - pill_rect.top;
        let icon_x = pill_rect.left + pad_x;
        let icon_y = pill_rect.top + (pill_h - icon_sz) * 0.5;

        let glyph_color = match tone {
            ShotChipTone::Success => pal.accent,
            ShotChipTone::Error => Rgba::new(0.96, 0.42, 0.38, 1.0),
        };
        let glyph_brush = brush(d2d_ctx, glyph_color)?;
        let sw = (1.8 * display.scale).max(1.5);
        match tone {
            ShotChipTone::Success => {
                // Crisp vector checkmark
                d2d_ctx.DrawLine(
                    D2D_POINT_2F {
                        x: icon_x + icon_sz * 0.16,
                        y: icon_y + icon_sz * 0.54,
                    },
                    D2D_POINT_2F {
                        x: icon_x + icon_sz * 0.42,
                        y: icon_y + icon_sz * 0.78,
                    },
                    &glyph_brush,
                    sw,
                    None,
                );
                d2d_ctx.DrawLine(
                    D2D_POINT_2F {
                        x: icon_x + icon_sz * 0.42,
                        y: icon_y + icon_sz * 0.78,
                    },
                    D2D_POINT_2F {
                        x: icon_x + icon_sz * 0.86,
                        y: icon_y + icon_sz * 0.24,
                    },
                    &glyph_brush,
                    sw,
                    None,
                );
            }
            ShotChipTone::Error => {
                // Crisp vector warning circle + exclamation mark
                let center = D2D_POINT_2F {
                    x: icon_x + icon_sz * 0.5,
                    y: icon_y + icon_sz * 0.5,
                };
                d2d_ctx.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: center,
                        radiusX: icon_sz * 0.45,
                        radiusY: icon_sz * 0.45,
                    },
                    &glyph_brush,
                    sw * 0.85,
                    None,
                );
                d2d_ctx.DrawLine(
                    D2D_POINT_2F {
                        x: center.x,
                        y: icon_y + icon_sz * 0.26,
                    },
                    D2D_POINT_2F {
                        x: center.x,
                        y: icon_y + icon_sz * 0.56,
                    },
                    &glyph_brush,
                    sw * 0.85,
                    None,
                );
                d2d_ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: center.x,
                            y: icon_y + icon_sz * 0.72,
                        },
                        radiusX: sw * 0.55,
                        radiusY: sw * 0.55,
                    },
                    &glyph_brush,
                );
            }
        }

        let text_x = icon_x + icon_sz + gap;
        let avail_w = (pill_rect.right - text_x - pad_x + chrome_px(4.0, display)).max(1.0);
        let layout = fonts.create_layout(dwrite, message, &ui_fmt, avail_w, pill_h, false)?;
        let ink = brush(d2d_ctx, pal.ink_primary)?;
        d2d_ctx.DrawTextLayout(
            D2D_POINT_2F {
                x: text_x,
                y: pill_rect.top,
            },
            &layout,
            &ink,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
    }

    Ok(())
}

// ======================= INTERNAL D2D DRAWING HELPERS =======================

fn rect_contains_anchor_elsewhere(sel: PixelRect, mon: PixelRect) -> bool {
    sel.left < mon.left || sel.top < mon.top
}

unsafe fn draw_frozen_full(
    ctx: &ID2D1DeviceContext,
    frozen_bitmap: &ID2D1Bitmap1,
    rot_mat: &Matrix3x2,
    tex_rect: &D2D_RECT_F,
) {
    ctx.SetTransform(rot_mat);
    ctx.DrawBitmap(
        frozen_bitmap,
        Some(tex_rect),
        1.0,
        D2D1_INTERPOLATION_MODE_LINEAR,
        Some(tex_rect),
        None,
    );
    ctx.SetTransform(&Matrix3x2::identity());
}

/// Distinct smart-blocks hover highlight: outer dark halo + layered accent glow + crisp edge stroke.
unsafe fn draw_smart_block_hover_highlight(
    ctx: &ID2D1DeviceContext,
    display: &DisplayInfo,
    pal: &NativePalette,
    lr: D2D_RECT_F,
) -> Result<(), GfxError> {
    let bw = (lr.right - lr.left).max(0.0);
    let bh = (lr.bottom - lr.top).max(0.0);
    if bw < 1.0 || bh < 1.0 {
        return Ok(());
    }

    let r = chrome_px(3.0, display).min(bw * 0.25).min(bh * 0.25);

    // 1. Subtle tinted interior fill so nested block bounds read immediately.
    let fill = brush(ctx, pal.accent.with_alpha(0.13))?;
    ctx.FillRectangle(&lr, &fill);

    // 2. Outer dark halo so the accent highlight stays legible over white web pages.
    let halo_out = chrome_px(2.0, display).max(1.5);
    let halo_brush = brush(ctx, Rgba::new(0.0, 0.0, 0.0, 0.46))?;
    let halo_rr = D2D1_ROUNDED_RECT {
        rect: rect_f(
            lr.left - halo_out,
            lr.top - halo_out,
            lr.right + halo_out,
            lr.bottom + halo_out,
        ),
        radiusX: r + halo_out * 0.5,
        radiusY: r + halo_out * 0.5,
    };
    ctx.DrawRoundedRectangle(&halo_rr, &halo_brush, chrome_px(2.0, display).max(1.5), None);

    // 3. Soft accent outer glow.
    let glow_sw = chrome_px(4.5, display).max(3.5);
    let glow_brush = brush(ctx, pal.accent.with_alpha(0.28))?;
    let glow_rr = D2D1_ROUNDED_RECT {
        rect: lr,
        radiusX: r,
        radiusY: r,
    };
    ctx.DrawRoundedRectangle(&glow_rr, &glow_brush, glow_sw, None);

    // 4. Crisp accent primary stroke + subtle inner bright hairline.
    let sw = chrome_px(2.0, display).max(1.75);
    let inset = sw * 0.5;
    let stroke_brush = brush(ctx, pal.accent)?;
    let stroke_rr = D2D1_ROUNDED_RECT {
        rect: rect_f(
            lr.left + inset,
            lr.top + inset,
            (lr.right - inset).max(lr.left + inset),
            (lr.bottom - inset).max(lr.top + inset),
        ),
        radiusX: (r - inset).max(0.0),
        radiusY: (r - inset).max(0.0),
    };
    ctx.DrawRoundedRectangle(&stroke_rr, &stroke_brush, sw, None);

    if bw > sw * 3.0 && bh > sw * 3.0 {
        let inner_inset = sw + 0.5;
        let inner_brush = brush(ctx, pal.ink_primary.with_alpha(0.32))?;
        ctx.DrawRectangle(
            &rect_f(
                lr.left + inner_inset,
                lr.top + inner_inset,
                lr.right - inner_inset,
                lr.bottom - inner_inset,
            ),
            &inner_brush,
            1.0,
            None,
        );
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_dimension_badge(
    ctx: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory5,
    fonts: &FontBank,
    display: &DisplayInfo,
    pal: &NativePalette,
    local_sel: D2D_RECT_F,
    dims: &str,
    mon_w: f32,
    mon_h: f32,
) -> Result<(), GfxError> {
    let mono_fmt =
        fonts.create_mono_format(dwrite, text_px(12.0, display), DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
    configure_format_alignment(
        &mono_fmt,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    )?;

    let (tw, th) = measure_text_size(dwrite, dims, &mono_fmt)?;
    let pad_x = chrome_px(10.0, display);
    let pad_y = chrome_px(5.0, display);
    let badge_w = tw + pad_x * 2.0;
    let badge_h = th + pad_y * 2.0;
    let gap = chrome_px(8.0, display);
    let margin = chrome_px(8.0, display);

    // Prefer above top-left corner of selection; flip below if near top edge; clamp inside monitor.
    let mut bx = local_sel.left;
    let mut by = local_sel.top - badge_h - gap;
    if by < margin {
        by = local_sel.bottom + gap;
        if by + badge_h > mon_h - margin {
            by = (local_sel.top + gap).clamp(margin, (mon_h - badge_h - margin).max(margin));
        }
    }
    bx = bx.clamp(margin, (mon_w - badge_w - margin).max(margin));
    by = by.clamp(margin, (mon_h - badge_h - margin).max(margin));

    let badge_rect = rect_f(bx, by, bx + badge_w, by + badge_h);
    let r = chrome_px(pal.radius_sm.max(6.0), display);
    draw_soft_elevation_shadow(ctx, badge_rect, r, display.scale)?;

    let rr = D2D1_ROUNDED_RECT {
        rect: badge_rect,
        radiusX: r,
        radiusY: r,
    };
    let bg = brush(ctx, pal.bg_elevated.with_alpha(0.94))?;
    let border = brush(ctx, pal.border_hairline)?;
    let ink = brush(ctx, pal.ink_primary)?;
    ctx.FillRoundedRectangle(&rr, &bg);
    ctx.DrawRoundedRectangle(&rr, &border, chrome_px(1.0, display).max(1.0), None);

    let layout = fonts.create_layout(dwrite, dims, &mono_fmt, badge_w, badge_h, true)?;
    ctx.DrawTextLayout(
        D2D_POINT_2F { x: bx, y: by },
        &layout,
        &ink,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_idle_top_pill(
    ctx: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory5,
    fonts: &FontBank,
    display: &DisplayInfo,
    pal: &NativePalette,
    layout: PillLayout,
    blocks_active: bool,
    blocks_label: &str,
    hovered_btn: Option<PillButton>,
) -> Result<(), GfxError> {
    let mon = display.desk;
    let pill_rect = to_local_rect_f(layout.pill_rect, mon);
    let pill_r = chrome_px(pal.radius_lg.max(12.0), display);
    let inner_pad = chrome_px(5.0, display);
    let item_pad_x = chrome_px(12.0, display);
    let icon_sz = chrome_px(14.0, display) * display.text_scale.sqrt();
    let icon_gap = chrome_px(7.0, display);

    draw_soft_elevation_shadow(ctx, pill_rect, pill_r, display.scale)?;

    let pill_rr = D2D1_ROUNDED_RECT {
        rect: pill_rect,
        radiusX: pill_r,
        radiusY: pill_r,
    };
    let pill_bg = brush(ctx, pal.bg_elevated.with_alpha(0.94))?;
    let pill_border = brush(ctx, pal.border_hairline)?;
    ctx.FillRoundedRectangle(&pill_rr, &pill_bg);
    ctx.DrawRoundedRectangle(
        &pill_rr,
        &pill_border,
        chrome_px(1.0, display).max(1.0),
        None,
    );

    let ui_fmt = fonts.create_ui_format(dwrite, text_px(12.5, display), DWRITE_FONT_WEIGHT_MEDIUM)?;
    configure_format_alignment(
        &ui_fmt,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    )?;

    let active_bg = brush(ctx, pal.accent_btn)?;
    let hover_bg = brush(ctx, pal.bg_surface_2)?;
    let active_ink = brush(ctx, pal.ink_on_accent)?;
    let idle_ink = brush(ctx, pal.ink_primary)?;
    let item_r = (pill_r - inner_pad).max(chrome_px(pal.radius_sm, display));

    let items = [
        (PillButton::Blocks, blocks_label, layout.blocks_rect, blocks_active),
        (PillButton::FullScreen, "Весь экран", layout.full_rect, false),
        (PillButton::Close, "Закрыть", layout.close_rect, false),
    ];

    for (idx, (btn, label, global_r, active)) in items.into_iter().enumerate() {
        let ir = to_local_rect_f(global_r, mon);
        let item_h = (ir.bottom - ir.top).max(1.0);
        if active {
            let rr = D2D1_ROUNDED_RECT {
                rect: ir,
                radiusX: item_r,
                radiusY: item_r,
            };
            ctx.FillRoundedRectangle(&rr, &active_bg);
        } else if hovered_btn == Some(btn) {
            let rr = D2D1_ROUNDED_RECT {
                rect: ir,
                radiusX: item_r,
                radiusY: item_r,
            };
            ctx.FillRoundedRectangle(&rr, &hover_bg);
        }

        let ink = if active { &active_ink } else { &idle_ink };
        let icon_x = ir.left + item_pad_x;
        let icon_y = ir.top + (item_h - icon_sz) * 0.5;
        draw_pill_vector_icon(ctx, idx, icon_x, icon_y, icon_sz, display.scale, ink);

        let text_x = icon_x + icon_sz + icon_gap;
        let avail_w = (ir.right - text_x - item_pad_x + chrome_px(4.0, display)).max(1.0);
        let text_layout = fonts.create_layout(dwrite, label, &ui_fmt, avail_w, item_h, false)?;
        ctx.DrawTextLayout(
            D2D_POINT_2F { x: text_x, y: ir.top },
            &text_layout,
            ink,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
    }

    Ok(())
}

unsafe fn draw_pill_vector_icon(
    ctx: &ID2D1DeviceContext,
    index: usize,
    x: f32,
    y: f32,
    sz: f32,
    scale: f32,
    ink: &ID2D1SolidColorBrush,
) {
    let sw = (1.4 * scale).max(1.2);
    match index {
        // 2x2 Blocks grid glyph
        0 => {
            let gap = (2.0 * scale).max(1.5);
            let cell = (sz - gap) * 0.5;
            let r = (1.5 * scale).max(1.0);
            for gy in 0..2 {
                for gx in 0..2 {
                    let cx = x + gx as f32 * (cell + gap);
                    let cy = y + gy as f32 * (cell + gap);
                    let rr = D2D1_ROUNDED_RECT {
                        rect: rect_f(cx, cy, cx + cell, cy + cell),
                        radiusX: r,
                        radiusY: r,
                    };
                    ctx.DrawRoundedRectangle(&rr, ink, sw, None);
                }
            }
        }
        // Fullscreen monitor glyph
        1 => {
            let rr = D2D1_ROUNDED_RECT {
                rect: rect_f(x, y + sz * 0.08, x + sz, y + sz * 0.78),
                radiusX: (2.0 * scale).max(1.5),
                radiusY: (2.0 * scale).max(1.5),
            };
            ctx.DrawRoundedRectangle(&rr, ink, sw, None);
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: x + sz * 0.30,
                    y: y + sz * 0.94,
                },
                D2D_POINT_2F {
                    x: x + sz * 0.70,
                    y: y + sz * 0.94,
                },
                ink,
                sw,
                None,
            );
        }
        // Close X glyph
        _ => {
            let pad = sz * 0.20;
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: x + pad,
                    y: y + pad,
                },
                D2D_POINT_2F {
                    x: x + sz - pad,
                    y: y + sz - pad,
                },
                ink,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: x + sz - pad,
                    y: y + pad,
                },
                D2D_POINT_2F {
                    x: x + pad,
                    y: y + sz - pad,
                },
                ink,
                sw,
                None,
            );
        }
    }
}

/// Nearest-neighbor GPU zoom loupe sampling directly from `frozen_bitmap` with zero CPU readback,
/// supporting all 4 DXGI scan-out rotations cleanly!
#[allow(clippy::too_many_arguments)]
unsafe fn draw_zoom_loupe(
    ctx: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory5,
    fonts: &FontBank,
    display: &DisplayInfo,
    pal: &NativePalette,
    frozen_bitmap: &ID2D1Bitmap1,
    tex_width: u32,
    tex_height: u32,
    rotation: Rotation,
    cursor_desk: (i32, i32),
) -> Result<(), GfxError> {
    let mon = display.desk;
    let mon_w = mon.width().max(1);
    let mon_h = mon.height().max(1);
    let lx = cursor_desk.0 - mon.left;
    let ly = cursor_desk.1 - mon.top;

    // 15×15 source physical pixels magnified by 8× logical scale.
    const HALF_CELLS: i32 = 7;
    const CELLS: i32 = HALF_CELLS * 2 + 1; // 15
    let zoom = chrome_px(8.0, display).round().max(6.0);
    let view_sz = (CELLS as f32) * zoom;

    let coords_text = format!("{}, {}", cursor_desk.0, cursor_desk.1);
    let mono_fmt =
        fonts.create_mono_format(dwrite, text_px(11.0, display), DWRITE_FONT_WEIGHT_MEDIUM)?;
    configure_format_alignment(
        &mono_fmt,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    )?;
    let (_, th) = measure_text_size(dwrite, &coords_text, &mono_fmt)?;
    let footer_h = (th + chrome_px(8.0, display)).max(chrome_px(22.0, display));
    let pad = chrome_px(4.0, display);
    let box_w = view_sz + pad * 2.0;
    let box_h = view_sz + footer_h + pad * 2.0;

    let offset = chrome_px(22.0, display);
    let margin = chrome_px(10.0, display);
    let mut bx = lx as f32 + offset;
    let mut by = ly as f32 + offset;
    if bx + box_w > mon_w as f32 - margin {
        bx = lx as f32 - offset - box_w;
    }
    if by + box_h > mon_h as f32 - margin {
        by = ly as f32 - offset - box_h;
    }
    bx = bx.clamp(margin, (mon_w as f32 - box_w - margin).max(margin));
    by = by.clamp(margin, (mon_h as f32 - box_h - margin).max(margin));

    let box_rect = rect_f(bx, by, bx + box_w, by + box_h);
    let r = chrome_px(pal.radius_md.max(8.0), display);
    draw_soft_elevation_shadow(ctx, box_rect, r, display.scale)?;

    let box_rr = D2D1_ROUNDED_RECT {
        rect: box_rect,
        radiusX: r,
        radiusY: r,
    };
    let bg = brush(ctx, pal.bg_elevated.with_alpha(0.95))?;
    let border = brush(ctx, pal.border_strong)?;
    ctx.FillRoundedRectangle(&box_rr, &bg);
    ctx.DrawRoundedRectangle(&box_rr, &border, chrome_px(1.0, display).max(1.0), None);

    let vp = rect_f(bx + pad, by + pad, bx + pad + view_sz, by + pad + view_sz);
    let dark_bg = brush(ctx, Rgba::new(0.03, 0.03, 0.04, 1.0))?;
    ctx.FillRectangle(&vp, &dark_bg);

    // Clamp source region to monitor desktop bounds, then map to scan-out texture rect.
    let desk_sample = PixelRect::new(
        (lx - HALF_CELLS).clamp(0, mon_w),
        (ly - HALF_CELLS).clamp(0, mon_h),
        (lx + HALF_CELLS + 1).clamp(0, mon_w),
        (ly + HALF_CELLS + 1).clamp(0, mon_h),
    );
    if desk_sample.width() > 0 && desk_sample.height() > 0 {
        let tex_sample = desk_rect_to_tex(rotation, desk_sample, tex_width, tex_height);
        if tex_sample.width() > 0 && tex_sample.height() > 0 {
            let src_r = rect_f(
                tex_sample.left as f32,
                tex_sample.top as f32,
                tex_sample.right as f32,
                tex_sample.bottom as f32,
            );
            let rot_m = tex_to_desk_matrix(rotation, tex_width, tex_height);
            let origin_dx = (lx - HALF_CELLS) as f32;
            let origin_dy = (ly - HALF_CELLS) as f32;
            let tx_z = vp.left - origin_dx * zoom;
            let ty_z = vp.top - origin_dy * zoom;
            // Compose M_total = M_rot * M_zoom (row-vector convention).
            let m_total = Matrix3x2 {
                M11: rot_m.M11 * zoom,
                M12: rot_m.M12 * zoom,
                M21: rot_m.M21 * zoom,
                M22: rot_m.M22 * zoom,
                M31: rot_m.M31 * zoom + tx_z,
                M32: rot_m.M32 * zoom + ty_z,
            };

            ctx.PushAxisAlignedClip(&vp, D2D1_ANTIALIAS_MODE_ALIASED);
            ctx.SetTransform(&m_total);
            ctx.DrawBitmap(
                frozen_bitmap,
                Some(&src_r),
                1.0,
                D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                Some(&src_r),
                None,
            );
            ctx.SetTransform(&Matrix3x2::identity());
            ctx.PopAxisAlignedClip();
        }
    }

    // Center pixel reticle (1 magnified source pixel at index HALF_CELLS)
    let cx0 = vp.left + (HALF_CELLS as f32) * zoom;
    let cy0 = vp.top + (HALF_CELLS as f32) * zoom;
    let accent = brush(ctx, pal.accent)?;
    let hairline = brush(ctx, pal.border_hairline)?;
    ctx.DrawRectangle(&vp, &hairline, 1.0, None);
    ctx.DrawRectangle(
        &rect_f(cx0, cy0, cx0 + zoom, cy0 + zoom),
        &accent,
        chrome_px(1.5, display).max(1.5),
        None,
    );

    // Coordinates footer
    let ink = brush(ctx, pal.ink_secondary)?;
    let layout = fonts.create_layout(dwrite, &coords_text, &mono_fmt, view_sz, footer_h, true)?;
    ctx.DrawTextLayout(
        D2D_POINT_2F {
            x: vp.left,
            y: vp.bottom + chrome_px(2.0, display),
        },
        &layout,
        &ink,
        D2D1_DRAW_TEXT_OPTIONS_CLIP,
    );

    Ok(())
}

unsafe fn draw_soft_elevation_shadow(
    ctx: &ID2D1DeviceContext,
    rect: D2D_RECT_F,
    radius: f32,
    scale: f32,
) -> Result<(), GfxError> {
    let layers = [(6.0, 4.0, 0.14f32), (3.0, 2.0, 0.22f32)];
    for (spread, dy, alpha) in layers {
        let sp = spread * scale;
        let off = dy * scale;
        let rr = D2D1_ROUNDED_RECT {
            rect: rect_f(
                rect.left - sp * 0.5,
                rect.top + off - sp * 0.25,
                rect.right + sp * 0.5,
                rect.bottom + off + sp * 0.5,
            ),
            radiusX: radius + sp * 0.25,
            radiusY: radius + sp * 0.25,
        };
        let b = brush(ctx, Rgba::new(0.0, 0.0, 0.0, alpha))?;
        ctx.FillRoundedRectangle(&rr, &b);
    }
    Ok(())
}

#[inline]
fn to_local_rect_f(global: PixelRect, mon: PixelRect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: (global.left - mon.left) as f32,
        top: (global.top - mon.top) as f32,
        right: (global.right - mon.left) as f32,
        bottom: (global.bottom - mon.top) as f32,
    }
}

#[inline]
fn rect_f(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

#[inline]
fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let k = t.clamp(0.0, 1.0);
    Rgba::new(
        a.r + (b.r - a.r) * k,
        a.g + (b.g - a.g) * k,
        a.b + (b.b - a.b) * k,
        a.a + (b.a - a.a) * k,
    )
}

/// Samples the full-screen guide color at `dist_px` from the cursor intersection:
/// vivid theme accent peak around the intersection, transitioning smoothly to a clearly legible
/// high-contrast neutral guide line that stays visible all the way to the monitor edges.
fn sample_crosshair_line_rgba(dist_px: f32, scale: f32, accent: Rgba, ink: Rgba) -> Rgba {
    let s = scale.clamp(0.5, 4.0);
    let r1 = CROSSHAIR_ACCENT_CORE_RADIUS_LOGICAL_PX * s;
    let r2 = CROSSHAIR_MID_RADIUS_LOGICAL_PX * s;
    let r3 = CROSSHAIR_OUTER_RADIUS_LOGICAL_PX * s;
    let d = dist_px.abs();

    let c0 = lerp_rgba(accent, ink, 0.22).with_alpha(0.98);
    let c1 = accent.with_alpha(0.90);
    let c2 = lerp_rgba(accent, ink, 0.55).with_alpha(0.64);
    let c3 = lerp_rgba(accent, ink, 0.80).with_alpha(0.50);
    let c_edge = lerp_rgba(accent, ink, 0.86).with_alpha(0.42);

    if d <= r1 {
        lerp_rgba(c0, c1, d / r1.max(1.0))
    } else if d <= r2 {
        lerp_rgba(c1, c2, (d - r1) / (r2 - r1).max(1.0))
    } else if d <= r3 {
        lerp_rgba(c2, c3, (d - r2) / (r3 - r2).max(1.0))
    } else {
        let tail = ((d - r3) / (r3 * 0.85).max(1.0)).clamp(0.0, 1.0);
        lerp_rgba(c3, c_edge, tail)
    }
}

/// Samples the dark contrast under-stroke paired with the full-screen guides so lines stay crisp
/// over pure-white documents as well as dark Obsidian windows all the way to the screen edges.
fn sample_crosshair_shadow_rgba(dist_px: f32, scale: f32) -> Rgba {
    let s = scale.clamp(0.5, 4.0);
    let r1 = CROSSHAIR_ACCENT_CORE_RADIUS_LOGICAL_PX * s;
    let r2 = CROSSHAIR_MID_RADIUS_LOGICAL_PX * s;
    let r3 = CROSSHAIR_OUTER_RADIUS_LOGICAL_PX * s;
    let d = dist_px.abs();
    let alpha = if d <= r1 {
        0.64 + (0.52 - 0.64) * (d / r1.max(1.0))
    } else if d <= r2 {
        0.52 + (0.42 - 0.52) * ((d - r1) / (r2 - r1).max(1.0))
    } else if d <= r3 {
        0.42 + (0.36 - 0.42) * ((d - r2) / (r3 - r2).max(1.0))
    } else {
        0.34
    };
    Rgba::new(0.0, 0.0, 0.0, alpha.clamp(0.0, 1.0))
}

/// Builds monotonically sorted `[0.0..=1.0]` Direct2D gradient stops along a 1D axis of length
/// `span` centered at `center`.
pub fn build_crosshair_gradient_stops(
    center: f32,
    span: f32,
    scale: f32,
    is_shadow: bool,
    accent: Rgba,
    ink: Rgba,
) -> Vec<D2D1_GRADIENT_STOP> {
    let span = span.max(1.0);
    let s = scale.clamp(0.5, 4.0);
    let r1 = CROSSHAIR_ACCENT_CORE_RADIUS_LOGICAL_PX * s;
    let r2 = CROSSHAIR_MID_RADIUS_LOGICAL_PX * s;
    let r3 = CROSSHAIR_OUTER_RADIUS_LOGICAL_PX * s;

    let mut coords = vec![
        0.0f32,
        span,
        center.clamp(0.0, span),
        (center - r3).clamp(0.0, span),
        (center - r2).clamp(0.0, span),
        (center - r1).clamp(0.0, span),
        (center + r1).clamp(0.0, span),
        (center + r2).clamp(0.0, span),
        (center + r3).clamp(0.0, span),
    ];
    coords.sort_by(|a, b| a.total_cmp(b));

    let mut stops: Vec<D2D1_GRADIENT_STOP> = Vec::with_capacity(coords.len());
    for coord in coords {
        let pos = (coord / span).clamp(0.0, 1.0);
        if let Some(prev) = stops.last() {
            if (pos - prev.position).abs() < 1e-4 {
                continue;
            }
        }
        let color = if is_shadow {
            sample_crosshair_shadow_rgba(coord - center, s)
        } else {
            sample_crosshair_line_rgba(coord - center, s, accent, ink)
        };
        stops.push(D2D1_GRADIENT_STOP {
            position: pos,
            color: color.to_d2d(),
        });
    }
    if stops.len() < 2 {
        let c0 = if is_shadow {
            sample_crosshair_shadow_rgba(0.0 - center, s)
        } else {
            sample_crosshair_line_rgba(0.0 - center, s, accent, ink)
        };
        let c1 = if is_shadow {
            sample_crosshair_shadow_rgba(span - center, s)
        } else {
            sample_crosshair_line_rgba(span - center, s, accent, ink)
        };
        return vec![
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: c0.to_d2d(),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: c1.to_d2d(),
            },
        ];
    }
    stops
}

unsafe fn create_linear_gradient_brush(
    ctx: &ID2D1DeviceContext,
    start: D2D_POINT_2F,
    end: D2D_POINT_2F,
    stops: &[D2D1_GRADIENT_STOP],
) -> Result<ID2D1LinearGradientBrush, GfxError> {
    let collection = ctx
        .CreateGradientStopCollection(
            stops,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_COLOR_SPACE_SRGB,
            D2D1_BUFFER_PRECISION_8BPC_UNORM,
            D2D1_EXTEND_MODE_CLAMP,
            D2D1_COLOR_INTERPOLATION_MODE_STRAIGHT,
        )
        .map_err(|e| GfxError::from_win32("CreateGradientStopCollection", e))?;
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: start,
        endPoint: end,
    };
    ctx.CreateLinearGradientBrush(&props, None, &collection)
        .map_err(|e| GfxError::from_win32("CreateLinearGradientBrush", e))
}

unsafe fn draw_accent_gradient_crosshair(
    ctx: &ID2D1DeviceContext,
    display: &DisplayInfo,
    pal: &NativePalette,
    cx: f32,
    cy: f32,
    mon_w: f32,
    mon_h: f32,
) -> Result<(), GfxError> {
    let cx = cx.floor() + 0.5;
    let cy = cy.floor() + 0.5;
    let scale = display.scale.clamp(0.5, 4.0);
    let line_w = (1.25 * scale).round().max(1.0);
    let shadow_w = (line_w + (2.0 * scale).round().max(2.0)).max(3.0);
    let glow_w = (line_w + (3.0 * scale).round().max(3.0)).max(4.0);
    let glow_span = CROSSHAIR_ACCENT_CORE_RADIUS_LOGICAL_PX * scale;

    let v_shadow_stops =
        build_crosshair_gradient_stops(cy, mon_h, scale, true, pal.accent, pal.ink_primary);
    let v_line_stops =
        build_crosshair_gradient_stops(cy, mon_h, scale, false, pal.accent, pal.ink_primary);
    let h_shadow_stops =
        build_crosshair_gradient_stops(cx, mon_w, scale, true, pal.accent, pal.ink_primary);
    let h_line_stops =
        build_crosshair_gradient_stops(cx, mon_w, scale, false, pal.accent, pal.ink_primary);

    let v_shadow_brush = create_linear_gradient_brush(
        ctx,
        D2D_POINT_2F { x: cx, y: 0.0 },
        D2D_POINT_2F { x: cx, y: mon_h },
        &v_shadow_stops,
    )?;
    let v_line_brush = create_linear_gradient_brush(
        ctx,
        D2D_POINT_2F { x: cx, y: 0.0 },
        D2D_POINT_2F { x: cx, y: mon_h },
        &v_line_stops,
    )?;
    let h_shadow_brush = create_linear_gradient_brush(
        ctx,
        D2D_POINT_2F { x: 0.0, y: cy },
        D2D_POINT_2F { x: mon_w, y: cy },
        &h_shadow_stops,
    )?;
    let h_line_brush = create_linear_gradient_brush(
        ctx,
        D2D_POINT_2F { x: 0.0, y: cy },
        D2D_POINT_2F { x: mon_w, y: cy },
        &h_line_stops,
    )?;

    let glow_stops = [
        D2D1_GRADIENT_STOP {
            position: 0.0,
            color: pal.accent.with_alpha(0.0).to_d2d(),
        },
        D2D1_GRADIENT_STOP {
            position: 0.5,
            color: pal.accent.with_alpha(0.42).to_d2d(),
        },
        D2D1_GRADIENT_STOP {
            position: 1.0,
            color: pal.accent.with_alpha(0.0).to_d2d(),
        },
    ];
    let v_glow_brush = create_linear_gradient_brush(
        ctx,
        D2D_POINT_2F {
            x: cx,
            y: cy - glow_span,
        },
        D2D_POINT_2F {
            x: cx,
            y: cy + glow_span,
        },
        &glow_stops,
    )?;
    let h_glow_brush = create_linear_gradient_brush(
        ctx,
        D2D_POINT_2F {
            x: cx - glow_span,
            y: cy,
        },
        D2D_POINT_2F {
            x: cx + glow_span,
            y: cy,
        },
        &glow_stops,
    )?;

    // 1. Continuous dark contrast casing so both guides stay crisp over pure-white windows.
    ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: 0.0 },
        D2D_POINT_2F { x: cx, y: mon_h },
        &v_shadow_brush,
        shadow_w,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: 0.0, y: cy },
        D2D_POINT_2F { x: mon_w, y: cy },
        &h_shadow_brush,
        shadow_w,
        None,
    );

    // 2. Soft accent glow strictly near the intersection (replaces coarse system IDC_CROSS).
    ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    ctx.DrawLine(
        D2D_POINT_2F {
            x: cx,
            y: (cy - glow_span).max(0.0),
        },
        D2D_POINT_2F {
            x: cx,
            y: (cy + glow_span).min(mon_h),
        },
        &v_glow_brush,
        glow_w,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F {
            x: (cx - glow_span).max(0.0),
            y: cy,
        },
        D2D_POINT_2F {
            x: (cx + glow_span).min(mon_w),
            y: cy,
        },
        &h_glow_brush,
        glow_w,
        None,
    );

    // 3. Crisp full-screen guide lines illuminated with the active accent near the intersection.
    ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: 0.0 },
        D2D_POINT_2F { x: cx, y: mon_h },
        &v_line_brush,
        line_w,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: 0.0, y: cy },
        D2D_POINT_2F { x: mon_w, y: cy },
        &h_line_brush,
        line_w,
        None,
    );
    ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

    // 4. Pinpoint pixel marker right at the intersection so exact click pixel reads immediately.
    let dot_r = (2.2 * scale).clamp(2.0, 4.5);
    let dot_halo = brush(ctx, Rgba::new(0.0, 0.0, 0.0, 0.72))?;
    let dot_core = brush(ctx, lerp_rgba(pal.accent, pal.ink_primary, 0.35).with_alpha(1.0))?;
    let center = D2D_POINT_2F { x: cx, y: cy };
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: center,
            radiusX: dot_r + 1.2,
            radiusY: dot_r + 1.2,
        },
        &dot_halo,
    );
    ctx.FillEllipse(
        &D2D1_ELLIPSE {
            point: center,
            radiusX: dot_r,
            radiusY: dot_r,
        },
        &dot_core,
    );
    Ok(())
}

unsafe fn brush(ctx: &ID2D1DeviceContext, c: Rgba) -> Result<ID2D1SolidColorBrush, GfxError> {
    ctx.CreateSolidColorBrush(&c.to_d2d(), None)
        .map_err(|e| GfxError::from_win32("CreateSolidColorBrush", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_gfx::device_pool::{acquire, pool_test_rwlock, AdapterKey, GfxOwner};
    use crate::native_gfx::dwrite_fonts::load_bundled_fonts;

    fn sample_disp(scale: f32, text_scale: f32) -> DisplayInfo {
        DisplayInfo {
            hmonitor: 55,
            desk: PixelRect::new(0, 0, (1920.0 * scale) as i32, (1080.0 * scale) as i32),
            work: PixelRect::new(0, 0, (1920.0 * scale) as i32, (1020.0 * scale) as i32),
            dpi: (96.0 * scale) as u32,
            scale,
            text_scale,
            rotation: Rotation::Deg0,
            adapter: AdapterKey(0),
            refresh_hz: 60.0,
        }
    }

    #[test]
    fn idle_pill_and_shot_chip_scale_cleanly_at_225_text_scale_without_overlap() {
        let _shared = pool_test_rwlock().read().unwrap_or_else(|e| e.into_inner());
        let (dev, _lease) = acquire(None, GfxOwner::Screenshots).expect("acquire");
        let fonts = load_bundled_fonts(&dev.dwrite).expect("load_bundled_fonts");

        let d100 = sample_disp(1.0, 1.0);
        let d225 = sample_disp(1.5, 2.25);

        let p100 = compute_idle_pill_layout(&dev.dwrite, &fonts, &d100, "Блоки").expect("pill 100%");
        let p225 =
            compute_idle_pill_layout(&dev.dwrite, &fonts, &d225, "Блоки · 2/5").expect("pill 225%");

        for (p, d) in [(p100, &d100), (p225, &d225)] {
            assert!(p.pill_rect.left >= d.desk.left && p.pill_rect.right <= d.desk.right);
            assert!(p.pill_rect.top >= d.desk.top && p.pill_rect.bottom <= d.desk.bottom);
            assert!(p.blocks_rect.right <= p.full_rect.left);
            assert!(p.full_rect.right <= p.close_rect.left);
            assert!(p.pill_rect.covers(p.blocks_rect));
            assert!(p.pill_rect.covers(p.full_rect));
            assert!(p.pill_rect.covers(p.close_rect));
        }
        assert!(p225.pill_rect.width() > p100.pill_rect.width());
        assert!(p225.pill_rect.height() > p100.pill_rect.height());

        assert_eq!(format_blocks_pill_label(false, Some((2, 5))), "Блоки");
        assert_eq!(format_blocks_pill_label(true, None), "Блоки");
        assert_eq!(format_blocks_pill_label(true, Some((2, 5))), "Блоки · 2/5");

        let (cw100, ch100) =
            measure_shot_chip_size(&dev.dwrite, &fonts, &d100, "Скопировано").expect("chip 100");
        let (cw225, ch225) = measure_shot_chip_size(
            &dev.dwrite,
            &fonts,
            &d225,
            "Буфер обмена занят",
        )
        .expect("chip 225");
        assert!(cw100 >= 120 && ch100 >= 44);
        assert!(cw225 > cw100 && ch225 > ch100);
    }

    #[test]
    fn gpu_bake_blurred_bitmap_succeeds_across_rotations() {
        let _shared = pool_test_rwlock().read().unwrap_or_else(|e| e.into_inner());
        let (dev, _lease) = acquire(None, GfxOwner::Screenshots).expect("acquire");
        let ctx = dev.create_d2d_context().expect("d2d_ctx");

        let src_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        let (tw, th) = (320u32, 180u32);
        let pixels = vec![0x80u8; (tw * th * 4) as usize];
        let src_bmp = unsafe {
            ctx.CreateBitmap(
                D2D_SIZE_U {
                    width: tw,
                    height: th,
                },
                Some(pixels.as_ptr() as *const _),
                tw * 4,
                &src_props,
            )
            .expect("create source bitmap")
        };

        for rot in Rotation::ALL {
            let (dw, dh) = rot.desk_size_from_tex(tw, th);
            let blurred =
                bake_blurred_bitmap(&ctx, &src_bmp, tw, th, rot, dw, dh).expect("bake blur");
            let sz = unsafe { blurred.GetPixelSize() };
            assert_eq!(sz.width, ((dw + 3) / 4).max(1));
            assert_eq!(sz.height, ((dh + 3) / 4).max(1));
        }
    }

    #[test]
    fn accent_gradient_crosshair_peaks_at_intersection_and_fades_to_edges() {
        let accent = Rgba::new(0.60, 0.46, 0.96, 1.0);
        let ink = Rgba::new(0.96, 0.96, 0.97, 1.0);

        let mid_stops = build_crosshair_gradient_stops(960.0, 1920.0, 1.0, false, accent, ink);
        assert!(mid_stops.len() >= 5);
        for w in mid_stops.windows(2) {
            assert!(w[0].position < w[1].position, "stops must be strictly ascending");
        }
        assert!((mid_stops.first().unwrap().position - 0.0).abs() < 1e-4);
        assert!((mid_stops.last().unwrap().position - 1.0).abs() < 1e-4);
        let center_stop = mid_stops
            .iter()
            .find(|s| (s.position - 0.5).abs() < 0.01)
            .expect("center stop");
        assert!(
            center_stop.color.a > 0.90,
            "intersection peak alpha must be vivid: {}",
            center_stop.color.a
        );
        assert!(
            mid_stops.first().unwrap().color.a >= 0.38
                && mid_stops.last().unwrap().color.a >= 0.38
                && mid_stops.first().unwrap().color.a < center_stop.color.a,
            "edges must remain clearly visible while softer than center: first={} last={}",
            mid_stops.first().unwrap().color.a,
            mid_stops.last().unwrap().color.a
        );

        // Edge-clamped cursor near 0 still produces valid sorted stops.
        let edge_stops = build_crosshair_gradient_stops(4.0, 1920.0, 1.0, false, accent, ink);
        assert!(edge_stops.len() >= 3);
        for w in edge_stops.windows(2) {
            assert!(w[0].position < w[1].position);
        }
        assert!(edge_stops.first().unwrap().color.a > 0.85);
        assert!(edge_stops.last().unwrap().color.a >= 0.38);
    }

    #[test]
    fn gpu_accent_gradient_crosshair_renders_continuous_fade_without_gap() {
        use crate::native_gfx::device_pool::{acquire, GfxOwner};
        use crate::native_gfx::theme_bridge::NativePalette;
        use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        use windows::Win32::Graphics::Direct3D11::{
            D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE,
            D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
        };
        use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

        let _shared = pool_test_rwlock().read().unwrap_or_else(|e| e.into_inner());
        let (dev, _lease) = acquire(None, GfxOwner::Screenshots).expect("acquire D3D/D2D device");
        let ctx = dev.create_d2d_context().expect("create D2D context");
        let (w, h) = (960u32, 540u32);
        let (cx, cy) = (400.0f32, 270.0f32);

        let rgba = unsafe {
            let rt_desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut rt_opt = None;
            dev.d3d.CreateTexture2D(&rt_desc, None, Some(&mut rt_opt)).expect("rt");
            let rt = rt_opt.unwrap();
            let surf: IDXGISurface = rt.cast().expect("surf");
            let bmp_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let target = ctx.CreateBitmapFromDxgiSurface(&surf, Some(&bmp_props)).expect("target");
            ctx.SetTarget(&target);
            ctx.SetTransform(&Matrix3x2::identity());
            ctx.BeginDraw();

            // Left half dark Obsidian surface, right half bright light window to test dual contrast.
            let dark_b = ctx
                .CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.08, g: 0.08, b: 0.10, a: 1.0 }, None)
                .expect("dark");
            let light_b = ctx
                .CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.92, g: 0.93, b: 0.96, a: 1.0 }, None)
                .expect("light");
            ctx.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: 480.0, bottom: h as f32 }, &dark_b);
            ctx.FillRectangle(&D2D_RECT_F { left: 480.0, top: 0.0, right: w as f32, bottom: h as f32 }, &light_b);

            let mut pal = NativePalette::default();
            pal.accent = Rgba::new(0.604, 0.459, 0.961, 1.0); // #9a75f5
            let disp = sample_disp(1.0, 1.4);
            draw_accent_gradient_crosshair(&ctx, &disp, &pal, cx, cy, w as f32, h as f32)
                .expect("draw crosshair");
            ctx.EndDraw(None, None).expect("end draw");
            ctx.SetTarget(None);

            let stg_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..rt_desc
            };
            let mut stg_opt = None;
            dev.d3d.CreateTexture2D(&stg_desc, None, Some(&mut stg_opt)).expect("stg");
            let stg = stg_opt.unwrap();
            dev.ctx.CopyResource(&stg, &rt);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            dev.ctx.Map(&stg, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).expect("map");
            let mut out = vec![0u8; (w * h * 4) as usize];
            let base = mapped.pData as *const u8;
            for y in 0..h as usize {
                let row = std::slice::from_raw_parts(base.add(y * mapped.RowPitch as usize), (w * 4) as usize);
                for x in 0..w as usize {
                    let s = x * 4;
                    let d = (y * w as usize + x) * 4;
                    out[d] = row[s + 2];
                    out[d + 1] = row[s + 1];
                    out[d + 2] = row[s];
                    out[d + 3] = 255;
                }
            }
            dev.ctx.Unmap(&stg, 0);
            out
        };

        if let Ok(dump) = std::env::var("PRISMBAR_DUMP_CROSSHAIR_PNG") {
            let path = std::path::PathBuf::from(dump);
            let file = std::fs::File::create(&path).expect("create dump png");
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().expect("png hdr");
            writer.write_image_data(&rgba).expect("png data");
        }

        // Center pixel at (400, 270) MUST be vividly accent-colored (no gap!).
        let center_idx = ((cy as usize) * (w as usize) + (cx as usize)) * 4;
        let (cr, cg, cb) = (rgba[center_idx], rgba[center_idx + 1], rgba[center_idx + 2]);
        assert!(cb > 180 && cr > 130 && cb > cg, "intersection must glow with accent, got ({cr},{cg},{cb})");

        // Far edge pixel at (5, 270) must remain clearly legible against dark bg (20,20,25) while softer than center.
        let edge_idx = ((cy as usize) * (w as usize) + 5) * 4;
        let (er, eg, eb) = (rgba[edge_idx], rgba[edge_idx + 1], rgba[edge_idx + 2]);
        assert!(
            eb > 80 && eb < cb,
            "far edge must be clearly visible yet softer than intersection: edge=({er},{eg},{eb}), center=({cr},{cg},{cb})"
        );
    }
}
