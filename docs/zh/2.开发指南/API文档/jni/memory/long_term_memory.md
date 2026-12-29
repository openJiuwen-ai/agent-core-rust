# com.openjiuwen.core.memory.LongTermMemory

[模块总览](../memory.README.md) · [English](../../../../../en/2.开发指南/API文档/jni/memory/long_term_memory.md)

本文说明 Java/JNI 的长期记忆接口。原生 Rust 的后端注入和构建方式见 [Rust 长期记忆接口](../../core/memory/long_term_memory.md)。

## 构建与后端

高层入口：`com.openjiuwen.core.memory.LongTermMemory`，实现 `AutoCloseable`。保留既有 `builder()`、`fromJson(...)`、`searchMemory(...)`、`nativeHandle()`、`isClosed()` 和 `close()`。

新增 `Builder.inMemory()`：KV、向量索引和 SQL 消息存储均在进程内存中，最后一个原生引用释放后数据消失。`sqlitePath(path)` 选择 SQLite 后端，变量和消息可在同一路径重开后读取。两种选择最后一次调用生效。向量索引仍属于当前引擎，不承诺跨进程或重开后的持久检索；既有聚合搜索结果中的 `vector_index_persistence=process`、`vector_index_lifetime=memory_engine` 标明这一点。

两种后端都必须提供 `model(client, request)`；`embedding(...)` 可选。使用 `fromJson` 时，`backend` 默认 `sqlite`，也接受 `in_memory` 和 `in-memory`；SQLite 必须有非空 `sqlite_path`。原始模型客户端 JSON 需包含 `client_id`、`client_provider`、`api_key`、`api_base`；优先使用 Java 的 `ModelClientConfig.builder()` 构造配置。

Android 的 `LongTermMemory` 从 `cockipt_device` 起提供；标准 `l1/l2/full` 也提供。
`Builder.embedding(...)` 仅在标准 `l1/l2/full` 暴露（内置 HTTP / `store-net`）。设备档不包含此方法，
JSON 中配置该 HTTP embedding 也会得到原生配置错误（高层转换为 `IllegalStateException`）。
设备档与标准档均可使用 `JniEmbeddingProvider.register(providerId, dimension, callback)` 与
`Builder.hostEmbedding(providerId)` 注入宿主回调；`host_embedding` 与网络 `embedding` 互斥。
设备档保留 SQLite 变量、消息和无需向量的操作；未配置任何 embedding 的检索语义见下文。具体档位边界见
[JNI 编译特性与功能裁剪](../../../../../architecture/rust编译特性与功能裁剪/JNI编译特性与功能裁剪.md)。

## 实例方法及原生操作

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

## 参数、错误与生命周期

- `scopeId` 非空白、不含 `/`、最多 128 个 Unicode 码点；使用到的 `userId`、`sessionId`、`memId` 非空白。
- 检索条数、消息条数和分页大小在 `1..1000`，页码至少为 1；`threshold` 必须是有限数。JNI 还检查分页偏移的整数溢出。
- `historyMessageCount >= 0`；`messages` 是符合 Rust `BaseMessage` 结构的对象列表，必含字符串 `role`。`agentConfig=null` 使用默认配置；`timestamp=null` 使用核心默认时间，非空时间按 RFC 3339 传递。
- 未配置 embedding 时，两类向量检索校验输入后返回空列表；变量、消息历史、配置及无需向量的管理操作仍可使用。开启记忆生成时，模型和相应记忆类型所需的后端必须可用。
- `getScopeConfig` 递归移除 `api_key`、`apiKey`、`authorization`、`Authorization`；不应将脱敏后的返回对象直接当作含密钥的完整配置覆盖回写。
- Java 参数错误使用 `IllegalArgumentException`；关闭后调用和原生错误使用 `IllegalStateException`。`close()` 幂等，仅释放 Java 句柄，不删除 SQLite 数据；已绑定 Agent 的独立 `Arc` 引用仍可用。
- 同一个 Java 对象的实例调用串行执行；JNI 注册表锁仅用于获取/移除句柄，克隆 `Arc` 后释放锁再运行异步操作。Android 中在工作线程创建和调用。

## JSON 入口与兼容性

新增低层方法 `JniLongTermMemory.operate(String memoryId, String requestJson)`，返回 JSON 字符串。请求包含 `operation`（也接受 `op`）及对应字段，例如：

```json
{"operation":"get_recent_messages","user_id":"user-1","scope_id":"scope-1","session_id":"session-1","num":10}
```

读操作直接返回数组、对象、数字或 `null`。写操作返回含 `updated` 或 `deleted` 的对象；`add_messages_full` 返回生成结果对象。原生错误沿用包含 `result_type: "error"` 的错误对象，高层 Java 包装转换为异常。低层省略检索条数/阈值时默认 `10`/`0.0`，分页默认 `10`/`1`，生成开关默认 `true`，历史窗口默认 `10`。

`create/search/destroy` 的签名保持不变，并先于可选 `operate` 单独注册，使不声明 `operate` 的旧 Java SDK 仍能加载新版原生库。新版 Java 的新增方法需要配套新版原生库。

## 验证入口

- JNI 参数、时间、句柄与消息存储：`crates/ffi/jni/src/long_term_memory.rs` 单元测试。
- Java 原生往返、隔离、SQLite 重开与生命周期：`LongTermMemoryApiTest`；旧 SDK 动态注册：`LegacyLongTermMemoryJniApiTest`。

先使用 `cargo build --locked -p openjiuwen-jni` 生成本机原生库，再从 `crates/ffi/jni` 使用 JDK 21 和 Maven 运行对应测试；通过 `-Dnative.target.dir=<本次 Cargo 构建的实际 debug 目录>` 指向产物。模型生成和真实 embedding 服务还需要单独的服务集成测试。
