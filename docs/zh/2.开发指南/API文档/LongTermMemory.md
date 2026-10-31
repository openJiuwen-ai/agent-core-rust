# 长期记忆公开 API

本文说明原生 Rust 与 Java/JNI 的长期记忆接口。Rust 的依赖注入接口并不自动成为 Python、NAPI 或 C ABI 接口；各语言以自己的绑定为准。[English](../../../en/2.开发指南/API文档/LongTermMemory.md)

## 1. Rust 构建与公开路径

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

### 1.1 存储 SPI 门面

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

### 1.2 Rust 示例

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

### 1.3 消息历史语义

既有 `add_messages_full(AddMessagesRequest)` 的 `gen_mem_with_history_msg_num` 必须非负；负数在任何写入或生成前返回错误。`0` 表示不读取历史消息，不再向只接受正数的最近消息查询传入 `0`。历史窗口只控制生成上下文，`gen_mem=false` 仍保存传入消息。

## 2. Java/JNI

高层入口：`com.openjiuwen.core.memory.LongTermMemory`，实现 `AutoCloseable`。保留既有 `builder()`、`fromJson(...)`、`searchMemory(...)`、`nativeHandle()`、`isClosed()` 和 `close()`。

新增 `Builder.inMemory()`：KV、向量索引和 SQL 消息存储均在进程内存中，最后一个原生引用释放后数据消失。`sqlitePath(path)` 选择 SQLite 后端，变量和消息可在同一路径重开后读取。两种选择最后一次调用生效。向量索引仍属于当前引擎，不承诺跨进程或重开后的持久检索；既有聚合搜索结果中的 `vector_index_persistence=process`、`vector_index_lifetime=memory_engine` 标明这一点。

两种后端都必须提供 `model(client, request)`；`embedding(...)` 可选。使用 `fromJson` 时，`backend` 默认 `sqlite`，也接受 `in_memory` 和 `in-memory`；SQLite 必须有非空 `sqlite_path`。原始模型客户端 JSON 需包含 `client_id`、`client_provider`、`api_key`、`api_base`；优先使用 Java 的 `ModelClientConfig.builder()` 构造配置。

### 2.1 新增实例方法及原生操作

下表中用户和 scope 均必填，所有新增实例方法均为 `synchronized`。请求字段使用 snake_case。

| Java 方法 | JNI `operation` | 返回值与语义 |
| --- | --- | --- |
| `searchUserMemory(query, userId, scopeId, limit, threshold)` | `search_user_mem` | `List<Map<String,Object>>`，检索非摘要记忆 |
| `searchHistorySummary(query, userId, scopeId, limit, threshold)` | `search_user_history_summary` | `List<Map<String,Object>>`，检索摘要 |
| `listMemories(userId, scopeId, pageSize, pageIndex, memoryType)` | `get_user_mem_by_page` | `List<Map<String,Object>>`，页码从 1 开始；类型为 `null` 时不筛选 |
| `userMemoryTotal(userId, scopeId)` | `user_mem_total_num` | `int`，仅统计用户画像片段；溢出抛 `ArithmeticException` |
| `getVariables(userId, scopeId, names)` | `get_variables` | `Map<String,Object>`；`names=null` 表示全部；显式请求的缺失变量保留键且值为 null |
| `updateVariables(userId, scopeId, values)` | `update_variables` | `void`，只更新已有变量，不创建缺失项 |
| `deleteVariables(userId, scopeId, names)` | `delete_variables` | `void`，按名称删除 |
| `updateMemory(memId, userId, scopeId, content)` | `update_mem_by_id` | `void`，缺失 ID 时无操作 |
| `deleteMemory(memId, userId, scopeId)` | `delete_mem_by_id` | `void`，删除指定记忆 |
| `deleteUserMemory(userId, scopeId)` | `delete_mem_by_user_id` | `void`，删除用户在 scope 下的记忆 |
| `deleteScopeMemory(scopeId)` | `delete_mem_by_scope` | `void`，删除 scope 下各用户的记忆 |
| `recentMessages(userId, scopeId, sessionId, limit)` | `get_recent_messages` | `List<Map<String,Object>>`，最近消息按时间正序返回 |
| `deleteMessages(userId, scopeId)` | `delete_messages_by_user_and_scope` | `void`，删除所有 session 的消息历史 |
| `addMessages(messages, agentConfig, userId, scopeId, sessionId, timestamp, generateMemory, historyMessageCount)` | `add_messages_full` | `Map<String,Object>`，生成结果；`timestamp` 为可空 `Instant` |
| `setScopeConfig(scopeId, config)` | `set_scope_config` | `void`，保存 scope 配置 |
| `getScopeConfig(scopeId)` | `get_scope_config` | `Map<String,Object>` 或 `null`，返回脱敏配置 |
| `deleteScopeConfig(scopeId)` | `delete_scope_config` | `void`，删除配置并清理缓存 |

`memoryType` 使用 `user_profile`、`semantic_memory`、`episodic_memory`、`variable`、`summary` 或 `unknown`，实际结果受对应存储管理器支持范围约束。记忆项沿用 `MemInfo` 的 `mem_id`、`content`、`type`、`timestamp` 字段；搜索项沿用 `MemResult`，包含 `mem_info` 和 `score`。

### 2.2 参数、错误与生命周期

- `scopeId` 非空白、不含 `/`、最多 128 个 Unicode 码点；使用到的 `userId`、`sessionId`、`memId` 非空白。
- 检索条数、消息条数和分页大小在 `1..1000`，页码至少为 1；`threshold` 必须是有限数。JNI 还检查分页偏移的整数溢出。
- `historyMessageCount >= 0`；`messages` 是符合 Rust `BaseMessage` 结构的对象列表，必含字符串 `role`。`agentConfig=null` 使用默认配置；`timestamp=null` 使用核心默认时间，非空时间按 RFC 3339 传递。
- 未配置 embedding 时，两类向量检索校验输入后返回空列表；变量、消息历史、配置及无需向量的管理操作仍可使用。开启记忆生成时，模型和相应记忆类型所需的后端必须可用。
- `getScopeConfig` 递归移除 `api_key`、`apiKey`、`authorization`、`Authorization`；不应将脱敏后的返回对象直接当作含密钥的完整配置覆盖回写。
- Java 参数错误使用 `IllegalArgumentException`；关闭后调用和原生错误使用 `IllegalStateException`。`close()` 幂等，仅释放 Java 句柄，不删除 SQLite 数据；已绑定 Agent 的独立 `Arc` 引用仍可用。
- 同一个 Java 对象的实例调用串行执行；JNI 注册表锁仅用于获取/移除句柄，克隆 `Arc` 后释放锁再运行异步操作。Android 中在工作线程创建和调用。

### 2.3 JSON 入口与兼容性

新增低层方法 `JniLongTermMemory.operate(String memoryId, String requestJson)`，返回 JSON 字符串。请求包含 `operation`（也接受 `op`）及对应字段，例如：

```json
{"operation":"get_recent_messages","user_id":"user-1","scope_id":"scope-1","session_id":"session-1","num":10}
```

读操作直接返回数组、对象、数字或 `null`。写操作返回含 `updated` 或 `deleted` 的对象；`add_messages_full` 返回生成结果对象。原生错误沿用包含 `result_type: "error"` 的错误对象，高层 Java 包装转换为异常。低层省略检索条数/阈值时默认 `10`/`0.0`，分页默认 `10`/`1`，生成开关默认 `true`，历史窗口默认 `10`。

`create/search/destroy` 的签名保持不变，并先于可选 `operate` 单独注册，使不声明 `operate` 的旧 Java SDK 仍能加载新版原生库。新版 Java 的新增方法需要配套新版原生库。

## 3. 验证入口

- Rust 外部调用方与 SPI：`crates/core/tests/long_term_public_api.rs`。
- Rust 兼容性与分层：`legacy_public_api`、`arch_memory_layers`、`arch_store_layers`。
- JNI 参数、时间、句柄与消息存储：`crates/ffi/jni/src/long_term_memory.rs` 单元测试。
- Java 原生往返、隔离、SQLite 重开与生命周期：`LongTermMemoryApiTest`；旧 SDK 动态注册：`LegacyLongTermMemoryJniApiTest`。

先使用 `cargo build --locked -p openjiuwen-jni` 生成本机原生库，再从 `crates/ffi/jni` 使用 JDK 21 和 Maven 运行对应测试；通过 `-Dnative.target.dir=<本次 Cargo 构建的实际 debug 目录>` 指向产物。模型生成和真实 embedding 服务还需要单独的服务集成测试。
