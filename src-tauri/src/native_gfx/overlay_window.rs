//! Native DirectComposition overlay HWND wrappers, hidden top-level `PrismBar.ToolsMsg`
//! message window, and swapchain + D2D target binding (Blueprint §1.3, D3, D4, D5).
//!
//! Invariants:
//! - `PrismBar.ToolsMsg` is a hidden top-level `WS_OVERLAPPED` window — NEVER `HWND_MESSAGE`
//!   (`AD-2`: message-only windows never receive `WM_DISPLAYCHANGE` / `WM_SETTINGCHANGE` /
//!   `TaskbarCreated` broadcasts).
//! - `PrismBar.SnapOverlay` and `PrismBar.ShotChip` are click-through (`WS_EX_TRANSPARENT`,
//!   `WM_NCHITTEST -> HTTRANSPARENT`), non-activating, topmost, no redirection bitmap.
//! - `PrismBar.ShotOverlay` is non-activating (`WS_EX_NOACTIVATE`, `WM_MOUSEACTIVATE ->
//!   MA_NOACTIVATE`), topmost, no redirection bitmap, receiving mouse events directly without
//!   ever stealing foreground focus (`D4`).
//! - Completely decoupled from `backdrop.rs` (WinRT `Windows.UI.Composition` STA).

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use windows::core::{Interface, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_CLASS_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM,
    LRESULT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap1, ID2D1DeviceContext, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1,
};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDesktopDevice, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
    DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGISurface, IDXGISwapChain1, IDXGISwapChain2, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, IsWindow, IsWindowVisible,
    LoadCursorW, PostMessageW, RegisterClassExW, SetCursor, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, CREATESTRUCTW, CS_DBLCLKS, GWLP_USERDATA, HTCLIENT, HTTRANSPARENT, HWND_TOPMOST,
    IDC_ARROW, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCCREATE,
    WM_NCDESTROY, WM_NCHITTEST, WM_SETCURSOR, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_OVERLAPPED,
    WS_POPUP,
};

use super::device_pool::GfxDevice;
use super::GfxError;
use crate::coordinator::PixelRect;

pub const SNAP_OVERLAY_CLASS: &str = "PrismBar.SnapOverlay";
pub const SHOT_OVERLAY_CLASS: &str = "PrismBar.ShotOverlay";
pub const SHOT_CHIP_CLASS: &str = "PrismBar.ShotChip";
pub const TOOLS_MSG_CLASS: &str = "PrismBar.ToolsMsg";

/// Optional message callback installed on a native overlay or `ToolsMsgWindow`.
/// Return `Some(lresult)` to handle the message, or `None` to fall through to default handling.
pub type WindowMsgCallback =
    fn(hwnd: isize, msg: u32, wparam: usize, lparam: isize, userdata: isize) -> Option<isize>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayWindowKind {
    SnapOverlay,
    ShotOverlay,
    ShotChip,
}

impl OverlayWindowKind {
    pub const fn class_name(self) -> &'static str {
        match self {
            Self::SnapOverlay => SNAP_OVERLAY_CLASS,
            Self::ShotOverlay => SHOT_OVERLAY_CLASS,
            Self::ShotChip => SHOT_CHIP_CLASS,
        }
    }

    pub const fn is_click_through(self) -> bool {
        matches!(self, Self::SnapOverlay | Self::ShotChip)
    }

    pub const fn style(self) -> WINDOW_STYLE {
        WS_POPUP
    }

    pub const fn ex_style(self) -> WINDOW_EX_STYLE {
        let base = WS_EX_TOOLWINDOW.0
            | WS_EX_NOACTIVATE.0
            | WS_EX_TOPMOST.0
            | WS_EX_NOREDIRECTIONBITMAP.0;
        if self.is_click_through() {
            WINDOW_EX_STYLE(base | WS_EX_TRANSPARENT.0)
        } else {
            WINDOW_EX_STYLE(base)
        }
    }
}

struct WindowState {
    kind: Option<OverlayWindowKind>,
    callback: Option<WindowMsgCallback>,
    userdata: isize,
    allow_activate: AtomicBool,
}

static SNAP_CLASS_REG: OnceLock<()> = OnceLock::new();
static SHOT_CLASS_REG: OnceLock<()> = OnceLock::new();
static CHIP_CLASS_REG: OnceLock<()> = OnceLock::new();
static MSG_CLASS_REG: OnceLock<()> = OnceLock::new();

fn ensure_class_registered(class_name: &str, with_dblclks: bool) -> Result<(), GfxError> {
    let cell = match class_name {
        SNAP_OVERLAY_CLASS => &SNAP_CLASS_REG,
        SHOT_OVERLAY_CLASS => &SHOT_CLASS_REG,
        SHOT_CHIP_CLASS => &CHIP_CLASS_REG,
        TOOLS_MSG_CLASS => &MSG_CLASS_REG,
        _ => {
            return register_class_once(class_name, with_dblclks);
        }
    };
    if cell.get().is_some() {
        return Ok(());
    }
    register_class_once(class_name, with_dblclks)?;
    let _ = cell.set(());
    Ok(())
}

fn register_class_once(class_name: &str, with_dblclks: bool) -> Result<(), GfxError> {
    let class_w = to_wide_nul(class_name);
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None)
            .map_err(|e| GfxError::from_win32("GetModuleHandleW", e))?
            .into();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: if with_dblclks {
                CS_DBLCLKS
            } else {
                Default::default()
            },
            lpfnWndProc: Some(native_window_proc),
            hInstance: hinst,
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        let atom = RegisterClassExW(&wc);
        if atom == 0 {
            let err = GetLastError();
            if err != ERROR_CLASS_ALREADY_EXISTS {
                return Err(GfxError::Win32(format!(
                    "RegisterClassExW({class_name}) failed: Win32 error {}",
                    err.0
                )));
            }
        }
    }
    Ok(())
}

unsafe extern "system" fn native_window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        if !cs.lpCreateParams.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowState;
    if msg == WM_NCDESTROY {
        if !state_ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = Box::from_raw(state_ptr);
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    if !state_ptr.is_null() {
        let state = &*state_ptr;
        // Enforce non-negotiable overlay hit-test & focus-protection invariants first.
        if let Some(kind) = state.kind {
            match msg {
                WM_NCHITTEST => {
                    if kind.is_click_through() {
                        return LRESULT(HTTRANSPARENT as isize);
                    }
                    return LRESULT(HTCLIENT as isize);
                }
                WM_MOUSEACTIVATE => {
                    if kind.is_click_through() || !state.allow_activate.load(Ordering::Acquire) {
                        return LRESULT(MA_NOACTIVATE as isize);
                    }
                }
                WM_ERASEBKGND => return LRESULT(1),
                _ => {}
            }
        }

        if let Some(cb) = state.callback {
            if let Some(ret) = cb(hwnd.0 as isize, msg, wparam.0, lparam.0, state.userdata) {
                return LRESULT(ret);
            }
        }

        // Neutral fallback cursor if a ShotOverlay callback declines to handle WM_SETCURSOR.
        if msg == WM_SETCURSOR && matches!(state.kind, Some(OverlayWindowKind::ShotOverlay)) {
            if let Ok(cur) = LoadCursorW(None, IDC_ARROW) {
                SetCursor(cur);
                return LRESULT(1);
            }
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub struct OverlayWindow {
    pub hwnd: isize,
    pub kind: OverlayWindowKind,
    pub bounds: PixelRect,
}

impl OverlayWindow {
    pub fn create(kind: OverlayWindowKind, bounds: PixelRect) -> Result<Self, GfxError> {
        Self::create_with_handler(kind, bounds, None, 0)
    }

    pub fn create_with_handler(
        kind: OverlayWindowKind,
        bounds: PixelRect,
        callback: Option<WindowMsgCallback>,
        userdata: isize,
    ) -> Result<Self, GfxError> {
        let with_dblclks = matches!(kind, OverlayWindowKind::ShotOverlay);
        ensure_class_registered(kind.class_name(), with_dblclks)?;

        let class_w = to_wide_nul(kind.class_name());
        let title_w = to_wide_nul(kind.class_name());
        let state = Box::new(WindowState {
            kind: Some(kind),
            callback,
            userdata,
            allow_activate: AtomicBool::new(false),
        });
        let state_raw = Box::into_raw(state);

        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None)
                .map_err(|e| {
                    let _ = Box::from_raw(state_raw);
                    GfxError::from_win32("GetModuleHandleW", e)
                })?
                .into();

            let hwnd = CreateWindowExW(
                kind.ex_style(),
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                kind.style(),
                bounds.left,
                bounds.top,
                bounds.width().max(1),
                bounds.height().max(1),
                HWND::default(),
                None,
                hinst,
                Some(state_raw as *const c_void),
            );

            match hwnd {
                Ok(h) if !h.0.is_null() => Ok(Self {
                    hwnd: h.0 as isize,
                    kind,
                    bounds,
                }),
                Ok(_) => {
                    let _ = Box::from_raw(state_raw);
                    Err(GfxError::Win32(format!(
                        "CreateWindowExW({}) returned null HWND",
                        kind.class_name()
                    )))
                }
                Err(e) => {
                    // WM_NCDESTROY may not have fired if CreateWindowExW failed before WM_NCCREATE.
                    let _ = Box::from_raw(state_raw);
                    Err(GfxError::from_win32("CreateWindowExW(overlay)", e))
                }
            }
        }
    }

    pub fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut c_void)
    }

    pub fn hwnd_raw(&self) -> isize {
        self.hwnd
    }

    /// Updates the per-window message handler on the owning thread.
    pub fn set_message_handler(&self, callback: Option<WindowMsgCallback>, userdata: isize) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd(), GWLP_USERDATA) as *mut WindowState;
            if !ptr.is_null() {
                (*ptr).callback = callback;
                (*ptr).userdata = userdata;
            }
        }
    }

    /// Allows activating fallback mode for `ShotOverlay` ONLY when the LL hook thread is dead
    /// (Blueprint §1.7). Default is `false` (strict `MA_NOACTIVATE`).
    pub fn set_allow_activate(&self, allow: bool) {
        if self.kind.is_click_through() {
            return;
        }
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd(), GWLP_USERDATA) as *mut WindowState;
            if !ptr.is_null() {
                (*ptr).allow_activate.store(allow, Ordering::Release);
            }
        }
    }

    pub fn show_topmost_noactivate(&self) {
        if self.hwnd == 0 {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd(),
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn show_at_topmost_noactivate(&mut self, bounds: PixelRect) {
        self.bounds = bounds;
        if self.hwnd == 0 {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd(),
                HWND_TOPMOST,
                bounds.left,
                bounds.top,
                bounds.width().max(1),
                bounds.height().max(1),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn set_bounds(&mut self, bounds: PixelRect) {
        self.bounds = bounds;
        if self.hwnd == 0 {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd(),
                HWND::default(),
                bounds.left,
                bounds.top,
                bounds.width().max(1),
                bounds.height().max(1),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub fn hide(&self) {
        if self.hwnd == 0 {
            return;
        }
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_HIDE);
        }
    }

    pub fn is_visible(&self) -> bool {
        if self.hwnd == 0 {
            return false;
        }
        unsafe { IsWindowVisible(self.hwnd()).as_bool() }
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            unsafe {
                let h = self.hwnd();
                if IsWindow(h).as_bool() {
                    let _ = DestroyWindow(h);
                }
            }
            self.hwnd = 0;
        }
    }
}

/// Hidden top-level `WS_OVERLAPPED` message sink window (`PrismBar.ToolsMsg`) — NEVER
/// `HWND_MESSAGE` (`AD-2`), so it receives `WM_DISPLAYCHANGE`, `WM_SETTINGCHANGE`,
/// `WM_WTSSESSION_CHANGE`, clipboard messages, and posted `WM_NATIVE_INPUT` / `WM_APP_THEME`.
pub struct ToolsMsgWindow {
    pub hwnd: isize,
}

impl ToolsMsgWindow {
    pub fn create(title: &str) -> Result<Self, GfxError> {
        Self::create_with_handler(title, None, 0)
    }

    pub fn create_with_handler(
        title: &str,
        callback: Option<WindowMsgCallback>,
        userdata: isize,
    ) -> Result<Self, GfxError> {
        ensure_class_registered(TOOLS_MSG_CLASS, false)?;
        let class_w = to_wide_nul(TOOLS_MSG_CLASS);
        let title_w = to_wide_nul(title);

        let state = Box::new(WindowState {
            kind: None,
            callback,
            userdata,
            allow_activate: AtomicBool::new(false),
        });
        let state_raw = Box::into_raw(state);

        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None)
                .map_err(|e| {
                    let _ = Box::from_raw(state_raw);
                    GfxError::from_win32("GetModuleHandleW", e)
                })?
                .into();

            // Top-level hidden WS_OVERLAPPED (hwndParent = NULL, NOT HWND_MESSAGE!).
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0),
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                HWND::default(),
                None,
                hinst,
                Some(state_raw as *const c_void),
            );

            match hwnd {
                Ok(h) if !h.0.is_null() => Ok(Self { hwnd: h.0 as isize }),
                Ok(_) => {
                    let _ = Box::from_raw(state_raw);
                    Err(GfxError::Win32(
                        "CreateWindowExW(PrismBar.ToolsMsg) returned null HWND".into(),
                    ))
                }
                Err(e) => {
                    let _ = Box::from_raw(state_raw);
                    Err(GfxError::from_win32("CreateWindowExW(ToolsMsg)", e))
                }
            }
        }
    }

    pub fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut c_void)
    }

    pub fn hwnd_raw(&self) -> isize {
        self.hwnd
    }

    pub fn set_message_handler(&self, callback: Option<WindowMsgCallback>, userdata: isize) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd(), GWLP_USERDATA) as *mut WindowState;
            if !ptr.is_null() {
                (*ptr).callback = callback;
                (*ptr).userdata = userdata;
            }
        }
    }

    pub fn post_message(&self, msg: u32, wparam: usize, lparam: isize) -> bool {
        if self.hwnd == 0 {
            return false;
        }
        unsafe { PostMessageW(self.hwnd(), msg, WPARAM(wparam), LPARAM(lparam)).is_ok() }
    }
}

impl Drop for ToolsMsgWindow {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            unsafe {
                let h = self.hwnd();
                if IsWindow(h).as_bool() {
                    let _ = DestroyWindow(h);
                }
            }
            self.hwnd = 0;
        }
    }
}

/// Alpha mode for DirectComposition swapchains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwapChainAlphaMode {
    /// Transparent premultiplied alpha (`SnapOverlay`, `ShotChip`).
    Premultiplied,
    /// Opaque RGB (`ShotOverlay` frozen desktop surfaces — avoids unnecessary blending cost).
    Opaque,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SwapChainConfig {
    pub width: u32,
    pub height: u32,
    pub alpha_mode: SwapChainAlphaMode,
    pub waitable_latency: bool,
    pub buffer_count: u32,
}

impl SwapChainConfig {
    pub const fn transparent(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            alpha_mode: SwapChainAlphaMode::Premultiplied,
            waitable_latency: false,
            buffer_count: 2,
        }
    }

    pub const fn opaque_waitable(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            alpha_mode: SwapChainAlphaMode::Opaque,
            waitable_latency: true,
            buffer_count: 2,
        }
    }
}

/// Classic DirectComposition target + root visual bound to an overlay `HWND` on the owning
/// tool thread (`IDCompositionDesktopDevice` + `IDCompositionTarget` + `IDCompositionVisual2`).
pub struct DCompOverlayTarget {
    pub device: IDCompositionDesktopDevice,
    pub target: IDCompositionTarget,
    pub root_visual: IDCompositionVisual2,
}

impl DCompOverlayTarget {
    /// Creates a new `IDCompositionDesktopDevice` from `gfx` and binds a root visual to `hwnd`.
    pub fn new(gfx: &GfxDevice, hwnd: HWND) -> Result<Self, GfxError> {
        let dcomp = gfx.create_dcomp_device()?;
        Self::from_dcomp_device(&dcomp, hwnd)
    }

    /// Attaches a target + root visual to `hwnd` using an existing thread-affine
    /// `IDCompositionDesktopDevice` (allows multi-monitor overlays on the same adapter to
    /// commit atomically in a single `dcomp.Commit()`).
    pub fn from_dcomp_device(
        dcomp: &IDCompositionDesktopDevice,
        hwnd: HWND,
    ) -> Result<Self, GfxError> {
        unsafe {
            let target = dcomp
                .CreateTargetForHwnd(hwnd, true)
                .map_err(|e| GfxError::from_win32("IDCompositionDesktopDevice::CreateTargetForHwnd", e))?;
            let root_visual = dcomp
                .CreateVisual()
                .map_err(|e| GfxError::from_win32("IDCompositionDevice2::CreateVisual", e))?;
            target
                .SetRoot(&root_visual)
                .map_err(|e| GfxError::from_win32("IDCompositionTarget::SetRoot", e))?;
            dcomp
                .Commit()
                .map_err(|e| GfxError::from_win32("IDCompositionDevice2::Commit", e))?;
            Ok(Self {
                device: dcomp.clone(),
                target,
                root_visual,
            })
        }
    }

    pub fn set_swapchain(&self, sc: &OverlaySwapChain) -> Result<(), GfxError> {
        unsafe {
            self.root_visual
                .SetContent(&sc.swap_chain)
                .map_err(|e| GfxError::from_win32("IDCompositionVisual::SetContent(swapchain)", e))?;
            self.commit()
        }
    }

    /// Detaches visual content and commits so DWM releases its reference to a destroyed/idle
    /// swapchain immediately (used by Screenshotter 30 s VRAM TTL cleanup).
    pub fn detach_content(&self) -> Result<(), GfxError> {
        unsafe {
            self.root_visual
                .SetContent(None)
                .map_err(|e| GfxError::from_win32("IDCompositionVisual::SetContent(None)", e))?;
            self.commit()
        }
    }

    pub fn commit(&self) -> Result<(), GfxError> {
        unsafe {
            self.device
                .Commit()
                .map_err(|e| GfxError::from_win32("IDCompositionDevice2::Commit", e))
        }
    }
}

/// DirectComposition-compatible `IDXGISwapChain1` bound to a physical-pixel `ID2D1Bitmap1` target
/// (96 DPI = 1:1 physical pixels) with optional frame-latency waitable object for vsync pacing.
pub struct OverlaySwapChain {
    pub swap_chain: IDXGISwapChain1,
    target_bitmap: Option<ID2D1Bitmap1>,
    waitable_handle: Option<HANDLE>,
    width: u32,
    height: u32,
    alpha_mode: SwapChainAlphaMode,
    flags: DXGI_SWAP_CHAIN_FLAG,
    buffer_count: u32,
}

impl OverlaySwapChain {
    pub fn create(
        gfx: &GfxDevice,
        d2d_ctx: &ID2D1DeviceContext,
        cfg: SwapChainConfig,
    ) -> Result<Self, GfxError> {
        let width = cfg.width.max(1);
        let height = cfg.height.max(1);
        let buffer_count = cfg.buffer_count.max(2);
        let flags = if cfg.waitable_latency {
            DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT
        } else {
            DXGI_SWAP_CHAIN_FLAG(0)
        };
        let dxgi_alpha = match cfg.alpha_mode {
            SwapChainAlphaMode::Premultiplied => DXGI_ALPHA_MODE_PREMULTIPLIED,
            SwapChainAlphaMode::Opaque => DXGI_ALPHA_MODE_IGNORE,
        };

        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: buffer_count,
            Scaling: DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: dxgi_alpha,
            Flags: flags.0 as u32,
        };

        let factory = gfx.dxgi_factory()?;
        let swap_chain = unsafe {
            factory
                .CreateSwapChainForComposition(&gfx.d3d, &desc, None)
                .map_err(|e| GfxError::from_win32("CreateSwapChainForComposition", e))?
        };

        let waitable_handle = if cfg.waitable_latency {
            unsafe {
                if let Ok(sc2) = swap_chain.cast::<IDXGISwapChain2>() {
                    let _ = sc2.SetMaximumFrameLatency(1);
                    let h = sc2.GetFrameLatencyWaitableObject();
                    if !h.is_invalid() && !h.0.is_null() {
                        Some(h)
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
        } else {
            None
        };

        let mut me = Self {
            swap_chain,
            target_bitmap: None,
            waitable_handle,
            width,
            height,
            alpha_mode: cfg.alpha_mode,
            flags,
            buffer_count,
        };
        let target_bitmap = create_target_bitmap(&me.swap_chain, d2d_ctx, cfg.alpha_mode)?;
        me.target_bitmap = Some(target_bitmap);
        Ok(me)
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn waitable_handle(&self) -> Option<HANDLE> {
        self.waitable_handle
    }

    pub fn waitable_handle_raw(&self) -> Option<isize> {
        self.waitable_handle.map(|h| h.0 as isize)
    }

    pub fn target_bitmap(&self) -> Option<&ID2D1Bitmap1> {
        self.target_bitmap.as_ref()
    }

    /// Resizes swapchain buffers safely (unbinding the D2D target bitmap first as required by DXGI).
    pub fn resize(
        &mut self,
        d2d_ctx: &ID2D1DeviceContext,
        width: u32,
        height: u32,
    ) -> Result<(), GfxError> {
        let width = width.max(1);
        let height = height.max(1);
        if self.width == width && self.height == height && self.target_bitmap.is_some() {
            return Ok(());
        }

        unsafe {
            d2d_ctx.SetTarget(None);
        }
        self.target_bitmap.take();

        unsafe {
            self.swap_chain
                .ResizeBuffers(
                    self.buffer_count,
                    width,
                    height,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    self.flags,
                )
                .map_err(|e| GfxError::from_win32("IDXGISwapChain::ResizeBuffers", e))?;
        }

        self.width = width;
        self.height = height;
        self.target_bitmap = Some(create_target_bitmap(
            &self.swap_chain,
            d2d_ctx,
            self.alpha_mode,
        )?);
        Ok(())
    }

    /// Binds this swapchain's backbuffer bitmap on `d2d_ctx`, resets transform to identity,
    /// and starts a Direct2D drawing batch.
    pub fn begin_draw(&self, d2d_ctx: &ID2D1DeviceContext) -> Result<(), GfxError> {
        let bmp = self
            .target_bitmap
            .as_ref()
            .ok_or_else(|| GfxError::Win32("swapchain target bitmap not bound".into()))?;
        unsafe {
            d2d_ctx.SetTarget(bmp);
            d2d_ctx.SetTransform(&Matrix3x2::identity());
            d2d_ctx.BeginDraw();
        }
        Ok(())
    }

    /// Ends the Direct2D drawing batch and presents the swapchain (`sync_interval`: `1` = vsync,
    /// `0` = immediate). Converts device-lost HRESULTs into `GfxError::DeviceLost`.
    pub fn end_draw_and_present(
        &self,
        d2d_ctx: &ID2D1DeviceContext,
        sync_interval: u32,
    ) -> Result<(), GfxError> {
        unsafe {
            d2d_ctx
                .EndDraw(None, None)
                .map_err(|e| GfxError::from_win32("ID2D1DeviceContext::EndDraw", e))?;
            let hr = self.swap_chain.Present(sync_interval, DXGI_PRESENT(0));
            if hr.is_err() {
                return Err(GfxError::from_hresult("IDXGISwapChain::Present", hr));
            }
        }
        Ok(())
    }
}

impl Drop for OverlaySwapChain {
    fn drop(&mut self) {
        self.target_bitmap.take();
        if let Some(h) = self.waitable_handle.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

fn create_target_bitmap(
    swap_chain: &IDXGISwapChain1,
    d2d_ctx: &ID2D1DeviceContext,
    alpha_mode: SwapChainAlphaMode,
) -> Result<ID2D1Bitmap1, GfxError> {
    let d2d_alpha = match alpha_mode {
        SwapChainAlphaMode::Premultiplied => D2D1_ALPHA_MODE_PREMULTIPLIED,
        SwapChainAlphaMode::Opaque => D2D1_ALPHA_MODE_IGNORE,
    };
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: d2d_alpha,
        },
        // Lock to 96 DPI so D2D coordinates map 1:1 to physical desktop pixels (Blueprint §1.4).
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
        colorContext: std::mem::ManuallyDrop::new(None),
    };

    unsafe {
        let surface: IDXGISurface = swap_chain
            .GetBuffer(0)
            .map_err(|e| GfxError::from_win32("IDXGISwapChain::GetBuffer(0)", e))?;
        d2d_ctx
            .CreateBitmapFromDxgiSurface(&surface, Some(&props))
            .map_err(|e| GfxError::from_win32("ID2D1DeviceContext::CreateBitmapFromDxgiSurface", e))
    }
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_gfx::device_pool::{acquire, GfxOwner};
    use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetParent, GetWindowLongW, SendMessageW, GWL_EXSTYLE, GWL_STYLE,
    };

    #[test]
    fn overlay_window_styles_hittest_and_noactivate_contracts() {
        let snap = OverlayWindow::create(
            OverlayWindowKind::SnapOverlay,
            PixelRect::new(0, 0, 320, 180),
        )
        .expect("create SnapOverlay");
        assert!(snap.hwnd_raw() != 0);
        unsafe {
            let ex = GetWindowLongW(snap.hwnd(), GWL_EXSTYLE) as u32;
            let st = GetWindowLongW(snap.hwnd(), GWL_STYLE) as u32;
            assert_ne!(st & WS_POPUP.0, 0);
            assert_ne!(ex & WS_EX_TOOLWINDOW.0, 0);
            assert_ne!(ex & WS_EX_NOACTIVATE.0, 0);
            assert_ne!(ex & WS_EX_TOPMOST.0, 0);
            assert_ne!(ex & WS_EX_TRANSPARENT.0, 0);
            assert_ne!(ex & WS_EX_NOREDIRECTIONBITMAP.0, 0);

            let ht = SendMessageW(snap.hwnd(), WM_NCHITTEST, WPARAM(0), LPARAM(0));
            assert_eq!(ht.0, HTTRANSPARENT as isize);
            let ma = SendMessageW(snap.hwnd(), WM_MOUSEACTIVATE, WPARAM(0), LPARAM(0));
            assert_eq!(ma.0, MA_NOACTIVATE as isize);
        }

        let shot = OverlayWindow::create(
            OverlayWindowKind::ShotOverlay,
            PixelRect::new(0, 0, 320, 180),
        )
        .expect("create ShotOverlay");
        unsafe {
            let ex = GetWindowLongW(shot.hwnd(), GWL_EXSTYLE) as u32;
            assert_ne!(ex & WS_EX_TOOLWINDOW.0, 0);
            assert_ne!(ex & WS_EX_NOACTIVATE.0, 0);
            assert_ne!(ex & WS_EX_TOPMOST.0, 0);
            assert_ne!(ex & WS_EX_NOREDIRECTIONBITMAP.0, 0);
            assert_eq!(ex & WS_EX_TRANSPARENT.0, 0);

            let ht = SendMessageW(shot.hwnd(), WM_NCHITTEST, WPARAM(0), LPARAM(0));
            assert_eq!(ht.0, HTCLIENT as isize);
            let ma = SendMessageW(shot.hwnd(), WM_MOUSEACTIVATE, WPARAM(0), LPARAM(0));
            assert_eq!(ma.0, MA_NOACTIVATE as isize);
        }

        let chip = OverlayWindow::create(
            OverlayWindowKind::ShotChip,
            PixelRect::new(0, 0, 200, 48),
        )
        .expect("create ShotChip");
        unsafe {
            let ht = SendMessageW(chip.hwnd(), WM_NCHITTEST, WPARAM(0), LPARAM(0));
            assert_eq!(ht.0, HTTRANSPARENT as isize);
        }

        let msg_win = ToolsMsgWindow::create("PrismBar.TestToolsMsg").expect("create ToolsMsg");
        assert!(msg_win.hwnd_raw() != 0);
        unsafe {
            // Top-level hidden WS_OVERLAPPED has no parent (never HWND_MESSAGE).
            let parent = GetParent(msg_win.hwnd());
            assert!(parent.map(|h| h.0.is_null()).unwrap_or(true));
        }
    }

    #[test]
    fn dcomp_swapchain_binds_draws_resizes_and_detaches_cleanly() {
        let _shared = crate::native_gfx::device_pool::pool_test_rwlock()
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let (dev, _lease) = acquire(None, GfxOwner::Screenshots).expect("acquire");
        let d2d_ctx = dev.create_d2d_context().expect("d2d ctx");
        let win = OverlayWindow::create(
            OverlayWindowKind::ShotOverlay,
            PixelRect::new(0, 0, 256, 144),
        )
        .expect("ShotOverlay");

        let dcomp_target = DCompOverlayTarget::new(&dev, win.hwnd()).expect("DCompOverlayTarget");
        let mut sc = OverlaySwapChain::create(
            &dev,
            &d2d_ctx,
            SwapChainConfig::opaque_waitable(256, 144),
        )
        .expect("OverlaySwapChain::create");
        assert!(sc.waitable_handle().is_some());

        dcomp_target.set_swapchain(&sc).expect("set_swapchain");
        sc.begin_draw(&d2d_ctx).expect("begin_draw");
        unsafe {
            d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.05,
                g: 0.05,
                b: 0.07,
                a: 1.0,
            }));
        }
        sc.end_draw_and_present(&d2d_ctx, 0)
            .expect("end_draw_and_present");

        sc.resize(&d2d_ctx, 320, 180).expect("resize");
        assert_eq!(sc.size(), (320, 180));

        dcomp_target.detach_content().expect("detach_content");
        unsafe {
            d2d_ctx.SetTarget(None);
        }
    }
}
