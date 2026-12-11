//! Per-monitor non-activating DirectComposition/Direct2D screenshot overlays (`PrismBar.ShotOverlay`),
//! click-through confirmation/error chip (`PrismBar.ShotChip`), VSync cursor polling, lazy
//! cursor-monitor block readback, 30 s VRAM TTL cleanup, and 6-layer dismissal watchdogs
//! (Blueprint §3.1–3.4, §3.9, D4, D5).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HWND, POINT};
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap1, ID2D1DeviceContext};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, LoadCursorW, SetCursor, SetForegroundWindow, HCURSOR, IDC_ARROW, IDC_CROSS,
    IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::coordinator::PixelRect;
use crate::native_gfx::device_pool::{acquire, AdapterKey, GfxDevice, GfxLease, GfxOwner};
use crate::native_gfx::display_map::{chrome_px, DisplayInfo};
use crate::native_gfx::dwrite_fonts::{load_bundled_fonts, FontBank};
use crate::native_gfx::overlay_window::{
    DCompOverlayTarget, OverlaySwapChain, OverlayWindow, OverlayWindowKind, SwapChainConfig,
};
use crate::native_gfx::theme_bridge::{current as current_palette, NativePalette};
use crate::native_gfx::GfxError;
use crate::native_input;
use crate::screenshotter::blocks::Frame as BlocksFrame;
use crate::screenshotter::commit;
use crate::screenshotter::gpucap::{CapturedDesktop, SESSION_TEXTURE_TTL};
use crate::screenshotter::render::{
    bake_blurred_bitmap, bind_frozen_bitmap, compute_idle_pill_layout, format_blocks_pill_label,
    measure_shot_chip_size, render_shot_chip, ShotChipTone, ShotRenderState, ShotRenderer,
};
use crate::screenshotter::session::{
    hit_test_resize_handle, CommitAction, CursorStyle, Modifiers, MouseButton, PillLayout,
    ResizeHandle, SessionEffects, SessionInput, SessionPhase, ShotSessionMachine,
};
use crate::screenshotter::winlist::{WindowCaptureShape, WindowRectItem};
use crate::tools_config::{CaptureMode, ScreenshotSettings};

/// Duration of the native click-through «Скопировано» / error toast chip (Blueprint §3.2).
pub const SHOT_CHIP_DURATION: Duration = Duration::from_millis(900);

/// 5-minute idle input watchdog automatically cancelling stuck capture sessions (Blueprint §1.7).
pub const SESSION_IDLE_WATCHDOG: Duration = Duration::from_secs(300);

/// Event captured inside `overlay_wnd_proc` and drained cleanly on the `prismbar-shot` loop
/// with zero `&mut` re-entrancy hazard.
#[derive(Debug, Clone, Copy)]
struct OverlayWndEvent {
    hwnd: isize,
    msg: u32,
    wparam: usize,
    lparam: isize,
}

thread_local! {
    static PENDING_OVERLAY_EVENTS: RefCell<Vec<OverlayWndEvent>> = const { RefCell::new(Vec::new()) };
    static CURRENT_CURSOR_STYLE: Cell<CursorStyle> = const { Cell::new(CursorStyle::Crosshair) };
    static CROSSHAIR_LINES_ACTIVE: Cell<bool> = const { Cell::new(true) };
}

fn overlay_wnd_proc(
    hwnd: isize,
    msg: u32,
    wparam: usize,
    lparam: isize,
    _userdata: isize,
) -> Option<isize> {
    if msg == WM_SETCURSOR {
        let style = CURRENT_CURSOR_STYLE.with(Cell::get);
        apply_win32_cursor(style);
        return Some(1);
    }
    match msg {
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP
        | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MOUSEWHEEL | WM_KEYDOWN | WM_KEYUP
        | WM_SYSKEYDOWN | WM_SYSKEYUP => {
            PENDING_OVERLAY_EVENTS.with(|q| {
                q.borrow_mut().push(OverlayWndEvent {
                    hwnd,
                    msg,
                    wparam,
                    lparam,
                });
            });
            Some(0)
        }
        _ => None,
    }
}

fn apply_win32_cursor(style: CursorStyle) {
    // When full-screen crosshair guides are enabled, hide the coarse system IDC_CROSS reticle
    // so only our crisp accent-lit guides mark the cursor intersection. Keep standard cursors
    // over the top pill (Arrow) and resize/move handles, and fall back to IDC_CROSS only if
    // the user explicitly disabled crosshair guides.
    if style == CursorStyle::Crosshair && CROSSHAIR_LINES_ACTIVE.with(Cell::get) {
        unsafe {
            SetCursor(HCURSOR::default());
        }
        return;
    }
    let id = match style {
        CursorStyle::Crosshair => IDC_CROSS,
        CursorStyle::Arrow => IDC_ARROW,
        CursorStyle::Move => IDC_SIZEALL,
        CursorStyle::SizeNs => IDC_SIZENS,
        CursorStyle::SizeEw => IDC_SIZEWE,
        CursorStyle::SizeNwSe => IDC_SIZENWSE,
        CursorStyle::SizeNeSw => IDC_SIZENESW,
    };
    unsafe {
        if let Ok(cur) = LoadCursorW(None, id) {
            SetCursor(cur);
        }
    }
}

pub fn query_async_modifiers() -> Modifiers {
    // Combine hook-tracked physical modifiers (`C1`/`H2`) with OS async state so swallowed
    // modifier key-downs during an active screenshot session are NEVER overwritten with `false`.
    let hm = crate::native_input::current_hook_modifiers();
    unsafe {
        Modifiers {
            ctrl: hm.ctrl || (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0,
            alt: hm.alt || (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0,
            shift: hm.shift || (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0,
            win: hm.win
                || ((GetAsyncKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0)
                || ((GetAsyncKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0),
        }
    }
}

pub fn query_cursor_pos() -> (i32, i32) {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            (pt.x, pt.y)
        } else {
            (0, 0)
        }
    }
}

/// Outcome returned by [`ShotOverlayHost`] step methods so `mod.rs` executes commit/warm/cancel.
#[derive(Debug, Default)]
pub struct OverlayOutcome {
    pub commit: Option<(CommitAction, PixelRect)>,
    pub commit_shape: Option<WindowCaptureShape>,
    pub cancelled: bool,
    pub speculative_warm_editor: bool,
    pub device_lost: bool,
}

impl OverlayOutcome {
    fn merge(&mut self, other: Self) {
        if other.commit.is_some() {
            self.commit = other.commit;
            self.commit_shape = other.commit_shape;
        }
        self.cancelled |= other.cancelled;
        self.speculative_warm_editor |= other.speculative_warm_editor;
        self.device_lost |= other.device_lost;
    }
}

struct MonitorOverlay {
    display: DisplayInfo,
    adapter: AdapterKey,
    frozen_bitmap: Option<ID2D1Bitmap1>,
    blurred_bitmap: Option<ID2D1Bitmap1>,
    swap_chain: Option<OverlaySwapChain>,
    fonts: FontBank,
    d2d_ctx: ID2D1DeviceContext,
    dcomp: DCompOverlayTarget,
    window: OverlayWindow,
    device: Arc<GfxDevice>,
    // Declared LAST so all D2D/DComp/swapchain COM resources drop BEFORE GfxLease::drop trims VRAM (`M5`).
    _lease: GfxLease,
    tex_width: u32,
    tex_height: u32,
    blur_attempted: bool,
    frame_token_held: bool,
    dirty: bool,
}

impl MonitorOverlay {
    fn create_for_output(
        display: DisplayInfo,
        adapter: AdapterKey,
        device: Arc<GfxDevice>,
        lease: GfxLease,
    ) -> Result<Self, GfxError> {
        let window = OverlayWindow::create_with_handler(
            OverlayWindowKind::ShotOverlay,
            display.desk,
            Some(overlay_wnd_proc),
            0,
        )?;
        let d2d_ctx = device.create_d2d_context()?;
        let dcomp = DCompOverlayTarget::new(&device, window.hwnd())?;
        let fonts = load_bundled_fonts(&device.dwrite)?;

        Ok(Self {
            display,
            adapter,
            device,
            _lease: lease,
            window,
            dcomp,
            d2d_ctx,
            fonts,
            swap_chain: None,
            frozen_bitmap: None,
            blurred_bitmap: None,
            tex_width: 0,
            tex_height: 0,
            blur_attempted: false,
            frame_token_held: false,
            dirty: true,
        })
    }

    fn ensure_swap_chain(&mut self) -> Result<(), GfxError> {
        let w = self.display.desk.width().max(1) as u32;
        let h = self.display.desk.height().max(1) as u32;
        if let Some(ref mut sc) = self.swap_chain {
            if sc.size() != (w, h) {
                self.blurred_bitmap = None;
                self.blur_attempted = false;
                sc.resize(&self.d2d_ctx, w, h)?;
                self.dcomp.set_swapchain(sc)?;
                self.frame_token_held = false;
            }
            return Ok(());
        }

        let sc = OverlaySwapChain::create(
            &self.device,
            &self.d2d_ctx,
            SwapChainConfig::opaque_waitable(w, h),
        )?;
        self.dcomp.set_swapchain(&sc)?;
        self.swap_chain = Some(sc);
        self.frame_token_held = false;
        Ok(())
    }

    fn release_vram_resources(&mut self) {
        self.frozen_bitmap = None;
        self.blurred_bitmap = None;
        self.blur_attempted = false;
        unsafe {
            self.d2d_ctx.SetTarget(None);
        }
        let _ = self.dcomp.detach_content();
        self.swap_chain = None;
        self.frame_token_held = false;
        self.device.trim();
    }

    fn render_and_present(
        &mut self,
        pal: &NativePalette,
        state: &ShotRenderState,
        pill_layout: Option<PillLayout>,
        sync_interval: u32,
    ) -> Result<(), GfxError> {
        if self.frozen_bitmap.is_none() || self.swap_chain.is_none() {
            return Ok(());
        }

        // Lazily bake the 1/4-res GPU GaussianBlur + Saturation backdrop ONCE on the first
        // frame with a non-empty selection (idle hover stays crisp with zero capture latency!).
        let has_selection = state
            .selection_rect
            .is_some_and(|r| r.width() > 0 && r.height() > 0);
        if has_selection && self.blurred_bitmap.is_none() && !self.blur_attempted {
            self.blur_attempted = true;
            if let Some(ref bmp) = self.frozen_bitmap {
                self.blurred_bitmap = bake_blurred_bitmap(
                    &self.d2d_ctx,
                    bmp,
                    self.tex_width,
                    self.tex_height,
                    self.display.rotation,
                    self.display.desk.width().max(1) as u32,
                    self.display.desk.height().max(1) as u32,
                )
                .ok();
            }
        }

        let Some(ref bmp) = self.frozen_bitmap else {
            return Ok(());
        };
        let Some(ref sc) = self.swap_chain else {
            return Ok(());
        };

        // If we haven't already consumed the waitable semaphore token, try a non-blocking
        // consume so our token accounting stays balanced with DWM's VBlank signals.
        if !self.frame_token_held {
            if let Some(h) = sc.waitable_handle() {
                unsafe {
                    let _ = WaitForSingleObject(h, 0);
                }
            }
        }

        sc.begin_draw(&self.d2d_ctx)?;
        let draw_res = ShotRenderer::render_monitor(
            &self.d2d_ctx,
            &self.device.dwrite,
            &self.fonts,
            &self.display,
            bmp,
            self.blurred_bitmap.as_ref(),
            self.tex_width,
            self.tex_height,
            self.display.rotation,
            pal,
            state,
            pill_layout,
        );
        let present_res = sc.end_draw_and_present(&self.d2d_ctx, sync_interval);
        draw_res?;
        present_res?;
        self.frame_token_held = false;
        self.dirty = false;
        Ok(())
    }
}

struct ShotChipHost {
    adapter: AdapterKey,
    swap_chain: Option<OverlaySwapChain>,
    fonts: FontBank,
    d2d_ctx: ID2D1DeviceContext,
    dcomp: DCompOverlayTarget,
    window: OverlayWindow,
    device: Arc<GfxDevice>,
    // Declared LAST so COM resources drop BEFORE GfxLease::drop trims VRAM (`M5`).
    _lease: GfxLease,
    hide_at: Option<Instant>,
}

impl ShotChipHost {
    fn create(adapter: Option<AdapterKey>) -> Result<Self, GfxError> {
        let (device, lease) = acquire(adapter, GfxOwner::Screenshots)
            .or_else(|_| acquire(None, GfxOwner::Screenshots))?;
        let window = OverlayWindow::create(
            OverlayWindowKind::ShotChip,
            PixelRect::new(0, 0, 200, 48),
        )?;
        let d2d_ctx = device.create_d2d_context()?;
        let dcomp = DCompOverlayTarget::new(&device, window.hwnd())?;
        let fonts = load_bundled_fonts(&device.dwrite)?;
        Ok(Self {
            adapter: device.luid,
            device,
            _lease: lease,
            window,
            dcomp,
            d2d_ctx,
            fonts,
            swap_chain: None,
            hide_at: None,
        })
    }

    fn show(
        &mut self,
        display: &DisplayInfo,
        pal: &NativePalette,
        message: &str,
        tone: ShotChipTone,
    ) -> Result<(), GfxError> {
        let (w, h) = measure_shot_chip_size(&self.device.dwrite, &self.fonts, display, message)?;
        let work = display.work;
        let left = work.left + (work.width() - w as i32) / 2;
        let bottom_margin = chrome_px(20.0, display).round() as i32;
        let top = (work.bottom - h as i32 - bottom_margin).max(work.top + 8);
        let bounds = PixelRect::new(left, top, left + w as i32, top + h as i32);

        if let Some(ref mut sc) = self.swap_chain {
            if sc.size() != (w, h) {
                sc.resize(&self.d2d_ctx, w, h)?;
                self.dcomp.set_swapchain(sc)?;
            }
        } else {
            let sc = OverlaySwapChain::create(
                &self.device,
                &self.d2d_ctx,
                SwapChainConfig::transparent(w, h),
            )?;
            self.dcomp.set_swapchain(&sc)?;
            self.swap_chain = Some(sc);
        }

        if let Some(ref sc) = self.swap_chain {
            sc.begin_draw(&self.d2d_ctx)?;
            let draw_res = render_shot_chip(
                &self.d2d_ctx,
                &self.device.dwrite,
                &self.fonts,
                display,
                pal,
                w,
                h,
                message,
                tone,
            );
            let pres_res = sc.end_draw_and_present(&self.d2d_ctx, 0);
            draw_res?;
            pres_res?;
        }

        self.window.show_at_topmost_noactivate(bounds);
        self.hide_at = Some(Instant::now() + SHOT_CHIP_DURATION);
        Ok(())
    }

    fn hide(&mut self) {
        self.window.hide();
        self.hide_at = None;
    }

    fn release_vram(&mut self) {
        self.hide();
        unsafe {
            self.d2d_ctx.SetTarget(None);
        }
        let _ = self.dcomp.detach_content();
        self.swap_chain = None;
        self.device.trim();
    }
}

/// Manages all per-monitor `PrismBar.ShotOverlay` windows, the `ShotSessionMachine`, lazy
/// cursor-monitor block cache, VSync waitable handle, 30 s VRAM TTL, and `PrismBar.ShotChip`.
pub struct ShotOverlayHost {
    pub visible: bool,
    monitors: Vec<MonitorOverlay>,
    chip: Option<ShotChipHost>,
    session: ShotSessionMachine,
    desktop: Option<CapturedDesktop>,
    blocks_cache: HashMap<isize, BlocksFrame>,
    palette: Arc<NativePalette>,
    show_crosshair: bool,
    show_loupe: bool,
    activating_fallback: bool,
    active_resize_handle: Option<ResizeHandle>,
    last_blocks_pill_label: String,
    last_input_at: Instant,
    last_hook_wheel_at: Option<Instant>,
    vram_release_at: Option<Instant>,
}

impl Default for ShotOverlayHost {
    fn default() -> Self {
        Self::new()
    }
}

impl ShotOverlayHost {
    pub fn new() -> Self {
        Self {
            visible: false,
            monitors: Vec::new(),
            chip: None,
            session: ShotSessionMachine::new(),
            desktop: None,
            blocks_cache: HashMap::new(),
            palette: current_palette(),
            show_crosshair: true,
            show_loupe: false,
            activating_fallback: false,
            active_resize_handle: None,
            last_blocks_pill_label: String::new(),
            last_input_at: Instant::now(),
            last_hook_wheel_at: None,
            vram_release_at: None,
        }
    }

    pub fn is_session_active(&self) -> bool {
        self.visible && self.session.is_active()
    }

    pub fn overlay_hwnds(&self) -> Vec<isize> {
        let mut out: Vec<isize> = self.monitors.iter().map(|m| m.window.hwnd_raw()).collect();
        if let Some(ref chip) = self.chip {
            out.push(chip.window.hwnd_raw());
        }
        out
    }

    pub fn update_visual_prefs(&mut self, cfg: &ScreenshotSettings) {
        if self.show_crosshair != cfg.crosshair || self.show_loupe != cfg.loupe {
            self.show_crosshair = cfg.crosshair;
            self.show_loupe = cfg.loupe;
            CROSSHAIR_LINES_ACTIVE.with(|c| c.set(self.show_crosshair));
            self.mark_all_dirty();
        }
    }

    pub fn reload_theme(&mut self) {
        self.palette = current_palette();
        self.mark_all_dirty();
    }

    /// Starts a live capture session using `desktop` (GPU textures), pre-captured `windows`,
    /// and `cfg`. Renders frame 0 and presents all monitor overlays non-activatingly.
    ///
    /// For immediate modes (`CaptureMode::Monitor` / `CaptureMode::Window`), returns the
    /// commit rect immediately without ever showing an overlay!
    pub fn start_session(
        &mut self,
        mode: CaptureMode,
        cfg: &ScreenshotSettings,
        desktop: CapturedDesktop,
        windows: Vec<WindowRectItem>,
    ) -> Result<OverlayOutcome, GfxError> {
        self.show_crosshair = cfg.crosshair;
        self.show_loupe = cfg.loupe;
        self.palette = current_palette();
        self.blocks_cache.clear();
        self.active_resize_handle = None;
        self.last_blocks_pill_label.clear();
        self.vram_release_at = None;
        self.last_input_at = Instant::now();
        self.last_hook_wheel_at = None;

        // Clear any leftover window events from a prior session.
        PENDING_OVERLAY_EVENTS.with(|q| q.borrow_mut().clear());

        let cursor = query_cursor_pos();
        let displays: Vec<DisplayInfo> = desktop.outputs.iter().map(|o| o.display.clone()).collect();
        let fx = self
            .session
            .begin(mode, &cfg.after_select, displays, windows, cursor);

        self.desktop = Some(desktop);

        // Immediate commit modes (Monitor / Window) skip showing overlays altogether!
        if fx.commit.is_some() || fx.cancelled {
            return Ok(OverlayOutcome {
                commit: fx.commit,
                commit_shape: fx.commit_shape,
                cancelled: fx.cancelled,
                speculative_warm_editor: fx.speculative_warm_editor,
                device_lost: false,
            });
        }

        // Fallback activating mode ONLY when PrismBar's WH_KEYBOARD_LL thread is NOT alive!
        let hook_alive = native_input::HOOK_THREAD_ACTIVE.load(std::sync::atomic::Ordering::Acquire);
        self.activating_fallback = !hook_alive;

        self.sync_monitor_overlays()?;
        self.update_pill_layout_for_cursor();
        CROSSHAIR_LINES_ACTIVE.with(|c| c.set(self.show_crosshair));
        CURRENT_CURSOR_STYLE.with(|c| c.set(fx.cursor_style));
        apply_win32_cursor(fx.cursor_style);

        // Render frame 0 before showing windows so there is zero white/black flash.
        self.mark_all_dirty();
        self.render_dirty(1)?;

        // Show every monitor overlay topmost without stealing focus (D4).
        let cursor_mon = self.session.current_monitor().map(|d| d.hmonitor);
        let mut fallback_focus_hwnd: Option<HWND> = None;
        for mon in &mut self.monitors {
            mon.window.set_allow_activate(self.activating_fallback);
            mon.window.show_at_topmost_noactivate(mon.display.desk);
            if self.activating_fallback && Some(mon.display.hmonitor) == cursor_mon {
                fallback_focus_hwnd = Some(mon.window.hwnd());
            }
        }
        if let Some(hwnd) = fallback_focus_hwnd {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
        }

        self.visible = true;
        Ok(OverlayOutcome {
            commit: None,
            commit_shape: None,
            cancelled: false,
            speculative_warm_editor: fx.speculative_warm_editor,
            device_lost: false,
        })
    }

    /// Takes ownership of the frozen `CapturedDesktop` for `commit.rs` crop readback and
    /// immediately hides all overlays & schedules the 30 s VRAM release timer.
    pub fn end_session_and_take_desktop(&mut self) -> Option<CapturedDesktop> {
        self.hide_all();
        self.session.reset_to_idle();
        self.blocks_cache.clear();
        self.active_resize_handle = None;
        self.last_blocks_pill_label.clear();
        for mon in &mut self.monitors {
            mon.blurred_bitmap = None;
            mon.blur_attempted = false;
        }
        self.activating_fallback = false;
        self.vram_release_at = Some(Instant::now() + SESSION_TEXTURE_TTL);
        PENDING_OVERLAY_EVENTS.with(|q| q.borrow_mut().clear());
        self.desktop.take()
    }

    pub fn hide_all(&mut self) {
        for mon in &self.monitors {
            mon.window.hide();
        }
        self.visible = false;
    }

    /// Shows the compact native click-through `PrismBar.ShotChip` confirmation/error toast
    /// for 900 ms with ZERO WebView2 wakeup.
    pub fn show_toast_chip(
        &mut self,
        display: &DisplayInfo,
        message: &str,
        tone: ShotChipTone,
    ) {
        let pal = current_palette();
        let target_adapter = if display.adapter.is_zero() {
            None
        } else {
            Some(display.adapter)
        };
        let need_new = self
            .chip
            .as_ref()
            .is_none_or(|c| {
                !c._lease.is_current()
                    || !c.device.is_alive()
                    || (!display.adapter.is_zero() && c.adapter != display.adapter)
            });
        if need_new {
            self.chip = ShotChipHost::create(target_adapter).ok();
        }
        if let Some(ref mut chip) = self.chip {
            if chip.show(display, &pal, message, tone).is_err() {
                chip.hide();
            }
        }
    }

    /// Returns the VSync waitable handle to pass into `MsgWaitForMultipleObjectsEx` when
    /// an overlay session is active and a frame token is not already held.
    pub fn active_waitable_handle(&self) -> Option<HANDLE> {
        if !self.is_session_active() {
            return None;
        }
        let cur_hmon = self.session.current_monitor().map(|d| d.hmonitor);
        let mon = self
            .monitors
            .iter()
            .find(|m| Some(m.display.hmonitor) == cur_hmon)
            .or_else(|| self.monitors.first())?;
        if mon.frame_token_held {
            None
        } else {
            mon.swap_chain.as_ref().and_then(|sc| sc.waitable_handle())
        }
    }

    /// Records that `MsgWaitForMultipleObjectsEx` returned `WAIT_OBJECT_0` on the waitable handle,
    /// meaning we now hold a presentation token for the cursor monitor without blocking!
    pub fn notify_waitable_signaled(&mut self) {
        let cur_hmon = self.session.current_monitor().map(|d| d.hmonitor);
        let idx = self
            .monitors
            .iter()
            .position(|m| Some(m.display.hmonitor) == cur_hmon)
            .or_else(|| (!self.monitors.is_empty()).then_some(0));
        if let Some(i) = idx {
            self.monitors[i].frame_token_held = true;
        }
    }

    /// Computes the next message-loop wait timeout (ms) accounting for active VSync cursor polling,
    /// the 900 ms toast chip hide deadline, the 30 s VRAM TTL deadline, and the 5-min watchdog.
    pub fn next_wait_timeout_ms(&self) -> u32 {
        let now = Instant::now();
        let mut timeout = u32::MAX;

        if self.is_session_active() {
            let hz = self
                .session
                .current_monitor()
                .map(|d| d.refresh_hz)
                .unwrap_or(60.0)
                .clamp(30.0, 360.0);
            let frame_ms = (1000.0 / hz).floor().clamp(4.0, 16.0) as u32;
            timeout = timeout.min(frame_ms);

            let watchdog_left = SESSION_IDLE_WATCHDOG
                .saturating_sub(now.saturating_duration_since(self.last_input_at))
                .as_millis()
                .min(u32::MAX as u128) as u32;
            timeout = timeout.min(watchdog_left);
        }

        if let Some(ref chip) = self.chip {
            if let Some(hide_at) = chip.hide_at {
                let left = hide_at
                    .saturating_duration_since(now)
                    .as_millis()
                    .min(u32::MAX as u128) as u32;
                timeout = timeout.min(left);
            }
        }

        if let Some(release_at) = self.vram_release_at {
            let left = release_at
                .saturating_duration_since(now)
                .as_millis()
                .min(u32::MAX as u128) as u32;
            timeout = timeout.min(left);
        }

        timeout
    }

    /// Polls cursor movement, enforces the 5-min watchdog, hides expired toast chip, and checks
    /// whether the 30 s VRAM release timer expired (returning `true` when caller should also call
    /// `gpucap.release_session_textures()`).
    pub fn tick(&mut self) -> (OverlayOutcome, bool) {
        let mut outcome = OverlayOutcome::default();
        let now = Instant::now();

        // Hide toast chip after 900 ms
        if let Some(ref mut chip) = self.chip {
            if chip.hide_at.is_some_and(|t| now >= t) {
                chip.hide();
            }
        }

        // Release idle swapchains & frozen bitmaps 30 s after session end
        let mut vram_ttl_fired = false;
        if !self.visible {
            if self.vram_release_at.is_some_and(|t| now >= t) {
                self.vram_release_at = None;
                self.release_vram_resources();
                vram_ttl_fired = true;
            }
            return (outcome, vram_ttl_fired);
        }

        // 5-minute idle input watchdog (dismissal layer #6)
        if now.saturating_duration_since(self.last_input_at) >= SESSION_IDLE_WATCHDOG {
            let fx = self.session.handle_input(SessionInput::EmergencyCancel);
            outcome.merge(self.apply_effects(fx));
            return (outcome, false);
        }

        // Poll GetCursorPos (IL-independent, never routed through WH_MOUSE_LL!)
        let cur = query_cursor_pos();
        if cur != self.session.cursor {
            self.last_input_at = now;
            let mods = query_async_modifiers();
            let prev_mon = self.session.current_monitor().map(|d| d.hmonitor);
            let fx = self.session.handle_input(SessionInput::CursorMove {
                x: cur.0,
                y: cur.1,
                mods,
            });
            let new_mon = self.session.current_monitor().map(|d| d.hmonitor);
            if new_mon != prev_mon {
                self.update_pill_layout_for_cursor();
            }
            outcome.merge(self.apply_effects(fx));
        }

        // Render only when state/cursor/theme changed
        if self.is_session_active() && self.any_dirty() {
            if let Err(err) = self.render_dirty(1) {
                if err.is_device_lost() {
                    outcome.device_lost = true;
                    outcome.cancelled = true;
                }
            }
        }

        (outcome, vram_ttl_fired)
    }

    /// Drains all Win32 mouse/fallback-key events posted by `overlay_wnd_proc` during
    /// `DispatchMessageW` and processes them through `ShotSessionMachine`.
    pub fn drain_window_events(&mut self) -> OverlayOutcome {
        let events: Vec<OverlayWndEvent> =
            PENDING_OVERLAY_EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()));
        let mut outcome = OverlayOutcome::default();
        if !self.is_session_active() || events.is_empty() {
            return outcome;
        }

        let hook_alive = native_input::HOOK_THREAD_ACTIVE.load(std::sync::atomic::Ordering::Acquire);

        for ev in events {
            let Some(mon_desk) = self
                .monitors
                .iter()
                .find(|m| m.window.hwnd_raw() == ev.hwnd)
                .map(|m| m.display.desk)
            else {
                continue;
            };

            let mods = query_async_modifiers();
            let client_x = (ev.lparam & 0xFFFF) as u16 as i16 as i32;
            let client_y = ((ev.lparam >> 16) & 0xFFFF) as u16 as i16 as i32;
            let dx = mon_desk.left + client_x;
            let dy = mon_desk.top + client_y;

            let input = match ev.msg {
                WM_LBUTTONDOWN => Some(SessionInput::MouseDown {
                    button: MouseButton::Left,
                    x: dx,
                    y: dy,
                    mods,
                }),
                WM_LBUTTONUP => Some(SessionInput::MouseUp {
                    button: MouseButton::Left,
                    x: dx,
                    y: dy,
                    mods,
                }),
                WM_LBUTTONDBLCLK => Some(SessionInput::DoubleClick { x: dx, y: dy, mods }),
                WM_RBUTTONDOWN => Some(SessionInput::MouseDown {
                    button: MouseButton::Right,
                    x: dx,
                    y: dy,
                    mods,
                }),
                WM_RBUTTONUP => Some(SessionInput::MouseUp {
                    button: MouseButton::Right,
                    x: dx,
                    y: dy,
                    mods,
                }),
                WM_MBUTTONDOWN => Some(SessionInput::MouseDown {
                    button: MouseButton::Middle,
                    x: dx,
                    y: dy,
                    mods,
                }),
                WM_MBUTTONUP => Some(SessionInput::MouseUp {
                    button: MouseButton::Middle,
                    x: dx,
                    y: dy,
                    mods,
                }),
                WM_MOUSEWHEEL => {
                    // Dedup against LL hook ShotWheel (which always fires when hook thread is alive).
                    let recent_hook = self
                        .last_hook_wheel_at
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(35));
                    if hook_alive || recent_hook {
                        None
                    } else {
                        let delta = ((ev.wparam >> 16) & 0xFFFF) as u16 as i16 as i32;
                        let cur = query_cursor_pos();
                        Some(SessionInput::Wheel {
                            delta,
                            x: cur.0,
                            y: cur.1,
                            mods,
                        })
                    }
                }
                WM_KEYDOWN | WM_SYSKEYDOWN if self.activating_fallback => {
                    Some(SessionInput::KeyDown {
                        vk: (ev.wparam & 0xFFFF) as u16,
                        mods,
                    })
                }
                WM_KEYUP | WM_SYSKEYUP if self.activating_fallback => Some(SessionInput::KeyUp {
                    vk: (ev.wparam & 0xFFFF) as u16,
                    mods,
                }),
                _ => None,
            };

            if ev.msg == WM_LBUTTONDOWN && self.session.phase == SessionPhase::Adjusting {
                let scale = self
                    .monitors
                    .iter()
                    .find(|m| m.window.hwnd_raw() == ev.hwnd)
                    .map(|m| m.display.scale)
                    .unwrap_or(1.0);
                self.active_resize_handle = self
                    .session
                    .selection
                    .and_then(|sel| hit_test_resize_handle(sel, dx, dy, scale));
            }

            if let Some(inp) = input {
                self.last_input_at = Instant::now();
                let fx = self.session.handle_input(inp);
                if self.session.phase != SessionPhase::Dragging {
                    self.active_resize_handle = None;
                }
                outcome.merge(self.apply_effects(fx));
                if outcome.commit.is_some() || outcome.cancelled {
                    break;
                }
            }
        }

        if self.is_session_active() && self.any_dirty() {
            if let Err(err) = self.render_dirty(1) {
                if err.is_device_lost() {
                    outcome.device_lost = true;
                    outcome.cancelled = true;
                }
            }
        }

        outcome
    }

    /// Routes a keyboard or wheel event delivered via `WM_NATIVE_INPUT` (from Medium LL hook
    /// OR Elevated Helper relay) into `ShotSessionMachine`.
    pub fn handle_hook_key(&mut self, vk: u16, is_up: bool, mods: Modifiers) -> OverlayOutcome {
        if !self.is_session_active() {
            return OverlayOutcome::default();
        }
        self.last_input_at = Instant::now();
        let inp = if is_up {
            SessionInput::KeyUp { vk, mods }
        } else {
            SessionInput::KeyDown { vk, mods }
        };
        let fx = self.session.handle_input(inp);
        let mut outcome = self.apply_effects(fx);
        if self.is_session_active() && self.any_dirty() {
            if let Err(err) = self.render_dirty(1) {
                if err.is_device_lost() {
                    outcome.device_lost = true;
                    outcome.cancelled = true;
                }
            }
        }
        outcome
    }

    pub fn handle_hook_wheel(&mut self, delta: i32, x: i32, y: i32) -> OverlayOutcome {
        if !self.is_session_active() {
            return OverlayOutcome::default();
        }
        self.last_input_at = Instant::now();
        self.last_hook_wheel_at = Some(Instant::now());
        let mods = query_async_modifiers();
        let fx = self.session.handle_input(SessionInput::Wheel {
            delta,
            x,
            y,
            mods,
        });
        let mut outcome = self.apply_effects(fx);
        if self.is_session_active() && self.any_dirty() {
            if let Err(err) = self.render_dirty(1) {
                if err.is_device_lost() {
                    outcome.device_lost = true;
                    outcome.cancelled = true;
                }
            }
        }
        outcome
    }

    /// Releases all swapchains and frozen bitmaps after 30 s idle while keeping HWNDs ready.
    pub fn release_vram_resources(&mut self) {
        for mon in &mut self.monitors {
            mon.release_vram_resources();
        }
        if let Some(ref mut chip) = self.chip {
            chip.release_vram();
        }
    }

    /// Destroys all overlay windows, DComp targets, swapchains, chip, and GPU leases on
    /// service disable, display change, or `DXGI_ERROR_DEVICE_REMOVED`.
    pub fn teardown_all(&mut self) {
        self.hide_all();
        self.session.reset_to_idle();
        self.blocks_cache.clear();
        self.active_resize_handle = None;
        self.last_blocks_pill_label.clear();
        self.desktop = None;
        self.vram_release_at = None;
        for mon in &mut self.monitors {
            mon.release_vram_resources();
        }
        self.monitors.clear();
        if let Some(ref mut chip) = self.chip {
            chip.release_vram();
        }
        self.chip = None;
        PENDING_OVERLAY_EVENTS.with(|q| q.borrow_mut().clear());
    }

    // ======================= INTERNALS =======================

    fn apply_effects(&mut self, fx: SessionEffects) -> OverlayOutcome {
        let prev_cursor = CURRENT_CURSOR_STYLE.with(|c| {
            let old = c.get();
            c.set(fx.cursor_style);
            old
        });
        if prev_cursor != fx.cursor_style {
            apply_win32_cursor(fx.cursor_style);
        }

        if let Some(hmon) = fx.need_blocks_for_monitor {
            self.ensure_and_apply_blocks(hmon);
            self.mark_all_dirty();
        }
        self.sync_pill_label_if_needed();
        if fx.dirty {
            self.mark_all_dirty();
        }

        OverlayOutcome {
            commit: fx.commit,
            commit_shape: fx.commit_shape,
            cancelled: fx.cancelled,
            speculative_warm_editor: fx.speculative_warm_editor,
            device_lost: false,
        }
    }

    fn ensure_and_apply_blocks(&mut self, hmonitor: isize) {
        if !self.blocks_cache.contains_key(&hmonitor) {
            if let Some(ref desktop) = self.desktop {
                if let Some(out) = desktop.output_by_hmonitor(hmonitor) {
                    if let Ok(frame) = commit::readback_monitor_bgra(out) {
                        self.blocks_cache.insert(hmonitor, frame);
                    }
                }
            }
        }

        if let Some(frame) = self.blocks_cache.get(&hmonitor) {
            if let Some(mon_desk) = self
                .monitors
                .iter()
                .find(|m| m.display.hmonitor == hmonitor)
                .map(|m| m.display.desk)
            {
                let _ = self.session.apply_blocks_from_frame(hmonitor, mon_desk, frame);
            }
        }
    }

    fn sync_monitor_overlays(&mut self) -> Result<(), GfxError> {
        let Some(ref desktop) = self.desktop else {
            return Ok(());
        };

        // Check if existing MonitorOverlay instances match the exact output count, HMONITORs,
        // adapters, live devices, AND exact current Arc<GfxDevice> instance (`H5`).
        let matches_existing = self.monitors.len() == desktop.outputs.len()
            && self
                .monitors
                .iter()
                .zip(desktop.outputs.iter())
                .all(|(m, o)| {
                    m.display.hmonitor == o.hmonitor
                        && m.adapter == o.adapter
                        && m._lease.is_current()
                        && Arc::ptr_eq(&m.device, &o.device)
                        && m.device.is_alive()
                });

        if !matches_existing {
            for mon in &mut self.monitors {
                mon.release_vram_resources();
            }
            self.monitors.clear();

            for out in &desktop.outputs {
                let (device, lease) = acquire(Some(out.adapter), GfxOwner::Screenshots)?;
                let mo = MonitorOverlay::create_for_output(
                    out.display.clone(),
                    out.adapter,
                    device,
                    lease,
                )?;
                self.monitors.push(mo);
            }
        }

        for (mo, out) in self.monitors.iter_mut().zip(desktop.outputs.iter()) {
            mo.display = out.display.clone();
            mo.tex_width = out.tex_width;
            mo.tex_height = out.tex_height;
            mo.ensure_swap_chain()?;
            mo.blurred_bitmap = None;
            mo.blur_attempted = false;
            mo.frozen_bitmap = Some(bind_frozen_bitmap(&mo.d2d_ctx, &out.texture)?);
            mo.dirty = true;
        }

        Ok(())
    }

    fn blocks_level(&self) -> Option<(usize, usize)> {
        if !self.session.blocks_active() {
            return None;
        }
        let count = self.session.blocks_level_count();
        if count == 0 {
            return None;
        }
        Some((self.session.blocks_level_index() + 1, count))
    }

    fn sync_pill_label_if_needed(&mut self) {
        if self.session.phase != SessionPhase::Hover {
            return;
        }
        let desired = format_blocks_pill_label(self.session.blocks_active(), self.blocks_level());
        if desired != self.last_blocks_pill_label {
            self.update_pill_layout_for_cursor();
            self.mark_all_dirty();
        }
    }

    fn update_pill_layout_for_cursor(&mut self) {
        let blocks_label =
            format_blocks_pill_label(self.session.blocks_active(), self.blocks_level());
        let cur_hmon = self.session.current_monitor().map(|d| d.hmonitor);
        let layout: Option<PillLayout> = self
            .monitors
            .iter()
            .find(|m| Some(m.display.hmonitor) == cur_hmon)
            .and_then(|m| {
                compute_idle_pill_layout(&m.device.dwrite, &m.fonts, &m.display, &blocks_label)
                    .ok()
            });
        self.last_blocks_pill_label = blocks_label;
        self.session.set_pill_layout(layout);
    }

    fn mark_all_dirty(&mut self) {
        for m in &mut self.monitors {
            m.dirty = true;
        }
    }

    fn any_dirty(&self) -> bool {
        self.monitors.iter().any(|m| m.dirty)
    }

    fn render_dirty(&mut self, sync_interval: u32) -> Result<(), GfxError> {
        self.sync_pill_label_if_needed();
        if self.session.phase != SessionPhase::Dragging {
            self.active_resize_handle = None;
        }
        let hover_radii_px = self
            .session
            .hover_shape
            .as_ref()
            .map(WindowCaptureShape::hover_radii_px)
            .unwrap_or([0.0; 4]);
        let state = ShotRenderState {
            phase: self.session.phase,
            hover_rect: self.session.hover_rect,
            hover_radii_px,
            selection_rect: self.session.selection,
            cursor: self.session.cursor,
            show_crosshair: self.show_crosshair,
            show_loupe: self.show_loupe,
            blocks_active: self.session.blocks_active(),
            blocks_level: self.blocks_level(),
            active_handle: self.active_resize_handle,
            hovered_pill_button: self.session.hovered_pill_button,
            show_idle_pill: self.session.phase == SessionPhase::Hover,
        };
        let pill_layout = self.session.pill_layout();
        let pal = Arc::clone(&self.palette);

        for mon in &mut self.monitors {
            if mon.dirty {
                mon.render_and_present(&pal, &state, pill_layout, sync_interval)?;
            }
        }
        Ok(())
    }
}
