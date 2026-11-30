# openjiuwen_core::workflow — component contracts

Implement and compose workflow components through the public facade. Requires `workflow`.

Source: `crates/core/src/workflow/components/component.rs; crates/core/src/workflow/components/base.rs`.

## WorkflowComponent / ComponentComposable / ComponentExecutable

`WorkflowComponent` is the combined component contract. `ComponentComposable` supplies graph composition; `ComponentExecutable` defines invocation, streaming, and transformation abilities. `ComponentAbility` declares supported execution modes. Check input/output abilities before connecting nodes.

## ComponentConfig / ComponentState / WorkflowComponentMetadata

Hold component configuration, execution state, and metadata respectively. `CompIOConfig`, also in the `workflow` root facade, describes node data mappings. Isolate runtime state by session.

## ComponentHooks / with_callbacks

Inject execution callbacks through `ComponentHooks`. `NoComponentHooks` provides no-op hooks; `with_callbacks` installs the wrapper. The trait signatures define async and error behavior.

## CallbackComponent / WorkflowNodeBody

Allow external hosts to register custom node bodies. Use `openjiuwen_core::workflow::{CallbackComponent, WorkflowNodeBody}`; the implementation path `workflow::components` is private.

[Built-in components](builtin.md) · [Back to components overview](../components.README.md)
