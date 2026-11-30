# agents

Facade: `crates/core/src/agents.rs`; implementations live in the private `agent_base/`, `react_agent/`, `controller_agent/`, and `skills/` directories. External Rust applications use `openjiuwen_core::agents`.

**Features**: `agents`, `ReActConfig`, shared contracts, and `agents::skills` are always present. `ReActAgent` and `runtime` require `react_agent`; `ReactTaskExecutor` requires both `react_agent` and `controller`; `ControllerAgent` requires `controller_agent`. Registry entries follow their Agent feature; memory rails follow their memory feature. Standalone ReActAgent use does not enable the Controller runtime.

**Types / traits / submodules**:

| API | Description |
| --- | --- |
| [BaseAgent / ReActAgent / AgentCard](agents/agent.md) | Core interfaces, usage contracts, and examples |
| [agent_registry](agents/agent_registry.md) | Register and remove ReAct / Controller Agents |
| [rail](agents/rail.README.md) | Lifecycle callbacks |

[Back to core overview](../core.README.md)
