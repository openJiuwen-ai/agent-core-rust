//! Generic lifecycle hooks for resources attached to a native ReActAgent.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

type Cleanup = Box<dyn FnOnce() + Send + 'static>;
type CleanupRegistry = HashMap<usize, HashMap<u64, Cleanup>>;

static CLEANUPS: OnceLock<Mutex<CleanupRegistry>> = OnceLock::new();
static NEXT_CLEANUP_ID: AtomicU64 = AtomicU64::new(1);

fn cleanups() -> &'static Mutex<CleanupRegistry> {
    CLEANUPS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn agent_instance_key<T>(agent: &Arc<tokio::sync::Mutex<T>>) -> usize {
    Arc::as_ptr(agent) as usize
}

pub(crate) fn register_agent_cleanup<T>(
    agent: &Arc<tokio::sync::Mutex<T>>,
    cleanup: impl FnOnce() + Send + 'static,
) -> u64 {
    let id = NEXT_CLEANUP_ID.fetch_add(1, Ordering::Relaxed);
    cleanups()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .entry(agent_instance_key(agent))
        .or_default()
        .insert(id, Box::new(cleanup));
    id
}

pub(crate) fn unregister_agent_cleanup<T>(agent: &Arc<tokio::sync::Mutex<T>>, id: u64) {
    let mut registry = cleanups()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let key = agent_instance_key(agent);
    if let Some(entries) = registry.get_mut(&key) {
        entries.remove(&id);
        if entries.is_empty() {
            registry.remove(&key);
        }
    }
}

pub(crate) fn run_agent_cleanups<T>(agent: &Arc<tokio::sync::Mutex<T>>) {
    let entries = cleanups()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(&agent_instance_key(agent))
        .unwrap_or_default();
    for cleanup in entries.into_values() {
        cleanup();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_is_scoped_to_agent_instance_and_runs_once() {
        let first = Arc::new(tokio::sync::Mutex::new(1_u8));
        let second = Arc::new(tokio::sync::Mutex::new(2_u8));
        let cleaned = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cleaned_by_callback = cleaned.clone();
        register_agent_cleanup(&first, move || {
            cleaned_by_callback.fetch_add(1, Ordering::SeqCst);
        });

        run_agent_cleanups(&second);
        assert_eq!(cleaned.load(Ordering::SeqCst), 0);
        run_agent_cleanups(&first);
        run_agent_cleanups(&first);
        assert_eq!(cleaned.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn cleanup_can_be_unregistered() {
        let agent = Arc::new(tokio::sync::Mutex::new(()));
        let cleaned = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cleaned_by_callback = cleaned.clone();
        let id = register_agent_cleanup(&agent, move || {
            cleaned_by_callback.store(true, Ordering::SeqCst);
        });
        unregister_agent_cleanup(&agent, id);
        run_agent_cleanups(&agent);
        assert!(!cleaned.load(Ordering::SeqCst));
    }
}
