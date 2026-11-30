# models

Facade: `crates/core/src/models.rs`. The former `foundation::llm` surface was merged here; external Rust paths use `openjiuwen_core::models`.

**Features**: Core types are always present; providers follow feature gates

**Types / traits / submodules**:

| API | Description |
| --- | --- |
| [Model / ModelClientConfig / BaseModelClient](models/model.md) | Core interfaces, usage contracts, and examples |
| [BaseMessage / AssistantMessage](models/message.md) | Messages and streaming chunks |
| [prompt](models/prompt.README.md) | Prompt templates |

[Back to core overview](../core.README.md)
