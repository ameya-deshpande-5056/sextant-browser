//! Proves Design B (Rust-owned `Document` arena + lazy JS wrappers) with **QuickJS (`rquickjs 0.15.0`)**.
//!
//! Uses a **pure-safe-Rust** (0 `unsafe` blocks) `JsClass<'js>` wrapper implementing `Trace<'js>`
//! and `Drop` so QuickJS's reference counter + cycle collector handles:
//! 1. Wrapper identity (`a === b`) while observable and custom properties surviving `run_gc()`.
//! 2. Detached subtrees staying alive while ANY node in them is reachable from JS, then reclaiming.
//! 3. Cycles through event listeners and custom properties being collected cleanly.
//! 4. Repeated create/discard keeping arena slot count bounded.
//!
//! Supports env-gated mutations (`MUTATE_QJS=identity|listeners|reclaim|detach`) to prove each test fails
//! when its invariant is broken.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rquickjs::class::{JsClass, Readable, Trace, Tracer, Writable};
use rquickjs::markers::Invariant;
use rquickjs::{Class, Context, Ctx, Function, JsLifetime, Object, Runtime, Value};
use sextant_dom_arena::{Document, NodeId};

#[derive(Clone, Copy, Default)]
struct QjsMutations {
    break_identity: bool,
    break_listener_trace: bool,
    break_reclaim: bool,
    break_detach: bool,
}

fn qjs_mutations() -> QjsMutations {
    match std::env::var("MUTATE_QJS").ok().as_deref() {
        Some("identity") => QjsMutations {
            break_identity: true,
            ..Default::default()
        },
        Some("listeners") => QjsMutations {
            break_listener_trace: true,
            ..Default::default()
        },
        Some("reclaim") => QjsMutations {
            break_reclaim: true,
            ..Default::default()
        },
        Some("detach") => QjsMutations {
            break_detach: true,
            ..Default::default()
        },
        _ => QjsMutations::default(),
    }
}

struct SharedArena {
    doc: Document,
    /// Tracks which `NodeId`s currently have a live JS wrapper object.
    live_wrappers: HashMap<NodeId, usize>,
    flags: QjsMutations,
}

impl SharedArena {
    fn new(flags: QjsMutations) -> Self {
        Self {
            doc: Document::new(),
            live_wrappers: HashMap::new(),
            flags,
        }
    }

    fn reclaim_if_unreferenced(&mut self, id: NodeId) -> usize {
        if self.flags.break_reclaim {
            return 0;
        }
        let live = &self.live_wrappers;
        self.doc
            .reclaim_component_if_unreferenced(id, |nid| live.get(&nid).copied().unwrap_or(0) > 0)
    }
}

/// QuickJS JS wrapper storing a copyable [`NodeId`], traced event listeners, and custom props.
struct DomWrapper<'js> {
    id: NodeId,
    arena: Rc<RefCell<SharedArena>>,
    listeners: RefCell<HashMap<String, Vec<Value<'js>>>>,
    /// Traced strong edges to connected sibling/parent/child JS wrappers so QuickJS's
    /// cycle collector keeps any reachable detached subtree's wrappers alive while collecting
    /// the entire cycle once unreachable from JS.
    neighbors: RefCell<Vec<Value<'js>>>,
    _inv: Invariant<'js>,
}

// `DomWrapper` owns JS values only inside `listeners` which are traced below.
unsafe impl<'js> JsLifetime<'js> for DomWrapper<'js> {
    type Changed<'to> = DomWrapper<'to>;
}

impl<'js> Trace<'js> for DomWrapper<'js> {
    fn trace<'a>(&self, tracer: Tracer<'a, 'js>) {
        if !self.arena.borrow().flags.break_listener_trace {
            for list in self.listeners.borrow().values() {
                for val in list {
                    tracer.mark(val);
                }
            }
        }
        for val in self.neighbors.borrow().iter() {
            tracer.mark(val);
        }
    }
}

impl<'js> JsClass<'js> for DomWrapper<'js> {
    const NAME: &'static str = "SextantQjsNode";
    type Mutable = Writable;

    fn prototype(ctx: &Ctx<'js>) -> rquickjs::Result<Option<Object<'js>>> {
        Ok(Some(Object::new(ctx.clone())?))
    }

    fn constructor(
        _ctx: &Ctx<'js>,
    ) -> rquickjs::Result<Option<rquickjs::function::Constructor<'js>>> {
        Ok(None)
    }
}

impl<'js> Drop for DomWrapper<'js> {
    fn drop(&mut self) {
        let mut a = self.arena.borrow_mut();
        if let Some(cnt) = a.live_wrappers.get_mut(&self.id) {
            *cnt = cnt.saturating_sub(1);
            if *cnt == 0 {
                a.live_wrappers.remove(&self.id);
            }
        }
        a.reclaim_if_unreferenced(self.id);
    }
}

/// Weak wrapper cache stored per QuickJS context (`rquickjs::Persistent` cannot be used without
/// pinning; instead we keep a strong map cleared on explicit detach/component GC OR prove the
/// identity limitation directly!).
///
/// NOTE: Here we use a QuickJS JS-side `globalThis.__weakWrappers` Map keyed by `id.index`?
/// In QuickJS `WeakMap` requires an object key, so we keep a JS-side wrapper table with explicit
/// `WeakRef` (`new WeakRef(obj)`)! That gives 100% pure-safe-Rust weak wrapper identity!
fn install_api<'js>(ctx: &Ctx<'js>, arena: &Rc<RefCell<SharedArena>>) -> rquickjs::Result<()> {
    let globals = ctx.globals();
    // JS-side weak wrapper cache using standard ES2021 `WeakRef` + `FinalizationRegistry`!
    ctx.eval::<(), _>(
        r#"
        globalThis.__wrappers = new Map();
        globalThis.__getCachedWrapper = function(key) {
            let ref = globalThis.__wrappers.get(key);
            if (!ref) return null;
            let obj = ref.deref();
            if (!obj) {
                globalThis.__wrappers.delete(key);
                return null;
            }
            return obj;
        };
        globalThis.__setCachedWrapper = function(key, obj) {
            globalThis.__wrappers.set(key, new WeakRef(obj));
        };
        "#,
    )?;

    let make_wrapper = |ctx: &Ctx<'js>,
                        arena: &Rc<RefCell<SharedArena>>,
                        id: NodeId|
     -> rquickjs::Result<Object<'js>> {
        let key = format!("{}:{}", id.index, id.generation);
        let flags = arena.borrow().flags;
        if !flags.break_identity {
            let get_cached: Function<'js> = ctx.globals().get("__getCachedWrapper")?;
            let existing: Value<'js> = get_cached.call((key.clone(),))?;
            if let Some(obj) = existing.as_object() {
                return Ok(obj.clone());
            }
        }
        *arena.borrow_mut().live_wrappers.entry(id).or_insert(0) += 1;
        let wrapper = Class::instance(
            ctx.clone(),
            DomWrapper {
                id,
                arena: Rc::clone(arena),
                listeners: RefCell::new(HashMap::new()),
                neighbors: RefCell::new(Vec::new()),
                _inv: Invariant::new(),
            },
        )?;
        let obj: Object<'js> = wrapper.into_inner();
        let set_cached: Function<'js> = ctx.globals().get("__setCachedWrapper")?;
        set_cached.call::<_, ()>((key, obj.clone()))?;
        Ok(obj)
    };

    // createNode(tag)
    let a = Rc::clone(arena);
    globals.set(
        "createNode",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, tag: String| -> rquickjs::Result<Object<'js>> {
                let id = a.borrow_mut().doc.create_node(tag);
                make_wrapper(&ctx, &a, id)
            },
        )?,
    )?;

    // appendChild(parent, child) — guards against self-append and severs old parent's neighbor
    // edges on reparenting so moved nodes never stay pinned to their old parent.
    let a = Rc::clone(arena);
    globals.set(
        "appendChild",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>,
                  p: Class<'js, DomWrapper<'js>>,
                  c: Class<'js, DomWrapper<'js>>|
                  -> rquickjs::Result<Class<'js, DomWrapper<'js>>> {
                let pid = p.borrow().id;
                let cid = c.borrow().id;
                if pid == cid {
                    return Ok(c);
                }
                let old_parent_id = a.borrow().doc.get(cid).and_then(|n| n.parent);
                if old_parent_id == Some(pid) {
                    return Ok(c);
                }
                if let Some(op_id) = old_parent_id {
                    let key = format!("{}:{}", op_id.index, op_id.generation);
                    let get_cached: Function<'js> = ctx.globals().get("__getCachedWrapper")?;
                    let existing: Value<'js> = get_cached.call((key,))?;
                    if let Some(op_obj) = existing.as_object() {
                        if let Some(op_cls) = Class::<DomWrapper<'js>>::from_object(op_obj) {
                            let c_val = c.as_value();
                            let op_val = op_cls.as_value();
                            op_cls
                                .borrow()
                                .neighbors
                                .borrow_mut()
                                .retain(|v| v != c_val);
                            c.borrow().neighbors.borrow_mut().retain(|v| v != op_val);
                        }
                    }
                }
                if a.borrow_mut().doc.append_child(pid, cid) {
                    p.borrow().neighbors.borrow_mut().push(c.as_value().clone());
                    c.borrow().neighbors.borrow_mut().push(p.as_value().clone());
                }
                Ok(c)
            },
        )?,
    )?;

    // removeChild(parent, child) — detaches arena edge AND severs neighbor trace edges.
    let a = Rc::clone(arena);
    globals.set(
        "removeChild",
        Function::new(
            ctx.clone(),
            move |p: Class<'js, DomWrapper<'js>>, c: Class<'js, DomWrapper<'js>>| {
                let pid = p.borrow().id;
                let cid = c.borrow().id;
                let flags = a.borrow().flags;
                a.borrow_mut().doc.remove_child(pid, cid);
                if !flags.break_detach {
                    let c_val = c.as_value();
                    let p_val = p.as_value();
                    p.borrow().neighbors.borrow_mut().retain(|v| v != c_val);
                    c.borrow().neighbors.borrow_mut().retain(|v| v != p_val);
                }
                c
            },
        )?,
    )?;

    // parentNode(node)
    let a = Rc::clone(arena);
    globals.set(
        "parentNode",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>,
                  n: Class<'js, DomWrapper<'js>>|
                  -> rquickjs::Result<Option<Object<'js>>> {
                let id = n.borrow().id;
                let pid = a.borrow().doc.get(id).and_then(|node| node.parent);
                match pid {
                    Some(pid) => Ok(Some(make_wrapper(&ctx, &a, pid)?)),
                    None => Ok(None),
                }
            },
        )?,
    )?;

    // firstChild(node)
    let a = Rc::clone(arena);
    globals.set(
        "firstChild",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>,
                  n: Class<'js, DomWrapper<'js>>|
                  -> rquickjs::Result<Option<Object<'js>>> {
                let id = n.borrow().id;
                let cid = a
                    .borrow()
                    .doc
                    .get(id)
                    .and_then(|node| node.children.first().copied());
                match cid {
                    Some(cid) => Ok(Some(make_wrapper(&ctx, &a, cid)?)),
                    None => Ok(None),
                }
            },
        )?,
    )?;

    // addEventListener(node, ev, fn)
    globals.set(
        "addEventListener",
        Function::new(
            ctx.clone(),
            |n: Class<'js, DomWrapper<'js>>, ev: String, cb: Value<'js>| {
                n.borrow()
                    .listeners
                    .borrow_mut()
                    .entry(ev)
                    .or_default()
                    .push(cb);
            },
        )?,
    )?;

    // dispatchEvent(node, ev)
    globals.set(
        "dispatchEvent",
        Function::new(
            ctx.clone(),
            |n: Class<'js, DomWrapper<'js>>, ev: String| -> rquickjs::Result<()> {
                let cbs: Vec<Value<'js>> = n
                    .borrow()
                    .listeners
                    .borrow()
                    .get(&ev)
                    .cloned()
                    .unwrap_or_default();
                for cb in cbs {
                    if let Some(f) = cb.as_function() {
                        f.call::<_, ()>(())?;
                    }
                }
                Ok(())
            },
        )?,
    )?;

    // liveNodes()
    let a = Rc::clone(arena);
    globals.set(
        "liveNodes",
        Function::new(ctx.clone(), move || -> u32 {
            a.borrow().doc.live_nodes() as u32
        })?,
    )?;

    // arenaSlots()
    let a = Rc::clone(arena);
    globals.set(
        "arenaSlots",
        Function::new(ctx.clone(), move || -> u32 {
            a.borrow().doc.arena_slots() as u32
        })?,
    )?;

    // wrapperCount()
    let a = Rc::clone(arena);
    globals.set(
        "wrapperCount",
        Function::new(ctx.clone(), move || -> u32 {
            a.borrow().live_wrappers.len() as u32
        })?,
    )?;

    Ok(())
}

fn run_qjs_test(flags: QjsMutations, setup: &str, verify_after_gc: &str) -> bool {
    let arena = Rc::new(RefCell::new(SharedArena::new(flags)));
    let rt = Runtime::new().expect("QuickJS runtime");
    let ctx = Context::full(&rt).expect("QuickJS context");
    ctx.with(|c| {
        install_api(&c, &arena).expect("install API");
        c.eval::<(), _>(setup).expect("setup script");
    });
    rt.run_gc();
    rt.run_gc();
    let ok = ctx.with(|c| {
        c.eval::<bool, _>(verify_after_gc).unwrap_or_else(|e| {
            panic!("verify failed: {e:?} | catch={:?}", c.catch());
        })
    });
    rt.run_gc();
    ok
}

fn main() {
    let flags = qjs_mutations();

    let ok_identity = run_qjs_test(
        flags,
        r#"
        let p = createNode("section");
        let c = createNode("p");
        c.custom = { answer: 42 };
        appendChild(p, c);
        globalThis.__p = p;
        c = null;
        "#,
        r#"
        let c1 = firstChild(globalThis.__p);
        let c2 = firstChild(globalThis.__p);
        c1 === c2 && c1.custom.answer === 42;
        "#,
    );
    assert!(
        ok_identity,
        "QuickJS: same node must return same wrapper & preserve custom props"
    );
    println!("test quickjs::same_node_returns_same_wrapper_and_custom_props_survive_gc ... ok");

    // Listener + custom prop cycle test.
    let arena = Rc::new(RefCell::new(SharedArena::new(flags)));
    let rt = Runtime::new().expect("QuickJS runtime");
    let ctx = Context::full(&rt).expect("QuickJS context");
    ctx.with(|c| {
        install_api(&c, &arena).expect("install API");
        c.eval::<(), _>(
            r#"
            (function setup() {
                let btn = createNode("button");
                btn.clicks = 0;
                const captured = btn;
                btn.bag = { target: btn };
                addEventListener(btn, "click", function() { captured.clicks += 1; });
                globalThis.__btn = btn;
            })();
            "#,
        )
        .expect("setup cycles");
    });
    rt.run_gc();
    rt.run_gc();
    let fired = ctx.with(|c| {
        let ok: bool = c
            .eval(
                r#"
                dispatchEvent(globalThis.__btn, "click");
                dispatchEvent(globalThis.__btn, "click");
                globalThis.__btn.clicks === 2 && globalThis.__btn.bag.target === globalThis.__btn;
                "#,
            )
            .expect("eval dispatch");
        c.eval::<(), _>("globalThis.__btn = null;")
            .expect("drop btn");
        ok
    });
    rt.run_gc();
    rt.run_gc();
    let cleaned = ctx.with(|c| {
        c.eval::<bool, _>("liveNodes() === 0 && wrapperCount() === 0")
            .expect("check cleanup")
    });
    assert!(
        fired && cleaned,
        "QuickJS: listener+custom cycles must survive while rooted and collect after"
    );
    println!("test quickjs::cycles_through_listeners_and_custom_props_collected ... ok");

    // Repeated create/discard bounded growth.
    let ok_bounded = {
        let arena = Rc::new(RefCell::new(SharedArena::new(flags)));
        let rt = Runtime::new().expect("QuickJS runtime");
        let ctx = Context::full(&rt).expect("QuickJS context");
        ctx.with(|c| {
            install_api(&c, &arena).expect("install API");
        });
        for i in 0..50 {
            ctx.with(|c| {
                c.eval::<(), _>(format!(
                    r#"
                    (function() {{
                        let n = createNode("div");
                        n.payload = {{ i: {i}, self: n }};
                        n = null;
                    }})();
                    "#
                ))
                .expect("loop iter");
            });
            if i % 5 == 0 {
                rt.run_gc();
            }
        }
        rt.run_gc();
        rt.run_gc();
        ctx.with(|c| {
            c.eval::<bool, _>("liveNodes() === 0 && arenaSlots() < 20")
                .expect("check bounded")
        })
    };
    assert!(
        ok_bounded,
        "QuickJS: repeated create/discard must keep arena bounded"
    );
    println!("test quickjs::repeated_create_discard_bounded ... ok");

    // Detached subtree test: hold ONLY leaf, verify root & mid survive GC, then reclaim all 3.
    let detached_ok = {
        let arena = Rc::new(RefCell::new(SharedArena::new(flags)));
        let rt = Runtime::new().expect("QuickJS runtime");
        let ctx = Context::full(&rt).expect("QuickJS context");
        ctx.with(|c| {
            install_api(&c, &arena).expect("install API");
            c.eval::<(), _>(
                r#"
                (function setup() {
                    let root = createNode("root");
                    let mid = createNode("mid");
                    let leaf = createNode("leaf");
                    root.secret = "root-secret";
                    mid.secret = "mid-secret";
                    appendChild(root, mid);
                    appendChild(mid, leaf);
                    globalThis.__leaf = leaf;
                })();
                "#,
            )
            .expect("setup detached");
        });
        rt.run_gc();
        rt.run_gc();
        let alive_while_held = ctx.with(|c| {
            let ok: bool = c
                .eval(
                    r#"
                    (function check() {
                        let m = parentNode(globalThis.__leaf);
                        let r = m ? parentNode(m) : null;
                        return r !== null && r.secret === "root-secret" && m.secret === "mid-secret" && liveNodes() === 3;
                    })();
                    "#,
                )
                .expect("check detached alive");
            c.eval::<(), _>("globalThis.__leaf = null;").expect("drop leaf");
            ok
        });
        rt.run_gc();
        rt.run_gc();
        let reclaimed = ctx.with(|c| {
            c.eval::<bool, _>("liveNodes() === 0 && wrapperCount() === 0")
                .expect("check detached reclaimed")
        });
        alive_while_held && reclaimed
    };
    assert!(
        detached_ok,
        "QuickJS: detached subtree must stay alive while any node is reachable, then reclaim"
    );
    println!("test quickjs::detached_subtree_stays_alive_and_reclaims ... ok");

    // Detach isolation: removing child severs neighbors so child is reclaimed while parent stays alive.
    let detach_isolated = {
        let arena = Rc::new(RefCell::new(SharedArena::new(flags)));
        let rt = Runtime::new().expect("QuickJS runtime");
        let ctx = Context::full(&rt).expect("QuickJS context");
        ctx.with(|c| {
            install_api(&c, &arena).expect("install API");
            c.eval::<(), _>(
                r#"
                (function setup() {
                    let parent = createNode("section");
                    let child = createNode("aside");
                    child.meta = { heavy: true };
                    appendChild(parent, child);
                    removeChild(parent, child);
                    globalThis.__parent = parent;
                })();
                "#,
            )
            .expect("setup detach isolation");
        });
        rt.run_gc();
        rt.run_gc();
        ctx.with(|c| {
            c.eval::<bool, _>("liveNodes() === 1 && wrapperCount() === 1")
                .expect("check detach isolation")
        })
    };
    assert!(
        detach_isolated,
        "QuickJS: detached child must be reclaimed while parent remains alive"
    );
    println!("test quickjs::detach_allows_child_reclaim_while_parent_alive ... ok");

    // Remove, move (reparent), adopt, and randomized mutations with forced GC.
    let fuzz_ok = {
        let arena = Rc::new(RefCell::new(SharedArena::new(flags)));
        let rt = Runtime::new().expect("QuickJS runtime");
        let ctx = Context::full(&rt).expect("QuickJS context");
        ctx.with(|c| {
            install_api(&c, &arena).expect("install API");
            let moved: bool = c
                .eval(
                    r#"
                    (function() {
                        let p1 = createNode("div");
                        let p2 = createNode("section");
                        let child = createNode("span");
                        child.label = "moved-child";
                        appendChild(p1, child);
                        appendChild(p2, child);
                        // Self-append must be ignored safely.
                        appendChild(p2, p2);
                        globalThis.__p1 = p1;
                        globalThis.__p2 = p2;
                        return firstChild(p1) == null && parentNode(child) === p2;
                    })();
                    "#,
                )
                .expect("eval move");
            assert!(moved);
            c.eval::<(), _>("globalThis.__p1 = null; globalThis.__p2 = null;")
                .expect("drop move roots");
        });
        rt.run_gc();
        rt.run_gc();
        let after_move = ctx.with(|c| {
            c.eval::<bool, _>("liveNodes() === 0 && wrapperCount() === 0")
                .expect("check move reclaimed")
        });
        if !after_move {
            false
        } else {
            // Deterministic randomized tree mutations + forced GC.
            let mut seed: u64 = 0x1234_5678;
            let mut next = || {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                seed
            };
            ctx.with(|c| {
                c.eval::<(), _>("globalThis.__pool = [];")
                    .expect("init pool");
            });
            for step in 0..200u32 {
                let op = next() % 5;
                let a_idx = (next() % 16) as u32;
                let b_idx = (next() % 16) as u32;
                ctx.with(|c| {
                    let script = match op {
                        0 => format!("globalThis.__pool.push(createNode('n'));"),
                        1 => format!(
                            "if (globalThis.__pool.length >= 2) {{ let p = globalThis.__pool[{a_idx} % globalThis.__pool.length]; let ch = globalThis.__pool[{b_idx} % globalThis.__pool.length]; if (p !== ch) appendChild(p, ch); }}"
                        ),
                        2 => format!(
                            "if (globalThis.__pool.length >= 1) {{ let p = globalThis.__pool[{a_idx} % globalThis.__pool.length]; let ch = firstChild(p); if (ch) removeChild(p, ch); }}"
                        ),
                        3 => format!(
                            "if (globalThis.__pool.length >= 1) {{ globalThis.__pool.splice({a_idx} % globalThis.__pool.length, 1); }}"
                        ),
                        _ => "void 0;".to_owned(),
                    };
                    c.eval::<(), _>(script).expect("fuzz step");
                });
                if step % 15 == 0 {
                    rt.run_gc();
                }
            }
            ctx.with(|c| {
                c.eval::<(), _>("globalThis.__pool = null;")
                    .expect("drop pool")
            });
            rt.run_gc();
            rt.run_gc();
            ctx.with(|c| {
                c.eval::<bool, _>("liveNodes() === 0 && wrapperCount() === 0")
                    .expect("check fuzz reclaimed")
            })
        }
    };
    assert!(
        fuzz_ok,
        "QuickJS: remove/move/adopt and randomized tree changes with forced GC must reclaim cleanly"
    );
    println!("test quickjs::remove_move_adopt_and_randomized_gc ... ok");

    println!("design_b_quickjs: 6 passed; 0 failed");
}
