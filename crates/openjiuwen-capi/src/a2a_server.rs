//! A2A server C ABI surface — thin wrapper over
//! `openjiuwen_core::a2a::server::serve_with_shutdown`.
//!
//! Lifecycle mirrors the JNI bridge (`JniA2aServer.nativeServe` /
//! `nativeShutdown`): `new` validates and stores the config only, `start`
//! spawns the axum serve task on the shared tokio runtime
//! ([`crate::runtime::shared_runtime`]) with a oneshot graceful-shutdown
//! signal, `stop` fires the signal and awaits the serve task, and dropping the
//! handle stops implicitly. The executor is a `RustA2aExecutor` that resolves
//! `agent_id` against the core agent registries per request, so there is no
//! separate executor-binding entry — `start` takes the agent id.

use std::net::SocketAddr;
use std::sync::Mutex;

use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use openjiuwen_core::a2a::executor::RustA2aExecutor;
use openjiuwen_core::a2a::server::{build_card_from_json, serve_with_shutdown};

use crate::runtime::shared_runtime;

/// Opaque A2A server handle. `card_json` is validated at `new` and re-built at
/// `start` (storing the JSON instead of the SDK `AgentCard` keeps the handle
/// free of SDK type bounds). `state` holds the running server: the shutdown
/// signal sender plus the serve task's join handle.
pub struct OpenJiuwenA2aServer {
    bind_address: String,
    card_json: serde_json::Value,
    state: Mutex<ServerState>,
}

#[derive(Default)]
struct ServerState {
    shutdown_tx: Option<oneshot::Sender<()>>,
    /// The serve task's result is captured (not logged) so `stop` can report a
    /// bind/serve failure to the caller.
    join: Option<JoinHandle<Result<(), String>>>,
}

impl OpenJiuwenA2aServer {
    /// Validate `bind_address` (a `host:port` socket address) and `card_json`
    /// (see core `build_card_from_json`: name/description/version/`endpoint` or
    /// `supportedInterfaces`/skills/capabilities). Does not bind or listen.
    pub fn new(bind_address: String, card_json: serde_json::Value) -> Result<Self, String> {
        let bind_address = bind_address.trim().to_string();
        if bind_address.is_empty() {
            return Err("a2a server bind address must not be empty".to_string());
        }
        bind_address
            .parse::<SocketAddr>()
            .map_err(|e| format!("invalid a2a server bind address '{bind_address}': {e}"))?;
        build_card_from_json(&card_json).map_err(|e| e.message().to_string())?;
        Ok(Self {
            bind_address,
            card_json,
            state: Mutex::new(ServerState::default()),
        })
    }

    /// Spawn the serve task. A second `start` while running is an error.
    /// Non-blocking: the bind happens inside the serve task, so a bind failure
    /// (e.g. port in use) surfaces at `stop`, not here.
    pub fn start(&self, agent_id: &str) -> Result<(), String> {
        let agent_id = agent_id.trim();
        if agent_id.is_empty() {
            return Err("a2a server start: agent_id must not be empty".to_string());
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| "a2a server state lock poisoned".to_string())?;
        if state.join.is_some() {
            return Err("a2a server already started".to_string());
        }
        let addr: SocketAddr = self
            .bind_address
            .parse()
            .map_err(|e| format!("invalid a2a server bind address '{}': {e}", self.bind_address))?;
        let card = build_card_from_json(&self.card_json).map_err(|e| e.message().to_string())?;
        let executor = RustA2aExecutor::new(agent_id);
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let join = shared_runtime().spawn(async move {
            let shutdown = async move {
                let _ = shutdown_rx.await;
            };
            // No WebUI /health badge on this surface; pass None (mirrors the
            // JNI bridge).
            serve_with_shutdown(card, executor, addr, shutdown, None)
                .await
                .map_err(|e| e.message().to_string())
        });
        state.shutdown_tx = Some(shutdown_tx);
        state.join = Some(join);
        Ok(())
    }

    /// Signal graceful shutdown (drains in-flight requests) and await the serve
    /// task's exit, reporting a serve failure if the task recorded one.
    /// Idempotent: stopping a never-started or already-stopped server is a
    /// no-op success.
    ///
    /// Blocks the calling thread; when called from a tokio runtime context
    /// (e.g. inside a tool invoke callback — forbidden by the ABI contract)
    /// the shutdown signal is still sent but the join wait is skipped, because
    /// `block_on` would panic there (fatal across the FFI boundary in `Drop`).
    pub fn stop(&self) -> Result<(), String> {
        let (shutdown_tx, join) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| "a2a server state lock poisoned".to_string())?;
            (state.shutdown_tx.take(), state.join.take())
        };
        if let Some(tx) = shutdown_tx {
            let _ = tx.send(());
        }
        let Some(join) = join else {
            return Ok(());
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            // Inside a runtime context `block_on` would panic (forbidden by the
            // ABI contract — e.g. stop/free from a tool invoke callback). The
            // shutdown signal above already fired; skip the join wait rather
            // than panic across the FFI boundary (fatal in `Drop`).
            return Ok(());
        }
        match shared_runtime().block_on(join) {
            Ok(result) => result,
            Err(e) => Err(format!("a2a server serve task join failed: {e}")),
        }
    }
}

impl Drop for OpenJiuwenA2aServer {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card_json() -> serde_json::Value {
        serde_json::json!({
            "name": "capi-a2a-test",
            "endpoint": "http://127.0.0.1:9/a2a/jsonrpc/",
        })
    }

    #[test]
    fn new_rejects_blank_address() {
        assert!(OpenJiuwenA2aServer::new("   ".into(), card_json()).is_err());
    }

    #[test]
    fn new_rejects_unparseable_address() {
        assert!(OpenJiuwenA2aServer::new("not-an-addr".into(), card_json()).is_err());
    }

    #[test]
    fn new_rejects_card_without_endpoint() {
        let result = OpenJiuwenA2aServer::new(
            "127.0.0.1:0".into(),
            serde_json::json!({"name": "x"}),
        );
        assert!(result.is_err());
    }

    #[test]
    fn stop_without_start_is_noop() {
        let server = OpenJiuwenA2aServer::new("127.0.0.1:0".into(), card_json()).unwrap();
        server.stop().unwrap();
    }

    #[test]
    fn start_double_start_stop_lifecycle() {
        // OS-assigned port; the executor resolves the agent id per request, so
        // an unregistered id does not affect start/stop.
        let server = OpenJiuwenA2aServer::new("127.0.0.1:0".into(), card_json()).unwrap();
        server.start("capi-a2a-test-agent").unwrap();
        assert!(server.start("capi-a2a-test-agent").is_err());
        assert!(server.start("").is_err());
        server.stop().unwrap();
        // Idempotent stop after a real serve task exited.
        server.stop().unwrap();
    }
}
