//! Engine-independent JavaScript runtime trait with MV2 isolated worlds and a QuickJS backend.
//!
//! Designed so SpiderMonkey (`mozjs`, primary) and QuickJS (`rquickjs`, secondary) plug into the
//! same interface without leaking engine-specific types into the DOM or browser core.

pub mod spidermonkey;

pub use spidermonkey::SpiderMonkeyEngine;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rquickjs::{Context, Function, Runtime, Value};
use sextant_core::{JsEngineKind, Platform, RuntimeConfig};
use sextant_dom_arena::Document;

/// Identifies an isolated JS execution world inside a single page/document.
///
/// - [`WorldId::MAIN_WORLD`] (`0`) is the web page's own JavaScript environment.
/// - Non-zero IDs are isolated worlds (e.g., MV2 extension content scripts in M6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorldId(pub u32);

impl WorldId {
    /// The web page's primary JavaScript world.
    pub const MAIN_WORLD: Self = Self(0);

    /// Creates an isolated content-script world identifier.
    ///
    /// Panics if `id == 0` (reserved for [`Self::MAIN_WORLD`]).
    #[must_use]
    pub const fn new_isolated(id: u32) -> Self {
        assert!(id != 0, "isolated WorldId must be non-zero");
        Self(id)
    }
}

/// Engine-independent primitive result returned from script evaluation.
#[derive(Debug, Clone, PartialEq)]
pub enum JsValue {
    /// JS `undefined`.
    Undefined,
    /// JS `null`.
    Null,
    /// JS boolean.
    Bool(bool),
    /// JS 32-bit integer.
    Int(i32),
    /// JS IEEE-754 floating-point number.
    Float(f64),
    /// JS UTF-8 string.
    String(String),
}

/// Errors produced by a [`JsEngine`] implementation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsError {
    /// Configuration violates platform policy (e.g. JIT on iOS).
    InvalidConfig(String),
    /// Target isolated world has not been created.
    WorldNotFound(WorldId),
    /// JavaScript compilation or runtime exception.
    ScriptError(String),
    /// Engine failed to initialize or allocate a realm.
    RuntimeFailure(String),
}

impl std::fmt::Display for JsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidConfig(msg) => write!(f, "invalid JS engine config: {msg}"),
            Self::WorldNotFound(id) => write!(f, "isolated world not found: {}", id.0),
            Self::ScriptError(msg) => write!(f, "JS script error: {msg}"),
            Self::RuntimeFailure(msg) => write!(f, "JS runtime failure: {msg}"),
        }
    }
}

impl std::error::Error for JsError {}

/// Common interface implemented by SpiderMonkey and QuickJS backends.
pub trait JsEngine {
    /// Returns which JS engine backend this instance wraps.
    fn engine_kind(&self) -> JsEngineKind;

    /// Returns whether JIT compilation is enabled in this engine instance.
    fn jit_enabled(&self) -> bool;

    /// Creates a new isolated execution world sharing the same underlying document.
    fn create_world(&mut self, world: WorldId) -> Result<(), JsError>;

    /// Evaluates `script` inside `world` and converts primitive return values into [`JsValue`].
    fn eval_in_world(&mut self, world: WorldId, script: &str) -> Result<JsValue, JsError>;

    /// Binds a shared Rust-owned [`Document`] arena across all worlds in this page.
    fn bind_document(&mut self, doc: Document) -> Result<(), JsError>;

    /// Requests a garbage/cycle collection cycle in the engine.
    fn run_gc(&mut self);
}

/// QuickJS (`rquickjs`) backend implementing [`JsEngine`] with zero `unsafe` code.
///
/// QuickJS is strictly an interpreter (always JIT-less), making it ideal for iOS and low-memory
/// mode as well as fast startup in tests and isolated worlds.
pub struct QuickJsEngine {
    runtime: Runtime,
    worlds: HashMap<WorldId, Context>,
    document: Rc<RefCell<Document>>,
    jit_enabled: bool,
}

impl QuickJsEngine {
    /// Creates a new QuickJS engine instance validated against `platform`.
    pub fn new(config: RuntimeConfig, platform: Platform) -> Result<Self, JsError> {
        if config.js_engine != JsEngineKind::QuickJs {
            return Err(JsError::InvalidConfig(format!(
                "expected quickjs backend, got {}",
                config.js_engine
            )));
        }
        config
            .validate_for(platform)
            .map_err(|msg| JsError::InvalidConfig(msg.to_owned()))?;
        let runtime =
            Runtime::new().map_err(|e| JsError::RuntimeFailure(format!("QuickJS init: {e}")))?;
        // Cap per-runtime JS heap so a runaway script in one content process stays bounded.
        let mem_limit = if config.low_memory_mode {
            32 * 1024 * 1024
        } else {
            128 * 1024 * 1024
        };
        runtime.set_memory_limit(mem_limit);
        let main_ctx = Context::full(&runtime)
            .map_err(|e| JsError::RuntimeFailure(format!("QuickJS main context: {e}")))?;
        let document = Rc::new(RefCell::new(Document::new()));
        install_dom_helpers(&main_ctx, &document)?;
        let mut worlds = HashMap::new();
        worlds.insert(WorldId::MAIN_WORLD, main_ctx);
        Ok(Self {
            runtime,
            worlds,
            document,
            // QuickJS has no JIT compiler; always report false truthfully.
            jit_enabled: false,
        })
    }
}

fn install_dom_helpers(ctx: &Context, doc: &Rc<RefCell<Document>>) -> Result<(), JsError> {
    let doc_count = Rc::clone(doc);
    let doc_create = Rc::clone(doc);
    ctx.with(|c| {
        let globals = c.globals();
        globals
            .set(
                "domNodeCount",
                Function::new(c.clone(), move || -> i32 {
                    i32::try_from(doc_count.borrow().live_nodes()).unwrap_or(i32::MAX)
                })
                .map_err(|e| JsError::RuntimeFailure(e.to_string()))?,
            )
            .map_err(|e| JsError::RuntimeFailure(e.to_string()))?;

        globals
            .set(
                "domCreateNode",
                Function::new(c.clone(), move |tag: String| -> u32 {
                    doc_create.borrow_mut().create_node(tag).index
                })
                .map_err(|e| JsError::RuntimeFailure(e.to_string()))?,
            )
            .map_err(|e| JsError::RuntimeFailure(e.to_string()))?;
        Ok(())
    })
}

fn convert_qjs_value(val: Value<'_>) -> JsValue {
    if val.is_undefined() {
        JsValue::Undefined
    } else if val.is_null() {
        JsValue::Null
    } else if let Some(b) = val.as_bool() {
        JsValue::Bool(b)
    } else if let Some(i) = val.as_int() {
        JsValue::Int(i)
    } else if let Some(f) = val.as_float() {
        JsValue::Float(f)
    } else if let Some(s) = val.as_string() {
        JsValue::String(s.to_string().unwrap_or_default())
    } else {
        JsValue::Undefined
    }
}

impl JsEngine for QuickJsEngine {
    fn engine_kind(&self) -> JsEngineKind {
        JsEngineKind::QuickJs
    }

    fn jit_enabled(&self) -> bool {
        self.jit_enabled
    }

    fn create_world(&mut self, world: WorldId) -> Result<(), JsError> {
        if self.worlds.contains_key(&world) {
            return Ok(());
        }
        let ctx = Context::full(&self.runtime)
            .map_err(|e| JsError::RuntimeFailure(format!("QuickJS isolated context: {e}")))?;
        install_dom_helpers(&ctx, &self.document)?;
        self.worlds.insert(world, ctx);
        Ok(())
    }

    fn eval_in_world(&mut self, world: WorldId, script: &str) -> Result<JsValue, JsError> {
        let ctx = self
            .worlds
            .get(&world)
            .ok_or(JsError::WorldNotFound(world))?;
        ctx.with(|c| {
            let val: Value<'_> = c
                .eval(script)
                .map_err(|e| JsError::ScriptError(format!("{e:?}: {:?}", c.catch())))?;
            Ok(convert_qjs_value(val))
        })
    }

    fn bind_document(&mut self, doc: Document) -> Result<(), JsError> {
        *self.document.borrow_mut() = doc;
        Ok(())
    }

    fn run_gc(&mut self) {
        self.runtime.run_gc();
    }
}
