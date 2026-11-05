#ifndef OPENJIUWEN_MATCHER_H
#define OPENJIUWEN_MATCHER_H
#include "openjiuwen.h"
#ifdef __cplusplus
extern "C" {
#endif
typedef struct openjiuwen_matcher_registry openjiuwen_matcher_registry;
/* Callback input/output JSON is documented in Matcher-C-API.md. Callbacks may
 * run concurrently on Rust worker threads; they must not throw across C ABI.
 * Allocate output with openjiuwen_owned_json_clone. Views expire on return.
 * userdata transfers only on successful register. destroy runs once after
 * removal/replacement/free AND the final in-flight snapshot releases it.
 * match_query/build_tool_calls required; build_assistant_message optional. */
typedef struct openjiuwen_task_matcher_callbacks {
    uint32_t struct_size;
    void* userdata;
    openjiuwen_tool_invoke_fn match_query;
    openjiuwen_tool_invoke_fn build_tool_calls;
    openjiuwen_tool_invoke_fn build_assistant_message;
    openjiuwen_userdata_destroy_fn destroy;
} openjiuwen_task_matcher_callbacks;
/* Matcher functions require capi duplex_agent. Free is not concurrent-safe
 * with API calls on the same handle. Other operations use registry snapshots.
 * run blocks a Host worker; it does not execute tools or invoke an LLM.
 * Smaller priority wins, equal priority preserves registration order.
 * Running blocking callbacks cannot be forcibly cancelled. */
OPENJIUWEN_API openjiuwen_status openjiuwen_matcher_registry_new(openjiuwen_matcher_registry**, openjiuwen_error*);
OPENJIUWEN_API openjiuwen_status openjiuwen_matcher_registry_register(openjiuwen_matcher_registry*, openjiuwen_string_view id, int32_t priority, const openjiuwen_task_matcher_callbacks*, openjiuwen_error*);
OPENJIUWEN_API openjiuwen_status openjiuwen_matcher_registry_remove(openjiuwen_matcher_registry*, openjiuwen_string_view id, openjiuwen_error*);
OPENJIUWEN_API openjiuwen_status openjiuwen_matcher_registry_clear(openjiuwen_matcher_registry*, openjiuwen_error*);
OPENJIUWEN_API openjiuwen_status openjiuwen_matcher_registry_list(const openjiuwen_matcher_registry*, openjiuwen_owned_json*, openjiuwen_error*);
OPENJIUWEN_API void openjiuwen_matcher_registry_free(openjiuwen_matcher_registry*);
OPENJIUWEN_API openjiuwen_status openjiuwen_matcher_run_with_priority_wait(const openjiuwen_matcher_registry*, openjiuwen_string_view query, openjiuwen_json_view context, openjiuwen_owned_json*, openjiuwen_error*);
OPENJIUWEN_API openjiuwen_status openjiuwen_matcher_build_tool_calls(const openjiuwen_matcher_registry*, openjiuwen_json_view result, openjiuwen_json_view context, openjiuwen_json_view task, openjiuwen_owned_json*, openjiuwen_error*);
OPENJIUWEN_API openjiuwen_status openjiuwen_matcher_build_assistant_message(const openjiuwen_matcher_registry*, openjiuwen_json_view result, openjiuwen_json_view tool_calls, openjiuwen_owned_json*, openjiuwen_error*);
/* ReAct functions require capi react_agent. Request messages are text-only
 * user/assistant few-shot pairs, injected after system messages on EVERY model
 * call of this invocation, never persisted. Existing stream poll/cancel/free
 * APIs apply. Invocations retain the existing session/history behavior. */
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_invoke_with_context(openjiuwen_react_agent*, openjiuwen_json_view inputs, const openjiuwen_invoke_options*, openjiuwen_json_view messages, openjiuwen_owned_json*, openjiuwen_error*);
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_stream_with_context(openjiuwen_react_agent*, openjiuwen_json_view inputs, const openjiuwen_invoke_options*, openjiuwen_json_view messages, openjiuwen_agent_stream**, openjiuwen_error*);
/* No tool execution or model call. turn={request_id,messages:[user,
 * assistant(tool_calls),tool...,assistant]}; exact call-id pairing required.
 * Same retained request/content => committed:false; conflicting content fails.
 * Host must authorize/deduplicate device operations BEFORE executing them.
 * Persistence uses the Agent's existing checkpointer; no new store installed. */
OPENJIUWEN_API openjiuwen_status openjiuwen_react_agent_commit_external_turn(openjiuwen_react_agent*, openjiuwen_string_view session_id, openjiuwen_json_view turn, openjiuwen_owned_json*, openjiuwen_error*);
#ifdef __cplusplus
}
#endif
#endif
