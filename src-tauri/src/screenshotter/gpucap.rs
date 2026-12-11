//! Zero-copy per-adapter DXGI Desktop Duplication over `native_gfx::device_pool`
//! (Blueprint §3.1, §3.2, §3.9, D5).
//!
//! Architecture & invariants:
//! - Reuses shared per-adapter `GfxDevice` instances from `native_gfx::device_pool` (`GfxOwner::Screenshots`).
//! - Tries `IDXGIOutput5::DuplicateOutput1(&[DXGI_FORMAT_B8G8R8A8_UNORM])` first for HDR/FP16
//!   desktop compatibility, falling back to `IDXGIOutput1::DuplicateOutput`.
//! - Copies the acquired desktop frame GPU-to-GPU via `ID3D11DeviceContext::CopyResource` into a
//!   persistent per-output `ID3D11Texture2D` (`D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET`,
//!   `DXGI_FORMAT_B8G8R8A8_UNORM`) — ZERO CPU readback and ZERO PNG encode during capture!
//! - Preserves Screenshotter's battle-tested 1×1 `Poke` window trick, drain-first-frame, monitor-set
//!   verification, and exponential backoff (`1 s .. 30 s`) on `DXGI_ERROR_ACCESS_LOST` /
//!   `DXGI_ERROR_DEVICE_REMOVED`.
//! - `release_session_textures()` frees VRAM textures 30 s after a session ends while keeping the
//!   adapter device pool warm for fast burst captures.

use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::Interface;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11Texture2D, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIOutput1, IDXGIOutput5, IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_NOT_FOUND,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SetLayeredWindowAttributes, ShowWindow, LWA_ALPHA,
    SW_SHOWNOACTIVATE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::coordinator::PixelRect;
use crate::native_gfx::device_pool::{
    acquire, adapters_with_outputs, invalidate_all, AdapterKey, GfxDevice, GfxLease, GfxOwner,
};
use crate::native_gfx::display_map::{virtual_desktop_bounds, DisplayInfo, Rotation};
use crate::native_gfx::{GfxError, InvalidateReason};

/// Wait for the initial empty frame returned immediately after `DuplicateOutput`.
const FIRST_FRAME_MS: u32 = 30;

/// Maximum total wait for a real desktop frame after poking idle monitors (faster than BitBlt fallback).
const FRAME_WAIT_MS: u64 = 50;

/// Exponential backoff bounds for rebuilding the duplication kit after device/topology loss.
const RETRY_MIN: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(30);

/// VRAM retention window after a capture session closes so rapid burst shots reuse textures.
pub const SESSION_TEXTURE_TTL: Duration = Duration::from_secs(30);

/// Single monitor's frozen frame held purely on the GPU on its owning DXGI adapter.
pub struct CapturedOutput {
    pub display: DisplayInfo,
    pub adapter: AdapterKey,
    pub hmonitor: isize,
    pub desk_rect: PixelRect,
    pub tex_width: u32,
    pub tex_height: u32,
    pub rotation: Rotation,
    pub texture: ID3D11Texture2D,
    pub device: Arc<GfxDevice>,
    pub lease: GfxLease,
}

/// Complete frozen multi-monitor desktop held on GPU textures across all active adapters.
pub struct CapturedDesktop {
    pub outputs: Vec<CapturedOutput>,
    pub virtual_bounds: PixelRect,
    pub from_gpu: bool,
}

impl CapturedDesktop {
    pub fn output_at_point(&self, x: i32, y: i32) -> Option<&CapturedOutput> {
        self.outputs.iter().find(|o| o.desk_rect.contains(x, y))
    }

    pub fn output_by_hmonitor(&self, hmonitor: isize) -> Option<&CapturedOutput> {
        self.outputs.iter().find(|o| o.hmonitor == hmonitor)
    }

    pub fn total_gpu_bytes(&self) -> usize {
        self.outputs
            .iter()
            .map(|o| (o.tex_width as usize) * (o.tex_height as usize) * 4)
            .sum()
    }
}

struct KitOutput {
    out: IDXGIOutput1,
    hmonitor: isize,
    /// Persistent GPU-only BGRA8 texture reused across burst shots (`CopyResource` target,
    /// D2D bitmap source). Freed by `release_session_textures()` after 30 s idle.
    texture: Option<(ID3D11Texture2D, u32, u32)>,
}

struct KitCard {
    adapter: AdapterKey,
    outputs: Vec<KitOutput>,
    device: Arc<GfxDevice>,
    // Declared LAST so outputs/textures drop BEFORE GfxLease::drop flushes & trims VRAM (`M5`).
    _lease: GfxLease,
}

/// Persistent per-adapter Desktop Duplication kit owned by the `prismbar-shot` thread.
pub struct GpuCapKit {
    cards: Vec<KitCard>,
    retry_at: Option<Instant>,
    retry_gap: Duration,
}

impl Default for GpuCapKit {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuCapKit {
    pub fn new() -> Self {
        Self {
            cards: Vec::new(),
            retry_at: None,
            retry_gap: RETRY_MIN,
        }
    }

    pub fn is_ready(&self) -> bool {
        !self.cards.is_empty()
            && self
                .cards
                .iter()
                .all(|c| c._lease.is_current() && c.device.is_alive())
    }

    /// Pre-warms per-adapter D3D11/DXGI devices via `native_gfx::device_pool` without allocating
    /// any full-screen textures yet (idle memory budget `<= 15 MB`).
    pub fn warm_up(&mut self) -> Result<(), GfxError> {
        if self.is_ready() {
            return Ok(());
        }
        if let Some(deadline) = self.retry_at {
            if Instant::now() < deadline {
                return Err(GfxError::Win32("gpucap backoff active".to_string()));
            }
        }
        match build_kit() {
            Ok(cards) => {
                self.cards = cards;
                self.retry_at = None;
                Ok(())
            }
            Err(err) => {
                self.mark_failure(err.is_device_lost());
                Err(err)
            }
        }
    }

    /// Releases cached per-output GPU textures (called 30 s after session end) while keeping
    /// adapter device leases warm so the next capture still skips device creation.
    pub fn release_session_textures(&mut self) {
        for card in &mut self.cards {
            for out in &mut card.outputs {
                out.texture = None;
            }
            card.device.trim();
        }
    }

    /// Drops all cached textures AND all pooled `GfxLease`s (called on tool stop/disable or
    /// display topology change).
    pub fn teardown(&mut self) {
        for card in &mut self.cards {
            for out in &mut card.outputs {
                out.texture = None;
            }
        }
        self.cards.clear();
        self.retry_at = None;
        self.retry_gap = RETRY_MIN;
    }

    /// Captures every attached monitor into a zero-copy GPU `ID3D11Texture2D` on its adapter.
    ///
    /// On any failure (monitor topology mismatch, HDR format refusal, secure desktop,
    /// `DXGI_ERROR_ACCESS_LOST`, `DXGI_ERROR_DEVICE_REMOVED`, or timeout), clears the kit,
    /// advances exponential backoff, and returns `Err` so `capture.rs` BitBlt fallback runs.
    pub fn shoot(&mut self, displays: &[DisplayInfo]) -> Result<CapturedDesktop, GfxError> {
        if displays.is_empty() {
            return Err(GfxError::AdapterNotFound);
        }

        if !self.is_ready() {
            self.warm_up()?;
        }

        // Verify DXGI attached outputs match the current GDI/Win32 display set exactly.
        // A mismatch (monitor plugged/unplugged/rearranged) would leave a black hole on screen.
        if !self.matches_display_rects(displays) {
            self.cards.clear();
            self.warm_up()?;
            if !self.matches_display_rects(displays) {
                self.mark_failure(false);
                return Err(GfxError::Win32(
                    "DXGI output set does not match active desktop monitors".to_string(),
                ));
            }
        }

        match unsafe { shoot_cards(&mut self.cards, displays) } {
            Ok(desktop) => {
                self.retry_gap = RETRY_MIN;
                self.retry_at = None;
                Ok(desktop)
            }
            Err(err) => {
                let device_lost = err.is_device_lost()
                    || self.cards.iter().any(|c| !c.device.is_alive());
                self.mark_failure(device_lost);
                Err(err)
            }
        }
    }

    fn matches_display_rects(&self, displays: &[DisplayInfo]) -> bool {
        let mut expected: Vec<(i32, i32, i32, i32)> = displays
            .iter()
            .map(|d| (d.desk.left, d.desk.top, d.desk.width(), d.desk.height()))
            .collect();
        expected.sort_unstable();

        let mut ours: Vec<(i32, i32, i32, i32)> = self
            .cards
            .iter()
            .flat_map(|c| c.outputs.iter())
            .filter_map(|o| unsafe { o.out.GetDesc().ok() })
            .filter(|d| d.AttachedToDesktop.as_bool())
            .map(|d| {
                let r = d.DesktopCoordinates;
                (r.left, r.top, r.right - r.left, r.bottom - r.top)
            })
            .collect();
        ours.sort_unstable();

        ours == expected
    }

    fn mark_failure(&mut self, device_lost: bool) {
        self.cards.clear();
        if device_lost {
            invalidate_all(InvalidateReason::DeviceRemoved);
        }
        self.retry_at = Some(Instant::now() + self.retry_gap);
        self.retry_gap = (self.retry_gap * 2).min(RETRY_MAX);
    }
}

fn build_kit() -> Result<Vec<KitCard>, GfxError> {
    let adapters = adapters_with_outputs();
    if adapters.is_empty() {
        return Err(GfxError::AdapterNotFound);
    }

    let mut cards = Vec::with_capacity(adapters.len());
    for ao in adapters {
        if ao.outputs.is_empty() {
            continue;
        }
        let (device, lease) = acquire(Some(ao.adapter), GfxOwner::Screenshots)?;
        let dxgi_adapter = device.dxgi_adapter()?;
        let mut outputs = Vec::with_capacity(ao.outputs.len());

        unsafe {
            let mut idx: u32 = 0;
            loop {
                let output = match dxgi_adapter.EnumOutputs(idx) {
                    Ok(o) => o,
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(e) => {
                        return Err(GfxError::from_win32("IDXGIAdapter::EnumOutputs", e));
                    }
                };
                idx += 1;

                let Ok(desc) = output.GetDesc() else {
                    continue;
                };
                if !desc.AttachedToDesktop.as_bool() {
                    continue;
                }
                let out1 = output
                    .cast::<IDXGIOutput1>()
                    .map_err(|e| GfxError::from_win32("IDXGIOutput::cast<IDXGIOutput1>", e))?;
                outputs.push(KitOutput {
                    out: out1,
                    hmonitor: desc.Monitor.0 as isize,
                    texture: None,
                });
            }
        }

        if !outputs.is_empty() {
            cards.push(KitCard {
                adapter: ao.adapter,
                device,
                _lease: lease,
                outputs,
            });
        }
    }

    if cards.is_empty() {
        return Err(GfxError::AdapterNotFound);
    }
    Ok(cards)
}

/// Ensures a persistent GPU-only `B8G8R8A8_UNORM` texture (`SHADER_RESOURCE | RENDER_TARGET`)
/// matching `(tex_w, tex_h)` exists on `out`.
unsafe fn ensure_gpu_texture(
    dev: &ID3D11Device,
    out: &mut KitOutput,
    tex_w: u32,
    tex_h: u32,
) -> Result<ID3D11Texture2D, GfxError> {
    if let Some((ref tex, w, h)) = out.texture {
        if w == tex_w && h == tex_h {
            return Ok(tex.clone());
        }
    }

    let td = D3D11_TEXTURE2D_DESC {
        Width: tex_w,
        Height: tex_h,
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

    let mut tex_opt: Option<ID3D11Texture2D> = None;
    dev.CreateTexture2D(&td, None, Some(&mut tex_opt))
        .map_err(|e| GfxError::from_win32("CreateTexture2D(gpucap persistent)", e))?;
    let tex = tex_opt.ok_or_else(|| {
        GfxError::Win32("CreateTexture2D(gpucap persistent) returned null".to_string())
    })?;
    out.texture = Some((tex.clone(), tex_w, tex_h));
    Ok(tex)
}

/// Tries `IDXGIOutput5::DuplicateOutput1([B8G8R8A8_UNORM])` first so HDR/WCG desktops still yield
/// a standard BGRA8 frame, falling back to `IDXGIOutput1::DuplicateOutput`.
unsafe fn duplicate_output_bgra(
    out1: &IDXGIOutput1,
    d3d: &ID3D11Device,
) -> Result<IDXGIOutputDuplication, GfxError> {
    if let Ok(out5) = out1.cast::<IDXGIOutput5>() {
        let formats = [DXGI_FORMAT_B8G8R8A8_UNORM];
        if let Ok(dup) = out5.DuplicateOutput1(d3d, 0, &formats) {
            return Ok(dup);
        }
    }
    out1.DuplicateOutput(d3d)
        .map_err(|e| GfxError::from_win32("IDXGIOutput1::DuplicateOutput", e))
}

struct Sub {
    card_idx: usize,
    output_idx: usize,
    dup: IDXGIOutputDuplication,
    rot: Rotation,
    rect: RECT,
    hmonitor: isize,
    got: bool,
    tex_w: u32,
    tex_h: u32,
}

/// Acquires one frame from `sub` and copies it GPU-to-GPU into `KitOutput.texture`.
/// Returns `Ok(true)` when a real desktop frame (`LastPresentTime != 0`) was copied.
unsafe fn take_frame(cards: &mut [KitCard], sub: &mut Sub, wait_ms: u32) -> Result<bool, GfxError> {
    let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
    let mut res: Option<IDXGIResource> = None;

    match sub.dup.AcquireNextFrame(wait_ms, &mut info, &mut res) {
        Ok(()) => {}
        Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
        Err(e) => return Err(GfxError::from_win32("IDXGIOutputDuplication::AcquireNextFrame", e)),
    }

    let real = info.LastPresentTime != 0;
    let copy_result: Result<(), GfxError> = (|| {
        if !real {
            return Ok(());
        }
        let resource = res
            .take()
            .ok_or_else(|| GfxError::Win32("AcquireNextFrame returned null resource".to_string()))?;
        let src_tex: ID3D11Texture2D = resource
            .cast()
            .map_err(|e| GfxError::from_win32("IDXGIResource::cast<ID3D11Texture2D>", e))?;

        let mut src_desc = D3D11_TEXTURE2D_DESC::default();
        src_tex.GetDesc(&mut src_desc);
        if src_desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(GfxError::Unsupported(format!(
                "Desktop duplication yielded unsupported DXGI format {}",
                src_desc.Format.0
            )));
        }

        let card = &mut cards[sub.card_idx];
        let dst_tex = ensure_gpu_texture(
            &card.device.d3d,
            &mut card.outputs[sub.output_idx],
            src_desc.Width,
            src_desc.Height,
        )?;
        // Zero-copy GPU-to-GPU copy; NO staging readback!
        card.device.ctx.CopyResource(&dst_tex, &src_tex);
        sub.tex_w = src_desc.Width;
        sub.tex_h = src_desc.Height;
        Ok(())
    })();

    drop(res);
    let _ = sub.dup.ReleaseFrame();

    copy_result?;
    sub.got |= real;
    Ok(real)
}

/// 1×1 almost-invisible click-through non-activating window placed in each idle monitor's corner
/// to nudge DWM into presenting a fresh desktop frame within ~7–13 ms (proven Screenshotter trick).
struct Poke(Vec<HWND>);

impl Poke {
    unsafe fn at(spots: &[(i32, i32)]) -> Self {
        let mut handles = Vec::with_capacity(spots.len());
        for &(x, y) in spots {
            let Ok(h) = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST,
                windows::core::w!("STATIC"),
                windows::core::w!(""),
                WS_POPUP,
                x,
                y,
                1,
                1,
                None,
                None,
                None,
                None,
            ) else {
                continue;
            };
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA);
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            handles.push(h);
        }
        Self(handles)
    }
}

impl Drop for Poke {
    fn drop(&mut self) {
        for h in self.0.drain(..) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
}

unsafe fn shoot_cards(
    cards: &mut [KitCard],
    displays: &[DisplayInfo],
) -> Result<CapturedDesktop, GfxError> {
    let mut subs = Vec::new();
    for (ci, card) in cards.iter().enumerate() {
        for (oi, out) in card.outputs.iter().enumerate() {
            let od = out
                .out
                .GetDesc()
                .map_err(|e| GfxError::from_win32("IDXGIOutput::GetDesc", e))?;
            if !od.AttachedToDesktop.as_bool() {
                continue;
            }
            let dup = duplicate_output_bgra(&out.out, &card.device.d3d)?;
            let rot = Rotation::from_dxgi(dup.GetDesc().Rotation);
            subs.push(Sub {
                card_idx: ci,
                output_idx: oi,
                dup,
                rot,
                rect: od.DesktopCoordinates,
                hmonitor: out.hmonitor,
                got: false,
                tex_w: 0,
                tex_h: 0,
            });
        }
    }

    if subs.is_empty() {
        return Err(GfxError::AdapterNotFound);
    }

    // Drain the initial zero-timestamp frame from every subscription.
    for sub in &mut subs {
        take_frame(cards, sub, FIRST_FRAME_MS)?;
    }

    // Poke any quiet monitors so DWM delivers a real frame within ~7–13 ms.
    let waiting_spots: Vec<(i32, i32)> = subs
        .iter()
        .filter(|s| !s.got)
        .map(|s| (s.rect.left, s.rect.top))
        .collect();
    if !waiting_spots.is_empty() {
        let _poke = Poke::at(&waiting_spots);
        let deadline = Instant::now() + Duration::from_millis(FRAME_WAIT_MS);
        for sub in &mut subs {
            while !sub.got {
                let left = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis() as u32;
                if left == 0 {
                    return Err(GfxError::Win32(
                        "Timed out waiting for DXGI desktop duplication frame".to_string(),
                    ));
                }
                take_frame(cards, sub, left)?;
            }
        }
    }

    // Build CapturedOutput list and immediately drop all `IDXGIOutputDuplication` subscriptions
    // so we never hold an open duplication session while the user interacts with the overlay.
    let mut captured = Vec::with_capacity(subs.len());
    for sub in subs.into_iter() {
        let desk_rect = PixelRect::new(
            sub.rect.left,
            sub.rect.top,
            sub.rect.right,
            sub.rect.bottom,
        );
        let (expected_w, expected_h) = sub.rot.desk_size_from_tex(sub.tex_w, sub.tex_h);
        if expected_w as i32 != desk_rect.width() || expected_h as i32 != desk_rect.height() {
            return Err(GfxError::Win32(format!(
                "Rotated DXGI frame {}x{} ({:?}) does not match monitor rect {}x{}",
                sub.tex_w,
                sub.tex_h,
                sub.rot,
                desk_rect.width(),
                desk_rect.height()
            )));
        }

        let card = &cards[sub.card_idx];
        let (texture, _, _) = card.outputs[sub.output_idx]
            .texture
            .as_ref()
            .ok_or_else(|| GfxError::Win32("Missing captured GPU texture".to_string()))?;

        // Acquire a refcounted lease for this CapturedOutput and verify it matches card.device (`H5`).
        // If invalidate_all ran concurrently, return DeviceLost so shoot() cleanly rebuilds the kit.
        if !card._lease.is_current() {
            return Err(GfxError::DeviceLost(
                "GpuCapKit adapter lease invalidated before output handoff".to_string(),
            ));
        }
        let (device, lease) = acquire(Some(card.adapter), GfxOwner::Screenshots)?;
        if !Arc::ptr_eq(&card.device, &device) {
            return Err(GfxError::DeviceLost(
                "GpuCapKit adapter device diverged from active pool device".to_string(),
            ));
        }

        let mut display = displays
            .iter()
            .find(|d| d.hmonitor == sub.hmonitor || d.desk == desk_rect)
            .cloned()
            .unwrap_or(DisplayInfo {
                hmonitor: sub.hmonitor,
                desk: desk_rect,
                work: desk_rect,
                dpi: 96,
                scale: 1.0,
                text_scale: 1.0,
                rotation: sub.rot,
                adapter: card.adapter,
                refresh_hz: 60.0,
            });
        display.rotation = sub.rot;
        display.adapter = card.adapter;

        captured.push(CapturedOutput {
            display,
            adapter: card.adapter,
            hmonitor: sub.hmonitor,
            desk_rect,
            tex_width: sub.tex_w,
            tex_height: sub.tex_h,
            rotation: sub.rot,
            texture: texture.clone(),
            device,
            lease,
        });
    }

    let virtual_bounds = virtual_desktop_bounds(displays);
    Ok(CapturedDesktop {
        outputs: captured,
        virtual_bounds,
        from_gpu: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_starts_idle_with_zero_devices_allocated() {
        let kit = GpuCapKit::new();
        assert!(!kit.is_ready());
        assert_eq!(kit.retry_gap, RETRY_MIN);
    }
}
