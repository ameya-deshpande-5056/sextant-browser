//! M1/M8 spike: JIT-less WebAssembly bridge backed by pure-Rust `wasmi` (MIT OR Apache-2.0).
//!
//! Runs identically across Linux, Windows, macOS, Android, and iOS without W+X pages.
//! Enforces fuel metering so hostile Wasm loops cannot hang a content process.

use std::fmt;

use wasmi::{Config, Engine, Linker, Module, Store};

/// Default per-invocation instruction fuel limit to bound hostile Wasm execution.
pub const DEFAULT_FUEL_LIMIT: u64 = 1_000_000;

/// Errors returned by [`WasmBridge`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasmError {
    /// Wasm binary failed validation or compilation.
    InvalidModule(String),
    /// Wasm module instantiation or export lookup failed.
    Instantiation(String),
    /// Wasm execution trapped (e.g., out of fuel or unreachable).
    Trap(String),
}

impl fmt::Display for WasmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidModule(m) => write!(f, "invalid Wasm module: {m}"),
            Self::Instantiation(m) => write!(f, "Wasm instantiation error: {m}"),
            Self::Trap(m) => write!(f, "Wasm trap: {m}"),
        }
    }
}

impl std::error::Error for WasmError {}

/// JIT-less WebAssembly runner with mandatory fuel metering.
pub struct WasmBridge {
    engine: Engine,
    fuel_limit: u64,
}

impl WasmBridge {
    /// Creates a new JIT-less Wasm bridge enforcing `fuel_limit` per call.
    #[must_use]
    pub fn new(fuel_limit: u64) -> Self {
        let mut config = Config::default();
        config.consume_fuel(true);
        Self {
            engine: Engine::new(&config),
            fuel_limit,
        }
    }

    /// Instantiates `wasm_bytes` and calls an exported `(i32, i32) -> i32` function.
    pub fn call_i32_i32_to_i32(
        &self,
        wasm_bytes: &[u8],
        export: &str,
        a: i32,
        b: i32,
    ) -> Result<i32, WasmError> {
        let module = Module::new(&self.engine, wasm_bytes)
            .map_err(|e| WasmError::InvalidModule(e.to_string()))?;
        let linker = <Linker<()>>::new(&self.engine);
        let mut store = Store::new(&self.engine, ());
        store
            .set_fuel(self.fuel_limit)
            .map_err(|e| WasmError::Trap(e.to_string()))?;
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|e| WasmError::Instantiation(e.to_string()))?;
        let func = instance
            .get_typed_func::<(i32, i32), i32>(&store, export)
            .map_err(|e| WasmError::Instantiation(e.to_string()))?;
        func.call(&mut store, (a, b))
            .map_err(|e| WasmError::Trap(e.to_string()))
    }
}

impl Default for WasmBridge {
    fn default() -> Self {
        Self::new(DEFAULT_FUEL_LIMIT)
    }
}
