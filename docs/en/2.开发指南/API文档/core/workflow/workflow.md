# openjiuwen_core::workflow

[Module overview](../workflow.README.md)

Source: `crates/core/src/workflow/`. The module is gated by `workflow`. It provides Workflow specifications, node connections, component execution, conditional branches, and stream output.

| Category | API |
| --- | --- |
| Base results | `WorkflowCard`, `WorkflowChunk`, `WorkflowChunkType`, `WorkflowExecutionState`, `WorkflowOutput`, `WORKFLOW_DRAWABLE` |
| Configuration | `WorkflowConfig`, `WorkflowSpec`, `NodeSpec`, `CompIOConfig`, `ExceptionConfig` |
| Workflow | `Workflow`, `BaseWorkflow`, `AddWorkflowCompArgs` |
| Component contracts | `WorkflowComponent`, `ComponentExecutable`, `ComponentComposable`, `ComponentAbility`, `WorkflowNodeBody`, `CallbackComponent` |
| Component state | `ComponentConfig`, `ComponentState`, `ComponentHooks`, `NoComponentHooks`, `WorkflowComponentMetadata` |
| Flow nodes | `Start`, `End`, `EndConfig`, `Branch`, `BranchComponent`, `BranchCondition`, `BranchRouter`, `BranchTarget` |
| Conditions | `Condition`, `AlwaysTrue`, `ArrayCondition`, `ExpressionCondition`, `FuncCondition`, `NumberCondition` |
| LLM / resource / Tool | `LLMComponent`, `LLMCompConfig`, `IntentDetectionComponent`, `QuestionerComponent`, `KnowledgeRetrievalComponent`, `ToolComponent`, and their configurations |
| Build and validation | `validate_comp_id`, `validate_comp_ability`, `validate_edge`, `validate_schemas`, `build_edge_topology`, `complete_stream_source_groups` |

`base`, `components`, `config`, `engine`, `visualization`, and `workflow` submodules are internal implementations; external code uses the root facade. `graph` is compiled with `workflow` and has no separate feature named `graph`; see the [graph overview](../graph.README.md) for its public types.

## Building a workflow

Construct a `WorkflowSpec` / `NodeSpec`, provide a `ComponentAbility` for each node, validate ids, edges, and schemas, then execute with `Workflow`. Components may be async and streaming; handle `WorkflowChunk` according to `WorkflowChunkType` and Session output.

```rust
fn workflow_card(card: openjiuwen_core::workflow::WorkflowCard) {
    let _ = card;
}
```

Timeout, retry, exception handling, and stream-source-group configuration affect topology and execution order. Do not infer execution semantics from node names alone. Model components require the selected provider feature; Tool and knowledge-retrieval components use injected tools and retrieval backends. See [built-in components](components/builtin.md).

## Related references

- [components](components.README.md): Component contracts and built-in components
