# openjiuwen_core::workflow — component contracts

通过公开门面实现或装配工作流组件。需要 `workflow` feature。

源码：`crates/core/src/workflow/components/component.rs; crates/core/src/workflow/components/base.rs`。

## WorkflowComponent / ComponentComposable / ComponentExecutable

`WorkflowComponent` 是组件组合接口；`ComponentComposable` 提供图节点组合能力；`ComponentExecutable` 定义普通、流式和转换类执行能力。`ComponentAbility` 声明节点支持的执行方式，连接节点前应核对输入输出能力。

## ComponentConfig / ComponentState / WorkflowComponentMetadata

分别保存组件配置、执行状态和元数据。`CompIOConfig` 描述节点间数据映射，位于同一个 `workflow` 根门面。运行状态应按会话隔离。

## ComponentHooks / with_callbacks

通过 `ComponentHooks` 注入执行前后回调，`NoComponentHooks` 提供空实现，`with_callbacks` 装配回调包装。回调具体的异步与错误契约以 trait 签名为准。

## CallbackComponent / WorkflowNodeBody

供外部宿主将自定义节点体接入执行引擎。使用 `openjiuwen_core::workflow::{CallbackComponent, WorkflowNodeBody}`；内部 `workflow::components` 路径不对外公开。

[内置组件](builtin.md) · [返回 components 总览](../components.README.md)
