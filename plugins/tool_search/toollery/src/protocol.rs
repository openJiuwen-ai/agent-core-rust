use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::engine::config::ToolleryConfig;
use crate::engine::tool_domains::ToolDomains;
use crate::engine::types::QueryEmbeddingInput;

pub const TOOL_SEARCH_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolSearchOp {
    InitSession,
    RefreshCatalog,
    Decide,
    SetMode,
    GetMode,
    DropSession,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ToolleryModeWire {
    Disabled,
    DryRun,
    GateTest,
    RankOnly,
    HybridGateRank,
}

impl From<crate::engine::config::ToolleryMode> for ToolleryModeWire {
    fn from(value: crate::engine::config::ToolleryMode) -> Self {
        match value {
            crate::engine::config::ToolleryMode::Disabled => Self::Disabled,
            crate::engine::config::ToolleryMode::DryRun => Self::DryRun,
            crate::engine::config::ToolleryMode::GateTest => Self::GateTest,
            crate::engine::config::ToolleryMode::RankOnly => Self::RankOnly,
            crate::engine::config::ToolleryMode::HybridGateRank => Self::HybridGateRank,
        }
    }
}

impl From<ToolleryModeWire> for crate::engine::config::ToolleryMode {
    fn from(value: ToolleryModeWire) -> Self {
        match value {
            ToolleryModeWire::Disabled => Self::Disabled,
            ToolleryModeWire::DryRun => Self::DryRun,
            ToolleryModeWire::GateTest => Self::GateTest,
            ToolleryModeWire::RankOnly => Self::RankOnly,
            ToolleryModeWire::HybridGateRank => Self::HybridGateRank,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSearchRequest {
    pub schema_version: u32,
    pub op: ToolSearchOp,
    pub session_id: String,
    #[serde(default)]
    pub workspace_dir: Option<PathBuf>,
    #[serde(default)]
    pub manuals_dir: Option<PathBuf>,
    #[serde(default)]
    pub persistence_dir: Option<PathBuf>,
    #[serde(default)]
    pub config: Option<ToolleryConfig>,
    #[serde(default)]
    pub mode_override: Option<ToolleryModeWire>,
    #[serde(default)]
    pub tool_domains: Option<ToolDomains>,
    #[serde(default)]
    pub query: Option<QueryEmbeddingInput>,
    #[serde(default)]
    pub capabilities: Option<CapabilitySnapshotWire>,
    #[serde(default)]
    pub generated_proxy_catalog: Option<GeneratedProxyCatalogWire>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilitySnapshotWire {
    pub active_tools: Vec<String>,
    pub visible_skills: Vec<String>,
    pub agent_role: String,
    #[serde(default)]
    pub parent_session_id: Option<String>,
    pub device_type: String,
    pub runs_on: Vec<String>,
    #[serde(default)]
    pub capability_fingerprint: String,
    #[serde(default)]
    pub catalog: CapabilityCatalogWire,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CapabilityCatalogWire {
    #[serde(default)]
    pub tools: Vec<ToolCapabilityWire>,
    #[serde(default)]
    pub skills: Vec<SkillCapabilityWire>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCapabilityWire {
    pub name: String,
    pub description: String,
    pub parameters: Value,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub prompt_snippet: Option<String>,
    #[serde(default)]
    pub guidelines: Vec<String>,
    #[serde(default)]
    pub allow_direct_invocation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillCapabilityWire {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub when_to_use: Option<String>,
    #[serde(default)]
    pub when_not: Option<String>,
    #[serde(default)]
    pub runs_on: Vec<String>,
    #[serde(default)]
    pub triggers: Vec<String>,
    #[serde(default)]
    pub depends_on_tools: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityKindWire {
    Tool,
    Skill,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedEntityProxyQueriesWire {
    pub entity_kind: CapabilityKindWire,
    pub entity_name: String,
    pub queries: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedProxyCatalogWire {
    pub capability_fingerprint: String,
    #[serde(default)]
    pub metadata_only: bool,
    pub entities: Vec<GeneratedEntityProxyQueriesWire>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CapabilityRefWire {
    pub entity_kind: CapabilityKindWire,
    pub entity_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolleryApplyPlan {
    pub skill_filter: Vec<String>,
    /// Compatibility/diagnostic field. Hosts preserve their complete current
    /// active-tool surface and do not apply this list as a gate.
    pub active_tools: Vec<String>,
    pub restore_after_prompt: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolleryDiagnostic {
    pub skip_reason: Vec<String>,
    pub index_ready: bool,
    pub manual_count: usize,
    pub proxy_doc_count: usize,
    #[serde(default)]
    pub embedding_auth_configured: bool,
    #[serde(default)]
    pub error_kind: Option<String>,
    #[serde(default)]
    pub refresh_in_progress: bool,
    #[serde(default)]
    pub refresh_attempt_count: u64,
    #[serde(default)]
    pub refresh_trigger: Option<String>,
    #[serde(default)]
    pub refresh_error_kind: Option<String>,
    #[serde(default)]
    pub refresh_error: Option<String>,
    #[serde(default)]
    pub refresh_tool_manual_count: usize,
    #[serde(default)]
    pub refresh_skill_manual_count: usize,
    #[serde(default)]
    pub refresh_candidate_proxy_doc_count: usize,
    #[serde(default)]
    pub refresh_proxy_doc_count: Option<usize>,
    #[serde(default)]
    pub refresh_started_at_ms: Option<i64>,
    #[serde(default)]
    pub refresh_finished_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSearchResponse {
    pub schema_version: u32,
    pub ok: bool,
    pub mode: ToolleryModeWire,
    #[serde(default)]
    pub decision: Option<Value>,
    #[serde(default)]
    pub diagnostic: Option<ToolleryDiagnostic>,
    #[serde(default)]
    pub apply: Option<ToolleryApplyPlan>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub missing_capabilities: Vec<CapabilityRefWire>,
    /// Authorized pinned Skill metadata, including when retrieval is pending.
    #[serde(default)]
    pub always_on_skills: Vec<String>,
}

impl ToolSearchResponse {
    pub fn ok(
        mode: crate::engine::config::ToolleryMode,
        decision: Option<Value>,
        apply: Option<ToolleryApplyPlan>,
    ) -> Self {
        Self {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            ok: true,
            mode: mode.into(),
            decision,
            diagnostic: None,
            apply,
            error: None,
            missing_capabilities: Vec::new(),
            always_on_skills: Vec::new(),
        }
    }

    pub fn ok_with_diagnostic(
        mode: crate::engine::config::ToolleryMode,
        diagnostic: ToolleryDiagnostic,
    ) -> Self {
        Self {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            ok: true,
            mode: mode.into(),
            decision: None,
            diagnostic: Some(diagnostic),
            apply: None,
            error: None,
            missing_capabilities: Vec::new(),
            always_on_skills: Vec::new(),
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            schema_version: TOOL_SEARCH_SCHEMA_VERSION,
            ok: false,
            mode: ToolleryModeWire::Disabled,
            decision: None,
            diagnostic: None,
            apply: None,
            error: Some(message.into()),
            missing_capabilities: Vec::new(),
            always_on_skills: Vec::new(),
        }
    }

    pub fn with_missing_capabilities(
        mut self,
        missing_capabilities: Vec<CapabilityRefWire>,
    ) -> Self {
        self.missing_capabilities = missing_capabilities;
        self
    }
}
