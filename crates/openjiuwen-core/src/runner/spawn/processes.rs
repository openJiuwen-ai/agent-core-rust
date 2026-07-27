//! SpawnProcesses - parent-side entry that spawns a child process for an agent.
//!
//! Rust port of Java `SpawnProcesses.java`. Routes by `agent_kind`:
//! - `RUST_AGENT` (or `agent_type` present) -> launch the rust binary
//!   `openjiuwen-spawn` (B1 route, no current consumer).
//! - `CLASS_AGENT` / `TEAM_AGENT` (default) -> launch the java child
//!   `java -cp <classpath> com.openjiuwen.core.runner.spawn.ChildProcess`
//!   (java FQN resolution stays in java; rust cannot `Class.forName`).
//!
//! Either way the initial `INPUT` message carries `{agent_config, inputs}`
//! (java `Map.of("agent_config", ..., "inputs", ...)`).

use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::Value;
use uuid::Uuid;

use crate::common::exception::{BaseError, StatusCode, build_error};

use super::config::SpawnConfig;
use super::handle::SpawnedProcessHandle;
use super::message::{Message, MessageType, SpawnAgentKind};

/// Java child entry class (the rust parent launches the JVM on this class for
/// the CLASS_AGENT / TEAM_AGENT routes).
const JAVA_CHILD_CLASS: &str = "com.openjiuwen.core.runner.spawn.ChildProcess";

/// Rust binary name (B1 route). `.exe` is appended on Windows.
const RUST_BINARY_NAME: &str = "openjiuwen-spawn";

/// `SpawnProcesses` is a namespace of free functions (Java marks it `final`
/// with a private ctor); rust mirrors it as a unit struct with associated fns.
pub struct SpawnProcesses;

impl SpawnProcesses {
    /// Spawn a child process for `agent_config` + `inputs` and return a handle
    /// (Java `SpawnProcesses.spawnProcess(agentConfig, inputs, config)`).
    ///
    /// The `agent_config` + `inputs` are forwarded as opaque [`Value`]s in the
    /// initial `INPUT` payload (no parse/reserialize, so no extra-field loss);
    /// the child parses `agent_config` to extract its route-specific fields.
    pub fn spawn_process(
        agent_config: &Value,
        inputs: &Value,
        config: Option<&SpawnConfig>,
    ) -> Result<SpawnedProcessHandle, BaseError> {
        let process_id = Uuid::new_v4().to_string();
        let mut cmd = if is_rust_route(agent_config) {
            Command::new(resolve_rust_binary()?)
        } else {
            let java_home = resolve_java_home()?;
            let classpath = resolve_classpath()?;
            let mut c = Command::new(format!("{java_home}/bin/java"));
            c.arg("-cp").arg(classpath).arg(JAVA_CHILD_CLASS);
            c
        };
        cmd.env("OPENJIUWEN_SPAWN_PROCESS", "1");
        if let Some(log) = agent_config.get("logging_config") {
            cmd.env("OPENJIUWEN_SPAWN_LOGGING_CONFIG", log.to_string());
        }
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let child = cmd.spawn().map_err(|e| {
            build_error(
                StatusCode::RunnerError,
                format!("Failed to spawn child process: {e}"),
            )
        })?;
        let handle = SpawnedProcessHandle::new(process_id, child, config.cloned());
        let init_payload = serde_json::json!({
            "agent_config": agent_config,
            "inputs": inputs,
        });
        handle.send_message(&Message::new(MessageType::Input, init_payload))?;
        Ok(handle)
    }
}

/// Whether `agent_config` targets the rust-binary route (B1): `agent_kind ==
/// rust_agent`, or an `agent_type` field is present.
fn is_rust_route(agent_config: &Value) -> bool {
    if let Some(kind) = agent_config.get("agent_kind").and_then(|v| v.as_str()) {
        if SpawnAgentKind::from_value(kind) == Some(SpawnAgentKind::RustAgent) {
            return true;
        }
    }
    agent_config.get("agent_type").map(|v| !v.is_null()).unwrap_or(false)
}

/// Resolve the rust spawn binary path (B1 route). Env
/// `OPENJIUWEN_SPAWN_BINARY` wins; otherwise look next to the current
/// executable (build.sh / start.sh install the binary alongside the host).
fn resolve_rust_binary() -> Result<PathBuf, BaseError> {
    if let Ok(p) = std::env::var("OPENJIUWEN_SPAWN_BINARY") {
        return Ok(PathBuf::from(p));
    }
    let exe = std::env::current_exe()
        .map_err(|e| build_error(StatusCode::ConfigError, format!("current_exe: {e}")))?;
    let dir = exe.parent().unwrap_or_else(|| std::path::Path::new("."));
    let name = if cfg!(windows) {
        format!("{RUST_BINARY_NAME}.exe")
    } else {
        RUST_BINARY_NAME.to_string()
    };
    Ok(dir.join(name))
}

/// Resolve `java.home` for the java-child route. The JNI layer sets
/// `OPENJIUWEN_JAVA_HOME` from the JVM `java.home` system property at init;
/// `JAVA_HOME` is a fallback for pure-rust (PyO3) callers.
fn resolve_java_home() -> Result<String, BaseError> {
    std::env::var("OPENJIUWEN_JAVA_HOME").or_else(|_| std::env::var("JAVA_HOME")).map_err(|_| {
        build_error(
            StatusCode::ConfigError,
            "java home not set (OPENJIUWEN_JAVA_HOME/JAVA_HOME) for java-child spawn route",
        )
    })
}

/// Resolve `java.class.path` for the java-child route (JNI sets
/// `OPENJIWEN_JAVA_CLASSPATH` from the JVM property; `CLASSPATH` fallback).
fn resolve_classpath() -> Result<String, BaseError> {
    std::env::var("OPENJIUWEN_JAVA_CLASSPATH")
        .or_else(|_| std::env::var("CLASSPATH"))
        .map_err(|_| {
            build_error(
                StatusCode::ConfigError,
                "java classpath not set (OPENJIUWEN_JAVA_CLASSPATH/CLASSPATH) for java-child spawn route",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_rust_route_by_kind() {
        assert!(is_rust_route(&serde_json::json!({"agent_kind": "rust_agent"})));
        assert!(is_rust_route(&serde_json::json!({"agent_type": "react"})));
        assert!(!is_rust_route(&serde_json::json!({"agent_kind": "class_agent"})));
        assert!(!is_rust_route(&serde_json::json!({"agent_kind": "team_agent"})));
        assert!(!is_rust_route(&serde_json::json!({})));
    }

    #[test]
    fn resolve_rust_binary_prefers_env() {
        std::env::set_var("OPENJIUWEN_SPAWN_BINARY", "/tmp/fake-spawn-bin");
        let p = resolve_rust_binary().unwrap();
        assert_eq!(p, PathBuf::from("/tmp/fake-spawn-bin"));
        std::env::remove_var("OPENJIUWEN_SPAWN_BINARY");
    }
}
