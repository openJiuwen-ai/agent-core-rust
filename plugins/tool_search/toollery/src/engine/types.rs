use std::collections::{HashMap, HashSet};

/// Distinguishes whether a candidate / retrieval hit refers to a tool or a skill.
/// Used as the unified taxonomy across manual, doc, hit and decision structures.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub enum EntityKind {
    /// A tool (maps to `ToolDefinition`; callable by the LLM at runtime).
    Tool,
    /// A skill (maps to `SKILL.md`; activated via `load_skill` / closure chain).
    Skill,
}

impl Default for EntityKind {
    fn default() -> Self {
        Self::Tool
    }
}

/// Deployment domain of a skill, derived from `SkillManual.runs_on` /
/// `SkillDescriptor.runs_on`. Consumed by dependency closure and gate logic.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub enum SkillScope {
    /// `runs_on` includes phone / pc / tablet / embedded.
    Local,
    /// `runs_on` includes cloud; Phase 4 closure adds `run_subagent`.
    Cloud,
    /// `runs_on` is empty or unrecognised; no extra gating.
    Unknown,
}

/// Unified query input carrier for the pipeline.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueryEmbeddingInput {
    /// Raw user prompt text for this request; participates in embedding and
    /// `query_hash` computation.
    pub query_text: String,
    /// Role of the current session: `"main"` or `"subagent"`.
    /// Phase 4 uses this to differentiate child sessions.
    pub agent_role: String,
    /// Normalised execution-environment names (`"phone"` / `"pc"` / `"cloud"` etc.),
    /// for Phase 3 `runs_on` filtering.
    pub runs_on: Vec<String>,
    /// Optional context hint (history summary / explicit intent).
    /// Phase 1 is always `None`; Phase 2+ may inject.
    pub session_context_hint: Option<String>,
}

impl QueryEmbeddingInput {
    /// Phase 1 default: `agent_role = "main"`, `runs_on = []`,
    /// `session_context_hint = None`. Phase 3 will add a richer constructor
    /// that derives `runs_on` from `device_type`.
    pub fn for_main_agent(text: &str) -> Self {
        Self {
            query_text: text.to_string(),
            agent_role: "main".into(),
            runs_on: vec![],
            session_context_hint: None,
        }
    }
}

/// Upper bound of capabilities for the current session: the intersection of
/// `registered_tools`, `ToolDomains`, and user-level disablement.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FullAllowedSet {
    /// Tool descriptors physically allowed to be exposed. Order is unstable.
    pub tools: Vec<ToolDescriptor>,
    /// Skill descriptors physically allowed to be exposed (includes
    /// `disable_model_invocation=true` entries for closure consumption).
    pub skills: Vec<SkillDescriptor>,
}

/// Thin snapshot of a runtime `ToolDefinition`, carrying only the fields
/// needed for prompt rendering and toollery decisions.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ToolDescriptor {
    /// Machine name; must equal `ToolDefinition::name()`. Primary key for
    /// indexing and decision output.
    pub name: String,
    /// Coarse classification tag (e.g. `"coding"` / `"web"`), from
    /// `ToolManual.domain`. May be absent.
    pub domain: Option<String>,
    /// Whether the tool requires skill authorisation before being exposed to
    /// the LLM. Consumed by Phase 3 `merge_gate`.
    pub restricted: bool,
    /// Snapshot of `ToolDefinition::prompt_snippet()`. Used in Phase 3 apply.
    pub prompt_snippet: Option<String>,
    /// Content hash of the capability definition that produced this artifact.
    #[serde(default)]
    pub source_hash: String,
    /// Proxy-generation recipe version for this artifact.
    #[serde(default)]
    pub manual_version: String,
}

/// Thin snapshot of a `SkillMeta` / `Skill`, aligned with existing frontmatter
/// fields without introducing new semantics.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SkillDescriptor {
    /// Skill identifier, strictly matching directory name and frontmatter `name`.
    pub name: String,
    /// Short description from SKILL.md frontmatter.
    pub description: String,
    /// Frontmatter `when_to_use`. Rendered into `<local_skills>` in Phase 3 apply.
    pub when_to_use: Option<String>,
    /// Trigger keywords. The offline manual builder auto-promotes each into a
    /// `VerifiedProxyQuery`.
    pub triggers: Vec<String>,
    /// Normalised execution device set; consumed by `runs_on` gate.
    pub runs_on: Vec<String>,
    /// Tools that must be visible when this skill is activated. Phase 3 closure input.
    pub depends_on_tools: Vec<String>,
    /// Domain info derived from `runs_on`; determines whether closure adds `run_subagent`.
    pub scope: SkillScope,
    /// Mirrors frontmatter `disable_model_invocation`: if true, never enters prompt.
    pub disable_model_invocation: bool,
    /// Content hash of the capability definition that produced this artifact.
    #[serde(default)]
    pub source_hash: String,
    /// Proxy-generation recipe version for this artifact.
    #[serde(default)]
    pub manual_version: String,
}

/// Per-request baseline set (lower bound) that is always preserved.
/// Configured always-on names intersected with the corresponding allowed sets.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct BaselineSet {
    /// Baseline tool names; every element must reside in `FullAllowedSet.tools`.
    pub tools: Vec<String>,
    /// Pinned skill names, deduplicated and sorted independently from retrieval scores.
    pub skills: Vec<String>,
}

/// A single ranked candidate (tool or skill) with scores normalised to \[0, 1\].
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ScoredEntity {
    /// Entity type for this candidate.
    pub kind: EntityKind,
    /// Name matching `ToolDescriptor.name` or `SkillDescriptor.name`.
    pub name: String,
    /// Aggregated retrieval score produced by `AggregationStrategy`.
    pub proxy_score: f32,
    /// Final normalised score. Phase 1: `final_score == normalize(proxy_score)`.
    /// Reserved for Phase 2+ multi-signal extension.
    pub final_score: f32,
    /// `proxy_id` list that contributed to this score; used in CLI output to
    /// explain why the entity was selected.
    pub supporting_proxy_ids: Vec<String>,
}

/// Tool + skill candidate set for the current request.
///
/// Direct-selectable tools and skills are ranked independently. Restricted
/// tools never enter `ranked_tools`; they can only be introduced through a
/// ranked skill's dependency closure.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct SkillShortlist {
    /// Direct-selectable tool candidates sorted by score.
    #[serde(default)]
    pub ranked_tools: Vec<ScoredEntity>,
    /// Skill candidates sorted by `final_score` descending (truncated by
    /// `skill_top_k`).
    pub ranked_skills: Vec<ScoredEntity>,
}

/// Visibility overlay produced by Phase 2/3: determines which skills are
/// rendered and in what order tools appear.
/// Phase 1 placeholder only; `ToolleryDecision.overlay` is always `None`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ToolleryVisibilityOverlay {
    /// Skill names that should appear in `<local_skills>` / `<cloud_skills>`
    /// after gate + closure.
    pub visible_skill_names: HashSet<String>,
    /// Desired tool rendering order. Consumers that do not support ordering may ignore.
    pub ordered_tool_names: Vec<String>,
    /// Desired skill rendering order.
    pub ordered_skill_names: Vec<String>,
}

/// Complete output of a single toollery decision.
/// Serialised as `toollery_decision.payload` in the unified JSONL.
///
/// The decision ranks direct-selectable tools and skills independently.
/// `skill_tool_closures` maps each ranked skill to the restricted or dependent
/// tools it would unlock via `DependencyClosureProvider`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ToolleryDecision {
    /// Behaviour gear at the time of this decision.
    pub mode: crate::engine::config::ToolleryMode,
    /// Capability upper-bound snapshot (for debug reproduction).
    pub full_allowed: FullAllowedSet,
    /// Baseline set for this request.
    pub baseline: BaselineSet,
    /// Skill-primary retrieval-based candidate set.
    pub shortlist: SkillShortlist,
    /// For each ranked skill, the tool names that `depends_on_tools` /
    /// `DependencyClosureProvider` would make visible upon activation.
    pub skill_tool_closures: HashMap<String, Vec<String>>,
    /// Visibility overlay produced by Phase 2/3. Phase 1 is always `None`.
    pub overlay: Option<ToolleryVisibilityOverlay>,
    /// Debug / observability fields (latency, fallback reasons, conflicts).
    pub debug: ToolleryDebugReport,
}

impl ToolleryDecision {
    /// Phase 0 stub: returns an empty DryRun decision without panicking.
    pub fn empty_dry() -> Self {
        Self {
            mode: crate::engine::config::ToolleryMode::DryRun,
            full_allowed: FullAllowedSet {
                tools: vec![],
                skills: vec![],
            },
            baseline: BaselineSet::default(),
            shortlist: SkillShortlist::default(),
            skill_tool_closures: HashMap::new(),
            overlay: None,
            debug: ToolleryDebugReport::default(),
        }
    }
}

/// Debug and observability data attached to every decision.
/// Consumed by CLI, interaction log, and Phase 3 audit.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ToolleryDebugReport {
    /// Total pipeline wall-clock time in milliseconds. For P95 / P99 monitoring.
    pub elapsed_ms: u64,
    /// First 12 hex chars of `sha256(query_text)`. Correlates events for the
    /// same request in logs without leaking the query.
    pub query_hash: String,
    /// Number of raw proxy hits before aggregation.
    pub proxy_hit_count: usize,
    /// Aggregation strategy name + key parameters for A/B comparison.
    pub aggregation: String,
    /// Degradation reasons. Candidate values: `"embedding_fallback"`,
    /// `"index_not_ready"`, `"manual_missing"`, etc.
    pub fallback_reasons: Vec<String>,
    /// Phase 3 gate conflict log (user-disable vs closure, skipped restricted, etc.).
    /// Phase 1 always empty.
    pub conflict_log: Vec<String>,
}

/// Strategy for aggregating multiple proxy hits into a single entity `proxy_score`.
/// Phase 1 default is `TopMMeanWithSupportBonus`; other variants are for
/// Phase 2 A/B experimentation.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq)]
pub enum AggregationStrategy {
    /// Use the highest-scoring hit only. Favours single strong matches but
    /// ignores consistency evidence.
    MaxOnly,
    /// Mean of the top-m hits plus a log-based support bonus.
    TopMMeanWithSupportBonus {
        /// Number of top hits included in the mean. Default 3.
        m: usize,
        /// Support-count bonus coefficient. Default 0.15.
        lambda: f32,
        /// Upper cap on the support bonus to prevent long-tail gaming. Default 6.
        support_cap: usize,
    },
    /// Exponentially decaying sum over all hits. Sensitive to hit count and
    /// can bias towards entities with many duplicate proxies.
    SumWithDecay {
        /// Decay factor in (0, 1); smaller means faster decay. Default 0.7.
        alpha: f32,
    },
}

impl Default for AggregationStrategy {
    fn default() -> Self {
        Self::TopMMeanWithSupportBonus {
            m: 3,
            lambda: 0.15,
            support_cap: 6,
        }
    }
}

/// A single proxy-query index hit produced by
/// `ToolleryIndexService::retrieve_proxy_hits`.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ProxyHitBundle {
    /// `ProxyQueryDoc.proxy_id` of the matching document. Propagated into
    /// `ScoredEntity.supporting_proxy_ids`.
    pub proxy_id: String,
    /// Entity type of the matched document (Tool / Skill).
    pub entity_kind: EntityKind,
    /// Entity name aligned with `ToolDescriptor.name` / `SkillDescriptor.name`.
    pub entity_name: String,
    /// Raw similarity score before normalisation (backend-specific; e.g.
    /// cosine similarity for dense embedding backends).
    pub raw_score: f32,
    /// Manual version of the matched document; for debug and staleness detection.
    pub manual_version: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_construct_for_main_agent_with_defaults() {
        let input = QueryEmbeddingInput::for_main_agent("open a file");
        assert_eq!(input.query_text, "open a file");
        assert_eq!(input.agent_role, "main");
        assert!(input.runs_on.is_empty());
        assert!(input.session_context_hint.is_none());
    }

    #[test]
    fn should_preserve_exact_query_text() {
        let text = "  leading whitespace and trailing  ";
        let input = QueryEmbeddingInput::for_main_agent(text);
        assert_eq!(input.query_text, text);
    }
}
