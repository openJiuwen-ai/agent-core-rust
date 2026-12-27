//! 为 OpenAI 兼容请求记录调用标识。两条日志必须使用同一标识，即使没有外层任务作用域。

use serde_json::Value;

use crate::common::{llm_task_scope, logging::ojw_log_support};
use crate::models::message::BaseMessage;
use crate::models::model_call_id_context;
use crate::models::model_request_config::ModelRequestConfig;

use super::client::messages_to_log_json;
use super::model_call_id_build_request_params::format_wire_in;

/// 在模型请求发出前记录最终参数和 LLM-WIRE-IN 标签。
/// 未进入轮次作用域时只为本次记录生成标识，空任务 ID 显示为短横线。
pub fn log_before_request_ready(
    model: &str,
    provider: &str,
    messages: &[BaseMessage],
    body: &Value,
    request_config: &ModelRequestConfig,
    stream: bool,
) {
    let model_call_id = model_call_id_context::ensure_bound();
    let task_id = llm_task_scope::current_task_id()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "-".to_string());
    if !log::log_enabled!(target: "openjiuwen.llm", log::Level::Info) {
        return;
    }
    let messages = messages_to_log_json(messages);
    let tools = body
        .get("tools")
        .cloned()
        .map(|mut tools| {
            ojw_log_support::redact_value(&mut tools);
            tools.to_string()
        })
        .unwrap_or_default();
    if let Some(fields) = body.as_object() {
        log::debug!(target: "openjiuwen.llm", "model_call_id={} request_keys={}",
            model_call_id, ojw_log_support::keys(fields));
    }
    log::info!(
        target: "openjiuwen.llm",
        "Before request chat model, LLM request params ready. model_name={}, model_provider={}, model_call_id={}, taskId={}, messages={}, tools={}, temperature={}, top_p={}, max_tokens={}, is_stream={}",
        model,
        provider,
        model_call_id,
        task_id,
        messages,
        tools,
        request_config.temperature,
        request_config.top_p,
        request_config.max_tokens.map(|m| m.to_string()).unwrap_or_else(|| "null".to_string()),
        stream,
    );
    log::info!(
        target: "openjiuwen.llm",
        "{}",
        format_wire_in(
            !llm_task_scope::is_background_completion_round(),
            model,
            provider,
            &model_call_id,
            &task_id,
            &messages,
            &tools,
        )
    );
}
