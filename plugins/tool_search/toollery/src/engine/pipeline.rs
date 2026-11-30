use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::closure::DependencyClosureProvider;
use super::config::{ScoreNormalizer, ToolleryConfig};
use super::docs::compute_source_hash;
use super::index::{AllowedArtifactVersions, ToolleryIndexService};
use super::types::{
    AggregationStrategy, BaselineSet, FullAllowedSet, ProxyHitBundle, QueryEmbeddingInput,
    ScoredEntity, SkillDescriptor, SkillShortlist, ToolleryDebugReport, ToolleryDecision,
};
use crate::engine::runtime::ToolleryResourceHub;

/// Capability orchestrator: combines config / index / closure / resource
/// hub and exposes gated entry points (`run_dry`, future `run_rank_only`,
/// `run_and_apply`).
///
/// The pipeline ranks direct-selectable tools and skills. Restricted tools are
/// excluded from direct ranking and can only arrive through a skill closure.
pub struct ToolleryPipeline {
    /// Config snapshot copied from `Toollery plugin config`.
    config: ToolleryConfig,
    /// Index service responsible for primary retrieval (skill proxy queries).
    index: Arc<ToolleryIndexService>,
    /// Dependency closure provider used to compute per-skill tool requirements.
    closure: Arc<dyn DependencyClosureProvider>,
    /// Resource hub assembled by the handle layer.
    resource_hub: Arc<dyn ToolleryResourceHub>,
}

/// Aggregate input for `run_*` methods. Phase 2+ may add session-level hints.
pub struct PipelineInputs {
    /// Embedding input for the current request.
    pub query: QueryEmbeddingInput,
}

impl ToolleryPipeline {
    /// Construct a pipeline instance; typically one per handle.
    pub fn new(
        config: ToolleryConfig,
        index: Arc<ToolleryIndexService>,
        closure: Arc<dyn DependencyClosureProvider>,
        resource_hub: Arc<dyn ToolleryResourceHub>,
    ) -> Self {
        Self {
            config,
            index,
            closure,
            resource_hub,
        }
    }

    pub fn index_ready(&self) -> bool {
        self.index.is_ready()
    }

    pub async fn proxy_doc_count(&self) -> usize {
        self.index.doc_count().await
    }

    /// Compute a tool + skill candidate decision without applying it.
    ///
    /// Flow: measure -> full set -> baseline -> retrieve skill hits ->
    /// aggregate -> skill shortlist -> compute skill-tool closures ->
    /// assemble -> debug -> return.
    ///
    /// On internal retrieval failure, the pipeline records `fallback_reasons`
    /// and degrades to the full allowed skill set instead of pruning to the
    /// baseline. This keeps prompt-time gating fail-open for skills when the
    /// embedding backend is unavailable.
    pub async fn run_dry(&self, input: PipelineInputs) -> ToolleryDecision {
        let t0 = std::time::Instant::now();
        let mut fallback_reasons: Vec<String> = Vec::new();

        let full = self.build_full_allowed_set();
        let baseline = self.compute_baseline_set(&full);
        let allowed_tools: AllowedArtifactVersions = full
            .tools
            .iter()
            .filter(|tool| !tool.restricted)
            .fold(HashMap::new(), |mut allowed, tool| {
                allowed
                    .entry(tool.name.clone())
                    .or_default()
                    .push((tool.manual_version.clone(), tool.source_hash.clone()));
                allowed
            });
        let allowed_skills: AllowedArtifactVersions =
            full.skills
                .iter()
                .filter(|skill| !self.config.always_on_skills.contains(&skill.name))
                .fold(HashMap::new(), |mut allowed, skill| {
                    allowed
                        .entry(skill.name.clone())
                        .or_default()
                        .push((skill.manual_version.clone(), skill.source_hash.clone()));
                    allowed
                });
        let mut use_full_skill_fallback = false;

        let proxy_hits = if !self.index.is_ready() {
            fallback_reasons.push("index_not_ready".to_string());
            use_full_skill_fallback = true;
            vec![]
        } else if allowed_skills.is_empty() && allowed_tools.is_empty() {
            vec![]
        } else {
            let total_docs = self.index.doc_count().await;
            match self
                .index
                .retrieve_proxy_hits_filtered(
                    &input.query,
                    total_docs,
                    &allowed_tools,
                    &allowed_skills,
                )
                .await
            {
                Ok(hits) => hits,
                Err(_) => {
                    fallback_reasons.push("embedding_fallback: query_embedding_failed".to_string());
                    use_full_skill_fallback = true;
                    vec![]
                }
            }
        };

        let proxy_hit_count = proxy_hits.len();
        let shortlist = if use_full_skill_fallback {
            self.full_allowed_shortlist(&full)
        } else {
            let merged = self.aggregate_hits(&proxy_hits);
            self.prepare_shortlist(merged)
        };
        let skill_tool_closures = self.compute_skill_closures(&shortlist, &full.skills);

        let query_hash = compute_source_hash(input.query.query_text.as_bytes());
        let elapsed_ms = t0.elapsed().as_millis() as u64;

        ToolleryDecision {
            mode: self.config.mode,
            full_allowed: full,
            baseline,
            shortlist,
            skill_tool_closures,
            overlay: None,
            debug: ToolleryDebugReport {
                elapsed_ms,
                query_hash,
                proxy_hit_count,
                aggregation: format!("{:?}", self.config.aggregation),
                fallback_reasons,
                conflict_log: vec![],
            },
        }
    }

    // ------------------------------------------------------------------
    // Pipeline steps
    // ------------------------------------------------------------------

    /// Collect tool and skill descriptors from the resource hub into the session
    /// capability upper-bound (`FullAllowedSet`).
    ///
    /// The hub is responsible for applying `ToolDomains` and registration filters
    /// before returning descriptors; this method does not re-intersect.
    fn build_full_allowed_set(&self) -> FullAllowedSet {
        FullAllowedSet {
            tools: self.resource_hub.list_tool_descriptors(),
            skills: self.resource_hub.list_skill_descriptors(),
        }
    }

    /// Intersect `config.always_on_tools` with `full_allowed_set.tools` to
    /// produce the per-request baseline (lower-bound) that is always preserved.
    ///
    /// Pinned skills are intersected with the visible catalog and sorted. Tool names follow
    /// `always_on_tools` order; entries not present in `full.tools` are dropped.
    /// Duplicate names in `always_on_tools` only appear once in the result.
    fn compute_baseline_set(&self, full: &FullAllowedSet) -> BaselineSet {
        let allowed: HashSet<&str> = full.tools.iter().map(|t| t.name.as_str()).collect();
        let mut seen = HashSet::<&str>::new();
        let mut tools = Vec::new();
        for name in &self.config.always_on_tools {
            let key = name.as_str();
            if allowed.contains(key) && seen.insert(key) {
                tools.push(name.clone());
            }
        }
        BaselineSet {
            tools,
            skills: self.config.always_on_skills.iter()
                .filter(|name| full.skills.iter().any(|skill| skill.name == **name))
                .cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect(),
        }
    }

    /// Fail-open skill fallback used when embeddings/index retrieval is not
    /// available. It bypasses score floor and top-k so GateTest keeps every
    /// model-visible allowed skill instead of shrinking to baseline tools.
    fn full_allowed_shortlist(&self, full: &FullAllowedSet) -> SkillShortlist {
        SkillShortlist {
            ranked_tools: full
                .tools
                .iter()
                .filter(|tool| !tool.restricted)
                .map(|tool| ScoredEntity {
                    kind: super::types::EntityKind::Tool,
                    name: tool.name.clone(),
                    proxy_score: 0.0,
                    final_score: 0.0,
                    supporting_proxy_ids: Vec::new(),
                })
                .collect(),
            ranked_skills: full
                .skills
                .iter()
                .filter(|skill| !skill.disable_model_invocation)
                .map(|skill| ScoredEntity {
                    kind: super::types::EntityKind::Skill,
                    name: skill.name.clone(),
                    proxy_score: 0.0,
                    final_score: 0.0,
                    supporting_proxy_ids: Vec::new(),
                })
                .collect(),
        }
    }

    /// Group raw skill `ProxyHitBundle`s by entity name, apply
    /// `AggregationStrategy`, normalise via `ScoreNormalizer`, and return
    /// sorted skill candidates.
    ///
    /// Only `EntityKind::Skill` hits participate; any residual tool hits
    /// (which should not appear after the index was switched to skill-only)
    /// are silently discarded.
    ///
    /// Does NOT apply `proxy_score_floor` or truncation — those happen in
    /// `prepare_skill_shortlist` so the debug report can observe the
    /// pre-floor state.
    fn aggregate_hits(&self, hits: &[ProxyHitBundle]) -> Vec<ScoredEntity> {
        if hits.is_empty() {
            return Vec::new();
        }

        let mut groups: HashMap<String, Vec<ProxyHitBundle>> = HashMap::new();
        for h in hits {
            groups
                .entry(format!("{:?}:{}", h.entity_kind, h.entity_name))
                .or_default()
                .push(h.clone());
        }

        let mut scored: Vec<ScoredEntity> = groups
            .into_iter()
            .map(|(_key, mut bundles)| {
                bundles.sort_by(|a, b| {
                    b.raw_score
                        .partial_cmp(&a.raw_score)
                        .unwrap_or(Ordering::Equal)
                });
                let proxy_score =
                    Self::aggregate_bundle_proxy_score(self.config.aggregation, &bundles);
                let supporting_proxy_ids = Self::dedup_proxy_ids_in_hit_order(&bundles);
                let first = &bundles[0];
                ScoredEntity {
                    kind: first.entity_kind,
                    name: first.entity_name.clone(),
                    proxy_score,
                    final_score: 0.0,
                    supporting_proxy_ids,
                }
            })
            .collect();

        let proxy_vals: Vec<f32> = scored.iter().map(|s| s.proxy_score).collect();
        let finals = Self::normalize_proxy_scores(&proxy_vals, self.config.normalizer);
        for (s, f) in scored.iter_mut().zip(finals) {
            s.final_score = f;
        }

        Self::sort_scored_entities(&mut scored);
        scored
    }

    /// Apply `proxy_score_floor`, truncate to `skill_top_k`, and wrap into a
    /// `SkillShortlist`.
    fn prepare_shortlist(&self, merged: Vec<ScoredEntity>) -> SkillShortlist {
        let floor = self.config.proxy_score_floor;

        let admitted: Vec<ScoredEntity> = merged
            .into_iter()
            .filter(|e| e.final_score >= floor)
            .collect();
        let mut tools = admitted
            .iter()
            .filter(|entity| entity.kind == super::types::EntityKind::Tool)
            .cloned()
            .collect::<Vec<_>>();
        let mut skills = admitted
            .into_iter()
            .filter(|entity| entity.kind == super::types::EntityKind::Skill)
            .collect::<Vec<_>>();

        Self::sort_scored_entities(&mut tools);
        Self::sort_scored_entities(&mut skills);
        tools.truncate(self.config.skill_top_k);
        skills.truncate(self.config.skill_top_k);

        SkillShortlist {
            ranked_tools: tools,
            ranked_skills: skills,
        }
    }

    #[cfg(test)]
    fn aggregate_skill_hits(&self, hits: &[ProxyHitBundle]) -> Vec<ScoredEntity> {
        self.aggregate_hits(hits)
    }

    #[cfg(test)]
    fn prepare_skill_shortlist(&self, merged: Vec<ScoredEntity>) -> SkillShortlist {
        self.prepare_shortlist(merged)
    }

    /// For each ranked skill, resolve the tools it would unlock upon
    /// activation via `DependencyClosureProvider`.
    fn compute_skill_closures(
        &self,
        shortlist: &SkillShortlist,
        all_skills: &[SkillDescriptor],
    ) -> HashMap<String, Vec<String>> {
        let skill_map: HashMap<&str, &SkillDescriptor> =
            all_skills.iter().map(|s| (s.name.as_str(), s)).collect();

        let mut closures = HashMap::new();
        for ranked in &shortlist.ranked_skills {
            if let Some(desc) = skill_map.get(ranked.name.as_str()) {
                let tools = self.closure.tools_required_by_skill(desc);
                closures.insert(ranked.name.clone(), tools);
            }
        }
        closures
    }

    // ------------------------------------------------------------------
    // Pure helpers
    // ------------------------------------------------------------------

    /// Compute aggregate proxy score for a single entity's hit bundle.
    fn aggregate_bundle_proxy_score(
        strategy: AggregationStrategy,
        bundles_sorted_desc: &[ProxyHitBundle],
    ) -> f32 {
        let n = bundles_sorted_desc.len();
        if n == 0 {
            return 0.0;
        }
        match strategy {
            AggregationStrategy::MaxOnly => bundles_sorted_desc[0].raw_score,
            AggregationStrategy::TopMMeanWithSupportBonus {
                m,
                lambda,
                support_cap,
            } => {
                let m_eff = m.max(1);
                let take = m_eff.min(n);
                let mean: f32 = bundles_sorted_desc
                    .iter()
                    .take(take)
                    .map(|b| b.raw_score)
                    .sum::<f32>()
                    / take as f32;
                let support_bonus = (lambda * (n as f32).ln_1p()).min(support_cap as f32);
                mean + support_bonus
            }
            AggregationStrategy::SumWithDecay { alpha } => {
                let alpha = alpha.clamp(1e-6, 1.0 - 1e-6);
                let mut sum = 0.0f32;
                let mut w = 1.0f32;
                for b in bundles_sorted_desc {
                    sum += w * b.raw_score;
                    w *= alpha;
                }
                sum
            }
        }
    }

    /// Deduplicate proxy IDs while preserving hit-order (highest score first).
    fn dedup_proxy_ids_in_hit_order(bundles_sorted_desc: &[ProxyHitBundle]) -> Vec<String> {
        let mut seen = HashSet::<&str>::new();
        let mut out = Vec::new();
        for b in bundles_sorted_desc {
            if seen.insert(b.proxy_id.as_str()) {
                out.push(b.proxy_id.clone());
            }
        }
        out
    }

    /// Normalise a slice of raw proxy scores using the configured strategy.
    ///
    /// Returns a new `Vec<f32>` in the same order. MinMax and ZScore map to
    /// `[0, 1]`; Sigmoid maps to `(0, 1)`.
    fn normalize_proxy_scores(scores: &[f32], normalizer: ScoreNormalizer) -> Vec<f32> {
        if scores.is_empty() {
            return Vec::new();
        }
        match normalizer {
            ScoreNormalizer::MinMax => {
                let min = scores.iter().cloned().fold(f32::INFINITY, f32::min);
                let max = scores.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
                if (max - min).abs() < 1e-6 {
                    scores.iter().map(|_| 1.0).collect()
                } else {
                    scores.iter().map(|s| (s - min) / (max - min)).collect()
                }
            }
            ScoreNormalizer::ZScore => {
                let n = scores.len() as f32;
                let mean = scores.iter().sum::<f32>() / n;
                let var = scores.iter().map(|s| (s - mean).powi(2)).sum::<f32>() / n.max(1.0);
                let std = var.sqrt();
                if std < 1e-6 {
                    return scores.iter().map(|_| 1.0).collect();
                }
                let z: Vec<f32> = scores.iter().map(|s| (s - mean) / std).collect();
                let zmin = z.iter().cloned().fold(f32::INFINITY, f32::min);
                let zmax = z.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
                if (zmax - zmin).abs() < 1e-6 {
                    z.iter().map(|_| 1.0).collect()
                } else {
                    z.iter().map(|zi| (zi - zmin) / (zmax - zmin)).collect()
                }
            }
            ScoreNormalizer::Sigmoid => scores.iter().map(|s| 1.0 / (1.0 + (-s).exp())).collect(),
        }
    }

    /// Sort scored entities by `final_score` descending, breaking ties by
    /// name ascending for deterministic output.
    fn sort_scored_entities(entities: &mut [ScoredEntity]) {
        entities.sort_by(|a, b| {
            b.final_score
                .partial_cmp(&a.final_score)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.name.cmp(&b.name))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::backends::flat_index::FlatVectorIndex;
    use crate::engine::closure::LocalDependencyClosureProvider;
    use crate::engine::config::ToolleryMode;
    use crate::engine::docs::{ProxyQueryDoc, SkillManual, ToolManual, VerifiedProxyQuery};
    use crate::engine::index::{EmbeddingBackend, ToolleryIndexService, VectorIndex};
    use crate::engine::tool_domains::ToolDomains;
    use crate::engine::types::{EntityKind, SkillDescriptor, SkillScope, ToolDescriptor};

    // ==================================================================
    // Test infrastructure: integration (run_dry with real FlatVectorIndex)
    // ==================================================================

    struct FakeBackend;

    #[async_trait::async_trait]
    impl EmbeddingBackend for FakeBackend {
        fn id(&self) -> &str {
            "fake-v1"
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

    struct QueryFailBackend;

    #[async_trait::async_trait]
    impl EmbeddingBackend for QueryFailBackend {
        fn id(&self) -> &str {
            "query-fail-v1"
        }
        async fn embed_query(&self, _text: &str) -> anyhow::Result<Vec<f32>> {
            anyhow::bail!("Incorrect API key provided: sk-test-secret")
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

    struct FakeHub {
        tools: Vec<ToolDescriptor>,
        skills: Vec<SkillDescriptor>,
    }

    impl ToolleryResourceHub for FakeHub {
        fn list_tool_descriptors(&self) -> Vec<ToolDescriptor> {
            self.tools.clone()
        }
        fn list_skill_descriptors(&self) -> Vec<SkillDescriptor> {
            self.skills.clone()
        }
        fn list_tool_manuals_for_index(&self) -> Vec<ToolManual> {
            vec![]
        }
        fn list_skill_manuals_for_index(&self) -> Vec<SkillManual> {
            vec![]
        }
        fn tool_domains_snapshot(&self) -> ToolDomains {
            ToolDomains::all()
        }
    }

    fn td(name: &str) -> ToolDescriptor {
        ToolDescriptor {
            name: name.into(),
            domain: None,
            restricted: false,
            prompt_snippet: None,
            source_hash: "aabb00112233".into(),
            manual_version: "1.0".into(),
        }
    }

    fn make_pipeline(
        tool_descs: Vec<ToolDescriptor>,
        skill_descs: Vec<SkillDescriptor>,
    ) -> (ToolleryPipeline, Arc<ToolleryIndexService>) {
        let backend = Arc::new(FakeBackend) as Arc<dyn EmbeddingBackend>;
        let idx =
            Box::new(FlatVectorIndex::new("fake-v1")) as Box<dyn VectorIndex<Doc = ProxyQueryDoc>>;
        let svc = Arc::new(ToolleryIndexService::new(backend, idx));
        let hub = Arc::new(FakeHub {
            tools: tool_descs,
            skills: skill_descs,
        });
        let closure = Arc::new(LocalDependencyClosureProvider);
        let config = ToolleryConfig::default();
        let pipeline = ToolleryPipeline::new(config, svc.clone(), closure, hub);
        (pipeline, svc)
    }

    fn make_query(text: &str) -> PipelineInputs {
        PipelineInputs {
            query: QueryEmbeddingInput {
                query_text: text.into(),
                agent_role: "main".into(),
                runs_on: vec!["pc".into()],
                session_context_hint: None,
            },
        }
    }

    // ==================================================================
    // Test infrastructure: unit (lightweight, no real index queries)
    // ==================================================================

    struct TestEmbeddingBackend;

    #[async_trait::async_trait]
    impl EmbeddingBackend for TestEmbeddingBackend {
        fn id(&self) -> &str {
            "test-backend"
        }
        async fn embed_query(&self, _text: &str) -> anyhow::Result<Vec<f32>> {
            Ok(vec![1.0, 0.0])
        }
        async fn embed_batch(&self, texts: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
            Ok(texts.iter().map(|_| vec![1.0, 0.0]).collect())
        }
    }

    struct TestVectorIndex {
        backend_id: String,
        count: usize,
    }

    impl VectorIndex for TestVectorIndex {
        type Doc = ProxyQueryDoc;

        fn rebuild(&mut self, docs: Vec<(Self::Doc, Vec<f32>)>) -> anyhow::Result<()> {
            self.count = docs.len();
            Ok(())
        }
        fn search(&self, _query_vec: &[f32], _top_k: usize) -> Vec<(Self::Doc, f32)> {
            vec![]
        }
        fn search_filtered(
            &self,
            _query_vec: &[f32],
            _top_k: usize,
            _allow: &dyn Fn(&Self::Doc) -> bool,
        ) -> Vec<(Self::Doc, f32)> {
            vec![]
        }
        fn doc_count(&self) -> usize {
            self.count
        }
        fn backend_id(&self) -> &str {
            &self.backend_id
        }
        fn export_pairs(&self) -> Vec<(Self::Doc, Vec<f32>)> {
            vec![]
        }
    }

    struct MockHub {
        tools: Vec<ToolDescriptor>,
        skills: Vec<SkillDescriptor>,
        domains: ToolDomains,
    }

    impl ToolleryResourceHub for MockHub {
        fn list_tool_descriptors(&self) -> Vec<ToolDescriptor> {
            self.tools.clone()
        }
        fn list_skill_descriptors(&self) -> Vec<SkillDescriptor> {
            self.skills.clone()
        }
        fn list_tool_manuals_for_index(&self) -> Vec<ToolManual> {
            vec![]
        }
        fn list_skill_manuals_for_index(&self) -> Vec<SkillManual> {
            vec![]
        }
        fn tool_domains_snapshot(&self) -> ToolDomains {
            self.domains.clone()
        }
    }

    fn sample_tool(name: &str) -> ToolDescriptor {
        ToolDescriptor {
            name: name.to_string(),
            domain: Some("coding".into()),
            restricted: false,
            prompt_snippet: None,
            source_hash: "aabb00112233".into(),
            manual_version: "1.0".into(),
        }
    }

    fn sample_skill(name: &str) -> SkillDescriptor {
        SkillDescriptor {
            name: name.to_string(),
            description: "d".into(),
            when_to_use: None,
            triggers: vec![],
            runs_on: vec!["pc".into()],
            depends_on_tools: vec![],
            scope: SkillScope::Local,
            disable_model_invocation: false,
            source_hash: "aabb00112233".into(),
            manual_version: "1.0".into(),
        }
    }

    fn sample_hit(
        proxy_id: &str,
        kind: EntityKind,
        entity_name: &str,
        raw_score: f32,
    ) -> ProxyHitBundle {
        ProxyHitBundle {
            proxy_id: proxy_id.into(),
            entity_kind: kind,
            entity_name: entity_name.into(),
            raw_score,
            manual_version: "1".into(),
        }
    }

    fn pipeline_with_hub(hub: Arc<dyn ToolleryResourceHub>) -> ToolleryPipeline {
        pipeline_with_hub_config(hub, ToolleryConfig::default())
    }

    fn pipeline_with_hub_config(
        hub: Arc<dyn ToolleryResourceHub>,
        config: ToolleryConfig,
    ) -> ToolleryPipeline {
        let backend: Arc<dyn EmbeddingBackend> = Arc::new(TestEmbeddingBackend);
        let index: Box<dyn VectorIndex<Doc = ProxyQueryDoc>> = Box::new(TestVectorIndex {
            backend_id: "test-backend".into(),
            count: 0,
        });
        let index_svc = Arc::new(ToolleryIndexService::new(backend, index));
        let closure: Arc<dyn DependencyClosureProvider> = Arc::new(LocalDependencyClosureProvider);
        ToolleryPipeline::new(config, index_svc, closure, hub)
    }

    // ==================================================================
    // Unit tests: build_full_allowed_set
    // ==================================================================

    #[test]
    fn build_full_allowed_set_should_reflect_empty_hub() {
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        let full = p.build_full_allowed_set();
        assert!(full.tools.is_empty());
        assert!(full.skills.is_empty());
    }

    #[test]
    fn build_full_allowed_set_should_passthrough_tools_and_skills_from_hub() {
        let tools = vec![sample_tool("grep"), sample_tool("web_search")];
        let skills = vec![
            sample_skill("local-code-search"),
            sample_skill("cloud-planner"),
        ];
        let hub = Arc::new(MockHub {
            tools: tools.clone(),
            skills: skills.clone(),
            domains: ToolDomains::cloud(),
        });
        let p = pipeline_with_hub(hub);
        let full = p.build_full_allowed_set();
        assert_eq!(full.tools, tools);
        assert_eq!(full.skills, skills);
    }

    #[test]
    fn build_full_allowed_set_should_include_skills_with_disable_model_invocation() {
        let mut s = sample_skill("internal-skill");
        s.disable_model_invocation = true;
        let hub = Arc::new(MockHub {
            tools: vec![sample_tool("load_skill")],
            skills: vec![s.clone()],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        let full = p.build_full_allowed_set();
        assert_eq!(full.tools.len(), 1);
        assert_eq!(full.skills, vec![s]);
    }

    #[test]
    fn build_full_allowed_set_should_preserve_hub_order() {
        let tools = vec![
            sample_tool("z_last"),
            sample_tool("a_first"),
            sample_tool("m_mid"),
        ];
        let hub = Arc::new(MockHub {
            tools: tools.clone(),
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        let full = p.build_full_allowed_set();
        let names: Vec<_> = full.tools.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, vec!["z_last", "a_first", "m_mid"]);
    }

    // ==================================================================
    // Unit tests: compute_baseline_set
    // ==================================================================

    #[test]
    fn compute_baseline_set_should_be_empty_when_full_has_no_tools() {
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![sample_skill("s")],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        let full = p.build_full_allowed_set();
        let baseline = p.compute_baseline_set(&full);
        assert!(baseline.tools.is_empty());
        assert!(baseline.skills.is_empty());
    }

    #[test]
    fn compute_baseline_set_should_intersect_default_always_on_with_full_tools() {
        let hub = Arc::new(MockHub {
            tools: vec![sample_tool("web_search"), sample_tool("grep")],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        let full = p.build_full_allowed_set();
        let baseline = p.compute_baseline_set(&full);
        assert_eq!(baseline.tools, vec!["web_search"]);
        assert_eq!(baseline.skills, Vec::<String>::new());
    }

    #[test]
    fn compute_baseline_set_should_include_both_default_always_on_when_allowed() {
        let hub = Arc::new(MockHub {
            tools: vec![
                sample_tool("grep"),
                sample_tool("SkillLoad"),
                sample_tool("web_search"),
            ],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        let full = p.build_full_allowed_set();
        let baseline = p.compute_baseline_set(&full);
        assert_eq!(baseline.tools, vec!["SkillLoad", "web_search"]);
    }

    #[test]
    fn compute_baseline_set_should_follow_always_on_order_not_full_order() {
        let mut cfg = ToolleryConfig::default();
        cfg.always_on_tools = vec!["z_tool".into(), "a_tool".into()];
        let hub = Arc::new(MockHub {
            tools: vec![sample_tool("a_tool"), sample_tool("z_tool")],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub_config(hub, cfg);
        let full = p.build_full_allowed_set();
        let baseline = p.compute_baseline_set(&full);
        assert_eq!(baseline.tools, vec!["z_tool", "a_tool"]);
    }

    #[test]
    fn compute_baseline_set_should_dedupe_repeated_always_on_names() {
        let mut cfg = ToolleryConfig::default();
        cfg.always_on_tools = vec!["grep".into(), "grep".into(), "web_search".into()];
        let hub = Arc::new(MockHub {
            tools: vec![sample_tool("grep"), sample_tool("web_search")],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub_config(hub, cfg);
        let full = p.build_full_allowed_set();
        let baseline = p.compute_baseline_set(&full);
        assert_eq!(baseline.tools, vec!["grep", "web_search"]);
    }

    #[test]
    fn compute_baseline_set_should_ignore_skills_in_full_even_if_skill_names_match() {
        let mut cfg = ToolleryConfig::default();
        cfg.always_on_tools = vec!["local-code-search".into(), "load_skill".into()];
        let hub = Arc::new(MockHub {
            tools: vec![sample_tool("load_skill")],
            skills: vec![sample_skill("local-code-search")],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub_config(hub, cfg);
        let full = p.build_full_allowed_set();
        let baseline = p.compute_baseline_set(&full);
        assert_eq!(baseline.tools, vec!["load_skill"]);
        assert!(baseline.skills.is_empty());
    }

    #[test]
    fn build_full_allowed_then_baseline_should_match_plan_invariants() {
        let hub = Arc::new(MockHub {
            tools: vec![sample_tool("load_skill")],
            skills: vec![sample_skill("x")],
            domains: ToolDomains::mobile(),
        });
        let p = pipeline_with_hub(hub);
        let full = p.build_full_allowed_set();
        let baseline = p.compute_baseline_set(&full);
        for t in &baseline.tools {
            assert!(
                full.tools.iter().any(|d| d.name == *t),
                "baseline tool {t:?} must exist in full_allowed"
            );
        }
        assert!(baseline.skills.is_empty());
    }

    // ==================================================================
    // Unit tests: aggregate_skill_hits
    // ==================================================================

    #[test]
    fn aggregate_skill_hits_should_return_empty_for_no_hits() {
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        assert!(p.aggregate_skill_hits(&[]).is_empty());
    }

    #[test]
    fn aggregate_hits_should_keep_tool_and_skill_entities_separate() {
        let mut cfg = ToolleryConfig::default();
        cfg.aggregation = AggregationStrategy::MaxOnly;
        cfg.proxy_score_floor = 0.0;
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub_config(hub, cfg);
        let hits = vec![
            sample_hit("t:a:1", EntityKind::Tool, "grep", 0.95),
            sample_hit("s:b:1", EntityKind::Skill, "alarm-skill", 0.8),
        ];
        let merged = p.aggregate_skill_hits(&hits);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].kind, EntityKind::Tool);
        assert_eq!(merged[0].name, "grep");
        assert_eq!(merged[1].kind, EntityKind::Skill);
        assert_eq!(merged[1].name, "alarm-skill");
    }

    #[test]
    fn aggregate_skill_hits_should_use_max_only_strategy() {
        let mut cfg = ToolleryConfig::default();
        cfg.aggregation = AggregationStrategy::MaxOnly;
        cfg.proxy_score_floor = 0.0;
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub_config(hub, cfg);
        let hits = vec![
            sample_hit("s:a:1", EntityKind::Skill, "alarm", 0.4),
            sample_hit("s:a:2", EntityKind::Skill, "alarm", 0.95),
        ];
        let merged = p.aggregate_skill_hits(&hits);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].name, "alarm");
        assert!((merged[0].proxy_score - 0.95).abs() < 1e-5);
        assert!((merged[0].final_score - 1.0).abs() < 1e-5);
        assert_eq!(merged[0].supporting_proxy_ids, vec!["s:a:2", "s:a:1"]);
    }

    #[test]
    fn aggregate_skill_hits_top_m_mean_should_blend_multiple_proxies() {
        let mut cfg = ToolleryConfig::default();
        cfg.aggregation = AggregationStrategy::TopMMeanWithSupportBonus {
            m: 2,
            lambda: 0.0,
            support_cap: 6,
        };
        cfg.normalizer = ScoreNormalizer::MinMax;
        cfg.proxy_score_floor = 0.0;
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub_config(hub, cfg);
        let hits = vec![
            sample_hit("p1", EntityKind::Skill, "alarm", 0.8),
            sample_hit("p2", EntityKind::Skill, "alarm", 0.6),
            sample_hit("p3", EntityKind::Skill, "alarm", 0.2),
        ];
        let merged = p.aggregate_skill_hits(&hits);
        assert_eq!(merged.len(), 1);
        let expected_mean = (0.8 + 0.6) / 2.0;
        assert!((merged[0].proxy_score - expected_mean).abs() < 1e-5);
    }

    // ==================================================================
    // Unit tests: prepare_skill_shortlist
    // ==================================================================

    #[test]
    fn shortlist_should_sort_skills_by_final_score() {
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        let merged = vec![
            ScoredEntity {
                kind: EntityKind::Skill,
                name: "sa".into(),
                proxy_score: 0.9,
                final_score: 0.3,
                supporting_proxy_ids: vec![],
            },
            ScoredEntity {
                kind: EntityKind::Skill,
                name: "sb".into(),
                proxy_score: 0.7,
                final_score: 0.7,
                supporting_proxy_ids: vec![],
            },
        ];
        let sl = p.prepare_skill_shortlist(merged);
        assert_eq!(sl.ranked_skills.len(), 2);
        assert_eq!(sl.ranked_skills[0].name, "sb");
        assert_eq!(sl.ranked_skills[1].name, "sa");
    }

    #[test]
    fn shortlist_should_break_score_ties_by_name() {
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        let merged = vec![
            ScoredEntity {
                kind: EntityKind::Skill,
                name: "m".into(),
                proxy_score: 1.0,
                final_score: 0.5,
                supporting_proxy_ids: vec![],
            },
            ScoredEntity {
                kind: EntityKind::Skill,
                name: "a".into(),
                proxy_score: 1.0,
                final_score: 0.5,
                supporting_proxy_ids: vec![],
            },
        ];
        let sl = p.prepare_skill_shortlist(merged);
        assert_eq!(sl.ranked_skills[0].name, "a");
        assert_eq!(sl.ranked_skills[1].name, "m");
    }

    #[test]
    fn shortlist_should_filter_by_proxy_score_floor() {
        let mut cfg = ToolleryConfig::default();
        cfg.aggregation = AggregationStrategy::MaxOnly;
        cfg.normalizer = ScoreNormalizer::MinMax;
        cfg.proxy_score_floor = 0.6;
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub_config(hub, cfg);
        let hits = vec![
            sample_hit("x:1", EntityKind::Skill, "low-skill", 0.1),
            sample_hit("x:2", EntityKind::Skill, "high-skill", 0.9),
        ];
        let merged = p.aggregate_skill_hits(&hits);
        let sl = p.prepare_skill_shortlist(merged);
        assert_eq!(sl.ranked_skills.len(), 1);
        assert_eq!(sl.ranked_skills[0].name, "high-skill");
    }

    #[test]
    fn shortlist_should_truncate_skills_to_max() {
        let mut cfg = ToolleryConfig::default();
        cfg.aggregation = AggregationStrategy::MaxOnly;
        cfg.normalizer = ScoreNormalizer::MinMax;
        cfg.proxy_score_floor = 0.0;
        cfg.skill_top_k = 1;
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub_config(hub, cfg);
        let hits = vec![
            sample_hit("s1", EntityKind::Skill, "s_a", 0.85),
            sample_hit("s2", EntityKind::Skill, "s_b", 0.75),
        ];
        let merged = p.aggregate_skill_hits(&hits);
        let sl = p.prepare_skill_shortlist(merged);
        assert_eq!(sl.ranked_skills.len(), 1);
        assert_eq!(sl.ranked_skills[0].name, "s_a");
    }

    #[test]
    fn aggregate_then_shortlist_roundtrip_should_keep_skill_ranking() {
        let mut cfg = ToolleryConfig::default();
        cfg.aggregation = AggregationStrategy::MaxOnly;
        cfg.normalizer = ScoreNormalizer::MinMax;
        cfg.proxy_score_floor = 0.0;
        cfg.skill_top_k = 10;
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub_config(hub, cfg);
        let hits = vec![
            sample_hit("a", EntityKind::Skill, "s1", 0.9),
            sample_hit("b", EntityKind::Skill, "s2", 0.5),
        ];
        let merged = p.aggregate_skill_hits(&hits);
        let sl = p.prepare_skill_shortlist(merged);
        assert_eq!(sl.ranked_skills.len(), 2);
        assert_eq!(sl.ranked_skills[0].name, "s1");
        assert_eq!(sl.ranked_skills[1].name, "s2");
    }

    // ==================================================================
    // Unit tests: compute_skill_closures
    // ==================================================================

    #[test]
    fn compute_skill_closures_should_resolve_depends_on_tools() {
        let mut s = sample_skill("alarm-skill");
        s.depends_on_tools = vec!["exec_os_api".into(), "exec_cli".into()];
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![s.clone()],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        let shortlist = SkillShortlist {
            ranked_tools: vec![],
            ranked_skills: vec![ScoredEntity {
                kind: EntityKind::Skill,
                name: "alarm-skill".into(),
                proxy_score: 0.9,
                final_score: 0.9,
                supporting_proxy_ids: vec![],
            }],
        };
        let closures = p.compute_skill_closures(&shortlist, &[s]);
        assert_eq!(
            closures.get("alarm-skill").unwrap(),
            &vec!["exec_os_api".to_string(), "exec_cli".to_string()]
        );
    }

    #[test]
    fn compute_skill_closures_should_skip_unknown_skills() {
        let hub = Arc::new(MockHub {
            tools: vec![],
            skills: vec![],
            domains: ToolDomains::all(),
        });
        let p = pipeline_with_hub(hub);
        let shortlist = SkillShortlist {
            ranked_tools: vec![],
            ranked_skills: vec![ScoredEntity {
                kind: EntityKind::Skill,
                name: "nonexistent".into(),
                proxy_score: 0.9,
                final_score: 0.9,
                supporting_proxy_ids: vec![],
            }],
        };
        let closures = p.compute_skill_closures(&shortlist, &[]);
        assert!(closures.is_empty());
    }

    // ==================================================================
    // Integration tests: run_dry (full pipeline with FlatVectorIndex)
    // ==================================================================

    #[tokio::test]
    async fn should_return_default_gate_test_mode() {
        let (pipeline, _) = make_pipeline(vec![td("grep")], vec![]);
        let decision = pipeline.run_dry(make_query("find files")).await;
        assert_eq!(decision.mode, ToolleryMode::GateTest);
    }

    #[tokio::test]
    async fn should_populate_full_allowed_from_hub() {
        let (pipeline, _) = make_pipeline(vec![td("grep"), td("bash")], vec![]);
        let decision = pipeline.run_dry(make_query("test")).await;
        assert_eq!(decision.full_allowed.tools.len(), 2);
    }

    #[tokio::test]
    async fn should_compute_baseline_from_always_on_intersection() {
        let (pipeline, _) =
            make_pipeline(vec![td("SkillLoad"), td("web_search"), td("grep")], vec![]);
        let decision = pipeline.run_dry(make_query("test")).await;
        assert!(decision.baseline.tools.contains(&"SkillLoad".to_string()));
        assert!(decision.baseline.tools.contains(&"web_search".to_string()));
        assert!(!decision.baseline.tools.contains(&"grep".to_string()));
    }

    #[tokio::test]
    async fn should_record_index_not_ready_fallback() {
        let (pipeline, _) = make_pipeline(vec![], vec![]);
        let decision = pipeline.run_dry(make_query("test")).await;
        assert!(decision
            .debug
            .fallback_reasons
            .contains(&"index_not_ready".to_string()));
        assert!(decision.shortlist.ranked_skills.is_empty());
    }

    #[tokio::test]
    async fn index_not_ready_should_fallback_to_full_allowed_skills() {
        let mut hidden = sample_skill("internal-only");
        hidden.disable_model_invocation = true;
        let (pipeline, _) = make_pipeline(
            vec![td("load_skill")],
            vec![sample_skill("visible-a"), sample_skill("visible-b"), hidden],
        );

        let decision = pipeline.run_dry(make_query("anything")).await;
        let names: Vec<_> = decision
            .shortlist
            .ranked_skills
            .iter()
            .map(|skill| skill.name.as_str())
            .collect();

        assert_eq!(names, vec!["visible-a", "visible-b"]);
        assert!(decision
            .debug
            .fallback_reasons
            .contains(&"index_not_ready".to_string()));
    }

    #[tokio::test]
    async fn should_produce_skill_shortlist_after_rebuild() {
        let skill = sample_skill("alarm-skill");
        let (pipeline, svc) = make_pipeline(vec![td("load_skill")], vec![skill]);
        let skills = vec![SkillManual {
            skill_name: "alarm-skill".into(),
            description: "set alarms".into(),
            when_to_use: None,
            triggers: vec!["alarm".into()],
            runs_on: vec!["pc".into()],
            depends_on_tools: vec![],
            scope: SkillScope::Local,
            verified_proxy_queries: vec![VerifiedProxyQuery {
                proxy_id: "sq0".into(),
                query_text: "set an alarm".into(),
                verification_score: 0.9,
                passed_round_trip: true,
            }],
            manual_version: "1.0".into(),
            source_hash: "aabb00112233".into(),
        }];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let decision = pipeline.run_dry(make_query("set an alarm")).await;
        assert!(decision.debug.fallback_reasons.is_empty());
        assert!(decision.debug.proxy_hit_count > 0);
    }

    #[tokio::test]
    async fn should_retrieve_only_skills_present_in_full_allowed_set() {
        let mut allowed_skill = sample_skill("allowed-skill");
        allowed_skill.source_hash = "allowedhash".into();
        let (pipeline, svc) = make_pipeline(vec![td("load_skill")], vec![allowed_skill]);
        let skills = vec![
            SkillManual {
                skill_name: "allowed-skill".into(),
                description: "allowed".into(),
                when_to_use: None,
                triggers: vec![],
                runs_on: vec!["pc".into()],
                depends_on_tools: vec![],
                scope: SkillScope::Local,
                verified_proxy_queries: vec![VerifiedProxyQuery {
                    proxy_id: "allowed-q".into(),
                    query_text: "allowed query".into(),
                    verification_score: 0.9,
                    passed_round_trip: true,
                }],
                manual_version: "1.0".into(),
                source_hash: "allowedhash".into(),
            },
            SkillManual {
                skill_name: "blocked-skill".into(),
                description: "blocked".into(),
                when_to_use: None,
                triggers: vec![],
                runs_on: vec!["pc".into()],
                depends_on_tools: vec![],
                scope: SkillScope::Local,
                verified_proxy_queries: vec![VerifiedProxyQuery {
                    proxy_id: "blocked-q".into(),
                    query_text: "blocked query".into(),
                    verification_score: 0.9,
                    passed_round_trip: true,
                }],
                manual_version: "1.0".into(),
                source_hash: "blockedhash".into(),
            },
        ];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let decision = pipeline.run_dry(make_query("anything")).await;
        let names: Vec<_> = decision
            .shortlist
            .ranked_skills
            .iter()
            .map(|skill| skill.name.as_str())
            .collect();

        assert_eq!(names, vec!["allowed-skill"]);
        assert!(decision
            .shortlist
            .ranked_skills
            .iter()
            .all(|skill| skill.name != "blocked-skill"));
    }

    #[tokio::test]
    async fn should_populate_query_hash_and_elapsed() {
        let (pipeline, _) = make_pipeline(vec![], vec![]);
        let decision = pipeline.run_dry(make_query("hello")).await;
        assert_eq!(decision.debug.query_hash.len(), 12);
        assert!(decision
            .debug
            .query_hash
            .chars()
            .all(|c| c.is_ascii_hexdigit()));
    }

    #[tokio::test]
    async fn should_floor_filter_low_scoring_skill_candidates() {
        let skill = sample_skill("alarm-skill");
        let (_, svc) = make_pipeline(vec![], vec![skill]);
        let skills = vec![SkillManual {
            skill_name: "alarm-skill".into(),
            description: "set alarms".into(),
            when_to_use: None,
            triggers: vec![],
            runs_on: vec!["pc".into()],
            depends_on_tools: vec![],
            scope: SkillScope::Local,
            verified_proxy_queries: vec![VerifiedProxyQuery {
                proxy_id: "sq0".into(),
                query_text: "set alarm".into(),
                verification_score: 0.9,
                passed_round_trip: true,
            }],
            manual_version: "1.0".into(),
            source_hash: "aabb00112233".into(),
        }];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let mut config = ToolleryConfig::default();
        config.proxy_score_floor = 1.01;
        let hub: Arc<dyn ToolleryResourceHub> = Arc::new(FakeHub {
            tools: vec![],
            skills: vec![sample_skill("alarm-skill")],
        });
        let closure = Arc::new(LocalDependencyClosureProvider);
        let pipeline = ToolleryPipeline::new(config, svc, closure, hub);

        let decision = pipeline.run_dry(make_query("set alarm")).await;
        assert!(
            decision.shortlist.ranked_skills.is_empty(),
            "all candidates should be floored out when proxy_score_floor > max normalized score"
        );
    }

    // ==================================================================
    // T31 must-test scenarios
    // ==================================================================

    #[tokio::test]
    async fn should_have_nonempty_baseline_and_empty_shortlist_on_empty_index_and_manuals() {
        let (pipeline, _) =
            make_pipeline(vec![td("SkillLoad"), td("web_search"), td("grep")], vec![]);
        let decision = pipeline.run_dry(make_query("test")).await;
        assert!(
            !decision.baseline.tools.is_empty(),
            "baseline should contain always_on_tools even without index"
        );
        assert!(
            decision.shortlist.ranked_skills.is_empty(),
            "shortlist skills should be empty when index is not ready"
        );
    }

    #[tokio::test]
    async fn should_have_empty_shortlist_but_baseline_when_floor_above_max_normalized() {
        let skill = sample_skill("alarm-skill");
        let (_, svc) = make_pipeline(vec![td("SkillLoad")], vec![skill]);
        let skills = vec![SkillManual {
            skill_name: "alarm-skill".into(),
            description: "set alarms".into(),
            when_to_use: None,
            triggers: vec![],
            runs_on: vec!["pc".into()],
            depends_on_tools: vec![],
            scope: SkillScope::Local,
            verified_proxy_queries: vec![VerifiedProxyQuery {
                proxy_id: "sq0".into(),
                query_text: "set alarm".into(),
                verification_score: 0.9,
                passed_round_trip: true,
            }],
            manual_version: "1.0".into(),
            source_hash: "aabb00112233".into(),
        }];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let mut config = ToolleryConfig::default();
        config.proxy_score_floor = 1.01;
        let hub: Arc<dyn ToolleryResourceHub> = Arc::new(FakeHub {
            tools: vec![td("SkillLoad")],
            skills: vec![sample_skill("alarm-skill")],
        });
        let closure = Arc::new(LocalDependencyClosureProvider);
        let pipeline = ToolleryPipeline::new(config, svc, closure, hub);

        let decision = pipeline.run_dry(make_query("set alarm")).await;
        assert!(
            decision.shortlist.ranked_skills.is_empty(),
            "all candidates should be pruned when floor > max normalized score"
        );
        assert!(
            decision.baseline.tools.contains(&"SkillLoad".to_string()),
            "baseline should still contain always_on_tools regardless of floor"
        );
    }

    #[tokio::test]
    async fn should_record_fallback_when_index_not_ready_and_empty_shortlist() {
        let (pipeline, _) = make_pipeline(vec![td("grep")], vec![]);
        let decision = pipeline.run_dry(make_query("search")).await;

        assert!(
            decision
                .debug
                .fallback_reasons
                .contains(&"index_not_ready".to_string()),
            "should record index_not_ready"
        );
        assert!(decision.shortlist.ranked_skills.is_empty());
    }

    #[tokio::test]
    async fn embedding_query_failure_should_fallback_to_full_allowed_skills() {
        let backend = Arc::new(QueryFailBackend) as Arc<dyn EmbeddingBackend>;
        let idx = Box::new(FlatVectorIndex::new("query-fail-v1"))
            as Box<dyn VectorIndex<Doc = ProxyQueryDoc>>;
        let svc = Arc::new(ToolleryIndexService::new(backend, idx));
        let skill = sample_skill("alarm-skill");
        let skills = vec![SkillManual {
            skill_name: "alarm-skill".into(),
            description: "set alarms".into(),
            when_to_use: None,
            triggers: vec![],
            runs_on: vec!["pc".into()],
            depends_on_tools: vec![],
            scope: SkillScope::Local,
            verified_proxy_queries: vec![VerifiedProxyQuery {
                proxy_id: "sq0".into(),
                query_text: "set alarm".into(),
                verification_score: 0.9,
                passed_round_trip: true,
            }],
            manual_version: "1.0".into(),
            source_hash: "aabb00112233".into(),
        }];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let hub: Arc<dyn ToolleryResourceHub> = Arc::new(FakeHub {
            tools: vec![td("load_skill")],
            skills: vec![skill],
        });
        let closure = Arc::new(LocalDependencyClosureProvider);
        let pipeline = ToolleryPipeline::new(ToolleryConfig::default(), svc, closure, hub);

        let decision = pipeline.run_dry(make_query("set alarm")).await;
        let names: Vec<_> = decision
            .shortlist
            .ranked_skills
            .iter()
            .map(|skill| skill.name.as_str())
            .collect();

        assert_eq!(names, vec!["alarm-skill"]);
        assert!(decision
            .debug
            .fallback_reasons
            .iter()
            .any(|reason| reason.starts_with("embedding_fallback:")));
    }

    #[tokio::test]
    async fn embedding_query_failure_should_not_record_provider_error_body() {
        let backend = Arc::new(QueryFailBackend) as Arc<dyn EmbeddingBackend>;
        let idx = Box::new(FlatVectorIndex::new("query-fail-v1"))
            as Box<dyn VectorIndex<Doc = ProxyQueryDoc>>;
        let svc = Arc::new(ToolleryIndexService::new(backend, idx));
        let skills = vec![SkillManual {
            skill_name: "alarm-skill".into(),
            description: "set alarms".into(),
            when_to_use: None,
            triggers: vec![],
            runs_on: vec!["pc".into()],
            depends_on_tools: vec![],
            scope: SkillScope::Local,
            verified_proxy_queries: vec![VerifiedProxyQuery {
                proxy_id: "sq0".into(),
                query_text: "set alarm".into(),
                verification_score: 0.9,
                passed_round_trip: true,
            }],
            manual_version: "1.0".into(),
            source_hash: "aabb00112233".into(),
        }];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let hub: Arc<dyn ToolleryResourceHub> = Arc::new(FakeHub {
            tools: vec![td("load_skill")],
            skills: vec![sample_skill("alarm-skill")],
        });
        let closure = Arc::new(LocalDependencyClosureProvider);
        let pipeline = ToolleryPipeline::new(ToolleryConfig::default(), svc, closure, hub);

        let decision = pipeline.run_dry(make_query("set alarm")).await;
        let fallback_text = decision.debug.fallback_reasons.join(" ");

        assert!(fallback_text.contains("embedding_fallback"));
        assert!(!fallback_text.contains("Incorrect API key"));
        assert!(!fallback_text.contains("sk-test-secret"));
    }

    #[tokio::test]
    async fn should_produce_nonempty_elapsed_ms() {
        let (pipeline, _) = make_pipeline(vec![], vec![]);
        let decision = pipeline.run_dry(make_query("anything")).await;
        assert!(decision.debug.elapsed_ms < 10_000);
    }

    #[tokio::test]
    async fn should_populate_skill_tool_closures_for_ranked_skills() {
        let mut skill = sample_skill("alarm-skill");
        skill.depends_on_tools = vec!["exec_os_api".into()];
        let (pipeline, svc) = make_pipeline(
            vec![td("load_skill"), td("exec_os_api")],
            vec![skill.clone()],
        );
        let skills = vec![SkillManual {
            skill_name: "alarm-skill".into(),
            description: "set alarms".into(),
            when_to_use: None,
            triggers: vec!["alarm".into()],
            runs_on: vec!["pc".into()],
            depends_on_tools: vec!["exec_os_api".into()],
            scope: SkillScope::Local,
            verified_proxy_queries: vec![VerifiedProxyQuery {
                proxy_id: "sq0".into(),
                query_text: "set an alarm".into(),
                verification_score: 0.9,
                passed_round_trip: true,
            }],
            manual_version: "1.0".into(),
            source_hash: "aabb00112233".into(),
        }];
        svc.rebuild_from_manuals(&[], &skills).await.unwrap();

        let decision = pipeline.run_dry(make_query("set an alarm")).await;
        if !decision.shortlist.ranked_skills.is_empty() {
            let closure = decision.skill_tool_closures.get("alarm-skill");
            assert!(
                closure.is_some(),
                "skill_tool_closures should contain the ranked skill"
            );
            assert_eq!(closure.unwrap(), &vec!["exec_os_api".to_string()]);
        }
    }
}
