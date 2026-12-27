# openjiuwen_core::workflow — built-in components

Import these types through `openjiuwen_core::workflow::{...}` with the `workflow` feature. Categories follow the Python component documentation and include types exported by the Rust root facade.

Source: `crates/core/src/workflow/mod.rs`.

| Category | Types / configuration | Purpose |
| --- | --- | --- |
| Flow | `Start`, `End`, `EndConfig` | Entry and exit nodes |
| Branch | `BranchComponent`, `Branch`, `BranchRouter`, `BranchCondition`, `BranchTarget` | Conditional routing |
| Conditions | `Condition`, `AlwaysTrue`, `FuncCondition`, `ArrayCondition`, `NumberCondition`, `ExpressionCondition` | Branch predicates |
| LLM | `LLMComponent`, `LLMCompConfig` | Model invocation |
| Intent detection | `IntentDetectionComponent`, `IntentDetectionCompConfig` | Intent classification |
| Questioning | `QuestionerComponent`, `QuestionerConfig`, `FieldInfo` | Collect required fields |
| Knowledge retrieval | `KnowledgeRetrievalComponent`, `KnowledgeRetrievalCompConfig`, `ComponentKBConfig` | Injected retrieval |
| Tool | `ToolComponent`, `ToolComponentConfig` | Tool invocation |
| HTTP | `HTTPRequestComponent`, `HttpComponentConfig` | HTTP requests, authentication, retry, and response handling |

LLM components also require the selected model provider. Tool components use instances from the `tools` facade. Knowledge retrieval uses an injected backend. Internal Loop, Memory, and SubWorkflow implementations are not exported by the current `workflow` root facade; Python deep import paths do not apply.

`ExpressionCondition::evaluate_variables(&variables)` evaluates a `serde_json::Map<String, Value>` and returns `Result<bool, BaseError>`. For `${speed}`, the full placeholder key takes precedence over `speed`. Missing variables resolve to null. An empty expression returns true. Syntax and evaluation errors return `BaseError`.

[Component contracts](components.md) · [Back to components overview](../components.README.md)
