//! M1 acceptance tests for `sextant-js-engine` and M6 isolated-world spike.

use sextant_core::{JsEngineKind, Platform, RuntimeConfig};
use sextant_dom_arena::Document;
use sextant_js_engine::{JsEngine, JsError, JsValue, QuickJsEngine, WorldId};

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

#[test]
fn quickjs_engine_passes_contract_suite() {
    let cfg = RuntimeConfig::default_for(Platform::Ios, true).with_js_engine(JsEngineKind::QuickJs);
    let mut engine = QuickJsEngine::new(cfg, Platform::Ios).expect("QuickJS engine");
    assert_eq!(engine.engine_kind(), JsEngineKind::QuickJs);
    assert!(!engine.jit_enabled());
    run_engine_contract_suite(&mut engine);
}

#[test]
fn m6_spike_isolated_worlds_cannot_pollute_each_other_but_share_dom() {
    let cfg =
        RuntimeConfig::default_for(Platform::Linux, false).with_js_engine(JsEngineKind::QuickJs);
    let mut engine = QuickJsEngine::new(cfg, Platform::Linux).expect("QuickJS engine");
    let ext_world = WorldId::new_isolated(1);
    engine
        .create_world(ext_world)
        .expect("create isolated world");

    let mut doc = Document::new();
    let root = doc.create_node("html");
    let banner = doc.create_node("div");
    doc.append_child(root, banner);
    engine.bind_document(doc).expect("bind shared document");

    // Page world tries to set a global and poison Array.prototype.
    engine
        .eval_in_world(
            WorldId::MAIN_WORLD,
            "globalThis.secret = 'page'; globalThis.shared = 'from-page'; Array.prototype.evil = 42;",
        )
        .expect("page world eval");

    // Extension isolated world MUST NOT see page globals or prototype pollution.
    let sees_page_secret = engine
        .eval_in_world(ext_world, "typeof globalThis.secret === 'undefined'")
        .expect("ext world secret check");
    assert_eq!(sees_page_secret, JsValue::Bool(true));

    let sees_proto_pollution = engine
        .eval_in_world(ext_world, "typeof [].evil === 'undefined'")
        .expect("ext world proto check");
    assert_eq!(sees_proto_pollution, JsValue::Bool(true));

    // Extension world sets its own global; page world MUST NOT see it.
    engine
        .eval_in_world(ext_world, "globalThis.extOnly = 'ublock-rule';")
        .expect("ext world set global");
    let page_sees_ext = engine
        .eval_in_world(
            WorldId::MAIN_WORLD,
            "typeof globalThis.extOnly === 'undefined'",
        )
        .expect("page world ext check");
    assert_eq!(page_sees_ext, JsValue::Bool(true));

    // BOTH worlds observe and mutate the SAME shared Rust-owned DOM arena.
    let ext_created = engine
        .eval_in_world(ext_world, "domNodeCount()")
        .expect("ext dom count");
    assert_eq!(ext_created, JsValue::Int(2));
    engine
        .eval_in_world(ext_world, "domCreateNode('style')")
        .expect("ext injects style node");
    let page_sees_new_count = engine
        .eval_in_world(WorldId::MAIN_WORLD, "domNodeCount()")
        .expect("page dom count");
    assert_eq!(page_sees_new_count, JsValue::Int(3));
}

#[test]
fn quickjs_rejects_mismatched_engine_and_invalid_ios_config() {
    let wrong_engine = RuntimeConfig::default_for(Platform::Linux, false);
    assert!(matches!(
        QuickJsEngine::new(wrong_engine, Platform::Linux),
        Err(JsError::InvalidConfig(_))
    ));

    let bad_ios = RuntimeConfig {
        js_engine: JsEngineKind::QuickJs,
        jit_enabled: true,
        low_memory_mode: false,
        multi_process: false,
    };
    assert!(matches!(
        QuickJsEngine::new(bad_ios, Platform::Ios),
        Err(JsError::InvalidConfig(_))
    ));
}
