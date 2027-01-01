# openjiuwen_core::agents

[Module overview](../agents.README.md)

Facade: `crates/core/src/agents.rs`. Shared contracts, ReAct, and Controller Agent implementations live in the private `agent_base/`, `react_agent/`, and `controller_agent/` directories. External Rust applications use `openjiuwen_core::agents`.

## Core types

| API | Purpose |
| --- | --- |
| `BaseAgent` | Contract for invocation, streaming, abilities, prompts and callbacks. Implementations include [DuplexReActAgent](../duplexagent/duplexagent.md) |
| `AgentFactory` | Thread-safe factory for `ResourceMgr::add_agent`. Calling it without arguments returns a `Box<dyn BaseAgent>` |
| `ReActConfig` | Model, prompt, context, and iteration configuration; always exported |
| `ReActAgent` | Built-in ReAct Agent; requires `react_agent` |
| `ReactTaskExecutor` | Adapts ReAct calls to the Controller `TaskExecutor`; requires both `react_agent` and `controller` |
| `AgentCard` | Agent id, name, description, and input/output declarations |
| `AbilityManager` / `BaseAbilityManager` / `Ability` | Register, resolve, and execute Tool or Agent abilities |
| `AgentResult`, `Artifact`, `Part` | Agent results and multimodal or structured content |
| `ControllerAgent` | Wrap Controller task execution as an Agent; requires `controller_agent` |
| `AgentCallback` / `AgentCallbackManager` | Manage callbacks and lifecycle events |
| `PromptMode`, `PromptSection`, `SystemPromptBuilder` | Compose a system prompt |
| `InterruptRequest`, `ToolCallInterruptRequest`, and related types | Represent Tool or Agent interruption requests |

## Grouped facades

- `agents::rail`: `AgentRail`, callback context/events, `RailExecutor`, `RailOutcome`, retry and force-finish requests.
- `agents::skills`: `Skill`, `SkillManager`, `SkillUtil`, and `GitHubTree`; always exported.
- `agents::runtime`: resumable ReAct runtime, Tool decisions, interaction requests, execution snapshots, session storage, budget types, and the context compression chain; requires `react_agent`.
- `agents::agent_registry`: process-local ReAct / Controller Agent registries; entries require `react_agent` / `controller_agent` respectively. See [registry APIs](agent_registry.md).

`ReActAgent` preserves the order of tool calls within a batch in both invoke and stream mode. When `BeforeToolCall` changes a name or arguments, the agent checks the original call at its batch position and updates that history entry while preserving the ID. Reused IDs do not cause one call to overwrite another. If the model provider requires unique IDs, callers must still supply them.

`MemoryRail` requires `memory-external`; `ReActAgentMemoryRail` requires `memory-longterm`. These types are absent when their features are disabled.

```rust
use openjiuwen_core::agents::{AgentCard, ReActConfig};
use openjiuwen_core::agents::rail::AgentRail;

fn describe(card: &AgentCard, _config: &ReActConfig) {
    println!("agent={:?}", card);
}

fn install_rail<T: AgentRail + 'static>(_rail: T) {}
```

## ReActConfig

`ReActConfig::new()` and `Default::default()` use the same defaults: `model_provider="openai"`, `max_iterations=5`, and `prompt_mode="full"`. Model name, credentials, endpoint, and prompt template name are empty; template and processor lists are empty; optional settings are `None`; context settings use `ContextEngineConfig::default()`. Configure a valid model connection and request before invoking a model.

Fields have serde defaults, allowing partial JSON configurations. `ReActAgentConfig` remains a type alias marked `#[deprecated]`; the Rust type rename does not change JSON keys. Use `ReActConfig` in new code. The Java/JNI `ReActAgentConfig` class name follows the Java binding.

`ReActAgent::with_config` leaves the prompt builder empty until you call `configure`. By default, changes to the top-level `model_provider`, `api_key` or `api_base` reset the model. When execution options are enabled, a change to `model_client_config` or `model_config_obj` also invalidates an automatically created model. A model injected through `set_llm(Some(model))` is affected only by the three top-level fields. Use `set_llm(None)` to return to automatic model creation.

The default path executes tools serially and keeps the existing `ReActConfig` fields and JSON representation. Both single and batch calls on `BaseAbilityManager` encode string results as JSON text. A regular result with an `error` field triggers `OnToolException`. Other results, including shortcuts, trigger `AfterToolCall`. Only one of these callbacks runs. Use `allow_global_tools(false)` to disable process-wide tool lookup and `inject_host_tool_call_id(false)` to disable internal call ID injection.

### Optional execution policy

Hosts can enable detailed outcomes and callbacks independently of the agent configuration. This example requires the `react_agent` feature.

```rust
use openjiuwen_core::agents::{AgentCard, IterationLimitAction, ReActAgent, ReActExecutionOptions};

let mut agent = ReActAgent::new(AgentCard::new("demo", "demo", ""));
let mut options = ReActExecutionOptions::default();
options.parallel_tool_calls = true;
options.on_max_iterations = IterationLimitAction::ReturnObservations;
agent.configure_execution(Some(options));
```

Call `configure_execution(None)` to restore default dispatch. In `Some(options)`, parallelism is off by default. When enabled, [tool card](../tools/tool.md) policies determine the groups. Each call gets its own `extra` snapshot and results merge in call order. `IterationLimitAction::Error` returns an iteration limit error by default. `ReturnObservations` includes the current turn’s tool messages. `FinalAnswer` makes one additional model request without tools.

`AbilityManager::execute` still returns `ToolExecutionEntry` with only `result` and `tool_message`. The new `execute_detailed` method returns `ToolExecutionOutcome` with `execution_error` and `dispatched`. Existing implementations inherit a default that treats returned entries as successful, dispatched business results. In detailed mode, a business payload containing `error` does not trigger the exception callback. For a remote call at stage `dispatch_unknown`, `dispatched=true` indicates an attempt only.

When the base or P2P manager runs local tools through `execute`, string results keep their JSON quotes in `tool_message.content`. Agent replies in mixed P2P batches remain unchanged. The original single-call A2A entry points wrap remote invocation failures as `AgentToolExecutionError`. Use `execute_detailed` to distinguish cancellation, pre-dispatch failures and unknown outcomes.

For detailed P2P dispatch, the runtime determines the dispatch state at send time. It rejects empty or unregistered recipients locally with `dispatched=false`. If the outcome is unknown after handoff to the message bus, the stage is `dispatch_unknown`. Verify the remote result before taking further action.

For parallel calls the base manager checks both the local declaration and the actual tool card, including instances from the global registry. Calls run serially if either card requires exclusive access, the resource keys conflict or the registry is temporarily unreadable. Aliases resolved by a pre-call hook may prepare in parallel. The scheduler checks the final target again after a redirect.

Changes to `tool_msg` and its metadata in `OnToolException` reach `AfterToolCall` and the next model request. The original call determines the ID. ReAct retries only the failed tool when an exception hook calls `request_retry` and no later hook consumes the request. The limit is 100 retries. Each attempt starts with `BeforeToolCall` and the tool has one final cleanup. Rejection, cancellation, forced completion, an unknown dispatch outcome, and conversion or notification failure after completion prevent retries. A result conversion failure skips the exception hook, runs cleanup and returns the error. Check that an action can safely be repeated before requesting a retry.

In a `tool_result` frame, `payload.tool_result` is a JSON string. A normal return preserves the original data, including business failures. For an execution exception, Core emits the final failure frame after `AfterToolCall` and uses the final `tool_msg.content` for `error`. Removing an existing exception message causes the call to fail to prevent exposing the original exception. Intermediate failures during retries carry a fixed error description. Redacting the exception message leaves arguments and normal return values unchanged.

`react_loop_invoke`, `react_loop_stream` and their `_with_context` variants own the turn context locally. `InvocationContext::get` only looks up host extensions. These entry points skip shared handles and context mutation tracking even with `configure_execution(Some(...))`. Use a shared-session entry point when a hook needs to read or edit the model context for the turn.

`react_loop_invoke_shared_session` and `react_loop_stream_shared_session` borrow `&Session`. Rails can use `ctx.invocation.get::<tokio::sync::Mutex<ModelContext>>(SHARED_MODEL_CONTEXT_KEY)` with the key exported by `agents::rail`. Message updates in `BeforeModelCall` affect the current request. Release the lock before invoking other callbacks. See [Python ReActAgent](../../py/single_agent.README.md).

When a hook edits the input and the shared context, the merge preserves the number of identical additions and excludes history trimmed by the context window. For shared-session calls without an explicit business conversation ID, `InvokeInputs.conversation_id` is absent. Read the storage ID from the session.

**Rail extensions and error details**

`agents::rail` exports `SHARED_MODEL_CONTEXT_KEY`. `InvocationContext::get` gives priority to a host extension matching both the key and the requested type. Core stores the cancellation token and turn context separately, preserving host extensions with the same keys. Cloning `InvocationContext` copies only a weak reference to the turn context, which may expire after the call.

`agents` exports the other constants in the table. Check whether you are reading callback `extra` or error `details()` when looking up tool state. Before each retry, Core clears the two tool state keys from the previous attempt.

| Location | Constants | Meaning |
| --- | --- | --- |
| `ctx.invocation` | `SHARED_MODEL_CONTEXT_KEY` | Model context available through the shared-session entry points |
| `ctx.extra` | `EXTRA_TOOL_STAGE_KEY`, `EXTRA_TOOL_DISPATCHED_KEY` | Callback entries `openjiuwen.tool_stage` and `openjiuwen.tool_dispatched` |
| `BaseError::details()` | `TOOL_STAGE_KEY`, `TOOL_DISPATCHED_KEY` | Optional error fields `tool_stage` and `dispatched` |
| Tool stage | `TOOL_STAGE_INPUT_CONVERSION`, `TOOL_STAGE_VALIDATION`, `TOOL_STAGE_NOT_FOUND`, `TOOL_STAGE_RESULT_CONVERSION`, `TOOL_STAGE_CANCELLED` | Input conversion, validation, lookup failure, result conversion and cancellation. Other stages such as `dispatch_unknown` can occur |
| Rail error classification | `RAIL_ERROR_KIND_KEY`, `RAIL_ERROR_KIND_ABORT`, `RAIL_ERROR_KIND_CANCELLED` | The `rail_error_kind` detail can indicate explicit rejection or cancellation. Use `agents::is_cancelled_error` to detect cancellation across sources |

## Session context and cancellation

`ReActAgent::session_context_mut(&mut self, session_id)` borrows the loaded context by storage ID or returns `None`. After editing, call `save_session_context(&session).await`. Persistence errors return `BaseError`. The method `clear_session_context(session_id)` removes only the local copy. For shared sessions, callback inputs and prompt templates use the explicit business ID. Tool redirects recheck exclusivity and resource constraints against the final target. Independent resources may proceed early. Redirects to a busy resource wait for its current user to finish.

If `BeforeInvoke` rejects a request or is cancelled, all entry points return the error without firing `AfterInvoke` or saving the rejected input.

On model failure, `react_loop_invoke`, `react_loop_stream` and their `_with_context` variants call `AfterInvoke` once with the inputs present at the point of failure. A tool hook or dispatch failure that exits the loop returns directly by default. Both kinds of ordinary failure preserve completed tool rounds without saving the failed turn. If both the model and `AfterInvoke` fail, the original entry points return the `AfterInvoke` error.

After admission, `react_loop_invoke_shared_session` and `react_loop_stream_shared_session` save the cleaned interrupted history on model or tool failure and pass the invocation inputs and exception to `AfterInvoke`. The original entry points also perform this cleanup for cancellation after admission and for tool failures with `retain_tool_facts_on_abort=true`. An error during this interruption cleanup preserves the original failure.

| Scenario | Original entry points | Shared-session entry points |
| --- | --- | --- |
| A model or tool hook requests a forced stop | Keep the last complete checkpoint | Save the input and completed tool calls with their results, dropping incomplete calls |
| A serial `BeforeToolCall` requests a forced stop | Skip the current tool and all subsequent pre-call hooks, even if a nested event changes `ctx.event` | Same as the original entry points |
| A serial tool requests a stop in its final hook | By default the next `BeforeToolCall` notification can still fire without dispatching the tool | Stop further hooks and dispatch for queued tools |
| Recording a model reply | Keep content, tool calls and reasoning | Also retain `name` and `metadata` supplied by the model |
| Automatic checkpoint save fails | Warnings for answers and completed tool rounds include the stage (`answer` or `tool round`), session ID and error message | Warnings include only the error code. Both paths preserve the call result |

By default, the original entry points recognize cancellation only through the token. Custom model or callback errors containing `tool_stage=cancelled` or `rail_error_kind=cancelled` follow normal error handling. Shared-session calls and calls with `configure_execution(Some(...))` also recognize cancellation markers through `agents::is_cancelled_error`. Ordinary model termination still triggers exception hooks and streaming error frames.

Before dispatch, a host can obtain `InvocationContext::cancellation_token()`. Calling `cancel()` interrupts model or tool waits and runs invocation cleanup. If `AfterInvoke` needs to wait asynchronously after cancellation, enable the Tokio time driver. Core waits up to one second. Cancellation during that hook suppresses `InvokeCompleted`. The time limit applies only to cancellation. Wait for completion and manage any external operations already dispatched.

Model cancellation bypasses `OnModelException`, retries and fallback replies. Cancellation or `request_force_finish` stops queued calls in the tool group. Registering an unused exclusive tool does not block independent tools.

`react_loop_stream` emits model answers before `AfterInvoke` and does not synthesize an extra answer on a forced stop. `react_loop_stream_shared_session` emits the final frame after `AfterInvoke` and `InvokeCompleted` succeed. Incomplete tool groups are discarded on interruption by default. Set `retain_tool_facts_on_abort=true` to keep calls and processed results. If callback processing was interrupted, only a note is recorded. The host must reconcile unanswered calls.

## ReactTaskExecutor

Requires both `react_agent` and `controller`. Standalone ReActAgent calls do not need this adapter. Enabling only `react_agent` excludes it and does not enable the Controller runtime. Consumers using the adapter must explicitly add `controller` to their existing `react_agent` selection; the default `full` configuration already includes both.

The public path is `openjiuwen_core::agents::ReactTaskExecutor`. Its constructor is `new(card: AgentCard, react_config: ReActConfig, task_manager: Arc<AsyncTaskManager>) -> Self`; import `AsyncTaskManager` from `openjiuwen_core::controller`. It creates a ReAct Agent and a separate session for each task, then emits a completion or failure chunk. Pause and cancellation are currently unsupported. The old `controller::ReactTaskExecutor` path has been removed.

## Context compression chain (Compression Chain)

`agents::runtime::compression_chain` provides a pluggable pre-compaction chain: after the offloader and before the terminal `FullCompactProcessor`, it runs enabled layers in configuration order and compresses messages down to a target budget. It throttles before terminal compaction and does not replace `FullCompactProcessor`; it is compiled with `react_agent`.

**Chain disabled by default; fallback and retries enabled by default**: `CompressionChainConfig::default()` has `enabled = false`, so `CompressionChain::run` returns `Ok(None)` without constructing chain processors and the chain path leaves the existing pipeline unchanged. The `FullCompactProcessor` retries, fallback policy, and over-budget rejection are still applied by the context pipeline while the chain is off: `transient_retries=2`, `fallback=Bounded{max_summary_chars:8192,max_message_chars:4096}`, `skip_existing_summary=true`, and `reject_fallback_over_budget=true`; the overflow ladder (`overflow_ladder.enabled`) is off by default. To roll back to the previous behaviour, set `transient_retries=0`, `fallback=Legacy`, and `reject_fallback_over_budget=false`; hosts can override these values through `ReactRuntimeConfig::compression_chain`.

**Public types**:

| Type | Description |
| --- | --- |
| `CompressionChain` | Stateless executor. `run` executes enabled layers in configuration order; returns `Ok(None)` when disabled, and otherwise returns `Option<ChainOutcome>` while writing chain telemetry into `ExecutionSnapshot::compression["chain"]` |
| `CompressionChainConfig` | Whole-chain configuration. `enabled` is the master switch (default `false`); `layers` is the ordered layer list (defaults to Dialogue, CurrentRound, and RoundLevel, all disabled); `target_ratio` is the stop threshold ratio (default 0.7); `max_llm_calls_per_prepare` caps LLM-backed layers per prepare (default 1) |
| `CompressionLayerConfig` | One layer: `kind`, `enabled` (default `false`), optional `trigger_ratio`, `keep_recent`, and layer-specific `options` |
| `CompressionLayerKind` | `Dialogue`, `CurrentRound`, `RoundLevel`, `SessionMemory`, and `MicroCompact`; the first three execute, while the last two are parsed but reported as skipped |
| `RuleCompressionConfig` | Rule-compression switch; currently only the `enabled` field (default `false`) and not executed |
| `ChainStopReason` | Stop reason: `TargetReached`, `LlmBudgetExhausted`, or `LayersExhausted` |
| `ChainLayerOutcome` | Per-layer telemetry: executed/triggered/changed flags, token counts before and after, removed messages, elapsed time, skip or reject reason, failure flag, and first error |
| `ChainOutcome` | Whole-chain result: `changed`, per-layer `layers`, and `stop_reason` |
| `OverflowLadderConfig` | Context-overflow ladder: `enabled` (default `false`), `ratios` (default `[0.85, 0.65, 0.5]`), and `max_attempts` (default 3); when a summary call fails with context-window overflow, the input is shrunk by ratio and retried |

Remaining `CompressionChainConfig` fields and defaults: `rule_compression.enabled=false`, `overflow_ladder.enabled=false`, `transient_retries=2` (transient retries for the summary call; 0 disables), `retry_base_delay_ms=1000`, `fallback=Bounded{max_summary_chars:8192,max_message_chars:4096}`, and `reject_fallback_over_budget=true`. `skip_existing_summary=true` exists only on `FullCompactProcessorConfig`; the chain configuration has no such field.

```rust
use openjiuwen_core::agents::runtime::{CompressionChainConfig, CompressionLayerKind};

let mut config = CompressionChainConfig::default();
assert!(!config.enabled);
config.enabled = true;
// The default order is Dialogue → CurrentRound → RoundLevel, all disabled.
config.layers[0].enabled = true;
assert_eq!(config.layers[0].kind, CompressionLayerKind::Dialogue);
```

The same configuration can be deserialized from its serde shape (every field has a default), for example `{"enabled": true, "layers": [{"kind": "Dialogue", "enabled": true}]}`.

## Fallback policy and runtime settings

`FallbackPolicy` controls how a fallback summary is built when the LLM summary is unavailable:

- `Bounded { max_summary_chars, max_message_chars }`: the default (8192/4096). Skips messages already marked as summaries (`skip_existing_summary=true`) and truncates both per-message and total text;
- `Legacy`: the previous implementation, concatenating the last messages verbatim (byte-for-byte rollback);
- `Drop`: no fallback summary; keeps the original history.

`FullCompactProcessorConfig::reject_fallback_over_budget=true` rejects a fallback summary that is still over the window and keeps the original history.

New `ReactRuntimeConfig` fields: `state_message_tail` (default `false`, tail-anchored state message), `compression_chain` (default `enabled=false`), `max_tool_field_chars` (default 8192; 0 disables), `max_feedback_retries` (default 2), and `max_repair_retries` (default 2).

`ToolOutcome::Failure` gains `message: Option<String>` (default `None`) for tool-failure diagnostics; `ReactPosition` gains `feedback_retries` and `repair_retries` (missing values in older snapshots default to 0).

## Budget counter EstimateTokenCounter

`agents::runtime::budget::EstimateTokenCounter` implements `context::TokenCounter` and estimates tokens as `max(len/3, 1)`, sharing the crate's single ÷3 formula definition point. Its measurement scope matches `ByteTokenCounter` (full JSON serialization of messages and tool schemas); only the divisor changes from 1 to 3. `ReactRuntimeConfig::default()` and `ContextEngine` use it by default. The estimate is for window budgeting only and must not be treated as provider-billed usage.

## Lifecycle

Agents are commonly held by `runner::ResourceMgr` and created through a factory. Keep an `AgentCard` identity stable after registration. Async callbacks must meet the trait's `Send + Sync` bounds. Use `InvocationContext` for data within one invocation, and Session or runtime state providers for data shared across turns.

Historical paths such as `openjiuwen_core::single_agent::*` and `foundation` are not current external facades. `agent_base`, `react_agent`, `controller_agent`, and `skills` are also private root modules; use the `agents` paths listed above.

## Related references

- [rail](rail.README.md): Lifecycle callbacks
- [agent_registry](agent_registry.md): Process-local Agent registration and removal
