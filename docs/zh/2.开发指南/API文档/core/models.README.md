# models

源码门面：`crates/core/src/models.rs`。原 `foundation::llm` 已合并到此模块；外部路径统一为 `openjiuwen_core::models`。

**feature**：核心类型始终存在；Provider 按 feature 提供

**类型 / trait / 子模块**：

| 接口 | 说明 |
| --- | --- |
| [Model / ModelClientConfig / BaseModelClient](models/model.md) | 模块核心接口、使用约束和样例 |
| [BaseMessage / AssistantMessage](models/message.md) | 消息与流式分块 |
| [prompt](models/prompt.README.md) | 提示词模板 |

[返回 core 总览](../core.README.md)
