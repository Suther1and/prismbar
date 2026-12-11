//! In-memory DirectWrite font loader for bundled Manrope & JetBrains Mono WOFF2 assets
//! (`src/assets/fonts/`) with `Segoe UI Variable` / `Consolas` fallback and text measurement
//! helpers so HUD pills and chips never clip at Windows Accessibility TextScale 225%
//! (Blueprint §1.4, §1.6).

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory5, IDWriteFontCollection, IDWriteFontCollection1, IDWriteInMemoryFontFileLoader,
    IDWriteTextFormat, IDWriteTextLayout, DWRITE_CONTAINER_TYPE_WOFF2, DWRITE_FONT_FEATURE,
    DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_PARAGRAPH_ALIGNMENT,
    DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP,
};

use super::GfxError;

const MANROPE_LATIN_WOFF2: &[u8] = include_bytes!("../../../src/assets/fonts/manrope-latin.woff2");
const MANROPE_CYRILLIC_WOFF2: &[u8] =
    include_bytes!("../../../src/assets/fonts/manrope-cyrillic.woff2");
const JETBRAINS_MONO_LATIN_WOFF2: &[u8] =
    include_bytes!("../../../src/assets/fonts/jetbrains-mono-latin.woff2");
const JETBRAINS_MONO_CYRILLIC_WOFF2: &[u8] =
    include_bytes!("../../../src/assets/fonts/jetbrains-mono-cyrillic.woff2");

pub const FALLBACK_UI_FAMILY: &str = "Segoe UI Variable";
pub const FALLBACK_MONO_FAMILY: &str = "Consolas";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextMetrics {
    pub width: f32,
    pub width_including_trailing_ws: f32,
    pub height: f32,
    pub line_count: u32,
}

pub struct FontBank {
    pub ui_family: String,
    pub mono_family: String,
    pub bundled_loaded: bool,
    factory: Option<IDWriteFactory5>,
    loader: Option<IDWriteInMemoryFontFileLoader>,
    collection: Option<IDWriteFontCollection1>,
}

impl Default for FontBank {
    fn default() -> Self {
        Self {
            ui_family: FALLBACK_UI_FAMILY.to_string(),
            mono_family: FALLBACK_MONO_FAMILY.to_string(),
            bundled_loaded: false,
            factory: None,
            loader: None,
            collection: None,
        }
    }
}

impl Drop for FontBank {
    fn drop(&mut self) {
        // Release the font collection before unregistering its font file loader.
        self.collection.take();
        if let (Some(factory), Some(loader)) = (self.factory.take(), self.loader.take()) {
            unsafe {
                let _ = factory.UnregisterFontFileLoader(&loader);
            }
        }
    }
}

impl FontBank {
    /// Returns the in-memory bundled `IDWriteFontCollection1` if loaded, else `None` (system fonts).
    pub fn font_collection(&self) -> Option<&IDWriteFontCollection1> {
        self.collection.as_ref()
    }

    /// Creates a DirectWrite `IDWriteTextFormat` for UI copy (`Manrope`, fallback `Segoe UI Variable`).
    pub fn create_ui_format(
        &self,
        factory: &IDWriteFactory5,
        size_px: f32,
        weight: DWRITE_FONT_WEIGHT,
    ) -> Result<IDWriteTextFormat, GfxError> {
        let family = if self.bundled_loaded {
            self.ui_family.as_str()
        } else {
            FALLBACK_UI_FAMILY
        };
        let col = if self.bundled_loaded {
            self.collection.as_ref()
        } else {
            None
        };
        create_format_inner(factory, family, col, size_px, weight)
    }

    /// Creates a DirectWrite `IDWriteTextFormat` for numeric/code readouts
    /// (`JetBrains Mono`, fallback `Consolas`).
    pub fn create_mono_format(
        &self,
        factory: &IDWriteFactory5,
        size_px: f32,
        weight: DWRITE_FONT_WEIGHT,
    ) -> Result<IDWriteTextFormat, GfxError> {
        let family = if self.bundled_loaded {
            self.mono_family.as_str()
        } else {
            FALLBACK_MONO_FAMILY
        };
        let col = if self.bundled_loaded {
            self.collection.as_ref()
        } else {
            None
        };
        create_format_inner(factory, family, col, size_px, weight)
    }

    /// Creates a configured `IDWriteTextLayout` for `text`, optionally applying tabular figures
    /// (`tnum`) and alignment.
    pub fn create_layout(
        &self,
        factory: &IDWriteFactory5,
        text: &str,
        format: &IDWriteTextFormat,
        max_width: f32,
        max_height: f32,
        tabular_nums: bool,
    ) -> Result<IDWriteTextLayout, GfxError> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let layout = unsafe {
            factory
                .CreateTextLayout(&utf16, format, max_width.max(1.0), max_height.max(1.0))
                .map_err(|e| GfxError::from_win32("IDWriteFactory::CreateTextLayout", e))?
        };
        if tabular_nums && !utf16.is_empty() {
            apply_tabular_nums(factory, &layout, utf16.len() as u32)?;
        }
        Ok(layout)
    }
}

fn create_format_inner(
    factory: &IDWriteFactory5,
    family: &str,
    collection: Option<&IDWriteFontCollection1>,
    size_px: f32,
    weight: DWRITE_FONT_WEIGHT,
) -> Result<IDWriteTextFormat, GfxError> {
    let family_w = to_wide_nul(family);
    let locale_w = to_wide_nul("ru-RU");
    let size = if size_px.is_finite() {
        size_px.clamp(6.0, 256.0)
    } else {
        12.0
    };

    let base_col: Option<&IDWriteFontCollection> = collection.map(|c| c.into());
    unsafe {
        let fmt = factory
            .CreateTextFormat(
                PCWSTR(family_w.as_ptr()),
                base_col,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(locale_w.as_ptr()),
            )
            .map_err(|e| GfxError::from_win32("IDWriteFactory::CreateTextFormat", e))?;
        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        Ok(fmt)
    }
}

/// Applies OpenType `tnum` (tabular figures) across `[0..utf16_len)` on `layout`.
pub fn apply_tabular_nums(
    factory: &IDWriteFactory5,
    layout: &IDWriteTextLayout,
    utf16_len: u32,
) -> Result<(), GfxError> {
    if utf16_len == 0 {
        return Ok(());
    }
    unsafe {
        let typo = factory
            .CreateTypography()
            .map_err(|e| GfxError::from_win32("IDWriteFactory::CreateTypography", e))?;
        typo.AddFontFeature(DWRITE_FONT_FEATURE {
            nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
            parameter: 1,
        })
        .map_err(|e| GfxError::from_win32("IDWriteTypography::AddFontFeature(tnum)", e))?;
        layout
            .SetTypography(
                &typo,
                DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: utf16_len,
                },
            )
            .map_err(|e| GfxError::from_win32("IDWriteTextLayout::SetTypography", e))?;
    }
    Ok(())
}

/// Helper setting text and paragraph alignment on a format.
pub fn configure_format_alignment(
    format: &IDWriteTextFormat,
    h_align: DWRITE_TEXT_ALIGNMENT,
    v_align: DWRITE_PARAGRAPH_ALIGNMENT,
) -> Result<(), GfxError> {
    unsafe {
        format
            .SetTextAlignment(h_align)
            .map_err(|e| GfxError::from_win32("IDWriteTextFormat::SetTextAlignment", e))?;
        format
            .SetParagraphAlignment(v_align)
            .map_err(|e| GfxError::from_win32("IDWriteTextFormat::SetParagraphAlignment", e))?;
    }
    Ok(())
}

/// Measures `text` using `format` within `(max_width, max_height)` physical pixels.
pub fn measure_text(
    factory: &IDWriteFactory5,
    text: &str,
    format: &IDWriteTextFormat,
    max_width: f32,
    max_height: f32,
) -> Result<TextMetrics, GfxError> {
    let utf16: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let layout = factory
            .CreateTextLayout(&utf16, format, max_width.max(1.0), max_height.max(1.0))
            .map_err(|e| GfxError::from_win32("IDWriteFactory::CreateTextLayout(measure)", e))?;
        let mut raw = DWRITE_TEXT_METRICS::default();
        layout
            .GetMetrics(&mut raw)
            .map_err(|e| GfxError::from_win32("IDWriteTextLayout::GetMetrics", e))?;
        Ok(TextMetrics {
            width: raw.width,
            width_including_trailing_ws: raw.widthIncludingTrailingWhitespace,
            height: raw.height,
            line_count: raw.lineCount,
        })
    }
}

/// Measures the single-line unwrapped width (in physical pixels, rounded up) of `text`
/// so HUD segments, size badges, and chips dynamically size to fit even at TextScale 225%.
pub fn measure_text_width(
    factory: &IDWriteFactory5,
    text: &str,
    format: &IDWriteTextFormat,
) -> Result<f32, GfxError> {
    let m = measure_text(factory, text, format, 16_384.0, 4_096.0)?;
    Ok(m.width_including_trailing_ws.max(m.width).ceil())
}

/// Convenience single-line width+height measurement `(width_ceil, height_ceil)`.
pub fn measure_text_size(
    factory: &IDWriteFactory5,
    text: &str,
    format: &IDWriteTextFormat,
) -> Result<(f32, f32), GfxError> {
    let m = measure_text(factory, text, format, 16_384.0, 4_096.0)?;
    Ok((
        m.width_including_trailing_ws.max(m.width).ceil(),
        m.height.ceil(),
    ))
}

/// Unpacks PrismBar's bundled Manrope & JetBrains Mono WOFF2 assets via
/// `IDWriteFactory5::UnpackFontFile(DWRITE_CONTAINER_TYPE_WOFF2)` into an in-memory
/// `IDWriteFontCollection1`. Falls back gracefully to `Segoe UI Variable` / `Consolas`
/// if unpacking fails on an unusual host.
pub fn load_bundled_fonts(factory: &IDWriteFactory5) -> Result<FontBank, GfxError> {
    match try_load_bundled_fonts(factory) {
        Ok(bank) => Ok(bank),
        Err(_) => Ok(FontBank::default()),
    }
}

fn try_load_bundled_fonts(factory: &IDWriteFactory5) -> Result<FontBank, GfxError> {
    unsafe {
        let loader: IDWriteInMemoryFontFileLoader = factory
            .CreateInMemoryFontFileLoader()
            .map_err(|e| GfxError::from_win32("CreateInMemoryFontFileLoader", e))?;
        factory
            .RegisterFontFileLoader(&loader)
            .map_err(|e| GfxError::from_win32("RegisterFontFileLoader", e))?;

        let build_result: Result<FontBank, GfxError> = (|| {
            let builder = factory
                .CreateFontSetBuilder()
                .map_err(|e| GfxError::from_win32("CreateFontSetBuilder", e))?;

            let assets: [&[u8]; 4] = [
                MANROPE_CYRILLIC_WOFF2,
                MANROPE_LATIN_WOFF2,
                JETBRAINS_MONO_CYRILLIC_WOFF2,
                JETBRAINS_MONO_LATIN_WOFF2,
            ];

            let mut loaded_faces = 0usize;
            for woff2 in assets {
                let unpacked = unpack_woff2_bytes(factory, woff2)?;
                let font_file = loader
                    .CreateInMemoryFontFileReference(
                        factory,
                        unpacked.as_ptr() as *const c_void,
                        unpacked.len() as u32,
                        None,
                    )
                    .map_err(|e| GfxError::from_win32("CreateInMemoryFontFileReference", e))?;
                builder
                    .AddFontFile(&font_file)
                    .map_err(|e| GfxError::from_win32("IDWriteFontSetBuilder1::AddFontFile", e))?;
                loaded_faces += 1;
            }

            if loaded_faces == 0 {
                return Err(GfxError::Win32("no bundled WOFF2 font faces loaded".into()));
            }

            let font_set = builder
                .CreateFontSet()
                .map_err(|e| GfxError::from_win32("IDWriteFontSetBuilder::CreateFontSet", e))?;
            let collection: IDWriteFontCollection1 = factory
                .CreateFontCollectionFromFontSet(&font_set)
                .map_err(|e| GfxError::from_win32("CreateFontCollectionFromFontSet", e))?;

            let families = enumerate_family_names(&collection);
            let ui_family = families
                .iter()
                .find(|name| name.to_ascii_lowercase().contains("manrope"))
                .cloned()
                .unwrap_or_else(|| FALLBACK_UI_FAMILY.to_string());
            let mono_family = families
                .iter()
                .find(|name| name.to_ascii_lowercase().contains("jetbrains"))
                .cloned()
                .unwrap_or_else(|| FALLBACK_MONO_FAMILY.to_string());

            let bundled_loaded = ui_family != FALLBACK_UI_FAMILY || mono_family != FALLBACK_MONO_FAMILY;
            if !bundled_loaded {
                return Err(GfxError::Win32(
                    "bundled WOFF2 collection did not expose Manrope or JetBrains Mono".into(),
                ));
            }

            Ok(FontBank {
                ui_family,
                mono_family,
                bundled_loaded: true,
                factory: Some(factory.clone()),
                loader: Some(loader.clone()),
                collection: Some(collection),
            })
        })();

        if build_result.is_err() {
            let _ = factory.UnregisterFontFileLoader(&loader);
        }
        build_result
    }
}

unsafe fn unpack_woff2_bytes(
    factory: &IDWriteFactory5,
    woff2: &[u8],
) -> Result<Vec<u8>, GfxError> {
    let stream = factory
        .UnpackFontFile(
            DWRITE_CONTAINER_TYPE_WOFF2,
            woff2.as_ptr() as *const c_void,
            woff2.len() as u32,
        )
        .map_err(|e| GfxError::from_win32("IDWriteFactory5::UnpackFontFile(WOFF2)", e))?;

    let size = stream
        .GetFileSize()
        .map_err(|e| GfxError::from_win32("IDWriteFontFileStream::GetFileSize", e))?;
    if size == 0 || size > 32 * 1024 * 1024 {
        return Err(GfxError::Win32(format!(
            "unexpected unpacked WOFF2 font size: {size}"
        )));
    }

    let mut start: *mut c_void = std::ptr::null_mut();
    let mut ctx: *mut c_void = std::ptr::null_mut();
    stream
        .ReadFileFragment(&mut start, 0, size, &mut ctx)
        .map_err(|e| GfxError::from_win32("IDWriteFontFileStream::ReadFileFragment", e))?;

    let slice = std::slice::from_raw_parts(start as *const u8, size as usize);
    let copied = slice.to_vec();
    stream.ReleaseFileFragment(ctx);
    Ok(copied)
}

unsafe fn enumerate_family_names(collection: &IDWriteFontCollection1) -> Vec<String> {
    let count = collection.GetFontFamilyCount();
    let mut names = Vec::with_capacity(count as usize);
    for idx in 0..count {
        let Ok(family) = collection.GetFontFamily(idx) else {
            continue;
        };
        let Ok(localized) = family.GetFamilyNames() else {
            continue;
        };
        let Ok(len) = localized.GetStringLength(0) else {
            continue;
        };
        let mut buf = vec![0u16; len as usize + 1];
        if localized.GetString(0, &mut buf).is_ok() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            names.push(String::from_utf16_lossy(&buf[..end]));
        }
    }
    names
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Default regular font weight alias for callers.
pub const WEIGHT_REGULAR: DWRITE_FONT_WEIGHT = DWRITE_FONT_WEIGHT_REGULAR;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_gfx::device_pool::{acquire, GfxOwner};
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    };

    #[test]
    fn loads_bundled_manrope_and_jetbrains_mono_and_measures_text_scaling() {
        let _shared = crate::native_gfx::device_pool::pool_test_rwlock()
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let (dev, _lease) = acquire(None, GfxOwner::WindowSnap).expect("acquire device");
        let bank = load_bundled_fonts(&dev.dwrite).expect("load_bundled_fonts");
        assert!(
            bank.bundled_loaded,
            "expected bundled WOFF2 fonts to unpack cleanly"
        );
        assert!(
            bank.ui_family.to_ascii_lowercase().contains("manrope"),
            "unexpected ui_family: {}",
            bank.ui_family
        );
        assert!(
            bank.mono_family.to_ascii_lowercase().contains("jetbrains"),
            "unexpected mono_family: {}",
            bank.mono_family
        );

        let fmt_100 = bank
            .create_ui_format(&dev.dwrite, 13.0, DWRITE_FONT_WEIGHT_MEDIUM)
            .expect("ui format 100%");
        let fmt_225 = bank
            .create_ui_format(&dev.dwrite, 13.0 * 2.25, DWRITE_FONT_WEIGHT_MEDIUM)
            .expect("ui format 225%");

        let label = "Мой вариант · Chrome";
        let w100 = measure_text_width(&dev.dwrite, label, &fmt_100).expect("measure 100%");
        let w225 = measure_text_width(&dev.dwrite, label, &fmt_225).expect("measure 225%");
        assert!(w100 > 40.0, "w100 too small: {w100}");
        assert!(
            w225 > w100 * 2.0,
            "225% TextScale width ({w225}) must scale proportionally above 100% ({w100})"
        );

        // Verify JetBrains Mono tabular dims badge measurement
        let mono_fmt = bank
            .create_mono_format(&dev.dwrite, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)
            .expect("mono format");
        let layout = bank
            .create_layout(&dev.dwrite, "2400 × 1210", &mono_fmt, 1000.0, 200.0, true)
            .expect("tabular layout");
        let mut raw = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut raw).expect("GetMetrics") };
        assert!(raw.width > 40.0 && raw.height > 8.0);
    }
}
