# openjiuwen_core::graph

[Module overview](../graph.README.md)

Facade: `crates/core/src/graph/mod.rs`. The module is compiled with `workflow`. It currently exports six routing and graph-execution types; the rest of the graph engine remains `pub(crate)`.

| API | Purpose |
| --- | --- |
| `Router` | Routing execution contract |
| `Selector` | Select the next path from execution state |
| `DrawableBranchRouter` | Workflow branch router |
| `ComponentAbility` | Node component ability declaration |
| `EdgeSource` | Graph edge source information |
| `MAX_RECURSIVE_LIMIT` | Graph recursion / step limit |

External applications cannot use internal paths such as `graph::pregel` or `graph::store` to access the execution engine or storage types. Enable `workflow`; it also supplies the Workflow API.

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

The graph engine and Workflow boundary are covered by repository architecture tests. Build flows through the `workflow` facade instead of relying on crate-private graph paths.
