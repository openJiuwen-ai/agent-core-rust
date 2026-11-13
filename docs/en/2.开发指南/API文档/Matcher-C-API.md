# Matcher C API and C++ Host

The binding reuses Core TaskMatcher, MatcherRegistry and MatcherRunner. The Host composes three paths: a miss invokes ordinary ReAct; a direct match executes existing Host tools and commits the completed turn; a context match injects request-local few-shot and invokes ReAct. No speculative LLM or new execution framework is started.

## Build and API

Run at the repository root in Bash with the Rust toolchain:

```sh
cargo build --locked -p openjiuwen-capi --features duplex_agent,react_agent
```

Default full already includes both features. Matcher is gated by duplex_agent; request context and external-turn APIs by react_agent. L0 does not implicitly gain Duplex. No new third-party dependencies are required.

Headers: `openjiuwen/matcher.h`, `openjiuwen/Matcher.hpp`. Enable `JIUWEN_SHIM_MATCHER=ON` for CMake, or `SHIM_MATCHER=1` for the OHOS script, with duplex_agent enabled in capi (included by default full). The OHOS shim statically embeds capi and exports the C++ wrapper; C symbols stay hidden. Do not deploy a separate capi shared library.

| C API | Capability |
|---|---|
| openjiuwen_matcher_registry_new/register/remove/clear/list/free | Registry and callback ownership |
| openjiuwen_matcher_run_with_priority_wait | Native priority runner |
| openjiuwen_matcher_build_tool_calls | Winning matcher's tool-call callback |
| openjiuwen_matcher_build_assistant_message | Callback or native TaskMatcher default |
| openjiuwen_react_agent_invoke_with_context | Request-local few-shot, invoke |
| openjiuwen_react_agent_stream_with_context | Request-local few-shot, existing stream polling/cancellation/free |
| openjiuwen_react_agent_commit_external_turn | Save a completed Host tool turn, no execution/model call |

C++ `jiuwen::MatcherRegistry` has Register/Remove/Clear/List/RunWithPriorityWait/BuildToolCalls/BuildAssistantMessage/LastError and RAII ownership. `jiuwen::Agent` adds nonvirtual InvokeWithContext(request,filter,callback,messagesJson) and CommitExternalTurn(sessionId,turnJson); existing signatures and object layout remain compatible. Serialize wrapper calls from the Host.

## Callback wire

The callback table contains struct_size/userdata/match_query/build_tool_calls/build_assistant_message/destroy. match_query and build_tool_calls are required. The optional assistant callback defaults to the native TaskMatcher implementation. Registered id/priority provide the getters; smaller priority wins, with registration order for ties.

match_query input is `{query,context:{session_id,history_messages,history_queries,extra}}`. The run context requires session_id, optionally extra/history_messages. No Agent history is automatically read; explicitly supplied messages derive history_queries. Callback output uses MatchResult fields, e.g. `{"matched":true,"task_type":"tv_tool_direct","params":{"value":20}}`, or `{"matched":false}`. A match requires task_type/object params or a non-null preset_answer. Registered identity/priority and completion time are authoritative.

Run returns matched/matcher_id/priority/task_type/params/preset_answer/complete_time_ms for a hit, and matched=false for a miss. Hits also include registration_id, a stale-registration check (not a security token). Pass the result unchanged to build APIs; removal or replacement invalidates it.

build_tool_calls input is `{result,context,task}`; task requires task_id/session_id/task_type matching context/result. Output is an array such as `[{"id":"call-1","name":"set_volume","arguments":{"value":20}}]`. Object arguments normalize to Core's JSON-string arguments. Nonblank unique IDs, function type, nonblank names and object arguments are validated. No tool is executed.

build_assistant_message input is `{result,tool_calls}`. Its BaseMessage output must have assistant role and identical tool_calls. preset_answer is a preset answer, never evidence of device execution success.

## Host composition and context

task_type is a Host convention, not a new Core enum:

1. Miss: existing Agent Invoke/Stream.
2. tv_tool_direct: build calls/message, validate and authorize the entire batch, execute existing Host tools, derive the final reply from actual receipts, commit, return to frontend.
3. tv_react_context: take params.messages and call InvokeWithContext; matcher does not execute tools here. ReAct decides normal tool calls.

Reject unknown matched task types. Keep one tool execution entry to avoid duplicate dispatch through a task scheduler.

Few-shot supports text-only user/assistant pairs. System roles, unpaired roles and tool calls are rejected. Examples appear after system messages and before real history on every model step in this request. They never rewrite query or persist in history, and do not leak to later/other requests. Existing Prompt Hooks run afterward.

External commit input:

```json
{"request_id":"request-1","messages":[
  {"role":"user","content":"set volume 20"},
  {"role":"assistant","tool_calls":[{"id":"call-1","name":"set_volume","arguments":"{\"value\":20}"}]},
  {"role":"tool","tool_call_id":"call-1","name":"set_volume","content":"actual receipt"},
  {"role":"assistant","content":"reply derived from receipt"}
]}
```

Receipts must pair with each call in order. Result is `{committed:true}` for a new turn, false for the identical request/messages retained in history; conflicting content fails. Ordinary ReAct subsequently recovers from the same Agent/session ContextEngine/checkpointer. This version supports a completed direct tool turn, not same-turn ReAct continuation after external execution.

The Host must deduplicate/authorize BEFORE device execution; commit idempotency does not make tools idempotent. Save failure must not cause tool replay; persistence may have an uncertain outcome. History compression/deletion bounds deduplication. Existing checkpointer controls persistence; no new board storage is installed.

## Ownership, threading and errors

Callbacks use the existing tool callback ABI and allocate output with openjiuwen_owned_json_clone. Rust frees it; do not return malloc/new buffers. Input views expire on callback return. Callbacks/userdata must tolerate concurrent worker calls and must not throw across C ABI. Ownership transfers only after successful registration; failure leaves userdata with the Host. destroy runs once after removal/replacement/free and the last in-flight snapshot releases it.

The native Runner starts all matchers and waits by priority. Matchers must be read-only without device effects. Running blocking callbacks cannot be preempted; lower-priority callbacks can outlive Run. No timeout/forced cancellation API is added. Call synchronous APIs from Host workers, not reentrantly on a Tokio executor. Do not race registry free with API calls; other registration operations use snapshots.

Invalid inputs return INVALID_ARGUMENT/INVALID_JSON, missing/stale registrations NOT_FOUND, observed callback failures CALLBACK_ERROR (not a normal miss). Core external-turn validation/storage failures return INTERNAL_ERROR; committing on an active Agent returns agent is running rather than waiting in a callback. Free all errors/outputs with existing APIs.

## Validation boundary

Host tests cover priority, callback construction, stale replacement, ownership, completed external tool turns and subsequent history, per-model-step few-shot and next-turn isolation. The AgentManager example uses existing SendRequestTool/MockHome and a deterministic model substitute. This is local simulation, not hardware/model acceptance; OHOS ARM64 compile/link evidence is recorded separately.
