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

Concurrent calls to `pre_run` on the same `Session` wait for the current preparation and ignore further inputs after success. Concurrent calls to `post_run` skip stream closure and commit after success. A failure allows retrying the whole method, so retrying a failed commit can send another end frame. The two methods are independent. Await preparation before running and committing the task. A checkpoint hook must avoid waiting on the same method on the same session, as that would deadlock.

```rust
use openjiuwen_core::session::{create_agent_session, OutputSchema, StreamMode};

fn use_session_type() {
    let _session = create_agent_session(None, None);
    let _ = StreamMode::Output;
    let _: Option<OutputSchema> = None;
}
```

`Config` reads built-in defaults, then overlays process environment and thread-local Workflow variables. Cloning a config creates a snapshot. Restoring context or task state also requires coordinating Session checkpoints, ContextEngine, and Controller lifecycles.
