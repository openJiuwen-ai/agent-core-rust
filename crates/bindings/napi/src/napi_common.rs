//! `common` NAPI surface (B10): the reachable process-level base faces.
//!
//! `common` is the layer-0 primitive module — almost nothing in it is a
//! *capability* an ArkTS host drives on its own. The one host-facing knob the
//! facade exposes is the **global log level**: core installs its `log`-crate
//! logger in `Runner`, and the host (or a test harness) needs to lower / raise
//! the verbosity that reaches `hdc hilog` (`napi_log::register_hilog_logger`
//! only installs the sink; the *level* is separate).
//!
//! * `commonSetLogLevel(level) -> void` — set the process-wide max level from a
//!   numeric level. Exact jni spelling: there is none (jni has no log-level
//!   face), so this is napi-originated and the number is core's own
//!   `LogLevel::from_int` band (`>=50` Error / `>=40` Warn / `>=20` Info,
//!   else Debug).
//!
//! Deliberately **not** ported (recorded in 规范 §11):
//!
//! * `LogManager::get_logger(name)` / `Logger::set_level` — a *per-target*
//!   logger is only meaningful if the host also owns the emitter for that
//!   target; core's targets (`openjiuwen.<name>`) are written by core, not the
//!   host, so a per-name face would be a no-op the host cannot observe. The
//!   global level (this face) is the whole observable surface.
//! * `common::runner_config::{get,set}_runner_config` — the runner config is a
//!   **`runner`** capability, exposed symmetrically as `runnerGetConfig` /
//!   `runnerSetConfig` (the prefix is the owning module, spec §3); a second
//!   `common*` spelling would be a duplicate name for the same call (spec §2-3).
//! * `common::schema` (`BaseCard` etc.) — these are data shapes threaded through
//!   the `sysOperation` / `tools` faces, not a face of their own.

use openjiuwen_core::common::logging::{LogLevel, LogManager};

// ============================================================
// Pure-logic helpers (host-testable — no NAPI FFI)
// ============================================================

/// Map a host-supplied numeric level onto core's [`LogLevel`].
///
/// Core's `LogLevel::from_int` is **total**: any `i32` (negative, huge) lands
/// on the nearest band (`>=50` Error, `>=40` Warn, `>=20` Info, else Debug), so
/// this face has no boundary error — every input is a legal level.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn log_level_from_int(level: i32) -> LogLevel {
    LogLevel::from_int(level)
}

/// Apply the level to the process-wide `log`-crate max level (core's
/// `LogManager::set_max_level`). Split out so the ohos callback stays a thin
/// arg-reading shim and the effect is host-testable.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn apply_log_level(level: i32) {
    LogManager::set_max_level(log_level_from_int(level));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_bands_match_core() {
        // The band boundaries are core's own (logging.rs `from_int`).
        assert_eq!(log_level_from_int(50), LogLevel::Error);
        assert_eq!(log_level_from_int(40), LogLevel::Warn);
        assert_eq!(log_level_from_int(20), LogLevel::Info);
        assert_eq!(log_level_from_int(0), LogLevel::Debug);
        // Out-of-range inputs clamp to the nearest band (total, never errors).
        assert_eq!(log_level_from_int(-7), LogLevel::Debug);
        assert_eq!(log_level_from_int(999), LogLevel::Error);
    }

    #[test]
    fn apply_log_level_is_total() {
        // No panic for any input — the face returns void, never a boundary
        // error. Just prove the call path runs for the four bands.
        apply_log_level(0);
        apply_log_level(20);
        apply_log_level(40);
        apply_log_level(50);
    }
}

// ============================================================
// OHOS-gated FFI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_common_surface {
#![allow(dead_code)]

use super::*;

use crate::{napi_env, napi_status, napi_value};

unsafe fn read_args(
    env: napi_env,
    info: crate::napi_callback_info,
    argv: &mut [napi_value],
) -> usize {
    let mut argc: usize = argv.len();
    if crate::napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    ) != napi_status::ok
    {
        return 0;
    }
    argc
}

/// The NAPI void value (`undefined`) — the return convention for a setter.
unsafe fn undefined(env: napi_env) -> napi_value {
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

/// `commonSetLogLevel(level) -> void`.
///
/// Set the process-wide maximum log level from a numeric level. `level` is
/// interpreted with core's own bands (`>=50` Error / `>=40` Warn / `>=20` Info
/// / else Debug); any integer is legal, so the call is total (never a boundary
/// error). A missing / non-numeric `level` is a no-op.
pub unsafe extern "C" fn common_set_log_level_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return undefined(env);
    }
    let mut level: i32 = 0;
    if crate::napi_get_value_int32(env, argv[0], &mut level) == napi_status::ok {
        apply_log_level(level);
    }
    undefined(env)
}
} // end mod napi_common_surface (ohos-gated)

/// Build the `common` property descriptors so `module_init` can register them.
/// Only meaningful under OHOS (the callbacks reference NAPI symbols).
#[cfg(target_env = "ohos")]
pub fn common_property_descriptors() -> Vec<crate::napi_property_descriptor> {
    use std::os::raw::c_char;
    macro_rules! method {
        ($name_lit:literal, $cb:expr) => {
            crate::napi_property_descriptor {
                utf8name: concat!($name_lit, "\0").as_ptr() as *const c_char,
                name: std::ptr::null_mut(),
                method: Some($cb),
                getter: None,
                setter: None,
                value: std::ptr::null_mut(),
                attributes: 0,
                data: std::ptr::null_mut(),
            }
        };
    }
    vec![method!(
        "commonSetLogLevel",
        napi_common_surface::common_set_log_level_cb
    )]
}
