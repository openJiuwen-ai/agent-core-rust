//! 组装 OpenAI 兼容请求并生成调用日志。流式和非流式路径共用同一批参数。

#[cfg(feature = "models-openai")]
pub(super) fn build(
    model: &str,
    messages: &[crate::models::BaseMessage],
    tools: Option<&[crate::tools::tool_info::ToolInfo]>,
    stream: bool,
    request_config: &crate::models::ModelRequestConfig,
) -> serde_json::Value {
    use super::client::convert_messages_to_dict;
    let msg_array = convert_messages_to_dict(messages);

    let mut body = serde_json::json!({
        "model": model,
        "messages": msg_array,
        "temperature": request_config.temperature,
        "top_p": request_config.top_p,
        "stream": stream,
    });

    if stream {
        body["stream_options"] = serde_json::json!({"include_usage": true});
    }

    if let Some(max_tokens) = request_config.max_tokens {
        body["max_tokens"] = serde_json::Value::Number(max_tokens.into());
    }

    if let Some(stop) = &request_config.stop {
        body["stop"] = serde_json::Value::String(stop.clone());
    }

    if let Some(user) = &request_config.user {
        body["user"] = serde_json::Value::String(user.clone());
    }
    if let Some(seed) = request_config.seed {
        body["seed"] = serde_json::Value::Number(seed.into());
    }

    if let Some(tool_infos) = tools.filter(|tools| !tools.is_empty()) {
        let tools_json: Vec<serde_json::Value> = tool_infos
            .iter()
            .map(|t| {
                serde_json::json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                })
            })
            .collect();
        body["tools"] = serde_json::Value::Array(tools_json);
        // Tool_choice auto with tools — mirrors Java ModelCallIdBuildRequestParams.
        body["tool_choice"] = serde_json::Value::String("auto".to_string());
    }

    // 供应商可扩展请求，解析器及内部回调参数不进入 HTTP 正文。
    if let Some(serde_json::Value::Object(extra)) = &request_config.extra_fields {
        for (key, value) in extra {
            if !matches!(key.as_str(), "parser" | "output_parser") {
                body[key] = value.clone();
            }
        }
    }
    for name in ["temperature", "top_p"] {
        if body.get(name).is_some_and(serde_json::Value::is_null) {
            if let Some(map) = body.as_object_mut() {
                map.remove(name);
            }
        }
    }
    body
}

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
