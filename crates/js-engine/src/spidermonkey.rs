//! SpiderMonkey (`mozjs 0.29.2`) backend implementing [`crate::JsEngine`].
//!
//! Each [`WorldId`] gets its own SpiderMonkey global/realm (`JS_NewGlobalObject`) with
//! separate `globalThis` and built-in intrinsics (`Array.prototype`, etc.) while sharing the
//! same Rust-owned [`sextant_dom_arena::Document`] arena.
//!
//! Follows ADR-0006's teardown invariant: all `Heap<*mut JSObject>` entries are dropped
//! **before** `Runtime` is dropped so write barriers never touch freed GC chunks.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::{self, NonNull};

use mozjs::context::{JSContext, RawJSContext};
use mozjs::jsapi::{
    CallArgs, GCReason, JS_GC, JSFunctionSpec, JSNativeWrapper, JSPROP_ENUMERATE,
    JSPropertySpec_Name, OnNewGlobalHookOption, Value,
};
use mozjs::jsval::{Int32Value, ObjectValue, UndefinedValue};
use mozjs::realm::AutoRealm;
use mozjs::rooted;
use mozjs::rust::wrappers2::{
    AddRawValueRoot, JS_DefineFunctions, JS_NewGlobalObject, RemoveRawValueRoot,
};
use mozjs::rust::{
    CompileOptionsWrapper, JSEngine, RealmOptions, Runtime, SIMPLE_GLOBAL_CLASS, evaluate_script,
};
use sextant_core::{JsEngineKind, Platform, RuntimeConfig};
use sextant_dom_arena::Document;

use crate::{JsEngine, JsError, JsValue, WorldId};

thread_local! {
    /// Active document pointer bound for the duration of a synchronous `eval_in_world` call.
    ///
    /// SpiderMonkey native callbacks are `extern "C"` without a closure environment, so this
    /// scoped thread-local lets `domNodeCount` / `domCreateNode` access the engine's own
    /// `Document` without any global mutable singleton.
    static ACTIVE_DOC: RefCell<*mut Document> = const { RefCell::new(ptr::null_mut()) };
}

struct ActiveDocGuard;

impl ActiveDocGuard {
    fn enter(doc: &mut Document) -> Self {
        ACTIVE_DOC.with(|cell| {
            *cell.borrow_mut() = ptr::from_mut(doc);
        });
        Self
    }
}

impl Drop for ActiveDocGuard {
    fn drop(&mut self) {
        ACTIVE_DOC.with(|cell| {
            *cell.borrow_mut() = ptr::null_mut();
        });
    }
}

unsafe fn with_active_doc<R>(f: impl FnOnce(&mut Document) -> R) -> Option<R> {
    ACTIVE_DOC.with(|cell| {
        let ptr = *cell.borrow();
        if ptr.is_null() {
            return None;
        }
        // SAFETY: `ActiveDocGuard` ensures `ptr` points to a live `&mut Document` for the
        // entire synchronous `evaluate_script` call, and these DOM helpers never re-enter JS.
        Some(f(unsafe { &mut *ptr }))
    })
}

unsafe extern "C" fn dom_node_count_native(
    _cx: *mut RawJSContext,
    argc: u32,
    vp: *mut Value,
) -> bool {
    // SAFETY: SpiderMonkey passes valid `argc` and `vp` for a native call.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    // SAFETY: Runs synchronously inside `ActiveDocGuard` without re-entering JS.
    let count =
        unsafe { with_active_doc(|doc| i32::try_from(doc.live_nodes()).unwrap_or(i32::MAX)) }
            .unwrap_or(0);
    args.rval().set(Int32Value(count));
    true
}

unsafe extern "C" fn dom_create_node_native(
    cx: *mut RawJSContext,
    argc: u32,
    vp: *mut Value,
) -> bool {
    // SAFETY: SpiderMonkey passes valid `cx`, `argc`, and `vp`.
    let mut cx = unsafe { JSContext::from_ptr(NonNull::new(cx).expect("non-null JSContext")) };
    // SAFETY: Valid native frame.
    let args = unsafe { CallArgs::from_vp(vp, argc) };
    let tag = if argc >= 1 && (*args.get(0)).is_string() {
        let s = (*args.get(0)).to_string();
        if let Some(nn) = NonNull::new(s) {
            // SAFETY: `cx` is active and `nn` is a valid non-null `JSString`.
            unsafe { mozjs::conversions::jsstr_to_string(&cx, nn) }
        } else {
            "div".to_owned()
        }
    } else {
        "div".to_owned()
    };
    let _ = &mut cx;
    // SAFETY: Runs synchronously inside `ActiveDocGuard` without re-entering JS.
    let idx = unsafe { with_active_doc(|doc| doc.create_node(tag).index) }.unwrap_or(0);
    args.rval().set(Int32Value(idx as i32));
    true
}

const SM_DOM_FUNCTIONS: &[JSFunctionSpec] = &[
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"domNodeCount".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(dom_node_count_native),
            info: ptr::null(),
        },
        nargs: 0,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec {
        name: JSPropertySpec_Name {
            string_: c"domCreateNode".as_ptr(),
        },
        call: JSNativeWrapper {
            op: Some(dom_create_node_native),
            info: ptr::null(),
        },
        nargs: 1,
        flags: JSPROP_ENUMERATE as u16,
        selfHostedName: ptr::null(),
    },
    JSFunctionSpec::ZERO,
];

/// SpiderMonkey (`mozjs`) backend implementing [`JsEngine`].
///
/// Each world global is stored in a heap-allocated [`Value`] rooted with `AddRawValueRoot` so
/// SpiderMonkey's GC preserves every realm global and updates it across compacting collections.
/// [`Drop`] unroots every world via `RemoveRawValueRoot` **before** `runtime` drops.
pub struct SpiderMonkeyEngine {
    worlds: HashMap<WorldId, Box<Value>>,
    document: Document,
    runtime: Runtime,
    jit_enabled: bool,
}

impl Drop for SpiderMonkeyEngine {
    fn drop(&mut self) {
        let cx = self.runtime.cx();
        for (_, mut val_box) in self.worlds.drain() {
            // SAFETY: `val_box` was registered via `AddRawValueRoot` on this `cx` and is still
            // pinned at the same heap address until `val_box` drops right after this call.
            unsafe {
                RemoveRawValueRoot(cx, ptr::from_mut(&mut *val_box));
            }
        }
    }
}

impl SpiderMonkeyEngine {
    /// Creates a new SpiderMonkey engine attached to an already-initialized [`JSEngine`].
    ///
    /// SpiderMonkey's `JS_Init()` / `JS_ShutDown()` contract allows only one `JSEngine` per
    /// process; callers hold the `JSEngine` and drop it after all `SpiderMonkeyEngine`s exit.
    pub fn new(
        js_engine: &JSEngine,
        config: RuntimeConfig,
        platform: Platform,
    ) -> Result<Self, JsError> {
        if config.js_engine != JsEngineKind::SpiderMonkey {
            return Err(JsError::InvalidConfig(format!(
                "expected spidermonkey backend, got {}",
                config.js_engine
            )));
        }
        config
            .validate_for(platform)
            .map_err(|msg| JsError::InvalidConfig(msg.to_owned()))?;
        let runtime = Runtime::new(js_engine.handle());
        let mut engine = Self {
            worlds: HashMap::new(),
            document: Document::new(),
            runtime,
            jit_enabled: config.jit_enabled,
        };
        engine.create_world(WorldId::MAIN_WORLD)?;
        Ok(engine)
    }
}

fn convert_sm_value(cx: &JSContext, val: Value) -> JsValue {
    if val.is_undefined() {
        JsValue::Undefined
    } else if val.is_null() {
        JsValue::Null
    } else if val.is_boolean() {
        JsValue::Bool(val.to_boolean())
    } else if val.is_int32() {
        JsValue::Int(val.to_int32())
    } else if val.is_double() {
        JsValue::Float(val.to_double())
    } else if val.is_string() {
        if let Some(nn) = NonNull::new(val.to_string()) {
            // SAFETY: `cx` is active in the evaluated realm and `nn` is a valid `JSString`.
            let s = unsafe { mozjs::conversions::jsstr_to_string(cx, nn) };
            JsValue::String(s)
        } else {
            JsValue::String(String::new())
        }
    } else {
        JsValue::Undefined
    }
}

impl JsEngine for SpiderMonkeyEngine {
    fn engine_kind(&self) -> JsEngineKind {
        JsEngineKind::SpiderMonkey
    }

    fn jit_enabled(&self) -> bool {
        self.jit_enabled
    }

    fn create_world(&mut self, world: WorldId) -> Result<(), JsError> {
        if self.worlds.contains_key(&world) {
            return Ok(());
        }
        let cx = self.runtime.cx();
        let options = RealmOptions::default();
        // SAFETY: `cx` is the active context of `self.runtime`; `SIMPLE_GLOBAL_CLASS` is valid.
        rooted!(&in(cx) let global = unsafe {
            JS_NewGlobalObject(
                cx,
                &SIMPLE_GLOBAL_CLASS,
                ptr::null_mut(),
                OnNewGlobalHookOption::FireOnNewGlobalHook,
                &*options,
            )
        });
        let Some(global_nn) = NonNull::new(global.get()) else {
            return Err(JsError::RuntimeFailure(
                "failed to create SpiderMonkey realm global".to_owned(),
            ));
        };
        {
            let mut realm = AutoRealm::new(cx, global_nn);
            let rcx = &mut *realm;
            // SAFETY: `global` is rooted in `realm` and `SM_DOM_FUNCTIONS` is zero-terminated.
            let ok = unsafe { JS_DefineFunctions(rcx, global.handle(), SM_DOM_FUNCTIONS.as_ptr()) };
            if !ok {
                return Err(JsError::RuntimeFailure(
                    "failed to define DOM helpers on SpiderMonkey realm".to_owned(),
                ));
            }
        }
        let mut val_box = Box::new(ObjectValue(global.get()));
        // SAFETY: `val_box` lives on the heap at a stable address until unrooted in `Drop`.
        let rooted_ok = unsafe {
            AddRawValueRoot(
                cx,
                ptr::from_mut(&mut *val_box),
                c"sextant_world_global".as_ptr(),
            )
        };
        if !rooted_ok {
            return Err(JsError::RuntimeFailure(
                "failed to root SpiderMonkey realm global".to_owned(),
            ));
        }
        self.worlds.insert(world, val_box);
        Ok(())
    }

    fn eval_in_world(&mut self, world: WorldId, script: &str) -> Result<JsValue, JsError> {
        let global_ptr = self
            .worlds
            .get(&world)
            .map(|v| v.to_object())
            .ok_or(JsError::WorldNotFound(world))?;
        let global_nn = NonNull::new(global_ptr)
            .ok_or_else(|| JsError::RuntimeFailure("world global pointer is null".to_owned()))?;
        let _doc_guard = ActiveDocGuard::enter(&mut self.document);

        let cx = self.runtime.cx();
        rooted!(&in(cx) let global = global_ptr);
        let mut realm = AutoRealm::new(cx, global_nn);
        let rcx = &mut *realm;
        rooted!(&in(rcx) let mut rval = UndefinedValue());
        let opts = CompileOptionsWrapper::new(rcx, c"sextant-sm.js".into(), 1);
        evaluate_script(rcx, global.handle(), script, rval.handle_mut(), opts).map_err(|()| {
            JsError::ScriptError("SpiderMonkey script evaluation failed".to_owned())
        })?;
        Ok(convert_sm_value(rcx, rval.get()))
    }

    fn bind_document(&mut self, doc: Document) -> Result<(), JsError> {
        self.document = doc;
        Ok(())
    }

    fn run_gc(&mut self) {
        let cx = self.runtime.cx();
        // SAFETY: `cx.raw_cx()` is the active `RawJSContext`.
        unsafe {
            JS_GC(cx.raw_cx(), GCReason::API);
        }
    }
}
