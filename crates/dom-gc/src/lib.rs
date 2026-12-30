//! M1 SpiderMonkey (`mozjs`) DOM object lifetime and tracing GC prototype.
//!
//! Ownership model:
//! - Each [`DomNode`] is heap-allocated (`Box<DomNode>`) and exclusively owned by its
//!   SpiderMonkey wrapper `JSObject` via reserved slot [`DOM_NODE_SLOT`].
//! - All Rust-to-JS edges stored inside [`DomNode`] (`parent`, `children`, `listeners`) are
//!   wrapped in `Box<Heap<*mut JSObject>>` and visited in [`dom_node_trace`] so SpiderMonkey's
//!   tracing GC sees the full object graph, preserves live subtrees, and collects arbitrary
//!   JS ↔ DOM and DOM ↔ DOM reference cycles.
//! - [`dom_node_finalize`] reclaims the `Box<DomNode>` only after SpiderMonkey proves the
//!   wrapper `JSObject` is unreachable, ensuring detached nodes and their custom properties
//!   survive GC while JS holds a reference, and guaranteeing zero dangling pointers.

use std::collections::HashMap;
use std::ffi::CString;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

use mozjs::context::{JSContext, RawJSContext};
use mozjs::gc::Traceable;
use mozjs::glue::JS_GetReservedSlot;
use mozjs::jsapi::JS::{GCOptions, NonIncrementalGC};
use mozjs::jsapi::{
    CallArgs, GCReason, HandleValueArray, Heap, JS_GC, JS_SetReservedSlot,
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
    CompileOptionsWrapper, HandleObject, JSEngine, RealmOptions, Runtime, SIMPLE_GLOBAL_CLASS,
    evaluate_script, get_object_class,
};

/// Reserved slot index storing the owning raw `*mut DomNode` pointer.
const DOM_NODE_SLOT: u32 = 0;

/// Number of reserved slots allocated on each DOM wrapper `JSObject`.
const DOM_CLASS_RESERVED_SLOTS: u32 = 1;

/// Process-wide live DOM node count used for leak assertions across tests.
static LIVE_DOM_NODES: AtomicUsize = AtomicUsize::new(0);

/// Serializes SpiderMonkey test/runtime usage because `JSEngine` initialization is process-global
/// and `LIVE_DOM_NODES` tracks exact allocations across a single active runtime.
static RUNTIME_LOCK: Mutex<()> = Mutex::new(());

/// Returns the current number of allocated, un-finalized [`DomNode`] instances.
#[must_use]
pub fn live_dom_nodes() -> usize {
    LIVE_DOM_NODES.load(Ordering::SeqCst)
}

/// Rust-side DOM node state owned by a SpiderMonkey wrapper `JSObject`.
struct DomNode {
    tag: String,
    parent: Option<Box<Heap<*mut JSObject>>>,
    children: Vec<Box<Heap<*mut JSObject>>>,
    listeners: HashMap<String, Vec<Box<Heap<*mut JSObject>>>>,
}

impl DomNode {
    fn new(tag: String) -> Self {
        LIVE_DOM_NODES.fetch_add(1, Ordering::SeqCst);
        Self {
            tag,
            parent: None,
            children: Vec::new(),
            listeners: HashMap::new(),
        }
    }
}

impl Drop for DomNode {
    fn drop(&mut self) {
        LIVE_DOM_NODES.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Returns a boxed `Heap<*mut JSObject>` with its write-barrier initialized to `obj`.
fn new_heap_obj(obj: *mut JSObject) -> Box<Heap<*mut JSObject>> {
    let boxed = Heap::boxed(ptr::null_mut());
    boxed.set(obj);
    boxed
}

/// Retrieves the `*mut DomNode` stored in `obj`'s reserved slot, if `obj` is a DOM wrapper.
///
/// # Safety
/// Caller must ensure `obj` is a valid, non-null `JSObject` whose class is [`DOM_NODE_CLASS`]
/// and that no conflicting mutable reference to the same `DomNode` is currently live.
unsafe fn get_dom_node_ptr(obj: *mut JSObject) -> *mut DomNode {
    let mut slot = UndefinedValue();
    // SAFETY: Caller guarantees `obj` is a valid DOM wrapper with reserved slot `DOM_NODE_SLOT`.
    unsafe { JS_GetReservedSlot(obj, DOM_NODE_SLOT, &mut slot) };
    if slot.is_undefined() || slot.is_null() {
        return ptr::null_mut();
    }
    slot.to_private().cast_mut().cast::<DomNode>()
}

/// Checks whether `obj` is an instance of [`DOM_NODE_CLASS`].
///
/// # Safety
/// Caller must ensure `obj` is a valid, non-null `JSObject`.
unsafe fn is_dom_wrapper(obj: *mut JSObject) -> bool {
    // SAFETY: `get_object_class` inspects the object's immutable class descriptor.
    let clasp = unsafe { get_object_class(obj) };
    ptr::eq(clasp, &raw const DOM_NODE_CLASS)
}

/// SpiderMonkey `trace` hook: visits every JS edge owned by a [`DomNode`].
///
/// # Safety
/// Invoked by SpiderMonkey's GC with a valid `trc` and live DOM wrapper `obj`.
unsafe extern "C" fn dom_node_trace(trc: *mut JSTracer, obj: *mut JSObject) {
    // SAFETY: SpiderMonkey only calls this hook on instances of `DOM_NODE_CLASS`.
    let node_ptr = unsafe { get_dom_node_ptr(obj) };
    if node_ptr.is_null() {
        return;
    }
    // SAFETY: `node_ptr` points to a live `DomNode` owned exclusively by `obj`, and GC tracing
    // has exclusive access to the heap graph while scanning.
    let node = unsafe { &*node_ptr };
    if let Some(parent) = &node.parent {
        // SAFETY: `parent` is a live `Heap<*mut JSObject>` traced under the active `JSTracer`.
        unsafe { parent.trace(trc) };
    }
    for child in &node.children {
        // SAFETY: Each `child` is a live `Heap<*mut JSObject>` traced under the active `JSTracer`.
        unsafe { child.trace(trc) };
    }
    for list in node.listeners.values() {
        for callback in list {
            // SAFETY: Each `callback` is a live `Heap<*mut JSObject>` traced under `trc`.
            unsafe { callback.trace(trc) };
        }
    }
}

/// SpiderMonkey `finalize` hook: frees the owned `Box<DomNode>` when the wrapper is collected.
///
/// # Safety
/// Invoked exactly once by SpiderMonkey's GC after `obj` becomes unreachable.
unsafe extern "C" fn dom_node_finalize(_fop: *mut mozjs::jsapi::JS::GCContext, obj: *mut JSObject) {
    // SAFETY: SpiderMonkey guarantees exclusive access during finalization of `obj`.
    let node_ptr = unsafe { get_dom_node_ptr(obj) };
    if node_ptr.is_null() {
        return;
    }
    // SAFETY: `obj` took ownership via `Box::into_raw` in `create_node_native` and finalize runs
    // at most once, so reconstructing the `Box` frees it cleanly without double-free or UAF.
    unsafe {
        drop(Box::from_raw(node_ptr));
        JS_SetReservedSlot(obj, DOM_NODE_SLOT, &UndefinedValue());
    }
}

static DOM_NODE_CLASS_OPS: JSClassOps = JSClassOps {
    addProperty: None,
    delProperty: None,
    enumerate: None,
    newEnumerate: None,
    resolve: None,
    mayResolve: None,
    finalize: Some(dom_node_finalize),
    call: None,
    construct: None,
    trace: Some(dom_node_trace),
};

static DOM_NODE_CLASS: JSClass = JSClass {
    name: c"SextantDomNode".as_ptr(),
    // Foreground finalization keeps `DomNode::drop` deterministic on the JS/main thread.
    flags: ((DOM_CLASS_RESERVED_SLOTS) << JSCLASS_RESERVED_SLOTS_SHIFT)
        | (JSCLASS_FOREGROUND_FINALIZE & !JSCLASS_BACKGROUND_FINALIZE),
    cOps: &raw const DOM_NODE_CLASS_OPS,
    spec: ptr::null(),
    ext: ptr::null(),
    oOps: ptr::null(),
};

/// Reads a JS string argument as a Rust `String`.
///
/// # Safety
/// `cx` must be valid and `val` must be a JS value from `cx`'s active realm.
unsafe fn value_to_string(cx: &mut JSContext, val: Value) -> Option<String> {
    if !val.is_string() {
        return None;
    }
    let js_str = NonNull::new(val.to_string())?;
    // SAFETY: `cx` is active and `js_str` is a valid non-null `JSString`.
    Some(unsafe { mozjs::conversions::jsstr_to_string(cx, js_str) })
}

/// Extracts a valid DOM wrapper pointer from a JS `Value`.
///
/// # Safety
/// `val` must be rooted by the caller's `CallArgs` frame for the duration of the native call.
unsafe fn value_to_dom_pair(val: Value) -> Option<(*mut JSObject, *mut DomNode)> {
    if !val.is_object() {
        return None;
    }
    let obj = val.to_object();
    if obj.is_null() {
        return None;
    }
    // SAFETY: `obj` is a non-null JSObject rooted by `CallArgs`.
    if unsafe { !is_dom_wrapper(obj) } {
        return None;
    }
    // SAFETY: Verified `obj`'s class is `DOM_NODE_CLASS`.
    let ptr = unsafe { get_dom_node_ptr(obj) };
    if ptr.is_null() {
        return None;
    }
    Some((obj, ptr))
}

unsafe extern "C" fn create_node_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    // SAFETY: SpiderMonkey passes valid `cx`, `argc`, and `vp` for the duration of this call.
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("non-null JSContext")) };
    // SAFETY: `vp` and `argc` are valid for this native frame.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    let tag = if argc >= 1 {
        // SAFETY: `args.get(0)` is rooted inside `CallArgs`.
        unsafe { value_to_string(&mut cx, *args.get(0)) }.unwrap_or_else(|| "div".to_owned())
    } else {
        "div".to_owned()
    };

    // SAFETY: `cx` is in an active realm; creates a fresh ordinary object with `DOM_NODE_CLASS`.
    let obj = unsafe { JS_NewObject(&mut cx, &raw const DOM_NODE_CLASS) };
    if obj.is_null() {
        return false;
    }
    let node_ptr = Box::into_raw(Box::new(DomNode::new(tag)));
    // SAFETY: `obj` was just allocated with `DOM_NODE_CLASS`, which reserves `DOM_NODE_SLOT`.
    // Ownership of `node_ptr` transfers to `obj` and will be freed in `dom_node_finalize`.
    unsafe {
        JS_SetReservedSlot(obj, DOM_NODE_SLOT, &PrivateValue(node_ptr.cast()));
    }
    args.rval().set(ObjectValue(obj));
    true
}

unsafe extern "C" fn append_child_native(
    _cx: *mut RawJSContext,
    argc: u32,
    vp: *mut Value,
) -> bool {
    // SAFETY: SpiderMonkey passes valid `argc` and `vp`.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 2 {
        args.rval().set(UndefinedValue());
        return true;
    }
    // SAFETY: Both arguments are rooted in `CallArgs`.
    let (Some((parent_obj, parent_ptr)), Some((child_obj, child_ptr))) =
        (unsafe { value_to_dom_pair(*args.get(0)) }, unsafe {
            value_to_dom_pair(*args.get(1))
        })
    else {
        args.rval().set(UndefinedValue());
        return true;
    };
    if ptr::eq(parent_ptr, child_ptr) {
        args.rval().set(UndefinedValue());
        return true;
    }

    // SAFETY: `parent_ptr` and `child_ptr` are distinct live `DomNode` allocations owned by
    // their respective rooted wrappers; no other `&mut DomNode` exists during this call.
    unsafe {
        (*parent_ptr).children.push(new_heap_obj(child_obj));
        (*child_ptr).parent = Some(new_heap_obj(parent_obj));
    }
    args.rval().set(ObjectValue(child_obj));
    true
}

unsafe extern "C" fn remove_child_native(
    _cx: *mut RawJSContext,
    argc: u32,
    vp: *mut Value,
) -> bool {
    // SAFETY: SpiderMonkey passes valid `argc` and `vp`.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 2 {
        args.rval().set(UndefinedValue());
        return true;
    }
    // SAFETY: Both arguments are rooted in `CallArgs`.
    let (Some((_parent_obj, parent_ptr)), Some((child_obj, child_ptr))) =
        (unsafe { value_to_dom_pair(*args.get(0)) }, unsafe {
            value_to_dom_pair(*args.get(1))
        })
    else {
        args.rval().set(UndefinedValue());
        return true;
    };

    // SAFETY: Both pointers refer to live `DomNode` allocations owned by rooted wrappers.
    unsafe {
        (*parent_ptr).children.retain(|c| c.get() != child_obj);
        if !ptr::eq(parent_ptr, child_ptr) {
            (*child_ptr).parent = None;
        }
    }
    args.rval().set(ObjectValue(child_obj));
    true
}

unsafe extern "C" fn tag_name_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    // SAFETY: SpiderMonkey passes valid `cx`, `argc`, and `vp`.
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("non-null JSContext")) };
    // SAFETY: `vp` and `argc` are valid for this native frame.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 1 {
        args.rval().set(NullValue());
        return true;
    }
    // SAFETY: Argument 0 is rooted in `CallArgs`.
    let Some((_obj, node_ptr)) = (unsafe { value_to_dom_pair(*args.get(0)) }) else {
        args.rval().set(NullValue());
        return true;
    };
    // SAFETY: `node_ptr` is live and read-only for the duration of copying the tag name.
    let tag = unsafe { (*node_ptr).tag.clone() };
    let Ok(c_tag) = CString::new(tag) else {
        args.rval().set(NullValue());
        return true;
    };
    // SAFETY: `cx` is active and `c_tag` is a valid NUL-terminated UTF-8 string.
    let js_str = unsafe { JS_NewStringCopyZ(&mut cx, c_tag.as_ptr()) };
    if js_str.is_null() {
        return false;
    }
    // SAFETY: `js_str` was just verified non-null and is returned immediately in `rval`.
    args.rval().set(StringValue(unsafe { &*js_str }));
    true
}

unsafe extern "C" fn add_event_listener_native(
    cx: *mut RawJSContext,
    argc: u32,
    vp: *mut Value,
) -> bool {
    // SAFETY: SpiderMonkey passes valid `cx`, `argc`, and `vp`.
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("non-null JSContext")) };
    // SAFETY: `vp` and `argc` are valid for this native frame.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 3 {
        args.rval().set(UndefinedValue());
        return true;
    }
    // SAFETY: All three arguments are rooted in `CallArgs`.
    let Some((_obj, node_ptr)) = (unsafe { value_to_dom_pair(*args.get(0)) }) else {
        args.rval().set(UndefinedValue());
        return true;
    };
    let Some(event_name) = (unsafe { value_to_string(&mut cx, *args.get(1)) }) else {
        args.rval().set(UndefinedValue());
        return true;
    };
    let cb_val = *args.get(2);
    if !cb_val.is_object() {
        args.rval().set(UndefinedValue());
        return true;
    }
    let cb_obj = cb_val.to_object();
    // SAFETY: `node_ptr` is live and exclusively borrowed inside this native call.
    unsafe {
        (*node_ptr)
            .listeners
            .entry(event_name)
            .or_default()
            .push(new_heap_obj(cb_obj));
    }
    args.rval().set(UndefinedValue());
    true
}

unsafe extern "C" fn dispatch_event_native(
    cx: *mut RawJSContext,
    argc: u32,
    vp: *mut Value,
) -> bool {
    // SAFETY: SpiderMonkey passes valid `cx`, `argc`, and `vp`.
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("non-null JSContext")) };
    // SAFETY: `vp` and `argc` are valid for this native frame.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 2 {
        args.rval().set(BooleanValue(false));
        return true;
    }
    // SAFETY: Arguments are rooted in `CallArgs`.
    let Some((node_obj, node_ptr)) = (unsafe { value_to_dom_pair(*args.get(0)) }) else {
        args.rval().set(BooleanValue(false));
        return true;
    };
    let Some(event_name) = (unsafe { value_to_string(&mut cx, *args.get(1)) }) else {
        args.rval().set(BooleanValue(false));
        return true;
    };

    // Snapshot listener pointers before calling into JS so re-entrant mutations are safe.
    // SAFETY: `node_ptr` is live; callbacks are still rooted by `node_obj`'s traced `listeners`.
    let callbacks: Vec<*mut JSObject> = unsafe {
        (*node_ptr)
            .listeners
            .get(&event_name)
            .map(|list| list.iter().map(|h| h.get()).collect())
            .unwrap_or_default()
    };

    rooted!(&in(&mut cx) let this_obj = node_obj);
    rooted!(&in(&mut cx) let mut rval = UndefinedValue());
    for cb in callbacks {
        rooted!(&in(&mut cx) let cb_val = ObjectValue(cb));
        let handle_args = HandleValueArray::empty();
        // SAFETY: `cx`, `this_obj`, `cb_val`, and `rval` are properly rooted in `cx`.
        let ok = unsafe {
            JS_CallFunctionValue(
                &mut cx,
                this_obj.handle(),
                cb_val.handle(),
                &handle_args,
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
    // SAFETY: SpiderMonkey passes valid `argc` and `vp`.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    let count = i32::try_from(live_dom_nodes()).unwrap_or(i32::MAX);
    args.rval().set(Int32Value(count));
    true
}

unsafe extern "C" fn parent_node_native(_cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    // SAFETY: SpiderMonkey passes valid `argc` and `vp`.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    if argc < 1 {
        args.rval().set(NullValue());
        return true;
    }
    // SAFETY: Argument 0 is rooted in `CallArgs`.
    let Some((_obj, node_ptr)) = (unsafe { value_to_dom_pair(*args.get(0)) }) else {
        args.rval().set(NullValue());
        return true;
    };
    // SAFETY: `node_ptr` is live and read-only during this lookup.
    match unsafe { (*node_ptr).parent.as_ref().map(|p| p.get()) } {
        Some(parent_obj) if !parent_obj.is_null() => args.rval().set(ObjectValue(parent_obj)),
        _ => args.rval().set(NullValue()),
    }
    true
}

unsafe extern "C" fn gc_shrink_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    // SAFETY: SpiderMonkey passes valid `cx`, `argc`, and `vp`.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    // SAFETY: `cx` is the active `RawJSContext`; `NonIncrementalGC` with `GCOptions::Shrink`
    // triggers a full shrinking/compacting garbage collection.
    unsafe { NonIncrementalGC(cx, GCOptions::Shrink, GCReason::API) };
    args.rval().set(UndefinedValue());
    true
}

unsafe extern "C" fn gc_native(cx: *mut RawJSContext, argc: u32, vp: *mut Value) -> bool {
    // SAFETY: SpiderMonkey passes valid `cx`, `argc`, and `vp`.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    // SAFETY: `cx` is the active `RawJSContext`; `JS_GC` triggers a full synchronous GC.
    unsafe { JS_GC(cx, GCReason::API) };
    args.rval().set(UndefinedValue());
    true
}

const DOM_FUNCTIONS: &[JSFunctionSpec] = &[
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"createNode".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(create_node_native),
            info: ptr::null(),
        },
        nargs: 1,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"appendChild".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(append_child_native),
            info: ptr::null(),
        },
        nargs: 2,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"removeChild".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(remove_child_native),
            info: ptr::null(),
        },
        nargs: 2,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"tagName".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(tag_name_native),
            info: ptr::null(),
        },
        nargs: 1,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"addEventListener".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(add_event_listener_native),
            info: ptr::null(),
        },
        nargs: 3,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"dispatchEvent".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(dispatch_event_native),
            info: ptr::null(),
        },
        nargs: 2,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"liveNodes".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(live_nodes_native),
            info: ptr::null(),
        },
        nargs: 0,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"parentNode".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(parent_node_native),
            info: ptr::null(),
        },
        nargs: 1,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"gcShrink".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(gc_shrink_native),
            info: ptr::null(),
        },
        nargs: 0,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"gc".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(gc_native),
            info: ptr::null(),
        },
        nargs: 0,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec::ZERO,
];

/// Active page execution scope bound to a single SpiderMonkey global/realm.
pub struct Page<'a> {
    cx: &'a mut JSContext,
    global: HandleObject<'a>,
}

/// Initializes the process-global SpiderMonkey engine.
///
/// SpiderMonkey allows initializing the engine once per process; drop the returned [`JSEngine`]
/// only after every [`DomRuntime`] created from its handle has been dropped.
pub fn init_engine() -> Result<JSEngine, &'static str> {
    JSEngine::init().map_err(|_| "failed to initialize SpiderMonkey JSEngine")
}

/// Manages a SpiderMonkey runtime for M1 DOM lifetime testing.
pub struct DomRuntime {
    runtime: Runtime,
    _guard: MutexGuard<'static, ()>,
}

impl DomRuntime {
    /// Creates a new SpiderMonkey runtime attached to `engine`.
    pub fn new(engine: &JSEngine) -> Self {
        let guard = RUNTIME_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let runtime = Runtime::new(engine.handle());
        Self {
            runtime,
            _guard: guard,
        }
    }

    /// Creates a fresh page global/realm, runs `f`, then drops the global and forces full GC.
    pub fn with_page<F>(&mut self, f: F)
    where
        F: FnOnce(&mut Page<'_>),
    {
        let cx = self.runtime.cx();
        {
            let options = RealmOptions::default();
            rooted!(&in(cx) let global = unsafe {
                // SAFETY: `cx` is the active context of `self.runtime`; `SIMPLE_GLOBAL_CLASS` is
                // the standard `mozjs` global class with valid default options.
                JS_NewGlobalObject(
                    cx,
                    &SIMPLE_GLOBAL_CLASS,
                    ptr::null_mut(),
                    OnNewGlobalHookOption::FireOnNewGlobalHook,
                    &*options,
                )
            });
            let global_nn = NonNull::new(global.get()).expect("failed to create global object");

            let mut realm = AutoRealm::new(cx, global_nn);
            let realm_cx = &mut *realm;
            // SAFETY: `global` is rooted and `realm` entered its compartment; `DOM_FUNCTIONS` is
            // terminated with `JSFunctionSpec::ZERO`.
            let defined =
                unsafe { JS_DefineFunctions(realm_cx, global.handle(), DOM_FUNCTIONS.as_ptr()) };
            assert!(defined, "failed to define DOM prototype functions");

            let mut page = Page {
                cx: realm_cx,
                global: global.handle(),
            };
            f(&mut page);
        }

        // Whole-page teardown: global root is dropped above; force full GCs so every unreachable
        // wrapper, cycle, detached subtree, and listener is finalized.
        // SAFETY: `cx.raw_cx()` is valid and no realm-local `AutoRealm` remains active.
        unsafe {
            JS_GC(cx.raw_cx(), GCReason::API);
            JS_GC(cx.raw_cx(), GCReason::API);
        }
    }
}

/// Evaluates `script` inside `page` and returns the integer result.
pub fn eval_i32(page: &mut Page<'_>, script: &str) -> Result<i32, &'static str> {
    let cx = &mut *page.cx;
    rooted!(&in(cx) let mut rval = UndefinedValue());
    let options = CompileOptionsWrapper::new(cx, c"sextant-m1.js".into(), 1);
    evaluate_script(cx, page.global, script, rval.handle_mut(), options)
        .map_err(|_| "JS evaluation failed")?;
    if rval.is_int32() {
        Ok(rval.to_int32())
    } else if rval.is_double() {
        Ok(rval.to_double() as i32)
    } else {
        Err("expected numeric JS result")
    }
}

/// Evaluates `script` inside `page` and returns the boolean result.
pub fn eval_bool(page: &mut Page<'_>, script: &str) -> Result<bool, &'static str> {
    let cx = &mut *page.cx;
    rooted!(&in(cx) let mut rval = UndefinedValue());
    let options = CompileOptionsWrapper::new(cx, c"sextant-m1.js".into(), 1);
    evaluate_script(cx, page.global, script, rval.handle_mut(), options)
        .map_err(|_| "JS evaluation failed")?;
    if rval.is_boolean() {
        Ok(rval.to_boolean())
    } else {
        Err("expected boolean JS result")
    }
}
