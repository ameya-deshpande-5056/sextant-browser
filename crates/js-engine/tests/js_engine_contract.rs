//! Shared M1 acceptance tests for `sextant-js-engine`.
//!
//! Runs the **exact same contract suite and M6 isolated-world suite** against BOTH:
//! - `QuickJsEngine` (`rquickjs 0.15.0`)
//! - `SpiderMonkeyEngine` (`mozjs 0.29.2`)
//!
//! Uses `harness = false` so SpiderMonkey's `JSEngine` initializes once and shuts down cleanly.

use mozjs::rust::JSEngine;
use sextant_core::{JsEngineKind, Platform, RuntimeConfig};
use sextant_dom_arena::Document;
use sextant_js_engine::{JsEngine, JsError, JsValue, QuickJsEngine, SpiderMonkeyEngine, WorldId};

fn run_engine_contract_suite(engine: &mut dyn JsEngine) {
    assert_eq!(
        engine.eval_in_world(WorldId::MAIN_WORLD, "2 + 3"),
        Ok(JsValue::Int(5))
    );
    assert_eq!(
        engine.eval_in_world(WorldId::MAIN_WORLD, "'hello ' + 'sextant'"),
        Ok(JsValue::String("hello sextant".to_owned()))
    );
    assert_eq!(
        engine.eval_in_world(WorldId::MAIN_WORLD, "1 === 1"),
        Ok(JsValue::Bool(true))
    );
    assert_eq!(
        engine.eval_in_world(WorldId::MAIN_WORLD, "null"),
        Ok(JsValue::Null)
    );
    assert_eq!(
        engine.eval_in_world(WorldId::MAIN_WORLD, "undefined"),
        Ok(JsValue::Undefined)
    );
    assert!(matches!(
        engine.eval_in_world(WorldId::MAIN_WORLD, "throw new Error('boom')"),
        Err(JsError::ScriptError(_))
    ));
    assert!(matches!(
        engine.eval_in_world(WorldId::new_isolated(999), "1"),
        Err(JsError::WorldNotFound(_))
    ));
    engine.run_gc();
}

fn run_isolated_world_suite(engine: &mut dyn JsEngine) {
    let ext_world = WorldId::new_isolated(1);
    engine
        .create_world(ext_world)
        .expect("create isolated world");

    let mut doc = Document::new();
    let root = doc.create_node("html");
    let banner = doc.create_node("div");
    doc.append_child(root, banner);
    engine.bind_document(doc).expect("bind shared document");

    // Page world sets a global and poisons Array.prototype.
    engine
        .eval_in_world(
            WorldId::MAIN_WORLD,
            "globalThis.secret = 'page'; Array.prototype.evil = 42;",
        )
        .expect("page world eval");

    // Extension isolated world MUST NOT see page globals or prototype pollution.
    assert_eq!(
        engine.eval_in_world(ext_world, "typeof globalThis.secret === 'undefined'"),
        Ok(JsValue::Bool(true))
    );
    assert_eq!(
        engine.eval_in_world(ext_world, "typeof [].evil === 'undefined'"),
        Ok(JsValue::Bool(true))
    );

    // Extension world sets its own global; page world MUST NOT see it.
    engine
        .eval_in_world(ext_world, "globalThis.extOnly = 'ublock-rule';")
        .expect("ext world set global");
    assert_eq!(
        engine.eval_in_world(
            WorldId::MAIN_WORLD,
            "typeof globalThis.extOnly === 'undefined'"
        ),
        Ok(JsValue::Bool(true))
    );

    // BOTH worlds observe and mutate the SAME shared Rust-owned DOM arena.
    assert_eq!(
        engine.eval_in_world(ext_world, "domNodeCount()"),
        Ok(JsValue::Int(2))
    );
    engine
        .eval_in_world(ext_world, "domCreateNode('style')")
        .expect("ext injects style node");
    assert_eq!(
        engine.eval_in_world(WorldId::MAIN_WORLD, "domNodeCount()"),
        Ok(JsValue::Int(3))
    );
    engine.run_gc();
}

fn main() {
    // 1. QuickJS backend
    let qjs_cfg =
        RuntimeConfig::default_for(Platform::Ios, true).with_js_engine(JsEngineKind::QuickJs);
    let mut qjs = QuickJsEngine::new(qjs_cfg, Platform::Ios).expect("QuickJS engine");
    assert_eq!(qjs.engine_kind(), JsEngineKind::QuickJs);
    assert!(!qjs.jit_enabled());
    run_engine_contract_suite(&mut qjs);
    println!("test quickjs::contract_suite ... ok");

    let qjs_iso_cfg =
        RuntimeConfig::default_for(Platform::Linux, false).with_js_engine(JsEngineKind::QuickJs);
    let mut qjs_iso = QuickJsEngine::new(qjs_iso_cfg, Platform::Linux).expect("QuickJS iso");
    run_isolated_world_suite(&mut qjs_iso);
    println!("test quickjs::isolated_world_suite ... ok");

    let wrong_qjs = RuntimeConfig::default_for(Platform::Linux, false);
    assert!(matches!(
        QuickJsEngine::new(wrong_qjs, Platform::Linux),
        Err(JsError::InvalidConfig(_))
    ));
    let bad_ios_qjs = RuntimeConfig {
        js_engine: JsEngineKind::QuickJs,
        jit_enabled: true,
        low_memory_mode: false,
        multi_process: false,
    };
    assert!(matches!(
        QuickJsEngine::new(bad_ios_qjs, Platform::Ios),
        Err(JsError::InvalidConfig(_))
    ));
    println!("test quickjs::config_validation ... ok");

    // 2. SpiderMonkey backend — EXACT SAME shared contract & isolated-world suites!
    let sm_global = JSEngine::init().expect("SpiderMonkey JSEngine initialized");

    let sm_cfg = RuntimeConfig::default_for(Platform::Linux, false);
    let mut sm =
        SpiderMonkeyEngine::new(&sm_global, sm_cfg, Platform::Linux).expect("SpiderMonkey engine");
    assert_eq!(sm.engine_kind(), JsEngineKind::SpiderMonkey);
    assert!(sm.jit_enabled());
    run_engine_contract_suite(&mut sm);
    drop(sm);
    println!("test spidermonkey::contract_suite ... ok");

    let mut sm_iso =
        SpiderMonkeyEngine::new(&sm_global, sm_cfg, Platform::Linux).expect("SpiderMonkey iso");
    run_isolated_world_suite(&mut sm_iso);
    drop(sm_iso);
    println!("test spidermonkey::isolated_world_suite ... ok");

    let wrong_sm = sm_cfg.with_js_engine(JsEngineKind::QuickJs);
    assert!(matches!(
        SpiderMonkeyEngine::new(&sm_global, wrong_sm, Platform::Linux),
        Err(JsError::InvalidConfig(_))
    ));
    let bad_ios_sm = RuntimeConfig {
        js_engine: JsEngineKind::SpiderMonkey,
        jit_enabled: true,
        low_memory_mode: false,
        multi_process: false,
    };
    assert!(matches!(
        SpiderMonkeyEngine::new(&sm_global, bad_ios_sm, Platform::Ios),
        Err(JsError::InvalidConfig(_))
    ));
    println!("test spidermonkey::config_validation ... ok");

    drop(sm_global);
    println!("js_engine_contract: 6 passed; 0 failed");
}
