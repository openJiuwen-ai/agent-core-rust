//! 端口族 B 类 —— runner 提供给 agent 编排层（`multi_agent`）的**非
//! `ResourceMgr`** 回调面（multi_agent 批次，方案 §3.2）。
//!
//! A 类（[`crate::global_resource_registry`]）解决的是「注册表」：multi_agent
//! 要注册/解析 agent、往 tag 下挂工具，全部落在 `ResourceMgr` 上。本文件解决
//! 剩下两件不落在 `ResourceMgr` 上的事：
//!
//! - **`TeamAgentExecutor`** —— 路由消息要**真的跑一个 agent**
//!   （Python `message_router.py:60/149` 的 `Runner.run_agent(agent=…, inputs=…,
//!   session=…)`）；
//! - **`TeamEvents`** —— 收到 P2P / Pub-Sub 消息时触发回调框架事件
//!   （Python `message_router.py:50/139` 的
//!   `get_callback_framework().trigger(AgentTeamEvents.AGENT_*_RECEIVED, **kwargs)`）。
//!
//! 二者背靠的都是「runner 运行时单例」（静态方法 + 进程级 callback framework），
//! 故按 §3.2 的判据走端口而非物理下沉；形态与 [`crate::graph::hooks`] 同款
//! （`OnceLock` + 幂等安装 + 未安装返回 `None`）。
//!
//! # 与 `graph::hooks` 不合并（方案 §3.2 的拍板）
//!
//! 两者都背靠 `CallbackFramework`，理论上可泛化成同一个事件端口；但
//! `graph::hooks` 是刚移植完、全绿的子系统，其 `events` 子模块还载着 workflow
//! 专有常量，泛化需 re-export 垫片。收益不抵回归风险，留作后续议题。
//!
//! # 分层
//!
//! 本文件不命名 `crate::runner` / `crate::multi_agent` 及任何第 3 层以上模块
//! （方案 §3.3 断言 3）；只依赖 `common` 与 `session` 的公开类型。
//! `impl … for Runner` 落在 `runner/agent_team_bridge.rs`（runner → 端口方向合法）。

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use serde_json::{Map, Value};

use crate::common::exception::BaseError;
use crate::session::session::Session;

/// 触发事件时携带的载荷（镜像 Python 的 `trigger(event, **kwargs)`）。
pub type TeamEventPayload = Map<String, Value>;

/// 回调框架里的 team 事件名（镜像 Python
/// `runner/callback/events.py:97-108` 的 `AgentTeamEvents`；带
/// `_framework:` scope 前缀，与 `workflow/components/component.rs` 同口径）。
pub mod events {
    /// 一个 agent 经 P2P 收到了另一个 agent 的调用
    /// （Python `AgentTeamEvents.AGENT_P2P_RECEIVED`，`message_router.py:51`）。
    pub const AGENT_P2P_RECEIVED: &str = "_framework:agent_p2p_received";
    /// 一个 agent 经 Pub-Sub 收到了广播
    /// （Python `AgentTeamEvents.AGENT_PUBSUB_RECEIVED`，`message_router.py:140`）。
    pub const AGENT_PUBSUB_RECEIVED: &str = "_framework:agent_pubsub_received";
    /// Duplex worker 的细粒度进度（token / tool / status）。P3 新增；载荷
    /// 结构见 `runner::duplex_team` 的 `AGENT_PROGRESS` 事件。
    pub const AGENT_PROGRESS: &str = "_framework:agent_progress";
    /// Duplex turn 生命周期事件（P4；载荷见 `runner::duplex_turns`）。
    pub const TURN_STARTED: &str = "_framework:turn_started";
    pub const TURN_MERGED: &str = "_framework:turn_merged";
    pub const TURN_COMPLETED: &str = "_framework:turn_completed";
    pub const TURN_FAILED: &str = "_framework:turn_failed";
    pub const TURN_CANCELLED: &str = "_framework:turn_cancelled";
    /// A newer user turn replaced the foreground turn (single-foreground model).
    pub const TURN_SUPERSEDED: &str = "_framework:turn_superseded";
    /// A worker result arrived after its turn ended (merge queued / background / dropped).
    pub const TURN_LATE_RESULT: &str = "_framework:turn_late_result";
}

/// P2P 任务关联键（P3.4）。同一组键既用作 `MessageEnvelope.metadata` 的
/// wire key，也被 `MessageRouter` 复制进 worker session 的 state，供 duplex
/// worker 适配器读回（`runner` 层读 state，`multi_agent` 层写 metadata）。
pub mod team_metadata {
    /// 团队 turn id（P4 的 turn registry 写入；P3 可缺省）。
    pub const TURN_ID: &str = "team.turnId";
    /// 单次 P2P worker 调用 id（`P2PAbilityManager` 每次派发生成）。
    pub const WORKER_TASK_ID: &str = "team.workerTaskId";
    /// 触发本次 P2P 派发的 supervisor tool_call id。
    pub const PARENT_TOOL_CALL_ID: &str = "team.parentToolCallId";
    /// 触发本次 P2P 派发的 supervisor 工具名（如 `car_agent`）。
    pub const TOOL_NAME: &str = "team.toolName";
    /// Supervisor agent session id (the stable base session). The team session
    /// stays per-turn; the supervisor's controller/UA gate is shared.
    pub const AGENT_SESSION_ID: &str = "team.agentSessionId";
}

/// multi_agent 要触发的 team 事件（[`events`] 的强类型入口，免去字符串拼写）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeamEvent {
    /// 见 [`events::AGENT_P2P_RECEIVED`]。
    P2pReceived,
    /// 见 [`events::AGENT_PUBSUB_RECEIVED`]。
    PubSubReceived,
    /// 见 [`events::AGENT_PROGRESS`]。
    AgentProgress,
    /// 见 [`events::TURN_STARTED`]。
    TurnStarted,
    /// 见 [`events::TURN_MERGED`]。
    TurnMerged,
    /// 见 [`events::TURN_COMPLETED`]。
    TurnCompleted,
    /// 见 [`events::TURN_FAILED`]。
    TurnFailed,
    /// 见 [`events::TURN_CANCELLED`]。
    TurnCancelled,
    /// 见 [`events::TURN_SUPERSEDED`]。
    TurnSuperseded,
    /// 见 [`events::TURN_LATE_RESULT`]。
    TurnLateResult,
}

impl TeamEvent {
    /// 事件名（回调框架的注册键）。
    pub fn as_str(&self) -> &'static str {
        match self {
            TeamEvent::P2pReceived => events::AGENT_P2P_RECEIVED,
            TeamEvent::PubSubReceived => events::AGENT_PUBSUB_RECEIVED,
            TeamEvent::AgentProgress => events::AGENT_PROGRESS,
            TeamEvent::TurnStarted => events::TURN_STARTED,
            TeamEvent::TurnMerged => events::TURN_MERGED,
            TeamEvent::TurnCompleted => events::TURN_COMPLETED,
            TeamEvent::TurnFailed => events::TURN_FAILED,
            TeamEvent::TurnCancelled => events::TURN_CANCELLED,
            TeamEvent::TurnSuperseded => events::TURN_SUPERSEDED,
            TeamEvent::TurnLateResult => events::TURN_LATE_RESULT,
        }
    }
}

/// 跑一个已注册 agent —— 镜像 Python `Runner.run_agent`。
///
/// **返回值是朴素 `Result`，不是 runner 的 `Arc<dyn RResult<Value>>`**：
/// 实现内部把 `RResult` await 掉，multi_agent 侧不继承 runner 的
/// `Ok`/`Error` 结构体惯用法（方案 §3.2 B 类草案的既定口径）。
#[async_trait]
pub trait TeamAgentExecutor: Send + Sync {
    /// Run `agent_id` with `inputs`; `session` is the agent session the caller
    /// built from its team session (Python 侧可能是 `AgentSession` 或裸
    /// session_id，Rust 统一为 `Option<Session>`——`None` 时由 runner 建
    /// agent-bound 会话，对齐 Python 的 `session=None` 分支）。
    async fn run_agent(
        &self,
        agent_id: &str,
        inputs: Value,
        session: Option<Session>,
    ) -> Result<Value, BaseError>;
}

/// 触发 team 事件 —— 镜像 Python
/// `get_callback_framework().trigger(AgentTeamEvents.X, **kwargs)`。
///
/// 与 Python 的 `trigger` 同为**尽力而为**：handler 抛错被框架吞掉并记日志，
/// 不把错误带给调用方（`message_router.route_p2p_message` 之后紧接着就要调
/// agent，事件失败不该中断投递）。
#[async_trait]
pub trait TeamEvents: Send + Sync {
    /// Fire-and-forget emission. Payload keys mirror Python's kwargs, e.g.
    /// `sender` / `recipient` / `message_id` / `session_id`.
    async fn emit(&self, event: TeamEvent, payload: TeamEventPayload);
}

static EXECUTOR: OnceLock<Arc<dyn TeamAgentExecutor>> = OnceLock::new();
static EVENTS: OnceLock<Arc<dyn TeamEvents>> = OnceLock::new();

/// The installed executor, or `None` if no runner has been started.
///
/// Same shape as the A-class views: "no runner" is a normal state, and callers
/// turn it into their own typed error (Python `Runner.run_agent not available`
/// → `RUNNER_RUN_AGENT_ERROR` / `AgentGroupExecutionError`).
pub fn executor() -> Option<Arc<dyn TeamAgentExecutor>> {
    EXECUTOR.get().cloned()
}

/// The installed team-event sink, or `None` if no runner has been started.
///
/// `None` means "no observers" — the caller just skips emission.
pub fn events() -> Option<Arc<dyn TeamEvents>> {
    EVENTS.get().cloned()
}

/// Install both slots (called from `Runner::global()`'s `get_or_init`;
/// idempotent — repeated calls are ignored).
pub(crate) fn install(executor: Arc<dyn TeamAgentExecutor>, events: Arc<dyn TeamEvents>) {
    let _ = EXECUTOR.set(executor);
    let _ = EVENTS.set(events);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use crate::common::exception::{build_error, StatusCode};

    /// 端口可被任意实现背靠——这就是端口存在的意义，也是 multi_agent 用例
    /// 替身的写法（真实现落在 `runner/agent_team_bridge.rs`）。
    struct StubExecutor {
        calls: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl TeamAgentExecutor for StubExecutor {
        async fn run_agent(
            &self,
            agent_id: &str,
            inputs: Value,
            session: Option<Session>,
        ) -> Result<Value, BaseError> {
            self.calls.lock().expect("lock").push(agent_id.to_string());
            let _ = session;
            if agent_id == "boom" {
                return Err(build_error(StatusCode::RunnerError, "stub failure"));
            }
            Ok(inputs)
        }
    }

    struct StubEvents {
        seen: Mutex<Vec<(TeamEvent, TeamEventPayload)>>,
    }

    #[async_trait]
    impl TeamEvents for StubEvents {
        async fn emit(&self, event: TeamEvent, payload: TeamEventPayload) {
            self.seen.lock().expect("lock").push((event, payload));
        }
    }

    /// 事件名与 Python 的一致（含 `_framework:` scope），且枚举与常量不脱钩。
    #[test]
    fn event_names_mirror_python() {
        assert_eq!(TeamEvent::P2pReceived.as_str(), events::AGENT_P2P_RECEIVED);
        assert_eq!(
            TeamEvent::PubSubReceived.as_str(),
            events::AGENT_PUBSUB_RECEIVED
        );
        assert_eq!(TeamEvent::AgentProgress.as_str(), events::AGENT_PROGRESS);
        assert_eq!(TeamEvent::TurnStarted.as_str(), events::TURN_STARTED);
        assert_eq!(TeamEvent::TurnMerged.as_str(), events::TURN_MERGED);
        assert_eq!(TeamEvent::TurnCompleted.as_str(), events::TURN_COMPLETED);
        assert_eq!(TeamEvent::TurnFailed.as_str(), events::TURN_FAILED);
        assert_eq!(TeamEvent::TurnCancelled.as_str(), events::TURN_CANCELLED);
        // 字面值钉死：`EventBase.get_event` = f"_framework:{name}"。
        assert_eq!(
            events::AGENT_P2P_RECEIVED,
            "_framework:agent_p2p_received",
            "must match Python AgentTeamEvents.AGENT_P2P_RECEIVED"
        );
        assert_eq!(
            events::AGENT_PUBSUB_RECEIVED,
            "_framework:agent_pubsub_received",
            "must match Python AgentTeamEvents.AGENT_PUBSUB_RECEIVED"
        );
        assert_eq!(events::AGENT_PROGRESS, "_framework:agent_progress");
        assert_eq!(events::TURN_STARTED, "_framework:turn_started");
        assert_eq!(events::TURN_MERGED, "_framework:turn_merged");
        assert_eq!(events::TURN_COMPLETED, "_framework:turn_completed");
        assert_eq!(events::TURN_FAILED, "_framework:turn_failed");
        assert_eq!(events::TURN_CANCELLED, "_framework:turn_cancelled");
    }

    /// 替身实现能经 trait 对象使用：执行器传值/报错、事件端收到 (事件, 载荷)。
    #[tokio::test]
    async fn stub_impls_drive_both_traits() {
        let executor_impl = Arc::new(StubExecutor {
            calls: Mutex::new(Vec::new()),
        });
        let events_impl = Arc::new(StubEvents {
            seen: Mutex::new(Vec::new()),
        });
        let executor: Arc<dyn TeamAgentExecutor> = executor_impl.clone();
        let events: Arc<dyn TeamEvents> = events_impl.clone();

        let out = executor
            .run_agent("a1", serde_json::json!({"n": 1}), None)
            .await
            .expect("stub ok");
        assert_eq!(out["n"], 1);
        assert!(executor.run_agent("boom", Value::Null, None).await.is_err());
        assert_eq!(executor_impl.calls.lock().expect("lock").len(), 2);

        let mut payload = TeamEventPayload::new();
        payload.insert("recipient".to_string(), Value::String("a1".into()));
        events.emit(TeamEvent::P2pReceived, payload).await;
        assert_eq!(events_impl.seen.lock().expect("lock").len(), 1);
    }

    /// 未安装时返回 `None`（不 panic）——与 A 类端口同语义。
    ///
    /// `OnceLock` 是进程级的，本进程里 `Runner::global()` 可能已经装过，
    /// 所以只断言"不 panic + 拿到的是 Option 形状"，不断言必为 `None`
    /// （与 `graph::hooks` 的同名用例同口径）。
    #[test]
    fn accessors_are_option_shaped() {
        let _: Option<Arc<dyn TeamAgentExecutor>> = executor();
        let _: Option<Arc<dyn TeamEvents>> = events();
    }
}
