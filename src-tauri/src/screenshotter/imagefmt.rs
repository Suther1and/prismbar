//! Pure image encoders/decoders over `png 0.17` (`CF_DIB`, `CF_DIBV5`, fast PNG,
//! PNG decode + fast header dimensions, and box-downscale thumbnail generation)
//! with zero extra crates (Blueprint §3.1).

use std::io::Cursor;
use std::path::Path;

/// Length of a BMP header (`BITMAPFILEHEADER` 14 + `BITMAPINFOHEADER` 40).
pub const BMP_HEADER: usize = 14 + 40;
/// Length of `BITMAPINFOHEADER` used by `CF_DIB`.
pub const DIB_HEADER_SIZE: usize = 40;
/// Length of `BITMAPV5HEADER` used by `CF_DIBV5`.
pub const DIBV5_HEADER_SIZE: usize = 124;

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const MAX_IMAGE_DIM: u32 = 16_384;
const MAX_DECODED_BYTES: usize = 128 * 1024 * 1024;

fn validate_rgba_buffer(width: u32, height: u32, pixels: &[u8]) -> Result<usize, String> {
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return Err(format!("Недопустимые размеры изображения: {width}×{height}"));
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Переполнение размера изображения".to_string())?;
    if pixels.len() != expected {
        return Err(format!(
            "Некорректный размер буфера пикселей: ожидалось {expected}, получено {}",
            pixels.len()
        ));
    }
    Ok(expected)
}

fn write_bitmapinfoheader(out: &mut Vec<u8>, w: i32, h: i32, size_image: u32) {
    out.extend_from_slice(&(DIB_HEADER_SIZE as u32).to_le_bytes()); // biSize
    out.extend_from_slice(&w.to_le_bytes()); // biWidth
    out.extend_from_slice(&h.to_le_bytes()); // biHeight (>0 bottom-up, <0 top-down)
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    out.extend_from_slice(&size_image.to_le_bytes()); // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant
}

fn write_bitmapv5header(out: &mut Vec<u8>, w: i32, h: i32, size_image: u32) {
    out.extend_from_slice(&(DIBV5_HEADER_SIZE as u32).to_le_bytes()); // bV5Size
    out.extend_from_slice(&w.to_le_bytes()); // bV5Width
    out.extend_from_slice(&h.to_le_bytes()); // bV5Height (>0 bottom-up)
    out.extend_from_slice(&1u16.to_le_bytes()); // bV5Planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bV5BitCount
    out.extend_from_slice(&3u32.to_le_bytes()); // bV5Compression = BI_BITFIELDS
    out.extend_from_slice(&size_image.to_le_bytes()); // bV5SizeImage
    out.extend_from_slice(&0i32.to_le_bytes()); // bV5XPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // bV5YPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // bV5ClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // bV5ClrImportant
    out.extend_from_slice(&0x00FF_0000u32.to_le_bytes()); // bV5RedMask
    out.extend_from_slice(&0x0000_FF00u32.to_le_bytes()); // bV5GreenMask
    out.extend_from_slice(&0x0000_00FFu32.to_le_bytes()); // bV5BlueMask
    out.extend_from_slice(&0xFF00_0000u32.to_le_bytes()); // bV5AlphaMask
    out.extend_from_slice(&0x7352_4742u32.to_le_bytes()); // bV5CSType = LCS_sRGB ("BGRs")
    out.extend_from_slice(&[0u8; 36]); // bV5Endpoints
    out.extend_from_slice(&0u32.to_le_bytes()); // bV5GammaRed
    out.extend_from_slice(&0u32.to_le_bytes()); // bV5GammaGreen
    out.extend_from_slice(&0u32.to_le_bytes()); // bV5GammaBlue
    out.extend_from_slice(&4u32.to_le_bytes()); // bV5Intent = LCS_GM_IMAGES
    out.extend_from_slice(&0u32.to_le_bytes()); // bV5ProfileData
    out.extend_from_slice(&0u32.to_le_bytes()); // bV5ProfileSize
    out.extend_from_slice(&0u32.to_le_bytes()); // bV5Reserved
}

fn append_bottom_up_bgra_from_rgba(out: &mut Vec<u8>, width: u32, height: u32, rgba: &[u8]) {
    let stride = width as usize * 4;
    for row in (0..height as usize).rev() {
        let src = &rgba[row * stride..(row + 1) * stride];
        for px in src.chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
}

fn append_bottom_up_copy(out: &mut Vec<u8>, width: u32, height: u32, bgra: &[u8]) {
    let stride = width as usize * 4;
    for row in (0..height as usize).rev() {
        let src = &bgra[row * stride..(row + 1) * stride];
        out.extend_from_slice(src);
    }
}

/// Converts top-down RGBA (`[R, G, B, A]`) to BGRA (`[B, G, R, A]`).
pub fn rgba_to_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    out
}

/// Converts top-down BGRA (`[B, G, R, A]`) to RGBA (`[R, G, B, A]`).
pub fn bgra_to_rgba(bgra: &[u8]) -> Vec<u8> {
    rgba_to_bgra(bgra)
}

/// Flips top-down 32bpp rows into bottom-up order.
pub fn flip_rows(pixels: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let byte_len = validate_rgba_buffer(width, height, pixels)?;
    let mut out = Vec::with_capacity(byte_len);
    append_bottom_up_copy(&mut out, width, height, pixels);
    Ok(out)
}

/// Encodes top-down RGBA pixels into a bottom-up 32bpp `CF_DIB` payload (`BITMAPINFOHEADER` + BGRA).
pub fn encode_cf_dib(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let pixel_bytes = validate_rgba_buffer(width, height, rgba)?;
    let size_image =
        u32::try_from(pixel_bytes).map_err(|_| "Превышен размер biSizeImage DIB".to_string())?;
    let mut out = Vec::with_capacity(DIB_HEADER_SIZE + pixel_bytes);
    write_bitmapinfoheader(&mut out, width as i32, height as i32, size_image);
    append_bottom_up_bgra_from_rgba(&mut out, width, height, rgba);
    Ok(out)
}

/// Encodes top-down RGBA pixels into a bottom-up 32bpp `CF_DIBV5` payload with explicit alpha masks
/// and `LCS_sRGB` color space so clipboard paste preserves transparency.
pub fn encode_cf_dibv5(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let pixel_bytes = validate_rgba_buffer(width, height, rgba)?;
    let size_image =
        u32::try_from(pixel_bytes).map_err(|_| "Превышен размер bV5SizeImage DIBV5".to_string())?;
    let mut out = Vec::with_capacity(DIBV5_HEADER_SIZE + pixel_bytes);
    write_bitmapv5header(&mut out, width as i32, height as i32, size_image);
    append_bottom_up_bgra_from_rgba(&mut out, width, height, rgba);
    Ok(out)
}

/// Encodes top-down BGRA pixels directly into `CF_DIB` without channel swizzling.
pub fn cf_dib_from_bgra(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let pixel_bytes = validate_rgba_buffer(width, height, bgra)?;
    let size_image =
        u32::try_from(pixel_bytes).map_err(|_| "Превышен размер biSizeImage DIB".to_string())?;
    let mut out = Vec::with_capacity(DIB_HEADER_SIZE + pixel_bytes);
    write_bitmapinfoheader(&mut out, width as i32, height as i32, size_image);
    append_bottom_up_copy(&mut out, width, height, bgra);
    Ok(out)
}

/// Encodes top-down BGRA pixels directly into `CF_DIBV5` without channel swizzling.
pub fn cf_dibv5_from_bgra(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let pixel_bytes = validate_rgba_buffer(width, height, bgra)?;
    let size_image =
        u32::try_from(pixel_bytes).map_err(|_| "Превышен размер bV5SizeImage DIBV5".to_string())?;
    let mut out = Vec::with_capacity(DIBV5_HEADER_SIZE + pixel_bytes);
    write_bitmapv5header(&mut out, width as i32, height as i32, size_image);
    append_bottom_up_copy(&mut out, width, height, bgra);
    Ok(out)
}

/// Fast lossless PNG encoding from top-down RGBA pixels using `png 0.17` (`Compression::Fast`).
pub fn encode_png_fast(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    validate_rgba_buffer(width, height, rgba)?;
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        encoder.set_filter(png::FilterType::Sub);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("Ошибка заголовка PNG: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("Ошибка кодирования PNG: {e}"))?;
    }
    Ok(out)
}

/// Balanced lossless PNG encoding from top-down RGBA pixels using `png 0.17` (`Compression::Default`).
pub fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    validate_rgba_buffer(width, height, rgba)?;
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Default);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("Ошибка заголовка PNG: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("Ошибка кодирования PNG: {e}"))?;
    }
    Ok(out)
}

/// Decodes a PNG byte buffer into `(width, height, rgba8)` with strict memory bounds.
pub fn decode_png_rgba(png_bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    if png_bytes.len() < 24 || !png_bytes.starts_with(&PNG_SIGNATURE) {
        return Err("Некорректная сигнатура PNG".to_string());
    }
    let mut decoder = png::Decoder::new(Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    decoder.set_limits(png::Limits {
        bytes: MAX_DECODED_BYTES,
    });
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("Не удалось прочитать PNG: {e}"))?;
    let info_w = reader.info().width;
    let info_h = reader.info().height;
    if info_w == 0 || info_h == 0 || info_w > MAX_IMAGE_DIM || info_h > MAX_IMAGE_DIM {
        return Err(format!("Недопустимые размеры PNG: {info_w}×{info_h}"));
    }
    let out_size = reader.output_buffer_size();
    if out_size == 0 || out_size > MAX_DECODED_BYTES {
        return Err("Размер декодируемого PNG превышает лимит".to_string());
    }
    let mut raw = vec![0u8; out_size];
    let frame = reader
        .next_frame(&mut raw)
        .map_err(|e| format!("Не удалось декодировать PNG: {e}"))?;
    let bytes = &raw[..frame.buffer_size()];
    let px_count = (frame.width as usize)
        .checked_mul(frame.height as usize)
        .ok_or_else(|| "Переполнение размеров PNG".to_string())?;

    let rgba = match frame.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(px_count * 4);
            for c in bytes.chunks_exact(3) {
                out.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(px_count * 4);
            for &g in bytes {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(px_count * 4);
            for c in bytes.chunks_exact(2) {
                out.extend_from_slice(&[c[0], c[0], c[0], c[1]]);
            }
            out
        }
        png::ColorType::Indexed => {
            return Err("Неподдерживаемый индексированный PNG после распаковки".to_string());
        }
    };

    if rgba.len() != px_count * 4 {
        return Err("Некорректная длина декодированных пикселей PNG".to_string());
    }
    Ok((frame.width, frame.height, rgba))
}

/// Reads `(width, height)` directly from a PNG's 24-byte `IHDR` prefix without decompressing pixels.
pub fn parse_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || !bytes.starts_with(&PNG_SIGNATURE) {
        return None;
    }
    if &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
        return None;
    }
    Some((w, h))
}

/// Reads `(width, height)` from only the first 24 bytes of a PNG file on disk.
pub fn parse_png_dimensions_from_file(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut header = [0u8; 24];
    f.read_exact(&mut header).ok()?;
    parse_png_dimensions(&header)
}

/// Box-filter downscales an RGBA image so its longer edge is at most `max_edge` pixels,
/// preserving aspect ratio with crisp area averaging.
pub fn make_thumbnail_rgba(
    width: u32,
    height: u32,
    rgba: &[u8],
    max_edge: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    validate_rgba_buffer(width, height, rgba)?;
    if max_edge == 0 {
        return Err("Максимальный размер миниатюры должен быть больше нуля".to_string());
    }
    if width.max(height) <= max_edge {
        return Ok((width, height, rgba.to_vec()));
    }

    let (dst_w, dst_h) = if width >= height {
        let nh = ((height as u64 * max_edge as u64 + (width as u64 / 2)) / width as u64).max(1);
        (max_edge, nh as u32)
    } else {
        let nw = ((width as u64 * max_edge as u64 + (height as u64 / 2)) / height as u64).max(1);
        (nw as u32, max_edge)
    };

    let src_w = width as usize;
    let src_h = height as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let mut out = vec![0u8; dw * dh * 4];

    for dy in 0..dh {
        let sy0 = (dy as u64 * src_h as u64 / dh as u64) as usize;
        let sy1 = (((dy as u64 + 1) * src_h as u64).div_ceil(dh as u64) as usize)
            .min(src_h)
            .max(sy0 + 1);
        for dx in 0..dw {
            let sx0 = (dx as u64 * src_w as u64 / dw as u64) as usize;
            let sx1 = (((dx as u64 + 1) * src_w as u64).div_ceil(dw as u64) as usize)
                .min(src_w)
                .max(sx0 + 1);

            let mut r: u64 = 0;
            let mut g: u64 = 0;
            let mut b: u64 = 0;
            let mut a: u64 = 0;
            let mut count: u64 = 0;

            for sy in sy0..sy1 {
                let row_off = sy * src_w * 4;
                for sx in sx0..sx1 {
                    let i = row_off + sx * 4;
                    r += rgba[i] as u64;
                    g += rgba[i + 1] as u64;
                    b += rgba[i + 2] as u64;
                    a += rgba[i + 3] as u64;
                    count += 1;
                }
            }

            let half = count / 2;
            let dst = (dy * dw + dx) * 4;
            out[dst] = ((r + half) / count) as u8;
            out[dst + 1] = ((g + half) / count) as u8;
            out[dst + 2] = ((b + half) / count) as u8;
            out[dst + 3] = ((a + half) / count) as u8;
        }
    }

    Ok((dst_w, dst_h, out))
}

/// Downscales an RGBA image to fit within `max_edge` and encodes the thumbnail as a fast PNG.
pub fn encode_thumbnail_png(
    width: u32,
    height: u32,
    rgba: &[u8],
    max_edge: u32,
) -> Result<Vec<u8>, String> {
    let (tw, th, thumb_rgba) = make_thumbnail_rgba(width, height, rgba, max_edge)?;
    encode_png_fast(tw, th, &thumb_rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_u32_le(buf: &[u8], off: usize) -> u32 {
        u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
    }

    fn read_i32_le(buf: &[u8], off: usize) -> i32 {
        i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
    }

    fn read_u16_le(buf: &[u8], off: usize) -> u16 {
        u16::from_le_bytes([buf[off], buf[off + 1]])
    }

    #[test]
    fn cf_dib_header_and_bottom_up_bgra_pixels_are_exact() {
        // 2x2 top-down RGBA:
        // row 0: (R=10, G=20, B=30, A=255), (R=40, G=50, B=60, A=128)
        // row 1: (R=70, G=80, B=90, A=255), (R=100, G=110, B=120, A=64)
        let rgba = vec![
            10, 20, 30, 255, 40, 50, 60, 128, // row 0 (top)
            70, 80, 90, 255, 100, 110, 120, 64, // row 1 (bottom)
        ];
        let dib = encode_cf_dib(2, 2, &rgba).expect("encode cf_dib");
        assert_eq!(dib.len(), DIB_HEADER_SIZE + 16);
        assert_eq!(read_u32_le(&dib, 0), 40); // biSize
        assert_eq!(read_i32_le(&dib, 4), 2); // biWidth
        assert_eq!(read_i32_le(&dib, 8), 2); // biHeight (positive = bottom-up)
        assert_eq!(read_u16_le(&dib, 12), 1); // biPlanes
        assert_eq!(read_u16_le(&dib, 14), 32); // biBitCount
        assert_eq!(read_u32_le(&dib, 16), 0); // BI_RGB
        assert_eq!(read_u32_le(&dib, 20), 16); // biSizeImage

        // Bottom row (row 1) comes first in DIB, swizzled to BGRA
        assert_eq!(&dib[40..48], &[90, 80, 70, 255, 120, 110, 100, 64]);
        // Top row (row 0) comes second in DIB, swizzled to BGRA
        assert_eq!(&dib[48..56], &[30, 20, 10, 255, 60, 50, 40, 128]);
    }

    #[test]
    fn cf_dibv5_header_encodes_explicit_alpha_masks_and_srgb() {
        let rgba = vec![217, 88, 38, 180, 14, 14, 17, 255]; // 2x1
        let v5 = encode_cf_dibv5(2, 1, &rgba).expect("encode cf_dibv5");
        assert_eq!(v5.len(), DIBV5_HEADER_SIZE + 8);
        assert_eq!(read_u32_le(&v5, 0), 124); // bV5Size
        assert_eq!(read_i32_le(&v5, 4), 2); // bV5Width
        assert_eq!(read_i32_le(&v5, 8), 1); // bV5Height
        assert_eq!(read_u16_le(&v5, 12), 1); // bV5Planes
        assert_eq!(read_u16_le(&v5, 14), 32); // bV5BitCount
        assert_eq!(read_u32_le(&v5, 16), 3); // BI_BITFIELDS
        assert_eq!(read_u32_le(&v5, 20), 8); // bV5SizeImage
        assert_eq!(read_u32_le(&v5, 40), 0x00FF_0000); // Red mask
        assert_eq!(read_u32_le(&v5, 44), 0x0000_FF00); // Green mask
        assert_eq!(read_u32_le(&v5, 48), 0x0000_00FF); // Blue mask
        assert_eq!(read_u32_le(&v5, 52), 0xFF00_0000); // Alpha mask
        assert_eq!(read_u32_le(&v5, 56), 0x7352_4742); // LCS_sRGB
        assert_eq!(read_u32_le(&v5, 108), 4); // LCS_GM_IMAGES
        assert_eq!(&v5[124..132], &[38, 88, 217, 180, 17, 14, 14, 255]);
    }

    #[test]
    fn png_fast_and_default_roundtrip_preserve_rgba_and_alpha() {
        let (w, h) = (17u32, 13u32);
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[
                    (x * 15) as u8,
                    (y * 19) as u8,
                    ((x + y) * 7) as u8,
                    if (x + y) % 3 == 0 { 120 } else { 255 },
                ]);
            }
        }
        let fast = encode_png_fast(w, h, &rgba).expect("encode_png_fast");
        assert_eq!(parse_png_dimensions(&fast), Some((w, h)));
        let (dw, dh, decoded) = decode_png_rgba(&fast).expect("decode fast png");
        assert_eq!((dw, dh), (w, h));
        assert_eq!(decoded, rgba);

        let balanced = encode_png_rgba(w, h, &rgba).expect("encode_png_rgba");
        let (bw, bh, b_decoded) = decode_png_rgba(&balanced).expect("decode balanced png");
        assert_eq!((bw, bh), (w, h));
        assert_eq!(b_decoded, rgba);
    }

    #[test]
    fn thumbnail_box_downscale_scales_to_360px_preserving_aspect_and_averages_colors() {
        // Landscape 1440x720 -> 360x180
        let (w, h) = (1440u32, 720u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let i = (y * w as usize + x) * 4;
                // Checkerboard of 100 and 200 -> box average must be ~150
                let v = if (x + y) % 2 == 0 { 100 } else { 200 };
                rgba[i] = v;
                rgba[i + 1] = 80;
                rgba[i + 2] = 40;
                rgba[i + 3] = 255;
            }
        }
        let (tw, th, thumb) = make_thumbnail_rgba(w, h, &rgba, 360).expect("thumb landscape");
        assert_eq!((tw, th), (360, 180));
        assert_eq!(thumb.len(), (360 * 180 * 4) as usize);
        assert_eq!(thumb[0], 150);
        assert_eq!(thumb[1], 80);
        assert_eq!(thumb[2], 40);
        assert_eq!(thumb[3], 255);

        // Portrait 360x1080 -> 120x360
        let portrait = vec![200u8; (360 * 1080 * 4) as usize];
        let (pw, ph, _) = make_thumbnail_rgba(360, 1080, &portrait, 360).expect("thumb portrait");
        assert_eq!((pw, ph), (120, 360));

        // Smaller than max_edge -> unchanged dimensions and pixels
        let small = vec![42u8; (120 * 90 * 4) as usize];
        let (sw, sh, s_out) = make_thumbnail_rgba(120, 90, &small, 360).expect("thumb small");
        assert_eq!((sw, sh), (120, 90));
        assert_eq!(s_out, small);

        // PNG encoding of thumbnail works end-to-end
        let png = encode_thumbnail_png(w, h, &rgba, 360).expect("encode_thumbnail_png");
        assert_eq!(parse_png_dimensions(&png), Some((360, 180)));
    }

    #[test]
    fn validation_rejects_bad_dimensions_and_mismatched_buffers() {
        assert!(encode_cf_dib(0, 10, &[]).is_err());
        assert!(encode_cf_dibv5(10, 0, &[]).is_err());
        assert!(encode_png_fast(4, 4, &[0u8; 12]).is_err());
        assert!(make_thumbnail_rgba(4, 4, &[0u8; 64], 0).is_err());
        assert!(decode_png_rgba(b"not a png").is_err());
        assert_eq!(parse_png_dimensions(b"short"), None);
    }

    #[test]
    fn bgra_helpers_match_rgba_encoders() {
        let rgba = vec![10, 20, 30, 255, 40, 50, 60, 200];
        let bgra = rgba_to_bgra(&rgba);
        assert_eq!(bgra_to_rgba(&bgra), rgba);
        assert_eq!(
            encode_cf_dib(2, 1, &rgba).unwrap(),
            cf_dib_from_bgra(2, 1, &bgra).unwrap()
        );
        assert_eq!(
            encode_cf_dibv5(2, 1, &rgba).unwrap(),
            cf_dibv5_from_bgra(2, 1, &bgra).unwrap()
        );
    }
}
