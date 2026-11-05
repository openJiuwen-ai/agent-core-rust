//! Stable C ABI for `openjiuwen-core` plus header-only C++ wrappers.
//!
//! # feature 切分（见 `Cargo.toml` 的 `[features]` 段）
//!
//! 画线与 core 一致：**随刀出图的模块**加 `#[cfg(feature = "…")]`（模块声明 +
//! 它在 `lib.rs` 里的每个 `#[no_mangle]` 入口），**底座模块**恒编。
//!
//! | 刀 | 模块 | 主要 C ABI 前缀 |
//! |---|---|---|
//! | `react_agent` | `agent` / `agent_delegate` / `intent` / `prompt_hook` / `resource` / `skill` | `openjiuwen_react_agent_*` / `openjiuwen_agent_stream_*` / `openjiuwen_skill_*` / `openjiuwen_prompt_hook_*` / `openjiuwen_resource_{register_tool,unregister_tool,list_tools,register_intents,register_agent_delegate}` |
//! | `tools` | （仅一条入口）MCP server 注册 | `openjiuwen_resource_register_mcp_server` |
//! | `workflow` | `workflow` / `registry` / `component` | `openjiuwen_workflow_*` / `openjiuwen_component_*` / `openjiuwen_resource_{register,unregister,list}_{component,workflow}` |
//! | `duplex_agent` | `a2a_client` / `a2a_server` / `a2a_ability` / `a2a_message` / `duplex_agent` | `openjiuwen_a2a_*` / `openjiuwen_duplex_*` |
//!
//! 底座（恒编）：`abi` / `interaction` / `trace` / `callback_tool` /
//! `model_provider` / `runtime`。

#[cfg(feature = "duplex_agent")]
mod a2a_ability;
#[cfg(feature = "duplex_agent")]
mod a2a_client;
#[cfg(feature = "duplex_agent")]
mod a2a_message;
#[cfg(feature = "duplex_agent")]
mod a2a_server;
mod abi;
#[cfg(feature = "react_agent")]
mod agent;
#[cfg(feature = "react_agent")]
mod external_turn;
#[cfg(feature = "react_agent")]
pub use external_turn::*;
#[cfg(feature = "react_agent")]
mod agent_delegate;
#[cfg(feature = "duplex_agent")]
mod duplex_agent;
#[cfg(feature = "duplex_agent")]
mod matcher;
#[cfg(feature = "duplex_agent")]
pub use matcher::*;
mod interaction;
mod model_provider;
#[cfg(feature = "gateway")]
mod gateway;
#[cfg(feature = "gateway")]
pub use gateway::*;
mod runtime;
mod trace;

#[cfg(feature = "react_agent")]
mod intent;
#[cfg(feature = "react_agent")]
mod prompt_hook;
#[cfg(feature = "react_agent")]
mod resource;
#[cfg(feature = "react_agent")]
mod skill;
#[cfg(feature = "workflow")]
mod component;
#[cfg(feature = "workflow")]
mod registry;
#[cfg(feature = "workflow")]
mod workflow;

mod callback_tool;

#[cfg(feature = "duplex_agent")]
pub use a2a_client::OpenJiuwenA2aClient;
#[cfg(feature = "duplex_agent")]
pub use a2a_server::OpenJiuwenA2aServer;
pub use abi::*;
#[cfg(feature = "react_agent")]
pub use agent::{OpenJiuwenAgentStream, OpenJiuwenReactAgent};
#[cfg(feature = "workflow")]
pub use component::OpenJiuwenComponent;
#[cfg(feature = "duplex_agent")]
pub use duplex_agent::{OpenJiuwenDuplexAgent, OpenJiuwenDuplexAgentStream};
#[cfg(feature = "react_agent")]
pub use prompt_hook::OpenJiuwenPromptHook;
pub use runtime::OpenJiuwenRuntime;
#[cfg(feature = "workflow")]
pub use workflow::OpenJiuwenWorkflow;

use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
#[cfg(any(feature = "react_agent", feature = "workflow"))]
use std::sync::Arc;
#[cfg(feature = "react_agent")]
use std::time::Duration;
#[cfg(feature = "react_agent")]
use openjiuwen_core::agents::BaseAgent;

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "Rust panic crossed the OpenJiuwen C API boundary".to_string()
    }
}

unsafe fn boundary<F>(error: *mut OpenJiuwenError, body: F) -> i32
where
    F: FnOnce() -> Result<i32, (i32, String)>,
{
    clear_error(error);
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(Ok(status)) => status,
        Ok(Err((code, message))) => {
            set_error(error, code, message);
            code
        }
        Err(payload) => {
            set_error(error, STATUS_INTERNAL_ERROR, panic_message(payload));
            STATUS_INTERNAL_ERROR
        }
    }
}

fn invalid(message: impl Into<String>) -> (i32, String) {
    (STATUS_INVALID_ARGUMENT, message.into())
}

#[no_mangle]
pub extern "C" fn openjiuwen_abi_version() -> u32 {
    ABI_VERSION
}

#[no_mangle]
pub extern "C" fn openjiuwen_library_version() -> OpenJiuwenStringView {
    static VERSION: &str = env!("CARGO_PKG_VERSION");
    OpenJiuwenStringView {
        data: VERSION.as_ptr(),
        size: VERSION.len(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_owned_string_free(value: *mut OpenJiuwenOwnedString) {
    if let Some(value) = value.as_mut() {
        free_owned_string(value);
    }
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_owned_json_free(value: *mut OpenJiuwenOwnedJson) {
    if let Some(value) = value.as_mut() {
        free_owned_json(value);
    }
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_error_free(error: *mut OpenJiuwenError) {
    clear_error(error);
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_owned_json_clone(
    value: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let bytes = view_bytes(value.data, value.size).map_err(|e| (STATUS_INVALID_ARGUMENT, e))?;
        write_json_bytes(output, bytes).map_err(|e| (STATUS_INVALID_JSON, e))?;
        Ok(STATUS_OK)
    })
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_error_set_message(
    error: *mut OpenJiuwenError,
    code: i32,
    message: OpenJiuwenStringView,
) -> i32 {
    let message = match string_from_view(message) {
        Ok(message) => message,
        Err(_) => return STATUS_INVALID_ARGUMENT,
    };
    set_error(error, code, message);
    STATUS_OK
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_runtime_new(
    options: *const OpenJiuwenRuntimeOptions,
    output: *mut *mut OpenJiuwenRuntime,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("runtime output is null"))?;
        *output = ptr::null_mut();
        let options = options.as_ref();
        let inner = runtime::RuntimeInner::new(options).map_err(|e| (STATUS_INTERNAL_ERROR, e))?;
        *output = Box::into_raw(Box::new(OpenJiuwenRuntime {
            inner: std::sync::Arc::new(inner),
        }));
        Ok(STATUS_OK)
    })
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_runtime_start(
    runtime: *mut OpenJiuwenRuntime,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        runtime.inner.start();
        Ok(STATUS_OK)
    })
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_runtime_stop(runtime: *mut OpenJiuwenRuntime) {
    if let Some(runtime) = runtime.as_ref() {
        runtime.inner.stop();
    }
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_runtime_free(runtime: *mut OpenJiuwenRuntime) {
    if !runtime.is_null() {
        drop(Box::from_raw(runtime));
    }
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_new(
    runtime: *mut OpenJiuwenRuntime,
    card: *const OpenJiuwenAgentCard,
    output: *mut *mut OpenJiuwenReactAgent,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let card = card.as_ref().ok_or_else(|| invalid("agent card is null"))?;
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("agent output is null"))?;
        *output = ptr::null_mut();
        let card = agent::build_agent_card(card).map_err(|e| (STATUS_INVALID_ARGUMENT, e))?;
        let agent = openjiuwen_core::agents::ReActAgent::new(card);
        use openjiuwen_core::agents::BaseAgent;
        let id = agent.card().id().to_string();
        // Register in the core react registry (mirrors what
        // `openjiuwen_duplex_agent_new` does for its agents): the A2A server
        // executor's third resolution arm and the expose/remove react C ABI
        // both look the agent up by this public id. The registered handle IS
        // the per-agent execution lock the invoke path uses — one lock, shared
        // through the registry. The registry module physically lives under
        // `duplexagent` (rides the duplex_agent feature); without that feature
        // there is no A2A consumer to resolve this agent, so the registration
        // — and the registry sharing — is compiled out and the handle stays
        // private to this capi wrapper.
        #[cfg(feature = "duplex_agent")]
        let (_, handle) = {
            use openjiuwen_core::agents::agent_registry::register_react_agent;
            register_react_agent(&id, agent)
                .map_err(|_| invalid("react agent id already registered"))?
        };
        #[cfg(not(feature = "duplex_agent"))]
        let handle = std::sync::Arc::new(tokio::sync::Mutex::new(agent));
        *output = Box::into_raw(Box::new(OpenJiuwenReactAgent {
            runtime: runtime.inner.clone(),
            agent: handle,
            id,
            prompt_hook_rail_installed: std::sync::atomic::AtomicBool::new(false),
            prompt_hook_rail_lock: std::sync::Mutex::new(()),
            prompt_hook_identity: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(
                agent::next_prompt_hook_agent_id(),
            )),
            active_runs: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            next_run_id: std::sync::atomic::AtomicU64::new(1),
        }));
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_configure(
    agent: *mut OpenJiuwenReactAgent,
    config: OpenJiuwenJsonView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        agent::configure(agent, config).map_err(|e| (STATUS_INVALID_JSON, e))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_invoke(
    agent: *mut OpenJiuwenReactAgent,
    inputs: OpenJiuwenJsonView,
    options: *const OpenJiuwenInvokeOptions,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let value = agent::invoke(agent, inputs, options.as_ref()).map_err(|message| {
            let status = if message == "agent run cancelled" {
                STATUS_CANCELLED
            } else {
                STATUS_INTERNAL_ERROR
            };
            (status, message)
        })?;
        write_json(output, &value).map_err(|e| (STATUS_INTERNAL_ERROR, e))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_card(
    agent: *const OpenJiuwenReactAgent,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let value = agent::card(agent);
        write_json(output, &value).map_err(|e| (STATUS_INTERNAL_ERROR, e))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_add_tool(
    agent: *mut OpenJiuwenReactAgent,
    card: *const OpenJiuwenToolCard,
    callbacks: *const OpenJiuwenToolCallbacks,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let card = card.as_ref().ok_or_else(|| invalid("tool card is null"))?;
        let callbacks = callbacks
            .as_ref()
            .ok_or_else(|| invalid("tool callbacks are null"))?;
        agent::add_tool(agent, card, *callbacks).map_err(|e| (STATUS_INVALID_ARGUMENT, e))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_register_tool(
    runtime: *mut OpenJiuwenRuntime,
    card: *const OpenJiuwenToolCard,
    callbacks: *const OpenJiuwenToolCallbacks,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let card = card.as_ref().ok_or_else(|| invalid("tool card is null"))?;
        let callbacks = callbacks
            .as_ref()
            .ok_or_else(|| invalid("tool callbacks are null"))?;
        resource::register_tool(&runtime.inner, card, *callbacks)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_unregister_tool(
    runtime: *mut OpenJiuwenRuntime,
    name: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let name = string_from_view(name).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        resource::unregister_tool(&runtime.inner, &name)
            .map_err(|message| (STATUS_NOT_FOUND, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_list_tools(
    runtime: *mut OpenJiuwenRuntime,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let value = serde_json::json!(resource::list_tools(&runtime.inner));
        write_json(output, &value).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

/* ===== Skill tool-ization (legacy SkillLoader/DynamicSkillTool parity) ===== */

/// Scan `config.skillDirs` for SKILL.md files and register one
/// `skill_<name>` tool per skill into the process-global ResourceMgr.
/// `config`: `{"skillDirs": [string], "skillNames": [string]}` — skillNames
/// is accepted but reserved (legacy field). Re-registering with different
/// dirs re-scans and swaps the registered tool set. `output` (optional):
/// `{"skillCount": int, "registeredToolCount": int}`.
#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_skill_register(
    runtime: *mut OpenJiuwenRuntime,
    config: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let config = json_from_view(config).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let summary = skill::register(&runtime.inner, &config)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if !output.is_null() {
            write_json(output, &summary).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        }
        Ok(STATUS_OK)
    })
}

/// List loaded skills: `[{"name": string, "description": string, "enabled":
/// bool}]` (mirror of SkillLoader::ListSkills).
#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_skill_list(
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let value = skill::list();
        write_json(output, &value).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

/// Enabled skill tool names (`skill_<name>`), JSON array — the C++
/// `Agent::AddTools` merges them into its tool list (legacy
/// `SkillLoader::MergeSkillTools` parity: configuring skillDirs is then
/// enough for agents to see the skill tools).
#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_skill_enabled_tool_names(
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let names = skill::enabled_tool_names();
        write_json(output, &serde_json::json!(names))
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

/// Enable/disable a skill by name (a `skill_` prefix is accepted). A disabled
/// skill's tool stays registered but its body reads as empty — same as the
/// legacy SetSkillEnabled + GetSkillBodyByName behavior.
#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_skill_set_enabled(
    name: OpenJiuwenStringView,
    enabled: i32,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let name = string_from_view(name).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        skill::set_enabled(&name, enabled != 0).map_err(|message| (STATUS_NOT_FOUND, message))?;
        Ok(STATUS_OK)
    })
}

/// Register a host model provider (mirror of the legacy
/// `ResourceManager::RegisterModel`): implements the kernel
/// `ModelClientFactory` SPI with a host callback. Agents reference the
/// provider through the `client_provider` field of their model config.
///
/// Callback wire: request `{"model", "apiKey", "baseUrl", "messages",
/// "tools"?}` → response `AssistantMessage` JSON (`data = null` on failure).
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_register_model_provider(
    name: OpenJiuwenStringView,
    invoke: OpenJiuwenJsonCallFn,
    userdata: *mut c_void,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let name = string_from_view(name).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        model_provider::register_model_provider(&name, invoke, userdata)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

/// Streaming variant of `openjiuwen_resource_register_model_provider`
/// (legacy `BaseModel::Invoke(content, callback)` parity): `stream` gets the
/// same request wire, emits incremental content deltas through its `emit`
/// parameter while the call runs (synchronously, on the calling thread), and
/// returns the final AssistantMessage JSON — its tool calls / usage land on
/// the closing chunk instead of being replayed as content. Either callback
/// may be null: a null `stream` keeps the single-shot degradation, a null
/// `invoke` fails non-streaming calls.
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_register_model_provider_stream(
    name: OpenJiuwenStringView,
    invoke: Option<OpenJiuwenJsonCallFn>,
    stream: Option<OpenJiuwenJsonStreamCallFn>,
    userdata: *mut c_void,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let name = string_from_view(name).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        model_provider::register_model_provider_stream(&name, invoke, stream, userdata)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

/// Register host-declared intent tools (mirror of the legacy
/// `ResourceManager::RegisterIntent`): one tool per intent
/// (`{"intentName", "description", "intentParam", "bundleName", "displayId",
/// "uris", "flags"}` array); invocation forwards the assembled payload to
/// the host callback (the OHOS shim bridges it to
/// `ArktsWrapper::invoke("intentExecute", …)`).
#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_register_intents(
    runtime: *mut OpenJiuwenRuntime,
    config: OpenJiuwenJsonView,
    execute: OpenJiuwenJsonCallFn,
    userdata: *mut c_void,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let config = json_from_view(config).map_err(|message| (STATUS_INVALID_JSON, message))?;
        intent::register_intents(&runtime.inner, config, execute, userdata)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

/// Register a sub-agent delegate tool from a legacy agent card (mirror of
/// `ResourceManager::RegisterAgent`): the tool name equals the agent name,
/// so the legacy `Agent::AddAgents` attaches it through the regular tool
/// path. The callback receives the invoke inputs and returns the
/// sub-agent's response JSON (the shim runs the C++-created sub-agent).
#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_register_agent_delegate(
    runtime: *mut OpenJiuwenRuntime,
    card: OpenJiuwenJsonView,
    execute: OpenJiuwenJsonCallFn,
    userdata: *mut c_void,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let card = json_from_view(card).map_err(|message| (STATUS_INVALID_JSON, message))?;
        agent_delegate::register_agent_delegate(&runtime.inner, card, execute, userdata)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_add_registered_tool(
    agent: *mut OpenJiuwenReactAgent,
    name: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let name = string_from_view(name).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        agent::add_registered_tool(agent, &name).map_err(|message| (STATUS_NOT_FOUND, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_clear_context(
    agent: *mut OpenJiuwenReactAgent,
    session_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let session = string_from_view(session_id).map_err(|message| invalid(&message))?;
        if session.is_empty() { return Err(invalid("session_id is empty")); }
        // Never wait for an executing agent here: callers can clear memory
        // from a stream callback, while that very execution holds the lock.
        let mut guard = agent.agent.try_lock().map_err(|_| invalid("agent is running"))?;
        // Session::new installs this checkpointer even when no external store
        // was configured. Clear it too or recover_context resurrects history.
        let checkpointer = openjiuwen_core::store::checkpoint::get_default_checkpointer();
        // Runtime::block_on panics inside an async execution context — e.g.
        // DeleteMemory called from a workflow component / stream callback,
        // which runs on the workflow's current-thread executor thread. When a
        // runtime context is present, drive the clear on the process-shared
        // multi-thread runtime and wait synchronously instead (spawning onto
        // the *current* handle would deadlock a current-thread executor whose
        // only driver is this very thread; the shared runtime's workers can
        // run the task while this thread blocks).
        let clear_result = if tokio::runtime::Handle::try_current().is_ok() {
            let handle = agent.runtime.runtime.handle().clone();
            let (tx, rx) = std::sync::mpsc::channel();
            let session_for_task = session.clone();
            handle.spawn(async move {
                let _ = tx.send(checkpointer.clear(&session_for_task).await);
            });
            rx.recv().map_err(|_| {
                (STATUS_INTERNAL_ERROR, "checkpointer clear task was dropped".to_string())
            })?
        } else {
            agent.runtime.runtime.block_on(checkpointer.clear(&session))
        };
        clear_result
            .map_err(|error| (STATUS_INTERNAL_ERROR, error.message().to_string()))?;
        guard.clear_session_context(&session);
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_remove_tool(
    agent: *mut OpenJiuwenReactAgent,
    name: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let name = string_from_view(name).map_err(|message| invalid(&message))?;
        let mut guard = agent.agent.try_lock().map_err(|_| invalid("agent is running"))?;
        guard.ability_manager_mut().remove(&name);
        Ok(STATUS_OK)
    })
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_interaction_cancel(
    request_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let id = string_from_view(request_id).map_err(|message| invalid(&message))?;
        if id.is_empty() { return Err(invalid("request_id is empty")); }
        interaction::broker().cancel(&id);
        Ok(STATUS_OK)
    })
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_interaction_submit(
    request_id: OpenJiuwenStringView,
    session_id: OpenJiuwenStringView,
    response: OpenJiuwenJsonView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let id = string_from_view(request_id).map_err(invalid)?;
        let session = string_from_view(session_id).map_err(invalid)?;
        let response = json_from_view(response).map_err(invalid)?;
        interaction::broker().submit(&id, &session, None, response)
            .map_err(|message| (STATUS_NOT_FOUND, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_cancel(
    agent: *mut OpenJiuwenReactAgent,
    task_id: OpenJiuwenStringView,
    session_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let task_id =
            string_from_view(task_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let session_id =
            string_from_view(session_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let cancelled = agent::cancel(agent, &task_id, &session_id)
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        if cancelled {
            Ok(STATUS_OK)
        } else {
            Err((
                STATUS_NOT_FOUND,
                "matching active agent run not found".to_string(),
            ))
        }
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_submit_user_input_response(
    agent: *mut OpenJiuwenReactAgent,
    session_id: OpenJiuwenStringView,
    response: OpenJiuwenJsonView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let session_id =
            string_from_view(session_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let response =
            json_from_view(response).map_err(|message| (STATUS_INVALID_JSON, message))?;
        agent::submit_user_input_response(agent, &session_id, response)
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

/// Blocking wait for a host-side user reply from inside a C/C++ tool
/// callback (see `callback_tool::wait_for_user_input`). Must be called on
/// the callback thread of a session-scoped tool invocation.
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_tool_wait_for_user_input(
    request: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let request = json_from_view(request).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let response = callback_tool::wait_for_user_input(request)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        write_json(output, &response).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

/// Emit one stream chunk on the session channel of the tool invocation
/// currently running on this thread — the C++ agent-delegate trampoline
/// forwards sub-agent stream events (partial content / interactions) to the
/// parent session through it (check.md P6).
///
/// Status: OK on delivery; NOT_FOUND when no session-scoped invocation is
/// active on this thread; CLOSED when the consumer is gone (parent agent
/// run cancelled) — the C++ side treats only CLOSED as a cancel signal.
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_tool_emit_stream_chunk(
    chunk_type: OpenJiuwenStringView,
    index: u32,
    payload: OpenJiuwenJsonView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let chunk_type =
            string_from_view(chunk_type).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let payload = json_from_view(payload).map_err(|message| (STATUS_INVALID_JSON, message))?;
        match callback_tool::emit_stream_chunk(&chunk_type, index, payload) {
            Ok(()) => Ok(STATUS_OK),
            Err(callback_tool::EmitChunkError::NoInvocation) => Err((
                STATUS_NOT_FOUND,
                "no session-scoped tool invocation on this thread".to_string(),
            )),
            Err(callback_tool::EmitChunkError::Closed) => Err((
                STATUS_CLOSED,
                "session stream closed (agent run cancelled?)".to_string(),
            )),
        }
    })
}

/// Session id of the tool invocation currently running on this thread — the
/// C++ agent-delegate trampoline registers its cancellation entry under it
/// (check.md P6). Empty view when no session-scoped invocation is active.
/// The view points at thread-local storage inside the library and stays
/// valid until the next call on the same thread — copy it immediately.
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_tool_invocation_session() -> OpenJiuwenStringView {
    match callback_tool::current_invocation_session() {
        Some(session) => {
            thread_local! {
                static BUFFER: std::cell::RefCell<String> =
                    const { std::cell::RefCell::new(String::new()) };
            }
            BUFFER.with(|cell| {
                *cell.borrow_mut() = session;
                let stored = cell.borrow();
                OpenJiuwenStringView {
                    data: stored.as_ptr(),
                    size: stored.len(),
                }
            })
        }
        None => OpenJiuwenStringView {
            data: ptr::null(),
            size: 0,
        },
    }
}

/// Component-side user-input wait: unlike the tool entry point there is no
/// TLS session slot, so the session/agent ids come from the C++ host's
/// `RuntimeContext` and the interaction event is delivered through `emit`
/// (the host typically forwards it to the workflow stream callback).
///
/// `request`: `{"feedback": string, "inputType": int, "timeoutMs": int,
/// "options": [string]}` — `output`: `{"responseType": int (0 SUCCESS/1
/// TIMEOUT/2 CANCELLED/3 ERROR), "userInput": string, "errorMessage":
/// string}`. The event handed to `emit` is wrapped as
/// `{"type":"interaction","data":{...}}` (legacy tvservice shape). Safe from
/// any thread — component callbacks may run on the engine's async node
/// execution (tokio workers); the timed wait rides a dedicated OS thread.
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_interaction_wait(
    runtime: *mut OpenJiuwenRuntime,
    session_id: OpenJiuwenStringView,
    agent_id: OpenJiuwenStringView,
    request: OpenJiuwenJsonView,
    emit: OpenJiuwenInteractionEmitFn,
    userdata: *mut c_void,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let session_id =
            string_from_view(session_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let agent_id = string_from_view(agent_id).unwrap_or_default();
        let request = json_from_view(request).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let response = callback_tool::wait_for_user_input_with_emit(
            &runtime.inner.runtime.handle(),
            &session_id,
            &agent_id,
            request,
            |event| {
                // tvservice 需要旧协议的 interaction 事件包装（与
                // agent_bridge.cpp EmitStream 的 interaction 分支同形，
                // check.md P2）。
                let wrapped = serde_json::json!({
                    "type": "interaction",
                    "data": event,
                });
                let text = wrapped.to_string();
                let view = OpenJiuwenJsonView {
                    data: text.as_ptr(),
                    size: text.len(),
                };
                let rc = emit(userdata, view);
                if rc == 0 {
                    Ok(())
                } else {
                    Err(format!("interaction emit callback failed with {rc}"))
                }
            },
        )
        .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        write_json(output, &response).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_workflow_new(
    config: OpenJiuwenJsonView,
    output: *mut *mut OpenJiuwenWorkflow,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("workflow output is null"))?;
        *output = ptr::null_mut();
        let config = json_from_view(config).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let workflow = workflow::OpenJiuwenWorkflow::from_json(config)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        *output = Box::into_raw(Box::new(workflow));
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_workflow_add_component(
    workflow: *mut OpenJiuwenWorkflow,
    component: OpenJiuwenJsonView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let workflow = workflow
            .as_ref()
            .ok_or_else(|| invalid("workflow is null"))?;
        let component =
            json_from_view(component).map_err(|message| (STATUS_INVALID_JSON, message))?;
        workflow
            .add_component(component)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_workflow_add_connect(
    workflow: *mut OpenJiuwenWorkflow,
    source: OpenJiuwenStringView,
    target: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let workflow = workflow
            .as_ref()
            .ok_or_else(|| invalid("workflow is null"))?;
        let source =
            string_from_view(source).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let target =
            string_from_view(target).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        workflow
            .add_connect(source, target)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_workflow_add_condition_connect(
    workflow: *mut OpenJiuwenWorkflow,
    source: OpenJiuwenStringView,
    target: OpenJiuwenStringView,
    condition: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let workflow = workflow
            .as_ref()
            .ok_or_else(|| invalid("workflow is null"))?;
        let source =
            string_from_view(source).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let target =
            string_from_view(target).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let condition =
            string_from_view(condition).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        workflow
            .add_condition_connect(source, target, condition)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_workflow_config(
    workflow: *const OpenJiuwenWorkflow,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let workflow = workflow
            .as_ref()
            .ok_or_else(|| invalid("workflow is null"))?;
        let config = workflow
            .to_json()
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        write_json(output, &config).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_workflow_free(workflow: *mut OpenJiuwenWorkflow) {
    if !workflow.is_null() {
        drop(Box::from_raw(workflow));
    }
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_trace_record_external_span(
    task_id: OpenJiuwenStringView,
    trace_id: OpenJiuwenStringView,
    name: OpenJiuwenStringView,
    start_time_ms: i64,
    end_time_ms: i64,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let task_id =
            string_from_view(task_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let trace_id =
            string_from_view(trace_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let name = string_from_view(name).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        trace::record_external_span(task_id, trace_id, name, start_time_ms, end_time_ms)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_trace_list_task_ids(
    offset: usize,
    limit: usize,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let value = trace::list_task_ids(offset, limit)
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        write_json(output, &value).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_trace_get_task_spans(
    task_id: OpenJiuwenStringView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let task_id =
            string_from_view(task_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let value = trace::task_spans(&task_id)
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?
            .ok_or_else(|| {
                (
                    STATUS_NOT_FOUND,
                    format!("trace task '{task_id}' not found"),
                )
            })?;
        write_json(output, &value).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_trace_clear_task(
    task_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let task_id =
            string_from_view(task_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        trace::clear_task(&task_id).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[no_mangle]
pub unsafe extern "C" fn openjiuwen_trace_register_sidecar_flusher(
    callbacks: *const OpenJiuwenTraceCallbacks,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        trace::register_flusher(callbacks.as_ref().copied())
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_stream(
    agent: *mut OpenJiuwenReactAgent,
    inputs: OpenJiuwenJsonView,
    options: *const OpenJiuwenInvokeOptions,
    output: *mut *mut OpenJiuwenAgentStream,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("stream output is null"))?;
        *output = ptr::null_mut();
        let stream =
            agent::stream(agent, inputs, options.as_ref()).map_err(|e| (STATUS_INVALID_JSON, e))?;
        *output = Box::into_raw(Box::new(stream));
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_agent_stream_poll(
    stream: *mut OpenJiuwenAgentStream,
    timeout_ms: u64,
    output: *mut OpenJiuwenStreamEvent,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let stream = stream.as_ref().ok_or_else(|| invalid("stream is null"))?;
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("event output is null"))?;
        free_owned_json(&mut output.payload);
        let receiver = stream.receiver.lock().map_err(|_| {
            (
                STATUS_INTERNAL_ERROR,
                "stream receiver lock poisoned".to_string(),
            )
        })?;
        let message = if timeout_ms == 0 {
            receiver
                .recv()
                .map_err(|_| (STATUS_CLOSED, "stream closed".to_string()))?
        } else {
            match receiver.recv_timeout(Duration::from_millis(timeout_ms)) {
                Ok(message) => message,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Ok(STATUS_TIMEOUT),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(STATUS_CLOSED),
            }
        };
        output.struct_size = std::mem::size_of::<OpenJiuwenStreamEvent>() as u32;
        output.type_ = message.type_;
        output.payload = owned_json(&message.payload).map_err(|e| (STATUS_INTERNAL_ERROR, e))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_agent_stream_cancel(
    stream: *mut OpenJiuwenAgentStream,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let stream = stream.as_ref().ok_or_else(|| invalid("stream is null"))?;
        stream.abort.abort();
        let _ = stream.sender.send(agent::StreamMessage {
            type_: OpenJiuwenStreamEventType::Cancelled,
            payload: serde_json::json!({"message": "stream cancelled"}),
        });
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_agent_stream_event_free(event: *mut OpenJiuwenStreamEvent) {
    if let Some(event) = event.as_mut() {
        free_owned_json(&mut event.payload);
    }
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_agent_stream_free(stream: *mut OpenJiuwenAgentStream) {
    if !stream.is_null() {
        drop(Box::from_raw(stream));
    }
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_react_agent_free(agent: *mut OpenJiuwenReactAgent) {
    if !agent.is_null() {
        drop(Box::from_raw(agent));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owned_json_roundtrip() {
        let value = serde_json::json!({"hello": "world"});
        let mut owned = owned_json(&value).unwrap();
        let bytes = unsafe { take_owned_json(&mut owned) };
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            value
        );
        assert!(owned.data.is_null());
    }

    #[cfg(feature = "react_agent")]
    #[test]
    fn runtime_and_agent_lifecycle() {
        unsafe {
            let mut error = OpenJiuwenError::default();
            let mut runtime = ptr::null_mut();
            assert_eq!(
                openjiuwen_runtime_new(ptr::null(), &mut runtime, &mut error),
                STATUS_OK
            );
            assert_eq!(openjiuwen_runtime_start(runtime, &mut error), STATUS_OK);

            let id = b"test-agent";
            let name = b"Test";
            let description = b"C API test";
            let card = OpenJiuwenAgentCard {
                struct_size: std::mem::size_of::<OpenJiuwenAgentCard>() as u32,
                id: OpenJiuwenStringView {
                    data: id.as_ptr(),
                    size: id.len(),
                },
                name: OpenJiuwenStringView {
                    data: name.as_ptr(),
                    size: name.len(),
                },
                description: OpenJiuwenStringView {
                    data: description.as_ptr(),
                    size: description.len(),
                },
                input_params: OpenJiuwenJsonView::default(),
                output_params: OpenJiuwenJsonView::default(),
            };
            let mut agent = ptr::null_mut();
            assert_eq!(
                openjiuwen_react_agent_new(runtime, &card, &mut agent, &mut error),
                STATUS_OK
            );
            let mut card_json = OpenJiuwenOwnedJson::default();
            assert_eq!(
                openjiuwen_react_agent_card(agent, &mut card_json, &mut error),
                STATUS_OK
            );
            let bytes = take_owned_json(&mut card_json);
            let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(value["id"], "test-agent");

            openjiuwen_react_agent_free(agent);
            openjiuwen_runtime_stop(runtime);
            openjiuwen_runtime_free(runtime);
            openjiuwen_error_free(&mut error);
        }
    }

    #[cfg(feature = "react_agent")]
    #[test]
    fn clear_context_inside_runtime_context_does_not_panic_or_deadlock() {
        // 回归：工作流组件 / InvokeWorkflow 流回调在 current-thread executor
        // 的驱动线程上同步执行，DeleteMemory(SHORT_TERM) 从该上下文调用时不得
        // panic（block_on within a runtime）也不得死锁——修复前本测试必挂。
        unsafe {
            let mut error = OpenJiuwenError::default();
            let mut runtime = ptr::null_mut();
            assert_eq!(
                openjiuwen_runtime_new(ptr::null(), &mut runtime, &mut error),
                STATUS_OK
            );
            assert_eq!(openjiuwen_runtime_start(runtime, &mut error), STATUS_OK);

            let id = b"clear-in-runtime";
            let name = b"ClearInRuntime";
            let card = OpenJiuwenAgentCard {
                struct_size: std::mem::size_of::<OpenJiuwenAgentCard>() as u32,
                id: OpenJiuwenStringView {
                    data: id.as_ptr(),
                    size: id.len(),
                },
                name: OpenJiuwenStringView {
                    data: name.as_ptr(),
                    size: name.len(),
                },
                description: OpenJiuwenStringView::default(),
                input_params: OpenJiuwenJsonView::default(),
                output_params: OpenJiuwenJsonView::default(),
            };
            let mut agent = ptr::null_mut();
            assert_eq!(
                openjiuwen_react_agent_new(runtime, &card, &mut agent, &mut error),
                STATUS_OK
            );

            let session = b"clear-inside-runtime-session";
            let executor = tokio::runtime::Builder::new_current_thread().build().unwrap();
            let status = executor.block_on(async {
                openjiuwen_react_agent_clear_context(
                    agent,
                    OpenJiuwenStringView {
                        data: session.as_ptr(),
                        size: session.len(),
                    },
                    &mut error,
                )
            });
            assert_eq!(status, STATUS_OK);

            openjiuwen_react_agent_free(agent);
            openjiuwen_runtime_stop(runtime);
            openjiuwen_runtime_free(runtime);
            openjiuwen_error_free(&mut error);
        }
    }

    #[cfg(feature = "react_agent")]
    #[test]
    fn stream_without_model_reports_terminal_error() {
        unsafe {
            let mut error = OpenJiuwenError::default();
            let mut runtime = ptr::null_mut();
            assert_eq!(
                openjiuwen_runtime_new(ptr::null(), &mut runtime, &mut error),
                STATUS_OK
            );
            assert_eq!(openjiuwen_runtime_start(runtime, &mut error), STATUS_OK);

            let id = b"stream-test";
            let name = b"Stream test";
            let card = OpenJiuwenAgentCard {
                struct_size: std::mem::size_of::<OpenJiuwenAgentCard>() as u32,
                id: OpenJiuwenStringView {
                    data: id.as_ptr(),
                    size: id.len(),
                },
                name: OpenJiuwenStringView {
                    data: name.as_ptr(),
                    size: name.len(),
                },
                description: OpenJiuwenStringView::default(),
                input_params: OpenJiuwenJsonView::default(),
                output_params: OpenJiuwenJsonView::default(),
            };
            let mut agent = ptr::null_mut();
            assert_eq!(
                openjiuwen_react_agent_new(runtime, &card, &mut agent, &mut error),
                STATUS_OK
            );

            let inputs = br#"{"query":"hello"}"#;
            let mut stream = ptr::null_mut();
            assert_eq!(
                openjiuwen_react_agent_stream(
                    agent,
                    OpenJiuwenJsonView {
                        data: inputs.as_ptr(),
                        size: inputs.len(),
                    },
                    ptr::null(),
                    &mut stream,
                    &mut error,
                ),
                STATUS_OK
            );
            let mut terminal = None;
            for _ in 0..8 {
                let mut event = OpenJiuwenStreamEvent::default();
                let status = openjiuwen_agent_stream_poll(stream, 2_000, &mut event, &mut error);
                assert_eq!(status, STATUS_OK);
                if event.type_ != OpenJiuwenStreamEventType::Chunk {
                    terminal = Some(event.type_);
                }
                openjiuwen_agent_stream_event_free(&mut event);
                if terminal.is_some() {
                    break;
                }
            }
            assert_eq!(terminal, Some(OpenJiuwenStreamEventType::Error));

            openjiuwen_agent_stream_free(stream);
            openjiuwen_react_agent_free(agent);
            openjiuwen_runtime_free(runtime);
            openjiuwen_error_free(&mut error);
        }
    }

    #[cfg(feature = "workflow")]
    #[test]
    fn workflow_and_trace_facades_roundtrip() {
        unsafe {
            trace::clear_for_test();
            let mut error = OpenJiuwenError::default();
            let config = br#"{"card":{"id":"wf-test"}}"#;
            let mut workflow = ptr::null_mut();
            assert_eq!(
                openjiuwen_workflow_new(
                    OpenJiuwenJsonView {
                        data: config.as_ptr(),
                        size: config.len(),
                    },
                    &mut workflow,
                    &mut error,
                ),
                STATUS_OK
            );

            let component = br#"{"id":"node-1","type":"input"}"#;
            assert_eq!(
                openjiuwen_workflow_add_component(
                    workflow,
                    OpenJiuwenJsonView {
                        data: component.as_ptr(),
                        size: component.len(),
                    },
                    &mut error,
                ),
                STATUS_OK
            );
            let mut output = OpenJiuwenOwnedJson::default();
            assert_eq!(
                openjiuwen_workflow_config(workflow, &mut output, &mut error),
                STATUS_OK
            );
            let value: serde_json::Value =
                serde_json::from_slice(&take_owned_json(&mut output)).unwrap();
            assert_eq!(value["spec"]["comp_configs"]["node-1"]["type"], "input");
            openjiuwen_workflow_free(workflow);

            let task_id = b"task-1";
            let trace_id = b"trace-1";
            let name = b"external";
            assert_eq!(
                openjiuwen_trace_record_external_span(
                    OpenJiuwenStringView {
                        data: task_id.as_ptr(),
                        size: task_id.len(),
                    },
                    OpenJiuwenStringView {
                        data: trace_id.as_ptr(),
                        size: trace_id.len(),
                    },
                    OpenJiuwenStringView {
                        data: name.as_ptr(),
                        size: name.len(),
                    },
                    100,
                    125,
                    &mut error,
                ),
                STATUS_OK
            );
            assert_eq!(
                openjiuwen_trace_get_task_spans(
                    OpenJiuwenStringView {
                        data: task_id.as_ptr(),
                        size: task_id.len(),
                    },
                    &mut output,
                    &mut error,
                ),
                STATUS_OK
            );
            let spans: serde_json::Value =
                serde_json::from_slice(&take_owned_json(&mut output)).unwrap();
            assert_eq!(spans[0]["elapsed_time_ms"], 25);
            openjiuwen_error_free(&mut error);
        }
    }

    #[test]
    fn a2a_client_new_rejects_bad_config_json() {
        unsafe {
            let mut error = OpenJiuwenError::default();
            let bad = br#"{"endpoint": 1}"#;
            let mut client = ptr::null_mut();
            let status = openjiuwen_a2a_client_new(
                OpenJiuwenJsonView {
                    data: bad.as_ptr(),
                    size: bad.len(),
                },
                &mut client,
                &mut error,
            );
            assert_eq!(status, STATUS_INVALID_JSON);
            assert!(client.is_null());
            openjiuwen_error_free(&mut error);
        }
    }

    #[test]
    fn a2a_client_handle_lifecycle_over_abi() {
        unsafe {
            let mut error = OpenJiuwenError::default();
            // Blank endpoint: new fails fast with INVALID_ARGUMENT.
            let blank = br#"{"endpoint": "  "}"#;
            let mut client = ptr::null_mut();
            assert_eq!(
                openjiuwen_a2a_client_new(
                    OpenJiuwenJsonView {
                        data: blank.as_ptr(),
                        size: blank.len(),
                    },
                    &mut client,
                    &mut error,
                ),
                STATUS_INVALID_ARGUMENT
            );
            assert!(client.is_null());

            // A valid handle attaches with the stored config; against a closed
            // localhost port the core flow fails (INTERNAL_ERROR) — the wiring
            // reaches core, no external network involved.
            let good = br#"{"endpoint": "http://127.0.0.1:9", "fetch_timeout_secs": 2}"#;
            assert_eq!(
                openjiuwen_a2a_client_new(
                    OpenJiuwenJsonView {
                        data: good.as_ptr(),
                        size: good.len(),
                    },
                    &mut client,
                    &mut error,
                ),
                STATUS_OK
            );
            let mut output = OpenJiuwenOwnedJson::default();
            assert_eq!(
                openjiuwen_a2a_client_attach(client, &mut output, &mut error),
                STATUS_INTERNAL_ERROR
            );
            assert!(output.data.is_null());

            // free releases the handle only; free(null) is a no-op.
            openjiuwen_a2a_client_free(client);
            openjiuwen_a2a_client_free(ptr::null_mut());
            openjiuwen_error_free(&mut error);
        }
    }

    #[test]
    fn a2a_server_lifecycle_over_abi() {
        unsafe {
            let mut error = OpenJiuwenError::default();
            let addr = b"127.0.0.1:0";
            let card = br#"{"name":"capi-abi-test","endpoint":"http://127.0.0.1:9/a2a/jsonrpc/"}"#;
            let mut server = ptr::null_mut();
            assert_eq!(
                openjiuwen_a2a_server_new(
                    OpenJiuwenStringView {
                        data: addr.as_ptr(),
                        size: addr.len(),
                    },
                    OpenJiuwenJsonView {
                        data: card.as_ptr(),
                        size: card.len(),
                    },
                    &mut server,
                    &mut error,
                ),
                STATUS_OK
            );
            let agent_id = b"capi-abi-test-agent";
            let agent_id_view = OpenJiuwenStringView {
                data: agent_id.as_ptr(),
                size: agent_id.len(),
            };
            assert_eq!(
                openjiuwen_a2a_server_start(server, agent_id_view, &mut error),
                STATUS_OK
            );
            // Double start is rejected.
            assert_eq!(
                openjiuwen_a2a_server_start(server, agent_id_view, &mut error),
                STATUS_INVALID_ARGUMENT
            );
            assert_eq!(
                openjiuwen_a2a_server_stop(server, &mut error),
                STATUS_OK
            );
            openjiuwen_a2a_server_free(server);
            openjiuwen_error_free(&mut error);
        }
    }

    #[test]
    fn a2a_expose_ability_rejects_blank_and_unknown() {
        unsafe {
            let mut error = OpenJiuwenError::default();
            let blank = b"  ";
            let local = b"capi-abi-local-x";
            let remote_missing = b"capi-abi-remote-missing";
            let blank_view = OpenJiuwenStringView {
                data: blank.as_ptr(),
                size: blank.len(),
            };
            let local_view = OpenJiuwenStringView {
                data: local.as_ptr(),
                size: local.len(),
            };
            let missing_view = OpenJiuwenStringView {
                data: remote_missing.as_ptr(),
                size: remote_missing.len(),
            };
            // Blank ids are rejected with INVALID_ARGUMENT.
            assert_eq!(
                openjiuwen_a2a_expose_ability(blank_view, missing_view, &mut error),
                STATUS_INVALID_ARGUMENT
            );
            assert_eq!(
                openjiuwen_a2a_expose_ability(local_view, blank_view, &mut error),
                STATUS_INVALID_ARGUMENT
            );
            assert_eq!(
                openjiuwen_a2a_remove_ability(blank_view, missing_view, &mut error),
                STATUS_INVALID_ARGUMENT
            );
            assert_eq!(
                openjiuwen_a2a_remove_ability(local_view, blank_view, &mut error),
                STATUS_INVALID_ARGUMENT
            );
            // Unknown remote / unknown pair: NOT_FOUND.
            assert_eq!(
                openjiuwen_a2a_expose_ability(local_view, missing_view, &mut error),
                STATUS_NOT_FOUND
            );
            assert_eq!(
                openjiuwen_a2a_remove_ability(local_view, missing_view, &mut error),
                STATUS_NOT_FOUND
            );
            openjiuwen_error_free(&mut error);
        }
    }

    #[test]
    fn a2a_remote_invoke_rejects_blank_and_unknown() {
        unsafe {
            let mut error = OpenJiuwenError::default();
            let blank = b"  ";
            let missing = b"capi-abi-remote-missing";
            let inputs = br#"{"query":"hi"}"#;
            let blank_view = OpenJiuwenStringView {
                data: blank.as_ptr(),
                size: blank.len(),
            };
            let missing_view = OpenJiuwenStringView {
                data: missing.as_ptr(),
                size: missing.len(),
            };
            let inputs_view = OpenJiuwenJsonView {
                data: inputs.as_ptr(),
                size: inputs.len(),
            };
            let mut output = OpenJiuwenOwnedJson::default();
            // Blank agent id: INVALID_ARGUMENT.
            assert_eq!(
                openjiuwen_a2a_remote_invoke(blank_view, inputs_view, 0.0, &mut output, &mut error),
                STATUS_INVALID_ARGUMENT
            );
            // Unknown (not attached) agent id: NOT_FOUND.
            assert_eq!(
                openjiuwen_a2a_remote_invoke(missing_view, inputs_view, 0.0, &mut output, &mut error),
                STATUS_NOT_FOUND
            );
            assert!(output.data.is_null());
            // Non-object inputs: INVALID_ARGUMENT.
            let array = br#"[1,2]"#;
            let array_view = OpenJiuwenJsonView {
                data: array.as_ptr(),
                size: array.len(),
            };
            assert_eq!(
                openjiuwen_a2a_remote_invoke(missing_view, array_view, 0.0, &mut output, &mut error),
                STATUS_NOT_FOUND,
                "not-attached check runs before the inputs shape check"
            );
            openjiuwen_error_free(&mut error);
        }
    }

    #[test]
    fn a2a_remote_invoke_streaming_rejects_blank_and_unknown() {
        unsafe {
            let mut error = OpenJiuwenError::default();
            let blank = b"  ";
            let missing = b"capi-abi-remote-missing";
            let inputs = br#"{"query":"hi"}"#;
            let blank_view = OpenJiuwenStringView {
                data: blank.as_ptr(),
                size: blank.len(),
            };
            let missing_view = OpenJiuwenStringView {
                data: missing.as_ptr(),
                size: missing.len(),
            };
            let inputs_view = OpenJiuwenJsonView {
                data: inputs.as_ptr(),
                size: inputs.len(),
            };
            let mut stream = ptr::null_mut();
            // Blank agent id: INVALID_ARGUMENT.
            assert_eq!(
                openjiuwen_a2a_remote_invoke_streaming(
                    blank_view,
                    inputs_view,
                    &mut stream,
                    &mut error
                ),
                STATUS_INVALID_ARGUMENT
            );
            assert!(stream.is_null());
            // Unknown (not attached) agent id: NOT_FOUND.
            assert_eq!(
                openjiuwen_a2a_remote_invoke_streaming(
                    missing_view,
                    inputs_view,
                    &mut stream,
                    &mut error
                ),
                STATUS_NOT_FOUND
            );
            assert!(stream.is_null());
            openjiuwen_error_free(&mut error);
        }
    }
}

// ---------------------------------------------------------------------------
// Component surface (C-ABI replacement for the C++ `Component` vtable)
// ---------------------------------------------------------------------------
//
// Handles are `Box<Arc<T>>` behind an opaque pointer so the registry can hold a
// second reference without the raw-pointer reference-count dance.

/// Borrow the `Arc` behind an opaque component handle.
#[cfg(feature = "workflow")]
unsafe fn component_arc<'a>(
    component: *const OpenJiuwenComponent,
) -> Option<&'a Arc<OpenJiuwenComponent>> {
    (component as *const Arc<OpenJiuwenComponent>).as_ref()
}

/// Borrow the `Arc` behind an opaque prompt-hook handle.
#[cfg(feature = "react_agent")]
unsafe fn prompt_hook_arc<'a>(
    hook: *const OpenJiuwenPromptHook,
) -> Option<&'a Arc<OpenJiuwenPromptHook>> {
    (hook as *const Arc<OpenJiuwenPromptHook>).as_ref()
}

/// Map a workflow-run failure onto a status code, unwrapping the cancel sentinel.
#[cfg(feature = "workflow")]
fn run_error(message: String) -> (i32, String) {
    match message.strip_prefix(workflow::CANCELLED) {
        Some(rest) => (
            STATUS_CANCELLED,
            rest.trim_start_matches([':', ' ']).to_string(),
        ),
        None => (STATUS_INTERNAL_ERROR, message),
    }
}

/// Event sink for `openjiuwen_workflow_run_stream`.
#[cfg(feature = "workflow")]
struct WorkflowSink {
    userdata: *mut c_void,
    on_event: Option<OpenJiuwenWorkflowEventFn>,
}

// SAFETY: the callbacks may be invoked from any thread by the ABI contract.
#[cfg(feature = "workflow")]
unsafe impl Send for WorkflowSink {}
#[cfg(feature = "workflow")]
unsafe impl Sync for WorkflowSink {}

#[cfg(feature = "workflow")]
impl WorkflowSink {
    fn new(callbacks: OpenJiuwenWorkflowRunCallbacks) -> Self {
        Self {
            userdata: callbacks.userdata,
            on_event: callbacks.on_event,
        }
    }

    /// `false` when the sink asked the run to stop.
    fn emit(&self, event: serde_json::Value) -> bool {
        let Some(on_event) = self.on_event else {
            return true;
        };
        let Ok(bytes) = serde_json::to_vec(&event) else {
            return true;
        };
        let payload = OpenJiuwenJsonView {
            data: bytes.as_ptr(),
            size: bytes.len(),
        };
        // SAFETY: `userdata` is owned by the caller for the whole call.
        unsafe { on_event(self.userdata, payload) == STATUS_OK }
    }
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_component_new(
    id: OpenJiuwenStringView,
    name: OpenJiuwenStringView,
    kind: OpenJiuwenStringView,
    callbacks: *const OpenJiuwenComponentCallbacks,
    output: *mut *mut OpenJiuwenComponent,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("component output is null"))?;
        *output = ptr::null_mut();
        let id = string_from_view(id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let name = string_from_view(name).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let kind = string_from_view(kind).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if callbacks.is_null() {
            return Err(invalid("component callbacks are null"));
        }
        let callbacks_size = *(callbacks as *const u32);
        validate_struct_size(
            callbacks_size,
            std::mem::size_of::<OpenJiuwenComponentCallbacks>(),
            "component callbacks",
        )
        .map_err(|message| invalid(message))?;
        let callbacks = &*callbacks;
        let component = OpenJiuwenComponent::new(id, name, kind, *callbacks)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        *output = Box::into_raw(Box::new(Arc::new(component))) as *mut OpenJiuwenComponent;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_component_info(
    component: *const OpenJiuwenComponent,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let component = component_arc(component).ok_or_else(|| invalid("component is null"))?;
        write_json(output, &component.to_json())
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

/// Execute the component's `Run` entry — the workflow-node execution path, and
/// the virtual that concrete C++ components actually override.
#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_component_run(
    component: *const OpenJiuwenComponent,
    input: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let component = component_arc(component).ok_or_else(|| invalid("component is null"))?;
        let input = json_from_view(input).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let result = component
            .run(&input)
            .map_err(|message| (STATUS_CALLBACK_ERROR, message))?;
        write_json(output, &result).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_component_process_stream_input(
    component: *const OpenJiuwenComponent,
    input: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let component = component_arc(component).ok_or_else(|| invalid("component is null"))?;
        let input = json_from_view(input).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let result = component
            .process_stream_input(&input)
            .map_err(|message| (STATUS_CALLBACK_ERROR, message))?;
        write_json(output, &result).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_component_get_stream_filter(
    component: *const OpenJiuwenComponent,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let component = component_arc(component).ok_or_else(|| invalid("component is null"))?;
        let filter = component
            .stream_filter()
            .map_err(|message| (STATUS_CALLBACK_ERROR, message))?;
        write_json(output, &filter).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_component_notify_cancel(
    component: *const OpenJiuwenComponent,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let component = component_arc(component).ok_or_else(|| invalid("component is null"))?;
        component
            .notify_cancel()
            .map_err(|message| (STATUS_CALLBACK_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_component_notify_timeout(
    component: *const OpenJiuwenComponent,
    timeout_ms: i64,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let component = component_arc(component).ok_or_else(|| invalid("component is null"))?;
        component
            .notify_timeout(timeout_ms)
            .map_err(|message| (STATUS_CALLBACK_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_component_free(component: *mut OpenJiuwenComponent) {
    if !component.is_null() {
        drop(Box::from_raw(component as *mut Arc<OpenJiuwenComponent>));
    }
}

// ---------------------------------------------------------------------------
// Component / workflow registry
//
// `ResourceMgr::add_workflow` is a hard `ConfigError` stub in the Rust core
// ("workflow engine retained in java per R-2/R-3") and the core has no component
// type at all, so these two registries live in the C ABI layer. Agents keep
// resolving through `ResourceMgr`.
// ---------------------------------------------------------------------------

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_register_component(
    component: *const OpenJiuwenComponent,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let component = component_arc(component).ok_or_else(|| invalid("component is null"))?;
        registry::register_component(component.clone());
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_unregister_component(
    id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let id = string_from_view(id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if registry::unregister_component(&id) {
            Ok(STATUS_OK)
        } else {
            Err((
                STATUS_NOT_FOUND,
                format!("component '{id}' is not registered"),
            ))
        }
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_list_components(
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let components = serde_json::Value::Array(
            registry::list_components()
                .iter()
                .filter_map(|id| registry::get_component(id))
                .map(|component| component.to_json())
                .collect(),
        );
        write_json(output, &components).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_register_workflow(
    workflow_id: OpenJiuwenStringView,
    config: OpenJiuwenJsonView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let workflow_id =
            string_from_view(workflow_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if workflow_id.is_empty() {
            return Err(invalid("workflow id must not be empty"));
        }
        let config = json_from_view(config).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let workflow = OpenJiuwenWorkflow::from_json(config)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        registry::register_workflow(&workflow_id, Arc::new(workflow));
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_unregister_workflow(
    workflow_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let workflow_id =
            string_from_view(workflow_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if registry::unregister_workflow(&workflow_id) {
            Ok(STATUS_OK)
        } else {
            Err((
                STATUS_NOT_FOUND,
                format!("workflow '{workflow_id}' is not registered"),
            ))
        }
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_list_workflows(
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let workflows = serde_json::Value::Array(
            registry::list_workflows()
                .into_iter()
                .map(serde_json::Value::String)
                .collect(),
        );
        write_json(output, &workflows).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

/// Register an MCP server (mirror of the legacy `RegisterMCPServer`): the
/// `config` JSON deserializes into the kernel `McpServerConfig`, the client
/// is created, its tools are discovered and registered as global resources
/// (empty tag, like every other capi registration).
#[cfg(feature = "tools")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_resource_register_mcp_server(
    runtime: *mut OpenJiuwenRuntime,
    config: OpenJiuwenJsonView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let config = json_from_view(config).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let config: openjiuwen_core::tools::McpServerConfig =
            serde_json::from_value(config).map_err(|error| {
                (STATUS_INVALID_ARGUMENT, format!("invalid mcp server config: {error}"))
            })?;
        let manager = openjiuwen_core::runner::Runner::resource_mgr();
        let results = runtime
            .inner
            .runtime
            .block_on(async move { manager.write().await.add_mcp_server(config, "", None).await });
        for result in results {
            if result.is_error() {
                let message = result
                    .get_error()
                    .map(|error| error.to_string())
                    .unwrap_or_else(|| "mcp server registration failed".to_string());
                return Err((STATUS_INTERNAL_ERROR, message));
            }
        }
        Ok(STATUS_OK)
    })
}

// ---------------------------------------------------------------------------
// Prompt hook (C ABI counterpart of the C++ `RegisterPromptHook`)
// ---------------------------------------------------------------------------

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_prompt_hook_register(
    agent: *const OpenJiuwenReactAgent,
    callbacks: *const OpenJiuwenPromptHookCallbacks,
    output: *mut *mut OpenJiuwenPromptHook,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("prompt hook output is null"))?;
        *output = ptr::null_mut();
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        if callbacks.is_null() {
            return Err(invalid("prompt hook callbacks are null"));
        }
        let callbacks_size = *(callbacks as *const u32);
        validate_struct_size(
            callbacks_size,
            std::mem::size_of::<OpenJiuwenPromptHookCallbacks>(),
            "prompt hook callbacks",
        )
        .map_err(|message| invalid(message))?;
        let callbacks = &*callbacks;
        let hook = prompt_hook::register(agent, callbacks)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        *output = Box::into_raw(Box::new(Arc::new(hook))) as *mut OpenJiuwenPromptHook;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_prompt_hook_set_enabled(
    hook: *const OpenJiuwenPromptHook,
    enabled: i32,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let hook = prompt_hook_arc(hook).ok_or_else(|| invalid("prompt hook is null"))?;
        hook.set_enabled(enabled != 0);
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_prompt_hook_info(
    hook: *const OpenJiuwenPromptHook,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let hook = prompt_hook_arc(hook).ok_or_else(|| invalid("prompt hook is null"))?;
        write_json(output, &hook.to_json()).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "react_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_prompt_hook_free(hook: *mut OpenJiuwenPromptHook) {
    if !hook.is_null() {
        drop(Box::from_raw(hook as *mut Arc<OpenJiuwenPromptHook>));
    }
}

// ---------------------------------------------------------------------------
// Workflow execution
// ---------------------------------------------------------------------------

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_workflow_add_start_node(
    workflow: *mut OpenJiuwenWorkflow,
    node_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let workflow = workflow
            .as_ref()
            .ok_or_else(|| invalid("workflow is null"))?;
        let node_id =
            string_from_view(node_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        workflow
            .add_start_node(node_id)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_workflow_run(
    workflow: *const OpenJiuwenWorkflow,
    runtime: *const OpenJiuwenRuntime,
    input: OpenJiuwenJsonView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let workflow = workflow
            .as_ref()
            .ok_or_else(|| invalid("workflow is null"))?;
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let input = json_from_view(input).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let result = workflow
            .run(&runtime.inner, input, None)
            .map_err(run_error)?;
        write_json(output, &result).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "workflow")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_workflow_run_stream(
    workflow: *const OpenJiuwenWorkflow,
    runtime: *const OpenJiuwenRuntime,
    input: OpenJiuwenJsonView,
    callbacks: *const OpenJiuwenWorkflowRunCallbacks,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    let callbacks = if callbacks.is_null() {
        None
    } else {
        let callbacks_size = *(callbacks as *const u32);
        if let Err(message) = validate_struct_size(
            callbacks_size,
            std::mem::size_of::<OpenJiuwenWorkflowRunCallbacks>(),
            "workflow run callbacks",
        ) {
            set_error(error, STATUS_INVALID_ARGUMENT, message);
            return STATUS_INVALID_ARGUMENT;
        }
        Some(*callbacks)
    };
    let status = boundary(error, || {
        let workflow = workflow
            .as_ref()
            .ok_or_else(|| invalid("workflow is null"))?;
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let input = json_from_view(input).map_err(|message| (STATUS_INVALID_JSON, message))?;
        // The sink is owned by the run: the node bodies the engine holds need it
        // past this borrow (see `workflow`'s divergence 1), and it is dropped when
        // `run` returns — before `destroy` below.
        let sink: Option<workflow::EventSink> = callbacks.map(|callbacks| {
            let sink = Arc::new(WorkflowSink::new(callbacks));
            let emit: workflow::EventSink = Arc::new(move |event| sink.emit(event));
            emit
        });
        let result = workflow
            .run(&runtime.inner, input, sink)
            .map_err(run_error)?;
        write_json(output, &result).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    });
    // `userdata` ownership transfers for the duration of this call only.
    if let Some(callbacks) = callbacks {
        if let Some(destroy) = callbacks.destroy {
            destroy(callbacks.userdata);
        }
    }
    status
}

// ---------------------------------------------------------------------------
// DuplexReActAgent (A2A 互联场景)
//
// Handle over the core duplex agent: `new` builds + registers the agent into
// the duplex registry, `invoke`/`stream` drive the controller, `free` removes
// from the registry. Configuration (model / system_prompt / max_iterations /
// llm_streaming) is baked in at `new` time via the config JSON — the core
// ReactRuntimeConfig has no post-construction entry point, so there is no
// separate `configure` call.
// ---------------------------------------------------------------------------

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_duplex_agent_new(
    runtime: *mut OpenJiuwenRuntime,
    card: *const OpenJiuwenAgentCard,
    config: OpenJiuwenJsonView,
    output: *mut *mut OpenJiuwenDuplexAgent,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let runtime = runtime.as_ref().ok_or_else(|| invalid("runtime is null"))?;
        let card = card.as_ref().ok_or_else(|| invalid("agent card is null"))?;
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("duplex agent output is null"))?;
        *output = ptr::null_mut();
        let agent = duplex_agent::new(&runtime.inner, card, config)
            .map_err(|e| (STATUS_INVALID_ARGUMENT, e))?;
        *output = Box::into_raw(Box::new(agent));
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_duplex_agent_invoke(
    agent: *mut OpenJiuwenDuplexAgent,
    inputs: OpenJiuwenJsonView,
    options: *const OpenJiuwenInvokeOptions,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let value = duplex_agent::invoke(agent, inputs, options.as_ref())
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        write_json(output, &value).map_err(|e| (STATUS_INTERNAL_ERROR, e))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_duplex_agent_stream_start(
    agent: *mut OpenJiuwenDuplexAgent,
    inputs: OpenJiuwenJsonView,
    options: *const OpenJiuwenInvokeOptions,
    output: *mut *mut OpenJiuwenDuplexAgentStream,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("stream output is null"))?;
        *output = ptr::null_mut();
        let stream = duplex_agent::stream(agent, inputs, options.as_ref())
            .map_err(|e| (STATUS_INVALID_JSON, e))?;
        *output = Box::into_raw(Box::new(stream));
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_duplex_agent_free(agent: *mut OpenJiuwenDuplexAgent) {
    if !agent.is_null() {
        let agent = *Box::from_raw(agent);
        duplex_agent::free(agent);
    }
}

/// Attach a callback-driven tool to a duplex agent: the card's schema is
/// added to the agent's late-registration tool inbox (LLM-visible, resolved
/// by duplex dispatch) and the tool instance registers into the
/// process-global resource manager, which is where duplex dispatch resolves
/// instances by card id (name fallback). Call after
/// `openjiuwen_duplex_agent_new` and before `openjiuwen_duplex_agent_free`.
#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_duplex_agent_add_tool(
    agent: *mut OpenJiuwenDuplexAgent,
    card: *const OpenJiuwenToolCard,
    callbacks: *const OpenJiuwenToolCallbacks,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent = agent.as_ref().ok_or_else(|| invalid("agent is null"))?;
        let card = card.as_ref().ok_or_else(|| invalid("tool card is null"))?;
        let callbacks = callbacks
            .as_ref()
            .ok_or_else(|| invalid("tool callbacks are null"))?;
        duplex_agent::add_tool(agent, card, *callbacks)
            .map_err(|e| (STATUS_INVALID_ARGUMENT, e))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_duplex_agent_stream_poll(
    stream: *mut OpenJiuwenDuplexAgentStream,
    timeout_ms: u64,
    output: *mut OpenJiuwenStreamEvent,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let stream = stream.as_ref().ok_or_else(|| invalid("stream is null"))?;
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("event output is null"))?;
        free_owned_json(&mut output.payload);
        let receiver = stream.receiver.lock().map_err(|_| {
            (
                STATUS_INTERNAL_ERROR,
                "stream receiver lock poisoned".to_string(),
            )
        })?;
        let message = if timeout_ms == 0 {
            receiver
                .recv()
                .map_err(|_| (STATUS_CLOSED, "stream closed".to_string()))?
        } else {
            match receiver.recv_timeout(Duration::from_millis(timeout_ms)) {
                Ok(message) => message,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Ok(STATUS_TIMEOUT),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Ok(STATUS_CLOSED)
                }
            }
        };
        output.struct_size = std::mem::size_of::<OpenJiuwenStreamEvent>() as u32;
        output.type_ = message.type_;
        output.payload = owned_json(&message.payload).map_err(|e| (STATUS_INTERNAL_ERROR, e))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_duplex_agent_stream_free(
    stream: *mut OpenJiuwenDuplexAgentStream,
) {
    if !stream.is_null() {
        drop(Box::from_raw(stream));
    }
}

// ---------------------------------------------------------------------------
// A2A server (SoftBus + HTTP A2A)
//
// Thin wrapper over the core axum A2A server: `new` validates/stores config,
// `start` spawns the serve task on the shared runtime, `stop` signals graceful
// shutdown and awaits the serve task, `free` stops implicitly.
// ---------------------------------------------------------------------------

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_server_new(
    bind_address: OpenJiuwenStringView,
    card_json: OpenJiuwenJsonView,
    output: *mut *mut OpenJiuwenA2aServer,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("a2a server output is null"))?;
        *output = ptr::null_mut();
        let bind_address =
            string_from_view(bind_address).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let card_json =
            json_from_view(card_json).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let server = OpenJiuwenA2aServer::new(bind_address, card_json)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        *output = Box::into_raw(Box::new(server));
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_server_start(
    server: *mut OpenJiuwenA2aServer,
    agent_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let server = server.as_ref().ok_or_else(|| invalid("a2a server is null"))?;
        let agent_id =
            string_from_view(agent_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        server
            .start(&agent_id)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_server_stop(
    server: *mut OpenJiuwenA2aServer,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let server = server.as_ref().ok_or_else(|| invalid("a2a server is null"))?;
        server
            .stop()
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_server_free(server: *mut OpenJiuwenA2aServer) {
    if !server.is_null() {
        drop(Box::from_raw(server));
    }
}

// ---------------------------------------------------------------------------
// A2A client: the opaque handle is a config carrier — `new` parses +
// validates + stores the attach config (no network, no registry), `attach`
// runs the core attach flow with the stored config, `free` releases the
// handle only (never detaches; see the header). detach/discover_card stay
// handle-less.
// ---------------------------------------------------------------------------

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_client_new(
    config: OpenJiuwenJsonView,
    output: *mut *mut OpenJiuwenA2aClient,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("a2a client output is null"))?;
        *output = ptr::null_mut();
        let config = json_from_view(config).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let config = a2a_client::parse_attach_config(config)
            .map_err(|message| (STATUS_INVALID_JSON, message))?;
        let client = OpenJiuwenA2aClient::new(config)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        *output = Box::into_raw(Box::new(client));
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_client_attach(
    client: *mut OpenJiuwenA2aClient,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let client = client
            .as_ref()
            .ok_or_else(|| invalid("a2a client is null"))?;
        let agent_id = client
            .attach()
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        write_json(output, &serde_json::json!({ "agent_id": agent_id }))
            .map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_client_free(client: *mut OpenJiuwenA2aClient) {
    if !client.is_null() {
        drop(Box::from_raw(client));
    }
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_client_detach(
    agent_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent_id =
            string_from_view(agent_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if agent_id.trim().is_empty() {
            return Err(invalid("a2a client detach: agent_id must not be empty"));
        }
        if openjiuwen_core::remote_agent_access::get_remote_agent(&agent_id).is_none() {
            return Err((
                STATUS_NOT_FOUND,
                format!("a2a remote agent '{agent_id}' is not registered"),
            ));
        }
        a2a_client::detach(&agent_id).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_client_discover_card(
    endpoint: OpenJiuwenStringView,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let endpoint =
            string_from_view(endpoint).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if endpoint.trim().is_empty() {
            return Err(invalid("a2a client discover_card: endpoint must not be empty"));
        }
        let body =
            a2a_client::discover_card(&endpoint).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        write_json_bytes(output, &body).map_err(|message| (STATUS_INVALID_JSON, message))?;
        Ok(STATUS_OK)
    })
}

// ---------------------------------------------------------------------------
// A2A remote ability exposure
//
// Handle-less wrappers over the core expose/remove entries: `local_agent_id`
// must name an agent already registered in the duplex registry (created via
// `openjiuwen_duplex_agent_new`), `remote_agent_id` must name an
// already-attached remote agent (see `openjiuwen_a2a_client_attach`). Both
// block the calling thread on the shared runtime; the same
// no-runtime-worker-thread rule as the rest of the A2A surface applies.
// ---------------------------------------------------------------------------

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_expose_ability(
    local_agent_id: OpenJiuwenStringView,
    remote_agent_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let local_agent_id = string_from_view(local_agent_id)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let remote_agent_id = string_from_view(remote_agent_id)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if local_agent_id.trim().is_empty() {
            return Err(invalid("a2a expose_ability: local_agent_id must not be empty"));
        }
        if remote_agent_id.trim().is_empty() {
            return Err(invalid("a2a expose_ability: remote_agent_id must not be empty"));
        }
        a2a_ability::expose_ability(&local_agent_id, &remote_agent_id)
            .map_err(|message| (STATUS_NOT_FOUND, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_remove_ability(
    local_agent_id: OpenJiuwenStringView,
    remote_agent_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let local_agent_id = string_from_view(local_agent_id)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let remote_agent_id = string_from_view(remote_agent_id)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if local_agent_id.trim().is_empty() {
            return Err(invalid("a2a remove_ability: local_agent_id must not be empty"));
        }
        if remote_agent_id.trim().is_empty() {
            return Err(invalid("a2a remove_ability: remote_agent_id must not be empty"));
        }
        a2a_ability::remove_ability(&local_agent_id, &remote_agent_id)
            .map_err(|message| (STATUS_NOT_FOUND, message))?;
        Ok(STATUS_OK)
    })
}

// react 变体：挂载目标为 react agent registry。任务间
// 挂载语义——fire-and-forget（spawn 拿执行锁后走现有 `&mut` 注册方法），
// 不阻塞调用线程；detachment 摘卡由宿主在 detach/offline 编排里显式调用
// `openjiuwen_a2a_remove_react_ability`。
#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_expose_react_ability(
    local_agent_id: OpenJiuwenStringView,
    remote_agent_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let local_agent_id = string_from_view(local_agent_id)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let remote_agent_id = string_from_view(remote_agent_id)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if local_agent_id.trim().is_empty() {
            return Err(invalid(
                "a2a expose_react_ability: local_agent_id must not be empty",
            ));
        }
        if remote_agent_id.trim().is_empty() {
            return Err(invalid(
                "a2a expose_react_ability: remote_agent_id must not be empty",
            ));
        }
        a2a_ability::expose_ability_react(&local_agent_id, &remote_agent_id)
            .map_err(|message| (STATUS_NOT_FOUND, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_remove_react_ability(
    local_agent_id: OpenJiuwenStringView,
    remote_agent_id: OpenJiuwenStringView,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let local_agent_id = string_from_view(local_agent_id)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        let remote_agent_id = string_from_view(remote_agent_id)
            .map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if local_agent_id.trim().is_empty() {
            return Err(invalid(
                "a2a remove_react_ability: local_agent_id must not be empty",
            ));
        }
        if remote_agent_id.trim().is_empty() {
            return Err(invalid(
                "a2a remove_react_ability: remote_agent_id must not be empty",
            ));
        }
        a2a_ability::remove_ability_react(&local_agent_id, &remote_agent_id)
            .map_err(|message| (STATUS_NOT_FOUND, message))?;
        Ok(STATUS_OK)
    })
}

// ---------------------------------------------------------------------------
// A2A remote message (direct invoke / streaming invoke)
//
// Handle-less entry points over the core remote-agent registry
// (`get_remote_agent`): `agent_id` must name an already-attached remote agent.
// `remote_invoke` blocks the calling thread on the shared runtime (same
// no-runtime-worker-thread rule as the rest of the A2A surface);
// `remote_invoke_streaming` spawns the streaming task and returns
// immediately, so it is callable from any thread. The streaming handle is the
// existing `OpenJiuwenAgentStream`: poll with `openjiuwen_agent_stream_poll`,
// cancel with `openjiuwen_agent_stream_cancel`, free with
// `openjiuwen_agent_stream_free`.
// ---------------------------------------------------------------------------

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_remote_invoke(
    agent_id: OpenJiuwenStringView,
    inputs: OpenJiuwenJsonView,
    timeout_seconds: f64,
    output: *mut OpenJiuwenOwnedJson,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent_id =
            string_from_view(agent_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if agent_id.trim().is_empty() {
            return Err(invalid("a2a remote_invoke: agent_id must not be empty"));
        }
        let inputs = json_from_view(inputs).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let value = a2a_message::remote_invoke(&agent_id, inputs, timeout_seconds)
            .map_err(|message| {
                let status = if message.contains("is not attached") {
                    STATUS_NOT_FOUND
                } else if message.contains("must be a JSON object") {
                    STATUS_INVALID_ARGUMENT
                } else {
                    STATUS_INTERNAL_ERROR
                };
                (status, message)
            })?;
        write_json(output, &value).map_err(|message| (STATUS_INTERNAL_ERROR, message))?;
        Ok(STATUS_OK)
    })
}

#[cfg(feature = "duplex_agent")]
#[no_mangle]
pub unsafe extern "C" fn openjiuwen_a2a_remote_invoke_streaming(
    agent_id: OpenJiuwenStringView,
    inputs: OpenJiuwenJsonView,
    output: *mut *mut OpenJiuwenAgentStream,
    error: *mut OpenJiuwenError,
) -> i32 {
    boundary(error, || {
        let agent_id =
            string_from_view(agent_id).map_err(|message| (STATUS_INVALID_ARGUMENT, message))?;
        if agent_id.trim().is_empty() {
            return Err(invalid("a2a remote_invoke_streaming: agent_id must not be empty"));
        }
        let output = output
            .as_mut()
            .ok_or_else(|| invalid("stream output is null"))?;
        *output = ptr::null_mut();
        let inputs = json_from_view(inputs).map_err(|message| (STATUS_INVALID_JSON, message))?;
        let stream = a2a_message::remote_invoke_streaming(&agent_id, inputs).map_err(|message| {
            let status = if message.contains("is not attached") {
                STATUS_NOT_FOUND
            } else if message.contains("must be a JSON object") {
                STATUS_INVALID_ARGUMENT
            } else {
                STATUS_INTERNAL_ERROR
            };
            (status, message)
        })?;
        *output = Box::into_raw(Box::new(stream));
        Ok(STATUS_OK)
    })
}
