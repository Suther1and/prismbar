//! Native Windows 11 DirectComposition (`Windows.UI.Composition`) backdrop underlay engine.
//!
//! Defaults to opaque Matte Architectural Obsidian (`0%` DWM blur GPU cost — underlay hidden and
//! brush detached). When opt-in translucency is enabled (`backdropMode` = `blur` | `mica` | `acrylic`
//! with `opacity < 1.0`), each PrismBar WebView2 surface (`taskbar`, `taskbar-secondary`, `start`,
//! `flyout`) reveals a click-through `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`
//! underlay HWND anchored immediately behind its WebView2 owner in topmost Z-order.
//!
//! Supported backdrop materials:
//! - `none` / `matte` / `opacity >= 0.999`: underlay detached & hidden (`0` GPU blur).
//! - `blur` (`light` | `frosted` | `liquid`): `HostBackdropBrush -> GaussianBlur (Hard) -> Saturation`
//!   modulated smoothly by continuous `28%–100%` opacity.
//! - `mica`: native Windows 11 `Compositor::TryCreateBlurredWallpaperBackdropBrush()` with wide-blur
//!   `HostBackdropBrush` fallback on unsupported builds.
//! - `acrylic`: `HostBackdropBrush -> GaussianBlur (Hard) -> Saturation (1.45)` Win11 Acrylic depth.
//! - Windows `EnableTransparency == 0` fallback: theme-matched opaque `bgCanvas` RGB color brush.
//!
//! All translucent modes clip strictly to the inner card bounds with `CompositionRoundedRectangleGeometry`
//! synchronized dynamically with `theme.json`'s `radiusProfile` (`sharp` | `standard` | `soft`),
//! keeping transparent shadow gutters 100% unblurred and animating natively at compositor refresh rate.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows::core::{implement, Interface, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Foundation::Numerics::{Vector2, Vector3};
use windows::Foundation::{IPropertyValue, PropertyValue, TimeSpan};
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl,
};
use windows::System::DispatcherQueueController;
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBrush, CompositionColorBrush, CompositionEffectBrush, CompositionEffectFactory,
    CompositionEffectSourceParameter, CompositionGeometricClip,
    CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, CubicBezierEasingFunction,
    SpriteVisual,
};
use windows::Win32::Foundation::{
    BOOL, E_INVALIDARG, HWND, LPARAM, LRESULT, RPC_E_CHANGED_MODE, S_FALSE, S_OK, WPARAM,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, CLSID_D2D1Saturation, D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED,
    D2D1_GAUSSIANBLUR_PROP_BORDER_MODE, D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION,
    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_SATURATION_PROP_SATURATION,
};
use windows::Win32::Graphics::Dwm::{
    DwmEnableBlurBehindWindow, DwmExtendFrameIntoClientArea, DwmIsCompositionEnabled,
    DwmSetWindowAttribute, DWMWCP_DONOTROUND, DWMNCRP_DISABLED, DWMWA_BORDER_COLOR,
    DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY, DWMWA_USE_HOSTBACKDROPBRUSH,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWM_BB_ENABLE, DWM_BLURBEHIND,
};
use windows::Win32::Graphics::Gdi::HRGN;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::System::Com::{CoIncrementMTAUsage, CO_MTA_USAGE_COOKIE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl, GRAPHICS_EFFECT_PROPERTY_MAPPING,
    GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
};
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DispatcherQueueOptions, RoInitialize, RoUninitialize,
    DQTAT_COM_STA, DQTYPE_THREAD_CURRENT, RO_INIT_SINGLETHREADED,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetWindowLongPtrW, IsIconic, IsWindow, IsWindowVisible, KillTimer,
    LoadCursorW, PeekMessageW, PostThreadMessageW, RegisterClassExW, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, UnregisterClassW, GWL_EXSTYLE, GWL_STYLE,
    HTTRANSPARENT, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATEANDEAT, MSG, PM_NOREMOVE,
    PM_REMOVE, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, WM_APP, WM_DWMCOMPOSITIONCHANGED, WM_MOUSEACTIVATE,
    WM_NCHITTEST, WM_QUIT, WM_SETFOCUS, WM_TIMER, WNDCLASSEXW, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::coordinator::PixelRect;

/// Minimum interval between Windows `EnableTransparency` registry probes on routine show events.
const TRANSPARENCY_REFRESH_MIN_INTERVAL: Duration = Duration::from_secs(5);

/// `D2D1_BORDER_MODE_HARD` from `d2d1effects.h` (clamps edge samples so blur never feathers
/// transparent edges inward along the card perimeter).
const D2D1_BORDER_MODE_HARD: u32 = 1;

/// Custom Win32 thread message used to wake the dedicated DComp STA loop immediately.
const WM_APP_BACKDROP_CMD: u32 = WM_APP + 0x42;

/// Custom Win32 thread message posted from `backdrop_wnd_proc` on `WM_DWMCOMPOSITIONCHANGED`
/// so all underlay HWNDs coalesce into a single safe DComp Compositor recovery pass.
const WM_APP_BACKDROP_DWM_RECOVER: u32 = WM_APP + 0x43;

/// Per-underlay timer ID used to hide the HWND cleanly after an exit animation completes.
const TIMER_HIDE_AFTER_EXIT: usize = 0xB4C0;

/// Coalescing / retry timer ID on the hidden STA recovery HWND for DWM restart & TDR recovery.
const TIMER_DWM_RECOVER: usize = 0xB4C1;

/// Debounce delay (ms) after `WM_DWMCOMPOSITIONCHANGED` so burst broadcasts across all underlay
/// HWNDs collapse into one clean `Compositor` + `DesktopWindowTarget` rebuild.
const DWM_RECOVERY_COALESCE_MS: u32 = 60;

/// Retry interval (ms) while DWM is mid-restart or recovering from a GPU driver reset (TDR).
const DWM_RECOVERY_RETRY_MS: u32 = 250;

/// Maximum automatic retry attempts before waiting for the next `WM_DWMCOMPOSITIONCHANGED` or command.
const DWM_RECOVERY_MAX_RETRIES: u8 = 20;

/// Subpixel inset applied when `corner_radius > 0` so DComp's anti-aliased clip sits squarely
/// underneath the WebView2 `1px` glass rim border with zero bright corner fringe.
const ROUNDED_BLEED_GUARD_PX: f32 = 0.5;

/// Default Architectural Obsidian canvas RGB (`#0e0e11`) used when Windows "Transparency effects"
/// (`EnableTransparency`) is disabled and no theme override has been provided yet.
const DEFAULT_SOLID_FALLBACK_RGB: (u8, u8, u8) = (14, 14, 17);

/// Surfaces explicitly excluded from window-level DComp blur underlays (`AD-9` §3, `AD-12`):
/// `alttab` sits directly above the native `alttab-thumbs` DWM thumbnail backing HWND so a blur
/// underlay must never interpose between them.
pub const EXCLUDED_BACKDROP_LABELS: &[&str] = &["alttab"];

/// Returns `true` when `label` MUST NEVER receive a window-level DComp blur underlay.
pub fn is_backdrop_excluded_label(label: &str) -> bool {
    let norm = label.trim();
    EXCLUDED_BACKDROP_LABELS
        .iter()
        .any(|excluded| excluded.eq_ignore_ascii_case(norm))
}

/// Returns `true` when `label` is a draggable desktop window whose DComp `DesktopWindowTarget`
/// is attached directly onto its own `owner_hwnd` (`isTopmost = false`, underneath WebView2)
/// instead of a separate underlay HWND — guaranteeing 0-frame drag synchronization by DWM.
pub fn is_owner_hosted_backdrop_label(label: &str) -> bool {
    let trimmed = label.trim();
    matches!(
        trimmed,
        "explorer" | "task_manager" | "screenshot_editor" | "settings"
    ) || trimmed.starts_with("explorer-")
}

/// Returns the default Win32 Z-order band (`WS_EX_TOPMOST`) for a surface underlay (`AD-9` §3):
/// desktop windows (`explorer`, `task_manager`, `settings`, `screenshot_editor`) start non-topmost
/// and switch dynamically only when Always-on-Top is toggled, while shell/overlay surfaces
/// (`taskbar`, `start`, `flyout`, `osd`, `clipboard`) reside in the topmost band.
pub fn default_backdrop_topmost_for_label(label: &str) -> bool {
    !is_owner_hosted_backdrop_label(label)
}

/// Published visible-card geometry (`insets` + `corner_radius_px`) for a PrismBar WebView2 window,
/// shared lock-freely with `screenshotter::winlist` so single-click window capture excludes
/// transparent shadow gutters (e.g. 24px around `start`) and matches exact rounded corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrismSurfaceShape {
    pub insets: BackdropInsets,
    pub corner_radius_px: f32,
}

#[derive(Default)]
struct PrismSurfaceShapeRegistry {
    by_hwnd: HashMap<isize, PrismSurfaceShape>,
    label_to_hwnd: HashMap<String, isize>,
}

static PRISM_SURFACE_SHAPES: OnceLock<Mutex<PrismSurfaceShapeRegistry>> = OnceLock::new();

fn prism_shape_registry() -> &'static Mutex<PrismSurfaceShapeRegistry> {
    PRISM_SURFACE_SHAPES.get_or_init(|| Mutex::new(PrismSurfaceShapeRegistry::default()))
}

fn record_prism_surface_shape(label: &str, owner_hwnd: isize, insets: BackdropInsets, radius_px: f32) {
    if owner_hwnd == 0 {
        return;
    }
    let clean_r = sanitize_corner_radius(radius_px);
    if let Ok(mut reg) = prism_shape_registry().lock() {
        if let Some(old_hwnd) = reg.label_to_hwnd.insert(label.to_string(), owner_hwnd) {
            if old_hwnd != owner_hwnd {
                reg.by_hwnd.remove(&old_hwnd);
            }
        }
        reg.by_hwnd.insert(
            owner_hwnd,
            PrismSurfaceShape {
                insets,
                corner_radius_px: clean_r,
            },
        );
    }
}

fn update_prism_surface_shape_radius(label: &str, radius_px: f32) {
    let clean_r = sanitize_corner_radius(radius_px);
    if let Ok(mut reg) = prism_shape_registry().lock() {
        if let Some(&hwnd) = reg.label_to_hwnd.get(label) {
            if let Some(shape) = reg.by_hwnd.get_mut(&hwnd) {
                shape.corner_radius_px = clean_r;
            }
        }
    }
}

fn remove_prism_surface_shape(label: &str) {
    if let Ok(mut reg) = prism_shape_registry().lock() {
        if let Some(hwnd) = reg.label_to_hwnd.remove(label) {
            reg.by_hwnd.remove(&hwnd);
        }
    }
}

/// Returns the latest published `(insets, corner_radius_px)` for any PrismBar window HWND.
pub fn prism_surface_shape_for_hwnd(hwnd: isize) -> Option<PrismSurfaceShape> {
    if hwnd == 0 {
        return None;
    }
    prism_shape_registry()
        .lock()
        .ok()
        .and_then(|reg| reg.by_hwnd.get(&hwnd).copied())
}

/// Upper bound on cached D2D1 effect brush entries so live opacity slider drags never leak COM factories.
const MAX_EFFECT_BRUSH_CACHE: usize = 16;

/// Pixel insets from a surface's outer WebView2 HWND to its visible rounded glass card.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BackdropInsets {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl BackdropInsets {
    pub const ZERO: Self = Self {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn uniform(pad: i32) -> Self {
        Self {
            left: pad,
            top: pad,
            right: pad,
            bottom: pad,
        }
    }
}

/// Supported PrismBar 2.0 glass depth presets (`matte` opaque default + opt-in glass tiers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlassDepth {
    Matte,
    Light,
    Frosted,
    Liquid,
}

impl GlassDepth {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "light" | "crystal" => Self::Light,
            "frosted" | "obsidian" => Self::Frosted,
            "liquid" => Self::Liquid,
            "matte" | "solid" | _ => Self::Matte,
        }
    }

    pub const fn base_effect_params(self) -> GlassEffectParams {
        match self {
            Self::Matte => GlassEffectParams {
                blur_amount: 0.0,
                saturation: 1.0,
            },
            Self::Light => GlassEffectParams {
                blur_amount: 12.0,
                saturation: 1.18,
            },
            Self::Frosted => GlassEffectParams {
                blur_amount: 20.0,
                saturation: 1.32,
            },
            Self::Liquid => GlassEffectParams {
                blur_amount: 24.0,
                saturation: 1.48,
            },
        }
    }
}

/// Native Windows 11 backdrop material mode (`AD-8` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NativeBackdropMode {
    None,
    Blur,
    Mica,
    Acrylic,
}

impl NativeBackdropMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "blur" => Self::Blur,
            "mica" => Self::Mica,
            "acrylic" => Self::Acrylic,
            _ => Self::None,
        }
    }
}

/// Full native backdrop configuration synchronized from `theme.json` (`AD-8` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BackdropStyle {
    pub depth: GlassDepth,
    pub mode: NativeBackdropMode,
    /// Continuous opacity quantized to milli-units (`280..=1000` => `0.28..=1.0`).
    pub opacity_milli: u16,
    /// Active theme `bgCanvas` RGB used when OS `EnableTransparency == 0`.
    pub solid_rgb: (u8, u8, u8),
}

impl BackdropStyle {
    pub const fn matte_default() -> Self {
        Self {
            depth: GlassDepth::Matte,
            mode: NativeBackdropMode::None,
            opacity_milli: 1000,
            solid_rgb: DEFAULT_SOLID_FALLBACK_RGB,
        }
    }

    pub fn new(
        depth: GlassDepth,
        mode: NativeBackdropMode,
        opacity: f64,
        solid_rgb: (u8, u8, u8),
    ) -> Self {
        let op = if opacity.is_finite() {
            opacity.clamp(0.28, 1.0)
        } else {
            1.0
        };
        Self {
            depth,
            mode,
            opacity_milli: (op * 1000.0).round() as u16,
            solid_rgb,
        }
    }

    pub fn from_theme(profile: &crate::theme_profile::ThemeProfile) -> Self {
        Self::new(
            GlassDepth::parse(&profile.glass.depth_preset),
            NativeBackdropMode::parse(&profile.glass.backdrop_mode),
            profile.glass.opacity,
            profile.canvas_rgb(),
        )
    }

    pub fn from_legacy_depth(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "crystal" | "light" => {
                Self::new(GlassDepth::Light, NativeBackdropMode::Blur, 0.78, DEFAULT_SOLID_FALLBACK_RGB)
            }
            "obsidian" | "frosted" => {
                Self::new(GlassDepth::Frosted, NativeBackdropMode::Blur, 0.56, DEFAULT_SOLID_FALLBACK_RGB)
            }
            "liquid" => {
                Self::new(GlassDepth::Liquid, NativeBackdropMode::Blur, 0.36, DEFAULT_SOLID_FALLBACK_RGB)
            }
            _ => Self::matte_default(),
        }
    }

    /// Returns `true` only when a translucent native DComp underlay is needed.
    /// Opaque Matte (`mode == None` or `opacity >= 0.999`) returns `false`
    /// so DWM incurs `0%` blur GPU cost and zero corner bleed.
    pub const fn requires_underlay(self) -> bool {
        !matches!(self.mode, NativeBackdropMode::None) && self.opacity_milli < 999
    }

    /// Computes quantized D2D1 blur/saturation parameters for `Blur` and `Acrylic` modes
    /// (and Mica's wide-blur fallback). Returns `None` for opaque Matte.
    pub fn effect_params(self) -> Option<GlassEffectParams> {
        if !self.requires_underlay() {
            return None;
        }
        // Translucency in [0.0, 1.0]: 0.0 at 100% opaque, 1.0 at 28% most translucent.
        let clamped_milli = self.opacity_milli.clamp(280, 1000);
        let translucency = (1000 - clamped_milli) as f32 / 720.0;
        let quantize_blur = |v: f32| -> f32 { ((v / 2.0).round() * 2.0).clamp(4.0, 64.0) };

        match self.mode {
            NativeBackdropMode::None => None,
            NativeBackdropMode::Blur => {
                // If user opted into `backdropMode: "blur"` with `opacity < 1.0` while leaving
                // `depthPreset: "matte"`, default to the `Light` blur tier rather than stalling opaque.
                let effective_depth = match self.depth {
                    GlassDepth::Matte => GlassDepth::Light,
                    other => other,
                };
                let base = effective_depth.base_effect_params();
                let spread = match effective_depth {
                    GlassDepth::Light | GlassDepth::Matte => 8.0,
                    GlassDepth::Frosted => 10.0,
                    GlassDepth::Liquid => 12.0,
                };
                Some(GlassEffectParams {
                    blur_amount: quantize_blur(base.blur_amount + translucency * spread),
                    saturation: base.saturation,
                })
            }
            NativeBackdropMode::Acrylic => Some(GlassEffectParams {
                blur_amount: quantize_blur(20.0 + translucency * 12.0),
                saturation: 1.45,
            }),
            NativeBackdropMode::Mica => Some(GlassEffectParams {
                blur_amount: 56.0,
                saturation: 1.08,
            }),
        }
    }

    pub const fn solid_color(self) -> Color {
        Color {
            A: 255,
            R: self.solid_rgb.0,
            G: self.solid_rgb.1,
            B: self.solid_rgb.2,
        }
    }
}

impl Default for BackdropStyle {
    fn default() -> Self {
        Self::matte_default()
    }
}

/// Pure Direct2D Gaussian blur + saturation parameters for a translucent backdrop configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlassEffectParams {
    pub blur_amount: f32,
    pub saturation: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct EffectCacheKey {
    blur_tenths: u16,
    sat_hundredths: u16,
}

impl EffectCacheKey {
    fn from_params(params: GlassEffectParams) -> Self {
        Self {
            blur_tenths: (params.blur_amount.clamp(0.0, 100.0) * 10.0).round() as u16,
            sat_hundredths: (params.saturation.clamp(0.0, 4.0) * 100.0).round() as u16,
        }
    }
}

/// Computed inner card geometry inside an underlay HWND (physical pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardGeometry {
    pub offset_x: f32,
    pub offset_y: f32,
    pub width: f32,
    pub height: f32,
    pub corner_radius: f32,
    pub center_x: f32,
    pub center_y: f32,
}

impl CardGeometry {
    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }
}

/// Computes the exact inner card rect, bottom-center transform pivot, and clamped rounded-corner
/// radius inside an underlay HWND.
///
/// When `corner_radius_px > 0` and the inner card is larger than `4×4` px, applies a `0.5px`
/// subpixel guard inset so DComp's rounded clip never peeks outside the WebView2 `1px` rim border.
/// In flush Edge mode (`corner_radius_px == 0`), zero subpixel inset is applied.
pub fn compute_card_geometry(
    outer_rect_px: PixelRect,
    card_inset_px: BackdropInsets,
    corner_radius_px: f32,
) -> CardGeometry {
    let outer_w = outer_rect_px.width().max(0) as f32;
    let outer_h = outer_rect_px.height().max(0) as f32;

    let left = card_inset_px.left.max(0) as f32;
    let top = card_inset_px.top.max(0) as f32;
    let right = card_inset_px.right.max(0) as f32;
    let bottom = card_inset_px.bottom.max(0) as f32;

    let raw_w = (outer_w - left - right).max(0.0);
    let raw_h = (outer_h - top - bottom).max(0.0);
    let raw_r = if corner_radius_px.is_finite() && corner_radius_px > 0.0 {
        corner_radius_px
    } else {
        0.0
    };

    let (offset_x, offset_y, width, height, corner_radius) =
        if raw_r > 0.0 && raw_w > 4.0 && raw_h > 4.0 {
            let w = (raw_w - 2.0 * ROUNDED_BLEED_GUARD_PX).max(0.0);
            let h = (raw_h - 2.0 * ROUNDED_BLEED_GUARD_PX).max(0.0);
            let max_r = 0.5 * w.min(h);
            let r = (raw_r - ROUNDED_BLEED_GUARD_PX).clamp(0.0, max_r);
            (
                left + ROUNDED_BLEED_GUARD_PX,
                top + ROUNDED_BLEED_GUARD_PX,
                w,
                h,
                r,
            )
        } else {
            let max_r = 0.5 * raw_w.min(raw_h);
            (left, top, raw_w, raw_h, raw_r.clamp(0.0, max_r))
        };

    CardGeometry {
        offset_x,
        offset_y,
        width,
        height,
        corner_radius,
        center_x: width * 0.5,
        center_y: height,
    }
}

/// Computes the opacity animation duration for an entrance spring (caps at `170ms` to match
/// `complete-ux.html` Start/Flyout motion timing).
pub fn entrance_opacity_duration_ms(duration_ms: u32) -> u32 {
    if duration_ms == 0 {
        0
    } else {
        duration_ms.min(170).max(1)
    }
}

/// Decides whether `RoUninitialize` must be called for a `RoInitialize` HRESULT (AD-5).
pub fn should_uninitialize_winrt(hr: HRESULT) -> bool {
    hr == S_OK || hr == S_FALSE
}

/// Reads Windows "Transparency effects" (`HKCU\...\Personalize\EnableTransparency`).
/// Returns `true` by default if the registry value is absent or unreadable.
pub fn read_windows_transparency_enabled() -> bool {
    let subkey = wide_null(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value = wide_null("EnableTransparency");
    let mut data: u32 = 1;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut size),
        )
    };
    if status.0 == 0 {
        data != 0
    } else {
        true
    }
}

/// Converts a raw `EnableTransparency` DWORD into an enabled flag (`0` => disabled).
pub fn parse_transparency_dword(value: Option<u32>) -> bool {
    value.map(|v| v != 0).unwrap_or(true)
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn duration_to_timespan(ms: u32) -> TimeSpan {
    TimeSpan {
        Duration: (ms as i64) * 10_000,
    }
}

/// Keeps WinRT/COM process-wide activation factory caches (`Compositor`, `PropertyValue`,
/// `CoreMessaging`) alive across STA thread teardowns so `RoUninitialize` on a worker STA thread
/// never drops the process apartment count to 0 and invalidates `windows-rs` `FactoryCache`.
fn pin_process_mta_usage() {
    static MTA_PIN: OnceLock<usize> = OnceLock::new();
    let _ = MTA_PIN.get_or_init(|| unsafe {
        CoIncrementMTAUsage()
            .map(|c: CO_MTA_USAGE_COOKIE| c.0 as usize)
            .unwrap_or(0)
    });
}

/// RAII WinRT apartment guard obeying AD-5 (`RoUninitialize` only on `S_OK` / `S_FALSE`).
struct WinRtGuard {
    should_uninit: bool,
    usable: bool,
}

impl WinRtGuard {
    fn init_sta() -> Self {
        pin_process_mta_usage();
        let hr = match unsafe { RoInitialize(RO_INIT_SINGLETHREADED) } {
            Ok(()) => S_OK,
            Err(e) => e.code(),
        };
        let should_uninit = should_uninitialize_winrt(hr);
        let usable = should_uninit || hr == RPC_E_CHANGED_MODE;
        Self {
            should_uninit,
            usable,
        }
    }
}

impl Drop for WinRtGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                RoUninitialize();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Pure-Rust WinRT D2D1 Effect Interop (`GaussianBlur` + `Saturation`)
// Zero Win2D / WindowsAppSDK DLL dependencies.
// ---------------------------------------------------------------------------

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct GaussianBlurEffect {
    name: RwLock<HSTRING>,
    blur_amount: f32,
    source: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for GaussianBlurEffect_Impl {}

impl IGraphicsEffect_Impl for GaussianBlurEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(self
            .name
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn SetName(&self, name: &HSTRING) -> windows::core::Result<()> {
        *self.name.write().unwrap_or_else(|e| e.into_inner()) = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for GaussianBlurEffect_Impl {
    fn GetEffectId(&self) -> windows::core::Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows::core::Result<()> {
        let s = unsafe { name.to_string().unwrap_or_default() };
        unsafe {
            match s.as_str() {
                "BlurAmount" => {
                    *index = D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32;
                    *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
                    Ok(())
                }
                _ => Err(E_INVALIDARG.into()),
            }
        }
    }

    fn GetPropertyCount(&self) -> windows::core::Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> windows::core::Result<IPropertyValue> {
        let insp = match index {
            x if x == D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32 => {
                PropertyValue::CreateSingle(self.blur_amount)?
            }
            x if x == D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION.0 as u32 => {
                PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?
            }
            x if x == D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32 => {
                PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD)?
            }
            _ => return Err(E_INVALIDARG.into()),
        };
        insp.cast()
    }

    fn GetSource(&self, index: u32) -> windows::core::Result<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(E_INVALIDARG.into())
        }
    }

    fn GetSourceCount(&self) -> windows::core::Result<u32> {
        Ok(1)
    }
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct SaturationEffect {
    name: RwLock<HSTRING>,
    saturation: f32,
    source: IGraphicsEffectSource,
}

impl IGraphicsEffectSource_Impl for SaturationEffect_Impl {}

impl IGraphicsEffect_Impl for SaturationEffect_Impl {
    fn Name(&self) -> windows::core::Result<HSTRING> {
        Ok(self
            .name
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn SetName(&self, name: &HSTRING) -> windows::core::Result<()> {
        *self.name.write().unwrap_or_else(|e| e.into_inner()) = name.clone();
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for SaturationEffect_Impl {
    fn GetEffectId(&self) -> windows::core::Result<GUID> {
        Ok(CLSID_D2D1Saturation)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> windows::core::Result<()> {
        let s = unsafe { name.to_string().unwrap_or_default() };
        unsafe {
            match s.as_str() {
                "Saturation" => {
                    *index = D2D1_SATURATION_PROP_SATURATION.0 as u32;
                    *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
                    Ok(())
                }
                _ => Err(E_INVALIDARG.into()),
            }
        }
    }

    fn GetPropertyCount(&self) -> windows::core::Result<u32> {
        Ok(1)
    }

    fn GetProperty(&self, index: u32) -> windows::core::Result<IPropertyValue> {
        if index == D2D1_SATURATION_PROP_SATURATION.0 as u32 {
            PropertyValue::CreateSingle(self.saturation)?.cast()
        } else {
            Err(E_INVALIDARG.into())
        }
    }

    fn GetSource(&self, index: u32) -> windows::core::Result<IGraphicsEffectSource> {
        if index == 0 {
            Ok(self.source.clone())
        } else {
            Err(E_INVALIDARG.into())
        }
    }

    fn GetSourceCount(&self) -> windows::core::Result<u32> {
        Ok(1)
    }
}

// ---------------------------------------------------------------------------
// Dedicated STA Thread State & Commands
// ---------------------------------------------------------------------------

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq)]
struct DetailedSurfaceState {
    hwnd: isize,
    logical_visible: bool,
    underlay_shown: bool,
    topmost: bool,
    outer_rect: PixelRect,
    corner_radius_px: f32,
    applied_style: Option<BackdropStyle>,
    solid_rgb: (u8, u8, u8),
}

enum BackdropCmd {
    AttachOrSync {
        label: String,
        owner_hwnd: isize,
        outer_rect_px: PixelRect,
        card_inset_px: BackdropInsets,
        corner_radius_px: f32,
        style: BackdropStyle,
        visible: bool,
    },
    SyncPosition {
        label: String,
        owner_hwnd: isize,
        x: i32,
        y: i32,
    },
    SyncBounds {
        label: String,
        owner_hwnd: isize,
        outer_rect_px: PixelRect,
    },
    SetTopmost {
        label: String,
        owner_hwnd: isize,
        topmost: bool,
    },
    SetTopmostSync {
        label: String,
        owner_hwnd: isize,
        topmost: bool,
        reply: mpsc::SyncSender<()>,
    },
    SyncZOrder {
        label: String,
        owner_hwnd: isize,
    },
    SetVisible {
        label: String,
        visible: bool,
    },
    AnimateIn {
        label: String,
        duration_ms: u32,
        offset_y_px: f32,
        from_scale: f32,
    },
    AnimateOut {
        label: String,
        duration_ms: u32,
        offset_y_px: f32,
        to_scale: f32,
    },
    SetBackdropStyle {
        style: BackdropStyle,
    },
    UpdateSurfaceRadius {
        label: String,
        corner_radius_px: f32,
    },
    RecoverDwm,
    Detach {
        label: String,
    },
    #[cfg(test)]
    QueryState {
        label: String,
        reply: mpsc::SyncSender<Option<(isize, bool)>>,
    },
    #[cfg(test)]
    QueryDetailedState {
        label: String,
        reply: mpsc::SyncSender<Option<DetailedSurfaceState>>,
    },
    Shutdown,
}

struct CachedEffectBrush {
    _factory: CompositionEffectFactory,
    brush: CompositionEffectBrush,
}

/// Pre-allocated WinRT easing curves and property-name `HSTRING`s reused across every
/// entrance/exit animation so rapid `Win` toggles allocate zero redundant COM easing objects.
struct AnimResources {
    spring_ease: Option<CubicBezierEasingFunction>,
    opacity_ease: Option<CubicBezierEasingFunction>,
    exit_ease: Option<CubicBezierEasingFunction>,
    prop_offset: HSTRING,
    prop_scale: HSTRING,
    prop_opacity: HSTRING,
}

impl AnimResources {
    fn new(compositor: &Compositor) -> Self {
        Self {
            spring_ease: compositor
                .CreateCubicBezierEasingFunction(Vector2::new(0.16, 1.0), Vector2::new(0.3, 1.0))
                .ok(),
            opacity_ease: compositor
                .CreateCubicBezierEasingFunction(Vector2::new(0.0, 0.0), Vector2::new(0.2, 1.0))
                .ok(),
            exit_ease: compositor
                .CreateCubicBezierEasingFunction(Vector2::new(0.4, 0.0), Vector2::new(1.0, 1.0))
                .ok(),
            prop_offset: HSTRING::from("Offset"),
            prop_scale: HSTRING::from("Scale"),
            prop_opacity: HSTRING::from("Opacity"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct SavedSurfaceSpec {
    owner_hwnd: isize,
    outer_rect: PixelRect,
    insets: BackdropInsets,
    corner_radius_px: f32,
    topmost: bool,
    logical_visible: bool,
}

struct SurfaceState {
    hwnd: HWND,
    owner_hwnd: isize,
    /// `true` when `target` is attached directly to `owner_hwnd` (`isTopmost = false`, underneath
    /// child WebView2) rather than a separate underlay HWND. Never `ShowWindow(SW_HIDE)` or
    /// `DestroyWindow` `self.hwnd` when `hosted_on_owner == true`!
    hosted_on_owner: bool,
    outer_rect: PixelRect,
    insets: BackdropInsets,
    corner_radius_px: f32,
    card: CardGeometry,
    /// Whether this underlay resides in the `WS_EX_TOPMOST` Z-order band (`AD-9` §3).
    topmost: bool,
    /// Whether the owner WebView2 surface is logically visible (independent of Matte hiding).
    logical_visible: bool,
    /// Whether this DComp underlay HWND + brush are currently shown behind the owner.
    underlay_shown: bool,
    brush_attached: bool,
    applied_style: Option<BackdropStyle>,
    applied_transparency: bool,
    anim_gen: u64,
    pending_hide_gen: Option<u64>,
    // Drop visual tree before DesktopWindowTarget.
    _clip: CompositionGeometricClip,
    rrect: CompositionRoundedRectangleGeometry,
    sprite: SpriteVisual,
    _root: ContainerVisual,
    target: DesktopWindowTarget,
}

impl SurfaceState {
    fn to_spec(&self) -> SavedSurfaceSpec {
        SavedSurfaceSpec {
            owner_hwnd: self.owner_hwnd,
            outer_rect: self.outer_rect,
            insets: self.insets,
            corner_radius_px: self.corner_radius_px,
            topmost: self.topmost,
            logical_visible: self.logical_visible,
        }
    }
}

/// Pure classifier for DWM / DirectComposition / DXGI device-lost HRESULTs that require hiding
/// stale underlays immediately and rebuilding the `Compositor` + `DesktopWindowTarget` tree.
pub fn is_dwm_device_lost_hresult(hr: HRESULT) -> bool {
    let code = hr.0 as u32;
    matches!(
        code,
        0x8026_3001 // DWM_E_COMPOSITIONDISABLED
            | 0x887A_0005 // DXGI_ERROR_DEVICE_REMOVED
            | 0x887A_0006 // DXGI_ERROR_DEVICE_HUNG
            | 0x887A_0007 // DXGI_ERROR_DEVICE_RESET
            | 0x887A_0020 // DXGI_ERROR_DRIVER_INTERNAL_ERROR
            | 0x8000_0013 // RO_E_CLOSED
            | 0x8000_4004 // E_ABORT
            | 0x8001_0108 // RPC_E_DISCONNECTED
            | 0x8007_06BA // RPC_S_SERVER_UNAVAILABLE
            | 0x8898_0800..=0x8898_08FF // DCOMPOSITION_ERROR_*
    )
}

fn is_dwm_composition_enabled() -> bool {
    unsafe { DwmIsCompositionEnabled().map(|b| b.as_bool()).unwrap_or(false) }
}

struct StaEngine {
    // Drop order is critical on Windows 11 WinRT Composition:
    // surfaces -> brushes -> anim_res -> interop -> compositor -> _dq (LAST!).
    surfaces: HashMap<String, SurfaceState>,
    recovery_specs: HashMap<String, SavedSurfaceSpec>,
    effect_brushes: HashMap<EffectCacheKey, CachedEffectBrush>,
    mica_brush: Option<CompositionBrush>,
    mica_attempted: bool,
    solid_brush: Option<CompositionColorBrush>,
    solid_brush_rgb: (u8, u8, u8),
    anim_res: Option<AnimResources>,
    interop: Option<ICompositorDesktopInterop>,
    compositor: Option<Compositor>,
    recovery_hwnd: HWND,
    dwm_recovery_scheduled: bool,
    dwm_recovery_retries: u8,
    class_name_wide: Vec<u16>,
    style: BackdropStyle,
    transparency_enabled: bool,
    last_transparency_check: Instant,
    /// MUST stay the final field so every DComp object drops strictly BEFORE the STA
    /// `DispatcherQueueController` shuts down (prevents teardown access violations).
    _dq: DispatcherQueueController,
}

unsafe extern "system" fn backdrop_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATEANDEAT as isize),
        WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
        WM_SETFOCUS => return LRESULT(0),
        WM_DWMCOMPOSITIONCHANGED => {
            let _ = PostThreadMessageW(
                GetCurrentThreadId(),
                WM_APP_BACKDROP_DWM_RECOVER,
                WPARAM(0),
                LPARAM(0),
            );
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn create_compositor_bundle(
    solid_rgb: (u8, u8, u8),
) -> windows::core::Result<(
    Compositor,
    ICompositorDesktopInterop,
    CompositionColorBrush,
    AnimResources,
)> {
    let compositor = Compositor::new()?;
    let interop: ICompositorDesktopInterop = compositor.cast()?;
    // Probe HostBackdropBrush availability so unsupported/mid-restart DWM states cleanly degrade.
    let _probe = compositor.CreateHostBackdropBrush()?;
    let solid_brush = compositor.CreateColorBrushWithColor(Color {
        A: 255,
        R: solid_rgb.0,
        G: solid_rgb.1,
        B: solid_rgb.2,
    })?;
    let anim_res = AnimResources::new(&compositor);
    Ok((compositor, interop, solid_brush, anim_res))
}

impl StaEngine {
    fn try_new(class_name: &str) -> windows::core::Result<Self> {
        let dq_opts = DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_STA,
        };
        let dq = unsafe { CreateDispatcherQueueController(dq_opts)? };
        let default_style = BackdropStyle::matte_default();
        let (compositor, interop, solid_brush, anim_res) =
            create_compositor_bundle(default_style.solid_rgb)?;

        let class_name_wide = wide_null(class_name);
        let hinst = unsafe { GetModuleHandleW(None)? };
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(backdrop_wnd_proc),
            hInstance: hinst.into(),
            // The underlay is hit-testable wherever the window above it is clipped away (rounded
            // corners). A class without a cursor shows the busy spinner there.
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
            lpszClassName: PCWSTR(class_name_wide.as_ptr()),
            ..Default::default()
        };
        let atom = unsafe { RegisterClassExW(&wc) };
        if atom == 0 {
            // Class may already be registered in this process (e.g. second test instance);
            // CreateWindowExW will confirm whether the class is usable.
        }

        // Hidden top-level helper HWND that always receives broadcast `WM_DWMCOMPOSITIONCHANGED`
        // and hosts `TIMER_DWM_RECOVER` even while all surface underlays are torn down during reset.
        let recovery_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                PCWSTR(class_name_wide.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND::default(),
                None,
                hinst,
                None,
            )?
        };

        let transparency_enabled = read_windows_transparency_enabled();
        Ok(Self {
            surfaces: HashMap::new(),
            recovery_specs: HashMap::new(),
            effect_brushes: HashMap::new(),
            mica_brush: None,
            mica_attempted: false,
            solid_brush: Some(solid_brush),
            solid_brush_rgb: default_style.solid_rgb,
            anim_res: Some(anim_res),
            interop: Some(interop),
            compositor: Some(compositor),
            recovery_hwnd,
            dwm_recovery_scheduled: false,
            dwm_recovery_retries: 0,
            class_name_wide,
            style: default_style,
            transparency_enabled,
            last_transparency_check: Instant::now(),
            _dq: dq,
        })
    }

    fn sync_solid_brush_color(&mut self, rgb: (u8, u8, u8)) {
        if self.solid_brush_rgb != rgb {
            if let Some(ref solid) = self.solid_brush {
                let color = Color {
                    A: 255,
                    R: rgb.0,
                    G: rgb.1,
                    B: rgb.2,
                };
                let _ = solid.SetColor(color);
            }
            self.solid_brush_rgb = rgb;
        }
    }

    fn build_effect_brush(
        &self,
        params: GlassEffectParams,
    ) -> windows::core::Result<CachedEffectBrush> {
        let compositor = self
            .compositor
            .as_ref()
            .ok_or_else(|| windows::core::Error::from(HRESULT(0x8026_3001u32 as i32)))?;
        let host_brush = compositor.CreateHostBackdropBrush()?;
        let source_name = HSTRING::from("backdrop");
        let src_param = CompositionEffectSourceParameter::Create(&source_name)?;

        let blur_eff: IGraphicsEffect = GaussianBlurEffect {
            name: RwLock::new(HSTRING::from("Blur")),
            blur_amount: params.blur_amount,
            source: src_param.cast()?,
        }
        .into();

        // Try full GaussianBlur -> Saturation chain first; degrade cleanly to blur-only if rejected.
        let sat_eff: IGraphicsEffect = SaturationEffect {
            name: RwLock::new(HSTRING::from("Sat")),
            saturation: params.saturation,
            source: blur_eff.cast()?,
        }
        .into();

        let factory = compositor
            .CreateEffectFactory(&sat_eff)
            .or_else(|_| compositor.CreateEffectFactory(&blur_eff))?;

        let brush = factory.CreateBrush()?;
        brush.SetSourceParameter(&source_name, &host_brush)?;
        Ok(CachedEffectBrush {
            _factory: factory,
            brush,
        })
    }

    fn get_or_build_effect_brush(&mut self, params: GlassEffectParams) -> Option<CompositionBrush> {
        let key = EffectCacheKey::from_params(params);
        if !self.effect_brushes.contains_key(&key) {
            if self.effect_brushes.len() >= MAX_EFFECT_BRUSH_CACHE {
                self.effect_brushes.clear();
            }
            match self.build_effect_brush(params) {
                Ok(built) => {
                    self.effect_brushes.insert(key, built);
                }
                Err(err) if is_dwm_device_lost_hresult(err.code()) => {
                    self.handle_dwm_device_lost_signal();
                    return None;
                }
                Err(_) => {}
            }
        }
        self.effect_brushes
            .get(&key)
            .and_then(|cached| cached.brush.cast::<CompositionBrush>().ok())
    }

    fn get_or_build_mica_brush(&mut self) -> Option<CompositionBrush> {
        if !self.mica_attempted {
            self.mica_attempted = true;
            if let Some(ref compositor) = self.compositor {
                match compositor.TryCreateBlurredWallpaperBackdropBrush() {
                    Ok(wallpaper_brush) => {
                        if let Ok(casted) = wallpaper_brush.cast::<CompositionBrush>() {
                            self.mica_brush = Some(casted);
                        }
                    }
                    Err(err) if is_dwm_device_lost_hresult(err.code()) => {
                        self.handle_dwm_device_lost_signal();
                        return None;
                    }
                    Err(_) => {}
                }
            }
        }
        self.mica_brush.clone()
    }

    fn active_brush(&mut self, style: BackdropStyle) -> Option<CompositionBrush> {
        self.compositor.as_ref()?;
        self.sync_solid_brush_color(style.solid_rgb);

        if !self.transparency_enabled || !style.requires_underlay() {
            if let Some(ref solid) = self.solid_brush {
                if let Ok(b) = solid.cast::<CompositionBrush>() {
                    return Some(b);
                }
            }
        }

        if style.mode == NativeBackdropMode::Mica {
            if let Some(mica) = self.get_or_build_mica_brush() {
                return Some(mica);
            }
            self.compositor.as_ref()?;
        }

        if let Some(params) = style.effect_params() {
            if let Some(effect) = self.get_or_build_effect_brush(params) {
                return Some(effect);
            }
            self.compositor.as_ref()?;
        }

        self.solid_brush
            .as_ref()
            .and_then(|solid| solid.cast::<CompositionBrush>().ok())
    }

    /// Immediately hides every live underlay HWND (zero black rectangles) and schedules a
    /// coalesced compositor rebuild on `TIMER_DWM_RECOVER`.
    fn handle_dwm_device_lost_signal(&mut self) {
        if let Some(ref anim_res) = self.anim_res {
            for surface in self.surfaces.values_mut() {
                cancel_pending_hide(surface);
                hide_underlay_only(surface, anim_res);
            }
        } else {
            for surface in self.surfaces.values_mut() {
                cancel_pending_hide(surface);
                if !surface.hosted_on_owner {
                    unsafe {
                        let _ = ShowWindow(surface.hwnd, SW_HIDE);
                    }
                }
                surface.underlay_shown = false;
                surface.brush_attached = false;
            }
        }
        self.schedule_dwm_recovery(DWM_RECOVERY_COALESCE_MS);
    }

    fn schedule_dwm_recovery(&mut self, delay_ms: u32) {
        if !unsafe { IsWindow(self.recovery_hwnd).as_bool() } {
            return;
        }
        self.dwm_recovery_scheduled = true;
        unsafe {
            let _ = SetTimer(self.recovery_hwnd, TIMER_DWM_RECOVER, delay_ms.max(16), None);
        }
    }

    fn cancel_dwm_recovery_timer(&mut self) {
        self.dwm_recovery_scheduled = false;
        if unsafe { IsWindow(self.recovery_hwnd).as_bool() } {
            unsafe {
                let _ = KillTimer(self.recovery_hwnd, TIMER_DWM_RECOVER);
            }
        }
    }

    /// Tears down all stale DComp surfaces/brushes/Compositor (leaving 0 visible or black HWNDs),
    /// then rebuilds a fresh `Compositor` + `DesktopWindowTarget` for every surviving surface.
    /// Surfaces whose owner is currently hidden or whose `logical_visible == false` stay strictly
    /// hidden (`SW_HIDE`, brush detached).
    fn recover_from_dwm_reset(&mut self) {
        self.cancel_dwm_recovery_timer();

        // Preserve latest logical state of every live surface before tearing down stale targets.
        for (label, surface) in self.surfaces.drain() {
            let spec = surface.to_spec();
            destroy_surface(surface);
            if is_valid_owner(spec.owner_hwnd) {
                self.recovery_specs.insert(label, spec);
            }
        }
        self.recovery_specs
            .retain(|_, spec| is_valid_owner(spec.owner_hwnd));

        // Release old compositor & GPU resources in strict reverse dependency order.
        self.effect_brushes.clear();
        self.mica_brush = None;
        self.mica_attempted = false;
        self.anim_res = None;
        self.solid_brush = None;
        self.interop = None;
        self.compositor = None;

        if !is_dwm_composition_enabled() {
            if self.dwm_recovery_retries < DWM_RECOVERY_MAX_RETRIES {
                self.dwm_recovery_retries = self.dwm_recovery_retries.saturating_add(1);
                self.schedule_dwm_recovery(DWM_RECOVERY_RETRY_MS);
            }
            return;
        }

        let solid_rgb = self.style.solid_rgb;
        match create_compositor_bundle(solid_rgb) {
            Ok((compositor, interop, solid_brush, anim_res)) => {
                self.compositor = Some(compositor);
                self.interop = Some(interop);
                self.solid_brush = Some(solid_brush);
                self.solid_brush_rgb = solid_rgb;
                self.anim_res = Some(anim_res);
                self.dwm_recovery_retries = 0;
                self.last_transparency_check = Instant::now();
                self.transparency_enabled = read_windows_transparency_enabled();

                let specs: Vec<(String, SavedSurfaceSpec)> = self.recovery_specs.drain().collect();
                for (label, spec) in specs {
                    if is_backdrop_excluded_label(&label) || !is_valid_owner(spec.owner_hwnd) {
                        continue;
                    }
                    let Ok(mut surface) = self.create_surface(
                        &label,
                        spec.owner_hwnd,
                        spec.outer_rect,
                        spec.insets,
                        spec.corner_radius_px,
                        spec.topmost,
                    ) else {
                        continue;
                    };
                    surface.logical_visible = spec.logical_visible;
                    self.surfaces.insert(label, surface);
                }
                self.reapply_style_to_surfaces();
            }
            Err(_) => {
                if self.dwm_recovery_retries < DWM_RECOVERY_MAX_RETRIES {
                    self.dwm_recovery_retries = self.dwm_recovery_retries.saturating_add(1);
                    self.schedule_dwm_recovery(DWM_RECOVERY_RETRY_MS);
                }
            }
        }
    }

    fn refresh_transparency_setting(&mut self, force: bool) {
        if !force && self.last_transparency_check.elapsed() < TRANSPARENCY_REFRESH_MIN_INTERVAL {
            return;
        }
        self.last_transparency_check = Instant::now();
        let now = read_windows_transparency_enabled();
        if now != self.transparency_enabled {
            self.transparency_enabled = now;
            self.reapply_style_to_surfaces();
        }
    }

    fn reapply_style_to_surfaces(&mut self) {
        let style = self.style;
        let transparency = self.transparency_enabled;

        if !style.requires_underlay() {
            self.sync_solid_brush_color(style.solid_rgb);
            if let Some(ref anim_res) = self.anim_res {
                for surface in self.surfaces.values_mut() {
                    cancel_pending_hide(surface);
                    if surface.underlay_shown
                        || surface.brush_attached
                        || is_surface_underlay_hwnd_visible(surface)
                    {
                        hide_underlay_only(surface, anim_res);
                    }
                    surface.applied_style = Some(style);
                    surface.applied_transparency = transparency;
                }
            }
            return;
        }

        let Some(brush) = self.active_brush(style) else {
            return;
        };
        let mut device_lost = false;
        if let Some(ref anim_res) = self.anim_res {
            for surface in self.surfaces.values_mut() {
                if surface.logical_visible && surface_can_show(surface) {
                    cancel_pending_hide(surface);
                    if let Err(err) = surface.sprite.SetBrush(&brush) {
                        if is_dwm_device_lost_hresult(err.code()) {
                            device_lost = true;
                        }
                        hide_underlay_only(surface, anim_res);
                        continue;
                    }
                    surface.brush_attached = true;
                    surface.applied_style = Some(style);
                    surface.applied_transparency = transparency;
                    if !surface.underlay_shown || !is_surface_underlay_hwnd_visible(surface) {
                        stop_surface_animations(&surface.sprite, anim_res);
                        apply_card_geometry(&surface.sprite, &surface.rrect, surface.card);
                        if let Err(err) = surface.sprite.SetIsVisible(true) {
                            if is_dwm_device_lost_hresult(err.code()) {
                                device_lost = true;
                            }
                            hide_underlay_only(surface, anim_res);
                            continue;
                        }
                        if !surface.hosted_on_owner {
                            position_underlay_behind_owner(
                                surface.hwnd,
                                surface.owner_hwnd,
                                surface.outer_rect,
                                true,
                            );
                        }
                        surface.underlay_shown = true;
                    }
                } else if surface.underlay_shown
                    || surface.brush_attached
                    || is_surface_underlay_hwnd_visible(surface)
                {
                    cancel_pending_hide(surface);
                    hide_underlay_only(surface, anim_res);
                }
            }
        }
        if device_lost {
            self.handle_dwm_device_lost_signal();
        }
    }

    fn ensure_surface_brush(&mut self, label: &str, style: BackdropStyle) -> bool {
        let transparency = self.transparency_enabled;
        let needs_update = match self.surfaces.get(label) {
            Some(s) => {
                !s.brush_attached
                    || s.applied_style != Some(style)
                    || s.applied_transparency != transparency
            }
            None => return false,
        };
        if !needs_update {
            return true;
        }
        let Some(brush) = self.active_brush(style) else {
            return false;
        };
        let mut device_lost = false;
        let ok = if let Some(surface) = self.surfaces.get_mut(label) {
            match surface.sprite.SetBrush(&brush) {
                Ok(()) => {
                    surface.brush_attached = true;
                    surface.applied_style = Some(style);
                    surface.applied_transparency = transparency;
                    true
                }
                Err(err) => {
                    if is_dwm_device_lost_hresult(err.code()) {
                        device_lost = true;
                    }
                    if let Some(ref anim_res) = self.anim_res {
                        hide_underlay_only(surface, anim_res);
                    }
                    false
                }
            }
        } else {
            false
        };
        if device_lost {
            self.handle_dwm_device_lost_signal();
        }
        ok
    }

    fn create_surface(
        &mut self,
        label: &str,
        owner_hwnd: isize,
        outer_rect: PixelRect,
        insets: BackdropInsets,
        corner_radius_px: f32,
        topmost: bool,
    ) -> windows::core::Result<SurfaceState> {
        let compositor = self
            .compositor
            .as_ref()
            .ok_or_else(|| windows::core::Error::from(HRESULT(0x8026_3001u32 as i32)))?;
        let interop = self
            .interop
            .as_ref()
            .ok_or_else(|| windows::core::Error::from(HRESULT(0x8026_3001u32 as i32)))?;

        // Desktop windows (`explorer`, `task_manager`, `settings`, `screenshot_editor`) attach
        // their DComp `DesktopWindowTarget` directly onto `owner_hwnd` (`isTopmost = false`,
        // strictly behind WebView2). Replacing `tao`'s legacy Vista `DwmEnableBlurBehindWindow`
        // with `DwmExtendFrameIntoClientArea(-1)` + `DWMWA_USE_HOSTBACKDROPBRUSH` lets Win11 DWM
        // render full Gaussian blur beneath WebView2 AND move backdrop + content in one atomic
        // frame with 0-frame drag lag.
        let mut hosted_on_owner = false;
        let mut owned_target_opt: Option<(HWND, DesktopWindowTarget)> = None;
        if is_owner_hosted_backdrop_label(label) && is_valid_owner(owner_hwnd) {
            let owner = HWND(owner_hwnd as *mut c_void);
            unsafe {
                let st = GetWindowLongPtrW(owner, GWL_STYLE);
                if (st & (WS_CLIPCHILDREN.0 as isize)) != 0 {
                    SetWindowLongPtrW(owner, GWL_STYLE, st & !(WS_CLIPCHILDREN.0 as isize));
                }
                let disable_legacy_bb = DWM_BLURBEHIND {
                    dwFlags: DWM_BB_ENABLE,
                    fEnable: BOOL(0),
                    hRgnBlur: HRGN::default(),
                    fTransitionOnMaximized: BOOL(0),
                };
                let _ = DwmEnableBlurBehindWindow(owner, &disable_legacy_bb);
                let sheet_margins = MARGINS {
                    cxLeftWidth: -1,
                    cxRightWidth: -1,
                    cyTopHeight: -1,
                    cyBottomHeight: -1,
                };
                let _ = DwmExtendFrameIntoClientArea(owner, &sheet_margins);
                let use_host_backdrop = BOOL(1);
                let _ = DwmSetWindowAttribute(
                    owner,
                    DWMWA_USE_HOSTBACKDROPBRUSH,
                    &use_host_backdrop as *const _ as *const c_void,
                    std::mem::size_of_val(&use_host_backdrop) as u32,
                );
            }
            if let Ok(target) = unsafe { interop.CreateDesktopWindowTarget(owner, false) } {
                hosted_on_owner = true;
                owned_target_opt = Some((owner, target));
            }
        }

        let (hwnd, target) = if let Some(pair) = owned_target_opt {
            pair
        } else {
            let hinst = unsafe { GetModuleHandleW(None)? };
            let mut ex_style = WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TRANSPARENT
                | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW;
            if topmost {
                ex_style |= WS_EX_TOPMOST;
            }
            let hwnd = unsafe {
                CreateWindowExW(
                    ex_style,
                    PCWSTR(self.class_name_wide.as_ptr()),
                    PCWSTR::null(),
                    WS_POPUP | WS_CLIPSIBLINGS,
                    outer_rect.left,
                    outer_rect.top,
                    outer_rect.width().max(1),
                    outer_rect.height().max(1),
                    HWND::default(),
                    None,
                    hinst,
                    None,
                )?
            };

            unsafe {
                let use_host_backdrop = BOOL(1);
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_HOSTBACKDROPBRUSH,
                    &use_host_backdrop as *const _ as *const c_void,
                    std::mem::size_of_val(&use_host_backdrop) as u32,
                );
                let ncrp = DWMNCRP_DISABLED;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_NCRENDERING_POLICY,
                    &ncrp as *const _ as *const c_void,
                    std::mem::size_of_val(&ncrp) as u32,
                );
                let border_none = DWMWA_COLOR_NONE;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_BORDER_COLOR,
                    &border_none as *const _ as *const c_void,
                    std::mem::size_of_val(&border_none) as u32,
                );
                let no_round = DWMWCP_DONOTROUND;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &no_round as *const _ as *const c_void,
                    std::mem::size_of_val(&no_round) as u32,
                );
            }

            let target = match unsafe { interop.CreateDesktopWindowTarget(hwnd, false) } {
                Ok(t) => t,
                Err(e) => {
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                    return Err(e);
                }
            };
            (hwnd, target)
        };

        let root = compositor.CreateContainerVisual()?;
        let sprite = compositor.CreateSpriteVisual()?;
        // Start detached & hidden so pre-warmed/Matte surfaces consume 0 DWM GPU blur work.
        let _ = sprite.SetIsVisible(false);

        let corner_radius_px = sanitize_corner_radius(corner_radius_px);
        let card = compute_card_geometry(outer_rect, insets, corner_radius_px);
        let rrect = compositor.CreateRoundedRectangleGeometry()?;
        let clip = compositor.CreateGeometricClipWithGeometry(&rrect)?;
        sprite.SetClip(&clip)?;
        apply_card_geometry(&sprite, &rrect, card);

        root.Children()?.InsertAtTop(&sprite)?;
        target.SetRoot(&root)?;

        Ok(SurfaceState {
            hwnd,
            owner_hwnd,
            hosted_on_owner,
            outer_rect,
            insets,
            corner_radius_px,
            card,
            topmost,
            logical_visible: false,
            underlay_shown: false,
            brush_attached: false,
            applied_style: None,
            applied_transparency: self.transparency_enabled,
            anim_gen: 0,
            pending_hide_gen: None,
            _clip: clip,
            rrect,
            sprite,
            _root: root,
            target,
        })
    }

    fn handle_cmd(&mut self, cmd: BackdropCmd) -> bool {
        if matches!(cmd, BackdropCmd::Shutdown) {
            return false;
        }
        if matches!(cmd, BackdropCmd::RecoverDwm) {
            self.recover_from_dwm_reset();
            return true;
        }

        // While the compositor is temporarily torn down during a DWM/GPU reset, keep recovery
        // specs up to date and attempt an opportunistic rebuild if DWM is already back.
        if self.compositor.is_none() {
            if is_dwm_composition_enabled() {
                self.recover_from_dwm_reset();
            }
            if self.compositor.is_none() {
                self.update_recovery_spec_while_lost(cmd);
                return true;
            }
        }

        match cmd {
            BackdropCmd::AttachOrSync {
                label,
                owner_hwnd,
                outer_rect_px,
                card_inset_px,
                corner_radius_px,
                style,
                visible,
            } => {
                if is_backdrop_excluded_label(&label) {
                    return true;
                }
                let corner_radius_px = sanitize_corner_radius(corner_radius_px);
                let style_changed = self.style != style;
                self.style = style;
                self.refresh_transparency_setting(false);
                if style_changed {
                    self.reapply_style_to_surfaces();
                    if self.compositor.is_none() {
                        return true;
                    }
                }

                // If an owner-hosted desktop window was recreated with a new HWND, tear down the
                // old `DesktopWindowTarget` so a fresh target attaches to the new `owner_hwnd`.
                let needs_rebind = self
                    .surfaces
                    .get(&label)
                    .is_some_and(|s| s.hosted_on_owner && s.owner_hwnd != owner_hwnd);
                if needs_rebind {
                    if let Some(old) = self.surfaces.remove(&label) {
                        destroy_surface(old);
                    }
                }

                let mut just_created = false;
                if !self.surfaces.contains_key(&label) {
                    let initial_topmost = if is_valid_owner(owner_hwnd) {
                        owner_is_topmost(owner_hwnd)
                    } else {
                        default_backdrop_topmost_for_label(&label)
                    };
                    match self.create_surface(
                        &label,
                        owner_hwnd,
                        outer_rect_px,
                        card_inset_px,
                        corner_radius_px,
                        initial_topmost,
                    ) {
                        Ok(surface) => {
                            self.surfaces.insert(label.clone(), surface);
                            just_created = true;
                        }
                        Err(err) => {
                            if is_dwm_device_lost_hresult(err.code()) {
                                self.recovery_specs.insert(
                                    label,
                                    SavedSurfaceSpec {
                                        owner_hwnd,
                                        outer_rect: outer_rect_px,
                                        insets: card_inset_px,
                                        corner_radius_px,
                                        topmost: initial_topmost,
                                        logical_visible: visible,
                                    },
                                );
                                self.handle_dwm_device_lost_signal();
                            }
                            return true;
                        }
                    }
                }

                let next_card =
                    compute_card_geometry(outer_rect_px, card_inset_px, corner_radius_px);
                let can_show = !next_card.is_empty() && is_owner_visible_for_underlay(owner_hwnd);
                let mut want_underlay = visible && style.requires_underlay() && can_show;
                if want_underlay && !self.ensure_surface_brush(&label, style) {
                    want_underlay = false;
                }

                let mut device_lost = false;
                if let (Some(anim_res), Some(surface)) =
                    (self.anim_res.as_ref(), self.surfaces.get_mut(&label))
                {
                    let geom_changed = just_created
                        || surface.outer_rect != outer_rect_px
                        || surface.insets != card_inset_px
                        || (surface.corner_radius_px - corner_radius_px).abs() > 0.01;
                    let owner_changed = surface.owner_hwnd != owner_hwnd;
                    let logical_vis_changed = surface.logical_visible != visible;
                    let hwnd_vis = is_surface_underlay_hwnd_visible(surface);
                    let underlay_vis_changed =
                        surface.underlay_shown != want_underlay || hwnd_vis != want_underlay;

                    surface.logical_visible = visible;

                    // Short-circuit pure no-op sync calls only when real HWND visibility matches.
                    if !geom_changed
                        && !owner_changed
                        && !logical_vis_changed
                        && !underlay_vis_changed
                        && (want_underlay || !surface.brush_attached)
                    {
                        return true;
                    }

                    let prev_size_changed = just_created
                        || surface.outer_rect.width() != outer_rect_px.width()
                        || surface.outer_rect.height() != outer_rect_px.height()
                        || surface.insets != card_inset_px
                        || (surface.corner_radius_px - corner_radius_px).abs() > 0.01;
                    surface.owner_hwnd = owner_hwnd;
                    surface.outer_rect = outer_rect_px;
                    surface.insets = card_inset_px;
                    surface.corner_radius_px = corner_radius_px;

                    if geom_changed && (!surface.hosted_on_owner || prev_size_changed) {
                        surface.card = next_card;
                        stop_surface_animations(&surface.sprite, anim_res);
                        apply_card_geometry(&surface.sprite, &surface.rrect, surface.card);
                    }

                    if want_underlay {
                        cancel_pending_hide(surface);
                        if !surface.underlay_shown {
                            stop_surface_animations(&surface.sprite, anim_res);
                            apply_card_geometry(&surface.sprite, &surface.rrect, surface.card);
                        }
                        if let Err(err) = surface.sprite.SetIsVisible(true) {
                            if is_dwm_device_lost_hresult(err.code()) {
                                device_lost = true;
                            }
                            hide_underlay_only(surface, anim_res);
                        } else {
                            if !surface.hosted_on_owner
                                && (geom_changed || owner_changed || underlay_vis_changed)
                            {
                                position_underlay_behind_owner(
                                    surface.hwnd,
                                    owner_hwnd,
                                    outer_rect_px,
                                    true,
                                );
                            }
                            surface.underlay_shown = true;
                        }
                    } else {
                        cancel_pending_hide(surface);
                        if surface.underlay_shown
                            || underlay_vis_changed
                            || surface.brush_attached
                            || hwnd_vis
                        {
                            hide_underlay_only(surface, anim_res);
                        }
                        if geom_changed && !surface.hosted_on_owner {
                            position_underlay_hidden(surface.hwnd, outer_rect_px);
                        }
                    }
                }
                if device_lost {
                    self.handle_dwm_device_lost_signal();
                }
                true
            }
            BackdropCmd::SyncPosition {
                label,
                owner_hwnd,
                x,
                y,
            } => {
                if let Some(surface) = self.surfaces.get_mut(&label) {
                    let w = surface.outer_rect.width().max(1);
                    let h = surface.outer_rect.height().max(1);
                    if surface.outer_rect.left == x
                        && surface.outer_rect.top == y
                        && (owner_hwnd == 0 || surface.owner_hwnd == owner_hwnd)
                    {
                        return true;
                    }
                    surface.outer_rect = PixelRect::new(x, y, x + w, y + h);
                    if owner_hwnd != 0 {
                        surface.owner_hwnd = owner_hwnd;
                    }
                    if surface.hosted_on_owner {
                        return true;
                    }
                    if surface.underlay_shown && surface_can_show(surface) {
                        move_underlay_behind_owner(surface.hwnd, surface.owner_hwnd, x, y);
                    } else {
                        if let Some(ref anim_res) = self.anim_res {
                            if surface.underlay_shown
                                || surface.brush_attached
                                || is_surface_underlay_hwnd_visible(surface)
                            {
                                hide_underlay_only(surface, anim_res);
                            }
                        }
                        position_underlay_hidden(surface.hwnd, surface.outer_rect);
                    }
                }
                true
            }
            BackdropCmd::SyncBounds {
                label,
                owner_hwnd,
                outer_rect_px,
            } => {
                if is_backdrop_excluded_label(&label) {
                    return true;
                }
                if let (Some(anim_res), Some(surface)) =
                    (self.anim_res.as_ref(), self.surfaces.get_mut(&label))
                {
                    if owner_hwnd != 0 {
                        surface.owner_hwnd = owner_hwnd;
                    }
                    let rect_changed = surface.outer_rect != outer_rect_px;
                    let size_changed = surface.outer_rect.width() != outer_rect_px.width()
                        || surface.outer_rect.height() != outer_rect_px.height();
                    if !rect_changed && owner_hwnd == 0 {
                        return true;
                    }
                    surface.outer_rect = outer_rect_px;
                    if surface.hosted_on_owner {
                        // DWM moves the owner-hosted DesktopWindowTarget atomically with the window;
                        // only update the rounded clip visual when dimensions actually change.
                        if size_changed {
                            surface.card = compute_card_geometry(
                                outer_rect_px,
                                surface.insets,
                                surface.corner_radius_px,
                            );
                            update_card_clip_geometry(&surface.sprite, &surface.rrect, surface.card);
                        }
                        if surface.underlay_shown && !surface_can_show(surface) {
                            hide_underlay_only(surface, anim_res);
                        }
                        return true;
                    }
                    let next_card = compute_card_geometry(
                        outer_rect_px,
                        surface.insets,
                        surface.corner_radius_px,
                    );
                    if rect_changed {
                        surface.card = next_card;
                        update_card_clip_geometry(&surface.sprite, &surface.rrect, surface.card);
                    }
                    if surface.underlay_shown {
                        if surface_can_show(surface) {
                            position_underlay_behind_owner(
                                surface.hwnd,
                                surface.owner_hwnd,
                                outer_rect_px,
                                true,
                            );
                        } else {
                            hide_underlay_only(surface, anim_res);
                        }
                    } else if rect_changed {
                        position_underlay_hidden(surface.hwnd, outer_rect_px);
                    }
                }
                true
            }
            BackdropCmd::SetTopmost {
                label,
                owner_hwnd,
                topmost,
            } => {
                if is_backdrop_excluded_label(&label) {
                    return true;
                }
                if let Some(surface) = self.surfaces.get_mut(&label) {
                    if owner_hwnd != 0 {
                        surface.owner_hwnd = owner_hwnd;
                    }
                    if surface.topmost != topmost {
                        surface.topmost = topmost;
                        if !surface.hosted_on_owner {
                            apply_underlay_topmost_band(surface.hwnd, topmost);
                        }
                    }
                    if !surface.hosted_on_owner
                        && surface.underlay_shown
                        && surface_can_show(surface)
                    {
                        anchor_underlay_z_behind_owner(surface.hwnd, surface.owner_hwnd);
                    }
                }
                true
            }
            BackdropCmd::SetTopmostSync {
                label,
                owner_hwnd,
                topmost,
                reply,
            } => {
                if !is_backdrop_excluded_label(&label) {
                    if let Some(surface) = self.surfaces.get_mut(&label) {
                        if owner_hwnd != 0 {
                            surface.owner_hwnd = owner_hwnd;
                        }
                        if surface.topmost != topmost {
                            surface.topmost = topmost;
                            if !surface.hosted_on_owner {
                                apply_underlay_topmost_band(surface.hwnd, topmost);
                            }
                        }
                        if !surface.hosted_on_owner
                            && surface.underlay_shown
                            && surface_can_show(surface)
                        {
                            anchor_underlay_z_behind_owner(surface.hwnd, surface.owner_hwnd);
                        }
                    }
                }
                let _ = reply.send(());
                true
            }
            BackdropCmd::SyncZOrder { label, owner_hwnd } => {
                if let (Some(anim_res), Some(surface)) =
                    (self.anim_res.as_ref(), self.surfaces.get_mut(&label))
                {
                    if owner_hwnd != 0 {
                        surface.owner_hwnd = owner_hwnd;
                    }
                    if surface.underlay_shown {
                        if surface_can_show(surface) {
                            if !surface.hosted_on_owner {
                                anchor_underlay_z_behind_owner(surface.hwnd, surface.owner_hwnd);
                            }
                        } else {
                            hide_underlay_only(surface, anim_res);
                        }
                    }
                }
                true
            }
            BackdropCmd::SetVisible { label, visible } => {
                let can_show = self.surfaces.get(&label).is_some_and(surface_can_show);
                let mut want_underlay = visible && self.style.requires_underlay() && can_show;
                if want_underlay {
                    self.refresh_transparency_setting(false);
                    let style = self.style;
                    if !self.ensure_surface_brush(&label, style) {
                        want_underlay = false;
                    }
                }
                let mut device_lost = false;
                if let (Some(anim_res), Some(surface)) =
                    (self.anim_res.as_ref(), self.surfaces.get_mut(&label))
                {
                    surface.logical_visible = visible;
                    cancel_pending_hide(surface);
                    if want_underlay {
                        stop_surface_animations(&surface.sprite, anim_res);
                        apply_card_geometry(&surface.sprite, &surface.rrect, surface.card);
                        if let Err(err) = surface.sprite.SetIsVisible(true) {
                            if is_dwm_device_lost_hresult(err.code()) {
                                device_lost = true;
                            }
                            hide_underlay_only(surface, anim_res);
                        } else {
                            if !surface.hosted_on_owner {
                                position_underlay_behind_owner(
                                    surface.hwnd,
                                    surface.owner_hwnd,
                                    surface.outer_rect,
                                    true,
                                );
                            }
                            surface.underlay_shown = true;
                        }
                    } else {
                        hide_underlay_only(surface, anim_res);
                    }
                }
                if device_lost {
                    self.handle_dwm_device_lost_signal();
                }
                true
            }
            BackdropCmd::AnimateIn {
                label,
                duration_ms,
                offset_y_px,
                from_scale,
            } => {
                if !self.style.requires_underlay() {
                    if let (Some(anim_res), Some(surface)) =
                        (self.anim_res.as_ref(), self.surfaces.get_mut(&label))
                    {
                        surface.logical_visible = true;
                        cancel_pending_hide(surface);
                        if surface.underlay_shown
                            || surface.brush_attached
                            || is_surface_underlay_hwnd_visible(surface)
                        {
                            hide_underlay_only(surface, anim_res);
                        }
                    }
                    return true;
                }

                let mut can_show = self.surfaces.get(&label).is_some_and(surface_can_show);
                if can_show {
                    self.refresh_transparency_setting(false);
                    let style = self.style;
                    if !self.ensure_surface_brush(&label, style) {
                        can_show = false;
                    }
                }
                let mut device_lost = false;
                if let (Some(anim_res), Some(compositor), Some(surface)) = (
                    self.anim_res.as_ref(),
                    self.compositor.as_ref(),
                    self.surfaces.get_mut(&label),
                ) {
                    surface.logical_visible = true;
                    cancel_pending_hide(surface);
                    if !can_show {
                        hide_underlay_only(surface, anim_res);
                        return true;
                    }

                    apply_card_geometry(&surface.sprite, &surface.rrect, surface.card);
                    if let Err(err) = surface.sprite.SetIsVisible(true) {
                        if is_dwm_device_lost_hresult(err.code()) {
                            device_lost = true;
                        }
                        hide_underlay_only(surface, anim_res);
                    } else {
                        if duration_ms == 0 {
                            stop_surface_animations(&surface.sprite, anim_res);
                            let _ = surface.sprite.SetOpacity(1.0);
                        } else {
                            start_entrance_animations(
                                compositor,
                                anim_res,
                                &surface.sprite,
                                surface.card,
                                duration_ms,
                                offset_y_px,
                                from_scale,
                            );
                        }

                        if !surface.hosted_on_owner {
                            position_underlay_behind_owner(
                                surface.hwnd,
                                surface.owner_hwnd,
                                surface.outer_rect,
                                true,
                            );
                        }
                        surface.underlay_shown = true;
                    }
                }
                if device_lost {
                    self.handle_dwm_device_lost_signal();
                }
                true
            }
            BackdropCmd::AnimateOut {
                label,
                duration_ms,
                offset_y_px,
                to_scale,
            } => {
                if let (Some(anim_res), Some(compositor), Some(surface)) = (
                    self.anim_res.as_ref(),
                    self.compositor.as_ref(),
                    self.surfaces.get_mut(&label),
                ) {
                    surface.logical_visible = false;
                    if !surface.underlay_shown {
                        cancel_pending_hide(surface);
                        if surface.brush_attached || is_surface_underlay_hwnd_visible(surface) {
                            hide_underlay_only(surface, anim_res);
                        }
                        return true;
                    }
                    if duration_ms == 0 || surface.hosted_on_owner {
                        cancel_pending_hide(surface);
                        hide_underlay_only(surface, anim_res);
                        return true;
                    }

                    surface.anim_gen = surface.anim_gen.wrapping_add(1);
                    let hide_gen = surface.anim_gen;
                    surface.pending_hide_gen = Some(hide_gen);

                    start_exit_animations(
                        compositor,
                        anim_res,
                        &surface.sprite,
                        surface.card,
                        duration_ms,
                        offset_y_px,
                        to_scale,
                    );

                    unsafe {
                        let _ = SetTimer(
                            surface.hwnd,
                            TIMER_HIDE_AFTER_EXIT,
                            duration_ms.saturating_add(16),
                            None,
                        );
                    }
                }
                true
            }
            BackdropCmd::SetBackdropStyle { style } => {
                self.style = style;
                self.last_transparency_check = Instant::now();
                self.transparency_enabled = read_windows_transparency_enabled();
                self.reapply_style_to_surfaces();
                true
            }
            BackdropCmd::UpdateSurfaceRadius {
                label,
                corner_radius_px,
            } => {
                let clean_r = sanitize_corner_radius(corner_radius_px);
                let style = self.style;
                let radius_update = match self.surfaces.get(&label) {
                    Some(s) if (s.corner_radius_px - clean_r).abs() > 0.01 => {
                        let next_card = compute_card_geometry(s.outer_rect, s.insets, clean_r);
                        let can_show =
                            !next_card.is_empty() && is_owner_visible_for_underlay(s.owner_hwnd);
                        let needs_reveal = can_show
                            && s.logical_visible
                            && style.requires_underlay()
                            && !s.underlay_shown;
                        Some((next_card, can_show, needs_reveal))
                    }
                    _ => None,
                };
                let Some((next_card, can_show, mut needs_reveal)) = radius_update else {
                    return true;
                };
                if needs_reveal {
                    self.refresh_transparency_setting(false);
                    if !self.ensure_surface_brush(&label, style) {
                        needs_reveal = false;
                    }
                }
                let mut device_lost = false;
                if let (Some(anim_res), Some(surface)) =
                    (self.anim_res.as_ref(), self.surfaces.get_mut(&label))
                {
                    surface.corner_radius_px = clean_r;
                    surface.card = next_card;
                    update_card_clip_geometry(&surface.sprite, &surface.rrect, surface.card);
                    if !can_show
                        && (surface.underlay_shown
                            || surface.brush_attached
                            || is_surface_underlay_hwnd_visible(surface))
                    {
                        hide_underlay_only(surface, anim_res);
                    } else if needs_reveal {
                        if let Err(err) = surface.sprite.SetIsVisible(true) {
                            if is_dwm_device_lost_hresult(err.code()) {
                                device_lost = true;
                            }
                            hide_underlay_only(surface, anim_res);
                        } else {
                            if !surface.hosted_on_owner {
                                position_underlay_behind_owner(
                                    surface.hwnd,
                                    surface.owner_hwnd,
                                    surface.outer_rect,
                                    true,
                                );
                            }
                            surface.underlay_shown = true;
                        }
                    }
                }
                if device_lost {
                    self.handle_dwm_device_lost_signal();
                }
                true
            }
            BackdropCmd::Detach { label } => {
                self.recovery_specs.remove(&label);
                if let Some(surface) = self.surfaces.remove(&label) {
                    destroy_surface(surface);
                }
                true
            }
            #[cfg(test)]
            BackdropCmd::QueryState { label, reply } => {
                let info = self
                    .surfaces
                    .get(&label)
                    .map(|s| (s.hwnd.0 as isize, s.underlay_shown));
                let _ = reply.send(info);
                true
            }
            #[cfg(test)]
            BackdropCmd::QueryDetailedState { label, reply } => {
                let solid_rgb = self.solid_brush_rgb;
                let info = self.surfaces.get(&label).map(|s| DetailedSurfaceState {
                    hwnd: s.hwnd.0 as isize,
                    logical_visible: s.logical_visible,
                    underlay_shown: s.underlay_shown,
                    topmost: s.topmost,
                    outer_rect: s.outer_rect,
                    corner_radius_px: s.corner_radius_px,
                    applied_style: s.applied_style,
                    solid_rgb,
                });
                let _ = reply.send(info);
                true
            }
            BackdropCmd::RecoverDwm | BackdropCmd::Shutdown => unreachable!(),
        }
    }

    fn update_recovery_spec_while_lost(&mut self, cmd: BackdropCmd) {
        match cmd {
            BackdropCmd::AttachOrSync {
                label,
                owner_hwnd,
                outer_rect_px,
                card_inset_px,
                corner_radius_px,
                style,
                visible,
            } => {
                if is_backdrop_excluded_label(&label) {
                    return;
                }
                self.style = style;
                let topmost = if is_valid_owner(owner_hwnd) {
                    owner_is_topmost(owner_hwnd)
                } else {
                    default_backdrop_topmost_for_label(&label)
                };
                self.recovery_specs.insert(
                    label,
                    SavedSurfaceSpec {
                        owner_hwnd,
                        outer_rect: outer_rect_px,
                        insets: card_inset_px,
                        corner_radius_px: sanitize_corner_radius(corner_radius_px),
                        topmost,
                        logical_visible: visible,
                    },
                );
            }
            BackdropCmd::SyncPosition {
                label,
                owner_hwnd,
                x,
                y,
            } => {
                if let Some(spec) = self.recovery_specs.get_mut(&label) {
                    let w = spec.outer_rect.width().max(1);
                    let h = spec.outer_rect.height().max(1);
                    spec.outer_rect = PixelRect::new(x, y, x + w, y + h);
                    if owner_hwnd != 0 {
                        spec.owner_hwnd = owner_hwnd;
                    }
                }
            }
            BackdropCmd::SyncBounds {
                label,
                owner_hwnd,
                outer_rect_px,
            } => {
                if let Some(spec) = self.recovery_specs.get_mut(&label) {
                    spec.outer_rect = outer_rect_px;
                    if owner_hwnd != 0 {
                        spec.owner_hwnd = owner_hwnd;
                    }
                }
            }
            BackdropCmd::SetTopmost {
                label,
                owner_hwnd,
                topmost,
            } => {
                if let Some(spec) = self.recovery_specs.get_mut(&label) {
                    spec.topmost = topmost;
                    if owner_hwnd != 0 {
                        spec.owner_hwnd = owner_hwnd;
                    }
                }
            }
            BackdropCmd::SetTopmostSync {
                label,
                owner_hwnd,
                topmost,
                reply,
            } => {
                if let Some(spec) = self.recovery_specs.get_mut(&label) {
                    spec.topmost = topmost;
                    if owner_hwnd != 0 {
                        spec.owner_hwnd = owner_hwnd;
                    }
                }
                let _ = reply.send(());
            }
            BackdropCmd::SetVisible { label, visible } => {
                if let Some(spec) = self.recovery_specs.get_mut(&label) {
                    spec.logical_visible = visible;
                }
            }
            BackdropCmd::AnimateIn { label, .. } => {
                if let Some(spec) = self.recovery_specs.get_mut(&label) {
                    spec.logical_visible = true;
                }
            }
            BackdropCmd::AnimateOut { label, .. } => {
                if let Some(spec) = self.recovery_specs.get_mut(&label) {
                    spec.logical_visible = false;
                }
            }
            BackdropCmd::SetBackdropStyle { style } => {
                self.style = style;
            }
            BackdropCmd::UpdateSurfaceRadius {
                label,
                corner_radius_px,
            } => {
                if let Some(spec) = self.recovery_specs.get_mut(&label) {
                    spec.corner_radius_px = sanitize_corner_radius(corner_radius_px);
                }
            }
            BackdropCmd::Detach { label } => {
                self.recovery_specs.remove(&label);
            }
            #[cfg(test)]
            BackdropCmd::QueryState { reply, .. } => {
                let _ = reply.send(None);
            }
            #[cfg(test)]
            BackdropCmd::QueryDetailedState { reply, .. } => {
                let _ = reply.send(None);
            }
            BackdropCmd::SyncZOrder { .. } | BackdropCmd::RecoverDwm | BackdropCmd::Shutdown => {}
        }
    }

    fn handle_hide_timer(&mut self, hwnd: HWND) {
        if let Some(ref anim_res) = self.anim_res {
            for surface in self.surfaces.values_mut() {
                if surface.hwnd == hwnd {
                    unsafe {
                        let _ = KillTimer(hwnd, TIMER_HIDE_AFTER_EXIT);
                    }
                    if surface.pending_hide_gen == Some(surface.anim_gen) {
                        surface.pending_hide_gen = None;
                        hide_underlay_only(surface, anim_res);
                    }
                    break;
                }
            }
        }
    }

    fn shutdown_all(mut self) {
        self.cancel_dwm_recovery_timer();
        for (_, surface) in self.surfaces.drain() {
            destroy_surface(surface);
        }
        self.recovery_specs.clear();
        self.effect_brushes.clear();
        self.mica_brush = None;
        self.anim_res = None;
        self.solid_brush = None;
        self.interop = None;
        self.compositor = None;
        unsafe {
            if IsWindow(self.recovery_hwnd).as_bool() {
                let _ = DestroyWindow(self.recovery_hwnd);
            }
            if let Ok(hinst) = GetModuleHandleW(None) {
                let _ = UnregisterClassW(PCWSTR(self.class_name_wide.as_ptr()), hinst);
            }
        }
        // Gracefully shut down the WinRT CoreMessaging DispatcherQueue and pump any remaining
        // shutdown messages before thread exit + `RoUninitialize`, preventing CoreMessaging AVs
        // when multiple STA instances cycle in the same process.
        if let Ok(async_op) = self._dq.ShutdownQueueAsync() {
            let mut msg = MSG::default();
            for _ in 0..64 {
                let mut drained = false;
                unsafe {
                    while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                        drained = true;
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
                if async_op.Status().is_ok_and(|s| s.0 != 0) && !drained {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
        // `_dq` drops here, strictly AFTER every DComp object and HWND has been released.
    }
}

fn update_card_clip_geometry(
    sprite: &SpriteVisual,
    rrect: &CompositionRoundedRectangleGeometry,
    card: CardGeometry,
) {
    let _ = sprite.SetOffset(Vector3::new(card.offset_x, card.offset_y, 0.0));
    let _ = sprite.SetSize(Vector2::new(card.width, card.height));
    let _ = sprite.SetCenterPoint(Vector3::new(card.center_x, card.center_y, 0.0));
    let _ = rrect.SetSize(Vector2::new(card.width, card.height));
    let _ = rrect.SetCornerRadius(Vector2::new(card.corner_radius, card.corner_radius));
}

fn apply_card_geometry(
    sprite: &SpriteVisual,
    rrect: &CompositionRoundedRectangleGeometry,
    card: CardGeometry,
) {
    update_card_clip_geometry(sprite, rrect, card);
    let _ = sprite.SetScale(Vector3::new(1.0, 1.0, 1.0));
    let _ = sprite.SetOpacity(1.0);
}

fn stop_surface_animations(sprite: &SpriteVisual, res: &AnimResources) {
    let _ = sprite.StopAnimation(&res.prop_offset);
    let _ = sprite.StopAnimation(&res.prop_scale);
    let _ = sprite.StopAnimation(&res.prop_opacity);
}

fn start_entrance_animations(
    compositor: &Compositor,
    res: &AnimResources,
    sprite: &SpriteVisual,
    card: CardGeometry,
    duration_ms: u32,
    offset_y_px: f32,
    from_scale: f32,
) {
    let from_scale = if from_scale.is_finite() && from_scale > 0.0 {
        from_scale.clamp(0.5, 1.2)
    } else {
        0.96
    };
    let offset_y_px = if offset_y_px.is_finite() {
        offset_y_px
    } else {
        0.0
    };

    let Some(spring) = res.spring_ease.as_ref() else {
        stop_surface_animations(sprite, res);
        let _ = sprite.SetOpacity(1.0);
        return;
    };

    let dur = duration_to_timespan(duration_ms);
    let opacity_only = offset_y_px.abs() < 0.01 && (from_scale - 1.0).abs() < 0.001;
    if opacity_only {
        let _ = sprite.StopAnimation(&res.prop_offset);
        let _ = sprite.StopAnimation(&res.prop_scale);
        let _ = sprite.SetOffset(Vector3::new(card.offset_x, card.offset_y, 0.0));
        let _ = sprite.SetScale(Vector3::new(1.0, 1.0, 1.0));
    } else {
        if let Ok(offset_anim) = compositor.CreateVector3KeyFrameAnimation() {
            let _ = offset_anim.SetDuration(dur);
            let _ = offset_anim.InsertKeyFrame(
                0.0,
                Vector3::new(card.offset_x, card.offset_y + offset_y_px, 0.0),
            );
            let _ = offset_anim.InsertKeyFrameWithEasingFunction(
                1.0,
                Vector3::new(card.offset_x, card.offset_y, 0.0),
                spring,
            );
            let _ = sprite.StartAnimation(&res.prop_offset, &offset_anim);
        }

        if let Ok(scale_anim) = compositor.CreateVector3KeyFrameAnimation() {
            let _ = scale_anim.SetDuration(dur);
            let _ = scale_anim.InsertKeyFrame(0.0, Vector3::new(from_scale, from_scale, 1.0));
            let _ = scale_anim.InsertKeyFrameWithEasingFunction(
                1.0,
                Vector3::new(1.0, 1.0, 1.0),
                spring,
            );
            let _ = sprite.StartAnimation(&res.prop_scale, &scale_anim);
        }
    }

    let op_ms = if opacity_only {
        duration_ms
    } else {
        entrance_opacity_duration_ms(duration_ms)
    };
    if let (Ok(op_anim), Some(ease_out)) = (
        compositor.CreateScalarKeyFrameAnimation(),
        res.opacity_ease.as_ref(),
    ) {
        let _ = op_anim.SetDuration(duration_to_timespan(op_ms));
        let _ = op_anim.InsertKeyFrame(0.0, 0.0);
        let _ = op_anim.InsertKeyFrameWithEasingFunction(1.0, 1.0, ease_out);
        let _ = sprite.StartAnimation(&res.prop_opacity, &op_anim);
    }
}

fn start_exit_animations(
    compositor: &Compositor,
    res: &AnimResources,
    sprite: &SpriteVisual,
    card: CardGeometry,
    duration_ms: u32,
    offset_y_px: f32,
    to_scale: f32,
) {
    let to_scale = if to_scale.is_finite() && to_scale > 0.0 {
        to_scale.clamp(0.5, 1.2)
    } else {
        0.96
    };
    let offset_y_px = if offset_y_px.is_finite() {
        offset_y_px
    } else {
        0.0
    };

    let Some(exit_ease) = res.exit_ease.as_ref() else {
        return;
    };

    let dur = duration_to_timespan(duration_ms);
    let opacity_only = offset_y_px.abs() < 0.01 && (to_scale - 1.0).abs() < 0.001;
    if opacity_only {
        let _ = sprite.StopAnimation(&res.prop_offset);
        let _ = sprite.StopAnimation(&res.prop_scale);
        let _ = sprite.SetOffset(Vector3::new(card.offset_x, card.offset_y, 0.0));
        let _ = sprite.SetScale(Vector3::new(1.0, 1.0, 1.0));
    } else {
        if let Ok(offset_anim) = compositor.CreateVector3KeyFrameAnimation() {
            let _ = offset_anim.SetDuration(dur);
            let _ =
                offset_anim.InsertKeyFrame(0.0, Vector3::new(card.offset_x, card.offset_y, 0.0));
            let _ = offset_anim.InsertKeyFrameWithEasingFunction(
                1.0,
                Vector3::new(card.offset_x, card.offset_y + offset_y_px, 0.0),
                exit_ease,
            );
            let _ = sprite.StartAnimation(&res.prop_offset, &offset_anim);
        }

        if let Ok(scale_anim) = compositor.CreateVector3KeyFrameAnimation() {
            let _ = scale_anim.SetDuration(dur);
            let _ = scale_anim.InsertKeyFrame(0.0, Vector3::new(1.0, 1.0, 1.0));
            let _ = scale_anim.InsertKeyFrameWithEasingFunction(
                1.0,
                Vector3::new(to_scale, to_scale, 1.0),
                exit_ease,
            );
            let _ = sprite.StartAnimation(&res.prop_scale, &scale_anim);
        }
    }

    if let Ok(op_anim) = compositor.CreateScalarKeyFrameAnimation() {
        let _ = op_anim.SetDuration(dur);
        let _ = op_anim.InsertKeyFrame(0.0, 1.0);
        let _ = op_anim.InsertKeyFrameWithEasingFunction(1.0, 0.0, exit_ease);
        let _ = sprite.StartAnimation(&res.prop_opacity, &op_anim);
    }
}

fn cancel_pending_hide(surface: &mut SurfaceState) {
    surface.anim_gen = surface.anim_gen.wrapping_add(1);
    if surface.pending_hide_gen.take().is_some() {
        unsafe {
            let _ = KillTimer(surface.hwnd, TIMER_HIDE_AFTER_EXIT);
        }
    }
}

fn hide_underlay_only(surface: &mut SurfaceState, res: &AnimResources) {
    stop_surface_animations(&surface.sprite, res);
    // Detach backdrop brush and mark visual invisible so DWM performs 0 GPU blur work while hidden or Matte.
    let _ = surface.sprite.SetIsVisible(false);
    let _ = surface.sprite.SetBrush(None);
    surface.brush_attached = false;
    apply_card_geometry(&surface.sprite, &surface.rrect, surface.card);
    if !surface.hosted_on_owner {
        unsafe {
            let _ = ShowWindow(surface.hwnd, SW_HIDE);
        }
    }
    surface.underlay_shown = false;
}

fn destroy_surface(mut surface: SurfaceState) {
    cancel_pending_hide(&mut surface);
    let _ = surface.sprite.SetIsVisible(false);
    let _ = surface.sprite.SetBrush(None);
    let _ = surface.target.SetRoot(None);
    let hwnd = surface.hwnd;
    let hosted_on_owner = surface.hosted_on_owner;
    // Release DComp DesktopWindowTarget and Visuals strictly before destroying any dedicated underlay HWND.
    drop(surface);
    if !hosted_on_owner {
        unsafe {
            if IsWindow(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

fn sanitize_corner_radius(corner_radius_px: f32) -> f32 {
    if corner_radius_px.is_finite() && corner_radius_px >= 0.0 {
        corner_radius_px
    } else {
        0.0
    }
}

fn is_hwnd_visible(hwnd: HWND) -> bool {
    !hwnd.0.is_null() && unsafe { IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() }
}

fn is_surface_underlay_hwnd_visible(surface: &SurfaceState) -> bool {
    if surface.hosted_on_owner {
        surface.underlay_shown && is_owner_visible_for_underlay(surface.owner_hwnd)
    } else {
        is_hwnd_visible(surface.hwnd)
    }
}

fn surface_can_show(surface: &SurfaceState) -> bool {
    !surface.card.is_empty() && is_owner_visible_for_underlay(surface.owner_hwnd)
}

fn is_valid_owner(owner_hwnd: isize) -> bool {
    if owner_hwnd == 0 {
        return false;
    }
    unsafe { IsWindow(HWND(owner_hwnd as *mut c_void)).as_bool() }
}

/// Returns `true` ONLY when the owner WebView2 HWND exists, is visible (`IsWindowVisible`),
/// and is not minimized (`!IsIconic`). Guarantees a `TestBarDCompBackdrop` underlay can never
/// stay visible behind a hidden OSD, hidden dock, or minimized desktop window.
fn is_owner_visible_for_underlay(owner_hwnd: isize) -> bool {
    if owner_hwnd == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(owner_hwnd as *mut c_void);
        IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool()
    }
}

fn owner_is_topmost(owner_hwnd: isize) -> bool {
    if !is_valid_owner(owner_hwnd) {
        return true;
    }
    unsafe {
        let ex = GetWindowLongPtrW(HWND(owner_hwnd as *mut c_void), GWL_EXSTYLE) as u32;
        (ex & WS_EX_TOPMOST.0) != 0
    }
}

fn apply_underlay_topmost_band(underlay: HWND, topmost: bool) {
    let insert_after = if topmost {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    unsafe {
        let _ = SetWindowPos(
            underlay,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOCOPYBITS,
        );
    }
}

fn position_underlay_behind_owner(
    underlay: HWND,
    owner_hwnd: isize,
    outer_rect: PixelRect,
    show: bool,
) {
    if !show || !is_owner_visible_for_underlay(owner_hwnd) {
        unsafe {
            let _ = SetWindowPos(
                underlay,
                HWND::default(),
                outer_rect.left,
                outer_rect.top,
                outer_rect.width().max(1),
                outer_rect.height().max(1),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_HIDEWINDOW,
            );
        }
        return;
    }

    let owner = HWND(owner_hwnd as *mut c_void);
    unsafe {
        let _ = SetWindowPos(
            underlay,
            owner,
            outer_rect.left,
            outer_rect.top,
            outer_rect.width().max(1),
            outer_rect.height().max(1),
            SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_SHOWWINDOW,
        );
    }
}

fn position_underlay_hidden(underlay: HWND, outer_rect: PixelRect) {
    unsafe {
        let _ = SetWindowPos(
            underlay,
            HWND::default(),
            outer_rect.left,
            outer_rect.top,
            outer_rect.width().max(1),
            outer_rect.height().max(1),
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_HIDEWINDOW,
        );
    }
}

fn move_underlay_behind_owner(underlay: HWND, owner_hwnd: isize, x: i32, y: i32) {
    if !is_valid_owner(owner_hwnd) {
        return;
    }
    let owner = HWND(owner_hwnd as *mut c_void);
    unsafe {
        let _ = SetWindowPos(
            underlay,
            owner,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOCOPYBITS,
        );
    }
}

fn anchor_underlay_z_behind_owner(underlay: HWND, owner_hwnd: isize) {
    if !is_valid_owner(owner_hwnd) {
        return;
    }
    let owner = HWND(owner_hwnd as *mut c_void);
    unsafe {
        let _ = SetWindowPos(
            underlay,
            owner,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

fn cmd_label(cmd: &BackdropCmd) -> Option<&str> {
    match cmd {
        BackdropCmd::AttachOrSync { label, .. }
        | BackdropCmd::SyncPosition { label, .. }
        | BackdropCmd::SyncBounds { label, .. }
        | BackdropCmd::SetTopmost { label, .. }
        | BackdropCmd::SetTopmostSync { label, .. }
        | BackdropCmd::SyncZOrder { label, .. }
        | BackdropCmd::SetVisible { label, .. }
        | BackdropCmd::AnimateIn { label, .. }
        | BackdropCmd::AnimateOut { label, .. }
        | BackdropCmd::UpdateSurfaceRadius { label, .. }
        | BackdropCmd::Detach { label } => Some(label.as_str()),
        #[cfg(test)]
        BackdropCmd::QueryState { label, .. }
        | BackdropCmd::QueryDetailedState { label, .. } => Some(label.as_str()),
        BackdropCmd::SetBackdropStyle { .. }
        | BackdropCmd::RecoverDwm
        | BackdropCmd::Shutdown => None,
    }
}

/// Drops superseded queued commands (e.g., redundant `SyncPosition` / `SyncZOrder` during hover
/// glides, stale `AnimateIn`/`AnimateOut` pairs during rapid `Win` key spam, or repeated
/// `SetBackdropStyle`/`UpdateSurfaceRadius` during slider drags) while preserving exact execution
/// order for geometry/visibility transitions and barrier commands.
fn coalesce_backdrop_cmds(raw: Vec<BackdropCmd>) -> Vec<BackdropCmd> {
    if raw.len() <= 1 {
        return raw;
    }
    let mut keep = vec![true; raw.len()];
    for i in 0..raw.len() {
        if matches!(&raw[i], BackdropCmd::RecoverDwm) {
            for later in &raw[(i + 1)..] {
                if matches!(later, BackdropCmd::Shutdown) {
                    break;
                }
                #[cfg(test)]
                if matches!(
                    later,
                    BackdropCmd::QueryState { .. } | BackdropCmd::QueryDetailedState { .. }
                ) {
                    break;
                }
                if matches!(later, BackdropCmd::RecoverDwm) {
                    keep[i] = false;
                    break;
                }
                // Any state-mutating command after RecoverDwm acts as an ordering barrier.
                break;
            }
            continue;
        }
        if matches!(&raw[i], BackdropCmd::SetBackdropStyle { .. }) {
            for later in &raw[(i + 1)..] {
                if matches!(
                    later,
                    BackdropCmd::Shutdown
                        | BackdropCmd::RecoverDwm
                        | BackdropCmd::AttachOrSync { .. }
                ) {
                    break;
                }
                #[cfg(test)]
                if matches!(
                    later,
                    BackdropCmd::QueryState { .. } | BackdropCmd::QueryDetailedState { .. }
                ) {
                    break;
                }
                if matches!(later, BackdropCmd::SetBackdropStyle { .. }) {
                    keep[i] = false;
                    break;
                }
            }
            continue;
        }

        let Some(lbl) = cmd_label(&raw[i]) else {
            continue;
        };
        for later in &raw[(i + 1)..] {
            if matches!(later, BackdropCmd::Shutdown | BackdropCmd::RecoverDwm) {
                break;
            }
            #[cfg(test)]
            if matches!(
                later,
                BackdropCmd::QueryState { label, .. }
                | BackdropCmd::QueryDetailedState { label, .. }
                if label == lbl
            ) {
                break;
            }
            if cmd_label(later) != Some(lbl) {
                continue;
            }
            match (&raw[i], later) {
                // Consecutive move/z-order/radius updates for the same surface: only the latest matters.
                (
                    BackdropCmd::SyncPosition { .. },
                    BackdropCmd::SyncPosition { .. }
                    | BackdropCmd::SyncBounds { .. }
                    | BackdropCmd::AttachOrSync { .. }
                    | BackdropCmd::Detach { .. },
                )
                | (
                    BackdropCmd::SyncBounds { .. },
                    BackdropCmd::SyncBounds { .. }
                    | BackdropCmd::AttachOrSync { .. }
                    | BackdropCmd::Detach { .. },
                )
                | (
                    BackdropCmd::SetTopmost { .. },
                    BackdropCmd::SetTopmost { .. } | BackdropCmd::Detach { .. },
                )
                | (
                    BackdropCmd::SyncZOrder { .. },
                    BackdropCmd::SyncZOrder { .. }
                    | BackdropCmd::AttachOrSync { .. }
                    | BackdropCmd::SetVisible { .. }
                    | BackdropCmd::AnimateIn { .. }
                    | BackdropCmd::Detach { .. },
                )
                | (
                    BackdropCmd::UpdateSurfaceRadius { .. },
                    BackdropCmd::UpdateSurfaceRadius { .. }
                    | BackdropCmd::AttachOrSync { .. }
                    | BackdropCmd::Detach { .. },
                )
                // Stale animations superseded by a newer transition or hide/detach for the same surface.
                | (
                    BackdropCmd::AnimateIn { .. } | BackdropCmd::AnimateOut { .. },
                    BackdropCmd::AnimateIn { .. }
                    | BackdropCmd::AnimateOut { .. }
                    | BackdropCmd::SetVisible { .. }
                    | BackdropCmd::Detach { .. },
                ) => {
                    keep[i] = false;
                    break;
                }
                _ => {}
            }
        }
    }
    raw.into_iter()
        .zip(keep)
        .filter_map(|(cmd, k)| k.then_some(cmd))
        .collect()
}

fn run_sta_loop(
    rx: Receiver<BackdropCmd>,
    ready_tx: mpsc::SyncSender<Option<u32>>,
    class_name: String,
) {
    let winrt = WinRtGuard::init_sta();
    if !winrt.usable {
        let _ = ready_tx.send(None);
        return;
    }

    // Force creation of the Win32 thread message queue before advertising our thread ID.
    let mut msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);
    }
    let tid = unsafe { GetCurrentThreadId() };

    let mut engine = match StaEngine::try_new(&class_name) {
        Ok(engine) => engine,
        Err(_) => {
            let _ = ready_tx.send(None);
            return;
        }
    };

    let _ = ready_tx.send(Some(tid));

    let mut pending: Vec<BackdropCmd> = Vec::with_capacity(16);
    let mut running = true;
    while running {
        let ret = unsafe { GetMessageW(&mut msg, HWND::default(), 0, 0) };
        if ret.0 <= 0 {
            break;
        }

        if msg.message == WM_APP_BACKDROP_CMD {
            pending.clear();
            while let Ok(cmd) = rx.try_recv() {
                let is_shutdown = matches!(cmd, BackdropCmd::Shutdown);
                pending.push(cmd);
                if is_shutdown {
                    break;
                }
            }
            let batch = coalesce_backdrop_cmds(std::mem::take(&mut pending));
            for cmd in batch {
                if !engine.handle_cmd(cmd) {
                    running = false;
                    break;
                }
            }
            continue;
        }

        if msg.message == WM_APP_BACKDROP_DWM_RECOVER {
            if !engine.dwm_recovery_scheduled {
                engine.handle_dwm_device_lost_signal();
            }
            continue;
        }

        if msg.message == WM_TIMER && msg.wParam.0 == TIMER_HIDE_AFTER_EXIT {
            engine.handle_hide_timer(msg.hwnd);
            continue;
        }

        if msg.message == WM_TIMER && msg.wParam.0 == TIMER_DWM_RECOVER {
            engine.recover_from_dwm_reset();
            continue;
        }

        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    engine.shutdown_all();
}

// ---------------------------------------------------------------------------
// Public Thread-Safe BackdropManager + Global Convenience API
// ---------------------------------------------------------------------------

struct ActiveChannel {
    tx: Sender<BackdropCmd>,
    sta_tid: u32,
    join_handle: Option<JoinHandle<()>>,
}

/// Thread-safe handle to the dedicated DirectComposition backdrop STA worker.
///
/// Degrades gracefully into a safe no-op if DirectComposition or `HostBackdropBrush`
/// is unavailable on the host system.
pub struct BackdropManager {
    active: AtomicBool,
    channel: Mutex<Option<ActiveChannel>>,
}

impl BackdropManager {
    /// Spawns the dedicated DComp STA thread and waits for initialization handshake.
    pub fn new() -> Self {
        Self::with_class_name("TestBarDCompBackdrop")
    }

    /// Spawns a manager using a custom Win32 window class name (useful for isolated tests).
    pub fn with_class_name(class_name: &str) -> Self {
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Option<u32>>(1);
        let cls = class_name.to_string();

        let join_handle = match thread::Builder::new()
            .name("testbar-backdrop-sta".to_string())
            .spawn(move || run_sta_loop(rx, ready_tx, cls))
        {
            Ok(h) => h,
            Err(_) => {
                return Self {
                    active: AtomicBool::new(false),
                    channel: Mutex::new(None),
                };
            }
        };

        match ready_rx.recv() {
            Ok(Some(sta_tid)) => Self {
                active: AtomicBool::new(true),
                channel: Mutex::new(Some(ActiveChannel {
                    tx,
                    sta_tid,
                    join_handle: Some(join_handle),
                })),
            },
            _ => {
                let _ = join_handle.join();
                Self {
                    active: AtomicBool::new(false),
                    channel: Mutex::new(None),
                }
            }
        }
    }

    /// Returns `true` if native DirectComposition `HostBackdropBrush` is active on this machine.
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    fn post(&self, cmd: BackdropCmd) {
        if !self.is_active() {
            return;
        }
        let guard = self.channel.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ch) = guard.as_ref() {
            if ch.tx.send(cmd).is_ok() {
                unsafe {
                    let _ = PostThreadMessageW(
                        ch.sta_tid,
                        WM_APP_BACKDROP_CMD,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
    }

    /// Creates or synchronizes the DComp backdrop underlay for a named surface
    /// (`"taskbar"`, `"taskbar-secondary"`, `"start"`, `"flyout"`, `"explorer"`, `"task_manager"`,
    /// `"osd"`, `"clipboard"`). Explicitly ignores `"alttab"` (`AD-9` §3, `AD-12`).
    #[allow(clippy::too_many_arguments)]
    pub fn attach_or_sync(
        &self,
        label: &str,
        owner_hwnd: isize,
        outer_rect_px: PixelRect,
        card_inset_px: BackdropInsets,
        corner_radius_px: f32,
        style: BackdropStyle,
        visible: bool,
    ) {
        record_prism_surface_shape(label, owner_hwnd, card_inset_px, corner_radius_px);
        if is_backdrop_excluded_label(label) {
            return;
        }
        self.post(BackdropCmd::AttachOrSync {
            label: label.to_string(),
            owner_hwnd,
            outer_rect_px,
            card_inset_px,
            corner_radius_px,
            style,
            visible,
        });
    }

    /// Fast-path position update (e.g. horizontal taskbar hover preview glide) preserving size
    /// and anchoring immediately behind `owner_hwnd`.
    pub fn sync_position(&self, label: &str, owner_hwnd: isize, x: i32, y: i32) {
        if is_backdrop_excluded_label(label) {
            return;
        }
        self.post(BackdropCmd::SyncPosition {
            label: label.to_string(),
            owner_hwnd,
            x,
            y,
        });
    }

    /// Live move/resize bounds sync (invoked from desktop `WM_WINDOWPOSCHANGED` subclassing and
    /// custom borderless resize loops) preserving the surface's Z-order band (`AD-9` §3).
    pub fn sync_bounds(&self, label: &str, owner_hwnd: isize, outer_rect_px: PixelRect) {
        if is_backdrop_excluded_label(label) {
            return;
        }
        self.post(BackdropCmd::SyncBounds {
            label: label.to_string(),
            owner_hwnd,
            outer_rect_px,
        });
    }

    /// Switches a desktop surface underlay between non-topmost and topmost bands dynamically
    /// (e.g. when `task_manager` toggles Always-on-Top) and re-anchors behind `owner_hwnd`.
    pub fn set_topmost(&self, label: &str, owner_hwnd: isize, topmost: bool) {
        if is_backdrop_excluded_label(label) {
            return;
        }
        self.post(BackdropCmd::SetTopmost {
            label: label.to_string(),
            owner_hwnd,
            topmost,
        });
    }

    /// Synchronous variant of `set_topmost` awaiting completion on the DComp STA thread (up to 40ms)
    /// so Z-order demotion before launching a native tray popup menu is guaranteed race-free.
    pub fn set_topmost_sync(&self, label: &str, owner_hwnd: isize, topmost: bool) {
        if is_backdrop_excluded_label(label) {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        self.post(BackdropCmd::SetTopmostSync {
            label: label.to_string(),
            owner_hwnd,
            topmost,
            reply: tx,
        });
        let _ = rx.recv_timeout(Duration::from_millis(40));
    }

    /// Re-anchors an already-visible underlay immediately beneath `owner_hwnd` in its Z-order band.
    pub fn sync_z_order(&self, label: &str, owner_hwnd: isize) {
        if is_backdrop_excluded_label(label) {
            return;
        }
        self.post(BackdropCmd::SyncZOrder {
            label: label.to_string(),
            owner_hwnd,
        });
    }

    /// Shows or hides a surface's underlay without tearing down its visual tree.
    pub fn set_visible(&self, label: &str, visible: bool) {
        self.post(BackdropCmd::SetVisible {
            label: label.to_string(),
            visible,
        });
    }

    /// Runs a compositor-native entrance spring (`Offset` + `Scale` + `Opacity`) synchronized
    /// with the WebView2 CSS transition (`cubic-bezier(0.16, 1, 0.3, 1)`, bottom-center pivot).
    pub fn animate_in(&self, label: &str, duration_ms: u32, offset_y_px: f32, from_scale: f32) {
        self.post(BackdropCmd::AnimateIn {
            label: label.to_string(),
            duration_ms,
            offset_y_px,
            from_scale,
        });
    }

    /// Runs a compositor-native exit transition (`cubic-bezier(0.4, 0, 1, 1)`) and automatically
    /// hides the underlay HWND once complete (cancelled if re-opened before expiry).
    pub fn animate_out(&self, label: &str, duration_ms: u32, offset_y_px: f32, to_scale: f32) {
        self.post(BackdropCmd::AnimateOut {
            label: label.to_string(),
            duration_ms,
            offset_y_px,
            to_scale,
        });
    }

    /// Synchronizes the full native backdrop material (`Matte` / `Blur` / `Mica` / `Acrylic`,
    /// continuous `28%–100%` opacity, and active theme `bgCanvas` solid fallback RGB) across all
    /// surfaces and refreshes the Windows `EnableTransparency` registry setting.
    pub fn set_backdrop_style(&self, style: BackdropStyle) {
        self.post(BackdropCmd::SetBackdropStyle { style });
    }

    /// Live-updates the rounded-rectangle DComp clip corner radius on an attached surface
    /// without flickering or tearing down its visual tree (`radiusProfile`: `sharp`/`standard`/`soft`).
    pub fn update_surface_radius(&self, label: &str, corner_radius_px: f32) {
        update_prism_surface_shape_radius(label, corner_radius_px);
        self.post(BackdropCmd::UpdateSurfaceRadius {
            label: label.to_string(),
            corner_radius_px,
        });
    }

    /// Backward-compatible preset helper (`"matte"` | `"light"` | `"frosted"` | `"liquid"` + legacy aliases).
    pub fn set_glass_depth(&self, depth: &str) {
        self.set_backdrop_style(BackdropStyle::from_legacy_depth(depth));
    }

    /// Tears down stale DComp visuals/targets immediately (hiding every underlay so no black
    /// rectangle can persist) and rebuilds the `Compositor` + surfaces after a DWM restart or
    /// GPU driver reset (`WM_DWMCOMPOSITIONCHANGED` / TDR).
    pub fn recover_after_dwm_reset(&self) {
        self.post(BackdropCmd::RecoverDwm);
    }

    /// Destroys a single surface's underlay HWND and releases its visual tree.
    pub fn detach(&self, label: &str) {
        remove_prism_surface_shape(label);
        self.post(BackdropCmd::Detach {
            label: label.to_string(),
        });
    }

    /// Gracefully destroys all underlay HWNDs, releases DComp resources, and joins the STA thread.
    pub fn shutdown(&self) {
        self.active.store(false, Ordering::Release);
        let taken = {
            let mut guard = self.channel.lock().unwrap_or_else(|e| e.into_inner());
            guard.take()
        };
        if let Some(mut ch) = taken {
            let sent = ch.tx.send(BackdropCmd::Shutdown).is_ok();
            unsafe {
                let _ = PostThreadMessageW(ch.sta_tid, WM_APP_BACKDROP_CMD, WPARAM(0), LPARAM(0));
                if !sent {
                    let _ = PostThreadMessageW(ch.sta_tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
            if let Some(handle) = ch.join_handle.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Default for BackdropManager {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for BackdropManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

static GLOBAL_BACKDROP: OnceLock<BackdropManager> = OnceLock::new();

pub fn global() -> &'static BackdropManager {
    GLOBAL_BACKDROP.get_or_init(BackdropManager::new)
}

pub fn is_active() -> bool {
    global().is_active()
}

#[allow(clippy::too_many_arguments)]
pub fn attach_or_sync(
    label: &str,
    owner_hwnd: isize,
    outer_rect_px: PixelRect,
    card_inset_px: BackdropInsets,
    corner_radius_px: f32,
    style: BackdropStyle,
    visible: bool,
) {
    global().attach_or_sync(
        label,
        owner_hwnd,
        outer_rect_px,
        card_inset_px,
        corner_radius_px,
        style,
        visible,
    );
}

pub fn sync_position(label: &str, owner_hwnd: isize, x: i32, y: i32) {
    global().sync_position(label, owner_hwnd, x, y);
}

pub fn sync_bounds(label: &str, owner_hwnd: isize, outer_rect_px: PixelRect) {
    global().sync_bounds(label, owner_hwnd, outer_rect_px);
}

pub fn set_topmost(label: &str, owner_hwnd: isize, topmost: bool) {
    global().set_topmost(label, owner_hwnd, topmost);
}

pub fn set_topmost_sync(label: &str, owner_hwnd: isize, topmost: bool) {
    global().set_topmost_sync(label, owner_hwnd, topmost);
}

pub fn sync_z_order(label: &str, owner_hwnd: isize) {
    global().sync_z_order(label, owner_hwnd);
}

pub fn set_visible(label: &str, visible: bool) {
    global().set_visible(label, visible);
}

pub fn animate_in(label: &str, duration_ms: u32, offset_y_px: f32, from_scale: f32) {
    global().animate_in(label, duration_ms, offset_y_px, from_scale);
}

pub fn animate_out(label: &str, duration_ms: u32, offset_y_px: f32, to_scale: f32) {
    global().animate_out(label, duration_ms, offset_y_px, to_scale);
}

pub fn set_backdrop_style(style: BackdropStyle) {
    global().set_backdrop_style(style);
}

pub fn update_surface_radius(label: &str, corner_radius_px: f32) {
    global().update_surface_radius(label, corner_radius_px);
}

pub fn set_glass_depth(depth: &str) {
    global().set_glass_depth(depth);
}

pub fn recover_after_dwm_reset() {
    if let Some(mgr) = GLOBAL_BACKDROP.get() {
        mgr.recover_after_dwm_reset();
    }
}

pub fn detach(label: &str) {
    global().detach(label);
}

/// Tears down the global backdrop manager if it was initialized (safe no-op otherwise).
pub fn shutdown() {
    if let Some(mgr) = GLOBAL_BACKDROP.get() {
        mgr.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_depth_parsing_and_effect_presets() {
        assert_eq!(GlassDepth::parse("matte"), GlassDepth::Matte);
        assert_eq!(GlassDepth::parse("solid"), GlassDepth::Matte);
        assert_eq!(GlassDepth::parse("unknown"), GlassDepth::Matte);
        assert_eq!(GlassDepth::parse(""), GlassDepth::Matte);
        assert_eq!(GlassDepth::parse("light"), GlassDepth::Light);
        assert_eq!(GlassDepth::parse(" CRYSTAL "), GlassDepth::Light);
        assert_eq!(GlassDepth::parse("frosted"), GlassDepth::Frosted);
        assert_eq!(GlassDepth::parse("obsidian"), GlassDepth::Frosted);
        assert_eq!(GlassDepth::parse("liquid"), GlassDepth::Liquid);

        assert_eq!(NativeBackdropMode::parse("none"), NativeBackdropMode::None);
        assert_eq!(NativeBackdropMode::parse("blur"), NativeBackdropMode::Blur);
        assert_eq!(NativeBackdropMode::parse("mica"), NativeBackdropMode::Mica);
        assert_eq!(
            NativeBackdropMode::parse("acrylic"),
            NativeBackdropMode::Acrylic
        );
        assert_eq!(NativeBackdropMode::parse("bogus"), NativeBackdropMode::None);

        // Matte default requires zero DWM blur underlay and defaults to Architectural Obsidian #0e0e11
        let matte = BackdropStyle::matte_default();
        assert!(!matte.requires_underlay());
        assert_eq!(matte.effect_params(), None);
        assert_eq!(matte.solid_rgb, (14, 14, 17));
        assert_eq!(matte.solid_color(), Color { A: 255, R: 14, G: 14, B: 17 });

        // Opacity >= 0.999 or backdropMode == none also disables underlay
        assert!(
            !BackdropStyle::new(GlassDepth::Frosted, NativeBackdropMode::Blur, 1.0, (14, 14, 17))
                .requires_underlay()
        );
        assert!(
            !BackdropStyle::new(GlassDepth::Frosted, NativeBackdropMode::None, 0.70, (14, 14, 17))
                .requires_underlay()
        );

        // Opt-in Glass presets scale blur cleanly from Light -> Frosted -> Liquid and clamp at 0.28..=1.0
        let clamped_min = BackdropStyle::new(GlassDepth::Liquid, NativeBackdropMode::Blur, 0.05, (14, 14, 17));
        assert_eq!(clamped_min.opacity_milli, 280);

        let light_hi = BackdropStyle::new(GlassDepth::Light, NativeBackdropMode::Blur, 0.92, (14, 14, 17));
        let light_lo = BackdropStyle::new(GlassDepth::Light, NativeBackdropMode::Blur, 0.28, (14, 14, 17));
        let frosted_hi = BackdropStyle::new(GlassDepth::Frosted, NativeBackdropMode::Blur, 0.95, (14, 14, 17));
        let frosted = BackdropStyle::new(GlassDepth::Frosted, NativeBackdropMode::Blur, 0.56, (14, 14, 17));
        let liquid_hi = BackdropStyle::new(GlassDepth::Liquid, NativeBackdropMode::Blur, 0.96, (14, 14, 17));
        let liquid = BackdropStyle::new(GlassDepth::Liquid, NativeBackdropMode::Blur, 0.36, (14, 14, 17));
        let liquid_min = BackdropStyle::new(GlassDepth::Liquid, NativeBackdropMode::Blur, 0.28, (14, 14, 17));
        let acrylic_hi = BackdropStyle::new(GlassDepth::Frosted, NativeBackdropMode::Acrylic, 0.96, (11, 19, 16));
        let acrylic = BackdropStyle::new(GlassDepth::Frosted, NativeBackdropMode::Acrylic, 0.68, (11, 19, 16));
        let acrylic_min = BackdropStyle::new(GlassDepth::Frosted, NativeBackdropMode::Acrylic, 0.28, (11, 19, 16));
        let mica = BackdropStyle::new(GlassDepth::Frosted, NativeBackdropMode::Mica, 0.80, (5, 5, 7));

        let p_light_hi = light_hi.effect_params().unwrap();
        let p_light_lo = light_lo.effect_params().unwrap();
        let p_frosted_hi = frosted_hi.effect_params().unwrap();
        let p_frosted = frosted.effect_params().unwrap();
        let p_liquid_hi = liquid_hi.effect_params().unwrap();
        let p_liquid = liquid.effect_params().unwrap();
        let p_liquid_min = liquid_min.effect_params().unwrap();
        let p_acrylic_hi = acrylic_hi.effect_params().unwrap();
        let p_acrylic = acrylic.effect_params().unwrap();
        let p_acrylic_min = acrylic_min.effect_params().unwrap();
        let p_mica = mica.effect_params().unwrap();

        assert!(p_light_hi.blur_amount < p_light_lo.blur_amount);
        assert!((12.0..=20.0).contains(&p_light_hi.blur_amount));
        assert!((12.0..=20.0).contains(&p_light_lo.blur_amount));
        assert!((p_light_lo.saturation - 1.18).abs() < 0.01);

        assert!((20.0..=30.0).contains(&p_frosted_hi.blur_amount));
        assert!((20.0..=30.0).contains(&p_frosted.blur_amount));
        assert!((p_frosted.saturation - 1.32).abs() < 0.01);

        assert!((24.0..=36.0).contains(&p_liquid_hi.blur_amount));
        assert!((24.0..=36.0).contains(&p_liquid.blur_amount));
        assert!((24.0..=36.0).contains(&p_liquid_min.blur_amount));
        assert!((p_liquid.saturation - 1.48).abs() < 0.01);

        assert!((20.0..=32.0).contains(&p_acrylic_hi.blur_amount));
        assert!((20.0..=32.0).contains(&p_acrylic.blur_amount));
        assert!((20.0..=32.0).contains(&p_acrylic_min.blur_amount));
        assert!((p_acrylic.saturation - 1.45).abs() < 0.01);

        assert!(p_light_hi.blur_amount < p_frosted.blur_amount && p_frosted.blur_amount < p_liquid.blur_amount);
        assert!(p_acrylic.saturation > p_frosted.saturation);
        assert!(p_mica.blur_amount >= 50.0);
        assert_eq!(acrylic.solid_rgb, (11, 19, 16));
        assert_eq!(mica.solid_rgb, (5, 5, 7));

        // ThemeProfile bridge respects default matte and custom theme canvas RGB
        let default_profile = crate::theme_profile::ThemeProfile::default();
        let from_default = BackdropStyle::from_theme(&default_profile);
        assert!(!from_default.requires_underlay());
        assert_eq!(from_default.solid_rgb, (14, 14, 17));

        // Explicit Mica / Acrylic / Blur with opacity < 1.0 must activate even when depthPreset == "matte"
        let matte_mica = BackdropStyle::new(GlassDepth::Matte, NativeBackdropMode::Mica, 0.78, (14, 14, 17));
        let matte_acrylic = BackdropStyle::new(GlassDepth::Matte, NativeBackdropMode::Acrylic, 0.72, (14, 14, 17));
        let matte_blur = BackdropStyle::new(GlassDepth::Matte, NativeBackdropMode::Blur, 0.80, (14, 14, 17));
        assert!(matte_mica.requires_underlay() && matte_mica.effect_params().is_some());
        assert!(matte_acrylic.requires_underlay() && matte_acrylic.effect_params().is_some());
        assert!(matte_blur.requires_underlay() && matte_blur.effect_params().is_some());
    }

    #[test]
    fn card_geometry_dock_applies_bleed_guard_and_bottom_center_pivot() {
        // 3840x74 dock outer HWND with 16px L/R/T and 8px B padding -> 3808x50 card, 16px radius
        let outer = PixelRect::new(0, 1526, 3840, 1600);
        let g = compute_card_geometry(outer, BackdropInsets::new(16, 16, 16, 8), 16.0);
        assert_eq!(g.offset_x, 16.5);
        assert_eq!(g.offset_y, 16.5);
        assert_eq!(g.width, 3807.0);
        assert_eq!(g.height, 49.0);
        assert_eq!(g.corner_radius, 15.5);
        assert_eq!(g.center_x, 1903.5);
        assert_eq!(g.center_y, 49.0);
        assert!(!g.is_empty());
    }

    #[test]
    fn card_geometry_edge_mode_keeps_flush_bounds() {
        let outer = PixelRect::new(0, 1550, 3840, 1600);
        let g = compute_card_geometry(outer, BackdropInsets::ZERO, 0.0);
        assert_eq!(g.offset_x, 0.0);
        assert_eq!(g.offset_y, 0.0);
        assert_eq!(g.width, 3840.0);
        assert_eq!(g.height, 50.0);
        assert_eq!(g.corner_radius, 0.0);
        assert_eq!(g.center_x, 1920.0);
        assert_eq!(g.center_y, 50.0);
    }

    #[test]
    fn card_geometry_clamps_pill_radius_and_oversized_insets() {
        // OSD pill: 240x74 outer, 16px uniform pad -> 208x42 inner, requested 21px radius
        let osd = compute_card_geometry(PixelRect::new(0, 0, 240, 74), BackdropInsets::uniform(16), 21.0);
        assert_eq!(osd.width, 207.0);
        assert_eq!(osd.height, 41.0);
        assert_eq!(osd.corner_radius, 20.5); // min(207, 41) / 2 = 20.5

        // Oversized insets clamp cleanly to empty rect without negative sizes
        let collapsed = compute_card_geometry(
            PixelRect::new(0, 0, 20, 20),
            BackdropInsets::uniform(40),
            16.0,
        );
        assert!(collapsed.is_empty());
        assert_eq!(collapsed.width, 0.0);
        assert_eq!(collapsed.height, 0.0);
        assert_eq!(collapsed.corner_radius, 0.0);

        // Non-finite radius degrades to 0
        let nan_r = compute_card_geometry(
            PixelRect::new(0, 0, 200, 100),
            BackdropInsets::ZERO,
            f32::NAN,
        );
        assert_eq!(nan_r.corner_radius, 0.0);
    }

    #[test]
    fn entrance_opacity_duration_and_winrt_guard_rules() {
        assert_eq!(entrance_opacity_duration_ms(0), 0);
        assert_eq!(entrance_opacity_duration_ms(120), 120);
        assert_eq!(entrance_opacity_duration_ms(185), 170);
        assert_eq!(entrance_opacity_duration_ms(240), 170);

        assert!(should_uninitialize_winrt(S_OK));
        assert!(should_uninitialize_winrt(S_FALSE));
        assert!(!should_uninitialize_winrt(RPC_E_CHANGED_MODE));

        assert!(parse_transparency_dword(None));
        assert!(parse_transparency_dword(Some(1)));
        assert!(!parse_transparency_dword(Some(0)));
    }

    #[test]
    fn coalesce_cmds_drops_superseded_moves_and_animations() {
        let style_blur = BackdropStyle::from_legacy_depth("obsidian");
        let style_mica = BackdropStyle::new(
            GlassDepth::Frosted,
            NativeBackdropMode::Mica,
            0.78,
            (14, 14, 17),
        );
        let cmds = vec![
            BackdropCmd::SetBackdropStyle { style: style_blur },
            BackdropCmd::SetBackdropStyle { style: style_mica },
            BackdropCmd::SyncPosition {
                label: "flyout".into(),
                owner_hwnd: 1,
                x: 100,
                y: 200,
            },
            BackdropCmd::SyncPosition {
                label: "flyout".into(),
                owner_hwnd: 1,
                x: 140,
                y: 200,
            },
            BackdropCmd::UpdateSurfaceRadius {
                label: "start".into(),
                corner_radius_px: 14.0,
            },
            BackdropCmd::UpdateSurfaceRadius {
                label: "start".into(),
                corner_radius_px: 24.0,
            },
            BackdropCmd::AnimateIn {
                label: "start".into(),
                duration_ms: 240,
                offset_y_px: 20.0,
                from_scale: 0.96,
            },
            BackdropCmd::AnimateOut {
                label: "start".into(),
                duration_ms: 135,
                offset_y_px: 12.0,
                to_scale: 0.96,
            },
            BackdropCmd::AnimateIn {
                label: "start".into(),
                duration_ms: 240,
                offset_y_px: 20.0,
                from_scale: 0.96,
            },
            BackdropCmd::SyncZOrder {
                label: "taskbar".into(),
                owner_hwnd: 2,
            },
            BackdropCmd::SyncZOrder {
                label: "taskbar".into(),
                owner_hwnd: 2,
            },
        ];
        let coalesced = coalesce_backdrop_cmds(cmds);
        assert_eq!(coalesced.len(), 5);
        assert!(matches!(
            &coalesced[0],
            BackdropCmd::SetBackdropStyle { style } if *style == style_mica
        ));
        assert!(matches!(
            &coalesced[1],
            BackdropCmd::SyncPosition { label, x: 140, .. } if label == "flyout"
        ));
        assert!(matches!(
            &coalesced[2],
            BackdropCmd::UpdateSurfaceRadius { label, corner_radius_px }
                if label == "start" && (*corner_radius_px - 24.0).abs() < 1e-4
        ));
        assert!(matches!(
            &coalesced[3],
            BackdropCmd::AnimateIn { label, duration_ms: 240, .. } if label == "start"
        ));
        assert!(matches!(
            &coalesced[4],
            BackdropCmd::SyncZOrder { label, owner_hwnd: 2 } if label == "taskbar"
        ));
    }

    #[test]
    fn backdrop_manager_live_lifecycle_and_clean_shutdown() {
        let _z_lock = crate::WIN32_TOPMOST_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mgr = BackdropManager::with_class_name("TestBarDCompBackdropUnitTest");
        // On Windows 11 Build 26200, DComp HostBackdropBrush should initialize cleanly.
        assert!(mgr.is_active(), "Expected DComp backdrop STA to initialize on Win11");

        // Exercise commands safely against invalid/zero owner HWND (must never panic or leak).
        mgr.attach_or_sync(
            "taskbar",
            0,
            PixelRect::new(0, 1520, 1200, 1600),
            BackdropInsets::new(16, 16, 16, 12),
            14.0,
            BackdropStyle::matte_default(),
            false,
        );
        mgr.set_glass_depth("crystal");
        mgr.update_surface_radius("taskbar", 18.0);
        mgr.animate_in("taskbar", 240, 20.0, 0.96);
        mgr.animate_out("taskbar", 120, 12.0, 0.96);
        mgr.sync_position("taskbar", 0, 10, 1520);
        mgr.sync_z_order("taskbar", 0);
        mgr.set_visible("taskbar", false);
        mgr.detach("taskbar");

        // Explicit shutdown must join cleanly and mark inactive (subsequent calls are no-ops).
        mgr.shutdown();
        assert!(!mgr.is_active());
        mgr.set_visible("taskbar", true);
    }

    #[test]
    fn underlay_anchors_directly_behind_topmost_owner_and_hides_after_animate_out() {
        use std::time::Duration;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindow, IsWindowVisible, GW_HWNDNEXT, SW_SHOWNOACTIVATE,
        };
        let _z_lock = crate::WIN32_TOPMOST_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let mgr = BackdropManager::with_class_name("TestBarDCompBackdropZOrderTest");
        assert!(mgr.is_active());

        let cls = wide_null("STATIC");
        let owner = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                40,
                40,
                320,
                120,
                HWND::default(),
                None,
                None,
                None,
            )
            .expect("create dummy topmost owner window")
        };
        unsafe {
            let _ = ShowWindow(owner, SW_SHOWNOACTIVATE);
        }

        let query = |m: &BackdropManager, label: &str| -> Option<(isize, bool)> {
            let (tx, rx) = mpsc::sync_channel(1);
            m.post(BackdropCmd::QueryState {
                label: label.to_string(),
                reply: tx,
            });
            rx.recv_timeout(Duration::from_secs(2)).ok().flatten()
        };

        // Attach hidden in translucent Frosted Blur -> animate_in -> verify visible & strictly behind owner
        mgr.attach_or_sync(
            "start",
            owner.0 as isize,
            PixelRect::new(40, 40, 360, 160),
            BackdropInsets::uniform(24),
            20.0,
            BackdropStyle::from_legacy_depth("obsidian"),
            false,
        );
        mgr.animate_in("start", 80, 20.0, 0.96);

        let (underlay_raw, vis) = query(&mgr, "start").expect("surface must exist");
        let underlay = HWND(underlay_raw as *mut c_void);
        assert!(vis, "surface state must be visible after animate_in");
        assert_ne!(
            unsafe {
                windows::Win32::UI::WindowsAndMessaging::GetClassLongPtrW(
                    underlay,
                    windows::Win32::UI::WindowsAndMessaging::GCLP_HCURSOR,
                )
            },
            0,
            "underlay class needs a cursor, otherwise clipped corners show the busy spinner"
        );
        assert!(unsafe { IsWindowVisible(underlay).as_bool() });
        // Walk down Z-order from owner, skipping hidden system/IME windows:
        // the very first visible window below `owner` must be `underlay`.
        let mut cur = owner;
        let mut first_visible_below = None;
        for _ in 0..32 {
            cur = unsafe { GetWindow(cur, GW_HWNDNEXT).unwrap_or_default() };
            if cur.0.is_null() {
                break;
            }
            if unsafe { IsWindowVisible(cur).as_bool() } {
                first_visible_below = Some(cur);
                break;
            }
        }
        assert_eq!(
            first_visible_below,
            Some(underlay),
            "underlay HWND must be the first visible window immediately beneath owner HWND"
        );

        // Animate out over 40ms -> wait for exit timer -> verify hidden automatically
        mgr.animate_out("start", 40, 12.0, 0.96);
        std::thread::sleep(Duration::from_millis(120));
        let (_, vis_after) = query(&mgr, "start").expect("surface still exists after animate_out");
        assert!(!vis_after, "surface must auto-hide after animate_out timer");
        assert!(!unsafe { IsWindowVisible(underlay).as_bool() });

        mgr.shutdown();
        unsafe {
            let _ = DestroyWindow(owner);
        }
    }

    #[test]
    fn matte_default_hides_underlay_and_live_toggles_blur_mica_acrylic_and_dynamic_radius() {
        use std::time::Duration;
        use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_SHOWNOACTIVATE};
        let _z_lock = crate::WIN32_TOPMOST_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let mgr = BackdropManager::with_class_name("TestBarDCompBackdropModesTest");
        assert!(mgr.is_active());

        let cls = wide_null("STATIC");
        let owner = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                60,
                60,
                340,
                140,
                HWND::default(),
                None,
                None,
                None,
            )
            .expect("create dummy topmost owner window")
        };
        unsafe {
            let _ = ShowWindow(owner, SW_SHOWNOACTIVATE);
        }

        let query = |m: &BackdropManager, label: &str| -> Option<DetailedSurfaceState> {
            let (tx, rx) = mpsc::sync_channel(1);
            m.post(BackdropCmd::QueryDetailedState {
                label: label.to_string(),
                reply: tx,
            });
            rx.recv_timeout(Duration::from_secs(2)).ok().flatten()
        };

        // 1. Default Matte: logically visible surface keeps underlay hidden (0% DWM GPU blur cost)
        mgr.attach_or_sync(
            "taskbar",
            owner.0 as isize,
            PixelRect::new(60, 60, 400, 140),
            BackdropInsets::new(16, 16, 16, 12),
            14.0,
            BackdropStyle::matte_default(),
            true,
        );
        let s_matte = query(&mgr, "taskbar").expect("surface must exist");
        let underlay = HWND(s_matte.hwnd as *mut c_void);
        assert!(s_matte.logical_visible);
        assert!(!s_matte.underlay_shown, "Matte default must keep underlay hidden");
        assert!(!unsafe { IsWindowVisible(underlay).as_bool() });
        assert_eq!(s_matte.solid_rgb, (14, 14, 17));

        // 2. Live toggle to Frosted Blur (0.72) reveals underlay automatically for logically visible surface
        let blur_style = BackdropStyle::new(
            GlassDepth::Frosted,
            NativeBackdropMode::Blur,
            0.72,
            (11, 19, 16), // pine canvas RGB
        );
        mgr.set_backdrop_style(blur_style);
        let s_blur = query(&mgr, "taskbar").expect("surface exists");
        assert!(s_blur.logical_visible);
        assert!(s_blur.underlay_shown, "Blur toggle must reveal underlay");
        assert!(unsafe { IsWindowVisible(underlay).as_bool() });
        assert_eq!(s_blur.applied_style, Some(blur_style));
        assert_eq!(s_blur.solid_rgb, (11, 19, 16));

        // 3. Live toggle to Native Mica & Acrylic + dynamic radiusProfile updates (sharp 10px -> soft 18px)
        let mica_style = BackdropStyle::new(
            GlassDepth::Frosted,
            NativeBackdropMode::Mica,
            0.80,
            (5, 5, 7),
        );
        mgr.set_backdrop_style(mica_style);
        mgr.update_surface_radius("taskbar", 10.0);
        let s_mica = query(&mgr, "taskbar").expect("surface exists");
        assert!(s_mica.underlay_shown);
        assert_eq!(s_mica.applied_style, Some(mica_style));
        assert!((s_mica.corner_radius_px - 10.0).abs() < 1e-4);
        assert_eq!(s_mica.solid_rgb, (5, 5, 7));

        let acrylic_style = BackdropStyle::new(
            GlassDepth::Liquid,
            NativeBackdropMode::Acrylic,
            0.64,
            (19, 15, 13),
        );
        mgr.set_backdrop_style(acrylic_style);
        mgr.update_surface_radius("taskbar", 18.0);
        let s_acrylic = query(&mgr, "taskbar").expect("surface exists");
        assert!(s_acrylic.underlay_shown);
        assert_eq!(s_acrylic.applied_style, Some(acrylic_style));
        assert!((s_acrylic.corner_radius_px - 18.0).abs() < 1e-4);
        assert_eq!(s_acrylic.solid_rgb, (19, 15, 13));

        // 4. Switch back to Matte -> hides underlay with 0 GPU blur while preserving logical_visible
        mgr.set_backdrop_style(BackdropStyle::matte_default());
        let s_back = query(&mgr, "taskbar").expect("surface exists");
        assert!(s_back.logical_visible);
        assert!(!s_back.underlay_shown, "Returning to Matte must hide underlay");
        assert!(!unsafe { IsWindowVisible(underlay).as_bool() });
        assert_eq!(s_back.solid_rgb, (14, 14, 17));

        // 5. Invalid/zero owner_hwnd never leaves underlay_shown == true, and NaN radius sanitizes to 0.0 without poisoning later updates
        mgr.attach_or_sync(
            "ghost",
            0,
            PixelRect::new(60, 60, 320, 140),
            BackdropInsets::uniform(16),
            f32::NAN,
            mica_style,
            true,
        );
        let s_ghost = query(&mgr, "ghost").expect("ghost surface exists");
        assert!(s_ghost.logical_visible);
        assert!(!s_ghost.underlay_shown, "Zero owner_hwnd must keep underlay_shown false");
        assert_eq!(s_ghost.corner_radius_px, 0.0, "NaN radius must sanitize to 0.0");
        mgr.update_surface_radius("ghost", 14.0);
        let s_ghost_r = query(&mgr, "ghost").expect("ghost surface still exists");
        assert!(!s_ghost_r.underlay_shown);
        assert!((s_ghost_r.corner_radius_px - 14.0).abs() < 1e-4);

        mgr.shutdown();
        unsafe {
            let _ = DestroyWindow(owner);
        }
    }

    #[test]
    fn desktop_banding_sync_bounds_topmost_toggle_and_alttab_exclusion() {
        use std::time::Duration;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, IsWindowVisible, GWL_EXSTYLE, SW_SHOWNOACTIVATE,
        };
        let _z_lock = crate::WIN32_TOPMOST_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        assert!(is_backdrop_excluded_label("alttab"));
        assert!(is_backdrop_excluded_label(" AltTab "));
        assert!(!is_backdrop_excluded_label("explorer"));
        assert!(!default_backdrop_topmost_for_label("explorer"));
        assert!(!default_backdrop_topmost_for_label("task_manager"));
        assert!(!default_backdrop_topmost_for_label("screenshot_editor"));
        assert!(default_backdrop_topmost_for_label("taskbar"));
        assert!(default_backdrop_topmost_for_label("osd"));
        assert!(default_backdrop_topmost_for_label("clipboard"));

        let mgr = BackdropManager::with_class_name("TestBarDCompDesktopBandingTest");
        assert!(mgr.is_active());

        let cls = wide_null("STATIC");
        // Non-topmost desktop owner window (matching explorer / task_manager default)
        let owner = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                100,
                100,
                800,
                540,
                HWND::default(),
                None,
                None,
                None,
            )
            .expect("create dummy non-topmost owner window")
        };
        unsafe {
            let _ = ShowWindow(owner, SW_SHOWNOACTIVATE);
        }

        let query = |m: &BackdropManager, label: &str| -> Option<DetailedSurfaceState> {
            let (tx, rx) = mpsc::sync_channel(1);
            m.post(BackdropCmd::QueryDetailedState {
                label: label.to_string(),
                reply: tx,
            });
            rx.recv_timeout(Duration::from_secs(2)).ok().flatten()
        };

        let blur_style = BackdropStyle::new(
            GlassDepth::Frosted,
            NativeBackdropMode::Blur,
            0.78,
            (14, 14, 17),
        );

        // 1. alttab MUST NEVER create an underlay (AD-9 §3, AD-12)
        mgr.attach_or_sync(
            "alttab",
            owner.0 as isize,
            PixelRect::new(100, 100, 900, 640),
            BackdropInsets::ZERO,
            12.0,
            blur_style,
            true,
        );
        assert!(
            query(&mgr, "alttab").is_none(),
            "alttab must be excluded from backdrop.rs underlays"
        );

        // 2. task_manager uses single-HWND owner-hosted DComp target so drag moves have zero frame lag
        mgr.attach_or_sync(
            "task_manager",
            owner.0 as isize,
            PixelRect::new(100, 100, 900, 640),
            BackdropInsets::ZERO,
            12.0,
            blur_style,
            true,
        );
        let s1 = query(&mgr, "task_manager").expect("task_manager surface must exist");
        let underlay = HWND(s1.hwnd as *mut c_void);
        assert_eq!(
            s1.hwnd,
            owner.0 as isize,
            "desktop surface must attach DComp target directly to owner HWND (single-HWND zero-lag drag)"
        );
        assert!(!s1.topmost, "desktop surface must start non-topmost");
        assert!(s1.underlay_shown);
        assert!(unsafe { IsWindowVisible(underlay).as_bool() });
        let ex1 = unsafe { GetWindowLongPtrW(underlay, GWL_EXSTYLE) as u32 };
        assert_eq!(
            ex1 & WS_EX_TOPMOST.0,
            0,
            "non-topmost desktop surface must not carry WS_EX_TOPMOST"
        );

        // 3. SyncBounds updates move + resize cleanly
        let resized = PixelRect::new(140, 130, 1040, 730);
        mgr.sync_bounds("task_manager", owner.0 as isize, resized);
        let s2 = query(&mgr, "task_manager").expect("surface exists after sync_bounds");
        assert_eq!(s2.outer_rect, resized);

        // 4. Toggling Always-on-Top tracks state cleanly without altering owner visibility
        mgr.set_topmost("task_manager", owner.0 as isize, true);
        let s3 = query(&mgr, "task_manager").expect("surface exists after topmost=true");
        assert!(s3.topmost);
        assert_eq!(s3.hwnd, owner.0 as isize);

        mgr.set_topmost("task_manager", owner.0 as isize, false);
        let s4 = query(&mgr, "task_manager").expect("surface exists after topmost=false");
        assert!(!s4.topmost);
        assert_eq!(s4.hwnd, owner.0 as isize);

        // 5. Hiding/detaching an owner-hosted backdrop must NEVER hide or destroy the owner window itself
        mgr.set_visible("task_manager", false);
        let s5 = query(&mgr, "task_manager").expect("surface exists after set_visible(false)");
        assert!(!s5.underlay_shown);
        assert!(
            unsafe { IsWindowVisible(owner).as_bool() },
            "set_visible(false) on owner-hosted backdrop must not hide owner HWND"
        );

        mgr.shutdown();
        assert!(
            unsafe { IsWindow(owner).as_bool() && IsWindowVisible(owner).as_bool() },
            "shutting down owner-hosted backdrop must never destroy or hide owner HWND"
        );
        unsafe {
            let _ = DestroyWindow(owner);
        }
    }

    #[test]
    fn hidden_owner_keeps_underlay_hidden_and_dwm_reset_rebuilds_cleanly() {
        use std::time::Duration;
        use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_SHOWNOACTIVATE};
        let _z_lock = crate::WIN32_TOPMOST_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        assert!(is_dwm_device_lost_hresult(HRESULT(0x8026_3001u32 as i32)));
        assert!(is_dwm_device_lost_hresult(HRESULT(0x887A_0005u32 as i32)));
        assert!(is_dwm_device_lost_hresult(HRESULT(0x887A_0007u32 as i32)));
        assert!(is_dwm_device_lost_hresult(HRESULT(0x8898_0802u32 as i32)));
        assert!(!is_dwm_device_lost_hresult(S_OK));
        assert!(!is_dwm_device_lost_hresult(E_INVALIDARG));

        let mgr = BackdropManager::with_class_name("TestBarDCompDwmRecoveryTest");
        assert!(mgr.is_active());

        let cls = wide_null("STATIC");
        let visible_owner = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                80,
                80,
                320,
                100,
                HWND::default(),
                None,
                None,
                None,
            )
            .expect("create visible owner")
        };
        let hidden_owner = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                PCWSTR(cls.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                1724,
                17,
                392,
                112,
                HWND::default(),
                None,
                None,
                None,
            )
            .expect("create hidden OSD owner")
        };
        unsafe {
            let _ = ShowWindow(visible_owner, SW_SHOWNOACTIVATE);
            let _ = ShowWindow(hidden_owner, SW_HIDE);
        }

        let query = |m: &BackdropManager, label: &str| -> Option<DetailedSurfaceState> {
            let (tx, rx) = mpsc::sync_channel(1);
            m.post(BackdropCmd::QueryDetailedState {
                label: label.to_string(),
                reply: tx,
            });
            rx.recv_timeout(Duration::from_secs(2)).ok().flatten()
        };

        let blur_style = BackdropStyle::new(
            GlassDepth::Frosted,
            NativeBackdropMode::Blur,
            0.82,
            (14, 14, 17),
        );

        // 1. Visible dock owner reveals its underlay
        mgr.attach_or_sync(
            "taskbar",
            visible_owner.0 as isize,
            PixelRect::new(80, 80, 400, 180),
            BackdropInsets::uniform(16),
            16.0,
            blur_style,
            true,
        );
        // 2. Hidden OSD owner MUST keep underlay hidden even if SetVisible(true)/AnimateIn arrives
        mgr.attach_or_sync(
            "osd",
            hidden_owner.0 as isize,
            PixelRect::new(1724, 17, 2116, 129),
            BackdropInsets::uniform(16),
            16.0,
            blur_style,
            true,
        );
        mgr.animate_in("osd", 80, 0.0, 1.0);

        let tb_before = query(&mgr, "taskbar").expect("taskbar surface exists");
        let osd_before = query(&mgr, "osd").expect("osd surface exists");
        assert!(tb_before.underlay_shown);
        assert!(unsafe { IsWindowVisible(HWND(tb_before.hwnd as *mut c_void)).as_bool() });
        assert!(
            !osd_before.underlay_shown,
            "underlay must never show when its owner HWND is SW_HIDE"
        );
        assert!(
            !unsafe { IsWindowVisible(HWND(osd_before.hwnd as *mut c_void)).as_bool() },
            "hidden OSD underlay HWND must have IsWindowVisible == false"
        );

        // 3. Simulate DWM composition reset / GPU TDR recovery
        mgr.recover_after_dwm_reset();
        let tb_after = query(&mgr, "taskbar").expect("taskbar rebuilt after DWM reset");
        let osd_after = query(&mgr, "osd").expect("osd rebuilt hidden after DWM reset");
        assert_ne!(
            tb_after.hwnd, tb_before.hwnd,
            "DWM reset must rebuild a fresh DesktopWindowTarget + underlay HWND"
        );
        assert!(tb_after.underlay_shown);
        assert!(unsafe { IsWindowVisible(HWND(tb_after.hwnd as *mut c_void)).as_bool() });
        assert!(!osd_after.underlay_shown);
        assert!(!unsafe { IsWindowVisible(HWND(osd_after.hwnd as *mut c_void)).as_bool() });

        // 4. Hiding visible owner + SetBackdropStyle must immediately hide underlay too
        unsafe {
            let _ = ShowWindow(visible_owner, SW_HIDE);
        }
        mgr.set_backdrop_style(blur_style);
        let tb_hidden = query(&mgr, "taskbar").expect("taskbar surface exists");
        assert!(!tb_hidden.underlay_shown);
        assert!(!unsafe { IsWindowVisible(HWND(tb_hidden.hwnd as *mut c_void)).as_bool() });

        mgr.shutdown();
        unsafe {
            let _ = DestroyWindow(visible_owner);
            let _ = DestroyWindow(hidden_owner);
        }
    }
}
