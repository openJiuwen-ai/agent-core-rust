/// Pipeline behaviour gear. Global switch controlling whether `handle.prompt`
/// triggers the pipeline and whether results are applied.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq)]
pub enum ToolleryMode {
    /// Fully disabled – no `toollery_decision` event, no extra latency.
    Disabled,
    /// Compute but do not apply: Phase 1 default; writes JSONL only.
    DryRun,
    /// Compute + gate (no ranking): prune `visible_skills`; tools remain unchanged.
    /// using the shortlist directly. Quick validation mode.
    GateTest,
    /// Compute and influence prompt rendering order without pruning (Phase 2).
    RankOnly,
    /// Compute + gate + apply: prune `visible_skills`; tools remain unchanged (Phase 3).
    HybridGateRank,
}

/// Scope over which a `ToolleryDecision` takes effect.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq)]
pub enum ToolleryScope {
    /// Re-computed every request; no caching.
    Request,
    /// Computed once at session start; most stable.
    Session,
    /// Default: baseline cached per session, shortlist re-computed per request.
    Hybrid,
}

/// Gating / ranking strategy consumed by Phase 3. Phase 1 records only.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq)]
pub enum ToolleryPolicy {
    /// Unmatched entities are stripped (hard gate).
    HardGate,
    /// Only reorder; never prune.
    SoftRank,
    /// Matched entities hard-gated, unmatched get soft-rank (default).
    HybridGateRank,
}

/// Normalisation method for `proxy_score`. Phase 1 has a single score path.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq)]
pub enum ScoreNormalizer {
    /// Per-request min-max to \[0, 1\] (default, most reproducible).
    MinMax,
    /// Z-score; more robust for skewed distributions but not comparable across requests.
    ZScore,
    /// Sigmoid; suppresses outliers at the cost of resolution.
    Sigmoid,
}

/// Fallback strategy when an internal pipeline step fails.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq)]
pub enum OnFailure {
    /// Degrade without failing the prompt, populate `fallback_reasons`, continue.
    /// Embedding/index retrieval failures fail open to the full model-visible
    /// allowed skill set instead of pruning to baseline-only.
    BaselineOnly,
    /// Propagate `Result::Err`; the handle decides whether to circuit-break (debug only).
    PropagateError,
}

/// Which embedding backend to use at runtime.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub enum EmbeddingBackendKind {
    /// Call a remote OpenAI-compatible `/embeddings` endpoint (default).
    Remote,
    /// Run a local ONNX sentence-transformer model.
    ///
    /// **Not implemented in v0.x of `plugins/jiuwen_core/toollery`.** The variant is
    /// retained for `taichu.json` / serde forward-compatibility, but
    /// `assemble_runtime` always constructs the [`Remote`] backend
    /// regardless of this field's value. Re-enable by reintroducing
    /// `toollery-onnx` + ort/ndarray/tokenizers behind a feature flag
    /// and adding a Kind dispatch inside `assemble_runtime`.
    OnnxLocal,
    /// Delegate embedding to a runtime-owned host provider.
    Host,
}

impl Default for EmbeddingBackendKind {
    fn default() -> Self {
        Self::Remote
    }
}

#[cfg(feature = "bundled-default-remote-endpoint")]
fn default_remote_embedding_base_url() -> String {
    "https://dashscope.aliyuncs.com/compatible-mode/v1".to_string()
}

#[cfg(not(feature = "bundled-default-remote-endpoint"))]
fn default_remote_embedding_base_url() -> String {
    String::new()
}

/// Embedding backend configuration. Covers both remote API and local ONNX;
/// only the fields relevant to `kind` are consumed at runtime.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EmbeddingConfig {
    /// Backend selection. Default `Remote`.
    pub kind: EmbeddingBackendKind,
    /// OpenAI-compatible base URL (used when `kind == Remote`).
    /// The backend appends `/embeddings` to this path.
    pub base_url: String,
    /// Model identifier sent in the request body (used when `kind == Remote`).
    pub model: String,
    /// Bearer token for the remote API. When `None` the request is sent
    /// without auth.
    pub api_key: Option<String>,
    /// Path to the ONNX model directory (used when `kind == OnnxLocal`).
    /// Must contain `model.onnx` and `tokenizer.json`.
    pub onnx_model_dir: Option<String>,
    /// Expected host provider identity (required when `kind == Host`).
    pub provider_id: Option<String>,
    /// Expected host model/backend identity (required when `kind == Host`).
    pub backend_id: Option<String>,
    /// Expected vector dimension (required and non-zero when `kind == Host`).
    pub dimension: Option<usize>,
    /// Maximum document texts sent in one Host request. Host defaults to 16.
    pub max_batch_size: Option<usize>,
}

impl Default for EmbeddingConfig {
    fn default() -> Self {
        Self {
            kind: EmbeddingBackendKind::default(),
            base_url: default_remote_embedding_base_url(),
            model: "text-embedding-v4".to_string(),
            api_key: None,
            onnx_model_dir: None,
            provider_id: None,
            backend_id: None,
            dimension: None,
            max_batch_size: None,
        }
    }
}

/// Unified container for all toollery runtime parameters.
/// Attached to `Toollery plugin config` and overridable at session level.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ToolleryConfig {
    /// Behaviour gear. Defaults to `GateTest`; set `Disabled` to turn off.
    pub mode: ToolleryMode,
    /// Decision caching scope. Phase 1 does not cache; `Hybrid` is a marker only.
    pub scope: ToolleryScope,
    /// Gate + rank strategy. Consumed by Phase 3 only.
    pub policy: ToolleryPolicy,
    /// Aggregation strategy and its default parameters.
    pub aggregation: crate::engine::types::AggregationStrategy,
    /// Normalisation method for `proxy_score`. Default `MinMax` (per-request).
    pub normalizer: ScoreNormalizer,
    /// Maximum distinct skills to keep after retrieval + aggregation. Default 30.
    /// The embedding index is scanned fully (brute-force), then grouped by
    /// skill; only the top `skill_top_k` skills (and their proxy hits) are
    /// retained for scoring and shortlisting.
    pub skill_top_k: usize,
    /// Minimum admission score; non-baseline entities with `final_score` below
    /// this floor are pruned. Default 0.1.
    pub proxy_score_floor: f32,
    /// Fallback strategy on internal pipeline failure. Default `BaselineOnly`.
    pub on_failure: OnFailure,
    /// Whether to persist the index to `<workspace>/.taichu/toollery/`. Default true.
    pub persist_index: bool,
    /// Embedding backend configuration (remote API or local ONNX).
    pub embedding: EmbeddingConfig,
    /// Tool names that are always preserved in the decision baseline regardless
    /// of retrieval scores. Hosts keep the complete active-tool surface, so this
    /// list affects ranking diagnostics rather than model tool visibility.
    /// `compute_baseline_set` intersects it with `FullAllowedSet.tools`.
    pub always_on_tools: Vec<String>,
    /// Skill metadata pinned ahead of conversation history in GateTest mode.
    /// Intersected with the session's visible catalog; does not consume recall top-k.
    #[serde(deserialize_with = "deserialize_always_on_skills")]
    pub always_on_skills: Vec<String>,
}

fn deserialize_always_on_skills<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let names = <Vec<String> as serde::Deserialize>::deserialize(deserializer)?;
    if names.iter().any(|name| name.is_empty() || name.trim() != name) {
        return Err(serde::de::Error::custom("always_on_skills requires non-empty logical names without surrounding whitespace"));
    }
    Ok(names)
}

impl Default for ToolleryConfig {
    fn default() -> Self {
        Self {
            mode: ToolleryMode::GateTest,
            scope: ToolleryScope::Hybrid,
            policy: ToolleryPolicy::HybridGateRank,
            aggregation: Default::default(),
            normalizer: ScoreNormalizer::MinMax,
            skill_top_k: 30,
            proxy_score_floor: 0.1,
            on_failure: OnFailure::BaselineOnly,
            persist_index: true,
            embedding: EmbeddingConfig::default(),
            always_on_tools: vec!["SkillLoad".into(), "web_search".into()],
            always_on_skills: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_parse_always_on_skills_without_a_feature_flag() {
        let config: ToolleryConfig = serde_json::from_value(serde_json::json!({
            "always_on_skills": ["calendar", "mail"]
        })).unwrap();
        assert_eq!(serde_json::to_value(config).unwrap()["always_on_skills"],
            serde_json::json!(["calendar", "mail"]));
        assert_eq!(serde_json::to_value(ToolleryConfig::default()).unwrap()["always_on_skills"],
            serde_json::json!([]));
        for invalid in [serde_json::json!(null), serde_json::json!("calendar"),
            serde_json::json!([1]), serde_json::json!([""]), serde_json::json!([" mail "])] {
            assert!(serde_json::from_value::<ToolleryConfig>(serde_json::json!({
                "always_on_skills": invalid
            })).is_err());
        }
    }

    #[test]
    fn should_default_to_gate_test_mode() {
        let config = ToolleryConfig::default();
        assert_eq!(config.mode, ToolleryMode::GateTest);
    }

    #[test]
    fn should_include_skill_load_and_web_search_in_always_on() {
        let config = ToolleryConfig::default();
        assert!(config.always_on_tools.contains(&"SkillLoad".to_string()));
        assert!(config.always_on_tools.contains(&"web_search".to_string()));
    }

    #[test]
    fn should_default_embedding_to_remote() {
        let config = ToolleryConfig::default();
        assert_eq!(config.embedding.kind, EmbeddingBackendKind::Remote);
    }

    #[cfg(not(feature = "bundled-default-remote-endpoint"))]
    #[test]
    fn should_omit_bundled_remote_endpoint_when_feature_is_disabled() {
        let config = ToolleryConfig::default();
        assert!(config.embedding.base_url.is_empty());
    }

    #[cfg(feature = "bundled-default-remote-endpoint")]
    #[test]
    fn should_preserve_bundled_remote_endpoint_when_feature_is_enabled() {
        let config = ToolleryConfig::default();
        assert_eq!(
            config.embedding.base_url,
            "https://dashscope.aliyuncs.com/compatible-mode/v1"
        );
    }

    #[test]
    fn should_deserialize_explicit_host_embedding_identity() {
        let config: ToolleryConfig = serde_json::from_value(serde_json::json!({
            "embedding": {
                "kind": "Host",
                "provider_id": "huawei-label-analyzer",
                "backend_id": "doc-embedding-v1",
                "dimension": 2,
                "max_batch_size": 64
            }
        }))
        .expect("host embedding config");

        assert_eq!(config.embedding.kind, EmbeddingBackendKind::Host);
        assert_eq!(
            config.embedding.provider_id.as_deref(),
            Some("huawei-label-analyzer")
        );
        assert_eq!(
            config.embedding.backend_id.as_deref(),
            Some("doc-embedding-v1")
        );
        assert_eq!(config.embedding.dimension, Some(2));
        assert_eq!(config.embedding.max_batch_size, Some(64));
        let serialized = serde_json::to_value(config).expect("serialize host embedding config");
        assert_eq!(serialized["embedding"]["dimension"], 2);
        assert_eq!(serialized["embedding"]["max_batch_size"], 64);
    }

    #[test]
    fn should_use_minmax_normalizer_by_default() {
        let config = ToolleryConfig::default();
        assert_eq!(config.normalizer, ScoreNormalizer::MinMax);
    }

    #[test]
    fn should_default_retrieval_limits_for_broad_skill_recall() {
        let config = ToolleryConfig::default();
        assert_eq!(config.skill_top_k, 30);
        assert!((config.proxy_score_floor - 0.1).abs() < f32::EPSILON);
    }

    #[test]
    fn should_default_on_failure_to_baseline_only() {
        let config = ToolleryConfig::default();
        assert_eq!(config.on_failure, OnFailure::BaselineOnly);
    }
}
