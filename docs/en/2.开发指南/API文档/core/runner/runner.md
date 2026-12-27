# openjiuwen_core::runner

[Module overview](../runner.README.md)

Source facade: `crates/core/src/runner/mod.rs`. Runner is the process execution entry point. The root facade exports only `Runner`, `AgentRef`, and `ResourceMgr`.

| API | Purpose |
| --- | --- |
| `Runner` | Start/stop, global resource access, Agent invocation, and resource release |
| `AgentRef` | Select an execution object by registered id or Agent instance |
| `ResourceMgr` | Register/query Agents, Tools, Models, Prompts, system operations, and (when enabled) MCP servers |

With `duplex_core`, register `DuplexReActAgent::agent_factory()` and use `AgentRef::Id` or `AgentRef::Instance` in `run_agent` and `run_agent_streaming`. Supply a session with the same ID to reuse history. `Runner::release` handles checkpoints. Call `release_session` on the original agent to clear engine history. See [registration, streaming and voice control](../duplexagent/duplexagent.md).

## struct Runner

### start / stop / global / run_agent_streaming / release

```rust
pub fn start();
pub fn stop();
pub fn is_started() -> bool;
pub fn is_stopped() -> bool;
pub fn global() -> Arc<tokio::sync::RwLock<ResourceMgr>>;
pub fn resource_mgr() -> Arc<tokio::sync::RwLock<ResourceMgr>>;
pub async fn run_agent_streaming(agent_ref: AgentRef, inputs: serde_json::Value,
    session: Option<Session>)
    -> Result<Pin<Box<dyn Stream<Item = OutputSchema> + Send>>, BaseError>;
pub async fn release(session_id: &str);
```

**Parameters**: `agent_ref` is either `AgentRef::Id(String)` or an owned Agent in `AgentRef::Instance(Box<dyn BaseAgent>)`. `inputs` is JSON. A `None` session creates a new session bound to that Agent. Register a factory in [ResourceMgr](resource_manager/resource_manager.md) before invoking by id.

**Returns and errors**: `run_agent` takes the same `agent_ref`, `inputs`, and `session`, and returns a shared result object. Borrow its value or error through `get_value()` / `get_error()` and let the compiler infer its type. The streaming entry returns `Result<Stream, BaseError>`; consume `OutputSchema` in a Tokio runtime.

**Release behavior**: `stop` updates lifecycle state. Clear resource registries separately with `ResourceMgr::release`. `Runner::release` releases session state in the default checkpointer; an unknown session is a no-op, and failures are logged as warnings.

**Example (snippet; requires a registered Agent and a Tokio runtime)**:

```rust
use openjiuwen_core::runner::{AgentRef, Runner};

async fn run_registered_agent(id: &str, inputs: serde_json::Value) -> Option<serde_json::Value> {
    let result = Runner::run_agent(AgentRef::Id(id.to_owned()), inputs, None).await;
    if let Some(error) = result.get_error() {
        eprintln!("{}", error.message());
    }
    result.get_value().cloned()
}
```

## Lifecycle

Applications commonly use Runner inside a Tokio runtime:

```rust
use openjiuwen_core::runner::Runner;

fn lifecycle() {
    Runner::start();
    let _resources = Runner::global();
    Runner::stop();
}
```

Use one `ResourceMgr` instance and stable ids/tags when registering resources. `Runner::global()` returns shared locking; use read locks for reads and write locks for register/delete. Agent factories should return a fresh instance per invocation to avoid sharing mutable state across sessions. Check current Rustdoc for exact async execution, stream, and release signatures.

Availability of `run_workflow*` and `run_agent_group*` depends on features and implementation status. Handle configuration errors returned by the current version rather than assuming these entry points are deployed capabilities.

## Related references

- [ResourceMgr](resource_manager/resource_manager.md): Resource registration, lookup, and release
