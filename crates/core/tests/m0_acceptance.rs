//! M0 acceptance tests verifying repository deliverables and foundational policies.

use std::path::Path;

use sextant_core::{JsEngineKind, Platform, RuntimeConfig};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root exists")
}

#[test]
fn m0_required_docs_and_ci_exist() {
    let root = repo_root();
    for rel in [
        "STATUS.md",
        "Cargo.toml",
        "rustfmt.toml",
        ".github/workflows/ci.yml",
        "docs/ARCHITECTURE.md",
        "docs/STACK_EVALUATION.md",
        "docs/adr/0001-blitz-and-rendering-stack.md",
        "docs/adr/0002-js-engine-abstraction.md",
        "docs/adr/0003-process-model-and-ipc.md",
        "docs/adr/0004-licensing-and-security-policy.md",
        "docs/adr/0005-download-manager-design.md",
    ] {
        let path = root.join(rel);
        assert!(path.is_file(), "missing required M0 deliverable: {rel}");
        let contents = std::fs::read_to_string(&path).expect("readable deliverable");
        assert!(!contents.trim().is_empty(), "empty M0 deliverable: {rel}");
    }
}

#[test]
fn m0_ci_builds_all_desktop_targets() {
    let ci = std::fs::read_to_string(repo_root().join(".github/workflows/ci.yml"))
        .expect("ci workflow readable");
    for target_os in ["ubuntu-latest", "windows-latest", "macos-latest"] {
        assert!(
            ci.contains(target_os),
            "CI must build desktop target {target_os}"
        );
    }
}

#[test]
fn m0_runtime_config_enforces_engine_and_jit_policy() {
    let desktop = RuntimeConfig::default_for(Platform::Linux, false);
    assert_eq!(desktop.js_engine, JsEngineKind::SpiderMonkey);
    assert!(desktop.jit_enabled);
    assert!(desktop.multi_process);

    let android = RuntimeConfig::default_for(Platform::Android, false);
    assert!(android.jit_enabled);
    assert!(android.multi_process);

    let low_mem = RuntimeConfig::default_for(Platform::Android, true);
    assert!(!low_mem.jit_enabled);

    let ios = RuntimeConfig::default_for(Platform::Ios, false);
    assert!(!ios.jit_enabled);
    assert!(!ios.multi_process);
    assert!(ios.validate_for(Platform::Ios).is_ok());

    let qjs = desktop.with_js_engine(JsEngineKind::QuickJs);
    assert_eq!(qjs.js_engine, JsEngineKind::QuickJs);
}
