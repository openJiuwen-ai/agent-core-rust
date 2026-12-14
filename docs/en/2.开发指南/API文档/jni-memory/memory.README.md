# memory (memory-only AAR binding)

Java facade: `com.openjiuwen.memory`. Native implementation: `crates/ffi/jni-memory` (standalone cdylib `libjiuwen_memory_jni.so`, artifact `memory-core-rust-<version>.aar`). This module is the memory-only counterpart of the [jni (mainline binding)](../../jni/memory.README.md): it ships only the long-term memory public API, with the feature face pinned since 0.2.0 to a single knife — `memory-longterm-lite` (the fast-path lite engine, never `full`). Package and library names are isolated from the mainline AAR, so both can coexist in one app.

## Interface list

| Interface | Description |
| --- | --- |
| [LongTermMemoryLite](memory/long_term_memory.md) | Lite engine lifecycle: creation (host-storage mode), write (fast path, zero model calls), recall (K-V lookup + sentence vectors), record update/delete |
| [K-V rule fast path](memory/long_term_memory.md#kv-rule-fast-path) | Write-side rule short-circuit (directive gating + dictionary rule extraction, zero model calls), sentence composition, and sentence-vector recall |
| [KvQueryFuser](memory/long_term_memory.md#kvqueryfuser-recall-fusion-rewrite) | Recall query fusion (`KvQueryFuser.fuse` pure function) |
| [JniEmbeddingProvider](memory/long_term_memory.md#construction-and-backends) | Host embedding callback registration (backs `hostEmbedding`; the registry is isolated inside this AAR's `.so`) |
| [MemoryStorageAdapter](memory/long_term_memory.md#triple-record-channel-contract-v3) | Host-storage contract v3 (the triple-record channel + KV channel; record sections drop `scope_id`, KV and message sections unchanged) |

For the native Rust core and feature boundaries see the [Rust memory module](../core/memory.README.md); for the full mainline binding (agent / rail integration) see the [jni memory module](../jni/memory.README.md).

[Back to API navigation](../Readme.md) · [中文](../../../../zh/2.开发指南/API文档/jni-memory/memory.README.md)
