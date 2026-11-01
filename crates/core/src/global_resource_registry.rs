//! 进程级 ResourceMgr 视图族 —— **端口族 A 类**（multi_agent 批次，方案 §3.2）。
//!
//! 三个视图是**同一个 `ResourceMgr` 对象的三次取景**（`tools` / `models` /
//! `agents`），故同居一个文件、共用一个 `init`：`Runner::global()` 首次初始化时
//! 单次安装三槽，`Arc` 与 `Runner::global()` 返回的 `Arc` 指向同一 `RwLock`
//! 分配——写经任一槽对另一槽立即可见。
//!
//! 本文件由 `global_tool_registry.rs` + `global_model_registry.rs` 合并而来
//! （旧路径经 `lib.rs` re-export 保持不变），并新增 [`GlobalAgentRegistry`]：
//! multi_agent 注册/解析**单个 agent** 的面（Python `TeamRuntime._register_agent`
//! 的 `Runner.resource_mgr.add_agent(card, wrapped_provider)`、
//! `hierarchical_team.py` 的 `Runner.resource_mgr.get_agent(agent_id=…)`）。
//!
//! # 未安装语义：一律 `None`
//!
//! 每个视图的 `global()` 都返回 `Option`（合并前 `tools` 是 panic、`models` 是
//! `None`，语义不一致）。理由：multi_agent 的用例大量是脱离 `Runner` 的纯单元
//! 测试，panic 会让它们无法构造；且"未起 runner"是**合法可恢复状态**，调用方
//! 应转自己的 typed error（Python 侧 `Runner.resource_mgr` 未设时同样报错而非崩）。
//!
//! # 分层
//!
//! 本文件**不命名 `crate::runner`**：`init` 对背靠对象泛型化，`ResourceMgr` 侧的
//! `impl … for ResourceMgr` 落在 `runner/resource.rs`（runner → 端口方向合法）。
//! 视图 trait 只命名 `common` / `tools` / `models` 的公开类型，以及 agent 视图
//! 的 `single_agent` 三型（`AgentCard` / `AgentFactory` / `BaseAgent`）——后者是
//! 方案 §3.3 断言 3 的唯一白名单例外（D9：端口消不掉类型依赖）。

use std::sync::{Arc, OnceLock};

use tokio::sync::RwLock;

use crate::common::TagMatchStrategy;
use crate::models::model::Model;
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::base_agent::BaseAgent;
use crate::tools::Tool;

/// 端口消费方构造 `<dyn BaseAgent>` 工厂时用的别名（定义在
/// [`crate::agent_base::base_agent`]，此处转出以便 agent 编排层只 import 端口）。
pub use crate::agent_base::base_agent::AgentFactory;

/// 工具视图 —— 读写工具实例的统一入口（Java origin：
/// `Runner.resourceMgr().getTool*` / `addTool(tool, tag)` 的静态访问习惯）。
///
/// 读路径服务于 `agent_base::ability` / `duplexagent::ability`（不再回指
/// `runner`）；写路径只开一个口（[`add_tool_with_tag`]），供 multi_agent 的
/// handoff 容器把 `HandoffTool` 注入到目标 agent 的 tag 下
/// （Python `teams/handoff/container_agent.py:52`
/// `Runner.resource_mgr.add_tool(tool, tag=target_agent.card.id)`）。
pub trait GlobalToolRegistry: Send + Sync {
    /// Get a tool by id (mirrors Java `getTool(id)`).
    fn get_tool(&self, name: &str) -> Option<Arc<dyn Tool>>;

    /// Get a tool by name + tag query (mirrors Java `getTool(id, tag, strategy)`).
    fn get_tool_with_tag(
        &self,
        name: &str,
        query_tags: &[String],
        strategy: TagMatchStrategy,
    ) -> Option<Arc<dyn Tool>>;

    /// Get a single MCP tool by name + server id (mirrors Java
    /// `ToolMgr.getMcpTool`). Composes the id via `generate_mcp_tool_id`
    /// against the server's registered name, so it stays on the port rather
    /// than being inlined by callers.
    ///
    /// **随 `tools-mcp` 刀门控**（§4.2）：本方法本身只命名 `Arc<dyn Tool>`，但它读的
    /// 是 `ResourceMgr` 的 MCP 注册槽——关刀时该槽不存在，唯一实现方
    /// （`runner/resource.rs`）随之出图；唯一消费方 `duplexagent` 的 mcp 面随
    /// `duplex_agent`（其闭包含 `tools-mcp`）。故两边同刀，形状随 feature 增减。
    #[cfg(feature = "tools-mcp")]
    fn get_mcp_tool(&self, tool_name: &str, server_id: &str) -> Option<Arc<dyn Tool>>;

    /// Register `tool` under `tag` (empty = global bucket) — the one write the
    /// agent-编排层 needs (mirrors Java `addTool(tool, tag)`).
    fn add_tool_with_tag(&mut self, tool: Arc<dyn Tool>, tag: &str);
}

/// 模型视图 —— `workflow` 的 LLM 组件按 `model_id` 取模型的统一入口
/// （Java origin：`Runner.resourceMgr().getModel(id)`）。只暴露读路径一个方法
/// （写路径仍走 `runner::ResourceMgr`）。
pub trait GlobalModelRegistry: Send + Sync {
    /// Get a model by id (any tag) — mirrors Java `getModel(id)` /
    /// Python `Runner.resource_mgr.get_model(id=...)` (llm_comp.py:633-634).
    fn get_model(&self, id: &str) -> Option<Arc<Model>>;
}

/// agent 视图 —— multi_agent 注册/解析**单个 agent** 的面
/// （Java origin：`Runner.resourceMgr().addAgent/getAgent`；
/// Python `resource_manager.py:194/277`）。
///
/// 只开 multi_agent 真用得上的两个方法。**不提供 `remove_agent`**：
/// Python `TeamRuntime.unregister_agent` 明确只退本运行时的 card + 订阅，
/// **不动 ResourceMgr**（"agent may be shared"，`team_runtime.py:261-263`），
/// 故按方案 §9.1 的口径不造无人消费的休眠面。
///
/// `get_agent` 构建实例（`AgentEntry::build`）而非返回条目——Python 的
/// `get_agent` 就是 `await` 出 agent 实例给调用方（`hierarchical_team.py:106`）。
pub trait GlobalAgentRegistry: Send + Sync {
    /// Register an agent's card + factory under `tag` (empty = global bucket).
    /// Mirrors Python `add_agent(card, agent, tag=None)`; idempotent in the
    /// same sense as `resource_manager` (re-adding the same id replaces the
    /// entry — Python returns `Err` and the caller logs "already … reusing").
    fn add_agent(&mut self, card: AgentCard, factory: AgentFactory, tag: &str);

    /// Build (or reuse) the agent registered under `id`.
    fn get_agent(&self, id: &str) -> Option<Box<dyn BaseAgent>>;
}

/// Install the three view slots from a single resource manager (called from
/// `Runner::global()`'s `get_or_init`; idempotent — repeated calls are ignored).
///
/// Generic over the backing type rather than naming `ResourceMgr`, so this file
/// stays free of `crate::runner` (rules §5 违例 #11 的"安装参数类型下沉或改
/// 泛型"处置）。
pub(crate) fn init<M>(mgr: Arc<RwLock<M>>)
where
    M: GlobalToolRegistry + GlobalModelRegistry + GlobalAgentRegistry + 'static,
{
    tools::init(mgr.clone());
    models::init(mgr.clone());
    agents::init(mgr);
}

/// 工具视图槽位。
pub mod tools {
    use super::{Arc, GlobalToolRegistry, OnceLock, RwLock, Tool};

    static GLOBAL: OnceLock<Arc<RwLock<dyn GlobalToolRegistry>>> = OnceLock::new();

    /// The process-global tool view (mirrors `Runner.resourceMgr()` access).
    ///
    /// Returns `None` when no runner has been started — the Rust analogue of
    /// Python's `Runner.resource_mgr` being unset. Callers turn that into their
    /// own typed error / their existing "tool not found" branch.
    pub fn global() -> Option<Arc<RwLock<dyn GlobalToolRegistry>>> {
        GLOBAL.get().cloned()
    }

    /// Install the single shared instance (idempotent).
    pub(crate) fn init<M>(mgr: Arc<RwLock<M>>)
    where
        M: GlobalToolRegistry + 'static,
    {
        let _ = GLOBAL.set(mgr);
    }
}

/// 模型视图槽位。
pub mod models {
    use super::{Arc, GlobalModelRegistry, OnceLock, RwLock};

    static GLOBAL: OnceLock<Arc<RwLock<dyn GlobalModelRegistry>>> = OnceLock::new();

    /// The process-global model view (mirrors `Runner.resourceMgr()` access).
    ///
    /// Returns `None` when no runner has been started — callers turn that into
    /// their own typed error (llm_comp.py:625-630's `failed to create llm
    /// instance`).
    pub fn global() -> Option<Arc<RwLock<dyn GlobalModelRegistry>>> {
        GLOBAL.get().cloned()
    }

    /// Install the single shared instance (idempotent).
    pub(crate) fn init<M>(mgr: Arc<RwLock<M>>)
    where
        M: GlobalModelRegistry + 'static,
    {
        let _ = GLOBAL.set(mgr);
    }
}

/// agent 视图槽位。
pub mod agents {
    use super::{Arc, GlobalAgentRegistry, OnceLock, RwLock};

    static GLOBAL: OnceLock<Arc<RwLock<dyn GlobalAgentRegistry>>> = OnceLock::new();

    /// The process-global agent view (mirrors `Runner.resourceMgr()` access).
    ///
    /// Returns `None` when no runner has been started.
    pub fn global() -> Option<Arc<RwLock<dyn GlobalAgentRegistry>>> {
        GLOBAL.get().cloned()
    }

    /// Install the single shared instance (idempotent).
    pub(crate) fn init<M>(mgr: Arc<RwLock<M>>)
    where
        M: GlobalAgentRegistry + 'static,
    {
        let _ = GLOBAL.set(mgr);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::pin::Pin;

    use async_trait::async_trait;
    use futures::Stream;

    use crate::common::exception::BaseError;
    use crate::runner::{ResourceMgr, Runner};
    use crate::session::session::Session;
    use crate::session::stream::OutputSchema;
    use crate::agent_base::ability::BaseAbilityManager;
    use crate::agent_base::prompt_builder::SystemPromptBuilder;
    use crate::agent_base::rail::AgentRail;
    use crate::tools::function::LocalFunction;
    use crate::tools::tool_card::ToolCard;

    /// Minimal `BaseAgent` so the agent view can be exercised without a real
    /// agent (same shape as `runner::resource`'s test `DummyAgent`).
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
        async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
            Ok(())
        }
        async fn invoke(
            &mut self,
            _inputs: serde_json::Value,
            _session: Option<Session>,
        ) -> Result<serde_json::Value, BaseError> {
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

    fn local_tool(name: &str) -> Arc<dyn Tool> {
        Arc::new(LocalFunction::new(
            ToolCard::new(name, name, "test tool"),
            |v| Ok(v),
        ))
    }

    /// 端口可被 **非 `ResourceMgr`** 的实现背靠 —— 这正是 `init` 泛型化（本文件
    /// 不命名 `crate::runner`）的意义，也是 multi_agent 用例替身的写法。
    #[derive(Default)]
    struct StubAgents {
        entries: HashMap<String, (AgentCard, AgentFactory)>,
    }

    impl GlobalAgentRegistry for StubAgents {
        fn add_agent(&mut self, card: AgentCard, factory: AgentFactory, _tag: &str) {
            self.entries.insert(card.id().to_string(), (card, factory));
        }
        fn get_agent(&self, id: &str) -> Option<Box<dyn BaseAgent>> {
            self.entries.get(id).map(|(_, f)| f())
        }
    }

    #[tokio::test]
    async fn port_is_impl_agnostic() {
        let stub: Arc<RwLock<dyn GlobalAgentRegistry>> =
            Arc::new(RwLock::new(StubAgents::default()));
        stub.write()
            .await
            .add_agent(AgentCard::new("s1", "Stub", "d"), dummy_factory("s1"), "");
        assert_eq!(
            stub.read()
                .await
                .get_agent("s1")
                .expect("stub agent")
                .card()
                .id(),
            "s1"
        );
        assert!(stub.read().await.get_agent("missing").is_none());
    }

    /// 三次取景：同一个 `ResourceMgr` 的 `Arc` 可分别当三个视图用，写经一槽、
    /// 读经另一槽立即可见（视图共享同一份存储）。
    #[tokio::test]
    async fn three_views_are_one_resource_mgr() {
        let mgr = Arc::new(RwLock::new(ResourceMgr::new()));
        let tools_view: Arc<RwLock<dyn GlobalToolRegistry>> = mgr.clone();
        let models_view: Arc<RwLock<dyn GlobalModelRegistry>> = mgr.clone();
        let agents_view: Arc<RwLock<dyn GlobalAgentRegistry>> = mgr.clone();

        // 工具视图：写经端口 -> 读经 ResourceMgr / 端口（带 tag 查询）
        tools_view
            .write()
            .await
            .add_tool_with_tag(local_tool("m02-search"), "tag-a");
        assert!(mgr.read().await.get_tool("m02-search").is_some());
        assert!(tools_view
            .read()
            .await
            .get_tool_with_tag("m02-search", &["tag-a".to_string()], TagMatchStrategy::All)
            .is_some());
        assert!(tools_view
            .read()
            .await
            .get_tool_with_tag("m02-search", &["tag-b".to_string()], TagMatchStrategy::All)
            .is_none());

        // 模型视图：未注册 -> `None`（"未安装/查无" 同形，不是 panic）
        assert!(models_view.read().await.get_model("m02-missing").is_none());

        // agent 视图：写经端口 -> `get_agent` 现建实例 + ResourceMgr 侧可查
        agents_view.write().await.add_agent(
            AgentCard::new("m02-a1", "Agent One", "d"),
            dummy_factory("m02-a1"),
            "",
        );
        let built = agents_view.read().await.get_agent("m02-a1").expect("agent");
        assert_eq!(built.card().id(), "m02-a1");
        assert!(agents_view.read().await.get_agent("m02-missing").is_none());
        assert!(mgr.read().await.get_agent_by_id("m02-a1").is_some());
    }

    /// `Runner::global()` 单次安装三槽，且三槽与 runner 拿到的是**同一个**
    /// `ResourceMgr`：写经端口 / 读经 runner（及反向）立即可见。
    #[tokio::test]
    async fn runner_global_installs_the_three_view_slots() {
        let mgr = Runner::global();
        let tools_view = tools::global().expect("tools view installed by Runner::global()");
        let models_view = models::global().expect("models view installed by Runner::global()");
        let agents_view = agents::global().expect("agents view installed by Runner::global()");

        agents_view.write().await.add_agent(
            AgentCard::new("m02-shared", "Shared", "d"),
            dummy_factory("m02-shared"),
            "",
        );
        assert!(mgr.read().await.get_agent_by_id("m02-shared").is_some());

        mgr.write()
            .await
            .add_tool_with_tag(local_tool("m02-runner-tool"), "m02");
        assert!(tools_view
            .read()
            .await
            .get_tool("m02-runner-tool")
            .is_some());

        assert!(models_view.read().await.get_model("m02-missing").is_none());
    }

    /// 重复安装被忽略（`OnceLock::set`）：同一实例再装两次，三槽仍在。
    #[test]
    fn init_is_idempotent_on_repeat() {
        let mgr = Runner::global();
        crate::global_resource_registry::init(mgr.clone());
        crate::global_resource_registry::init(mgr);
        assert!(tools::global().is_some());
        assert!(models::global().is_some());
        assert!(agents::global().is_some());
    }
}
