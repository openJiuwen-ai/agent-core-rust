//! Tools NAPI surface (B09): the reachable, non-duplicative `tools` faces.
//!
//! The `tools` domain is mostly **already served** by other faces — an ArkTS
//! host registers tools through `agentAddTool` / `mcpAttachToAgent` /
//! `runnerAddCallbackTool` and invokes them through `agentInvoke`. What is left
//! over is the pure metadata face, which is what this module carries:
//!
//! * `toolParseCard` — validate + normalize a host-authored `ToolCard` JSON
//!   into its canonical fields (core `ToolCard`'s `#[serde(flatten)]` base plus
//!   the `input_params` default), so a host can see what core actually parsed
//!   before handing the card to a registration face.
//! * `toolBuildOpenaiTool` — turn a card into the LLM function declaration core
//!   sends to the model (`ToolCard::tool_info().to_openai_tool()`), for a host
//!   that builds its own prompt / model call.
//! * `toolGetTaskSupport` — read the `execution.taskSupport` an MCP tool map
//!   declares, using core's own parser (wire strings `required` / `optional` /
//!   `forbidden`; anything else, including a blank, collapses to `forbidden`
//!   exactly as core does).
//!
//! Deliberately **not** ported (recorded in 规范 §11):
//!
//! * `toolServiceCall` — `tools::service_api` is `pub(crate)` (the facade
//!   intentionally does not expose the RESTful-API subtree), so there is no
//!   nameable type behind a workable face.
//! * `toolRegister` / `toolDispatch` / `toolList` — these exist only
//!   **agent-scoped** in core (the process-wide registry is `runner`'s, exposed
//!   by `runnerAddCallbackTool` / `runnerListResources`), so a separate `tool*`
//!   spelling would be a second name for the same capability (spec §2-3).
//! * task-support *registration* (`register_task_support`) — populated by core
//!   itself during MCP discovery (`tools/mcp/stdio_client.rs` /
//!   `streamable_http_client.rs` call it while listing tools), so a host never
//!   needs to write it; only the read side crosses the boundary.

use openjiuwen_core::tools::{task_support_from_tool_map, ToolCard};
use serde_json::Value;

// ============================================================
// Pure-logic helpers (host-testable — no NAPI FFI)
// ============================================================

/// Parse a boundary `cardJson` into a [`ToolCard`]. `None` on invalid JSON, a
/// non-object, or a field of the wrong type — the strictness a host wants from
/// a validation face. A *missing* `id` / `description` / `input_params` is not
/// an error: core's serde defaults leave them empty and [`normalized_card`]
/// fills them the way the registration path does.
///
/// Field names are core's own (`id` / `name` / `description` / `input_params`)
/// — the same spelling `agentAddTool` / `runnerAddCallbackTool` already take.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_tool_card(card_json: &str) -> Option<ToolCard> {
    serde_json::from_str::<ToolCard>(card_json).ok()
}

/// Apply the two fallbacks the host-facing registration path applies
/// (`napi_react_agent::parse_tool_card`): a blank `id` falls back to `name`, and an
/// absent (`null`) `input_params` becomes `{}`. The result is exactly the card
/// core would hold after `agentAddTool`, which is what makes this face a
/// faithful preview rather than a second, divergent parser.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn normalized_card(card: &ToolCard) -> ToolCard {
    let mut out = card.clone();
    if out.base.id.trim().is_empty() {
        out.base.id = out.base.name.clone();
    }
    if out.input_params.is_null() {
        out.input_params = serde_json::Value::Object(serde_json::Map::new());
    }
    out
}

/// The canonical field set of a card — the normalized one, so the host sees
/// the id and params core will actually register.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn card_descriptor(card: &ToolCard) -> Value {
    let card = normalized_card(card);
    serde_json::json!({
        "id": card.id(),
        "name": card.name(),
        "description": card.description(),
        "input_params": card.input_params,
    })
}

/// The OpenAI-style function declaration for a card (the shape core sends to
/// the model). Goes through core's `ToolCard::tool_info()`, which adds the
/// blank-name → id fallback on top of [`normalized_card`]; normalizing first
/// keeps `parameters` from ever serializing as `null`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn openai_tool_from_card(card: &ToolCard) -> Value {
    normalized_card(card).tool_info().to_openai_tool()
}

/// The task-support mode an MCP tool map declares — core's own parser, whose
/// wire strings are `required` / `optional` / `forbidden`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn task_support_str(tool_map: &Value) -> &'static str {
    task_support_from_tool_map(tool_map).as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes_a_card() {
        let card = parse_tool_card(
            r#"{"id":"t1","name":"weather","description":"d","input_params":{"type":"object"}}"#,
        )
        .expect("card parses");
        let desc = card_descriptor(&card);
        assert_eq!(desc["id"], "t1");
        assert_eq!(desc["name"], "weather");
        assert_eq!(desc["input_params"]["type"], "object");
    }

    #[test]
    fn parse_rejects_bad_shape() {
        assert!(parse_tool_card("nope").is_none());
        assert!(parse_tool_card("[1,2]").is_none());
        // `id` is a string field — a number must not silently coerce.
        assert!(parse_tool_card(r#"{"id":7,"name":"x"}"#).is_none());
    }

    #[test]
    fn descriptor_fills_the_registration_path_fallbacks() {
        // No id → id == name; no `input_params` → `{}` (never JSON null), which
        // is exactly what `agentAddTool` would register for this card.
        let card = parse_tool_card(r#"{"name":"weather"}"#).expect("card");
        let desc = card_descriptor(&card);
        assert_eq!(desc["id"], "weather");
        assert_eq!(desc["description"], "");
        assert_eq!(desc["input_params"], serde_json::json!({}));
    }

    #[test]
    fn openai_tool_falls_back_to_id_for_a_blank_name() {
        let card = parse_tool_card(r#"{"id":"t1","name":"","description":"d"}"#).expect("card");
        let openai = openai_tool_from_card(&card);
        assert_eq!(openai["type"], "function");
        assert_eq!(openai["function"]["name"], "t1");
        // An absent `input_params` must reach the model as `{}`, not `null`.
        assert_eq!(openai["function"]["parameters"], serde_json::json!({}));
    }

    #[test]
    fn task_support_reads_execution_task_support() {
        assert_eq!(
            task_support_str(&serde_json::json!({"execution": {"taskSupport": "optional"}})),
            "optional"
        );
        assert_eq!(
            task_support_str(&serde_json::json!({"execution": {"task_support": "REQUIRED"}})),
            "required"
        );
        // Blank / absent / nonsense all collapse to `forbidden` (core's rule).
        assert_eq!(task_support_str(&serde_json::json!({})), "forbidden");
        assert_eq!(
            task_support_str(&serde_json::json!({"execution": {"taskSupport": ""}})),
            "forbidden"
        );
        assert_eq!(
            task_support_str(&serde_json::json!({"execution": {"taskSupport": "weird"}})),
            "forbidden"
        );
    }
}

// ============================================================
// OHOS-gated FFI surface
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_tools_surface {
#![allow(dead_code)]

use super::*;

use crate::napi_helpers::{extract_string, napi_error_json, napi_ok_json};
use crate::napi_error_codes::ERR_TOOL_PAYLOAD;
use crate::{napi_env, napi_status, napi_value};

// ------------------------------------------------------------
// 参数 / 返回值小工具（与 B02–B08 同形）
// ------------------------------------------------------------

unsafe fn read_args(
    env: napi_env,
    info: crate::napi_callback_info,
    argv: &mut [napi_value],
) -> usize {
    let mut argc: usize = argv.len();
    if crate::napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    ) != napi_status::ok
    {
        return 0;
    }
    argc
}

/// Standard payload error (missing / unusable argument).
unsafe fn payload_error(env: napi_env, message: &str) -> napi_value {
    napi_error_json(env, message, ERR_TOOL_PAYLOAD)
}

/// Parse a required `cardJson` positional argument; `Err` carries the boundary
/// error value the caller must return to ArkTS verbatim.
unsafe fn card_arg(
    env: napi_env,
    info: crate::napi_callback_info,
    argv: &mut [napi_value; 1],
    fn_name: &str,
) -> Result<ToolCard, napi_value> {
    let argc = read_args(env, info, argv);
    if argc < 1 {
        return Err(payload_error(env, &format!("{fn_name} requires (cardJson)")));
    }
    let raw = extract_string(env, argv[0]);
    parse_tool_card(&raw).ok_or_else(|| {
        payload_error(env, &format!("{fn_name}: cardJson is not a valid ToolCard"))
    })
}

// ============================================================
// 工具面（3）
// ============================================================

/// `toolParseCard(cardJson) -> {id,name,description,input_params}`.
///
/// Validates + normalizes a host-authored tool card. Returns the canonical
/// field set (core's `#[serde(flatten)]` base unwrapped, the registration-path
/// fallbacks already applied) so the host can inspect what core parsed before
/// registering it. Field names are core's own — the same spelling
/// `agentAddTool` / `runnerAddCallbackTool` take.
pub unsafe extern "C" fn tool_parse_card_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let card = match card_arg(env, info, &mut argv, "toolParseCard") {
        Ok(card) => card,
        Err(err) => return err,
    };
    napi_ok_json(env, &card_descriptor(&card))
}

/// `toolBuildOpenaiTool(cardJson) -> {type:"function",function:{name,…}}`.
///
/// The LLM function declaration for a card — core's `ToolCard::tool_info()`
/// then `ToolInfo::to_openai_tool()`, i.e. byte-identical to what the ReAct
/// loop sends the model for that tool.
pub unsafe extern "C" fn tool_build_openai_tool_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let card = match card_arg(env, info, &mut argv, "toolBuildOpenaiTool") {
        Ok(card) => card,
        Err(err) => return err,
    };
    napi_ok_json(env, &openai_tool_from_card(&card))
}

/// `toolGetTaskSupport(toolMapJson) -> "required"|"optional"|"forbidden"`.
///
/// Reads the `execution.taskSupport` an MCP server declares for a tool, using
/// core's parser (which also accepts the `task_support` spelling and the
/// `_meta.execution` nesting). A blank / absent / unrecognized value yields
/// `"forbidden"`, exactly as core does.
pub unsafe extern "C" fn tool_get_task_support_cb(
    env: napi_env,
    info: crate::napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return payload_error(env, "toolGetTaskSupport requires (toolMapJson)");
    }
    let raw = extract_string(env, argv[0]);
    let Ok(tool_map) = serde_json::from_str::<Value>(&raw) else {
        return payload_error(env, "toolGetTaskSupport: toolMapJson is not valid JSON");
    };
    napi_ok_json(env, &Value::String(task_support_str(&tool_map).to_string()))
}
} // end mod napi_tools_surface (ohos-gated)

/// Build the tools property descriptors so `module_init` can register them.
/// Only meaningful under OHOS (the callbacks reference NAPI symbols).
#[cfg(target_env = "ohos")]
pub fn tools_property_descriptors() -> Vec<crate::napi_property_descriptor> {
    use std::os::raw::c_char;
    macro_rules! method {
        ($name_lit:literal, $cb:expr) => {
            crate::napi_property_descriptor {
                utf8name: concat!($name_lit, "\0").as_ptr() as *const c_char,
                name: std::ptr::null_mut(),
                method: Some($cb),
                getter: None,
                setter: None,
                value: std::ptr::null_mut(),
                attributes: 0,
                data: std::ptr::null_mut(),
            }
        };
    }
    vec![
        method!("toolParseCard", napi_tools_surface::tool_parse_card_cb),
        method!(
            "toolBuildOpenaiTool",
            napi_tools_surface::tool_build_openai_tool_cb
        ),
        method!(
            "toolGetTaskSupport",
            napi_tools_surface::tool_get_task_support_cb
        ),
    ]
}
