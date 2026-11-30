# openjiuwen_core::graph

[模块总览](../graph.README.md)

源码门面：`crates/core/src/graph/mod.rs`。模块随 `workflow` feature 编译；目前对外只导出 Pregel 路由和执行面使用的六个类型/常量，图引擎其余实现保持 `pub(crate)`。

## 公开 API

| API | 用途 |
| --- | --- |
| `Router` | 路由执行契约 |
| `Selector` | 根据执行状态选择后续路径 |
| `DrawableBranchRouter` | 工作流分支路由实现 |
| `ComponentAbility` | 节点组件能力声明 |
| `EdgeSource` | 图边来源信息 |
| `MAX_RECURSIVE_LIMIT` | 图递归/步数上限常量 |

外部应用不能通过 `graph::pregel`、`graph::store` 等内部路径访问执行引擎或存储类型。构建时启用 `workflow` feature；此 feature 同时提供工作流 API。

```rust
fn graph_api_types(
    _router: openjiuwen_core::graph::Router,
    _selector: &dyn openjiuwen_core::graph::Selector,
    _branch: openjiuwen_core::graph::DrawableBranchRouter,
    _ability: openjiuwen_core::graph::ComponentAbility,
    _edge_source: openjiuwen_core::graph::EdgeSource,
    _limit: usize,
) {}
```

图引擎与 `workflow` 的类型边界由仓库架构测试约束；应用应从 `workflow` 门面组装流程，不要依赖 `graph` 的 crate 内实现路径。
