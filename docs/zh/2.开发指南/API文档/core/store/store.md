# openjiuwen_core::store

[模块总览](../store.README.md)

源码门面：`crates/core/src/store.rs`。Store 将存储 SPI 和默认后端按能力分组，供 Session、Memory、A2A 和 Workflow 注入。

## 公开面

| 能力 | 公开 API | 后端 feature |
| --- | --- | --- |
| KV | `BaseKVStore`、`KvOp`、`KvPipelineExecutor`、`KvStorePipeline`、`RedisValue`、`StoreError` | 核心接口始终存在；Redis 实现需 `store-redis` |
| DB | `BaseDbStore`、`DbRow`、`DbStatement`、`DbValue`、`SqliteDbStore` | 核心接口始终存在；SQLite 需 `store-sqlite` |
| Memory index | `BaseMemoryIndex`、`MemoryDoc`、`MemoryIndexListRequest`、`MemoryIndexSearchRequest`、`SimpleMemoryIndex`、`StorageCodec` | 根导出始终存在 |
| Message | `BaseMessageStore`、`MessageAdd`、`MessageFilter`、`MessageMetadata` | 根导出始终存在 |
| Vector | `BaseVectorStore`、`CollectionSchema`、`FieldSchema`、`InMemoryVectorStore`、`VectorDataType`、`VectorSearchRequest`、`VectorSearchResult` | 根导出始终存在 |
| Embedding | `Embedding`、`EmbeddingConfig`、`OpenAiCompatibleEmbedding` | Trait/config 始终存在；HTTP 实现需 `store-net` |
| Checkpoint | `store::checkpoint` 下的 Checkpointer、快照和默认实现 | 模块始终存在；持久化后端按其 feature 配置 |

除 `checkpoint` 和 `kv` 外，底层目录大多保持 `pub(crate)`；外部构建应使用本页列出的 trait、DTO 和默认实现。

## 注入原则

存储 trait 通常由 `Arc<dyn ...>` 注入上层 Builder。默认实现适合单机或测试：向量和部分 checkpoint 是进程内实现，重启后不保留完整索引；需要持久化时选择 SQLite、Redis 或网络后端并管理其连接生命周期。

```rust
use openjiuwen_core::store::{BaseMemoryIndex, InMemoryVectorStore};

fn accepts_store<I: BaseMemoryIndex + ?Sized>(_index: &I) {
    let _ = InMemoryVectorStore::new();
}
```

Storage errors 使用 `StoreError` 或 `BaseError`；调用方应保留原始错误上下文，尤其是 Redis、SQLite 和远程 Embedding 的超时/连接失败。

## KV 字面前缀

`BaseKVStore::get_by_prefix` 与 `delete_by_prefix` 按完整的字面前缀匹配。SQLite 直接检查前缀是否位于键名开头，支持中文和内嵌 NUL，前缀查询可同时读取同表中的 TEXT 和 BLOB 值。RedisStore 以首个模式字符之前的部分发起扫描，再校验完整前缀。例如，前缀 `a[1]:` 只匹配以这五个字符开头的键，保留 `a1:x`。前缀以模式字符开头时，适配器可能扫描全部键。

## SQLite 连接行为

`store::kv::sqlite::SqliteKVStore::new(db_path)` 与 `store::SqliteDbStore::open(path)` 需要 `store-sqlite`。两者在打开连接时设置 5 秒 `busy_timeout`，让遇到数据库锁的写入等待；超过等待时间仍可能返回锁错误。构造还会尝试启用 WAL；数据库不支持 WAL 或切换失败时记录日志并保留当前日志模式，内存数据库可继续使用。连接、超时配置、建表等其他初始化错误仍按各自的 `StoreError` / `BaseError` 返回。
