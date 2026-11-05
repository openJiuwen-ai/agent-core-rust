# memory (Java/JNI)

Java facade: `com.openjiuwen.core.memory`; JNI implementation: `crates/ffi/jni/src/long_term_memory.rs`. Java objects manage native memory handles and expose construction, retrieval, memory management, message history, and scope configuration.

## Types and interfaces

| API | Description |
| --- | --- |
| [LongTermMemory](memory/long_term_memory.md) | Backends, public methods, arguments, returns, errors, lifecycle, and JSON entry |

For native Rust dependency injection and feature requirements, see the [Rust memory module](../core/memory.README.md).

[Back to API index](../Readme.md) · [简体中文](../../../../zh/2.开发指南/API文档/jni/memory.README.md)
