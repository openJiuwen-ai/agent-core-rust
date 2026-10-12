//! ReAct agent NAPI surface — the six M2 methods.
//!
//! Mirrors `crates/openjiuwen-jni/src/react_agent.rs:82-432` (the six sync
//! methods: nativeCreate, configure, invoke, getCard, destroy, addTool),
//! translated from JNI to NAPI. The JSON protocols are preserved verbatim
//! (see the per-method docs for the exact shapes).
//!
//! # Boundary shape
//!
//! Unlike JNI (where native methods read `this.agentId` from the Java
//! instance), NAPI callbacks receive all args positionally via
//! `napi_get_cb_info`. So each method takes `agentId` (or for create, the
//! id/name/description) as explicit ArkTS string args. This is the standard
//! NAPI port decision (cf. the jni helpers.rs research note about
//! `get_field_string`): ArkTS passes the agent id explicitly per call.
//!
//! # Concurrency
//!
//! - `configure`/`getCard`/`addTool` are sync: they use `blocking_lock()` on
//!   the agent's tokio mutex (no async runtime needed — blocks the calling
//!   thread until acquired). Mirrors jni `react_agent.rs:121, :309, :428`.
//! - `invoke` is async-under-the-hood: `crate::TOKIO_RUNTIME.block_on(...)`
//!   drives the `react_loop_invoke` future to completion, returning a
//!   synchronous JSON result to ArkTS. Mirrors jni `react_agent.rs:150`.

// The imports below are consumed only by the ohos-gated NAPI callbacks
// (`mod napi_callbacks`). On a host build those callbacks are compiled out,
// so the imports would otherwise warn as unused — hence the conditional
// allow. The pure-logic helpers (`parse_query` etc. further down) are the
// inverse: used by the host tests but their only non-test consumer is the
// ohos-gated callbacks, so they too get a conditional allow.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use std::os::raw::c_char;

#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::tools::ToolCard;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::session::create_agent_session;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::agents::AgentCard;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::agents::BaseAgent;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::agents::ReActAgent;
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use openjiuwen_core::agents::ReActAgentConfig;

#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::helpers::{
    extract_optional_string, extract_string, napi_error_json, napi_ok_json, napi_result_or_error,
    new_string,
};
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::registry::{get_react_agent, register_react_agent, remove_react_agent};
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::{
    napi_callback_info, napi_env, napi_get_cb_info, napi_value, napi_property_descriptor,
};

// "Agent not found" boundary code — value `120100`, matching jni
// `react_agent.rs:143` so the three bindings report identical codes. B-class
// codes live in one place (spec §7): `napi_error_codes`.
#[cfg_attr(not(target_env = "ohos"), allow(unused_imports))]
use crate::napi_error_codes::ERR_AGENT_NOT_FOUND;

// ============================================================
// Pure-logic helpers (host-testable, no NAPI FFI)
// ============================================================
//
// These factor the JSON-parsing logic out of the NAPI callbacks so it can be
// unit-tested on a host build (where the NAPI symbols don't exist). The
// callbacks below are ohos-gated and call into these.

/// Parse the `invoke`/`stream` inputs JSON `{"query":"..."}` and return the
/// query string. Lenient — bad JSON → empty object, missing `query` → `""`.
/// Mirrors jni `react_agent.rs:147-148`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_query(inputs_str: &str) -> String {
    let inputs_value: serde_json::Value = serde_json::from_str(inputs_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    inputs_value
        .get("query")
        .and_then(|q| q.as_str())
        .unwrap_or("")
        .to_string()
}

/// Parse the `addTool` tool-card JSON into a `ToolCard`. Lenient — bad JSON
/// → empty object. Field defaults mirror jni `react_agent.rs:419-423`:
/// `name`→"", `id`→defaults to `name`, `description`→"", `input_params`→`{}`.
/// Returns the built `ToolCard`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn parse_tool_card(tc_str: &str) -> ToolCard {
    let tc_value: serde_json::Value = serde_json::from_str(tc_str)
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    let tool_name = tc_value
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or("");
    let tool_id = tc_value
        .get("id")
        .and_then(|i| i.as_str())
        .unwrap_or(tool_name);
    let tool_desc = tc_value
        .get("description")
        .and_then(|d| d.as_str())
        .unwrap_or("");
    let params = tc_value
        .get("input_params")
        .cloned()
        .unwrap_or(serde_json::Value::Object(serde_json::Map::new()));
    ToolCard::new(tool_id, tool_name, tool_desc).with_params(params)
}

/// Build the getCard JSON `{"id","name","description"}` from an agent.
/// Mirrors jni `react_agent.rs:312-316`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub(crate) fn card_json(agent: &ReActAgent) -> serde_json::Value {
    let card = agent.card();
    serde_json::json!({
        "id": card.id(),
        "name": card.name(),
        "description": card.description(),
    })
}

// ============================================================
// NAPI callbacks (ohos-gated — reference libace_napi.z.so symbols)
// ============================================================

#[cfg(target_env = "ohos")]
mod napi_callbacks {
#![allow(dead_code)]

use super::*;
use crate::napi_status;

/// Read up to `N` positional args from cb_info into `argv` (NAPI callback
/// argv). Returns the number actually present (may be < N if the ArkTS
/// caller passed fewer). Never panics.
unsafe fn read_args(
    env: napi_env,
    info: napi_callback_info,
    argv: &mut [napi_value],
) -> usize {
    let mut argc: usize = argv.len();
    let st = napi_get_cb_info(
        env,
        info,
        &mut argc,
        argv.as_mut_ptr(),
        std::ptr::null_mut(),
        std::ptr::null_mut(),
    );
    if st != napi_status::ok {
        return 0;
    }
    argc
}

/// createReActAgent(id, name, description) -> agentId: string
///
/// Input: three ArkTS strings. Output: the agent id string (NOT JSON — the
/// raw id, same as jni `native_create`). Errors are swallowed (create can't
/// really fail short of NAPI/alloc failure; AgentCard::new and
/// ReActAgent::new don't error).
///
/// Mirrors jni `react_agent.rs:82-100`.
pub unsafe extern "C" fn create_react_agent_cb(
    env: napi_env,
    info: napi_callback_info,
) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 3 {
        // Not enough args — return empty string (create can't express a
        // structured error to ArkTS without a JSON contract; the caller
        // treats an empty id as failure).
        return crate::helpers::new_string(env, "");
    }
    let id_str = extract_string(env, argv[0]);
    let name_str = extract_string(env, argv[1]);
    let desc_str = extract_string(env, argv[2]);

    let card = AgentCard::new(&id_str, &name_str, &desc_str);
    let agent = ReActAgent::new(card);
    let agent_id = agent.card().id().to_string();
    register_react_agent(&agent_id, agent);

    new_string(env, &agent_id)
}

/// configure(agentId, configJson) -> void
///
/// Input: agent id + a JSON string deserializing into `ReActAgentConfig`
/// (all fields `#[serde(default)]`, so partial JSON is fine). Output:
/// undefined (NAPI void). Errors are swallowed with `log::error!` — mirrors
/// jni `native_configure` (`react_agent.rs:102-128`), which is a `void`
/// Java method that logs+returns on parse/lookup failure.
///
/// Uses `blocking_lock()` (sync — no runtime needed).
pub unsafe extern "C" fn configure_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return undefined(env);
    }
    let agent_id = extract_string(env, argv[0]);
    let config_str = extract_string(env, argv[1]);

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        log::error!("Agent {} not found in registry (configure)", agent_id);
        return undefined(env);
    }

    let config_result: Result<ReActAgentConfig, _> = serde_json::from_str(&config_str);
    match config_result {
        Ok(config) => {
            let agent_arc = agent_arc.unwrap();
            let mut agent = agent_arc.blocking_lock();
            agent.configure(config);
        }
        Err(e) => {
            log::error!("Failed to parse config JSON: {}", e);
        }
    }
    undefined(env)
}

/// invoke(agentId, inputsJson, conversationId?) -> JSON string
///
/// Input: agent id + `{"query":"..."}` JSON + optional conversation id
/// (empty → None → core generates a UUID). Output (success):
/// `{"output":"...","result_type":"answer"}` (core `react_agent.rs:689-694`).
/// On max-iterations: `{"output":"Max iterations reached...","result_type":"error"}`
/// (returned via the Ok arm — a loop terminal value, not a BaseError).
/// On agent-not-found: `{"code":120100,"message":"Agent <id> not found","result_type":"error"}`.
///
/// Uses `crate::TOKIO_RUNTIME.block_on(...)` — drives the async
/// `react_loop_invoke` to completion for a synchronous return. Mirrors jni
/// `native_invoke` (`react_agent.rs:130-159`).
pub unsafe extern "C" fn invoke_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 3] = [std::ptr::null_mut(); 3];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "invoke requires (agentId, inputsJson)", ERR_AGENT_NOT_FOUND);
    }
    let agent_id = extract_string(env, argv[0]);
    let inputs_str = extract_string(env, argv[1]);
    // conversation_id is optional (arg index 2); absent or empty → None.
    let conv_id_str = if argc >= 3 {
        extract_optional_string(env, argv[2])
    } else {
        None
    };

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            ERR_AGENT_NOT_FOUND,
        );
    }

    let query = parse_query(&inputs_str);

    let result = crate::TOKIO_RUNTIME.block_on(async {
        let agent_arc = agent_arc.unwrap();
        let mut agent = agent_arc.lock().await;
        let mut session = create_agent_session(conv_id_str.as_deref(), Some(&agent_id));
        agent.react_loop_invoke(&mut session, &query).await
    });

    napi_result_or_error(env, result)
}

/// getCard(agentId) -> JSON string
///
/// Output (success): `{"id":"...","name":"...","description":"..."}`.
/// On agent-not-found: `{}` (empty object — NOT an error; getCard is
/// non-fatal). Mirrors jni `native_get_card` (`react_agent.rs:296-319`).
/// Uses `blocking_lock()`.
pub unsafe extern "C" fn get_card_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc < 1 {
        return crate::helpers::new_string(env, "{}");
    }
    let agent_id = extract_string(env, argv[0]);
    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        return crate::helpers::new_string(env, "{}");
    }
    let agent_arc = agent_arc.unwrap();
    let agent = agent_arc.blocking_lock();
    let card_json = card_json(&agent);
    napi_ok_json(env, &card_json)
}

/// destroy(agentId) -> void
///
/// Removes the agent from the registry. Idempotent — no error if already
/// gone (the bool from `remove_react_agent` is discarded). Mirrors jni
/// `native_destroy` (`react_agent.rs:393-400`).
pub unsafe extern "C" fn destroy_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 1] = [std::ptr::null_mut(); 1];
    let argc = read_args(env, info, &mut argv);
    if argc >= 1 {
        let agent_id = extract_string(env, argv[0]);
        remove_react_agent(&agent_id);
    }
    undefined(env)
}

/// addTool(agentId, toolCardJson) -> string
///
/// Input: agent id + a JSON object `{name, id?, description?, input_params?}`.
/// Output: `"added_{name}"` (plain string, NOT JSON). On agent-not-found:
/// the standard error JSON. Mirrors jni `native_add_tool`
/// (`react_agent.rs:402-432`). Uses `blocking_lock()`.
pub unsafe extern "C" fn add_tool_cb(env: napi_env, info: napi_callback_info) -> napi_value {
    let mut argv: [napi_value; 2] = [std::ptr::null_mut(); 2];
    let argc = read_args(env, info, &mut argv);
    if argc < 2 {
        return napi_error_json(env, "addTool requires (agentId, toolCardJson)", ERR_AGENT_NOT_FOUND);
    }
    let agent_id = extract_string(env, argv[0]);
    let tc_str = extract_string(env, argv[1]);

    let agent_arc = get_react_agent(&agent_id);
    if agent_arc.is_none() {
        return napi_error_json(
            env,
            &format!("Agent {} not found", agent_id),
            ERR_AGENT_NOT_FOUND,
        );
    }

    let card = parse_tool_card(&tc_str);
    let agent_arc = agent_arc.unwrap();
    let mut agent = agent_arc.blocking_lock();
    let result = agent.ability_manager_mut().add(card);
    new_string(env, &format!("added_{}", result.name))
}

/// Return an undefined ArkTS value (the NAPI convention for void). Mirrors
/// the `napi_get_undefined` pattern used throughout the jni crate's void
/// methods.
unsafe fn undefined(env: napi_env) -> napi_value {
    let mut undef: napi_value = std::ptr::null_mut();
    let _ = crate::napi_get_undefined(env, &mut undef);
    undef
}

// Re-export the callbacks at module scope so lib.rs can name them as
// `react_agent::napi_callbacks::create_react_agent_cb` etc. when building the
// property-descriptor table. (Kept behind the ohos gate because the fns
// reference NAPI symbols.)
} // end mod napi_callbacks (ohos-gated)

/// The property descriptor table for the six M2 methods. Each entry is
/// `{name, method}` — `napi_define_properties` reads this to attach the
/// methods to the exports object. Mirrors the jni crate's `NativeMethod`
/// array (`react_agent.rs:21-72`) in structure, though NAPI uses property
/// descriptors rather than JNI's name+sig+fnptr tuples (NAPI has no type
/// signatures — arity is implicit in the C fn).
///
/// Returns the table as a `Vec<napi_property_descriptor>` so the caller
/// (`module_init` in lib.rs) can extend it with the M1 `add` method and any
/// future milestones' methods, then pass the combined slice to
/// `napi_define_properties`.
#[cfg(target_env = "ohos")]
pub fn m2_property_descriptors() -> Vec<napi_property_descriptor> {
    // Build a method descriptor. `concat!(name, "\0")` yields a `&'static str`
    // (compile-time literal) with a trailing NUL — `napi_define_properties`
    // reads `utf8name` as a C string but does NOT copy it, so the pointer
    // must live for the module's lifetime; a `'static` literal does. Same
    // lifetime strategy as the M1 `b"add\0"` literal in `module_init`.
    macro_rules! method {
        ($name_lit:literal, $cb:expr) => {
            napi_property_descriptor {
                utf8name: concat!($name_lit, "\0").as_ptr() as *const c_char,
                name: std::ptr::null_mut(),
                method: Some($cb),
                getter: None,
                setter: None,
                value: std::ptr::null_mut(),
                attributes: 0, // napi_default
                data: std::ptr::null_mut(),
            }
        };
    }

    vec![
        // B01: unprefixed names (`createReActAgent`/`configure`/… ) renamed to the
        // `agent` domain prefix (spec《openjiuwen-napi 接口规范》§3 `single_agent`
        // 门面 `agents` ⇒ 前缀 `agent`); spec §2-2 bans the old bare forms.
        method!("agentCreate", napi_callbacks::create_react_agent_cb as crate::napi_callback),
        method!("agentConfigure", napi_callbacks::configure_cb as crate::napi_callback),
        method!("agentInvoke", napi_callbacks::invoke_cb as crate::napi_callback),
        method!("agentGetCard", napi_callbacks::get_card_cb as crate::napi_callback),
        method!("agentDestroy", napi_callbacks::destroy_cb as crate::napi_callback),
        method!("agentAddTool", napi_callbacks::add_tool_cb as crate::napi_callback),
    ]
}

// ============================================================
// Host tests — pure logic only (no NAPI symbols).
// ============================================================
//
// These exercise the JSON-parsing helpers (`parse_query`, `parse_tool_card`,
// `card_json`) that the ohos-gated callbacks delegate to. They construct
// agents directly from core (no registry/FFI), so they link cleanly on a host.

#[cfg(test)]
mod tests {
    use super::*;
    use openjiuwen_core::agents::AgentCard;

    #[test]
    fn parse_query_reads_query_field() {
        let q = parse_query(r#"{"query":"what is 2+2"}"#);
        assert_eq!(q, "what is 2+2");
    }

    #[test]
    fn parse_query_missing_field_is_empty() {
        // No "query" key → "". (core's react_loop_invoke gets "" and the
        // agent still runs — it just has an empty user message.)
        let q = parse_query(r#"{"foo":"bar"}"#);
        assert_eq!(q, "");
    }

    #[test]
    fn parse_query_bad_json_is_empty() {
        // Lenient: bad JSON → empty object → empty query. Never errors.
        let q = parse_query("not json at all");
        assert_eq!(q, "");
    }

    #[test]
    fn parse_tool_card_reads_all_fields() {
        let tc = parse_tool_card(
            r#"{"name":"search","id":"search-1","description":"web search","input_params":{"q":{"type":"string"}}}"#,
        );
        // ToolCard accessors: name(), id(), description(), input_params.
        assert_eq!(tc.name(), "search");
        assert_eq!(tc.id(), "search-1");
        assert_eq!(tc.description(), "web search");
        assert!(tc.input_params.is_object());
    }

    #[test]
    fn parse_tool_card_id_defaults_to_name() {
        // When "id" is absent, it defaults to "name" (jni react_agent.rs:420).
        let tc = parse_tool_card(r#"{"name":"search","description":"web search"}"#);
        assert_eq!(tc.name(), "search");
        assert_eq!(tc.id(), "search"); // id == name when id absent
    }

    #[test]
    fn parse_tool_card_bad_json_uses_defaults() {
        // Lenient: bad JSON → empty object → name="", id="" (==name),
        // description="", input_params={}.
        let tc = parse_tool_card("not json");
        assert_eq!(tc.name(), "");
        assert_eq!(tc.id(), "");
        assert_eq!(tc.description(), "");
    }

    #[test]
    fn card_json_has_three_keys() {
        // getCard returns {"id","name","description"} (jni react_agent.rs:312-316).
        let agent = ReActAgent::new(AgentCard::new("a1", "TestAgent", "a test agent"));
        let json = card_json(&agent);
        assert_eq!(json["id"], "a1");
        assert_eq!(json["name"], "TestAgent");
        assert_eq!(json["description"], "a test agent");
        assert_eq!(json.as_object().unwrap().len(), 3);
    }

    #[test]
    fn add_tool_returns_added_prefix() {
        // addTool returns "added_{name}" (jni react_agent.rs:431). Verify the
        // format string shape (the actual add is core logic, tested in core).
        let tc = parse_tool_card(r#"{"name":"calculator"}"#);
        // Confirm the tool name flows through the format the callback uses.
        let expected = format!("added_{}", tc.name());
        assert_eq!(expected, "added_calculator");
    }
}
