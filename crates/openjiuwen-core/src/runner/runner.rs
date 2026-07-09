use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use tokio::sync::RwLock;

use crate::runner::callback::CallbackFramework;
use crate::runner::config::{RunnerConfig, get_runner_config, set_runner_config};
use crate::runner::resource::ResourceMgr;

/// Runner - the global runtime facade.
///
/// Mirrors Java `com.openjiuwen.core.runner.Runner`: a static facade over a
/// process-global `ResourceMgr`, a `CallbackFramework`, lifecycle state, and
/// the global `RunnerConfig`. The heavy dispatch (`runAgent` /
/// `runAgentStreaming` / `spawnAgent` / reactive variants) couples to
/// `BaseAgent` ↔ `AgentSessionApi` integration and lands in step 2 (C-tier);
/// this module exposes only the lifecycle + resource-mgr + config surface that
/// is independently cargo-testable.
pub struct Runner;

impl Runner {
    /// The process-global resource manager (mirrors `Runner.resourceMgr()`).
    pub fn global() -> Arc<RwLock<ResourceMgr>> {
        static RESOURCE_MGR: OnceLock<Arc<RwLock<ResourceMgr>>> = OnceLock::new();
        RESOURCE_MGR
            .get_or_init(|| Arc::new(RwLock::new(ResourceMgr::new())))
            .clone()
    }

    /// Accessor alias for `global()` - mirrors Java `Runner.resourceMgr()`.
    pub fn resource_mgr() -> Arc<RwLock<ResourceMgr>> {
        Self::global()
    }

    /// The process-global callback framework (mirrors `Runner.callbackFramework()`).
    pub fn callback_framework() -> CallbackFramework {
        CallbackFramework::new()
    }

    // ---- Lifecycle (mirrors Runner.start / stop / isStarted / isStopped) ----

    fn started_flag() -> &'static AtomicBool {
        static STARTED: OnceLock<AtomicBool> = OnceLock::new();
        STARTED.get_or_init(|| AtomicBool::new(false))
    }

    /// Mark the Runner as started (mirrors `Runner.start()`). Idempotent.
    pub fn start() {
        Self::started_flag().store(true, Ordering::SeqCst);
    }

    /// Mark the Runner as stopped (mirrors `Runner.stop()`). Idempotent.
    pub fn stop() {
        Self::started_flag().store(false, Ordering::SeqCst);
    }

    /// Whether the Runner is currently started (mirrors `Runner.isStarted()`).
    pub fn is_started() -> bool {
        Self::started_flag().load(Ordering::SeqCst)
    }

    /// Whether the Runner is currently stopped (mirrors `Runner.isStopped()`).
    pub fn is_stopped() -> bool {
        !Self::is_started()
    }

    // ---- Config (mirrors Runner.setConfig / getConfig) ----

    /// Set the global runner config (delegates to `config::set_runner_config`).
    pub fn set_config(config: RunnerConfig) {
        set_runner_config(config);
    }

    /// Get the global runner config (delegates to `config::get_runner_config`).
    pub fn get_config() -> RunnerConfig {
        get_runner_config()
    }

    // ---- Release (mirrors Runner.release) ----

    /// Release session resources.
    pub async fn release(session_id: &str) {
        // In Python version, this clears session state and checkpointer.
        // For now, log; full release (checkpointer cleanup) lands with the
        // step-2 dispatch integration.
        log::info!("Releasing session: {}", session_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::config::MessageQueueType;

    #[test]
    fn runner_lifecycle_start_stop() {
        // Tests share a global flag; reset to a known state and assert the
        // transitions hold regardless of prior test order.
        Runner::stop();
        assert!(Runner::is_stopped());
        assert!(!Runner::is_started());
        Runner::start();
        assert!(Runner::is_started());
        assert!(!Runner::is_stopped());
        Runner::stop();
        assert!(Runner::is_stopped());
    }

    #[test]
    fn runner_config_set_get_roundtrip() {
        let mut cfg = RunnerConfig::default_config();
        cfg.env_prefix = "runner-test".to_string();
        cfg.distributed_config.message_queue_config = crate::runner::config::MessageQueueConfig::new(MessageQueueType::Fake);
        Runner::set_config(cfg);
        let got = Runner::get_config();
        assert_eq!(got.env_prefix, "runner-test");
        assert_eq!(got.distributed_config.message_queue_config.mq_type(), MessageQueueType::Fake);
    }

    #[tokio::test]
    async fn runner_resource_mgr_global_is_singleton() {
        let a = Runner::resource_mgr();
        let b = Runner::resource_mgr();
        // Same underlying allocation (Arc pointer equality).
        assert!(Arc::ptr_eq(&a, &b));
    }
}
