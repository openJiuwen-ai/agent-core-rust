//! Credential-free summaries at the adapter input boundary (not HTTP wire captures).
use crate::models::{BaseMessage, ModelRequestConfig};
use crate::tools::ToolInfo;
use serde_json::{json, Value};

// Stable non-cryptographic revision identifier, never used for authorization.
pub(crate) fn revision(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    format!("fnv1a64:{hash:016x}")
}
pub(crate) fn summarize(
    model: &str,
    config: &ModelRequestConfig,
    messages: &[BaseMessage],
    tools: &[ToolInfo],
    streaming: bool,
) -> Value {
    let tool_bytes = serde_json::to_vec(tools).unwrap_or_default();
    let instructions: Vec<_> = messages.iter().enumerate().filter(|(_, m)| m.role == "system" || m.role == "developer").map(|(index, m)| {
        let bytes = serde_json::to_vec(&m.content).unwrap_or_default();
        json!({"index":index,"role":m.role,"revision":revision(&bytes),"bytes":bytes.len(),
            "source":if m.metadata.as_ref().is_some_and(|v| v["coding_context_state"] == true) {"context_state_provider"} else {"assembled_instruction"}})
    }).collect();
    // Opaque extension values, user identifiers, stop strings, endpoints and
    // credentials are deliberately excluded. This is not a provider capability claim.
    // Match the Chat adapter's extension override and null-removal semantics.
    let effective = |key: &str, fallback: Value| {
        let value = config
            .extra_fields
            .as_ref()
            .and_then(|v| v.get(key))
            .cloned()
            .unwrap_or(fallback);
        // Even a whitelisted key can contain an opaque credential-bearing value.
        if value.is_number() || value.is_null() {
            value
        } else {
            Value::Null
        }
    };
    let sampling_state = |key: &str| match config.extra_fields.as_ref().and_then(|v| v.get(key)) {
        Some(Value::Null) => "omitted_by_chat_override",
        Some(v) if !v.is_number() => "invalid_value_withheld",
        Some(_) => "provider_options",
        None => "generation",
    };
    let effort = config
        .extra_fields
        .as_ref()
        .and_then(|v| v.get("reasoning_effort"))
        .and_then(Value::as_str)
        .filter(|v| ["none", "minimal", "low", "medium", "high", "xhigh"].contains(v));
    let effective_output_limit = config.extra_fields.as_ref().and_then(|v| v.get("max_tokens")).map(|v| v.as_u64().map_or(Value::Null, Value::from)).unwrap_or(json!(config.max_tokens));
    let configuration = json!({"model":config.model_name,"temperature":effective("temperature",json!(config.temperature)),"top_p":effective("top_p",json!(config.top_p)),"reasoning_effort":effort,"max_tokens":effective_output_limit,"seed":config.seed,"sampling_state":[sampling_state("temperature"),sampling_state("top_p")]});
    let prompt_revisions: Vec<_> = instructions.iter().map(|i| &i["revision"]).collect();
    json!({"version":3,
        "configuration_revision":revision(&serde_json::to_vec(&configuration).unwrap_or_default()),
        "configuration_revision_scope":"allowlisted_adapter_parameters",
        "effective_output_limit":effective_output_limit,
        "prompt_revision":revision(&serde_json::to_vec(&prompt_revisions).unwrap_or_default()),
        "sampling_state":{"temperature":sampling_state("temperature"),"top_p":sampling_state("top_p")},"protocol":"unspecified",
        "reasoning_effort":effort,
        "effective_sampling":{"temperature":effective("temperature", json!(config.temperature)), "top_p":effective("top_p", json!(config.top_p))},
        "parameter_source":{"temperature":if config.extra_fields.as_ref().and_then(|v|v.get("temperature")).is_some(){"provider_options"}else{"generation"},"reasoning_effort":if effort.is_some(){"provider_options"}else{"unspecified"}},"boundary":"adapter_input","model":model,
        "configured_model":config.model_name,"temperature":config.temperature,"top_p":config.top_p,
        "max_tokens":config.max_tokens,"seed":config.seed,"streaming":streaming,
        "provider_extensions_present":config.extra_fields.is_some(),
        "instructions":instructions,"message_count":messages.len(),
        "tool_revision":revision(&tool_bytes),"tools":tools.iter().map(|t| &t.name).collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opaque_values_under_known_keys_are_never_projected() {
        let mut config = ModelRequestConfig::new("fixture");
        config.extra_fields = Some(
            json!({"temperature":{"Authorization":"private-key"},"top_p":"private-body","reasoning_effort":"private-effort","other":"private-other"}),
        );
        let manifest = summarize("fixture", &config, &[], &[], false);
        assert!(!manifest.to_string().contains("private-"));
        assert_eq!(
            manifest["sampling_state"]["temperature"],
            "invalid_value_withheld"
        );
        let first = manifest["configuration_revision"].clone();
        config.max_tokens = Some(17);
        assert_ne!(
            first,
            summarize("fixture", &config, &[], &[], false)["configuration_revision"]
        );
    }
}
