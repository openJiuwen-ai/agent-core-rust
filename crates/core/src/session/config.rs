use std::collections::HashMap;
use std::sync::{Mutex, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::common::exception::{system_error, validate_error, BaseError, StatusCode};
use crate::session::constants;

/// Agent-config metadata - the (id, name, event) triple Java carries in
/// `Config.MetadataLike`. The agent ID/name used by `AgentSession::agent_id()`
/// is read from here (Java: `config.getAgentConfig() instanceof MetadataLike`).
///
/// Mirrors Java `com.openjiuwen.core.session.config.Config.MetadataLike`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentConfigMeta {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub event: Option<String>,
}

impl AgentConfigMeta {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_id_name(id: &str, name: &str) -> Self {
        Self {
            id: Some(id.to_string()),
            name: Some(name.to_string()),
            event: None,
        }
    }

    /// Full constructor mirroring Java `MetadataLike(id, name, event)`.
    pub fn with_id_name_event(id: &str, name: &str, event: &str) -> Self {
        Self {
            id: Some(id.to_string()),
            name: Some(name.to_string()),
            event: Some(event.to_string()),
        }
    }

    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    pub fn event(&self) -> Option<&str> {
        self.event.as_deref()
    }
}

/// Env-var -> config-key pairs. Mirrors Java `Config.ENV_CONFIG_KEYS` (the
/// subset of env vars that override builtin config defaults).
const ENV_CONFIG_KEYS: &[(&str, &str)] = &[
    (
        constants::WORKFLOW_EXECUTE_TIMEOUT_ENV_KEY,
        constants::WORKFLOW_EXECUTE_TIMEOUT,
    ),
    (
        constants::WORKFLOW_STREAM_FRAME_TIMEOUT_ENV_KEY,
        constants::WORKFLOW_STREAM_FRAME_TIMEOUT,
    ),
    (
        constants::WORKFLOW_STREAM_FIRST_FRAME_TIMEOUT_ENV_KEY,
        constants::WORKFLOW_STREAM_FIRST_FRAME_TIMEOUT,
    ),
    (
        constants::COMP_STREAM_CALL_TIMEOUT_ENV_KEY,
        constants::COMP_STREAM_CALL_TIMEOUT_KEY,
    ),
    (
        constants::STREAM_INPUT_GEN_TIMEOUT_ENV_KEY,
        constants::STREAM_INPUT_GEN_TIMEOUT_KEY,
    ),
    (
        constants::LOOP_NUMBER_MAX_LIMIT_ENV_KEY,
        constants::LOOP_NUMBER_MAX_LIMIT_KEY,
    ),
    (
        constants::FORCE_DEL_WORKFLOW_STATE_ENV_KEY,
        constants::FORCE_DEL_WORKFLOW_STATE_KEY,
    ),
];

/// Env-var -> coercion type. 5 floats, 1 int, 1 bool. Mirrors Java
/// `Config.ENV_CONFIG_TYPES`.
const ENV_CONFIG_TYPES: &[(&str, &str)] = &[
    (constants::WORKFLOW_EXECUTE_TIMEOUT_ENV_KEY, "float"),
    (constants::WORKFLOW_STREAM_FRAME_TIMEOUT_ENV_KEY, "float"),
    (
        constants::WORKFLOW_STREAM_FIRST_FRAME_TIMEOUT_ENV_KEY,
        "float",
    ),
    (constants::COMP_STREAM_CALL_TIMEOUT_ENV_KEY, "float"),
    (constants::STREAM_INPUT_GEN_TIMEOUT_ENV_KEY, "float"),
    (constants::LOOP_NUMBER_MAX_LIMIT_ENV_KEY, "int"),
    (constants::FORCE_DEL_WORKFLOW_STATE_ENV_KEY, "bool"),
];

fn env_config_type(env_key: &str) -> Option<&'static str> {
    ENV_CONFIG_TYPES
        .iter()
        .find(|(k, _)| *k == env_key)
        .map(|(_, t)| *t)
}

/// Thread-local workflow-session-vars override. Mirrors Java
/// `Config.WORKFLOW_SESSION_VARS` (`ThreadLocal<Map<String,Object>>`).
///
/// Async caveat: `thread_local!` is thread-bound, not task-bound - a tokio
/// task migrated across worker threads between `.await` points loses the
/// binding. This matches Java's `ThreadLocal` semantics (also thread-bound).
/// `Config::new()` / `load_env_configs()` run synchronously without crossing
/// awaits, so the binding is stable during config construction. Values
/// stuffed here are stringified via `String.valueOf` then re-parsed through
/// the normal coercion (see `value_to_env_string`).
thread_local! {
    static WORKFLOW_SESSION_VARS: std::cell::RefCell<HashMap<String, Value>> =
        std::cell::RefCell::new(HashMap::new());
}

/// Set a thread-local workflow-session-var override (wins over the process env
/// and builtin defaults on the next `Config::new()`).
pub fn set_session_var(key: &str, value: Value) {
    WORKFLOW_SESSION_VARS.with(|cell| {
        cell.borrow_mut().insert(key.to_string(), value);
    });
}

/// Read a thread-local workflow-session-var override.
pub fn get_session_var(key: &str) -> Option<Value> {
    WORKFLOW_SESSION_VARS.with(|cell| cell.borrow().get(key).cloned())
}

/// Clear all thread-local workflow-session-var overrides for this thread.
pub fn clear_session_vars() {
    WORKFLOW_SESSION_VARS.with(|cell| cell.borrow_mut().clear());
}

/// Session configuration holding environment variables, agent-config metadata,
/// callback metadata, and workflow configs.
///
/// Mirrors Java `com.openjiuwen.core.session.config.Config`. On construction
/// `load_builtin_configs` seeds the builtin timeout/limit defaults (Java
/// `loadEnvs -> loadBuiltinConfigs -> loadEnvConfigs -> trySetEnv`), then
/// overlays process-env and thread-local overrides.
///
/// Interior mutability (`Mutex`/`RwLock`) lets the host mutate config at
/// runtime while the session hands out shared `&Config` reads - matching
/// Java's `ConcurrentHashMap`-backed `Config`. Read paths clone out of the
/// lock so no borrow crosses an `await`.
pub struct Config {
    envs: Mutex<HashMap<String, Value>>,
    agent_config: Mutex<Option<AgentConfigMeta>>,
    /// Java: `ConcurrentHashMap<String, MetadataLike> callbackMetadata`.
    callback_metadata: RwLock<HashMap<String, AgentConfigMeta>>,
    /// Java: `ConcurrentHashMap<String, Object> workflowConfigs`.
    workflow_configs: RwLock<HashMap<String, Value>>,
}

// Manual Debug/Clone: lock fields don't derive.
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let envs = self.envs.lock().map(|m| m.len()).unwrap_or(0);
        f.debug_struct("Config")
            .field("envs_count", &envs)
            .field("agent_config", &self.agent_config())
            .finish_non_exhaustive()
    }
}

impl Clone for Config {
    fn clone(&self) -> Self {
        let envs = self.envs.lock().map(|m| m.clone()).unwrap_or_default();
        let agent_config = self.agent_config.lock().map(|m| m.clone()).unwrap_or(None);
        let callback_metadata = self
            .callback_metadata
            .read()
            .map(|m| m.clone())
            .unwrap_or_default();
        let workflow_configs = self
            .workflow_configs
            .read()
            .map(|m| m.clone())
            .unwrap_or_default();
        Self {
            envs: Mutex::new(envs),
            agent_config: Mutex::new(agent_config),
            callback_metadata: RwLock::new(callback_metadata),
            workflow_configs: RwLock::new(workflow_configs),
        }
    }
}

impl Config {
    pub fn new() -> Self {
        let c = Self {
            envs: Mutex::new(HashMap::new()),
            agent_config: Mutex::new(None),
            callback_metadata: RwLock::new(HashMap::new()),
            workflow_configs: RwLock::new(HashMap::new()),
        };
        c.load_builtin_configs();
        c
    }

    /// Seed builtin defaults, then overlay process-env + thread-local
    /// overrides. Mirrors Java `Config.loadBuiltinConfigs`.
    fn load_builtin_configs(&self) {
        let mut builtin: HashMap<String, Value> = HashMap::new();
        builtin.insert(
            constants::COMP_STREAM_CALL_TIMEOUT_KEY.to_string(),
            json!(-1.0_f64),
        );
        builtin.insert(
            constants::STREAM_INPUT_GEN_TIMEOUT_KEY.to_string(),
            json!(-1.0_f64),
        );
        builtin.insert(
            constants::END_COMP_TEMPLATE_BATCH_READER_TIMEOUT_KEY.to_string(),
            json!(5.0_f64),
        );
        builtin.insert(
            constants::END_COMP_TEMPLATE_RENDER_POSITION_TIMEOUT_KEY.to_string(),
            json!(5.0_f64),
        );
        builtin.insert(
            constants::WORKFLOW_EXECUTE_TIMEOUT.to_string(),
            json!(60.0_f64),
        );
        builtin.insert(
            constants::WORKFLOW_STREAM_FRAME_TIMEOUT.to_string(),
            json!(-1.0_f64),
        );
        builtin.insert(
            constants::WORKFLOW_STREAM_FIRST_FRAME_TIMEOUT.to_string(),
            json!(-1.0_f64),
        );
        builtin.insert(
            constants::LOOP_NUMBER_MAX_LIMIT_KEY.to_string(),
            json!(constants::LOOP_NUMBER_MAX_LIMIT_DEFAULT),
        );
        builtin.insert(
            constants::FORCE_DEL_WORKFLOW_STATE_KEY.to_string(),
            json!(false),
        );

        // Process env + thread-local override win over the builtins above.
        let env_configs = Self::load_env_configs();
        for (k, v) in env_configs {
            builtin.insert(k, v);
        }
        self.set_envs(&builtin);
    }

    /// Read process env + thread-local overrides for the `ENV_CONFIG_KEYS`
    /// set, coercing each to its typed value. Mirrors Java `loadEnvConfigs`.
    fn load_env_configs() -> HashMap<String, Value> {
        let mut env_configs: HashMap<String, Value> = HashMap::new();
        for (env_key, config_key) in ENV_CONFIG_KEYS {
            // 1. Process env (System.getenv).
            if let Ok(value) = std::env::var(env_key) {
                try_set_env(&mut env_configs, config_key, env_key, &value);
            }
            // 2. Thread-local override (wins over process env).
            let session_var =
                WORKFLOW_SESSION_VARS.with(|cell| cell.borrow().get(*env_key).cloned());
            if let Some(sv) = session_var {
                let s = value_to_env_string(&sv); // String.valueOf(sessionVar)
                try_set_env(&mut env_configs, config_key, env_key, &s);
            }
        }
        env_configs
    }

    /// Set a single env var.
    pub fn set_env(&self, key: &str, value: Value) {
        if let Ok(mut m) = self.envs.lock() {
            m.insert(key.to_string(), value);
        }
    }

    /// Bulk-set env vars (merges, overwriting existing keys).
    /// Mirrors Java `Config.setEnvs(Map<String,Object>)`.
    pub fn set_envs(&self, envs: &HashMap<String, Value>) {
        if let Ok(mut m) = self.envs.lock() {
            for (k, v) in envs {
                m.insert(k.clone(), v.clone());
            }
        }
    }

    /// Get an env var by key (None if absent).
    pub fn get_env(&self, key: &str) -> Option<Value> {
        self.envs.lock().ok().and_then(|m| m.get(key).cloned())
    }

    /// Get an env var by key with a default (mirrors `getEnv(key, defaultValue)`).
    pub fn get_env_or(&self, key: &str, default: Value) -> Value {
        self.get_env(key).unwrap_or(default)
    }

    /// Whether workflow checkpoints may be force-cleared on non-interactive
    /// re-entry (Java `config.getEnv(FORCE_DEL_WORKFLOW_STATE_KEY)`). Confines
    /// the env key name to the session domain - the checkpointer seam consumes
    /// a plain bool.
    pub fn force_delete_workflow_state(&self) -> bool {
        self.get_env_or(constants::FORCE_DEL_WORKFLOW_STATE_KEY, Value::Bool(false))
            .as_bool()
            .unwrap_or(false)
    }

    /// A snapshot copy of all env vars (mirrors `getEnvs()` returning a fresh
    /// `HashMap`).
    pub fn get_envs(&self) -> HashMap<String, Value> {
        self.envs.lock().map(|m| m.clone()).unwrap_or_default()
    }

    /// Set the agent-config metadata. Mirrors Java `setAgentConfig(null)` which
    /// clears - pass `AgentConfigMeta::default()` to clear id/name/event.
    pub fn set_agent_config(&self, meta: AgentConfigMeta) {
        if let Ok(mut m) = self.agent_config.lock() {
            *m = Some(meta);
        }
    }

    /// Get the agent-config metadata (cloned).
    pub fn agent_config(&self) -> Option<AgentConfigMeta> {
        self.agent_config.lock().ok().and_then(|m| m.clone())
    }

    /// Register a callback's metadata under its id. Mirrors Java
    /// `Config.callbackMetadata.put(id, meta)`.
    pub fn register_callback(&self, id: &str, meta: AgentConfigMeta) {
        if let Ok(mut m) = self.callback_metadata.write() {
            m.insert(id.to_string(), meta);
        }
    }

    /// Snapshot of the callback-metadata map (defensive copy).
    /// Mirrors Java `Config.getCallbackMetadata()`.
    pub fn get_callback_metadata(&self) -> HashMap<String, AgentConfigMeta> {
        self.callback_metadata
            .read()
            .map(|m| m.clone())
            .unwrap_or_default()
    }

    /// Add a workflow config under `workflow_id`. Mirrors Java
    /// `addWorkflowConfig(id, config)` - throws `IllegalArgumentException` on a
    /// null config; Rust returns `validate_error(SessionError, ...)`.
    pub fn add_workflow_config(
        &self,
        workflow_id: &str,
        workflow_config: Value,
    ) -> Result<(), BaseError> {
        if workflow_config.is_null() {
            return Err(validate_error(
                StatusCode::SessionError,
                "workflow config is invalid, cannot be null",
            ));
        }
        let mut m = self
            .workflow_configs
            .write()
            .map_err(|_| system_error(StatusCode::SessionError, "lock poisoned"))?;
        m.insert(workflow_id.to_string(), workflow_config);
        Ok(())
    }

    /// Get a workflow config by id (None if absent). Mirrors Java
    /// `getWorkflowConfig(id)` (which throws on null id; `&str` is non-null in
    /// Rust so the check is structural).
    pub fn get_workflow_config(&self, workflow_id: &str) -> Option<Value> {
        self.workflow_configs
            .read()
            .ok()
            .and_then(|m| m.get(workflow_id).cloned())
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::new()
    }
}

/// Coerce a string env value into its typed `Value`, logging (not throwing) on
/// parse failure. Mirrors Java `Config.trySetEnv`.
fn try_set_env(
    env_configs: &mut HashMap<String, Value>,
    config_key: &str,
    env_key: &str,
    value: &str,
) {
    if value.is_empty() {
        return; // Java: skip null/empty
    }
    match env_config_type(env_key) {
        None => {
            env_configs.insert(config_key.to_string(), Value::String(value.to_string()));
        }
        Some("float") => match value.parse::<f64>() {
            Ok(f) => {
                env_configs.insert(config_key.to_string(), json!(f));
            }
            Err(_) => log::warn!(
                target: "session",
                "Invalid float value for env variable: envKey={}, value={}",
                env_key,
                value
            ),
        },
        Some("int") => match value.parse::<i64>() {
            // Java Integer.parseInt; i64 fits JSON Number and avoids overflow.
            Ok(i) => {
                env_configs.insert(config_key.to_string(), json!(i));
            }
            Err(_) => log::warn!(
                target: "session",
                "Invalid int value for env variable: envKey={}, value={}",
                env_key,
                value
            ),
        },
        Some("bool") => {
            // STRICT: only exact "true"/"false" (case-insensitive via Locale.ROOT).
            // NOT Boolean.parseBoolean (which silently returns false otherwise).
            match value.to_ascii_lowercase().as_str() {
                "true" => {
                    env_configs.insert(config_key.to_string(), Value::Bool(true));
                }
                "false" => {
                    env_configs.insert(config_key.to_string(), Value::Bool(false));
                }
                _ => log::warn!(
                    target: "session",
                    "Invalid bool value for env variable: envKey={}, value={}",
                    env_key,
                    value
                ),
            }
        }
        Some(_) => {
            env_configs.insert(config_key.to_string(), Value::String(value.to_string()));
        }
    }
}

/// Java `String.valueOf(Object)` equivalent for thread-local override values.
fn value_to_env_string(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        _ => v.to_string(), // arrays/objects -> JSON (unusual path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_new_seeds_builtin_defaults() {
        // Config::new() now loads builtin timeout/limit defaults (Java parity).
        let config = Config::new();
        assert_eq!(
            config.get_env(constants::WORKFLOW_EXECUTE_TIMEOUT),
            Some(json!(60.0_f64))
        );
        assert_eq!(
            config.get_env(constants::COMP_STREAM_CALL_TIMEOUT_KEY),
            Some(json!(-1.0_f64))
        );
        assert_eq!(
            config.get_env(constants::LOOP_NUMBER_MAX_LIMIT_KEY),
            Some(json!(constants::LOOP_NUMBER_MAX_LIMIT_DEFAULT))
        );
        assert_eq!(
            config.get_env(constants::FORCE_DEL_WORKFLOW_STATE_KEY),
            Some(json!(false))
        );
    }

    #[test]
    fn config_set_get_env() {
        let config = Config::new();
        config.set_env("key", json!("value"));
        assert_eq!(config.get_env("key").unwrap(), json!("value"));
        assert!(config.get_env("missing").is_none());
    }

    #[test]
    fn config_set_envs_bulk_merges() {
        let config = Config::new();
        config.set_env("a", json!(1));
        let mut batch = HashMap::new();
        batch.insert("b".to_string(), json!(2));
        batch.insert("a".to_string(), json!(99));
        config.set_envs(&batch);
        let envs = config.get_envs();
        assert_eq!(envs["a"], json!(99));
        assert_eq!(envs["b"], json!(2));
    }

    #[test]
    fn config_get_env_or_default() {
        let config = Config::new();
        assert_eq!(config.get_env_or("missing", json!("def")), json!("def"));
        config.set_env("present", json!("val"));
        assert_eq!(config.get_env_or("present", json!("def")), json!("val"));
    }

    #[test]
    fn config_agent_config_roundtrip() {
        let config = Config::new();
        assert!(config.agent_config().is_none());
        config.set_agent_config(AgentConfigMeta::with_id_name("agent-1", "demo"));
        let meta = config.agent_config().expect("set");
        assert_eq!(meta.id(), Some("agent-1"));
        assert_eq!(meta.name(), Some("demo"));
    }

    #[test]
    fn config_clone_preserves_envs() {
        let config = Config::new();
        config.set_env("k", json!("v"));
        let cloned = config.clone();
        assert_eq!(cloned.get_env("k").unwrap(), json!("v"));
        // Builtins survive clone too.
        assert_eq!(
            cloned.get_env(constants::WORKFLOW_EXECUTE_TIMEOUT),
            Some(json!(60.0_f64))
        );
    }

    #[test]
    fn config_workflow_config_add_get() {
        let config = Config::new();
        assert!(config.get_workflow_config("wf-1").is_none());
        config
            .add_workflow_config("wf-1", json!({"spec": "x"}))
            .unwrap();
        assert_eq!(
            config.get_workflow_config("wf-1").unwrap(),
            json!({"spec": "x"})
        );
    }

    #[test]
    fn config_add_workflow_config_rejects_null() {
        let config = Config::new();
        let err = config.add_workflow_config("wf-1", Value::Null).unwrap_err();
        assert!(format!("{err}").contains("workflow config is invalid"));
    }

    #[test]
    fn config_callback_metadata_roundtrip() {
        let config = Config::new();
        config.register_callback(
            "cb-1",
            AgentConfigMeta::with_id_name_event("cb-1", "name", "event"),
        );
        let md = config.get_callback_metadata();
        assert_eq!(md.get("cb-1").unwrap().event(), Some("event"));
    }

    #[test]
    fn try_set_env_coerces_types() {
        let mut m = HashMap::new();
        try_set_env(&mut m, "_k_float", "WORKFLOW_EXECUTE_TIMEOUT", "1.5");
        try_set_env(&mut m, "_k_int", "LOOP_NUMBER_MAX_LIMIT", "42");
        try_set_env(&mut m, "_k_bool", "FORCE_DEL_WORKFLOW_STATE", "True");
        try_set_env(
            &mut m,
            "_k_bad_float",
            "WORKFLOW_EXECUTE_TIMEOUT",
            "not-a-number",
        );
        try_set_env(&mut m, "_k_bad_bool", "FORCE_DEL_WORKFLOW_STATE", "maybe");
        try_set_env(&mut m, "_k_empty", "WORKFLOW_EXECUTE_TIMEOUT", "");
        assert_eq!(m.get("_k_float").unwrap(), &json!(1.5_f64));
        assert_eq!(m.get("_k_int").unwrap(), &json!(42_i64));
        assert_eq!(m.get("_k_bool").unwrap(), &Value::Bool(true));
        // Bad float/bool: warning logged, default retained (key absent).
        assert!(m.get("_k_bad_float").is_none());
        assert!(m.get("_k_bad_bool").is_none());
        assert!(m.get("_k_empty").is_none());
    }

    #[test]
    fn session_var_overrides_env_on_next_new() {
        // Thread-local override wins over the builtin default.
        set_session_var(constants::WORKFLOW_EXECUTE_TIMEOUT_ENV_KEY, json!(120.0));
        let config = Config::new();
        assert_eq!(
            config.get_env(constants::WORKFLOW_EXECUTE_TIMEOUT),
            Some(json!(120.0_f64))
        );
        clear_session_vars();
        // After clearing, a fresh config reverts to the builtin default.
        let config2 = Config::new();
        assert_eq!(
            config2.get_env(constants::WORKFLOW_EXECUTE_TIMEOUT),
            Some(json!(60.0_f64))
        );
    }
}
