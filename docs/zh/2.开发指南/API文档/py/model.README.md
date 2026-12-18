# model

[返回 Python 绑定总览](../py.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/model/`（`base.py`、`types.py`、`__init__.py`），Rust 绑定 `crates/ffi/py/src/model.rs` 与 `crates/ffi/py/src/model_bridge.rs`。

**类型 / 函数**：

| 接口 | 说明 |
| --- | --- |
| [Model](model/model.md) | 模型调用与流式 |
| [BaseModelClient](model/base_model_client.md) | 自定义模型客户端与注册 |
| [消息类型](model/messages.md) | `UserMessage` / `AssistantMessage` / `ToolMessage` / `SystemMessage` / `AssistantMessageChunk` / `ToolCall` / `UsageMetadata` |
| [配置类型](model/configs.md) | `ModelClientConfig` / `ModelRequestConfig` |

**自定义客户端路由**：core 的 `models-custom` SPI 只在 `provider_name = "Custom"` 下注册工厂并按 `client_id` 查 handler；绑定层维护可重置路由表，把 `(client_provider, client_id)` 显式映射到 `("Custom", key)`，解析顺序为精确名 → `llm_{provider}` → `_{provider}` 后缀。
