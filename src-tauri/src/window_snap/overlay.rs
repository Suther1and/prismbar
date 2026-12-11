//! DirectComposition + Direct2D Obsidian Layered Glass preview frame and measured HUD
//! overlay for Window Snap (Blueprint §1.2, §2.6).
//!
//! Visual invariants:
//! - Single `PrismBar.SnapOverlay` window moved/resized to the active monitor physical rect.
//! - 100% driven by `native_gfx::theme_bridge::NativePalette` (zero hardcoded colors).
//! - Preview frame: `accent @0.16` fill, 2px inner stroke `accent @0.90`, 1px outer `border_strong`,
//!   `radius_md * scale`.
//! - Bottom-center tabular dims chip inside frame: `bg_elevated @0.92`, JetBrains Mono
//!   `12 * scale * text_scale` (`tnum`).
//! - Landscape resizable top-center 4-segment HUD pill: `bg_elevated @0.94`, 1px `border_hairline`,
//!   soft layered elevation shadow, selected segment `accent_btn` + `ink_on_accent`, 1px hairline
//!   divider before compact 4th save-action segment (`Запомнить` / `Обновить` / `Сохранено` + `S`).
//! - Zero inline hint copy, zero emoji.
//! - 15-minute idle lease trim releases `GfxLease`, DComp target, swapchain, and font bank;
//!   re-acquires cleanly on the next drag.
//!
//! Owned by Wave-2 worker `snap-engine` (B1).

use std::sync::Arc;
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1SolidColorBrush, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::DirectWrite::{
    IDWriteTextFormat, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
};

use crate::coordinator::PixelRect;
#[cfg(target_os = "windows")]
use crate::native_gfx::device_pool::{
    acquire, invalidate_all, AdapterKey, GfxDevice, GfxLease, GfxOwner,
};
#[cfg(target_os = "windows")]
use crate::native_gfx::dwrite_fonts::{
    configure_format_alignment, load_bundled_fonts, measure_text_size, FontBank,
};
#[cfg(target_os = "windows")]
use crate::native_gfx::overlay_window::{
    DCompOverlayTarget, OverlaySwapChain, OverlayWindow, OverlayWindowKind, SwapChainConfig,
};
#[cfg(target_os = "windows")]
use crate::native_gfx::theme_bridge::{current as current_palette, NativePalette, Rgba};
#[cfg(target_os = "windows")]
use crate::native_gfx::{GfxError, InvalidateReason};

use super::engine::{OverlayFrameSpec, SnapMonitor};
use super::geometry::{picker_layout, PickerLayout, SegmentMeasure};

/// Idle duration without a drag before releasing `GfxLease` + DComp swapchain (15 minutes).
pub const IDLE_TRIM_DURATION: Duration = Duration::from_secs(15 * 60);
/// Base fade-in duration for preview opacity (`90 ms * motion_scale`).
pub const FADE_IN_BASE_MS: f32 = 90.0;
/// Base interpolation duration for discrete target jumps (`110 ms * motion_scale`).
pub const JUMP_ANIM_BASE_MS: f32 = 110.0;

/// Public snapshot of the overlay's visible state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnapOverlayState {
    pub visible: bool,
    pub target_rect: Option<PixelRect>,
    pub selected_segment: u8,
}

/// Evaluates `cubic-bezier(0.2, 0.0, 0.0, 1.0)` ease-out curve for `t` in `[0.0, 1.0]`.
pub fn ease_out_standard(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    // Solve B_x(u) = x for p1x = 0.2, p2x = 0.0 using Newton-Raphson.
    let mut u = x;
    for _ in 0..5 {
        let inv = 1.0 - u;
        let bx = 3.0 * inv * inv * u * 0.2 + u * u * u;
        let dbx = 3.0 * inv * inv * 0.2 - 6.0 * inv * u * 0.2 + 3.0 * u * u;
        if dbx.abs() < 1e-6 {
            break;
        }
        u = (u - (bx - x) / dbx).clamp(0.0, 1.0);
    }
    // B_y(u) for p1y = 0.0, p2y = 1.0 -> 3(1-u)u^2 + u^3.
    let inv = 1.0 - u;
    (3.0 * inv * u * u + u * u * u).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct RectF {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl RectF {
    fn from_pixel(r: PixelRect) -> Self {
        Self {
            left: r.left as f32,
            top: r.top as f32,
            right: r.right as f32,
            bottom: r.bottom as f32,
        }
    }

    fn lerp(a: Self, b: Self, t: f32) -> Self {
        Self {
            left: a.left + (b.left - a.left) * t,
            top: a.top + (b.top - a.top) * t,
            right: a.right + (b.right - a.right) * t,
            bottom: a.bottom + (b.bottom - a.bottom) * t,
        }
    }
}

/// Pure ease-out opacity & discrete target jump animator respecting `motion_scale` / `reduced_motion`.
#[derive(Debug, Clone, Default)]
pub struct OverlayMotion {
    fade_start: Option<Instant>,
    fade_duration_ms: f32,
    opacity: f32,
    rect_from: Option<RectF>,
    rect_to: Option<RectF>,
    rect_current: Option<RectF>,
    rect_start: Option<Instant>,
    rect_duration_ms: f32,
}

impl OverlayMotion {
    pub fn reset(&mut self) {
        self.fade_start = None;
        self.fade_duration_ms = 0.0;
        self.opacity = 0.0;
        self.rect_from = None;
        self.rect_to = None;
        self.rect_current = None;
        self.rect_start = None;
        self.rect_duration_ms = 0.0;
    }

    /// Starts a fresh fade-in from opacity 0 -> 1 (or instant 1.0 under reduced motion).
    pub fn begin_show(
        &mut self,
        initial_target: PixelRect,
        motion_scale: f32,
        reduced_motion: bool,
        now: Instant,
    ) {
        let rf = RectF::from_pixel(initial_target);
        self.rect_from = Some(rf);
        self.rect_to = Some(rf);
        self.rect_current = Some(rf);
        self.rect_start = None;
        self.rect_duration_ms = 0.0;

        if reduced_motion || motion_scale <= 0.001 {
            self.fade_start = None;
            self.fade_duration_ms = 0.0;
            self.opacity = 1.0;
        } else {
            self.fade_start = Some(now);
            self.fade_duration_ms = (FADE_IN_BASE_MS * motion_scale).clamp(16.0, 400.0);
            self.opacity = 0.01;
        }
    }

    /// Updates target rectangle; discrete jumps animate over `110ms * motion_scale`, while
    /// continuous cursor follow snaps immediately with zero lag.
    pub fn update_target(
        &mut self,
        target: PixelRect,
        discrete_jump: bool,
        motion_scale: f32,
        reduced_motion: bool,
        now: Instant,
    ) {
        let next = RectF::from_pixel(target);
        if !discrete_jump || reduced_motion || motion_scale <= 0.001 || self.rect_current.is_none()
        {
            self.rect_from = Some(next);
            self.rect_to = Some(next);
            self.rect_current = Some(next);
            self.rect_start = None;
            self.rect_duration_ms = 0.0;
            return;
        }

        let cur = self.sample_rect(now).unwrap_or(next);
        self.rect_from = Some(cur);
        self.rect_to = Some(next);
        self.rect_current = Some(cur);
        self.rect_start = Some(now);
        self.rect_duration_ms = (JUMP_ANIM_BASE_MS * motion_scale).clamp(16.0, 480.0);
    }

    /// Advances interpolation to `now`. Returns `true` if any animation is still running.
    pub fn sample(&mut self, now: Instant) -> bool {
        let mut active = false;

        if let Some(start) = self.fade_start {
            let elapsed = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
            if self.fade_duration_ms <= 0.0 || elapsed >= self.fade_duration_ms {
                self.opacity = 1.0;
                self.fade_start = None;
            } else {
                let t = (elapsed / self.fade_duration_ms).clamp(0.0, 1.0);
                self.opacity = ease_out_standard(t).max(0.01);
                active = true;
            }
        }

        if let (Some(start), Some(from), Some(to)) = (self.rect_start, self.rect_from, self.rect_to)
        {
            let elapsed = now.saturating_duration_since(start).as_secs_f32() * 1000.0;
            if self.rect_duration_ms <= 0.0 || elapsed >= self.rect_duration_ms {
                self.rect_current = Some(to);
                self.rect_from = Some(to);
                self.rect_start = None;
            } else {
                let t = (elapsed / self.rect_duration_ms).clamp(0.0, 1.0);
                self.rect_current = Some(RectF::lerp(from, to, ease_out_standard(t)));
                active = true;
            }
        }

        active
    }

    fn sample_rect(&mut self, now: Instant) -> Option<RectF> {
        let _ = self.sample(now);
        self.rect_current
    }

    pub fn is_animating(&self) -> bool {
        self.fade_start.is_some() || self.rect_start.is_some()
    }

    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    pub fn current_rect_f(&self) -> Option<(f32, f32, f32, f32)> {
        self.rect_current
            .map(|r| (r.left, r.top, r.right, r.bottom))
    }
}

#[cfg(target_os = "windows")]
struct CachedFormats {
    scale_bits: u32,
    text_scale_bits: u32,
    ui_fmt: IDWriteTextFormat,
    mono_fmt: IDWriteTextFormat,
    key_fmt: IDWriteTextFormat,
}

#[cfg(target_os = "windows")]
struct GpuBundle {
    adapter: AdapterKey,
    // Declared BEFORE `gfx` and `_lease` so every swapchain/DComp/D2D/DWrite COM object drops
    // cleanly before `GfxLease::drop` trims VRAM (`M5`).
    swap_chain: Option<OverlaySwapChain>,
    dcomp: DCompOverlayTarget,
    window: OverlayWindow,
    formats: Option<CachedFormats>,
    fonts: FontBank,
    d2d_ctx: ID2D1DeviceContext,
    gfx: Arc<GfxDevice>,
    _lease: GfxLease,
}

#[cfg(target_os = "windows")]
impl GpuBundle {
    fn ensure_formats(
        &mut self,
        scale: f32,
        text_scale: f32,
    ) -> Result<(&IDWriteTextFormat, &IDWriteTextFormat, &IDWriteTextFormat), GfxError> {
        let sb = scale.to_bits();
        let tsb = text_scale.to_bits();
        let needs_rebuild = self
            .formats
            .as_ref()
            .is_none_or(|f| f.scale_bits != sb || f.text_scale_bits != tsb);
        if needs_rebuild {
            let ui_size = (13.0 * scale * text_scale).clamp(8.0, 128.0);
            let mono_size = (12.0 * scale * text_scale).clamp(8.0, 128.0);
            let key_size = (10.5 * scale * text_scale).clamp(8.0, 96.0);
            let ui_fmt = self.fonts.create_ui_format(
                &self.gfx.dwrite,
                ui_size,
                DWRITE_FONT_WEIGHT_MEDIUM,
            )?;
            configure_format_alignment(
                &ui_fmt,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?;
            let mono_fmt = self.fonts.create_mono_format(
                &self.gfx.dwrite,
                mono_size,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
            )?;
            configure_format_alignment(
                &mono_fmt,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?;
            let key_fmt = self.fonts.create_mono_format(
                &self.gfx.dwrite,
                key_size,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
            )?;
            configure_format_alignment(
                &key_fmt,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
            )?;
            self.formats = Some(CachedFormats {
                scale_bits: sb,
                text_scale_bits: tsb,
                ui_fmt,
                mono_fmt,
                key_fmt,
            });
        }
        let cached = self.formats.as_ref().unwrap();
        Ok((&cached.ui_fmt, &cached.mono_fmt, &cached.key_fmt))
    }

    fn detach_and_drop_swapchain(&mut self) {
        unsafe {
            self.d2d_ctx.SetTarget(None);
        }
        let _ = self.dcomp.detach_content();
        self.swap_chain.take();
    }
}

#[cfg(target_os = "windows")]
impl Drop for GpuBundle {
    fn drop(&mut self) {
        self.detach_and_drop_swapchain();
    }
}

/// Window Snap DirectComposition overlay renderer with lazy GPU acquisition and 15-min idle trim.
pub struct SnapOverlay {
    pub state: SnapOverlayState,
    motion: OverlayMotion,
    last_spec: Option<OverlayFrameSpec>,
    last_activity: Option<Instant>,
    #[cfg(target_os = "windows")]
    gpu: Option<GpuBundle>,
}

impl Default for SnapOverlay {
    fn default() -> Self {
        Self {
            state: SnapOverlayState::default(),
            motion: OverlayMotion::default(),
            last_spec: None,
            last_activity: None,
            #[cfg(target_os = "windows")]
            gpu: None,
        }
    }
}

impl std::fmt::Debug for SnapOverlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SnapOverlay")
            .field("state", &self.state)
            .field("animating", &self.motion.is_animating())
            .field("has_lease", &self.has_active_gpu_lease())
            .finish()
    }
}

impl SnapOverlay {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `true` when a pooled `GfxLease` + DComp stack is currently held.
    pub fn has_active_gpu_lease(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            self.gpu.is_some()
        }
        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }

    /// Returns `true` if a fade-in or discrete target jump animation is still running.
    pub fn is_animating(&self) -> bool {
        self.state.visible && self.motion.is_animating()
    }

    /// Pre-warms the `GfxLease`, `FontBank`, and `PrismBar.SnapOverlay` window for `monitor`.
    pub fn warm(&mut self, monitor: &SnapMonitor) {
        self.last_activity = Some(Instant::now());
        #[cfg(target_os = "windows")]
        {
            let _ = self.ensure_gpu_ready(monitor);
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = monitor;
        }
    }

    /// Measures exact HUD segment widths/heights via DirectWrite (`FontBank`) when available,
    /// falling back to scaled character estimates, and delegates to `geometry::picker_layout`.
    pub fn measure_picker_layout(
        &mut self,
        monitor: &SnapMonitor,
        labels: &[String; 4],
    ) -> PickerLayout {
        let scale = monitor.scale.clamp(0.5, 4.0);
        let text_scale = monitor.text_scale.clamp(1.0, 2.25);
        let pad_x = (16.0 * scale * 2.0).ceil() as i32;
        let pad_y = (14.0 * scale).ceil() as i32;
        // Extra width on segment 3 for the compact `[S]` keycap badge (or saved checkmark glyph).
        let action_badge_extra = (28.0 * scale * text_scale.sqrt()).ceil() as i32;

        #[cfg(target_os = "windows")]
        {
            if self.ensure_gpu_ready(monitor).is_ok() {
                if let Some(gpu) = self.gpu.as_mut() {
                    if let Ok(ui_fmt_clone) = gpu
                        .ensure_formats(scale, text_scale)
                        .map(|(ui_fmt, _, _)| ui_fmt.clone())
                    {
                        let dwrite = gpu.gfx.dwrite.clone();
                        let mut measures = [SegmentMeasure::default(); 4];
                        let mut all_ok = true;
                        for (i, label) in labels.iter().enumerate() {
                            match measure_text_size(&dwrite, label, &ui_fmt_clone) {
                                Ok((tw, th)) => {
                                    let extra = if i == 3 { action_badge_extra } else { 0 };
                                    measures[i] = SegmentMeasure {
                                        width_px: tw.ceil() as i32 + pad_x + extra,
                                        height_px: th.ceil() as i32 + pad_y,
                                    };
                                }
                                Err(_) => {
                                    all_ok = false;
                                    break;
                                }
                            }
                        }
                        if all_ok {
                            return picker_layout(monitor.work, &measures, scale);
                        }
                    }
                }
            }
        }

        // Fallback proportional estimate (used if DWrite is unavailable or in non-Windows tests).
        let char_px = 8.5 * scale * text_scale;
        let est_h = (18.0 * scale * text_scale).ceil() as i32 + pad_y;
        let mut measures = [SegmentMeasure::default(); 4];
        for (i, label) in labels.iter().enumerate() {
            let chars = label.chars().count() as f32;
            let extra = if i == 3 { action_badge_extra } else { 0 };
            measures[i] = SegmentMeasure {
                width_px: (chars * char_px).ceil() as i32 + pad_x + extra,
                height_px: est_h,
            };
        }
        picker_layout(monitor.work, &measures, scale)
    }

    /// Renders or updates the preview overlay for `spec`.
    pub fn render(&mut self, spec: &OverlayFrameSpec) {
        let now = Instant::now();
        self.last_activity = Some(now);

        #[cfg(target_os = "windows")]
        let palette = current_palette();
        #[cfg(target_os = "windows")]
        let (motion_scale, reduced_motion) = (palette.motion_scale, palette.reduced_motion);
        #[cfg(not(target_os = "windows"))]
        let (motion_scale, reduced_motion) = (1.0f32, true);

        let monitor_changed = self
            .last_spec
            .as_ref()
            .is_some_and(|prev| prev.monitor.hmonitor != spec.monitor.hmonitor);

        if !self.state.visible || monitor_changed {
            self.motion
                .begin_show(spec.target_rect, motion_scale, reduced_motion, now);
        } else {
            self.motion.update_target(
                spec.target_rect,
                spec.discrete_jump,
                motion_scale,
                reduced_motion,
                now,
            );
        }
        let _ = self.motion.sample(now);

        self.state.target_rect = Some(spec.target_rect);
        self.state.selected_segment = spec.selected_segment;
        self.last_spec = Some(spec.clone());

        #[cfg(target_os = "windows")]
        {
            if let Err(err) = self.draw_and_present(spec, &palette) {
                if err.is_device_lost() {
                    invalidate_all(InvalidateReason::DeviceRemoved);
                    self.trim_resources();
                    if self.draw_and_present(spec, &palette).is_ok() {
                        self.state.visible = true;
                    }
                }
            } else {
                self.state.visible = true;
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.state.visible = true;
        }
    }

    /// Advances active ease-out fade-in / discrete jump animation without rebuilding geometry.
    pub fn tick_animation(&mut self) {
        if !self.state.visible || !self.motion.is_animating() {
            return;
        }
        let now = Instant::now();
        let _ = self.motion.sample(now);
        #[cfg(target_os = "windows")]
        if let Some(spec) = self.last_spec.clone() {
            let palette = current_palette();
            if let Err(err) = self.draw_and_present(&spec, &palette) {
                if err.is_device_lost() {
                    invalidate_all(InvalidateReason::DeviceRemoved);
                    self.trim_resources();
                }
            }
        }
    }

    /// Hides the overlay immediately without releasing the warm GPU lease (trimmed after 15 min idle).
    pub fn hide(&mut self) {
        self.state.visible = false;
        self.state.target_rect = None;
        self.last_spec = None;
        self.motion.reset();
        self.last_activity = Some(Instant::now());
        #[cfg(target_os = "windows")]
        if let Some(gpu) = self.gpu.as_ref() {
            gpu.window.hide();
        }
    }

    /// Drops swapchain buffers on `WM_DISPLAYCHANGE` so the next preview matches new monitor rects.
    pub fn on_display_change(&mut self) {
        self.hide();
        #[cfg(target_os = "windows")]
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.detach_and_drop_swapchain();
            gpu.formats = None;
        }
    }

    /// Releases `GfxLease`, DComp target, swapchain, and font bank if idle for `>= IDLE_TRIM_DURATION`.
    pub fn trim_if_idle(&mut self, now: Instant) -> bool {
        if self.state.visible || !self.has_active_gpu_lease() {
            return false;
        }
        if let Some(last) = self.last_activity {
            if now.saturating_duration_since(last) >= IDLE_TRIM_DURATION {
                self.trim_resources();
                return true;
            }
        }
        false
    }

    /// Unconditionally releases all GPU/DComp/DirectWrite resources and drops `GfxLease`.
    pub fn trim_resources(&mut self) {
        self.state.visible = false;
        self.state.target_rect = None;
        self.last_spec = None;
        self.motion.reset();
        #[cfg(target_os = "windows")]
        {
            self.gpu.take();
        }
    }

    #[cfg(target_os = "windows")]
    fn ensure_gpu_ready(&mut self, monitor: &SnapMonitor) -> Result<(), GfxError> {
        let want_adapter = if monitor.adapter_luid != 0 {
            Some(AdapterKey(monitor.adapter_luid))
        } else {
            None
        };

        let needs_recreate = match self.gpu.as_ref() {
            None => true,
            Some(bundle) => {
                !bundle._lease.is_current()
                    || !bundle.gfx.is_alive()
                    || want_adapter.is_some_and(|wanted| !wanted.is_zero() && wanted != bundle.adapter)
            }
        };

        if needs_recreate {
            self.gpu.take();
            let (gfx, lease) = acquire(want_adapter, GfxOwner::WindowSnap)?;
            let d2d_ctx = gfx.create_d2d_context()?;
            let fonts = load_bundled_fonts(&gfx.dwrite)?;
            let window = OverlayWindow::create(OverlayWindowKind::SnapOverlay, monitor.desk)?;
            let dcomp = DCompOverlayTarget::new(&gfx, window.hwnd())?;
            self.gpu = Some(GpuBundle {
                adapter: gfx.luid,
                gfx,
                _lease: lease,
                d2d_ctx,
                fonts,
                formats: None,
                window,
                dcomp,
                swap_chain: None,
            });
        }

        Ok(())
    }

    #[cfg(target_os = "windows")]
    fn draw_and_present(
        &mut self,
        spec: &OverlayFrameSpec,
        palette: &NativePalette,
    ) -> Result<(), GfxError> {
        self.ensure_gpu_ready(&spec.monitor)?;
        let gpu = self.gpu.as_mut().ok_or(GfxError::NotInitialized)?;

        let desk = spec.monitor.desk;
        let w = desk.width().max(1) as u32;
        let h = desk.height().max(1) as u32;

        // Move/resize single SnapOverlay HWND to the active monitor physical rect.
        let mut need_commit = false;
        if gpu.window.bounds != desk {
            gpu.window.set_bounds(desk);
            need_commit = true;
        }

        match gpu.swap_chain.as_mut() {
            Some(sc) => {
                if sc.size() != (w, h) {
                    sc.resize(&gpu.d2d_ctx, w, h)?;
                    need_commit = true;
                }
            }
            None => {
                let sc = OverlaySwapChain::create(
                    &gpu.gfx,
                    &gpu.d2d_ctx,
                    SwapChainConfig::transparent(w, h),
                )?;
                gpu.dcomp.set_swapchain(&sc)?;
                gpu.swap_chain = Some(sc);
                need_commit = true;
            }
        }

        let scale = spec.monitor.scale.clamp(0.5, 4.0);
        let text_scale = spec.monitor.text_scale.clamp(1.0, 2.25);
        let (ui_fmt, mono_fmt, key_fmt) = {
            let (u, m, k) = gpu.ensure_formats(scale, text_scale)?;
            (u.clone(), m.clone(), k.clone())
        };

        let opacity = self.motion.opacity().clamp(0.0, 1.0);
        let animated_rect = self
            .motion
            .current_rect_f()
            .unwrap_or_else(|| {
                let r = spec.target_rect;
                (r.left as f32, r.top as f32, r.right as f32, r.bottom as f32)
            });

        let sc = gpu.swap_chain.as_ref().unwrap();
        sc.begin_draw(&gpu.d2d_ctx)?;

        // Wrap body in a closure so `?` errors never bypass `end_draw_and_present` (`M7`).
        let draw_res = (|| -> Result<(), GfxError> {
            unsafe {
                gpu.d2d_ctx
                    .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                gpu.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));

                let origin_x = desk.left as f32;
                let origin_y = desk.top as f32;
                let frame_local = D2D_RECT_F {
                    left: animated_rect.0 - origin_x,
                    top: animated_rect.1 - origin_y,
                    right: animated_rect.2 - origin_x,
                    bottom: animated_rect.3 - origin_y,
                };

                let dims_text =
                    format!("{} × {}", spec.target_rect.width(), spec.target_rect.height());
                draw_obsidian_preview_frame(
                    &gpu.d2d_ctx,
                    &gpu.gfx.dwrite,
                    &gpu.fonts,
                    &mono_fmt,
                    palette,
                    frame_local,
                    &dims_text,
                    scale,
                    opacity,
                )?;

                if spec.show_picker {
                    if let Some(ref picker) = spec.picker_layout {
                        draw_obsidian_hud_pill(
                            &gpu.d2d_ctx,
                            &gpu.gfx.dwrite,
                            &gpu.fonts,
                            &ui_fmt,
                            &key_fmt,
                            palette,
                            picker,
                            origin_x,
                            origin_y,
                            &spec.picker_labels,
                            spec.selected_segment,
                            spec.hovered_action_segment,
                            spec.save_flash_active,
                            scale,
                            text_scale,
                            opacity,
                        )?;
                    }
                }
            }
            Ok(())
        })();

        let present_res = sc.end_draw_and_present(&gpu.d2d_ctx, 0);
        draw_res?;
        present_res?;

        if need_commit {
            gpu.dcomp.commit()?;
        }
        if !gpu.window.is_visible() {
            gpu.window.show_at_topmost_noactivate(desk);
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
unsafe fn make_brush(
    ctx: &ID2D1DeviceContext,
    color: Rgba,
) -> Result<ID2D1SolidColorBrush, GfxError> {
    ctx.CreateSolidColorBrush(&color.to_d2d(), None)
        .map_err(|e| GfxError::from_win32("CreateSolidColorBrush", e))
}

#[cfg(target_os = "windows")]
unsafe fn draw_soft_elevation_shadow(
    ctx: &ID2D1DeviceContext,
    rect: D2D_RECT_F,
    radius: f32,
    scale: f32,
    opacity: f32,
) -> Result<(), GfxError> {
    let layers = [
        (6.0 * scale, 10.0 * scale, 0.14 * opacity),
        (3.0 * scale, 5.0 * scale, 0.18 * opacity),
        (1.0 * scale, 2.0 * scale, 0.22 * opacity),
    ];
    for (spread, dy, alpha) in layers {
        let shadow_brush = make_brush(ctx, Rgba::new(0.0, 0.0, 0.0, alpha))?;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.left - spread,
                top: rect.top - spread * 0.4 + dy,
                right: rect.right + spread,
                bottom: rect.bottom + spread + dy,
            },
            radiusX: radius + spread * 0.5,
            radiusY: radius + spread * 0.5,
        };
        ctx.FillRoundedRectangle(&rr, &shadow_brush);
    }
    Ok(())
}

#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
unsafe fn draw_obsidian_preview_frame(
    ctx: &ID2D1DeviceContext,
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory5,
    fonts: &FontBank,
    mono_fmt: &IDWriteTextFormat,
    pal: &NativePalette,
    frame_rect: D2D_RECT_F,
    dims_text: &str,
    scale: f32,
    opacity: f32,
) -> Result<(), GfxError> {
    let fw = (frame_rect.right - frame_rect.left).max(0.0);
    let fh = (frame_rect.bottom - frame_rect.top).max(0.0);
    if fw < 2.0 || fh < 2.0 {
        return Ok(());
    }

    let r = (pal.radius_md * scale).min(fw * 0.5).min(fh * 0.5);
    let outer_rr = D2D1_ROUNDED_RECT {
        rect: frame_rect,
        radiusX: r,
        radiusY: r,
    };

    // Preview frame: fill accent @0.16, 1px outer border_strong, 2px inner accent @0.90.
    let fill_brush = make_brush(ctx, pal.accent.with_alpha(0.16 * opacity))?;
    let outer_stroke = make_brush(ctx, pal.border_strong.with_alpha(pal.border_strong.a * opacity))?;
    let inner_stroke = make_brush(ctx, pal.accent.with_alpha(0.90 * opacity))?;

    ctx.FillRoundedRectangle(&outer_rr, &fill_brush);
    ctx.DrawRoundedRectangle(&outer_rr, &outer_stroke, (1.0 * scale).max(1.0), None);

    let inset = (1.5 * scale).max(1.5);
    if fw > inset * 2.0 + 2.0 && fh > inset * 2.0 + 2.0 {
        let inner_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: frame_rect.left + inset,
                top: frame_rect.top + inset,
                right: frame_rect.right - inset,
                bottom: frame_rect.bottom - inset,
            },
            radiusX: (r - inset).max(0.0),
            radiusY: (r - inset).max(0.0),
        };
        ctx.DrawRoundedRectangle(&inner_rr, &inner_stroke, (2.0 * scale).max(2.0), None);
    }

    // Bottom-center tabular dims chip inside frame (JetBrains Mono 12 * scale * text_scale).
    if fw >= 80.0 * scale && fh >= 48.0 * scale {
        let (tw, th) = measure_text_size(dwrite, dims_text, mono_fmt)?;
        let chip_pad_x = 12.0 * scale;
        let chip_pad_y = 6.0 * scale;
        let chip_w = (tw + chip_pad_x * 2.0).min((fw - 16.0 * scale).max(64.0));
        let chip_h = th + chip_pad_y * 2.0;
        let chip_l = (frame_rect.left + frame_rect.right - chip_w) * 0.5;
        let chip_b = frame_rect.bottom - 14.0 * scale;
        let chip_t = (chip_b - chip_h).max(frame_rect.top + 8.0 * scale);
        let chip_rect = D2D_RECT_F {
            left: chip_l,
            top: chip_t,
            right: chip_l + chip_w,
            bottom: chip_t + chip_h,
        };
        let chip_r = pal.radius_sm * scale;

        draw_soft_elevation_shadow(ctx, chip_rect, chip_r, scale * 0.6, opacity)?;
        let chip_rr = D2D1_ROUNDED_RECT {
            rect: chip_rect,
            radiusX: chip_r,
            radiusY: chip_r,
        };
        let chip_bg = make_brush(ctx, pal.bg_elevated.with_alpha(0.92 * opacity))?;
        let chip_border = make_brush(
            ctx,
            pal.border_hairline.with_alpha(pal.border_hairline.a * opacity),
        )?;
        let chip_ink = make_brush(ctx, pal.ink_primary.with_alpha(opacity))?;

        ctx.FillRoundedRectangle(&chip_rr, &chip_bg);
        ctx.DrawRoundedRectangle(&chip_rr, &chip_border, (1.0 * scale).max(1.0), None);

        let layout = fonts.create_layout(dwrite, dims_text, mono_fmt, chip_w, chip_h, true)?;
        ctx.DrawTextLayout(
            D2D_POINT_2F {
                x: chip_rect.left,
                y: chip_rect.top,
            },
            &layout,
            &chip_ink,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
    }

    Ok(())
}

#[cfg(target_os = "windows")]
#[allow(clippy::too_many_arguments)]
unsafe fn draw_obsidian_hud_pill(
    ctx: &ID2D1DeviceContext,
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory5,
    fonts: &FontBank,
    ui_fmt: &IDWriteTextFormat,
    key_fmt: &IDWriteTextFormat,
    pal: &NativePalette,
    picker: &PickerLayout,
    origin_x: f32,
    origin_y: f32,
    labels: &[String; 4],
    selected_segment: u8,
    hovered_action_segment: bool,
    save_flash_active: bool,
    scale: f32,
    text_scale: f32,
    opacity: f32,
) -> Result<(), GfxError> {
    let pill_rect = D2D_RECT_F {
        left: picker.rect.left as f32 - origin_x,
        top: picker.rect.top as f32 - origin_y,
        right: picker.rect.right as f32 - origin_x,
        bottom: picker.rect.bottom as f32 - origin_y,
    };
    let pill_h = (pill_rect.bottom - pill_rect.top).max(1.0);
    let pill_r = (pal.radius_lg.max(12.0) * scale).min(pill_h * 0.5);

    draw_soft_elevation_shadow(ctx, pill_rect, pill_r, scale, opacity)?;

    let pill_rr = D2D1_ROUNDED_RECT {
        rect: pill_rect,
        radiusX: pill_r,
        radiusY: pill_r,
    };
    let pill_bg = make_brush(ctx, pal.bg_elevated.with_alpha(0.94 * opacity))?;
    let pill_border = make_brush(
        ctx,
        pal.border_hairline.with_alpha(pal.border_hairline.a * opacity),
    )?;
    ctx.FillRoundedRectangle(&pill_rr, &pill_bg);
    ctx.DrawRoundedRectangle(&pill_rr, &pill_border, (1.0 * scale).max(1.0), None);

    let sel_bg = make_brush(ctx, pal.accent_btn.with_alpha(opacity))?;
    let soft_sel_bg = make_brush(ctx, pal.bg_surface_2.with_alpha(0.82 * opacity))?;
    let sel_ink = make_brush(ctx, pal.ink_on_accent.with_alpha(opacity))?;
    let idle_ink = make_brush(ctx, pal.ink_primary.with_alpha(opacity))?;

    let pad_y = (picker.segments[0].top - picker.rect.top).max(0) as f32;
    let seg_r = (pill_r - pad_y).max(pal.radius_sm * scale);

    // Draw the 3 primary mode segments (indices 0..=2).
    for i in 0..3 {
        let s = picker.segments[i];
        let seg_rect = D2D_RECT_F {
            left: s.left as f32 - origin_x,
            top: s.top as f32 - origin_y,
            right: s.right as f32 - origin_x,
            bottom: s.bottom as f32 - origin_y,
        };
        let sw = (seg_rect.right - seg_rect.left).max(1.0);
        let sh = (seg_rect.bottom - seg_rect.top).max(1.0);

        let is_selected = i == selected_segment as usize;
        if is_selected {
            let rr = D2D1_ROUNDED_RECT {
                rect: seg_rect,
                radiusX: seg_r.min(sh * 0.5),
                radiusY: seg_r.min(sh * 0.5),
            };
            if hovered_action_segment {
                ctx.FillRoundedRectangle(&rr, &soft_sel_bg);
            } else {
                ctx.FillRoundedRectangle(&rr, &sel_bg);
            }
        }

        let layout = fonts.create_layout(dwrite, &labels[i], ui_fmt, sw, sh, false)?;
        let ink = if is_selected && !hovered_action_segment {
            &sel_ink
        } else {
            &idle_ink
        };
        ctx.DrawTextLayout(
            D2D_POINT_2F {
                x: seg_rect.left,
                y: seg_rect.top,
            },
            &layout,
            ink,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        );
    }

    // 1px hairline visual divider separating mode segments (0..=2) from save-action segment (3).
    let seg_top_f = picker.segments[0].top as f32 - origin_y;
    let seg_bot_f = picker.segments[0].bottom as f32 - origin_y;
    let div_inset = (6.0 * scale).min((seg_bot_f - seg_top_f) * 0.25);
    let div_x = (picker.divider_x as f32 - origin_x) + 0.5;
    if picker.segments[3].left > picker.segments[2].right && seg_bot_f - seg_top_f > div_inset * 2.0
    {
        let div_brush = make_brush(
            ctx,
            pal.border_hairline
                .with_alpha((pal.border_hairline.a * 1.35).min(0.42) * opacity),
        )?;
        ctx.DrawLine(
            D2D_POINT_2F {
                x: div_x,
                y: seg_top_f + div_inset,
            },
            D2D_POINT_2F {
                x: div_x,
                y: seg_bot_f - div_inset,
            },
            &div_brush,
            (1.0 * scale).max(1.0),
            None,
        );
    }

    // 4th compact action segment (`Запомнить` / `Обновить` / `Сохранено` + subtle `S` badge).
    let s3 = picker.segments[3];
    let seg3_rect = D2D_RECT_F {
        left: s3.left as f32 - origin_x,
        top: s3.top as f32 - origin_y,
        right: s3.right as f32 - origin_x,
        bottom: s3.bottom as f32 - origin_y,
    };
    let sw3 = (seg3_rect.right - seg3_rect.left).max(1.0);
    let sh3 = (seg3_rect.bottom - seg3_rect.top).max(1.0);
    let seg3_rr = D2D1_ROUNDED_RECT {
        rect: seg3_rect,
        radiusX: seg_r.min(sh3 * 0.5),
        radiusY: seg_r.min(sh3 * 0.5),
    };

    if hovered_action_segment {
        ctx.FillRoundedRectangle(&seg3_rr, &sel_bg);
    } else if save_flash_active {
        let flash_bg = make_brush(ctx, pal.accent.with_alpha(0.22 * opacity))?;
        let flash_border = make_brush(ctx, pal.accent.with_alpha(0.62 * opacity))?;
        ctx.FillRoundedRectangle(&seg3_rr, &flash_bg);
        ctx.DrawRoundedRectangle(&seg3_rr, &flash_border, (1.0 * scale).max(1.0), None);
    } else {
        let action_idle_bg = make_brush(ctx, pal.bg_surface_2.with_alpha(0.42 * opacity))?;
        ctx.FillRoundedRectangle(&seg3_rr, &action_idle_bg);
    }

    let label3 = &labels[3];
    let (label_w, _) = measure_text_size(dwrite, label3, ui_fmt).unwrap_or((sw3, sh3));
    let label_ink = if hovered_action_segment {
        &sel_ink
    } else {
        &idle_ink
    };

    if save_flash_active {
        // Accent-tinted vector checkmark + `Сохранено` (no `S` badge during flash).
        let icon_sz = (12.0 * scale * text_scale.sqrt()).min(sh3 - 8.0 * scale).max(8.0);
        let gap = 5.0 * scale;
        let text_box_w = label_w + 4.0 * scale;
        let total_w = icon_sz + gap + text_box_w;
        if total_w <= sw3 - 8.0 * scale {
            let start_x = seg3_rect.left + (sw3 - total_w) * 0.5;
            let icon_y = seg3_rect.top + (sh3 - icon_sz) * 0.5;
            let check_brush = if hovered_action_segment {
                make_brush(ctx, pal.ink_on_accent.with_alpha(opacity))?
            } else {
                make_brush(ctx, pal.accent.with_alpha(opacity))?
            };
            let sw = (1.6 * scale).max(1.4);
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: start_x + icon_sz * 0.14,
                    y: icon_y + icon_sz * 0.54,
                },
                D2D_POINT_2F {
                    x: start_x + icon_sz * 0.42,
                    y: icon_y + icon_sz * 0.80,
                },
                &check_brush,
                sw,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: start_x + icon_sz * 0.42,
                    y: icon_y + icon_sz * 0.80,
                },
                D2D_POINT_2F {
                    x: start_x + icon_sz * 0.88,
                    y: icon_y + icon_sz * 0.22,
                },
                &check_brush,
                sw,
                None,
            );
            let clamped_w = text_box_w.min((seg3_rect.right - (start_x + icon_sz + gap)).max(1.0));
            let layout = fonts.create_layout(dwrite, label3, ui_fmt, clamped_w, sh3, false)?;
            ctx.DrawTextLayout(
                D2D_POINT_2F {
                    x: start_x + icon_sz + gap,
                    y: seg3_rect.top,
                },
                &layout,
                label_ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        } else {
            let layout = fonts.create_layout(dwrite, label3, ui_fmt, sw3, sh3, false)?;
            ctx.DrawTextLayout(
                D2D_POINT_2F {
                    x: seg3_rect.left,
                    y: seg3_rect.top,
                },
                &layout,
                label_ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    } else {
        // `Запомнить` / `Обновить` + subtle compact `[S]` keycap badge.
        let (s_tw, s_th) = measure_text_size(dwrite, "S", key_fmt).unwrap_or((8.0 * scale, 12.0 * scale));
        let badge_w = (s_tw + 10.0 * scale).max(18.0 * scale);
        let badge_h = (s_th + 4.0 * scale)
            .max(18.0 * scale)
            .min((sh3 - 8.0 * scale).max(12.0));
        let badge_gap = 6.0 * scale;
        let text_box_w = label_w + 4.0 * scale;
        let total_w = text_box_w + badge_gap + badge_w;

        if total_w <= sw3 - 8.0 * scale {
            let start_x = seg3_rect.left + (sw3 - total_w) * 0.5;
            let layout = fonts.create_layout(dwrite, label3, ui_fmt, text_box_w, sh3, false)?;
            ctx.DrawTextLayout(
                D2D_POINT_2F {
                    x: start_x,
                    y: seg3_rect.top,
                },
                &layout,
                label_ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );

            let bx = start_x + text_box_w + badge_gap;
            let by = seg3_rect.top + (sh3 - badge_h) * 0.5;
            let badge_rect = D2D_RECT_F {
                left: bx,
                top: by,
                right: bx + badge_w,
                bottom: by + badge_h,
            };
            let badge_r = (pal.radius_sm * 0.65 * scale).min(badge_h * 0.45);
            let badge_rr = D2D1_ROUNDED_RECT {
                rect: badge_rect,
                radiusX: badge_r,
                radiusY: badge_r,
            };
            let (badge_bg, badge_border, badge_ink) = if hovered_action_segment {
                (
                    make_brush(ctx, pal.ink_on_accent.with_alpha(0.16 * opacity))?,
                    make_brush(ctx, pal.ink_on_accent.with_alpha(0.32 * opacity))?,
                    make_brush(ctx, pal.ink_on_accent.with_alpha(0.95 * opacity))?,
                )
            } else {
                (
                    make_brush(ctx, pal.bg_surface_2.with_alpha(0.92 * opacity))?,
                    make_brush(
                        ctx,
                        pal.border_hairline.with_alpha(pal.border_hairline.a * opacity),
                    )?,
                    make_brush(ctx, pal.ink_secondary.with_alpha(opacity))?,
                )
            };
            ctx.FillRoundedRectangle(&badge_rr, &badge_bg);
            ctx.DrawRoundedRectangle(&badge_rr, &badge_border, (1.0 * scale).max(1.0), None);
            let key_layout = fonts.create_layout(dwrite, "S", key_fmt, badge_w, badge_h, false)?;
            ctx.DrawTextLayout(
                D2D_POINT_2F { x: bx, y: by },
                &key_layout,
                &badge_ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        } else {
            let layout = fonts.create_layout(dwrite, label3, ui_fmt, sw3, sh3, false)?;
            ctx.DrawTextLayout(
                D2D_POINT_2F {
                    x: seg3_rect.left,
                    y: seg3_rect.top,
                },
                &layout,
                label_ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_out_curve_endpoints_and_monotonicity() {
        assert_eq!(ease_out_standard(0.0), 0.0);
        assert_eq!(ease_out_standard(1.0), 1.0);
        let mut prev = 0.0;
        for step in 1..=20 {
            let t = step as f32 / 20.0;
            let v = ease_out_standard(t);
            assert!(v >= prev, "non-monotonic ease-out at t={t}: {v} < {prev}");
            prev = v;
        }
        // Standard ease-out accelerates rapidly at start.
        assert!(ease_out_standard(0.25) > 0.45);
    }

    #[test]
    fn overlay_motion_respects_reduced_motion_and_continuous_vs_discrete_jumps() {
        let t0 = Instant::now();
        let r0 = PixelRect::new(100, 100, 1100, 900);
        let r1 = PixelRect::new(500, 100, 1500, 900);
        let r2 = PixelRect::new(500, 0, 1500, 1500);

        // Reduced motion -> instant fade & instant jump
        let mut reduced = OverlayMotion::default();
        reduced.begin_show(r0, 1.0, true, t0);
        assert!(!reduced.is_animating());
        assert_eq!(reduced.opacity(), 1.0);
        reduced.update_target(r2, true, 1.0, true, t0);
        assert!(!reduced.is_animating());
        assert_eq!(reduced.current_rect_f(), Some((500.0, 0.0, 1500.0, 1500.0)));

        // Normal motion -> smooth 90ms fade & 110ms discrete jump, immediate continuous follow
        let mut anim = OverlayMotion::default();
        anim.begin_show(r0, 1.0, false, t0);
        assert!(anim.is_animating());
        assert!(anim.opacity() < 0.5);

        // Continuous follow snaps immediately (no laggy chase)
        anim.update_target(r1, false, 1.0, false, t0 + Duration::from_millis(20));
        assert_eq!(anim.current_rect_f(), Some((500.0, 100.0, 1500.0, 900.0)));

        // Fade settles after 90ms
        let still = anim.sample(t0 + Duration::from_millis(100));
        assert!(!still);
        assert_eq!(anim.opacity(), 1.0);

        // Discrete jump interpolates smoothly over 110ms
        let t_jump = t0 + Duration::from_millis(100);
        anim.update_target(r2, true, 1.0, false, t_jump);
        assert!(anim.is_animating());
        assert!(anim.sample(t_jump + Duration::from_millis(45)));
        let mid = anim.current_rect_f().unwrap();
        assert!(mid.1 < 100.0 && mid.1 > 0.0);
        assert!(mid.3 > 900.0 && mid.3 < 1500.0);

        assert!(!anim.sample(t_jump + Duration::from_millis(120)));
        assert_eq!(anim.current_rect_f(), Some((500.0, 0.0, 1500.0, 1500.0)));
    }

    #[test]
    fn four_segment_hud_layout_scales_cleanly_with_divider_at_high_dpi_and_text_scale() {
        let _shared = crate::native_gfx::device_pool::pool_test_rwlock()
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let mut overlay = SnapOverlay::new();
        let mut mon = SnapMonitor::new(
            1,
            PixelRect::new(0, 0, 3840, 1600),
            PixelRect::new(0, 0, 3840, 1548),
            144,
        );
        mon.text_scale = 2.0;

        for action in ["Запомнить", "Обновить", "Сохранено"] {
            let labels = [
                "Мой вариант · Chrome".to_string(),
                "Неполная высота".to_string(),
                "Полная высота".to_string(),
                action.to_string(),
            ];
            let layout = overlay.measure_picker_layout(&mon, &labels);
            assert!(mon.work.covers(layout.rect));
            assert!(layout.segments[0].right < layout.segments[1].left);
            assert!(layout.segments[1].right < layout.segments[2].left);
            assert!(layout.segments[2].right < layout.divider_x);
            assert!(layout.divider_x < layout.segments[3].left);
            assert!(layout.segments[3].width() > 132);
        }
        overlay.trim_resources();
    }
}
