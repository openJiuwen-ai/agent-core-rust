# runner

源码门面：`crates/core/src/runner/mod.rs`。Runner 是进程执行入口，负责全局生命周期和资源注册；对外只平铺 `Runner`、`AgentRef`、`ResourceMgr`。

**feature**：始终存在；team/MCP 子能力随 feature

**类型 / trait / 子模块**：

| 接口 | 说明 |
| --- | --- |
| [Runner / AgentRef](runner/runner.md) | 模块核心接口、使用约束和样例 |
| [ResourceMgr](runner/resource_manager/resource_manager.md) | 资源注册、查询与释放 |

[返回 core 总览](../core.README.md)
