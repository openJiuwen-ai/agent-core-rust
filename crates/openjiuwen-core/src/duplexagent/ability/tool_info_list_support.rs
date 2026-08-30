//! Deduplicate `ToolInfo` by name (prefer richer JSON schema) for LLM tool lists.
//! Mirrors Java `com.openjiuwen.core.duplexagent.ability.ToolInfoListSupport`.

use indexmap::IndexMap;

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

/// Deduplicate tools by name, keeping the richer schema, preserving first-seen
/// order. Mirrors Java `dedupeByName` (backed by `LinkedHashMap`, insertion
/// order preserved); the first occurrence of a name wins the slot, a later
/// richer schema replaces the held value without moving the slot.
pub fn dedupe_tool_infos_by_name(tools: Vec<ToolInfo>) -> Vec<ToolInfo> {
    let mut unique: IndexMap<String, ToolInfo> = IndexMap::new();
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
    unique.into_values().collect()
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
    fn dedupe_preserves_first_seen_order() {
        // Java `LinkedHashMap` keeps insertion order; the first-seen name
        // controls the slot even when a later entry has a richer schema.
        let a = tool("b", 1);
        let b = tool("a", 1);
        let out = dedupe_tool_infos_by_name(vec![a, b]);
        assert_eq!(out[0].name, "b");
        assert_eq!(out[1].name, "a");
    }

    #[test]
    fn dedupe_rich_replacement_keeps_first_slot() {
        // Replacing a held name with a richer schema must not move the slot
        // (LinkedHashMap.put into an existing key keeps the key's position).
        let thin = tool("navi-agent", 1);
        let unrelated = tool("z-tool", 1);
        let rich = tool("navi-agent", 3);
        let out = dedupe_tool_infos_by_name(vec![thin, unrelated, rich]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].name, "navi-agent");
        assert_eq!(out[1].name, "z-tool");
        assert_eq!(tool_info_schema_richness(&out[0]), 3);
    }
}
