# memory

源码门面：`crates/core/src/memory.rs`。记忆模块是存储 SPI 和 Agent/Workflow 能力之间的编排层，公开子模块按后端能力拆分。

**feature**：根契约始终存在；各记忆引擎按 `memory-*` 提供

**类型 / trait / 子模块**：

| 接口 | 说明 |
| --- | --- |
| [long_term / graph / lite / external](memory/memory.md) | 模块核心接口、使用约束和样例 |
| [LongTermMemory / LongTermMemoryBuilder](memory/long_term_memory.md) | 后端注入、构建方法、存储 SPI、消息历史语义和完整样例 |

[返回 core 总览](../core.README.md)

### 独立长期记忆 Lite

显式启用 `memory-longterm-lite` 后，可通过 `openjiuwen_core::memory::long_term_memory_lite` 使用 `LongTermMemoryLite`。宿主实现 `HostMemoryStorage` v3，构建时可选注册 `Embedding`。写入使用 `write_with_records`，非空记录优先，空记录列表时从请求消息抽取。召回、修改和删除分别使用 `recall`、`update_record` 和 `delete_records`。不同用户按 `user_id` 隔离。宿主存储失败时接口返回错误。
