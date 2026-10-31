# Long-term memory public API

This document covers the native Rust and Java/JNI long-term memory APIs. Rust dependency injection does not automatically expose equivalent Python, NAPI, or C ABI methods. Consult each binding for its supported surface. [简体中文](../../../zh/2.开发指南/API文档/LongTermMemory.md)

## 1. Rust construction and public paths

Import `openjiuwen_core::memory::long_term::{LongTermMemory, LongTermMemoryBuilder}`. Enable `memory-longterm`; additionally enable `store-sqlite` for `SqliteDbStore`. Both are included in the default features.

| Method | Argument | Behavior |
| --- | --- | --- |
| `LongTermMemory::builder()` | None | Returns a new `LongTermMemoryBuilder` |
| `kv_store(...)` | `Arc<dyn BaseKVStore>` | Required KV backend |
| `memory_index(...)` | `Arc<dyn BaseMemoryIndex>` | Required memory index |
| `model(...)` | `Model` | Default extraction model; configuration is an alternative |
| `embedding(...)` | `Arc<dyn Embedding>` | Optional default embedding service |
| `db_store(...)` | `Arc<dyn BaseDbStore>` | Optional database; without it, scope/user mappings use KV |
| `message_store(...)` | `Arc<dyn BaseMessageStore>` | Optional; a database enables the built-in SQL message store if omitted |
| `config(...)` | `MemoryEngineConfig` | Optional engine configuration; otherwise defaults apply |
| `build().await` | None | Consumes the builder and returns `Result<LongTermMemory, BaseError>` |

Without `model(...)`, `MemoryEngineConfig` must contain both `default_model_cfg` and `default_model_client_cfg`. An explicitly supplied model becomes the engine default. Missing dependencies, invalid configuration, and model or storage initialization failures return errors.

Existing staged construction methods, including `new()`, `register_store(...)`, and `set_memory_index(...)`, remain available. `new()` alone does not initialize the backends. The builder configures the index storage codec and injects the default embedding when present. Existing scope-specific model and embedding override rules remain unchanged.

### 1.1 Storage SPI facade

The following items are re-exported from `openjiuwen_core::store`. Implementation modules remain private; applications can implement these traits without referencing internal managers.

| Area | Public items |
| --- | --- |
| DB | `BaseDbStore`, `DbRow`, `DbStatement`, `DbValue`, `SqliteDbStore` (requires `store-sqlite`) |
| KV | `BaseKVStore`, `KvOp`, `KvPipelineExecutor`, `KvStorePipeline`, `RedisValue`, `StoreError` |
| Message | `BaseMessageStore`, `MessageAdd`, `MessageFilter`, `MessageMetadata` |
| MemoryIndex | `BaseMemoryIndex`, `MemoryDoc`, `MemoryIndexListRequest`, `MemoryIndexSearchRequest`, `SimpleMemoryIndex`, `StorageCodec` |
| Vector | `BaseVectorStore`, `CollectionSchema`, `FieldSchema`, `InMemoryVectorStore`, `VectorDataType`, `VectorSearchRequest`, `VectorSearchResult` |

`Embedding`, `EmbeddingConfig`, and `OpenAiCompatibleEmbedding` (gated by `store-net`) were already exported. Existing `store::kv` and `store::checkpoint` paths remain available.

`MemoryEvent`, `MemoryEventPayload`, and `MemoryEventSink` are also importable from `memory::long_term`; `memory::memory_events` remains available. These are additional import paths, not a new event protocol.

### 1.2 Rust example

Run in a Rust 2021 application depending on `openjiuwen-core` with default features and `tokio` with `macros` and `rt-multi-thread`. Set `MODEL_API_KEY`, `MODEL_API_BASE`, and `MODEL_NAME`. The example only constructs the engine and makes no model requests. `SqliteDbStore::new()` supplies an in-memory database for message history.

```rust
use std::sync::Arc;
use openjiuwen_core::memory::long_term::LongTermMemory;
use openjiuwen_core::models::{Model, ModelClientConfig, ModelRequestConfig};
use openjiuwen_core::store::kv::InProcessRedisClient;
use openjiuwen_core::store::{
    BaseKVStore, InMemoryVectorStore, SimpleMemoryIndex, SqliteDbStore,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = ModelClientConfig::new(
        "OpenAI",
        &std::env::var("MODEL_API_KEY")?,
        &std::env::var("MODEL_API_BASE")?,
    );
    let request = ModelRequestConfig::new(&std::env::var("MODEL_NAME")?);
    let model = Model::new(client, Some(request))?;
    let kv: Arc<dyn BaseKVStore> = Arc::new(InProcessRedisClient::new());
    let index = Arc::new(SimpleMemoryIndex::new(
        Arc::clone(&kv),
        Arc::new(InMemoryVectorStore::new()),
    ));
    let _memory = LongTermMemory::builder()
        .kv_store(kv)
        .memory_index(index)
        .db_store(Arc::new(SqliteDbStore::new()))
        .model(model)
        .build()
        .await?;
    Ok(())
}
```

### 1.3 Message history semantics

The existing `add_messages_full(AddMessagesRequest)` requires a nonnegative `gen_mem_with_history_msg_num`. Negative values fail before writes or generation. Zero skips history retrieval instead of calling the positive-only recent-message query with zero. The history window only controls generation context; `gen_mem=false` still saves incoming messages.

## 2. Java/JNI

The high-level entry is `com.openjiuwen.core.memory.LongTermMemory`, implementing `AutoCloseable`. Existing `builder()`, `fromJson(...)`, `searchMemory(...)`, `nativeHandle()`, `isClosed()`, and `close()` remain available.

New `Builder.inMemory()` uses process-local KV, vector index, and SQL message storage. Data disappears when the last native reference is released. `sqlitePath(path)` selects SQLite; variables and messages can be read after reopening the same path. The last backend selection wins. The vector index belongs to the current engine and does not promise persistent retrieval after reopening or restarting. The aggregate search response exposes this as `vector_index_persistence=process` and `vector_index_lifetime=memory_engine`.

Both backends require `model(client, request)`; `embedding(...)` is optional. In `fromJson`, `backend` defaults to `sqlite` and also accepts `in_memory` or `in-memory`. SQLite requires a nonblank `sqlite_path`. Raw model-client JSON requires `client_id`, `client_provider`, `api_key`, and `api_base`; prefer Java's `ModelClientConfig.builder()`.

### 2.1 Added instance methods and native operations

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

### 2.2 Validation, errors, and lifecycle

- `scopeId` must be nonblank, contain no `/`, and have at most 128 Unicode code points. Applicable user, session, and memory IDs must be nonblank.
- Search/message limits and page sizes are `1..1000`; page indices start at 1. Thresholds must be finite. JNI also rejects integer overflow in page offsets.
- `historyMessageCount >= 0`. Message objects must follow Rust `BaseMessage`, including a string `role`. Null agent configuration uses defaults; a null timestamp uses core's default time, while non-null timestamps cross JNI as RFC 3339.
- Without embedding, both vector searches validate inputs and return empty lists. Variables, message history, scope configuration, and operations not requiring vectors remain usable. Generation requires a working model and the backends needed by the selected memory types.
- `getScopeConfig` recursively removes `api_key`, `apiKey`, `authorization`, and `Authorization`. Do not overwrite a complete secret-bearing configuration with this redacted view.
- Java parameter errors throw `IllegalArgumentException`; closed handles and native errors throw `IllegalStateException`. `close()` is idempotent, releases only the Java handle, and does not delete SQLite data. Agents already retaining an independent native `Arc` remain usable.
- Calls on a Java instance are serialized. JNI clones `Arc` under the registry lock and releases the lock before asynchronous work. On Android, construct and invoke memory on a worker thread.

### 2.3 JSON entry and compatibility

New low-level method `JniLongTermMemory.operate(String memoryId, String requestJson)` returns a JSON string. Requests contain `operation` (also accepted as `op`) and operation-specific fields:

```json
{"operation":"get_recent_messages","user_id":"user-1","scope_id":"scope-1","session_id":"session-1","num":10}
```

Reads return an array, object, number, or null directly. Writes return an object containing `updated` or `deleted`; `add_messages_full` returns a generation result object. Native failures retain the error-object format with `result_type: "error"`, which the high-level wrapper converts to exceptions. Omitted low-level search count/threshold default to `10`/`0.0`; page size/index default to `10`/`1`; generation defaults to `true` and history size to `10`.

The original `create/search/destroy` signatures remain unchanged and are registered before the optional `operate` method. An older Java SDK without `operate` can still load the new native library. New Java methods require a matching new native library.

## 3. Validation entry points

- External Rust callers and SPI: `crates/core/tests/long_term_public_api.rs`.
- Compatibility and layers: `legacy_public_api`, `arch_memory_layers`, and `arch_store_layers`.
- JNI validation, timestamps, handles, and message persistence: unit tests in `crates/ffi/jni/src/long_term_memory.rs`.
- Native Java round trips, isolation, SQLite reopening, and lifecycle: `LongTermMemoryApiTest`; old SDK registration: `LegacyLongTermMemoryJniApiTest`.

Build the native library with `cargo build --locked -p openjiuwen-jni` before running Java tests from `crates/ffi/jni` with JDK 21 and Maven. Set `-Dnative.target.dir=<actual Cargo debug output directory>`. Model generation and real embedding services require separate service integration tests.
