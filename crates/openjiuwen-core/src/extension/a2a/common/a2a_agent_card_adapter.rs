//! openjiuwen AgentCard ↔ A2A AgentCard — mirrors Java `A2AAgentCardAdapter`.

use a2a::{AgentCapabilities, AgentCard, AgentInterface, TRANSPORT_PROTOCOL_JSONRPC};
use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::extension::a2a::common::a2a_constants::{DEFAULT_INPUT_MODES, DEFAULT_OUTPUT_MODES};
use crate::extension::a2a::common::a2a_url_utils::normalize_json_rpc_url;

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
    // Accept both conventions: the openjiuwen AgentCard serializes camelCase
    // (`inputParams`/`outputParams`), while the wire/A2A-shape map uses
    // snake_case (`input_params`/`output_params`). Rust is the single
    // conversion point (JNI is data-only), so it must tolerate either.
    let description = build_description(
        &base_desc,
        field_camel_or_snake(obj, "inputParams", "input_params"),
        field_camel_or_snake(obj, "outputParams", "output_params"),
    );
    // Normalize the endpoint to the full JSON-RPC URL (scheme+host+port →
    // scheme+host+port/a2a/jsonrpc/). Mirrors the Java-gold
    // `A2AAgentCardAdapter.toA2aAgentCard` interface-url normalization, which
    // always ends in a trailing slash (`normalized + "/a2a/jsonrpc/"`); the
    // logic lives in rust, the JNI layer only passes the raw endpoint.
    let interface_url = if endpoint.trim().is_empty() {
        None
    } else {
        Some(format!("{}/", normalize_json_rpc_url(endpoint)))
    };
    let supported_interfaces = interface_url
        .as_ref()
        .map(|url| {
            vec![AgentInterface::new(
                url.clone(),
                crate::extension::a2a::common::a2a_constants::DEFAULT_PROTOCOL_BINDING,
            )]
        })
        .unwrap_or_default();

    Some(AgentCard {
        name,
        description,
        version: crate::extension::a2a::common::a2a_constants::DEFAULT_VERSION.to_string(),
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

/// Read a field by either camelCase or snake_case key, preferring whichever is
/// present (camel first — the native openjiuwen AgentCard serialization form).
fn field_camel_or_snake<'a>(
    obj: &'a serde_json::Map<String, Value>,
    camel: &str,
    snake: &str,
) -> Option<&'a Value> {
    obj.get(camel).or_else(|| obj.get(snake))
}

fn build_description(
    base: &str,
    input_params: Option<&Value>,
    output_params: Option<&Value>,
) -> String {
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
        assert_eq!(a2a.supported_interfaces[0].protocol_binding, "HTTP+JSON");
        assert_eq!(
            a2a.default_input_modes,
            vec!["text/plain", "application/json"]
        );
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
    fn openjiuwen_agent_card_to_a2a_reads_camel_param_fields() {
        // The JNI thin shell now ships the native openjiuwen AgentCard JSON
        // (camelCase `inputParams`/`outputParams`). The rust converter is the
        // single conversion point and must assemble the description from these.
        let card = json!({
            "id": "navi",
            "name": "Navi",
            "description": "点餐助手",
            "inputParams": {"type": "object"},
            "outputParams": {"type": "string"}
        });
        let a2a = openjiuwen_agent_card_to_a2a(&card, "http://h:1/a2a/jsonrpc/").expect("card");
        assert_eq!(a2a.name, "Navi");
        assert!(a2a.description.contains("点餐助手"));
        assert!(a2a.description.contains("[input_params]"));
        assert!(a2a.description.contains("[output_params]"));
        // Only camel present → snake must not be required.
        let a2b = openjiuwen_agent_card_to_a2a(
            &json!({"name": "X", "description": "d", "inputParams": {"type": "object"}}),
            "http://h:1/",
        )
        .expect("card");
        assert!(a2b.description.contains("[input_params]"));
        assert!(!a2b.description.contains("[output_params]"));
        // A base url (no jsonrpc suffix) must be normalized to the full
        // interface url with a trailing slash — mirrors Java convertToA2aCard.
        assert_eq!(a2b.supported_interfaces[0].url, "http://h:1/a2a/jsonrpc/");
    }

    #[test]
    fn openjiuwen_agent_card_to_a2a_normalizes_interface_url() {
        // Already a jsonrpc url → just adds trailing slash; base url → appends path.
        let card = json!({"name": "X", "description": "d"});
        for (endpoint, expected) in [
            ("http://h:1/a2a/jsonrpc", "http://h:1/a2a/jsonrpc/"),
            ("http://h:1/a2a/jsonrpc/", "http://h:1/a2a/jsonrpc/"),
            ("http://h:1", "http://h:1/a2a/jsonrpc/"),
        ] {
            let a2a = openjiuwen_agent_card_to_a2a(&card, endpoint).expect("card");
            assert_eq!(a2a.supported_interfaces[0].url, expected, "for {endpoint}");
        }
    }

    #[test]
    fn serialize_param_payload_wraps_scalar_in_value() {
        let raw = json!({"description": "d"});
        let text = serialize_param_payload(raw.get("description"));
        assert!(text.contains("\"value\""), "scalar must wrap: {text}");
        assert_eq!(serialize_param_payload(None), "");
        assert_eq!(serialize_param_payload(Some(&Value::Null)), "");
    }

    #[test]
    fn openjiuwen_agent_card_to_a2a_accepts_a2a_shell_shape() {
        // The JNI thin shell ships `A2aAgentCard.toMap()` (A2A-spec shape:
        // camelCase supported_interfaces, no input_params/output_params — the
        // description is already assembled on the Java side). The rust adapter
        // must rebuild an SDK AgentCard without losing the pre-assembled
        // description or defaulting modes.
        let card = json!({
            "name": "navi",
            "description": "点餐助手\n[input_params] {\"type\": \"object\"}",
            "default_input_modes": ["text/plain", "application/json"],
            "default_output_modes": ["text/plain", "application/json"],
            "supported_interfaces": [{
                "url": "http://h:1/a2a/jsonrpc/",
                "protocolBinding": crate::extension::a2a::common::a2a_constants::TRANSPORT_JSONRPC,
                "protocolVersion": "1.0",
                "tenant": null
            }],
            "input_params": {"type": "object"},
            "output_params": {"type": "string"}
        });
        let a2a = openjiuwen_agent_card_to_a2a(&card, "http://h:1/a2a/jsonrpc/").expect("card");
        // description keeps the pre-assembled body and re-appends params
        // sections (idempotent for the shell path since input_params still rides
        // through on the openjiuwen card keys).
        assert!(a2a.description.contains("点餐助手"));
        assert!(a2a.description.contains("[input_params]"));
        assert!(a2a.description.contains("[output_params]"));
        assert_eq!(a2a.supported_interfaces.len(), 1);
        assert_eq!(a2a.supported_interfaces[0].url, "http://h:1/a2a/jsonrpc/");
        assert_eq!(a2a.supported_interfaces[0].protocol_binding, "HTTP+JSON");
        assert_eq!(
            a2a.default_input_modes,
            vec!["text/plain", "application/json"]
        );
        // The shell map drops input_params when pure-A2A; rust should then keep
        // the description as-is (no re-append, no double render).
        let card_no_params = json!({
            "name": "navi",
            "description": "点餐助手\n[input_params] {\"type\": \"object\"}",
            "default_input_modes": ["text/plain"],
            "default_output_modes": ["text/plain"],
            "supported_interfaces": [{
                "url": "http://h:1/a2a/jsonrpc/",
                "protocolBinding": crate::extension::a2a::common::a2a_constants::TRANSPORT_JSONRPC,
                "protocolVersion": "1.0",
                "tenant": null
            }]
        });
        let a2b =
            openjiuwen_agent_card_to_a2a(&card_no_params, "http://h:1/a2a/jsonrpc/").expect("card");
        assert_eq!(
            a2b.description,
            "点餐助手\n[input_params] {\"type\": \"object\"}"
        );
        assert!(!a2b.description.contains("[output_params]"));
    }
}
