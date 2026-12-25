//! Logging facade - thin wrapper over the `log` crate + `env_logger`,
//! mirroring Java `com.openjiuwen.core.common.logging`.
//!
//! Java `LoggerProtocol` / `DefaultLogger` / `LazyLogger` / `LogManager` are
//! collapsed to a single lightweight `Logger` struct that delegates to the
//! `log` crate. Per-target routing uses `log!`'s `target` field, named
//! `openjiuwen.<logType>` to match Java `DefaultLogger`'s JUL naming.
//! `env_logger` provides global initialization and level filtering (the
//! equivalent of Java's JUL root handlers + `LogConfigProvider`).
//!
//! Java's `{}` placeholder formatting (`DefaultLogger.format`) is replaced by
//! Rust's `format!` at the call site - the capability already exists, so it is
//! not re-implemented. `LazyLogger` is unnecessary: `Logger` is stateless and
//! cheap to construct, so lazy initialization adds nothing.
//!
//! ## Host entry-point initialization (`init`)
//!
//! The `log` crate is only a facade — `log::debug!`/`info!`/`warn!`/`error!`
//! are no-ops until a logger backend is installed via `log::set_logger`. The
//! `init` function below installs `env_logger` as that backend, once per
//! process, idempotently, for host binaries (PyO3 / JNI).
//!
//! Two layers of filtering (standard `log` + `env_logger` model):
//! 1. **Compile-time ceiling** — selected via the `max_level_*` cargo features
//!    (see `Cargo.toml`). Macros above the ceiling are stripped at compile time
//!    (zero cost). The runtime level can never exceed this ceiling.
//! 2. **Runtime level** — `env_logger` reads `RUST_LOG`; if unset, defaults to
//!    `debug` (development). The runtime level can suppress further but cannot
//!    exceed the compile-time ceiling.
//!
//! Init is called from each host's entry point (idempotent, so safe from both):
//! - PyO3: `openjiuwen-py/src/lib.rs` `#[pymodule] fn _rust`
//! - JNI:   `openjiuwen-jni/src/lib.rs` `JNI_OnLoad`

#[path = "../foundation/logging/build_stamp.rs"]
pub(crate) mod build_stamp;
#[path = "../foundation/logging/ojw_log_support.rs"]
pub(crate) mod ojw_log_support;

use log::{Level, LevelFilter};
use serde_json::Value;
use std::sync::{Once, OnceLock};

/// Log level (mirrors the Java/Python level taxonomy).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn to_level_filter(self) -> LevelFilter {
        match self {
            LogLevel::Debug => LevelFilter::Debug,
            LogLevel::Info => LevelFilter::Info,
            LogLevel::Warn => LevelFilter::Warn,
            LogLevel::Error => LevelFilter::Error,
        }
    }

    pub fn to_level(self) -> Level {
        match self {
            LogLevel::Debug => Level::Debug,
            LogLevel::Info => Level::Info,
            LogLevel::Warn => Level::Warn,
            LogLevel::Error => Level::Error,
        }
    }

    /// Map a Java/Python integer level to a LogLevel
    /// (>=50 SEVERE/Error, >=40 WARNING, >=20 INFO, else FINE/Debug).
    pub fn from_int(level: i32) -> Self {
        if level >= 50 {
            LogLevel::Error
        } else if level >= 40 {
            LogLevel::Warn
        } else if level >= 20 {
            LogLevel::Info
        } else {
            LogLevel::Debug
        }
    }
}

/// Lightweight logger delegating to the `log` crate.
/// Mirrors Java `LoggerProtocol` / `DefaultLogger`.
pub struct Logger {
    target: String,
}

impl Logger {
    /// Create a logger for the given module/log type. The `log` crate target
    /// is `openjiuwen.<name>` (matches Java `DefaultLogger`'s JUL naming).
    pub fn new(name: &str) -> Self {
        Self {
            target: format!("openjiuwen.{}", name),
        }
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn debug(&self, msg: &str) {
        log::debug!(target: &self.target, "{}", msg);
    }

    pub fn info(&self, msg: &str) {
        log::info!(target: &self.target, "{}", msg);
    }

    pub fn warning(&self, msg: &str) {
        log::warn!(target: &self.target, "{}", msg);
    }

    /// Alias of `warning` (mirrors Java `LoggerProtocol.warn`).
    pub fn warn(&self, msg: &str) {
        self.warning(msg);
    }

    pub fn error(&self, msg: &str) {
        log::error!(target: &self.target, "{}", msg);
    }

    pub fn critical(&self, msg: &str) {
        log::error!(target: &self.target, "[CRITICAL] {}", msg);
    }

    /// Log an exception with its error message (mirrors Java `exception`).
    pub fn exception(&self, msg: &str, err: &dyn std::error::Error) {
        log::error!(target: &self.target, "{}: {}", msg, err);
    }

    /// Log at a dynamic level (mirrors Java `LoggerProtocol.log(int, String)`).
    pub fn log(&self, level: LogLevel, msg: &str) {
        match level {
            LogLevel::Debug => log::debug!(target: &self.target, "{}", msg),
            LogLevel::Info => log::info!(target: &self.target, "{}", msg),
            LogLevel::Warn => log::warn!(target: &self.target, "{}", msg),
            LogLevel::Error => log::error!(target: &self.target, "{}", msg),
        }
    }

    /// Set the global max level (the `log` crate has a single global filter;
    /// per-target filtering is configured via `env_logger` / `RUST_LOG`).
    pub fn set_level(&self, level: LogLevel) {
        log::set_max_level(level.to_level_filter());
    }

    /// Logger configuration (mirrors Java `getConfig`). Returns the target
    /// name; full config is owned by `env_logger` (env-driven), not a runtime map.
    pub fn config(&self) -> Value {
        serde_json::json!({ "target": self.target })
    }
}

/// Pre-defined loggers for each module (mirrors Java `Loggers`).
/// Each returns a cheap, stateless `Logger`.
pub struct Loggers;

impl Loggers {
    // ========== General ==========
    pub fn common() -> Logger {
        Logger::new("common")
    }
    pub fn interface() -> Logger {
        Logger::new("interface")
    }
    pub fn performance() -> Logger {
        Logger::new("performance")
    }
    pub fn prompt_builder() -> Logger {
        Logger::new("prompt_builder")
    }

    // ========== Core ==========
    pub fn agent() -> Logger {
        Logger::new("agent")
    }
    pub fn multi_agent() -> Logger {
        Logger::new("multi_agent")
    }
    pub fn workflow() -> Logger {
        Logger::new("workflow")
    }
    pub fn session() -> Logger {
        Logger::new("session")
    }
    pub fn controller() -> Logger {
        Logger::new("controller")
    }
    pub fn runner() -> Logger {
        Logger::new("runner")
    }
    pub fn sys_operation() -> Logger {
        Logger::new("sys_operation")
    }

    // ========== Foundation ==========
    pub fn llm() -> Logger {
        Logger::new("llm")
    }
    pub fn tool() -> Logger {
        Logger::new("tool")
    }
    pub fn prompt() -> Logger {
        Logger::new("prompt")
    }
    pub fn store() -> Logger {
        Logger::new("store")
    }

    // ========== Data & Retrieval ==========
    pub fn memory() -> Logger {
        Logger::new("memory")
    }
    pub fn retrieval() -> Logger {
        Logger::new("retrieval")
    }
    pub fn context_engine() -> Logger {
        Logger::new("context_engine")
    }

    // ========== Execution & Graph ==========
    pub fn graph() -> Logger {
        Logger::new("graph")
    }
    pub fn operator() -> Logger {
        Logger::new("operator")
    }

    // ========== Protocol & Extension ==========
    pub fn mcp() -> Logger {
        Logger::new("mcp")
    }
}

static INIT: Once = Once::new();

/// Log manager - global initialization and logger retrieval
/// (mirrors Java `LogManager`).
pub struct LogManager;

impl LogManager {
    /// Initialize the logging system (idempotent). Configures `env_logger`
    /// from the `RUST_LOG` env var, defaulting to `info`. Safe to call
    /// multiple times.
    pub fn initialize() {
        INIT.call_once(|| {
            let _ =
                env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
                    .try_init();
        });
    }

    /// Get a logger by name (mirrors Java `getLogger`). Creates on-demand;
    /// `Logger` is stateless so no registration map is needed.
    pub fn get_logger(name: &str) -> Logger {
        Logger::new(name)
    }

    /// Set the global max log level (mirrors Java per-manager level).
    pub fn set_max_level(level: LogLevel) {
        log::set_max_level(level.to_level_filter());
    }

    /// Reset (mirrors Java `reset`). The `log` crate's global logger cannot be
    /// unloaded after installation, so this is effectively a no-op kept for
    /// API parity; tests should reconfigure via `set_max_level` / `RUST_LOG`.
    pub fn reset() {
        // no-op: env_logger cannot be unloaded once installed.
    }
}

static HOST_INIT: OnceLock<()> = OnceLock::new();

/// Install the `env_logger` backend for host binaries, once per process.
///
/// Idempotent: the first call wins, subsequent calls are no-ops. Safe to call
/// from both PyO3 module init and `JNI_OnLoad` (whichever host loads the core).
///
/// Reads `RUST_LOG` for the runtime filter; defaults to `debug` when unset.
/// Logs go to stderr (→ `backend.log` under PyO3, `sa_java_core.log` under JNI).
pub fn init() {
    HOST_INIT.get_or_init(|| {
        // try_init returns Err if a logger is already installed (e.g. the host
        // or another Rust lib set one) — that's fine, the existing logger wins
        // and our log macros route through it. Nothing else to do.
        let _ = env_logger::Builder::from_env(
            env_logger::Env::default().filter_or("RUST_LOG", "debug"),
        )
        .try_init();

        log::info!(
            "openjiuwen-core logging initialized (build = {}, compile-time ceiling = {}, \
             runtime default = debug, override via RUST_LOG)",
            build_stamp::value(),
            compile_time_ceiling()
        );
    });
}

/// Human-readable name of the active compile-time ceiling, for the startup line.
/// Mirrors the cascade in the `log` crate (most verbose enabled feature wins).
fn compile_time_ceiling() -> &'static str {
    if cfg!(feature = "max_level_trace") {
        "trace"
    } else if cfg!(feature = "max_level_debug") {
        "debug"
    } else if cfg!(feature = "max_level_info") {
        "info"
    } else if cfg!(feature = "max_level_warn") {
        "warn"
    } else if cfg!(feature = "max_level_error") {
        "error"
    } else if cfg!(feature = "max_level_off") {
        "off"
    } else {
        "unset (log default = off)"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logger_target_naming() {
        let l = Logger::new("agent");
        assert_eq!(l.target(), "openjiuwen.agent");
    }

    #[test]
    fn loggers_named_targets() {
        assert_eq!(Loggers::common().target(), "openjiuwen.common");
        assert_eq!(Loggers::agent().target(), "openjiuwen.agent");
        assert_eq!(Loggers::mcp().target(), "openjiuwen.mcp");
        assert_eq!(
            Loggers::context_engine().target(),
            "openjiuwen.context_engine"
        );
    }

    #[test]
    fn log_manager_get_logger() {
        assert_eq!(
            LogManager::get_logger("workflow").target(),
            "openjiuwen.workflow"
        );
    }

    #[test]
    fn log_manager_initialize_idempotent() {
        LogManager::initialize();
        LogManager::initialize(); // must not panic
    }

    #[test]
    fn log_level_from_int() {
        assert_eq!(LogLevel::from_int(50), LogLevel::Error);
        assert_eq!(LogLevel::from_int(40), LogLevel::Warn);
        assert_eq!(LogLevel::from_int(20), LogLevel::Info);
        assert_eq!(LogLevel::from_int(10), LogLevel::Debug);
    }

    #[test]
    fn logger_methods_do_not_panic() {
        LogManager::initialize();
        let l = Loggers::agent();
        l.debug("d");
        l.info("i");
        l.warning("w");
        l.warn("w2");
        l.error("e");
        l.critical("c");
        l.log(LogLevel::Info, "dyn");
    }

    #[test]
    fn logger_exception() {
        let l = Loggers::tool();
        let err = std::io::Error::new(std::io::ErrorKind::Other, "boom");
        l.exception("failed", &err);
    }

    #[test]
    fn logger_config() {
        let l = Loggers::llm();
        let cfg = l.config();
        assert_eq!(cfg["target"], "openjiuwen.llm");
    }
}
