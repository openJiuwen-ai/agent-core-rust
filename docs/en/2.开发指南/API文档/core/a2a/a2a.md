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

`a2a_server` also enables `duplex_agent`, `controller_agent`, Redis storage, and server transport dependencies. Import ordinary ReAct / Controller Agent registration functions from [`agents::agent_registry`](../agents/agent_registry.md); Duplex registration functions remain under `duplexagent::agent_registry`.

With `a2a_server`, connect an `A2aAgentHandler` or `RustA2aExecutor` to `serve`. `A2aRequestContext` provides task id, session id, metadata, and HTTP headers. `RedisA2aTaskStore` requires the Redis backend and supports cross-process task recovery. Deployments should coordinate the listener address, TLS termination, and task-store lifecycle.

## Compatibility

- `a2a::common` is internal. Use the public conversion facade at `a2a::transformer`.
- Wire dependencies for the client and server are controlled by `a2a_client` and `a2a_server`; do not import LF implementations when their feature is disabled.
- JSON is the boundary format. Event payloads preserve remote JSON, so handle events by kind rather than assuming a fixed field set.
