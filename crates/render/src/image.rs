//! Safe raster image decoding for `<img>` (`data:image/png;base64,...` and bounded local PNGs).
//!
//! Uses `vello_cpu::Pixmap::from_png` (reusing the existing `png` dependency — zero new crates).
//! Validates PNG IHDR dimensions **before** decoding to defend against decompression bombs.
//! Pure safe Rust — zero `unsafe` blocks.

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use vello_cpu::Pixmap;

/// Maximum allowed encoded image payload size (4 MiB).
pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum allowed decoded PNG width or height in pixels.
pub const MAX_IMAGE_DIM: u32 = 4096;
/// Maximum allowed decoded PNG total pixel count (16 megapixels).
pub const MAX_IMAGE_PIXELS: u64 = 4096 * 4096;
/// Maximum allowed aggregate decoded image pixels across a single document (64 megapixels).
pub const MAX_DOC_IMAGE_PIXELS: u64 = 64 * 1024 * 1024;

/// Decodes an `<img>` `src` attribute into a premultiplied RGBA8 [`Pixmap`].
///
/// - Supports `data:image/png;base64,<payload>` unconditionally (bounded to [`MAX_IMAGE_BYTES`]).
/// - When `base_dir` is `Some`, supports relative local PNG paths **strictly inside
///   `base_dir`** (canonicalized prefix check prevents `../` and symlink traversal).
/// - Returns `None` on unsupported schemes, malformed inputs, oversized payloads, or
///   excessive PNG dimensions.
#[must_use]
pub fn decode_image_src(src: &str, base_dir: Option<&Path>) -> Option<Arc<Pixmap>> {
    let trimmed = src.trim();
    if trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("data:") {
        let rest = &trimmed[5..];
        let (meta, payload) = rest.split_once(',')?;
        let lower_meta = meta.to_ascii_lowercase();
        let mut parts = lower_meta.split(';');
        let is_png = parts.next().map(str::trim) == Some("image/png");
        let is_b64 = parts.any(|p| p.trim() == "base64");
        if !is_png || !is_b64 {
            return None;
        }
        let bytes = decode_base64_bounded(payload, MAX_IMAGE_BYTES)?;
        return decode_png_bytes(&bytes);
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
    decode_png_bytes(&bytes)
}

/// Validates PNG signature and IHDR width/height/pixel count before invoking `Pixmap::from_png`.
fn validate_png_ihdr(bytes: &[u8]) -> bool {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    // 8-byte signature + 4-byte length + 4-byte "IHDR" + 4-byte width + 4-byte height = 24 bytes.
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

/// Decodes PNG bytes into a premultiplied RGBA8 [`Pixmap`] after size and dimension checks.
#[must_use]
pub fn decode_png_bytes(bytes: &[u8]) -> Option<Arc<Pixmap>> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES || !validate_png_ihdr(bytes) {
        return None;
    }
    Pixmap::from_png(Cursor::new(bytes)).ok().map(Arc::new)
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
}
