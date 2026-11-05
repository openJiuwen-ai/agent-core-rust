# openjiuwen_core::memory::long_term

[模块总览](../memory.README.md) · [English](../../../../../en/2.开发指南/API文档/core/memory/long_term_memory.md)

本文说明原生 Rust 的长期记忆接口。Java/JNI 的构建、操作和生命周期见 [Java/JNI 长期记忆接口](../../jni/memory/long_term_memory.md)；Python、NAPI 和 C ABI 以各自绑定为准。

## 构建与公开路径

入口为 `openjiuwen_core::memory::long_term::{LongTermMemory, LongTermMemoryBuilder}`。启用 `memory-longterm`；使用 `SqliteDbStore` 时另外启用 `store-sqlite`。默认 feature 已包含这些能力。

| 方法 | 参数 | 行为 |
| --- | --- | --- |
| `LongTermMemory::builder()` | 无 | 返回新的 `LongTermMemoryBuilder` |
| `kv_store(...)` | `Arc<dyn BaseKVStore>` | 必填，注册 KV 存储 |
| `memory_index(...)` | `Arc<dyn BaseMemoryIndex>` | 必填，注册记忆索引 |
| `model(...)` | `Model` | 设置默认抽取模型；也可通过下述配置提供 |
| `embedding(...)` | `Arc<dyn Embedding>` | 可选，设置默认向量化服务 |
| `db_store(...)` | `Arc<dyn BaseDbStore>` | 可选，注册数据库；省略时 scope/user 映射使用 KV |
| `message_store(...)` | `Arc<dyn BaseMessageStore>` | 可选；未提供但有数据库时创建内置 SQL 消息存储 |
| `config(...)` | `MemoryEngineConfig` | 可选，引擎级配置；省略时使用默认值 |
| `build().await` | 无 | 消费 builder，返回 `Result<LongTermMemory, BaseError>` |

未调用 `model(...)` 时，`MemoryEngineConfig` 必须同时包含 `default_model_cfg` 和 `default_model_client_cfg`。显式传入的模型最终作为引擎默认模型。缺少必需依赖、配置无效、模型或存储初始化失败时，`build` 返回错误。

原有 `LongTermMemory::new()`、`register_store(...)`、`set_memory_index(...)` 等分步装配接口保留；`new()` 本身不会完成后端初始化。builder 会为索引配置存储 codec，并在存在默认 embedding 时将其注入索引。scope 专属模型和 embedding 的覆盖规则保持不变。

## 存储 SPI 门面

以下类型从 `openjiuwen_core::store` 精选导出，内部实现模块继续保持私有。调用方可通过这些 trait 实现自己的后端，不需要依赖内部 manager。

| 分类 | 公开项 |
| --- | --- |
| DB | `BaseDbStore`、`DbRow`、`DbStatement`、`DbValue`、`SqliteDbStore`（需 `store-sqlite`） |
| KV | `BaseKVStore`、`KvOp`、`KvPipelineExecutor`、`KvStorePipeline`、`RedisValue`、`StoreError` |
| Message | `BaseMessageStore`、`MessageAdd`、`MessageFilter`、`MessageMetadata` |
| MemoryIndex | `BaseMemoryIndex`、`MemoryDoc`、`MemoryIndexListRequest`、`MemoryIndexSearchRequest`、`SimpleMemoryIndex`、`StorageCodec` |
| Vector | `BaseVectorStore`、`CollectionSchema`、`FieldSchema`、`InMemoryVectorStore`、`VectorDataType`、`VectorSearchRequest`、`VectorSearchResult` |

`Embedding`、`EmbeddingConfig` 及受 `store-net` 控制的 `OpenAiCompatibleEmbedding` 是既有导出。`store::kv` 和 `store::checkpoint` 的既有公开路径保留。

`MemoryEvent`、`MemoryEventPayload`、`MemoryEventSink` 可从 `memory::long_term` 导入，也保留 `memory::memory_events` 路径；这次只增加便利导出路径，没有新增事件协议。

## 示例

在依赖 `openjiuwen-core`（默认 feature）、`tokio`（`macros`、`rt-multi-thread`）的 Rust 2021 应用中运行。设置 `MODEL_API_KEY`、`MODEL_API_BASE`、`MODEL_NAME`；本示例仅装配，不调用模型。`SqliteDbStore::new()` 使用内存数据库，使消息历史也有实际存储。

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

## 消息历史语义

既有 `add_messages_full(AddMessagesRequest)` 的 `gen_mem_with_history_msg_num` 必须非负；负数在任何写入或生成前返回错误。`0` 表示不读取历史消息，不再向只接受正数的最近消息查询传入 `0`。历史窗口只控制生成上下文，`gen_mem=false` 仍保存传入消息。

## 验证入口

- Rust 外部调用方与 SPI：`crates/core/tests/long_term_public_api.rs`。
- Rust 兼容性与分层：`legacy_public_api`、`arch_memory_layers`、`arch_store_layers`。

模型生成和真实 embedding 服务还需要单独的服务集成测试。
