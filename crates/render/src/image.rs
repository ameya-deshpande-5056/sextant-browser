//! Safe raster image decoding for `<img>` (`data:image/png;base64,...` and bounded local PNGs).
//!
//! Uses `vello_cpu::Pixmap::from_png` (reusing the existing `png` dependency — zero new crates).
//! Pure safe Rust — zero `unsafe` blocks.

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use vello_cpu::Pixmap;

/// Maximum allowed encoded image payload size (4 MiB).
pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;

/// Decodes an `<img>` `src` attribute into a premultiplied RGBA8 [`Pixmap`].
///
/// - Supports `data:image/png;base64,<payload>` unconditionally (bounded to [`MAX_IMAGE_BYTES`]).
/// - When `base_dir` is `Some`, supports relative local `.png` paths **strictly inside
///   `base_dir`** (canonicalized prefix check prevents `../` path traversal).
/// - Returns `None` on unsupported schemes, malformed inputs, or oversized payloads.
#[must_use]
pub fn decode_image_src(src: &str, base_dir: Option<&Path>) -> Option<Arc<Pixmap>> {
    let trimmed = src.trim();
    if let Some(rest) = trimmed.strip_prefix("data:") {
        let (meta, payload) = rest.split_once(',')?;
        let lower_meta = meta.to_ascii_lowercase();
        let is_png = lower_meta.starts_with("image/png");
        let is_b64 = lower_meta.split(';').any(|p| p.trim() == "base64");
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
            std::path::Component::ParentDir | std::path::Component::RootDir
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

/// Decodes PNG bytes into a premultiplied RGBA8 [`Pixmap`].
#[must_use]
pub fn decode_png_bytes(bytes: &[u8]) -> Option<Arc<Pixmap>> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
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

/// Strict bounded base64 decoder ignoring ASCII whitespace.
#[must_use]
pub fn decode_base64_bounded(input: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let mut cleaned = Vec::with_capacity(input.len().min(max_bytes.saturating_mul(2)));
    for &b in input.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        cleaned.push(b);
        // Quick upper bound on encoded length.
        if cleaned.len() > (max_bytes / 3 + 2).saturating_mul(4) {
            return None;
        }
    }
    if cleaned.is_empty() || !cleaned.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(cleaned.len() / 4 * 3);
    for chunk in cleaned.chunks_exact(4) {
        let a = b64_val(chunk[0])?;
        let b = b64_val(chunk[1])?;
        let c = if chunk[2] == b'=' {
            None
        } else {
            Some(b64_val(chunk[2])?)
        };
        let d = if chunk[3] == b'=' {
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
        assert!(decode_image_src("data:image/png;base64,AAAA", None).is_none());
        assert!(decode_image_src("data:text/plain;base64,aGVsbG8=", None).is_none());
        let tmp = std::env::temp_dir();
        assert!(decode_image_src("../etc/passwd", Some(&tmp)).is_none());
        assert!(decode_image_src("/etc/passwd", Some(&tmp)).is_none());
        assert!(decode_image_src("https://example.com/a.png", Some(&tmp)).is_none());
    }
}
