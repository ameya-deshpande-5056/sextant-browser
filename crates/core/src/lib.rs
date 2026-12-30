//! Core configuration, runtime policy, and process telemetry for `sextant-browser`.

use std::fmt;

/// Supported JavaScript engine backends.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JsEngineKind {
    /// Mozilla SpiderMonkey via `mozjs` (default primary engine).
    #[default]
    SpiderMonkey,
    /// QuickJS via `rquickjs` (lightweight secondary engine).
    QuickJs,
}

impl fmt::Display for JsEngineKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SpiderMonkey => f.write_str("spidermonkey"),
            Self::QuickJs => f.write_str("quickjs"),
        }
    }
}

/// Target operating system / platform family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    /// Linux desktop.
    Linux,
    /// Windows desktop.
    Windows,
    /// macOS desktop.
    MacOs,
    /// Android mobile.
    Android,
    /// iOS mobile (sideloaded, JIT-less).
    Ios,
}

impl Platform {
    /// Returns the compile-time target platform.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "ios") {
            Self::Ios
        } else if cfg!(target_os = "android") {
            Self::Android
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// Role of a process in the browser's multi-process architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProcessRole {
    /// Privileged main browser process (UI, networking, storage, download manager).
    BrowserMain,
    /// Sandboxed content process rendering a single site/origin.
    Content,
    /// Sandboxed MV2 extension process.
    Extension,
}

/// Per-content-process runtime configuration derived from user settings and platform policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeConfig {
    /// Selected JavaScript engine backend for new content processes.
    pub js_engine: JsEngineKind,
    /// Whether JIT compilation is enabled for JS/Wasm.
    pub jit_enabled: bool,
    /// Whether low-memory mode (targeting 4 GB devices) is active.
    pub low_memory_mode: bool,
    /// Whether content and extensions run in separate sandboxed processes.
    pub multi_process: bool,
}

impl RuntimeConfig {
    /// Builds the default runtime policy for `platform` and `low_memory_mode`.
    ///
    /// Rules:
    /// - JIT is enabled by default on desktop and Android.
    /// - JIT is disabled on iOS (OS restriction) and in low-memory mode.
    /// - Multi-process is enabled everywhere except iOS, where OS restrictions require
    ///   single-process execution.
    #[must_use]
    pub const fn default_for(platform: Platform, low_memory_mode: bool) -> Self {
        let is_ios = matches!(platform, Platform::Ios);
        let jit_enabled = !is_ios && !low_memory_mode;
        let multi_process = !is_ios;
        Self {
            js_engine: JsEngineKind::SpiderMonkey,
            jit_enabled,
            low_memory_mode,
            multi_process,
        }
    }

    /// Returns a copy with a different JS engine selected for subsequent content processes.
    #[must_use]
    pub const fn with_js_engine(mut self, js_engine: JsEngineKind) -> Self {
        self.js_engine = js_engine;
        self
    }

    /// Validates whether this configuration is allowed on `platform`.
    pub fn validate_for(&self, platform: Platform) -> Result<(), &'static str> {
        if matches!(platform, Platform::Ios) && self.jit_enabled {
            return Err("JIT cannot be enabled on iOS");
        }
        if matches!(platform, Platform::Ios) && self.multi_process {
            return Err("multi-process mode is not supported on iOS");
        }
        Ok(())
    }
}

/// Reads the current process resident set size (RSS) in bytes when supported by the OS.
///
/// Currently implemented without `unsafe` on Linux via `/proc/self/statm`.
#[must_use]
pub fn current_rss_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
        let rss_pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
        // Standard Linux page size is 4096 bytes. A platform-exact lookup can be added later
        // behind a justified helper if non-4K kernels (e.g. certain ARM configs) are targeted.
        Some(rss_pages.saturating_mul(4096))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jit_defaults_match_platform_policy() {
        assert!(RuntimeConfig::default_for(Platform::Linux, false).jit_enabled);
        assert!(RuntimeConfig::default_for(Platform::Windows, false).jit_enabled);
        assert!(RuntimeConfig::default_for(Platform::MacOs, false).jit_enabled);
        assert!(RuntimeConfig::default_for(Platform::Android, false).jit_enabled);

        assert!(!RuntimeConfig::default_for(Platform::Ios, false).jit_enabled);
        assert!(!RuntimeConfig::default_for(Platform::Linux, true).jit_enabled);
        assert!(!RuntimeConfig::default_for(Platform::Android, true).jit_enabled);
    }

    #[test]
    fn ios_enforces_single_process_and_no_jit() {
        let cfg = RuntimeConfig::default_for(Platform::Ios, false);
        assert!(!cfg.multi_process);
        assert!(!cfg.jit_enabled);
        assert!(cfg.validate_for(Platform::Ios).is_ok());

        let bad_jit = RuntimeConfig {
            jit_enabled: true,
            ..cfg
        };
        assert!(bad_jit.validate_for(Platform::Ios).is_err());

        let bad_mp = RuntimeConfig {
            multi_process: true,
            ..cfg
        };
        assert!(bad_mp.validate_for(Platform::Ios).is_err());
    }

    #[test]
    fn js_engine_selection_applies_cleanly() {
        let cfg = RuntimeConfig::default_for(Platform::Linux, false)
            .with_js_engine(JsEngineKind::QuickJs);
        assert_eq!(cfg.js_engine, JsEngineKind::QuickJs);
        assert_eq!(cfg.js_engine.to_string(), "quickjs");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn rss_is_measurable_on_linux() {
        let rss = current_rss_bytes();
        assert!(rss.is_some_and(|bytes| bytes > 0));
    }
}
