//! Deduplicate `ToolInfo` by name (prefer richer JSON schema) for LLM tool lists.
//! Mirrors Java `com.openjiuwen.core.duplexagent.ability.ToolInfoListSupport`.

use std::collections::HashMap;

use crate::foundation::tool::tool_info::ToolInfo;

/// Judge how rich a tool's JSON schema is: #properties in `parameters.properties`
/// else #parameters. Mirrors Java `schemaRichness`.
pub fn tool_info_schema_richness(tool: &ToolInfo) -> usize {
    if tool.parameters.is_null() {
        return 0;
    }
    let Some(obj) = tool.parameters.as_object() else {
        return 0;
    };
    if let Some(serde_json::Value::Object(properties)) = obj.get("properties") {
        return properties.len();
    }
    obj.len()
}

/// Deduplicate tools by name, keeping the richer schema, and return in a stable
/// (name-sorted) order. The upstream tool list is HashMap-derived and not
/// insertion-ordered in Rust, so a name sort is the only deterministic output.
pub fn dedupe_tool_infos_by_name(tools: Vec<ToolInfo>) -> Vec<ToolInfo> {
    let mut unique: HashMap<String, ToolInfo> = HashMap::new();
    for tool in tools {
        if tool.name.trim().is_empty() {
            continue;
        }
        let keep = match unique.get(&tool.name) {
            Some(existing) => {
                tool_info_schema_richness(existing) < tool_info_schema_richness(&tool)
            }
            None => true,
        };
        if keep {
            unique.insert(tool.name.clone(), tool);
        }
    }
    let mut out: Vec<ToolInfo> = unique.into_values().collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, props: usize) -> ToolInfo {
        let mut properties = serde_json::Map::new();
        for i in 0..props {
            properties.insert(format!("p{}", i), serde_json::Value::Null);
        }
        let parameters = serde_json::json!({
            "type": "object",
            "properties": serde_json::Value::Object(properties),
        });
        ToolInfo::new(name, "desc", parameters)
    }

    #[test]
    fn dedupe_keeps_richer_schema() {
        let thin = tool("navi-agent", 1);
        let rich = tool("navi-agent", 3);
        let out = dedupe_tool_infos_by_name(vec![thin, rich]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "navi-agent");
        assert_eq!(tool_info_schema_richness(&out[0]), 3);
    }

    #[test]
    fn dedupe_returns_name_sorted_order() {
        let a = tool("b", 1);
        let b = tool("a", 1);
        let out = dedupe_tool_infos_by_name(vec![a, b]);
        assert_eq!(out[0].name, "a");
        assert_eq!(out[1].name, "b");
    }
}
