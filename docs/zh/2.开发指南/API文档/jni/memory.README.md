# memory（Java/JNI）

Java 门面：`com.openjiuwen.core.memory`；JNI 实现：`crates/ffi/jni/src/long_term_memory.rs`。本模块通过 Java 对象管理原生记忆句柄，提供长期记忆构建、检索、管理、消息历史和 scope 配置接口。

## 类型与接口

| 接口 | 说明 |
| --- | --- |
| [LongTermMemory](memory/long_term_memory.md) | 后端选择、公开方法、参数、返回值、错误、生命周期和 JSON 入口 |

原生 Rust 的后端注入和 feature 条件见 [Rust memory 模块](../core/memory.README.md)。

[返回 API 总入口](../Readme.md) · [English](../../../../en/2.开发指南/API文档/jni/memory.README.md)
