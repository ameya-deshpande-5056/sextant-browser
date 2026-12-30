//! M1 acceptance tests for the SpiderMonkey (`mozjs`) DOM object lifetime prototype.
//!
//! Uses a custom harness (`harness = false`) so SpiderMonkey's `JSEngine` is initialized once
//! and shut down cleanly (`JS_ShutDown`) before process exit, enabling accurate LeakSanitizer
//! verification with zero intentional `mem::forget` leaks.
//!
//! Covers:
//! 1. Reference cycles between JS objects and DOM nodes (and parent/child DOM cycles).
//! 2. Detached nodes still held by JS surviving forced GC.
//! 3. Event listeners (including closures capturing their target DOM node).
//! 4. Custom JS properties on DOM wrappers surviving forced GC.
//! 5. Whole-page teardown reclaiming 100% of DOM nodes with zero leaks.

use mozjs::rust::JSEngine;
use sextant_dom_gc::{DomRuntime, eval_bool, eval_i32, init_engine, live_dom_nodes};

fn reference_cycles_between_js_and_dom_are_collected(engine: &JSEngine) {
    let mut rt = DomRuntime::new(engine);
    let baseline = live_dom_nodes();

    rt.with_page(|page| {
        let alive = eval_i32(
            page,
            r#"
            (function() {
                let parent = createNode("div");
                let child = createNode("span");
                appendChild(parent, child);
                let jsObj = { target: child, label: "cycle" };
                child.backRef = jsObj;
                parent.selfRef = parent;
                globalThis.__cycleRoot = parent;
                gc();
                return liveNodes();
            })();
            "#,
        )
        .expect("eval cycle creation");
        assert_eq!(alive as usize, baseline + 2);

        // Drop the JS root and force multiple GC cycles.
        let after_drop = eval_i32(
            page,
            r#"
            globalThis.__cycleRoot = null;
            gc();
            gc();
            liveNodes();
            "#,
        )
        .expect("eval cycle collection");
        assert_eq!(after_drop as usize, baseline);
    });

    assert_eq!(live_dom_nodes(), baseline);
}

fn detached_nodes_still_held_by_js_survive_gc(engine: &JSEngine) {
    let mut rt = DomRuntime::new(engine);
    let baseline = live_dom_nodes();

    rt.with_page(|page| {
        let ok = eval_bool(
            page,
            r#"
            (function() {
                let parent = createNode("section");
                let child = createNode("p");
                appendChild(parent, child);
                removeChild(parent, child);
                // Keep only child alive in JS; parent can be collected.
                globalThis.__detached = child;
                parent = null;
                gc();
                gc();
                return tagName(globalThis.__detached) === "p"
                    && liveNodes() === 1;
            })();
            "#,
        )
        .expect("eval detached survival");
        assert!(ok, "detached node held by JS must survive GC");

        let remaining = eval_i32(
            page,
            r#"
            globalThis.__detached = null;
            gc();
            gc();
            liveNodes();
            "#,
        )
        .expect("eval detached drop");
        assert_eq!(remaining as usize, baseline);
    });

    assert_eq!(live_dom_nodes(), baseline);
}

fn event_listeners_survive_gc_and_cycles_are_collected(engine: &JSEngine) {
    let mut rt = DomRuntime::new(engine);
    let baseline = live_dom_nodes();

    rt.with_page(|page| {
        let ok = eval_bool(
            page,
            r#"
            (function() {
                let btn = createNode("button");
                btn.clicks = 0;
                // Closure captures `captured`, forming a real DOM <-> JS function cycle.
                const captured = btn;
                addEventListener(btn, "click", function() {
                    captured.clicks += 1;
                });
                globalThis.__btn = btn;
                btn = null;
                gc();
                gc();
                dispatchEvent(globalThis.__btn, "click");
                dispatchEvent(globalThis.__btn, "click");
                return globalThis.__btn.clicks === 2 && liveNodes() === 1;
            })();
            "#,
        )
        .expect("eval event listener");
        assert!(ok, "listener must survive GC and fire accurately");

        let remaining = eval_i32(
            page,
            r#"
            globalThis.__btn = null;
            gc();
            gc();
            liveNodes();
            "#,
        )
        .expect("eval listener teardown");
        assert_eq!(remaining as usize, baseline);
    });

    assert_eq!(live_dom_nodes(), baseline);
}

fn custom_properties_on_attached_and_detached_nodes_survive_gc(engine: &JSEngine) {
    let mut rt = DomRuntime::new(engine);
    let baseline = live_dom_nodes();

    rt.with_page(|page| {
        let ok = eval_bool(
            page,
            r#"
            (function() {
                let root = createNode("main");
                let child = createNode("article");
                appendChild(root, child);
                root.meta = { version: 7, nested: { name: "sextant" } };
                child.payload = [10, 20, 30];
                removeChild(root, child);

                globalThis.__keepRoot = root;
                globalThis.__keepChild = child;
                root = null;
                child = null;
                gc();
                gc();

                return globalThis.__keepRoot.meta.version === 7
                    && globalThis.__keepRoot.meta.nested.name === "sextant"
                    && globalThis.__keepChild.payload[1] === 20;
            })();
            "#,
        )
        .expect("eval custom properties");
        assert!(ok, "custom JS properties must survive GC");

        let remaining = eval_i32(
            page,
            r#"
            globalThis.__keepRoot = null;
            globalThis.__keepChild = null;
            gc();
            gc();
            liveNodes();
            "#,
        )
        .expect("eval custom properties cleanup");
        assert_eq!(remaining as usize, baseline);
    });

    assert_eq!(live_dom_nodes(), baseline);
}

fn whole_page_teardown_reclaims_all_dom_nodes(engine: &JSEngine) {
    let mut rt = DomRuntime::new(engine);
    let baseline = live_dom_nodes();

    rt.with_page(|page| {
        let created = eval_i32(
            page,
            r#"
            (function() {
                let doc = createNode("document");
                let body = createNode("body");
                appendChild(doc, body);
                let count = 2;
                for (let i = 0; i < 25; i++) {
                    let item = createNode("div");
                    item.index = i;
                    item.extra = { ref: item, doc: doc };
                    addEventListener(item, "click", function() { return item.index; });
                    appendChild(body, item);
                    count++;
                }
                // Detached subtree held by a listener closure on doc.
                let detached = createNode("aside");
                detached.tagInfo = { detached: true };
                addEventListener(doc, "custom", function() { return detached.tagInfo.detached; });
                count++;

                globalThis.__page = doc;
                gc();
                return liveNodes();
            })();
            "#,
        )
        .expect("eval whole page creation");
        assert_eq!(created as usize, baseline + 28);
    });

    // After `with_page` tears down the page realm and forces GC, every node must be freed.
    assert_eq!(
        live_dom_nodes(),
        baseline,
        "whole-page teardown must leave zero live DOM nodes"
    );
}

fn child_keeps_parent_alive_via_parent_trace(engine: &JSEngine) {
    let mut rt = DomRuntime::new(engine);
    let baseline = live_dom_nodes();

    rt.with_page(|page| {
        let ok = eval_bool(
            page,
            r#"
            (function() {
                let parent = createNode("header");
                parent.secret = "alive-via-child";
                let child = createNode("nav");
                appendChild(parent, child);
                // Keep ONLY child rooted; drop JS reference to parent.
                globalThis.__onlyChild = child;
                parent = null;
                child = null;
                gc();
                gcShrink();
                let p = parentNode(globalThis.__onlyChild);
                return p !== null
                    && tagName(p) === "header"
                    && p.secret === "alive-via-child"
                    && liveNodes() === 2;
            })();
            "#,
        )
        .expect("eval child->parent trace");
        assert!(ok, "child must keep parent alive via parent trace edge");

        let remaining = eval_i32(
            page,
            r#"
            globalThis.__onlyChild = null;
            gcShrink();
            gc();
            liveNodes();
            "#,
        )
        .expect("eval parent+child drop");
        assert_eq!(remaining as usize, baseline);
    });

    assert_eq!(live_dom_nodes(), baseline);
}

fn compacting_shrinking_gc_preserves_live_graph(engine: &JSEngine) {
    let mut rt = DomRuntime::new(engine);
    let baseline = live_dom_nodes();

    rt.with_page(|page| {
        let ok = eval_bool(
            page,
            r#"
            (function() {
                let root = createNode("main");
                let hits = 0;
                for (let i = 0; i < 64; i++) {
                    let el = createNode("p");
                    el.num = i;
                    const captured = el;
                    addEventListener(el, "ping", function() { hits += captured.num; });
                    appendChild(root, el);
                }
                globalThis.__compactRoot = root;
                root = null;
                // Trigger multiple full shrinking/compacting GC passes.
                gcShrink();
                gcShrink();
                return liveNodes() === 65 && tagName(globalThis.__compactRoot) === "main";
            })();
            "#,
        )
        .expect("eval compacting GC");
        assert!(ok, "live DOM graph must survive shrinking/compacting GC");
    });

    assert_eq!(live_dom_nodes(), baseline);
}

fn main() {
    let engine = init_engine().expect("SpiderMonkey JSEngine initialized");

    let tests: &[(&str, fn(&JSEngine))] = &[
        (
            "reference_cycles_between_js_and_dom_are_collected",
            reference_cycles_between_js_and_dom_are_collected,
        ),
        (
            "detached_nodes_still_held_by_js_survive_gc",
            detached_nodes_still_held_by_js_survive_gc,
        ),
        (
            "event_listeners_survive_gc_and_cycles_are_collected",
            event_listeners_survive_gc_and_cycles_are_collected,
        ),
        (
            "custom_properties_on_attached_and_detached_nodes_survive_gc",
            custom_properties_on_attached_and_detached_nodes_survive_gc,
        ),
        (
            "whole_page_teardown_reclaims_all_dom_nodes",
            whole_page_teardown_reclaims_all_dom_nodes,
        ),
        (
            "child_keeps_parent_alive_via_parent_trace",
            child_keeps_parent_alive_via_parent_trace,
        ),
        (
            "compacting_shrinking_gc_preserves_live_graph",
            compacting_shrinking_gc_preserves_live_graph,
        ),
    ];

    for (name, test_fn) in tests {
        test_fn(&engine);
        println!("test {name} ... ok");
    }

    // Explicit clean shutdown before process exit so LeakSanitizer sees zero leaked engine state.
    drop(engine);
    assert_eq!(
        live_dom_nodes(),
        0,
        "zero DOM nodes must remain at shutdown"
    );
    println!("dom_gc_lifetimes: {} passed; 0 failed", tests.len());
}
