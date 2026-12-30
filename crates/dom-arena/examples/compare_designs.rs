//! Head-to-head comparison benchmark (Fresh Process Each, Release, Linux RSS):
//! - Design B Arena with **real SpiderMonkey wrappers** at 0%, 10%, 100% wrapped
//! - Design B Arena with **QuickJS wrappers** at 0%, 10%, 100% wrapped
//! - Design A (`sextant-dom-gc`, eager `mozjs` wrapper-owned) at 100% wrapped
//! - Large-tree detached-subtree reclamation benchmark (10k & 100k nodes) to rule out O(N^2)

use std::collections::HashMap;
use std::ptr::{self, NonNull};
use std::time::Instant;

use mozjs::jsapi::{Heap, JSObject, OnNewGlobalHookOption};
use mozjs::realm::AutoRealm;
use mozjs::rooted;
use mozjs::rust::wrappers2::{JS_NewGlobalObject, JS_NewPlainObject};
use mozjs::rust::{RealmOptions, Runtime, SIMPLE_GLOBAL_CLASS};
use sextant_core::current_rss_bytes;
use sextant_dom_arena::{Document, NodeId};
use sextant_dom_gc::{DomRuntime, eval_i32, init_engine};

fn bench_design_b_mozjs_wrapped(count: usize, wrap_pct: usize) {
    let engine = init_engine().expect("SpiderMonkey initialized");
    let mut rt = Runtime::new(engine.handle());
    let (create_ms, traverse_ms, teardown_ms, visited, wrapped, rss_before, rss_after) = {
        let cx = rt.cx();
        let options = RealmOptions::default();
        rooted!(&in(cx) let global = unsafe {
            // SAFETY: Valid `cx` and standard `SIMPLE_GLOBAL_CLASS`.
            JS_NewGlobalObject(
                cx,
                &SIMPLE_GLOBAL_CLASS,
                ptr::null_mut(),
                OnNewGlobalHookOption::FireOnNewGlobalHook,
                &*options,
            )
        });
        let global_nn = NonNull::new(global.get()).expect("global");
        let mut realm = AutoRealm::new(cx, global_nn);
        let rcx = &mut *realm;

        let rss_before = current_rss_bytes().unwrap_or(0);
        let t0 = Instant::now();
        let mut doc = Document::with_capacity(count + 1);
        let mut wrappers: HashMap<NodeId, Box<Heap<*mut JSObject>>> = HashMap::new();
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
                // SAFETY: Valid realm-entered `rcx`.
                let obj = unsafe { JS_NewPlainObject(rcx) };
                assert!(!obj.is_null());
                let h = Heap::boxed(ptr::null_mut());
                h.set(obj);
                wrappers.insert(el, h);
            }
        }
        let create_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let rss_after = current_rss_bytes().unwrap_or(0);
        let wrapped = wrappers.len();

        let t1 = Instant::now();
        let (visited, _) = doc.stylo_style_dfs(root);
        let traverse_ms = t1.elapsed().as_secs_f64() * 1000.0;

        let t2 = Instant::now();
        let reclaimed = doc.reclaim_component_if_unreferenced(root, |_| false);
        wrappers.clear();
        drop(doc);
        let teardown_ms = t2.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(reclaimed, count + 1);
        (
            create_ms,
            traverse_ms,
            teardown_ms,
            visited,
            wrapped,
            rss_before,
            rss_after,
        )
    };
    let rss_delta_kib = rss_after.saturating_sub(rss_before) / 1024;
    let bytes_per_node = rss_after.saturating_sub(rss_before) as f64 / count as f64;
    println!(
        "[Design B + SM  | {count:>6} nodes | {wrap_pct:>3}% wrapped ({wrapped:>6})] create={create_ms:.2}ms dfs={traverse_ms:.2}ms ({visited}v) reclaim+drop={teardown_ms:.2}ms rss_delta={rss_delta_kib:>6} KiB (~{bytes_per_node:.1} B/node)"
    );
    drop(rt);
    drop(engine);
}

fn bench_reclaim_large_tree(count: usize) {
    let mut doc = Document::with_capacity(count + 1);
    let root = doc.create_node("section");
    // Build a wide+deep detached subtree.
    let mut parents = vec![root];
    for i in 0..count {
        let el = doc.create_node("div");
        let p = parents[i % parents.len()];
        doc.append_child(p, el);
        if i % 8 == 0 {
            parents.push(el);
        }
    }
    let t0 = Instant::now();
    let reclaimed = doc.reclaim_component_if_unreferenced(root, |_| false);
    let reclaim_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(reclaimed, count + 1);
    assert_eq!(doc.live_nodes(), 0);
    assert_eq!(doc.free_count(), count + 1);
    println!(
        "[Reclaim bench  | {count:>6} nodes detached subtree] reclaimed={reclaimed} in {reclaim_ms:.2}ms (live={}, free={})",
        doc.live_nodes(),
        doc.free_count()
    );
}

fn bench_design_a(count: usize) {
    let engine = init_engine().expect("SpiderMonkey initialized");
    let mut rt = DomRuntime::new(&engine);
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
    drop(rt);
    drop(engine);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 4 {
        let mode = args[1].as_str();
        let n: usize = args[2].parse().expect("node count");
        let pct: usize = args[3].parse().expect("wrap pct");
        match mode {
            "sm_b" => bench_design_b_mozjs_wrapped(n, pct),
            "reclaim" => bench_reclaim_large_tree(n),
            "mozjs_a" => bench_design_a(n),
            other => panic!("unknown mode: {other}"),
        }
        return;
    }

    println!(
        "=== Sextant M1 Real SpiderMonkey Wrapper Comparison & Large Reclaim (Fresh Process, Release, Linux RSS) ==="
    );
    let exe = std::env::current_exe().expect("current exe");
    for &n in &[10_000usize, 100_000usize] {
        for &pct in &[0usize, 10usize, 100usize] {
            let st = std::process::Command::new(&exe)
                .args(["sm_b", &n.to_string(), &pct.to_string()])
                .status()
                .expect("run sm_b");
            assert!(st.success());
        }
        let st = std::process::Command::new(&exe)
            .args(["mozjs_a", &n.to_string(), "100"])
            .status()
            .expect("run mozjs_a");
        assert!(st.success());
        let st = std::process::Command::new(&exe)
            .args(["reclaim", &n.to_string(), "0"])
            .status()
            .expect("run reclaim");
        assert!(st.success());
    }
}
