use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::models::Model;
use crate::models::prompt_template::PromptTemplate;
// —— MCP 注册面随 `tools-mcp` 刀（§4.2）——`runner` 是 L0 档内 `tools::mcp` 的**唯一**
//    刀外消费方（另一处 `duplexagent` 随 `duplex_agent`，其声明式闭包含本刀）。关刀时
//    本文件的整块 MCP 面出图（类型 `McpServerResource` + 16 个 `ResourceMgr` 方法 +
//    `GlobalToolRegistry::get_mcp_tool` 覆写），`rmcp` 亦随刀出图。
#[cfg(feature = "tools-mcp")]
use crate::tools::mcp::task::McpTaskClientCapabilities;
#[cfg(feature = "tools-mcp")]
use crate::tools::mcp::{
    create_client_with_task_view, McpClient, McpServerConfig, McpTool, NO_TIMEOUT,
};
#[cfg(feature = "tools-mcp")]
use crate::tools::mcp::mcp_server_config_utils::{normalize_identity, same_connection_config};
use crate::tools::tool_card::Tool;
use crate::tools::tool_info::ToolInfo;
use crate::common::result::{Error as RError, Ok as ROk, Result as RResult};
use crate::common::{tags_match, TagMatchStrategy};
#[cfg(feature = "multi_agent")]
use crate::multi_agent::schema::TeamCard;
#[cfg(feature = "multi_agent")]
use crate::multi_agent::team::BaseTeam;
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::base_agent::BaseAgent;
use crate::sys_operation::card::SysOperationCard;
use crate::sys_operation::runtime::SysOperationRuntime;

// ---------------------------------------------------------------------------
// TaggedRegistry - generic (id -> value + tag-set) store.
//
// Mirrors the Java `TagMgr` + `ResourceRegistry` combination: one value per
// resource id, with an accumulating set of tags. Tag queries use
// `TagMatchStrategy` (ALL = every query tag present; ANY = at least one);
// an empty query matches any resource. This is the single reusable foundation
// the agent / tool / sysop registries are built on.
// ---------------------------------------------------------------------------

/// Outcome of a tagged removal, distinguishing "id absent" from
/// "id present but tags didn't match" so callers can apply their own
/// `skip_missing_tag` error semantics (mirrors Java `innerRemoveResources`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoveOutcome<T> {
    /// Resource was found, tags matched, and it was removed.
    Removed(T),
    /// No resource registered under that id at all.
    NotFound,
    /// Resource exists under that id but its tags didn't match the query.
    TagMismatch,
}

struct TaggedEntry<T> {
    value: T,
    tags: HashSet<String>,
}

/// A registry of `T` keyed by resource id, each carrying a set of tags.
#[derive(Default)]
pub struct TaggedRegistry<T> {
    entries: HashMap<String, TaggedEntry<T>>,
}

impl<T> TaggedRegistry<T> {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// Remove all entries (mirrors Java `ResourceRegistry.clearAll()`).
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Register `value` under `id` with `tag`. If `id` already exists, the
    /// value is replaced and `tag` is added to its tag set (mirrors Java's
    /// `innerAddResource` + `tagMgr.tagResource` accumulation). An empty
    /// `tag` registers the resource without altering its tags.
    pub fn add(&mut self, id: &str, value: T, tag: &str) {
        match self.entries.get_mut(id) {
            Some(e) => {
                e.value = value;
                if !tag.is_empty() {
                    e.tags.insert(tag.to_string());
                }
            }
            None => {
                let mut tags = HashSet::new();
                if !tag.is_empty() {
                    tags.insert(tag.to_string());
                }
                self.entries
                    .insert(id.to_string(), TaggedEntry { value, tags });
            }
        }
    }

    /// Get the value for `id` if its tags match `query_tags` under `strategy`.
    /// Empty `query_tags` matches any resource (no constraint).
    pub fn get(&self, id: &str, query_tags: &[String], strategy: TagMatchStrategy) -> Option<&T> {
        let entry = self.entries.get(id)?;
        if query_tags.is_empty() {
            return Some(&entry.value);
        }
        let res_tags: Vec<String> = entry.tags.iter().cloned().collect();
        if tags_match(&res_tags, query_tags, strategy) {
            Some(&entry.value)
        } else {
            None
        }
    }

    /// Get by id with no tag constraint (ALL strategy, empty query).
    pub fn get_by_id(&self, id: &str) -> Option<&T> {
        self.entries.get(id).map(|e| &e.value)
    }

    /// Remove `id` if its tags match `query_tags` under `strategy`. Empty
    /// `query_tags` removes unconditionally. See [`RemoveOutcome`] for the
    /// not-found vs tag-mismatch distinction.
    pub fn remove(
        &mut self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
    ) -> RemoveOutcome<T> {
        let matches = match self.entries.get(id) {
            None => return RemoveOutcome::NotFound,
            Some(e) => {
                if query_tags.is_empty() {
                    true
                } else {
                    let res_tags: Vec<String> = e.tags.iter().cloned().collect();
                    tags_match(&res_tags, query_tags, strategy)
                }
            }
        };
        if matches {
            RemoveOutcome::Removed(
                self.entries
                    .remove(id)
                    .map(|e| e.value)
                    .expect("entry present"),
            )
        } else {
            RemoveOutcome::TagMismatch
        }
    }

    pub fn contains_id(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    pub fn list_ids(&self) -> Vec<&str> {
        self.entries.keys().map(|s| s.as_str()).collect()
    }

    /// Tags currently attached to `id` (empty if not registered).
    pub fn tags_of(&self, id: &str) -> Vec<String> {
        self.entries
            .get(id)
            .map(|e| e.tags.iter().cloned().collect())
            .unwrap_or_default()
    }
}

/// Generic tagged-registry removal shared by `remove_tool` / `remove_model` /
/// `remove_prompt` (mirrors Java `ResourceMgr.innerRemoveResources`).
///
/// `Ok(Some(v))` if removed; `Ok(None)` if skipped (not found or tag mismatch
/// with `skip_missing_tag=true`); `Err` otherwise. `not_found_status` is the
/// error code raised on a non-skipped miss (tool vs model/prompt differ).
fn remove_tagged_entry<T>(
    reg: &mut TaggedRegistry<T>,
    id: &str,
    query_tags: &[String],
    strategy: TagMatchStrategy,
    skip_missing_tag: bool,
    not_found_status: StatusCode,
    type_name: &str,
) -> Result<Option<T>, BaseError> {
    match reg.remove(id, query_tags, strategy) {
        RemoveOutcome::Removed(v) => Ok(Some(v)),
        RemoveOutcome::NotFound => {
            if skip_missing_tag {
                Ok(None)
            } else {
                Err(build_error(
                    not_found_status,
                    format!("{} '{}' not found", type_name, id),
                ))
            }
        }
        RemoveOutcome::TagMismatch => {
            if skip_missing_tag {
                Ok(None)
            } else {
                Err(build_error(
                    not_found_status,
                    format!("{} '{}' tag mismatch", type_name, id),
                ))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Agent factory + entry
// ---------------------------------------------------------------------------

/// Factory that produces a fresh agent instance (mirrors Java
/// `Supplier<Agent>`). Each `runAgent` call invokes the factory to obtain an
/// owned agent; the registry itself never invokes it (except
/// `GlobalAgentRegistry::get_agent`, which is the Python `get_agent`
/// "build an instance" path) - dispatch (step 2) does.
///
/// Defined in `agent_base::base_agent` (next to `BaseAgent` / `AgentCard`) and
/// re-exported here so `runner`'s existing paths keep working; the port file
/// must spell the type without naming `crate::runner`.
pub use crate::agent_base::base_agent::AgentFactory;

/// A registered agent: its identity card + the factory that builds instances.
#[derive(Clone)]
pub struct AgentEntry {
    pub card: AgentCard,
    pub factory: AgentFactory,
}

impl AgentEntry {
    pub fn new(card: AgentCard, factory: AgentFactory) -> Self {
        Self { card, factory }
    }

    pub fn build(&self) -> Box<dyn BaseAgent> {
        (self.factory)()
    }
}

// ---------------------------------------------------------------------------
// Team factory + entry (M21)  —— 整块随 `multi_agent` 刀（§4.1）
// ---------------------------------------------------------------------------

/// Factory that produces a fresh team instance (Python `AgentTeamProvider` —
/// the zero-arg callable convention `ResourceMgr.add_agent_team` stores).
///
/// Sibling of [`AgentFactory`] and defined the same way: in `multi_agent::team`
/// (next to [`BaseTeam`](crate::multi_agent::BaseTeam)), re-exported here so
/// `runner`'s existing team paths keep working.
#[cfg(feature = "multi_agent")]
pub use crate::multi_agent::team::TeamFactory;

/// A registered team: its identity card + the factory that builds instances
/// (the `(card, provider)` pair Python's `ResourceMgr.add_agent_team` stores).
///
/// Note the card is a [`TeamCard`] (a *team*), which is what the Java facade
/// calls an "agent group" — see the multi_agent plan §9.1; it is unrelated to
/// the per-agent `GlobalAgentRegistry`.
#[cfg(feature = "multi_agent")]
#[derive(Clone)]
pub struct TeamEntry {
    pub card: TeamCard,
    pub factory: TeamFactory,
}

#[cfg(feature = "multi_agent")]
impl TeamEntry {
    pub fn new(card: TeamCard, factory: TeamFactory) -> Self {
        Self { card, factory }
    }

    pub fn build(&self) -> Box<dyn BaseTeam> {
        (self.factory)()
    }
}

// ---------------------------------------------------------------------------
// McpServerResource
// ---------------------------------------------------------------------------

/// A registered MCP server: its config, live client, discovered tool ids, and
/// refresh timing. Mirrors Java `ToolMgr.McpServerResource` record.
#[cfg(feature = "tools-mcp")]
pub struct McpServerResource {
    pub config: McpServerConfig,
    pub client: Arc<dyn McpClient>,
    /// Task-capability view of the same client, carried from the creation
    /// point (`Some` only for the sse / streamable_http facade path — see
    /// [`McpClientProvider::create_with_task_view`](crate::tools::mcp::McpClientProvider::create_with_task_view)).
    /// The duplex mcp.task chain uses this view (the facade's own task impl
    /// with lock / timeout / reconnect + read retry) instead of re-wrapping
    /// the erased client.
    pub task_client: Option<Arc<dyn McpTaskClientCapabilities>>,
    pub tool_ids: Vec<String>,
    /// Epoch millis of the last tool-list refresh.
    pub last_update_time: u64,
    /// Optional refresh expiry in seconds (None = never expire).
    pub expiry_time: Option<f64>,
    /// Set when the transport reconnects so the host knows tool listing may
    /// have changed (mirrors Java `markMcpToolServerNeedsRefresh`).
    pub needs_refresh: bool,
}

// ---------------------------------------------------------------------------
// ResourceMgr
// ---------------------------------------------------------------------------

/// Resource manager - shared process-global state for tool / sys_operation /
/// agent registration.
///
/// In the Python version, `Runner.resource_mgr` is a singleton. In Rust, the
/// global is held by `Runner::global()` as `Arc<RwLock<ResourceMgr>>`.
///
/// `sys_operations` stores live `SysOperationRuntime` handles (not just the
/// card JSON) so the PyO3 `SysOperation.fs().read_file()` bridge can call the
/// runtime's async methods directly. The Java/JNI side keeps its own separate
/// `sysOpRegistry` (Java `ConcurrentHashMap<String, SysOperation>` backed by a
/// JNI handle) and never touches this map, so changing the stored type here
/// does not affect Java E2E.
///
/// Tools, sys_operations, and agents are each stored in a `TaggedRegistry`,
/// giving them uniform id+tag semantics with `TagMatchStrategy` (mirrors Java
/// `ResourceMgr.{addTool,addSysOperation,addAgent}` + `remove*`).
pub struct ResourceMgr {
    tools: TaggedRegistry<Arc<dyn Tool>>,
    sys_operations: TaggedRegistry<Arc<SysOperationRuntime>>,
    agents: TaggedRegistry<AgentEntry>,
    /// Team (a.k.a. "agent group") registry, keyed by `TeamCard::id` — mirrors
    /// Python `ResourceMgr.add_agent_team` (the Java facade name is
    /// `addAgentGroup`, hence the method names below; plan §9.1). Holds a
    /// [`TeamCard`] + a [`TeamFactory`], exactly like the `agents` slot.
    #[cfg(feature = "multi_agent")]
    teams: TaggedRegistry<TeamEntry>,
    /// Model registry (mirrors Java `ResourceMgr` model registry). Dormant - no
    /// current Rust caller; `Model` is sunk to `models`, so the
    /// capability lives in Rust per "全部 java 能力下沉 rust".
    models: TaggedRegistry<Arc<Model>>,
    /// Prompt-template registry (mirrors Java `ResourceMgr` prompt registry).
    /// Dormant; `PromptTemplate` is sunk to `models::prompt_template`.
    prompts: TaggedRegistry<Arc<PromptTemplate>>,
    /// MCP server resources keyed by `server_id` (mirrors Java
    /// `ToolMgr.mcpServerResources`). Holds the live client + discovered tool
    /// ids + refresh timing.
    #[cfg(feature = "tools-mcp")]
    mcp_server_resources: HashMap<String, McpServerResource>,
    /// `server_name` -> list of `server_id`s (mirrors Java
    /// `ToolMgr.mcpServerNameToIds`), for name-based lookup.
    #[cfg(feature = "tools-mcp")]
    mcp_server_name_to_ids: HashMap<String, Vec<String>>,
}

impl ResourceMgr {
    pub fn new() -> Self {
        Self {
            tools: TaggedRegistry::new(),
            sys_operations: TaggedRegistry::new(),
            agents: TaggedRegistry::new(),
            #[cfg(feature = "multi_agent")]
            teams: TaggedRegistry::new(),
            models: TaggedRegistry::new(),
            prompts: TaggedRegistry::new(),
            #[cfg(feature = "tools-mcp")]
            mcp_server_resources: HashMap::new(),
            #[cfg(feature = "tools-mcp")]
            mcp_server_name_to_ids: HashMap::new(),
        }
    }

    // ---- Tools ----

    /// Add a tool to the global registry under its card name (default empty
    /// tag). Backward-compatible with the pre-tag API used by
    /// `Runner.resource_mgr.add_tool(tool)`.
    pub fn add_tool(&mut self, tool: Arc<dyn Tool>, _refresh: bool) {
        let card = tool.card().clone();
        let name = card.name().to_string();
        self.tools.add(&name, tool, "");
    }

    /// Add a tool with an explicit tag (mirrors Java `addTool(tool, tag)`).
    pub fn add_tool_with_tag(&mut self, tool: Arc<dyn Tool>, tag: &str) {
        let card = tool.card().clone();
        let name = card.name().to_string();
        self.tools.add(&name, tool, tag);
    }

    /// Add a tool under an explicit registry id (mirrors Java `addTool(toolId,
    /// tool)`). Used by the MCP registry, where the id is the composite
    /// `serverId.serverName.toolName` (not the card name) so the tool is
    /// addressable by that composite key.
    pub fn add_tool_with_id(&mut self, id: &str, tool: Arc<dyn Tool>, tag: &str) {
        self.tools.add(id, tool, tag);
    }

    /// Get a tool by name (any tag) - the path `AbilityManager::execute`
    /// falls back to.
    pub fn get_tool(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get_by_id(name).cloned()
    }

    /// Get a tool by name + tag query (mirrors Java `getTool(id, tag, strategy)`).
    pub fn get_tool_with_tag(
        &self,
        name: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
    ) -> Option<Arc<dyn Tool>> {
        self.tools.get(name, query_tags, strategy).cloned()
    }

    /// Remove a tool by name + tag query (mirrors Java `removeTool`).
    /// Returns `Ok(Some(tool))` if removed, `Ok(None)` if skipped (not found
    /// or tag mismatch with `skip_missing_tag=true`), or `Err` on a
    /// non-skipped mismatch.
    pub fn remove_tool(
        &mut self,
        name: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
        skip_missing_tag: bool,
    ) -> Result<Option<Arc<dyn Tool>>, crate::common::exception::BaseError> {
        remove_tagged_entry(
            &mut self.tools,
            name,
            query_tags,
            strategy,
            skip_missing_tag,
            StatusCode::ToolCardInvalid,
            "tool",
        )
    }

    /// List all registered tool names.
    pub fn list_tools(&self) -> Vec<&str> {
        self.tools.list_ids()
    }

    // ---- SysOperations ----

    /// Build a `SysOperationRuntime` from the card and store it keyed by
    /// `card.id` (default empty tag). The Python bridge
    /// (`Runner.resource_mgr.add_sys_operation`) and any future Rust caller
    /// use this; the Java JNI side has its own `SYSOP_REGISTRY` and does NOT
    /// call this.
    pub fn add_sys_operation(&mut self, card: SysOperationCard) {
        let id = card.id.clone();
        let runtime = Arc::new(SysOperationRuntime::new(card));
        self.sys_operations.add(&id, runtime, "");
    }

    /// Add a sys_operation with an explicit tag (mirrors Java
    /// `addSysOperation(card, tag)`).
    pub fn add_sys_operation_with_tag(&mut self, card: SysOperationCard, tag: &str) {
        let id = card.id.clone();
        let runtime = Arc::new(SysOperationRuntime::new(card));
        self.sys_operations.add(&id, runtime, tag);
    }

    /// Get a sys_operation runtime by id (any tag).
    pub fn get_sys_operation(&self, id: &str) -> Option<Arc<SysOperationRuntime>> {
        self.sys_operations.get_by_id(id).cloned()
    }

    /// Get a sys_operation by id + tag query.
    pub fn get_sys_operation_with_tag(
        &self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
    ) -> Option<Arc<SysOperationRuntime>> {
        self.sys_operations.get(id, query_tags, strategy).cloned()
    }

    /// Remove a sys_operation by id + tag query (mirrors Java `removeSysOperation`).
    pub fn remove_sys_operation(
        &mut self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
        skip_missing_tag: bool,
    ) -> Result<Option<Arc<SysOperationRuntime>>, crate::common::exception::BaseError> {
        match self.sys_operations.remove(id, query_tags, strategy) {
            RemoveOutcome::Removed(t) => Ok(Some(t)),
            RemoveOutcome::NotFound | RemoveOutcome::TagMismatch => {
                if skip_missing_tag {
                    Ok(None)
                } else {
                    Err(crate::common::exception::build_error(
                        crate::common::exception::StatusCode::SysOperationError,
                        format!("sysop '{}' not found or tag mismatch", id),
                    ))
                }
            }
        }
    }

    // ---- Agents ----

    /// Register an agent factory under its card id with `tag` (mirrors Java
    /// `addAgent(card, supplier, tag)`). `tag` may be empty for the global
    /// bucket.
    pub fn add_agent(&mut self, card: AgentCard, factory: AgentFactory, tag: &str) {
        let id = card.id().to_string();
        self.agents.add(&id, AgentEntry::new(card, factory), tag);
    }

    /// Get an agent entry by id + tag query (mirrors Java `getAgent(id, tag, strategy)`).
    pub fn get_agent(
        &self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
    ) -> Option<AgentEntry> {
        self.agents.get(id, query_tags, strategy).cloned()
    }

    /// Get an agent entry by id (any tag) - mirrors Java `getAgent(id)`
    /// (ALL strategy, empty query).
    pub fn get_agent_by_id(&self, id: &str) -> Option<AgentEntry> {
        self.agents.get_by_id(id).cloned()
    }

    /// Remove an agent by id + tag query (mirrors Java `removeAgent`).
    pub fn remove_agent(
        &mut self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
        skip_missing_tag: bool,
    ) -> Result<Option<AgentEntry>, crate::common::exception::BaseError> {
        match self.agents.remove(id, query_tags, strategy) {
            RemoveOutcome::Removed(e) => Ok(Some(e)),
            RemoveOutcome::NotFound | RemoveOutcome::TagMismatch => {
                if skip_missing_tag {
                    Ok(None)
                } else {
                    Err(crate::common::exception::build_error(
                        crate::common::exception::StatusCode::RunnerError,
                        format!("agent '{}' not found or tag mismatch", id),
                    ))
                }
            }
        }
    }

    /// List all registered agent ids.
    pub fn list_agents(&self) -> Vec<&str> {
        self.agents.list_ids()
    }

    // ---- Models (mirrors Java ResourceMgr model registry; dormant) --------
    //
    // `Model` is sunk to `models`, so the model-registry capability
    // lives in Rust per "全部 java 能力下沉 rust". No current Rust caller
    // (dormant); the Java facade methods (JNI) are deferred until a consumer
    // emerges (marshalling `Model` across JNI is non-trivial for an unused
    // registry). Java `addModel` takes a `Supplier<Model>` (lazy); Rust stores
    // an eager `Arc<Model>` - documented divergence (immaterial while dormant).

    /// Add a model under `id` + `tag` (mirrors Java `addModel`).
    pub fn add_model(&mut self, id: &str, model: Arc<Model>, tag: &str) {
        self.models.add(id, model, tag);
    }

    /// Get a model by id (any tag) - mirrors Java `getModel(id)`.
    pub fn get_model(&self, id: &str) -> Option<Arc<Model>> {
        self.models.get_by_id(id).cloned()
    }

    /// Get a model by id + tag query - mirrors Java `getModel(id, tag, strategy)`.
    pub fn get_model_with_tag(
        &self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
    ) -> Option<Arc<Model>> {
        self.models.get(id, query_tags, strategy).cloned()
    }

    /// Remove a model by id + tag query - mirrors Java `removeModel`.
    pub fn remove_model(
        &mut self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
        skip_missing_tag: bool,
    ) -> Result<Option<Arc<Model>>, BaseError> {
        remove_tagged_entry(
            &mut self.models,
            id,
            query_tags,
            strategy,
            skip_missing_tag,
            StatusCode::ParamError,
            "model",
        )
    }

    /// List all registered model ids.
    pub fn list_models(&self) -> Vec<&str> {
        self.models.list_ids()
    }

    // ---- Prompts (mirrors Java ResourceMgr prompt registry; dormant) ------
    //
    // `PromptTemplate` is sunk to `models::prompt_template`; dormant (no Rust
    // caller); Java facade (JNI) deferred (same rationale as models).

    /// Add a prompt template under `id` + `tag` (mirrors Java `addPrompt`).
    pub fn add_prompt(&mut self, id: &str, template: Arc<PromptTemplate>, tag: &str) {
        self.prompts.add(id, template, tag);
    }

    /// Get a prompt by id (any tag) - mirrors Java `getPrompt(id)`.
    pub fn get_prompt(&self, id: &str) -> Option<Arc<PromptTemplate>> {
        self.prompts.get_by_id(id).cloned()
    }

    /// Get a prompt by id + tag query - mirrors Java `getPrompt(id, tag, strategy)`.
    pub fn get_prompt_with_tag(
        &self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
    ) -> Option<Arc<PromptTemplate>> {
        self.prompts.get(id, query_tags, strategy).cloned()
    }

    /// Remove a prompt by id + tag query - mirrors Java `removePrompt`.
    pub fn remove_prompt(
        &mut self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
        skip_missing_tag: bool,
    ) -> Result<Option<Arc<PromptTemplate>>, BaseError> {
        remove_tagged_entry(
            &mut self.prompts,
            id,
            query_tags,
            strategy,
            skip_missing_tag,
            StatusCode::ParamError,
            "prompt",
        )
    }

    /// List all registered prompt ids.
    pub fn list_prompts(&self) -> Vec<&str> {
        self.prompts.list_ids()
    }

    // ---- Workflow cards (BLOCKED - engine retained in java per R-2/R-3) ---
    //
    // Java separates the workflow CARD metadata registry from the engine
    // execution. The engine is retained in java per R-2/R-3, and the
    // `WorkflowCard` metadata type is not sunk to Rust, so the card registry
    // is surfaced as a `ConfigError` stub (Rust is the single source of truth
    // that the capability is not yet sunk) rather than ported to a net-new
    // dormant type.

    /// Add a workflow card (BLOCKED).
    pub fn add_workflow(
        &mut self,
        _workflow: &serde_json::Value,
        _tag: &str,
    ) -> Result<(), BaseError> {
        Err(build_error(
            StatusCode::ConfigError,
            "workflow engine retained in java per R-2/R-3 (not sunk to rust core)",
        ))
    }

    /// Get a workflow card (BLOCKED).
    pub fn get_workflow(
        &self,
        _id: &str,
        _query_tags: &[String],
        _strategy: TagMatchStrategy,
    ) -> Result<(), BaseError> {
        Err(build_error(
            StatusCode::ConfigError,
            "workflow engine retained in java per R-2/R-3 (not sunk to rust core)",
        ))
    }

    /// Remove a workflow card (BLOCKED).
    pub fn remove_workflow(
        &mut self,
        _id: &str,
        _query_tags: &[String],
        _strategy: TagMatchStrategy,
        _skip_missing_tag: bool,
    ) -> Result<(), BaseError> {
        Err(build_error(
            StatusCode::ConfigError,
            "workflow engine retained in java per R-2/R-3 (not sunk to rust core)",
        ))
    }

}

// ---- Agent groups (teams) — 整块随 `multi_agent` 刀（§4.1）-----------------
//
// "Agent group" is the Java-facade name for a team; the metadata type is
// `TeamCard` (sunken with the multi_agent batch), so the three former
// `ConfigError` stubs became a real `TaggedRegistry<TeamEntry>` — the same
// shape as the `agents` slot, per the plan §9.1 writing precedent ("no
// net-new dormant types": only `TeamCard` + a team factory, both consumed
// by `Runner::run_agent_group*`).
//
// 单独 `impl` 块以便一次性 cfg（同下方 MCP 面）：关掉 `multi_agent` 后
// `Runner`/`ResourceMgr` 不再有团队面，L0/L1 出图。FFI 与集成测试走 `l2`/`full`。
#[cfg(feature = "multi_agent")]
impl ResourceMgr {
    /// Register a team factory under its card id with `tag` (mirrors Java
    /// `addAgentGroup(card, supplier, tag)` / Python `add_agent_team`).
    /// `tag` may be empty for the global bucket.
    pub fn add_agent_group(&mut self, card: TeamCard, factory: TeamFactory, tag: &str) {
        let id = card.id().to_string();
        self.teams.add(&id, TeamEntry::new(card, factory), tag);
    }

    /// Get a team entry by id + tag query (mirrors Java `getAgentGroup(id, …)`
    /// / Python `get_agent_team(team_id=…)`).
    pub fn get_agent_group(
        &self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
    ) -> Option<TeamEntry> {
        self.teams.get(id, query_tags, strategy).cloned()
    }

    /// Get a team entry by id (any tag) - mirrors Java `getAgentGroup(id)`
    /// (ALL strategy, empty query). This is what `Runner::run_agent_group*`
    /// resolves a `TeamRef::Id` through (Python `_prepare_base_team`).
    pub fn get_agent_group_by_id(&self, id: &str) -> Option<TeamEntry> {
        self.teams.get_by_id(id).cloned()
    }

    /// Remove a team by id + tag query (mirrors Java `removeAgentGroup` /
    /// Python `remove_agent_team`).
    pub fn remove_agent_group(
        &mut self,
        id: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
        skip_missing_tag: bool,
    ) -> Result<Option<TeamEntry>, BaseError> {
        match self.teams.remove(id, query_tags, strategy) {
            RemoveOutcome::Removed(e) => Ok(Some(e)),
            RemoveOutcome::NotFound | RemoveOutcome::TagMismatch => {
                if skip_missing_tag {
                    Ok(None)
                } else {
                    Err(build_error(
                        StatusCode::RunnerError,
                        format!("agent group '{}' not found or tag mismatch", id),
                    ))
                }
            }
        }
    }

    /// List all registered team ids.
    pub fn list_agent_groups(&self) -> Vec<&str> {
        self.teams.list_ids()
    }
}

// ---- MCP servers (mirrors Java ToolMgr + ResourceMgr MCP facade) ----
// 整块随 `tools-mcp` 刀（§4.2）：单独 `impl` 块以便一次性 cfg，关刀即全部出图。
#[cfg(feature = "tools-mcp")]
impl ResourceMgr {
    /// Composite MCP tool id: `serverId.serverName.toolName` (mirrors Java
    /// `ToolMgr.generateMcpToolId`).
    pub fn generate_mcp_tool_id(server_id: &str, server_name: &str, tool_name: &str) -> String {
        crate::tools::mcp::generate_mcp_tool_id(server_id, server_name, tool_name)
    }

    /// Add an MCP server: validate the config, create + connect a client, list
    /// its tools, wrap each into an [`McpTool`], register them under the tag,
    /// and store the server resource. Returns one result per server
    /// (Ok(server_id) / Error). Mirrors Java `ResourceMgr.addMcpServer` +
    /// `ToolMgr.addToolServer`.
    pub async fn add_mcp_server(
        &mut self,
        config: McpServerConfig,
        tag: &str,
        expiry_time: Option<f64>,
    ) -> Vec<Arc<dyn RResult<String>>> {
        let config = match normalize_identity(config) {
            Ok(config) => config,
            Err(e) => return vec![Arc::new(RError::new(e))],
        };
        let ct = config.client_type.as_str();
        if !matches!(ct, "sse" | "stdio" | "streamable_http")
            && !crate::tools::mcp::has_provider(ct)
        {
            return vec![Arc::new(RError::new(build_error(
                StatusCode::ResourceMcpServerParamInvalid,
                format!(
                    "param=client_type, reason=Unsupported MCP client type: {}",
                    ct
                ),
            )))];
        }
        if expiry_time.map(|e| e <= 0.0).unwrap_or(false) {
            return vec![Arc::new(RError::new(build_error(
                StatusCode::ResourceMcpServerParamInvalid,
                "param=expire_time, reason=expire time <= 0",
            )))];
        }
        if let Some(existing) = self.mcp_server_resources.get(&config.server_id) {
            if same_connection_config(&existing.config, &config) {
                log::info!(
                    "MCP server {} already registered with same config (idempotent add)",
                    config.server_id
                );
            }
            return vec![Arc::new(RError::new(build_error(
                StatusCode::ResourceMcpServerAddError,
                format!(
                    "server_config={}, reason=server_id is already exist with a different config",
                    config.server_id
                ),
            )))];
        }
        let server_id = config.server_id.clone();
        match self.inner_add_mcp_server(config, tag, expiry_time).await {
            Ok(sid) => {
                log::info!("add mcp server succeed, serverId={}", sid);
                vec![Arc::new(ROk::new(sid))]
            }
            Err(e) => {
                log::error!("add mcp server failed, serverId={}: {}", server_id, e);
                vec![Arc::new(RError::new(e))]
            }
        }
    }

    async fn inner_add_mcp_server(
        &mut self,
        config: McpServerConfig,
        tag: &str,
        expiry_time: Option<f64>,
    ) -> Result<String, BaseError> {
        let (client, task_client) = create_client_with_task_view(config.clone())?;
        // Contract: every SdkMcpClient creation path must install the
        // reconnect hook here (java defaultOnReconnect marks a reconnected
        // server's tools stale so they get re-listed on next use).
        let mgr = super::runner::Runner::global();
        client
            .set_reconnect_hook(Some(Arc::new(move |server_id: String| {
                let mgr = Arc::clone(&mgr);
                tokio::spawn(async move {
                    let mut guard = mgr.write().await;
                    guard.mark_mcp_tool_server_needs_refresh(&server_id);
                });
            })))
            .await;
        let connected = client.connect(1, NO_TIMEOUT).await.map_err(|e| {
            build_error(
                StatusCode::ResourceMcpServerConnectionError,
                format!("server_config={}, reason={}", config.server_id, e),
            )
        })?;
        if !connected {
            return Err(build_error(
                StatusCode::ResourceMcpServerConnectionError,
                format!(
                    "server_config={}, reason=connect returned false",
                    config.server_id
                ),
            ));
        }
        let tool_ids = self
            .inner_refresh_mcp_tools(&client, task_client.as_ref(), &config, tag)
            .await
            .map_err(|e| {
                build_error(
                    StatusCode::ResourceMcpServerAddError,
                    format!("server_config, reason={}", e),
                )
            })?;
        let server_id = config.server_id.clone();
        let server_name = config.server_name.clone();
        self.mcp_server_name_to_ids
            .entry(server_name)
            .or_default()
            .push(server_id.clone());
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        self.mcp_server_resources.insert(
            server_id.clone(),
            McpServerResource {
                config,
                client,
                task_client,
                tool_ids,
                last_update_time: now,
                expiry_time,
                needs_refresh: false,
            },
        );
        Ok(server_id)
    }

    /// List tools from the client, wrap each into an [`McpTool`] keyed by the
    /// composite id, and register under `tag`. Returns the tool ids.
    /// Mirrors Java `ToolMgr.innerRefreshMcpTools`.
    async fn inner_refresh_mcp_tools(
        &mut self,
        client: &Arc<dyn McpClient>,
        task_client: Option<&Arc<dyn McpTaskClientCapabilities>>,
        config: &McpServerConfig,
        tag: &str,
    ) -> Result<Vec<String>, BaseError> {
        let cards = client.list_tools(NO_TIMEOUT).await.map_err(|e| {
            build_error(
                StatusCode::ResourceMcpServerRefreshError,
                format!("server_id={}, reason={}", config.server_id, e),
            )
        })?;
        let mut tool_ids = Vec::with_capacity(cards.len());
        for mut card in cards {
            let tool_id =
                Self::generate_mcp_tool_id(&config.server_id, &config.server_name, card.name());
            // Java `ToolMgr.innerRefreshMcpTools` sets the composite id on the
            // card before wrapping; registry-backed taskSupport lookup in
            // `McpTaskToolCards.upgrade` depends on it.
            card.base.id = tool_id.clone();
            let mcp_tool = McpTool::new(
                client.clone(),
                card,
                tool_id.clone(),
                task_client.cloned(),
            );
            self.add_tool_with_id(&tool_id, Arc::new(mcp_tool), tag);
            tool_ids.push(tool_id);
        }
        Ok(tool_ids)
    }

    /// Mark an MCP server as needing a tool-list refresh after a transport
    /// reconnect (mirrors Java `ResourceMgr.markMcpToolServerNeedsRefresh`).
    pub fn mark_mcp_tool_server_needs_refresh(&mut self, server_id: &str) {
        if let Some(resource) = self.mcp_server_resources.get_mut(server_id) {
            resource.needs_refresh = true;
            log::debug!("MCP server needs refresh: serverId={server_id}");
        }
    }

    /// Whether an MCP server is flagged for refresh (consumed by callers).
    pub fn mcp_tool_server_needs_refresh(&self, server_id: &str) -> bool {
        self.mcp_server_resources
            .get(server_id)
            .map(|r| r.needs_refresh)
            .unwrap_or(false)
    }

    /// Resolve server ids to operate on: prefer an explicit `server_id`, else
    /// fall back to all ids registered under `server_name`.
    fn resolve_mcp_server_ids(
        &self,
        server_id: Option<&str>,
        server_name: Option<&str>,
    ) -> Vec<String> {
        if let Some(sid) = server_id {
            if !sid.is_empty() {
                return vec![sid.to_string()];
            }
        }
        if let Some(sname) = server_name {
            if !sname.is_empty() {
                return self
                    .mcp_server_name_to_ids
                    .get(sname)
                    .cloned()
                    .unwrap_or_default();
            }
        }
        Vec::new()
    }

    /// Remove MCP server(s) by id or name: disconnect the client (best-effort),
    /// drop their tools, and untrack the server. Returns one result per server.
    /// Mirrors Java `ResourceMgr.removeMcpServer` + `ToolMgr.removeToolServer`.
    pub async fn remove_mcp_server(
        &mut self,
        server_id: Option<&str>,
        server_name: Option<&str>,
        tag: &[String],
        strategy: TagMatchStrategy,
        skip_missing: bool,
    ) -> Vec<Arc<dyn RResult<String>>> {
        let server_ids = self.resolve_mcp_server_ids(server_id, server_name);
        let mut results: Vec<Arc<dyn RResult<String>>> = Vec::with_capacity(server_ids.len());
        for sid in server_ids {
            match self.mcp_server_resources.remove(&sid) {
                None => {
                    if !skip_missing {
                        results.push(Arc::new(RError::new(build_error(
                            StatusCode::ResourceMcpServerRemoveError,
                            format!("server_id={}, reason=server is not exist", sid),
                        ))));
                    }
                }
                Some(resource) => {
                    let _ = resource.client.disconnect(NO_TIMEOUT).await;
                    for tool_id in &resource.tool_ids {
                        let _ = self.tools.remove(tool_id, tag, strategy);
                    }
                    let sname = resource.config.server_name.clone();
                    if let Some(ids) = self.mcp_server_name_to_ids.get_mut(&sname) {
                        ids.retain(|x| x != &sid);
                        if ids.is_empty() {
                            self.mcp_server_name_to_ids.remove(&sname);
                        }
                    }
                    results.push(Arc::new(ROk::new(sid)));
                }
            }
        }
        results
    }

    /// Refresh an MCP server's tool list. Currently a stub returning empty
    /// (mirrors Java `ResourceMgr.refreshMcpServer`, which is also a stub).
    pub async fn refresh_mcp_server(
        &mut self,
        _server_id: Option<&str>,
        _server_name: Option<&str>,
        _tag: &[String],
        _strategy: TagMatchStrategy,
        _should_ignore_exception: bool,
        _should_skip_missing_tag: bool,
    ) -> Vec<Arc<dyn RResult<String>>> {
        Vec::new()
    }

    /// Get a single MCP tool by name + server id (mirrors `ToolMgr.getMcpTool`).
    pub fn get_mcp_tool(&self, tool_name: &str, server_id: &str) -> Option<Arc<dyn Tool>> {
        let resource = self.mcp_server_resources.get(server_id)?;
        let tool_id =
            Self::generate_mcp_tool_id(server_id, &resource.config.server_name, tool_name);
        self.tools.get_by_id(&tool_id).cloned()
    }

    /// Get all tools for an MCP server (mirrors `ToolMgr.getMcpTools`).
    pub fn get_mcp_tools(&self, server_id: &str) -> Vec<Arc<dyn Tool>> {
        match self.mcp_server_resources.get(server_id) {
            None => Vec::new(),
            Some(resource) => resource
                .tool_ids
                .iter()
                .filter_map(|id| self.tools.get_by_id(id).cloned())
                .collect(),
        }
    }

    /// Get tool infos for MCP tools by name + server (mirrors
    /// `ResourceMgr.getMcpToolInfos`). When `tool_names` is empty, returns
    /// infos for all tools on the server.
    pub fn get_mcp_tool_infos(&self, tool_names: &[String], server_id: &str) -> Vec<ToolInfo> {
        let resource = match self.mcp_server_resources.get(server_id) {
            None => return Vec::new(),
            Some(r) => r,
        };
        let target_ids: Vec<String> = if tool_names.is_empty() {
            resource.tool_ids.clone()
        } else {
            tool_names
                .iter()
                .map(|n| Self::generate_mcp_tool_id(server_id, &resource.config.server_name, n))
                .collect()
        };
        let mut out = Vec::with_capacity(target_ids.len());
        for id in target_ids {
            if let Some(tool) = self.tools.get_by_id(&id) {
                out.push(tool.card().tool_info());
            }
        }
        out
    }

    /// List resources exposed by an MCP server (mirrors `ToolMgr.listMcpResources`).
    pub async fn list_mcp_resources(
        &self,
        server_id: &str,
    ) -> Result<Vec<serde_json::Value>, BaseError> {
        let resource = self.mcp_server_resources.get(server_id).ok_or_else(|| {
            build_error(
                StatusCode::ResourceMcpToolGetError,
                format!("server_id={}, reason=MCP server not found", server_id),
            )
        })?;
        resource.client.list_resources(NO_TIMEOUT).await
    }

    /// Read one resource by URI from an MCP server (mirrors `ToolMgr.readMcpResource`).
    pub async fn read_mcp_resource(
        &self,
        server_id: &str,
        uri: &str,
    ) -> Result<Vec<serde_json::Value>, BaseError> {
        let resource = self.mcp_server_resources.get(server_id).ok_or_else(|| {
            build_error(
                StatusCode::ResourceMcpToolGetError,
                format!("server_id={}, reason=MCP server not found", server_id),
            )
        })?;
        resource.client.read_resource(uri, NO_TIMEOUT).await
    }

    /// All registered MCP server ids.
    pub fn list_mcp_servers(&self) -> Vec<&str> {
        self.mcp_server_resources
            .keys()
            .map(|s| s.as_str())
            .collect()
    }

    /// Disconnect all MCP clients and clear the MCP registries (mirrors the
    /// MCP portion of `ToolMgr.release`).
    pub async fn release_mcp_servers(&mut self) {
        let resources: Vec<McpServerResource> =
            self.mcp_server_resources.drain().map(|(_, v)| v).collect();
        for resource in &resources {
            let _ = resource.client.disconnect(NO_TIMEOUT).await;
        }
        for resource in &resources {
            for id in &resource.tool_ids {
                let _ = self.tools.remove(id, &[], TagMatchStrategy::All);
            }
        }
        self.mcp_server_name_to_ids.clear();
    }
}

impl ResourceMgr {
    /// Clear all in-memory registries (mirrors Java `ResourceMgr.release()`).
    ///
    /// Java `release()` clears the resource registry + tag manager + id->card
    /// map + the MCP refresh bookkeeping; it does NOT touch the live MCP client
    /// map (`mcpServerResources`) - that is [`release_mcp_servers`], which
    /// awaits `client.disconnect()` before dropping. Mirroring that here: only
    /// the `TaggedRegistry`s (tools / sys_operations / agents / teams) are
    /// cleared, never `mcp_server_resources` (dropping an `Arc<McpClient>`
    /// without `disconnect()` would leak the connection).
    pub fn release(&mut self) {
        self.tools.clear();
        self.sys_operations.clear();
        self.agents.clear();
        #[cfg(feature = "multi_agent")]
        self.teams.clear();
        self.models.clear();
        self.prompts.clear();
    }
}

impl Default for ResourceMgr {
    fn default() -> Self {
        Self::new()
    }
}


/// Tool-view port impl — lets `global_resource_registry::tools` serve the
/// same `ResourceMgr` instance without callers depending on `runner`.
impl crate::global_resource_registry::GlobalToolRegistry for ResourceMgr {
    fn get_tool(&self, name: &str) -> Option<Arc<dyn Tool>> {
        ResourceMgr::get_tool(self, name)
    }

    fn get_tool_with_tag(
        &self,
        name: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
    ) -> Option<Arc<dyn Tool>> {
        ResourceMgr::get_tool_with_tag(self, name, query_tags, strategy)
    }

    #[cfg(feature = "tools-mcp")]
    fn get_mcp_tool(&self, tool_name: &str, server_id: &str) -> Option<Arc<dyn Tool>> {
        ResourceMgr::get_mcp_tool(self, tool_name, server_id)
    }

    fn add_tool_with_tag(&mut self, tool: Arc<dyn Tool>, tag: &str) {
        ResourceMgr::add_tool_with_tag(self, tool, tag)
    }
}

/// Model-view port impl — lets `global_resource_registry::models` serve the
/// same `ResourceMgr` instance without callers depending on `runner`
/// (workflow's LLM components resolve `model_id` through the port).
impl crate::global_resource_registry::GlobalModelRegistry for ResourceMgr {
    fn get_model(&self, id: &str) -> Option<Arc<crate::models::model::Model>> {
        ResourceMgr::get_model(self, id)
    }
}

/// Agent-view port impl — the multi_agent registration/resolution面. Same
/// `ResourceMgr`, third view: `add_agent` writes the `agents` slot,
/// `get_agent` builds an instance out of the stored card + factory (Python
/// `ResourceMgr.get_agent` is likewise the "give me an agent instance" path).
impl crate::global_resource_registry::GlobalAgentRegistry for ResourceMgr {
    fn add_agent(&mut self, card: AgentCard, factory: AgentFactory, tag: &str) {
        ResourceMgr::add_agent(self, card, factory, tag)
    }

    fn get_agent(&self, id: &str) -> Option<Box<dyn BaseAgent>> {
        ResourceMgr::get_agent_by_id(self, id).map(|entry| entry.build())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::schema::BaseCard;
    use crate::tools::function::LocalFunction;
    use crate::tools::tool_card::ToolCard;
    use crate::agent_base::ability::BaseAbilityManager;
    use crate::agent_base::prompt_builder::SystemPromptBuilder;
    use crate::agent_base::rail::AgentRail;
    use async_trait::async_trait;
    use futures::Stream;
    use std::pin::Pin;

    use crate::models::ModelClientConfig;
    use crate::tools::mcp::{
        register_provider, McpClient, McpClientProvider, McpToolCard, McpToolResult,
    };
    use crate::session::session::Session;
    use crate::session::stream::OutputSchema;
    use std::sync::Once;

    // ---- Model / prompt registries (1f) ----

    fn test_model() -> Arc<Model> {
        // OpenAI provider builds without connecting (client construction is
        // lazy); sufficient for registry round-trip tests.
        let cc = ModelClientConfig::new("OpenAI", "key", "https://x/v1");
        Arc::new(Model::new(cc, None).expect("model build"))
    }

    #[test]
    fn model_registry_add_get_remove_roundtrip() {
        let mut mgr = ResourceMgr::new();
        let m = test_model();
        mgr.add_model("gpt-x", m.clone(), "prod");
        assert_eq!(mgr.list_models(), vec!["gpt-x"]);
        assert!(mgr.get_model("gpt-x").is_some());
        assert!(mgr
            .get_model_with_tag("gpt-x", &["prod".to_string()], TagMatchStrategy::All)
            .is_some());
        assert!(mgr
            .get_model_with_tag("gpt-x", &["dev".to_string()], TagMatchStrategy::All)
            .is_none());
        let removed =
            mgr.remove_model("gpt-x", &["prod".to_string()], TagMatchStrategy::All, false);
        assert!(removed.is_ok());
        assert!(mgr.get_model("gpt-x").is_none());
    }

    #[test]
    fn model_registry_remove_missing_errors_without_skip() {
        let mut mgr = ResourceMgr::new();
        // Model isn't Debug, so avoid `.unwrap_err()` (which would require the
        // Ok variant Option<Arc<Model>>: Debug); match the error out instead.
        let err = match mgr.remove_model("nope", &[], TagMatchStrategy::All, false) {
            Err(e) => e,
            Ok(_) => panic!("expected error for missing model"),
        };
        assert_eq!(err.status(), StatusCode::ParamError);
        // skip_missing_tag=true -> Ok(None), no error
        assert!(mgr
            .remove_model("nope", &[], TagMatchStrategy::All, true)
            .unwrap()
            .is_none());
    }

    #[test]
    fn prompt_registry_add_get_remove_roundtrip() {
        let mut mgr = ResourceMgr::new();
        let tpl = Arc::new(PromptTemplate::new("hello {name}"));
        mgr.add_prompt("greet", tpl, "v1");
        assert_eq!(mgr.list_prompts(), vec!["greet"]);
        let got = mgr.get_prompt("greet").expect("prompt present");
        assert_eq!(got.content(), "hello {name}");
        assert!(mgr
            .get_prompt_with_tag("greet", &["v1".to_string()], TagMatchStrategy::All)
            .is_some());
        assert!(mgr
            .remove_prompt("greet", &["v1".to_string()], TagMatchStrategy::All, false)
            .is_ok());
        assert!(mgr.get_prompt("greet").is_none());
    }

    #[test]
    fn blocked_workflow_stubs_return_config_error() {
        let mut mgr = ResourceMgr::new();
        let v = serde_json::Value::Null;
        assert_eq!(
            mgr.add_workflow(&v, "").unwrap_err().status(),
            StatusCode::ConfigError
        );
        assert_eq!(
            mgr.get_workflow("wf", &[], TagMatchStrategy::All)
                .unwrap_err()
                .status(),
            StatusCode::ConfigError
        );
        assert_eq!(
            mgr.remove_workflow("wf", &[], TagMatchStrategy::All, false)
                .unwrap_err()
                .status(),
            StatusCode::ConfigError
        );
    }

    // ---- Agent groups (teams) — M21 -------------------------------------

    /// A team whose `invoke`/`stream` are never reached by the registry tests
    /// (only `build()` is exercised); it exists to prove the registry hands
    /// back a live `Box<dyn BaseTeam>`.
    struct RegistryStubTeam {
        core: crate::multi_agent::TeamCore,
    }

    impl RegistryStubTeam {
        fn new(card: crate::multi_agent::schema::TeamCard) -> Self {
            Self {
                core: crate::multi_agent::TeamCore::new(card),
            }
        }
    }

    #[async_trait::async_trait]
    impl BaseTeam for RegistryStubTeam {
        fn core(&self) -> &crate::multi_agent::TeamCore {
            &self.core
        }

        fn core_mut(&mut self) -> &mut crate::multi_agent::TeamCore {
            &mut self.core
        }

        async fn invoke(
            &mut self,
            _message: serde_json::Value,
            _session: Option<Arc<crate::session::TeamSession>>,
        ) -> Result<serde_json::Value, BaseError> {
            Ok(serde_json::json!({ "built": true }))
        }

        fn stream(
            self: Box<Self>,
            _message: serde_json::Value,
            _session: Option<Arc<crate::session::TeamSession>>,
        ) -> std::pin::Pin<Box<dyn futures::Stream<Item = serde_json::Value> + Send>> {
            Box::pin(futures::stream::empty())
        }
    }

    fn team_factory(card: crate::multi_agent::schema::TeamCard) -> TeamFactory {
        Arc::new(move || Box::new(RegistryStubTeam::new(card.clone())) as Box<dyn BaseTeam>)
    }

    fn team_card(id: &str, name: &str) -> crate::multi_agent::schema::TeamCard {
        crate::multi_agent::schema::TeamCard::new(id, name, "test group")
    }

    #[test]
    fn agent_group_registry_add_get_and_build() {
        let mut mgr = ResourceMgr::new();
        mgr.add_agent_group(
            team_card("g1", "Group One"),
            team_factory(team_card("g1", "Group One")),
            "",
        );

        let entry = mgr
            .get_agent_group("g1", &[], TagMatchStrategy::All)
            .expect("registered under its card id");
        assert_eq!(entry.card.id(), "g1");
        assert_eq!(entry.card.name(), "Group One");
        // The factory was handed the same card, so the built team's id (=
        // card name, Python `self.team_id = card.name`) matches.
        assert_eq!(entry.build().team_id(), "Group One");
        assert_eq!(
            mgr.get_agent_group_by_id("g1")
                .map(|e| e.card.id().to_string()),
            Some("g1".to_string())
        );
        assert_eq!(mgr.list_agent_groups(), vec!["g1"]);
    }

    #[test]
    fn agent_group_registry_tag_query_filters() {
        let mut mgr = ResourceMgr::new();
        mgr.add_agent_group(
            team_card("g2", "Group Two"),
            team_factory(team_card("g2", "Group Two")),
            "v1",
        );

        assert!(mgr
            .get_agent_group("g2", &["v1".to_string()], TagMatchStrategy::All)
            .is_some());
        assert!(mgr
            .get_agent_group("g2", &["v2".to_string()], TagMatchStrategy::All)
            .is_none());
        // `get_agent_group_by_id` ignores tags (empty query, ALL).
        assert!(mgr.get_agent_group_by_id("g2").is_some());
    }

    #[test]
    fn agent_group_registry_remove_and_skip_missing() {
        let mut mgr = ResourceMgr::new();
        mgr.add_agent_group(
            team_card("g3", "Group Three"),
            team_factory(team_card("g3", "Group Three")),
            "",
        );

        let removed = mgr
            .remove_agent_group("g3", &[], TagMatchStrategy::All, false)
            .expect("removed");
        assert_eq!(
            removed.map(|e| e.card.id().to_string()),
            Some("g3".to_string())
        );
        assert!(mgr.get_agent_group_by_id("g3").is_none());

        // Gone now: `skip_missing_tag=false` errors (RunnerError, mirroring
        // `remove_agent`), `true` is a silent `None`.
        let error = mgr
            .remove_agent_group("g3", &[], TagMatchStrategy::All, false)
            .err()
            .expect("gone now");
        assert_eq!(error.status(), StatusCode::RunnerError);
        assert!(mgr
            .remove_agent_group("g3", &[], TagMatchStrategy::All, true)
            .expect("skip")
            .is_none());
    }

    #[test]
    fn release_clears_the_agent_group_registry() {
        let mut mgr = ResourceMgr::new();
        mgr.add_agent_group(
            team_card("g4", "Group Four"),
            team_factory(team_card("g4", "Group Four")),
            "",
        );
        assert!(!mgr.list_agent_groups().is_empty());
        mgr.release();
        assert!(mgr.list_agent_groups().is_empty());
    }

    #[test]
    fn release_clears_model_and_prompt_registries() {
        let mut mgr = ResourceMgr::new();
        mgr.add_model("m1", test_model(), "");
        mgr.add_prompt("p1", Arc::new(PromptTemplate::new("x")), "");
        assert!(!mgr.list_models().is_empty());
        assert!(!mgr.list_prompts().is_empty());
        mgr.release();
        assert!(mgr.list_models().is_empty());
        assert!(mgr.list_prompts().is_empty());
    }

    // ---- TaggedRegistry unit tests (T = String) ----

    #[test]
    fn tagged_registry_add_and_get_by_id() {
        let mut reg: TaggedRegistry<String> = TaggedRegistry::new();
        reg.add("a", "v1".to_string(), "t1");
        assert_eq!(reg.get_by_id("a"), Some(&"v1".to_string()));
        assert!(reg.contains_id("a"));
        assert!(!reg.contains_id("b"));
    }

    #[test]
    fn tagged_registry_empty_query_matches_any() {
        let mut reg: TaggedRegistry<String> = TaggedRegistry::new();
        reg.add("a", "v1".to_string(), "t1");
        assert_eq!(
            reg.get("a", &[], TagMatchStrategy::All),
            Some(&"v1".to_string())
        );
        assert_eq!(
            reg.get("a", &[], TagMatchStrategy::Any),
            Some(&"v1".to_string())
        );
    }

    #[test]
    fn tagged_registry_accumulates_tags_on_re_add() {
        let mut reg: TaggedRegistry<String> = TaggedRegistry::new();
        reg.add("a", "v1".to_string(), "t1");
        reg.add("a", "v2".to_string(), "t2");
        // value replaced, tags accumulated
        assert_eq!(reg.get_by_id("a"), Some(&"v2".to_string()));
        let mut tags = reg.tags_of("a");
        tags.sort();
        assert_eq!(tags, vec!["t1".to_string(), "t2".to_string()]);
    }

    #[test]
    fn tagged_registry_get_with_tag_strategy() {
        let mut reg: TaggedRegistry<String> = TaggedRegistry::new();
        reg.add("a", "v1".to_string(), "t1");
        reg.add("a", "v1".to_string(), "t2");
        // resource has {t1,t2}; query [t1] under ALL matches (t1 present)
        assert_eq!(
            reg.get("a", &["t1".to_string()], TagMatchStrategy::All),
            Some(&"v1".to_string())
        );
        // query [t1,t3] under ALL fails (t3 missing)
        assert_eq!(
            reg.get(
                "a",
                &["t1".to_string(), "t3".to_string()],
                TagMatchStrategy::All
            ),
            None
        );
        // query [t1,t3] under ANY matches (t1 present)
        assert_eq!(
            reg.get(
                "a",
                &["t1".to_string(), "t3".to_string()],
                TagMatchStrategy::Any
            ),
            Some(&"v1".to_string())
        );
    }

    #[test]
    fn tagged_registry_remove_outcomes() {
        let mut reg: TaggedRegistry<String> = TaggedRegistry::new();
        reg.add("a", "v1".to_string(), "t1");
        // mismatch
        assert_eq!(
            reg.remove("a", &["nope".to_string()], TagMatchStrategy::All),
            RemoveOutcome::TagMismatch
        );
        // still present
        assert!(reg.contains_id("a"));
        // unconditional remove
        assert_eq!(
            reg.remove("a", &[], TagMatchStrategy::All),
            RemoveOutcome::Removed("v1".to_string())
        );
        // now gone
        assert_eq!(
            reg.remove("a", &[], TagMatchStrategy::All),
            RemoveOutcome::NotFound
        );
    }

    // ---- ResourceMgr tool/sysop tests (existing behavior preserved) ----

    #[test]
    fn resource_mgr_new_empty() {
        let mgr = ResourceMgr::new();
        assert!(mgr.list_tools().is_empty());
        assert!(mgr.list_agents().is_empty());
    }

    #[test]
    fn resource_mgr_add_tool() {
        let mut mgr = ResourceMgr::new();
        let card = ToolCard::new("t1", "search", "search the web");
        let func = LocalFunction::new(card, |_inputs| Ok(serde_json::json!({"result": "ok"})));
        mgr.add_tool(std::sync::Arc::new(func), false);
        assert_eq!(mgr.list_tools().len(), 1);
        assert!(mgr.get_tool("search").is_some());
    }

    #[test]
    fn resource_mgr_get_tool_missing() {
        let mgr = ResourceMgr::new();
        assert!(mgr.get_tool("missing").is_none());
    }

    #[test]
    fn resource_mgr_add_sys_operation() {
        let mut mgr = ResourceMgr::new();
        let card = SysOperationCard::new(
            crate::sys_operation::card::OperationMode::Local,
            serde_json::json!({"work_dir": "/tmp"}),
        );
        let id = card.id.clone();
        mgr.add_sys_operation(card);
        assert!(mgr.get_sys_operation(&id).is_some());
    }

    #[test]
    fn resource_mgr_get_sys_operation_missing() {
        let mgr = ResourceMgr::new();
        assert!(mgr.get_sys_operation("nope").is_none());
    }

    // ---- Tagged tool/sysop removal ----

    #[test]
    fn resource_mgr_remove_tool_by_tag() {
        let mut mgr = ResourceMgr::new();
        let card = ToolCard::new("t1", "ask_user", "ask");
        let func = LocalFunction::new(card, |_inputs| Ok(serde_json::json!({})));
        mgr.add_tool_with_tag(Arc::new(func), "agent-1");
        // mismatched tag, skip=true -> Ok(None), tool remains
        assert!(mgr
            .remove_tool(
                "ask_user",
                &["other".to_string()],
                TagMatchStrategy::All,
                true
            )
            .unwrap()
            .is_none());
        assert!(mgr.get_tool("ask_user").is_some());
        // matching tag -> removed
        assert!(mgr
            .remove_tool(
                "ask_user",
                &["agent-1".to_string()],
                TagMatchStrategy::All,
                true
            )
            .unwrap()
            .is_some());
        assert!(mgr.get_tool("ask_user").is_none());
    }

    #[test]
    fn resource_mgr_remove_tool_skip_false_errors_on_missing() {
        let mut mgr = ResourceMgr::new();
        let res = mgr.remove_tool("ghost", &[], TagMatchStrategy::All, false);
        assert!(res.is_err());
    }

    #[test]
    fn resource_mgr_remove_sys_operation_skip_true() {
        let mut mgr = ResourceMgr::new();
        let card = SysOperationCard::new(
            crate::sys_operation::card::OperationMode::Local,
            serde_json::json!({"work_dir": "/tmp"}),
        );
        let id = card.id.clone();
        mgr.add_sys_operation_with_tag(card, "t1");
        // mismatched tag, skip=true -> Ok(None)
        assert!(mgr
            .remove_sys_operation(&id, &["nope".to_string()], TagMatchStrategy::All, true)
            .unwrap()
            .is_none());
        // matching tag -> removed
        assert!(mgr
            .remove_sys_operation(&id, &["t1".to_string()], TagMatchStrategy::All, true)
            .unwrap()
            .is_some());
        assert!(mgr.get_sys_operation(&id).is_none());
    }

    // ---- Agent registry tests ----

    struct DummyAgent {
        card: AgentCard,
        ability: BaseAbilityManager,
        prompt: SystemPromptBuilder,
    }

    impl DummyAgent {
        fn new(id: &str) -> Self {
            Self {
                card: AgentCard::new(id, id, "dummy"),
                ability: BaseAbilityManager::new(),
                prompt: SystemPromptBuilder::new(),
            }
        }
    }

    #[async_trait]
    impl BaseAgent for DummyAgent {
        fn card(&self) -> &AgentCard {
            &self.card
        }
        fn ability_manager(&self) -> &BaseAbilityManager {
            &self.ability
        }
        fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
            &mut self.ability
        }
        fn prompt_builder(&self) -> &SystemPromptBuilder {
            &self.prompt
        }
        fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
            &mut self.prompt
        }
        async fn register_rail(
            &mut self,
            _rail: Box<dyn AgentRail>,
        ) -> Result<(), crate::common::exception::BaseError> {
            Ok(())
        }
        async fn invoke(
            &mut self,
            _inputs: serde_json::Value,
            _session: Option<Session>,
        ) -> Result<serde_json::Value, crate::common::exception::BaseError> {
            Ok(serde_json::json!({"dummy": true}))
        }
        fn stream(
            self: Box<Self>,
            _inputs: serde_json::Value,
            _session: Option<Session>,
        ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
            drop(self);
            Box::pin(futures::stream::empty())
        }
    }

    fn dummy_factory(id: &str) -> AgentFactory {
        let id = id.to_string();
        Arc::new(move || Box::new(DummyAgent::new(&id)) as Box<dyn BaseAgent>)
    }

    #[test]
    fn resource_mgr_add_and_get_agent() {
        let mut mgr = ResourceMgr::new();
        let card = AgentCard::new("agent-1", "Agent One", "desc");
        mgr.add_agent(card, dummy_factory("agent-1"), "t1");
        // get by id (any tag)
        let e = mgr.get_agent_by_id("agent-1").expect("agent present");
        assert_eq!(e.card.id(), "agent-1");
        // get by matching tag
        assert!(mgr
            .get_agent("agent-1", &["t1".to_string()], TagMatchStrategy::All)
            .is_some());
        // get by mismatched tag -> None
        assert!(mgr
            .get_agent("agent-1", &["other".to_string()], TagMatchStrategy::All)
            .is_none());
    }

    #[test]
    fn resource_mgr_remove_agent() {
        let mut mgr = ResourceMgr::new();
        let card = AgentCard::new("agent-2", "Agent Two", "desc");
        mgr.add_agent(card, dummy_factory("agent-2"), "t1");
        // mismatched tag, skip=true -> Ok(None), agent remains
        assert!(mgr
            .remove_agent(
                "agent-2",
                &["nope".to_string()],
                TagMatchStrategy::All,
                true
            )
            .unwrap()
            .is_none());
        assert!(mgr.get_agent_by_id("agent-2").is_some());
        // matching tag -> removed
        assert!(mgr
            .remove_agent("agent-2", &["t1".to_string()], TagMatchStrategy::All, true)
            .unwrap()
            .is_some());
        assert!(mgr.get_agent_by_id("agent-2").is_none());
    }

    #[test]
    fn resource_mgr_remove_agent_skip_false_errors() {
        let mut mgr = ResourceMgr::new();
        assert!(mgr
            .remove_agent("ghost", &[], TagMatchStrategy::All, false)
            .is_err());
    }

    #[test]
    fn agent_entry_build_produces_instance() {
        let entry = AgentEntry::new(AgentCard::new("x", "X", "d"), dummy_factory("x"));
        let agent = entry.build();
        assert_eq!(agent.card().id(), "x");
    }

    // ---- MCP registry tests ----

    struct MockMcpClient {
        server_path: String,
    }

    #[async_trait]
    impl McpClient for MockMcpClient {
        async fn connect(&self, _retry_times: u32, _timeout: f32) -> Result<bool, BaseError> {
            Ok(true)
        }
        async fn disconnect(&self, _timeout: f32) -> Result<bool, BaseError> {
            Ok(true)
        }
        async fn list_tools(&self, _timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
            Ok(vec![
                McpToolCard {
                    base: BaseCard::with_id("", "search", "mock search"),
                    server_name: "mock".to_string(),
                    server_id: "mock".to_string(),
                    input_params: serde_json::json!({"type": "object"}),
                },
                McpToolCard {
                    base: BaseCard::with_id("", "calc", "mock calc"),
                    server_name: "mock".to_string(),
                    server_id: "mock".to_string(),
                    input_params: serde_json::json!({"type": "object"}),
                },
            ])
        }
        async fn call_tool(
            &self,
            tool_name: &str,
            _arguments: &serde_json::Value,
            _timeout: f32,
        ) -> Result<McpToolResult, BaseError> {
            Ok(McpToolResult::Text(format!("result for {}", tool_name)))
        }
        fn server_path(&self) -> &str {
            &self.server_path
        }
    }

    struct MockMcpProvider;
    impl McpClientProvider for MockMcpProvider {
        fn type_name(&self) -> &str {
            "test_mock_mcp_v1"
        }
        fn create(
            &self,
            config: McpServerConfig,
        ) -> Result<crate::tools::mcp::McpClientViews, BaseError> {
            Ok((
                Arc::new(MockMcpClient {
                    server_path: config.server_path,
                }),
                None,
            ))
        }
    }

    fn ensure_mock_mcp_provider() {
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            register_provider(Arc::new(MockMcpProvider));
        });
    }

    fn mock_mcp_config(id: &str) -> McpServerConfig {
        McpServerConfig {
            server_id: id.to_string(),
            server_name: "mock".to_string(),
            server_path: "/mock".to_string(),
            client_type: "test_mock_mcp_v1".to_string(),
            params: HashMap::new(),
            auth_headers: HashMap::new(),
            auth_query_params: HashMap::new(),
            verify_ssl: true,
            ssl_cert: None,
        }
    }

    #[tokio::test]
    async fn mcp_add_server_registers_tools() {
        ensure_mock_mcp_provider();
        let mut mgr = ResourceMgr::new();
        let results = mgr
            .add_mcp_server(mock_mcp_config("srv-1"), "tag-1", None)
            .await;
        assert_eq!(results.len(), 1);
        assert!(results[0].is_ok());
        assert_eq!(mgr.list_tools().len(), 2);
        assert_eq!(mgr.list_mcp_servers().len(), 1);
        // tool is addressable by composite id and invokes through the mock client
        let tool = mgr.get_mcp_tool("search", "srv-1").expect("tool found");
        let result = tool.invoke(serde_json::json!({"q": "hi"})).await.unwrap();
        assert_eq!(result["result"], "result for search");
    }

    #[tokio::test]
    async fn mcp_get_tool_infos_and_tools() {
        ensure_mock_mcp_provider();
        let mut mgr = ResourceMgr::new();
        mgr.add_mcp_server(mock_mcp_config("srv-2"), "t", None)
            .await;
        let infos = mgr.get_mcp_tool_infos(&[], "srv-2");
        assert_eq!(infos.len(), 2);
        let names: Vec<&str> = infos.iter().map(|i| i.name.as_str()).collect();
        assert!(names.contains(&"search"));
        assert!(names.contains(&"calc"));
        let tools = mgr.get_mcp_tools("srv-2");
        assert_eq!(tools.len(), 2);
    }

    #[tokio::test]
    async fn mcp_remove_server_drops_tools() {
        ensure_mock_mcp_provider();
        let mut mgr = ResourceMgr::new();
        mgr.add_mcp_server(mock_mcp_config("srv-3"), "t", None)
            .await;
        assert_eq!(mgr.list_tools().len(), 2);
        let results = mgr
            .remove_mcp_server(Some("srv-3"), None, &[], TagMatchStrategy::All, true)
            .await;
        assert_eq!(results.len(), 1);
        assert!(results[0].is_ok());
        assert_eq!(mgr.list_tools().len(), 0);
        assert!(mgr.list_mcp_servers().is_empty());
    }

    #[tokio::test]
    async fn mcp_add_duplicate_server_errors() {
        ensure_mock_mcp_provider();
        let mut mgr = ResourceMgr::new();
        mgr.add_mcp_server(mock_mcp_config("srv-4"), "t", None)
            .await;
        let results = mgr
            .add_mcp_server(mock_mcp_config("srv-4"), "t", None)
            .await;
        assert!(results[0].is_error());
    }

    #[tokio::test]
    async fn mcp_invalid_client_type_errors() {
        let mut mgr = ResourceMgr::new();
        let mut cfg = mock_mcp_config("srv-5");
        cfg.client_type = "bogus_transport".to_string();
        let results = mgr.add_mcp_server(cfg, "t", None).await;
        assert!(results[0].is_error());
    }

    #[tokio::test]
    async fn mcp_remove_missing_server_respects_skip() {
        let mut mgr = ResourceMgr::new();
        // skip_missing=true -> no error, empty results
        let results = mgr
            .remove_mcp_server(Some("ghost"), None, &[], TagMatchStrategy::All, true)
            .await;
        assert!(results.is_empty());
        // skip_missing=false -> error
        let results = mgr
            .remove_mcp_server(Some("ghost"), None, &[], TagMatchStrategy::All, false)
            .await;
        assert!(results[0].is_error());
    }

    #[test]
    fn mcp_generate_tool_id_format() {
        let id = ResourceMgr::generate_mcp_tool_id("srv", "mock", "search");
        assert_eq!(id, "srv.mock.search");
    }
}
