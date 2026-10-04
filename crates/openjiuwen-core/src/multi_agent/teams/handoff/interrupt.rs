//! `TeamInterruptSignal` — HandoffTeam 的统一中断信号（M15）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.handoff.interrupt`
//! （`interrupt.py`，69 行）：中断信号的载具、从"返回值或异常"里认出中断的
//! 提取函数，以及中断后把团队会话的检查点刷下去（尽力而为）的助手。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `TeamInterruptSignal(result, message=None)` | [`TeamInterruptSignal`] | `result` 为 `Value` |
//! | `extract_interrupt_signal(result=None, exc=None)` | [`extract_interrupt_signal`] | 参数改 `Option<&Value>` / `Option<&AgentInterrupt>` |
//! | `extract_interrupt_signal(exc=exc)`（catch 点） | [`extract_interrupt_signal_from_error`] | M17 定形，见差异 5 |
//! | `flush_team_session(session)` | [`flush_team_session`] | `Option<&TeamSession>`；`commit` 在 Rust 是同步的 |
//!
//! # 与 Python 的差异
//!
//! 1. **`isinstance(exc, AgentInterrupt)` 变成类型事实**：Python 在运行时判
//!    类型，非 `AgentInterrupt` 的异常（用例里的 `ValueError`）走 `None` 分支；
//!    Rust 的参数类型就是 `Option<&AgentInterrupt>`，"别的异常类型"根本无法传
//!    进来，运行时等价于 `exc = None`。对应用例
//!    `test_non_agent_interrupt_exc_returns_none` **改写**为类型收窄的见证
//!    （见 `non_interrupt_exception_is_not_representable`）。
//! 2. **`getattr(exc, "message", str(exc))` 的兜底不移植**：Python 的兜底只在
//!    "对象没有 `message` 属性"时触发，而 `AgentInterrupt.__init__` 必设该属性，
//!    故兜底在真实类型上永不触发；Rust 直取 `exc.message` 字段（缺失时就是
//!    `None`，与 Python 把 `None` 填进载荷同形）。
//! 3. **`await session.commit()` → `session.commit()`**：Rust 的 `TeamSession`
//!    没有异步提交（检查点写在 `checkpointer.post_agent_team_execute` 上是同步
//!    调用），故只有 `close_stream()` 是 `await`。
//! 4. **日志断言改写**：`test_warning_logged_on_failure` /
//!    `test_warning_logged_with_exc_info` /
//!    `test_warning_message_contains_flush_or_checkpointer` 三条靠 `caplog`
//!    抓日志（Python 侧 `patch(...interrupt.logger)`）；Rust 无同款捕获钩子，
//!    改写成"失败路径不传播、调用照常返回"的行为断言（见
//!    `a_commit_failure_is_swallowed`），日志行本身由 `log::warn!` 保留。
//!    `test_no_warning_on_success` 同理改写为成功路径的行为见证。
//! 5. **`exc` 分支的承载形态（M17 定形）**：Python 的
//!    `isinstance(exc, AgentInterrupt)` 判的是**异常对象类型**，而 Rust 的
//!    agent 运行边界是 `Result<_, BaseError>`——类型化中断跨不过那道边界，
//!    故约定：中断若被折成错误，**必挂在 `BaseError` 的 `source()` 链上**
//!    （由 `build_error_with_cause` 承载），这与 `graph::error::source_interrupt`
//!    和 `duplexagent` 的 `unwrap_tool_interrupt` 是同一约定。于是补两个入口：
//!    [`interrupt_from_error`]（沿 cause 链借出类型化中断，即 `isinstance` 的
//!    Rust 对应物）与 [`extract_interrupt_signal_from_error`]（组合形态，M18 的
//!    catch 点一行对应 Python 的 `extract_interrupt_signal(exc=exc)`）。
//!    `AgentInterrupt::into_error()` 那条路**不作判据**——它把类型抹成
//!    `StatusCode::SessionError`，任何会话错误都会被误认成中断，判据太宽。
//!
//! 层位：第 4 层（随 `multi_agent.teams.handoff`）。

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::common::exception::BaseError;
use crate::session::{AgentInterrupt, TeamSession};

/// 中断结果载荷里的类型标记（Python 字面量 `"interrupt"`）。
pub(crate) const INTERRUPT_RESULT_TYPE: &str = "interrupt";

/// 挂起转手链、把状态存下来等后续恢复的信号（Python `TeamInterruptSignal`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamInterruptSignal {
    /// 回给调用方的中断载荷（约定带 `result_type = "interrupt"`）。
    pub result: Value,
    /// 可选的中断原因描述。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl TeamInterruptSignal {
    pub fn new(result: Value) -> Self {
        Self {
            result,
            message: None,
        }
    }

    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }
}

/// Python `extract_interrupt_signal(result=None, exc=None)`：从 agent 的返回值
/// 或异常里认出中断；不是中断就给 `None`。
///
/// 返回值的判定是"是字典且 `result_type == "interrupt"`"；结果优先——返回值已
/// 是中断时不再看异常。
pub fn extract_interrupt_signal(
    result: Option<&Value>,
    exc: Option<&AgentInterrupt>,
) -> Option<TeamInterruptSignal> {
    if let Some(result) = result {
        if result.is_object()
            && result.get("result_type").and_then(Value::as_str) == Some(INTERRUPT_RESULT_TYPE)
        {
            return Some(TeamInterruptSignal::new(result.clone()));
        }
    }
    if let Some(exc) = exc {
        // 差异 2：`AgentInterrupt` 的 `message` 属性恒存在，`str(exc)` 兜底不触发。
        let message = exc.message().map(str::to_string);
        let result = json!({ "result_type": INTERRUPT_RESULT_TYPE, "message": message });
        return Some(TeamInterruptSignal { result, message });
    }
    None
}

/// 沿 `BaseError` 的 `source()` 链借出类型化的 [`AgentInterrupt`]
/// （M17 定形；即 Python `isinstance(exc, AgentInterrupt)` 的 Rust 对应物）。
///
/// 约定：中断若被折成错误，必由 `build_error_with_cause` 挂在 cause 上
/// （与 `graph::error::source_interrupt` / `duplexagent` 的
/// `unwrap_tool_interrupt` 同一约定）。链上第一层到最后一层都会被走到。
pub fn interrupt_from_error(error: &BaseError) -> Option<&AgentInterrupt> {
    let mut cursor: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(current) = cursor {
        if let Some(interrupt) = current.downcast_ref::<AgentInterrupt>() {
            return Some(interrupt);
        }
        cursor = current.source();
    }
    None
}

/// [`interrupt_from_error`] 与 [`extract_interrupt_signal`] 的组合形态：
/// M18 的 catch 点一行对应 Python 的 `extract_interrupt_signal(exc=exc)`。
pub fn extract_interrupt_signal_from_error(error: &BaseError) -> Option<TeamInterruptSignal> {
    extract_interrupt_signal(None, interrupt_from_error(error))
}

/// Python `flush_team_session(session)`：中断后把团队会话的检查点刷下去。
///
/// 尽力而为——刷失败只记 warning、绝不外抛，免得存储错误挡住中断投递。
/// 无会话时是空操作。
pub async fn flush_team_session(session: Option<&TeamSession>) {
    let Some(session) = session else {
        return;
    };
    session.close_stream().await;
    if let Err(error) = session.commit() {
        log::warn!(
            "[flush_team_session] checkpointer flush failed after interrupt; \
             interrupt state may not be persisted: {}",
            error.message()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    use crate::common::exception::{build_error, build_error_with_cause, StatusCode};
    use crate::multi_agent::schema::TeamCard;
    use crate::multi_agent::teams::utils::make_team_session;

    fn card() -> TeamCard {
        TeamCard::new("team_interrupt", "TeamInterrupt", "interrupt test team")
    }

    /// 建一个已 `pre_run`（因此 `commit` 会成功）的会话，`conversation_id` 取
    /// *session_id* 以便同键恢复。
    async fn primed_session(session_id: &str) -> std::sync::Arc<TeamSession> {
        let session = make_team_session(&card(), &json!({ "conversation_id": session_id }));
        session.pre_run(None).await.expect("pre_run");
        std::sync::Arc::new(session)
    }

    // ---- 1. TeamInterruptSignal（Python `TestTeamInterruptSignal`）----

    /// Python `test_result_stored`.
    #[test]
    fn result_is_stored() {
        let payload = json!({ "result_type": "interrupt" });
        assert_eq!(TeamInterruptSignal::new(payload.clone()).result, payload);
    }

    /// Python `test_message_defaults_to_none`.
    #[test]
    fn message_defaults_to_none() {
        assert_eq!(TeamInterruptSignal::new(json!({})).message, None);
    }

    /// Python `test_custom_message`.
    #[test]
    fn custom_message_is_stored() {
        let signal = TeamInterruptSignal::new(json!({})).with_message("paused");
        assert_eq!(signal.message, Some("paused".to_string()));
    }

    /// Python `test_result_type_preserved`.
    #[test]
    fn result_payload_is_preserved_verbatim() {
        let signal = TeamInterruptSignal::new(json!({ "result_type": "interrupt", "data": 42 }));
        assert_eq!(signal.result["result_type"], json!("interrupt"));
        assert_eq!(signal.result["data"], json!(42));
    }

    // ---- 2. extract_interrupt_signal（Python `TestExtractInterruptSignal`）----

    /// Python `test_interrupt_result_returns_signal`.
    #[test]
    fn interrupt_result_returns_a_signal() {
        let result = json!({ "result_type": "interrupt", "message": "need input" });
        let signal = extract_interrupt_signal(Some(&result), None).expect("signal");
        assert_eq!(signal.result, result);
    }

    /// Python `test_non_interrupt_result_returns_none`.
    #[test]
    fn non_interrupt_result_returns_none() {
        assert!(
            extract_interrupt_signal(Some(&json!({ "result_type": "answer" })), None).is_none()
        );
    }

    /// Python `test_non_dict_result_returns_none`.
    #[test]
    fn non_dict_result_returns_none() {
        assert!(extract_interrupt_signal(Some(&json!("interrupt")), None).is_none());
    }

    /// Python `test_none_result_returns_none` 与 `test_both_none_returns_none`：
    /// Python 靠默认参数区分"只给 `result=None`"与"都不给"两次调用，Rust 的
    /// 两个参数都是显式的 `Option`，两者是**同一次调用**，合并为一条。
    #[test]
    fn an_empty_result_slot_returns_none() {
        assert!(extract_interrupt_signal(None, None).is_none());
    }

    /// Python `test_agent_interrupt_exc_returns_signal`.
    #[test]
    fn agent_interrupt_exception_returns_a_signal() {
        let exc = AgentInterrupt::with_message("waiting for user");
        let signal = extract_interrupt_signal(None, Some(&exc)).expect("signal");
        assert_eq!(signal.message, Some("waiting for user".to_string()));
        assert_eq!(signal.result["result_type"], json!("interrupt"));
    }

    /// Python `test_non_agent_interrupt_exc_returns_none`：**改写**（差异 1）——
    /// 非 `AgentInterrupt` 的异常在 Rust 里进不了这个参数，运行时等价于
    /// `exc = None`，故断言该等价形态。
    #[test]
    fn non_interrupt_exception_is_not_representable() {
        // `extract_interrupt_signal(None, Some(&ValueError(...)))` 无法编译；
        // 类型收窄后"别的异常"只剩空槽这一种表达。
        assert!(extract_interrupt_signal(None, None).is_none());
    }

    /// Python `test_interrupt_result_takes_priority_over_exc`.
    #[test]
    fn interrupt_result_takes_priority_over_the_exception() {
        let result = json!({ "result_type": "interrupt" });
        let exc = AgentInterrupt::with_message("from exc");
        let signal = extract_interrupt_signal(Some(&result), Some(&exc)).expect("signal");
        assert_eq!(signal.result, result);
        assert_eq!(signal.message, None);
    }

    /// Python `test_non_interrupt_result_falls_through_to_exc`.
    #[test]
    fn non_interrupt_result_falls_through_to_the_exception() {
        let result = json!({ "result_type": "answer" });
        let exc = AgentInterrupt::with_message("from exc");
        let signal = extract_interrupt_signal(Some(&result), Some(&exc)).expect("signal");
        assert_eq!(signal.message, Some("from exc".to_string()));
    }

    /// Python `test_agent_interrupt_result_message_in_payload`.
    #[test]
    fn interrupt_payload_carries_the_message() {
        let exc = AgentInterrupt::with_message("pause reason");
        let signal = extract_interrupt_signal(None, Some(&exc)).expect("signal");
        assert_eq!(signal.result["message"], json!("pause reason"));
    }

    /// Python `test_list_result_returns_none`.
    #[test]
    fn list_result_returns_none() {
        assert!(
            extract_interrupt_signal(Some(&json!([{ "result_type": "interrupt" }])), None)
                .is_none()
        );
    }

    /// Python `test_missing_result_type_returns_none`.
    #[test]
    fn missing_result_type_returns_none() {
        assert!(extract_interrupt_signal(Some(&json!({ "data": "x" })), None).is_none());
    }

    /// Rust 原生（旁证差异 2）：无消息的 `AgentInterrupt` 把 `None` 填进载荷、
    /// `signal.message` 也是 `None`（Python 的 `str(exc)` 兜底不触发）。
    #[test]
    fn an_exception_without_a_message_yields_a_null_payload_message() {
        let exc = AgentInterrupt::new();
        let signal = extract_interrupt_signal(None, Some(&exc)).expect("signal");
        assert_eq!(signal.message, None);
        assert_eq!(signal.result["message"], Value::Null);
    }

    // ---- 2b. cause 链回认（M17 定形，Rust 侧新增：Python 侧
    // `except Exception as exc` 里直接 isinstance，无须回认）----

    /// 中断挂在 `BaseError` 的 `source()` 链上时能被回认，并一路取出信号
    /// （差异 5：M18 的 catch 点就靠这条）。
    #[test]
    fn interrupt_is_recognized_from_the_error_cause_chain() {
        let error = build_error_with_cause(
            StatusCode::SessionError,
            "agent interrupted",
            AgentInterrupt::with_message("need more input"),
        );
        assert_eq!(
            interrupt_from_error(&error).and_then(AgentInterrupt::message),
            Some("need more input")
        );
        let signal = extract_interrupt_signal_from_error(&error).expect("signal");
        assert_eq!(signal.message.as_deref(), Some("need more input"));
        assert_eq!(signal.result["result_type"], json!("interrupt"));
    }

    /// 普通错误（cause 链里没有 `AgentInterrupt`）不成信号——`into_error()`
    /// 抹掉类型后剩下的 `StatusCode::SessionError` **不是**判据（差异 5）。
    #[test]
    fn a_plain_error_is_not_an_interrupt() {
        let error = build_error(StatusCode::SessionError, "just a session error");
        assert!(interrupt_from_error(&error).is_none());
        assert!(extract_interrupt_signal_from_error(&error).is_none());
    }

    /// cause 链可以有多层：中断藏在更深处也能回认。
    #[test]
    fn interrupt_is_found_through_nested_causes() {
        let inner = build_error_with_cause(
            StatusCode::SessionError,
            "wrapped",
            AgentInterrupt::with_message("deep"),
        );
        let outer = build_error_with_cause(StatusCode::AgentGroupExecutionError, "outer", inner);
        assert_eq!(
            interrupt_from_error(&outer).and_then(AgentInterrupt::message),
            Some("deep")
        );
    }

    // ---- 3. flush_team_session（Python `TestFlushTeamSession`）----

    /// Python `test_none_session_returns_silently` + `test_none_session_does_not_commit`
    /// （`assert_not_awaited` 在 Rust 无 mock 可观测，合并为一条空操作见证）。
    #[tokio::test]
    async fn a_missing_session_flushes_nothing() {
        flush_team_session(None).await;
    }

    /// Python `test_close_stream_and_commit_called_once`：两步都真跑过——
    /// 关流之后写流会被拒（关流的见证），提交之后同 `(session_id, team_id)`
    /// 的新会话能恢复出状态（提交的见证）。
    #[tokio::test]
    async fn flush_closes_the_stream_and_commits() {
        let session = primed_session("flush-1").await;

        // 前置对照：关流前写流是通的（免得"被拒"是空证）。
        session
            .write_stream(json!({ "before": true }))
            .await
            .expect("write before flush");

        let mut state = HashMap::new();
        state.insert("hop".to_string(), json!(1));
        session.update_state(&state);

        flush_team_session(Some(&session)).await;

        assert!(
            session
                .write_stream(json!({ "after": true }))
                .await
                .is_err(),
            "close_stream 应已跑过"
        );

        let recovered = make_team_session(&card(), &json!({ "conversation_id": "flush-1" }));
        recovered.pre_run(None).await.expect("pre_run");
        assert_eq!(recovered.get_state("hop"), Some(json!(1)));
    }

    /// Python `test_exception_does_not_propagate` + `test_warning_logged_on_failure`
    /// / `test_warning_logged_with_exc_info` /
    /// `test_warning_message_contains_flush_or_checkpointer`（日志断言改写，
    /// 差异 4）：没 `pre_run` 过的会话提交必然失败，`flush_team_session` 仍照常
    /// 返回（`log::warn!` 保留在实现里）。
    #[tokio::test]
    async fn a_commit_failure_is_swallowed() {
        let session = make_team_session(&card(), &json!({ "conversation_id": "flush-fail" }));
        // 刻意不 pre_run：团队状态存储里没有这个 (session_id, team_id)，
        // `commit()` 会返回错误（Python 用例里的 `RuntimeError`）。
        assert!(session.commit().is_err(), "前置对照：该会话本就提交不了");

        flush_team_session(Some(&session)).await;
    }

    /// Python `test_no_warning_on_success`（日志断言改写，差异 4）：成功路径
    /// 照常返回，且提交确实落盘。
    #[tokio::test]
    async fn a_successful_flush_returns_normally() {
        let session = primed_session("flush-ok").await;
        let mut state = HashMap::new();
        state.insert("done".to_string(), json!(true));
        session.update_state(&state);

        flush_team_session(Some(&session)).await;

        let recovered = make_team_session(&card(), &json!({ "conversation_id": "flush-ok" }));
        recovered.pre_run(None).await.expect("pre_run");
        assert_eq!(recovered.get_state("done"), Some(json!(true)));
    }
}
