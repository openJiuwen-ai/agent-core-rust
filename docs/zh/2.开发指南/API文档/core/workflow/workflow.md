# openjiuwen_core::workflow

[模块总览](../workflow.README.md)

源码：`crates/core/src/workflow/`。模块由 `workflow` feature 门控，提供 Workflow 规范、节点连接、组件执行、条件分支和流输出。

## 公开类型

| 类别 | API |
| --- | --- |
| 基础结果 | `WorkflowCard`、`WorkflowChunk`、`WorkflowChunkType`、`WorkflowExecutionState`、`WorkflowOutput`、`WORKFLOW_DRAWABLE` |
| 配置 | `WorkflowConfig`、`WorkflowSpec`、`NodeSpec`、`CompIOConfig`、`ExceptionConfig` |
| Workflow | `Workflow`、`BaseWorkflow`、`AddWorkflowCompArgs` |
| 组件契约 | `WorkflowComponent`、`ComponentExecutable`、`ComponentComposable`、`ComponentAbility`、`WorkflowNodeBody`、`CallbackComponent` |
| 组件状态 | `ComponentConfig`、`ComponentState`、`ComponentHooks`、`NoComponentHooks`、`WorkflowComponentMetadata` |
| 流程节点 | `Start`、`End`、`EndConfig`、`Branch`、`BranchComponent`、`BranchCondition`、`BranchRouter`、`BranchTarget` |
| 条件 | `Condition`、`AlwaysTrue`、`ArrayCondition`、`ExpressionCondition`、`FuncCondition`、`NumberCondition` |
| LLM / 资源 / Tool | `LLMComponent`、`LLMCompConfig`、`IntentDetectionComponent`、`QuestionerComponent`、`KnowledgeRetrievalComponent`、`ToolComponent` 及其配置 |
| 构建和校验 | `validate_comp_id`、`validate_comp_ability`、`validate_edge`、`validate_schemas`、`build_edge_topology`、`complete_stream_source_groups` |

`base`、`components`、`config`、`engine`、`visualization` 和 `workflow` 子模块本身为 crate 内实现；外部代码使用根门面。`graph` 随 `workflow` 一起编译，没有单独名为 `graph` 的 feature；其公开类型见 [graph 总览](../graph.README.md)。

## 构建流程

通常先构造 `WorkflowSpec` / `NodeSpec`，为每个节点提供 `ComponentAbility`，再使用校验函数检查 id、边和 Schema，最后由 `Workflow` 执行。组件执行可能是异步和流式的，`WorkflowChunk` 的实际变体应按 `WorkflowChunkType` 和 Session 输出处理。

```rust
fn workflow_card(card: openjiuwen_core::workflow::WorkflowCard) {
    let _ = card;
}
```

Workflow 配置中的超时、重试、异常处理和 stream source group 会影响节点拓扑和运行顺序；不要只依赖节点名称推断执行语义。模型组件还需启用所用 Provider 的 feature；Tool 和知识检索组件需要注入相应工具及检索后端，见 [内置组件](components/builtin.md)。

## 相关接口

- [components](components.README.md)：组件契约与内置组件
