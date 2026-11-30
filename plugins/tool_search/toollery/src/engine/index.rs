use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

use super::docs::{
    build_proxy_docs_from_skill_manual, build_proxy_docs_from_tool_manual, ProxyQueryDoc,
    SkillManual, ToolManual,
};
use super::persistence::ToolleryIndexManifest;
use super::types::{ProxyHitBundle, QueryEmbeddingInput};

/// Entity name to the exact `(manual_version, source_hash)` artifacts visible
/// in one session.
pub type AllowedArtifactVersions = HashMap<String, Vec<(String, String)>>;

fn artifact_version_is_allowed(allowed: &AllowedArtifactVersions, doc: &ProxyQueryDoc) -> bool {
    allowed.get(&doc.entity_name).is_some_and(|versions| {
        versions.iter().any(|(manual_version, source_hash)| {
            manual_version == &doc.manual_version && source_hash == &doc.source_hash
        })
    })
}

pub(super) fn tool_manifest_key(name: &str, manual_version: &str, source_hash: &str) -> String {
    format!("tool:{name}:{manual_version}:{source_hash}")
}

pub(super) fn skill_manifest_key(name: &str, manual_version: &str, source_hash: &str) -> String {
    format!("skill:{name}:{manual_version}:{source_hash}")
}

/// Unified embedding abstraction. Both core-sdk and taichu-sdk inject different
/// backends through this trait.
#[async_trait::async_trait]
pub trait EmbeddingBackend: Send + Sync {
    /// Stable backend identifier (e.g. `"remote-v1"`, `"onnx-local-v1"`).
    /// Written to the manifest; a change triggers a full rebuild.
    fn id(&self) -> &str;

    /// Process-local request identity used when sharing an in-memory index
    /// service. This may distinguish credentials or host provider instances
    /// that produce the same durable vector space, but must never expose raw
    /// credential material.
    fn runtime_cache_key(&self) -> String {
        self.id().to_string()
    }

    /// Fixed vector dimension when the backend exposes one as a durable contract.
    fn expected_dimension(&self) -> Option<usize> {
        None
    }

    /// Vectorise a single query text. The returned dimension must match `embed_batch`.
    async fn embed_query(&self, text: &str) -> anyhow::Result<Vec<f32>>;

    /// Vectorise a batch of document texts. Backends may optimise for batching.
    /// Output order must match input order.
    async fn embed_batch(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>>;
}

/// Index abstraction: any backend interacts through vectors and original docs.
/// Phase 1 instantiates `FlatVectorIndex`; Phase 2 may add HNSW or IVF.
pub trait VectorIndex: Send + Sync {
    /// Original document type. Phase 1 instantiates as `ProxyQueryDoc` only.
    type Doc: Clone + Send + Sync;

    /// Full rebuild from `(doc, vector)` pairs. Phase 1 does not support incremental updates.
    fn rebuild(&mut self, docs: Vec<(Self::Doc, Vec<f32>)>) -> anyhow::Result<()>;

    /// Return the top-k hits (descending score) with their original docs.
    /// Returns empty if nothing matches.
    fn search(&self, query_vec: &[f32], top_k: usize) -> Vec<(Self::Doc, f32)>;

    /// Return the top-k hits after applying a pre-scoring document allow predicate.
    fn search_filtered(
        &self,
        query_vec: &[f32],
        top_k: usize,
        allow: &dyn Fn(&Self::Doc) -> bool,
    ) -> Vec<(Self::Doc, f32)>;

    /// Number of documents in the index. Used for debug and readiness checks.
    fn doc_count(&self) -> usize;

    /// Backend id that produced this index (must match `ToolleryIndexManifest.backend_id`).
    fn backend_id(&self) -> &str;

    /// Export all `(doc, vector)` pairs for disk persistence. Order is
    /// implementation-defined but stable within a single index instance.
    fn export_pairs(&self) -> Vec<(Self::Doc, Vec<f32>)>;
}

/// Pipeline retrieval facade. Holds a backend + proxy index + manifest + ready flag.
/// Exposes `rebuild_from_manuals` and `retrieve_proxy_hits` to the pipeline.
#[allow(dead_code)]
pub struct ToolleryIndexService {
    /// Vectorisation backend (Arc for potential taichu-sdk replacement).
    backend: Arc<dyn EmbeddingBackend>,
    /// Primary retrieval index over proxy-query documents.
    proxy_index: RwLock<Box<dyn VectorIndex<Doc = ProxyQueryDoc>>>,
    /// Manifest snapshot from the last rebuild.
    manifest: RwLock<ToolleryIndexManifest>,
    /// Whether the index is ready. Pipeline writes `index_not_ready` if false.
    ready: AtomicBool,
    /// Revision of the shared catalog snapshot represented by the in-memory
    /// index. `u64::MAX` means that no catalog snapshot has been installed.
    indexed_catalog_revision: AtomicU64,
    /// Last background refresh attempt status for interaction diagnostics.
    refresh_status: RwLock<RefreshStatus>,
    /// Wakes catalog refreshes and tests when refresh state changes.
    refresh_changed: tokio::sync::Notify,
}

impl ToolleryIndexService {
    /// Construct a new service; typically called once during handle initialisation.
    pub fn new(
        backend: Arc<dyn EmbeddingBackend>,
        proxy_index: Box<dyn VectorIndex<Doc = ProxyQueryDoc>>,
    ) -> Self {
        Self {
            backend,
            proxy_index: RwLock::new(proxy_index),
            manifest: RwLock::new(ToolleryIndexManifest::default()),
            ready: AtomicBool::new(false),
            indexed_catalog_revision: AtomicU64::new(u64::MAX),
            refresh_status: RwLock::new(RefreshStatus::default()),
            refresh_changed: tokio::sync::Notify::new(),
        }
    }

    /// Start a refresh attempt unless another attempt is running or the
    /// previous failed attempt is still inside its retry backoff window.
    pub async fn try_begin_refresh(
        &self,
        trigger: impl Into<String>,
        tool_manual_count: usize,
        skill_manual_count: usize,
        candidate_proxy_doc_count: usize,
        retry_after: Duration,
    ) -> bool {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let mut status = self.refresh_status.write().await;
        if status.in_progress {
            return false;
        }
        if status.last_error.is_some() {
            if let Some(last_finished_at_ms) = status.last_finished_at_ms {
                let elapsed_ms = now_ms.saturating_sub(last_finished_at_ms);
                if elapsed_ms < retry_after.as_millis() as i64 {
                    return false;
                }
            }
        }

        status.in_progress = true;
        status.attempt_count = status.attempt_count.saturating_add(1);
        status.last_trigger = Some(trigger.into());
        status.last_started_at_ms = Some(now_ms);
        status.last_tool_manual_count = tool_manual_count;
        status.last_skill_manual_count = skill_manual_count;
        status.last_candidate_proxy_doc_count = candidate_proxy_doc_count;
        drop(status);
        self.refresh_changed.notify_waiters();
        true
    }

    pub async fn finish_refresh_ok(&self, proxy_doc_count: usize) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let mut status = self.refresh_status.write().await;
        status.in_progress = false;
        status.last_finished_at_ms = Some(now_ms);
        status.last_proxy_doc_count = Some(proxy_doc_count);
        status.last_error = None;
        status.last_error_kind = None;
        drop(status);
        self.refresh_changed.notify_waiters();
    }

    pub async fn finish_refresh_error(&self, error: &anyhow::Error) -> (String, String) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let raw_message = error.to_string();
        let error_kind = classify_refresh_error(&raw_message);
        let message = safe_refresh_error_summary(&raw_message, error_kind);
        let mut status = self.refresh_status.write().await;
        status.in_progress = false;
        status.last_finished_at_ms = Some(now_ms);
        status.last_error_kind = Some(error_kind.to_string());
        status.last_error = Some(message.clone());
        drop(status);
        self.refresh_changed.notify_waiters();
        (error_kind.to_string(), message)
    }

    pub async fn refresh_status(&self) -> RefreshStatus {
        self.refresh_status.read().await.clone()
    }

    /// Wait until no index refresh is running without timer polling.
    pub async fn wait_for_refresh_idle(&self) {
        loop {
            let changed = self.refresh_changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if !self.refresh_status.read().await.in_progress {
                return;
            }
            changed.await;
        }
    }

    #[cfg(test)]
    pub(crate) async fn wait_for_completed_attempt(&self, trigger: &str, after_attempt_count: u64) {
        loop {
            let changed = self.refresh_changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let status = self.refresh_status.read().await;
            let complete = status.attempt_count > after_attempt_count
                && status.last_trigger.as_deref() == Some(trigger)
                && !status.in_progress;
            drop(status);
            if complete {
                return;
            }
            changed.await;
        }
    }

    #[cfg(test)]
    pub(crate) async fn wait_for_catalog_revision(&self, catalog_revision: u64) {
        loop {
            let changed = self.refresh_changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.matches_catalog_revision(catalog_revision) {
                return;
            }
            changed.await;
        }
    }

    /// Full rebuild of the proxy index from generated tool and skill manuals.
    pub async fn rebuild_from_manuals(
        &self,
        tools: &[ToolManual],
        skills: &[SkillManual],
    ) -> anyhow::Result<RebuildReport> {
        self.rebuild_from_manuals_at_revision(tools, skills, 0)
            .await
    }

    /// Full rebuild tied to one atomic shared-catalog snapshot revision.
    pub async fn rebuild_from_manuals_at_revision(
        &self,
        tools: &[ToolManual],
        skills: &[SkillManual],
        catalog_revision: u64,
    ) -> anyhow::Result<RebuildReport> {
        let t0 = std::time::Instant::now();

        let mut all_docs: Vec<ProxyQueryDoc> = Vec::new();
        for m in tools {
            all_docs.extend(build_proxy_docs_from_tool_manual(m));
        }
        for m in skills {
            all_docs.extend(build_proxy_docs_from_skill_manual(m));
        }

        let texts: Vec<String> = all_docs.iter().map(|d| d.query_text.clone()).collect();

        let vectors = if texts.is_empty() {
            Vec::new()
        } else {
            self.backend.embed_batch(&texts).await?
        };

        anyhow::ensure!(
            vectors.len() == all_docs.len(),
            "embed_batch returned {} vectors for {} docs",
            vectors.len(),
            all_docs.len(),
        );

        let pairs: Vec<(ProxyQueryDoc, Vec<f32>)> = all_docs.into_iter().zip(vectors).collect();

        {
            let mut idx = self.proxy_index.write().await;
            idx.rebuild(pairs)?;
        }

        let backend_id = self.backend.id().to_string();
        let mut manual_versions = BTreeMap::new();
        let mut source_hashes = BTreeMap::new();
        for m in tools {
            let key = tool_manifest_key(&m.tool_name, &m.manual_version, &m.source_hash);
            manual_versions.insert(key.clone(), m.manual_version.clone());
            source_hashes.insert(key, super::docs::compute_manual_hash(m));
        }
        for m in skills {
            let key = skill_manifest_key(&m.skill_name, &m.manual_version, &m.source_hash);
            manual_versions.insert(key.clone(), m.manual_version.clone());
            source_hashes.insert(key, super::docs::compute_manual_hash(m));
        }

        {
            let mut manifest = self.manifest.write().await;
            manifest.backend_id = backend_id.clone();
            manifest.built_at = chrono::Utc::now();
            manifest.manual_versions = manual_versions;
            manifest.source_hashes = source_hashes;
        }

        self.indexed_catalog_revision
            .store(catalog_revision, Ordering::Release);
        self.ready.store(true, Ordering::Release);

        let doc_count = self.proxy_index.read().await.doc_count();
        Ok(RebuildReport {
            proxy_doc_count: doc_count,
            elapsed_ms: t0.elapsed().as_millis() as u64,
            backend_id: self.backend.id().to_string(),
        })
    }

    /// Primary retrieval: embed the query then search the proxy index for
    /// top-k hits.
    pub async fn retrieve_proxy_hits(
        &self,
        query: &QueryEmbeddingInput,
        top_k: usize,
    ) -> anyhow::Result<Vec<ProxyHitBundle>> {
        let query_vec = self.backend.embed_query(&query.query_text).await?;
        let hits = self.proxy_index.read().await.search(&query_vec, top_k);

        let bundles = hits
            .into_iter()
            .map(|(doc, score)| ProxyHitBundle {
                proxy_id: doc.proxy_id,
                entity_kind: doc.entity_kind,
                entity_name: doc.entity_name,
                raw_score: score,
                manual_version: doc.manual_version,
            })
            .collect();

        Ok(bundles)
    }

    /// Primary retrieval constrained to the tool and skill names visible in
    /// this session. Restricted tool docs remain indexed for diagnostics but
    /// cannot become direct tool candidates.
    pub async fn retrieve_proxy_hits_filtered(
        &self,
        query: &QueryEmbeddingInput,
        top_k: usize,
        allowed_tools: &AllowedArtifactVersions,
        allowed_skills: &AllowedArtifactVersions,
    ) -> anyhow::Result<Vec<ProxyHitBundle>> {
        if allowed_tools.is_empty() && allowed_skills.is_empty() {
            return Ok(Vec::new());
        }
        let query_vec = self.backend.embed_query(&query.query_text).await?;
        let hits = self
            .proxy_index
            .read()
            .await
            .search_filtered(&query_vec, top_k, &|doc| {
                (doc.entity_kind == super::types::EntityKind::Skill
                    && artifact_version_is_allowed(allowed_skills, doc))
                    || (doc.entity_kind == super::types::EntityKind::Tool
                        && !doc.restricted
                        && artifact_version_is_allowed(allowed_tools, doc))
            });

        let bundles = hits
            .into_iter()
            .map(|(doc, score)| ProxyHitBundle {
                proxy_id: doc.proxy_id,
                entity_kind: doc.entity_kind,
                entity_name: doc.entity_name,
                raw_score: score,
                manual_version: doc.manual_version,
            })
            .collect();

        Ok(bundles)
    }

    /// Whether the index is in a usable state (built + backend available).
    pub fn is_ready(&self) -> bool {
        self.ready.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Prevent decisions from using the previous index while a new capability
    /// fingerprint is being rebuilt. Publishing a catalog and rebuilding its
    /// embeddings is an atomic generation boundary: old docs must never gate a
    /// new session capability set.
    pub fn mark_not_ready(&self) {
        self.ready.store(false, Ordering::Release);
    }

    /// Returns true only when the usable in-memory index represents the exact
    /// shared-catalog revision requested by the caller.
    pub fn matches_catalog_revision(&self, catalog_revision: u64) -> bool {
        self.ready.load(Ordering::Acquire)
            && self.indexed_catalog_revision.load(Ordering::Acquire) == catalog_revision
    }

    /// Number of proxy documents currently in the index.
    pub async fn doc_count(&self) -> usize {
        self.proxy_index.read().await.doc_count()
    }

    /// Snapshot of the current backend id. Used for debug and manifest writes.
    pub fn backend_id(&self) -> String {
        self.backend.id().to_string()
    }

    /// Clone the current manifest. Used by `refresh_toollery_indexes` to
    /// persist after a rebuild.
    pub async fn manifest_snapshot(&self) -> ToolleryIndexManifest {
        self.manifest.read().await.clone()
    }

    /// Restore the proxy index from a `PersistedIndex` loaded from disk,
    /// skipping the embedding API entirely. Sets the ready flag on success.
    ///
    /// The caller is responsible for verifying that the persisted index
    /// matches the current backend and source hashes (via `decide_rebuild`)
    /// before calling this method.
    pub async fn load_from_persisted(
        &self,
        persisted: super::persistence::PersistedIndex,
        manifest: ToolleryIndexManifest,
    ) -> anyhow::Result<usize> {
        self.load_from_persisted_at_revision(persisted, manifest, 0)
            .await
    }

    /// Restore a persisted index and bind it to the catalog snapshot whose
    /// manifest was used to validate the persisted entries.
    pub async fn load_from_persisted_at_revision(
        &self,
        persisted: super::persistence::PersistedIndex,
        manifest: ToolleryIndexManifest,
        catalog_revision: u64,
    ) -> anyhow::Result<usize> {
        if let Some(expected_dimension) = self.backend.expected_dimension() {
            anyhow::ensure!(
                persisted
                    .entries
                    .iter()
                    .all(|entry| entry.vector.len() == expected_dimension),
                "persisted index vector dimension does not match embedding backend"
            );
        }
        let pairs: Vec<(ProxyQueryDoc, Vec<f32>)> = persisted
            .entries
            .into_iter()
            .map(|e| (e.doc, e.vector))
            .collect();
        let count = pairs.len();

        {
            let mut idx = self.proxy_index.write().await;
            idx.rebuild(pairs)?;
        }

        *self.manifest.write().await = manifest;
        self.indexed_catalog_revision
            .store(catalog_revision, Ordering::Release);
        self.ready.store(true, Ordering::Release);
        Ok(count)
    }

    /// Export the current in-memory index as a `PersistedIndex` suitable for
    /// writing to disk via `persistence::write_index`.
    pub async fn export_to_persisted(&self) -> super::persistence::PersistedIndex {
        let pairs = self.proxy_index.read().await.export_pairs();
        let backend_id = self.backend.id().to_string();
        super::persistence::PersistedIndex {
            schema_version: 1,
            backend_id,
            entries: pairs
                .into_iter()
                .map(|(doc, vector)| super::persistence::PersistedIndexEntry { doc, vector })
                .collect(),
        }
    }
}

/// Summary returned by each `rebuild_from_manuals` invocation.
#[derive(Debug)]
pub struct RebuildReport {
    /// Final document count in the proxy index.
    pub proxy_doc_count: usize,
    /// Rebuild wall-clock time in milliseconds.
    pub elapsed_ms: u64,
    /// Backend id used for this rebuild.
    pub backend_id: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RefreshStatus {
    pub in_progress: bool,
    pub attempt_count: u64,
    #[serde(default)]
    pub last_trigger: Option<String>,
    #[serde(default)]
    pub last_started_at_ms: Option<i64>,
    #[serde(default)]
    pub last_finished_at_ms: Option<i64>,
    #[serde(default)]
    pub last_error_kind: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
    pub last_tool_manual_count: usize,
    pub last_skill_manual_count: usize,
    pub last_candidate_proxy_doc_count: usize,
    #[serde(default)]
    pub last_proxy_doc_count: Option<usize>,
}

fn classify_refresh_error(message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    if lower.contains("embedding") {
        "embedding"
    } else if lower.contains("manifest") {
        "manifest"
    } else if lower.contains("index") {
        "index"
    } else {
        "refresh"
    }
}

fn safe_refresh_error_summary(message: &str, kind: &str) -> String {
    let prefix = match kind {
        "embedding" => "embedding refresh failed",
        "manifest" => "manifest refresh failed",
        "index" => "index refresh failed",
        _ => "toollery refresh failed",
    };
    if let Some(status) = extract_http_status(message) {
        format!("{prefix}: HTTP {status}")
    } else if message.to_ascii_lowercase().contains("network error") {
        format!("{prefix}: network error")
    } else {
        prefix.to_string()
    }
}

fn extract_http_status(message: &str) -> Option<u16> {
    let bytes = message.as_bytes();
    for (index, window) in bytes.windows(4).enumerate() {
        let follows_boundary = index == 0 || !bytes[index - 1].is_ascii_digit();
        let digits =
            window[0].is_ascii_digit() && window[1].is_ascii_digit() && window[2].is_ascii_digit();
        let ends_boundary = !window[3].is_ascii_digit();
        if follows_boundary && digits && ends_boundary {
            let status = std::str::from_utf8(&window[..3])
                .ok()
                .and_then(|value| value.parse::<u16>().ok())?;
            if (100..=599).contains(&status) {
                return Some(status);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::backends::flat_index::FlatVectorIndex;
    use crate::engine::docs::{SkillManual, ToolManual, VerifiedProxyQuery};
    use crate::engine::types::{EntityKind, SkillScope};

    /// Deterministic fake backend that returns fixed-dimension vectors.
    /// query embedding = [1, 0, 0, ...]; batch embeds index each text by position.
    struct FakeBackend;

    #[async_trait::async_trait]
    impl EmbeddingBackend for FakeBackend {
        fn id(&self) -> &str {
            "fake-v1"
        }

        fn expected_dimension(&self) -> Option<usize> {
            Some(3)
        }

        async fn embed_query(&self, _text: &str) -> anyhow::Result<Vec<f32>> {
            Ok(vec![1.0, 0.0, 0.0])
        }

        async fn embed_batch(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
            Ok(texts
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    let mut v = vec![0.0f32; 3];
                    v[i % 3] = 1.0;
                    v
                })
                .collect())
        }
    }

    struct FailingBackend;

    #[async_trait::async_trait]
    impl EmbeddingBackend for FailingBackend {
        fn id(&self) -> &str {
            "failing-v1"
        }

        async fn embed_query(&self, _text: &str) -> anyhow::Result<Vec<f32>> {
            anyhow::bail!("embedding API returned 401: Incorrect API key provided: sk-test-secret")
        }

        async fn embed_batch(&self, _texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
            anyhow::bail!("embedding API returned 401: Incorrect API key provided: sk-test-secret")
        }
    }

    fn make_vpq(id: &str, text: &str, score: f32, passed: bool) -> VerifiedProxyQuery {
        VerifiedProxyQuery {
            proxy_id: id.to_string(),
            query_text: text.to_string(),
            verification_score: score,
            passed_round_trip: passed,
        }
    }

    fn make_tool_manual(name: &str, queries: Vec<VerifiedProxyQuery>) -> ToolManual {
        ToolManual {
            tool_name: name.to_string(),
            domain: Some("coding".to_string()),
            restricted: false,
            prompt_snippet: None,
            guidelines: vec![],
            verified_proxy_queries: queries,
            manual_version: "1.0".to_string(),
            source_hash: "aabbccddee00".to_string(),
        }
    }

    fn make_skill_manual(
        name: &str,
        queries: Vec<VerifiedProxyQuery>,
        triggers: Vec<&str>,
    ) -> SkillManual {
        SkillManual {
            skill_name: name.to_string(),
            description: "test".to_string(),
            when_to_use: None,
            triggers: triggers.into_iter().map(String::from).collect(),
            runs_on: vec!["pc".to_string()],
            depends_on_tools: vec![],
            scope: SkillScope::Local,
            verified_proxy_queries: queries,
            manual_version: "2.0".to_string(),
            source_hash: "112233445566".to_string(),
        }
    }

    fn make_service() -> ToolleryIndexService {
        let backend = Arc::new(FakeBackend) as Arc<dyn EmbeddingBackend>;
        let idx =
            Box::new(FlatVectorIndex::new("fake-v1")) as Box<dyn VectorIndex<Doc = ProxyQueryDoc>>;
        ToolleryIndexService::new(backend, idx)
    }

    fn make_failing_service() -> ToolleryIndexService {
        let backend = Arc::new(FailingBackend) as Arc<dyn EmbeddingBackend>;
        let idx = Box::new(FlatVectorIndex::new("failing-v1"))
            as Box<dyn VectorIndex<Doc = ProxyQueryDoc>>;
        ToolleryIndexService::new(backend, idx)
    }

    // ---- T9: rebuild_from_manuals (tool + skill) ----

    #[tokio::test]
    async fn should_index_tool_manuals() {
        let svc = make_service();
        let tools = vec![make_tool_manual(
            "grep",
            vec![
                make_vpq("q0", "find files", 0.9, true),
                make_vpq("q1", "search text", 0.8, true),
            ],
        )];
        let report = svc.rebuild_from_manuals(&tools, &[]).await.unwrap();
        assert_eq!(report.proxy_doc_count, 2);
        assert_eq!(report.backend_id, "fake-v1");
        assert!(svc.is_ready());
    }

    #[tokio::test]
    async fn should_track_tool_manuals_in_manifest() {
        let svc = make_service();
        let tools = vec![make_tool_manual(
            "grep",
            vec![make_vpq("q0", "find", 0.9, true)],
        )];
        svc.rebuild_from_manuals(&tools, &[]).await.unwrap();

        let m = svc.manifest_snapshot().await;
        assert_eq!(m.backend_id, "fake-v1");
        let key = tool_manifest_key("grep", "1.0", "aabbccddee00");
        assert_eq!(m.manual_versions.get(&key).unwrap(), "1.0");
        let hash = m.source_hashes.get(&key).unwrap();
        assert_eq!(hash.len(), 12, "content hash should be 12 hex chars");
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[tokio::test]
    async fn should_reject_persisted_index_with_backend_dimension_mismatch() {
        let source = make_service();
        let tools = vec![make_tool_manual(
            "grep",
            vec![make_vpq("q0", "find", 0.9, true)],
        )];
        source.rebuild_from_manuals(&tools, &[]).await.unwrap();
        let manifest = source.manifest_snapshot().await;
        let mut persisted = source.export_to_persisted().await;
        persisted.entries[0].vector = vec![1.0, 0.0];
        let target = make_service();

        let error = target
            .load_from_persisted(persisted, manifest)
            .await
            .expect_err("restored vectors must match the backend dimension contract");

        assert_eq!(
            error.to_string(),
            "persisted index vector dimension does not match embedding backend"
        );
        assert!(!target.is_ready());
        assert_eq!(target.doc_count().await, 0);
    }

    #[tokio::test]
    async fn same_named_tool_and_skill_use_distinct_manifest_keys() {
        let svc = make_service();
        let tools = vec![make_tool_manual(
            "shared",
            vec![make_vpq("tool-q", "use shared tool", 0.9, true)],
        )];
        let skills = vec![make_skill_manual(
            "shared",
            vec![make_vpq("skill-q", "use shared skill", 0.8, true)],
            vec!["shared skill"],
        )];

        svc.rebuild_from_manuals(&tools, &skills).await.unwrap();

        let manifest = svc.manifest_snapshot().await;
        assert!(manifest.source_hashes.contains_key(&tool_manifest_key(
            "shared",
            "1.0",
            "aabbccddee00"
        )));
        assert!(manifest.source_hashes.contains_key(&skill_manifest_key(
            "shared",
            "2.0",
            "112233445566"
        )));
        assert_eq!(manifest.source_hashes.len(), 2);
    }

    #[tokio::test]
    async fn same_named_tool_versions_use_distinct_manifest_keys() {
        let svc = make_service();
        let first = make_tool_manual(
            "shared",
            vec![make_vpq("first", "first behavior", 1.0, true)],
        );
        let mut second = make_tool_manual(
            "shared",
            vec![make_vpq("second", "second behavior", 1.0, true)],
        );
        second.source_hash = "ffeeddccbbaa".to_string();

        svc.rebuild_from_manuals(&[first, second], &[])
            .await
            .unwrap();

        let manifest = svc.manifest_snapshot().await;
        assert!(manifest.source_hashes.contains_key(&tool_manifest_key(
            "shared",
            "1.0",
            "aabbccddee00"
        )));
        assert!(manifest.source_hashes.contains_key(&tool_manifest_key(
            "shared",
            "1.0",
            "ffeeddccbbaa"
        )));
    }

    #[tokio::test]
    async fn should_rebuild_from_skill_manuals_with_trigger_promotion() {
        let svc = make_service();
        let skills = vec![make_skill_manual(
            "code-search",
            vec![make_vpq("sq0", "search code", 0.8, true)],
            vec!["search code", "find function"],
        )];
        let report = svc.rebuild_from_manuals(&[], &skills).await.unwrap();
        assert_eq!(report.proxy_doc_count, 2);
        assert!(svc.is_ready());
    }

    #[tokio::test]
    async fn wait_for_refresh_idle_uses_state_change_notification() {
        let svc = Arc::new(make_service());
        assert!(
            svc.try_begin_refresh("initial", 0, 0, 0, Duration::ZERO)
                .await
        );
        let waiter = {
            let svc = svc.clone();
            tokio::spawn(async move { svc.wait_for_refresh_idle().await })
        };
        assert!(!waiter.is_finished());
        svc.finish_refresh_ok(0).await;
        waiter.await.expect("refresh idle waiter");
    }

    #[tokio::test]
    async fn refresh_status_should_record_failed_rebuild_and_retry_gate() {
        let svc = make_failing_service();
        let skills = vec![make_skill_manual(
            "code-search",
            vec![make_vpq("sq0", "search code", 0.8, true)],
            vec!["find function"],
        )];
        let candidate_docs = 2;

        assert!(
            svc.try_begin_refresh(
                "initial",
                0,
                skills.len(),
                candidate_docs,
                std::time::Duration::ZERO
            )
            .await
        );
        let error = svc.rebuild_from_manuals(&[], &skills).await.unwrap_err();
        svc.finish_refresh_error(&error).await;

        let status = svc.refresh_status().await;
        assert!(!status.in_progress);
        assert_eq!(status.attempt_count, 1);
        assert_eq!(status.last_trigger.as_deref(), Some("initial"));
        assert_eq!(status.last_skill_manual_count, 1);
        assert_eq!(status.last_candidate_proxy_doc_count, candidate_docs);
        assert_eq!(status.last_error_kind.as_deref(), Some("embedding"));
        assert!(status
            .last_error
            .as_deref()
            .unwrap_or_default()
            .contains("embedding refresh failed: HTTP 401"));
        assert!(!status
            .last_error
            .as_deref()
            .unwrap_or_default()
            .contains("Incorrect API key"));
        assert!(!status
            .last_error
            .as_deref()
            .unwrap_or_default()
            .contains("sk-test-secret"));
        assert!(
            svc.try_begin_refresh(
                "retry",
                0,
                skills.len(),
                candidate_docs,
                std::time::Duration::ZERO
            )
            .await
        );
    }

    #[tokio::test]
    async fn should_rebuild_with_empty_manuals() {
        let svc = make_service();
        let report = svc.rebuild_from_manuals(&[], &[]).await.unwrap();
        assert_eq!(report.proxy_doc_count, 0);
        assert!(svc.is_ready());
    }

    #[tokio::test]
    async fn catalog_revision_must_match_the_installed_index_snapshot() {
        let svc = make_service();
        svc.rebuild_from_manuals_at_revision(&[], &[], 7)
            .await
            .unwrap();

        assert!(svc.matches_catalog_revision(7));
        assert!(!svc.matches_catalog_revision(8));
        svc.mark_not_ready();
        assert!(!svc.matches_catalog_revision(7));
    }

    #[tokio::test]
    async fn should_update_manifest_on_rebuild_with_both() {
        let svc = make_service();
        let tools = vec![make_tool_manual(
            "grep",
            vec![make_vpq("q0", "find", 0.9, true)],
        )];
        let skills = vec![make_skill_manual(
            "alarm",
            vec![make_vpq("sq0", "set alarm", 0.9, true)],
            vec![],
        )];
        svc.rebuild_from_manuals(&tools, &skills).await.unwrap();

        let m = svc.manifest_snapshot().await;
        assert_eq!(
            m.manual_versions
                .get(&tool_manifest_key("grep", "1.0", "aabbccddee00"))
                .unwrap(),
            "1.0"
        );
        assert_eq!(
            m.manual_versions
                .get(&skill_manifest_key("alarm", "2.0", "112233445566"))
                .unwrap(),
            "2.0"
        );
    }

    #[tokio::test]
    async fn should_skip_failed_round_trip_during_skill_rebuild() {
        let svc = make_service();
        let skills = vec![make_skill_manual(
            "code-search",
            vec![
                make_vpq("q0", "good", 0.9, true),
                make_vpq("q1", "bad", 0.1, false),
            ],
            vec![],
        )];
        let report = svc.rebuild_from_manuals(&[], &skills).await.unwrap();
        assert_eq!(report.proxy_doc_count, 1);
    }

    // ---- T10: retrieve_proxy_hits ----

    #[tokio::test]
    async fn should_retrieve_skill_hits_after_rebuild() {
        let svc = make_service();
        let skills = vec![make_skill_manual(
            "alarm",
            vec![make_vpq("sq0", "set alarm", 0.9, true)],
            vec![],
        )];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let query = QueryEmbeddingInput {
            query_text: "set alarm".to_string(),
            agent_role: "main".to_string(),
            runs_on: vec!["pc".to_string()],
            session_context_hint: None,
        };
        let hits = svc.retrieve_proxy_hits(&query, 10).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].proxy_id, "sq0");
        assert_eq!(hits[0].entity_kind, EntityKind::Skill);
        assert_eq!(hits[0].entity_name, "alarm");
        assert!(hits[0].raw_score > 0.0);
    }

    #[tokio::test]
    async fn should_retrieve_only_allowed_skill_hits_before_scoring() {
        let svc = make_service();
        let skills = vec![
            make_skill_manual(
                "allowed",
                vec![make_vpq("allowed-q", "allowed query", 0.9, true)],
                vec![],
            ),
            make_skill_manual(
                "blocked",
                vec![make_vpq("blocked-q", "blocked query", 0.9, true)],
                vec![],
            ),
        ];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let query = QueryEmbeddingInput {
            query_text: "anything".to_string(),
            agent_role: "main".to_string(),
            runs_on: vec![],
            session_context_hint: None,
        };
        let allowed = AllowedArtifactVersions::from([(
            "allowed".to_string(),
            vec![("2.0".to_string(), "112233445566".to_string())],
        )]);
        let no_tools = AllowedArtifactVersions::new();
        let hits = svc
            .retrieve_proxy_hits_filtered(&query, 10, &no_tools, &allowed)
            .await
            .unwrap();

        assert!(!hits.is_empty());
        assert!(hits.iter().all(|hit| hit.entity_name == "allowed"));
    }

    #[tokio::test]
    async fn should_filter_same_named_artifacts_by_source_hash_before_scoring() {
        let svc = make_service();
        let first = make_tool_manual(
            "shared_tool",
            vec![make_vpq("first-q", "first behavior", 0.9, true)],
        );
        let mut second = make_tool_manual(
            "shared_tool",
            vec![make_vpq("second-q", "second behavior", 0.9, true)],
        );
        second.source_hash = "ffeeddccbbaa".to_string();
        svc.rebuild_from_manuals(&[first, second], &[])
            .await
            .unwrap();
        let query = QueryEmbeddingInput::for_main_agent("anything");
        let allowed_tools = AllowedArtifactVersions::from([(
            "shared_tool".to_string(),
            vec![("1.0".to_string(), "aabbccddee00".to_string())],
        )]);

        let hits = svc
            .retrieve_proxy_hits_filtered(
                &query,
                10,
                &allowed_tools,
                &AllowedArtifactVersions::new(),
            )
            .await
            .unwrap();

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].proxy_id, "first-q");
    }

    #[tokio::test]
    async fn should_not_retrieve_restricted_tools_as_direct_candidates() {
        let svc = make_service();
        let direct = make_tool_manual(
            "web_search",
            vec![make_vpq("web-q", "search online", 0.9, true)],
        );
        let mut restricted = make_tool_manual(
            "exec",
            vec![make_vpq("exec-q", "run a device command", 0.9, true)],
        );
        restricted.restricted = true;
        svc.rebuild_from_manuals(&[direct, restricted], &[])
            .await
            .unwrap();
        let query = QueryEmbeddingInput::for_main_agent("anything");
        let allowed_tools = AllowedArtifactVersions::from([
            (
                "web_search".to_string(),
                vec![("1.0".to_string(), "aabbccddee00".to_string())],
            ),
            (
                "exec".to_string(),
                vec![("1.0".to_string(), "aabbccddee00".to_string())],
            ),
        ]);
        let no_skills = AllowedArtifactVersions::new();

        let hits = svc
            .retrieve_proxy_hits_filtered(&query, 10, &allowed_tools, &no_skills)
            .await
            .unwrap();

        assert!(!hits.is_empty());
        assert!(hits.iter().all(|hit| hit.entity_name == "web_search"));
    }

    #[tokio::test]
    async fn should_return_empty_hits_on_empty_index() {
        let svc = make_service();
        svc.rebuild_from_manuals(&[], &[]).await.unwrap();

        let query = QueryEmbeddingInput {
            query_text: "anything".to_string(),
            agent_role: "main".to_string(),
            runs_on: vec![],
            session_context_hint: None,
        };
        let hits = svc.retrieve_proxy_hits(&query, 10).await.unwrap();
        assert!(hits.is_empty());
    }

    #[tokio::test]
    async fn should_respect_top_k_in_retrieval() {
        let svc = make_service();
        let skills = vec![make_skill_manual(
            "alarm",
            vec![
                make_vpq("q0", "a", 0.9, true),
                make_vpq("q1", "b", 0.8, true),
                make_vpq("q2", "c", 0.7, true),
            ],
            vec![],
        )];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let query = QueryEmbeddingInput {
            query_text: "test".to_string(),
            agent_role: "main".to_string(),
            runs_on: vec![],
            session_context_hint: None,
        };
        let hits = svc.retrieve_proxy_hits(&query, 1).await.unwrap();
        assert_eq!(hits.len(), 1);
    }

    #[tokio::test]
    async fn should_propagate_manual_version_in_skill_hits() {
        let svc = make_service();
        let skills = vec![make_skill_manual(
            "alarm",
            vec![make_vpq("sq0", "ring", 0.9, true)],
            vec![],
        )];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let query = QueryEmbeddingInput {
            query_text: "ring".to_string(),
            agent_role: "main".to_string(),
            runs_on: vec![],
            session_context_hint: None,
        };
        let hits = svc.retrieve_proxy_hits(&query, 10).await.unwrap();
        assert_eq!(hits[0].manual_version, "2.0");
    }
}
