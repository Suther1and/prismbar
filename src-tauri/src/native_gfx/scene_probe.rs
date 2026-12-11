//! Offscreen Direct2D overlay scene probe rendering to PNG (`png 0.17`, zero new crates)
//! for deterministic visual verification across DPI scales (`1.0 / 1.5 / 2.0`), Windows
//! Accessibility `TextScaleFactor` (`100 / 150 / 225%`), and PrismBar themes
//! (Blueprint §1.1, §2.6, §2.9, §3.3, §3.10).

use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use windows::core::Interface;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_COMBINE_MODE_EXCLUDE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_CENTER,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGISurface;

use super::device_pool::{acquire, GfxOwner};
use super::dwrite_fonts::{
    configure_format_alignment, load_bundled_fonts, measure_text_size, FontBank,
};
use super::theme_bridge::{current as current_palette, NativePalette, Rgba};
use super::GfxError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeScene {
    SnapHudLandscape,
    SnapPortraitTile,
    ShotIdlePill,
    ShotSelectionBadge,
}

impl ProbeScene {
    pub const ALL: [Self; 4] = [
        Self::SnapHudLandscape,
        Self::SnapPortraitTile,
        Self::ShotIdlePill,
        Self::ShotSelectionBadge,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::SnapHudLandscape => "snap-hud-landscape",
            Self::SnapPortraitTile => "snap-portrait-tile",
            Self::ShotIdlePill => "shot-idle-pill",
            Self::ShotSelectionBadge => "shot-selection-badge",
        }
    }

    pub const fn default_logical_size(self) -> (u32, u32) {
        match self {
            Self::SnapHudLandscape => (1280, 720),
            Self::SnapPortraitTile => (640, 1080),
            Self::ShotIdlePill => (1280, 720),
            Self::ShotSelectionBadge => (1280, 720),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProbeConfig {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub text_scale: f32,
    pub palette: NativePalette,
}

impl Default for ProbeConfig {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            scale: 1.0,
            text_scale: 1.0,
            palette: (*current_palette()).clone(),
        }
    }
}

impl ProbeConfig {
    pub fn for_scene(scene: ProbeScene, scale: f32, text_scale: f32, palette: NativePalette) -> Self {
        let (lw, lh) = scene.default_logical_size();
        let s = scale.clamp(0.75, 3.0);
        let ts = text_scale.clamp(1.0, 2.25);
        Self {
            width: ((lw as f32) * s).round().clamp(320.0, 3840.0) as u32,
            height: ((lh as f32) * s).round().clamp(240.0, 2560.0) as u32,
            scale: s,
            text_scale: ts,
            palette,
        }
    }

    fn chrome(&self, logical: f32) -> f32 {
        logical * self.scale
    }

    fn text(&self, logical: f32) -> f32 {
        logical * self.scale * self.text_scale
    }
}

/// Renders `scene` using default `ProbeConfig` (`1.0x` DPI, `100%` TextScale, current palette)
/// and writes a PNG to `out_path`.
pub fn render_probe_png(scene: ProbeScene, out_path: &Path) -> Result<(), GfxError> {
    let cfg = ProbeConfig::for_scene(scene, 1.0, 1.0, (*current_palette()).clone());
    render_probe_png_with_config(scene, &cfg, out_path)
}

/// Renders `scene` with explicit DPI scale, TextScaleFactor, dimensions, and `NativePalette`
/// via the real D3D11 + Direct2D + DirectWrite `FontBank` pipeline and writes a PNG to `out_path`.
pub fn render_probe_png_with_config(
    scene: ProbeScene,
    cfg: &ProbeConfig,
    out_path: &Path,
) -> Result<(), GfxError> {
    let rgba = render_probe_rgba(scene, cfg)?;
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| GfxError::Win32(format!("create_dir_all({}): {e}", parent.display())))?;
        }
    }
    write_rgba_png(out_path, cfg.width, cfg.height, &rgba)
}

/// Offscreen D2D render returning straight RGBA8 pixels (`width * height * 4` bytes).
pub fn render_probe_rgba(scene: ProbeScene, cfg: &ProbeConfig) -> Result<Vec<u8>, GfxError> {
    let width = cfg.width.max(64);
    let height = cfg.height.max(64);

    let (dev, _lease) = acquire(None, GfxOwner::WindowSnap)?;
    let d2d_ctx = dev.create_d2d_context()?;
    let fonts = load_bundled_fonts(&dev.dwrite)?;

    unsafe {
        let rt_desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut rt_tex_opt: Option<ID3D11Texture2D> = None;
        dev.d3d
            .CreateTexture2D(&rt_desc, None, Some(&mut rt_tex_opt))
            .map_err(|e| GfxError::from_win32("CreateTexture2D(offscreen RT)", e))?;
        let rt_tex = rt_tex_opt
            .ok_or_else(|| GfxError::Win32("CreateTexture2D returned null RT".into()))?;

        let surface: IDXGISurface = rt_tex
            .cast()
            .map_err(|e| GfxError::from_win32("ID3D11Texture2D::cast<IDXGISurface>", e))?;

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
        let target_bmp = d2d_ctx
            .CreateBitmapFromDxgiSurface(&surface, Some(&bmp_props))
            .map_err(|e| GfxError::from_win32("CreateBitmapFromDxgiSurface(probe)", e))?;

        d2d_ctx.SetTarget(&target_bmp);
        d2d_ctx.SetTransform(&Matrix3x2::identity());
        d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        d2d_ctx.BeginDraw();

        let draw_res = match scene {
            ProbeScene::SnapHudLandscape => draw_snap_hud_landscape(&d2d_ctx, &dev.d2d_factory, &dev.dwrite, &fonts, cfg),
            ProbeScene::SnapPortraitTile => draw_snap_portrait_tile(&d2d_ctx, &dev.dwrite, &fonts, cfg),
            ProbeScene::ShotIdlePill => draw_shot_idle_pill(&d2d_ctx, &dev.dwrite, &fonts, cfg),
            ProbeScene::ShotSelectionBadge => {
                draw_shot_selection_badge(&d2d_ctx, &dev.d2d_factory, &dev.dwrite, &fonts, cfg)
            }
        };

        let end_res = d2d_ctx
            .EndDraw(None, None)
            .map_err(|e| GfxError::from_win32("ID2D1DeviceContext::EndDraw(probe)", e));
        d2d_ctx.SetTarget(None);

        draw_res?;
        end_res?;

        // Read back RT texture into CPU-readable staging texture.
        let staging_desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut stg_opt: Option<ID3D11Texture2D> = None;
        dev.d3d
            .CreateTexture2D(&staging_desc, None, Some(&mut stg_opt))
            .map_err(|e| GfxError::from_win32("CreateTexture2D(staging)", e))?;
        let stg_tex = stg_opt
            .ok_or_else(|| GfxError::Win32("CreateTexture2D returned null staging".into()))?;

        dev.ctx.CopyResource(&stg_tex, &rt_tex);

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        dev.ctx
            .Map(&stg_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .map_err(|e| GfxError::from_win32("ID3D11DeviceContext::Map(staging)", e))?;

        let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
        let src_base = mapped.pData as *const u8;
        let row_pitch = mapped.RowPitch as usize;
        for y in 0..height as usize {
            let src_row = std::slice::from_raw_parts(src_base.add(y * row_pitch), width as usize * 4);
            let dst_row = &mut rgba[y * width as usize * 4..(y + 1) * width as usize * 4];
            for x in 0..width as usize {
                let i = x * 4;
                let b = src_row[i];
                let g = src_row[i + 1];
                let r = src_row[i + 2];
                let a = src_row[i + 3];
                // Un-premultiply for standard PNG RGBA output.
                if a == 255 || a == 0 {
                    dst_row[i] = r;
                    dst_row[i + 1] = g;
                    dst_row[i + 2] = b;
                    dst_row[i + 3] = a;
                } else {
                    let af = a as f32 / 255.0;
                    dst_row[i] = ((r as f32 / af).min(255.0)) as u8;
                    dst_row[i + 1] = ((g as f32 / af).min(255.0)) as u8;
                    dst_row[i + 2] = ((b as f32 / af).min(255.0)) as u8;
                    dst_row[i + 3] = a;
                }
            }
        }
        dev.ctx.Unmap(&stg_tex, 0);
        Ok(rgba)
    }
}

unsafe fn draw_simulated_desktop_backdrop(ctx: &ID2D1DeviceContext, cfg: &ProbeConfig) -> Result<(), GfxError> {
    let w = cfg.width as f32;
    let h = cfg.height as f32;

    // Quiet Obsidian architectural desktop backdrop so translucent glass overlays read cleanly.
    ctx.Clear(Some(&D2D1_COLOR_F {
        r: 0.055,
        g: 0.058,
        b: 0.072,
        a: 1.0,
    }));

    let card_brush = brush(ctx, Rgba::new(0.092, 0.096, 0.118, 1.0))?;
    let card_border = brush(ctx, Rgba::new(1.0, 1.0, 1.0, 0.06))?;
    let line_brush = brush(ctx, Rgba::new(1.0, 1.0, 1.0, 0.04))?;
    let bar_brush = brush(ctx, Rgba::new(0.075, 0.078, 0.095, 1.0))?;

    // Subtle background app window mockup
    let margin_x = w * 0.08;
    let margin_y = h * 0.12;
    let win_r = D2D1_ROUNDED_RECT {
        rect: rect_f(margin_x, margin_y, w - margin_x, h - margin_y * 1.1),
        radiusX: cfg.chrome(12.0),
        radiusY: cfg.chrome(12.0),
    };
    ctx.FillRoundedRectangle(&win_r, &card_brush);
    ctx.DrawRoundedRectangle(&win_r, &card_border, cfg.chrome(1.0).max(1.0), None);

    // Subtle content rows inside simulated background app
    let mut y = margin_y + cfg.chrome(48.0);
    let step = cfg.chrome(28.0);
    while y + cfg.chrome(12.0) < h - margin_y * 1.25 {
        let bar = D2D1_ROUNDED_RECT {
            rect: rect_f(
                margin_x + cfg.chrome(28.0),
                y,
                w - margin_x - cfg.chrome(28.0),
                y + cfg.chrome(10.0),
            ),
            radiusX: cfg.chrome(4.0),
            radiusY: cfg.chrome(4.0),
        };
        ctx.FillRoundedRectangle(&bar, &line_brush);
        y += step;
    }

    // Subtle bottom taskbar silhouette
    let tb_h = cfg.chrome(48.0);
    let tb = D2D1_ROUNDED_RECT {
        rect: rect_f(
            cfg.chrome(16.0),
            h - tb_h - cfg.chrome(8.0),
            w - cfg.chrome(16.0),
            h - cfg.chrome(8.0),
        ),
        radiusX: cfg.chrome(14.0),
        radiusY: cfg.chrome(14.0),
    };
    ctx.FillRoundedRectangle(&tb, &bar_brush);
    ctx.DrawRoundedRectangle(&tb, &card_border, cfg.chrome(1.0).max(1.0), None);
    Ok(())
}

unsafe fn draw_snap_hud_landscape(
    ctx: &ID2D1DeviceContext,
    _d2d_factory: &windows::Win32::Graphics::Direct2D::ID2D1Factory1,
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory5,
    fonts: &FontBank,
    cfg: &ProbeConfig,
) -> Result<(), GfxError> {
    draw_simulated_desktop_backdrop(ctx, cfg)?;
    let pal = &cfg.palette;
    let w = cfg.width as f32;
    let h = cfg.height as f32;

    // Preview snap target frame (centered landscape window)
    let frame_w = w * 0.68;
    let frame_h = h * 0.66;
    let frame_l = (w - frame_w) * 0.5;
    let frame_t = h * 0.21;
    let frame_rect = rect_f(frame_l, frame_t, frame_l + frame_w, frame_t + frame_h);
    draw_snap_frame_and_dims(ctx, dwrite, fonts, cfg, frame_rect, "2400 × 1210")?;

    // Top 3-segment Obsidian Layered Glass HUD pill (Blueprint §2.6: zero hint line, zero emoji)
    let labels = ["Мой вариант · Chrome", "Неполная высота", "Полная высота"];
    let selected_idx = 0usize;

    let ui_fmt = fonts.create_ui_format(dwrite, cfg.text(13.0), DWRITE_FONT_WEIGHT_MEDIUM)?;
    configure_format_alignment(
        &ui_fmt,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    )?;

    let pad_x = cfg.chrome(16.0);
    let inner_pad = cfg.chrome(4.0);
    let seg_gap = cfg.chrome(4.0);
    let min_seg_w = cfg.chrome(132.0);
    let mut max_text_h = 0.0f32;
    let mut seg_widths = [0.0f32; 3];
    for (i, label) in labels.iter().enumerate() {
        let (tw, th) = measure_text_size(dwrite, label, &ui_fmt)?;
        seg_widths[i] = (tw + pad_x * 2.0).max(min_seg_w);
        max_text_h = max_text_h.max(th);
    }

    let seg_h = (max_text_h + cfg.chrome(14.0)).max(cfg.chrome(36.0));
    let mut total_w = seg_widths.iter().sum::<f32>() + seg_gap * 2.0 + inner_pad * 2.0;
    let max_pill_w = (w - cfg.chrome(24.0)).max(cfg.chrome(240.0));
    if total_w > max_pill_w {
        let scale_down = (max_pill_w - seg_gap * 2.0 - inner_pad * 2.0) / seg_widths.iter().sum::<f32>();
        for sw in &mut seg_widths {
            *sw *= scale_down;
        }
        total_w = max_pill_w;
    }

    let pill_h = seg_h + inner_pad * 2.0;
    let pill_l = (w - total_w) * 0.5;
    let pill_t = cfg.chrome(16.0);
    let pill_rect = rect_f(pill_l, pill_t, pill_l + total_w, pill_t + pill_h);
    let pill_r = cfg.chrome(pal.radius_lg.max(12.0));

    // Soft layered elevation shadow (no glow slop)
    draw_soft_elevation_shadow(ctx, pill_rect, pill_r, cfg.scale)?;

    let pill_rr = D2D1_ROUNDED_RECT {
        rect: pill_rect,
        radiusX: pill_r,
        radiusY: pill_r,
    };
    let pill_bg = brush(ctx, pal.bg_elevated.with_alpha(0.94))?;
    let pill_border = brush(ctx, pal.border_hairline)?;
    ctx.FillRoundedRectangle(&pill_rr, &pill_bg);
    ctx.DrawRoundedRectangle(&pill_rr, &pill_border, cfg.chrome(1.0).max(1.0), None);

    let sel_bg = brush(ctx, pal.accent_btn)?;
    let sel_ink = brush(ctx, pal.ink_on_accent)?;
    let idle_ink = brush(ctx, pal.ink_primary)?;
    let seg_r = (pill_r - inner_pad).max(cfg.chrome(pal.radius_sm));

    let mut cur_x = pill_l + inner_pad;
    for (i, label) in labels.iter().enumerate() {
        let sw = seg_widths[i];
        let seg_rect = rect_f(cur_x, pill_t + inner_pad, cur_x + sw, pill_t + inner_pad + seg_h);
        if i == selected_idx {
            let rr = D2D1_ROUNDED_RECT {
                rect: seg_rect,
                radiusX: seg_r,
                radiusY: seg_r,
            };
            ctx.FillRoundedRectangle(&rr, &sel_bg);
        }
        let layout = fonts.create_layout(dwrite, label, &ui_fmt, sw, seg_h, false)?;
        let ink = if i == selected_idx { &sel_ink } else { &idle_ink };
        ctx.DrawTextLayout(
            D2D_POINT_2F {
                x: seg_rect.left,
                y: seg_rect.top,
            },
            &layout,
            ink,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
        cur_x += sw + seg_gap;
    }

    Ok(())
}

unsafe fn draw_snap_portrait_tile(
    ctx: &ID2D1DeviceContext,
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory5,
    fonts: &FontBank,
    cfg: &ProbeConfig,
) -> Result<(), GfxError> {
    draw_simulated_desktop_backdrop(ctx, cfg)?;
    let w = cfg.width as f32;
    let h = cfg.height as f32;
    let seam = cfg.chrome(2.0).clamp(1.0, 4.0);
    // Top exact portrait half tile (Blueprint §2.4 & §2.6 — no HUD pill on portrait tiles)
    let tile_rect = rect_f(seam, seam, w - seam, (h * 0.5) - seam);
    draw_snap_frame_and_dims(ctx, dwrite, fonts, cfg, tile_rect, "1440 × 1254")
}

unsafe fn draw_snap_frame_and_dims(
    ctx: &ID2D1DeviceContext,
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory5,
    fonts: &FontBank,
    cfg: &ProbeConfig,
    frame_rect: D2D_RECT_F,
    dims_text: &str,
) -> Result<(), GfxError> {
    let pal = &cfg.palette;
    let r = cfg.chrome(8.0);
    let outer_rr = D2D1_ROUNDED_RECT {
        rect: frame_rect,
        radiusX: r,
        radiusY: r,
    };
    let fill = brush(ctx, pal.accent.with_alpha(0.16))?;
    let inner_stroke = brush(ctx, pal.accent.with_alpha(0.90))?;
    let outer_stroke = brush(ctx, pal.border_strong)?;

    ctx.FillRoundedRectangle(&outer_rr, &fill);
    ctx.DrawRoundedRectangle(&outer_rr, &outer_stroke, cfg.chrome(1.0).max(1.0), None);

    let inset = cfg.chrome(1.5).max(1.5);
    let inner_rr = D2D1_ROUNDED_RECT {
        rect: rect_f(
            frame_rect.left + inset,
            frame_rect.top + inset,
            frame_rect.right - inset,
            frame_rect.bottom - inset,
        ),
        radiusX: (r - inset).max(2.0),
        radiusY: (r - inset).max(2.0),
    };
    ctx.DrawRoundedRectangle(&inner_rr, &inner_stroke, cfg.chrome(2.0).max(2.0), None);

    // Bottom-center tabular dims chip inside frame (Blueprint §2.6)
    let mono_fmt = fonts.create_mono_format(dwrite, cfg.text(12.0), DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
    configure_format_alignment(
        &mono_fmt,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    )?;
    let (tw, th) = measure_text_size(dwrite, dims_text, &mono_fmt)?;
    let chip_pad_x = cfg.chrome(12.0);
    let chip_pad_y = cfg.chrome(6.0);
    let chip_w = (tw + chip_pad_x * 2.0).min((frame_rect.right - frame_rect.left - cfg.chrome(16.0)).max(64.0));
    let chip_h = th + chip_pad_y * 2.0;
    let chip_l = (frame_rect.left + frame_rect.right - chip_w) * 0.5;
    let chip_b = frame_rect.bottom - cfg.chrome(14.0);
    let chip_rect = rect_f(chip_l, chip_b - chip_h, chip_l + chip_w, chip_b);

    draw_dims_chip(ctx, dwrite, fonts, &mono_fmt, cfg, chip_rect, dims_text)
}

unsafe fn draw_shot_idle_pill(
    ctx: &ID2D1DeviceContext,
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory5,
    fonts: &FontBank,
    cfg: &ProbeConfig,
) -> Result<(), GfxError> {
    draw_simulated_desktop_backdrop(ctx, cfg)?;
    let pal = &cfg.palette;
    let w = cfg.width as f32;
    let h = cfg.height as f32;

    // Light scrim + hovered window highlight
    let scrim_brush = brush(ctx, pal.scrim.with_alpha(0.32))?;
    ctx.FillRectangle(&rect_f(0.0, 0.0, w, h), &scrim_brush);

    let hover_rect = rect_f(w * 0.14, h * 0.22, w * 0.86, h * 0.80);
    let hover_fill = brush(ctx, pal.accent_soft)?;
    let hover_stroke = brush(ctx, pal.accent)?;
    ctx.FillRectangle(&hover_rect, &hover_fill);
    ctx.DrawRectangle(&hover_rect, &hover_stroke, cfg.chrome(1.5).max(1.5), None);

    // Optional crosshair at cursor position
    let cx = (w * 0.58).round() + 0.5;
    let cy = (h * 0.52).round() + 0.5;
    let cross_brush = brush(ctx, pal.ink_primary.with_alpha(0.28))?;
    ctx.DrawLine(
        D2D_POINT_2F { x: cx, y: 0.0 },
        D2D_POINT_2F { x: cx, y: h },
        &cross_brush,
        1.0,
        None,
    );
    ctx.DrawLine(
        D2D_POINT_2F { x: 0.0, y: cy },
        D2D_POINT_2F { x: w, y: cy },
        &cross_brush,
        1.0,
        None,
    );

    // Top idle pill on cursor monitor (Blueprint §3.3: Блоки, Весь экран, Закрыть — vector icons, zero emoji)
    let ui_fmt = fonts.create_ui_format(dwrite, cfg.text(12.5), DWRITE_FONT_WEIGHT_MEDIUM)?;
    configure_format_alignment(
        &ui_fmt,
        windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    )?;

    let items = [("Блоки", true), ("Весь экран", false), ("Закрыть", false)];
    let icon_sz = cfg.chrome(14.0) * cfg.text_scale.sqrt();
    let icon_gap = cfg.chrome(7.0);
    let item_pad_x = cfg.chrome(12.0);
    let inner_pad = cfg.chrome(5.0);
    let item_gap = cfg.chrome(4.0);

    let mut widths = [0.0f32; 3];
    let mut text_ws = [0.0f32; 3];
    let mut max_th = 0.0f32;
    for (i, (label, _)) in items.iter().enumerate() {
        let (tw, th) = measure_text_size(dwrite, label, &ui_fmt)?;
        text_ws[i] = tw;
        widths[i] = item_pad_x * 2.0 + icon_sz + icon_gap + tw;
        max_th = max_th.max(th);
    }

    let item_h = (max_th + cfg.chrome(12.0)).max(cfg.chrome(32.0));
    let pill_w = (widths.iter().sum::<f32>() + item_gap * 2.0 + inner_pad * 2.0)
        .min((w - cfg.chrome(24.0)).max(cfg.chrome(200.0)));
    let pill_h = item_h + inner_pad * 2.0;
    let pill_l = (w - pill_w) * 0.5;
    let pill_t = cfg.chrome(16.0);
    let pill_rect = rect_f(pill_l, pill_t, pill_l + pill_w, pill_t + pill_h);
    let pill_r = cfg.chrome(pal.radius_lg.max(12.0));

    draw_soft_elevation_shadow(ctx, pill_rect, pill_r, cfg.scale)?;

    let pill_rr = D2D1_ROUNDED_RECT {
        rect: pill_rect,
        radiusX: pill_r,
        radiusY: pill_r,
    };
    let pill_bg = brush(ctx, pal.bg_elevated.with_alpha(0.94))?;
    let pill_border = brush(ctx, pal.border_hairline)?;
    ctx.FillRoundedRectangle(&pill_rr, &pill_bg);
    ctx.DrawRoundedRectangle(&pill_rr, &pill_border, cfg.chrome(1.0).max(1.0), None);

    let active_bg = brush(ctx, pal.accent_btn)?;
    let active_ink = brush(ctx, pal.ink_on_accent)?;
    let idle_ink = brush(ctx, pal.ink_primary)?;
    let item_r = (pill_r - inner_pad).max(cfg.chrome(pal.radius_sm));

    let mut x = pill_l + inner_pad;
    for (i, (label, active)) in items.iter().enumerate() {
        let iw = widths[i];
        let ir = rect_f(x, pill_t + inner_pad, x + iw, pill_t + inner_pad + item_h);
        if *active {
            let rr = D2D1_ROUNDED_RECT {
                rect: ir,
                radiusX: item_r,
                radiusY: item_r,
            };
            ctx.FillRoundedRectangle(&rr, &active_bg);
        }
        let ink = if *active { &active_ink } else { &idle_ink };
        let icon_x = ir.left + item_pad_x;
        let icon_y = ir.top + (item_h - icon_sz) * 0.5;
        draw_pill_vector_icon(ctx, i, icon_x, icon_y, icon_sz, cfg.scale, ink);

        let text_x = icon_x + icon_sz + icon_gap;
        let avail_w = (text_ws[i] + cfg.chrome(2.0)).max(1.0);
        let layout = fonts.create_layout(dwrite, label, &ui_fmt, avail_w, item_h, false)?;
        ctx.DrawTextLayout(
            D2D_POINT_2F { x: text_x, y: ir.top },
            &layout,
            ink,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
        );
        x += iw + item_gap;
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
    ink: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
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

unsafe fn draw_shot_selection_badge(
    ctx: &ID2D1DeviceContext,
    d2d_factory: &windows::Win32::Graphics::Direct2D::ID2D1Factory1,
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory5,
    fonts: &FontBank,
    cfg: &ProbeConfig,
) -> Result<(), GfxError> {
    draw_simulated_desktop_backdrop(ctx, cfg)?;
    let pal = &cfg.palette;
    let w = cfg.width as f32;
    let h = cfg.height as f32;

    let sel = rect_f(
        (w * 0.20).round(),
        (h * 0.22).round(),
        (w * 0.76).round(),
        (h * 0.74).round(),
    );

    // Scrim with exact rectangular cutout via D2D CombineWithGeometry(EXCLUDE) (Blueprint §3.3)
    let full_geo = d2d_factory
        .CreateRectangleGeometry(&rect_f(0.0, 0.0, w, h))
        .map_err(|e| GfxError::from_win32("CreateRectangleGeometry(full)", e))?;
    let cut_geo = d2d_factory
        .CreateRectangleGeometry(&sel)
        .map_err(|e| GfxError::from_win32("CreateRectangleGeometry(cutout)", e))?;
    let path_geo = d2d_factory
        .CreatePathGeometry()
        .map_err(|e| GfxError::from_win32("CreatePathGeometry(scrim)", e))?;
    let sink = path_geo
        .Open()
        .map_err(|e| GfxError::from_win32("ID2D1PathGeometry::Open", e))?;
    full_geo
        .CombineWithGeometry(&cut_geo, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)
        .map_err(|e| GfxError::from_win32("CombineWithGeometry(EXCLUDE)", e))?;
    sink.Close()
        .map_err(|e| GfxError::from_win32("ID2D1GeometrySink::Close", e))?;

    let scrim_brush = brush(ctx, pal.scrim)?;
    ctx.FillGeometry(&path_geo, &scrim_brush, None);

    // 1 device-px crisp selection outline
    let border_brush = brush(ctx, pal.ink_primary)?;
    let crisp_sel = rect_f(sel.left - 0.5, sel.top - 0.5, sel.right + 0.5, sel.bottom + 0.5);
    ctx.DrawRectangle(&crisp_sel, &border_brush, 1.0, None);

    // 8 selection handles (6 logical px)
    let hs = cfg.chrome(6.0);
    let half = hs * 0.5;
    let handle_fill = brush(ctx, pal.ink_primary)?;
    let handle_stroke = brush(ctx, pal.bg_elevated.with_alpha(0.95))?;
    let mx = (sel.left + sel.right) * 0.5;
    let my = (sel.top + sel.bottom) * 0.5;
    let handle_pts = [
        (sel.left, sel.top),
        (mx, sel.top),
        (sel.right, sel.top),
        (sel.right, my),
        (sel.right, sel.bottom),
        (mx, sel.bottom),
        (sel.left, sel.bottom),
        (sel.left, my),
    ];
    for (hx, hy) in handle_pts {
        let hr = D2D1_ROUNDED_RECT {
            rect: rect_f(hx - half, hy - half, hx + half, hy + half),
            radiusX: cfg.chrome(1.5),
            radiusY: cfg.chrome(1.5),
        };
        ctx.FillRoundedRectangle(&hr, &handle_fill);
        ctx.DrawRoundedRectangle(&hr, &handle_stroke, 1.0, None);
    }

    // Outside size badge («1280 × 720», JetBrains Mono tabular, radius_sm, clamped to viewport)
    let badge_text = "1280 × 720";
    let mono_fmt = fonts.create_mono_format(dwrite, cfg.text(12.0), DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
    configure_format_alignment(
        &mono_fmt,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    )?;
    let (tw, th) = measure_text_size(dwrite, badge_text, &mono_fmt)?;
    let pad_x = cfg.chrome(10.0);
    let pad_y = cfg.chrome(5.0);
    let bw = tw + pad_x * 2.0;
    let bh = th + pad_y * 2.0;
    let gap = cfg.chrome(8.0);
    let margin = cfg.chrome(8.0);

    let bx = sel.left.clamp(margin, (w - bw - margin).max(margin));
    let by = if sel.top - gap - bh >= margin {
        sel.top - gap - bh
    } else {
        (sel.top + gap).min((h - bh - margin).max(margin))
    };
    let badge_rect = rect_f(bx, by, bx + bw, by + bh);
    draw_dims_chip(ctx, dwrite, fonts, &mono_fmt, cfg, badge_rect, badge_text)
}

unsafe fn draw_dims_chip(
    ctx: &ID2D1DeviceContext,
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory5,
    fonts: &FontBank,
    mono_fmt: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    cfg: &ProbeConfig,
    rect: D2D_RECT_F,
    text: &str,
) -> Result<(), GfxError> {
    let pal = &cfg.palette;
    let r = cfg.chrome(pal.radius_sm.max(6.0));
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: r,
        radiusY: r,
    };
    let bg = brush(ctx, pal.bg_elevated.with_alpha(0.92))?;
    let border = brush(ctx, pal.border_hairline)?;
    let ink = brush(ctx, pal.ink_primary)?;
    ctx.FillRoundedRectangle(&rr, &bg);
    ctx.DrawRoundedRectangle(&rr, &border, cfg.chrome(1.0).max(1.0), None);

    let layout = fonts.create_layout(
        dwrite,
        text,
        mono_fmt,
        (rect.right - rect.left).max(1.0),
        (rect.bottom - rect.top).max(1.0),
        true,
    )?;
    ctx.DrawTextLayout(
        D2D_POINT_2F {
            x: rect.left,
            y: rect.top,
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
    let rings = [(6.0 * scale, 0.10f32), (3.0 * scale, 0.18f32)];
    for (spread, alpha) in rings {
        let sh = D2D1_ROUNDED_RECT {
            rect: rect_f(
                rect.left - spread * 0.5,
                rect.top + spread * 0.35,
                rect.right + spread * 0.5,
                rect.bottom + spread,
            ),
            radiusX: radius + spread * 0.4,
            radiusY: radius + spread * 0.4,
        };
        let b = brush(ctx, Rgba::new(0.0, 0.0, 0.0, alpha))?;
        ctx.FillRoundedRectangle(&sh, &b);
    }
    Ok(())
}

unsafe fn brush(
    ctx: &ID2D1DeviceContext,
    color: Rgba,
) -> Result<windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush, GfxError> {
    ctx.CreateSolidColorBrush(&color.to_d2d(), None)
        .map_err(|e| GfxError::from_win32("CreateSolidColorBrush", e))
}

const fn rect_f(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

fn write_rgba_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), GfxError> {
    let file = File::create(path)
        .map_err(|e| GfxError::Win32(format!("File::create({}): {e}", path.display())))?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| GfxError::Win32(format!("png::write_header: {e}")))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| GfxError::Win32(format!("png::write_image_data: {e}")))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_four_scenes_including_text_scale_225_to_valid_png() {
        let _shared = crate::native_gfx::device_pool::pool_test_rwlock()
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join("prismbar_scene_probe_unit_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir temp");

        for scene in ProbeScene::ALL {
            let out = dir.join(format!("{}.png", scene.slug()));
            let cfg = ProbeConfig::for_scene(scene, 1.0, 2.25, NativePalette::default());
            render_probe_png_with_config(scene, &cfg, &out)
                .unwrap_or_else(|e| panic!("render {scene:?} failed: {e}"));
            let bytes = std::fs::read(&out).expect("read png");
            assert!(bytes.len() > 2048, "PNG unexpectedly small for {scene:?}");
            assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n", "invalid PNG header");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
