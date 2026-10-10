//! Remote A2A Agent Card → core `AgentCard` metadata adapter — 方案一线 C.
//!
//! No Java gold: the Java demo registers remote agents through
//! `ResourceMgr.addAgent` with hand-written cards; here the card comes from the
//! fetched A2A Agent Card JSON cached by [`super::attach`] at attach time
//! (`kwargs["remote_agent_card"]`).
//!
//! Field alignment with the execution path (read carefully before changing):
//! - `id` ← the attach-resolved remote agent id (the `fallback_id` argument).
//!   The duplex dispatch branch (`duplex_mcp_tool_adapter` `Ability::Agent`)
//!   computes `agent_id = card.id() if non-blank else card.name()` and looks it
//!   up via `get_remote_agent` — so `id` MUST be the remote-agent registry key,
//!   never the card display name.
//! - `name` ← the A2A card `name`, normalized by [`remote_tool_name`] to carry
//!   the `-agent` suffix the remote-delegation rails gate on
//!   (`delegation_tool_args_util::is_remote_agent_tool`); this is the
//!   LLM-visible tool name (`AgentCard::tool_info`) and the ability-manager
//!   registry key (`ability_key` prefers name).
//! - `description` ← card description + a skills digest, so the LLM sees what
//!   the remote agent can do.
//! - `input_params` ← the remote-agent tool arg contract the delegation rails
//!   fill (`query`, with `subtask`/`conversation_id`/`deviceId` defaulted by
//!   `apply_remote_agent_arg_defaults`); `output_params` describes the merged
//!   result map (`output`).

use serde_json::Value;

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::single_agent::agent_card::AgentCard;

/// Compute the LLM-visible tool name for a remote agent: the
/// remote-delegation rails (`is_remote_agent_tool`) only fire for `*-agent`
/// names, so the suffix is appended when missing.
pub fn remote_tool_name(name_or_id: &str) -> String {
    let trimmed = name_or_id.trim();
    if trimmed.ends_with("-agent") {
        trimmed.to_string()
    } else {
        format!("{trimmed}-agent")
    }
}

/// Convert a fetched A2A Agent Card JSON into a core [`AgentCard`] suitable for
/// `Ability::Agent` registration on a local ability manager.
///
/// `fallback_id` is the remote-agent registry key (the attach-resolved agent
/// id) — it becomes the card `id`, which the dispatch branch uses to find the
/// facade. Blank `fallback_id` is a [`StatusCode::ParamError`]. A card with
/// neither a usable `name`, nor `description`, nor any skill is rejected with
/// [`StatusCode::SysOperationCardParamError`] (nothing meaningful to show the
/// LLM).
pub fn remote_card_to_agent_card(
    card_json: &Value,
    fallback_id: &str,
) -> Result<AgentCard, BaseError> {
    let fallback_id = fallback_id.trim();
    if fallback_id.is_empty() {
        return Err(build_error(
            StatusCode::ParamError,
            "remote card adapter: fallback_id (remote agent id) is required",
        ));
    }
    if !card_json.is_object() {
        return Err(build_error(
            StatusCode::SysOperationCardParamError,
            format!("remote card adapter: card for '{fallback_id}' is not a JSON object"),
        ));
    }
    let raw_name = card_str(card_json, "name");
    let base_description = card_str(card_json, "description");
    let skills = skills_digest(card_json);
    if raw_name.is_none() && base_description.is_none() && skills.is_empty() {
        return Err(build_error(
            StatusCode::SysOperationCardParamError,
            format!(
                "remote card adapter: card for '{fallback_id}' carries no usable name/description/skills"
            ),
        ));
    }

    let tool_name = remote_tool_name(raw_name.unwrap_or(fallback_id));
    let mut description = base_description.unwrap_or("").to_string();
    if !skills.is_empty() {
        if !description.is_empty() {
            description.push('\n');
        }
        description.push_str(&format!("[skills] {skills}"));
    }

    let mut card = AgentCard::new(fallback_id, &tool_name, &description);
    card.set_input_params(Some(serde_json::json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "description": "发送给远端 Agent 的用户请求/子任务文本"
            }
        },
        "required": ["query"]
    })));
    card.set_output_params(Some(serde_json::json!({
        "type": "object",
        "properties": {
            "output": {
                "type": "string",
                "description": "远端 Agent 的最终文本应答"
            }
        }
    })));
    Ok(card)
}

fn card_str<'a>(card: &'a Value, key: &str) -> Option<&'a str> {
    card.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Render the card's `skills` array as a one-line digest (`name: description`
/// pairs joined by `; `) for folding into the description.
fn skills_digest(card: &Value) -> String {
    let Some(skills) = card.get("skills").and_then(Value::as_array) else {
        return String::new();
    };
    skills
        .iter()
        .filter_map(|skill| {
            let name = card_str(skill, "name").or_else(|| card_str(skill, "id"))?;
            let description = card_str(skill, "description").unwrap_or("");
            if description.is_empty() {
                Some(name.to_string())
            } else {
                Some(format!("{name}: {description}"))
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn full_card_converts_with_dispatch_key_and_suffix() {
        let card = json!({
            "name": "点餐助手",
            "description": "帮用户点餐",
            "version": "1.0",
            "skills": [
                {"id": "order", "name": "下单", "description": "创建订单"},
                {"id": "query", "name": "查单"}
            ]
        });
        let converted = remote_card_to_agent_card(&card, "remote-food-01").unwrap();
        // Dispatch key: id is the registry key, NOT the display name.
        assert_eq!(converted.id(), "remote-food-01");
        // LLM-visible tool name carries the -agent suffix.
        assert_eq!(converted.name(), "点餐助手-agent");
        assert!(converted.description().contains("帮用户点餐"));
        assert!(converted.description().contains("下单: 创建订单"));
        assert!(converted.description().contains("查单"));
        let tool_info = converted.tool_info();
        assert_eq!(tool_info.name, "点餐助手-agent");
        assert_eq!(tool_info.parameters["required"], json!(["query"]));
    }

    #[test]
    fn suffixed_name_is_kept_verbatim() {
        let card = json!({"name": "navi-agent", "description": "导航"});
        let converted = remote_card_to_agent_card(&card, "navi-agent").unwrap();
        assert_eq!(converted.name(), "navi-agent");
        assert_eq!(converted.id(), "navi-agent");
    }

    #[test]
    fn blank_name_falls_back_to_remote_id() {
        let card = json!({"description": "只有描述"});
        let converted = remote_card_to_agent_card(&card, "remote-x").unwrap();
        assert_eq!(converted.name(), "remote-x-agent");
        assert_eq!(converted.id(), "remote-x");
    }

    #[test]
    fn card_without_any_identity_is_rejected() {
        let empty = json!({"version": "1.0"});
        assert!(remote_card_to_agent_card(&empty, "remote-x").is_err());
        let non_object = json!("not a card");
        assert!(remote_card_to_agent_card(&non_object, "remote-x").is_err());
        assert!(remote_card_to_agent_card(&json!({"name": "x"}), "  ").is_err());
    }

    #[test]
    fn skills_only_card_is_usable() {
        let card = json!({"skills": [{"name": "翻译", "description": "中英互译"}]});
        let converted = remote_card_to_agent_card(&card, "remote-tr").unwrap();
        assert_eq!(converted.description(), "[skills] 翻译: 中英互译");
    }
}
