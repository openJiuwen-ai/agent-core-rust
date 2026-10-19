//! `HierarchicalTeam` — agents-as-tools 分层团队（M19）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.hierarchical_tools.hierarchical_team`
//! （`hierarchical_team.py`，157 行）：成员 agent 靠**各自的 `ability_manager`**
//! 组成层级——入口（root）agent 由配置指定，`add_agent(…, parent_agent_id=…)`
//! 把某个成员登记成父 agent 的"工具"，首次 `invoke` / `stream` 前由
//! `_setup_hierarchy` 把这批子卡塞进父 agent 的 `ability_manager`。
//!
//! 一次 `invoke` 的形状：
//!
//! ```text
//! invoke(message)
//!   ├─ _assert_ready（入口 agent 已在运行时里注册？）
//!   ├─ _setup_hierarchy（把待接线的子卡塞进父 agent 的 ability_manager，清队列）
//!   └─ standalone 会话（teams/utils）
//!        └─ runtime.send(message, recipient=入口 agent, sender=团队卡 id)
//! ```
//!
//! `stream` 走同一套预检，然后**自己**取入口 agent 直接流式跑（不经过总线）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HierarchicalTeam(card, config, runtime=None)` | [`HierarchicalTeam::new`] | 配置必填；运行时走 `Option` |
//! | `self.config` | [`HierarchicalTeam::hierarchical_config`] | 差异 1 |
//! | `add_agent(card, provider, parent_agent_id=None)` | [`HierarchicalTeam::add_agent`] | 差异 2 |
//! | `_assert_ready()` | [`HierarchicalTeam::assert_ready`] | 逐条对齐 |
//! | `_setup_hierarchy()` | [`HierarchicalTeam::setup_hierarchy`] | 差异 3、4、5 |
//! | `configure(config)` | [`HierarchicalTeam::configure`] | 差异 6 |
//! | `invoke(inputs, session=None)` | [`BaseTeam::invoke`](crate::multi_agent::team::BaseTeam::invoke) | 逐条对齐 |
//! | `stream(inputs, session=None)` | [`BaseTeam::stream`](crate::multi_agent::team::BaseTeam::stream) | 差异 7、8 |
//!
//! # 与 Python 的差异
//!
//! 1. **配置分两份存**：与 M18 的 `HandoffTeam` 同一处置——Python 的
//!    `team.config` 就是 [`HierarchicalTeamConfig`]；Rust 的 [`TeamCore`] 只认
//!    [`TeamConfig`](crate::multi_agent::config::TeamConfig)，故本结构体另存一份
//!    完整的 [`HierarchicalTeamConfig`]（[`HierarchicalTeam::hierarchical_config`]
//!    取），投给 `TeamCore` 的是其中 flattened 的 `base`。
//! 2. **`add_agent` 是三参固有方法**：Python 的第三个参数有默认值，Rust 用
//!    `Option<&str>`（`None` = 省略）。同名固有方法会**遮蔽** [`BaseTeam`] trait
//!    的两参版（Rust 无重载）；非测试代码没有以泛型 `BaseTeam` 形态调
//!    `add_agent` 的调用点，故遮蔽安全。链式 `return self` 随 M13 定案**不移植**。
//!    另外 Python 的 `if parent_agent_id:` 认空串为假，Rust 的 `Some("")` 同办。
//! 3. **取 agent 实例的路径**：Python `Runner.resource_mgr.get_agent(agent_id=…)`
//!    → Rust 的 crate 内全局视图
//!    [`global_resource_registry::agents`](crate::global_resource_registry::agents)
//!    （M12 起的 A 类端口）。两边都**每次调用过工厂造新实例**（Python
//!    `abstract_manager._get_resource` 直接调 provider；Rust `AgentEntry::build`），
//!    故 `setup_hierarchy` 的接线落在**临时实例**上：`stream` 路径里入口 agent 因此
//!    被取回两次（接线一次、`_run` 跑一次），第二次看不到第一次的接线——**与
//!    Python 同形**，不是移植引入的分歧（M18 已记同一发现；测试
//!    `stream_wires_the_hierarchy_before_running` 把这两次都见证下来）。
//! 4. **取不到 agent → 类型化错误**：Python 侧资源管理器缺席或 `get_agent` 返回
//!    `None` 时，`_setup_hierarchy` 会在 `None.ability_manager` 上抛
//!    `AttributeError`；Rust 落 `AGENT_TEAM_EXECUTION_ERROR`
//!    （[`StatusCode::AgentGroupExecutionError`]）并把 id 放进 message。
//! 5. **`ability_manager` 的入口**：Python `ability_manager.add(card)` 按
//!    `isinstance` 分派（`AgentCard` → agent 能力）；Rust 用
//!    [`Ability::Agent`](crate::single_agent::ability::Ability::Agent) 走
//!    [`BaseAbilityManager::add_ability`](crate::single_agent::ability::BaseAbilityManager::add_ability)。
//! 6. **`configure` 也是同名固有方法**：Python 的 `configure` 继承自 `BaseTeam`
//!    （`self.config = config`），`HierarchicalTeam` 不覆写——故换配置后
//!    `self._root_agent_id` **仍是 `__init__` 时抓的旧值**。Rust 照此办理
//!    （同时把 `base` 投给 `TeamCore`），理由同差异 2。
//! 7. **`stream` 的预检错误折成一帧**：Python 的 `_assert_ready()` /
//!    `_setup_hierarchy()` 在 `standalone_stream_context` **之前**跑，异常直接从
//!    异步生成器抛出；Rust 的 [`BaseTeam::stream`] 只能吐 `Value`，故预检失败
//!    折成**一帧** [`OutputSchema::error`]（同 M18 差异 7）。顺序保真：会话
//!    生命周期不开启（对应 Python"预检就炸、`standalone_stream_context` 没进"）。
//! 8. **`_run` 里的异常 → 与 Python 同形的错误帧**：Python `except Exception as e:`
//!    记 error 日志 + `write_stream({"output": str(e), "result_type": "error"})`；
//!    Rust 落同形字典帧（**不是** `OutputSchema::error`——形态由 Python 定）。
//!    入口 agent 取不到（Python 侧是 `None.stream` 的 `AttributeError`）走这一步，
//!    message 换成类型化文案。
//!
//! 层位：第 4 层（随 `multi_agent.teams.hierarchical_tools`）。

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;

use futures::{Stream, StreamExt};
use serde_json::{json, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::global_resource_registry::agents as global_agent_registry;
use crate::multi_agent::schema::TeamCard;
use crate::multi_agent::team::{BaseTeam, TeamCore};
use crate::multi_agent::team_runtime::TeamRuntime;
use crate::multi_agent::teams::hierarchical_tools::hierarchical_config::HierarchicalTeamConfig;
use crate::multi_agent::teams::utils::{
    with_standalone_invoke_context, with_standalone_stream_context,
};
use crate::session::stream::OutputSchema;
use crate::session::TeamSession;
use crate::single_agent::ability::Ability;
use crate::single_agent::agent_card::AgentCard;
use crate::single_agent::base::{AgentFactory, BaseAgent};

/// 分层团队（Python `HierarchicalTeam`）。
pub struct HierarchicalTeam {
    /// 团队状态（卡 / 配置 / 运行时），Python 的 `super().__init__(card, config, runtime)`。
    core: TeamCore,
    /// 差异 1：完整的团队配置（`TeamCore` 里那份只有 flattened 的 `base`）。
    config: HierarchicalTeamConfig,
    /// Python `self._root_agent_id`（差异 6：换配置**不**重指）。
    root_agent_id: String,
    /// Python `self._pending_children`：父 agent id → 待接线的子卡（登记序）。
    pending_children: HashMap<String, Vec<AgentCard>>,
}

impl HierarchicalTeam {
    /// Python `HierarchicalTeam(card, config, runtime=None)`：配置必填（见
    /// [`HierarchicalTeamConfig`] 差异 2），运行时不给就自建一个。
    pub fn new(
        card: TeamCard,
        config: HierarchicalTeamConfig,
        runtime: Option<Arc<TeamRuntime>>,
    ) -> Self {
        let core = TeamCore::with_parts(card, Some(config.base.clone()), runtime);
        let root_agent_id = config.root_agent.id().to_string();
        log::debug!(
            "[HierarchicalTeam] Initialized with team_id: {}, root_agent_id: {root_agent_id}",
            core.card().id()
        );
        Self {
            core,
            config,
            root_agent_id,
            pending_children: HashMap::new(),
        }
    }

    /// 差异 1：完整的 [`HierarchicalTeamConfig`]（Python 的 `team.config`）。
    pub fn hierarchical_config(&self) -> &HierarchicalTeamConfig {
        &self.config
    }

    /// Python `self._root_agent_id`：入口 agent 的 id，`__init__` 时定下。
    pub fn root_agent_id(&self) -> &str {
        &self.root_agent_id
    }

    /// Python `self._pending_children`：还没接线的"父 → 子卡"队列。
    pub fn pending_children(&self) -> &HashMap<String, Vec<AgentCard>> {
        &self.pending_children
    }

    /// Python `add_agent(card, provider, parent_agent_id=None)`：登记成员；
    /// 带 `parent_agent_id` 时把这张卡排进该父 agent 的待接线队列。
    ///
    /// 差异 2：`async` + `Result`（Rust 的 [`TeamCore::add_agent`] 本就是异步的）、
    /// 三参固有方法（遮蔽 trait 的两参版）、不返回 `self`；`Some("")` 按
    /// Python 的空串真值判断落回"没有父"。
    pub async fn add_agent(
        &mut self,
        card: AgentCard,
        provider: AgentFactory,
        parent_agent_id: Option<&str>,
    ) -> Result<(), BaseError> {
        self.core.add_agent(card.clone(), provider).await?;

        if let Some(parent_id) = parent_agent_id.filter(|id| !id.is_empty()) {
            log::debug!(
                "[HierarchicalTeam] Queued {} as child of {parent_id}",
                card.id()
            );
            self.pending_children
                .entry(parent_id.to_string())
                .or_default()
                .push(card);
        }
        Ok(())
    }

    /// Python `_assert_ready()`：入口 agent 还没在运行时里注册就报
    /// `AGENT_TEAM_EXECUTION_ERROR`。
    pub fn assert_ready(&self) -> Result<(), BaseError> {
        if self.core.runtime().has_agent(&self.root_agent_id) {
            return Ok(());
        }
        Err(execution_error(&format!(
            "Root agent '{}' is not registered in runtime. Call add_agent(root_card, root_provider) before invoke()/stream().",
            self.root_agent_id
        )))
    }

    /// Python `_setup_hierarchy()`：把待接线的子卡塞进各父 agent 的
    /// `ability_manager`，**整段走完**才清队列（Python 的 `clear()` 在循环之后，
    /// 中途报错时队列留着——这里照办）。
    ///
    /// 差异 3：父 agent 从全局 agent 视图取（每次造新实例，与 Python 同形）；
    /// 差异 4：取不到 → 类型化错误；差异 5：走 `add_ability(Ability::Agent(..))`。
    pub async fn setup_hierarchy(&mut self) -> Result<(), BaseError> {
        if self.pending_children.is_empty() {
            return Ok(());
        }
        // Python 按 dict 插入序遍历；接线结果与顺序无关，这里只保证"全程看同一份
        // 快照、跑完才清"。
        let pending: Vec<(String, Vec<AgentCard>)> =
            self.pending_children.clone().into_iter().collect();
        for (parent_id, child_cards) in pending {
            let mut parent_agent = build_agent(&parent_id).await?;
            for child_card in child_cards {
                parent_agent
                    .ability_manager_mut()
                    .add_ability(Ability::Agent(child_card.clone()));
                log::debug!(
                    "[HierarchicalTeam] Registered {} -> {parent_id}.ability_manager",
                    child_card.id()
                );
            }
        }
        self.pending_children.clear();
        Ok(())
    }

    /// Python `configure(config)`（继承自 `BaseTeam`）：整份换掉配置。
    ///
    /// 差异 6：Python 换配置**不**重指 `_root_agent_id`（那是 `__init__` 抓的），
    /// 这里照办；同时把 `base` 投给 [`TeamCore`]，好让 `BaseTeam::config()` 与
    /// 成员登记的上限检查跟着走。
    pub fn configure(&mut self, config: HierarchicalTeamConfig) {
        self.core.configure(config.base.clone());
        self.config = config;
    }
}

#[async_trait::async_trait]
impl BaseTeam for HierarchicalTeam {
    fn core(&self) -> &TeamCore {
        &self.core
    }

    fn core_mut(&mut self) -> &mut TeamCore {
        &mut self.core
    }

    /// Python `invoke(inputs, session=None)`：预检 → 接线 → standalone 会话里
    /// 把消息发给入口 agent（发送方是团队卡 id）。
    async fn invoke(
        &mut self,
        message: Value,
        session: Option<Arc<TeamSession>>,
    ) -> Result<Value, BaseError> {
        self.assert_ready()?;
        self.setup_hierarchy().await?;

        let runtime = Arc::clone(self.core.runtime());
        let card = self.core.card().clone();
        let recipient = self.root_agent_id.clone();
        let sender = card.id().to_string();
        let sent = message.clone();
        let team: &HierarchicalTeam = self;
        with_standalone_invoke_context(
            &runtime,
            &card,
            &message,
            session,
            |_team_session, sid| async move {
                team.runtime()
                    .send(sent, &recipient, &sender, Some(&sid), None)
                    .await
            },
        )
        .await
    }

    /// Python `stream(inputs, session=None)`：预检 → 接线 → standalone 会话里
    /// 自己取入口 agent 流式跑，把它的帧透出去。
    ///
    /// 差异 7：预检失败折成一帧错误帧（会话生命周期不开启）；差异 8：`_run`
    /// 里的异常落与 Python 同形的 `{"output": …, "result_type": "error"}` 帧。
    fn stream(
        self: Box<Self>,
        message: Value,
        session: Option<Arc<TeamSession>>,
    ) -> Pin<Box<dyn Stream<Item = Value> + Send>> {
        // 预检 + 接线（Python 在进 `standalone_stream_context` 之前 await）。
        let prepared = async move {
            let mut this = self;
            this.assert_ready()?;
            this.setup_hierarchy().await?;
            Ok::<_, BaseError>((
                Arc::clone(this.core.runtime()),
                this.core.card().clone(),
                this.root_agent_id.clone(),
                message,
                session,
            ))
        };

        let frames = futures::stream::once(prepared).flat_map(
            |outcome: Result<
                (
                    Arc<TeamRuntime>,
                    TeamCard,
                    String,
                    Value,
                    Option<Arc<TeamSession>>,
                ),
                BaseError,
            >|
             -> Pin<Box<dyn Stream<Item = Value> + Send>> {
                match outcome {
                    Ok((runtime, card, root_agent_id, message, session)) => {
                        run_stream(runtime, card, root_agent_id, message, session)
                    }
                    Err(error) => Box::pin(futures::stream::once(async move {
                        Value::Object(OutputSchema::error(error.message()).to_map())
                    })),
                }
            },
        );
        Box::pin(frames)
    }
}

/// Python `_run(team_session, sid)`：取入口 agent → 补上 `conversation_id` /
/// `sender` → 把它的流写进团队会话。
fn run_stream(
    runtime: Arc<TeamRuntime>,
    card: TeamCard,
    root_agent_id: String,
    message: Value,
    session: Option<Arc<TeamSession>>,
) -> Pin<Box<dyn Stream<Item = Value> + Send>> {
    let sender = card.id().to_string();
    let inputs = message.clone();
    let frames = with_standalone_stream_context(
        runtime,
        card,
        message,
        session,
        move |team_session, sid| async move {
            // Python 的 `get_agent` 在 try 之外，但 `None.stream(...)` 的
            // AttributeError 落在 try 里 → 走 except 分支（差异 8）。
            let agent = build_agent(&root_agent_id).await.ok();
            let Some(agent) = agent else {
                write_error_frame(
                    &team_session,
                    &format!("agent '{root_agent_id}' is not available in the resource manager"),
                )
                .await;
                return Ok(());
            };
            let payload = stream_inputs(&inputs, &sid, &sender);
            let mut chunks = agent.stream(payload, None);
            while let Some(chunk) = chunks.next().await {
                if let Err(error) = team_session.write_stream_schema(chunk).await {
                    write_error_frame(&team_session, &error).await;
                    return Ok(());
                }
            }
            Ok(())
        },
    );
    Box::pin(frames.map(|frame| match frame {
        Ok(value) => value,
        Err(error) => Value::Object(OutputSchema::error(error.message()).to_map()),
    }))
}

/// Python `_run` 里的入参补全：字典就摊开覆盖那两栏，否则整份塞进 `query`。
fn stream_inputs(inputs: &Value, sid: &str, sender: &str) -> Value {
    match inputs {
        Value::Object(map) => {
            let mut payload = map.clone();
            payload.insert("conversation_id".to_string(), Value::from(sid));
            payload.insert("sender".to_string(), Value::from(sender));
            Value::Object(payload)
        }
        other => json!({
            "query": other,
            "conversation_id": sid,
            "sender": sender,
        }),
    }
}

/// Python `_run` 的 `except` 分支：记 error 日志 + 落一帧
/// `{"output": str(e), "result_type": "error"}`。
async fn write_error_frame(team_session: &TeamSession, message: &str) {
    log::error!("[HierarchicalTeam] Error during streaming: {message}");
    let _ = team_session
        .write_stream(json!({ "output": message, "result_type": "error" }))
        .await;
}

/// 取一个 agent 实例（Python `Runner.resource_mgr.get_agent(agent_id=…)`）。
///
/// 差异 3：走 crate 内的全局 agent 视图；差异 4：视图缺席或未命中 → 类型化错误。
async fn build_agent(agent_id: &str) -> Result<Box<dyn BaseAgent>, BaseError> {
    let Some(registry) = global_agent_registry::global() else {
        return Err(agent_not_available(agent_id));
    };
    let agent = registry.read().await.get_agent(agent_id);
    agent.ok_or_else(|| agent_not_available(agent_id))
}

/// 差异 4：Python 这里是 `None.ability_manager` / `None.stream` 的 `AttributeError`。
fn agent_not_available(agent_id: &str) -> BaseError {
    execution_error(&format!(
        "Agent '{agent_id}' is not available in the resource manager"
    ))
}

/// Python `build_error(StatusCode.AGENT_TEAM_EXECUTION_ERROR, error_msg=…)`。
fn execution_error(error_msg: &str) -> BaseError {
    build_error_with_kv(
        StatusCode::AgentGroupExecutionError,
        "",
        &[("error_msg", Value::from(error_msg))],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    use async_trait::async_trait;
    use futures::StreamExt;

    use crate::multi_agent::config::TeamConfig;
    use crate::multi_agent_bridge::{TeamAgentExecutor, TeamEvent, TeamEventPayload, TeamEvents};
    use crate::session::stream::OutputSchema;
    use crate::session::Session;
    use crate::single_agent::ability::BaseAbilityManager;
    use crate::single_agent::prompt_builder::SystemPromptBuilder;
    use crate::single_agent::rail::AgentRail;

    // ---- 夹具 ----

    fn agent_card(id: &str) -> AgentCard {
        AgentCard::new(id, id, &format!("agent {id}"))
    }

    fn team_card(team_id: &str) -> TeamCard {
        TeamCard::new(team_id, team_id, "hierarchical tools team")
    }

    fn config(root_id: &str) -> HierarchicalTeamConfig {
        HierarchicalTeamConfig::new(agent_card(root_id))
    }

    /// agent 替身：`invoke` / `stream` 记下收到的入参（`stream` 还吐出预置帧）；
    /// 被丢弃时把它在 `ability_manager` 里看到的 agent 能力 id 列表落进探针
    /// （`setup_hierarchy` 的接线见证——`get_agent` 每次造新实例，见模块文档差异 3）。
    struct StubAgent {
        card: AgentCard,
        ability_manager: BaseAbilityManager,
        prompt_builder: SystemPromptBuilder,
        result: Value,
        frames: Vec<OutputSchema>,
        inputs: Arc<StdMutex<Vec<Value>>>,
        abilities_seen: Arc<StdMutex<Vec<Vec<String>>>>,
    }

    impl Drop for StubAgent {
        fn drop(&mut self) {
            let agents: Vec<String> = self
                .ability_manager
                .list_all()
                .into_iter()
                .filter_map(|ability| match ability {
                    Ability::Agent(card) => Some(card.id().to_string()),
                    _ => None,
                })
                .collect();
            self.abilities_seen.lock().expect("lock").push(agents);
        }
    }

    #[async_trait]
    impl BaseAgent for StubAgent {
        fn card(&self) -> &AgentCard {
            &self.card
        }

        fn ability_manager(&self) -> &BaseAbilityManager {
            &self.ability_manager
        }

        fn ability_manager_mut(&mut self) -> &mut BaseAbilityManager {
            &mut self.ability_manager
        }

        fn prompt_builder(&self) -> &SystemPromptBuilder {
            &self.prompt_builder
        }

        fn prompt_builder_mut(&mut self) -> &mut SystemPromptBuilder {
            &mut self.prompt_builder
        }

        async fn register_rail(&mut self, _rail: Box<dyn AgentRail>) -> Result<(), BaseError> {
            Ok(())
        }

        async fn invoke(
            &mut self,
            inputs: Value,
            _session: Option<Session>,
        ) -> Result<Value, BaseError> {
            self.inputs.lock().expect("lock").push(inputs);
            Ok(self.result.clone())
        }

        fn stream(
            self: Box<Self>,
            inputs: Value,
            _session: Option<Session>,
        ) -> Pin<Box<dyn Stream<Item = OutputSchema> + Send>> {
            self.inputs.lock().expect("lock").push(inputs);
            Box::pin(futures::stream::iter(self.frames.clone()))
        }
    }

    /// 一个替身的三处观测面：工厂、造过几次（每次 `get_agent` 一次）、
    /// `invoke`/`stream` 收到的入参、丢弃时的能力快照。
    struct Stub {
        card: AgentCard,
        provider: AgentFactory,
        built: Arc<StdMutex<Vec<String>>>,
        inputs: Arc<StdMutex<Vec<Value>>>,
        abilities: Arc<StdMutex<Vec<Vec<String>>>>,
    }

    fn stub(id: &'static str, result: Value, frames: Vec<OutputSchema>) -> Stub {
        let built = Arc::new(StdMutex::new(Vec::new()));
        let inputs = Arc::new(StdMutex::new(Vec::new()));
        let abilities = Arc::new(StdMutex::new(Vec::new()));
        let (built_probe, inputs_probe, abilities_probe) = (
            Arc::clone(&built),
            Arc::clone(&inputs),
            Arc::clone(&abilities),
        );
        let provider: AgentFactory = Arc::new(move || {
            built_probe.lock().expect("lock").push(id.to_string());
            Box::new(StubAgent {
                card: agent_card(id),
                ability_manager: BaseAbilityManager::new(),
                prompt_builder: SystemPromptBuilder::new(),
                result: result.clone(),
                frames: frames.clone(),
                inputs: Arc::clone(&inputs_probe),
                abilities_seen: Arc::clone(&abilities_probe),
            }) as Box<dyn BaseAgent>
        });
        Stub {
            card: agent_card(id),
            provider,
            built,
            inputs,
            abilities,
        }
    }

    /// 收到的入参（按调用顺序）。
    fn seen(probe: &Arc<StdMutex<Vec<Value>>>) -> Vec<Value> {
        probe.lock().expect("lock").clone()
    }

    /// 工厂被调用的次数（每次调用记下当时的 id）。
    fn built_ids(probe: &Arc<StdMutex<Vec<String>>>) -> Vec<String> {
        probe.lock().expect("lock").clone()
    }

    /// 实例被丢弃时看到的能力快照。
    fn ability_snapshots(probe: &Arc<StdMutex<Vec<Vec<String>>>>) -> Vec<Vec<String>> {
        probe.lock().expect("lock").clone()
    }

    /// 注入型 P2P 执行器：记下每次派发的（收件人 / 入参 / 会话 id），返回固定结果
    /// （与 `team_runtime/message_router.rs` 测试里的替身同形）。
    struct StubExecutor {
        calls: StdMutex<Vec<Dispatch>>,
        response: Value,
    }

    struct Dispatch {
        agent_id: String,
        inputs: Value,
        session_id: Option<String>,
    }

    #[async_trait]
    impl TeamAgentExecutor for StubExecutor {
        async fn run_agent(
            &self,
            agent_id: &str,
            inputs: Value,
            session: Option<Session>,
        ) -> Result<Value, BaseError> {
            self.calls.lock().expect("lock").push(Dispatch {
                agent_id: agent_id.to_string(),
                inputs,
                session_id: session.as_ref().map(|s| s.get_session_id().to_string()),
            });
            Ok(self.response.clone())
        }
    }

    /// 注入型事件槽：记下路由发出的每个事件与载荷（P2P 事件里带着 `sender`）。
    #[derive(Default)]
    struct StubEvents {
        seen: StdMutex<Vec<(TeamEvent, TeamEventPayload)>>,
    }

    #[async_trait]
    impl TeamEvents for StubEvents {
        async fn emit(&self, event: TeamEvent, payload: TeamEventPayload) {
            self.seen.lock().expect("lock").push((event, payload));
        }
    }

    /// 本模块异步用例的串行闸（M22 收口时加）。
    ///
    /// 每个用例都要把成员登记进**进程全局**的 agent 注册表（`team_with_ports`
    /// 里的 `TeamRuntime::register_agent`），并通过 `setup_hierarchy` → `build_agent`
    /// 按 id **取回**；而本模块的 fixture 普遍用 `"root"` / `"child"` 这类同名 id。
    /// 并行执行时两个用例会互相覆写同名条目：甲的 `setup_hierarchy` 取到乙的工厂，
    /// 于是乙的 `built` 探针多一条（`["root","root"]`）或甲的一条都没有（`[]`）——
    /// 这正是 M22 全量并行回归里发现的失败形态（4 次并行跑、4 次失败）。
    ///
    /// 本批五道门禁本就规定 lib 用例**单线程**跑（方案 §11），此闸是并行跑时的
    /// 第二道保险；它不改任何生产路径，只让本模块的用例彼此串行。
    /// 中毒当未中毒处理：某个用例 panic 不应连带拖垮后续用例。
    fn registry_serial() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: StdMutex<()> = StdMutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// 造一个注入了替身端口的团队。`Runner::global()` 要在**建团队之前**调——
    /// `TeamRuntime::register_agent` 要往进程全局的 agent 注册表里写（没装就报
    /// 132000）。
    fn team_with_ports(
        root_id: &str,
        team_id: &str,
        response: Value,
    ) -> (HierarchicalTeam, Arc<StubExecutor>, Arc<StubEvents>) {
        let _ = crate::runner::Runner::global();
        let executor = Arc::new(StubExecutor {
            calls: StdMutex::new(Vec::new()),
            response,
        });
        let events = Arc::new(StubEvents::default());
        let runtime = TeamRuntime::new_with_ports(
            None,
            Some(Arc::clone(&executor) as Arc<dyn TeamAgentExecutor>),
            Some(Arc::clone(&events) as Arc<dyn TeamEvents>),
        );
        let team = HierarchicalTeam::new(team_card(team_id), config(root_id), Some(runtime));
        (team, executor, events)
    }

    /// 派发记录（收件人 / 入参 / 会话 id）。
    fn dispatches(executor: &Arc<StubExecutor>) -> Vec<(String, Value, Option<String>)> {
        executor
            .calls
            .lock()
            .expect("lock")
            .iter()
            .map(|call| {
                (
                    call.agent_id.clone(),
                    call.inputs.clone(),
                    call.session_id.clone(),
                )
            })
            .collect()
    }

    /// P2P 事件载荷里的 `sender`（路由在 `TeamEvent::P2pReceived` 上带出来）。
    fn p2p_senders(events: &Arc<StubEvents>) -> Vec<String> {
        events
            .seen
            .lock()
            .expect("lock")
            .iter()
            .filter(|(event, _)| *event == TeamEvent::P2pReceived)
            .filter_map(|(_, payload)| payload.get("sender").and_then(Value::as_str))
            .map(str::to_string)
            .collect()
    }

    /// 收下一个替身当成员（不带父）。
    async fn add_member(team: &mut HierarchicalTeam, member: &Stub, parent: Option<&str>) {
        team.add_agent(member.card.clone(), Arc::clone(&member.provider), parent)
            .await
            .expect("add agent");
    }

    /// 跑完整条流（正常路径下它会自然结束）。
    async fn collect_frames(team: HierarchicalTeam, message: Value) -> Vec<Value> {
        Box::new(team).stream(message, None).collect().await
    }

    // ---- 1. 构造（Python `TestHierarchicalTeamInit`）----

    /// Python `test_card_stored` + `test_team_id_matches_card_name`。
    #[test]
    fn the_card_is_stored_and_the_team_id_follows_the_card_name() {
        let card = team_card("my_ht_team");
        let team = HierarchicalTeam::new(card.clone(), config("root"), None);
        assert_eq!(team.core().card(), &card);
        assert_eq!(team.team_id(), "my_ht_team");
    }

    /// Python `test_config_stored` + `test_root_agent_id_in_config`。
    #[test]
    fn the_config_is_stored() {
        let cfg = config("r1");
        let team = HierarchicalTeam::new(team_card("t2"), cfg.clone(), None);
        assert_eq!(team.hierarchical_config(), &cfg);
        assert_eq!(team.root_agent_id(), "r1");
        assert_eq!(
            team.config(),
            &cfg.base,
            "投给 TeamCore 的是 flattened 的 base"
        );
    }

    /// Python `test_runtime_created_by_default` + `test_runtime_team_id_matches_card_id`
    /// + `test_initial_agent_count_is_zero`。
    #[test]
    fn a_fresh_runtime_is_created_by_default() {
        let team = HierarchicalTeam::new(team_card("tid_abc"), config("root"), None);
        let runtime = team.core().runtime();
        assert_eq!(runtime.team_id(), "tid_abc");
        assert!(!runtime.is_running(), "还没跑起来");
        assert_eq!(team.get_agent_count(), 0);
    }

    /// Python `test_custom_runtime_accepted`。
    #[test]
    fn a_custom_runtime_is_accepted() {
        let runtime = TeamRuntime::new(None);
        let team =
            HierarchicalTeam::new(team_card("t3"), config("root"), Some(Arc::clone(&runtime)));
        assert!(Arc::ptr_eq(team.core().runtime(), &runtime));
    }

    /// Python `test_configure_replaces_config`；顺带见证差异 6：换配置后入口 id
    /// 仍是 `__init__` 抓的那个（Python 亦如此）。
    #[test]
    fn configure_replaces_the_config() {
        let mut team = HierarchicalTeam::new(team_card("t4"), config("root"), None);
        let new_cfg = config("new_root");
        team.configure(new_cfg.clone());
        assert_eq!(team.hierarchical_config(), &new_cfg);
        assert_eq!(team.config(), &new_cfg.base);
        assert_eq!(team.root_agent_id(), "root", "差异 6：入口 id 不随配置重指");
    }

    // ---- 2. add_agent（Python `TestHierarchicalTeamAddAgent`）----

    /// Python `test_registers_in_runtime` + `test_add_multiple` +
    /// `test_increments_count` + `test_card_appended_to_team_card_agent_cards`
    /// （四例同一处委派：`TeamCore::add_agent` 的既有行为 M13 已覆盖，这里并成
    /// 一条见证三参固有版照走委派）。
    #[tokio::test]
    async fn adding_members_registers_them_in_the_runtime() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("a1", "t5", json!({}));
        let first = stub("a1", json!({}), vec![]);
        let second = stub("a2", json!({}), vec![]);
        add_member(&mut team, &first, None).await;
        add_member(&mut team, &second, None).await;

        let runtime = team.core().runtime();
        assert!(runtime.has_agent("a1"));
        assert!(runtime.has_agent("a2"));
        assert_eq!(team.get_agent_count(), 2);
        let member_ids: Vec<String> = team
            .core()
            .card()
            .agent_cards
            .iter()
            .map(|card| card.id().to_string())
            .collect();
        assert_eq!(member_ids, vec!["a1", "a2"]);
    }

    // Python `test_returns_self` / `test_method_chaining_multiple_calls` **不移植**：
    // 两者都断言链式返回 `self`，而 Rust 的 `add_agent` 是 `async` + `Result`
    // （`TeamCore::add_agent` 本就是异步的），链式形态随 M13 的定案不移植。

    /// Python `test_duplicate_returns_self_no_raise`：重名的第二次是空操作。
    #[tokio::test]
    async fn a_duplicate_add_is_a_no_op() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("dup", "t6", json!({}));
        let first = stub("dup", json!({}), vec![]);
        add_member(&mut team, &first, None).await;
        let again = stub("dup", json!({}), vec![]);
        add_member(&mut team, &again, None).await;

        assert_eq!(team.get_agent_count(), 1);
        assert!(
            built_ids(&again.built).is_empty(),
            "重名的 provider 根本不该被调用"
        );
    }

    /// Python `test_beyond_max_raises`：三参固有版照走 `TeamCore` 的上限检查。
    #[tokio::test]
    async fn adding_beyond_max_agents_fails() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("x1", "t7", json!({}));
        team.configure(HierarchicalTeamConfig::with_base(
            agent_card("x1"),
            TeamConfig::new().configure_max_agents(1),
        ));
        let first = stub("x1", json!({}), vec![]);
        add_member(&mut team, &first, None).await;

        let second = stub("x2", json!({}), vec![]);
        let error = team
            .add_agent(second.card.clone(), Arc::clone(&second.provider), None)
            .await
            .expect_err("超出 max_agents");
        assert_eq!(error.status(), StatusCode::AgentGroupAddRuntimeError);
    }

    /// Python `test_with_parent_registers_child`：带父的子卡既登记进运行时，
    /// 也排进待接线队列。
    #[tokio::test]
    async fn a_child_is_registered_and_queued_under_its_parent() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root", "t8", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;
        let child = stub("child", json!({}), vec![]);
        add_member(&mut team, &child, Some("root")).await;

        assert!(team.core().runtime().has_agent("child"));
        let queued = team.pending_children();
        assert_eq!(queued.len(), 1);
        let child_ids: Vec<String> = queued["root"]
            .iter()
            .map(|card| card.id().to_string())
            .collect();
        assert_eq!(child_ids, vec!["child"]);
    }

    // ---- 3. pending 队列与接线（Python `TestHierarchicalTeamPendingChildren`）----

    /// Python `test_no_parent_does_not_create_pending_entry`：不带父就不排队。
    #[tokio::test]
    async fn adding_without_a_parent_queues_nothing() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root", "t9", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;

        assert!(team.pending_children().is_empty());
    }

    /// Python `test_multiple_children_under_same_parent`：同一个父下的多张卡按
    /// 登记顺序排队。
    #[tokio::test]
    async fn several_children_under_one_parent_are_queued_in_order() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("parent_a", "t10", json!({}));
        let parent = stub("parent_a", json!({}), vec![]);
        add_member(&mut team, &parent, None).await;
        for id in ["child_0", "child_1", "child_2"] {
            let child = stub(id, json!({}), vec![]);
            add_member(&mut team, &child, Some("parent_a")).await;
            assert!(team.core().runtime().has_agent(id));
        }

        let child_ids: Vec<String> = team.pending_children()["parent_a"]
            .iter()
            .map(|card| card.id().to_string())
            .collect();
        assert_eq!(child_ids, vec!["child_0", "child_1", "child_2"]);
    }

    /// Python `test_children_under_different_parents`。
    #[tokio::test]
    async fn children_under_different_parents_are_queued_separately() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("p1", "t11", json!({}));
        let first = stub("p1", json!({}), vec![]);
        add_member(&mut team, &first, None).await;
        let second = stub("p2", json!({}), vec![]);
        add_member(&mut team, &second, None).await;
        let child_of_p1 = stub("child_p1", json!({}), vec![]);
        let child_of_p2 = stub("child_p2", json!({}), vec![]);
        add_member(&mut team, &child_of_p1, Some("p1")).await;
        add_member(&mut team, &child_of_p2, Some("p2")).await;

        let queued = team.pending_children();
        assert_eq!(queued.len(), 2);
        assert_eq!(queued["p1"][0].id(), "child_p1");
        assert_eq!(queued["p2"][0].id(), "child_p2");
    }

    /// Python `test_setup_hierarchy_wires_child_to_ability_manager`：接线落在从
    /// **全局注册表取回**的那个父 agent 实例上（Python 断言 `ability_manager.add`
    /// 被调一次；Rust 用替身**丢弃时**的能力快照见证，见模块文档差异 3）。
    #[tokio::test]
    async fn setup_hierarchy_wires_a_child_into_the_parent_ability_manager() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root", "t12", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;
        let child = stub("wired_child", json!({}), vec![]);
        add_member(&mut team, &child, Some("root")).await;

        team.setup_hierarchy().await.expect("setup_hierarchy");

        let snapshots = ability_snapshots(&root.abilities);
        assert_eq!(snapshots.len(), 1, "父 agent 被取回一次");
        assert_eq!(snapshots[0], vec!["wired_child"]);
        assert_eq!(built_ids(&root.built), vec!["root"]);
    }

    /// Python `test_setup_hierarchy_clears_pending_after_execution`：第二次调用
    /// 不再取父 agent（队列已清）。
    #[tokio::test]
    async fn setup_hierarchy_clears_the_queue_after_wiring() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root", "t13", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;
        let child = stub("clear_child", json!({}), vec![]);
        add_member(&mut team, &child, Some("root")).await;

        team.setup_hierarchy().await.expect("first setup");
        assert!(team.pending_children().is_empty(), "接线后清队列");
        team.setup_hierarchy().await.expect("second setup");

        assert_eq!(built_ids(&root.built), vec!["root"], "第二次不再取父 agent");
    }

    /// Python `test_setup_hierarchy_skipped_when_no_pending`：没有待接线就整个
    /// 跳过（连资源管理器都不碰）。
    #[tokio::test]
    async fn setup_hierarchy_is_a_no_op_without_pending_children() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root", "t14", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;

        team.setup_hierarchy().await.expect("no-op");

        assert!(built_ids(&root.built).is_empty());
    }

    // ---- 4. assert_ready（Python `TestHierarchicalTeamAssertReady`）----

    /// Python `test_raises_when_root_not_registered` +
    /// `test_error_message_contains_root_id`。
    #[tokio::test]
    async fn assert_ready_fails_when_the_root_is_not_registered() {
        let _serial = registry_serial();
        let (team, _executor, _events) = team_with_ports("missing_root", "t15", json!({}));
        let error = team.assert_ready().expect_err("入口还没登记");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error.message().contains("missing_root"),
            "{}",
            error.message()
        );
    }

    /// Python `test_passes_when_root_registered`。
    #[tokio::test]
    async fn assert_ready_passes_when_the_root_is_registered() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root_ok", "t16", json!({}));
        let root = stub("root_ok", json!({}), vec![]);
        add_member(&mut team, &root, None).await;

        team.assert_ready().expect("入口已登记");
    }

    // ---- 5. invoke（Python `TestHierarchicalTeamInvoke`）----

    /// Python `test_raises_when_root_not_registered`：`invoke` 的预检先炸。
    #[tokio::test]
    async fn invoke_fails_when_the_root_is_not_registered() {
        let _serial = registry_serial();
        let (mut team, executor, _events) = team_with_ports("no_root", "t17", json!({}));
        let error = team
            .invoke(json!({ "query": "hello" }), None)
            .await
            .expect_err("预检应拦下");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(dispatches(&executor).is_empty(), "预检失败不该派发");
    }

    /// Python `test_returns_result_from_root_agent`：入口 agent 的结果原样返回。
    #[tokio::test]
    async fn invoke_returns_the_root_agents_result() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) =
            team_with_ports("root", "t18", json!({ "answer": "42" }));
        let root = stub("root", json!({ "ignored": true }), vec![]);
        add_member(&mut team, &root, None).await;

        let result = team
            .invoke(json!({ "query": "hello" }), None)
            .await
            .expect("invoke succeeds");
        assert_eq!(result, json!({ "answer": "42" }));
    }

    /// Python `test_send_called_with_root_as_recipient` +
    /// `test_send_called_with_team_card_as_sender`：收件人是入口 agent，发送方是
    /// 团队卡 id（后者从路由的 P2P 事件载荷里读，见 `p2p_senders`）。
    #[tokio::test]
    async fn invoke_sends_to_the_root_with_the_team_card_as_sender() {
        let _serial = registry_serial();
        let (mut team, executor, events) = team_with_ports("root", "team_abc", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;

        team.invoke(json!({ "q": "test" }), None)
            .await
            .expect("invoke succeeds");

        let calls = dispatches(&executor);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "root");
        assert_eq!(p2p_senders(&events), vec!["team_abc"]);
    }

    /// Python `test_send_includes_session_id` + `test_reuses_conversation_id_from_message`：
    /// 会话 id 有值；消息里带 `conversation_id` 时复用它。
    #[tokio::test]
    async fn invoke_passes_the_team_session_id() {
        let _serial = registry_serial();
        let (mut team, executor, _events) = team_with_ports("root", "t19", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;

        team.invoke(json!({ "conversation_id": "cid-001", "q": "t" }), None)
            .await
            .expect("invoke with conversation_id");
        let calls = dispatches(&executor);
        assert_eq!(calls[0].2.as_deref(), Some("cid-001"));

        team.invoke(json!({ "q": "t" }), None)
            .await
            .expect("invoke without conversation_id");
        let calls = dispatches(&executor);
        let fresh = calls[1].2.as_deref().expect("新 uuid 会话");
        assert!(!fresh.is_empty());
        assert_ne!(fresh, "cid-001");
    }

    /// Python `test_invoke_passes_message_to_send` + `test_invoke_with_string_input`：
    /// 入参原样交给入口 agent（字符串也照传）。
    #[tokio::test]
    async fn invoke_passes_the_message_through_unchanged() {
        let _serial = registry_serial();
        let (mut team, executor, _events) = team_with_ports("root", "t20", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;

        let message = json!({ "question": "what is 2+2" });
        team.invoke(message.clone(), None)
            .await
            .expect("invoke dict");
        team.invoke(json!("plain string input"), None)
            .await
            .expect("invoke string");

        let calls = dispatches(&executor);
        assert_eq!(calls[0].1, message);
        assert_eq!(calls[1].1, json!("plain string input"));
    }

    /// Python `test_invoke_calls_setup_hierarchy`：派发之前先把层级接好（队列清空
    /// 且父 agent 实例上真的多了这张子卡）。
    #[tokio::test]
    async fn invoke_wires_the_hierarchy_before_sending() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root", "t21", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;
        let child = stub("wired_child", json!({}), vec![]);
        add_member(&mut team, &child, Some("root")).await;

        team.invoke(json!({ "q": "x" }), None)
            .await
            .expect("invoke succeeds");

        assert!(team.pending_children().is_empty());
        assert_eq!(
            ability_snapshots(&root.abilities),
            vec![vec!["wired_child"]]
        );
    }

    // ---- 6. stream（Python `TestHierarchicalTeamStream`）----

    /// Python `test_raises_when_root_not_registered`：预检失败折成一帧错误帧
    /// （差异 7——Rust 的 `BaseTeam::stream` 只能吐 `Value`）。
    #[tokio::test]
    async fn stream_reports_a_precheck_failure_as_an_error_frame() {
        let _serial = registry_serial();
        let (team, _executor, _events) = team_with_ports("no_root", "t22", json!({}));
        let frames = collect_frames(team, json!({ "q": "hi" })).await;

        assert_eq!(frames.len(), 1, "预检失败只出一帧");
        assert_eq!(frames[0]["type"], json!("error"));
        assert!(
            frames[0]["payload"]["output"]
                .as_str()
                .unwrap_or_default()
                .contains("no_root"),
            "{:?}",
            frames[0]
        );
    }

    /// Python `test_stream_completes_without_error` + `test_stream_sends_to_root_agent`：
    /// 入口 agent 的帧原样透出，且只造了入口这一个实例。
    #[tokio::test]
    async fn stream_forwards_the_root_agents_chunks() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root", "t23", json!({}));
        let root = stub(
            "root",
            json!({}),
            vec![OutputSchema::answer("hi"), OutputSchema::answer("there")],
        );
        add_member(&mut team, &root, None).await;
        let other = stub("other", json!({}), vec![OutputSchema::answer("nope")]);
        add_member(&mut team, &other, None).await;

        let frames = collect_frames(team, json!({ "q": "hi" })).await;

        let outputs: Vec<Value> = frames
            .iter()
            .map(|frame| frame["payload"]["output"].clone())
            .collect();
        assert_eq!(outputs, vec![json!("hi"), json!("there")]);
        assert_eq!(
            built_ids(&other.built),
            Vec::<String>::new(),
            "只取入口 agent"
        );
    }

    /// Python `test_stream_sender_is_team_card_id` + 同族用例的 `conversation_id`
    /// 断言：入口 agent 收到的入参补上了 `conversation_id` 与 `sender`。
    #[tokio::test]
    async fn stream_sets_the_sender_and_conversation_id() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root", "stream_team", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;

        let frames = collect_frames(team, json!({ "q": "hi", "conversation_id": "cid-9" })).await;
        assert!(frames.is_empty(), "替身没吐帧");

        let seen = seen(&root.inputs);
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0]["sender"], json!("stream_team"));
        assert_eq!(seen[0]["conversation_id"], json!("cid-9"));
        assert_eq!(seen[0]["q"], json!("hi"), "原字典的键保留");
    }

    /// Python `test_stream_with_string_input`：字符串入参整份落进 `query`。
    #[tokio::test]
    async fn stream_wraps_a_string_input_as_query() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root", "t24", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;

        let _ = collect_frames(team, json!("plain string")).await;

        let seen = seen(&root.inputs);
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0]["query"], json!("plain string"));
        assert!(
            seen[0]["conversation_id"]
                .as_str()
                .is_some_and(|id| !id.is_empty()),
            "{:?}",
            seen[0]
        );
        assert_eq!(seen[0]["sender"], json!("t24"));
    }

    /// Python `test_stream_calls_setup_hierarchy`：跑之前先把层级接好。
    ///
    /// 顺带见证差异 3 的可观测后果：`stream` 里入口 agent 被取回**两次**——一次是
    /// `setup_hierarchy` 接线（接线落在这个临时实例上），一次是 `_run` 自己取来跑
    /// （新实例，看不到刚才的接线）。两次都过工厂，Python 同形。
    #[tokio::test]
    async fn stream_wires_the_hierarchy_before_running() {
        let _serial = registry_serial();
        let (mut team, _executor, _events) = team_with_ports("root", "t25", json!({}));
        let root = stub("root", json!({}), vec![]);
        add_member(&mut team, &root, None).await;
        let child = stub("wired_child", json!({}), vec![]);
        add_member(&mut team, &child, Some("root")).await;

        let _ = collect_frames(team, json!({ "q": "x" })).await;

        assert_eq!(
            ability_snapshots(&root.abilities),
            vec![vec!["wired_child".to_string()], Vec::<String>::new()]
        );
        assert_eq!(built_ids(&root.built), vec!["root", "root"]);
    }

    // ---- 7. 差异 8 的错误帧形态 ----

    /// 入口 agent 在运行时里登记了、却**不在资源管理器里**（Python 是
    /// `None.stream` 的 `AttributeError`）：`_run` 的 except 分支落一帧
    /// `{"output": …, "result_type": "error"}`——经会话归一化后是
    /// `type="message"`，**不是** `OutputSchema::error`（那是差异 7 的预检帧）。
    #[tokio::test]
    async fn stream_writes_the_python_shaped_error_frame_when_the_agent_is_missing() {
        let _serial = registry_serial();
        let (team, executor, _events) = team_with_ports("t26_ghost", "t26", json!({}));
        let ghost = stub("t26_ghost", json!({}), vec![]);
        // 只登记进运行时的**本地卡表**（`None` = 没有全局注册表 → 资源管理器里
        // 查不到），于是预检能过、取 agent 取不到。
        let runtime = Arc::clone(team.core().runtime());
        let _ = runtime
            .register_agent_with(ghost.card.clone(), Arc::clone(&ghost.provider), None)
            .await;
        team.assert_ready().expect("入口已在运行时里");
        assert!(built_ids(&ghost.built).is_empty());
        assert!(dispatches(&executor).is_empty());

        let frames = collect_frames(team, json!({ "q": "hi" })).await;

        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0]["type"], json!("message"));
        assert_eq!(frames[0]["payload"]["result_type"], json!("error"));
        assert!(
            frames[0]["payload"]["output"]
                .as_str()
                .unwrap_or_default()
                .contains("t26_ghost"),
            "{:?}",
            frames[0]
        );
    }
}
