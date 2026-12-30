//! Head-to-head comparison benchmark at **0%, 10%, and 100% wrapped nodes**:
//! - Design A: SpiderMonkey wrapper-owned DOM (`sextant-dom-gc`, always 100% wrapped)
//! - Design B: Rust-owned arena DOM (`sextant-dom-arena`, lazy wrappers at 0%, 10%, 100%)
//!
//! Run with: `cargo run --release -p sextant-dom-arena --example compare_designs`

use std::time::Instant;

use sextant_core::current_rss_bytes;
use sextant_dom_arena::Document;
use sextant_dom_gc::{DomRuntime, eval_i32, init_engine};

fn bench_design_b_wrapped(count: usize, wrap_pct: usize) {
    let rss_before = current_rss_bytes().unwrap_or(0);
    let t0 = Instant::now();
    let mut doc = Document::with_capacity(count + 1);
    let root = doc.create_node("body");
    let stride = match wrap_pct {
        0 => usize::MAX,
        100 => 1,
        p => 100 / p,
    };
    for i in 0..count {
        let el = doc.create_node("div");
        doc.append_child(root, el);
        if wrap_pct == 100 || (wrap_pct > 0 && i % stride == 0) {
            let _ = doc.ensure_wrapper(el);
        }
    }
    let create_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_after = current_rss_bytes().unwrap_or(0);
    let wrapped = doc.wrapper_count();

    let t1 = Instant::now();
    let (visited, tag_bytes) = doc.stylo_style_dfs(root);
    let traverse_ms = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = Instant::now();
    drop(doc);
    let teardown_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let rss_delta_kib = rss_after.saturating_sub(rss_before) / 1024;
    let bytes_per_node = rss_after.saturating_sub(rss_before) as f64 / count as f64;
    println!(
        "[Design B Arena | {count:>6} nodes | {wrap_pct:>3}% wrapped ({wrapped:>6})] create={create_ms:.2}ms traverse={traverse_ms:.2}ms ({visited}v/{tag_bytes}B) teardown={teardown_ms:.2}ms rss_delta={rss_delta_kib:>6} KiB (~{bytes_per_node:.1} B/node)"
    );
}

fn bench_design_b_qjs_wrapped(count: usize, wrap_pct: usize) {
    let rt = rquickjs::Runtime::new().expect("QuickJS runtime");
    let ctx = rquickjs::Context::full(&rt).expect("QuickJS context");
    let rss_before = current_rss_bytes().unwrap_or(0);
    let t0 = Instant::now();
    let mut doc = Document::with_capacity(count + 1);
    let root = doc.create_node("body");
    let stride = match wrap_pct {
        0 => usize::MAX,
        100 => 1,
        p => 100 / p,
    };
    let mut wrapped = 0usize;
    ctx.with(|c| {
        let arr = rquickjs::Array::new(c.clone()).expect("array");
        for i in 0..count {
            let el = doc.create_node("div");
            doc.append_child(root, el);
            if wrap_pct == 100 || (wrap_pct > 0 && i % stride == 0) {
                let obj = rquickjs::Object::new(c.clone()).expect("obj");
                obj.set("idx", el.index).expect("idx");
                obj.set("gen", el.generation).expect("gen");
                arr.set(wrapped, obj).expect("push");
                wrapped += 1;
            }
        }
        c.globals().set("__w", arr).expect("root array");
    });
    let create_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_after = current_rss_bytes().unwrap_or(0);

    let t2 = Instant::now();
    ctx.with(|c| {
        c.eval::<(), _>("globalThis.__w = null;").expect("drop");
    });
    rt.run_gc();
    drop(doc);
    let teardown_ms = t2.elapsed().as_secs_f64() * 1000.0;

    let rss_delta_kib = rss_after.saturating_sub(rss_before) / 1024;
    let bytes_per_node = rss_after.saturating_sub(rss_before) as f64 / count as f64;
    println!(
        "[Design B + QJS | {count:>6} nodes | {wrap_pct:>3}% wrapped ({wrapped:>6})] create={create_ms:.2}ms teardown+gc={teardown_ms:.2}ms rss_delta={rss_delta_kib:>6} KiB (~{bytes_per_node:.1} B/node)"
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
        "[Design A mozjs | {count:>6} nodes | 100% wrapped ({created:>6})] create={create_ms:.2}ms teardown+gc={teardown_ms:.2}ms rss_delta={rss_delta_kib:>6} KiB (~{bytes_per_node:.1} B/node)"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 4 {
        let mode = args[1].as_str();
        let n: usize = args[2].parse().expect("node count");
        let pct: usize = args[3].parse().expect("wrap pct");
        match mode {
            "arena" => bench_design_b_wrapped(n, pct),
            "qjs" => bench_design_b_qjs_wrapped(n, pct),
            "mozjs" => {
                let engine = init_engine().expect("SpiderMonkey initialized");
                bench_design_a(&engine, n);
                drop(engine);
            }
            other => panic!("unknown mode: {other}"),
        }
        return;
    }

    println!(
        "=== Sextant M1 DOM Memory Comparison: 0%, 10%, 100% Wrapped (Fresh Process Each, Release, Linux RSS) ==="
    );
    let exe = std::env::current_exe().expect("current exe");
    for &n in &[10_000usize, 100_000usize] {
        for &pct in &[0usize, 10usize, 100usize] {
            let status = std::process::Command::new(&exe)
                .args(["arena", &n.to_string(), &pct.to_string()])
                .status()
                .expect("run arena case");
            assert!(status.success());
        }
        for &pct in &[0usize, 10usize, 100usize] {
            let status = std::process::Command::new(&exe)
                .args(["qjs", &n.to_string(), &pct.to_string()])
                .status()
                .expect("run qjs case");
            assert!(status.success());
        }
        let status = std::process::Command::new(&exe)
            .args(["mozjs", &n.to_string(), "100"])
            .status()
            .expect("run mozjs case");
        assert!(status.success());
    }
}
