# openjiuwen_core::duplexagent

[Module overview](../duplexagent.README.md) · [Java/JNI voice API](../../jni/cokpit_device/cokpit_device_api.md) · [Java to Rust source map](../../../../../architecture/duplex-java-rust.csv) · [Java/JNI session API](../../jni/duplexagent/session_engine.md)

The public entry point is `crates/core/src/duplexagent.rs`. The session implementation lives in `crates/core/src/duplex/`, alongside `foundation/` and `protocol/`. Use the public Rust paths below when importing the types.

## Entry points and dependencies

| Use case | Public API | Required features |
| --- | --- | --- |
| Configure a local agent, register matchers and consume events | `DuplexReActAgent`, `base::DuplexControllerConfig`, `react::ReactRuntimeConfig`, `matcher::TaskMatcher`, `StreamFrame` | `duplex_core` |
| Supply a model, tools, context and output | `session::{SessionEngine, Definition, Bindings, Agent, Session}` | `duplex_core` |
| Process audio and manage turns | `voice::{AudioFrame, AsrFinal, AudioFcPort}`, `openjiuwen_core::runner::voice::{VoiceTurnRuntime, VoiceAgentTurnExecutor}` | `duplex_core`, plus `net-http` for the HTTP client |
| Call MCP tools and query tasks | `protocol::{McpCallAdapter, McpRoute, McpCatalog}` | `duplex_local` includes `duplex_core` and `tools-mcp` |
| Delegate to A2A agents, receive tasks and publish replies | `protocol::{A2aCallAdapter, A2aIngressAdapter, A2aRpcHandler}` | `duplex_core` with `a2a_remote`, or `duplex_agent` to include MCP |

The default `DuplexReActAgent` sends user input to the session loop. The controller waits for tool follow-ups, output and persistence before reporting a terminal task status. Custom routers and executors retain their controller extension points. Keep reading the event stream. Dropping a parallel stream cancels its input. Call `release_session` to close a conversation. Reopening the same ID loads history again. Shut down the controller with `agent.controller().stop().await`.

`agent_registry` stores `Arc<DuplexReActAgent>` by ID. Use `register_duplex_react_agent`, `get_duplex_react_agent`, `list_duplex_react_agents`, `take_duplex_react_agent` and `remove_duplex_react_agent` to manage entries. A repeated registration replaces the old entry. Removing an entry leaves cloned handles valid. For other agents, see [agents::agent_registry](../agents/agent_registry.md).

## Session contract

1. Call `SessionEngine::start` within a Tokio runtime. Use `SA` for local requests. A `DA` requires `Bindings.replies`. Provide a JSON object for configuration. Matcher names must exist in `bindings.matchers` and be unique across `pre` and `race`. Invalid definitions return a `PortError`.
2. `Agent::open_session` identifies a session by tenant, agent, device and session ID. Each ID must be nonblank and the agent must match the definition. Concurrent opens of one scope share the first load. Set the initial attribute `minRevision` to require a minimum history revision.
3. `Session::submit` takes a nonblank `input_id` and a positive remaining duration. Supply a nonblank `reply_to` only for `DA`. Reusing an input ID in the same generation returns the same receipt. Observe admission with `admitted()` and the input result with `completed()`. For `SA`, `COMMITTED` confirms that round. Tool follow-ups arrive through `Output`.
4. `Model::generate` emits sequential frames starting at 1 and finishes with `final_answer`. Executors report through the attempt's `BoundCall::report`. Cancellation releases capacity when the model or tool has stopped. On a save timeout, the loop calls `Context::lookup` for unconfirmed parts before retrying.
5. `Session::cancel` targets a request or call. `Session::release` closes one scope. `Agent::stop("DRAIN")` waits for pending work for up to 30 seconds by default. `"CANCEL"` requests immediate shutdown. Subsequent stops return the same receipt.

`SessionEngine::start_with_diagnostics` supplies an observer with the generation, a mailbox state or `TRACE`, and a JSON event. Observers run in mailbox order and should avoid blocking or reentering the session. Events may include the original conversation. The default `SessionEngine::start` does not collect them. `Handle::canceller` returns a cancellation function independent of stop confirmation. `ToolEffects` preserves the order of actions passed to `Tools::confirm`.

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
use openjiuwen_core::duplexagent::session::{
    Answer, Attributes, Bindings, Definition, Frame, FrameSink, Handle, Input,
    Model, Output, PortResult, Receipt, RoundInput, Scope, SessionEngine, View,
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
    let agent = SessionEngine::start(definition, Bindings::new(Arc::new(Local), Arc::new(Local)))?;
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
    let stopped = agent.stop("DRAIN").await;
    assert_eq!(receipt.status, "COMMITTED");
    assert_eq!(stopped.status, "APPLIED");
    Ok(())
}
```

## Remote calls

Register `McpCallAdapter` or `A2aCallAdapter` as a `Tools` implementation in `Bindings.executors`. Call `Agent::refresh_capabilities(tenant, source)` with the executor's registration name before opening a session. Catalogs are scoped to a tenant. Conflicting names fail the refresh. Inject an `RpcTransport`, or use `HttpRpcTransport` for HTTP and streamed responses. Avoid replaying a sent call with an unknown result. Query a bound task through its original route. See [MCP clients and tasks](../tools/mcp/mcp.md) and [model transport](../models/model.md).

`A2aCallAdapter::execute_with_route` resolves a route per call while retaining generation affinity. `A2aIngressAdapter::submit_with_ack` lets receivers report failure and acknowledges only successful delivery. `McpCatalog::with_ordered_filters` preserves query order. `RpcFrames::decode` accepts a complete JSON or SSE response. If dropping a future cannot stop synchronous host I/O, implement `RpcTransport::requires_physical_completion` to return true and enforce the remaining budget in the host.

Both call adapters offer `with_rpc_observer` for request, send and receive events. These callbacks receive correlation fields and should return promptly. MCP task states `pending`, `queued`, `processing` and `submitted` are nonterminal. They do not produce spoken working progress on their own.

## Voice

`runner::voice::VoiceTurnRuntime::new` takes `VoiceTurnRuntimeDeps`. The host provides segment storage, an executor, TTS and an interrupt sink. ASR and duplex voice ports are optional. After `start_session`, feed complete PCM16 frames to `on_audio_frame`. Keep the sample rate and channel count constant within an utterance. Call `on_asr_final` in a Tokio runtime. The first model call uses audio and follow-ups use text. Use a nonempty `utterance_id` that is unique among pending turns. A repeated ID returns an error and leaves the next recording intact. A prefilter rejection for a new utterance discards only the new recording. `stop_session` cancels outstanding voice turns and clears the buffer. Supply fresh audio after restarting.

When two utterances overlap in one session, the built-in executor evaluates the new input against the published history. If it rejects the input, the prior answer can still play and the noise stays out of history. If it accepts the input, the session reuses the first decision and runs tools only after committing the plan. Already committed tools keep running. Before the next model call, the successor waits up to `VoiceTurnRuntimeConfig.merge_window_ms` milliseconds (4000 by default) and summarizes the available results together. A late result after the window closes does not trigger another voice summary.

## Single-agent turn takeover and merging

When using `SingleAgentTurnExecutor` (`DuplexAgentTurnRuntime` in Java) with session UA atomicity enabled:

1. U2 arriving before A1 waits until the real A1, including tool calls, is persisted. U1 tools still execute, and calls planned by a delayed A1 are registered in the successor window before the gate opens.
2. U2 tools execute immediately. Before the next model call, the successor waits up to `DuplexTurnConfig.merge_window_ms` (2000 ms by default). Each old tool result is recorded independently; the window closes early when all registered calls finish. Real results and “still executing” placeholders enter that model call together. No initial answer followed by an additional merge-only model call is generated.
3. Results arriving after closure create U* turns capable of continuing ReAct. While a foreground turn is active, U* remains `ACCEPTED`; completion or failure wakes it, and background turns execute serially. U* uses the single agent's ordinary ReAct configuration and shared session. This window does not switch execution to `BackgroundCompletionPolicy` or change the iteration limit to 6.
