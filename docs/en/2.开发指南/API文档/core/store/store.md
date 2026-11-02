# openjiuwen_core::store

[Module overview](../store.README.md)

Facade: `crates/core/src/store.rs`. Store groups storage SPIs and default backends for injection into Session, Memory, A2A, and Workflow.

| Capability | Public API | Backend feature |
| --- | --- | --- |
| KV | `BaseKVStore`, `KvOp`, `KvPipelineExecutor`, `KvStorePipeline`, `RedisValue`, `StoreError` | Core interface is always present; Redis implementation requires `store-redis` |
| DB | `BaseDbStore`, `DbRow`, `DbStatement`, `DbValue`, `SqliteDbStore` | Core interface is always present; SQLite requires `store-sqlite` |
| Memory index | `BaseMemoryIndex`, `MemoryDoc`, `MemoryIndexListRequest`, `MemoryIndexSearchRequest`, `SimpleMemoryIndex`, `StorageCodec` | Root exports are always present |
| Message | `BaseMessageStore`, `MessageAdd`, `MessageFilter`, `MessageMetadata` | Root exports are always present |
| Vector | `BaseVectorStore`, `CollectionSchema`, `FieldSchema`, `InMemoryVectorStore`, `VectorDataType`, `VectorSearchRequest`, `VectorSearchResult` | Root exports are always present |
| Embedding | `Embedding`, `EmbeddingConfig`, `OpenAiCompatibleEmbedding` | Trait/config are always present; HTTP implementation requires `store-net` |
| Checkpoint | Checkpointer, snapshots, and default implementations under `store::checkpoint` | Module is always present; persistence backend follows its feature settings |

Except for `checkpoint` and `kv`, most implementation directories are `pub(crate)`. Use the listed traits, DTOs, and default implementations from external code.

## Injection

Storage traits are commonly injected into builders as `Arc<dyn ...>`. Default implementations suit single-process use and tests: vector and some checkpoint implementations are in-memory and do not preserve a full index across restarts. Choose SQLite, Redis, or network backends when persistence is needed, and manage their connections.

```rust
use openjiuwen_core::store::{BaseMemoryIndex, InMemoryVectorStore};

fn accepts_store<I: BaseMemoryIndex + ?Sized>(_index: &I) {
    let _ = InMemoryVectorStore::new();
}
```

Storage errors use `StoreError` or `BaseError`. Preserve the original error context, especially for Redis, SQLite, and remote Embedding timeouts or connection failures.

## SQLite connections

`store::kv::sqlite::SqliteKVStore::new(db_path)` and `store::SqliteDbStore::open(path)` require `store-sqlite`. Both configure a 5-second `busy_timeout` when opening a connection, allowing writes to wait for database locks; lock errors can still occur after the timeout. They also attempt to enable WAL. Unsupported modes or a failed WAL switch are logged and leave the current journal mode in use, including for in-memory databases. Other connection, timeout configuration, and schema initialization errors still return the corresponding `StoreError` / `BaseError`.
