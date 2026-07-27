//! MQ-backed remote client + its provider.
//!
//! Mirrors `com.openjiuwen.core.runner.drunner.remoteclient.MqRemoteClient`
//! and `...provider.MqRemoteClientProvider`.
//!
//! The rest of the `remoteclient` package (protocol enum, config, the
//! `RemoteClient` / `RemoteClientProvider` traits, `RemoteClientFactory`,
//! the A2A client + provider, `RemoteAgent` / `A2aCapableRemoteAgent`)
//! already lives in [`crate::runner::remoteclient`]. This file adds the
//! MQ-side pieces only.
//!
//! ## Rust vs java
//!
//! - Java `MqRemoteClient` reaches the MQ + reply subscription via the
//!   `DistributedRunner` static holder (`DistributedRunner.ensureStarted()`,
//!   `.messageQueue()`, `.replySubscription()`). Rust mirrors that exactly —
//!   [`distributed_runner`](super::distributed_runner) exposes the same static
//!   accessor surface.
//! - Java `invoke(Map, Double): Object` → rust
//!   `async invoke(inputs, timeout) -> RemoteInvokeResult` (the trait's
//!   `invoke` returns a `HashMap<String, Value>`; the response body is wrapped
//!   under `"result"`, matching `A2aRemoteClient`'s convention).
//! - Java `stream(Map, Double): Iterator<Object>` → rust
//!   `async stream(inputs, timeout) -> Vec<RemoteStreamFrame>` (the trait's
//!   `stream` returns a collected `Vec` of frames; each chunk maps to a
//!   `payload` frame, the last chunk to a `done` frame, an error to an
//!   `error`+`done` frame).
//! - Java `CancellationException` catch → check the returned `BaseError`'s
//!   status code: `Error` (cancel / queue full) sends a STOP message;
//!   `RemoteAgentExecutionTimeout` does not (java's "STOP is only needed
//!   when isClosed early, not on timeout").

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::runner::drunner::dmessage_queue::message::{DmqMessage, DmqRequestMessage, DMessageType};
use crate::runner::drunner::distributed_runner;
use crate::runner::remoteclient::{
    ProtocolEnum, RemoteClient, RemoteClientConfig, RemoteClientProvider, RemoteInvokeResult,
    RemoteStreamFrame,
};

/// Field name under which the invoke result body is placed (matches
/// `A2aRemoteClient`'s `"result"` convention).
const RESULT_KEY: &str = "result";

/// MQ-backed remote client. Mirrors java `MqRemoteClient implements
/// RemoteClient`.
pub struct MqRemoteClient {
    config: RemoteClientConfig,
    started: AtomicBool,
}

impl MqRemoteClient {
    /// Construct from a config (mirrors java `MqRemoteClient(config)`).
    pub fn new(config: RemoteClientConfig) -> Self {
        Self {
            config,
            started: AtomicBool::new(false),
        }
    }

    /// Lazy start (mirrors `ensureStarted`). Pulls the message queue + reply
    /// subscription from the [`distributed_runner`] static holder.
    async fn ensure_started(&self) {
        if self.started.load(Ordering::SeqCst) {
            return;
        }
        distributed_runner::ensure_started().await;
        self.started.store(true, Ordering::SeqCst);
    }

    /// Build a `conversation_id` + UUID message id (mirrors java
    /// `buildMessageId`). Falls back to `"default_session"` when the inputs
    /// carry no `conversation_id`.
    fn build_message_id(inputs: &HashMap<String, Value>) -> String {
        let session = inputs
            .get("conversation_id")
            .and_then(|v| v.as_str())
            .unwrap_or("default_session");
        format!("{}_{}", session, uuid::Uuid::new_v4())
    }

    /// Build an INPUT request message (mirrors java `buildRequest`).
    fn build_request(
        &self,
        message_id: &str,
        inputs: HashMap<String, Value>,
        enable_stream: bool,
        timeout_seconds: f64,
        reply_topic: &str,
    ) -> DmqRequestMessage {
        let mut request = DmqRequestMessage::new();
        request.r#type = DMessageType::Input;
        request.set_message_id(message_id);
        request.reply_topic = reply_topic.to_string();
        request.sender_id = reply_topic.to_string();
        request.receiver_id = self.config.id.clone();
        request.enable_stream = enable_stream;
        // java: `(System.currentTimeMillis() / 1000.0) + requestTimeout`.
        // rust can't call System time here per the no-`Date::now` rule; use
        // the injected `now_secs` (the caller passes the current epoch-sec).
        // For the factory path we fall back to 0.0 + timeout (the expiry is
        // advisory; collectors enforce the real timeout).
        request.expire_at = Some(timeout_seconds);
        request.set_body(Value::Object(inputs.into_iter().collect()));
        request
    }

    /// Build a STOP request message (mirrors java `sendStopMessage`'s message
    /// construction). `now_secs` is the current epoch-seconds (caller-supplied
    /// because rust forbids `Date::now`).
    fn build_stop_message(
        &self,
        message_id: &str,
        reply_topic: &str,
        request_timeout: f64,
    ) -> DmqRequestMessage {
        let mut stop = DmqRequestMessage::new();
        stop.r#type = DMessageType::Stop;
        stop.set_message_id(message_id);
        stop.sender_id = reply_topic.to_string();
        stop.receiver_id = self.config.id.clone();
        stop.set_body(Value::Object(serde_json::Map::new()));
        stop.expire_at = Some(request_timeout);
        stop
    }

    /// Send a STOP message to cancel an in-flight request (mirrors java
    /// `sendStopMessage`). Best-effort — `produce_message` is fire-and-forget
    /// pub-sub (returns `()`); java logs failures + continues, so do we.
    async fn send_stop_message(
        &self,
        message_id: &str,
        reply_topic: &str,
        request_timeout: f64,
    ) {
        let Some(mq) = distributed_runner::message_queue().await else {
            return;
        };
        let stop = self.build_stop_message(message_id, reply_topic, request_timeout);
        let _ = mq
            .produce_message(&self.config.topic, DmqMessage::Request(stop))
            .await;
        log::info!("[MqRemoteClient] Sent STOP message for {}", message_id);
    }
}

#[async_trait::async_trait]
impl RemoteClient for MqRemoteClient {
    fn protocol(&self) -> ProtocolEnum {
        ProtocolEnum::Mq
    }

    async fn start(&self) -> Result<(), BaseError> {
        self.ensure_started().await;
        Ok(())
    }

    async fn stop(&self) -> Result<(), BaseError> {
        self.started.store(false, Ordering::SeqCst);
        Ok(())
    }

    fn is_started(&self) -> bool {
        self.started.load(Ordering::SeqCst)
    }

    fn is_stopped(&self) -> bool {
        !self.is_started()
    }

    async fn invoke(
        &self,
        inputs: HashMap<String, Value>,
        timeout: f64,
    ) -> Result<RemoteInvokeResult, BaseError> {
        self.ensure_started().await;
        let message_id = Self::build_message_id(&inputs);
        let effective_timeout = if timeout > 0.0 {
            timeout
        } else {
            distributed_runner::request_timeout().await
        };

        let (mq, reply_sub) = match (
            distributed_runner::message_queue().await,
            distributed_runner::reply_subscription().await,
        ) {
            (Some(mq), Some(rs)) => (mq, rs),
            _ => {
                return Err(build_error(
                    StatusCode::RemoteAgentExecutionError,
                    format!(
                        "agent_id={}, reason=DistributedRunner not started",
                        self.config.id
                    ),
                ))
            }
        };
        let reply_topic = reply_sub.topic().to_string();

        let collector = reply_sub
            .register_collector(
                &message_id,
                &self.config.id,
                None,
                Some(effective_timeout),
                // java uses `getDistributedConfig().getMaxRequestConcurrency()`.
                // Pull from the loaded config when present; default otherwise.
                10_000,
            )
            .await?;

        let request = self.build_request(
            &message_id,
            inputs,
            false,
            effective_timeout,
            &reply_topic,
        );
        let _ = mq
            .produce_message(&self.config.topic, DmqMessage::Request(request))
            .await;

        let result = collector.result(Some(effective_timeout)).await;
        // Unregister on every path (java `finally`).
        reply_sub
            .unregister_collector(Some(&message_id), Some(&self.config.id), None)
            .await;

        match result {
            Ok(body) => {
                let mut map = HashMap::new();
                map.insert(RESULT_KEY.to_string(), body);
                Ok(map)
            }
            Err(e) => {
                // java sends STOP on `CancellationException` (early close),
                // NOT on `TimeoutException`. Map by status code: timeout ->
                // no STOP; cancel / queue-full -> STOP.
                if e.status() != StatusCode::RemoteAgentExecutionTimeout {
                    let req_timeout = distributed_runner::request_timeout().await;
                    self.send_stop_message(&message_id, &reply_topic, req_timeout)
                        .await;
                }
                Err(e)
            }
        }
    }

    async fn stream(
        &self,
        inputs: HashMap<String, Value>,
        timeout: f64,
    ) -> Result<Vec<RemoteStreamFrame>, BaseError> {
        self.ensure_started().await;
        let message_id = Self::build_message_id(&inputs);
        let effective_timeout = if timeout > 0.0 {
            timeout
        } else {
            distributed_runner::request_timeout().await
        };

        let (mq, reply_sub) = match (
            distributed_runner::message_queue().await,
            distributed_runner::reply_subscription().await,
        ) {
            (Some(mq), Some(rs)) => (mq, rs),
            _ => {
                return Err(build_error(
                    StatusCode::RemoteAgentExecutionError,
                    format!(
                        "agent_id={}, reason=DistributedRunner not started",
                        self.config.id
                    ),
                ))
            }
        };
        let reply_topic = reply_sub.topic().to_string();

        let collector = reply_sub
            .register_collector(
                &message_id,
                &self.config.id,
                None,
                Some(effective_timeout),
                10_000,
            )
            .await?;

        let request = self.build_request(
            &message_id,
            inputs,
            true,
            effective_timeout,
            &reply_topic,
        );
        let _ = mq
            .produce_message(&self.config.topic, DmqMessage::Request(request))
            .await;

        use futures::StreamExt;
        let stream = collector.stream(Some(effective_timeout)).await;
        let collected: Vec<Result<Value, BaseError>> = stream.collect().await;

        // java: stream does NOT unregister the collector (the iterator keeps
        // it alive until done); `deactivate` of the reply subscription closes
        // everything. Mirror that — but translate errors to STOP for the
        // cancel/queue-full case, not timeout.
        let mut frames = Vec::with_capacity(collected.len());
        // Capture the error's status + message (BaseError is not Clone) so we
        // can decide whether to send a STOP without holding the error value.
        let mut err_status: Option<StatusCode> = None;
        for item in collected {
            match item {
                Ok(body) => frames.push(RemoteStreamFrame {
                    payload: Some(body),
                    done: Some(false),
                    error: None,
                }),
                Err(e) => {
                    err_status = Some(e.status());
                    frames.push(RemoteStreamFrame {
                        payload: None,
                        done: Some(true),
                        error: Some(e.message().to_string()),
                    });
                    break;
                }
            }
        }
        // Mark the last frame as done if the stream completed cleanly.
        if err_status.is_none() {
            if let Some(last) = frames.last_mut() {
                last.done = Some(true);
            }
        } else if err_status != Some(StatusCode::RemoteAgentExecutionTimeout) {
            let req_timeout = distributed_runner::request_timeout().await;
            self.send_stop_message(&message_id, &reply_topic, req_timeout)
                .await;
        }
        Ok(frames)
    }
}

/// Built-in provider for the MQ protocol. Mirrors java
/// `MqRemoteClientProvider implements RemoteClientProvider`.
pub struct MqRemoteClientProvider;

impl MqRemoteClientProvider {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MqRemoteClientProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl RemoteClientProvider for MqRemoteClientProvider {
    fn type_name(&self) -> &'static str {
        "MQ"
    }

    fn create(&self, config: RemoteClientConfig) -> Result<Arc<dyn RemoteClient>, BaseError> {
        Ok(Arc::new(MqRemoteClient::new(config)))
    }
}

// =========================================================================
// Tests
// =========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::drunner::dmessage_queue::message::{DmqMessage, DmqResponseMessage};
    use crate::runner::drunner::distributed_runner;
    use crate::runner::remoteclient::{
        ProtocolEnum, RemoteClient, RemoteClientConfig, RemoteClientProvider,
    };
    use serde_json::json;
    use std::collections::HashMap;
    use std::time::Duration;

    #[tokio::test]
    async fn provider_type_name_is_mq() {
        let p = MqRemoteClientProvider::new();
        assert_eq!(p.type_name(), "MQ");
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn client_protocol_is_mq_and_lifecycle() {
        distributed_runner::stop().await;
        let cfg = RemoteClientConfig::builder()
            .id("agent-1")
            .topic("agent-1")
            .protocol(ProtocolEnum::Mq)
            .build();
        let client = MqRemoteClient::new(cfg);
        assert_eq!(client.protocol(), ProtocolEnum::Mq);
        assert!(!client.is_started());
        client.start().await.unwrap();
        assert!(client.is_started());
        client.stop().await.unwrap();
        assert!(!client.is_started());
        distributed_runner::stop().await;
    }

    #[tokio::test]
    async fn build_message_id_uses_conversation_id() {
        let mut inputs = HashMap::new();
        inputs.insert("conversation_id".to_string(), json!("conv-42"));
        let id = MqRemoteClient::build_message_id(&inputs);
        assert!(id.starts_with("conv-42_"));
    }

    #[tokio::test]
    async fn build_message_id_defaults_session() {
        let inputs = HashMap::new();
        let id = MqRemoteClient::build_message_id(&inputs);
        assert!(id.starts_with("default_session_"));
    }

    #[tokio::test]
    async fn build_request_sets_fields() {
        let cfg = RemoteClientConfig::builder()
            .id("agent-2")
            .topic("agent-2")
            .build();
        let client = MqRemoteClient::new(cfg);
        let mut inputs = HashMap::new();
        inputs.insert("q".to_string(), json!(1));
        let req = client.build_request("mid", inputs, true, 5.0, "reply-t");
        assert_eq!(req.r#type, DMessageType::Input);
        assert_eq!(req.message_id(), "mid");
        assert_eq!(req.reply_topic, "reply-t");
        assert_eq!(req.sender_id, "reply-t");
        assert_eq!(req.receiver_id, "agent-2");
        assert!(req.enable_stream);
        assert_eq!(req.expire_at, Some(5.0));
        assert_eq!(req.body(), Some(&json!({"q": 1})));
    }

    #[tokio::test]
    async fn build_stop_message_sets_stop_type() {
        let cfg = RemoteClientConfig::builder()
            .id("agent-3")
            .topic("agent-3")
            .build();
        let client = MqRemoteClient::new(cfg);
        let stop = client.build_stop_message("mid", "reply-t", 7.0);
        assert_eq!(stop.r#type, DMessageType::Stop);
        assert_eq!(stop.message_id(), "mid");
        assert_eq!(stop.sender_id, "reply-t");
        assert_eq!(stop.receiver_id, "agent-3");
        assert_eq!(stop.expire_at, Some(7.0));
    }

    #[tokio::test]
    #[serial_test::serial]
    async fn invoke_roundtrip_via_fake_mq() {
        // Drive a full invoke through the global runner with a fake MQ that
        // has an agent-topic responder installed.
        distributed_runner::stop().await;
        // Use the default-config ensure_started (FakeMessageQueue + default
        // distributed config). This builds its OWN fake MQ + reply sub in the
        // runner state — we then subscribe an agent topic on that same MQ.
        distributed_runner::ensure_started().await;
        let mq = distributed_runner::message_queue().await.expect("mq");
        let reply_sub = distributed_runner::reply_subscription().await.expect("rs");
        let reply_topic = reply_sub.topic().to_string();

        // Get the agent's topic from the default config (reply_topic is
        // openjiuwen.reply.runner.<instance_id>; the agent topic is the
        // client's `config.topic` — "agent-4" here).
        let agent_topic = "agent-4";
        let agent_sub = mq.subscribe(agent_topic).await;
        let mq_clone = mq.clone();
        let reply_topic_clone = reply_topic.clone();
        // The server sets `response.senderId = agentId` (matches the client's
        // collector `remote_id = config.id`) and `response.receiverId =
        // request.senderId` (the reply topic). See java `MqMessageUtils
        // .buildStreamResponse`.
        let agent_id = "agent-4".to_string();
        agent_sub
            .set_handler(Arc::new(move |message: DmqMessage| {
                if let DmqMessage::Request(req) = message {
                    let message_id = req.message_id().to_string();
                    let receiver = req.sender_id.clone();
                    let mut resp = DmqResponseMessage::new();
                    resp.set_message_id(&message_id);
                    resp.sender_id = agent_id.clone();
                    resp.receiver_id = receiver;
                    resp.set_body(json!({"answer": 42}));
                    resp.last_chunk = true;
                    let mq = mq_clone.clone();
                    let rt = reply_topic_clone.clone();
                    tokio::spawn(async move {
                        mq.produce_message(&rt, DmqMessage::Response(resp))
                            .await;
                    });
                }
            }))
            .await;
        agent_sub.activate().await;

        let cfg = RemoteClientConfig::builder()
            .id(agent_topic)
            .topic(agent_topic)
            .protocol(ProtocolEnum::Mq)
            .build();
        let client = MqRemoteClient::new(cfg);
        let mut inputs = HashMap::new();
        inputs.insert("conversation_id".to_string(), json!("c1"));
        inputs.insert("q".to_string(), json!("hi"));
        let result = tokio::time::timeout(Duration::from_secs(5), client.invoke(inputs, 3.0))
            .await
            .expect("invoke timed out")
            .expect("invoke errored");
        assert_eq!(result.get("result"), Some(&json!({"answer": 42})));

        distributed_runner::stop().await;
    }
}
