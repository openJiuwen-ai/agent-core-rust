# model

[Back to the Python binding overview](../py.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/model/` (`base.py`, `types.py`, `__init__.py`), Rust bindings `crates/ffi/py/src/model.rs` and `crates/ffi/py/src/model_bridge.rs`.

**Types / functions**:

| API | Purpose |
| --- | --- |
| [Model](model/model.md) | Model invoke and stream |
| [BaseModelClient](model/base_model_client.md) | Custom model clients and registration |
| [Message types](model/messages.md) | `UserMessage` / `AssistantMessage` / `ToolMessage` / `SystemMessage` / `AssistantMessageChunk` / `ToolCall` / `UsageMetadata` |
| [Config types](model/configs.md) | `ModelClientConfig` / `ModelRequestConfig` |

**Custom client routing**: the core `models-custom` SPI registers its factory only under `provider_name = "Custom"` and looks handlers up by `client_id`. The binding keeps a resettable routing table and explicitly maps `(client_provider, client_id)` to `("Custom", key)`; resolution order is exact name → `llm_{provider}` → `_{provider}` suffix.
