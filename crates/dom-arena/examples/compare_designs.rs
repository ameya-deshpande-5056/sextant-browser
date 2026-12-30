//! Head-to-head comparison benchmark:
//! - Design A: SpiderMonkey wrapper-owned DOM (`sextant-dom-gc`, eager JS wrapper per node)
//! - Design B: Rust-owned arena DOM (`sextant-dom-arena`, lazy JS wrappers)
//!
//! Run with: `cargo run --release -p sextant-dom-arena --example compare_designs`

use std::time::Instant;

use sextant_core::current_rss_bytes;
use sextant_dom_arena::Document;
use sextant_dom_gc::{DomRuntime, eval_i32, init_engine};

fn bench_design_b(count: usize) {
    let rss_before = current_rss_bytes().unwrap_or(0);
    let t0 = Instant::now();
    let mut doc = Document::with_capacity(count + 1);
    let root = doc.create_node("body");
    for _ in 0..count {
        let el = doc.create_node("div");
        doc.append_child(root, el);
    }
    let create_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_after = current_rss_bytes().unwrap_or(0);

    let t1 = Instant::now();
    let (visited, tag_bytes) = doc.stylo_style_dfs(root);
    let traverse_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    drop(doc);
    let teardown_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let rss_delta_kib = rss_after.saturating_sub(rss_before) / 1024;
    let bytes_per_node = rss_after.saturating_sub(rss_before) as f64 / count as f64;
    println!(
        "[Design B Arena | {count:>6} nodes] create={create_ms:.2}ms traverse={traverse_ms:.2}ms ({visited} visited, {tag_bytes}B tags) teardown={teardown_ms:.2}ms rss_delta={rss_delta_kib} KiB (~{bytes_per_node:.1} B/node)"
    );
}

fn bench_design_a(engine: &mozjs::rust::JSEngine, count: usize) {
    let mut rt = DomRuntime::new(engine);
    let rss_before = current_rss_bytes().unwrap_or(0);
    let create_script = format!(
        r#"
        (function() {{
            let root = createNode("body");
            for (let i = 0; i < {count}; i++) {{
                let el = createNode("div");
                appendChild(root, el);
            }}
            globalThis.__benchRoot = root;
            return liveNodes();
        }})();
        "#
    );
    let mut create_ms = 0.0;
    let mut rss_after = 0;
    let mut teardown_ms = 0.0;
    let mut created = 0;
    rt.with_page(|page| {
        let t0 = Instant::now();
        created = eval_i32(page, &create_script).expect("create Design A tree");
        create_ms = t0.elapsed().as_secs_f64() * 1000.0;
        rss_after = current_rss_bytes().unwrap_or(0);
        let t2 = Instant::now();
        let _ = eval_i32(page, "globalThis.__benchRoot = null; gc(); liveNodes();");
        teardown_ms = t2.elapsed().as_secs_f64() * 1000.0;
    });
    let rss_delta_kib = rss_after.saturating_sub(rss_before) / 1024;
    let bytes_per_node = rss_after.saturating_sub(rss_before) as f64 / count as f64;
    println!(
        "[Design A mozjs | {count:>6} nodes] create={create_ms:.2}ms (live={created}) teardown+gc={teardown_ms:.2}ms rss_delta={rss_delta_kib} KiB (~{bytes_per_node:.1} B/node)"
    );
}

fn main() {
    println!("=== Sextant M1 DOM Ownership Comparison (Release Build, Linux RSS) ===");
    for &n in &[10_000usize, 100_000usize] {
        bench_design_b(n);
    }
    let engine = init_engine().expect("SpiderMonkey initialized");
    for &n in &[10_000usize, 100_000usize] {
        bench_design_a(&engine, n);
    }
    drop(engine);
}
