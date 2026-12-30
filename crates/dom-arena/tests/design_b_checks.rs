//! Design B checks: Rust-owned arena, Stylo-style traversal, and QuickJS (`rquickjs`) lifetime check.

use std::cell::RefCell;
use std::rc::Rc;

use rquickjs::{Context, Function, Object, Runtime as QjsRuntime};
use sextant_dom_arena::{Document, NodeId};

#[test]
fn design_b_lazy_wrappers_and_stylo_dfs_traversal() {
    let mut doc = Document::new();
    let root = doc.create_node("html");
    let body = doc.create_node("body");
    doc.append_child(root, body);
    for _ in 0..100 {
        let el = doc.create_node("div");
        doc.append_child(body, el);
    }

    // No JS touched any node yet -> ZERO wrappers materialized!
    assert_eq!(doc.wrapper_count(), 0);
    assert_eq!(doc.live_nodes(), 102);

    // Touch only one node lazily from JS.
    let w1 = doc.ensure_wrapper(body).expect("wrapper created");
    let w2 = doc.ensure_wrapper(body).expect("wrapper cached");
    assert_eq!(w1, w2);
    assert_eq!(doc.wrapper_count(), 1);

    // Stylo-style DFS traversal visits every node in pure safe Rust.
    let (visited, tag_bytes) = doc.stylo_style_dfs(root);
    assert_eq!(visited, 102);
    assert_eq!(tag_bytes, 4 + 4 + 100 * 3);
}

#[test]
fn design_b_quickjs_lifetime_cycles_and_safe_teardown() {
    // Shared Rust-owned arena; QuickJS wrappers store only copyable `(index, generation)` IDs.
    let doc = Rc::new(RefCell::new(Document::new()));
    let qjs_rt = QjsRuntime::new().expect("QuickJS runtime initialized");
    let qjs_ctx = Context::full(&qjs_rt).expect("QuickJS context initialized");

    let stale_id: NodeId = {
        let mut d = doc.borrow_mut();
        let root = d.create_node("main");
        let child = d.create_node("span");
        d.append_child(root, child);
        d.remove_child(root, child);
        child
    };

    qjs_ctx.with(|ctx| {
        let globals = ctx.globals();
        let doc_tag = Rc::clone(&doc);
        let tag_fn = Function::new(ctx.clone(), move |idx: u32, generation: u32| -> String {
            let id = NodeId {
                index: idx,
                generation,
            };
            doc_tag
                .borrow()
                .get(id)
                .map(|n| n.tag.clone())
                .unwrap_or_else(|| "<detached-dead>".to_owned())
        })
        .expect("register tagName");
        globals.set("tagName", tag_fn).expect("set tagName");

        // Create a lazy wrapper JS object holding only the copyable NodeId handle.
        let wrapper = Object::new(ctx.clone()).expect("wrapper object");
        wrapper.set("idx", stale_id.index).expect("set idx");
        wrapper.set("gen", stale_id.generation).expect("set gen");
        wrapper.set("custom", "survives-rc-gc").expect("set custom");
        // Intentional JS cycle on the wrapper object: QuickJS's refcount + cycle collector handles it.
        wrapper.set("selfRef", wrapper.clone()).expect("set cycle");
        globals.set("node", wrapper).expect("set node global");

        let ok: bool = ctx
            .eval(
                r#"
                (function() {
                    return node.custom === "survives-rc-gc"
                        && node.selfRef === node
                        && tagName(node.idx, node.gen) === "span";
                })();
                "#,
            )
            .expect("eval QuickJS live check");
        assert!(ok);
    });

    // Force QuickJS cycle collection while `globalThis.node` is rooted (outside `ctx.with`).
    qjs_rt.run_gc();

    qjs_ctx.with(|ctx| {
        let still_ok: bool = ctx
            .eval(r#"node.custom === "survives-rc-gc" && tagName(node.idx, node.gen) === "span""#)
            .expect("eval QuickJS post-GC check");
        assert!(still_ok);

        // Drop the JS cycle root.
        ctx.eval::<(), _>("globalThis.node = null;")
            .expect("drop node global");
    });

    // Force QuickJS cycle collection after dropping the cycle root.
    qjs_rt.run_gc();

    // Drop whole page arena; verify clean drop.
    drop(doc);
    // QuickJS drops cleanly with zero dangling pointers into the Rust arena.
    qjs_rt.run_gc();
    drop(qjs_ctx);
    drop(qjs_rt);
}
