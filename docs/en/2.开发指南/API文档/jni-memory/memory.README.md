# memory (memory-only AAR binding)

Java facade: `com.openjiuwen.memory`. Native implementation: `crates/ffi/jni-memory` (standalone cdylib `libjiuwen_memory_jni.so`, artifact `memory-core-rust-<version>.aar`). This module is the memory-only counterpart of the [jni (mainline binding)](../../jni/memory.README.md): it ships only the long-term memory public API, with the feature face pinned to five knives — `memory-longterm, store-sqlite, store-net, models-openai, models-custom` (never `full`). Package and library names are isolated from the mainline AAR, so both can coexist in one app.

## Interface list

| Interface | Description |
| --- | --- |
| [LongTermMemory](memory/long_term_memory.md) | Create, write, recall, manage, and lifecycle; JSON/Builder dual entry points |
| [K-V rule fast path](memory/long_term_memory.md#kv-rule-fast-path) | Write-side rule short-circuit (directive gating + dictionary rule extraction, zero model calls) and recall query fusion (`KvQueryFuser.fuse` pure function) |
| [JniEmbeddingProvider](memory/long_term_memory.md#construction-and-backends) | Host embedding callback registration (backs `hostEmbedding`; the registry is isolated inside this AAR's `.so`) |
| [JniModelProvider](memory/long_term_memory.md#construction-and-backends) | Host model client callback registration (backs the `client_provider: "Custom"` extraction model; the registry is isolated inside this AAR's `.so`) |

For the native Rust core and feature boundaries see the [Rust memory module](../core/memory.README.md); for the full mainline binding (agent / rail integration) see the [jni memory module](../jni/memory.README.md).

[Back to API navigation](../Readme.md) · [中文](../../../../zh/2.开发指南/API文档/jni-memory/memory.README.md)
