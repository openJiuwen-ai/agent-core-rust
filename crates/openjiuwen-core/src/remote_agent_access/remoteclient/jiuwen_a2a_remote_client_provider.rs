//! Mirrors Java `com.openjiuwen.extensions.a2a.client.JiuwenA2aRemoteClientProvider`.
//!
//! Java is a Spring/SPI facade: implements `RemoteClientProvider` with
//! `typeName() = "A2A"`, and `create(config)` switches on `kwargs["card"]` —
//! cards flow to `JiuwenA2aRemoteClientFactory.createA2a(config, card)`, no-card
//! to `new A2ARemoteClient(config)` (then discovery-mode detection). It is
//! registered by `JiuwenA2aExtensionBootstrap.initialize()` (ServiceLoader SPI).
//!
//! Rust has no ServiceLoader; the equivalent is the pre-registered bundled A2A
//! provider [`A2aRemoteClientProvider`] planted under `"a2a"` in
//! [`RemoteClientFactory`] (`runner/remoteclient/mod.rs`). It builds the
//! pure-Rust [`A2aRemoteClient`] from a config — the fallback used when no Java
//! host provider overrides registration (the Java "A2A" keys override once the
//! JNI bridge registers them, produce a JNI-shell client backed by
//! `LfA2aClient`).
//!
//! This file is the name-mirror documenting that mapping
//! (report: JiuwenA2aRemoteClientProvider card, java-only/done).

pub use crate::extension::a2a::client::a2a_remote_client::LfA2aClient;
pub use crate::remote_agent_access::remoteclient::{
    A2aRemoteClient, A2aRemoteClientProvider, RemoteClientConfig, RemoteClientFactory,
};

/// Mirror of Java `typeName()` — "A2A" in Java, lower-cased `"a2a"` in rust.
pub const TYPE_NAME: &str = "a2a";

/// Mirror of Java `create(config)`.
///
/// Java: kwargs-card → factory, else bare `A2ARemoteClient`.
/// Rust: the bundled provider always builds the pure-Rust `A2aRemoteClient`
/// (direct-connect; no ServiceLoader dispatch).
pub fn create(config: RemoteClientConfig) -> Result<Box<dyn crate::remote_agent_access::remoteclient::RemoteClient>, crate::common::exception::BaseError> {
    Ok(Box::new(A2aRemoteClient::new(config)?))
}