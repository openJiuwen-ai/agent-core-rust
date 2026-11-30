//! Build-time LLM request-params helpers (mirrors Java
//! `com.openjiuwen.core.foundation.llm.model_clients.ModelCallIdBuildRequestParams`).
//!
//! Java keeps one class per provider client (`OpenAIModelClient` /
//! `InferenceAffinityModelClient` / `DashScopeModelClient`) delegating their
//! `buildRequestParams` to `ModelCallIdBuildRequestParams.build`, which
//! assembles the OpenAI-compatible request body AND emits the framework
//! `Before request chat model` + `[LLM-WIRE-IN]` logs.
//!
//! In Rust the providers keep their own `build_*_params` bodies (they differ on
//! request sanitization / cache keys), but the stable parser tag
//! [`format_wire_in`] (+ blank-`-` helper) lives here so both clients share the
//! exact line shape the demo-eval-log-parser consumes (`WIRE_IN` events +
//! `fg_wire_in_ids`).

/// Stable parser tag for the actual provider request payload after all
/// BEFORE_MODEL rails — mirrors java `ModelCallIdBuildRequestParams.formatWireIn`
/// (consumed by demo-eval-log-parser `fc_handlers/llm.py` to build `WIRE_IN`
/// events + `fg_wire_in_ids`).
pub fn format_wire_in(
    fg: bool,
    model_name: &str,
    model_provider: &str,
    model_call_id: &str,
    task_id: &str,
    messages_json: &str,
    tools_json: &str,
) -> String {
    format!(
        "[LLM-WIRE-IN] fg={}, model_name={}, model_provider={}, model_call_id={}, taskId={}, messages={}, tools={}",
        fg,
        null_to_dash(model_name),
        null_to_dash(model_provider),
        null_to_dash(model_call_id),
        null_to_dash(task_id),
        if messages_json.is_empty() { "[]" } else { messages_json },
        if tools_json.is_empty() { "[]" } else { tools_json },
    )
}

/// Java `nullToDash`: `value == null || value.isBlank() ? "-" : value` —
/// trim-based blank, not just empty.
pub(crate) fn null_to_dash(value: &str) -> &str {
    if value.trim().is_empty() {
        "-"
    } else {
        value
    }
}