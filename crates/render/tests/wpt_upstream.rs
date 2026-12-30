//! Harness for a pinned subset of real upstream Web Platform Tests (WPT) reftests.
//!
//! The subset and originating WPT commit are recorded in
//! `tests/wpt_upstream/manifest.tsv` and `tests/wpt_upstream/PINNED_COMMIT`.
//! The harness reports honest pass / fail / skip counts. M2 is still partial, so
//! failing upstream cases are reported but do not abort the run.

use std::fs;
use std::path::{Path, PathBuf};

use sextant_render::{TextEngine, render_html_to_pixmap};

const VIEWPORT_W: u16 = 800;
const VIEWPORT_H: u16 = 600;
/// Pixels may differ by up to this channel delta and still count as equal.
const CHANNEL_TOLERANCE: u8 = 16;
/// Fraction of allowed differing pixels (mirrors a small WPT fuzzy allowance).
const MAX_DIFF_FRACTION: f64 = 0.005;

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("wpt_upstream")
}

fn load_fixture(path: &Path) -> String {
    let raw = fs::read_to_string(path).expect("read fixture");
    if path.extension().and_then(|e| e.to_str()) == Some("xht") {
        // XHTML allows `<![CDATA[ ... ]]>` inside `<style>`, which `html5ever` parses as HTML.
        raw.replace("<![CDATA[", "").replace("]]>", "")
    } else {
        raw
    }
}

fn render_html(html: &str) -> (Vec<u8>, u16, u16) {
    let mut text = TextEngine::new();
    let pixmap = render_html_to_pixmap(html, VIEWPORT_W, VIEWPORT_H, &mut text);
    (pixmap.data_as_u8_slice().to_vec(), VIEWPORT_W, VIEWPORT_H)
}

fn compare_pixels(a: &[u8], b: &[u8]) -> (usize, usize) {
    let total = a.len() / 4;
    let mut differing = 0usize;
    let mut max_channel_diff = 0u8;
    for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        let mut diff = 0u8;
        for i in 0..4 {
            diff = diff.max(pa[i].abs_diff(pb[i]));
        }
        max_channel_diff = max_channel_diff.max(diff);
        if diff > CHANNEL_TOLERANCE {
            differing += 1;
        }
    }
    (differing, total.max(1))
}

#[test]
fn upstream_wpt_reftests_report_pass_fail_skip() {
    let root = fixture_root();
    let pinned = fs::read_to_string(root.join("PINNED_COMMIT")).expect("read PINNED_COMMIT");
    assert_eq!(
        pinned.trim(),
        "542a238f92a317d1c6bb0e4a172f8d75904b3435",
        "WPT subset must stay pinned"
    );
    let manifest = fs::read_to_string(root.join("manifest.tsv")).expect("read manifest");

    let mut pass = 0usize;
    let mut fail = 0usize;
    let mut skip = 0usize;
    for line in manifest.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut cols = line.split('\t');
        let kind = cols.next().expect("kind");
        let test_rel = cols.next().expect("test path");
        let ref_rel = cols.next().expect("ref path");
        let reason = cols.next().unwrap_or("");
        if kind == "skip" {
            skip += 1;
            println!("wpt-upstream SKIP {test_rel}: {reason}");
            continue;
        }
        let test_html = load_fixture(&root.join(test_rel));
        let ref_html = load_fixture(&root.join(ref_rel));
        let (test_px, _, _) = render_html(&test_html);
        let (ref_px, _, _) = render_html(&ref_html);
        let (differing, total) = compare_pixels(&test_px, &ref_px);
        let ratio = differing as f64 / total as f64;
        if ratio <= MAX_DIFF_FRACTION {
            pass += 1;
            println!("wpt-upstream PASS {test_rel} (diff {differing}/{total})");
        } else {
            fail += 1;
            println!(
                "wpt-upstream FAIL {test_rel} (diff {differing}/{total}, {:.3}%)",
                ratio * 100.0
            );
        }
    }
    println!(
        "wpt_upstream: pass={pass} fail={fail} skip={skip} total={}",
        pass + fail + skip
    );
    assert!(pass + fail + skip > 0, "manifest must contain tests");
    assert!(pass + fail > 0, "must run at least one upstream reftest");
}
