//! SessionContextHolder - thread-local binding of the "current" session.
//!
//! Ported from `com.openjiuwen.core.session.SessionContextHolder` (Java
//! `ThreadLocal<Session>`). Rust uses `thread_local!` with a `RefCell<Option<Arc<dyn SessionApi>>>`.
//!
//! Async caveat: `thread_local!` is thread-bound, not task-bound. A tokio task
//! migrated across worker threads between `.await` points loses the binding -
//! this matches Java's `ThreadLocal` (also thread-bound). The binding is
//! intended for synchronous spans (e.g. a callback handler running on a single
//! thread); if async-propagation across awaits is later required, migrate to
//! `tokio::task_local!` (scope-based API).

use std::sync::Arc;

use crate::session::session_api::SessionApi;

thread_local! {
    static CURRENT_SESSION: std::cell::RefCell<Option<Arc<dyn SessionApi>>> =
        std::cell::RefCell::new(None);
}

/// Return the session currently bound to the executing thread (None if none).
/// Mirrors Java `SessionContextHolder.getCurrentSession()`.
pub fn get_current_session() -> Option<Arc<dyn SessionApi>> {
    CURRENT_SESSION.with(|cell| cell.borrow().clone())
}

/// Bind a session to the executing thread. Pass `None` to clear.
/// Mirrors Java `SessionContextHolder.setCurrentSession(Session)` (null -> remove).
pub fn set_current_session(session: Option<Arc<dyn SessionApi>>) {
    CURRENT_SESSION.with(|cell| *cell.borrow_mut() = session);
}

/// Clear the session bound to the executing thread.
/// Mirrors Java `SessionContextHolder.clearCurrentSession()`.
pub fn clear_current_session() {
    CURRENT_SESSION.with(|cell| *cell.borrow_mut() = None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::session::create_agent_session;
    use std::collections::HashMap;
    use std::sync::Arc;

    #[test]
    fn set_get_clear_current_session() {
        assert!(get_current_session().is_none());
        let session: Arc<dyn SessionApi> =
            Arc::new(create_agent_session(Some("ctx-1"), None));
        set_current_session(Some(session.clone()));
        let got = get_current_session().expect("bound");
        assert_eq!(got.get_session_id(), "ctx-1");
        clear_current_session();
        assert!(get_current_session().is_none());
    }

    #[test]
    fn set_none_clears() {
        let session: Arc<dyn SessionApi> =
            Arc::new(create_agent_session(Some("ctx-2"), None));
        set_current_session(Some(session));
        assert!(get_current_session().is_some());
        set_current_session(None); // null -> remove (Java parity)
        assert!(get_current_session().is_none());
    }

    #[test]
    fn current_session_dispatches_trait_methods() {
        let session: Arc<dyn SessionApi> =
            Arc::new(create_agent_session(Some("ctx-3"), None));
        set_current_session(Some(session));
        let got = get_current_session().unwrap();
        // Trait dispatch: update_state + get_state round-trip.
        let mut upd = HashMap::new();
        upd.insert("k".to_string(), serde_json::json!("v"));
        got.update_state(&upd).unwrap();
        assert_eq!(got.get_state("k"), Some(serde_json::json!("v")));
        // current_operator_id default (Session overrides to a real field).
        got.set_current_operator_id(Some("op-1"));
        assert_eq!(got.get_current_operator_id(), Some("op-1".to_string()));
        clear_current_session();
    }
}
