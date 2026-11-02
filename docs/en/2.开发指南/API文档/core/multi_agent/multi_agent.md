# openjiuwen_core::multi_agent

[Module overview](../multi_agent.README.md)

Source: `crates/core/src/multi_agent/`. The module is gated by `multi_agent` and organizes multiple Agents into a Team with team-session and lifecycle helpers.

| API | Purpose |
| --- | --- |
| `TeamConfig` | Team runtime and member configuration |
| `TeamCard`, `EventDrivenTeamCard` | Team metadata and event-driven declaration |
| `AgentRef` | Reference to an Agent within a Team |
| `BaseTeam`, `TeamCore`, `TeamFactory` | Team implementation, state, and construction contracts |
| `TeamSession`, `create_agent_team_session` | Team session and constructor, re-exported from `session` |
| `make_team_session` | Create a standalone Team session |
| `with_standalone_invoke_context` | Run a closure in standalone invoke context |
| `with_standalone_stream_context` | Run a closure in standalone stream context |

`execution`, `team_runtime`, and `teams` are public groups. Deeper `config`, `schema`, and `team` implementation modules remain internal; prefer the root facade.

```rust
fn team_card(card: openjiuwen_core::multi_agent::TeamCard) {
    println!("team={:?}", card);
}
```

Team behavior and its relationship with `duplexagent` and `runner` follow the feature closure and architecture constraints. Register member Agents before creating a Team session, and ensure their `AgentCard`, resource tags, and Session scope can be resolved. `TeamSession` and Controller coordinate failure, cancellation, and task-state recovery.
