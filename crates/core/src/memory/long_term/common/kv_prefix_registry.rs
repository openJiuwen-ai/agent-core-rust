//! `KvPrefixRegistry` — the port of `openjiuwen/core/memory/common/kv_prefix_registry.py`.
//!
//! The memory modules that keep state in the KV store register their key
//! prefixes here (`variable_manager.py:29-32`,
//! `scope_user_mapping_manager.py:81`, `user_mem_store.py:33-35`), so that the
//! set of live prefixes is discoverable rather than hard-coded. What read it
//! upstream was the KV migrator; that path is out of this port (D11), so the
//! registry is carried as the engine-held bookkeeping §5.2 calls for — a module
//! that adds or drops a prefix keeps the registry truthful either way.
//!
//! # Divergences (documented)
//!
//! 1. **No module-level singleton (D6).** Upstream ends the file with
//!    `kv_prefix_registry = KvPrefixRegistry()` (`:86`) and every module
//!    imports that instance; the port makes it a value the engine constructs
//!    and hands to the modules that register, the same de-globalisation as
//!    every other registry in this batch (§5.2).
//! 2. **The two sets share one `Mutex`.** Upstream's sets are plain attributes
//!    touched without a lock; the port's methods take `&self` (registration
//!    happens during another object's construction), so the state sits behind
//!    one lock rather than two — two locks would need a fixed acquisition
//!    order to stay deadlock-free, which one lock makes moot.
//! 3. **A bad prefix returns `PARAM_ERROR`, not `ValueError`.** Upstream
//!    raises a bare `ValueError` for an empty or whitespace-only prefix
//!    (`:43-44`, `:59-60`); the crate's error channel is [`BaseError`], and
//!    `StatusCode::ParamError` (188001, "parameter error") is its generic
//!    invalid-argument code.
//! 4. **`get_all_prefixes` returns a `BTreeSet`.** Upstream copies a `set`;
//!    the ordered set is the port's convention for an unordered collection
//!    whose iteration order should at least be reproducible.

use std::collections::BTreeSet;
use std::sync::Mutex;

use crate::common::exception::{BaseError, StatusCode, build_error};

/// The registry's two sets, under one lock (divergence 2).
#[derive(Default)]
struct RegistryState {
    all: BTreeSet<String>,
    current: BTreeSet<String>,
}

/// Python `KvPrefixRegistry` (`common/kv_prefix_registry.py:6`).
pub struct KvPrefixRegistry {
    state: Mutex<RegistryState>,
}

impl Default for KvPrefixRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl KvPrefixRegistry {
    /// `KvPrefixRegistry()` (`:29`).
    pub fn new() -> Self {
        Self {
            state: Mutex::new(RegistryState::default()),
        }
    }

    /// `register_current` (`:33`) — an active prefix.
    pub fn register_current(&self, prefix: &str) -> Result<(), BaseError> {
        check_prefix(prefix)?;
        let mut state = self.lock();
        if state.current.insert(prefix.to_string()) {
            state.all.insert(prefix.to_string());
        }
        Ok(())
    }

    /// `register_legacy` (`:49`) — a prefix that may still exist in stored
    /// data but is no longer written.
    pub fn register_legacy(&self, prefix: &str) -> Result<(), BaseError> {
        check_prefix(prefix)?;
        self.lock().all.insert(prefix.to_string());
        Ok(())
    }

    /// `get_all_prefixes` (`:64`) — both kinds, as a copy.
    pub fn get_all_prefixes(&self) -> BTreeSet<String> {
        self.lock().all.clone()
    }

    /// `unregister` (`:75`) — drop a prefix from both sets.
    pub fn unregister(&self, prefix: &str) {
        let mut state = self.lock();
        state.all.remove(prefix);
        state.current.remove(prefix);
    }

    /// A poisoned lock is not a correctness problem here — the guarded state is
    /// two sets with no invariant that a panic could break — so the guard is
    /// taken through the poison.
    fn lock(&self) -> std::sync::MutexGuard<'_, RegistryState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The empty/whitespace check both register methods share (`:43-44`, `:59-60`).
fn check_prefix(prefix: &str) -> Result<(), BaseError> {
    if prefix.trim().is_empty() {
        return Err(build_error(
            StatusCode::ParamError,
            format!("Prefix cannot be empty or contain only whitespace characters: '{prefix}'"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_current_prefix_shows_up_in_both_views() {
        // :45-47 — `current.add` also fills `all`.
        let registry = KvPrefixRegistry::new();
        registry.register_current("UMD_NEW").expect("register");
        assert_eq!(
            registry.get_all_prefixes(),
            BTreeSet::from(["UMD_NEW".to_string()])
        );
    }

    #[test]
    fn a_legacy_prefix_shows_up_only_in_all() {
        // :61-62 — legacy never enters `current`.
        let registry = KvPrefixRegistry::new();
        registry.register_legacy("UMD").expect("register");
        assert_eq!(
            registry.get_all_prefixes(),
            BTreeSet::from(["UMD".to_string()])
        );

        // ... and re-registering it as current promotes it.
        registry.register_current("UMD").expect("register");
        assert_eq!(
            registry.get_all_prefixes(),
            BTreeSet::from(["UMD".to_string()])
        );
    }

    #[test]
    fn duplicate_registrations_are_idempotent() {
        let registry = KvPrefixRegistry::new();
        registry.register_current("P").expect("register");
        registry.register_current("P").expect("register");
        assert_eq!(registry.get_all_prefixes().len(), 1);
    }

    #[test]
    fn unregister_clears_the_prefix_from_both_sets() {
        // :82-83 — `discard` on both.
        let registry = KvPrefixRegistry::new();
        registry.register_current("P").expect("register");
        registry.unregister("P");
        assert!(registry.get_all_prefixes().is_empty());

        // Unregistering an unknown prefix is a no-op (:82-83 use `discard`).
        registry.unregister("never-registered");
        assert!(registry.get_all_prefixes().is_empty());
    }

    #[test]
    fn an_empty_or_blank_prefix_is_rejected() {
        // :43-44 / :59-60 — the ValueError becomes PARAM_ERROR (188001).
        let registry = KvPrefixRegistry::new();
        for bad in ["", "   ", "\t\n"] {
            let err = registry.register_current(bad).expect_err("must reject");
            assert_eq!(err.code(), 188001);
            let err = registry.register_legacy(bad).expect_err("must reject");
            assert_eq!(err.code(), 188001);
        }
        assert!(registry.get_all_prefixes().is_empty());
    }

    #[test]
    fn a_fresh_registry_is_empty_and_constructible_by_default() {
        assert!(KvPrefixRegistry::default().get_all_prefixes().is_empty());
    }
}
