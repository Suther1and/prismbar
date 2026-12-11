//! Parallel Win32 GDI `BitBlt` fallback capture -> GPU `ID3D11Texture2D` upload
//! (Blueprint §3.1, §3.2, §3.9, D5).
//!
//! Used automatically whenever DXGI Desktop Duplication is unavailable (secure desktop,
//! HDR/FP16 refusal, driver reset, or transient monitor topology mismatch). Uploads each
//! monitor's BGRA bitmap onto its owning `native_gfx` adapter device as an `ID3D11Texture2D`
//! (`SHADER_RESOURCE | RENDER_TARGET`, `B8G8R8A8_UNORM`, `Rotation::Deg0`) so ALL downstream
//! Direct2D rendering and `commit.rs` crop/readback code runs through one unified GPU path.

use std::ffi::c_void;

use windows::Win32::Graphics::Direct3D11::{
    ID3D11Texture2D, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_SUBRESOURCE_DATA,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use crate::coordinator::PixelRect;
use crate::native_gfx::device_pool::{acquire, GfxDevice, GfxOwner};
use crate::native_gfx::display_map::{virtual_desktop_bounds, DisplayInfo, Rotation};
use crate::native_gfx::GfxError;
use crate::screenshotter::gpucap::{CapturedDesktop, CapturedOutput, GpuCapKit};
use crate::screenshotter::winlist;

#[derive(Debug, Clone)]
pub struct CpuCaptureFrame {
    pub bounds: PixelRect,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Captures a single physical desktop rectangle via Win32 `BitBlt(SRCCOPY | CAPTUREBLT)` into
/// a top-down 32bpp BGRA buffer with opaque alpha (`255`).
pub fn capture_rect_bitblt(rect: PixelRect, include_layered: bool) -> Result<Vec<u8>, String> {
    let w = rect.width();
    let h = rect.height();
    if w <= 0 || h <= 0 {
        return Err(format!("Пустая область для BitBlt: {w}×{h}"));
    }

    let len = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Переполнение буфера BitBlt".to_string())?;

    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err("GetDC(NULL) вернул недопустимый контекст".to_string());
        }
        let mem = CreateCompatibleDC(screen);
        if mem.is_invalid() {
            ReleaseDC(None, screen);
            return Err("CreateCompatibleDC не удался".to_string());
        }

        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h; // top-down DIB
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB.0;

        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = match CreateDIBSection(mem, &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) if !bits.is_null() => b,
            Ok(b) => {
                let _ = DeleteObject(b);
                let _ = DeleteDC(mem);
                ReleaseDC(None, screen);
                return Err("CreateDIBSection вернул null-указатель пикселей".to_string());
            }
            Err(e) => {
                let _ = DeleteDC(mem);
                ReleaseDC(None, screen);
                return Err(format!("CreateDIBSection не удался: {e}"));
            }
        };

        let old = SelectObject(mem, dib);
        let rop = if include_layered {
            SRCCOPY | CAPTUREBLT
        } else {
            SRCCOPY
        };
        let blit_res = BitBlt(mem, 0, 0, w, h, screen, rect.left, rect.top, rop);

        let mut bgra = vec![0u8; len];
        if blit_res.is_ok() {
            let src = std::slice::from_raw_parts(bits as *const u8, len);
            bgra.copy_from_slice(src);
            // GDI BitBlt leaves alpha undefined (often 0); fix while still warm in L1/L2 cache.
            for px in bgra.chunks_exact_mut(4) {
                px[3] = 255;
            }
        }

        SelectObject(mem, old);
        let _ = DeleteObject(dib);
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);

        blit_res.map_err(|e| format!("BitBlt не удался: {e}"))?;
        Ok(bgra)
    }
}

/// Captures the full virtual desktop into a contiguous top-down BGRA buffer using parallel
/// per-monitor `BitBlt` threads, falling back to a single full-desktop `BitBlt` if monitor
/// enumeration returns empty.
pub fn capture_desktop_bitblt() -> Result<CpuCaptureFrame, String> {
    let (ox, oy, w, h) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    if w <= 0 || h <= 0 {
        return Err("Некорректные размеры виртуального рабочего стола".to_string());
    }
    let bounds = PixelRect::new(ox, oy, ox + w, oy + h);
    let monitors = winlist::monitor_rects();
    if monitors.is_empty() {
        let bgra = capture_rect_bitblt(bounds, true)?;
        return Ok(CpuCaptureFrame {
            bounds,
            width: w as u32,
            height: h as u32,
            bgra,
        });
    }

    let total_bytes = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Переполнение буфера виртуального стола".to_string())?;
    let mut bgra = vec![0u8; total_bytes];
    let stride = (w as usize) * 4;

    // Parallel per-monitor BitBlt into independent buffers, then stitch rows cleanly without
    // raw pointer sharing across threads.
    let per_monitor: Vec<(PixelRect, Result<Vec<u8>, String>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = monitors
            .iter()
            .copied()
            .map(|m| scope.spawn(move || (m, capture_rect_bitblt(m, true))))
            .collect();
        handles
            .into_iter()
            .map(|jh| {
                jh.join().unwrap_or_else(|_| {
                    (
                        PixelRect::new(0, 0, 0, 0),
                        Err("Поток BitBlt завершился с паникой".to_string()),
                    )
                })
            })
            .collect()
    });

    let mut any_ok = false;
    for (m, res) in per_monitor {
        let Ok(mon_bgra) = res else {
            continue;
        };
        let mw = m.width();
        let mh = m.height();
        if mw <= 0 || mh <= 0 {
            continue;
        }
        let x0 = (m.left - ox).max(0) as usize;
        let y0 = (m.top - oy).max(0) as usize;
        let copy_w = ((m.right - ox).min(w) - (m.left - ox).max(0)).max(0) as usize;
        let copy_h = ((m.bottom - oy).min(h) - (m.top - oy).max(0)).max(0) as usize;
        if copy_w == 0 || copy_h == 0 {
            continue;
        }
        let src_x0 = (ox - m.left).max(0) as usize;
        let src_y0 = (oy - m.top).max(0) as usize;
        let src_stride = (mw as usize) * 4;
        for row in 0..copy_h {
            let src_off = (src_y0 + row) * src_stride + src_x0 * 4;
            let dst_off = (y0 + row) * stride + x0 * 4;
            let bytes = copy_w * 4;
            if src_off + bytes <= mon_bgra.len() && dst_off + bytes <= bgra.len() {
                bgra[dst_off..dst_off + bytes]
                    .copy_from_slice(&mon_bgra[src_off..src_off + bytes]);
            }
        }
        any_ok = true;
    }

    if !any_ok {
        let fallback = capture_rect_bitblt(bounds, true)?;
        return Ok(CpuCaptureFrame {
            bounds,
            width: w as u32,
            height: h as u32,
            bgra: fallback,
        });
    }

    Ok(CpuCaptureFrame {
        bounds,
        width: w as u32,
        height: h as u32,
        bgra,
    })
}

/// Uploads a top-down BGRA8 pixel buffer into a GPU `ID3D11Texture2D`
/// (`D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET`, `DXGI_FORMAT_B8G8R8A8_UNORM`).
pub fn upload_bgra_to_gpu_texture(
    device: &GfxDevice,
    width: u32,
    height: u32,
    bgra: &[u8],
) -> Result<ID3D11Texture2D, GfxError> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| GfxError::Win32("texture byte size overflow".to_string()))?;
    if width == 0 || height == 0 || bgra.len() < expected {
        return Err(GfxError::Win32(format!(
            "invalid BGRA buffer for {}x{} texture (len={})",
            width,
            height,
            bgra.len()
        )));
    }

    let desc = D3D11_TEXTURE2D_DESC {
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
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let init = D3D11_SUBRESOURCE_DATA {
        pSysMem: bgra.as_ptr() as *const c_void,
        SysMemPitch: width * 4,
        SysMemSlicePitch: 0,
    };

    unsafe {
        let mut tex_opt: Option<ID3D11Texture2D> = None;
        device
            .d3d
            .CreateTexture2D(&desc, Some(&init), Some(&mut tex_opt))
            .map_err(|e| GfxError::from_win32("CreateTexture2D(BitBlt upload)", e))?;
        tex_opt.ok_or_else(|| {
            GfxError::Win32("CreateTexture2D(BitBlt upload) returned null".to_string())
        })
    }
}

/// Captures every display in parallel via Win32 `BitBlt` and uploads each monitor's pixels into a
/// GPU `ID3D11Texture2D` on that monitor's `native_gfx` adapter device (`Rotation::Deg0`, because
/// `BitBlt` already delivers desktop-oriented pixels).
pub fn capture_desktop_to_gpu(displays: &[DisplayInfo]) -> Result<CapturedDesktop, String> {
    if displays.is_empty() {
        return Err("Нет активных мониторов для захвата".to_string());
    }

    // Parallel per-monitor BitBlt capture across all displays.
    let cpu_frames: Vec<(DisplayInfo, Result<Vec<u8>, String>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = displays
            .iter()
            .cloned()
            .map(|d| {
                scope.spawn(move || {
                    let res = capture_rect_bitblt(d.desk, true)
                        .or_else(|_| capture_rect_bitblt(d.desk, false));
                    (d, res)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|jh| {
                jh.join().unwrap_or_else(|_| {
                    (
                        displays[0].clone(),
                        Err("Поток захвата BitBlt завершился с ошибкой".to_string()),
                    )
                })
            })
            .collect()
    });

    let mut outputs = Vec::with_capacity(displays.len());
    for (mut disp, bgra_res) in cpu_frames {
        let bgra = bgra_res?;
        let w = disp.desk.width() as u32;
        let h = disp.desk.height() as u32;

        let target_adapter = if disp.adapter.is_zero() {
            None
        } else {
            Some(disp.adapter)
        };
        let (device, lease) = acquire(target_adapter, GfxOwner::Screenshots)
            .or_else(|_| acquire(None, GfxOwner::Screenshots))
            .map_err(|e| format!("Не удалось получить GPU-устройство для BitBlt-загрузки: {e}"))?;

        let texture = upload_bgra_to_gpu_texture(&device, w, h, &bgra)
            .map_err(|e| format!("Не удалось загрузить BitBlt-кадр в текстуру GPU: {e}"))?;

        // BitBlt pixels are already in desktop orientation!
        disp.rotation = Rotation::Deg0;
        disp.adapter = device.luid;

        outputs.push(CapturedOutput {
            adapter: device.luid,
            hmonitor: disp.hmonitor,
            desk_rect: disp.desk,
            tex_width: w,
            tex_height: h,
            rotation: Rotation::Deg0,
            texture,
            device,
            lease,
            display: disp,
        });
    }

    let virtual_bounds = virtual_desktop_bounds(displays);
    Ok(CapturedDesktop {
        outputs,
        virtual_bounds,
        from_gpu: false,
    })
}

/// Primary capture entrypoint: tries zero-copy DXGI Desktop Duplication first, automatically
/// falling back to parallel per-monitor `BitBlt` -> GPU texture upload on any duplication failure.
pub fn capture_desktop_with_fallback(
    kit: &mut GpuCapKit,
    displays: &[DisplayInfo],
) -> Result<CapturedDesktop, String> {
    if let Ok(desktop) = kit.shoot(displays) {
        return Ok(desktop);
    }
    capture_desktop_to_gpu(displays)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_gfx::device_pool::pool_test_rwlock;
    use crate::screenshotter::commit;

    #[test]
    fn reject_empty_bitblt_rect() {
        assert!(capture_rect_bitblt(PixelRect::new(0, 0, 0, 100), true).is_err());
        assert!(capture_rect_bitblt(PixelRect::new(10, 10, 5, 20), true).is_err());
    }

    #[test]
    fn gpu_upload_and_selected_subrect_readback_round_trip() {
        let _shared = pool_test_rwlock().read().unwrap_or_else(|e| e.into_inner());
        let (device, lease) = acquire(None, GfxOwner::Screenshots).expect("acquire");
        let (w, h) = (64u32, 48u32);
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) * 4) as usize;
                bgra[off] = 0x99; // B
                bgra[off + 1] = y as u8; // G
                bgra[off + 2] = x as u8; // R
                bgra[off + 3] = 255; // A
            }
        }
        let tex = upload_bgra_to_gpu_texture(&device, w, h, &bgra).expect("upload");
        let desk = PixelRect::new(100, 200, 100 + w as i32, 200 + h as i32);
        let disp = DisplayInfo {
            hmonitor: 1,
            desk,
            work: desk,
            dpi: 144,
            scale: 1.5,
            text_scale: 1.0,
            rotation: Rotation::Deg0,
            adapter: device.luid,
            refresh_hz: 60.0,
        };
        let desktop = CapturedDesktop {
            outputs: vec![CapturedOutput {
                display: disp,
                adapter: device.luid,
                hmonitor: 1,
                desk_rect: desk,
                tex_width: w,
                tex_height: h,
                rotation: Rotation::Deg0,
                texture: tex,
                device,
                lease,
            }],
            virtual_bounds: desk,
            from_gpu: false,
        };

        // Crop a small sub-rect on GPU -> staging -> RGBA
        let sel = PixelRect::new(110, 208, 130, 224);
        let crop = commit::crop_desktop_selection(&desktop, sel).expect("crop subrect");
        assert_eq!((crop.width, crop.height), (20, 16));
        assert_eq!(crop.monitor_scale, 1.5);
        for y in 0..16u32 {
            for x in 0..20u32 {
                let off = ((y * 20 + x) * 4) as usize;
                assert_eq!(&crop.rgba[off..off + 4], &[(10 + x) as u8, (8 + y) as u8, 0x99, 255]);
            }
        }

        // Lazy full-monitor BGRA readback for Shift / blocks
        let frame = commit::readback_monitor_bgra(&desktop.outputs[0]).expect("readback bgra");
        assert_eq!((frame.width, frame.height), (w, h));
        assert_eq!(frame.bgra, bgra);
    }
}
