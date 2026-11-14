//! 只依赖 [`DuplexReActAgent`] 的共享 duplex turn 钩子。
//!
//! 这些逻辑原先由团队运行时持有；单 Agent turn 运行时需要同样的 supersede /
//! 占位逻辑，但不该依赖 `multi_agent`，因此下沉到这里并随 `duplex_core` 门控，
//! 由 `duplex_team` 重新导出以保持既有调用路径。

use crate::controller::task::{TaskFilter, TaskStatus};
use crate::duplexagent::delegation::in_flight_placeholder_service::InFlightPlaceholderService;
use crate::duplexagent::delegation::superseded_host_task_store::SupersededHostTaskStore;
use crate::duplexagent::delegation::InFlightDelegationRegistry;
use crate::duplexagent::duplex_react_agent::DuplexReActAgent;
use crate::duplexagent::react::late_tool_result_merge_rail::{
    LateResultMode, LateToolResult, LateToolResultStore,
};
use crate::duplexagent::schema::background_delegation_completion_payload::BackgroundDelegationCompletionPayload;
use crate::runner::duplex_turns::{
    DuplexLateResultPolicy, MergeWindowReturned, SupersedeAck, SupersedeRequest,
};

/// 把旧宿主标记为 superseded，并在共享 Agent 上下文上执行占位扫描。
///
/// `agent` 是存活的 duplex 宿主；`session_id` 是它的 **base** Agent session
/// （跨前台 turn 共享的那个）。扫描会用已停放的真实 T 闭合在途工具调用，
/// 没有真实结果时写入合成的 `T*/A*` 占位。真实结果会排队给后继 turn 的
/// late-result 合并 rail。
pub async fn supersede_duplex_turn(
    agent: &DuplexReActAgent,
    session_id: &str,
    request: &SupersedeRequest,
) -> SupersedeAck {
    let controller = agent.controller();
    let Some(session) = controller.lookup_session(session_id).await else {
        return SupersedeAck::default();
    };
    let task_manager = controller.task_manager();
    let tasks = task_manager
        .get_task(&TaskFilter::by_session_id(session_id))
        .await
        .unwrap_or_default();
    let mut host_task_ids = Vec::new();
    for task in &tasks {
        if !matches!(
            task.status,
            TaskStatus::Submitted | TaskStatus::Working | TaskStatus::Waiting
        ) {
            continue;
        }
        if BackgroundDelegationCompletionPayload::is_background_completion_task(task) {
            continue;
        }
        host_task_ids.push(task.task_id.clone());
    }
    for host in &host_task_ids {
        SupersededHostTaskStore::mark(session.get_inner(), Some(host), None);
    }

    // AUTO/MERGE use the merge window; BACKGROUND publishes immediately and
    // DROP never waits.
    let grace_ms = match request.late_result_policy {
        DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Merge => request.late_merge_grace_ms,
        DuplexLateResultPolicy::Background | DuplexLateResultPolicy::Drop => 0,
    };

    let mut abandoned_call_ids = Vec::new();
    {
        let engine_handle = agent.context_engine();
        let mut engine = engine_handle.lock().await;
        let result = InFlightPlaceholderService::commit_placeholders_for_new_user_turn_with_grace(
            &mut engine,
            session.get_inner(),
            0,
            grace_ms,
        )
        .await;
        for host in result.superseded_host_task_ids {
            if !host_task_ids.contains(&host) {
                host_task_ids.push(host);
            }
        }
        abandoned_call_ids.extend(result.abandoned_call_ids.iter().cloned());
        // Open the successor's merge window: track calls still in flight and
        // real results already parked at supersede time.
        crate::runner::duplex_turns::merge_window_record_supersede(
            session_id,
            &request.superseded_by,
            result.abandoned_call_ids.iter().map(|call_id| {
                let tool_name = InFlightDelegationRegistry::get(session.get_inner(), call_id)
                    .map(|delegation| delegation.tool_name().to_string())
                    .unwrap_or_else(|| "tool".to_string());
                (call_id.clone(), tool_name)
            }),
            result
                .real_t_closes
                .iter()
                .map(|close| MergeWindowReturned {
                    call_id: close.call_id.clone(),
                    tool_name: close.tool_name.clone(),
                    output: close.content.clone(),
                }),
        );
        // The scan closed these calls with their real parked T. A successor
        // turn that already created its context clone may still hold the
        // dangling A(tool_calls) without the T; queue the result so the merge
        // rail can inject it before the successor's next model call.
        if matches!(
            request.late_result_policy,
            DuplexLateResultPolicy::Auto | DuplexLateResultPolicy::Merge
        ) {
            let background_on_miss =
                matches!(request.late_result_policy, DuplexLateResultPolicy::Auto);
            for close in &result.real_t_closes {
                LateToolResultStore::put(LateToolResult {
                    session_id: session_id.to_string(),
                    call_id: close.call_id.clone(),
                    tool_name: close.tool_name.clone(),
                    user_query: close.user_query.clone(),
                    output: close.content.clone(),
                    source_turn_id: request.source_turn_id.clone(),
                    background_on_miss,
                    mode: LateResultMode::ToolResult,
                });
            }
        }
    }
    log::info!(
        "[duplex-turn] supersede session={} by={} hosts={:?} abandoned={:?}",
        session_id,
        request.superseded_by,
        host_task_ids,
        abandoned_call_ids
    );
    SupersedeAck {
        host_task_ids,
        detached_call_ids: Vec::new(),
        interrupted_call_ids: Vec::new(),
    }
}
