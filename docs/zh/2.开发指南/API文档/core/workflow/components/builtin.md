# openjiuwen_core::workflow — built-in components

以下类型通过 `openjiuwen_core::workflow::{...}` 导入，需要 `workflow` feature。表格按 Python 文档的组件分类组织，并以 Rust 根门面的导出项为范围。

源码：`crates/core/src/workflow/mod.rs`。

| 分类 | 类型 / 配置 | 用途 |
| --- | --- | --- |
| 流程 | `Start`、`End`、`EndConfig` | 起点和终点 |
| 分支 | `BranchComponent`、`Branch`、`BranchRouter`、`BranchCondition`、`BranchTarget` | 条件路由 |
| 条件 | `Condition`、`AlwaysTrue`、`FuncCondition`、`ArrayCondition`、`NumberCondition`、`ExpressionCondition` | 分支谓词 |
| LLM | `LLMComponent`、`LLMCompConfig` | 模型调用 |
| 意图识别 | `IntentDetectionComponent`、`IntentDetectionCompConfig` | 意图分类 |
| 追问 | `QuestionerComponent`、`QuestionerConfig`、`FieldInfo` | 收集所需字段 |
| 知识检索 | `KnowledgeRetrievalComponent`、`KnowledgeRetrievalCompConfig`、`ComponentKBConfig` | 注入知识检索能力 |
| Tool | `ToolComponent`、`ToolComponentConfig` | 调用工具 |
| HTTP | `HTTPRequestComponent`、`HttpComponentConfig` | HTTP 请求及认证、重试、响应配置 |

LLM 组件还需对应模型 Provider；Tool 组件使用 `tools` 门面的 Tool 实例；知识检索依赖调用方注入的后端。内部存在的 Loop、Memory 和 SubWorkflow 实现未由当前 `workflow` 根门面导出，不能按 Python 的深路径直接导入。

`ExpressionCondition::evaluate_variables(&variables)` 直接计算 `serde_json::Map<String, Value>` 中的变量，返回 `Result<bool, BaseError>`。`${speed}` 优先选用完整占位符键，再读取 `speed`，缺失时按 null 处理。空表达式返回真，语法和求值错误通过 `BaseError` 返回。

[组件契约](components.md) · [返回 components 总览](../components.README.md)
