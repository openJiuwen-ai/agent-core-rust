use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::foundation::tool::base::Tool;
use crate::runner::base::{TagMatchStrategy, tags_match};
use crate::single_agent::base::BaseAgent;
use crate::single_agent::card::AgentCard;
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
        Self { entries: HashMap::new() }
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
                self.entries.insert(id.to_string(), TaggedEntry { value, tags });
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
            RemoveOutcome::Removed(self.entries.remove(id).map(|e| e.value).expect("entry present"))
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

// ---------------------------------------------------------------------------
// Agent factory + entry
// ---------------------------------------------------------------------------

/// Factory that produces a fresh agent instance (mirrors Java
/// `Supplier<Agent>`). Each `runAgent` call invokes the factory to obtain an
/// owned agent; the registry itself never invokes it - dispatch (step 2) does.
pub type AgentFactory = Arc<dyn Fn() -> Box<dyn BaseAgent> + Send + Sync>;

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
}

impl ResourceMgr {
    pub fn new() -> Self {
        Self {
            tools: TaggedRegistry::new(),
            sys_operations: TaggedRegistry::new(),
            agents: TaggedRegistry::new(),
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
        match self.tools.remove(name, query_tags, strategy) {
            RemoveOutcome::Removed(t) => Ok(Some(t)),
            RemoveOutcome::NotFound => {
                if skip_missing_tag {
                    Ok(None)
                } else {
                    Err(crate::common::exception::build_error(
                        crate::common::exception::StatusCode::ToolCardInvalid,
                        format!("tool '{}' not found", name),
                    ))
                }
            }
            RemoveOutcome::TagMismatch => {
                if skip_missing_tag {
                    Ok(None)
                } else {
                    Err(crate::common::exception::build_error(
                        crate::common::exception::StatusCode::ToolCardInvalid,
                        format!("tool '{}' tag mismatch", name),
                    ))
                }
            }
        }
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
}

impl Default for ResourceMgr {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::tool::base::ToolCard;
    use crate::foundation::tool::function::LocalFunction;
    use crate::single_agent::ability::AbilityManager;
    use crate::single_agent::prompt_builder::SystemPromptBuilder;
    use crate::single_agent::rail::AgentRail;
    use async_trait::async_trait;
    use futures::Stream;
    use std::pin::Pin;

    use crate::session::session::Session;
    use crate::session::stream::OutputSchema;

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
        assert_eq!(reg.get("a", &[], TagMatchStrategy::All), Some(&"v1".to_string()));
        assert_eq!(reg.get("a", &[], TagMatchStrategy::Any), Some(&"v1".to_string()));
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
        assert_eq!(reg.get("a", &["t1".to_string()], TagMatchStrategy::All), Some(&"v1".to_string()));
        // query [t1,t3] under ALL fails (t3 missing)
        assert_eq!(reg.get("a", &["t1".to_string(), "t3".to_string()], TagMatchStrategy::All), None);
        // query [t1,t3] under ANY matches (t1 present)
        assert_eq!(reg.get("a", &["t1".to_string(), "t3".to_string()], TagMatchStrategy::Any), Some(&"v1".to_string()));
    }

    #[test]
    fn tagged_registry_remove_outcomes() {
        let mut reg: TaggedRegistry<String> = TaggedRegistry::new();
        reg.add("a", "v1".to_string(), "t1");
        // mismatch
        assert_eq!(reg.remove("a", &["nope".to_string()], TagMatchStrategy::All), RemoveOutcome::TagMismatch);
        // still present
        assert!(reg.contains_id("a"));
        // unconditional remove
        assert_eq!(reg.remove("a", &[], TagMatchStrategy::All), RemoveOutcome::Removed("v1".to_string()));
        // now gone
        assert_eq!(reg.remove("a", &[], TagMatchStrategy::All), RemoveOutcome::NotFound);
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
        assert!(mgr.remove_tool("ask_user", &["other".to_string()], TagMatchStrategy::All, true).unwrap().is_none());
        assert!(mgr.get_tool("ask_user").is_some());
        // matching tag -> removed
        assert!(mgr.remove_tool("ask_user", &["agent-1".to_string()], TagMatchStrategy::All, true).unwrap().is_some());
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
        assert!(mgr.remove_sys_operation(&id, &["nope".to_string()], TagMatchStrategy::All, true).unwrap().is_none());
        // matching tag -> removed
        assert!(mgr.remove_sys_operation(&id, &["t1".to_string()], TagMatchStrategy::All, true).unwrap().is_some());
        assert!(mgr.get_sys_operation(&id).is_none());
    }

    // ---- Agent registry tests ----

    struct DummyAgent {
        card: AgentCard,
        ability: AbilityManager,
        prompt: SystemPromptBuilder,
    }

    impl DummyAgent {
        fn new(id: &str) -> Self {
            Self {
                card: AgentCard::new(id, id, "dummy"),
                ability: AbilityManager::new(),
                prompt: SystemPromptBuilder::new(),
            }
        }
    }

    #[async_trait]
    impl BaseAgent for DummyAgent {
        fn card(&self) -> &AgentCard { &self.card }
        fn ability_manager(&self) -> &AbilityManager { &self.ability }
        fn ability_manager_mut(&mut self) -> &mut AbilityManager { &mut self.ability }
        fn prompt_builder(&self) -> &SystemPromptBuilder { &self.prompt }
        fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder { &mut self.prompt }
        async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), crate::common::exception::BaseError> { Ok(()) }
        async fn invoke(&mut self, _inputs: serde_json::Value, _session: Option<Session>) -> Result<serde_json::Value, crate::common::exception::BaseError> {
            Ok(serde_json::json!({"dummy": true}))
        }
        fn stream(self: Box<Self>, _inputs: serde_json::Value, _session: Option<Session>) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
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
        assert!(mgr.get_agent("agent-1", &["t1".to_string()], TagMatchStrategy::All).is_some());
        // get by mismatched tag -> None
        assert!(mgr.get_agent("agent-1", &["other".to_string()], TagMatchStrategy::All).is_none());
    }

    #[test]
    fn resource_mgr_remove_agent() {
        let mut mgr = ResourceMgr::new();
        let card = AgentCard::new("agent-2", "Agent Two", "desc");
        mgr.add_agent(card, dummy_factory("agent-2"), "t1");
        // mismatched tag, skip=true -> Ok(None), agent remains
        assert!(mgr.remove_agent("agent-2", &["nope".to_string()], TagMatchStrategy::All, true).unwrap().is_none());
        assert!(mgr.get_agent_by_id("agent-2").is_some());
        // matching tag -> removed
        assert!(mgr.remove_agent("agent-2", &["t1".to_string()], TagMatchStrategy::All, true).unwrap().is_some());
        assert!(mgr.get_agent_by_id("agent-2").is_none());
    }

    #[test]
    fn resource_mgr_remove_agent_skip_false_errors() {
        let mut mgr = ResourceMgr::new();
        assert!(mgr.remove_agent("ghost", &[], TagMatchStrategy::All, false).is_err());
    }

    #[test]
    fn agent_entry_build_produces_instance() {
        let entry = AgentEntry::new(
            AgentCard::new("x", "X", "d"),
            dummy_factory("x"),
        );
        let agent = entry.build();
        assert_eq!(agent.card().id(), "x");
    }
}
