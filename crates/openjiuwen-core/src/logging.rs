//! Process-wide logging initialization for the Rust core.
//!
//! The `log` crate is only a facade — `log::debug!`/`info!`/`warn!`/`error!`
//! are no-ops until a logger backend is installed via `log::set_logger`. This
//! module installs `env_logger` as that backend, once per process, idempotently.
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

use std::sync::OnceLock;

static INIT: OnceLock<()> = OnceLock::new();

/// Install the `env_logger` backend, once per process.
///
/// Idempotent: the first call wins, subsequent calls are no-ops. Safe to call
/// from both PyO3 module init and `JNI_OnLoad` (whichever host loads the core).
///
/// Reads `RUST_LOG` for the runtime filter; defaults to `debug` when unset.
/// Logs go to stderr (→ `backend.log` under PyO3, `sa_java_core.log` under JNI).
pub fn init() {
    INIT.get_or_init(|| {
        // try_init returns Err if a logger is already installed (e.g. the host
        // or another Rust lib set one) — that's fine, the existing logger wins
        // and our log macros route through it. Nothing else to do.
        let _ = env_logger::Builder::from_env(
            env_logger::Env::default().filter_or("RUST_LOG", "debug"),
        )
        .try_init();

        log::info!(
            "openjiuwen-core logging initialized (compile-time ceiling = {}, \
             runtime default = debug, override via RUST_LOG)",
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
