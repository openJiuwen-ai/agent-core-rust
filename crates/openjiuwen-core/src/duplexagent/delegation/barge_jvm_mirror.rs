//! Optional hook so the JNI host can mirror Rust barge placeholder / supersede
//! marks into the JVM `InFlightDelegationRegistry` + `SupersededHostTaskStore`
//! (and emit `[BARGE-PLACEHOLDER]` on the Java JUL logger), plus the rust-side
//! `RemoteAgentDelegationRail` writes (registry registered/completed, pending
//! saved/cleared) so JVM demo rails keep reading current data after the JVM
//! rails are unregistered.
//!
//! Pure Rust / tests leave the hooks unset (no-op).

use std::sync::RwLock;

/// `(session_id, call_id, tool_name, host_task_id)` — host may be blank.
pub type PlaceholderMirrorFn = fn(&str, &str, &str, &str);

static PLACEHOLDER_MIRROR: RwLock<Option<PlaceholderMirrorFn>> = RwLock::new(None);

/// Install (or clear with `None`) the JVM mirror callback. Called once from
/// JNI_OnLoad / barge bridge registration.
pub fn set_placeholder_mirror(hook: Option<PlaceholderMirrorFn>) {
    *PLACEHOLDER_MIRROR
        .write()
        .expect("placeholder mirror lock poisoned") = hook;
}

/// Notify the JVM host that Rust committed a barge T*A* placeholder for
/// `call_id` and superseded `host_task_id` (when non-blank).
pub fn mirror_placeholder_committed(
    session_id: &str,
    call_id: &str,
    tool_name: &str,
    host_task_id: &str,
) {
    if session_id.trim().is_empty() || call_id.trim().is_empty() {
        return;
    }
    let hook = *PLACEHOLDER_MIRROR
        .read()
        .expect("placeholder mirror lock poisoned");
    if let Some(f) = hook {
        f(session_id, call_id, tool_name, host_task_id);
    }
}

/// `(kind, session_id, call_id, tool_name, extra)` — rail write mirror.
///
/// Kinds (mirror of the gold `RemoteAgentDelegationRail` writes):
/// - `"delegation_registered"`: in-flight row registered (`call_id`/`tool_name`)
/// - `"delegation_completed"`: in-flight row completed (`call_id`)
/// - `"pending_saved"`: pending delegation saved (`tool_name`, `extra` = a2a
///   task id, may be blank)
/// - `"pending_cleared"`: pending delegation cleared
pub type RailMirrorFn = fn(&str, &str, &str, &str, &str);

static RAIL_MIRROR: RwLock<Option<RailMirrorFn>> = RwLock::new(None);

/// Install (or clear with `None`) the rail-write mirror callback.
pub fn set_rail_mirror(hook: Option<RailMirrorFn>) {
    *RAIL_MIRROR
        .write()
        .expect("rail mirror lock poisoned") = hook;
}

/// Notify the JVM host of a rust-side rail write. No-op when the hook is unset
/// (pure Rust / tests).
pub fn mirror_rail(kind: &str, session_id: &str, call_id: &str, tool_name: &str, extra: &str) {
    if session_id.trim().is_empty() {
        return;
    }
    let hook = *RAIL_MIRROR
        .read()
        .expect("rail mirror lock poisoned");
    if let Some(f) = hook {
        f(kind, session_id, call_id, tool_name, extra);
    }
}
