# com.openjiuwen.memory.LongTermMemory

[Module overview](../memory.README.md) · [中文](../../../../../zh/2.开发指南/API文档/jni-memory/memory/long_term_memory.md)

This page documents the long-term memory API of the memory-only AAR (`memory-core-rust`). Method signatures are kept identical to the mainline [`com.openjiuwen.core.memory.LongTermMemory`](../../jni/memory/long_term_memory.md); the only differences are listed under "Differences from the mainline facade" below. Native Rust backend injection and construction are covered by the [Rust long-term memory API](../../core/memory/long_term_memory.md).

## Construction and backends

Entry point: `com.openjiuwen.memory.LongTermMemory`, implementing `AutoCloseable`.

- `fromJson(modelClientJson, modelRequestJson, memoryJson)` — the JSON entry. `backend` defaults to `sqlite` and also accepts `in_memory` / `in-memory`; the SQLite backend requires a non-blank `sqlite_path`. The model client JSON must contain `client_id`, `client_provider`, `api_key`, `api_base` (fully isomorphic to the mainline `fromJson`).
- `builder()` — two backends: `sqlitePath(path)` and `inMemory()` (last call wins), or `storage(adapter, options)` for the host-storage mode; `model(modelClientJson, modelRequestJson)` takes **JSON strings** (this bridge does not ship the mainline `ModelClientConfig` / `ModelRequestConfig` schema classes); `embedding(modelName, baseUrl, apiKey, dimension)` is optional and **always available** (the feature face pins `store-net`; there is no mainline profile trimming here).
- `hostEmbedding(providerId)` — optional: uses a host-registered on-device / self-managed HTTP embedding callback; mutually exclusive with `embedding(...)` (setting both throws `IllegalArgumentException`). The callback must first be registered through this AAR's `com.openjiuwen.memory.JniEmbeddingProvider.register(providerId, dimension, callback)` — **the registry lives inside `libjiuwen_memory_jni.so`**, so registrations made with the mainline `com.openjiuwen.jni.JniEmbeddingProvider` are invisible to this bridge (dual-AAR apps register with each AAR separately; the provider id may be reused). The callback protocol matches the mainline: request `{"texts":["..."],"batch_size":null}`, success `{"embeddings":[[...],...]}`, failure `{"error":"..."}`; vector dimensions must match the registered value; the callback runs synchronously on a blocking thread — never hop to the UI thread to wait for it.
- Host model callback `JniModelProvider.register(clientId, callback)` — optional: routes the memory extraction model to on-device / self-managed inference (e.g. on-device MNN) instead of HTTP model calls. The callback must be registered through this AAR's `com.openjiuwen.memory.JniModelProvider.register(clientId, callback)` **before** creating the `LongTermMemory` — the registry likewise lives inside `libjiuwen_memory_jni.so`, so registrations made with the mainline `com.openjiuwen.jni.JniModelProvider` are invisible to this bridge (dual-AAR apps register with each AAR separately; the client id may be reused). The model client JSON uses `"client_provider":"Custom"` + `"client_id":"<registered id>"` (`api_key` / `api_base` may be empty strings); the native side resolves by client id at creation time, so an unregistered id fails the creation immediately. The callback protocol matches the mainline: request is a `CustomModelRequest` JSON (carrying `call_id`/`model`/`messages`/`tools`/`config`/`stream`/`timeout_ms`), success returns an `AssistantMessage` JSON, failure returns `{"error":"..."}`; the callback runs synchronously on a blocking thread and may block for seconds.
- Runtime dependency: consumers supply `com.google.code.gson:gson:2.11.0` themselves (a locally consumed AAR carries no transitive dependencies).

## Instance methods and native operations

`userId` and `scopeId` are required in the table below; every instance method is `synchronized`. Request fields use snake_case and are dispatched through the low-level `JniLongTermMemory.operate(memoryId, requestJson)`.

| Java method | JNI `operation` | Return value and semantics |
| --- | --- | --- |
| `searchMemory(query, userId, scopeId, limit)` | — (`search`) | `Map<String,Object>`, aggregate recall: variables + total + semantic hits |
| `searchUserMemory(query, userId, scopeId, limit, threshold)` | `search_user_mem` | `List<Map<String,Object>>`, non-summary fragments |
| `searchHistorySummary(query, userId, scopeId, limit, threshold)` | `search_user_history_summary` | `List<Map<String,Object>>`, summaries |
| `listMemories(userId, scopeId, pageSize, pageIndex, memoryType)` | `get_user_mem_by_page` | `List<Map<String,Object>>`, pages start at 1; `null` type disables filtering |
| `userMemoryTotal(userId, scopeId)` | `user_mem_total_num` | `int`, counts user-profile fragments only; overflow throws `ArithmeticException` |
| `getVariables(userId, scopeId, names)` | `get_variables` | `Map<String,Object>`; `names=null` means all; explicitly requested missing variables keep the key with a null value |
| `updateVariables(userId, scopeId, values)` | `update_variables` | `void`, updates existing variables only, never creates |
| `deleteVariables(userId, scopeId, names)` | `delete_variables` | `void`, deletes by name |
| `updateMemory(memId, userId, scopeId, content)` | `update_mem_by_id` | `void`, no-op for a missing id |
| `deleteMemory(memId, userId, scopeId)` | `delete_mem_by_id` | `void`, deletes one memory |
| `deleteUserMemory(userId, scopeId)` | `delete_mem_by_user_id` | `void`, deletes the user's memories in the scope |
| `deleteScopeMemory(scopeId)` | `delete_mem_by_scope` | `void`, deletes every user's memories in the scope |
| `recentMessages(userId, scopeId, sessionId, limit)` | `get_recent_messages` | `List<Map<String,Object>>`, recent messages in chronological order |
| `deleteMessages(userId, scopeId)` | `delete_messages_by_user_and_scope` | `void`, removes message history across sessions |
| `addMessages(messages, agentConfig, userId, scopeId, sessionId, timestamp, generateMemory, historyMessageCount)` | `add_messages_full` | `Map<String,Object>`, generation result; `timestamp` is a nullable `Instant` |
| `setScopeConfig(scopeId, config)` | `set_scope_config` | `void`, stores the scope config |
| `getScopeConfig(scopeId)` | `get_scope_config` | `Map<String,Object>` or `null`, redacted config |
| `deleteScopeConfig(scopeId)` | `delete_scope_config` | `void`, deletes the config and clears the cache |

`memoryType` values and field conventions (`mem_id`/`content`/`type`/`timestamp`; search items carry `mem_info` + `score`) match the mainline — see the [mainline page](../../jni/memory/long_term_memory.md).

## Parameters, errors, and lifecycle

- `scopeId` must be non-blank, contain no `/`, and be at most 128 Unicode code points; `userId`, `sessionId`, `memId` must be non-blank. Retrieval counts and page sizes are in `1..1000`; pages start at 1; `threshold` must be finite.
- `historyMessageCount >= 0`; `messages` is a list of objects matching the Rust `BaseMessage` structure, each with a string `role`; `agentConfig=null` uses defaults; `timestamp=null` uses the core default, non-null values are passed as RFC 3339.
- Without an `embedding(...)` / `hostEmbedding(...)`, both vector searches validate input and return empty lists; variables, message history, config, and non-vector management operations are unaffected.
- `getScopeConfig` recursively removes `api_key`, `apiKey`, `authorization`, `Authorization`.
- Parameter errors throw `IllegalArgumentException`; calls after close and native errors throw `IllegalStateException` (message carries the native error code). `close()` is idempotent and only releases the Java handle — SQLite data is not deleted.
- Instance calls on the same Java object are serialized; on Android, create and invoke on worker threads.

## Differences from the mainline facade

| Aspect | Mainline (`com.openjiuwen.core.memory`) | This bridge (`com.openjiuwen.memory`) |
| --- | --- | --- |
| `Builder.model(...)` form | typed `ModelClientConfig` / `ModelRequestConfig` objects | **JSON strings** (isomorphic to `fromJson`) |
| `Builder.hostEmbedding(...)` (host callback embedding) | supported (`com.openjiuwen.jni.JniEmbeddingProvider`) | **supported** (`com.openjiuwen.memory.JniEmbeddingProvider`; the registry is isolated per `.so` — dual-AAR apps register with each AAR separately) |
| Host-callback extraction model (`client_provider: "Custom"`) | supported (`com.openjiuwen.jni.JniModelProvider`) | **supported** (`com.openjiuwen.memory.JniModelProvider`; the registry is isolated per `.so` — dual-AAR apps register with each AAR separately) |
| `Builder.embedding(...)` availability | trimmed per `l1/l2/full` profile | **always available** (feature face pins `store-net`) |
| Capabilities | full set (agent / workflow / a2a / mcp / rail integration) | long-term memory public API only |
| `.so` / packages | `libjiuwenrust_jni.so` / `com.openjiuwen.jni` etc. | `libjiuwen_memory_jni.so` / `com.openjiuwen.memory` (both AARs can coexist in one app) |

## Verification entry points

- Rust parameter validation and operation dispatch: unit tests in `crates/ffi/jni-memory/src/long_term_memory.rs` / `agent_memory.rs` / `host_storage.rs` / `host_embedding.rs` / `host_model.rs` (`cargo test -p openjiuwen-memory-jni`, 28 tests).
- Desktop JVM end-to-end smoke: write → read-back → recall → delete → in-memory → scope config → reject-after-close (9 steps, no network).
- On-device entry: `MemoryOnlyVerificationActivity` in the demo project `Jiuwen-BBP/mock_services/memory_demo` (dual-AAR coexistence with the mainline).

AAR assembly: `sh crates/ffi/jni-memory/scripts/android/assemble-aar.sh` (requires `ANDROID_NDK_HOME`; output lands in `crates/ffi/jni-memory/target/android-dist/`).
