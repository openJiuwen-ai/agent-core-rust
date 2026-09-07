//! ModelCallIdAwareOpenAiCompatibleModelClient - stamps `model_call_id` /
//! `taskId` on the Before-request LLM log for the OpenAI-compatible client.
//!
//! Mirrors Java
//! `com.openjiuwen.core.foundation.llm.model_clients.ModelCallIdAwareOpenAiCompatibleModelClient`
//! (extension-side decorator that overrides `buildRequestParams` to route
//! through `ModelCallIdBuildRequestParams.build`).
//!
//! Java models the "aware" layer as a subclass of the `openjiuwen_src` base
//! client; rust has no base/extension module split, so the decorator collapses
//! into this free function that the OpenAI-compatible `build_request_params`
//! tail calls (same code the Java `build` runs between body assembly and
//! return: the framework `Before request ...` log plus the `[LLM-WIRE-IN]`
//! parser tag).

use serde_json::Value;

use crate::duplexagent::schema::react_round_context;
use crate::foundation::llm::message::BaseMessage;
use crate::foundation::llm::model_call_id_context;
use crate::foundation::llm::model_request_config::ModelRequestConfig;

use super::client::messages_to_log_json;
use super::model_call_id_build_request_params::format_wire_in;

/// Emit the framework Before-request + `[LLM-WIRE-IN]` logs for the
/// OpenAI-compatible client — the rust equivalent of Java
/// `ModelCallIdBuildRequestParams.build`'s log tail. Mirrors the Java log
/// line verbatim (call-id bound by the rails or `"-"`, task id `"-"` when no
/// round is bound).
pub fn log_before_request_ready(
    model: &str,
    provider: &str,
    messages: &[BaseMessage],
    body: &Value,
    request_config: &ModelRequestConfig,
    stream: bool,
) {
    // Log LLM request params (mirrors java `BaseModelClient.buildRequestParams`
    // "Before request chat model, LLM request params ready..." info log).
    let model_call_id = model_call_id_context::ensure_bound();
    let task_id = react_round_context::current_task_id()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "-".to_string());
    log::info!(
        target: "openjiuwen.llm",
        "Before request chat model, LLM request params ready. model_name={}, model_provider={}, model_call_id={}, taskId={}, messages={}, tools={}, temperature={}, top_p={}, max_tokens={}, is_stream={}",
        model,
        provider,
        if model_call_id.trim().is_empty() { "-".to_string() } else { model_call_id },
        task_id,
        messages_to_log_json(messages),
        body.get("tools").map(|v| v.to_string()).unwrap_or_default(),
        request_config.temperature,
        request_config.top_p,
        request_config.max_tokens.map(|m| m.to_string()).unwrap_or_else(|| "null".to_string()),
        stream,
    );
    // Stable parser tag: provider payload after all BEFORE_MODEL rails
    // (mirrors java `ModelCallIdBuildRequestParams` emitting `[LLM-WIRE-IN]`
    // right after the Before-request log).
    let wire_call_id = model_call_id_context::ensure_bound();
    log::info!(
        target: "openjiuwen.llm",
        "{}",
        format_wire_in(
            !react_round_context::is_background_completion_round(),
            model,
            provider,
            if wire_call_id.trim().is_empty() { "-" } else { &wire_call_id },
            &task_id,
            &messages_to_log_json(messages),
            &body.get("tools").map(|v| v.to_string()).unwrap_or_default(),
        )
    );
}
