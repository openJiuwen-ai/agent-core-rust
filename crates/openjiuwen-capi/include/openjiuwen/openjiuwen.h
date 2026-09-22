#ifndef OPENJIUWEN_OPENJIUWEN_H
#define OPENJIUWEN_OPENJIUWEN_H

#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32)
#  if defined(OPENJIUWEN_CAPI_BUILD)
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
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_stream(
    openjiuwen_react_agent* agent,
    openjiuwen_json_view inputs,
    const openjiuwen_invoke_options* options,
    openjiuwen_agent_stream** output,
    openjiuwen_error* error);
OPENJIUWEN_API void openjiuwen_react_agent_free(openjiuwen_react_agent* agent);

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

/* WorkflowConfig/WorkflowSpec builder. Rust workflow execution is not exposed. */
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
/* Passing NULL unregisters the current flusher. */
OPENJIUWEN_API openjiuwen_status openjiuwen_trace_register_sidecar_flusher(
    const openjiuwen_trace_callbacks* callbacks,
    openjiuwen_error* error);

#ifdef __cplusplus
}
#endif

#endif
