//! Selected-region GPU readback (`CopySubresourceRegion`), CPU un-rotation, multi-monitor
//! stitching, and lazy single-monitor BGRA readback for smart block detection
//! (Blueprint §3.1, §3.2, §3.3, D5).
//!
//! Only the user's selected rectangle is ever copied out of VRAM via a small staging texture
//! matching `display_map::desk_rect_to_tex(rot, local, tex_w, tex_h)` — full-desktop CPU
//! readback never runs on the capture hot path.

use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

use crate::coordinator::PixelRect;
use crate::native_gfx::display_map::{
    desk_rect_to_tex, unrotate_coord, unrotate_subrect_coord, Rotation,
};
use crate::screenshotter::blocks::Frame as BlocksFrame;
use crate::screenshotter::gpucap::{CapturedDesktop, CapturedOutput};
use crate::screenshotter::winlist::WindowCaptureShape;

/// Contiguous top-down straight RGBA8 crop stitched across one or more monitors.
#[derive(Debug, Clone)]
pub struct CroppedShot {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub origin_desk_rect: PixelRect,
    pub monitor_scale: f32,
}

/// Alias matching Blueprint §3.1 / W2 specification wording.
pub type CapturedCrop = CroppedShot;

/// Pure CPU view of one monitor's cropped scan-out BGRA staging region ready for un-rotation
/// and stitching into the final RGBA crop.
#[derive(Debug, Clone, Copy)]
pub struct RawOutputSlice<'a> {
    pub desk_rect: PixelRect,
    pub rotation: Rotation,
    pub tex_width: u32,
    pub tex_height: u32,
    pub tex_subrect: PixelRect,
    pub bgra_subrect: &'a [u8],
    pub row_pitch: usize,
}

#[inline]
pub fn intersect_rect(a: PixelRect, b: PixelRect) -> Option<PixelRect> {
    let left = a.left.max(b.left);
    let top = a.top.max(b.top);
    let right = a.right.min(b.right);
    let bottom = a.bottom.min(b.bottom);
    if right > left && bottom > top {
        Some(PixelRect::new(left, top, right, bottom))
    } else {
        None
    }
}

/// Pure CPU multi-monitor rotated crop stitcher: un-rotates each monitor's scan-out BGRA slice
/// using `display_map::unrotate_subrect_coord`, swizzles BGRA -> RGBA with opaque alpha (`255`),
/// and writes into one contiguous desktop-space `CroppedShot`.
pub fn stitch_rotated_slices(
    selection: PixelRect,
    slices: &[RawOutputSlice<'_>],
    monitor_scale: f32,
) -> Result<CroppedShot, String> {
    let sel_w = selection.width();
    let sel_h = selection.height();
    if sel_w <= 0 || sel_h <= 0 {
        return Err(format!("Пустая область выделения: {sel_w}×{sel_h}"));
    }

    let out_w = sel_w as usize;
    let out_h = sel_h as usize;
    let total_bytes = out_w
        .checked_mul(out_h)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Переполнение размера выделенной области".to_string())?;

    // Initialize with opaque black so any dead-space corner between L-shaped monitors is clean.
    let mut rgba = vec![0u8; total_bytes];
    for px in rgba.chunks_exact_mut(4) {
        px[3] = 255;
    }

    let out_stride = out_w * 4;
    let mut covered_any = false;

    for slice in slices {
        let Some(inter) = intersect_rect(selection, slice.desk_rect) else {
            continue;
        };

        // Intersection in monitor-local desktop coordinates `[0..desk_w] × [0..desk_h]`.
        let local = PixelRect::new(
            inter.left - slice.desk_rect.left,
            inter.top - slice.desk_rect.top,
            inter.right - slice.desk_rect.left,
            inter.bottom - slice.desk_rect.top,
        );
        let inter_w = local.width() as usize;
        let inter_h = local.height() as usize;
        if inter_w == 0 || inter_h == 0 {
            continue;
        }

        let dst_x0 = (inter.left - selection.left) as usize;
        let dst_y0 = (inter.top - selection.top) as usize;
        let sub_w = slice.tex_subrect.width() as usize;
        let sub_h = slice.tex_subrect.height() as usize;
        if sub_w == 0 || sub_h == 0 || slice.row_pitch < sub_w * 4 {
            return Err("Некорректный размер или шаг строки текстуры при чтении".to_string());
        }
        let min_needed = (sub_h - 1) * slice.row_pitch + sub_w * 4;
        if slice.bgra_subrect.len() < min_needed {
            return Err(format!(
                "Буфер чтения текстуры меньше ожидаемого ({} < {min_needed})",
                slice.bgra_subrect.len()
            ));
        }

        if slice.rotation == Rotation::Deg0
            && slice.tex_subrect.left == local.left
            && slice.tex_subrect.top == local.top
            && sub_w == inter_w
            && sub_h == inter_h
        {
            // Fast scanline path for non-rotated monitors.
            for row in 0..inter_h {
                let src_row =
                    &slice.bgra_subrect[row * slice.row_pitch..row * slice.row_pitch + inter_w * 4];
                let dst_off = (dst_y0 + row) * out_stride + dst_x0 * 4;
                let dst_row = &mut rgba[dst_off..dst_off + inter_w * 4];
                for (s, d) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
                    d[0] = s[2]; // R
                    d[1] = s[1]; // G
                    d[2] = s[0]; // B
                    d[3] = 255; // opaque desktop pixel
                }
            }
        } else {
            // Cache-friendly 32×32 tiled un-rotation matching display_map::tex_to_desk_matrix.
            const TILE: usize = 32;
            for by in (0..inter_h).step_by(TILE) {
                let y_end = (by + TILE).min(inter_h);
                for bx in (0..inter_w).step_by(TILE) {
                    let x_end = (bx + TILE).min(inter_w);
                    for dy in by..y_end {
                        let dst_row_off = (dst_y0 + dy) * out_stride + dst_x0 * 4;
                        for dx in bx..x_end {
                            let (sx, sy) = unrotate_subrect_coord(
                                slice.rotation,
                                dx as u32,
                                dy as u32,
                                local,
                                slice.tex_subrect,
                                slice.tex_width,
                                slice.tex_height,
                            );
                            let s_off = (sy as usize) * slice.row_pitch + (sx as usize) * 4;
                            let d_off = dst_row_off + dx * 4;
                            rgba[d_off] = slice.bgra_subrect[s_off + 2]; // R
                            rgba[d_off + 1] = slice.bgra_subrect[s_off + 1]; // G
                            rgba[d_off + 2] = slice.bgra_subrect[s_off]; // B
                            rgba[d_off + 3] = 255;
                        }
                    }
                }
            }
        }
        covered_any = true;
    }

    if !covered_any {
        return Err("Выделенная область не пересекается ни с одним монитором".to_string());
    }

    Ok(CroppedShot {
        width: sel_w as u32,
        height: sel_h as u32,
        rgba,
        origin_desk_rect: selection,
        monitor_scale: if monitor_scale.is_finite() && monitor_scale > 0.0 {
            monitor_scale
        } else {
            1.0
        },
    })
}

/// Pure CPU helper converting a full scan-out monitor BGRA texture into a desktop-oriented
/// top-down BGRA `blocks::Frame` (for lazy `Shift` / «Блоки» detection).
pub fn unrotate_bgra_full(
    tex_bgra: &[u8],
    row_pitch: usize,
    tex_w: u32,
    tex_h: u32,
    rot: Rotation,
) -> Result<BlocksFrame, String> {
    if tex_w == 0 || tex_h == 0 {
        return Err("Пустая текстура монитора".to_string());
    }
    let min_needed = ((tex_h as usize) - 1)
        .checked_mul(row_pitch)
        .and_then(|n| n.checked_add((tex_w as usize) * 4))
        .ok_or_else(|| "Переполнение размера текстуры".to_string())?;
    if row_pitch < (tex_w as usize) * 4 || tex_bgra.len() < min_needed {
        return Err("Некорректный буфер текстуры для чтения монитора".to_string());
    }

    let (dw, dh) = rot.desk_size_from_tex(tex_w, tex_h);
    let dw_u = dw as usize;
    let dh_u = dh as usize;
    let mut out = vec![0u8; dw_u * dh_u * 4];
    let dst_stride = dw_u * 4;

    if rot == Rotation::Deg0 {
        for y in 0..dh_u {
            let src = &tex_bgra[y * row_pitch..y * row_pitch + dst_stride];
            let dst = &mut out[y * dst_stride..(y + 1) * dst_stride];
            dst.copy_from_slice(src);
            for px in dst.chunks_exact_mut(4) {
                px[3] = 255;
            }
        }
    } else {
        const TILE: usize = 32;
        for by in (0..dh_u).step_by(TILE) {
            let y_end = (by + TILE).min(dh_u);
            for bx in (0..dw_u).step_by(TILE) {
                let x_end = (bx + TILE).min(dw_u);
                for y in by..y_end {
                    let row_off = y * dst_stride;
                    for x in bx..x_end {
                        let (sx, sy) = unrotate_coord(rot, x as u32, y as u32, tex_w, tex_h);
                        let s_off = (sy as usize) * row_pitch + (sx as usize) * 4;
                        let d_off = row_off + x * 4;
                        out[d_off] = tex_bgra[s_off];
                        out[d_off + 1] = tex_bgra[s_off + 1];
                        out[d_off + 2] = tex_bgra[s_off + 2];
                        out[d_off + 3] = 255;
                    }
                }
            }
        }
    }

    Ok(BlocksFrame::new(dw, dh, out))
}

unsafe fn readback_texture_subrect(
    output: &CapturedOutput,
    tex_sub: PixelRect,
) -> Result<(Vec<u8>, usize), String> {
    let sw = tex_sub.width() as u32;
    let sh = tex_sub.height() as u32;
    if sw == 0 || sh == 0 {
        return Err("Пустая под-область текстуры".to_string());
    }

    let td = D3D11_TEXTURE2D_DESC {
        Width: sw,
        Height: sh,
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

    let mut staging_opt: Option<ID3D11Texture2D> = None;
    output
        .device
        .d3d
        .CreateTexture2D(&td, None, Some(&mut staging_opt))
        .map_err(|e| format!("CreateTexture2D(crop staging) не удался: {e}"))?;
    let staging = staging_opt
        .ok_or_else(|| "CreateTexture2D(crop staging) вернул null".to_string())?;

    let src_box = D3D11_BOX {
        left: tex_sub.left as u32,
        top: tex_sub.top as u32,
        front: 0,
        right: tex_sub.right as u32,
        bottom: tex_sub.bottom as u32,
        back: 1,
    };
    output.device.ctx.CopySubresourceRegion(
        &staging,
        0,
        0,
        0,
        0,
        &output.texture,
        0,
        Some(&src_box),
    );

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    output
        .device
        .ctx
        .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        .map_err(|e| format!("Map(crop staging) не удался: {e}"))?;

    let pitch = mapped.RowPitch as usize;
    let tight_pitch = (sw as usize) * 4;
    let mut buf = vec![0u8; tight_pitch * (sh as usize)];
    let src_base = mapped.pData as *const u8;
    for row in 0..sh as usize {
        let src = std::slice::from_raw_parts(src_base.add(row * pitch), tight_pitch);
        buf[row * tight_pitch..(row + 1) * tight_pitch].copy_from_slice(src);
    }

    output.device.ctx.Unmap(&staging, 0);
    Ok((buf, tight_pitch))
}

/// Reads back ONLY the selected desktop rectangle across intersecting monitor GPU textures,
/// un-rotates each slice, swizzles BGRA -> RGBA, and stitches into one contiguous `CroppedShot`.
pub fn crop_desktop_selection(
    desktop: &CapturedDesktop,
    selection: PixelRect,
) -> Result<CroppedShot, String> {
    let clamped = intersect_rect(selection, desktop.virtual_bounds)
        .ok_or_else(|| "Выделение находится вне границ рабочего стола".to_string())?;

    let cx = clamped.left + clamped.width() / 2;
    let cy = clamped.top + clamped.height() / 2;
    let monitor_scale = desktop
        .output_at_point(cx, cy)
        .or_else(|| {
            desktop
                .outputs
                .iter()
                .find(|o| intersect_rect(clamped, o.desk_rect).is_some())
        })
        .map(|o| o.display.scale)
        .unwrap_or(1.0);

    // Read back only intersecting sub-regions from GPU staging textures.
    struct OwnedSlice {
        desk_rect: PixelRect,
        rotation: Rotation,
        tex_width: u32,
        tex_height: u32,
        tex_subrect: PixelRect,
        bgra: Vec<u8>,
        row_pitch: usize,
    }

    let mut owned = Vec::new();
    for out in &desktop.outputs {
        let Some(inter) = intersect_rect(clamped, out.desk_rect) else {
            continue;
        };
        let local = PixelRect::new(
            inter.left - out.desk_rect.left,
            inter.top - out.desk_rect.top,
            inter.right - out.desk_rect.left,
            inter.bottom - out.desk_rect.top,
        );
        let tex_sub = desk_rect_to_tex(out.rotation, local, out.tex_width, out.tex_height);
        let (bgra, row_pitch) = unsafe { readback_texture_subrect(out, tex_sub)? };
        owned.push(OwnedSlice {
            desk_rect: out.desk_rect,
            rotation: out.rotation,
            tex_width: out.tex_width,
            tex_height: out.tex_height,
            tex_subrect: tex_sub,
            bgra,
            row_pitch,
        });
    }

    let views: Vec<RawOutputSlice<'_>> = owned
        .iter()
        .map(|s| RawOutputSlice {
            desk_rect: s.desk_rect,
            rotation: s.rotation,
            tex_width: s.tex_width,
            tex_height: s.tex_height,
            tex_subrect: s.tex_subrect,
            bgra_subrect: &s.bgra,
            row_pitch: s.row_pitch,
        })
        .collect();

    stitch_rotated_slices(clamped, &views, monitor_scale)
}

/// Applies a window's visible capture shape (`RoundedRect` subpixel SDF anti-aliased alpha mask
/// strictly inside the 4 `r×r` corner squares, or exact `HRGN` rectangle mask) in-place onto
/// `crop.rgba` (straight alpha). Returns `true` if any pixel alpha was modified.
pub fn apply_window_capture_shape(crop: &mut CroppedShot, shape: &WindowCaptureShape) -> bool {
    let w = crop.width as usize;
    let h = crop.height as usize;
    if w == 0 || h == 0 || crop.rgba.len() != w * h * 4 {
        return false;
    }

    match shape {
        WindowCaptureShape::RoundedRect { radii_px } => {
            let max_r = (w.min(h) as f32) * 0.5;
            let [r_tl, r_tr, r_br, r_bl] = radii_px.map(|r| {
                if r.is_finite() && r >= 0.5 {
                    r.min(max_r)
                } else {
                    0.0
                }
            });
            if r_tl < 0.5 && r_tr < 0.5 && r_br < 0.5 && r_bl < 0.5 {
                return false;
            }

            let mut modified = false;
            let mut apply_corner = |x0: usize,
                                    x1: usize,
                                    y0: usize,
                                    y1: usize,
                                    cx: f32,
                                    cy: f32,
                                    r: f32,
                                    sign_x: f32,
                                    sign_y: f32| {
                if r < 0.5 {
                    return;
                }
                for y in y0..y1 {
                    let py = y as f32 + 0.5;
                    let dy = (py - cy) * sign_y;
                    if dy <= 0.0 {
                        continue;
                    }
                    let row_off = y * w * 4;
                    for x in x0..x1 {
                        let px = x as f32 + 0.5;
                        let dx = (px - cx) * sign_x;
                        if dx <= 0.0 {
                            continue;
                        }
                        let dist = (dx * dx + dy * dy).sqrt() - r;
                        if dist <= -0.5 {
                            continue;
                        }
                        let off = row_off + x * 4;
                        if dist >= 0.5 {
                            crop.rgba[off] = 0;
                            crop.rgba[off + 1] = 0;
                            crop.rgba[off + 2] = 0;
                            crop.rgba[off + 3] = 0;
                            modified = true;
                        } else {
                            let cov = (0.5 - dist).clamp(0.0, 1.0);
                            let a = ((crop.rgba[off + 3] as f32) * cov).round() as u8;
                            if a == 0 {
                                crop.rgba[off] = 0;
                                crop.rgba[off + 1] = 0;
                                crop.rgba[off + 2] = 0;
                            }
                            crop.rgba[off + 3] = a;
                            modified = true;
                        }
                    }
                }
            };

            let wf = w as f32;
            let hf = h as f32;

            // Top-left (arc center at (r_tl, r_tl), outside toward -x, -y)
            let n_tl = (r_tl.ceil() as usize + 1).min(w).min(h);
            apply_corner(0, n_tl, 0, n_tl, r_tl, r_tl, r_tl, -1.0, -1.0);

            // Top-right (arc center at (wf - r_tr, r_tr), outside toward +x, -y)
            let n_tr = (r_tr.ceil() as usize + 1).min(w).min(h);
            apply_corner(
                w.saturating_sub(n_tr),
                w,
                0,
                n_tr,
                wf - r_tr,
                r_tr,
                r_tr,
                1.0,
                -1.0,
            );

            // Bottom-right (arc center at (wf - r_br, hf - r_br), outside toward +x, +y)
            let n_br = (r_br.ceil() as usize + 1).min(w).min(h);
            apply_corner(
                w.saturating_sub(n_br),
                w,
                h.saturating_sub(n_br),
                h,
                wf - r_br,
                hf - r_br,
                r_br,
                1.0,
                1.0,
            );

            // Bottom-left (arc center at (r_bl, hf - r_bl), outside toward -x, +y)
            let n_bl = (r_bl.ceil() as usize + 1).min(w).min(h);
            apply_corner(
                0,
                n_bl,
                h.saturating_sub(n_bl),
                h,
                r_bl,
                hf - r_bl,
                r_bl,
                -1.0,
                1.0,
            );

            modified
        }
        WindowCaptureShape::Region { rects } => {
            if rects.is_empty() {
                return false;
            }
            let ox = crop.origin_desk_rect.left;
            let oy = crop.origin_desk_rect.top;
            let mut inside = vec![false; w * h];
            for rc in rects {
                let x0 = (rc.left - ox).clamp(0, w as i32) as usize;
                let y0 = (rc.top - oy).clamp(0, h as i32) as usize;
                let x1 = (rc.right - ox).clamp(0, w as i32) as usize;
                let y1 = (rc.bottom - oy).clamp(0, h as i32) as usize;
                if x1 > x0 && y1 > y0 {
                    for y in y0..y1 {
                        let row = &mut inside[y * w + x0..y * w + x1];
                        row.fill(true);
                    }
                }
            }
            let mut modified = false;
            for (idx, keep) in inside.into_iter().enumerate() {
                if !keep {
                    let off = idx * 4;
                    crop.rgba[off] = 0;
                    crop.rgba[off + 1] = 0;
                    crop.rgba[off + 2] = 0;
                    crop.rgba[off + 3] = 0;
                    modified = true;
                }
            }
            modified
        }
    }
}

/// Lazily reads back a single monitor's frozen GPU texture into a desktop-oriented BGRA
/// `blocks::Frame` (called ONLY when `Shift` / «Блоки» is activated, and cached per session).
pub fn readback_monitor_bgra(output: &CapturedOutput) -> Result<BlocksFrame, String> {
    let full = PixelRect::new(0, 0, output.tex_width as i32, output.tex_height as i32);
    let (bgra, row_pitch) = unsafe { readback_texture_subrect(output, full)? };
    unrotate_bgra_full(
        &bgra,
        row_pitch,
        output.tex_width,
        output.tex_height,
        output.rotation,
    )
}

/// Legacy single-arg convenience helper kept for W0 stub compatibility; callers with an active
/// capture should use [`crop_desktop_selection`].
pub fn crop_selection(_selection: PixelRect) -> Result<CroppedShot, String> {
    Err("Для вырезания области требуется активный CapturedDesktop (используйте crop_desktop_selection)".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_gfx::display_map::rotate_coord_to_desk;

    /// Builds a synthetic scan-out BGRA texture of size `(tex_w, tex_h)` with arbitrary padded
    /// `row_pitch` where each scan-out pixel `(tx, ty)` encodes its DESKTOP coordinate `(dx, dy)`
    /// plus `tag` in `[B, G, R, A] = [tag, dy as u8, dx as u8, 0]` (alpha deliberately 0 to test
    /// alpha=255 fill and BGRA->RGBA swizzle!).
    fn make_tagged_scanout_texture(
        rot: Rotation,
        tex_w: u32,
        tex_h: u32,
        row_pitch: usize,
        tag: u8,
    ) -> Vec<u8> {
        let mut buf = vec![0xAAu8; row_pitch * tex_h as usize];
        for ty in 0..tex_h {
            for tx in 0..tex_w {
                let (dx, dy) = rotate_coord_to_desk(rot, tx, ty, tex_w, tex_h);
                let off = (ty as usize) * row_pitch + (tx as usize) * 4;
                buf[off] = tag; // B
                buf[off + 1] = (dy & 0xFF) as u8; // G
                buf[off + 2] = (dx & 0xFF) as u8; // R
                buf[off + 3] = 0; // A (intentional 0 -> must become 255)
            }
        }
        buf
    }

    /// Extracts a sub-rect `(tex_sub)` from a full scan-out texture with custom output row_pitch.
    fn extract_subrect(
        full: &[u8],
        full_pitch: usize,
        tex_sub: PixelRect,
        sub_pitch: usize,
    ) -> Vec<u8> {
        let sw = tex_sub.width() as usize;
        let sh = tex_sub.height() as usize;
        let mut out = vec![0x55u8; sub_pitch * sh];
        for row in 0..sh {
            let s = (tex_sub.top as usize + row) * full_pitch + (tex_sub.left as usize) * 4;
            let d = row * sub_pitch;
            out[d..d + sw * 4].copy_from_slice(&full[s..s + sw * 4]);
        }
        out
    }

    #[test]
    fn single_monitor_all_four_rotations_exact_pixel_and_swizzle() {
        // Odd prime texture dimensions catch every off-by-one bug!
        let (tex_w, tex_h) = (97u32, 61u32);
        let full_pitch = (tex_w as usize) * 4 + 32; // misaligned padding like D3D11 256B pitch

        for rot in Rotation::ALL {
            let (dw, dh) = rot.desk_size_from_tex(tex_w, tex_h);
            let desk = PixelRect::new(0, 0, dw as i32, dh as i32);
            let full_tex = make_tagged_scanout_texture(rot, tex_w, tex_h, full_pitch, 0x3C);

            let sel = PixelRect::new(7, 11, dw as i32 - 5, dh as i32 - 9);
            let tex_sub = desk_rect_to_tex(rot, sel, tex_w, tex_h);
            let sub_pitch = (tex_sub.width() as usize) * 4 + 16;
            let sub_buf = extract_subrect(&full_tex, full_pitch, tex_sub, sub_pitch);

            let slice = RawOutputSlice {
                desk_rect: desk,
                rotation: rot,
                tex_width: tex_w,
                tex_height: tex_h,
                tex_subrect: tex_sub,
                bgra_subrect: &sub_buf,
                row_pitch: sub_pitch,
            };

            let crop = stitch_rotated_slices(sel, &[slice], 1.5).expect("stitch");
            assert_eq!(crop.width, sel.width() as u32);
            assert_eq!(crop.height, sel.height() as u32);
            assert_eq!(crop.monitor_scale, 1.5);

            for y in 0..crop.height as i32 {
                for x in 0..crop.width as i32 {
                    let off = ((y as usize) * (crop.width as usize) + (x as usize)) * 4;
                    let expected_dx = ((sel.left + x) & 0xFF) as u8;
                    let expected_dy = ((sel.top + y) & 0xFF) as u8;
                    assert_eq!(
                        &crop.rgba[off..off + 4],
                        &[expected_dx, expected_dy, 0x3C, 255],
                        "pixel mismatch at ({x},{y}) for {rot:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn multi_monitor_landscape_plus_rotated_portrait_seam_exactness() {
        // Mirrors Pavel's dual-monitor geometry (scaled down 10x for fast pixel-by-pixel check):
        // Left monitor: Landscape Deg0, desk [0..384, 0..155], tex 384x155
        // Right monitor: Portrait Deg90 AND Deg270, desk [384..528, 0..256], tex 256x144
        for portrait_rot in [Rotation::Deg90, Rotation::Deg270] {
            let left_desk = PixelRect::new(0, 0, 384, 155);
            let left_pitch = 384 * 4;
            let left_tex = make_tagged_scanout_texture(Rotation::Deg0, 384, 155, left_pitch, 0x11);

            let right_desk = PixelRect::new(384, 0, 528, 256);
            let right_tex_w = 256u32;
            let right_tex_h = 144u32;
            let right_pitch = (right_tex_w as usize) * 4 + 64;
            let right_tex = make_tagged_scanout_texture(
                portrait_rot,
                right_tex_w,
                right_tex_h,
                right_pitch,
                0x22,
            );

            // Selection straddles the seam at x=384 AND extends vertically below left_desk.bottom (155)
            // into L-shaped dead space [340..384, 155..200]!
            let sel = PixelRect::new(340, 20, 440, 200);

            let inter_l = intersect_rect(sel, left_desk).unwrap();
            let local_l = PixelRect::new(
                inter_l.left - left_desk.left,
                inter_l.top - left_desk.top,
                inter_l.right - left_desk.left,
                inter_l.bottom - left_desk.top,
            );
            let sub_l_rect = desk_rect_to_tex(Rotation::Deg0, local_l, 384, 155);
            let sub_l_pitch = (sub_l_rect.width() as usize) * 4;
            let sub_l_buf = extract_subrect(&left_tex, left_pitch, sub_l_rect, sub_l_pitch);

            let inter_r = intersect_rect(sel, right_desk).unwrap();
            let local_r = PixelRect::new(
                inter_r.left - right_desk.left,
                inter_r.top - right_desk.top,
                inter_r.right - right_desk.left,
                inter_r.bottom - right_desk.top,
            );
            let sub_r_rect =
                desk_rect_to_tex(portrait_rot, local_r, right_tex_w, right_tex_h);
            let sub_r_pitch = (sub_r_rect.width() as usize) * 4 + 12;
            let sub_r_buf = extract_subrect(&right_tex, right_pitch, sub_r_rect, sub_r_pitch);

            let slices = [
                RawOutputSlice {
                    desk_rect: left_desk,
                    rotation: Rotation::Deg0,
                    tex_width: 384,
                    tex_height: 155,
                    tex_subrect: sub_l_rect,
                    bgra_subrect: &sub_l_buf,
                    row_pitch: sub_l_pitch,
                },
                RawOutputSlice {
                    desk_rect: right_desk,
                    rotation: portrait_rot,
                    tex_width: right_tex_w,
                    tex_height: right_tex_h,
                    tex_subrect: sub_r_rect,
                    bgra_subrect: &sub_r_buf,
                    row_pitch: sub_r_pitch,
                },
            ];

            let crop = stitch_rotated_slices(sel, &slices, 1.4).expect("multi-monitor stitch");
            assert_eq!((crop.width, crop.height), (100, 180));

            for y in 0..180i32 {
                let abs_y = sel.top + y;
                for x in 0..100i32 {
                    let abs_x = sel.left + x;
                    let off = ((y as usize) * 100 + (x as usize)) * 4;
                    let px = &crop.rgba[off..off + 4];
                    if abs_x < 384 && abs_y < 155 {
                        // Left monitor (local == abs)
                        assert_eq!(
                            px,
                            &[(abs_x & 0xFF) as u8, (abs_y & 0xFF) as u8, 0x11, 255],
                            "left side seam mismatch at abs ({abs_x},{abs_y}) rot={portrait_rot:?}"
                        );
                    } else if abs_x >= 384 {
                        // Right rotated portrait monitor (local_x = abs_x - 384, local_y = abs_y)
                        let lx = abs_x - 384;
                        let ly = abs_y;
                        assert_eq!(
                            px,
                            &[(lx & 0xFF) as u8, (ly & 0xFF) as u8, 0x22, 255],
                            "right side seam mismatch at abs ({abs_x},{abs_y}) rot={portrait_rot:?}"
                        );
                    } else {
                        // Dead-space below left monitor must be opaque black
                        assert_eq!(px, &[0, 0, 0, 255]);
                    }
                }
            }
        }
    }

    #[test]
    fn negative_coordinate_left_monitor_stitch() {
        // Secondary portrait monitor positioned LEFT of primary: [-60..0, 0..100]
        let left_desk = PixelRect::new(-60, 0, 0, 100);
        let right_desk = PixelRect::new(0, 0, 120, 80);

        let left_tex = make_tagged_scanout_texture(Rotation::Deg270, 100, 60, 100 * 4, 0x44);
        let right_tex = make_tagged_scanout_texture(Rotation::Deg0, 120, 80, 120 * 4, 0x55);

        let sel = PixelRect::new(-20, 10, 30, 50);
        let local_l = PixelRect::new(40, 10, 60, 50);
        let sub_l = desk_rect_to_tex(Rotation::Deg270, local_l, 100, 60);
        let buf_l = extract_subrect(&left_tex, 100 * 4, sub_l, sub_l.width() as usize * 4);

        let local_r = PixelRect::new(0, 10, 30, 50);
        let sub_r = desk_rect_to_tex(Rotation::Deg0, local_r, 120, 80);
        let buf_r = extract_subrect(&right_tex, 120 * 4, sub_r, sub_r.width() as usize * 4);

        let slices = [
            RawOutputSlice {
                desk_rect: left_desk,
                rotation: Rotation::Deg270,
                tex_width: 100,
                tex_height: 60,
                tex_subrect: sub_l,
                bgra_subrect: &buf_l,
                row_pitch: sub_l.width() as usize * 4,
            },
            RawOutputSlice {
                desk_rect: right_desk,
                rotation: Rotation::Deg0,
                tex_width: 120,
                tex_height: 80,
                tex_subrect: sub_r,
                bgra_subrect: &buf_r,
                row_pitch: sub_r.width() as usize * 4,
            },
        ];

        let crop = stitch_rotated_slices(sel, &slices, 1.0).expect("negative-coord stitch");
        assert_eq!((crop.width, crop.height), (50, 40));
        // Seam pixel x=19 (abs_x=-1, local_x=59 on left monitor) vs x=20 (abs_x=0, local_x=0 on right)
        let seam_l = &crop.rgba[(0 * 50 + 19) * 4..(0 * 50 + 20) * 4];
        let seam_r = &crop.rgba[(0 * 50 + 20) * 4..(0 * 50 + 21) * 4];
        assert_eq!(seam_l, &[59, 10, 0x44, 255]);
        assert_eq!(seam_r, &[0, 10, 0x55, 255]);
    }

    #[test]
    fn unrotate_bgra_full_preserves_bgra_for_blocks_detector_all_rotations() {
        let (tw, th) = (41u32, 29u32);
        let pitch = (tw as usize) * 4 + 20;
        for rot in Rotation::ALL {
            let tex = make_tagged_scanout_texture(rot, tw, th, pitch, 0x77);
            let frame = unrotate_bgra_full(&tex, pitch, tw, th, rot).expect("unrotate full");
            let (dw, dh) = rot.desk_size_from_tex(tw, th);
            assert_eq!((frame.width, frame.height), (dw, dh));
            for y in 0..dh {
                for x in 0..dw {
                    let off = ((y as usize) * (dw as usize) + (x as usize)) * 4;
                    assert_eq!(
                        &frame.bgra[off..off + 4],
                        &[0x77, (y & 0xFF) as u8, (x & 0xFF) as u8, 255],
                        "BGRA mismatch at ({x},{y}) for {rot:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn rounded_rect_sdf_mask_clears_outer_corners_and_preserves_interior() {
        let mut crop = CroppedShot {
            width: 64,
            height: 64,
            rgba: vec![200u8; 64 * 64 * 4],
            origin_desk_rect: PixelRect::new(0, 0, 64, 64),
            monitor_scale: 1.0,
        };
        let shape = WindowCaptureShape::RoundedRect {
            radii_px: [12.0, 12.0, 0.0, 12.0],
        };
        assert!(apply_window_capture_shape(&mut crop, &shape));

        // Top-left (0,0), top-right (63,0), bottom-left (0,63) outside arc -> fully transparent [0,0,0,0]
        assert_eq!(&crop.rgba[0..4], &[0, 0, 0, 0]);
        assert_eq!(&crop.rgba[63 * 4..64 * 4], &[0, 0, 0, 0]);
        assert_eq!(&crop.rgba[(63 * 64) * 4..(63 * 64 + 1) * 4], &[0, 0, 0, 0]);
        // Bottom-right had radius 0.0 (e.g., trimmed edge) -> remains opaque!
        assert_eq!(
            &crop.rgba[(63 * 64 + 63) * 4..(63 * 64 + 64) * 4],
            &[200, 200, 200, 200]
        );
        // Interior center -> untouched
        assert_eq!(
            &crop.rgba[(32 * 64 + 32) * 4..(32 * 64 + 33) * 4],
            &[200, 200, 200, 200]
        );
    }
}
