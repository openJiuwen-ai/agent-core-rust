//! Rust `log` facade → OHOS hilog bridge.
//!
//! openjiuwen-core and reqwest emit diagnostics through the `log` crate
//! (`log::error!`/`log::warn!`/`log::info!`). Without a logger installed those
//! records go to the void — so on the device an agent stream that fails inside
//! the Rust worker (e.g. an LLM HTTP error) produces NO hilog trace, only a
//! silent `stream_end` frame (the worker aborts and drains). This module
//! installs a `log::Log` implementation that forwards every record to
//! `OH_LOG_Print` (libhilog_ndk.z.so), the same buffer `hdc hilog` reads.
//!
//! `register_hilog_logger()` is called once from `module_init` (lib.rs) — the
//! ArkTS import-time entry point, which the M1 notes (lib.rs:588) establish as
//! the earliest safe site to call hilog (the `.init_array` constructor runs
//! before the app's hilog channel is attached and segfaults; `module_init` runs
//! later, at NAPI module registration, when the channel is up).
//!
//! Gated to `target_env = "ohos"`: `OH_LOG_Print` lives only in
//! `libhilog_ndk.z.so` (sysroot), absent on a Windows host build.

// OHOS hilog level/type constants (hilog/log.h in the NDK). `OH_LOG_Print`
// takes (log_type, level, domain, tag, fmt, ...). App logs use type=LOG_APP=0.
// Level values: LOG_FATAL=0, LOG_ERROR=1, LOG_WARN=2, LOG_INFO=3, LOG_DEBUG=4.
// Domain: any u32; 0x0000 matches the ArkTS side's DOMAIN.
#[cfg(target_env = "ohos")]
mod hilog_constants {
    pub const LOG_APP: i32 = 0;
    pub const LOG_FATAL: i32 = 0;
    pub const LOG_ERROR: i32 = 1;
    pub const LOG_WARN: i32 = 2;
    pub const LOG_INFO: i32 = 3;
    pub const LOG_DEBUG: i32 = 4;
}

/// The hilog tag for all Rust-side records (so they group with `grep JiuwenNapiRust`
/// alongside the ArkTS `JiuwenNapiChat` records — distinct tags to tell sides apart).
#[cfg(target_env = "ohos")]
const HILOG_TAG: &[u8] = b"JiuwenNapiRust\0";

/// The hilog domain (matches the ArkTS DOMAIN 0x0000).
#[cfg(target_env = "ohos")]
const HILOG_DOMAIN: u32 = 0x0000;

#[cfg(target_env = "ohos")]
struct HilogLogger;

#[cfg(target_env = "ohos")]
impl log::Log for HilogLogger {
    fn enabled(&self, _metadata: &log::Metadata) -> bool {
        // Let the global max_level filter decide; don't double-filter here.
        true
    }

    fn log(&self, record: &log::Record) {
        use std::ffi::CString;
        use std::os::raw::c_char;

        // Map the `log` Level to an hilog level value.
        let level = match record.level() {
            log::Level::Error => hilog_constants::LOG_ERROR,
            log::Level::Warn => hilog_constants::LOG_WARN,
            log::Level::Info => hilog_constants::LOG_INFO,
            log::Level::Debug => hilog_constants::LOG_DEBUG,
            log::Level::Trace => hilog_constants::LOG_DEBUG, // no hilog trace; fold to debug
        };

        // Format: "<target>: <message>" so the record's origin (e.g.
        // "openjiuwen_core::models::model_clients::client", "reqwest") is visible,
        // making it easy to attribute HTTP/TLS errors to the emitting crate.
        let target = record.target();
        let msg = record.args();
        let formatted = format!("{}: {}", target, msg);

        // OH_LOG_Print takes a C-string fmt + variadic args. We pass the whole
        // message as a single "%{public}s"-equivalent literal — but hilog's
        // fmt parser treats `%` specially, so escape any stray `%` first to
        // keep the message intact (hilog privacy: a literal string with no
        // `%{public}` directives would be treated as private by default; to
        // force it public, format as `%{public}s` + one arg). We use the
        // public-arg form so the message body is never masked on the device.
        let escaped = formatted.replace('%', "%%");
        let fmt = CString::new(format!("%{{public}}s")).unwrap_or_default();
        let arg = CString::new(escaped).unwrap_or_default();
        let tag = CString::new(HILOG_TAG).unwrap_or_default();

        // SAFETY: OH_LOG_Print is a variadic C function in libhilog_ndk.z.so,
        // linked via the #[link] in lib.rs. It writes to the hilog buffer.
        // The strings outlive the call (NUL-terminated, stack-pinned for the
        // duration of this call). On failure it returns 0; we don't check.
        unsafe {
            extern "C" {
                fn OH_LOG_Print(
                    type_: i32,
                    level: i32,
                    domain: u32,
                    tag: *const c_char,
                    fmt: *const c_char,
                    ...
                ) -> i32;
            }
            OH_LOG_Print(
                hilog_constants::LOG_APP,
                level,
                HILOG_DOMAIN,
                tag.as_ptr(),
                fmt.as_ptr(),
                arg.as_ptr(),
            );
        }
    }

    fn flush(&self) {
        // hilog is a ring buffer; no per-record flush. No-op.
    }
}

/// Install the hilog-backed `log` logger. Idempotent (set_logger fails silently
/// if a logger is already installed — we ignore the error so repeat imports
/// don't panic). Sets the global max level to Trace so every core/reqwest
/// record (incl. debug) reaches hilog; filter on the hilog side if too noisy.
///
/// Called from `module_init` (lib.rs) at ArkTS import time.
#[cfg(target_env = "ohos")]
pub fn register_hilog_logger() {
    static INSTANCE: HilogLogger = HilogLogger;
    // set_logger returns Err if a logger is already set; ignore — module_init
    // can run more than once across envs but the first install wins.
    let _ = log::set_logger(&INSTANCE);
    log::set_max_level(log::LevelFilter::Trace);
    // Emit a marker record so the bridge is visibly alive in hilog.
    log::info!("openjiuwen-napi hilog logger installed");
}

#[cfg(not(target_env = "ohos"))]
#[allow(dead_code)]
pub fn register_hilog_logger() {
    // No-op on host: OH_LOG_Print is absent. Host tests/builds don't need a
    // logger; env_logger can be opted into by host binaries if desired.
}
