//! Host-service glue vendored from the TaiChu repo for the toollery port.
//!
//! Source of truth upstream: `libs/taichu-plugin/src/host_services.rs`
//! (embedding capability + `PluginHostServices`) and
//! `libs/taichu-plugin/src/plugin_mgr/load.rs`
//! (`BuiltinPlugin` / `BuiltinToolSearch` / `CatalogPublicationContext`).
//!
//! The TaiChu host exposes these types to *trusted builtin plugins* through
//! `taichu-plugin`. openjiuwen-core only ships the external C ABI
//! (`plugin_sdk`), so this port vendors the small glue surface toollery
//! actually consumes:
//!
//! - host-owned embedding capability ([`PluginEmbeddingProvider`] and DTOs);
//! - the [`PluginHostServices`] container (embedding + managed public HTTP);
//! - the builtin-plugin lifecycle traits ([`BuiltinPlugin`],
//!   [`BuiltinToolSearch`]);
//! - the cooperative [`CatalogPublicationContext`] used by controlled
//!   catalog publication.
//!
//! Trimmed relative to TaiChu: the database / model-call capabilities and the
//! non-tool-search builtin capability views (`as_context_engine`,
//! `as_memory`, `as_multi_agent`, `as_tool_provider`) are not used by
//! toollery and are therefore not vendored. The `network-http` Cargo feature
//! gate does not apply here: the managed HTTP client is always available via
//! [`crate::net_exec`].

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::net_exec::ExecutorHttpClient;
// Re-exported so crate-internal consumers can keep importing the ABI types
// from this module exactly the way upstream toollery imported them from
// `taichu_plugin`.
pub use openjiuwen_core::plugin::{ModelPolicySnapshot, PluginKind};

/// Stable schema version for the host embedding request and response DTOs.
pub const PLUGIN_EMBEDDING_SCHEMA_VERSION: u32 = 1;

/// Semantic role of texts sent to a host embedding provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginEmbeddingInputKind {
    /// Text used to query the Toollery index.
    Query,
    /// Text used to build the Toollery document index.
    Document,
}

/// Owned request passed from a trusted builtin plugin to the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginEmbeddingRequest {
    /// Wire schema version. Must equal [`PLUGIN_EMBEDDING_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Whether the texts are retrieval queries or indexed documents.
    pub input_kind: PluginEmbeddingInputKind,
    /// Input texts. Output vectors must preserve this order.
    pub texts: Vec<String>,
}

/// Owned response returned by a host embedding provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginEmbeddingResponse {
    /// Wire schema version. Must equal [`PLUGIN_EMBEDDING_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Stable provider identity configured by the host.
    pub provider_id: String,
    /// Stable model/backend identity used for persisted-index invalidation.
    pub backend_id: String,
    /// One vector per input text, in the original request order.
    pub vectors: Vec<Vec<f32>>,
}

/// Failure at the host-owned embedding boundary.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PluginEmbeddingError {
    /// The request or response violates the stable embedding contract.
    #[error("invalid host embedding contract: {0}")]
    InvalidContract(String),
    /// No usable host embedding implementation is currently available.
    #[error("host embedding unavailable: {0}")]
    Unavailable(String),
    /// The host rejected or failed the embedding operation.
    #[error("host embedding execution failed: {0}")]
    Execution(String),
}

/// Boxed future returned by [`PluginEmbeddingProvider`].
pub type PluginEmbeddingFuture<'a> = Pin<
    Box<
        dyn Future<Output = Result<PluginEmbeddingResponse, PluginEmbeddingError>> + Send + 'a,
    >,
>;

/// Host-owned embedding capability exposed to trusted builtin plugins.
pub trait PluginEmbeddingProvider: Send + Sync {
    /// Embeds the supplied owned request without exposing host SDK details.
    fn embed(&self, request: PluginEmbeddingRequest) -> PluginEmbeddingFuture<'_>;
}

/// Runtime-owned services available to trusted builtin plugins.
///
/// TaiChu also carries a host-owned database capability here; toollery only
/// consumes the embedding capability and the runtime-managed public HTTP
/// client, so this port keeps exactly those two.
#[derive(Clone, Default)]
pub struct PluginHostServices {
    embedding: Option<Arc<dyn PluginEmbeddingProvider>>,
    public_http_client: Option<ExecutorHttpClient>,
}

impl PluginHostServices {
    /// Returns a copy with the host-owned embedding capability installed.
    pub fn with_embedding(mut self, embedding: Arc<dyn PluginEmbeddingProvider>) -> Self {
        self.embedding = Some(embedding);
        self
    }

    /// Returns the host-owned embedding capability when the runtime provides it.
    pub fn embedding(&self) -> Option<Arc<dyn PluginEmbeddingProvider>> {
        self.embedding.clone()
    }

    /// Returns a copy with the runtime-managed public HTTP capability installed.
    pub fn with_public_http_client(mut self, client: ExecutorHttpClient) -> Self {
        self.public_http_client = Some(client);
        self
    }

    /// Returns the runtime-managed public HTTP capability when one is available.
    pub fn public_http_client(&self) -> Option<ExecutorHttpClient> {
        self.public_http_client.clone()
    }
}

/// Marker / lifecycle trait for plugins that are compiled into the host binary
/// (rlib) rather than loaded as external shared libraries (cdylib).
///
/// Builtin plugins are called directly through Rust trait methods, eliminating
/// the C ABI bridge and duplicate dependency code across separate `.so` files.
///
/// Interior mutability: `init` takes `&self`; concrete plugins decide their
/// own locking strategy (Mutex / RwLock / atomics) instead of forcing all
/// callers through an external `Mutex<dyn BuiltinPlugin>`.
///
/// Port note: TaiChu's trait additionally exposes `as_context_engine`,
/// `as_memory`, `as_multi_agent` and `as_tool_provider` capability views.
/// Toollery never uses them, so this vendored copy keeps only the
/// tool-search view.
pub trait BuiltinPlugin: Send + Sync {
    fn name(&self) -> &str;
    fn kind(&self) -> PluginKind;

    /// Binds runtime-owned capabilities before any lifecycle or business hook.
    ///
    /// The default keeps existing builtins source-compatible. Implementations
    /// that need a capability should retain only the safe trait object they
    /// consume; physical connection ownership remains with the host.
    fn bind_host_services(&self, _services: &PluginHostServices) -> Result<(), String> {
        Ok(())
    }

    /// Per-session initialization. Mirrors `ContextEngineVTable::init` etc.
    fn init(
        &self,
        session_id: &str,
        model_policy: &ModelPolicySnapshot,
        user_data_root: &Path,
    ) -> Result<(), String>;

    /// Per-session cleanup. Called when the session-scoped wrapper is dropped
    /// after successful builtin initialization.
    fn dispose_session(&self, _session_id: &str) -> Result<(), String> {
        Ok(())
    }

    /// Optional capability view — tool search.
    fn as_tool_search(&self) -> Option<&dyn BuiltinToolSearch> {
        None
    }
}

/// Cooperative control for catalog publication. Blocking lock acquisition must
/// use `wait`; check again before beginning the atomic commit. A commit already
/// begun may finish, but cancellation must prevent any later commit.
pub struct CatalogPublicationContext {
    deadline: std::time::Instant,
    cancelled: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
}

impl CatalogPublicationContext {
    /// Set the publication deadline and the owning session's cancellation probe.
    pub fn new(
        deadline: std::time::Instant,
        cancelled: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Self {
        Self { deadline, cancelled }
    }
    /// Reject cancellation and expired deadlines before doing more work.
    pub fn check(&self) -> Result<(), String> {
        if (self.cancelled)() {
            return Err("catalog publication cancelled".into());
        }
        if std::time::Instant::now() >= self.deadline {
            return Err("catalog publication deadline exceeded".into());
        }
        Ok(())
    }
    /// Acquire a Mutex/RwLock with the same cancellation/deadline contract.
    pub fn acquire<T>(
        &self,
        name: &str,
        mut attempt: impl FnMut() -> Result<T, std::sync::TryLockError<T>>,
    ) -> Result<T, String> {
        self.wait(|| match attempt() {
            Ok(guard) => Ok(Some(guard)),
            Err(std::sync::TryLockError::WouldBlock) => Ok(None),
            Err(_) => Err(format!("{name} lock poisoned")),
        })
    }
    /// Retry a nonblocking acquisition while respecting cancellation and deadline.
    pub fn wait<T>(&self, mut attempt: impl FnMut() -> Result<Option<T>, String>) -> Result<T, String> {
        loop {
            self.check()?;
            if let Some(value) = attempt()? {
                self.check()?;
                return Ok(value);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

/// Builtin search plus an optional controlled publication capability.
pub trait BuiltinToolSearch: Send + Sync {
    fn tool_search(&self, query: &str) -> Result<String, String>;
    /// Opt in only when publication obeys the cooperative control contract.
    fn supports_catalog_publication(&self) -> bool {
        false
    }
    /// Publish through the cancellation-aware capability; never call legacy search.
    fn publish_catalog(
        &self,
        _query: &str,
        _control: &CatalogPublicationContext,
    ) -> Result<String, String> {
        Err("plugin does not support cancellable catalog publication".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct RecordingEmbeddingProvider;

    impl PluginEmbeddingProvider for RecordingEmbeddingProvider {
        fn embed(&self, request: PluginEmbeddingRequest) -> PluginEmbeddingFuture<'_> {
            Box::pin(async move {
                Ok(PluginEmbeddingResponse {
                    schema_version: PLUGIN_EMBEDDING_SCHEMA_VERSION,
                    provider_id: "host-provider".to_string(),
                    backend_id: "host-model-v1".to_string(),
                    vectors: vec![vec![1.0, 0.0]; request.texts.len()],
                })
            })
        }
    }

    #[test]
    fn default_host_services_expose_no_capabilities() {
        let services = PluginHostServices::default();
        assert!(services.embedding().is_none());
        assert!(services.public_http_client().is_none());
    }

    #[test]
    fn host_services_share_the_host_owned_embedding_capability() {
        let services =
            PluginHostServices::default().with_embedding(Arc::new(RecordingEmbeddingProvider));

        let provider = services.embedding().expect("embedding capability");
        let future = provider.embed(PluginEmbeddingRequest {
            schema_version: PLUGIN_EMBEDDING_SCHEMA_VERSION,
            input_kind: PluginEmbeddingInputKind::Document,
            texts: vec!["first".to_string(), "second".to_string()],
        });

        drop(future);
    }

    #[test]
    fn publication_context_rejects_cancelled_and_expired_deadlines() {
        let cancelled = CatalogPublicationContext::new(
            std::time::Instant::now() + std::time::Duration::from_secs(5),
            Arc::new(|| true),
        );
        assert!(cancelled.check().is_err());

        let expired = CatalogPublicationContext::new(
            std::time::Instant::now() - std::time::Duration::from_secs(1),
            Arc::new(|| false),
        );
        assert!(expired.check().is_err());
    }
}
