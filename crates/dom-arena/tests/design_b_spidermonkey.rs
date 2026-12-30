//! Proves Design B (Rust-owned `Document` arena + lazy JS wrappers) with **SpiderMonkey (`mozjs`)**.
//!
//! Tests all 4 required invariants:
//! 1. Same node always returns the same wrapper (`a === b`) while observable, and custom props survive GC.
//! 2. Detached subtrees stay alive while ANY node in them is reachable from JS, and are reclaimed afterwards.
//! 3. Cycles through event listeners and custom properties are collected.
//! 4. Repeatedly creating and discarding nodes does NOT grow arena or live-node counts without bound.
//!
//! Supports env-gated mutations (`MUTATE_B=identity|component|listeners|reclaim`) to prove
//! every single test catches its corresponding bug!

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::CString;
use std::ptr::{self, NonNull};
use std::sync::{Mutex, OnceLock};

use mozjs::context::{JSContext, RawJSContext};
use mozjs::gc::Traceable;
use mozjs::glue::JS_GetReservedSlot;
use mozjs::jsapi::JS::{GCOptions, NonIncrementalGC};
use mozjs::jsapi::{
    CallArgs, ClassExtension, GCReason, HandleValueArray, Heap, JS_GC, JS_SetReservedSlot,
    JSCLASS_BACKGROUND_FINALIZE, JSCLASS_FOREGROUND_FINALIZE, JSCLASS_RESERVED_SLOTS_SHIFT,
    JSClass, JSClassOps, JSFunctionSpec, JSNativeWrapper, JSObject, JSPROP_ENUMERATE,
    JSPropertySpec_Name, JSTracer, OnNewGlobalHookOption, Value,
};
use mozjs::jsval::{
    BooleanValue, Int32Value, NullValue, ObjectValue, PrivateValue, StringValue, UndefinedValue,
};
use mozjs::realm::AutoRealm;
use mozjs::rooted;
use mozjs::rust::wrappers2::{
    JS_CallFunctionValue, JS_DefineFunctions, JS_NewGlobalObject, JS_NewObject, JS_NewStringCopyZ,
};
use mozjs::rust::{
    CompileOptionsWrapper, JSEngine, RealmOptions, Runtime, SIMPLE_GLOBAL_CLASS, evaluate_script,
    get_object_class,
};
use sextant_dom_arena::{Document, NodeId};

const SLOT_NODE_ID_PACKED: u32 = 0; // packs (index: u32, generation: u32) as usize/u64 pointer
const RESERVED_SLOTS: u32 = 1;

fn pack_id(id: NodeId) -> *const std::ffi::c_void {
    let packed = ((id.generation as u64) << 32) | (id.index as u64);
    packed as usize as *const std::ffi::c_void
}

fn unpack_id(ptr: *const std::ffi::c_void) -> NodeId {
    let packed = ptr as usize as u64;
    NodeId {
        index: (packed & 0xffff_ffff) as u32,
        generation: (packed >> 32) as u32,
    }
}

#[derive(Clone, Copy, Default)]
struct MutationFlags {
    break_identity: bool,
    break_component_trace: bool,
    break_listener_trace: bool,
    break_reclaim: bool,
}

fn mutations() -> MutationFlags {
    match std::env::var("MUTATE_B").ok().as_deref() {
        Some("identity") => MutationFlags {
            break_identity: true,
            ..Default::default()
        },
        Some("component") => MutationFlags {
            break_component_trace: true,
            ..Default::default()
        },
        Some("listeners") => MutationFlags {
            break_listener_trace: true,
            ..Default::default()
        },
        Some("reclaim") => MutationFlags {
            break_reclaim: true,
            ..Default::default()
        },
        _ => MutationFlags::default(),
    }
}

struct BridgeState {
    doc: Document,
    /// Weak wrapper table: stores `Box<Heap<*mut JSObject>>` (removed on `finalize`).
    wrappers: HashMap<NodeId, Box<Heap<*mut JSObject>>>,
    /// Listener JS callbacks keyed by `NodeId` and event name, traced from that node's wrapper.
    listeners: HashMap<NodeId, HashMap<String, Vec<Box<Heap<*mut JSObject>>>>>,
    /// Re-entrancy guard for `trace`/`finalize`.
    flags: MutationFlags,
}

impl BridgeState {
    fn new(flags: MutationFlags) -> Self {
        Self {
            doc: Document::new(),
            wrappers: HashMap::new(),
            listeners: HashMap::new(),
            flags,
        }
    }

    fn reclaim_if_unreferenced(&mut self, start: NodeId) -> usize {
        if self.flags.break_reclaim {
            return 0;
        }
        let wrappers = &self.wrappers;
        let reclaimed_nodes = self.doc.connected_component(start);
        let n = self
            .doc
            .reclaim_component_if_unreferenced(start, |nid| wrappers.contains_key(&nid));
        if n > 0 {
            for nid in reclaimed_nodes {
                self.listeners.remove(&nid);
            }
        }
        n
    }
}

thread_local! {
    static STATE: RefCell<Option<BridgeState>> = const { RefCell::new(None) };
}

static LOCK: Mutex<()> = Mutex::new(());

fn with_state<R>(f: impl FnOnce(&mut BridgeState) -> R) -> R {
    STATE.with(|cell| {
        let mut opt = cell.borrow_mut();
        f(opt.as_mut().expect("BridgeState active"))
    })
}

unsafe fn get_wrapper_id(obj: *mut JSObject) -> Option<NodeId> {
    let mut slot = UndefinedValue();
    // SAFETY: Caller verified `obj` is a valid `ARENA_WRAPPER_CLASS` instance.
    unsafe { JS_GetReservedSlot(obj, SLOT_NODE_ID_PACKED, &mut slot) };
    if slot.is_undefined() || slot.is_null() {
        return None;
    }
    Some(unpack_id(slot.to_private()))
}

unsafe fn val_to_node_id(val: Value) -> Option<NodeId> {
    if !val.is_object() {
        return None;
    }
    let obj = val.to_object();
    if obj.is_null() {
        return None;
    }
    // SAFETY: `obj` is rooted in caller's `CallArgs`.
    let clasp = unsafe { get_object_class(obj) };
    if !ptr::eq(clasp, &raw const ARENA_WRAPPER_CLASS) {
        return None;
    }
    // SAFETY: Verified `clasp == ARENA_WRAPPER_CLASS`.
    unsafe { get_wrapper_id(obj) }
}

unsafe extern "C" fn wrapper_trace(trc: *mut JSTracer, obj: *mut JSObject) {
    // SAFETY: SpiderMonkey invokes trace only on valid `ARENA_WRAPPER_CLASS` objects.
    let Some(id) = (unsafe { get_wrapper_id(obj) }) else {
        return;
    };
    STATE.with(|cell| {
        let mut opt = cell.borrow_mut();
        let Some(state) = opt.as_mut() else {
            return;
        };
        // Trace listener callbacks owned by this node.
        if !state.flags.break_listener_trace
            && let Some(map) = state.listeners.get(&id)
        {
            for list in map.values() {
                for cb in list {
                    // SAFETY: `cb` is a live `Heap<*mut JSObject>` traced under active `trc`.
                    unsafe { cb.trace(trc) };
                }
            }
        }
        // Trace all existing wrappers in the same connected DOM component so ANY reachable node
        // keeps its entire detached (or attached) subtree's wrappers alive!
        if !state.flags.break_component_trace {
            let peers = state.doc.connected_component(id);
            for peer_id in peers {
                if peer_id == id {
                    continue;
                }
                if let Some(peer_slot) = state.wrappers.get(&peer_id) {
                    // SAFETY: `peer_slot` is a live `Heap<*mut JSObject>` in the wrapper table;
                    // `Traceable::trace` traces it and updates it in place across compacting GC.
                    unsafe { peer_slot.trace(trc) };
                }
            }
        }
    });
}

unsafe extern "C" fn wrapper_finalize(_fop: *mut mozjs::jsapi::JS::GCContext, obj: *mut JSObject) {
    // SAFETY: SpiderMonkey calls finalize exclusively once per dead wrapper.
    let Some(id) = (unsafe { get_wrapper_id(obj) }) else {
        return;
    };
    STATE.with(|cell| {
        let mut opt = cell.borrow_mut();
        if let Some(state) = opt.as_mut() {
            // Only remove if the table still points to THIS wrapper (guards against break_identity).
            if state.wrappers.get(&id).map(|h| h.get()) == Some(obj) {
                state.wrappers.remove(&id);
            }
            // Drop this node's listener list once its wrapper is gone and reclaim detached component.
            state.listeners.remove(&id);
            state.reclaim_if_unreferenced(id);
        }
    });
    // SAFETY: Clears the reserved slot on the finalizing wrapper.
    unsafe {
        JS_SetReservedSlot(obj, SLOT_NODE_ID_PACKED, &UndefinedValue());
    }
}

static ARENA_WRAPPER_OPS: JSClassOps = JSClassOps {
    addProperty: None,
    delProperty: None,
    enumerate: None,
    newEnumerate: None,
    resolve: None,
    mayResolve: None,
    finalize: Some(wrapper_finalize),
    call: None,
    construct: None,
    trace: Some(wrapper_trace),
};

unsafe extern "C" fn wrapper_moved(obj: *mut JSObject, old: *mut JSObject) -> usize {
    // SAFETY: SpiderMonkey invokes `objectMovedOp` immediately after relocating `old` -> `obj`.
    let Some(id) = (unsafe { get_wrapper_id(obj) }) else {
        return 0;
    };
    STATE.with(|cell| {
        let mut opt = cell.borrow_mut();
        if let Some(state) = opt.as_mut()
            && let Some(slot) = state.wrappers.get(&id)
            && slot.get() == old
        {
            // SAFETY: Updates the stored wrapper pointer to the relocated object address so
            // weak lookups, `finalize`, and `Heap::drop` never see the stale pre-compaction addr.
            slot.set(obj);
        }
    });
    0
}

static ARENA_WRAPPER_EXT: ClassExtension = ClassExtension {
    objectMovedOp: Some(wrapper_moved),
};

static ARENA_WRAPPER_CLASS: JSClass = JSClass {
    name: c"SextantArenaNode".as_ptr(),
    flags: ((RESERVED_SLOTS) << JSCLASS_RESERVED_SLOTS_SHIFT)
        | (JSCLASS_FOREGROUND_FINALIZE & !JSCLASS_BACKGROUND_FINALIZE),
    cOps: &raw const ARENA_WRAPPER_OPS,
    spec: ptr::null(),
    ext: &raw const ARENA_WRAPPER_EXT,
    oOps: ptr::null(),
};

unsafe fn ensure_wrapper_obj(cx: &mut JSContext, id: NodeId) -> *mut JSObject {
    let flags = with_state(|s| s.flags);
    if !flags.break_identity
        && let Some(existing) = with_state(|s| s.wrappers.get(&id).map(|h| h.get()))
    {
        return existing;
    }
    // SAFETY: `cx` is active in a valid realm.
    let obj = unsafe { JS_NewObject(cx, &raw const ARENA_WRAPPER_CLASS) };
    if obj.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: `obj` reserves slot 0 via `ARENA_WRAPPER_CLASS`.
    unsafe {
        JS_SetReservedSlot(obj, SLOT_NODE_ID_PACKED, &PrivateValue(pack_id(id)));
    }
    let heap_obj = Heap::boxed(ptr::null_mut());
    heap_obj.set(obj);
    with_state(|s| {
        s.wrappers.insert(id, heap_obj);
    });
    obj
}

unsafe fn val_to_string(cx: &mut JSContext, val: Value) -> Option<String> {
    if !val.is_string() {
        return None;
    }
    let js_str = NonNull::new(val.to_string())?;
    // SAFETY: `cx` is active and `js_str` is non-null.
    Some(unsafe { mozjs::conversions::jsstr_to_string(cx, js_str) })
}

unsafe extern "C" fn create_node_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    // SAFETY: Valid native frame.
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("cx")) };
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    let tag = if argc >= 1 {
        unsafe { val_to_string(&mut cx, *args.get(0)) }.unwrap_or_else(|| "div".to_owned())
    } else {
        "div".to_owned()
    };
    let id = with_state(|s| s.doc.create_node(tag));
    let obj = unsafe { ensure_wrapper_obj(&mut cx, id) };
    if obj.is_null() {
        return false;
    }
    args.rval().set(ObjectValue(obj));
    true
}

unsafe extern "C" fn append_child_native(
    _cx: *mut RawJSContext,
    argc: u32,
    vp: *mut Value,
) -> bool {
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 2 {
        args.rval().set(UndefinedValue());
        return true;
    }
    let (Some(p), Some(c)) = (unsafe { val_to_node_id(*args.get(0)) }, unsafe {
        val_to_node_id(*args.get(1))
    }) else {
        args.rval().set(UndefinedValue());
        return true;
    };
    with_state(|s| s.doc.append_child(p, c));
    args.rval().set(*args.get(1));
    true
}

unsafe extern "C" fn remove_child_native(
    _cx: *mut RawJSContext,
    argc: u32,
    vp: *mut Value,
) -> bool {
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 2 {
        args.rval().set(UndefinedValue());
        return true;
    }
    let (Some(p), Some(c)) = (unsafe { val_to_node_id(*args.get(0)) }, unsafe {
        val_to_node_id(*args.get(1))
    }) else {
        args.rval().set(UndefinedValue());
        return true;
    };
    with_state(|s| {
        s.doc.remove_child(p, c);
    });
    args.rval().set(*args.get(1));
    true
}

unsafe extern "C" fn parent_node_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("cx")) };
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 1 {
        args.rval().set(NullValue());
        return true;
    }
    let Some(id) = (unsafe { val_to_node_id(*args.get(0)) }) else {
        args.rval().set(NullValue());
        return true;
    };
    let parent = with_state(|s| s.doc.get(id).and_then(|n| n.parent));
    match parent {
        Some(pid) => {
            let obj = unsafe { ensure_wrapper_obj(&mut cx, pid) };
            args.rval().set(ObjectValue(obj));
        }
        None => args.rval().set(NullValue()),
    }
    true
}

unsafe extern "C" fn first_child_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("cx")) };
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 1 {
        args.rval().set(NullValue());
        return true;
    }
    let Some(id) = (unsafe { val_to_node_id(*args.get(0)) }) else {
        args.rval().set(NullValue());
        return true;
    };
    let child = with_state(|s| s.doc.get(id).and_then(|n| n.children.first().copied()));
    match child {
        Some(cid) => {
            let obj = unsafe { ensure_wrapper_obj(&mut cx, cid) };
            args.rval().set(ObjectValue(obj));
        }
        None => args.rval().set(NullValue()),
    }
    true
}

unsafe extern "C" fn tag_name_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("cx")) };
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 1 {
        args.rval().set(NullValue());
        return true;
    }
    let Some(id) = (unsafe { val_to_node_id(*args.get(0)) }) else {
        args.rval().set(NullValue());
        return true;
    };
    let Some(tag) = with_state(|s| s.doc.get(id).map(|n| n.tag.clone())) else {
        args.rval().set(NullValue());
        return true;
    };
    let c_tag = CString::new(tag).expect("c_tag");
    let js_str = unsafe { JS_NewStringCopyZ(&mut cx, c_tag.as_ptr()) };
    args.rval().set(StringValue(unsafe { &*js_str }));
    true
}

unsafe extern "C" fn add_listener_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("cx")) };
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 3 {
        args.rval().set(UndefinedValue());
        return true;
    }
    let Some(id) = (unsafe { val_to_node_id(*args.get(0)) }) else {
        args.rval().set(UndefinedValue());
        return true;
    };
    let Some(ev) = (unsafe { val_to_string(&mut cx, *args.get(1)) }) else {
        args.rval().set(UndefinedValue());
        return true;
    };
    let cb = *args.get(2);
    if !cb.is_object() {
        return true;
    }
    let boxed = Heap::boxed(ptr::null_mut());
    boxed.set(cb.to_object());
    with_state(|s| {
        s.listeners
            .entry(id)
            .or_default()
            .entry(ev)
            .or_default()
            .push(boxed);
    });
    args.rval().set(UndefinedValue());
    true
}

unsafe extern "C" fn dispatch_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("cx")) };
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 2 {
        args.rval().set(BooleanValue(false));
        return true;
    }
    let Some(id) = (unsafe { val_to_node_id(*args.get(0)) }) else {
        args.rval().set(BooleanValue(false));
        return true;
    };
    let Some(ev) = (unsafe { val_to_string(&mut cx, *args.get(1)) }) else {
        args.rval().set(BooleanValue(false));
        return true;
    };
    let this_raw = (*args.get(0)).to_object();
    let cbs: Vec<*mut JSObject> = with_state(|s| {
        s.listeners
            .get(&id)
            .and_then(|m| m.get(&ev))
            .map(|l| l.iter().map(|h| h.get()).collect())
            .unwrap_or_default()
    });
    rooted!(&in(&mut cx) let this_obj = this_raw);
    rooted!(&in(&mut cx) let mut rval = UndefinedValue());
    for cb in cbs {
        rooted!(&in(&mut cx) let cb_val = ObjectValue(cb));
        let ok = unsafe {
            JS_CallFunctionValue(
                &mut cx,
                this_obj.handle(),
                cb_val.handle(),
                &HandleValueArray::empty(),
                rval.handle_mut(),
            )
        };
        if !ok {
            return false;
        }
    }
    args.rval().set(BooleanValue(true));
    true
}

unsafe extern "C" fn live_nodes_native(_cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    let n = with_state(|s| s.doc.live_nodes() as i32);
    args.rval().set(Int32Value(n));
    true
}

unsafe extern "C" fn arena_slots_native(_cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    let n = with_state(|s| s.doc.arena_slots() as i32);
    args.rval().set(Int32Value(n));
    true
}

unsafe extern "C" fn wrapper_count_native(
    _cx: *mut RawJSContext,
    argc: u32,
    vp: *mut Value,
) -> bool {
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    let n = with_state(|s| s.wrappers.len() as i32);
    args.rval().set(Int32Value(n));
    true
}

unsafe extern "C" fn gc_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    unsafe {
        JS_GC(cx, GCReason::API);
        NonIncrementalGC(cx, GCOptions::Shrink, GCReason::API);
    }
    args.rval().set(UndefinedValue());
    true
}

macro_rules! fn_spec {
    ($name:literal, $op:expr, $nargs:expr) => {
        JSFunctionSpec {
            name: JSPropertySpec_Name {
                string_: $name.as_ptr(),
            },
            call: JSNativeWrapper {
                op: Some($op),
                info: ptr::null(),
            },
            nargs: $nargs,
            flags: JSPROP_ENUMERATE as u16,
            selfHostedName: ptr::null(),
        }
    };
}

const FUNCS: &[JSFunctionSpec] = &[
    fn_spec!(c"createNode", create_node_native, 1),
    fn_spec!(c"appendChild", append_child_native, 2),
    fn_spec!(c"removeChild", remove_child_native, 2),
    fn_spec!(c"parentNode", parent_node_native, 1),
    fn_spec!(c"firstChild", first_child_native, 1),
    fn_spec!(c"tagName", tag_name_native, 1),
    fn_spec!(c"addEventListener", add_listener_native, 3),
    fn_spec!(c"dispatchEvent", dispatch_native, 2),
    fn_spec!(c"liveNodes", live_nodes_native, 0),
    fn_spec!(c"arenaSlots", arena_slots_native, 0),
    fn_spec!(c"wrapperCount", wrapper_count_native, 0),
    fn_spec!(c"gc", gc_native, 0),
    JSFunctionSpec::ZERO,
];

fn run_script(engine: &JSEngine, flags: MutationFlags, script: &str) -> Result<bool, &'static str> {
    let _g = LOCK.lock().unwrap_or_else(|p| p.into_inner());
    STATE.with(|c| *c.borrow_mut() = Some(BridgeState::new(flags)));
    let mut rt = Runtime::new(engine.handle());
    let cx = rt.cx();
    #[cfg(feature = "debugmozjs")]
    {
        // SAFETY: `cx.raw_cx()` is the active context; enables SpiderMonkey GC zeal mode 2
        // (frequent collection every 10 allocations) and checks debug assertions.
        let zeal: u8 = std::env::var("SEXTANT_GC_ZEAL")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(2);
        let freq: u32 = std::env::var("SEXTANT_GC_ZEAL_FREQ")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(10);
        unsafe {
            mozjs::jsapi::JS::SetGCZeal(cx.raw_cx(), zeal, freq);
        }
    }
    let result = {
        let options = RealmOptions::default();
        rooted!(&in(cx) let global = unsafe {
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
        let ok = unsafe { JS_DefineFunctions(rcx, global.handle(), FUNCS.as_ptr()) };
        assert!(ok, "define funcs");
        rooted!(&in(rcx) let mut rval = UndefinedValue());
        let copts = CompileOptionsWrapper::new(rcx, c"design_b_sm.js".into(), 1);
        match evaluate_script(rcx, global.handle(), script, rval.handle_mut(), copts) {
            Ok(()) if rval.is_boolean() => Ok(rval.to_boolean()),
            Ok(()) => Err("expected boolean result"),
            Err(()) => Err("JS eval failed"),
        }
    };
    unsafe {
        JS_GC(cx.raw_cx(), GCReason::API);
        JS_GC(cx.raw_cx(), GCReason::API);
    }
    // CRITICAL: Drop all `Heap<*mut JSObject>` handles BEFORE `drop(rt)` so SpiderMonkey's
    // `Heap::drop` write barriers never touch freed GC chunks after runtime teardown.
    STATE.with(|c| *c.borrow_mut() = None);
    drop(rt);
    result
}

fn test_wrapper_identity_and_custom_props(engine: &JSEngine, flags: MutationFlags) {
    let ok = run_script(
        engine,
        flags,
        r#"
        (function() {
            let parent = createNode("section");
            let child = createNode("p");
            child.custom = { answer: 42 };
            appendChild(parent, child);
            globalThis.__p = parent;
            child = null;
            gc();
            gc();
            let c1 = firstChild(globalThis.__p);
            let c2 = firstChild(globalThis.__p);
            return c1 === c2 && c1.custom.answer === 42;
        })();
        "#,
    )
    .expect("eval identity");
    assert!(
        ok,
        "same node must return same wrapper and preserve custom properties across GC"
    );
}

fn test_detached_subtree_stays_alive_and_reclaims(engine: &JSEngine, flags: MutationFlags) {
    let ok = run_script(
        engine,
        flags,
        r#"
        (function() {
            let root = createNode("root");
            let mid = createNode("mid");
            let leaf = createNode("leaf");
            root.secret = "root-secret";
            mid.secret = "mid-secret";
            appendChild(root, mid);
            appendChild(mid, leaf);
            // Keep ONLY leaf reachable in JS!
            globalThis.__leaf = leaf;
            root = null;
            mid = null;
            leaf = null;
            gc();
            gc();
            let m = parentNode(globalThis.__leaf);
            let r = m ? parentNode(m) : null;
            let aliveWhileHeld = (r !== null && r.secret === "root-secret" && m.secret === "mid-secret" && liveNodes() === 3);
            // Now drop ALL JS references to the detached subtree and confirm reclamation.
            m = null;
            r = null;
            globalThis.__leaf = null;
            gc();
            gc();
            return aliveWhileHeld && liveNodes() === 0 && wrapperCount() === 0;
        })();
        "#,
    )
    .expect("eval detached subtree");
    assert!(
        ok,
        "detached subtree must stay alive while any node is reachable, then reclaim to 0"
    );
}

fn test_cycles_through_listeners_and_custom_props(engine: &JSEngine, flags: MutationFlags) {
    let ok = run_script(
        engine,
        flags,
        r#"
        (function() {
            (function setup() {
                let btn = createNode("button");
                btn.clicks = 0;
                const captured = btn;
                let bag = { target: btn };
                btn.bag = bag;
                addEventListener(btn, "click", function() {
                    captured.clicks += 1;
                });
                globalThis.__btn = btn;
            })();
            gc();
            gc();
            dispatchEvent(globalThis.__btn, "click");
            dispatchEvent(globalThis.__btn, "click");
            let fired = (globalThis.__btn.clicks === 2 && globalThis.__btn.bag.target === globalThis.__btn);
            globalThis.__btn = null;
            gc();
            gc();
            return fired && liveNodes() === 0 && wrapperCount() === 0;
        })();
        "#,
    )
    .expect("eval cycles");
    assert!(
        ok,
        "cycles through listeners and custom props must survive while rooted and collect after"
    );
}

fn test_repeated_create_discard_bounded(engine: &JSEngine, flags: MutationFlags) {
    let ok = run_script(
        engine,
        flags,
        r#"
        (function() {
            for (let round = 0; round < 50; round++) {
                let n = createNode("div");
                n.payload = { round: round, self: n };
                n = null;
                if (round % 5 === 0) { gc(); }
            }
            gc();
            gc();
            return liveNodes() === 0 && arenaSlots() < 20;
        })();
        "#,
    )
    .expect("eval bounded growth");
    assert!(
        ok,
        "repeated create/discard must recycle arena slots without unbounded growth"
    );
}

fn test_remove_move_adopt_and_randomized_gc(engine: &JSEngine, flags: MutationFlags) {
    let ok = run_script(
        engine,
        flags,
        r#"
        (function() {
            // Explicit remove + move (reparent) + adopt checks.
            (function explicit() {
                let p1 = createNode("div");
                let p2 = createNode("section");
                let child = createNode("span");
                child.label = "moved-child";
                appendChild(p1, child);
                // Move (reparent) child from p1 to p2.
                appendChild(p2, child);
                if (firstChild(p1) !== null) throw new Error("p1 must no longer own child");
                if (parentNode(child) !== p2) throw new Error("child must belong to p2");
                // Remove child from p2 and adopt into a new root p3.
                removeChild(p2, child);
                if (parentNode(child) !== null) throw new Error("child must be detached");
                let p3 = createNode("article");
                appendChild(p3, child);
                globalThis.__p3 = p3;
            })();
            gc();
            gc();
            let movedOk = firstChild(globalThis.__p3).label === "moved-child";
            globalThis.__p3 = null;
            gc();
            gc();
            if (!movedOk || liveNodes() !== 0) return false;

            // Deterministic randomized tree mutations + forced GC.
            let seed = 0x12345678;
            function nextRand() {
                seed = (seed * 1664525 + 1013904223) >>> 0;
                return seed;
            }
            let pool = [];
            for (let step = 0; step < 250; step++) {
                let op = nextRand() % 5;
                if (op === 0 || pool.length < 3) {
                    let n = createNode("el");
                    n.step = step;
                    pool.push(n);
                } else if (op === 1) {
                    let p = pool[nextRand() % pool.length];
                    let c = pool[nextRand() % pool.length];
                    if (p !== c) appendChild(p, c);
                } else if (op === 2) {
                    let p = pool[nextRand() % pool.length];
                    let c = firstChild(p);
                    if (c) removeChild(p, c);
                } else if (op === 3) {
                    let idx = nextRand() % pool.length;
                    pool.splice(idx, 1);
                } else {
                    let n = pool[nextRand() % pool.length];
                    if (n.step === undefined) return false;
                }
                if (step % 17 === 0) gc();
            }
            pool = null;
            gc();
            gc();
            return liveNodes() === 0 && wrapperCount() === 0;
        })();
        "#,
    )
    .expect("eval remove/move/adopt/randomized");
    assert!(
        ok,
        "remove/move/adopt and randomized tree changes with forced GC must reclaim cleanly"
    );
}

fn main() {
    let flags = mutations();
    let engine = JSEngine::init().expect("SpiderMonkey JSEngine initialized");

    let tests: &[(&str, fn(&JSEngine, MutationFlags))] = &[
        (
            "same_node_returns_same_wrapper_and_custom_props_survive_gc",
            test_wrapper_identity_and_custom_props,
        ),
        (
            "detached_subtree_stays_alive_and_reclaims",
            test_detached_subtree_stays_alive_and_reclaims,
        ),
        (
            "cycles_through_listeners_and_custom_props_collected",
            test_cycles_through_listeners_and_custom_props,
        ),
        (
            "repeated_create_discard_bounded",
            test_repeated_create_discard_bounded,
        ),
        (
            "remove_move_adopt_and_randomized_gc",
            test_remove_move_adopt_and_randomized_gc,
        ),
    ];

    for (name, f) in tests {
        f(&engine, flags);
        println!("test spidermonkey::{name} ... ok");
    }

    drop(engine);
    println!("design_b_spidermonkey: {} passed; 0 failed", tests.len());
}
