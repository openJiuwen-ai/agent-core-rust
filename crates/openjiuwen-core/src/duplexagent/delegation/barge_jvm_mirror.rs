//! Optional hook so the JNI host can mirror Rust barge placeholder / supersede
//! marks into the JVM `InFlightDelegationRegistry` + `SupersededHostTaskStore`
//! (and emit `[BARGE-PLACEHOLDER]` on the Java JUL logger).
//!
//! Pure Rust / tests leave the hook unset (no-op).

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
