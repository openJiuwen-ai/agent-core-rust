# openjiuwen_core::remote_agent_access

[Module overview](../remote_agent_access.README.md)

Source: `crates/core/src/remote_agent_access/`. This module wraps remote Agents as clients callable by local orchestration, with A2A and MQ transport surfaces.

| Public API | Purpose | Condition |
| --- | --- | --- |
| `RemoteClient` | Remote invoke, streaming invoke, and destruction contract | `runner` or `a2a_remote` |
| `RemoteClientConfig` | Endpoint, protocol, and authentication configuration | `runner` or `a2a_remote` |
| `RemoteClientFactory` / `RemoteClientProvider` | Register and construct remote clients | `runner` or `a2a_remote` |
| `RemoteStreamFrame` | Unified frame for remote stream events | `runner` or `a2a_remote` |
| `A2aRemoteClient`, `A2aCapableRemoteAgent`, `StreamingRemoteAgent` | A2A remote Agent wrappers | `a2a_remote` |
| `ResolvedTransport`, `A2aTransportProvider` | Select and extend A2A transports | `a2a_remote` |
| `get_remote_agent`, `register_remote_agent`, `unregister_remote_agent` | Remote Agent registry | `a2a_remote` |
| `attach_remote_a2a_agent`, `detach_remote_a2a_agent` | Attach and detach remote A2A Agents | `a2a_remote` |
| `RemoteA2aAttachConfig`, `attached_remote_agent_ids`, `attached_agent_id_by_device`, `attached_remote_card` | Attachment configuration and queries | `a2a_remote` |
| `remote_card_to_agent_card`, `remote_tool_name` | Card and remote tool-name adapters | `a2a_remote` |
| `RemoteAbilityLifecycle`, `set_remote_ability_lifecycle_hook`, `set_final_output_flush_hook` | Remote ability lifecycle and output-flush callbacks | `a2a_remote` |

`dmq` and `mq_remote_client` are internal MQ adapters in `runner`; `runner/server_adapter` is also an internal bridge.

## Transport selection

With `a2a_remote`, the A2A side depends on `a2a::client`. With `runner`, the MQ side is compiled with Runner. `duplex_agent` enables `a2a_remote` automatically; standalone ReAct can combine `react_agent,a2a_remote`. Shared abstractions are exported only when at least one transport exists, so keep imports aligned with the selected features.

This interface fragment requires `runner` or `a2a_remote`.

```rust
fn client_config(config: openjiuwen_core::remote_agent_access::RemoteClientConfig) {
    let _ = config;
}
```

Remote stream payloads may come from A2A JSON or MQ messages. Validate fields by transport and event kind. Map network timeouts, cancellation, and remote failures to `BaseError`; do not treat a dropped stream as successful completion.
