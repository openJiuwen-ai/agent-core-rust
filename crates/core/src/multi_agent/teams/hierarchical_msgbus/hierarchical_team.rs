//! `HierarchicalTeam` — 消息总线式分层团队（M20）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.hierarchical_msgbus.hierarchical_team`
//! （`hierarchical_team.py`，180 行）。与 M19 的 agents-as-tools 版不同，这里的团队
//! **不**自己接线层级——层级由监督者 agent 的 `P2PAbilityManager` 表达（子 agent 卡
//! 对监督者表现为工具），团队只负责"把入口消息交给监督者"：
//!
//! ```text
//! invoke(message)
//!   ├─ _assert_ready（监督者 id 配了？监督者已在运行时里注册？）
//!   ├─ timeout = 入参 ?? config.timeout
//!   └─ standalone 会话（teams/utils）
//!        └─ runtime.send(message, recipient=监督者, sender=团队卡 id, timeout)
//! ```
//!
//! `stream` 走同一套预检，然后在 standalone 会话里把结果写成 `{"output": …}` 一帧
//! （写失败只记 warning，Python 同辦）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `HierarchicalTeam(card, config)` | [`HierarchicalTeam::new`] | 运行时走 `Option`，见差异 1 |
//! | `self.config` | [`HierarchicalTeam::hierarchical_config`] | 差异 1 |
//! | `self._supervisor_id` | [`HierarchicalTeam::supervisor_id`] | 差异 2：空串 ⇒ `None` |
//! | `self._supervisor_instance` | （未移植） | 差异 3：Python 里的死字段 |
//! | `add_agent(card, provider) -> self` | [`BaseTeam::add_agent`] | 差异 4：不返回 `self` |
//! | `_assert_ready()` | [`HierarchicalTeam::assert_ready`] | 逐条对齐 |
//! | `invoke(message, session, timeout=None)` | [`BaseTeam::invoke`] / [`HierarchicalTeam::invoke_with_timeout`] | 差异 5 |
//! | `stream(message, session, timeout=None)` | [`BaseTeam::stream`] / [`HierarchicalTeam::stream_with_timeout`] | 差异 5、6 |
//!
//! # 与 Python 的差异
//!
//! 1. **配置分两份存**：与 M18/M19 同一处置——Python 的 `team.config` 就是
//!    [`HierarchicalTeamConfig`]；Rust 的 [`TeamCore`] 只认
//!    [`TeamConfig`](crate::multi_agent::config::TeamConfig)，故本结构体另存一份
//!    完整配置（[`HierarchicalTeam::hierarchical_config`] 取），投给 `TeamCore`
//!    的是其中 flattened 的 `base`。
//! 2. **`_supervisor_id` 是 `Option<String>`，`None` 的含义取空串**：Python 的
//!    `AgentCard.id` 是 `Optional[str]`，`_assert_ready` 的第一个分支就是
//!    "`id` 是 `None`"；Rust 的 [`AgentCard::id`] 返回 `&str`，故把**空串**当作那
//!    个 `None`（[`HierarchicalTeam::new`] 里映射一次）。第二个分支（配了 id 但没
//!    注册）与 Python 逐字对齐。
//! 3. **`_supervisor_instance` 不移植**：Python 里那个字段只在 `__init__` 被赋
//!    `None`，全文再无读写——照搬只会给 Rust 留一个 `#[allow(dead_code)]`。
//! 4. **`add_agent` 不返回 `self`**：链式 `return self` 随 M13 的定案**不移植**
//!    （M19 同款处置）；Rust 的形态就是 [`BaseTeam::add_agent`] 的
//!    `Result<(), BaseError>`。**本类覆写 trait 的同名默认实现**（Python 里也是
//!    `super().add_agent(...)` 之后再补监督者那一支），故
//!    `super().add_agent` 一步直接落在 [`TeamCore::add_agent`] 上。
//! 5. **`timeout` 关键字 → 具名方法**：Python 的 `invoke` / `stream` 都收
//!    `timeout=None`（`None` 时取 `config.timeout`）。Rust 的
//!    [`BaseTeam::invoke`] / [`BaseTeam::stream`] 没有这个参数，且**不能**用同名
//!    固有方法遮蔽（那会把 trait 的两参版遮掉，泛型调用点会编译不过），故另开
//!    [`HierarchicalTeam::invoke_with_timeout`] / [`HierarchicalTeam::stream_with_timeout`]；
//!    trait 侧的两个方法等价于 `timeout = None`。
//! 6. **`stream` 的预检错误折成一帧**：Python 的 `_assert_ready()` 在
//!    `standalone_stream_context` **之前**跑，异常直接从异步生成器抛出；Rust 的
//!    [`BaseTeam::stream`] 只能吐 `Value`，故预检失败折成**一帧**
//!    [`OutputSchema::error`]（同 M18/M19）。顺序保真：会话生命周期不开启。
//! 7. **写结果的异常只记 warning**：Python
//!    `except Exception as write_exc: logger.warning(...)`（**吞掉**，流照常收尾）；
//!    Rust 落 `log::warn!` 后返回 `Ok(())`，同办。
//! 8. **`**kwargs` 不移植**：Python 的两个入口都收 `**kwargs` 并原样忽略，Rust 的
//!    签名里没有它可忽略的位置。
//!
//! 层位：第 4 层（随 `multi_agent.teams.hierarchical_msgbus`）；只用同层
//! [`TeamCore`] / [`with_standalone_invoke_context`] 与低层，**不**命名
//! `crate::runner` / `crate::duplexagent`（测试代码除外）。

use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use serde_json::{json, Value};

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::multi_agent::schema::TeamCard;
use crate::multi_agent::team::{BaseTeam, TeamCore};
use crate::multi_agent::team_runtime::TeamRuntime;
use crate::multi_agent::teams::hierarchical_msgbus::hierarchical_config::{
    AgentRuntime, HierarchicalTeamConfig,
};
use crate::multi_agent::teams::utils::{
    with_standalone_invoke_context, with_standalone_stream_context,
};
use crate::multi_agent_bridge::team_metadata;
use crate::session::stream::OutputSchema;
use crate::session::TeamSession;
use crate::agent_base::agent_card::AgentCard;
use crate::agent_base::base_agent::AgentFactory;

/// 消息总线式分层团队（Python `HierarchicalTeam`）。
pub struct HierarchicalTeam {
    /// 团队状态（卡 / 配置 / 运行时），Python 的 `super().__init__(card, config)`。
    core: TeamCore,
    /// 差异 1：完整的团队配置（`TeamCore` 里那份只有 flattened 的 `base`）。
    config: HierarchicalTeamConfig,
    /// Python `self._supervisor_id`（差异 2：空串映射成 `None`）。
    supervisor_id: Option<String>,
}

impl HierarchicalTeam {
    /// Python `HierarchicalTeam(card, config)`：运行时不给就自建一个。
    pub fn new(card: TeamCard, config: HierarchicalTeamConfig) -> Self {
        Self::with_runtime(card, config, None)
    }

    /// Python `BaseTeam.__init__(card, config, runtime=None)` 的那一栏：运行时交给
    /// 调用方（测试注入替身端口时用）。
    pub fn with_runtime(
        card: TeamCard,
        config: HierarchicalTeamConfig,
        runtime: Option<Arc<TeamRuntime>>,
    ) -> Self {
        let core = TeamCore::with_parts(card, Some(config.base.clone()), runtime);
        // 差异 2：Python 的 `Optional[str]` id ↔ Rust 的空串。
        let supervisor_id = match config.supervisor_agent.id() {
            "" => None,
            id => Some(id.to_string()),
        };
        log::debug!(
            "[HierarchicalTeam] Initialized with team_id: {}, supervisor_id: {:?}",
            core.card().id(),
            supervisor_id
        );
        Self {
            core,
            config,
            supervisor_id,
        }
    }

    /// 差异 1：完整的 [`HierarchicalTeamConfig`]（Python 的 `team.config`）。
    pub fn hierarchical_config(&self) -> &HierarchicalTeamConfig {
        &self.config
    }

    /// Agent runtime selected in the team config (`react` default / `duplex`
    /// opt-in). Provider construction is host-owned; this accessor is the
    /// stable seam the JNI/assembly reads.
    pub fn agent_runtime(&self) -> AgentRuntime {
        self.config.agent_runtime
    }

    /// Python `self._supervisor_id`（差异 2）。
    pub fn supervisor_id(&self) -> Option<&str> {
        self.supervisor_id.as_deref()
    }

    /// Python `_assert_ready()`：监督者没配（`id` 为空）或还没在运行时里注册就报
    /// `AGENT_TEAM_EXECUTION_ERROR`。
    pub fn assert_ready(&self) -> Result<(), BaseError> {
        let Some(supervisor_id) = self.supervisor_id.as_deref() else {
            return Err(execution_error(
                "No supervisor configured in HierarchicalTeamConfig.",
            ));
        };
        if self.core.runtime().has_agent(supervisor_id) {
            return Ok(());
        }
        Err(execution_error(&format!(
            "Supervisor '{supervisor_id}' is not registered in runtime. \
             Call add_agent(supervisor_card, supervisor_provider) before invoke()/stream()."
        )))
    }

    /// Python `invoke(message, session=None, timeout=None, **kwargs)`（差异 5：
    /// `timeout` 走具名方法；差异 8：没有 `**kwargs`）。
    pub async fn invoke_with_timeout(
        &mut self,
        message: Value,
        session: Option<Arc<TeamSession>>,
        timeout: Option<f64>,
    ) -> Result<Value, BaseError> {
        self.invoke_shared(message, session, timeout).await
    }

    /// `&self` invoke used by concurrent-turn hosts (Duplex team P0).
    ///
    /// The body only reads `core.runtime()`, `core.card()`, `supervisor_id`
    /// and the config; it does not mutate the team. The `&mut self` trait
    /// entry above keeps the existing `BaseTeam` contract while this method
    /// lets the runtime issue independent turns concurrently.
    pub async fn invoke_shared(
        &self,
        message: Value,
        session: Option<Arc<TeamSession>>,
        timeout: Option<f64>,
    ) -> Result<Value, BaseError> {
        self.assert_ready()?;
        let timeout = timeout.or(self.config.timeout);

        let runtime = Arc::clone(self.core.runtime());
        let card = self.core.card().clone();
        // `assert_ready` 刚查过，这里必然有值。
        let recipient = self.supervisor_id.clone().expect("assert_ready 刚查过");
        let sender = card.id().to_string();
        // The supervisor's agent session is the stable base session, while the
        // team session stays per-turn. Extract the reserved key before the
        // message reaches the model.
        let mut message = message;
        let mut metadata = std::collections::HashMap::new();
        if let Some(object) = message.as_object_mut() {
            if let Some(Value::String(agent_session)) =
                object.remove(team_metadata::AGENT_SESSION_ID)
            {
                if !agent_session.trim().is_empty() {
                    metadata.insert(
                        team_metadata::AGENT_SESSION_ID.to_string(),
                        Value::String(agent_session),
                    );
                }
            }
        }
        let sent = message.clone();
        let team: &HierarchicalTeam = self;
        with_standalone_invoke_context(
            &runtime,
            &card,
            &message,
            session,
            |_team_session, sid| async move {
                log::debug!(
                    "[HierarchicalTeam] invoke start session_id={sid} supervisor={recipient}"
                );
                // Python 走的是 `self.runtime.send`（**不是** `BaseTeam.send`）——
                // 发送方是团队卡，它不是运行时里的成员，队内成员校验会把它拦下。
                let result = team
                    .runtime()
                    .send_with_metadata(sent, &recipient, &sender, Some(&sid), timeout, metadata)
                    .await?;
                log::debug!("[HierarchicalTeam] invoke end session_id={sid}");
                Ok(result)
            },
        )
        .await
    }

    /// Python `stream(message, session=None, timeout=None, **kwargs)`（差异 5、6）。
    pub fn stream_with_timeout(
        self: Box<Self>,
        message: Value,
        session: Option<Arc<TeamSession>>,
        timeout: Option<f64>,
    ) -> Pin<Box<dyn Stream<Item = Value> + Send>> {
        // 预检（Python 在进 `standalone_stream_context` 之前 await）。
        let prepared = async move {
            let this = self;
            this.assert_ready()?;
            let recipient = this.supervisor_id.clone().expect("assert_ready 刚查过");
            let timeout = timeout.or(this.config.timeout);
            log::debug!("[HierarchicalTeam] stream start supervisor={recipient}");
            Ok::<_, BaseError>((
                Arc::clone(this.core.runtime()),
                this.core.card().clone(),
                recipient,
                message,
                session,
                timeout,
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
                    Option<f64>,
                ),
                BaseError,
            >|
             -> Pin<Box<dyn Stream<Item = Value> + Send>> {
                match outcome {
                    Ok((runtime, card, recipient, message, session, timeout)) => {
                        run_stream(runtime, card, recipient, message, session, timeout)
                    }
                    // 差异 6：预检失败折成一帧错误帧，会话生命周期不开启。
                    Err(error) => Box::pin(futures::stream::once(async move {
                        Value::Object(OutputSchema::error(error.message()).to_map())
                    })),
                }
            },
        );
        Box::pin(frames)
    }
}

#[async_trait]
impl BaseTeam for HierarchicalTeam {
    fn core(&self) -> &TeamCore {
        &self.core
    }

    fn core_mut(&mut self) -> &mut TeamCore {
        &mut self.core
    }

    /// Python `add_agent(card, provider)`：`super().add_agent(…)` 之后，若这张卡
    /// 正是监督者，记一条 info 日志并把 config 级 P2P 超时推给运行时（`timeout`
    /// 为 `None` 时**不**推——见 [`HierarchicalTeamConfig::with_timeout`]）。
    ///
    /// 差异 4：不返回 `self`；`super().add_agent` 那一步直接落在 [`TeamCore::add_agent`]。
    async fn add_agent(
        &mut self,
        card: AgentCard,
        provider: AgentFactory,
    ) -> Result<(), BaseError> {
        self.core.add_agent(card.clone(), provider).await?;

        if Some(card.id()) == self.supervisor_id.as_deref() {
            log::info!(
                "[HierarchicalTeam] Registered supervisor '{}' in team '{}'",
                card.id(),
                self.core.card().id()
            );
            if let Some(timeout) = self.config.timeout {
                self.core.runtime().set_p2p_timeout(timeout);
            }
        }
        Ok(())
    }

    /// Python `invoke(message, session=None)`（`timeout` 缺省即 `None`，差异 5）。
    async fn invoke(
        &mut self,
        message: Value,
        session: Option<Arc<TeamSession>>,
    ) -> Result<Value, BaseError> {
        self.invoke_with_timeout(message, session, None).await
    }

    /// Python `stream(message, session=None)`（`timeout` 缺省即 `None`，差异 5）。
    fn stream(
        self: Box<Self>,
        message: Value,
        session: Option<Arc<TeamSession>>,
    ) -> Pin<Box<dyn Stream<Item = Value> + Send>> {
        self.stream_with_timeout(message, session, None)
    }
}

/// Python `_run(team_session, sid)`：把结果发给监督者、等回信，再写成
/// `{"output": …}` 一帧（写失败只记 warning，差异 7）。
fn run_stream(
    runtime: Arc<TeamRuntime>,
    card: TeamCard,
    recipient: String,
    message: Value,
    session: Option<Arc<TeamSession>>,
    timeout: Option<f64>,
) -> Pin<Box<dyn Stream<Item = Value> + Send>> {
    let sender = card.id().to_string();
    // 发送走运行时（同 `invoke`：发送方是团队卡，不是队内成员），故先克隆一份。
    let send_runtime = Arc::clone(&runtime);
    let frames = with_standalone_stream_context(
        runtime,
        card,
        message.clone(),
        session,
        move |team_session, sid| async move {
            let result = send_runtime
                .send(message, &recipient, &sender, Some(&sid), timeout)
                .await?;
            // Python `if result is not None:`（Rust 的 None 是 `Value::Null`）。
            if !result.is_null() {
                if let Err(error) = team_session.write_stream(json!({ "output": result })).await {
                    log::warn!(
                        "[HierarchicalTeam] failed to write final result to stream: {error}"
                    );
                }
            }
            log::debug!("[HierarchicalTeam] stream end session_id={sid}");
            Ok(())
        },
    );
    Box::pin(frames.map(|frame| match frame {
        Ok(value) => value,
        Err(error) => Value::Object(OutputSchema::error(error.message()).to_map()),
    }))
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
    use std::time::Duration as StdDuration;

    use async_trait::async_trait;

    use crate::multi_agent_bridge::{TeamAgentExecutor, TeamEvent, TeamEventPayload, TeamEvents};
    use crate::session::Session;

    // ---- 夹具（Python `_sv_card` / `_sub_card` / `_team_card` / `_make_team`）----

    fn supervisor_card(id: &str) -> AgentCard {
        AgentCard::new(id, id, "supervisor agent")
    }

    fn sub_card(id: &str) -> AgentCard {
        AgentCard::new(id, id, &format!("sub-agent {id}"))
    }

    fn team_card(team_id: &str) -> TeamCard {
        TeamCard::new(team_id, team_id, "hierarchical msgbus team")
    }

    fn config(supervisor_id: &str) -> HierarchicalTeamConfig {
        HierarchicalTeamConfig::new(supervisor_card(supervisor_id))
    }

    /// 只登记"不调 provider"的桩：本团队不自己跑 agent，成员实例不会被取。
    fn never_built() -> AgentFactory {
        Arc::new(|| panic!("provider must not be called by the msgbus team"))
    }

    /// 注入型 P2P 执行器：记下每次派发的（收件人 / 入参 / 会话 id），回固定结果；
    /// `delay` 非空时先睡一会儿再回（见证 P2P 超时链路，同
    /// `message_bus.rs` 的 `TimeoutExecutor`）。
    struct StubExecutor {
        calls: StdMutex<Vec<Dispatch>>,
        response: Value,
        delay: Option<StdDuration>,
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
            if let Some(delay) = self.delay {
                tokio::time::sleep(delay).await;
            }
            Ok(self.response.clone())
        }
    }

    /// 注入型事件槽：本模块不关心事件，收下即可（端口要求非空）。
    #[derive(Default)]
    struct StubEvents {
        seen: StdMutex<Vec<TeamEvent>>,
    }

    #[async_trait]
    impl TeamEvents for StubEvents {
        async fn emit(&self, event: TeamEvent, _payload: TeamEventPayload) {
            self.seen.lock().expect("lock").push(event);
        }
    }

    /// 造一个注入了替身端口的团队（`Runner::global()` 要在建之前调——
    /// `TeamCore::add_agent` 往进程全局的 agent 注册表里写）。
    fn team_with_ports(
        supervisor_id: &str,
        team_id: &str,
        response: Value,
    ) -> (HierarchicalTeam, Arc<StubExecutor>, Arc<StubEvents>) {
        team_with_config(supervisor_id, team_id, response, config(supervisor_id))
    }

    /// 同上，但配置由调用方给（`timeout` 相关的几条用例要用非缺省配置建团队）。
    fn team_with_config(
        supervisor_id: &str,
        team_id: &str,
        response: Value,
        cfg: HierarchicalTeamConfig,
    ) -> (HierarchicalTeam, Arc<StubExecutor>, Arc<StubEvents>) {
        team_with_delay(supervisor_id, team_id, response, cfg, None)
    }

    /// 再造一层：给替身执行器加一个延迟（见证 P2P 超时链路）。
    fn team_with_delay(
        supervisor_id: &str,
        team_id: &str,
        response: Value,
        cfg: HierarchicalTeamConfig,
        delay: Option<StdDuration>,
    ) -> (HierarchicalTeam, Arc<StubExecutor>, Arc<StubEvents>) {
        let _ = crate::runner::Runner::global();
        let executor = Arc::new(StubExecutor {
            calls: StdMutex::new(Vec::new()),
            response,
            delay,
        });
        let events = Arc::new(StubEvents::default());
        let runtime = TeamRuntime::new_with_ports(
            None,
            Some(Arc::clone(&executor) as Arc<dyn TeamAgentExecutor>),
            Some(Arc::clone(&events) as Arc<dyn TeamEvents>),
        );
        let team = HierarchicalTeam::with_runtime(team_card(team_id), cfg, Some(runtime));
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

    /// 把监督者登记进团队（Python 的 `team.add_agent(_sv_card(id), lambda: MagicMock())`）。
    async fn add_supervisor(team: &mut HierarchicalTeam, supervisor_id: &str) {
        team.add_agent(supervisor_card(supervisor_id), never_built())
            .await
            .expect("add supervisor");
    }

    /// 跑完整条流。
    async fn collect_frames(team: HierarchicalTeam, message: Value) -> Vec<Value> {
        Box::new(team).stream(message, None).collect().await
    }

    // 泛型见证：`HierarchicalTeam` 真的是一个 [`BaseTeam`]（Python `isinstance(x, BaseTeam)`）。
    fn as_base_team<T: BaseTeam>(team: &T) -> &str {
        team.card().id()
    }

    // ---- 1. 构造（Python `TestHierarchicalTeamInit`）----

    /// Python `test_card_stored`（`team.card is card` → `TeamCore` 存的是同一张卡）。
    #[test]
    fn the_team_card_is_stored() {
        let card = team_card("my_team");
        let team = HierarchicalTeam::new(card.clone(), config("supervisor"));
        assert_eq!(team.card(), &card);
    }

    /// Python `test_config_stored`（`team.config is cfg`）。
    #[test]
    fn the_config_is_stored() {
        let cfg = config("sv_cfg");
        let team = HierarchicalTeam::new(team_card("t"), cfg.clone());
        assert_eq!(team.hierarchical_config(), &cfg);
        assert_eq!(
            team.config(),
            &cfg.base,
            "投给 TeamCore 的是 flattened 的 base"
        );
        assert_eq!(team.supervisor_id(), Some("sv_cfg"));
    }

    /// Python `test_runtime_created`：Rust 侧"运行时是需要的那个类型"表现为它活着
    /// 能用（P2P 超时读写一趟）。
    #[test]
    fn a_live_runtime_is_created() {
        let team = HierarchicalTeam::new(team_card("t_live"), config("supervisor"));
        let runtime = team.runtime();
        runtime.set_p2p_timeout(7.5);
        assert_eq!(runtime.p2p_timeout(), 7.5);
    }

    /// Python `test_runtime_has_no_agents_initially`。
    #[test]
    fn a_fresh_team_has_no_agents() {
        let team = HierarchicalTeam::new(team_card("t_empty"), config("supervisor"));
        assert_eq!(team.get_agent_count(), 0);
    }

    /// Python `test_is_base_team`。
    #[test]
    fn it_is_a_base_team() {
        let team = HierarchicalTeam::new(team_card("t_is_base"), config("supervisor"));
        assert_eq!(as_base_team(&team), "t_is_base");
    }

    // ---- 2. add_agent（Python `TestHierarchicalTeamAddAgent`）----

    /// Python `test_registers_agent_in_runtime`。
    #[tokio::test]
    async fn adding_an_agent_registers_it_in_the_runtime() {
        let (mut team, _executor, _events) = team_with_ports("supervisor", "t_add", json!({}));
        team.add_agent(sub_card("a1"), never_built())
            .await
            .expect("add");

        assert!(team.runtime().has_agent("a1"));
    }

    /// Python `test_agent_count_increments`。
    ///
    /// Python `test_returns_self_for_chaining` **不移植**——链式 `return self` 随
    /// M13 定案不落（差异 4），Rust 的返回值是 `Result<(), BaseError>`，没有可断言的
    /// `self` 身份。
    #[tokio::test]
    async fn the_agent_count_increments() {
        let (mut team, _executor, _events) = team_with_ports("supervisor", "t_count", json!({}));
        assert_eq!(team.get_agent_count(), 0);

        team.add_agent(sub_card("a1"), never_built())
            .await
            .expect("add");
        assert_eq!(team.get_agent_count(), 1);
        team.add_agent(sub_card("a2"), never_built())
            .await
            .expect("add");
        assert_eq!(team.get_agent_count(), 2);
    }

    /// Python `test_supervisor_card_registered`。
    #[tokio::test]
    async fn the_supervisor_card_registers_normally() {
        let (mut team, _executor, _events) = team_with_ports("sv_add", "t_sv", json!({}));
        add_supervisor(&mut team, "sv_add").await;

        assert!(team.runtime().has_agent("sv_add"));
    }

    /// Python `test_duplicate_agent_does_not_increase_count`。
    #[tokio::test]
    async fn a_duplicate_agent_does_not_increase_the_count() {
        let (mut team, _executor, _events) = team_with_ports("supervisor", "t_dup", json!({}));
        team.add_agent(sub_card("dup"), never_built())
            .await
            .expect("add");
        team.add_agent(sub_card("dup"), never_built())
            .await
            .expect("add");

        assert_eq!(team.get_agent_count(), 1);
    }

    /// Python `test_get_agent_card_after_registration`（`is card` → 等值）。
    #[tokio::test]
    async fn the_registered_card_can_be_looked_up() {
        let (mut team, _executor, _events) = team_with_ports("supervisor", "t_lookup", json!({}));
        let card = sub_card("lookup_me");
        team.add_agent(card.clone(), never_built())
            .await
            .expect("add");

        assert_eq!(team.get_agent_card("lookup_me"), Some(card));
    }

    /// Python `test_list_agents_contains_registered_id`。
    #[tokio::test]
    async fn the_agent_list_contains_the_registered_id() {
        let (mut team, _executor, _events) = team_with_ports("supervisor", "t_list", json!({}));
        team.add_agent(sub_card("listed"), never_built())
            .await
            .expect("add");

        assert!(team.list_agents().contains(&"listed".to_string()));
    }

    /// Python `add_agent` 的监督者分支：`config.timeout` 非 `None` 时推给运行时。
    ///
    /// Python `test_supervisor_registration_emits_info_log` **不移植**——它断言的是
    /// 日志调用（`patch.object(logger, "info")`），Rust 侧没有等价钩子；该分支的
    /// **行为**由本用例（推超时）与下一条（`None` 不推）见证。
    #[tokio::test]
    async fn the_supervisor_registration_pushes_the_config_timeout() {
        let cfg = config("sv_timeout").with_timeout(Some(12.5));
        let (mut team, _executor, _events) =
            team_with_config("sv_timeout", "t_timeout", json!({}), cfg);
        assert_eq!(team.runtime().p2p_timeout(), 1800.0, "推之前是运行时缺省");

        add_supervisor(&mut team, "sv_timeout").await;
        assert_eq!(team.runtime().p2p_timeout(), 12.5);

        // 子 agent 的登记不动这个值。
        team.add_agent(sub_card("plain"), never_built())
            .await
            .expect("add");
        assert_eq!(team.runtime().p2p_timeout(), 12.5);
    }

    /// Python `if self.config.timeout is not None:` 的另一半：`None` 时**不**推。
    #[tokio::test]
    async fn an_unset_config_timeout_is_not_pushed() {
        let cfg = config("sv_none").with_timeout(None);
        let (mut team, _executor, _events) = team_with_config("sv_none", "t_none", json!({}), cfg);
        team.runtime().set_p2p_timeout(99.0);

        add_supervisor(&mut team, "sv_none").await;
        assert_eq!(team.runtime().p2p_timeout(), 99.0);
    }

    // ---- 3. _assert_ready（Python `TestHierarchicalTeamAssertReady`）----

    /// Python `test_raises_when_supervisor_not_registered`。
    #[tokio::test]
    async fn invoke_raises_when_the_supervisor_is_not_registered() {
        let (mut team, _executor, _events) = team_with_ports("sv_missing", "t_ready1", json!({}));
        let error = team
            .invoke(json!({ "query": "hi" }), None)
            .await
            .err()
            .expect("没注册监督者");

        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
        assert!(
            error
                .message()
                .contains("Supervisor 'sv_missing' is not registered"),
            "{}",
            error.message()
        );
    }

    /// Python `test_passes_when_supervisor_registered`。
    #[tokio::test]
    async fn invoke_passes_when_the_supervisor_is_registered() {
        let (mut team, _executor, _events) =
            team_with_ports("sv_ok", "t_ready2", json!({ "ok": true }));
        add_supervisor(&mut team, "sv_ok").await;

        let result = team
            .invoke(json!({ "query": "hi" }), None)
            .await
            .expect("监督者已注册");
        assert_eq!(result, json!({ "ok": true }));
    }

    /// Python `test_raises_when_only_non_supervisor_registered`。
    #[tokio::test]
    async fn invoke_raises_when_only_a_sub_agent_is_registered() {
        let (mut team, _executor, _events) = team_with_ports("sv_real", "t_ready3", json!({}));
        team.add_agent(sub_card("not_supervisor"), never_built())
            .await
            .expect("add");

        let error = team
            .invoke(json!({ "query": "test" }), None)
            .await
            .err()
            .expect("只有子 agent");
        assert_eq!(error.status(), StatusCode::AgentGroupExecutionError);
    }

    /// 差异 2 的第一个分支（Rust 原生）：监督者卡的 `id` 是空串 ⇒ Python 的
    /// `id=None` ⇒ "没配监督者"。
    #[tokio::test]
    async fn an_empty_supervisor_id_is_rejected() {
        let (mut team, _executor, _events) = team_with_ports("", "t_noid", json!({}));
        assert_eq!(team.supervisor_id(), None);

        let error = team
            .invoke(json!({ "query": "hi" }), None)
            .await
            .err()
            .expect("没配监督者");
        assert!(
            error
                .message()
                .contains("No supervisor configured in HierarchicalTeamConfig."),
            "{}",
            error.message()
        );
    }

    // ---- 4. invoke（Python `TestHierarchicalTeamInvoke`）----

    /// Python `test_raises_when_supervisor_not_registered`（invoke 组）。
    #[tokio::test]
    async fn invoking_without_the_supervisor_raises_before_touching_the_bus() {
        let (mut team, executor, _events) = team_with_ports("sv_absent", "t_inv0", json!({}));
        assert!(team.invoke(json!({ "query": "hi" }), None).await.is_err());

        assert!(dispatches(&executor).is_empty(), "预检就该拦下，总线不动");
    }

    /// Python `test_returns_result_from_runtime_send`。
    #[tokio::test]
    async fn invoke_returns_what_the_bus_returns() {
        let (mut team, _executor, _events) =
            team_with_ports("sv", "t_inv1", json!({ "output": "done" }));
        add_supervisor(&mut team, "sv").await;

        let result = team
            .invoke(json!({ "query": "hello" }), None)
            .await
            .expect("invoke");
        assert_eq!(result, json!({ "output": "done" }));
    }

    /// Python `test_send_called_with_supervisor_as_recipient`。
    #[tokio::test]
    async fn invoke_dispatches_to_the_supervisor() {
        let (mut team, executor, _events) = team_with_ports("sv_recv", "t_inv2", json!({}));
        add_supervisor(&mut team, "sv_recv").await;

        team.invoke(json!({ "q": "test" }), None)
            .await
            .expect("invoke");

        let seen = dispatches(&executor);
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, "sv_recv");
        assert_eq!(seen[0].1, json!({ "q": "test" }));
    }

    /// Python `test_send_called_with_session_id`：`session_id` 被转给 `runtime.send`。
    ///
    /// Python 用打桩的 `standalone_invoke_context` 把 id 钉成 `"my-session-42"`；Rust
    /// 侧走真会话（id 是 uuid），故只能断言"有且非空"。
    #[tokio::test]
    async fn invoke_forwards_the_session_id() {
        let (mut team, executor, _events) = team_with_ports("sv_sid", "t_inv3", json!({}));
        add_supervisor(&mut team, "sv_sid").await;

        team.invoke(json!({ "q": "test" }), None)
            .await
            .expect("invoke");

        let seen = dispatches(&executor);
        assert_eq!(seen.len(), 1);
        let session_id = seen[0].2.as_deref().expect("团队会话 id");
        assert!(!session_id.is_empty(), "standalone 会话自带 id");
    }

    /// Rust 原生（差异 5）：`invoke_with_timeout` 的**逐次超时**真的被送到 P2P 链路
    /// 上——替身执行器睡 500ms、超时给 20ms，于是 `runtime.send` 超时报错。
    #[tokio::test]
    async fn an_explicit_timeout_cuts_the_dispatch_short() {
        let (mut team, _executor, _events) = team_with_delay(
            "sv_to",
            "t_inv4",
            json!({}),
            config("sv_to"),
            Some(StdDuration::from_millis(500)),
        );
        add_supervisor(&mut team, "sv_to").await;

        let error = team
            .invoke_with_timeout(json!({ "q": "x" }), None, Some(0.02))
            .await
            .err()
            .expect("派发被超时掐断");
        assert!(
            error.message().contains("timeout"),
            "应报 P2P 超时：{}",
            error.message()
        );
    }

    /// Rust 原生（差异 5 的另一半）：调用方不给超时时用 `config.timeout`
    /// （Python `if timeout is None: timeout = self.config.timeout`）。
    #[tokio::test]
    async fn the_config_timeout_is_used_when_the_call_gives_none() {
        let cfg = config("sv_cfg_to").with_timeout(Some(0.02));
        let (mut team, _executor, _events) = team_with_delay(
            "sv_cfg_to",
            "t_inv5",
            json!({}),
            cfg,
            Some(StdDuration::from_millis(500)),
        );
        add_supervisor(&mut team, "sv_cfg_to").await;

        let error = team
            .invoke(json!({ "q": "x" }), None)
            .await
            .err()
            .expect("配置级超时生效");
        assert!(
            error.message().contains("timeout"),
            "应报 P2P 超时：{}",
            error.message()
        );
    }

    // ---- 5. stream（Python `TestHierarchicalTeamStream`）----
    //
    // Python 那三条里的前两条**打桩** `standalone_stream_context` 断言"透传的帧"
    // （`test_yields_all_chunks_from_stream_context` 喂 `[{"chunk":"a"},…]`、
    // `test_stream_empty_when_context_yields_nothing` 喂空流）。Rust 侧不裁缝
    // 上下文（`teams/utils` 是生产代码，不在测试里替换），改为跑**真路径**：
    // 帧由 `_run` 的 `write_stream({"output": …})` 产出，故三条对应用例都断言
    // 真帧形（记入 M20 的移植对数账）。

    /// Python `test_raises_when_supervisor_not_registered`（stream 组）。
    ///
    /// 差异 6：Python 从异步生成器里抛，Rust 折成一帧 [`OutputSchema::error`]。
    #[tokio::test]
    async fn streaming_without_the_supervisor_yields_one_error_frame() {
        let (team, _executor, _events) = team_with_ports("sv_absent", "t_st0", json!({}));
        let frames = collect_frames(team, json!({ "q": "hi" })).await;

        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0]["type"], json!("error"));
        assert_eq!(frames[0]["payload"]["result_type"], json!("error"));
        assert!(
            frames[0]["payload"]["output"]
                .as_str()
                .unwrap_or_default()
                .contains("Supervisor 'sv_absent' is not registered"),
            "{:?}",
            frames[0]
        );
    }

    /// Python `test_yields_all_chunks_from_stream_context`：`_run` 把结果写成
    /// `{"output": …}` 一帧（Python 的 `write_stream`）。
    #[tokio::test]
    async fn stream_yields_the_written_output_frame() {
        let (mut team, executor, _events) = team_with_ports("sv", "t_st1", json!({ "answer": 7 }));
        add_supervisor(&mut team, "sv").await;

        let frames = collect_frames(team, json!({ "q": "test" })).await;

        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0]["type"], json!("message"));
        assert_eq!(frames[0]["payload"]["output"], json!({ "answer": 7 }));
        assert_eq!(dispatches(&executor).len(), 1);
    }

    /// Python `test_stream_empty_when_context_yields_nothing`：结果是 `None`
    /// （Rust 的 `Value::Null`）时**不写**那一帧，于是流是空的。
    #[tokio::test]
    async fn stream_yields_nothing_when_the_result_is_null() {
        let (mut team, executor, _events) = team_with_ports("sv", "t_st2", Value::Null);
        add_supervisor(&mut team, "sv").await;

        let frames = collect_frames(team, json!({ "q": "test" })).await;

        assert!(frames.is_empty(), "{frames:?}");
        assert_eq!(dispatches(&executor).len(), 1, "派发照做");
    }

    /// 差异 5 的另一半（Rust 原生）：`stream_with_timeout` 的显式超时被接受。
    #[tokio::test]
    async fn stream_with_timeout_is_accepted() {
        let (mut team, _executor, _events) = team_with_ports("sv", "t_st3", json!({ "ok": 1 }));
        add_supervisor(&mut team, "sv").await;

        let frames: Vec<Value> = Box::new(team)
            .stream_with_timeout(json!({ "q": "x" }), None, Some(30.0))
            .collect()
            .await;

        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0]["payload"]["output"], json!({ "ok": 1 }));
    }

    /// P0.5: `invoke_shared(&self)` can run two independent turns concurrently;
    /// each message's `conversation_id` becomes its own team session, and the
    /// dispatches must not cross sessions.
    #[tokio::test]
    async fn concurrent_invokes_keep_sessions_isolated() {
        let (mut team, executor, _events) = team_with_delay(
            "sv_concurrent",
            "t_concurrent",
            json!({ "ok": true }),
            config("sv_concurrent"),
            Some(StdDuration::from_millis(150)),
        );
        add_supervisor(&mut team, "sv_concurrent").await;
        let team = Arc::new(team);

        let run = |conversation_id: &'static str| {
            let team = Arc::clone(&team);
            async move {
                team.invoke_shared(
                    json!({ "conversation_id": conversation_id }),
                    None,
                    Some(5.0),
                )
                .await
            }
        };
        let (first, second) = tokio::join!(run("conv-a"), run("conv-b"));
        first.expect("first concurrent turn");
        second.expect("second concurrent turn");

        let mut sessions: Vec<String> = dispatches(&executor)
            .into_iter()
            .filter_map(|(_, _, session_id)| session_id)
            .collect();
        sessions.sort();
        assert_eq!(
            sessions,
            vec!["conv-a".to_string(), "conv-b".to_string()],
            "each turn must stay on its own team session"
        );
    }
}
