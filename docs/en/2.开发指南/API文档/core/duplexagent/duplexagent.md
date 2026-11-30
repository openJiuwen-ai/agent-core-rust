# openjiuwen_core::duplexagent

[Module overview](../duplexagent.README.md)

Source: `crates/core/src/duplexagent/`. The whole module is gated by `duplex_agent`. It supports continued user input, concurrent tasks, Host/Worker delegation, and background completion events.

| Group | Main types |
| --- | --- |
| Agent / Controller | `DuplexReActAgent`, `DuplexController`, `DuplexControllerConfig`, `DuplexHostAgent` |
| ReAct runtime | `ReactRuntimeConfig`, `ReactRuntime`, and ReAct loop types |
| Ability | `DuplexAbilityManager` and duplex Tool ability types |
| Matcher | `TaskMatcher`, `MatchContext`, `MatchResult`, and coordinator types |
| Stream | `AgentStreamEvent`, `AgentStreamEventType`, `AgentStreamEventEmitter` |
| Async tasks | `McpAsyncTaskProgressPayload`, `McpAsyncTaskResultSink`, and progress/result interfaces |
| Schema / UA | Duplex events, turns, session UA atomicity, and delegation data types |

Types are grouped under namespaces such as `duplexagent::base`, `react`, `matcher`, `stream`, `async_tasks`, `schema`, and `ua`. Their exact fields and trait contracts are defined by current Rustdoc.

`duplexagent::agent_registry` stores only Duplex Agents. It exposes `register_duplex_react_agent`, `get_duplex_react_agent`, `list_duplex_react_agents`, `take_duplex_react_agent`, and `remove_duplex_react_agent`. Registration accepts `id: &str` and `Arc<DuplexReActAgent>`, replacing an existing id. Lookup and take return `Option<Arc<DuplexReActAgent>>`; list returns a `Vec` of shared handles; remove reports whether the id existed. Unregistering does not invalidate cloned handles. ReAct / Controller registration functions live in [`agents::agent_registry`](../agents/agent_registry.md).

## Usage constraints

- A `DuplexReActAgent` stream commonly needs an `Arc<Self>` or Controller entry point. Keep consuming it to receive background events.
- Parallel coordination, same-session queries, and UA atomicity options in `DuplexControllerConfig` jointly determine message commit order. Keep Session lifetimes consistent.
- Role settings such as `RailRole` and `WorkerBgHistoryMode` affect duplex orchestration. Remote delegation also needs `remote_agent_access` and the relevant A2A/MQ features.
- `duplex_agent` brings in the `react_agent`, `controller`, `tools-mcp`, and `a2a_client` feature closure.

```rust
fn accepts_config(config: openjiuwen_core::duplexagent::react::ReactRuntimeConfig) {
    let _ = config;
}
```

The native Rust API supplies duplex core types and stream events. Host/Worker deployment, device transport, and FFI bridges also depend on the target crate's features and runtime environment.

## Single-agent turn takeover and merging

When using `SingleAgentTurnExecutor` (`DuplexAgentTurnRuntime` in Java) with session UA atomicity enabled:

1. U2 arriving before A1 waits until the real A1, including tool calls, is persisted. U1 tools still execute, and calls planned by a delayed A1 are registered in the successor window before the gate opens.
2. U2 tools execute immediately. Before the next model call, the successor waits up to `DuplexTurnConfig.merge_window_ms` (2000 ms by default). Each old tool result is recorded independently; the window closes early when all registered calls finish. Real results and “still executing” placeholders enter that model call together. No initial answer followed by an additional merge-only model call is generated.
3. Results arriving after closure create U* turns capable of continuing ReAct. While a foreground turn is active, U* remains `ACCEPTED`; completion or failure wakes it, and background turns execute serially. U* uses the single agent's ordinary ReAct configuration and shared session. This window does not switch execution to `BackgroundCompletionPolicy` or change the iteration limit to 6.
