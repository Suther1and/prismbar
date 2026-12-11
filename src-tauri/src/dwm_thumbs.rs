//! Native DWM thumbnail backing HWND engine for PrismBar's Window Switcher (`AD-12`).
//!
//! Creates one lightweight native top-level backing window `alttab-thumbs` (`WS_POPUP`,
//! `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST`) explicitly
//! **WITHOUT** `WS_EX_NOREDIRECTIONBITMAP` and **WITHOUT** `WS_EX_LAYERED`, configured with
//! `DwmExtendFrameIntoClientArea(-1)` so DWM composites live 60–240 FPS thumbnails cleanly
//! behind `alttab`'s matte alpha=0 SVG cutout holes without any `backdrop.rs` blur occlusion.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, JoinHandle};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail,
    DwmSetWindowAttribute, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PatBlt, BLACKNESS, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowRect, IsIconic, IsWindow, IsWindowVisible, PeekMessageW, PostThreadMessageW,
    RegisterClassExW, SetWindowPos, ShowWindow, TranslateMessage, UnregisterClassW, HTTRANSPARENT,
    MA_NOACTIVATE, MSG, PM_NOREMOVE, SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_SHOWWINDOW, SW_HIDE,
    WM_APP, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT, WM_QUIT, WNDCLASSEXW,
    WS_CLIPSIBLINGS, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::config::lock_unpoisoned;
use crate::coordinator::PixelRect;
use crate::win_shell::wide;

/// Window class name for the native DWM thumbnail backing HWND (`AD-12`).
pub const ALTTAB_THUMBS_CLASS_NAME: &str = "PrismBarAltTabThumbsWnd";
/// Window title for diagnostics.
pub const ALTTAB_THUMBS_WINDOW_TITLE: &str = "PrismBar AltTab Thumbs";

/// Primary window style for `alttab-thumbs`: borderless popup with sibling clipping.
pub const ALTTAB_THUMBS_STYLE: u32 = WS_POPUP.0 | WS_CLIPSIBLINGS.0;

/// Extended window style for `alttab-thumbs` (`AD-12` §1):
/// `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST`,
/// strictly WITHOUT `WS_EX_NOREDIRECTIONBITMAP` and WITHOUT `WS_EX_LAYERED`.
pub const ALTTAB_THUMBS_EX_STYLE: u32 =
    WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOPMOST.0;

/// Maximum cached `PrintWindow` fallback snapshots held in RAM for minimized/iconic windows.
pub const FALLBACK_THUMB_CACHE_CAPACITY: usize = 24;

/// Custom Win32 thread message waking the dedicated `alttab-thumbs` STA loop immediately.
const WM_APP_THUMBS_CMD: u32 = WM_APP + 0x57;

/// CSS-space rectangle (viewport-relative) exchanged between `AltTabView` and Rust.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AltTabCssRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Slot geometry reported by `AltTabView` in CSS viewport coordinates.
/// When `clip_rect` is present (e.g. inside a scrolled `.alttab-scroll` viewport), DWM thumbnails
/// are cropped proportionally via `DWM_TNP_RECTSOURCE` instead of shrunk into the visible sliver.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AltTabThumbSlot {
    pub hwnd: isize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clip_rect: Option<AltTabCssRect>,
}

impl AltTabThumbSlot {
    fn slot_rect(&self) -> AltTabCssRect {
        AltTabCssRect {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
}

/// Result returned per slot after synchronizing DWM live thumbnails on `alttab-thumbs`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AltTabThumbSyncResult {
    pub hwnd: isize,
    pub dest_rect: Option<AltTabCssRect>,
    pub fallback: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_image: Option<String>,
}

/// Validates at compile/runtime that the `alttab-thumbs` extended style satisfies `AD-12` §1.
pub const fn verify_alttab_thumbs_ex_style(ex_style: u32) -> bool {
    let required = WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOPMOST.0;
    let forbidden = WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_LAYERED.0;
    (ex_style & required) == required && (ex_style & forbidden) == 0
}

/// Maps an unclipped CSS viewport-relative slot rect into physical pixels without clamping
/// overhangs so proportional `rcSource` cropping stays accurate during partial scrolling.
fn css_slot_to_physical_rect_unclamped(
    slot: AltTabCssRect,
    viewport_width: f64,
    viewport_height: f64,
    client_width: i32,
    client_height: i32,
) -> Option<PixelRect> {
    if !viewport_width.is_finite()
        || !viewport_height.is_finite()
        || viewport_width <= 0.0
        || viewport_height <= 0.0
        || client_width <= 0
        || client_height <= 0
        || !slot.x.is_finite()
        || !slot.y.is_finite()
        || !slot.width.is_finite()
        || !slot.height.is_finite()
        || slot.width <= 0.0
        || slot.height <= 0.0
    {
        return None;
    }

    let scale_x = (client_width as f64) / viewport_width;
    let scale_y = (client_height as f64) / viewport_height;

    let left = (slot.x * scale_x).round() as i32;
    let top = (slot.y * scale_y).round() as i32;
    let right = ((slot.x + slot.width) * scale_x).round() as i32;
    let bottom = ((slot.y + slot.height) * scale_y).round() as i32;

    Some(PixelRect::new(left, top, right, bottom))
}

/// Maps a CSS viewport-relative slot rect into physical client pixels of `alttab-thumbs`,
/// scaling accurately across `100%–225%` DPI and Windows Accessibility `TextScaleFactor`.
pub fn css_slot_to_physical_rect(
    slot: AltTabCssRect,
    viewport_width: f64,
    viewport_height: f64,
    client_width: i32,
    client_height: i32,
) -> Option<PixelRect> {
    let raw = css_slot_to_physical_rect_unclamped(
        slot,
        viewport_width,
        viewport_height,
        client_width,
        client_height,
    )?;

    let clamped_left = raw.left.clamp(0, client_width);
    let clamped_top = raw.top.clamp(0, client_height);
    let clamped_right = raw.right.clamp(clamped_left, client_width);
    let clamped_bottom = raw.bottom.clamp(clamped_top, client_height);

    if clamped_right - clamped_left < 2 || clamped_bottom - clamped_top < 2 {
        return None;
    }

    Some(PixelRect::new(
        clamped_left,
        clamped_top,
        clamped_right,
        clamped_bottom,
    ))
}

/// Maps a physical client pixel rectangle back to CSS viewport coordinates so `AltTabView`'s
/// SVG `<mask>` cutout holes align pixel-accurately with the DWM thumbnail destination rect.
pub fn physical_rect_to_css(
    rect: PixelRect,
    viewport_width: f64,
    viewport_height: f64,
    client_width: i32,
    client_height: i32,
) -> Option<AltTabCssRect> {
    if rect.width() <= 0
        || rect.height() <= 0
        || !viewport_width.is_finite()
        || !viewport_height.is_finite()
        || viewport_width <= 0.0
        || viewport_height <= 0.0
        || client_width <= 0
        || client_height <= 0
    {
        return None;
    }
    let inv_x = viewport_width / (client_width as f64);
    let inv_y = viewport_height / (client_height as f64);
    Some(AltTabCssRect {
        x: (rect.left as f64) * inv_x,
        y: (rect.top as f64) * inv_y,
        width: (rect.width() as f64) * inv_x,
        height: (rect.height() as f64) * inv_y,
    })
}

/// Computes an aspect-preserving centered destination `PixelRect` inside `slot_rect`
/// for a window whose live source size is `(src_w, src_h)`.
///
/// - 16:9 sources fill a 16:9 slot edge-to-edge.
/// - Portrait (9:16) sources center horizontally with matte sidebars.
/// - Ultra-wide (21:9) sources center vertically with matte top/bottom bars.
/// - Zero/negative slot or source dimensions return `None` (triggering fallback).
pub fn compute_aspect_preserving_dest_rect(
    slot_rect: PixelRect,
    src_w: i32,
    src_h: i32,
) -> Option<PixelRect> {
    let slot_w = slot_rect.width();
    let slot_h = slot_rect.height();
    if slot_w < 2 || slot_h < 2 || src_w <= 0 || src_h <= 0 {
        return None;
    }

    let scale = (slot_w as f64 / src_w as f64).min(slot_h as f64 / src_h as f64);
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }

    let dest_w = ((src_w as f64) * scale).round().clamp(1.0, slot_w as f64) as i32;
    let dest_h = ((src_h as f64) * scale).round().clamp(1.0, slot_h as f64) as i32;
    let left = slot_rect.left + (slot_w - dest_w) / 2;
    let top = slot_rect.top + (slot_h - dest_h) / 2;

    Some(PixelRect::new(left, top, left + dest_w, top + dest_h))
}

/// Computes the visible destination `PixelRect` and optional proportional `rcSource` crop
/// rectangle when a live thumbnail slot is partially clipped by a scroll viewport.
///
/// Returns `None` if the full slot is invalid or completely clipped outside `clip_rect`.
/// Returns `Some((dest_px, None))` when completely unclipped, or `Some((visible_dest_px, Some(src_crop_px)))`
/// when partially clipped so DWM crops cleanly via `DWM_TNP_RECTSOURCE` instead of shrinking.
pub fn compute_clipped_thumbnail_rects(
    slot_rect: PixelRect,
    clip_rect: Option<PixelRect>,
    src_w: i32,
    src_h: i32,
) -> Option<(PixelRect, Option<PixelRect>)> {
    let full_dest = compute_aspect_preserving_dest_rect(slot_rect, src_w, src_h)?;
    let Some(clip) = clip_rect else {
        return Some((full_dest, None));
    };

    let vis_left = full_dest.left.max(clip.left);
    let vis_top = full_dest.top.max(clip.top);
    let vis_right = full_dest.right.min(clip.right);
    let vis_bottom = full_dest.bottom.min(clip.bottom);
    if vis_right - vis_left < 2 || vis_bottom - vis_top < 2 {
        return None;
    }

    let vis_dest = PixelRect::new(vis_left, vis_top, vis_right, vis_bottom);
    if vis_dest == full_dest {
        return Some((full_dest, None));
    }

    let fw = full_dest.width() as f64;
    let fh = full_dest.height() as f64;
    let max_src_x = (src_w - 1).max(0) as f64;
    let max_src_y = (src_h - 1).max(0) as f64;

    let src_left = (((vis_left - full_dest.left) as f64 / fw) * (src_w as f64))
        .round()
        .clamp(0.0, max_src_x) as i32;
    let src_top = (((vis_top - full_dest.top) as f64 / fh) * (src_h as f64))
        .round()
        .clamp(0.0, max_src_y) as i32;
    let src_right = (((vis_right - full_dest.left) as f64 / fw) * (src_w as f64))
        .round()
        .clamp((src_left + 1) as f64, src_w as f64) as i32;
    let src_bottom = (((vis_bottom - full_dest.top) as f64 / fh) * (src_h as f64))
        .round()
        .clamp((src_top + 1) as f64, src_h as f64) as i32;

    Some((
        vis_dest,
        Some(PixelRect::new(src_left, src_top, src_right, src_bottom)),
    ))
}

/// Resolves the explicit `rcSource` rectangle passed with `DWM_TNP_RECTSOURCE` so reused
/// `HTHUMBNAIL` handles always reset to the full `(0, 0, src_w, src_h)` client rect when a
/// previously scrolled/cropped card returns to full view.
pub fn resolve_dwm_source_rect(
    src_crop_opt: Option<PixelRect>,
    src_w: i32,
    src_h: i32,
) -> PixelRect {
    src_crop_opt.unwrap_or_else(|| PixelRect::new(0, 0, src_w.max(0), src_h.max(0)))
}

/// Bounded LRU cache of `PrintWindow(PW_RENDERFULLCONTENT)` data URLs used as crisp fallbacks
/// when a window is minimized/iconic or `DwmRegisterThumbnail` fails (`AD-12` §3).
#[derive(Debug)]
pub struct FallbackThumbCache {
    capacity: usize,
    entries: HashMap<isize, String>,
    order: VecDeque<isize>,
}

impl FallbackThumbCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn put(&mut self, hwnd: isize, data_url: String) {
        if hwnd == 0 || data_url.is_empty() {
            return;
        }
        if self.entries.contains_key(&hwnd) {
            self.order.retain(|&h| h != hwnd);
        } else if self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        self.entries.insert(hwnd, data_url);
        self.order.push_back(hwnd);
    }

    pub fn get(&mut self, hwnd: isize) -> Option<String> {
        let val = self.entries.get(&hwnd)?.clone();
        self.order.retain(|&h| h != hwnd);
        self.order.push_back(hwnd);
        Some(val)
    }

    pub fn remove(&mut self, hwnd: isize) {
        if self.entries.remove(&hwnd).is_some() {
            self.order.retain(|&h| h != hwnd);
        }
    }

    pub fn retain_live(&mut self, live_hwnds: &HashSet<isize>) {
        self.entries.retain(|h, _| live_hwnds.contains(h));
        self.order.retain(|h| live_hwnds.contains(h));
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for FallbackThumbCache {
    fn default() -> Self {
        Self::new(FALLBACK_THUMB_CACHE_CAPACITY)
    }
}

static FALLBACK_CACHE: OnceLock<Mutex<FallbackThumbCache>> = OnceLock::new();

fn fallback_cache() -> &'static Mutex<FallbackThumbCache> {
    FALLBACK_CACHE.get_or_init(|| Mutex::new(FallbackThumbCache::default()))
}

fn fallback_sync_result(hwnd: isize) -> AltTabThumbSyncResult {
    AltTabThumbSyncResult {
        hwnd,
        dest_rect: None,
        fallback: true,
        fallback_image: get_cached_fallback_thumbnail(hwnd),
    }
}

/// Records a `PrintWindow` thumbnail snapshot for `hwnd` into the bounded LRU fallback cache.
pub fn cache_fallback_thumbnail(hwnd: isize, data_url: &str) {
    if hwnd == 0 || data_url.is_empty() {
        return;
    }
    lock_unpoisoned(fallback_cache()).put(hwnd, data_url.to_string());
}

/// Looks up a cached `PrintWindow` fallback snapshot for `hwnd`.
pub fn get_cached_fallback_thumbnail(hwnd: isize) -> Option<String> {
    if hwnd == 0 {
        return None;
    }
    lock_unpoisoned(fallback_cache()).get(hwnd)
}

/// Removes `hwnd` from the fallback snapshot cache (e.g. when the window is closed).
pub fn remove_fallback_thumbnail(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    lock_unpoisoned(fallback_cache()).remove(hwnd);
}

/// Prunes cached fallback snapshots whose windows are no longer open.
pub fn prune_fallback_thumbnails(live_hwnds: &HashSet<isize>) {
    lock_unpoisoned(fallback_cache()).retain_live(live_hwnds);
}

// ---------------------------------------------------------------------------
// Dedicated Win32 Message-Pump Thread for `alttab-thumbs` (`AD-12`)
// ---------------------------------------------------------------------------

/// Monotonic hide/teardown epoch bumped synchronously in `hide_and_clear()` and `shutdown()`
/// so in-flight async `sync_slots` / `show_behind` calls from a closed session can never
/// re-show `alttab-thumbs` or leak `HTHUMBNAIL`s.
static THUMBS_EPOCH: AtomicU64 = AtomicU64::new(1);

/// Returns the current monotonic `alttab-thumbs` visibility epoch.
pub fn current_epoch() -> u64 {
    THUMBS_EPOCH.load(Ordering::Acquire)
}

enum ThumbCmd {
    Prewarm {
        reply: mpsc::SyncSender<bool>,
    },
    ShowBehind {
        owner_hwnd: isize,
        rect_px: PixelRect,
        expected_epoch: u64,
    },
    SyncSlots {
        owner_hwnd: isize,
        expected_epoch: u64,
        viewport_width: f64,
        viewport_height: f64,
        slots: Vec<AltTabThumbSlot>,
        owner_must_be_visible: bool,
        reply: mpsc::SyncSender<Vec<AltTabThumbSyncResult>>,
    },
    UnregisterTarget {
        target_hwnd: isize,
    },
    HideAndClear,
    #[cfg(test)]
    QueryState {
        reply: mpsc::SyncSender<ThumbsWorkerDebugState>,
    },
    Shutdown,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ThumbsWorkerDebugState {
    hwnd: isize,
    visible: bool,
    registered_count: usize,
    ex_style: u32,
}

struct ThumbsHostHandle {
    tx: Sender<ThumbCmd>,
    thread_id: u32,
    join: Mutex<Option<JoinHandle<()>>>,
    alive: AtomicBool,
}

impl ThumbsHostHandle {
    fn send(&self, cmd: ThumbCmd) -> bool {
        if !self.alive.load(Ordering::Acquire) {
            return false;
        }
        if self.tx.send(cmd).is_err() {
            return false;
        }
        unsafe {
            let _ = PostThreadMessageW(
                self.thread_id,
                WM_APP_THUMBS_CMD,
                WPARAM(0),
                LPARAM(0),
            );
        }
        true
    }
}

static THUMBS_HOST: Mutex<Option<ThumbsHostHandle>> = Mutex::new(None);

unsafe extern "system" fn alttab_thumbs_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => {
            let hdc = windows::Win32::Graphics::Gdi::HDC(wparam.0 as *mut _);
            let mut rc = RECT::default();
            if !hdc.is_invalid() && GetClientRect(hwnd, &mut rc).is_ok() {
                let _ = PatBlt(
                    hdc,
                    0,
                    0,
                    (rc.right - rc.left).max(0),
                    (rc.bottom - rc.top).max(0),
                    BLACKNESS,
                );
            }
            LRESULT(1)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_invalid() {
                let mut rc = RECT::default();
                if GetClientRect(hwnd, &mut rc).is_ok() {
                    let _ = PatBlt(
                        hdc,
                        0,
                        0,
                        (rc.right - rc.left).max(0),
                        (rc.bottom - rc.top).max(0),
                        BLACKNESS,
                    );
                }
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct ThumbsWorkerState {
    hwnd: HWND,
    class_registered: bool,
    visible: bool,
    synced_epoch: u64,
    thumbs: HashMap<isize, isize>, // target_hwnd -> HTHUMBNAIL
}

impl ThumbsWorkerState {
    fn new() -> Self {
        Self {
            hwnd: HWND::default(),
            class_registered: false,
            visible: false,
            synced_epoch: 0,
            thumbs: HashMap::new(),
        }
    }

    fn ensure_window(&mut self) -> bool {
        if !self.hwnd.0.is_null() && unsafe { IsWindow(self.hwnd).as_bool() } {
            return true;
        }

        debug_assert!(verify_alttab_thumbs_ex_style(ALTTAB_THUMBS_EX_STYLE));

        unsafe {
            let hinstance = GetModuleHandleW(None).unwrap_or_default();
            let class_w = wide(ALTTAB_THUMBS_CLASS_NAME);
            let title_w = wide(ALTTAB_THUMBS_WINDOW_TITLE);

            if !self.class_registered {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(alttab_thumbs_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: windows::Win32::UI::WindowsAndMessaging::LoadCursorW(
                        None,
                        windows::Win32::UI::WindowsAndMessaging::IDC_ARROW,
                    )
                    .unwrap_or_default(),
                    lpszClassName: PCWSTR(class_w.as_ptr()),
                    ..Default::default()
                };
                if RegisterClassExW(&wc) != 0 {
                    self.class_registered = true;
                }
            }

            let created = CreateWindowExW(
                windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(ALTTAB_THUMBS_EX_STYLE),
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ALTTAB_THUMBS_STYLE),
                0,
                0,
                16,
                16,
                None,
                None,
                hinstance,
                None,
            );
            let Ok(hwnd) = created else {
                return false;
            };
            if hwnd.0.is_null() {
                return false;
            }

            // Disable DWM auto-round and window border while keeping DWM glass extension enabled
            // (DO NOT set DWMNCRP_DISABLED — that disables DwmExtendFrameIntoClientArea and turns
            // BLACKNESS opaque black behind the rounded shell and outer gutter).
            let corner = DWMWCP_DONOTROUND.0 as u32;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );
            let border = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                &border as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );

            // Extend glass frame into entire client area so ARGB(0,0,0,0) clears transparently
            // while non-redirectionless DWM thumbnails render cleanly on top (`AD-12` §1).
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
            let _ = ShowWindow(hwnd, SW_HIDE);

            self.hwnd = hwnd;
            self.visible = false;
            true
        }
    }

    fn clear_all_thumbnails(&mut self) {
        let handles: Vec<isize> = self.thumbs.drain().map(|(_, h)| h).collect();
        unsafe {
            for hthumb in handles {
                if hthumb != 0 {
                    let _ = DwmUnregisterThumbnail(hthumb);
                }
            }
        }
    }

    fn unregister_target(&mut self, target_hwnd: isize) {
        if let Some(hthumb) = self.thumbs.remove(&target_hwnd) {
            if hthumb != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(hthumb);
                }
            }
        }
    }

    fn show_behind(&mut self, owner_hwnd: isize, rect_px: PixelRect, expected_epoch: u64) {
        if owner_hwnd == 0 || rect_px.width() <= 0 || rect_px.height() <= 0 {
            return;
        }
        if THUMBS_EPOCH.load(Ordering::Acquire) != expected_epoch {
            self.hide_and_clear();
            return;
        }
        if !self.ensure_window() {
            return;
        }
        unsafe {
            let owner = HWND(owner_hwnd as *mut _);
            if THUMBS_EPOCH.load(Ordering::Acquire) != expected_epoch
                || !IsWindow(owner).as_bool()
                || !IsWindowVisible(owner).as_bool()
            {
                self.hide_and_clear();
                return;
            }
            // If `sync_slots` already completed for this session epoch and bound zero live
            // thumbnails (e.g. minimized-only windows), never reveal an empty backing HWND.
            if self.synced_epoch == expected_epoch && self.thumbs.is_empty() {
                if self.visible && !self.hwnd.0.is_null() && IsWindow(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                    self.visible = false;
                }
                return;
            }
            // Place `alttab-thumbs` strictly below `alttab` (`hWndInsertAfter = owner`).
            let _ = SetWindowPos(
                self.hwnd,
                owner,
                rect_px.left,
                rect_px.top,
                rect_px.width(),
                rect_px.height(),
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS,
            );
            self.visible = true;
        }
    }

    fn hide_and_clear(&mut self) {
        self.clear_all_thumbnails();
        self.synced_epoch = 0;
        if !self.hwnd.0.is_null() {
            unsafe {
                if IsWindow(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
            }
        }
        self.visible = false;
    }

    fn read_live_owner_bounds(
        &self,
        owner_hwnd: isize,
        expected_epoch: u64,
        owner_must_be_visible: bool,
    ) -> Option<(HWND, RECT, i32, i32, bool)> {
        unsafe {
            let owner = HWND(owner_hwnd as *mut _);
            if THUMBS_EPOCH.load(Ordering::Acquire) != expected_epoch || !IsWindow(owner).as_bool()
            {
                return None;
            }
            let owner_visible = IsWindowVisible(owner).as_bool();
            if owner_must_be_visible && !owner_visible {
                return None;
            }
            let mut rc = RECT::default();
            if GetWindowRect(owner, &mut rc).is_err() {
                return None;
            }
            let w = (rc.right - rc.left).max(0);
            let h = (rc.bottom - rc.top).max(0);
            (w > 0 && h > 0).then_some((owner, rc, w, h, owner_visible))
        }
    }

    fn prune_stale_thumbnails(&mut self, slots: &[AltTabThumbSlot]) {
        let requested_hwnds: HashSet<isize> = slots.iter().map(|s| s.hwnd).collect();
        let stale_hwnds: Vec<isize> = self
            .thumbs
            .keys()
            .copied()
            .filter(|h| !requested_hwnds.contains(h))
            .collect();
        for stale in stale_hwnds {
            self.unregister_target(stale);
        }
    }

    fn sync_single_slot(
        &mut self,
        owner_hwnd: isize,
        viewport_width: f64,
        viewport_height: f64,
        client_w: i32,
        client_h: i32,
        slot: &AltTabThumbSlot,
    ) -> AltTabThumbSyncResult {
        let target_hwnd = slot.hwnd;
        if target_hwnd == 0 || target_hwnd == owner_hwnd || target_hwnd == self.hwnd.0 as isize {
            self.unregister_target(target_hwnd);
            return fallback_sync_result(target_hwnd);
        }

        let target = HWND(target_hwnd as *mut _);
        let is_valid_live = unsafe { IsWindow(target).as_bool() && !IsIconic(target).as_bool() };
        if !is_valid_live {
            self.unregister_target(target_hwnd);
            return fallback_sync_result(target_hwnd);
        }

        let phys_slot = (slot.width >= 2.0 && slot.height >= 2.0)
            .then(|| {
                css_slot_to_physical_rect_unclamped(
                    slot.slot_rect(),
                    viewport_width,
                    viewport_height,
                    client_w,
                    client_h,
                )
                .filter(|r| r.width() >= 2 && r.height() >= 2)
            })
            .flatten();
        let Some(phys_slot) = phys_slot else {
            self.unregister_target(target_hwnd);
            return fallback_sync_result(target_hwnd);
        };

        let phys_clip = match slot.clip_rect {
            Some(clip) => match css_slot_to_physical_rect(
                clip,
                viewport_width,
                viewport_height,
                client_w,
                client_h,
            ) {
                Some(r) => Some(r),
                None => {
                    self.unregister_target(target_hwnd);
                    return AltTabThumbSyncResult {
                        hwnd: target_hwnd,
                        dest_rect: None,
                        fallback: false,
                        fallback_image: None,
                    };
                }
            },
            None => Some(PixelRect::new(0, 0, client_w, client_h)),
        };

        let hthumb = if let Some(&existing) = self.thumbs.get(&target_hwnd) {
            existing
        } else {
            match unsafe { DwmRegisterThumbnail(self.hwnd, target) } {
                Ok(h) if h != 0 => {
                    self.thumbs.insert(target_hwnd, h);
                    h
                }
                _ => return fallback_sync_result(target_hwnd),
            }
        };

        // Query client-area dimensions first (matching `fSourceClientAreaOnly: TRUE`),
        // falling back to `DwmQueryThumbnailSourceSize` for windows with unusual client rects.
        let (src_w, src_h) = unsafe {
            let mut src_client = RECT::default();
            let client_ok = GetClientRect(target, &mut src_client).is_ok()
                && (src_client.right - src_client.left) > 1
                && (src_client.bottom - src_client.top) > 1;
            if client_ok {
                (
                    src_client.right - src_client.left,
                    src_client.bottom - src_client.top,
                )
            } else {
                match DwmQueryThumbnailSourceSize(hthumb) {
                    Ok(SIZE { cx, cy }) => (cx, cy),
                    Err(_) => (0, 0),
                }
            }
        };

        let Some((dest_px, src_crop_opt)) =
            compute_clipped_thumbnail_rects(phys_slot, phys_clip, src_w, src_h)
        else {
            self.unregister_target(target_hwnd);
            let missing_source = src_w <= 0 || src_h <= 0;
            return AltTabThumbSyncResult {
                hwnd: target_hwnd,
                dest_rect: None,
                fallback: missing_source,
                fallback_image: missing_source
                    .then(|| get_cached_fallback_thumbnail(target_hwnd))
                    .flatten(),
            };
        };

        // Always pass `DWM_TNP_RECTSOURCE` so reused `HTHUMBNAIL` handles explicitly reset
        // `rcSource` back to `(0, 0, src_w, src_h)` when a scrolled card returns to full view.
        let src_rect = resolve_dwm_source_rect(src_crop_opt, src_w, src_h);
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_RECTSOURCE
                | DWM_TNP_VISIBLE
                | DWM_TNP_SOURCECLIENTAREAONLY
                | DWM_TNP_OPACITY,
            rcDestination: RECT {
                left: dest_px.left,
                top: dest_px.top,
                right: dest_px.right,
                bottom: dest_px.bottom,
            },
            rcSource: RECT {
                left: src_rect.left,
                top: src_rect.top,
                right: src_rect.right,
                bottom: src_rect.bottom,
            },
            opacity: 255,
            fVisible: BOOL(1),
            fSourceClientAreaOnly: BOOL(1),
        };

        if unsafe { DwmUpdateThumbnailProperties(hthumb, &props).is_err() } {
            self.unregister_target(target_hwnd);
            return fallback_sync_result(target_hwnd);
        }

        let dest_css = physical_rect_to_css(
            dest_px,
            viewport_width,
            viewport_height,
            client_w,
            client_h,
        );
        AltTabThumbSyncResult {
            hwnd: target_hwnd,
            dest_rect: dest_css,
            fallback: dest_css.is_none(),
            fallback_image: None,
        }
    }

    fn apply_host_visibility(
        &mut self,
        owner: HWND,
        owner_rc: RECT,
        client_w: i32,
        client_h: i32,
        owner_visible: bool,
    ) {
        // Only show `alttab-thumbs` strictly below `owner` when at least one live thumbnail is bound;
        // otherwise hide `alttab-thumbs` immediately so minimized-only sessions show zero backing HWND.
        if self.thumbs.is_empty() {
            if self.visible {
                unsafe {
                    if !self.hwnd.0.is_null() && IsWindow(self.hwnd).as_bool() {
                        let _ = ShowWindow(self.hwnd, SW_HIDE);
                    }
                }
                self.visible = false;
            }
            return;
        }
        if owner_visible {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    owner,
                    owner_rc.left,
                    owner_rc.top,
                    client_w,
                    client_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS,
                );
            }
            self.visible = true;
        } else {
            // Pre-reveal warm binding (during the 110ms Alt+Tab reveal delay): position and keep
            // `alttab-thumbs` strictly hidden until `show_behind` reveals it with `alttab`.
            if self.visible {
                unsafe {
                    if !self.hwnd.0.is_null() && IsWindow(self.hwnd).as_bool() {
                        let _ = ShowWindow(self.hwnd, SW_HIDE);
                    }
                }
                self.visible = false;
            }
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    owner,
                    owner_rc.left,
                    owner_rc.top,
                    client_w,
                    client_h,
                    SWP_NOACTIVATE | SWP_NOCOPYBITS,
                );
            }
        }
    }

    fn sync_slots(
        &mut self,
        owner_hwnd: isize,
        expected_epoch: u64,
        viewport_width: f64,
        viewport_height: f64,
        slots: &[AltTabThumbSlot],
        owner_must_be_visible: bool,
    ) -> Vec<AltTabThumbSyncResult> {
        if THUMBS_EPOCH.load(Ordering::Acquire) != expected_epoch
            || owner_hwnd == 0
            || slots.is_empty()
        {
            self.hide_and_clear();
            return Vec::new();
        }
        if !self.ensure_window() {
            return slots.iter().map(|s| fallback_sync_result(s.hwnd)).collect();
        }

        // Read `alttab`'s live physical rect without showing `self.hwnd` upfront:
        // reject immediately if `hide_and_clear()` bumped the epoch or `owner` is invalid/closed.
        let Some((owner, owner_rc, client_w, client_h, _)) =
            self.read_live_owner_bounds(owner_hwnd, expected_epoch, owner_must_be_visible)
        else {
            self.hide_and_clear();
            return Vec::new();
        };

        self.prune_stale_thumbnails(slots);
        let results: Vec<AltTabThumbSyncResult> = slots
            .iter()
            .map(|slot| {
                self.sync_single_slot(
                    owner_hwnd,
                    viewport_width,
                    viewport_height,
                    client_w,
                    client_h,
                    slot,
                )
            })
            .collect();

        // Re-check epoch and owner validity right before positioning/showing `alttab-thumbs` so a
        // concurrent `hide_and_clear()` during thumbnail binding cannot leak `HTHUMBNAIL`s.
        let owner_visible = unsafe { IsWindow(owner).as_bool() && IsWindowVisible(owner).as_bool() };
        let still_valid = THUMBS_EPOCH.load(Ordering::Acquire) == expected_epoch
            && unsafe { IsWindow(owner).as_bool() }
            && (!owner_must_be_visible || owner_visible);
        if !still_valid {
            self.hide_and_clear();
            return Vec::new();
        }

        self.synced_epoch = expected_epoch;
        self.apply_host_visibility(owner, owner_rc, client_w, client_h, owner_visible);
        results
    }

    fn destroy(&mut self) {
        self.clear_all_thumbnails();
        self.synced_epoch = 0;
        unsafe {
            if !self.hwnd.0.is_null() {
                if IsWindow(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                    let _ = DestroyWindow(self.hwnd);
                }
                self.hwnd = HWND::default();
            }
            if self.class_registered {
                let hinstance = GetModuleHandleW(None).unwrap_or_default();
                let class_w = wide(ALTTAB_THUMBS_CLASS_NAME);
                let _ = UnregisterClassW(PCWSTR(class_w.as_ptr()), hinstance);
                self.class_registered = false;
            }
        }
        self.visible = false;
    }
}

fn process_pending_cmds(state: &mut ThumbsWorkerState, rx: &Receiver<ThumbCmd>) -> bool {
    while let Ok(cmd) = rx.try_recv() {
        match cmd {
            ThumbCmd::Prewarm { reply } => {
                let ok = state.ensure_window();
                let _ = reply.send(ok);
            }
            ThumbCmd::ShowBehind {
                owner_hwnd,
                rect_px,
                expected_epoch,
            } => {
                state.show_behind(owner_hwnd, rect_px, expected_epoch);
            }
            ThumbCmd::SyncSlots {
                owner_hwnd,
                expected_epoch,
                viewport_width,
                viewport_height,
                slots,
                owner_must_be_visible,
                reply,
            } => {
                let res = state.sync_slots(
                    owner_hwnd,
                    expected_epoch,
                    viewport_width,
                    viewport_height,
                    &slots,
                    owner_must_be_visible,
                );
                let _ = reply.send(res);
            }
            ThumbCmd::UnregisterTarget { target_hwnd } => {
                state.unregister_target(target_hwnd);
            }
            ThumbCmd::HideAndClear => {
                state.hide_and_clear();
            }
            #[cfg(test)]
            ThumbCmd::QueryState { reply } => {
                let ex_style = if !state.hwnd.0.is_null() {
                    unsafe {
                        windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            state.hwnd,
                            windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
                        ) as u32
                    }
                } else {
                    0
                };
                let _ = reply.send(ThumbsWorkerDebugState {
                    hwnd: state.hwnd.0 as isize,
                    visible: state.visible,
                    registered_count: state.thumbs.len(),
                    ex_style,
                });
            }
            ThumbCmd::Shutdown => {
                state.destroy();
                return true;
            }
        }
    }
    false
}

fn ensure_host_started() -> bool {
    let mut guard = lock_unpoisoned(&THUMBS_HOST);
    if let Some(ref handle) = *guard {
        if handle.alive.load(Ordering::Acquire) {
            return true;
        }
    }

    let (tx, rx) = mpsc::channel::<ThumbCmd>();
    let (ready_tx, ready_rx) = mpsc::sync_channel::<u32>(1);

    let spawn_res = thread::Builder::new()
        .name("prismbar-alttab-thumbs".to_string())
        .spawn(move || unsafe {
            // Force Win32 thread message queue creation before publishing thread ID
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            let tid = GetCurrentThreadId();
            let _ = ready_tx.send(tid);

            let mut state = ThumbsWorkerState::new();
            let mut should_exit = process_pending_cmds(&mut state, &rx);

            while !should_exit {
                let got = GetMessageW(&mut msg, None, 0, 0);
                if got.0 <= 0 {
                    break;
                }
                if msg.message == WM_APP_THUMBS_CMD {
                    should_exit = process_pending_cmds(&mut state, &rx);
                    continue;
                }
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }

            state.destroy();
        });

    let Ok(join) = spawn_res else {
        return false;
    };

    let Ok(thread_id) = ready_rx.recv() else {
        let _ = join.join();
        return false;
    };

    *guard = Some(ThumbsHostHandle {
        tx,
        thread_id,
        join: Mutex::new(Some(join)),
        alive: AtomicBool::new(true),
    });
    true
}

/// Pre-warms the hidden `alttab-thumbs` native DWM backing HWND on startup (`AD-12`).
pub fn prewarm() -> bool {
    if !ensure_host_started() {
        return false;
    }
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    let sent = {
        let guard = lock_unpoisoned(&THUMBS_HOST);
        guard
            .as_ref()
            .is_some_and(|h| h.send(ThumbCmd::Prewarm { reply: reply_tx }))
    };
    if !sent {
        return false;
    }
    reply_rx
        .recv_timeout(std::time::Duration::from_millis(500))
        .unwrap_or(false)
}

/// Positions and shows `alttab-thumbs` strictly below `owner_hwnd` (`alttab`) at `rect_px`.
pub fn show_behind(owner_hwnd: isize, rect_px: PixelRect) {
    if owner_hwnd == 0 || !ensure_host_started() {
        return;
    }
    let expected_epoch = current_epoch();
    let guard = lock_unpoisoned(&THUMBS_HOST);
    if let Some(ref h) = *guard {
        let _ = h.send(ThumbCmd::ShowBehind {
            owner_hwnd,
            rect_px,
            expected_epoch,
        });
    }
}

fn sync_slots_inner(
    owner_hwnd: isize,
    expected_epoch: u64,
    viewport_width: f64,
    viewport_height: f64,
    slots: Vec<AltTabThumbSlot>,
    owner_must_be_visible: bool,
) -> Vec<AltTabThumbSyncResult> {
    if THUMBS_EPOCH.load(Ordering::Acquire) != expected_epoch {
        return Vec::new();
    }
    if owner_hwnd == 0 || slots.is_empty() {
        hide_and_clear_thumbs_only();
        return Vec::new();
    }
    if !ensure_host_started() {
        return slots.iter().map(|s| fallback_sync_result(s.hwnd)).collect();
    }
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    let sent = {
        let guard = lock_unpoisoned(&THUMBS_HOST);
        guard.as_ref().is_some_and(|h| {
            h.send(ThumbCmd::SyncSlots {
                owner_hwnd,
                expected_epoch,
                viewport_width,
                viewport_height,
                slots: slots.clone(),
                owner_must_be_visible,
                reply: reply_tx,
            })
        })
    };
    if !sent {
        return Vec::new();
    }
    reply_rx
        .recv_timeout(std::time::Duration::from_millis(250))
        .unwrap_or_default()
}

/// Synchronizes live DWM thumbnail bindings for all reported CSS slot rects and returns exact
/// CSS-space destination rects (for SVG alpha=0 cutout holes) plus fallback status/snapshots.
/// Rejects and clears without showing whenever `THUMBS_EPOCH` advanced past `expected_epoch`
/// or `owner_hwnd` is no longer visible.
pub fn sync_slots(
    owner_hwnd: isize,
    expected_epoch: u64,
    viewport_width: f64,
    viewport_height: f64,
    slots: Vec<AltTabThumbSlot>,
) -> Vec<AltTabThumbSyncResult> {
    sync_slots_inner(
        owner_hwnd,
        expected_epoch,
        viewport_width,
        viewport_height,
        slots,
        true,
    )
}

/// Pre-reveal variant used during the 110ms Alt+Tab reveal delay: binds and positions live DWM
/// thumbnails cleanly even while `owner_hwnd` (`alttab`) is still hidden (`SW_HIDE`), keeping
/// `alttab-thumbs` hidden until `show_behind()` reveals both windows atomically.
pub fn sync_slots_allow_hidden(
    owner_hwnd: isize,
    expected_epoch: u64,
    viewport_width: f64,
    viewport_height: f64,
    slots: Vec<AltTabThumbSlot>,
) -> Vec<AltTabThumbSyncResult> {
    sync_slots_inner(
        owner_hwnd,
        expected_epoch,
        viewport_width,
        viewport_height,
        slots,
        false,
    )
}

fn hide_and_clear_thumbs_only() {
    let guard = lock_unpoisoned(&THUMBS_HOST);
    if let Some(ref h) = *guard {
        let _ = h.send(ThumbCmd::HideAndClear);
    }
}

/// Immediately unregisters a single target window's DWM thumbnail (e.g. when closed in place).
pub fn unregister_target(target_hwnd: isize) {
    if target_hwnd == 0 {
        return;
    }
    let guard = lock_unpoisoned(&THUMBS_HOST);
    if let Some(ref h) = *guard {
        let _ = h.send(ThumbCmd::UnregisterTarget { target_hwnd });
    }
}

/// Immediately unregisters EVERY active `HTHUMBNAIL` and hides `alttab-thumbs` (`SW_HIDE`, `AD-12` §3),
/// synchronously bumping `THUMBS_EPOCH` first so any in-flight `sync_slots` / `show_behind` is rejected.
pub fn hide_and_clear() {
    THUMBS_EPOCH.fetch_add(1, Ordering::AcqRel);
    hide_and_clear_thumbs_only();
}

/// Tears down every thumbnail, destroys `alttab-thumbs`, and joins the dedicated worker thread cleanly.
pub fn shutdown() {
    THUMBS_EPOCH.fetch_add(1, Ordering::AcqRel);
    let handle_opt = lock_unpoisoned(&THUMBS_HOST).take();
    if let Some(handle) = handle_opt {
        let _ = handle.send(ThumbCmd::Shutdown);
        handle.alive.store(false, Ordering::Release);
        unsafe {
            let _ = PostThreadMessageW(handle.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(join) = lock_unpoisoned(&handle.join).take() {
            let _ = join.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alttab_thumbs_ex_style_obeys_ad12_no_noredirectionbitmap_or_layered() {
        assert!(verify_alttab_thumbs_ex_style(ALTTAB_THUMBS_EX_STYLE));
        assert_ne!(ALTTAB_THUMBS_EX_STYLE & WS_EX_TOOLWINDOW.0, 0);
        assert_ne!(ALTTAB_THUMBS_EX_STYLE & WS_EX_NOACTIVATE.0, 0);
        assert_ne!(ALTTAB_THUMBS_EX_STYLE & WS_EX_TRANSPARENT.0, 0);
        assert_ne!(ALTTAB_THUMBS_EX_STYLE & WS_EX_TOPMOST.0, 0);
        assert_eq!(ALTTAB_THUMBS_EX_STYLE & WS_EX_NOREDIRECTIONBITMAP.0, 0);
        assert_eq!(ALTTAB_THUMBS_EX_STYLE & WS_EX_LAYERED.0, 0);

        assert!(!verify_alttab_thumbs_ex_style(
            ALTTAB_THUMBS_EX_STYLE | WS_EX_NOREDIRECTIONBITMAP.0
        ));
        assert!(!verify_alttab_thumbs_ex_style(
            ALTTAB_THUMBS_EX_STYLE | WS_EX_LAYERED.0
        ));
    }

    #[test]
    fn aspect_preserving_dest_rect_handles_landscape_portrait_ultrawide_and_invalid() {
        let slot = PixelRect::new(20, 40, 220, 140); // 200 x 100 (2:1)

        // 16:9 inside 200x100 -> height-limited to 100, width = round(100 * 16/9) = 178, centered x = 20 + 11 = 31
        let landscape = compute_aspect_preserving_dest_rect(slot, 1920, 1080).unwrap();
        assert_eq!(landscape.width(), 178);
        assert_eq!(landscape.height(), 100);
        assert_eq!(landscape.left, 31);
        assert_eq!(landscape.top, 40);

        // Portrait 9:16 inside 200x100 -> height = 100, width = 56, centered horizontally
        let portrait = compute_aspect_preserving_dest_rect(slot, 900, 1600).unwrap();
        assert_eq!(portrait.height(), 100);
        assert_eq!(portrait.width(), 56);
        assert_eq!(portrait.left, 20 + (200 - 56) / 2);
        assert_eq!(portrait.top, 40);

        // Ultra-wide 4:1 inside 200x100 -> width = 200, height = 50, centered vertically
        let ultra = compute_aspect_preserving_dest_rect(slot, 2000, 500).unwrap();
        assert_eq!(ultra.width(), 200);
        assert_eq!(ultra.height(), 50);
        assert_eq!(ultra.left, 20);
        assert_eq!(ultra.top, 40 + 25);

        // Exact aspect fit fills edge-to-edge
        let exact = compute_aspect_preserving_dest_rect(slot, 800, 400).unwrap();
        assert_eq!(exact, slot);

        // Degenerate / zero sizes fail gracefully -> None (fallback)
        assert!(compute_aspect_preserving_dest_rect(slot, 0, 1080).is_none());
        assert!(compute_aspect_preserving_dest_rect(slot, 1920, -1).is_none());
        assert!(compute_aspect_preserving_dest_rect(PixelRect::new(0, 0, 1, 100), 1920, 1080).is_none());
    }

    #[test]
    fn css_to_physical_roundtrip_scales_across_100_to_225_dpi_and_text_scale() {
        // 150% DPI x 150% TextScaleFactor = 2.25x effective scale
        let viewport_w = 800.0;
        let viewport_h = 360.0;
        let client_w = 1800; // 800 * 2.25
        let client_h = 810; // 360 * 2.25

        let slot = AltTabCssRect {
            x: 24.0,
            y: 52.0,
            width: 204.0,
            height: 100.0,
        };
        let phys = css_slot_to_physical_rect(slot, viewport_w, viewport_h, client_w, client_h)
            .expect("valid scaled slot");
        assert_eq!(phys, PixelRect::new(54, 117, 513, 342));

        let back = physical_rect_to_css(phys, viewport_w, viewport_h, client_w, client_h)
            .expect("roundtrip css");
        assert!((back.x - 24.0).abs() < 0.01);
        assert!((back.y - 52.0).abs() < 0.01);
        assert!((back.width - 204.0).abs() < 0.01);
        assert!((back.height - 100.0).abs() < 0.01);

        // Unclamped conversion preserves negative/overhanging scrolled coordinates so
        // `compute_clipped_thumbnail_rects` crops proportionally instead of shrinking.
        let overhang_slot = AltTabCssRect {
            x: 20.0,
            y: -40.0,
            width: 200.0,
            height: 100.0,
        };
        let unclamped = css_slot_to_physical_rect_unclamped(
            overhang_slot,
            viewport_w,
            viewport_h,
            client_w,
            client_h,
        )
        .expect("valid overhanging slot");
        assert!(unclamped.top < 0, "unclamped top must preserve negative scroll overhang");
        assert_eq!(unclamped.height(), 225); // 100 * 2.25
        let clamped = css_slot_to_physical_rect(
            overhang_slot,
            viewport_w,
            viewport_h,
            client_w,
            client_h,
        )
        .expect("clamped visible portion");
        assert_eq!(clamped.top, 0);
        assert_eq!(clamped.bottom, unclamped.bottom);

        // Rejects invalid / offscreen / zero dimensions cleanly
        assert!(css_slot_to_physical_rect(slot, 0.0, viewport_h, client_w, client_h).is_none());
        assert!(css_slot_to_physical_rect(
            AltTabCssRect {
                x: f64::NAN,
                y: 0.0,
                width: 100.0,
                height: 100.0
            },
            viewport_w,
            viewport_h,
            client_w,
            client_h
        )
        .is_none());
    }

    #[test]
    fn fallback_thumb_cache_enforces_lru_capacity_and_pruning() {
        let mut cache = FallbackThumbCache::new(3);
        cache.put(10, "data:image/png;base64,A".to_string());
        cache.put(20, "data:image/png;base64,B".to_string());
        cache.put(30, "data:image/png;base64,C".to_string());
        assert_eq!(cache.len(), 3);

        // Touch 10 so 20 becomes LRU
        assert_eq!(cache.get(10).as_deref(), Some("data:image/png;base64,A"));
        cache.put(40, "data:image/png;base64,D".to_string());
        assert_eq!(cache.len(), 3);
        assert!(cache.get(20).is_none(), "LRU entry 20 must be evicted");
        assert!(cache.get(10).is_some());
        assert!(cache.get(30).is_some());
        assert!(cache.get(40).is_some());

        let live: HashSet<isize> = [10, 40].into_iter().collect();
        cache.retain_live(&live);
        assert_eq!(cache.len(), 2);
        assert!(cache.get(30).is_none());

        cache.remove(10);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn real_alttab_thumbs_window_prewarms_hides_and_shuts_down_cleanly() {
        let _lock = crate::WIN32_TOPMOST_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        assert!(prewarm(), "alttab-thumbs must create native backing HWND");

        let query_state = || {
            let (tx, rx) = mpsc::sync_channel(1);
            let sent = {
                let guard = lock_unpoisoned(&THUMBS_HOST);
                guard
                    .as_ref()
                    .is_some_and(|h| h.send(ThumbCmd::QueryState { reply: tx }))
            };
            assert!(sent);
            rx.recv_timeout(std::time::Duration::from_millis(500))
                .expect("query state reply")
        };

        let st = query_state();
        assert_ne!(st.hwnd, 0);
        assert!(!st.visible);
        assert_eq!(st.registered_count, 0);
        assert!(
            verify_alttab_thumbs_ex_style(st.ex_style),
            "live HWND ex_style {:#x} must match AD-12 without NOREDIRECTIONBITMAP/LAYERED",
            st.ex_style
        );

        // Hidden owner HWND is rejected immediately without registering or showing `alttab-thumbs`
        let epoch_now = current_epoch();
        let hidden_res = sync_slots(
            st.hwnd,
            epoch_now,
            800.0,
            400.0,
            vec![AltTabThumbSlot {
                hwnd: 0x7FFF_1234,
                x: 20.0,
                y: 40.0,
                width: 200.0,
                height: 100.0,
                clip_rect: None,
            }],
        );
        assert!(hidden_res.is_empty(), "hidden owner must abort sync_slots");

        // Visible owner + invalid/non-existent target HWND produces clean fallback without showing `alttab-thumbs`
        let visible_owner =
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow().0 as isize };
        let res = sync_slots(
            visible_owner,
            current_epoch(),
            800.0,
            400.0,
            vec![AltTabThumbSlot {
                hwnd: 0x7FFF_1234,
                x: 20.0,
                y: 40.0,
                width: 200.0,
                height: 100.0,
                clip_rect: None,
            }],
        );
        assert_eq!(res.len(), 1);
        assert!(res[0].fallback);
        assert!(res[0].dest_rect.is_none());
        let after_empty_sync = query_state();
        assert!(!after_empty_sync.visible, "alttab-thumbs must stay hidden when zero live thumbnails bound");

        // Stale epoch after `hide_and_clear()` returns empty and leaves zero thumbnails & visible == false
        let stale_epoch = current_epoch();
        hide_and_clear();
        assert!(current_epoch() > stale_epoch);
        let stale_res = sync_slots(
            visible_owner,
            stale_epoch,
            800.0,
            400.0,
            vec![AltTabThumbSlot {
                hwnd: visible_owner,
                x: 20.0,
                y: 40.0,
                width: 200.0,
                height: 100.0,
                clip_rect: None,
            }],
        );
        assert!(stale_res.is_empty(), "stale-epoch sync_slots must return empty");
        // Also exercise worker-side stale-epoch rejection directly via ThumbCmd::SyncSlots
        let (tx, rx) = mpsc::sync_channel(1);
        let sent = {
            let guard = lock_unpoisoned(&THUMBS_HOST);
            guard.as_ref().is_some_and(|h| {
                h.send(ThumbCmd::SyncSlots {
                    owner_hwnd: visible_owner,
                    expected_epoch: stale_epoch,
                    viewport_width: 800.0,
                    viewport_height: 400.0,
                    slots: vec![AltTabThumbSlot {
                        hwnd: visible_owner,
                        x: 20.0,
                        y: 40.0,
                        width: 200.0,
                        height: 100.0,
                        clip_rect: None,
                    }],
                    owner_must_be_visible: true,
                    reply: tx,
                })
            })
        };
        assert!(sent);
        let worker_stale_res = rx
            .recv_timeout(std::time::Duration::from_millis(500))
            .expect("worker stale reply");
        assert!(worker_stale_res.is_empty());
        let after_hide = query_state();
        assert!(!after_hide.visible);
        assert_eq!(after_hide.registered_count, 0);

        shutdown();
        assert!(lock_unpoisoned(&THUMBS_HOST).is_none());
    }

    #[test]
    fn clipped_thumbnail_rects_crops_partial_scroll_with_proportional_source_rect() {
        // Full 200x100 slot matching 2:1 (1600x800) source window scrolled halfway past top clip edge
        let full_slot = PixelRect::new(20, 10, 220, 110);
        let clip_viewport = PixelRect::new(0, 60, 800, 360);

        let (vis_dest, src_crop) =
            compute_clipped_thumbnail_rects(full_slot, Some(clip_viewport), 1600, 800)
                .expect("bottom half must remain visible");
        assert_eq!(vis_dest, PixelRect::new(20, 60, 220, 110));
        assert_eq!(src_crop, Some(PixelRect::new(0, 400, 1600, 800)));

        // Bottom-edge clip crops bottom 25% of source height
        let bottom_clip = PixelRect::new(0, 0, 800, 85);
        let (vis_dest_b, src_crop_b) =
            compute_clipped_thumbnail_rects(full_slot, Some(bottom_clip), 1600, 800)
                .expect("top 75% must remain visible");
        assert_eq!(vis_dest_b, PixelRect::new(20, 10, 220, 85));
        assert_eq!(src_crop_b, Some(PixelRect::new(0, 0, 1600, 600)));

        // Unclipped slot returns src_crop == None and `resolve_dwm_source_rect` explicitly resets
        // `rcSource` to `(0, 0, src_w, src_h)` so reused HTHUMBNAIL handles clear any prior crop.
        let full_clip = PixelRect::new(0, 0, 800, 400);
        let (unclipped_dest, unclipped_src) =
            compute_clipped_thumbnail_rects(full_slot, Some(full_clip), 1600, 800).unwrap();
        assert_eq!(unclipped_dest, full_slot);
        assert_eq!(unclipped_src, None);
        assert_eq!(
            resolve_dwm_source_rect(src_crop, 1600, 800),
            PixelRect::new(0, 400, 1600, 800)
        );
        assert_eq!(
            resolve_dwm_source_rect(unclipped_src, 1600, 800),
            PixelRect::new(0, 0, 1600, 800)
        );

        // Completely scrolled outside clip viewport returns None
        let offscreen_clip = PixelRect::new(0, 200, 800, 400);
        assert!(
            compute_clipped_thumbnail_rects(full_slot, Some(offscreen_clip), 1600, 800).is_none()
        );
    }

    #[test]
    fn sync_slots_allow_hidden_binds_while_hidden_and_hide_and_clear_keeps_hidden() {
        let mut st = ThumbsWorkerState::new();
        assert!(st.ensure_window());
        let hidden_owner = st.hwnd.0 as isize;
        let visible_target =
            unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow().0 as isize };
        let epoch = current_epoch();

        // Position hidden `alttab-thumbs` with a non-empty rect so `GetWindowRect` succeeds while hidden.
        unsafe {
            let _ = SetWindowPos(
                st.hwnd,
                HWND::default(),
                40,
                40,
                400,
                220,
                windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS,
            );
        }

        // Strict `sync_slots` rejects a hidden owner, whereas `owner_must_be_visible: false`
        // (used during the 110ms quick-switch window) accepts and keeps `alttab-thumbs` hidden.
        let rejected = st.sync_slots(
            hidden_owner,
            epoch,
            400.0,
            220.0,
            &[AltTabThumbSlot {
                hwnd: visible_target,
                x: 16.0,
                y: 16.0,
                width: 160.0,
                height: 90.0,
                clip_rect: None,
            }],
            true,
        );
        assert!(rejected.is_empty());

        let prebound = st.sync_slots(
            hidden_owner,
            epoch,
            400.0,
            220.0,
            &[AltTabThumbSlot {
                hwnd: 0x7FFF_5678,
                x: 16.0,
                y: 16.0,
                width: 160.0,
                height: 90.0,
                clip_rect: None,
            }],
            false,
        );
        assert_eq!(prebound.len(), 1);
        assert_eq!(st.synced_epoch, epoch);
        assert!(!st.visible, "pre-reveal sync must NEVER show alttab-thumbs prematurely");

        st.hide_and_clear();
        assert_eq!(st.synced_epoch, 0);
        assert!(!st.visible);
        st.destroy();
    }
}
