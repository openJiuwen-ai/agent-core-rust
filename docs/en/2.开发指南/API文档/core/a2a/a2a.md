# openjiuwen_core::a2a

[Module overview](../a2a.README.md)

Source facade: `crates/core/src/a2a/`. This module implements A2A v1 JSON-RPC, SSE events, and Agent Card conversion.

## Public surface

| Path | Main API | Condition |
| --- | --- | --- |
| `openjiuwen_core::a2a::client` | `A2aClientConfig`, `A2aEvent`, `A2aEventStream`, `A2aClient`, `build_client`, `LfA2aClient`, `DEFAULT_TIMEOUT`, `NO_TIMEOUT` | Protocol types are always present; the LF wire client requires `a2a_client` |
| `openjiuwen_core::a2a::server` | `A2aAgentHandler`, `A2aRequestContext`, `RustA2aExecutor`, `RedisA2aTaskStore`, `serve`, and JSON-RPC transport | `a2a_server` |
| `openjiuwen_core::a2a::transformer` | `build_send_message_request`, `collect_final_text`, and message/response conversion functions | Always present |

## Client API

`A2aClientConfig::new(endpoint)` creates a default configuration with streaming and TLS validation enabled and no authentication headers. Set its public fields to provide a custom CA, authentication headers, or a local Agent Card. `A2aClient` provides:

- `send_streaming(request, timeout)` returns an `A2aEventStream`. Events include `Task`, `Message`, `StatusUpdate`, and `ArtifactUpdate`.
- `send_message(request, timeout)` waits for completion and combines final text, filtering intermediate `_chunk` artifacts.
- `get_task` and `cancel_task` read or cancel a remote task.
- `destroy` releases the transport; call it after the session and streams have ended.

With `a2a_client`, `build_client(A2aClientConfig)` returns the LF SDK implementation `LfA2aClient`. The timeout is in seconds; `NO_TIMEOUT` means no timeout is set.

```rust
use openjiuwen_core::a2a::client::{A2aClient, A2aClientConfig, A2aEvent};

fn inspect(config: A2aClientConfig, event: A2aEvent) {
    let _endpoint = config.endpoint;
    match event {
        A2aEvent::Task { task } => println!("task={task}"),
        A2aEvent::Message { message } => println!("message={message}"),
        A2aEvent::StatusUpdate { event } | A2aEvent::ArtifactUpdate { event } => {
            println!("event={event}")
        }
    }
}
```

## Server API

`a2a_server` also enables `duplex_agent`, `controller_agent`, Redis storage and server transports. The server resolves Controller and ReAct agents through [`agents::agent_registry`](../agents/agent_registry.md). For incoming delegations to a Duplex session use [`A2aIngressAdapter`](../duplexagent/duplexagent.md).

With `a2a_server`, connect an `A2aAgentHandler` or `RustA2aExecutor` to `serve`. `A2aRequestContext` provides task id, session id, metadata, and HTTP headers. `RedisA2aTaskStore` requires the Redis backend and supports cross-process task recovery. Deployments should coordinate the listener address, TLS termination, and task-store lifecycle.

This workspace uses `a2a-server-lf 0.5.3`. It validates `A2A-Version`, so direct requests to the v1 server must send `A2A-Version: 1.0`. Its `TaskStore` contract also requires an atomic `begin_cancel` implementation. The Redis store performs that transition through `RedisBackend::compare_and_set`, so custom `RedisBackend` implementations must provide atomic compare-and-write behavior.

When constructing a custom `DefaultRequestHandler`, wrap its `AgentExecutor` with `append_aware_executor` so the first append event for a new artifact creates it as required by the SDK.

## Compatibility

- `a2a::common` is internal. Use the public conversion facade at `a2a::transformer`.
- Wire dependencies for the client and server are controlled by `a2a_client` and `a2a_server`; do not import LF implementations when their feature is disabled.
- JSON is the boundary format. Event payloads preserve remote JSON, so handle events by kind rather than assuming a fixed field set.
