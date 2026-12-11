//! Win32 clipboard writing with eager `CF_DIBV5` + `CF_DIB` and delayed-render `"PNG"`
//! (`WM_RENDERFORMAT` / `WM_RENDERALLFORMATS` / `WM_DESTROYCLIPBOARD`, 10×15 ms open retries)
//! plus UTF-16 text writer for OCR and upload URLs (Blueprint §3.5).

use std::sync::{Arc, Mutex, OnceLock};

use crate::screenshotter::imagefmt;

/// Retry policy for Win32 `OpenClipboard` contention (clipboard managers, RDP, Win+V).
pub const CLIPBOARD_OPEN_RETRIES: usize = 10;
pub const CLIPBOARD_OPEN_RETRY_MS: u64 = 15;

#[cfg(target_os = "windows")]
const CF_DIB: u32 = 8;
#[cfg(target_os = "windows")]
const CF_UNICODETEXT: u32 = 13;
#[cfg(target_os = "windows")]
const CF_DIBV5: u32 = 17;

/// Result of a clipboard write, exposing the OS clipboard sequence number for Win+V dedup/ignore guards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardWriteResult {
    pub sequence_number: u32,
}

#[derive(Debug, Clone)]
struct PendingDelayedPng {
    generation: u64,
    owner_hwnd: isize,
    png_format: u32,
    width: u32,
    height: u32,
    rgba_fallback: Option<Vec<u8>>,
    png_cache: Arc<OnceLock<Vec<u8>>>,
    rendered: bool,
}

#[derive(Debug, Clone)]
struct RenderRequest {
    generation: u64,
    owner_hwnd: isize,
    png_format: u32,
    width: u32,
    height: u32,
    rgba_fallback: Option<Vec<u8>>,
    png_cache: Arc<OnceLock<Vec<u8>>>,
}

impl RenderRequest {
    fn resolve_png_bytes(&self) -> Result<Vec<u8>, String> {
        if let Some(cached) = self.png_cache.get() {
            return Ok(cached.clone());
        }
        let rgba = self
            .rgba_fallback
            .as_deref()
            .ok_or_else(|| "Буфер отложенного PNG уже освобождён".to_string())?;
        let encoded = imagefmt::encode_png_fast(self.width, self.height, rgba)?;
        let _ = self.png_cache.set(encoded.clone());
        Ok(encoded)
    }
}

/// Pure delayed-render PNG clipboard lifecycle state machine (unit-testable without OS clipboard).
#[derive(Debug, Default)]
pub struct DelayedRenderState {
    next_generation: u64,
    pending: Option<PendingDelayedPng>,
}

impl DelayedRenderState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Arms a new delayed-render `"PNG"` clipboard offer backed by `png_cache` and an RGBA fallback.
    pub fn arm(
        &mut self,
        owner_hwnd: isize,
        png_format: u32,
        width: u32,
        height: u32,
        rgba_fallback: Vec<u8>,
        png_cache: Arc<OnceLock<Vec<u8>>>,
    ) -> u64 {
        self.next_generation = self.next_generation.wrapping_add(1).max(1);
        let generation = self.next_generation;
        self.pending = Some(PendingDelayedPng {
            generation,
            owner_hwnd,
            png_format,
            width,
            height,
            rgba_fallback: Some(rgba_fallback),
            png_cache,
            rendered: false,
        });
        generation
    }

    pub fn is_armed(&self) -> bool {
        self.pending.is_some()
    }

    pub fn is_rendered(&self) -> bool {
        self.pending.as_ref().is_some_and(|p| p.rendered)
    }

    pub fn has_raw_fallback(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.rgba_fallback.is_some())
    }

    pub fn armed_format(&self) -> Option<u32> {
        self.pending.as_ref().map(|p| p.png_format)
    }

    fn take_render_request_for_format(&mut self, format: u32) -> Option<RenderRequest> {
        if format == 0 {
            return None;
        }
        let p = self.pending.as_mut()?;
        if p.png_format != format {
            return None;
        }
        // If png_cache is already populated, we can immediately drop the raw fallback bytes.
        let rgba_fallback = if p.png_cache.get().is_some() {
            p.rgba_fallback = None;
            None
        } else {
            p.rgba_fallback.clone()
        };
        Some(RenderRequest {
            generation: p.generation,
            owner_hwnd: p.owner_hwnd,
            png_format: p.png_format,
            width: p.width,
            height: p.height,
            rgba_fallback,
            png_cache: Arc::clone(&p.png_cache),
        })
    }

    fn mark_rendered(&mut self, generation: u64) {
        if let Some(p) = self.pending.as_mut() {
            if p.generation == generation {
                p.rendered = true;
                p.rgba_fallback = None;
            }
        }
    }

    fn take_pending_for_render_all(&mut self) -> Option<RenderRequest> {
        let p = self.pending.take()?;
        if p.rendered || p.png_format == 0 {
            return None;
        }
        Some(RenderRequest {
            generation: p.generation,
            owner_hwnd: p.owner_hwnd,
            png_format: p.png_format,
            width: p.width,
            height: p.height,
            rgba_fallback: p.rgba_fallback,
            png_cache: p.png_cache,
        })
    }

    /// Handles `WM_RENDERFORMAT(format)` in pure Rust, returning `(format, png_bytes)` when
    /// the requested format matches the armed delayed PNG offer.
    pub fn on_render_format(&mut self, format: u32) -> Result<Option<(u32, Vec<u8>)>, String> {
        let Some(req) = self.take_render_request_for_format(format) else {
            return Ok(None);
        };
        let bytes = req.resolve_png_bytes()?;
        self.mark_rendered(req.generation);
        Ok(Some((req.png_format, bytes)))
    }

    /// Handles `WM_RENDERALLFORMATS` (owner window shutting down while still owning clipboard),
    /// returning `(owner_hwnd, format, png_bytes)` if PNG has not yet been rendered.
    pub fn on_render_all_formats(&mut self) -> Result<Option<(isize, u32, Vec<u8>)>, String> {
        let Some(req) = self.take_pending_for_render_all() else {
            return Ok(None);
        };
        let bytes = req.resolve_png_bytes()?;
        Ok(Some((req.owner_hwnd, req.png_format, bytes)))
    }

    /// Handles `WM_DESTROYCLIPBOARD` (another app took ownership): frees all buffered pixel data.
    pub fn on_destroy_clipboard(&mut self) {
        self.pending = None;
    }
}

static DELAYED_STATE: OnceLock<Mutex<DelayedRenderState>> = OnceLock::new();

fn delayed_state() -> &'static Mutex<DelayedRenderState> {
    DELAYED_STATE.get_or_init(|| Mutex::new(DelayedRenderState::new()))
}

#[cfg(target_os = "windows")]
static PNG_FORMAT_ID: OnceLock<u32> = OnceLock::new();

/// Returns the registered Win32 clipboard format ID for `"PNG"` (0 on non-Windows or failure).
pub fn png_clipboard_format() -> u32 {
    #[cfg(target_os = "windows")]
    {
        *PNG_FORMAT_ID.get_or_init(|| unsafe {
            let wide: Vec<u16> = "PNG\0".encode_utf16().collect();
            windows::Win32::System::DataExchange::RegisterClipboardFormatW(
                windows::core::PCWSTR(wide.as_ptr()),
            )
        })
    }
    #[cfg(not(target_os = "windows"))]
    {
        0
    }
}

#[cfg(target_os = "windows")]
unsafe fn alloc_hglobal(data: &[u8]) -> Result<windows::Win32::Foundation::HGLOBAL, String> {
    use windows::Win32::Foundation::GlobalFree;
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    let alloc_len = data.len().max(1);
    let h = GlobalAlloc(GMEM_MOVEABLE, alloc_len)
        .map_err(|e| format!("GlobalAlloc для буфера обмена: {e}"))?;
    let p = GlobalLock(h) as *mut u8;
    if p.is_null() {
        let _ = GlobalFree(h);
        return Err("GlobalLock вернул null".to_string());
    }
    if !data.is_empty() {
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
    }
    let _ = GlobalUnlock(h);
    Ok(h)
}

#[cfg(target_os = "windows")]
unsafe fn put_clipboard_bytes(format: u32, data: &[u8]) -> Result<(), String> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::SetClipboardData;

    let h = alloc_hglobal(data)?;
    if let Err(e) = SetClipboardData(format, HANDLE(h.0)) {
        let _ = GlobalFree(h);
        return Err(format!("SetClipboardData({format}) не удался: {e}"));
    }
    Ok(())
}

/// Registers a delayed-render format (`SetClipboardData(format, NULL)`).
///
/// In Win32, `SetClipboardData(fmt, NULL)` returns `NULL` on BOTH success and failure;
/// success is distinguished by `GetLastError() == ERROR_SUCCESS` after clearing `SetLastError`.
#[cfg(target_os = "windows")]
unsafe fn put_clipboard_delayed(format: u32) -> Result<(), String> {
    use windows::Win32::Foundation::{
        GetLastError, SetLastError, ERROR_SUCCESS, HANDLE,
    };
    use windows::Win32::System::DataExchange::SetClipboardData;

    SetLastError(ERROR_SUCCESS);
    match SetClipboardData(format, HANDLE::default()) {
        Ok(_) => Ok(()),
        Err(e) => {
            let last = GetLastError();
            if e.code().0 == 0 || last == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(format!(
                    "Отложенная регистрация формата буфера ({format}) не удалась: {e}"
                ))
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn with_clipboard_owner<F>(
    owner_hwnd: isize,
    mark_ignore: bool,
    mut fill: F,
) -> Result<ClipboardWriteResult, String>
where
    F: FnMut() -> Result<(), String>,
{
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
    };

    let hwnd = if owner_hwnd != 0 {
        HWND(owner_hwnd as *mut core::ffi::c_void)
    } else {
        HWND::default()
    };

    let mut last_err = String::from("Буфер обмена занят");
    for attempt in 0..CLIPBOARD_OPEN_RETRIES {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(CLIPBOARD_OPEN_RETRY_MS));
        }
        unsafe {
            if let Err(e) = OpenClipboard(hwnd) {
                last_err = format!("Не удалось открыть буфер обмена: {e}");
                continue;
            }
            // Note: EmptyClipboard() synchronously sends WM_DESTROYCLIPBOARD to the previous owner
            // (which may be our own ToolsMsg window). No DELAYED_STATE mutex is held here.
            let res = EmptyClipboard()
                .map_err(|e| format!("Не удалось очистить буфер обмена: {e}"))
                .and_then(|_| fill());
            let seq = GetClipboardSequenceNumber();
            if res.is_ok() && mark_ignore {
                // Record sequence BEFORE CloseClipboard so the Win+V clipboard listener never
                // races to trigger WM_RENDERFORMAT or duplicate/bypass `feed_clipboard_history`.
                crate::system_widgets::mark_ignored_clipboard_sequence(seq);
            }
            let _ = CloseClipboard();
            match res {
                Ok(()) => {
                    return Ok(ClipboardWriteResult {
                        sequence_number: seq,
                    });
                }
                Err(e) => last_err = e,
            }
        }
    }
    Err(last_err)
}

/// Writes an RGBA screenshot to the Windows clipboard:
/// - Eagerly writes `CF_DIBV5` (explicit alpha + sRGB) and `CF_DIB` (fast memcpy).
/// - When `owner_hwnd != 0`, registers `"PNG"` via delayed rendering backed by `png_cache`
///   plus an RGBA fallback for `WM_RENDERFORMAT` / `WM_RENDERALLFORMATS` / `WM_DESTROYCLIPBOARD`.
/// - When `owner_hwnd == 0` (no message window), writes `"PNG"` eagerly so paste never stalls.
pub fn copy_rgba_to_clipboard(
    owner_hwnd: isize,
    width: u32,
    height: u32,
    rgba: &[u8],
    png_cache: Arc<OnceLock<Vec<u8>>>,
) -> Result<ClipboardWriteResult, String> {
    copy_rgba_to_clipboard_ex(owner_hwnd, width, height, rgba, None, png_cache)
}

/// Extended variant of [`copy_rgba_to_clipboard`] allowing an unmasked opaque `cf_dib_rgba`
/// buffer for legacy `CF_DIB` consumers (matching Windows Snipping Tool so non-alpha apps see
/// original screen pixels in rounded corners rather than black/white fill) while `"PNG"` and
/// `CF_DIBV5` carry true anti-aliased alpha transparency from `rgba`.
pub fn copy_rgba_to_clipboard_ex(
    owner_hwnd: isize,
    width: u32,
    height: u32,
    rgba: &[u8],
    cf_dib_rgba: Option<&[u8]>,
    png_cache: Arc<OnceLock<Vec<u8>>>,
) -> Result<ClipboardWriteResult, String> {
    let dibv5 = imagefmt::encode_cf_dibv5(width, height, rgba)?;
    let dib = imagefmt::encode_cf_dib(width, height, cf_dib_rgba.unwrap_or(rgba))?;

    #[cfg(target_os = "windows")]
    {
        let png_fmt = png_clipboard_format();
        let use_delayed = owner_hwnd != 0 && png_fmt != 0;
        let eager_png = if !use_delayed && png_fmt != 0 {
            if let Some(cached) = png_cache.get() {
                Some(cached.clone())
            } else {
                let encoded = imagefmt::encode_png_fast(width, height, rgba)?;
                let _ = png_cache.set(encoded.clone());
                Some(encoded)
            }
        } else {
            None
        };

        let result = with_clipboard_owner(owner_hwnd, true, || unsafe {
            // Order matters: apps pick the first format they understand.
            if use_delayed {
                put_clipboard_delayed(png_fmt)?;
            } else if let Some(ref png) = eager_png {
                put_clipboard_bytes(png_fmt, png)?;
            }
            put_clipboard_bytes(CF_DIBV5, &dibv5)?;
            put_clipboard_bytes(CF_DIB, &dib)?;

            // Arm delayed-render state strictly AFTER EmptyClipboard() and SetClipboardData
            // succeeded, while still holding the clipboard lock (before CloseClipboard).
            if use_delayed {
                let mut st = delayed_state().lock().unwrap_or_else(|e| e.into_inner());
                st.arm(
                    owner_hwnd,
                    png_fmt,
                    width,
                    height,
                    rgba.to_vec(),
                    Arc::clone(&png_cache),
                );
            }
            Ok(())
        })?;
        Ok(result)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (owner_hwnd, dibv5, dib, png_cache);
        Err("Буфер обмена поддерживается только в Windows".to_string())
    }
}

/// Decodes an existing PNG (e.g. from screenshot history) and writes `"PNG"`, `CF_DIBV5`, and `CF_DIB`
/// to the Windows clipboard.
pub fn copy_png_bytes_to_clipboard(
    owner_hwnd: isize,
    png_bytes: &[u8],
) -> Result<ClipboardWriteResult, String> {
    let (w, h, rgba) = imagefmt::decode_png_rgba(png_bytes)?;
    let cache = Arc::new(OnceLock::new());
    let _ = cache.set(png_bytes.to_vec());
    copy_rgba_to_clipboard(owner_hwnd, w, h, &rgba, cache)
}

/// Writes UTF-16 plain text (`CF_UNICODETEXT`) to the Windows clipboard (for OCR text and upload URLs)
/// using the same 10×15 ms contention retry loop.
pub fn copy_text_to_clipboard(text: &str) -> Result<ClipboardWriteResult, String> {
    #[cfg(target_os = "windows")]
    {
        let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = unsafe {
            std::slice::from_raw_parts(utf16.as_ptr() as *const u8, utf16.len() * 2)
        };
        with_clipboard_owner(0, false, || unsafe { put_clipboard_bytes(CF_UNICODETEXT, bytes) })
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = text;
        Err("Буфер обмена поддерживается только в Windows".to_string())
    }
}

/// Handles `WM_RENDERFORMAT(wparam)` on `prismbar-shot`'s `PrismBar.ToolsMsg` window.
///
/// Per Win32 contract, `WM_RENDERFORMAT` must NOT call `OpenClipboard` or `CloseClipboard`;
/// it directly supplies the rendered bytes via `SetClipboardData`.
pub fn handle_render_format(format: u32) {
    let req = {
        let mut st = delayed_state().lock().unwrap_or_else(|e| e.into_inner());
        st.take_render_request_for_format(format)
    };
    let Some(req) = req else {
        return;
    };
    let Ok(png_bytes) = req.resolve_png_bytes() else {
        return;
    };

    #[cfg(target_os = "windows")]
    let placed = unsafe { put_clipboard_bytes(req.png_format, &png_bytes).is_ok() };
    #[cfg(not(target_os = "windows"))]
    let placed = {
        let _ = png_bytes;
        false
    };

    if placed {
        let mut st = delayed_state().lock().unwrap_or_else(|e| e.into_inner());
        st.mark_rendered(req.generation);
    }
}

/// Handles `WM_RENDERALLFORMATS` on `prismbar-shot`'s `PrismBar.ToolsMsg` window before shutdown/disable.
///
/// Per Win32 contract, `WM_RENDERALLFORMATS` opens the clipboard (without `EmptyClipboard`),
/// writes any still-unrendered delayed formats via `SetClipboardData`, and closes the clipboard.
pub fn handle_render_all_formats() {
    let req = {
        let mut st = delayed_state().lock().unwrap_or_else(|e| e.into_inner());
        st.take_pending_for_render_all()
    };
    let Some(req) = req else {
        return;
    };
    let Ok(png_bytes) = req.resolve_png_bytes() else {
        return;
    };

    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::DataExchange::{
            CloseClipboard, GetClipboardOwner, OpenClipboard,
        };

        let hwnd = if req.owner_hwnd != 0 {
            HWND(req.owner_hwnd as *mut core::ffi::c_void)
        } else {
            HWND::default()
        };
        if OpenClipboard(hwnd).is_ok() {
            // Only materialize the delayed PNG if our owner window still owns the clipboard (`L3`)
            // so we never pollute another application's freshly copied clipboard payload.
            let still_owner = req.owner_hwnd == 0 || GetClipboardOwner() == Ok(hwnd);
            if still_owner {
                let _ = put_clipboard_bytes(req.png_format, &png_bytes);
            }
            let _ = CloseClipboard();
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = png_bytes;
    }
}

/// Handles `WM_DESTROYCLIPBOARD` on `prismbar-shot`'s `PrismBar.ToolsMsg` window, releasing buffered
/// fallback pixels immediately when another application takes clipboard ownership.
pub fn handle_destroy_clipboard() {
    let mut st = delayed_state().lock().unwrap_or_else(|e| e.into_inner());
    st.on_destroy_clipboard();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rgba_2x2() -> Vec<u8> {
        vec![
            217, 88, 38, 255, // top-left
            14, 14, 17, 200, // top-right
            56, 189, 248, 255, // bottom-left
            244, 244, 246, 128, // bottom-right
        ]
    }

    #[test]
    fn delayed_render_uses_prepopulated_png_cache_and_releases_fallback() {
        let mut state = DelayedRenderState::new();
        let rgba = sample_rgba_2x2();
        let expected_png = imagefmt::encode_png_fast(2, 2, &rgba).unwrap();
        let cache = Arc::new(OnceLock::new());
        cache.set(expected_png.clone()).unwrap();

        state.arm(0x1234, 49152, 2, 2, rgba, Arc::clone(&cache));
        assert!(state.is_armed());
        assert!(!state.is_rendered());
        assert!(state.has_raw_fallback());

        // Unrelated format is ignored cleanly
        assert_eq!(state.on_render_format(8).unwrap(), None);
        assert!(!state.is_rendered());

        // Matching PNG format serves cached bytes and releases raw fallback pixels
        let rendered = state.on_render_format(49152).unwrap().expect("rendered png");
        assert_eq!(rendered.0, 49152);
        assert_eq!(rendered.1, expected_png);
        assert!(state.is_rendered());
        assert!(!state.has_raw_fallback());

        // Subsequent WM_RENDERALLFORMATS is a no-op since PNG was already rendered
        assert_eq!(state.on_render_all_formats().unwrap(), None);
        assert!(!state.is_armed());
    }

    #[test]
    fn delayed_render_falls_back_to_sync_png_encode_and_populates_shared_cache() {
        let mut state = DelayedRenderState::new();
        let rgba = sample_rgba_2x2();
        let cache = Arc::new(OnceLock::new());

        state.arm(0xBEEF, 50001, 2, 2, rgba.clone(), Arc::clone(&cache));
        assert!(cache.get().is_none());

        let (fmt, png_bytes) = state
            .on_render_format(50001)
            .unwrap()
            .expect("sync fallback png");
        assert_eq!(fmt, 50001);
        assert_eq!(cache.get().map(Vec::as_slice), Some(png_bytes.as_slice()));
        assert!(!state.has_raw_fallback());

        let (w, h, decoded) = imagefmt::decode_png_rgba(&png_bytes).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(decoded, rgba);

        // A second WM_RENDERFORMAT request still works directly from OnceLock cache
        let (_, second) = state.on_render_format(50001).unwrap().expect("cached png");
        assert_eq!(second, png_bytes);
    }

    #[test]
    fn render_all_formats_encodes_unrendered_offer_and_disarms() {
        let mut state = DelayedRenderState::new();
        let rgba = sample_rgba_2x2();
        let cache = Arc::new(OnceLock::new());

        state.arm(0x7777, 50002, 2, 2, rgba.clone(), Arc::clone(&cache));
        let (owner, fmt, png_bytes) = state
            .on_render_all_formats()
            .unwrap()
            .expect("render all formats");
        assert_eq!(owner, 0x7777);
        assert_eq!(fmt, 50002);
        assert!(!state.is_armed());
        assert_eq!(cache.get().map(Vec::as_slice), Some(png_bytes.as_slice()));
        let (w, h, decoded) = imagefmt::decode_png_rgba(&png_bytes).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(decoded, rgba);
    }

    #[test]
    fn destroy_clipboard_immediately_drops_buffers_and_blocks_later_renders() {
        let mut state = DelayedRenderState::new();
        let cache = Arc::new(OnceLock::new());
        state.arm(0x5555, 50003, 2, 2, sample_rgba_2x2(), cache);
        assert!(state.is_armed());
        assert!(state.has_raw_fallback());

        state.on_destroy_clipboard();
        assert!(!state.is_armed());
        assert!(!state.has_raw_fallback());
        assert_eq!(state.on_render_format(50003).unwrap(), None);
        assert_eq!(state.on_render_all_formats().unwrap(), None);
    }

    #[test]
    fn rearming_supersedes_previous_generation() {
        let mut state = DelayedRenderState::new();
        let cache1 = Arc::new(OnceLock::new());
        let cache2 = Arc::new(OnceLock::new());
        let g1 = state.arm(0x1, 50010, 2, 2, sample_rgba_2x2(), cache1);
        let g2 = state.arm(0x2, 50010, 1, 1, vec![1, 2, 3, 255], Arc::clone(&cache2));
        assert_ne!(g1, g2);

        // Stale generation mark_rendered must NOT mutate new generation
        state.mark_rendered(g1);
        assert!(!state.is_rendered());
        assert!(state.has_raw_fallback());

        let (_, png) = state.on_render_format(50010).unwrap().unwrap();
        assert_eq!(imagefmt::parse_png_dimensions(&png), Some((1, 1)));
        assert!(cache2.get().is_some());
    }

    #[test]
    fn clipboard_dibv5_and_dib_byte_headers_match_windows_spec() {
        let rgba = sample_rgba_2x2();
        let dibv5 = imagefmt::encode_cf_dibv5(2, 2, &rgba).unwrap();
        let dib = imagefmt::encode_cf_dib(2, 2, &rgba).unwrap();

        // DIBV5 header exact binary layout
        assert_eq!(u32::from_le_bytes(dibv5[0..4].try_into().unwrap()), 124);
        assert_eq!(i32::from_le_bytes(dibv5[4..8].try_into().unwrap()), 2);
        assert_eq!(i32::from_le_bytes(dibv5[8..12].try_into().unwrap()), 2);
        assert_eq!(u32::from_le_bytes(dibv5[16..20].try_into().unwrap()), 3); // BI_BITFIELDS
        assert_eq!(
            u32::from_le_bytes(dibv5[40..44].try_into().unwrap()),
            0x00FF_0000
        );
        assert_eq!(
            u32::from_le_bytes(dibv5[44..48].try_into().unwrap()),
            0x0000_FF00
        );
        assert_eq!(
            u32::from_le_bytes(dibv5[48..52].try_into().unwrap()),
            0x0000_00FF
        );
        assert_eq!(
            u32::from_le_bytes(dibv5[52..56].try_into().unwrap()),
            0xFF00_0000
        );
        assert_eq!(
            u32::from_le_bytes(dibv5[56..60].try_into().unwrap()),
            0x7352_4742
        ); // LCS_sRGB
        assert_eq!(u32::from_le_bytes(dibv5[108..112].try_into().unwrap()), 4); // LCS_GM_IMAGES

        // CF_DIB header exact binary layout
        assert_eq!(u32::from_le_bytes(dib[0..4].try_into().unwrap()), 40);
        assert_eq!(u32::from_le_bytes(dib[16..20].try_into().unwrap()), 0); // BI_RGB
        assert_eq!(dib.len(), 40 + 16);
        assert_eq!(dibv5.len(), 124 + 16);
        assert_eq!(&dib[40..], &dibv5[124..]);
    }
}
