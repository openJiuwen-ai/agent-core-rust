# openjiuwen_core::memory::long_term

[Module overview](../memory.README.md) · [简体中文](../../../../../zh/2.开发指南/API文档/core/memory/long_term_memory.md)

This page covers native Rust long-term memory. Java/JNI construction, operations, and lifecycle are documented in the [Java/JNI long-term memory reference](../../jni/memory/long_term_memory.md). Consult the respective bindings for Python, NAPI, and C ABI support.

## Construction and public paths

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

## Storage SPI facade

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

## Example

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

## Message history semantics

The existing `add_messages_full(AddMessagesRequest)` requires a nonnegative `gen_mem_with_history_msg_num`. Negative values fail before writes or generation. Zero skips history retrieval instead of calling the positive-only recent-message query with zero. The history window only controls generation context; `gen_mem=false` still saves incoming messages.

## Validation entry points

- External Rust callers and SPI: `crates/core/tests/long_term_public_api.rs`.
- Compatibility and layers: `legacy_public_api`, `arch_memory_layers`, and `arch_store_layers`.

Model generation and real embedding services require separate service integration tests.
