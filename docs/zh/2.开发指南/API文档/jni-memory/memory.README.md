# memory（memory 专属 AAR 绑定）

Java 门面：`com.openjiuwen.memory`。原生实现：`crates/ffi/jni-memory`（独立 cdylib `libjiuwen_memory_jni.so`，产物 `memory-core-rust-<version>.aar`）。本模块是 [jni（主线绑定）](../jni/memory.README.md)的 memory 专属对位：只携带长期记忆公共 API，feature 面固定为 `memory-longterm, store-sqlite, store-net, models-openai, models-custom` 五刀（不钉 `full`），与主线 AAR 包名/库名互相隔离、可同 App 共存。

## 接口清单

| 接口 | 说明 |
| --- | --- |
| [LongTermMemory](memory/long_term_memory.md) | 创建、写入、召回、管理与生命周期；JSON/Builder 双入口 |

原生 Rust 的核心注释与 feature 边界见 [Rust memory 模块](../core/memory.README.md)；主线全量绑定（agent / rail 集成路径）见 [jni memory 模块](../jni/memory.README.md)。

[返回 API 导航](../Readme.md) · [English](../../../../en/2.开发指南/API文档/jni-memory/memory.README.md)
