# com.openjiuwen.memory.LongTermMemory

[模块总览](../memory.README.md) · [English](../../../../../en/2.开发指南/API文档/jni-memory/memory/long_term_memory.md)

本文说明 memory 专属 AAR（`memory-core-rust`）的长期记忆接口。方法签名与主线 [`com.openjiuwen.core.memory.LongTermMemory`](../../jni/memory/long_term_memory.md) 保持一致；差异仅见下文「与主线门面的差异」。原生 Rust 的后端注入与构建方式见 [Rust 长期记忆接口](../../core/memory/long_term_memory.md)。

## 构建与后端

高层入口：`com.openjiuwen.memory.LongTermMemory`，实现 `AutoCloseable`。

**商用窄面（2026-11-26 瘦身后，feature 面两刀 memory-longterm + models-custom）**：SQLite 后端、HTTP embedding 与云侧 OpenAI 直连抽取模型不在面内——对应配置被明确拒绝（fail-fast，错误信息指明替代）；持久化走 `storage(adapter, options)` 宿主存储模式，向量走 `hostEmbedding(...)`，抽取模型走 `JniModelProvider` 回调（`client_provider: "Custom"`）。

- `fromJson(modelClientJson, modelRequestJson, memoryJson)`：JSON 入口。`backend` 默认 `in_memory`（进程内 KV/向量/消息存储）；`sqlite` 需 `store-sqlite`（已出面），配置即报错。模型客户端 JSON 需包含 `client_id`、`client_provider`、`api_key`、`api_base`（与主线 `fromJson` 完全同构）。
- `builder()`：`inMemory()` 后端或 `storage(adapter, options)` 宿主存储模式（**推荐的持久化形态**）；`sqlitePath(path)` 已不可用（store-sqlite 出面，build() 拒绝并指向 storage 模式）；`model(modelClientJson, modelRequestJson)` 为 **JSON 字符串形态**（本桥不携带主线的 `ModelClientConfig`/`ModelRequestConfig` schema 类）；`embedding(modelName, baseUrl, apiKey, dimension)` 已不可用（store-net 出面，build() 拒绝并指向 hostEmbedding）。`inMemory()` 的消息存储为进程内 Rust 实现（原内存 SQLite 的等位替身：进程生命周期语义一致，消息全字段保留）。
- `hostEmbedding(providerId)` 是**唯一的向量通道**（可选；无即纯变量/消息模式）：使用宿主注册的端侧/自管 embedding 回调。回调须先经本 AAR 的 `com.openjiuwen.memory.JniEmbeddingProvider.register(providerId, dimension, callback)` 注册——**注册表在 `libjiuwen_memory_jni.so` 内**，主线 AAR 的 `com.openjiuwen.jni.JniEmbeddingProvider` 注册对本桥不可见（双 AAR App 需分别注册，provider id 可复用）。回调协议与主线一致：请求 `{"texts":["..."],"batch_size":null}`，成功返回 `{"embeddings":[[...],...]}`，失败返回 `{"error":"..."}`；向量维度须与注册值一致；回调在阻塞线程上同步执行，不得切 UI 线程等待。需要云侧向量化时在宿主侧包 HTTP 回调（AAR 保持零网络依赖）。
- 宿主模型回调 `JniModelProvider.register(clientId, callback)` 可选：记忆抽取模型走端侧/自管推理（如端侧 MNN），替代 HTTP 模型调用。回调须在创建 `LongTermMemory` **之前**经本 AAR 的 `com.openjiuwen.memory.JniModelProvider.register(clientId, callback)` 注册——注册表同样在 `libjiuwen_memory_jni.so` 内，主线 AAR 的 `com.openjiuwen.jni.JniModelProvider` 注册对本桥不可见（双 AAR App 需分别注册，client id 可复用）。模型客户端 JSON 使用 `"client_provider":"Custom"` + `"client_id":"<注册 id>"`（`api_key` / `api_base` 可为空串）；原生侧在创建期即按 client id 解析，未注册的 id 创建即报错。回调协议与主线一致：请求为 `CustomModelRequest` JSON（含 `call_id`/`model`/`messages`/`tools`/`config`/`stream`/`timeout_ms`），成功返回 `AssistantMessage` JSON，失败返回 `{"error":"..."}`；回调在阻塞线程上同步执行，允许阻塞数秒。
- K-V 规则快链路配置可选（见下文 [K-V 规则快链路](#kv-规则快链路)）：`builder.fastPath(fastPathJson)`（默认后端）或 `MemoryStorageOptions.Builder.fastPath(...)`（宿主存储模式）；`fromJson` 的 `memoryJson` 顶层 `fast_path` 段同构。缺省不启用，行为与历史版本一致。
- 运行时依赖：宿主自补 `com.google.code.gson:gson:2.11.0`（AAR 以本地文件方式消费时不传递依赖）。

## 实例方法及原生操作

下表中用户和 scope 均必填，全部实例方法均为 `synchronized`。请求字段使用 snake_case，经低层 `JniLongTermMemory.operate(memoryId, requestJson)` 统一分发。

| Java 方法 | JNI `operation` | 返回值与语义 |
| --- | --- | --- |
| `searchMemory(query, userId, scopeId, limit)` | —（`search`） | `Map<String,Object>`，聚合检索：变量 + 总数 + 语义命中 |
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

`memoryType` 取值与字段约定（`mem_id`/`content`/`type`/`timestamp`，搜索项含 `mem_info` + `score`）与主线一致，见 [主线接口页](../../jni/memory/long_term_memory.md)。

## K-V 规则快链路

记忆写入在模型抽取**之前**的规则短路层（机制形态对齐主线 duplex Matcher 快路径）：命中词典规则即零模型调用完成变量落库；指令门控挡掉无记忆指令的轮次。词典是宿主持有的业务数据资产，不内置在 AAR 内——从 assets（或任何来源）读出 JSON 文本经配置注入，Rust 侧只定义 schema 并做加载校验（key 为空/重复、格式非法在创建期 fail-fast）。

### 配置形态

`fast_path` 段（`builder.fastPath(...)` / `memoryJson` 顶层 / `MemoryStorageOptions.Builder.fastPath(...)` 三入口同构）：

```jsonc
{
  "directive_gated": true,           // 指令门控：当前批 user 消息无"记住/remember"等指令 → 跳过抽取
  "kv_write_fast_path": true,        // 写入快链路：指令放行后走词典规则抽取（零模型）
  "memory_directives": ["记住"],      // 可选：指令词表覆盖（缺省内置中英词表）
  "dictionary": {                     // K-V 词典（kv_write_fast_path=true 时必需）
    "version": 1,
    "profile_variables": [ ... ],     // 画像开放槽位（姓名/饮品/食物/居住地）
    "dictionary": [                   // 车控偏好条目：key/type/range/values/triggers/aliases
      { "key": "氛围灯颜色", "type": "enum", "values": ["红", "蓝"],
        "triggers": ["氛围灯颜色", "红色", "蓝色"], "aliases": { "暖光": "红" } }
    ],
    "fusion": {                       // 可选：召回融合覆盖表（缺省用内置 L0 默认）
      "anchors": { "氛围灯": ["氛围灯颜色", "氛围灯模式", "氛围灯亮度"] },
      "modifiers": { "氛围灯颜色": "色" },
      "preference_markers": ["喜欢", "习惯"],
      "command_verbs": ["打开", "关闭"]
    }
  }
}
```

开关矩阵（对齐 BBP demo 宿主实现）：

| `directive_gated` | `kv_write_fast_path` | 行为 |
| --- | --- | --- |
| false | false | 不装配快链路（原模型路径） |
| true | false | 仅门控：无指令短路跳过；有指令放行模型（A/B 对照） |
| true | true | 门控 + 词典规则抽取（命中零模型落库，未命中合成"无关键信息"不落库） |
| false | true | 不看指令，直接规则抽取 |

### KvQueryFuser（召回融合改写）

```java
// com.openjiuwen.memory.KvQueryFuser —— 静态纯函数，无状态零模型
String fused = KvQueryFuser.fuse(query, variablesJson, dictionaryJson);
// "打开氛围灯" + {"氛围灯颜色":"红"} → "打开红色的氛围灯"
```

- `variablesJson`：`searchMemory` 返回的 `variables` 段（JSON 对象，值可为字符串或数值）；
- `dictionaryJson`：与引擎配置同一份词典 JSON 文本（含可选 `fusion` 覆盖段）；
- 三铁律：仅命令型触发（偏好词/问句/无命令动词原样返回）；冲突时 query 优先（召回只补缺）；召回脏值防线（枚举外/越界拦截）；
- 容错：参数非法或词典解析失败时**原样返回原 query**（不抛异常，融合旁路绝不阻断对话）。

## 参数、错误与生命周期

- `scopeId` 非空白、不含 `/`、最多 128 个 Unicode 码点；`userId`、`sessionId`、`memId` 非空白；检索条数与分页大小在 `1..1000`，页码至少为 1；`threshold` 必须是有限数。
- `historyMessageCount >= 0`；`messages` 为符合 Rust `BaseMessage` 结构的对象列表，必含字符串 `role`；`agentConfig=null` 使用默认配置；`timestamp=null` 使用核心默认时间，非空按 RFC 3339 传递。
- 未配置 `hostEmbedding(...)` 时，两类向量检索校验输入后返回空列表；变量、消息历史、配置及无需向量的管理操作不受影响。
- `getScopeConfig` 递归移除 `api_key`、`apiKey`、`authorization`、`Authorization`。
- Java 参数错误抛 `IllegalArgumentException`；关闭后调用与原生错误抛 `IllegalStateException`（消息含原生错误码）。`close()` 幂等，仅释放 Java 句柄，不删除宿主存储数据。
- 同一 Java 对象的实例调用串行执行；Android 中在工作线程创建和调用。

## 与主线门面的差异

| 差异点 | 主线（`com.openjiuwen.core.memory`） | 本桥（`com.openjiuwen.memory`） |
| --- | --- | --- |
| `Builder.model(...)` 形态 | `ModelClientConfig` / `ModelRequestConfig` 类型化对象 | **JSON 字符串**（与 `fromJson` 同构） |
| `Builder.hostEmbedding(...)`（宿主回调 embedding） | 支持（`com.openjiuwen.jni.JniEmbeddingProvider`） | **支持，唯一向量通道**（`com.openjiuwen.memory.JniEmbeddingProvider`，注册表随 `.so` 隔离，双 AAR App 分别注册） |
| 宿主回调抽取模型（`client_provider: "Custom"`） | 支持（`com.openjiuwen.jni.JniModelProvider`） | **支持，唯一抽取模型通道**（`com.openjiuwen.memory.JniModelProvider`，注册表随 `.so` 隔离，双 AAR App 分别注册） |
| `Builder.embedding(...)` HTTP 向量 | 按 `l1/l2/full` 档位裁剪 | **不可用**（store-net 已随商用窄面出图，build() 拒绝） |
| `Builder.sqlitePath(...)` SQLite 后端 | 按档位裁剪 | **不可用**（store-sqlite 已出面，build() 拒绝；持久化走 `storage(adapter, options)`） |
| 携带能力 | 全量（agent / workflow / a2a / mcp / rail 集成） | 仅长期记忆公共 API（宿主存储 + 端侧回调 + K-V 快链路） |
| `.so` / 包名 | `libjiuwenrust_jni.so` / `com.openjiuwen.jni` 等 | `libjiuwen_memory_jni.so` / `com.openjiuwen.memory`（双 AAR 可同 App 共存） |

## 验证入口

- Rust 参数校验与操作分发：`crates/ffi/jni-memory/src/long_term_memory.rs` / `agent_memory.rs` / `host_storage.rs` / `host_embedding.rs` / `host_model.rs` / `query_fuser.rs` 单元测试（`cargo test -p openjiuwen-memory-jni`，35 项）。
- 快链路规则与引擎接线：`crates/core/src/memory/long_term/fastpath/` 单元测试 + `crates/core/tests/memory_fastpath.rs` 数据集回归（200 条抽取 + 50 条融合评测集 + 引擎契约，数据资产在 `crates/core/tests/data/`）。
- 桌面 JVM 端到端冒烟：写入→读回→检索→删除→in-memory→scope 配置→关闭拒绝（9 步，无网络）。
- 真机验证入口：demo 工程 `Jiuwen-BBP/mock_services/memory_context_demo`（与主线 AAR 双 AAR 共存形态；kv-fastpath / kv-fusion phase 见 demo 文档）。

AAR 组装：`sh crates/ffi/jni-memory/scripts/android/assemble-aar.sh`（需 `ANDROID_NDK_HOME`，产物在 `crates/ffi/jni-memory/target/android-dist/`）。
