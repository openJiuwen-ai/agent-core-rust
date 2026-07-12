use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

/// Session state — key-value store for per-session data.
///
/// Interior-mutable (`Mutex`-guarded `global` map) so a `&SessionState`
/// (shared behind an `Arc`, as `AgentSession` holds it) can mutate state at
/// runtime — matching Java's `ConcurrentHashMap`-backed `AgentStateCollection`.
/// Read paths clone out of the lock so no borrow crosses an `await`.
pub struct SessionState {
    global: Mutex<HashMap<String, serde_json::Value>>,
}

// Manual Debug/Clone: the Mutex field doesn't derive.
impl std::fmt::Debug for SessionState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let len = self.global.lock().map(|m| m.len()).unwrap_or(0);
        f.debug_struct("SessionState")
            .field("global_count", &len)
            .finish()
    }
}

impl Clone for SessionState {
    fn clone(&self) -> Self {
        let global = self.global.lock().map(|m| m.clone()).unwrap_or_default();
        Self {
            global: Mutex::new(global),
        }
    }
}

impl Serialize for SessionState {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let global = self.global.lock().map_err(|_| serde::ser::Error::custom("state lock poisoned"))?;
        global.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SessionState {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let global = HashMap::<String, serde_json::Value>::deserialize(deserializer)?;
        Ok(Self {
            global: Mutex::new(global),
        })
    }
}

impl SessionState {
    pub fn new() -> Self {
        Self {
            global: Mutex::new(HashMap::new()),
        }
    }

    /// Update global state from a map (merges, overwriting existing keys).
    /// Takes `&self` (interior mutability) so shared-state sessions can mutate.
    pub fn update_global(&self, data: &HashMap<String, serde_json::Value>) {
        if let Ok(mut m) = self.global.lock() {
            for (key, value) in data {
                m.insert(key.clone(), value.clone());
            }
        }
    }

    /// Get a global value by key (cloned out of the lock).
    pub fn get_global(&self, key: &str) -> Option<serde_json::Value> {
        self.global.lock().ok().and_then(|m| m.get(key).cloned())
    }

    /// Snapshot the full global state.
    pub fn dump(&self) -> HashMap<String, serde_json::Value> {
        self.global.lock().map(|m| m.clone()).unwrap_or_default()
    }

    /// Clear all global state.
    pub fn clear(&self) {
        if let Ok(mut m) = self.global.lock() {
            m.clear();
        }
    }
}

impl Default for SessionState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_and_get() {
        let state = SessionState::new();
        state.update_global(&HashMap::from([
            ("key".to_string(), serde_json::json!("value")),
        ]));
        assert_eq!(state.get_global("key").unwrap(), serde_json::json!("value"));
        assert!(state.get_global("missing").is_none());
    }

    #[test]
    fn dump_and_clear() {
        let state = SessionState::new();
        state.update_global(&HashMap::from([
            ("a".to_string(), serde_json::json!(1)),
        ]));
        assert_eq!(state.dump().len(), 1);
        state.clear();
        assert!(state.dump().is_empty());
    }

    #[test]
    fn shared_state_mutation_via_arc() {
        // A shared SessionState (as AgentSession holds it) must be mutable
        // from a shared reference — the whole point of interior mutability.
        let state = std::sync::Arc::new(SessionState::new());
        state.update_global(&HashMap::from([
            ("k".to_string(), serde_json::json!("v")),
        ]));
        assert_eq!(state.get_global("k").unwrap(), serde_json::json!("v"));
    }

    #[test]
    fn serde_roundtrip() {
        let state = SessionState::new();
        state.update_global(&HashMap::from([
            ("k".to_string(), serde_json::json!("v")),
        ]));
        let json = serde_json::to_string(&state).unwrap();
        let back: SessionState = serde_json::from_str(&json).unwrap();
        assert_eq!(back.get_global("k").unwrap(), serde_json::json!("v"));
    }
}
