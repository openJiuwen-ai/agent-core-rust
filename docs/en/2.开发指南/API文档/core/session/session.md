# openjiuwen_core::session

[Module overview](../session.README.md)

Source: `crates/core/src/session/`. A Session holds Agent, Workflow, or Team configuration, state, checkpoint references, and output streams.

| API | Purpose |
| --- | --- |
| `Session` | Regular Agent/Workflow session; create with `create_agent_session` or `create_workflow_session` |
| `TeamSession` | Multi-Agent Team session; create with `create_agent_team_session` |
| `OutputSchema`, `TraceSchema`, `StreamMode` | Output, trace, and stream mode |
| `Config`, `AgentConfigMeta` | Environment, Agent metadata, callback metadata, and Workflow configuration |
| `AgentCard`, `AgentSession`, `AgentSessionApi` | Agent session identity and shared API |
| `TaskScopedAgentSessionApi` | Keep task state scoped to a parent session |
| `AgentInterrupt` | Return value for interaction operations such as `interact` |
| `SessionApi`, `SessionRef` | General Session capabilities and shared reference |
| `SessionStreamRefRegistry` | Registry for Session stream references |

Checkpoint APIs moved to `openjiuwen_core::store::checkpoint`; they are no longer re-exported from the `session` root.

## Sessions and output

The Session id links context, Store, and stream registration. Use `SessionRef` or API traits when sharing a Session across async tasks, and avoid holding `&mut Session` across `.await`. Output flows through `OutputSchema` / `TraceSchema`; consumers must handle closure, errors, and cancellation.

```rust
use openjiuwen_core::session::{create_agent_session, OutputSchema, StreamMode};

fn use_session_type() {
    let _session = create_agent_session(None, None);
    let _ = StreamMode::Output;
    let _: Option<OutputSchema> = None;
}
```

`Config` reads built-in defaults, then overlays process environment and thread-local Workflow variables. Cloning a config creates a snapshot. Restoring context or task state also requires coordinating Session checkpoints, ContextEngine, and Controller lifecycles.

## Session isolation in persistent checkpoints

`PersistenceCheckpointer` matches only complete session IDs with a known owner in `session_exists` and `release`. Releasing `foo` preserves `foo:child` and unrelated KV entries. Unambiguous existing keys keep their original format and need no migration.

The legacy format does not escape colons. Session `foo` with entity `child:agent:worker` and session `foo:agent:child` with entity `worker` produce the same agent state key. Neither session counts, restores, overwrites, or deletes that legacy record. Each pair uses a separate versioned key starting with `@ojcp2|`, with the UTF-8 bytes of the session ID and entity ID encoded separately. Older releases cannot read these keys. To restore ambiguous records, confirm ownership against application records before saving them again through the corresponding storage API.

Before mixing releases or rolling back, back up the data and check that all readers and writers support the new keys. Older versions may read stale records and may delete other sessions’ legacy keys during prefix cleanup.
