//! Session-scoped Toollery runtime + shared-index resource-hub abstraction.
//!
//! This module is the *leaf-side* equivalent of the runtime block that
//! used to live at `libs/taichu-core-sdk-deprecated/src/toollery/mod.rs`
//! lines 1-215 (Phase 1 migration). Compared to the deprecated version:
//!
//! - The hub trait returns the local [`crate::engine::tool_domains::ToolDomains`]
//!   (8 fields), not a host SDK / framework specific flavour.
//! - [`assemble_runtime`] no longer takes `tool_descriptors`,
//!   `resource_loader`, `manuals_dir`, or `tool_domains` directly. All
//!   four collapse into a single [`Arc<dyn ToolleryResourceHub>`] argument
//!   that the *caller* assembles. This keeps `plugins/jiuwen_core/toollery` independent
//!   of `agent-framework` / host SDK / `host resource loader`.
//! - A synchronous [`ToolleryRuntime::set_mode_override`] setter is added
//!   for the FFI-v2 / HAP UI flow, which needs to flip mode from a NAPI
//!   call without spinning a `tokio::Mutex` lock acquisition.
//! - `Disabled` mode still short-circuits to `None`. The HAP path
//!   maintains a runtime even in "off" UX state by leaving `config.mode
//!   = DryRun` and toggling `mode_override = Some(Disabled)` instead;
//!   that way the runtime stays alive across UI flips.
//!
//! `DefaultResourceHub` from the host SDK is **not** moved here —
//! it depends on `host resource loader`, which would drag this
//! crate into the host SDK as a dependency. The active SDK has
//! its own hub (`tool-search host bridge`, Phase 5).

use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use crate::net_exec::ExecutorHttpClient;
use tokio::runtime::Handle;

use crate::engine::backends::{
    flat_index::FlatVectorIndex,
    host::{
        HostEmbeddingBackend, DEFAULT_HOST_EMBEDDING_MAX_BATCH_SIZE,
        MAX_HOST_EMBEDDING_MAX_BATCH_SIZE,
    },
    remote::RemoteEmbeddingBackend,
};
use crate::engine::closure::{DependencyClosureProvider, LocalDependencyClosureProvider};
use crate::engine::config::{ToolleryConfig, ToolleryMode};
use crate::engine::docs::{self, SkillManual, ToolManual};
use crate::engine::index::{EmbeddingBackend, ToolleryIndexService};
use crate::engine::persistence;
use crate::engine::pipeline::ToolleryPipeline;
use crate::engine::tool_domains::ToolDomains;
use crate::engine::types::{SkillDescriptor, ToolDescriptor};
use crate::host_services::PluginEmbeddingProvider;

const REFRESH_RETRY_AFTER: Duration = Duration::from_secs(30);

/// Trait through which the pipeline accesses session capabilities and
/// offline manuals. Decouples the pipeline from the underlying resource
/// loader (host SDK uses `host resource loader`; HAP uses
/// a rawfile-backed implementation in
/// `tool-search host bridge`) and lets tests inject fixtures.
pub trait ToolleryResourceHub: Send + Sync {
    /// Tool descriptors visible in the current session, **already
    /// filtered by the active [`ToolDomains`]**. Hub implementations are
    /// expected to apply the `allows_tool` filter before returning.
    fn list_tool_descriptors(&self) -> Vec<ToolDescriptor>;

    /// Skill descriptors visible in the current session (includes
    /// `disable_model_invocation=true` entries for closure consumption).
    fn list_skill_descriptors(&self) -> Vec<SkillDescriptor>;

    /// All [`ToolManual`]s that may be tracked in the shared index manifest.
    ///
    /// This must not be filtered by per-session capabilities: the index is a
    /// shared knowledge store, while session isolation happens when building
    /// descriptors and filtering retrieval candidates.
    fn list_tool_manuals_for_index(&self) -> Vec<ToolManual>;

    /// All [`SkillManual`]s that may contribute proxy documents to the shared
    /// embedding index.
    ///
    /// This must not be filtered by per-session capabilities.
    fn list_skill_manuals_for_index(&self) -> Vec<SkillManual>;

    /// Atomic snapshot used for one index rebuild. Implementations backed by a
    /// shared mutable store must override this method so tools, skills, and the
    /// catalog revision come from the same read lock.
    fn index_snapshot(&self) -> Result<ToolleryResourceSnapshot, String> {
        Ok(ToolleryResourceSnapshot {
            tool_manuals: self.list_tool_manuals_for_index(),
            skill_manuals: self.list_skill_manuals_for_index(),
            catalog_revision: 0,
        })
    }

    /// Current revision of the shared catalog visible to this hub.
    fn catalog_revision(&self) -> u64 {
        0
    }

    /// Optional persistence-root lock shared by every session runtime that can
    /// rebuild or write the same index files.
    fn index_refresh_lock(&self) -> Option<Arc<tokio::sync::Mutex<()>>> {
        None
    }

    fn shared_index_service(&self, backend: Arc<dyn EmbeddingBackend>)
        -> anyhow::Result<Arc<ToolleryIndexService>> {
        let index = Box::new(FlatVectorIndex::new(backend.id()));
        Ok(Arc::new(ToolleryIndexService::new(backend, index)))
    }

    /// Current [`ToolDomains`] snapshot. Phase 3 gate intersects this
    /// with the user disable-list.
    fn tool_domains_snapshot(&self) -> ToolDomains;
}

/// Catalog-consistent source snapshot for one embedding index rebuild.
pub struct ToolleryResourceSnapshot {
    pub tool_manuals: Vec<ToolManual>,
    pub skill_manuals: Vec<SkillManual>,
    pub catalog_revision: u64,
}

/// Handle-level toollery runtime state. Pipeline and resource hub share
/// `Arc`s for async spawning.
#[allow(dead_code)]
pub struct ToolleryRuntime {
    /// Config copied from `Toollery plugin config`; may be overridden
    /// at session level via [`Self::set_mode_override`].
    pub config: ToolleryConfig,
    /// Runtime-mutable mode override. When `Some`, takes precedence over
    /// `config.mode`. Set via FFI / Handle setters — synchronous so that
    /// NAPI bridge callers do not have to bridge into the tokio runtime.
    pub mode_override: Arc<RwLock<Option<ToolleryMode>>>,
    /// Shared pipeline instance (thread-safe).
    pub pipeline: Arc<ToolleryPipeline>,
    /// Embedding index shared by sessions backed by the same catalog root and
    /// vector-space identity. Exposed so diagnostics can report refresh
    /// failures even when the pipeline is still fail-open.
    pub index_service: Arc<ToolleryIndexService>,
    /// Session capability + manual hub. Phase 1 default wraps
    /// `host resource loader` (host SDK); HAP supplies an
    /// alternative implementation.
    pub resource_hub: Arc<dyn ToolleryResourceHub>,
    refresh_handle: Handle,
    persistence_dir: PathBuf,
    persist_index: bool,
}

impl ToolleryRuntime {
    /// Effective mode: override if set, otherwise config default. Used by
    /// the hook layer to decide which behaviour (DryRun / GateTest /
    /// Disabled) to enact for the current turn.
    pub fn effective_mode(&self) -> ToolleryMode {
        self.mode_override
            .read()
            .ok()
            .and_then(|g| *g)
            .unwrap_or(self.config.mode)
    }

    /// Synchronously set or clear the runtime mode override. Synchronous
    /// because the NAPI bridge in `taichu-ffi-v2` is invoked off the
    /// tokio runtime and we do not want to require callers to spawn a
    /// blocking task just to flip a flag. Lock poisoning is silently
    /// ignored — flipping mode under a poisoned lock has no safety
    /// implications, and the runtime would already be in the middle of
    /// a panic recovery flow if poisoning happened.
    pub fn set_mode_override(&self, m: Option<ToolleryMode>) {
        if let Ok(mut g) = self.mode_override.write() {
            *g = m;
        }
    }

    /// Retry the background index refresh after a failed attempt. The
    /// index service gates concurrent attempts and applies a small backoff.
    pub fn trigger_refresh_retry(&self) {
        spawn_index_refresh(
            self.refresh_handle.clone(),
            self.index_service.clone(),
            self.resource_hub.clone(),
            self.persistence_dir.clone(),
            self.persist_index,
            "retry",
            REFRESH_RETRY_AFTER,
        );
    }

    /// Rebuild after an atomically published capability catalog.
    ///
    /// Initial assembly may still be finishing its empty-index refresh when
    /// generation completes. Wait for that attempt to leave the critical
    /// section, then force a zero-backoff refresh so the generated catalog is
    /// never lost behind the concurrent-refresh guard.
    pub fn trigger_catalog_refresh(&self) {
        self.index_service.mark_not_ready();
        let handle = self.refresh_handle.clone();
        let svc = self.index_service.clone();
        let hub = self.resource_hub.clone();
        let persistence_dir = self.persistence_dir.clone();
        let persist_index = self.persist_index;
        handle.clone().spawn(async move {
            svc.wait_for_refresh_idle().await;
            spawn_index_refresh(
                handle,
                svc,
                hub,
                persistence_dir,
                persist_index,
                "catalog_refresh",
                Duration::ZERO,
            );
        });
    }

    /// Ensures prompt-time decisions only use an index built from the exact
    /// shared-catalog revision visible to this session.
    pub fn ensure_current_catalog_index(&self) -> bool {
        let catalog_revision = self.resource_hub.catalog_revision();
        if self
            .index_service
            .matches_catalog_revision(catalog_revision)
        {
            return true;
        }
        self.trigger_catalog_refresh();
        false
    }
}

/// Assemble a complete [`ToolleryRuntime`] from session configuration
/// and a caller-built resource hub.
///
/// Returns `Ok(None)` when `config.mode == Disabled`. Otherwise wires up the
/// embedding backend, shared flat vector index service, closure provider,
/// and session pipeline; spawns an async task only when the shared index does
/// not already match the catalog revision. Invalid Host embedding
/// configuration returns a fixed, non-sensitive error.
///
/// The caller is responsible for assembling the [`Arc<dyn
/// ToolleryResourceHub>`] (HAP wires this in `taichu-ffi-v2`; deprecated
/// SDK uses its `DefaultResourceHub`). Splitting that responsibility out
/// is what keeps this crate a leaf.
pub fn assemble_runtime(
    config: ToolleryConfig,
    http_client: ExecutorHttpClient,
    resource_hub: Arc<dyn ToolleryResourceHub>,
    workspace_dir: PathBuf,
) -> anyhow::Result<Option<ToolleryRuntime>> {
    assemble_runtime_with_persistence(config, http_client, resource_hub, workspace_dir, None)
}

/// Like [`assemble_runtime`] but allows callers to specify a shared
/// persistence directory for the index/manifest files. When
/// `persistence_dir` is `Some(dir)`, the manifest and persisted index
/// are stored under `dir` instead of under `workspace_dir`, enabling
/// multiple sessions backed by the same manuals to share a single
/// cached index and skip redundant embedding API calls.
pub fn assemble_runtime_with_persistence(
    config: ToolleryConfig,
    http_client: ExecutorHttpClient,
    resource_hub: Arc<dyn ToolleryResourceHub>,
    workspace_dir: PathBuf,
    persistence_dir: Option<PathBuf>,
) -> anyhow::Result<Option<ToolleryRuntime>> {
    assemble_runtime_with_persistence_and_host_provider(
        config,
        Some(http_client),
        resource_hub,
        workspace_dir,
        persistence_dir,
        None,
    )
}

// Validate registered dependencies before catalog creation or worker startup.
pub(crate) fn prepare_embedding_backend(
    config: &ToolleryConfig,
    http_client: Option<ExecutorHttpClient>,
    host_provider: Option<Arc<dyn PluginEmbeddingProvider>>,
) -> anyhow::Result<Arc<dyn EmbeddingBackend>> {
    let backend: Arc<dyn EmbeddingBackend> = match config.embedding.kind {
        crate::engine::config::EmbeddingBackendKind::Host => {
            let provider_id = config
                .embedding
                .provider_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let backend_id = config
                .embedding
                .backend_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let dimension = config.embedding.dimension.filter(|value| *value > 0);
            let (Some(provider_id), Some(backend_id), Some(dimension)) =
                (provider_id, backend_id, dimension)
            else {
                anyhow::bail!(
                    "toollery configuration error: Host embedding requires non-empty provider_id and backend_id plus a non-zero dimension"
                );
            };
            let max_batch_size = config
                .embedding
                .max_batch_size
                .unwrap_or(DEFAULT_HOST_EMBEDDING_MAX_BATCH_SIZE);
            if !(1..=MAX_HOST_EMBEDDING_MAX_BATCH_SIZE).contains(&max_batch_size) {
                anyhow::bail!(
                    "toollery configuration error: Host embedding max_batch_size must be between 1 and 256"
                );
            }
            let Some(provider) = host_provider else {
                anyhow::bail!(
                    "toollery configuration error: Host embedding provider is not registered"
                );
            };
            Arc::new(
                HostEmbeddingBackend::new_with_max_batch_size(
                    provider,
                    provider_id,
                    backend_id,
                    dimension,
                    max_batch_size,
                )
                .map_err(|_| {
                    anyhow::anyhow!(
                        "toollery configuration error: Host embedding requires non-empty provider_id and backend_id plus a non-zero dimension"
                    )
                })?,
            )
        }
        crate::engine::config::EmbeddingBackendKind::Remote
        | crate::engine::config::EmbeddingBackendKind::OnnxLocal => {
            let client = http_client.ok_or_else(|| {
                anyhow::anyhow!(
                    "toollery remote embedding requires host-managed HTTP capability"
                )
            })?;
            Arc::new(RemoteEmbeddingBackend::new(client, &config.embedding))
        }
    };
    Ok(backend)
}

pub(crate) fn assemble_runtime_with_persistence_and_host_provider(
    config: ToolleryConfig,
    http_client: Option<ExecutorHttpClient>,
    resource_hub: Arc<dyn ToolleryResourceHub>,
    workspace_dir: PathBuf,
    persistence_dir: Option<PathBuf>,
    host_provider: Option<Arc<dyn PluginEmbeddingProvider>>,
) -> anyhow::Result<Option<ToolleryRuntime>> {
    if config.mode == ToolleryMode::Disabled {
        tracing::info!("toollery: mode=Disabled, skipping assembly");
        return Ok(None);
    }
    let backend = prepare_embedding_backend(&config, http_client, host_provider)?;

    assemble_runtime_from_backend(
        config,
        resource_hub,
        workspace_dir,
        persistence_dir,
        backend,
    )
}

pub(crate) fn assemble_runtime_from_backend(
    config: ToolleryConfig,
    resource_hub: Arc<dyn ToolleryResourceHub>,
    workspace_dir: PathBuf,
    persistence_dir: Option<PathBuf>,
    backend: Arc<dyn EmbeddingBackend>,
) -> anyhow::Result<Option<ToolleryRuntime>> {
    let index_svc = resource_hub.shared_index_service(backend)?;

    let closure_provider: Arc<dyn DependencyClosureProvider> =
        Arc::new(LocalDependencyClosureProvider);

    let pipeline = Arc::new(ToolleryPipeline::new(
        config.clone(),
        index_svc.clone(),
        closure_provider,
        resource_hub.clone(),
    ));

    let persist = config.persist_index;
    let effective_persist_dir = persistence_dir.unwrap_or(workspace_dir);
    let refresh_handle = Handle::current();
    if !index_svc.matches_catalog_revision(resource_hub.catalog_revision()) {
        spawn_index_refresh(
            refresh_handle.clone(),
            index_svc.clone(),
            resource_hub.clone(),
            effective_persist_dir.clone(),
            persist,
            "initial",
            Duration::ZERO,
        );
    }

    Ok(Some(ToolleryRuntime {
        config,
        mode_override: Arc::new(RwLock::new(None)),
        pipeline,
        index_service: index_svc,
        resource_hub,
        refresh_handle,
        persistence_dir: effective_persist_dir,
        persist_index: persist,
    }))
}

/// Spawn a background task that restores or rebuilds the in-memory
/// index.
///
/// When `persist_index` is true and the on-disk manifest shows no drift
/// (backend unchanged, source hashes identical), the persisted index
/// binary is loaded directly — skipping the embedding API call entirely.
///
/// In all other cases (first launch, backend change, hash drift,
/// corrupted files, `persist_index == false`) the index is rebuilt via
/// `embed_batch` and the result is persisted for next startup.
fn spawn_index_refresh(
    handle: Handle,
    svc: Arc<ToolleryIndexService>,
    hub: Arc<dyn ToolleryResourceHub>,
    workspace_dir: PathBuf,
    persist_index: bool,
    trigger: &'static str,
    retry_after: Duration,
) {
    handle.spawn(async move {
        let shared_refresh_lock = hub.index_refresh_lock();
        let _shared_refresh_guard = match shared_refresh_lock.as_ref() {
            Some(lock) => Some(lock.lock().await),
            None => None,
        };
        let persistence_root = workspace_dir.clone();
        let _persistence_guard = match tokio::task::spawn_blocking(move || {
            persistence::lock_persistence(&persistence_root)
        }).await {
            Ok(Ok(guard)) => guard,
            _ => {
                svc.mark_not_ready();
                tracing::warn!("toollery: persistence lock failed");
                return;
            }
        };
        let snapshot = match hub.index_snapshot() {
            Ok(snapshot) => snapshot,
            Err(_) => {
                svc.mark_not_ready();
                tracing::warn!("toollery: catalog snapshot failed");
                return;
            }
        };
        let tool_manuals = snapshot.tool_manuals;
        let skill_manuals = snapshot.skill_manuals;
        let catalog_revision = snapshot.catalog_revision;
        if svc.matches_catalog_revision(catalog_revision) {
            return;
        }
        let candidate_proxy_doc_count: usize = skill_manuals
            .iter()
            .map(|manual| docs::build_proxy_docs_from_skill_manual(manual).len())
            .sum::<usize>()
            + tool_manuals
                .iter()
                .map(|manual| docs::build_proxy_docs_from_tool_manual(manual).len())
                .sum::<usize>();

        if !svc
            .try_begin_refresh(
                trigger,
                tool_manuals.len(),
                skill_manuals.len(),
                candidate_proxy_doc_count,
                retry_after,
            )
            .await
        {
            tracing::info!(
                trigger,
                tool_manuals_metadata = tool_manuals.len(),
                skill_manuals_indexed = skill_manuals.len(),
                candidate_proxy_docs = candidate_proxy_doc_count,
                "toollery: refresh skipped"
            );
            return;
        }

        tracing::info!(
            trigger,
            tool_manuals_metadata = tool_manuals.len(),
            skill_manuals_indexed = skill_manuals.len(),
            candidate_proxy_docs = candidate_proxy_doc_count,
            persist = persist_index,
            "toollery: refresh started (session-generated tool + skill proxy index)"
        );

        let manifest_file = persistence::manifest_path(&workspace_dir);
        let index_file = persistence::index_path(&workspace_dir);

        let manifest = match persistence::read_manifest(&manifest_file) {
            Ok(m) => m,
            Err(_) => {
                tracing::warn!("toollery: manifest read failed");
                None
            }
        };

        let mut current_hashes = std::collections::BTreeMap::new();
        for m in &tool_manuals {
            current_hashes.insert(
                super::index::tool_manifest_key(
                    &m.tool_name,
                    &m.manual_version,
                    &m.source_hash,
                ),
                docs::compute_manual_hash(m),
            );
        }
        for m in &skill_manuals {
            current_hashes.insert(
                super::index::skill_manifest_key(
                    &m.skill_name,
                    &m.manual_version,
                    &m.source_hash,
                ),
                docs::compute_manual_hash(m),
            );
        }

        let reason =
            persistence::decide_rebuild(&svc.backend_id(), &current_hashes, manifest.as_ref());
        tracing::info!(reason = ?reason, "toollery: manifest drift check");

        if persist_index {
            if let persistence::RebuildReason::None = &reason {
                match persistence::read_index(&index_file) {
                    Ok(Some(persisted)) if persisted.backend_id == svc.backend_id() => {
                        let manifest_clone = manifest.clone().unwrap_or_default();
                        match svc
                            .load_from_persisted_at_revision(
                                persisted,
                                manifest_clone,
                                catalog_revision,
                            )
                            .await
                        {
                            Ok(count) => {
                                svc.finish_refresh_ok(count).await;
                                tracing::info!(
                                    trigger,
                                    docs = count,
                                    "toollery: index restored from disk (embedding API skipped)"
                                );
                                return;
                            }
                            Err(_) => {
                                tracing::warn!("toollery: persisted index load failed; rebuilding");
                            }
                        }
                    }
                    Ok(Some(_)) => {
                        tracing::info!("toollery: persisted index backend mismatch, rebuilding");
                    }
                    Ok(None) => {
                        tracing::info!("toollery: no persisted index found, rebuilding");
                    }
                    Err(_) => {
                        tracing::warn!("toollery: persisted index read failed, rebuilding");
                    }
                }
            }
        }

        match svc
            .rebuild_from_manuals_at_revision(
                &tool_manuals,
                &skill_manuals,
                catalog_revision,
            )
            .await
        {
            Ok(report) => {
                svc.finish_refresh_ok(report.proxy_doc_count).await;
                tracing::info!(
                    trigger,
                    docs = report.proxy_doc_count,
                    ms = report.elapsed_ms,
                    backend = %report.backend_id,
                    "toollery: index rebuilt"
                );
                let new_manifest = svc.manifest_snapshot().await;
                if persistence::write_manifest(&manifest_file, &new_manifest).is_err() {
                    tracing::warn!("toollery: manifest write failed");
                }
                if persist_index {
                    let persisted = svc.export_to_persisted().await;
                    if persistence::write_index(&index_file, &persisted).is_err() {
                        tracing::warn!("toollery: index write failed");
                    } else {
                        tracing::info!(
                            entries = persisted.entries.len(),
                            "toollery: index persisted to disk"
                        );
                    }
                }
            }
            Err(e) => {
                let (error_kind, error_summary) = svc.finish_refresh_error(&e).await;
                tracing::warn!(
                    error_kind = %error_kind,
                    error = %error_summary,
                    "toollery: index rebuild failed"
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn managed_test_client() -> ExecutorHttpClient {
        let _ = rustls::crypto::CryptoProvider::install_default(rustls_rustcrypto::provider());
        ExecutorHttpClient::unmanaged(reqwest::Client::new())
    }

    /// Minimal hub used to exercise [`assemble_runtime`] without touching
    /// disk or any deprecated-SDK plumbing. Its only job is to satisfy
    /// the trait; real fixtures live in the host SDK and HAP glue.
    struct EmptyHub;

    impl ToolleryResourceHub for EmptyHub {
        fn list_tool_descriptors(&self) -> Vec<ToolDescriptor> {
            Vec::new()
        }
        fn list_skill_descriptors(&self) -> Vec<SkillDescriptor> {
            Vec::new()
        }
        fn list_tool_manuals_for_index(&self) -> Vec<ToolManual> {
            Vec::new()
        }
        fn list_skill_manuals_for_index(&self) -> Vec<SkillManual> {
            Vec::new()
        }
        fn tool_domains_snapshot(&self) -> ToolDomains {
            ToolDomains::all()
        }
    }

    #[test]
    fn disabled_mode_short_circuits_to_none() {
        let mut config = ToolleryConfig::default();
        config.mode = ToolleryMode::Disabled;
        let dir = tempfile::tempdir().unwrap();
        let runtime = assemble_runtime(
            config,
            managed_test_client(),
            Arc::new(EmptyHub),
            dir.path().to_path_buf(),
        )
        .expect("Disabled assembly should not fail");
        assert!(runtime.is_none(), "Disabled mode must skip assembly");
    }

    #[test]
    fn host_mode_without_provider_does_not_fallback_to_remote() {
        let mut config = ToolleryConfig::default();
        config.embedding.kind = crate::engine::config::EmbeddingBackendKind::Host;
        config.embedding.provider_id = Some("huawei-label-analyzer".to_string());
        config.embedding.backend_id = Some("doc-embedding-v1".to_string());
        config.embedding.dimension = Some(2);
        let dir = tempfile::tempdir().unwrap();

        let error = match assemble_runtime_with_persistence_and_host_provider(
            config,
            None,
            Arc::new(EmptyHub),
            dir.path().to_path_buf(),
            None,
            None,
        ) {
            Err(error) => error,
            Ok(_) => panic!("Host mode without a provider must fail explicitly"),
        };

        assert_eq!(
            error.to_string(),
            "toollery configuration error: Host embedding provider is not registered"
        );
    }

    #[test]
    fn host_mode_without_dimension_fails_fast() {
        let mut config = ToolleryConfig::default();
        config.embedding.kind = crate::engine::config::EmbeddingBackendKind::Host;
        config.embedding.provider_id = Some("huawei-label-analyzer".to_string());
        config.embedding.backend_id = Some("doc-embedding-v1".to_string());
        let dir = tempfile::tempdir().unwrap();

        let error = match assemble_runtime_with_persistence_and_host_provider(
            config,
            None,
            Arc::new(EmptyHub),
            dir.path().to_path_buf(),
            None,
            None,
        ) {
            Err(error) => error,
            Ok(_) => panic!("Host mode without a dimension must fail explicitly"),
        };

        assert_eq!(
            error.to_string(),
            "toollery configuration error: Host embedding requires non-empty provider_id and backend_id plus a non-zero dimension"
        );
    }

    #[tokio::test]
    async fn gate_test_mode_returns_some_runtime() {
        let config = ToolleryConfig::default();
        assert_eq!(
            config.mode,
            ToolleryMode::GateTest,
            "ToolleryConfig::default() must be GateTest (HAP relies on this default)"
        );
        let dir = tempfile::tempdir().unwrap();
        let runtime = assemble_runtime(
            config,
            managed_test_client(),
            Arc::new(EmptyHub),
            dir.path().to_path_buf(),
        )
        .expect("GateTest assembly must not fail");
        assert!(runtime.is_some(), "GateTest mode must produce a runtime");
        let rt = runtime.expect("GateTest mode must produce a runtime");
        assert_eq!(rt.effective_mode(), ToolleryMode::GateTest);
    }

    #[tokio::test]
    async fn set_mode_override_takes_precedence_over_config() {
        let config = ToolleryConfig::default();
        let dir = tempfile::tempdir().unwrap();
        let rt = assemble_runtime(
            config,
            managed_test_client(),
            Arc::new(EmptyHub),
            dir.path().to_path_buf(),
        )
        .expect("GateTest assembly must not fail")
        .expect("GateTest assembly must produce a runtime");
        assert_eq!(rt.effective_mode(), ToolleryMode::GateTest);

        rt.set_mode_override(Some(ToolleryMode::DryRun));
        assert_eq!(rt.effective_mode(), ToolleryMode::DryRun);

        rt.set_mode_override(Some(ToolleryMode::Disabled));
        assert_eq!(rt.effective_mode(), ToolleryMode::Disabled);

        rt.set_mode_override(None);
        assert_eq!(rt.effective_mode(), ToolleryMode::GateTest);
    }
}
