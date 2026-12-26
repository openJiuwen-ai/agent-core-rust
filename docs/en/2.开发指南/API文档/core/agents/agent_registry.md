# openjiuwen_core::agents::agent_registry

[Module overview](../agents.README.md)

Facade: `crates/core/src/agents.rs`. Implementations live in `crates/core/src/react_agent/agent_registry.rs` and `crates/core/src/controller_agent/agent_registry.rs`. Registries hold shared Agent instances in the current process for host and A2A executor lookup. Agent factory registration in `runner::ResourceMgr` is a separate entry point.

## ReAct Agent registry

These functions require `react_agent`. Handles in the table are `Arc<tokio::sync::Mutex<ReActAgent>>`, constructed from the public `agents::ReActAgent`.

| Function | Return | Parameters and behavior |
| --- | --- | --- |
| `register_react_agent(id: &str, agent: ReActAgent)` | `Result<(String, Arc<tokio::sync::Mutex<ReActAgent>>), ()>` | Registers a public id and returns a generated instance UUID plus shared handle; duplicate ids return `Err(())` and retain the original instance |
| `get_react_agent(id: &str)` | `Option<Arc<tokio::sync::Mutex<ReActAgent>>>` | Looks up a public id |
| `get_react_agent_instance(id: &str)` | Same as above | Looks up an instance UUID |
| `remove_react_agent(id: &str)` | `bool` | Removes a public id and reports whether it existed |
| `take_react_agent(id: &str)` | `Option<Arc<tokio::sync::Mutex<ReActAgent>>>` | Removes a public id and its instance UUID index, returning the handle |
| `take_react_agent_instance(id: &str)` | Same as above | Removes an instance UUID and returns the handle without affecting a newer instance reusing its public id |
| `take_react_agent_if_matches(id: &str, expected: &Arc<tokio::sync::Mutex<ReActAgent>>)` | Same as above | Removes the public id only if it still points to the same `Arc` instance as `expected` |

Missing lookups return `None`; `remove_react_agent` returns `false`. `take_*` only unregisters the instance; cloned handles remain usable. For instance cleanup, call `take_*` before awaiting its async Mutex and cleaning up, preventing new registry lookups from entering the instance.

**Example**: uses the dependency configuration in the [core overview](../../core.README.md); no model service is needed.

```rust
use openjiuwen_core::agents::{AgentCard, ReActAgent};
use openjiuwen_core::agents::agent_registry::{
    get_react_agent_instance, register_react_agent, take_react_agent_if_matches,
};

fn register_then_remove() -> Result<(), ()> {
    let id = "registry-example";
    let agent = ReActAgent::new(AgentCard::new(id, "Example", "Registry example"));
    let (instance_id, handle) = register_react_agent(id, agent)?;
    assert!(get_react_agent_instance(&instance_id).is_some());
    assert!(take_react_agent_if_matches(id, &handle).is_some());
    assert!(get_react_agent_instance(&instance_id).is_none());
    Ok(())
}
```

## Controller Agent registry

These functions require `controller_agent`.

| Function | Return | Parameters and behavior |
| --- | --- | --- |
| `register_controller_agent(id: &str, agent: ControllerAgent)` | `()` | Registers a public id, replacing an existing instance with that id |
| `get_controller_agent(id: &str)` | `Option<Arc<tokio::sync::Mutex<ControllerAgent>>>` | Returns a shared handle, or `None` for an unknown id |
| `remove_controller_agent(id: &str)` | `bool` | Removes the entry and reports whether it existed; cloned handles are not automatically released |

## Path migration

Register ReAct and Controller agents through `agents::agent_registry`. For Duplex use `Runner::resource_mgr().write().await.add_agent(card, agent.agent_factory(), tag)`. Runner and A2A Server use the same factory. Keep the `Arc` returned by `DuplexReActAgent::new` for session management and shutdown. See [Duplex agents](../duplexagent/duplexagent.md).
