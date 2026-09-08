//! Builds SDK `AgentCard` instances with shared openJiuwen defaults — mirrors
//! Java `com.openjiuwen.extensions.a2a.common.A2aSdkAgentCardFactory`.
//!
//! Rust `a2a::AgentCard` carries a `supported_interfaces` list instead of the
//! Java SDK's legacy top-level `url` / `preferredTransport` fields, so
//! [`agent_card_to_map`] derives those two from the first interface (matching
//! what Java `buildJsonRpcCard` set them to). Serde wire is camelCase with the
//! shared defaults (`text/plain` + `application/json` modes, streaming-only
//! capabilities) identical to the Java gold.

use a2a::{AgentCapabilities, AgentCard, AgentInterface, AgentSkill, TRANSPORT_PROTOCOL_JSONRPC};
use serde_json::{Map, Value};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::extension::a2a::common::a2a_constants::{
    DEFAULT_INPUT_MODES, DEFAULT_OUTPUT_MODES, DEFAULT_PROTOCOL_BINDING,
};

/// Default agent-card capabilities — mirrors Java
/// `A2aSdkAgentCardFactory.defaultCapabilities()` (streaming, no push, no
/// extended card).
pub fn default_capabilities() -> AgentCapabilities {
    AgentCapabilities {
        streaming: Some(true),
        push_notifications: Some(false),
        extensions: None,
        extended_agent_card: Some(false),
    }
}

/// Build a JSON-RPC `AgentCard` — mirrors Java
/// `A2aSdkAgentCardFactory.buildJsonRpcCard`. Empty mode lists fall back to the
/// shared defaults; `capabilities: None` falls back to [`default_capabilities`].
///
/// Rust `a2a::AgentCard` has no top-level `url`/`preferredTransport` (they are
/// Java-SDK legacy); the endpoint lives in `supported_interfaces[0]`.
#[allow(clippy::too_many_arguments)]
pub fn build_json_rpc_card(
    name: String,
    description: String,
    version: String,
    json_rpc_url: String,
    input_modes: Vec<String>,
    output_modes: Vec<String>,
    skills: Vec<AgentSkill>,
    capabilities: Option<AgentCapabilities>,
) -> AgentCard {
    let resolved_input_modes = if input_modes.is_empty() {
        DEFAULT_INPUT_MODES.iter().map(|s| s.to_string()).collect()
    } else {
        input_modes
    };
    let resolved_output_modes = if output_modes.is_empty() {
        DEFAULT_OUTPUT_MODES.iter().map(|s| s.to_string()).collect()
    } else {
        output_modes
    };
    let resolved_capabilities = capabilities.unwrap_or_else(default_capabilities);
    AgentCard {
        name,
        description,
        version,
        supported_interfaces: vec![AgentInterface::new(json_rpc_url, DEFAULT_PROTOCOL_BINDING)],
        capabilities: resolved_capabilities,
        default_input_modes: resolved_input_modes,
        default_output_modes: resolved_output_modes,
        skills,
        provider: None,
        documentation_url: None,
        icon_url: None,
        security_schemes: None,
        security_requirements: None,
        signatures: None,
    }
}

/// Convert an [`AgentCard`] to the wire map — mirrors Java
/// `A2aSdkAgentCardFactory.agentCardToMap`: top-level keys snake_case,
/// `supported_interfaces` entries camelCase (`protocolBinding` / `url` /
/// `protocolVersion`).
pub fn agent_card_to_map(card: &AgentCard) -> Map<String, Value> {
    let mut result = Map::new();
    result.insert("name".to_string(), Value::String(card.name.clone()));
    result.insert(
        "description".to_string(),
        Value::String(card.description.clone()),
    );
    result.insert("version".to_string(), Value::String(card.version.clone()));
    let (url, preferred_transport) = match card.supported_interfaces.first() {
        Some(iface) => (iface.url.clone(), iface.protocol_binding.clone()),
        None => (
            String::new(),
            crate::extension::a2a::common::a2a_constants::DEFAULT_PROTOCOL_BINDING.to_string(),
        ),
    };
    result.insert("url".to_string(), Value::String(url));
    result.insert(
        "preferred_transport".to_string(),
        Value::String(preferred_transport),
    );
    result.insert(
        "default_input_modes".to_string(),
        Value::Array(
            card.default_input_modes
                .iter()
                .cloned()
                .map(Value::String)
                .collect(),
        ),
    );
    result.insert(
        "default_output_modes".to_string(),
        Value::Array(
            card.default_output_modes
                .iter()
                .cloned()
                .map(Value::String)
                .collect(),
        ),
    );
    if !card.supported_interfaces.is_empty() {
        let interfaces: Vec<Value> = card
            .supported_interfaces
            .iter()
            .map(|iface| {
                let mut item = Map::new();
                item.insert(
                    "protocolBinding".to_string(),
                    Value::String(iface.protocol_binding.clone()),
                );
                item.insert("url".to_string(), Value::String(iface.url.clone()));
                item.insert(
                    "protocolVersion".to_string(),
                    Value::String(iface.protocol_version.clone()),
                );
                Value::Object(item)
            })
            .collect();
        result.insert("supported_interfaces".to_string(), Value::Array(interfaces));
    }
    result
}

/// Full wire map for Java SDK-record rehydration — like [`agent_card_to_map`]
/// but additionally carries `capabilities` (concrete booleans: the Java SDK
/// record uses primitive booleans, so `None` must serialize as an explicit
/// value rather than being omitted) and `skills` (full camelCase skill
/// objects). This is the shape `JniA2aClient.nativeBuildJsonRpcCard` returns.
pub fn agent_card_to_full_map(card: &AgentCard) -> Map<String, Value> {
    let mut result = agent_card_to_map(card);
    let caps = &card.capabilities;
    result.insert(
        "capabilities".to_string(),
        serde_json::json!({
            "streaming": caps.streaming.unwrap_or(false),
            "pushNotifications": caps.push_notifications.unwrap_or(false),
            "extendedAgentCard": caps.extended_agent_card.unwrap_or(false),
        }),
    );
    let skills: Vec<Value> = card
        .skills
        .iter()
        .filter_map(|s| serde_json::to_value(s).ok())
        .collect();
    result.insert("skills".to_string(), Value::Array(skills));
    result
}

/// Build a JSON-RPC card from the JNI input JSON — camelCase 8-key map:
/// `{name, description, version, jsonRpcUrl, inputModes[], outputModes[],
/// skills[], capabilities|null}`. Empty mode lists and null capabilities fall
/// back exactly like [`build_json_rpc_card`]. Returns the full wire map for
/// Java SDK-record rehydration ([`agent_card_to_full_map`]).
pub fn build_json_rpc_card_from_json(inputs: &Value) -> Result<Map<String, Value>, BaseError> {
    let obj = inputs.as_object().ok_or_else(|| {
        build_error(
            StatusCode::SysOperationError,
            "card inputs must be an object",
        )
    })?;
    let str_field = |key: &str| -> Result<String, BaseError> {
        obj.get(key)
            .and_then(Value::as_str)
            .map(String::from)
            .ok_or_else(|| {
                build_error(
                    StatusCode::SysOperationError,
                    &format!("card field '{key}' missing or not a string"),
                )
            })
    };
    let str_list = |key: &str| -> Vec<String> {
        obj.get(key)
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    };
    let skills: Vec<AgentSkill> = match obj.get("skills") {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| serde_json::from_value::<AgentSkill>(v.clone()).ok())
            .collect(),
        _ => Vec::new(),
    };
    let capabilities: Option<AgentCapabilities> = match obj.get("capabilities") {
        Some(v) if !v.is_null() => Some(
            serde_json::from_value::<AgentCapabilities>(v.clone()).map_err(|e| {
                build_error(
                    StatusCode::SysOperationError,
                    &format!("capabilities parse failed: {e}"),
                )
            })?,
        ),
        _ => None,
    };
    let card = build_json_rpc_card(
        str_field("name")?,
        str_field("description")?,
        str_field("version")?,
        str_field("jsonRpcUrl")?,
        str_list("inputModes"),
        str_list("outputModes"),
        skills,
        capabilities,
    );
    Ok(agent_card_to_full_map(&card))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn default_capabilities_matches_java() {
        let caps = default_capabilities();
        assert_eq!(caps.streaming, Some(true));
        assert_eq!(caps.push_notifications, Some(false));
        assert_eq!(caps.extensions, None);
        assert_eq!(caps.extended_agent_card, Some(false));
    }

    #[test]
    fn build_json_rpc_card_applies_defaults() {
        let card = build_json_rpc_card(
            "navi".to_string(),
            "点餐".to_string(),
            "1.0.0".to_string(),
            "http://h:1/a2a/jsonrpc/".to_string(),
            vec![],
            vec![],
            vec![],
            None,
        );
        assert_eq!(card.name, "navi");
        assert_eq!(card.supported_interfaces.len(), 1);
        assert_eq!(
            card.supported_interfaces[0].protocol_binding,
            crate::extension::a2a::common::a2a_constants::DEFAULT_PROTOCOL_BINDING
        );
        assert_eq!(card.supported_interfaces[0].protocol_version, a2a::VERSION);
        assert_eq!(
            card.default_input_modes,
            vec!["text/plain", "application/json"]
        );
        assert_eq!(
            card.default_output_modes,
            vec!["text/plain", "application/json"]
        );
        assert_eq!(card.capabilities.streaming, Some(true));
        assert_eq!(card.capabilities.extended_agent_card, Some(false));
        assert!(card.skills.is_empty());
    }

    #[test]
    fn build_json_rpc_card_keeps_explicit_args() {
        let caps = AgentCapabilities {
            streaming: Some(false),
            push_notifications: Some(true),
            extensions: None,
            extended_agent_card: Some(true),
        };
        let card = build_json_rpc_card(
            "x".to_string(),
            "d".to_string(),
            "v2".to_string(),
            "http://h:2/a2a/jsonrpc/".to_string(),
            vec!["text/plain".to_string()],
            vec!["application/json".to_string()],
            vec![],
            Some(caps),
        );
        assert_eq!(card.default_input_modes, vec!["text/plain"]);
        assert_eq!(card.default_output_modes, vec!["application/json"]);
        assert_eq!(card.capabilities.streaming, Some(false));
        assert_eq!(card.capabilities.extended_agent_card, Some(true));
    }

    #[test]
    fn agent_card_to_map_mirrors_java_wire() {
        let card = build_json_rpc_card(
            "navi".to_string(),
            "点餐".to_string(),
            "1.0.0".to_string(),
            "http://h:1/a2a/jsonrpc/".to_string(),
            vec![],
            vec![],
            vec![],
            None,
        );
        let map = agent_card_to_map(&card);
        assert_eq!(map.get("name"), Some(&json!("navi")));
        assert_eq!(map.get("url"), Some(&json!("http://h:1/a2a/jsonrpc/")));
        assert_eq!(map.get("preferred_transport"), Some(&json!("HTTP+JSON")));
        assert_eq!(
            map.get("default_input_modes"),
            Some(&json!(["text/plain", "application/json"]))
        );
        let interfaces = map.get("supported_interfaces").unwrap().as_array().unwrap();
        assert_eq!(interfaces.len(), 1);
        let iface = interfaces[0].as_object().unwrap();
        // camelCase keys inside supported_interfaces (Java convention).
        assert_eq!(iface.get("protocolBinding"), Some(&json!("HTTP+JSON")));
        assert_eq!(iface.get("url"), Some(&json!("http://h:1/a2a/jsonrpc/")));
        assert_eq!(iface.get("protocolVersion"), Some(&json!("1.0")));
        // All expected top-level keys present (serde_json::Map is key-sorted,
        // so insertion order is not asserted — JSON object order is not
        // semantically meaningful for consumers).
        let keys = map
            .keys()
            .map(|k| k.as_str())
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(
            keys,
            [
                "name",
                "description",
                "version",
                "url",
                "preferred_transport",
                "default_input_modes",
                "default_output_modes",
                "supported_interfaces",
            ]
            .into_iter()
            .collect()
        );
    }

    #[test]
    fn full_map_carries_concrete_capabilities_and_skills() {
        let card = build_json_rpc_card(
            "navi".to_string(),
            "点餐".to_string(),
            "1.0.0".to_string(),
            "http://h:1/a2a/jsonrpc/".to_string(),
            vec![],
            vec![],
            vec![AgentSkill {
                id: "skill-1".to_string(),
                name: "查路线".to_string(),
                description: String::new(),
                tags: Vec::new(),
                examples: None,
                input_modes: None,
                output_modes: None,
                security_requirements: None,
            }],
            None,
        );
        let map = agent_card_to_full_map(&card);
        // Concrete booleans (not omitted) — the Java SDK record uses primitives.
        let caps = map.get("capabilities").unwrap().as_object().unwrap();
        assert_eq!(caps.get("streaming"), Some(&json!(true)));
        assert_eq!(caps.get("pushNotifications"), Some(&json!(false)));
        assert_eq!(caps.get("extendedAgentCard"), Some(&json!(false)));
        let skills = map.get("skills").unwrap().as_array().unwrap();
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0]["name"], json!("查路线"));
    }

    #[test]
    fn build_json_rpc_card_from_json_applies_defaults_and_keeps_explicit() {
        let inputs = json!({
            "name": "navi",
            "description": "点餐",
            "version": "1.0.0",
            "jsonRpcUrl": "http://h:1/a2a/jsonrpc/",
            "inputModes": [],
            "outputModes": ["application/json"],
            "skills": [],
            "capabilities": null
        });
        let map = build_json_rpc_card_from_json(&inputs).unwrap();
        assert_eq!(map.get("name"), Some(&json!("navi")));
        assert_eq!(map.get("url"), Some(&json!("http://h:1/a2a/jsonrpc/")));
        assert_eq!(map.get("preferred_transport"), Some(&json!("HTTP+JSON")));
        // Empty input modes fall back to the shared defaults.
        assert_eq!(
            map.get("default_input_modes"),
            Some(&json!(["text/plain", "application/json"]))
        );
        // Explicit output modes are kept.
        assert_eq!(
            map.get("default_output_modes"),
            Some(&json!(["application/json"]))
        );
        let caps = map.get("capabilities").unwrap().as_object().unwrap();
        assert_eq!(caps.get("streaming"), Some(&json!(true)));

        // Missing required field errors.
        let bad = json!({ "name": "x" });
        assert!(build_json_rpc_card_from_json(&bad).is_err());
    }
}
