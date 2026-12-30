//! M1/M8 acceptance tests for the JIT-less `wasmi` WebAssembly bridge.

use sextant_wasm_bridge::{DEFAULT_FUEL_LIMIT, WasmBridge, WasmError};

/// Valid minimal Wasm binary encoding:
/// `(module (func (export "add") (param i32 i32) (result i32) (i32.add (local.get 0) (local.get 1))))`
const ADD_WASM: &[u8] = &[
    0x00, 0x61, 0x73, 0x6d, // magic \0asm
    0x01, 0x00, 0x00, 0x00, // version 1
    // Type section (id=1): 1 func type (i32, i32) -> i32
    0x01, 0x07, 0x01, 0x60, 0x02, 0x7f, 0x7f, 0x01, 0x7f,
    // Function section (id=3): 1 func of type 0
    0x03, 0x02, 0x01, 0x00, // Export section (id=7): export "add" -> func 0
    0x07, 0x07, 0x01, 0x03, b'a', b'd', b'd', 0x00, 0x00,
    // Code section (id=10): local.get 0; local.get 1; i32.add; end
    0x0a, 0x09, 0x01, 0x07, 0x00, 0x20, 0x00, 0x20, 0x01, 0x6a, 0x0b,
];

/// Valid minimal Wasm binary encoding an infinite loop:
/// `(module (func (export "spin") (param i32 i32) (result i32) (loop (br 0)) (i32.const 0)))`
const SPIN_WASM: &[u8] = &[
    0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // header
    0x01, 0x07, 0x01, 0x60, 0x02, 0x7f, 0x7f, 0x01, 0x7f, // type (i32,i32)->i32
    0x03, 0x02, 0x01, 0x00, // func 0
    0x07, 0x08, 0x01, 0x04, b's', b'p', b'i', b'n', 0x00, 0x00, // export "spin"
    // code: loop void (br 0) end; i32.const 0; end (9 bytes body, 11 bytes section)
    0x0a, 0x0b, 0x01, 0x09, 0x00, 0x03, 0x40, 0x0c, 0x00, 0x0b, 0x41, 0x00, 0x0b,
];

#[test]
fn executes_add_wasm_module_jitless() {
    let bridge = WasmBridge::default();
    let result = bridge
        .call_i32_i32_to_i32(ADD_WASM, "add", 19, 23)
        .expect("execute add");
    assert_eq!(result, 42);
}

#[test]
fn rejects_malformed_wasm_bytes_cleanly() {
    let bridge = WasmBridge::new(DEFAULT_FUEL_LIMIT);
    let err = bridge
        .call_i32_i32_to_i32(b"not-a-wasm-module", "add", 1, 2)
        .expect_err("malformed wasm must fail");
    assert!(matches!(err, WasmError::InvalidModule(_)));
}

#[test]
fn traps_infinite_loop_when_fuel_exhausted() {
    let bridge = WasmBridge::new(100);
    let err = bridge
        .call_i32_i32_to_i32(SPIN_WASM, "spin", 0, 0)
        .expect_err("infinite loop must trap on out-of-fuel");
    assert!(matches!(err, WasmError::Trap(_)));
}
