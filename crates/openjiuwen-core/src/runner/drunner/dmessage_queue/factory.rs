//! Distributed-runner message-queue factory.
//!
//! Mirrors `com.openjiuwen.core.runner.dmessage_queue.MessageQueueFactory`.
//!
//! In java the Pulsar route uses reflection to load
//! `com.openjiuwen.extensions.message_queue.MessageQueuePulsar`
//! (`Class.forName(...).getConstructor(PulsarConfig.class).newInstance(...)`).
//! The `extensions` package is a separate proposal (not sunk yet), and rust
//! does not do runtime class loading — so the Pulsar route here uses a
//! trait-provider registry (the same shape as
//! [`crate::runner::drunner::remoteclient::RemoteClientFactory`]): an extension crate
//! registers a [`PulsarMessageQueueProvider`] when it sinks, and the factory
//! looks it up. Until then, requesting Pulsar errors with
//! `MessageQueueInitiationError` ("pulsar extension not registered"),
//! matching the java `ClassNotFoundException` branch.
//!
//! The `Fake` route returns [`FakeMessageQueue`](super::fake::FakeMessageQueue).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::runner::drunner::dmessage_queue::fake::{DmqMessageQueue, FakeMessageQueue};
use crate::runner::runner_config::{MessageQueueConfig, MessageQueueType, PulsarConfig};

/// Provider that constructs a Pulsar-backed [`DmqMessageQueue`] from a
/// [`PulsarConfig`]. Registered by the (future) `extensions` crate when the
/// Pulsar MQ sinks. Mirrors the role of the java class
/// `com.openjiuwen.extensions.message_queue.MessageQueuePulsar` (loaded by
/// reflection in the java factory).
pub trait PulsarMessageQueueProvider: Send + Sync {
    fn create(&self, pulsar_config: Option<&PulsarConfig>) -> Arc<dyn DmqMessageQueue>;
}

fn providers() -> &'static Mutex<HashMap<String, Arc<dyn PulsarMessageQueueProvider>>> {
    static REG: OnceLock<Mutex<HashMap<String, Arc<dyn PulsarMessageQueueProvider>>>> =
        OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Register a Pulsar MQ provider. The extension crate calls this once at
/// startup; the factory's Pulsar route will use the last-registered provider.
pub fn register_pulsar_provider(provider: Arc<dyn PulsarMessageQueueProvider>) {
    if let Ok(mut reg) = providers().lock() {
        reg.insert("pulsar".to_string(), provider);
    }
}

/// Unregister the Pulsar provider (test / teardown helper).
pub fn unregister_pulsar_provider() {
    if let Ok(mut reg) = providers().lock() {
        reg.remove("pulsar");
    }
}

/// Whether a Pulsar provider is registered.
pub fn has_pulsar_provider() -> bool {
    providers()
        .lock()
        .map(|reg| reg.contains_key("pulsar"))
        .unwrap_or(false)
}

/// Factory entry point. Mirrors java `MessageQueueFactory.create(config)`.
///
/// Dispatch:
/// - `PULSAR` -> registered [`PulsarMessageQueueProvider`] (or
///   `MessageQueueInitiationError` if none registered — java
///   `ClassNotFoundException` branch).
/// - `FAKE` / unknown / null type -> [`FakeMessageQueue`] (java falls back
///   to `FakeMessageQueue` for any non-Pulsar type).
pub fn create(config: Option<&MessageQueueConfig>) -> Result<Arc<dyn DmqMessageQueue>, BaseError> {
    let mq_type = config
        .and_then(|c| MessageQueueType::from_str(&c.type_))
        .unwrap_or(MessageQueueType::Fake);

    match mq_type {
        MessageQueueType::Pulsar => {
            let pulsar_config = config.and_then(|c| c.pulsar_config.as_ref());
            create_pulsar(pulsar_config)
        }
        // FAKE / Redis (redis not yet implemented; falls through to fake,
        // same as java's "anything that isn't pulsar -> FakeMessageQueue").
        _ => Ok(Arc::new(FakeMessageQueue::with_defaults())),
    }
}

fn create_pulsar(
    pulsar_config: Option<&PulsarConfig>,
) -> Result<Arc<dyn DmqMessageQueue>, BaseError> {
    let provider = providers()
        .lock()
        .ok()
        .as_ref()
        .and_then(|reg| reg.get("pulsar").cloned());
    match provider {
        Some(p) => Ok(p.create(pulsar_config)),
        None => {
            // Mirrors java `ClassNotFoundException` branch:
            //   ErrorHelper.buildError(MESSAGE_QUEUE_INITIATION_ERROR,
            //     "type", mqType, "reason", "pulsar extension class not found")
            Err(build_error_with_kv(
                StatusCode::MessageQueueInitiationError,
                "pulsar extension not registered",
                &[
                    ("type", Value::from("pulsar")),
                    ("reason", Value::from("pulsar extension class not found")),
                ],
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::runner_config::{MessageQueueConfig, MessageQueueType, PulsarConfig};

    struct StubProvider;
    impl PulsarMessageQueueProvider for StubProvider {
        fn create(&self, _cfg: Option<&PulsarConfig>) -> Arc<dyn DmqMessageQueue> {
            Arc::new(FakeMessageQueue::with_defaults())
        }
    }

    #[test]
    fn fake_route_returns_fake_queue() {
        let cfg = MessageQueueConfig::new(MessageQueueType::Fake);
        let mq = create(Some(&cfg)).unwrap();
        // A FakeMessageQueue starts stopped; produce is a no-op until start.
        // Just assert it constructs without error.
        assert!(Arc::strong_count(&mq) >= 1);
    }

    #[test]
    fn null_config_defaults_to_fake() {
        let mq = create(None).unwrap();
        assert!(Arc::strong_count(&mq) >= 1);
    }

    #[test]
    #[serial_test::serial]
    fn pulsar_without_provider_errors() {
        unregister_pulsar_provider();
        let cfg = MessageQueueConfig::new(MessageQueueType::Pulsar);
        // Match the error out (not `unwrap_err`) — `Arc<dyn DmqMessageQueue>`
        // does not implement `Debug`, so `Result::unwrap_err` cannot format
        // the Ok variant for its "called `unwrap_err` on an `Ok`" panic.
        let err = match create(Some(&cfg)) {
            Err(e) => e,
            Ok(_) => panic!("expected error for pulsar without provider"),
        };
        assert_eq!(err.status(), StatusCode::MessageQueueInitiationError);
        assert!(err.message().contains("pulsar extension not registered"));
    }

    #[test]
    #[serial_test::serial]
    fn pulsar_with_provider_returns_queue() {
        unregister_pulsar_provider();
        register_pulsar_provider(Arc::new(StubProvider));
        assert!(has_pulsar_provider());
        let cfg = MessageQueueConfig::new(MessageQueueType::Pulsar);
        let mq = create(Some(&cfg)).unwrap();
        assert!(Arc::strong_count(&mq) >= 1);
        unregister_pulsar_provider();
        assert!(!has_pulsar_provider());
    }

    #[test]
    fn unknown_type_falls_back_to_fake() {
        // A config whose type string is not a known variant.
        let mut cfg = MessageQueueConfig::new(MessageQueueType::Fake);
        cfg.type_ = "redis".into();
        let mq = create(Some(&cfg)).unwrap();
        assert!(Arc::strong_count(&mq) >= 1);
    }
}
