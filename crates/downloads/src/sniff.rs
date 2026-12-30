//! Magic-byte format sniffing for opaque download filenames (modelled on qtIDM's `FileNaming`).
//!
//! Pure safe Rust — zero `unsafe` blocks.

/// Detected file format from leading header bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SniffedFormat {
    /// PNG image.
    Png,
    /// JPEG image.
    Jpeg,
    /// GIF image.
    Gif,
    /// WebP image.
    Webp,
    /// PDF document.
    Pdf,
    /// ZIP archive.
    Zip,
    /// Gzip stream.
    Gzip,
    /// 7-Zip archive.
    SevenZip,
    /// RAR archive.
    Rar,
    /// MP4/ISOBMFF video container.
    Mp4,
    /// Matroska / WebM container.
    MkvOrWebm,
    /// WebAssembly binary module.
    Wasm,
    /// Linux ELF executable/library (flagged as potentially dangerous).
    ElfExecutable,
    /// Windows PE executable (flagged as potentially dangerous).
    PeExecutable,
}

impl SniffedFormat {
    /// Returns the conventional lowercase file extension without leading dot.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Gif => "gif",
            Self::Webp => "webp",
            Self::Pdf => "pdf",
            Self::Zip => "zip",
            Self::Gzip => "gz",
            Self::SevenZip => "7z",
            Self::Rar => "rar",
            Self::Mp4 => "mp4",
            Self::MkvOrWebm => "mkv",
            Self::Wasm => "wasm",
            Self::ElfExecutable => "elf",
            Self::PeExecutable => "exe",
        }
    }

    /// Returns `true` if the sniffed content is a native executable format.
    #[must_use]
    pub const fn is_executable(self) -> bool {
        matches!(self, Self::ElfExecutable | Self::PeExecutable)
    }
}

/// Sniffs a file format from up to the first 64 bytes of a download.
#[must_use]
pub fn sniff_magic_bytes(header: &[u8]) -> Option<SniffedFormat> {
    if header.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(SniffedFormat::Png);
    }
    if header.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(SniffedFormat::Jpeg);
    }
    if header.starts_with(b"GIF87a") || header.starts_with(b"GIF89a") {
        return Some(SniffedFormat::Gif);
    }
    if header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WEBP" {
        return Some(SniffedFormat::Webp);
    }
    if header.starts_with(b"%PDF-") {
        return Some(SniffedFormat::Pdf);
    }
    if header.starts_with(&[0x50, 0x4B, 0x03, 0x04]) {
        return Some(SniffedFormat::Zip);
    }
    if header.starts_with(&[0x1F, 0x8B]) {
        return Some(SniffedFormat::Gzip);
    }
    if header.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return Some(SniffedFormat::SevenZip);
    }
    if header.starts_with(b"Rar!\x1A\x07") {
        return Some(SniffedFormat::Rar);
    }
    if header.len() >= 8 && &header[4..8] == b"ftyp" {
        return Some(SniffedFormat::Mp4);
    }
    if header.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some(SniffedFormat::MkvOrWebm);
    }
    if header.starts_with(&[0x00, b'a', b's', b'm']) {
        return Some(SniffedFormat::Wasm);
    }
    if header.starts_with(&[0x7F, b'E', b'L', b'F']) {
        return Some(SniffedFormat::ElfExecutable);
    }
    if header.starts_with(b"MZ") {
        return Some(SniffedFormat::PeExecutable);
    }
    None
}
