//! PLACEHOLDER M0 benchmark harness: IPC framing round-trip and empty-process RSS.
//!
//! These numbers are NOT real browser tab or page-load benchmarks. Real memory-per-tab
//! and rendering/JS benchmarks will be added starting in M2/M4.

use std::hint::black_box;
use std::time::Instant;

use sextant_core::current_rss_bytes;
use sextant_ipc::{decode_frame, encode_frame};

fn main() {
    const ITERATIONS: usize = 100_000;
    let payload = vec![0xA5u8; 256];

    let rss_before = current_rss_bytes();
    let start = Instant::now();
    let mut checksum = 0usize;
    for i in 0..ITERATIONS {
        let slice = black_box(&payload[..(i % payload.len()) + 1]);
        let frame = encode_frame(slice).expect("encode valid frame");
        let (_header, decoded, rest) = decode_frame(black_box(&frame)).expect("decode valid frame");
        debug_assert!(rest.is_empty());
        checksum = checksum.wrapping_add(black_box(decoded.len()));
    }
    let elapsed = start.elapsed();
    let rss_after = current_rss_bytes();

    let ops_per_sec = ITERATIONS as f64 / elapsed.as_secs_f64();
    println!("=== sextant-browser M0 PLACEHOLDER benchmark (harness only) ===");
    println!(
        "IPC round-trip (1..=256 B payload): {ITERATIONS} ops in {elapsed:?} ({ops_per_sec:.0} ops/s)"
    );
    println!("Checksum: {checksum}");
    match (rss_before, rss_after) {
        (Some(before), Some(after)) => {
            println!("RSS before: {} KiB", before / 1024);
            println!("RSS after:  {} KiB", after / 1024);
        }
        _ => println!("RSS: unavailable on this platform"),
    }
}
