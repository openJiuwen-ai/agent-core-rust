# com.openjiuwen.core.memory.LongTermMemory

[Module overview](../memory.README.md) · [简体中文](../../../../../zh/2.开发指南/API文档/jni/memory/long_term_memory.md)

This page covers Java/JNI long-term memory. Native Rust dependency injection and construction are documented in the [Rust long-term memory reference](../../core/memory/long_term_memory.md).

## Construction and backends

The high-level entry is `com.openjiuwen.core.memory.LongTermMemory`, implementing `AutoCloseable`. Existing `builder()`, `fromJson(...)`, `searchMemory(...)`, `nativeHandle()`, `isClosed()`, and `close()` remain available.

New `Builder.inMemory()` uses process-local KV, vector index, and SQL message storage. Data disappears when the last native reference is released. `sqlitePath(path)` selects SQLite; variables and messages can be read after reopening the same path. The last backend selection wins. The vector index belongs to the current engine and does not promise persistent retrieval after reopening or restarting. The aggregate search response exposes this as `vector_index_persistence=process` and `vector_index_lifetime=memory_engine`.

Both backends require `model(client, request)`; `embedding(...)` is optional. In `fromJson`, `backend` defaults to `sqlite` and also accepts `in_memory` or `in-memory`. SQLite requires a nonblank `sqlite_path`. Raw model-client JSON requires `client_id`, `client_provider`, `api_key`, and `api_base`; prefer Java's `ModelClientConfig.builder()`.

Android includes `LongTermMemory` in `cockipt_device` and standard `l1/l2/full`.
`Builder.embedding(...)` (built-in HTTP / `store-net`) is available only in standard
`l1/l2/full`; the device profile excludes that method and rejects that HTTP embedding
in JSON with a native configuration error, converted to `IllegalStateException`.
Device and standard profiles can inject a host callback with
`JniEmbeddingProvider.register(providerId, dimension, callback)` and
`Builder.hostEmbedding(providerId)`; `host_embedding` and network `embedding` are mutually exclusive.
SQLite variables, messages and operations without vectors remain available; see
the search semantics below and the [JNI profile guide](../../../../../architecture/rust编译特性与功能裁剪/en/JNI编译特性与功能裁剪.md).

## Instance methods and native operations

User and scope identifiers are required where applicable. All new instance methods are `synchronized`; JSON request fields use snake_case.

| Java method | JNI `operation` | Return and semantics |
| --- | --- | --- |
| `searchUserMemory(query, userId, scopeId, limit, threshold)` | `search_user_mem` | `List<Map<String,Object>>`; searches non-summary memories |
| `searchHistorySummary(query, userId, scopeId, limit, threshold)` | `search_user_history_summary` | `List<Map<String,Object>>`; searches summaries |
| `listMemories(userId, scopeId, pageSize, pageIndex, memoryType)` | `get_user_mem_by_page` | `List<Map<String,Object>>`; pages start at 1; null type disables filtering |
| `userMemoryTotal(userId, scopeId)` | `user_mem_total_num` | `int`; counts user-profile fragments only; overflow throws `ArithmeticException` |
| `getVariables(userId, scopeId, names)` | `get_variables` | `Map<String,Object>`; null names selects all; explicitly requested missing names remain present with null values |
| `updateVariables(userId, scopeId, values)` | `update_variables` | `void`; updates existing variables without inserting missing ones |
| `deleteVariables(userId, scopeId, names)` | `delete_variables` | `void`; deletes by name |
| `updateMemory(memId, userId, scopeId, content)` | `update_mem_by_id` | `void`; missing IDs are a no-op |
| `deleteMemory(memId, userId, scopeId)` | `delete_mem_by_id` | `void`; deletes the specified memory |
| `deleteUserMemory(userId, scopeId)` | `delete_mem_by_user_id` | `void`; deletes a user's memories in a scope |
| `deleteScopeMemory(scopeId)` | `delete_mem_by_scope` | `void`; deletes memories across users in a scope |
| `recentMessages(userId, scopeId, sessionId, limit)` | `get_recent_messages` | `List<Map<String,Object>>`; recent messages in chronological order |
| `deleteMessages(userId, scopeId)` | `delete_messages_by_user_and_scope` | `void`; deletes message history across sessions |
| `addMessages(messages, agentConfig, userId, scopeId, sessionId, timestamp, generateMemory, historyMessageCount)` | `add_messages_full` | `Map<String,Object>` generation result; timestamp is a nullable `Instant` |
| `setScopeConfig(scopeId, config)` | `set_scope_config` | `void`; saves scope configuration |
| `getScopeConfig(scopeId)` | `get_scope_config` | `Map<String,Object>` or null; returns redacted configuration |
| `deleteScopeConfig(scopeId)` | `delete_scope_config` | `void`; deletes configuration and clears its cache |

Memory types use `user_profile`, `semantic_memory`, `episodic_memory`, `variable`, `summary`, or `unknown`; actual results depend on the corresponding storage manager's supported types. Memory items retain the `MemInfo` fields `mem_id`, `content`, `type`, and `timestamp`. Search results retain the `MemResult` shape containing `mem_info` and `score`.

## Validation, errors, and lifecycle

- `scopeId` must be nonblank, contain no `/`, and have at most 128 Unicode code points. Applicable user, session, and memory IDs must be nonblank.
- Search/message limits and page sizes are `1..1000`; page indices start at 1. Thresholds must be finite. JNI also rejects integer overflow in page offsets.
- `historyMessageCount >= 0`. Message objects must follow Rust `BaseMessage`, including a string `role`. Null agent configuration uses defaults; a null timestamp uses core's default time, while non-null timestamps cross JNI as RFC 3339.
- Without embedding, both vector searches validate inputs and return empty lists. Variables, message history, scope configuration, and operations not requiring vectors remain usable. Generation requires a working model and the backends needed by the selected memory types.
- `getScopeConfig` recursively removes `api_key`, `apiKey`, `authorization`, and `Authorization`. Do not overwrite a complete secret-bearing configuration with this redacted view.
- Java parameter errors throw `IllegalArgumentException`; closed handles and native errors throw `IllegalStateException`. `close()` is idempotent, releases only the Java handle, and does not delete SQLite data. Agents already retaining an independent native `Arc` remain usable.
- Calls on a Java instance are serialized. JNI clones `Arc` under the registry lock and releases the lock before asynchronous work. On Android, construct and invoke memory on a worker thread.

## JSON entry and compatibility

New low-level method `JniLongTermMemory.operate(String memoryId, String requestJson)` returns a JSON string. Requests contain `operation` (also accepted as `op`) and operation-specific fields:

```json
{"operation":"get_recent_messages","user_id":"user-1","scope_id":"scope-1","session_id":"session-1","num":10}
```

Reads return an array, object, number, or null directly. Writes return an object containing `updated` or `deleted`; `add_messages_full` returns a generation result object. Native failures retain the error-object format with `result_type: "error"`, which the high-level wrapper converts to exceptions. Omitted low-level search count/threshold default to `10`/`0.0`; page size/index default to `10`/`1`; generation defaults to `true` and history size to `10`.

The original `create/search/destroy` signatures remain unchanged and are registered before the optional `operate` method. An older Java SDK without `operate` can still load the new native library. New Java methods require a matching new native library.

## Validation entry points

- JNI validation, timestamps, handles, and message persistence: unit tests in `crates/ffi/jni/src/long_term_memory.rs`.
- Native Java round trips, isolation, SQLite reopening, and lifecycle: `LongTermMemoryApiTest`; old SDK registration: `LegacyLongTermMemoryJniApiTest`.

Build the native library with `cargo build --locked -p openjiuwen-jni` before running Java tests from `crates/ffi/jni` with JDK 21 and Maven. Set `-Dnative.target.dir=<actual Cargo debug output directory>`. Model generation and real embedding services require separate service integration tests.
