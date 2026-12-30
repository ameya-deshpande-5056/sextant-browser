//! Tests for magic-byte format sniffing in `sextant-downloads`.

use sextant_downloads::sniff::{SniffedFormat, sniff_magic_bytes};

#[test]
fn detects_common_media_archive_and_document_formats() {
    assert_eq!(
        sniff_magic_bytes(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
        Some(SniffedFormat::Png)
    );
    assert_eq!(sniff_magic_bytes(b"%PDF-1.7\n"), Some(SniffedFormat::Pdf));
    assert_eq!(
        sniff_magic_bytes(b"RIFF\x00\x00\x00\x00WEBP"),
        Some(SniffedFormat::Webp)
    );
    assert_eq!(
        sniff_magic_bytes(b"\x00\x00\x00\x18ftypmp42"),
        Some(SniffedFormat::Mp4)
    );
    assert_eq!(
        sniff_magic_bytes(&[0x50, 0x4B, 0x03, 0x04]),
        Some(SniffedFormat::Zip)
    );
    assert_eq!(
        sniff_magic_bytes(b"\0asm\x01\0\0\0"),
        Some(SniffedFormat::Wasm)
    );
    assert_eq!(sniff_magic_bytes(b"plain text"), None);
}

#[test]
fn flags_native_executables() {
    let elf = sniff_magic_bytes(&[0x7F, b'E', b'L', b'F', 2, 1, 1, 0]).expect("elf");
    assert!(elf.is_executable());
    assert_eq!(elf.extension(), "elf");

    let pe = sniff_magic_bytes(b"MZ\x90\x00").expect("pe");
    assert!(pe.is_executable());
    assert_eq!(pe.extension(), "exe");

    assert!(!SniffedFormat::Pdf.is_executable());
}
