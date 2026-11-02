# graph

源码门面：`crates/core/src/graph/mod.rs`。模块随 `workflow` feature 编译；目前对外只导出 Pregel 路由和执行面使用的六个类型/常量，图引擎其余实现保持 `pub(crate)`。

**feature**：`workflow`

**类型 / trait / 子模块**：

| 接口 | 说明 |
| --- | --- |
| [Router / EdgeSource / ComponentAbility](graph/graph.md) | 模块核心接口、使用约束和样例 |

[返回 core 总览](../core.README.md)
