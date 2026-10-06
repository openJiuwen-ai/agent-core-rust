//! Pregel constants.
//!
//! Ported from Python `openjiuwen.core.graph.pregel.constants`
//! (v0.1.19). Python uses `sys.intern` for the two sentinel strings; Rust's
//! `&'static str` constants are the equivalent (interned by construction).

/// Entry sentinel node name (Python `START`).
pub const START: &str = "__start__";
/// Exit sentinel node name (Python `END`).
pub const END: &str = "__end__";
/// Hard cap on super-steps (Python `MAX_RECURSIVE_LIMIT`).
pub const MAX_RECURSIVE_LIMIT: usize = 10_000;

/// Result key carrying an interrupt payload (Python `TASK_STATUS_INTERRUPT`).
pub const TASK_STATUS_INTERRUPT: &str = "__interrupt__";
/// Result key carrying an error status (Python `TASK_STATUS_ERROR`).
pub const TASK_STATUS_ERROR: &str = "__error__";

/// Namespace segment separator (Python `NS_SEPARATOR`).
pub const NS_SEPARATOR: &str = ":";
/// Character substituted for the separator when a name must stay flat
/// (Python `NS_REPLACE_CHAR`).
pub const NS_REPLACE_CHAR: &str = "#";

/// Config key: namespace (Python `NS`).
pub const NS: &str = "ns";
/// Config key: parent namespace (Python `PARENT_NS`).
pub const PARENT_NS: &str = "parent_ns";
/// Config key: session id (Python `SESSION_ID`).
pub const SESSION_ID: &str = "session_id";
/// Config key: recursion limit (Python `RECURSION_LIMIT`).
pub const RECURSION_LIMIT: &str = "recursion_limit";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pregel_constants() {
        assert_eq!(TASK_STATUS_INTERRUPT, "__interrupt__");
        assert_eq!(TASK_STATUS_ERROR, "__error__");
        assert_eq!(START, "__start__");
        assert_eq!(END, "__end__");
        assert_eq!(MAX_RECURSIVE_LIMIT, 10_000);
        assert_eq!(NS_SEPARATOR, ":");
        assert_eq!(NS_REPLACE_CHAR, "#");
        assert_eq!(NS, "ns");
        assert_eq!(PARENT_NS, "parent_ns");
        assert_eq!(SESSION_ID, "session_id");
        assert_eq!(RECURSION_LIMIT, "recursion_limit");
    }
}
