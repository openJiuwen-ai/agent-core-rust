# openjiuwen_core::duplexagent

[Module overview](../duplexagent.README.md) · [Java/JNI local inputs](../../jni/cokpit_device/cokpit_device_api.md) · [Java to Rust source map](../../../../../architecture/duplex-java-rust.csv) · [Java/JNI session API](../../jni/duplexagent/session_engine.md)

The public entry point is `crates/core/src/duplex_agent.rs`. Session code lives in `duplex_agent/duplex/` and protocol adapters live in `duplex_agent/protocol/`. The Rust counterparts of Java's `foundation` sources live in `common/`, `models/`, `context/`, `controller/` and `agent_base/`. Use the public Rust paths below when importing the types.

Under `duplex_agent/duplex/`, `agent/` assembles the agent, `voice/` provides audio ports and `host/` provides a queue for staging output by input ID. The shared Android host manages foreground selection, recovery after rejection and deferred playback order. Text and voice using the same agent and session ID share committed history.

## Entry points and dependencies

| Use case | Public API | Required features |
| --- | --- | --- |
| Create a local agent and read streamed text and terminal output | `DuplexReActAgent`, `react::ReactRuntimeConfig`, `DuplexStream`, `StreamFrame` | `duplex_core` |
| Submit one input and observe segments and seals | `turns::{DuplexTurnContext, DuplexTurnExecutor, SingleAgentTurnExecutor, InputObserver}` | `duplex_core` |
| Supply a model, tools, context and output | `DuplexReActAgent::for_sessions`, `SessionOutput`, `session::{SessionEngine, Definition, Bindings, Agent, Session}` | `duplex_core` |
| Evaluate audio and continue with tools | `voice::{AudioSegment, AudioSegmentStore, AudioFcPort, VoiceAgentTurnExecutor}` | `duplex_core`, plus `net-http` for the HTTP client |
| Call MCP tools and query tasks | `protocol::{McpCallAdapter, McpRoute, McpCatalog}` | `duplex_local` includes `duplex_core` and `tools-mcp` |
| Delegate to A2A agents, receive tasks and publish replies | `protocol::{RemoteAgent, RemoteCall, RemoteMessage, RemoteResult, A2aCallAdapter, A2aIngressAdapter, A2aRpcHandler}` | `duplex_core` with `a2a_remote`, or `duplex_agent` to include MCP |

Call `DuplexReActAgent::new(card, config).await` from Tokio. It returns an `Arc<DuplexReActAgent>` on success. Set `react.model_client_config` before passing the configuration to `ReactRuntimeConfig::new(react, prompt)`. Enable `models-openai` to use the built-in OpenAI client. Requests default to non-streaming. Use `with_streaming(true)` to enable streaming. Register each tool with `Runner` under the agent ID and call `add_tool_shared(card).await` to expose it on the next submission.

- `invoke_controller(inputs, &session)` collects one answer. Text requests require a nonblank `query`. Validation and startup errors use `Result`. A failed model request can also produce a `task_failed` terminal chunk.
- `stream_via_controller(inputs, &session, modes)` returns a `DuplexStream`. Read `next_frame().await` until it returns `None`. Handle `StreamFrame::Raw` text deltas and a terminal `StreamFrame::Chunk`. Text deltas require absent or empty modes or a list containing `Output`. Dropping the stream early cancels the input.
- Share the returned `Arc` between callers. `release_session(id).await` clears active input and history for the ID. Reusing it creates a new session. Call `stop().await` at shutdown. Use `session::Bindings` to supply custom model, tool and output implementations.

### Restoring history across instances

Call `ReactRuntimeConfig::with_session_checkpoint(true)` to enable local duplex checkpoints. The default is off. The first turn binds `Session::checkpointer()`. The in-memory default supports new instances in the same process. To restore history after a restart, enable `store-sqlite` and configure the same SQLite file at startup. Custom backends must preserve message metadata. A session with its checkpointer explicitly disabled cannot use this option.

- History is scoped by tenant, agent, device and session. Local tenant and device IDs are both `local`. Use distinct session IDs for different users. Ordinary ReAct history has its own key.
- Wait for the terminal result, call `stop().await`, then reopen with the same card ID, session ID and storage. Only one instance can write to a scope on the same store handle in a process. Stop the old writer before switching processes.
- Recovery includes committed text, voice, interruption markers and matched tool results. Committed rejections include the transcript and `<silent/>`. In-flight inference and tools are never restarted. A corrupt record fails session startup. A missing record starts a fresh conversation.
- To erase history, check the result of `try_release_session(id).await`. It reports blank IDs, ownership conflicts and deletion failures. The existing `release_session` logs errors. Clear a custom store before stopping the instance bound to it.

A local instance can call `DuplexReActAgent::with_history_store(store, texts)` before opening its first session. Supplying a `SharedCheckpointer` enables recovery for this instance and takes precedence over the default store. The call fails after startup or shutdown and for externally bound session ports. The thread-safe, nonblocking `texts` callback takes a scope and a user message. It can supply a late transcript when the model or matcher reads a window. `Ok(None)` and blank text keep the original. An error fails that window read. The projected text leaves the committed checkpoint unchanged.

## Calling through BaseAgent, Runner and A2A Server

`DuplexReActAgent` implements [`BaseAgent`](../agents/agent.md). `agent_factory()` returns an `agents::AgentFactory`. Each call to the factory yields a fresh `Box<dyn BaseAgent>` backed by the same `SessionEngine`. You can submit another input before the previous turn ends. The engine applies its existing preemption policy.

- **Registration and configuration**. Use `Arc::make_mut(&mut agent)` to configure `ability_manager_mut()`, `prompt_builder_mut()`, `register_callback` or `register_rail` before creating the factory. The factory captures a snapshot. Later changes to an individual handle stay local. Hosts can use `add_tool_shared` to make tools visible to all handles on the next turn. Local tool instances take precedence. Global lookup checks the agent tag. `configure` accepts `system_prompt`. Create a new agent to change the model, streaming mode or iteration limit. `get_config` omits model credentials.
- **Calls and sessions**. `invoke` and `stream` accept a string or an object with a nonempty `query`. Direct calls use the supplied session, then `conversation_id`, then a generated ID. [Runner](../runner/runner.md) creates a fresh session when none is supplied. Pass a session with the same ID to continue a conversation. Use distinct IDs across users and tenants.
- **Output and cancellation**. `invoke` returns `result_type` and `output` or an `Err` on execution failure. `stream` forwards `llm_output` and tool progress, then one `answer`, `cancelled` or `error` frame. After text deltas, `answer` omits the text. Tools must reserve model and terminal frame types for the agent. Dropping a stream cancels just its input. `release_session` clears one session. `stop` shuts down the engine for all handles.
- **Callbacks**. Standard calls fire invocation, model, tool and completion events. Rails can supply a model response or tool result. To unload a rail, first drop factories and handles sharing it. Call `unregister_rail_by_key` with its object address captured before registration. Draining errors and outstanding shared references prevent removal. Successful removal restores previous tools and prompt sections.
- **A2A**. With `a2a_server`, pass the registered ID to [`RustA2aExecutor::new`](../a2a/a2a.md). `contextId` selects history and `taskId` identifies the cancellation target. Use `A2aIngressAdapter` for delegations requiring `reply_to`, and retain `voice` and `turns` for voice and turn control.

This snippet takes an agent already initialized in Tokio for exclusive use by the example. It requires `openjiuwen-core` with `duplex_core`, a configured model provider and `serde_json`. It unregisters and stops the agent on exit. Long-running servers should perform cleanup after serving all requests.

```rust
use openjiuwen_core::{
    agents::AgentFactory,
    common::TagMatchStrategy,
    duplexagent::DuplexReActAgent,
    runner::{AgentRef, Runner},
    session::create_agent_session,
};
use serde_json::json;

async fn run_once(agent: &DuplexReActAgent) {
    let id = agent.card().id();
    let factory: AgentFactory = agent.agent_factory();
    let resources = Runner::resource_mgr();
    resources.write().await.add_agent(agent.card().clone(), factory, "local");
    let session = create_agent_session(Some("conversation-1"), Some(id));
    let result = Runner::run_agent(
        AgentRef::Id(id.to_owned()), json!({"query":"Hello"}), Some(session),
    ).await;
    if let Some(reply) = result.get_value() {
        println!("{reply}");
    } else {
        eprintln!("{:?}", result.get_error());
    }
    resources.write().await.remove_agent(
        id, &["local".to_owned()], TagMatchStrategy::All, false,
    ).expect("registered agent");
    agent.release_session("conversation-1").await;
    agent.stop().await;
}
```

## Continuous sessions and output endpoints

Create a long-lived instance with `DuplexReActAgent::for_sessions(definition, bindings)`. Call `refresh_capabilities` and `open_session(scope, context)`, then use `session.submit(input)` for each request. U2 can arrive while a tool from U1 is running. Use `reload_definition` to update the definition for future sessions and `stop_sessions("DRAIN")` to drain work. Controller invocation requires a locally constructed agent.

With `concurrentPolicy` enabled, a new short tool can cancel a queued long tool in another group under the B1 policy. If cancellation takes effect immediately, the engine checks the group's results in the same event. Eligible results enter the queue without waiting for output or persistence acknowledgements from other rounds. Running tools still hold their capacity until they confirm that they have stopped.

Use `SessionOutput::new(lookup)` to resolve an `Arc<Endpoint>` by scope, generation and `view.environment["inputId"]`. In a tool round `origin_id` identifies the batch. `Endpoint::new(observer)` delivers deltas, sealed segments and termination through `SessionObserver::on_segment`, `on_sealed` and `on_end`. Gaps and delivery errors reach `on_failure`. Replayed segments and seals are ignored. Missing endpoints return `CLOSED`.

The default `ReceiptBoundary::Commit` publishes `completed()` when the user round commits. Keep the endpoint for later tool output. `for_sessions_with_options(definition, bindings, ReceiptBoundary::AfterFollowUps, None)` waits for associated tools, output and writes. Local callers use this boundary to release bindings. Cancellation after commit yields `CANCELLED`. Closing while follow-ups are outstanding yields `FAILED`. DA requests use the delegation terminal result. Both boundaries deliver normal replies through `Output`.

## Session contract

1. Call `DuplexReActAgent::for_sessions` within a Tokio runtime. Use `SA` for local requests. A `DA` requires `Bindings.replies`. Provide a JSON object for configuration. Matcher names must exist in `bindings.matchers` and be unique across `pre` and `race`. Invalid definitions return a `PortError`.
2. `DuplexReActAgent::open_session` identifies a session by tenant, agent, device and session ID. Each ID must be nonblank and the agent must match the definition. Concurrent opens of one scope share the first load. Set the initial attribute `minRevision` to require a minimum history revision.
3. `Session::submit` takes a nonblank `input_id` and a positive remaining duration. Supply a nonblank `reply_to` only for `DA`. Reusing an input ID in the same generation returns the same receipt. Observe admission with `admitted()` and the input result with `completed()`. For `SA`, `COMMITTED` confirms that round. Tool follow-ups arrive through `Output`.
4. `Model::generate` emits sequential frames starting at 1 and finishes with `final_answer`. Executors report through the attempt's `BoundCall::report`. Cancellation releases capacity when the model or tool has stopped. On a save timeout, the loop calls `Context::lookup` for unconfirmed parts before retrying.
5. `Session::cancel` targets a request or call. `Session::release` closes one scope. `DuplexReActAgent::stop_sessions("DRAIN")` waits for pending work for up to 30 seconds by default. `"CANCEL"` requests immediate shutdown. Subsequent stops return the same receipt.

`SessionEngine::start_with_diagnostics` supplies an observer with the generation, a mailbox state or `TRACE`, and a JSON event. Observers run in mailbox order and should avoid blocking or reentering the session. Events may include the original conversation. The default `SessionEngine::start` does not collect them. `Handle::canceller` returns a cancellation function independent of stop confirmation. `ToolEffects` preserves the order of actions passed to `Tools::confirm`.

### Input edits and timeouts

`Hooks::before_invoke` runs once per accepted request. It can edit text and add or remove business attributes. Changes to the input ID, reply target, time budget or reserved attributes discard the entire edit. Hook failures and timeouts also restore the original request. The effective text supplies `query`. Removing a request attribute reveals the corresponding snapshot value. Matchers, the model and new history entries use the effective text. Tool follow-ups inherit attributes from the originating request. `after_invoke` observes the effective request and terminal receipt.

Configure the following options in `Definition.config_json`.

- `historyLoadTimeoutMs` bounds the initial history load for each session generation independently. It accepts positive integers and defaults to 2000 ms, replacing a fixed 30000 ms limit. Increase it explicitly for slow stores. A timeout fails the open operation. The caller can open a new generation.
- `passOnMatcherTimeout` defaults to an empty array. Each name must be unique, belong to `requiredMatchers` and be absent from `stopOnError`. Only a timeout of a listed matcher counts as a miss while the round still has time left. Explicit denial, callback errors and round expiry still block execution.

### Stage callbacks and archiving

- `Hooks::stage_hooks` and `Tools::stage_tools` can supply `StageHooks` and `StageTools`. The engine resolves each port instance once during assembly. Aliases of the same tool executor share a binding. The existing callbacks remain the default. A stage runs only once when a provider opts in.
- `HookContext` carries the scope, generation, liveness and stage payload. Metadata includes `rail.request.*` and editable keys explicitly allowed by `Hooks::metadata_keys`. Reserved keys fail assembly. Buffer side effects by projection ID until confirmation. Revocation discards only that projection. `release_group` clears temporary bindings when a tool group retires.
- `Context::archive_engine` can supply an `ArchiveEngine`. `prepare_archive` asynchronously processes an entire user or tool input and its answer outside the mailbox. Preserve the archive key, message order, identities and reserved metadata. Timeout, failure or invalid edits fall back to the entire original draft. Late results from expired rounds are discarded. A custom `publish_prepared` must synchronously preserve the history prefix and append the entire approved segment. Publication failure prevents dispatch of new tools.
- `Snapshot::with_segment` derives a new snapshot without publishing it. `Snapshot.history` and `View.history` now use `session::SnapshotRows` in place of `Arc<[Message]>`. Use `.into()` when constructing them. Cloning and appending share immutable history. Iteration and serialization avoid flattening it. The JSON representation remains an array.
- `Agent::reload_definition` rejects changes to the agent ID or switches between SA and DA. Duplicate input IDs within a generation reuse the original receipt. After completion the engine retains only the receipt until release. Positive input budgets round down to whole milliseconds with a minimum of 1 ms.

## Local example

Create an example project one level below the repository root. Use the following `Cargo.toml`, save the Rust code to `src/main.rs` and run `cargo run` in that project. This uses an in-memory context and a local model. It prints `OK` once.

```toml
[package]
name = "duplex-example"
version = "0.1.0"
edition = "2021"

[workspace]

[dependencies]
openjiuwen-core = { path = "../crates/core", default-features = false, features = ["duplex_core"] }
async-trait = "0.1"
tokio = { version = "1", features = ["macros", "rt"] }
```

```rust
use async_trait::async_trait;
use openjiuwen_core::duplexagent::DuplexReActAgent;
use openjiuwen_core::duplexagent::session::{
    Answer, Attributes, Bindings, Definition, Frame, FrameSink, Handle, Input,
Model, Output, PortResult, Receipt, RoundInput, Scope, View,
};
use std::{sync::Arc, time::Duration};

struct Local;

impl Model for Local {
    fn generate(&self, _: RoundInput, sink: FrameSink) -> Handle {
        Handle::spawn(move |cancel| async move {
            if !cancel.is_cancelled() {
                sink.accept(Frame {
                    seq: 1,
                    final_answer: Some(Answer {
                        text: "OK".into(),
                        ..Default::default()
                    }),
                    ..Default::default()
                });
            }
        })
    }
}

#[async_trait]
impl Output for Local {
    async fn send(&self, view: &View, _: u64, text: String) -> PortResult<Receipt> {
        println!("{text}");
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> PortResult<()> {
    let definition = Definition {
        agent_id: "demo".into(),
        role: "SA".into(),
        config_json: "{}".into(),
        pre: vec![],
        race: vec![],
    };
let agent = DuplexReActAgent::for_sessions(definition, Bindings::new(Arc::new(Local), Arc::new(Local)))?;
    let scope = Scope {
        tenant_id: "local".into(),
        agent_id: "demo".into(),
        device_id: "device".into(),
        session_id: "s1".into(),
    };
    let session = agent.open_session(scope, Attributes::new()).await?;
    let request = session.submit(Input {
        input_id: "q1".into(),
        text: "ping".into(),
        reply_to: None,
        remaining: Duration::from_secs(5),
        attributes: Attributes::new(),
    });
    let receipt = request.completed().await;
let stopped = agent.stop_sessions("DRAIN").await;
    assert_eq!(receipt.status, "COMMITTED");
    assert_eq!(stopped.status, "APPLIED");
    Ok(())
}
```

## Remote calls

Create `protocol::RemoteAgent::new(transport)` to isolate A2A clients by scope. `invoke(call, message).await` sends `SendMessage`. `stream(call, message, receiver)` delivers business progress and a terminal event. `stream_with_async_route` pins the current client before awaiting a route. Share the proxy through `A2aCallAdapter::with_remote_agent` to select the first business progress event and preserve task control facts for tools. After cancellation await `Handle::stopped`. Use `release` to detach the scope. The proxy lives in the duplex protocol package. Runner retains its own remote agent API.

Register `McpCallAdapter` or `A2aCallAdapter` as a `Tools` implementation in `Bindings.executors`. Call `Agent::refresh_capabilities(tenant, source)` with the executor's registration name before opening a session. Catalogs are scoped to a tenant. Conflicting names fail the refresh. Inject an `RpcTransport`, or use `HttpRpcTransport` for HTTP and streamed responses. Avoid replaying a sent call with an unknown result. Query a bound task through its original route. See [MCP clients and tasks](../tools/mcp/mcp.md) and [model transport](../models/model.md).

`A2aCallAdapter::execute_with_route` resolves a route per call while retaining generation affinity. `A2aIngressAdapter::submit_with_ack` lets receivers report failure and acknowledges only successful delivery. `McpCatalog::with_ordered_filters` preserves query order. `RpcFrames::decode` accepts a complete JSON or SSE response. If dropping a future cannot stop synchronous host I/O, implement `RpcTransport::requires_physical_completion` to return true and enforce the remaining budget in the host.

Both call adapters offer `with_rpc_observer` for request, send and receive events. These callbacks receive correlation fields and should return promptly. MCP task states `pending`, `queued`, `processing` and `submitted` are nonterminal. They do not produce spoken working progress on their own.

### Protocol compatibility

- `McpPayload::request_schema` selects a nonempty object under `_input_schema` for the current tool only. `prepare_for_tool` uses that schema for defaults and validation, falling back to the registered schema only when no override is present. A failed override validation is final.
- `McpCallAdapter::with_status_messages` binds one `McpTaskStatusMessagePolicy` per client. `with_token_extractor` can extract queued, running and resumed tokens while preserving the original status message. `with_control_auth` binds separate `McpControlAuth` credentials for cancellation or stop. Credentials are fetched on send. `None` indicates an unavailable host. An eligible control request can retry once on an explicit HTTP 401 with no received result frames and refreshed credentials. Business calls are never replayed by this mechanism.
- `RpcFailure` adds `kind: RpcFailureKind`. Update struct literals accordingly. `RpcFailure::new` defaults to `Unknown`. Use `RpcFailure::classified` for known local failures. A bound A2A task allows one lookup at the original endpoint after early normal EOF or a typed `TransportIo` interruption. Timeouts, cancellation, protocol errors, delivery failures and peer rejections do not trigger lookup.

## Audio input

Store PCM16 in an `AudioSegmentStore` and associate a unique `utterance_id` with its `transcript`. Use `VoiceAgentTurnExecutor::new(agent, fc, segments, max_tool_rounds)` and `DuplexTurnExecutor::run_turn` to submit and await the formal round.

For explicit control, open a local session and call `SingleAgentTurnExecutor::bind` or `VoiceAgentTurnExecutor::bind` to get a `turns::LocalInvocation`. The binding belongs to that agent, scope and generation. For both text and speech call `Arc::new(binding).submit()` directly in a Tokio runtime to obtain a `RequestReceipt`. Keep the endpoint until completion. Cancel by input ID through the original session.

Local voice bindings default to `duplex.preemptActiveRound=false` in `Input.attributes`. The input queues immediately with its own deadline and merge ordering. It cannot preempt active inference or cancel a pending retry. A previous turn waiting only on tools does not block the next user round. Text and inputs without this attribute keep the default preemption policy.

For continuous speech, use `HttpAudioFcClient::with_interruptible_tool(name)` or implement `AudioFcPort::interruptible_tool`. A nonblank name enables preemption for this input and sets `duplex.rejoinTool`. Blank names keep the default queueing policy.

When a user interrupts an unspoken tool answer, the next plan for the same tool can merge the entire previous batch into its window. Every group must share the new plan's configuration version, and the original deadline must fall strictly after the end of the extended window. The wait and extension durations come from the configuration in effect when the new input entered the queue. Only complete groups of terminal results qualify. Progress, retries and delegations are excluded. Merging preserves the original deadline and never runs tools again.

The host can supply an optional voice rejector through `turns::InputObserver::rejection_matcher()` (default `None`). The formal user round schedules `rejector_llm` and audio FC concurrently with the same round context. The input budget and `matcherMs` limit the wait, with at most `raceMs` after model completion. Only a timely silent `Match::Hit` without tools can reject. A miss, failure, timeout or invalid candidate leaves the model result in effect. Rejection commits the user input followed by `<silent/>` without executing the losing plan or speaking the marker.

The separate read-only `Session::evaluate(input)` accepts SA inputs without `reply_to`. It does not commit history, deliver output or execute tools. A voice binding without a formal rejector can explicitly call `LocalInvocation::evaluate()` once and submit after acceptance to reuse the answer. Evaluation fails if the binding has a formal rejector or has already been submitted.

`AudioFcPort::answer_after_tools()` defaults to `false`, so the text model continues from the tool results. When enabled, `VoiceAgentTurnExecutor::with_summarizer` receives the actual results of the current batch. Progress-only batches stay silent. The Android host owns recording, ASR, foreground selection, recovery after rejection, deferred playback and TTS. Core no longer exports the previous `VoiceTurnRuntime`.

## Continuous input and cancellation

1. Before opening the first session, set the window in milliseconds with `agent.configure_window(wait_ms, extend_ms)`. Use `configure_window_with_progress(wait_ms, extend_ms, false)` to suppress progress on timeout while waiting for actual results. Subsequent attempts return `Ok(false)`.
2. Create a `DuplexTurnContext::new(turn_id, session_id, message)` for each input. Text needs a nonblank `query`. Use `with_observer` to bind a host implementing `InputObserver` and `SessionObserver`. Returning `Ok(false)` from `before_submit` prevents admission.
3. Call `SingleAgentTurnExecutor::run_turn`. Several inputs may be in flight in one session. For text, `match_tools` receives only the current batch. Return `Ok(None)` to continue through the model or `Ok(Some(text))` to supply an answer. An empty string is silent.
4. With an observer, `on_sealed` delivers individual answers and the result reports completion. Dropping a running future cancels only that input. A host may stage sealed items in `turns::OutputQueue`, `discard` items by input identity and `release` them in insertion order. The host decides when to change foreground input and play late results.

By default, a session routes a merged answer to the first input with a pending result in tool group commit order. A locally constructed `DuplexReActAgent` sets `mergeBindLatestInput` in its session definition to select the last participating input. Both policies preserve the order of results. For example, if a temperature request precedes a fan speed request, the combined answer goes to the fan speed request. If the temperature result arrives after the window closes, its separate answer goes to the original temperature request. An unrelated later input cannot take over either answer.
