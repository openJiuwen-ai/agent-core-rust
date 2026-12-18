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

Sessions and `CheckpointerFactory::get_checkpointer(None)` share the process default. With no configured backend, the built-in memory provider shares that instance. The function `default_inmemory()` creates a separate store. Use the storage session ID when releasing history.

`PersistenceCheckpointer` matches only complete session IDs with a known owner in `session_exists` and `release`. Releasing `foo` preserves `foo:child` and unrelated KV entries. Unambiguous existing keys keep their original format and need no migration.

The legacy format does not escape colons. Session `foo` with entity `child:agent:worker` and session `foo:agent:child` with entity `worker` produce the same agent state key. Neither session counts, restores, overwrites, or deletes that legacy record. Each pair uses a separate versioned key starting with `@ojcp2|`, with the UTF-8 bytes of the session ID and entity ID encoded separately. Older releases cannot read these keys. To restore ambiguous records, confirm ownership against application records before saving them again through the corresponding storage API.

`Session::take_stream_rx(&mut self)` returns the receiver only once. Streaming hosts that reuse a session should keep this receiver and call `Session::begin_turn(inputs)` at the start of each turn. The caller must own the session exclusively through the end of the turn. Concurrent turns and reentry from callbacks are unsupported. When the host already called `pre_run` before the first turn, the new input is applied to the prepared state. With a checkpointer configured, the next turn clears local state from the previous managed turn, restores the latest committed checkpoint, and seeds the current input. Call `post_run().await` on success and only `close_stream().await` on failure. Keep draining output and end frames. Single-run hosts can continue to use the idempotent `pre_run` and `post_run` methods.

```rust
use openjiuwen_core::session::{create_agent_session, OutputSchema, StreamMode};

fn use_session_type() {
    let _session = create_agent_session(None, None);
    let _ = StreamMode::Output;
    let _: Option<OutputSchema> = None;
}
```

`Config` reads built-in defaults, then overlays process environment and thread-local Workflow variables. Cloning a config creates a snapshot. Restoring context or task state also requires coordinating Session checkpoints, ContextEngine, and Controller lifecycles.
