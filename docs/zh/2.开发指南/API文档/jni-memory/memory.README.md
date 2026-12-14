# memory（memory 专属 AAR 绑定）

Java 门面：`com.openjiuwen.memory`。原生实现：`crates/ffi/jni-memory`（独立 cdylib `libjiuwen_memory_jni.so`，产物 `memory-core-rust-<version>.aar`）。本模块是 [jni（主线绑定）](../jni/memory.README.md)的 memory 专属对位：只携带长期记忆公共 API，feature 面 0.2.0 起固定为 `memory-longterm-lite` 单刀（快链路精简引擎，不钉 `full`），与主线 AAR 包名/库名互相隔离、可同 App 共存。

## 接口清单

| 接口 | 说明 |
| --- | --- |
| [LongTermMemoryLite](memory/long_term_memory.md) | lite 引擎的创建（宿主存储模式）、写入（快链路零模型）、召回（K-V 直查 + 句子向量）、记录改删与生命周期 |
| [K-V 规则快链路](memory/long_term_memory.md#kv-规则快链路) | 写入侧规则短路（指令门控 + 词典规则抽取，零模型）、拼句与句子向量召回 |
| [KvQueryFuser](memory/long_term_memory.md#kvqueryfuser召回融合改写) | 召回融合改写（`KvQueryFuser.fuse` 纯函数） |
| [JniEmbeddingProvider](memory/long_term_memory.md#构建与后端) | 宿主 embedding 回调注册（`hostEmbedding` 的回调面，注册表随本 AAR 的 `.so` 隔离） |
| [MemoryStorageAdapter](memory/long_term_memory.md#三元组记录通道契约-v3) | 宿主存储契约 v3（三元组记录通道 + KV 通道；记录段去 `scope_id`，KV 与消息段形状不变） |

原生 Rust 的核心注释与 feature 边界见 [Rust memory 模块](../core/memory.README.md)；主线全量绑定（agent / rail 集成路径）见 [jni memory 模块](../jni/memory.README.md)。

[返回 API 导航](../Readme.md) · [English](../../../../en/2.开发指南/API文档/jni-memory/memory.README.md)
