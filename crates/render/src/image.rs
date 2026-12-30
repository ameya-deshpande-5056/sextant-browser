//! Safe raster & vector image decoding for `<img>` (`PNG`, `JPEG`, `WebP`, and `SVG`).
//!
//! Uses `image` (`default-features = false`, `png` + `jpeg` + `webp`, `MIT OR Apache-2.0`) and
//! `resvg` (`default-features = false`, `Apache-2.0 OR MIT`) with strict dimension and allocation
//! limits to defend against decompression bombs and external resource loading.
//! Pure safe Rust — zero `unsafe` blocks.

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use image::{ImageFormat, ImageReader, Limits};
use vello_cpu::peniko::ImageAlphaType;
use vello_cpu::{PixelMetadata, Pixmap};

/// Maximum allowed encoded image payload size (4 MiB).
pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum allowed decoded image width or height in pixels.
pub const MAX_IMAGE_DIM: u32 = 4096;
/// Maximum allowed decoded image total pixel count (16 megapixels).
pub const MAX_IMAGE_PIXELS: u64 = 4096 * 4096;
/// Maximum allowed aggregate decoded image pixels across a single document (64 megapixels).
pub const MAX_DOC_IMAGE_PIXELS: u64 = 64 * 1024 * 1024;

/// Decodes an `<img>` `src` attribute into a premultiplied RGBA8 [`Pixmap`].
///
/// - Supports `data:image/{png,jpeg,jpg,webp,svg+xml};base64,<payload>` unconditionally (bounded
///   to [`MAX_IMAGE_BYTES`]).
/// - When `base_dir` is `Some`, supports relative local image paths **strictly inside
///   `base_dir`** (canonicalized prefix check prevents `../` and symlink traversal).
/// - Returns `None` on unsupported schemes, malformed inputs, oversized payloads, or
///   excessive dimensions.
#[must_use]
pub fn decode_image_src(src: &str, base_dir: Option<&Path>) -> Option<Arc<Pixmap>> {
    let trimmed = src.trim();
    if trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("data:") {
        let rest = &trimmed[5..];
        let (meta, payload) = rest.split_once(',')?;
        let lower_meta = meta.to_ascii_lowercase();
        let mut parts = lower_meta.split(';');
        let mime = parts.next().map(str::trim);
        let is_b64 = parts.any(|p| p.trim() == "base64");
        if !is_b64 {
            return None;
        }
        let bytes = decode_base64_bounded(payload, MAX_IMAGE_BYTES)?;
        if mime == Some("image/svg+xml") {
            return decode_svg_bytes(&bytes);
        }
        let format = match mime {
            Some("image/png") => ImageFormat::Png,
            Some("image/jpeg" | "image/jpg") => ImageFormat::Jpeg,
            Some("image/webp") => ImageFormat::WebP,
            _ => return None,
        };
        return decode_image_bytes_with_format(&bytes, Some(format));
    }
    let root = base_dir?;
    // Refuse absolute paths, URL schemes, and parent traversal.
    if trimmed.is_empty() || trimmed.contains("://") || trimmed.starts_with('/') {
        return None;
    }
    let rel = Path::new(trimmed);
    if rel.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        )
    }) {
        return None;
    }
    let canon_root = root.canonicalize().ok()?;
    let canon_file = root.join(rel).canonicalize().ok()?;
    if !canon_file.starts_with(&canon_root) {
        return None;
    }
    let meta = std::fs::metadata(&canon_file).ok()?;
    if !meta.is_file() || meta.len() > MAX_IMAGE_BYTES as u64 {
        return None;
    }
    let bytes = std::fs::read(&canon_file).ok()?;
    let is_svg_ext = canon_file
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    if is_svg_ext {
        return decode_svg_bytes(&bytes);
    }
    decode_image_bytes_with_format(&bytes, None)
}

/// Validates PNG signature and IHDR width/height/pixel count before decoding.
fn validate_png_ihdr(bytes: &[u8]) -> bool {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || &bytes[..8] != PNG_SIG || &bytes[12..16] != b"IHDR" {
        return false;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return false;
    }
    u64::from(width).saturating_mul(u64::from(height)) <= MAX_IMAGE_PIXELS
}

/// Converts a decoded straight-alpha [`image::RgbaImage`] into a premultiplied [`Pixmap`].
///
/// `Pixmap::from_parts` with `ImageAlphaType::Alpha` premultiplies RGB channels in place.
fn rgba_image_to_pixmap(rgba: image::RgbaImage) -> Option<Arc<Pixmap>> {
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
        return None;
    }
    if u64::from(w).saturating_mul(u64::from(h)) > MAX_IMAGE_PIXELS {
        return None;
    }
    let w_u16 = u16::try_from(w).ok()?;
    let h_u16 = u16::try_from(h).ok()?;
    let expected = usize::from(w_u16)
        .checked_mul(usize::from(h_u16))?
        .checked_mul(4)?;
    let raw = rgba.into_raw();
    if raw.len() != expected {
        return None;
    }
    // `Pixmap::from_parts` asserts `capacity % 4 == 0`; shrink to exact `len` only if needed.
    let raw = if raw.capacity().is_multiple_of(4) {
        raw
    } else {
        raw.into_boxed_slice().into_vec()
    };
    let metadata = PixelMetadata {
        alpha_type: ImageAlphaType::Alpha,
        may_have_transparency: true,
    };
    Some(Arc::new(Pixmap::from_parts(raw, w_u16, h_u16, metadata)))
}

/// Decodes PNG bytes into a premultiplied RGBA8 [`Pixmap`] after size and dimension checks.
#[must_use]
pub fn decode_png_bytes(bytes: &[u8]) -> Option<Arc<Pixmap>> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES || !validate_png_ihdr(bytes) {
        return None;
    }
    Pixmap::from_png(Cursor::new(bytes)).ok().map(Arc::new)
}

/// Rasterizes SVG bytes into a premultiplied RGBA8 [`Pixmap`] with strict dimension limits
/// and `resources_dir = None` (disables external file/URL resolution inside SVGs).
#[must_use]
pub fn decode_svg_bytes(bytes: &[u8]) -> Option<Arc<Pixmap>> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let opts = resvg::usvg::Options {
        resources_dir: None,
        ..resvg::usvg::Options::default()
    };
    let tree = resvg::usvg::Tree::from_data(bytes, &opts).ok()?;
    let size = tree.size();
    let w_f = size.width();
    let h_f = size.height();
    if !w_f.is_finite() || !h_f.is_finite() || w_f <= 0.0 || h_f <= 0.0 {
        return None;
    }
    let w = w_f.ceil() as u32;
    let h = h_f.ceil() as u32;
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
        return None;
    }
    if u64::from(w).saturating_mul(u64::from(h)) > MAX_IMAGE_PIXELS {
        return None;
    }
    let w_u16 = u16::try_from(w).ok()?;
    let h_u16 = u16::try_from(h).ok()?;
    let mut tiny = resvg::tiny_skia::Pixmap::new(w, h)?;
    let sx = w as f32 / w_f;
    let sy = h as f32 / h_f;
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut tiny.as_mut());
    let raw = tiny.take();
    let expected = usize::from(w_u16)
        .checked_mul(usize::from(h_u16))?
        .checked_mul(4)?;
    if raw.len() != expected {
        return None;
    }
    let raw = if raw.capacity().is_multiple_of(4) {
        raw
    } else {
        raw.into_boxed_slice().into_vec()
    };
    let metadata = PixelMetadata {
        alpha_type: ImageAlphaType::AlphaPremultiplied,
        may_have_transparency: true,
    };
    Some(Arc::new(Pixmap::from_parts(raw, w_u16, h_u16, metadata)))
}

/// Decodes PNG, JPEG, or WebP bytes with strict dimension and allocation limits.
#[must_use]
pub fn decode_image_bytes_with_format(
    bytes: &[u8],
    explicit_format: Option<ImageFormat>,
) -> Option<Arc<Pixmap>> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let format = explicit_format.or_else(|| image::guess_format(bytes).ok())?;
    if format == ImageFormat::Png {
        return decode_png_bytes(bytes);
    }
    if !matches!(format, ImageFormat::Jpeg | ImageFormat::WebP) {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIM);
    limits.max_image_height = Some(MAX_IMAGE_DIM);
    limits.max_alloc = Some(MAX_IMAGE_PIXELS.saturating_mul(4));
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    rgba_image_to_pixmap(decoded.into_rgba8())
}

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Strict bounded base64 decoder ignoring ASCII whitespace and rejecting non-final padding.
#[must_use]
pub fn decode_base64_bounded(input: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let max_encoded = (max_bytes / 3).saturating_add(2).saturating_mul(4);
    let mut cleaned = Vec::with_capacity(input.len().min(max_encoded));
    for &b in input.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        cleaned.push(b);
        if cleaned.len() > max_encoded {
            return None;
        }
    }
    if cleaned.is_empty() || !cleaned.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity((cleaned.len() / 4).saturating_mul(3).min(max_bytes));
    let mut saw_padding = false;
    for chunk in cleaned.chunks_exact(4) {
        if saw_padding {
            return None;
        }
        let a = b64_val(chunk[0])?;
        let b = b64_val(chunk[1])?;
        let c = if chunk[2] == b'=' {
            saw_padding = true;
            None
        } else {
            Some(b64_val(chunk[2])?)
        };
        let d = if chunk[3] == b'=' {
            saw_padding = true;
            None
        } else {
            Some(b64_val(chunk[3])?)
        };
        out.push((a << 2) | (b >> 4));
        if let Some(c_val) = c {
            out.push(((b & 0x0f) << 4) | (c_val >> 2));
            if let Some(d_val) = d {
                out.push(((c_val & 0x03) << 6) | d_val);
            }
        } else if d.is_some() {
            return None;
        }
        if out.len() > max_bytes {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64_encode(input: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in input.chunks(3) {
            let b0 = chunk[0];
            let b1 = *chunk.get(1).unwrap_or(&0);
            let b2 = *chunk.get(2).unwrap_or(&0);
            out.push(TABLE[(b0 >> 2) as usize] as char);
            out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(b2 & 0x3f) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    #[test]
    fn rejects_invalid_and_traversal_inputs() {
        assert!(decode_base64_bounded("!!!", 64).is_none());
        assert!(decode_base64_bounded("a=b=", 64).is_none());
        assert!(decode_base64_bounded("AA==AAAA", 64).is_none());
        assert!(decode_image_src("data:image/png;base64,AAAA", None).is_none());
        assert!(decode_image_src("data:image/pngfoo;base64,aGVsbG8=", None).is_none());
        assert!(decode_image_src("data:text/plain;base64,aGVsbG8=", None).is_none());
        // Craft a minimal PNG signature + IHDR claiming 65535×65535 dimensions (decompression bomb).
        let mut bomb = Vec::with_capacity(24);
        bomb.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        bomb.extend_from_slice(&13u32.to_be_bytes());
        bomb.extend_from_slice(b"IHDR");
        bomb.extend_from_slice(&65535u32.to_be_bytes());
        bomb.extend_from_slice(&65535u32.to_be_bytes());
        assert!(decode_png_bytes(&bomb).is_none());

        let tmp = std::env::temp_dir();
        assert!(decode_image_src("../etc/passwd", Some(&tmp)).is_none());
        assert!(decode_image_src("/etc/passwd", Some(&tmp)).is_none());
        assert!(decode_image_src("https://example.com/a.png", Some(&tmp)).is_none());
    }

    #[test]
    fn loads_valid_local_png_inside_base_dir() {
        let dir = std::env::temp_dir().join(format!("sextant_img_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        let file = dir.join("tiny.png");
        let png = Pixmap::new(2, 3).into_png().expect("encode 2x3 png");
        std::fs::write(&file, &png).expect("write temp png");

        let loaded = decode_image_src("tiny.png", Some(&dir)).expect("load local png");
        assert_eq!((loaded.width(), loaded.height()), (2, 3));
        assert!(decode_image_src("subdir/../../etc/passwd", Some(&dir)).is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes_jpeg_and_webp_data_uris() {
        let rgb = image::RgbImage::from_pixel(4, 3, image::Rgb([220, 40, 20]));
        let mut jpeg_bytes = Vec::new();
        rgb.write_to(&mut Cursor::new(&mut jpeg_bytes), ImageFormat::Jpeg)
            .expect("encode jpeg");
        let jpeg_uri = format!("data:image/jpeg;base64,{}", b64_encode(&jpeg_bytes));
        let jpeg_pm = decode_image_src(&jpeg_uri, None).expect("decode jpeg data URI");
        assert_eq!((jpeg_pm.width(), jpeg_pm.height()), (4, 3));

        let rgba = image::RgbaImage::from_pixel(3, 5, image::Rgba([20, 180, 60, 255]));
        let mut webp_bytes = Vec::new();
        rgba.write_to(&mut Cursor::new(&mut webp_bytes), ImageFormat::WebP)
            .expect("encode webp");
        let webp_uri = format!("data:image/webp;base64,{}", b64_encode(&webp_bytes));
        let webp_pm = decode_image_src(&webp_uri, None).expect("decode webp data URI");
        assert_eq!((webp_pm.width(), webp_pm.height()), (3, 5));
    }

    #[test]
    fn jpeg_and_webp_img_tags_rasterize_pixels() {
        let rgb = image::RgbImage::from_pixel(2, 2, image::Rgb([220, 40, 20]));
        let mut jpeg_bytes = Vec::new();
        rgb.write_to(&mut Cursor::new(&mut jpeg_bytes), ImageFormat::Jpeg)
            .expect("encode jpeg");
        let jpeg_uri = format!("data:image/jpeg;base64,{}", b64_encode(&jpeg_bytes));

        let rgba = image::RgbaImage::from_pixel(2, 2, image::Rgba([20, 180, 60, 255]));
        let mut webp_bytes = Vec::new();
        rgba.write_to(&mut Cursor::new(&mut webp_bytes), ImageFormat::WebP)
            .expect("encode webp");
        let webp_uri = format!("data:image/webp;base64,{}", b64_encode(&webp_bytes));

        let html = format!(
            r#"<!doctype html>
<style>
  body {{ margin: 0; background: white; }}
  img {{ display: block; width: 20px; height: 20px; }}
</style>
<body><img src="{jpeg_uri}"><img src="{webp_uri}"></body>"#
        );
        let mut text = crate::TextEngine::new();
        let pm = crate::render_html_to_pixmap(&html, 40, 50, &mut text);
        let data = pm.data_as_u8_slice();
        let px = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * 40 + x) * 4;
            [data[i], data[i + 1], data[i + 2], data[i + 3]]
        };

        let j = px(10, 10);
        assert!(
            j[0] > 180 && j[1] < 80 && j[2] < 60 && j[3] == 255,
            "expected reddish JPEG pixel, got {j:?}"
        );
        let w = px(10, 30);
        assert!(
            w[0] < 60 && w[1] > 140 && w[2] < 100 && w[3] == 255,
            "expected greenish WebP pixel, got {w:?}"
        );
        assert_eq!(px(30, 10), [255, 255, 255, 255]);
    }

    #[test]
    fn svg_img_tag_rasterizes_and_rejects_oversized_dimensions() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="20" height="20" fill="#00aa00"/></svg>"##;
        let svg_uri = format!("data:image/svg+xml;base64,{}", b64_encode(svg.as_bytes()));
        let html = format!(
            r#"<!doctype html>
<style>
  body {{ margin: 0; background: white; }}
  img {{ display: block; width: 30px; height: 30px; }}
</style>
<body><img src="{svg_uri}"></body>"#
        );
        let mut text = crate::TextEngine::new();
        let pm = crate::render_html_to_pixmap(&html, 50, 50, &mut text);
        let data = pm.data_as_u8_slice();
        let px = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * 50 + x) * 4;
            [data[i], data[i + 1], data[i + 2], data[i + 3]]
        };
        assert_eq!(px(15, 15), [0, 170, 0, 255]);
        assert_eq!(px(40, 40), [255, 255, 255, 255]);

        let huge = r#"<svg xmlns="http://www.w3.org/2000/svg" width="9999" height="9999"></svg>"#;
        assert!(decode_svg_bytes(huge.as_bytes()).is_none());
    }
}
