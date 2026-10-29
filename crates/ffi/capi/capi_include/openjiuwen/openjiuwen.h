#ifndef OPENJIUWEN_OPENJIUWEN_H
#define OPENJIUWEN_OPENJIUWEN_H

#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>

#if defined(_WIN32)
#  if defined(OPENJIUWEN_CAPI_STATIC)
     /* Static consumption: the caller links the staticlib directly, so the
        declarations must be plain extern — dllimport would reference
        __imp_openjiuwen_* stubs that only the DLL import library provides. */
#    define OPENJIUWEN_API
#  elif defined(OPENJIUWEN_CAPI_BUILD)
#    define OPENJIUWEN_API __declspec(dllexport)
#  else
#    define OPENJIUWEN_API __declspec(dllimport)
#  endif
#else
#  define OPENJIUWEN_API __attribute__((visibility("default")))
#endif

#ifdef __cplusplus
extern "C" {
#endif

#define OPENJIUWEN_ABI_VERSION 1u

typedef int32_t openjiuwen_status;

enum {
    OPENJIUWEN_STATUS_OK = 0,
    OPENJIUWEN_STATUS_TIMEOUT = 1,
    OPENJIUWEN_STATUS_CLOSED = 2,
    OPENJIUWEN_STATUS_INVALID_ARGUMENT = -1,
    OPENJIUWEN_STATUS_INVALID_JSON = -2,
    OPENJIUWEN_STATUS_NOT_FOUND = -3,
    OPENJIUWEN_STATUS_INTERNAL_ERROR = -4,
    OPENJIUWEN_STATUS_CALLBACK_ERROR = -5,
    OPENJIUWEN_STATUS_CANCELLED = -6
};

typedef struct openjiuwen_string_view {
    const uint8_t* data;
    size_t size;
} openjiuwen_string_view;

typedef struct openjiuwen_json_view {
    const uint8_t* data;
    size_t size;
} openjiuwen_json_view;

typedef struct openjiuwen_owned_string {
    uint8_t* data;
    size_t size;
    size_t capacity;
} openjiuwen_owned_string;

typedef struct openjiuwen_owned_json {
    uint8_t* data;
    size_t size;
    size_t capacity;
} openjiuwen_owned_json;

typedef struct openjiuwen_error {
    int32_t code;
    openjiuwen_owned_string message;
    openjiuwen_owned_json details;
} openjiuwen_error;

typedef struct openjiuwen_runtime openjiuwen_runtime;
typedef struct openjiuwen_react_agent openjiuwen_react_agent;
typedef struct openjiuwen_agent_stream openjiuwen_agent_stream;
typedef struct openjiuwen_workflow openjiuwen_workflow;
typedef struct openjiuwen_component openjiuwen_component;
typedef struct openjiuwen_prompt_hook openjiuwen_prompt_hook;
typedef struct openjiuwen_a2a_server openjiuwen_a2a_server;
typedef struct openjiuwen_a2a_client openjiuwen_a2a_client;
typedef struct openjiuwen_duplex_agent openjiuwen_duplex_agent;
typedef struct openjiuwen_duplex_agent_stream openjiuwen_duplex_agent_stream;

typedef struct openjiuwen_runtime_options {
    uint32_t struct_size;
    uint32_t worker_threads;
} openjiuwen_runtime_options;

typedef struct openjiuwen_agent_card {
    uint32_t struct_size;
    openjiuwen_string_view id;
    openjiuwen_string_view name;
    openjiuwen_string_view description;
    openjiuwen_json_view input_params;
    openjiuwen_json_view output_params;
} openjiuwen_agent_card;

typedef struct openjiuwen_invoke_options {
    uint32_t struct_size;
    openjiuwen_string_view session_id;
    uint64_t timeout_ms;
} openjiuwen_invoke_options;

typedef struct openjiuwen_tool_card {
    uint32_t struct_size;
    openjiuwen_string_view id;
    openjiuwen_string_view name;
    openjiuwen_string_view description;
    openjiuwen_json_view input_params;
    openjiuwen_json_view properties;
} openjiuwen_tool_card;

typedef openjiuwen_status (*openjiuwen_tool_invoke_fn)(
    void* userdata,
    openjiuwen_json_view inputs,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);

typedef void (*openjiuwen_userdata_destroy_fn)(void* userdata);

typedef struct openjiuwen_tool_callbacks {
    uint32_t struct_size;
    void* userdata;
    openjiuwen_tool_invoke_fn invoke;
    openjiuwen_userdata_destroy_fn destroy;
} openjiuwen_tool_callbacks;

typedef void (*openjiuwen_trace_flush_fn)(
    void* userdata,
    openjiuwen_string_view task_id,
    openjiuwen_json_view spans);

typedef struct openjiuwen_trace_callbacks {
    uint32_t struct_size;
    void* userdata;
    openjiuwen_trace_flush_fn flush;
    openjiuwen_userdata_destroy_fn destroy;
} openjiuwen_trace_callbacks;

typedef enum openjiuwen_stream_event_type {
    OPENJIUWEN_STREAM_EVENT_CHUNK = 1,
    OPENJIUWEN_STREAM_EVENT_COMPLETED = 2,
    OPENJIUWEN_STREAM_EVENT_ERROR = 3,
    OPENJIUWEN_STREAM_EVENT_CANCELLED = 4
} openjiuwen_stream_event_type;

typedef struct openjiuwen_stream_event {
    uint32_t struct_size;
    openjiuwen_stream_event_type type;
    openjiuwen_owned_json payload;
} openjiuwen_stream_event;

OPENJIUWEN_API uint32_t openjiuwen_abi_version(void);
OPENJIUWEN_API openjiuwen_string_view openjiuwen_library_version(void);

OPENJIUWEN_API void openjiuwen_owned_string_free(openjiuwen_owned_string* value);
OPENJIUWEN_API void openjiuwen_owned_json_free(openjiuwen_owned_json* value);
OPENJIUWEN_API void openjiuwen_error_free(openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_owned_json_clone(
    openjiuwen_json_view value,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_error_set_message(
    openjiuwen_error* error,
    int32_t code,
    openjiuwen_string_view message);

OPENJIUWEN_API openjiuwen_status openjiuwen_runtime_new(
    const openjiuwen_runtime_options* options,
    openjiuwen_runtime** output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_runtime_start(
    openjiuwen_runtime* runtime,
    openjiuwen_error* error);
OPENJIUWEN_API void openjiuwen_runtime_stop(openjiuwen_runtime* runtime);
OPENJIUWEN_API void openjiuwen_runtime_free(openjiuwen_runtime* runtime);

OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_new(
    openjiuwen_runtime* runtime,
    const openjiuwen_agent_card* card,
    openjiuwen_react_agent** output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_configure(
    openjiuwen_react_agent* agent,
    openjiuwen_json_view config,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_invoke(
    openjiuwen_react_agent* agent,
    openjiuwen_json_view inputs,
    const openjiuwen_invoke_options* options,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_card(
    const openjiuwen_react_agent* agent,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_add_tool(
    openjiuwen_react_agent* agent,
    const openjiuwen_tool_card* card,
    const openjiuwen_tool_callbacks* callbacks,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_add_registered_tool(
    openjiuwen_react_agent* agent,
    openjiuwen_string_view name,
    openjiuwen_error* error);
/* Clear an idle agent's in-memory session context. Running agents return an error. */
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_clear_context(
    openjiuwen_react_agent* agent, openjiuwen_string_view session_id, openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_remove_tool(
    openjiuwen_react_agent* agent, openjiuwen_string_view name, openjiuwen_error* error);
/* Wake the registered waiter as CANCELLED; safe from an emit callback. */
OPENJIUWEN_API openjiuwen_status openjiuwen_interaction_cancel(
    openjiuwen_string_view request_id, openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_interaction_submit(
    openjiuwen_string_view request_id, openjiuwen_string_view session_id,
    openjiuwen_json_view response, openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_cancel(
    openjiuwen_react_agent* agent,
    openjiuwen_string_view task_id,
    openjiuwen_string_view session_id,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_submit_user_input_response(
    openjiuwen_react_agent* agent,
    openjiuwen_string_view session_id,
    openjiuwen_json_view response,
    openjiuwen_error* error);

/* Blocking wait for a host-side user reply from inside a C/C++ tool callback.
 * Only valid on the callback thread of a session-scoped tool invocation (a
 * tool registered via openjiuwen_react_agent_add_tool /
 * openjiuwen_resource_register_tool and dispatched during an agent run).
 * request: {"feedback": string, "inputType": int (0 TEXT/1 CHOICE/2 NUMERIC/
 * 3 PHOTO), "timeoutMs": int, "options": [string], "agentId"?: string}
 * output:  {"responseType": int (0 SUCCESS/1 TIMEOUT/2 CANCELLED/3 ERROR),
 * "userInput": string, "errorMessage": string} — responseType mirrors the
 * legacy jiuwen::UserResponseType enum. */
OPENJIUWEN_API openjiuwen_status openjiuwen_tool_wait_for_user_input(
    openjiuwen_json_view request,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);

/* Emit one stream chunk on the session channel of the tool invocation
 * currently running on this thread — the C++ agent-delegate trampoline
 * forwards sub-agent stream events (partial content / interactions) to the
 * parent session through it. payload is the chunk body (e.g. {"content":
 * string} for "llm_output", the interaction object for "interaction").
 * Status: OK on delivery; NOT_FOUND when no session-scoped invocation is
 * active on this thread; CLOSED when the consumer is gone (parent agent
 * run cancelled) — the caller should treat only CLOSED as a cancel
 * signal. */
OPENJIUWEN_API openjiuwen_status openjiuwen_tool_emit_stream_chunk(
    openjiuwen_string_view chunk_type,
    uint32_t index,
    openjiuwen_json_view payload,
    openjiuwen_error* error);

/* Session id of the tool invocation currently running on this thread — the
 * agent-delegate trampoline registers its cancellation entry under it.
 * Empty view when no session-scoped invocation is active. The view points
 * at thread-local storage inside the library and stays valid until the
 * next call on the same thread — copy it immediately. */
OPENJIUWEN_API openjiuwen_string_view openjiuwen_tool_invocation_session(void);

typedef int32_t (*openjiuwen_interaction_emit_fn)(void* userdata, openjiuwen_json_view event);

/* Component-side user-input wait (no tool TLS slot on this path): the
 * session/agent ids come from the host RuntimeContext and the interaction
 * event is delivered through `emit` — return 0 on success, non-zero fails
 * the wait. Call from the host workflow thread (the engine keeps node
 * callbacks on the caller's thread).
 * request: {"feedback": string, "inputType": int, "timeoutMs": int,
 * "options": [string]}
 * output:  {"responseType": int, "userInput": string, "errorMessage": string} */
OPENJIUWEN_API openjiuwen_status openjiuwen_interaction_wait(
    openjiuwen_runtime* runtime,
    openjiuwen_string_view session_id,
    openjiuwen_string_view agent_id,
    openjiuwen_json_view request,
    openjiuwen_interaction_emit_fn emit,
    void* userdata,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_stream(
    openjiuwen_react_agent* agent,
    openjiuwen_json_view inputs,
    const openjiuwen_invoke_options* options,
    openjiuwen_agent_stream** output,
    openjiuwen_error* error);
OPENJIUWEN_API void openjiuwen_react_agent_free(openjiuwen_react_agent* agent);

/* ---- DuplexReActAgent (A2A 互联场景) ----
 *
 * Threading: all functions run on the calling thread; internally async work
 * is `block_on`ed on the runtime's tokio runtime. None of these may be called
 * from a tokio runtime worker thread (e.g. inside a tool invoke callback) —
 * the internal block_on panics there.
 *
 * Lifecycle: new -> invoke/stream/add_tool -> free.
 * `new` registers the agent into the core duplex registry (keyed by card id);
 * `free` removes it. The handle is owned by the caller and must be freed
 * exactly once with `openjiuwen_duplex_agent_free`.
 *
 * Configuration (model / system_prompt / max_iterations / llm_streaming) must
 * be supplied in full via the `config` JSON at `new` time — the core
 * ReactRuntimeConfig is baked into the agent at construction and cannot be
 * modified afterwards, so there is no separate `configure` call.
 *
 * `new` config JSON fields (all optional):
 *   {"model_provider": "OpenAI",           // default "openai"
 *    "api_key": "sk-...",                  // default ""
 *    "api_base": "https://api.example.com",// default ""
 *    "model_name": "gpt-4",                // default ""
 *    "verify_ssl": true,                   // default true
 *    "system_prompt": "You are ...",       // default ""
 *    "max_iterations": 5,                  // default 5
 *    "llm_streaming": false,               // default false
 *    "context_engine": { ... }}            // optional ContextEngineConfig
 *
 * `invoke` returns the ControllerOutput JSON (free with
 * openjiuwen_owned_json_free). `stream` returns a stream handle; poll events
 * with `openjiuwen_duplex_agent_stream_poll` (same event contract as
 * `openjiuwen_agent_stream_poll`), free with
 * `openjiuwen_duplex_agent_stream_free`. */
OPENJIUWEN_API openjiuwen_status openjiuwen_duplex_agent_new(
    openjiuwen_runtime* runtime,
    const openjiuwen_agent_card* card,
    openjiuwen_json_view config,
    openjiuwen_duplex_agent** output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_duplex_agent_invoke(
    openjiuwen_duplex_agent* agent,
    openjiuwen_json_view inputs,
    const openjiuwen_invoke_options* options,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_duplex_agent_stream(
    openjiuwen_duplex_agent* agent,
    openjiuwen_json_view inputs,
    const openjiuwen_invoke_options* options,
    openjiuwen_duplex_agent_stream** output,
    openjiuwen_error* error);
OPENJIUWEN_API void openjiuwen_duplex_agent_free(openjiuwen_duplex_agent* agent);

OPENJIUWEN_API openjiuwen_status openjiuwen_duplex_agent_stream_poll(
    openjiuwen_duplex_agent_stream* stream,
    uint64_t timeout_ms,
    openjiuwen_stream_event* output,
    openjiuwen_error* error);
OPENJIUWEN_API void openjiuwen_duplex_agent_stream_free(
    openjiuwen_duplex_agent_stream* stream);

OPENJIUWEN_API openjiuwen_status openjiuwen_agent_stream_poll(
    openjiuwen_agent_stream* stream,
    uint64_t timeout_ms,
    openjiuwen_stream_event* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_agent_stream_cancel(
    openjiuwen_agent_stream* stream,
    openjiuwen_error* error);
OPENJIUWEN_API void openjiuwen_agent_stream_event_free(openjiuwen_stream_event* event);
OPENJIUWEN_API void openjiuwen_agent_stream_free(openjiuwen_agent_stream* stream);

/* Process-global ResourceMgr facade. Callback ownership transfers on success. */
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_register_tool(
    openjiuwen_runtime* runtime,
    const openjiuwen_tool_card* card,
    const openjiuwen_tool_callbacks* callbacks,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_unregister_tool(
    openjiuwen_runtime* runtime,
    openjiuwen_string_view name,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_list_tools(
    openjiuwen_runtime* runtime,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);

/* Skill tool-ization (legacy SkillLoader/DynamicSkillTool parity).
 * register: config = {"skillDirs": [string], "skillNames": [string]}
 * (skillNames is accepted but reserved); scans SKILL.md/skill.md files and
 * registers one skill_<name> tool per skill into the process-global
 * ResourceMgr. output (may be null): {"skillCount": int,
 * "registeredToolCount": int}.
 * list:  output = [{"name": string, "description": string, "enabled": bool}].
 * set_enabled: a skill_ prefix on the name is accepted; a disabled skill's
 * tool stays registered but its body reads as empty. */
OPENJIUWEN_API openjiuwen_status openjiuwen_skill_register(
    openjiuwen_runtime* runtime,
    openjiuwen_json_view config,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_skill_list(
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
/* Enabled skill tool names (skill_<name>), JSON array of strings — the
 * legacy SkillLoader::MergeSkillTools input: Agent::AddTools merges them
 * into its tool list so configuring skillDirs is enough for agents to see
 * the skill tools. */
OPENJIUWEN_API openjiuwen_status openjiuwen_skill_enabled_tool_names(
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_skill_set_enabled(
    openjiuwen_string_view name,
    int32_t enabled,
    openjiuwen_error* error);

/* Register an MCP server (mirror of the legacy RegisterMCPServer): config
 * JSON deserializes into the kernel McpServerConfig, the client is created
 * and its tools are registered as global resources. */
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_register_mcp_server(
    openjiuwen_runtime* runtime,
    openjiuwen_json_view config,
    openjiuwen_error* error);

/* Host-side synchronous JSON call: takes a request JSON view and returns a
 * response JSON string view. data = NULL (or an empty view) signals
 * failure. The returned view only needs to stay valid until the call
 * returns. Registered for the process lifetime. */
typedef openjiuwen_string_view (*openjiuwen_json_call_fn)(
    void* userdata, openjiuwen_json_view request);

/* Register a host model provider (mirror of the legacy RegisterModel):
 * implements the kernel ModelClientFactory SPI with a host callback.
 * Agents reference the provider through the client_provider field of
 * their model config. Callback wire: request {"model", "apiKey",
 * "baseUrl", "messages", "tools"?} -> response AssistantMessage JSON. */
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_register_model_provider(
    openjiuwen_string_view name,
    openjiuwen_json_call_fn invoke,
    void* userdata,
    openjiuwen_error* error);

/* Incremental-emit callback for the streaming model provider below.
 * `content` is one UTF-8 delta; `index` is the host chunk index (carried,
 * currently unused by the kernel); `code` mirrors jiuwen::StreamCode
 * (0 = PARTIAL_CONTENT, 1 = MESSAGE_END). The view is only valid for the
 * duration of the call, which happens synchronously inside the stream
 * call below. */
typedef void (*openjiuwen_stream_emit_fn)(
    void* userdata, openjiuwen_string_view content, int32_t index, int32_t code);

/* Streaming variant of openjiuwen_json_call_fn: same request wire and the
 * same final AssistantMessage JSON return, plus incremental delivery
 * through `emit` while the call runs (synchronously, on the calling
 * thread). */
typedef openjiuwen_string_view (*openjiuwen_json_stream_call_fn)(
    void* userdata, openjiuwen_json_view request,
    openjiuwen_stream_emit_fn emit, void* emit_userdata);

/* Streaming model provider registration (legacy BaseModel::Invoke(content,
 * callback) parity): `stream` mirrors the C++ Invoke stream callback — the
 * kernel forwards every host-emitted delta as its own output chunk, while
 * the call's return value lands on the closing chunk (tool calls / usage /
 * finish reason, without replaying streamed content). `stream` may be null
 * to keep the single-shot degradation; `invoke` may be null when the host
 * only streams (non-streaming calls then fail). */
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_register_model_provider_stream(
    openjiuwen_string_view name,
    openjiuwen_json_call_fn invoke,
    openjiuwen_json_stream_call_fn stream,
    void* userdata,
    openjiuwen_error* error);

/* Register host-declared intent tools (mirror of the legacy
 * RegisterIntent): one tool per intent ({"intentName", "description",
 * "intentParam", "bundleName", "displayId", "uris", "flags"} array);
 * invocation forwards the assembled payload to the callback (the OHOS shim
 * bridges it to ArktsWrapper::invoke("intentExecute", ...)). */
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_register_intents(
    openjiuwen_runtime* runtime,
    openjiuwen_json_view config,
    openjiuwen_json_call_fn execute,
    void* userdata,
    openjiuwen_error* error);

/* Register a sub-agent delegate tool from a legacy agent card (mirror of
 * RegisterAgent): the tool name equals the agent name, so the legacy
 * Agent::AddAgents attaches it through the regular tool path. The callback
 * receives the invoke inputs and returns the sub-agent's response JSON. */
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_register_agent_delegate(
    openjiuwen_runtime* runtime,
    openjiuwen_json_view card,
    openjiuwen_json_call_fn execute,
    void* userdata,
    openjiuwen_error* error);

/* WorkflowConfig/WorkflowSpec builder + capi-side execution engine.
 * `workflow_run` / `workflow_run_stream` execute the built graph inside the
 * C ABI layer; openjiuwen-core deliberately keeps its engine in Java (R-2/R-3). */
OPENJIUWEN_API openjiuwen_status openjiuwen_workflow_new(
    openjiuwen_json_view config,
    openjiuwen_workflow** output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_workflow_add_component(
    openjiuwen_workflow* workflow,
    openjiuwen_json_view component,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_workflow_add_connect(
    openjiuwen_workflow* workflow,
    openjiuwen_string_view source,
    openjiuwen_string_view target,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_workflow_add_condition_connect(
    openjiuwen_workflow* workflow,
    openjiuwen_string_view source,
    openjiuwen_string_view target,
    openjiuwen_string_view condition,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_workflow_config(
    const openjiuwen_workflow* workflow,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API void openjiuwen_workflow_free(openjiuwen_workflow* workflow);

/* Process-global task trace facade. Times are Unix epoch milliseconds. */
OPENJIUWEN_API openjiuwen_status openjiuwen_trace_record_external_span(
    openjiuwen_string_view task_id,
    openjiuwen_string_view trace_id,
    openjiuwen_string_view name,
    int64_t start_time_ms,
    int64_t end_time_ms,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_trace_list_task_ids(
    size_t offset,
    size_t limit,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_trace_get_task_spans(
    openjiuwen_string_view task_id,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_trace_clear_task(
    openjiuwen_string_view task_id,
    openjiuwen_error* error);
/* Passing NULL unregisters the current flusher. */
OPENJIUWEN_API openjiuwen_status openjiuwen_trace_register_sidecar_flusher(
    const openjiuwen_trace_callbacks* callbacks,
    openjiuwen_error* error);

/* ---- Component (C-ABI replacement for the C++ `Component` vtable) ---- */

/* Primary entry: C++ `Component::Run(ComponentIOInfos, RuntimeContext)`.
 * `input` is `{"input": <payload>, "_config": <node config>}` when the node
 * carries a `config`, otherwise the bare payload. Write the component result
 * JSON to `output`. At least one of `run` / `process_stream_input` is required. */
typedef openjiuwen_status (*openjiuwen_component_run_fn)(
    void* userdata,
    openjiuwen_json_view input,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);

/* C++ `Component::ProcessStreamInput`. Optional: the old base class supplied a
 * default implementation and concrete components did not override it, so a
 * missing hook passes the payload through unchanged. */
typedef openjiuwen_status (*openjiuwen_component_process_fn)(
    void* userdata,
    openjiuwen_json_view input,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);

typedef openjiuwen_status (*openjiuwen_component_filter_fn)(
    void* userdata,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);

typedef openjiuwen_status (*openjiuwen_component_notify_cancel_fn)(
    void* userdata,
    openjiuwen_error* error);

typedef openjiuwen_status (*openjiuwen_component_notify_timeout_fn)(
    void* userdata,
    int64_t timeout_ms,
    openjiuwen_error* error);

/* Each field maps 1:1 onto a C++ `Component` virtual, in declaration order.
 * `run` is the primary entry; `process_stream_input` is the streaming fallback.
 * At least one of the two must be set. The rest are optional and a missing hook
 * is a no-op success. `destroy` runs exactly once, when the last handle
 * reference is released. */
typedef struct openjiuwen_component_callbacks {
    uint32_t struct_size;
    void* userdata;
    openjiuwen_component_run_fn run;
    openjiuwen_component_process_fn process_stream_input;
    openjiuwen_component_filter_fn get_stream_filter;
    openjiuwen_component_notify_cancel_fn notify_cancel;
    openjiuwen_component_notify_timeout_fn notify_timeout;
    openjiuwen_userdata_destroy_fn destroy;
} openjiuwen_component_callbacks;

/* ---- Prompt hook (C-ABI counterpart of C++ `RegisterPromptHook`) ---- */

/* Fired before every model call with the outgoing `ModelCallInputs` JSON.
 * Write the (possibly rewritten) object to `output` to replace the prompt;
 * leave `output` empty for "no modification". Returning a non-OK status is
 * recorded and the call proceeds unmodified (a hook never breaks the loop). */
typedef openjiuwen_status (*openjiuwen_prompt_hook_fn)(
    void* userdata,
    openjiuwen_json_view inputs,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);

typedef struct openjiuwen_prompt_hook_callbacks {
    uint32_t struct_size;
    void* userdata;
    openjiuwen_prompt_hook_fn before_model_call;
    openjiuwen_userdata_destroy_fn destroy;
} openjiuwen_prompt_hook_callbacks;

/* ---- Workflow run events ---- */

/* `payload` is {"phase":"node_start"|"node_end","node":...,"input"|"output":...}.
 * Return OPENJIUWEN_STATUS_OK to continue, OPENJIUWEN_STATUS_CANCELLED to stop.
 * `userdata` ownership transfers for the duration of the run; `destroy` (when
 * set) runs as the run call returns. */
typedef openjiuwen_status (*openjiuwen_workflow_event_fn)(
    void* userdata,
    openjiuwen_json_view payload);

typedef struct openjiuwen_workflow_run_callbacks {
    uint32_t struct_size;
    void* userdata;
    openjiuwen_workflow_event_fn on_event;
    openjiuwen_userdata_destroy_fn destroy;
} openjiuwen_workflow_run_callbacks;

/* Owned invocation channel; safe to use from joined host worker threads.
 * free only after every user of this handle has finished. */
typedef struct openjiuwen_tool_channel openjiuwen_tool_channel;
OPENJIUWEN_API openjiuwen_tool_channel* openjiuwen_tool_channel_capture(void);
OPENJIUWEN_API void openjiuwen_tool_channel_free(openjiuwen_tool_channel* channel);
OPENJIUWEN_API bool openjiuwen_tool_channel_cancelled(const openjiuwen_tool_channel* channel);
OPENJIUWEN_API openjiuwen_status openjiuwen_tool_channel_identity(
    const openjiuwen_tool_channel* channel, openjiuwen_owned_json* output, openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_tool_channel_emit(
    const openjiuwen_tool_channel* channel, openjiuwen_json_view payload, openjiuwen_error* error);

/* ---- Component lifecycle ---- */

OPENJIUWEN_API openjiuwen_status openjiuwen_component_new(
    openjiuwen_string_view id,
    openjiuwen_string_view name,
    openjiuwen_string_view kind,
    const openjiuwen_component_callbacks* callbacks,
    openjiuwen_component** output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_component_info(
    const openjiuwen_component* component,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_component_run(
    const openjiuwen_component* component,
    openjiuwen_json_view input,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_component_process_stream_input(
    const openjiuwen_component* component,
    openjiuwen_json_view input,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_component_get_stream_filter(
    const openjiuwen_component* component,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_component_notify_cancel(
    const openjiuwen_component* component,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_component_notify_timeout(
    const openjiuwen_component* component,
    int64_t timeout_ms,
    openjiuwen_error* error);
OPENJIUWEN_API void openjiuwen_component_free(openjiuwen_component* component);

/* ---- Component / workflow registry ---- */
/* openjiuwen-core stubs ResourceMgr workflow registration ("engine retained in
 * java per R-2/R-3") and has no component type, so these two registries live in
 * the C ABI layer. Agents still resolve through ResourceMgr. */

OPENJIUWEN_API openjiuwen_status openjiuwen_resource_register_component(
    const openjiuwen_component* component,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_unregister_component(
    openjiuwen_string_view id,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_list_components(
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
/* `config` is the builder JSON (as returned by openjiuwen_workflow_config). */
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_register_workflow(
    openjiuwen_string_view workflow_id,
    openjiuwen_json_view config,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_unregister_workflow(
    openjiuwen_string_view workflow_id,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_resource_list_workflows(
    openjiuwen_owned_json* output,
    openjiuwen_error* error);

/* ---- Prompt hook lifecycle ---- */

OPENJIUWEN_API openjiuwen_status openjiuwen_prompt_hook_register(
    const openjiuwen_react_agent* agent,
    const openjiuwen_prompt_hook_callbacks* callbacks,
    openjiuwen_prompt_hook** output,
    openjiuwen_error* error);
/* 0 disables the hook without freeing it; the hook then stops being consulted. */
OPENJIUWEN_API openjiuwen_status openjiuwen_prompt_hook_set_enabled(
    const openjiuwen_prompt_hook* hook,
    int32_t enabled,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_prompt_hook_info(
    const openjiuwen_prompt_hook* hook,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API void openjiuwen_prompt_hook_free(openjiuwen_prompt_hook* hook);

/* ---- Workflow execution ---- */
/* Node contract: {"id":..., "type":"input"|"output"|"component"|"agent"|
 * "workflow"|"passthrough", "ref":..., "config":{...}}. Edges come from
 * openjiuwen_workflow_add_connect / _add_condition_connect; a conditional edge
 * fires when the source node's output selects that branch via "_branch"/"branch".
 * Sub-workflow nesting is bounded by workflow_max_nesting_depth. */

OPENJIUWEN_API openjiuwen_status openjiuwen_workflow_add_start_node(
    openjiuwen_workflow* workflow,
    openjiuwen_string_view node_id,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_workflow_run(
    const openjiuwen_workflow* workflow,
    const openjiuwen_runtime* runtime,
    openjiuwen_json_view input,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_workflow_run_stream(
    const openjiuwen_workflow* workflow,
    const openjiuwen_runtime* runtime,
    openjiuwen_json_view input,
    const openjiuwen_workflow_run_callbacks* callbacks,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);

/* ---- A2A server (SoftBus + HTTP A2A 方案一, 线 B) ----
 *
 * Threading: all four functions run on the calling thread; internally the
 * serve task lives on a process-shared tokio runtime. `stop`/`free` BLOCK the
 * caller until the serve task exits (graceful shutdown drains in-flight
 * requests). None of these may be called from a tokio runtime worker thread
 * (e.g. inside a tool invoke callback) — the internal block_on panics there.
 *
 * Lifecycle: new -> start -> stop -> free. `free` on a running server stops it
 * implicitly. `stop` is idempotent (never-started / already-stopped is a
 * no-op success); `start` on a running server fails with
 * OPENJIUWEN_STATUS_INVALID_ARGUMENT. The handle is owned by the caller and
 * must be freed exactly once with `openjiuwen_a2a_server_free`.
 *
 * `card_json` fields (see core build_card_from_json): "name", "description",
 * "version", "skills", "capabilities", and the service address as either
 * "endpoint" (full JSON-RPC URL, e.g. "http://<ip>:<port>/a2a/jsonrpc/") or a
 * "supportedInterfaces" array of {"url","protocolBinding"}. Once started the
 * server answers POST <bind_address>/a2a/jsonrpc/ and serves the card at
 * GET <bind_address>/.well-known/agent-card.json.
 *
 * Note: `start` is non-blocking — a bind failure (e.g. port in use) happens
 * inside the serve task and is reported by `stop`, not `start`. */
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_server_new(
    openjiuwen_string_view bind_address,
    openjiuwen_json_view card_json,
    openjiuwen_a2a_server** output,
    openjiuwen_error* error);
/* `agent_id` selects the local core agent that executes inbound A2A requests;
 * it is resolved per request, so the agent may be registered after `start`. */
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_server_start(
    openjiuwen_a2a_server* server,
    openjiuwen_string_view agent_id,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_server_stop(
    openjiuwen_a2a_server* server,
    openjiuwen_error* error);
OPENJIUWEN_API void openjiuwen_a2a_server_free(openjiuwen_a2a_server* server);

/* ---- A2A client (线 B) ----
 *
 * The opaque client handle is a CONFIG CARRIER: `new` parses + validates +
 * stores the attach config without touching the network or any registry;
 * `attach` runs the core attach flow (fetch card -> build client -> register)
 * with the stored config. The remote-agent lifecycle itself (device-id
 * dedup/update, registration) lives inside the core attach entry, keyed by
 * `device_id` / `agent_id` — NOT by this handle.
 *
 * Lifecycle: new -> attach (repeatable) -> [detach] -> free.
 * `free` releases the handle only and NEVER detaches: an attached remote
 * agent outlives the handle and keeps working; to remove it call
 * `openjiuwen_a2a_client_detach(agent_id)` (typically on SoftBus
 * onNodeOffline). Freeing a handle without detaching is a valid choice when
 * the remote agent should stay registered. `attach`/`detach`/`discover_card`
 * BLOCK the caller until the core call returns; the same
 * no-runtime-worker-thread rule as the server surface applies.
 *
 * `new` `config` JSON (RemoteA2aAttachConfig):
 *   {"endpoint": "http://<ip>:<port>",            // required, non-blank
 *    "card_path": "/.well-known/agent-card.json", // optional, this is the default
 *    "device_id": "...",                          // optional SoftBus id, dedup/update key
 *    "agent_id": "...",                           // optional; default: card name, then device_id
 *    "auth_headers": {"Authorization": "Bearer ..."},  // optional
 *    "verify_ssl": true,                          // optional, default true
 *    "ssl_cert": "/path/to/ca.pem",               // optional
 *    "fetch_timeout_secs": 30}                    // optional
 * On attach success `output` receives {"agent_id": "..."} (free with
 * openjiuwen_owned_json_free). A repeated attach with the same `device_id`
 * updates the existing registration in place — re-attaching from one handle
 * is the update path.
 *
 * READY/ERROR are reported synchronously through the attach return value (card
 * fetched + registered == READY); there are no status callbacks in this
 * minimal version. OFFLINE handling is driven by the SA: on SoftBus
 * onNodeOffline, call detach (NOT_FOUND if the agent is not registered), which
 * unregisters the remote agent from the core registry. */
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_client_new(
    openjiuwen_json_view config,
    openjiuwen_a2a_client** output,
    openjiuwen_error* error);
/* Runs the core attach flow with the handle's stored config. The handle stays
 * usable afterwards (repeat calls are the device_id update path). */
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_client_attach(
    openjiuwen_a2a_client* client,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_client_detach(
    openjiuwen_string_view agent_id,
    openjiuwen_error* error);
/* Fetch a remote agent card from the well-known URI without registering
 * anything. `output` receives the card JSON (free with
 * openjiuwen_owned_json_free). TLS verification is on with the core defaults;
 * per-agent TLS/auth belongs to the attach config. */
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_client_discover_card(
    openjiuwen_string_view endpoint,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
/* Releases the handle ONLY — never detaches. An attached remote agent
 * outlives the handle; call openjiuwen_a2a_client_detach to remove it. */
OPENJIUWEN_API void openjiuwen_a2a_client_free(openjiuwen_a2a_client* client);

/* ---- A2A remote ability exposure (方案一线 C) ----
 *
 * Threading: both functions BLOCK the calling thread until the core call
 * returns; the same no-runtime-worker-thread rule as the A2A server/client
 * surface applies (the internal block_on panics on a tokio worker thread).
 *
 * `local_agent_id` must name an agent already registered in the core duplex
 * registry — i.e. created via `openjiuwen_duplex_agent_new` and not yet freed.
 * `remote_agent_id` must name an already-attached remote agent (see
 * `openjiuwen_a2a_client_attach`).
 *
 * `openjiuwen_a2a_expose_ability` registers the remote agent's card on the
 * local agent's ability manager so the local planner can see and select the
 * remote capability; it is idempotent (a repeated expose refreshes the card).
 * `openjiuwen_a2a_remove_ability` removes a previously exposed card; an
 * unknown (local, remote) pair fails with OPENJIUWEN_STATUS_NOT_FOUND.
 * Detaching the remote agent cascades the removal automatically. */
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_expose_ability(
    openjiuwen_string_view local_agent_id,
    openjiuwen_string_view remote_agent_id,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_remove_ability(
    openjiuwen_string_view local_agent_id,
    openjiuwen_string_view remote_agent_id,
    openjiuwen_error* error);

/* react variants (方案六 §3/§4-c): same contract as the two entries above,
 * but the mount target is the react agent registry (agents created via
 * openjiuwen_react_agent_new). Mounting is fire-and-forget with the
 * per-agent execution lock: it completes immediately between tasks and
 * queues behind a running task. Detachment removal is NOT automatic — the
 * host must call openjiuwen_a2a_remove_react_ability in its detach/offline
 * orchestration. */
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_expose_react_ability(
    openjiuwen_string_view local_agent_id,
    openjiuwen_string_view remote_agent_id,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_remove_react_ability(
    openjiuwen_string_view local_agent_id,
    openjiuwen_string_view remote_agent_id,
    openjiuwen_error* error);

/* ---- A2A remote message (direct invoke / streaming invoke) ----
 *
 * Direct invocation of an attached remote agent, bypassing any local-agent
 * planner. `agent_id` must name an already-attached remote agent (see
 * openjiuwen_a2a_client_attach); an unknown id fails with
 * OPENJIUWEN_STATUS_NOT_FOUND.
 *
 * `inputs` must be a JSON object (the A2A message key/value shape);
 * `openjiuwen_a2a_remote_invoke` blocks the calling thread until the remote
 * call returns (same no-runtime-worker-thread rule as the rest of the A2A
 * surface) and writes the merged result object to `output` (free with
 * openjiuwen_owned_json_free). `timeout_seconds <= 0` selects the core
 * client default.
 *
 * `openjiuwen_a2a_remote_invoke_streaming` spawns the streaming task and
 * returns immediately with a stream handle. The handle is the SAME type as
 * `openjiuwen_react_agent_stream`'s: poll events with
 * `openjiuwen_agent_stream_poll`, cancel with
 * `openjiuwen_agent_stream_cancel`, free with `openjiuwen_agent_stream_free`.
 * Event contract: CHUNK events carry the host-transformed A2A event payloads;
 * the terminal event is COMPLETED (with the merged result object) or ERROR. */
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_remote_invoke(
    openjiuwen_string_view agent_id,
    openjiuwen_json_view inputs,
    double timeout_seconds,
    openjiuwen_owned_json* output,
    openjiuwen_error* error);
OPENJIUWEN_API openjiuwen_status openjiuwen_a2a_remote_invoke_streaming(
    openjiuwen_string_view agent_id,
    openjiuwen_json_view inputs,
    openjiuwen_agent_stream** output,
    openjiuwen_error* error);

#ifdef __cplusplus
}
#endif

#endif
