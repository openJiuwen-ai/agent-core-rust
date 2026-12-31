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

Without a configured backend, `Session::new`, `CheckpointerFactory::get_checkpointer(None)` and the in-memory provider cache separate instances. To share checkpoints across entry points, explicitly assign the same `SharedCheckpointer` to the sessions.

`Session::take_stream_rx(&mut self)` returns the receiver only once. Streaming hosts that reuse a session should keep this receiver and call `Session::begin_turn(inputs)` at the start of each turn. The caller must own the session exclusively through the end of the turn. Concurrent turns and reentry from callbacks are unsupported. When the host already called `pre_run` before the first turn, the new input is applied to the prepared state. With a checkpointer configured, the next turn clears local state from the previous managed turn, restores the latest committed checkpoint, and seeds the current input. Call `post_run().await` on success and only `close_stream().await` on failure. Keep draining output and end frames. Single-run hosts can continue to use the idempotent `pre_run` and `post_run` methods.

Hosts should finish `pre_run` before running the task and calling `post_run`. Avoid concurrent calls to the same method on one session. Preparation and commit track completion independently. Sequential calls skip completed work and can retry after failure. Repeating `pre_run` after `close_stream` or `post_run` preserves local state. Explicitly call `begin_turn` to manage each turn. Once a managed turn ends or closes, a host can take over with `pre_run`, which restores the last committed state if a checkpointer is configured.

Call `Session::with_stream_options(close_stream_on_post_run, source_metadata)` before the first write. The first argument defaults to `true`. Set it to `false` when the host owns stream closure. Source fields override matching payload fields. Scalar payloads move under `value` when metadata is present.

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

`PersistenceCheckpointer::session_exists`, `session_exists_sync`, and `release` verify the checkpoint namespace and trailing field so they only match keys owned directly by the target `session_id`. Releasing `foo` preserves child sessions (such as `foo:delegate:<agent>`) and unrelated KV entries sharing the prefix, without changing the key format.
