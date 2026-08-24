//! Static holder for the distributed runner.
//!
//! Mirrors `com.openjiuwen.core.runner.drunner.DistributedRunner` (java static
//! holder). Owns the message queue + reply-topic subscription; the
//! `MqRemoteClient` and `MqServerAdapter` reach into it via the static
//! accessors (`ensure_started` / `message_queue` / `reply_subscription`
//! / `request_timeout` / `reply_topic` / `agent_topic`).
//!
//! ## On `distPubsub` / `systemReplySub`
//!
//! Java has two parallel holders of the distributed MQ + reply subscription:
//! this static `DistributedRunner` (used by the MQ client + server adapter)
//! and `RunnerImpl`'s `distributeMessageQueue` / `systemReplySub` fields
//! (exposed via `Runner.distPubsub()` / `Runner.systemReplySub()`, gated on
//! `RunnerConfig.isDistributedMode()`). They are the same concept reached
//! from two paths. The `RunnerImpl` field path is part of the top-level
//! `RunnerImpl` sink (not the drunner task scope); this static holder is the
//! one the sunk drunner components consume, so it is the one wired here.

use std::sync::{Arc, OnceLock};

use tokio::sync::Mutex;

use crate::runner::drunner::dmessage_queue::dsubscription::ReplyTopicSubscription;
use crate::runner::drunner::dmessage_queue::factory::create as create_message_queue;
use crate::runner::drunner::dmessage_queue::fake::DmqMessageQueue;
use crate::runner::runner_config::{DistributedConfig, MessageQueueConfig, MessageQueueType};

/// Default request timeout (seconds) when the distributed config is unset.
const DEFAULT_REQUEST_TIMEOUT: f64 = 30.0;

/// Owned runner state — the message queue + reply subscription + config +
/// the per-start instance id (used to rebuild the reply topic on demand).
struct RunnerState {
    message_queue: Arc<dyn DmqMessageQueue>,
    reply_subscription: Arc<ReplyTopicSubscription>,
    distributed_config: DistributedConfig,
    instance_id: String,
}

/// Global holder. `None` until [`ensure_started`] runs.
fn state() -> &'static Mutex<Option<Arc<RunnerState>>> {
    static STATE: OnceLock<Mutex<Option<Arc<RunnerState>>>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(None))
}

/// Build + install the runner state from a distributed config, then start the
/// message queue + activate the reply subscription. Mirrors the core of java
/// `DistributedRunner.ensureStarted()` (which loads config, creates the MQ via
/// `MessageQueueFactory.create`, starts it, and activates the
/// `ReplyTopicSubscription` on the configured reply topic).
///
/// Idempotent: a no-op if already started. Returns `true` if this call
/// performed the start, `false` if already running.
pub async fn ensure_started_with_config(config: DistributedConfig) -> bool {
    let mut guard = state().lock().await;
    if guard.is_some() {
        return false;
    }
    // Instance id is a runtime value (java `RunnerConfig.instance_id`,
    // default UUID). The runner only holds `DistributedConfig` here, so
    // generate a fresh UUID per start (the reply topic is per-process).
    let instance_id = uuid::Uuid::new_v4().to_string();
    let reply_topic = config.reply_topic(&instance_id, "");
    let message_queue = match create_message_queue(Some(&config.message_queue_config)) {
        Ok(mq) => mq,
        // Fall back to a fake queue if the configured provider fails (keeps
        // the runner usable in test/local mode even if Pulsar is unavailable).
        Err(e) => {
            log::warn!(
                "[DistributedRunner] message-queue create failed ({}); falling back to FakeMessageQueue",
                e.message()
            );
            Arc::new(
                crate::runner::drunner::dmessage_queue::fake::FakeMessageQueue::with_defaults(),
            ) as Arc<dyn DmqMessageQueue>
        }
    };
    message_queue.start().await;
    let reply_subscription = ReplyTopicSubscription::new(message_queue.clone(), reply_topic);
    reply_subscription.activate().await;
    *guard = Some(Arc::new(RunnerState {
        message_queue,
        reply_subscription,
        distributed_config: config,
        instance_id: instance_id.clone(),
    }));
    true
}

/// Ensure the runner is started with the default (FakeMessageQueue + default
/// distributed) config. Mirrors java `DistributedRunner.ensureStarted()` when
/// no explicit config is wired (used by `MqRemoteClient.start` /
/// `MqServerAdapter` before task #171 wires the real config path).
pub async fn ensure_started() -> bool {
    {
        let guard = state().lock().await;
        if guard.is_some() {
            return false;
        }
    }
    let mut config = DistributedConfig::default();
    config.message_queue_config = MessageQueueConfig::new(MessageQueueType::Fake);
    ensure_started_with_config(config).await
}

/// Whether the runner is currently started.
pub async fn is_started() -> bool {
    state().lock().await.is_some()
}

/// Stop the runner (stops the MQ, deactivates the reply subscription, clears
/// the state). Mirrors java `DistributedRunner.stop()`.
pub async fn stop() {
    let mut guard = state().lock().await;
    if let Some(s) = guard.take() {
        s.reply_subscription.deactivate().await;
        s.message_queue.stop().await;
    }
}

/// The message queue (requires [`ensure_started`]). Returns `None` if the
/// runner has not been started.
pub async fn message_queue() -> Option<Arc<dyn DmqMessageQueue>> {
    state()
        .lock()
        .await
        .as_ref()
        .map(|s| s.message_queue.clone())
}

/// The reply-topic subscription (requires [`ensure_started`]). Returns `None`
/// if the runner has not been started.
pub async fn reply_subscription() -> Option<Arc<ReplyTopicSubscription>> {
    state()
        .lock()
        .await
        .as_ref()
        .map(|s| s.reply_subscription.clone())
}

/// The distributed config's request timeout (seconds). Falls back to
/// [`DEFAULT_REQUEST_TIMEOUT`] if the runner is not started.
pub async fn request_timeout() -> f64 {
    let guard = state().lock().await;
    match guard.as_ref() {
        Some(s) => s.distributed_config.request_timeout,
        None => DEFAULT_REQUEST_TIMEOUT,
    }
}

/// Access to the loaded distributed config (None if not started).
pub async fn distributed_config() -> Option<DistributedConfig> {
    state()
        .lock()
        .await
        .as_ref()
        .map(|s| s.distributed_config.clone())
}

/// The reply topic for this runner instance: the loaded config's
/// `reply_topic_template` with `{instance_id}` substituted. Mirrors java
/// `DistributedRunner.replyTopic()`. Returns `None` if not started.
pub async fn reply_topic() -> Option<String> {
    state()
        .lock()
        .await
        .as_ref()
        .map(|s| s.distributed_config.reply_topic(&s.instance_id, ""))
}

/// The agent topic for an agent id + version: the loaded config's
/// `agent_topic_template` with `{agent_id}` / `{version}` substituted.
/// Mirrors java `DistributedRunner.agentTopic(agentId, version)`. Returns
/// `None` if not started (the caller falls back to the bare agent id).
pub async fn agent_topic(agent_id: &str, version: &str) -> Option<String> {
    state()
        .lock()
        .await
        .as_ref()
        .map(|s| s.distributed_config.agent_topic(agent_id, version, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[serial_test::serial]
    async fn reply_and_agent_topic_resolve_after_start() {
        stop().await;
        // Not started → accessors return None.
        assert!(reply_topic().await.is_none());
        assert!(agent_topic("agent-t", "v1").await.is_none());

        ensure_started().await;
        // Default config templates are `openjiuwen.reply.runner.{instance_id}`
        // and `openjiuwen.agent.{agent_id}.{version}` (see config.rs defaults).
        let rt = reply_topic().await.expect("reply topic");
        assert!(rt.starts_with("openjiuwen.reply.runner."));
        let at = agent_topic("agent-t", "v1").await.expect("agent topic");
        assert_eq!(at, "openjiuwen.single_agent.agent-t.v1");

        stop().await;
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn ensure_started_is_idempotent() {
        stop().await;
        assert!(ensure_started().await);
        // Second start is a no-op (returns false).
        assert!(!ensure_started().await);
        assert!(is_started().await);
        stop().await;
        assert!(!is_started().await);
    }
}
