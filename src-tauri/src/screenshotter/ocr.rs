//! Local offline WinRT `Windows.Media.Ocr` text recognition on `windows 0.58`
//! (`IAsyncOperation::get()`, RAII MTA `ComGuard` per `AD-5`) (Blueprint §3.1).
//!
//! Runs on raw unannotated RGBA/BGRA crops without network calls or extra crates.

use crate::screenshotter::imagefmt;

fn validate_ocr_buffer(pixels: &[u8], width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("Пустая область для распознавания текста".to_string());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Переполнение размера изображения для OCR".to_string())?;
    if pixels.len() != expected {
        return Err(format!(
            "Некорректный размер буфера для OCR: ожидалось {expected}, получено {}",
            pixels.len()
        ));
    }
    Ok(())
}

/// Recognizes text from a raw top-down RGBA (`[R, G, B, A]`) pixel buffer using Windows OCR.
/// Returns an empty string when no text is detected.
pub fn recognize_rgba(rgba: &[u8], width: u32, height: u32) -> Result<String, String> {
    validate_ocr_buffer(rgba, width, height)?;
    let bgra = imagefmt::rgba_to_bgra(rgba);
    recognize_bgra(&bgra, width, height)
}

/// Recognizes text from a raw top-down BGRA (`[B, G, R, A]`) pixel buffer using Windows OCR.
/// Returns an empty string when no text is detected.
pub fn recognize_bgra(bgra: &[u8], width: u32, height: u32) -> Result<String, String> {
    validate_ocr_buffer(bgra, width, height)?;

    #[cfg(target_os = "windows")]
    {
        use windows::core::HSTRING;
        use windows::Globalization::Language;
        use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
        use windows::Media::Ocr::OcrEngine;
        use windows::Security::Cryptography::CryptographicBuffer;

        // RAII MTA COM guard honoring RPC_E_CHANGED_MODE without mismatched CoUninitialize (AD-5).
        let com = crate::windows_tracker::ComGuard::init_mta();
        if !com.is_usable() {
            return Err("Не удалось инициализировать COM для OCR".to_string());
        }

        if let Ok(max_dim) = OcrEngine::MaxImageDimension() {
            if width > max_dim || height > max_dim {
                return Err(format!(
                    "Изображение {width}×{height} превышает лимит OCR ({max_dim}px)"
                ));
            }
        }

        let buf = CryptographicBuffer::CreateFromByteArray(bgra)
            .map_err(|e| format!("Не удалось подготовить буфер для OCR: {e}"))?;

        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &buf,
            BitmapPixelFormat::Bgra8,
            width as i32,
            height as i32,
            BitmapAlphaMode::Premultiplied,
        )
        .map_err(|e| format!("Не удалось создать SoftwareBitmap для OCR: {e}"))?;

        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .ok()
            .filter(|e| e.RecognizerLanguage().is_ok())
            .or_else(|| {
                for tag in ["ru", "en-US"] {
                    if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(tag)) {
                        if let Ok(e) = OcrEngine::TryCreateFromLanguage(&lang) {
                            return Some(e);
                        }
                    }
                }
                None
            })
            .ok_or_else(|| "В системе не установлен ни один язык распознавания".to_string())?;

        let op = engine
            .RecognizeAsync(&bitmap)
            .map_err(|e| format!("Распознавание не запустилось: {e}"))?;

        let result = op
            .get()
            .map_err(|e| format!("Распознавание не завершилось: {e}"))?;

        let lines = result
            .Lines()
            .map_err(|e| format!("Пустой ответ распознавателя: {e}"))?;

        let mut out = String::new();
        for line in lines {
            if let Ok(text) = line.Text() {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&text.to_string_lossy());
            }
        }
        Ok(out)
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (bgra, width, height);
        Err("Распознавание текста поддерживается только в Windows".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_rejects_empty_and_mismatched_buffers() {
        assert!(recognize_rgba(&[], 0, 0).is_err());
        assert!(recognize_rgba(&[], 10, 0).is_err());
        assert!(recognize_rgba(&[], 0, 10).is_err());
        assert!(recognize_rgba(&[0u8; 12], 2, 2).is_err());
        assert!(recognize_bgra(&[0u8; 4], 2, 2).is_err());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn ocr_smoke_on_blank_rgba_image_uses_mta_guard_cleanly() {
        let handle = std::thread::spawn(|| {
            let blank = vec![255u8; 64 * 64 * 4];
            let res = recognize_rgba(&blank, 64, 64);
            match res {
                Ok(text) => assert!(text.trim().is_empty(), "blank image should have no text: {text:?}"),
                Err(msg) => assert!(
                    msg.contains("не установлен ни один язык"),
                    "unexpected OCR error on blank image: {msg}"
                ),
            }
        });
        handle.join().expect("OCR MTA worker thread panicked");
    }
}
