# runner

Source facade: `crates/core/src/runner/mod.rs`. Runner is the process execution entry point. The root facade exports only `Runner`, `AgentRef`, and `ResourceMgr`.

**Features**: Always present; team and MCP surfaces follow feature gates

**Types / traits / submodules**:

| API | Description |
| --- | --- |
| [Runner / AgentRef](runner/runner.md) | Core interfaces, usage contracts, and examples |
| [ResourceMgr](runner/resource_manager/resource_manager.md) | Resource registration, lookup, and release |

[Back to core overview](../core.README.md)
