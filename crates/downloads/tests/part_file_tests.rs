//! Tests for safe `.part` file writing, bounds checking, traversal rejection, and atomic promotion.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use sextant_downloads::part_file::{PartFile, PartFileError, validate_file_name};

fn temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sextant-dl-{label}-{nanos}"));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn rejects_path_traversal_and_unsafe_filenames() {
    for bad in ["", ".", "..", "../evil", "a/b", "a\\b", "foo\0bar", "x..y"] {
        assert!(
            matches!(
                validate_file_name(bad),
                Err(PartFileError::InvalidFileName(_))
            ),
            "expected {bad:?} to be rejected"
        );
    }
    assert!(validate_file_name("archive.tar.gz").is_ok());
}

#[test]
fn writes_out_of_order_segments_verifies_and_promotes_atomically() {
    let dir = temp_dir("promote");
    let mut part = PartFile::create(&dir, "file.bin", Some(10)).expect("create part");
    // Write segment 2 before segment 1 to simulate parallel segmented downloads.
    part.write_at(5, b"world").expect("write seg 2");
    part.write_at(0, b"hello").expect("write seg 1");

    // Out-of-bounds write must be refused.
    assert!(matches!(
        part.write_at(9, b"xx"),
        Err(PartFileError::OutOfBounds { .. })
    ));

    let part_path = part.part_path().to_path_buf();
    let final_path = part.verify_and_promote().expect("promote");
    assert!(!part_path.exists());
    assert_eq!(fs::read(&final_path).expect("read final"), b"helloworld");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn refuses_to_promote_incomplete_part_file() {
    let dir = temp_dir("incomplete");
    let mut part = PartFile::create(&dir, "partial.bin", Some(10)).expect("create part");
    part.write_at(0, b"1234").expect("write short");
    let part_path = part.part_path().to_path_buf();
    assert!(matches!(
        part.verify_and_promote(),
        Err(PartFileError::SizeMismatch {
            actual: 4,
            expected: 10
        })
    ));
    assert!(part_path.exists());
    assert!(!dir.join("partial.bin").exists());
    let _ = fs::remove_dir_all(&dir);
}
