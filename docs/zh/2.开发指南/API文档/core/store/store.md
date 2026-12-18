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

## 按前缀遍历键

`BaseKVStore::visit_key_batches(prefix, visit)` 按字面前缀分批传递键名。回调返回 `Ok(true)` 继续、`Ok(false)` 提前停止，出错立即返回错误。实现应在调用回调前释放存储锁，使回调可以删除当前批次。已执行的删除不会自动回滚。并发写入的可见性取决于后端。

检查点查询和释放使用这个接口。SQLite 和进程内 KV 按键排序分页，每批最多 512 个键。Redis 适配器通过现有 `RedisClient::scan` 一次取得匹配键名，再分批传递，不逐键获取值。未覆盖该方法的旧适配器会回退到 `get_by_prefix`，仍会加载匹配值。

## SQLite 连接行为

`store::kv::sqlite::SqliteKVStore::new(db_path)` 与 `store::SqliteDbStore::open(path)` 需要 `store-sqlite`。两者在打开连接时设置 5 秒 `busy_timeout`，让遇到数据库锁的写入等待；超过等待时间仍可能返回锁错误。构造还会尝试启用 WAL；数据库不支持 WAL 或切换失败时记录日志并保留当前日志模式，内存数据库可继续使用。连接、超时配置、建表等其他初始化错误仍按各自的 `StoreError` / `BaseError` 返回。
