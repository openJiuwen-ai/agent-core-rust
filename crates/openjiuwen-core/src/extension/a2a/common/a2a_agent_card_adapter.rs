//! openjiuwen AgentCard ↔ A2A AgentCard — mirrors Java `A2AAgentCardAdapter`.

use a2a::{
    AgentCapabilities, AgentInterface, AgentCard, TRANSPORT_PROTOCOL_JSONRPC,
};
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::extension::a2a::common::a2a_constants::{DEFAULT_INPUT_MODES, DEFAULT_OUTPUT_MODES};

/// Deserialize a JSON map into an LF SDK `AgentCard`.
pub fn to_agent_card(card: &Value) -> Result<AgentCard, BaseError> {
    serde_json::from_value::<AgentCard>(card.clone()).map_err(|e| {
        build_error(
            StatusCode::ParamError,
            format!("invalid a2a agent card: {e}"),
        )
    })
}

/// Serialize an `AgentCard` to a JSON map.
pub fn from_agent_card(card: &AgentCard) -> Value {
    serde_json::to_value(card).unwrap_or(Value::Null)
}

/// Build a client `AgentCard` from an openjiuwen `AgentCard` JSON map.
pub fn openjiuwen_agent_card_to_a2a(card: &Value, endpoint: &str) -> Option<AgentCard> {
    if card.is_null() {
        return None;
    }
    let obj = card.as_object()?;
    let name = obj
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let base_desc = obj
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let description = build_description(
        &base_desc,
        obj.get("input_params"),
        obj.get("output_params"),
    );
    let interface_url = if endpoint.trim().is_empty() {
        None
    } else {
        Some(endpoint.to_string())
    };
    let supported_interfaces = interface_url
        .as_ref()
        .map(|url| vec![AgentInterface::new(url.clone(), TRANSPORT_PROTOCOL_JSONRPC)])
        .unwrap_or_default();

    Some(AgentCard {
        name,
        description,
        version: a2a::VERSION.to_string(),
        supported_interfaces,
        capabilities: AgentCapabilities {
            streaming: Some(true),
            push_notifications: Some(false),
            extensions: None,
            extended_agent_card: None,
        },
        default_input_modes: DEFAULT_INPUT_MODES.iter().map(|s| s.to_string()).collect(),
        default_output_modes: DEFAULT_OUTPUT_MODES.iter().map(|s| s.to_string()).collect(),
        skills: vec![],
        provider: None,
        documentation_url: None,
        icon_url: None,
        security_schemes: None,
        security_requirements: None,
        signatures: None,
    })
}

fn build_description(base: &str, input_params: Option<&Value>, output_params: Option<&Value>) -> String {
    let mut sections: Vec<String> = Vec::new();
    if !base.is_empty() {
        sections.push(base.to_string());
    }
    let input_text = serialize_param_payload(input_params);
    let output_text = serialize_param_payload(output_params);
    if !input_text.is_empty() {
        sections.push(format!("[input_params] {input_text}"));
    }
    if !output_text.is_empty() {
        sections.push(format!("[output_params] {output_text}"));
    }
    sections.join("\n").trim().to_string()
}

fn serialize_param_payload(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if value.is_null() {
        return String::new();
    }
    let payload = if value.is_object() {
        value.clone()
    } else {
        serde_json::json!({ "value": value })
    };
    serde_json::to_string_pretty(&payload)
        .map(|s| s.replace("\r\n", "\n"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn openjiuwen_agent_card_to_a2a_builds_real_card() {
        let card = json!({
            "id": "navi",
            "name": "Navi",
            "description": "点餐助手",
            "input_params": {"type": "object"},
            "output_params": {"type": "string"}
        });
        let a2a = openjiuwen_agent_card_to_a2a(&card, "http://h:1/a2a/jsonrpc/").expect("card");
        assert_eq!(a2a.name, "Navi");
        assert!(a2a.description.contains("点餐助手"));
        assert!(a2a.description.contains("[input_params]"));
        assert!(a2a.description.contains("[output_params]"));
        assert_eq!(a2a.supported_interfaces.len(), 1);
        assert_eq!(a2a.supported_interfaces[0].url, "http://h:1/a2a/jsonrpc/");
        assert_eq!(a2a.supported_interfaces[0].protocol_binding, "JSONRPC");
        assert_eq!(a2a.default_input_modes, vec!["text/plain", "application/json"]);
    }

    #[test]
    fn openjiuwen_agent_card_to_a2a_description_omits_blank_sections() {
        let card = json!({"id": "x", "name": "X", "description": "  hi  "});
        let a2a = openjiuwen_agent_card_to_a2a(&card, "http://h:1/").expect("card");
        assert_eq!(a2a.description, "hi");
        assert!(!a2a.description.contains("[input_params]"));
        assert!(!a2a.description.contains("[output_params]"));
    }

    #[test]
    fn openjiuwen_agent_card_to_a2a_null_returns_none() {
        assert!(openjiuwen_agent_card_to_a2a(&Value::Null, "http://h:1/").is_none());
        assert!(openjiuwen_agent_card_to_a2a(&Value::String("x".into()), "http://h:1/").is_none());
    }

    #[test]
    fn serialize_param_payload_wraps_scalar_in_value() {
        let raw = json!({"description": "d"});
        let text = serialize_param_payload(raw.get("description"));
        assert!(text.contains("\"value\""), "scalar must wrap: {text}");
        assert_eq!(serialize_param_payload(None), "");
        assert_eq!(serialize_param_payload(Some(&Value::Null)), "");
    }
}
