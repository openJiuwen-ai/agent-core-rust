# com.openjiuwen.memory.LongTermMemoryLite

[模块总览](../memory.README.md) · [English](../../../../../en/2.开发指南/API文档/jni-memory/memory/long_term_memory.md)

本文说明 memory 专属 AAR（`memory-core-rust` 0.2.0 起）的 lite 长期记忆接口。AAR 只编译 core 的 `memory-longterm-lite` 引擎（快链路精简实现，从主线 `memory::long_term` 拆出、独立编译）：**write 支持直接校验结构化三元组，或对文本执行规则快链路（零模型）**，recall 是 K-V 直查 + 句子向量两路，三元组记录经宿主存储 adapter 持久化。原生 Rust 的引擎实现见 `crates/core/src/memory/long_term_memory_lite/`。

**userId 是唯一的用户维度**（scope 维度已删除）：写入、召回、更新与删除全部按 userId 隔离，向量召回只在该用户的句子上检索。

## 构建与后端

高层入口：`com.openjiuwen.memory.LongTermMemoryLite`，实现 `AutoCloseable`。

**lite 面（0.2.0，feature 单刀 `memory-longterm-lite`）**：无模型抽取路径（宿主模型回调 `JniModelProvider` 出面）、无消息落库、无内置存储后端——**宿主存储模式是唯一持久化形态**，向量走 `hostEmbedding(...)` 宿主回调。

- `builder().storage(adapter, options)`：**必选**。宿主存储 adapter（`com.openjiuwen.memory.MemoryStorageAdapter`）承接全部持久化读写；`MemoryStorageOptions.allowCreateTables` 只控制 adapter 初始化行为。**契约版本 v4**（仅持久化三元组，见下文[三元组记录通道](#三元组记录通道契约-v4)）。
- `builder().hostEmbedding(providerId)`：可选。句子向量召回的唯一通道（缺省时向量路关闭，K-V 直查仍可用）。回调须先经本 AAR 的 `com.openjiuwen.memory.JniEmbeddingProvider.register(providerId, dimension, callback)` 注册——注册表在 `libjiuwen_memory_jni.so` 内，主线 AAR 的注册对本桥不可见。回调协议：请求 `{"texts":["..."],"batch_size":null}`，成功返回 `{"embeddings":[[...],...]}`；回调在阻塞线程上同步执行，不得切 UI 线程等待。
- `MemoryStorageOptions.Builder.fastPath(fastPathJson)`：文本抽取需要启用规则快链路并提供词典。词典是核心配置资产，非法内容在创建期 fail-fast。
- 引擎创建期会从宿主表全量拉回记录**重建句子向量索引**（有 embedding 回调时）——进程内向量索引不持久化，重启后由构建期重建。索引按 userId 分桶，检索只在该用户的桶内进行（不存在跨用户命中）。
- 运行时依赖：宿主自补 `com.google.code.gson:gson:2.11.0`。

## 实例方法

下表中 userId 必填，全部实例方法均为 `synchronized`。请求字段使用 snake_case，经 `JniLongTermMemoryLite.operate(memoryId, requestJson)` 统一分发。

| Java 方法 | JNI `operation` | 返回值与语义 |
| --- | --- | --- |
| `write(messages, userId)` | `write` | `Map<String,Object>`：`records`（落库三元组）+ `sentences`（与之一一对应的拼装句）+ `rejected`（被词典防线拒绝的信息段）。指令门控短路 / 词典无命中均为空结果（不落库） |
| `recall(userId, query, topK, threshold)` | `recall` | `Map<String,Object>`：`variables`（subject=我 的 `{relation: object}` 视图）+ `records`（该用户全量记录，所有主体）+ `vector_hits`（query 向量相似命中，含 `record`/`sentence`/`score`，按得分降序；只在该用户的桶内检索）。`query=null`/空白只做直查；topK 在 `1..100` |
| `updateRecord(userId, subject, relation, newObject)` | `update_record` | `Map<String,Object>`：归一后的 `record`（relation 的 key 别名归一为规范 key，object 的各种写法归一为规范值、数值为「数字+单位」，可能与入参不同）+ 新 `sentence`。`relation` 可写词典规范 key 或条目的 `key_aliases` 别名；值校验被拒抛 `IllegalStateException`；按 `(subject, relation)` upsert（不存在则创建） |
| `deleteRecord(userId, subject, relation)` | `delete_record` | `long`，受影响记录数（0 或 1）。`relation` 可写词典规范 key 或条目的 `key_aliases` 别名 |
| `deleteUserRecords(userId)` | `delete_user_records` | `long`，该用户的全部记录数（含向量桶清理） |
| `close()` / `isClosed()` / `nativeHandle()` | `destroy` | 释放 Java 句柄（幂等） |

请通过引擎执行写入和删除。宿主提交后，引擎以最终可查询的三元组更新向量索引；向量召回还会刷新其他句柄提交的记录变化。

### 统一写入入口

`write(userId, query, records)` 接受两种输入。非空 `records` 优先，逐条直接校验和归一；即使全部被拒，也不回退到文本抽取。传 `null` 或空列表时，`query` 必须是非空白用户文本，按快链路配置执行指令门控、规则抽取和校验。两条路径共用同一套归一规则：`relation` 可以是词典规范 key 或条目 `key_aliases` 中的别名；`object` 支持各种写法（`三档`、`24度`、`百分之三十`、`暖光`），数值统一落库为「数字+单位」（`3档`、`24℃`、`30%`）。两条路径都返回 `records`、`sentences` 和 `rejected`。提供词典时会校验枚举和数值值域；未配置词典时，直接传入的记录只做格式校验。原有 `write(messages, userId)` 仍可使用。

```java
memory.write(userId, "请记住：氛围灯我喜欢红色", null);
memory.write(userId, null, List.of(
    Map.of("subject", "我", "relation", "氛围灯颜色", "object", "蓝")));
```

低层 JNI 的 `write` 操作继续使用 `user_id`，按非空 `records`、`query`、旧 `messages` 的顺序选择输入。

## K-V 规则快链路

lite 引擎从用户文本提取三元组的路径（机制与主线 fastpath 同源，复制后独立演化）：指令门控挡掉无记忆指令的轮次，命中词典规则即产出三元组（**零模型**）。词典是宿主持有的业务数据资产，从 assets（或任何来源）读出 JSON 文本经 `MemoryStorageOptions.Builder.fastPath(...)` 注入，Rust 侧只定义 schema 并做加载校验（key 为空/重复、格式非法在创建期 fail-fast）。

### 配置形态

`fast_path` 段：

```jsonc
{
  "directive_gated": true,           // 指令门控：当前批 user 消息无"记住/remember"等指令 → 本轮不写入
  "kv_write_fast_path": true,        // 写入快链路：指令放行后走词典规则抽取（lite 下缺省即 no-op，须开启）
  "memory_directives": ["记住"],      // 可选：指令词表覆盖（缺省内置中英词表）
  "dictionary": {                     // K-V 词典（kv_write_fast_path=true 时必需）
    "version": 1,
    "profile_variables": [ ... ],     // 画像开放槽位（姓名/饮品/食物/居住地）
    "dictionary": [                   // 车控偏好条目：key/type/range/unit/values/triggers/aliases/key_aliases
      { "key": "氛围灯颜色", "type": "enum", "values": ["红", "蓝"],
        "triggers": ["氛围灯颜色", "红色", "蓝色"], "aliases": { "暖光": "红" } },
      { "key": "空调手动风量", "type": "level", "range": { "min": 1, "max": 7 }, "unit": "档",
        "triggers": ["风量"], "key_aliases": ["空调风速"] }   // key_aliases：relation 写成别名时归一到规范 key
    ],
    "fusion": {                       // 可选：召回融合/句子化共用的值渲染覆盖表（缺省用内置 L0 默认）
      "anchors": { "氛围灯": ["氛围灯颜色", "氛围灯模式", "氛围灯亮度"] },
      "modifiers": { "氛围灯颜色": "色" },
      "preference_markers": ["喜欢", "习惯"],
      "command_verbs": ["打开", "关闭"]
    }
  }
}
```

开关矩阵（lite 语义——无模型路径可放行）：

| `directive_gated` | `kv_write_fast_path` | lite 行为 |
| --- | --- | --- |
| false | false | 不抽取（`write` 恒 no-op） |
| true | false | 仅门控：无指令短路；有指令也不抽取（A/B 对照配置） |
| true | true | 门控 + 词典规则抽取（命中零模型落库；指令放行但无命中 → 空结果不落库） |
| false | true | 不看指令，直接规则抽取 |

### 拼句与向量召回

写入的每条三元组会拼成**贴近用户口语的自然语句**（库内句子与召回 query 的语言分布一致性直接决定 embedding 相似质量）：

| 场景 | 三元组 | 拼装句 |
| --- | --- | --- |
| 偏好类（enum/percent/level/number） | (我, 氛围灯颜色, 红) | 我喜欢氛围灯颜色为红色 |
| 具名主体 | (我老婆, 氛围灯颜色, 红) | 我老婆喜欢氛围灯颜色为红色 |
| 画像类（string 型槽位） | (我, 姓名, 小明) | 我的姓名是小明 |

- 值渲染（红→红色、30→30%亮度、24→24度）复用词典 `fusion.modifiers` 表——与召回融合同一份语义，不做第二套；渲染失败（词典缺条目、脏值防线拦截）退到通用归属句 `{subject}的{relation}是{object}`。
- recall 时 query 经宿主 embedding 回调取得向量，与**该用户**的库内句子向量比相似度（vec0 约定 `max(0,(1+cos)/2)`：1.0 全等、0.5 正交），`threshold` 低于阈值的命中被过滤。索引按 userId 分桶，先圈定桶再算分（不存在其他用户文档挤占 top-k 窗口的串扰）。
- 运行期写入或查询的 embedding 失败会记日志，主数据写入或直查仍可使用。构建时重建向量索引失败会使创建返回错误。

### KvQueryFuser（召回融合改写）

```java
// com.openjiuwen.memory.KvQueryFuser —— 静态纯函数，无状态零模型
String fused = KvQueryFuser.fuse(query, variablesJson, dictionaryJson);
// "打开氛围灯" + {"氛围灯颜色":"红"} → "打开红色的氛围灯"
```

- `variablesJson`：`recall` 返回的 `variables` 段（JSON 对象，值可为字符串或数值）；
- `dictionaryJson`：与引擎配置同一份词典 JSON 文本（含可选 `fusion` 覆盖段）；
- 三铁律：仅命令型触发（偏好词/问句/无命令动词原样返回）；冲突时 query 优先（召回只补缺）；召回脏值防线（枚举外/越界拦截）；
- 容错：参数非法或词典解析失败时**原样返回原 query**（不抛异常，融合旁路绝不阻断对话）。

## 三元组记录通道（契约 v4）

lite 引擎写入统一产出**三元组记录** `{subject, relation, object}`，经统一校验/归一（relation 归一到词典规范 key 或画像槽位，条目 `key_aliases` 中的别名也归一为规范 key；enum 别名→规范值；percent/level/number 按值域校验并归一为「数字 + 条目 `unit`」，如 `3档`、`30%`、`24℃`，未配置 `unit` 时为去尾零的裸数字；object 的写法与话术抽取共用同一套规则，`三档`、`二十四度半`、`百分之三十`、`暖光` 等都可解析；`subject` 只做格式校验、不做主体推断——主语识别在规则抽取侧完成，归属不明即跳过不降级为「我」），再经结构化批次交给宿主 adapter。

- **数值规范值为「数字+单位」**：`write` 返回的 `records`、`recall` 的 `records` 与 `variables`、`updateRecord` 返回的 `record` 中，数值都带单位（`3档`、`30%`、`24℃`）。宿主表里已有的裸数字记录仍可读取、拼句和融合，下次写入同一条记录时改为带单位的形式；宿主若按裸数字比较 object，需要同步调整。
- **`key_aliases` 唯一性**：别名在画像槽位和词典的全部条目中必须唯一，且不能与任何规范 key 相同，否则词典加载失败。

- **校验失败语义**：逐条拒绝；被拒记录随批次以 `memory_records_rejected` 信息段（含 `reason` 短码：`empty_field` / `field_too_long` / `unknown_relation` / `enum_value_rejected` / `numeric_value_rejected` / `numeric_value_unparseable`）发给 adapter（可日志/审计，不是写指令）；`write` 不因拒绝而失败。注意规则抽取器自带值域铁律，越界值在抽取层即被拦（不进信息段）；信息段主要覆盖关系名不认识等到达校验器的候选。
- **写入批次（`commit`，契约 v4）**：
  - `memory_records`：校验通过的三元组（按 `(write_context, subject, relation)` upsert 语义）；
  - `memory_record_deletes`：删除过滤（字段 `null` = 该维度不过滤，全 `null` 清除该用户全部记录）；
  - `write_context`：`{"user_id": "..."}`（必填）。**user_id 是独立写入上下文，不属于三元组字段**。
- **读取（`read` 操作 `memory_records_query`）**：载荷 `{"user_id":"...","subject":null}`，应答 `{"records":[{subject,relation,object}]}`。引擎用它实现 recall 的 K-V 直查路（变量视图 + 全量记录）与向量索引重建。
- **adapter 契约版本**：`HOST_STORAGE_CONTRACT_VERSION = 4`（只包含三元组相关字段）。adapter 可自由改写三元组、补业务字段后按自己的表落库；**改写后记录的正确性由业务方负责**（AAR 不复检），实现 `memory_records_query` 时须与改写自洽。注意主线（完整版引擎）契约仍为 v2，同一份 adapter 实现不能同时服务两个引擎。
- **事务与失败语义**：`commit` 是事务边界，批次失败由 adapter 整体回滚并把错误传播到调用方。
- **用户枚举**：`read("memory_users_list", {})` 返回 `{"user_ids":["..."]}`。只列出至少有一条三元组的用户，并去重。SQLite 可以使用 `SELECT DISTINCT user_id FROM triples`。引擎在本进程按用户加锁，宿主只需持久化三元组。

## 参数、错误与生命周期

- `userId` 非空白、不含 `/`、最多 128 个 Unicode 码点；`subject`、`relation`、`newObject` 非空白；`topK` 在 `1..100`；`threshold` 必须是有限数；`messages` 必含字符串 `role`。
- 写入、更新和删除使用进程内用户级锁。同一存储由单一进程负责写入。
- Java 参数错误抛 `IllegalArgumentException`；关闭后调用与原生错误抛 `IllegalStateException`（消息含原生错误码）。`close()` 幂等，仅释放 Java 句柄，不删除宿主存储数据。
- 同一 Java 对象的实例调用串行执行；Android 中在工作线程创建和调用。

## 与 0.1.0（完整版面）的差异

| 差异点 | 0.1.0（memory-longterm + models-custom） | 0.2.0（memory-longterm-lite） |
| --- | --- | --- |
| 引擎 | 完整版 `LongTermMemory`（模型抽取 + 搜索 + 管理面） | lite 引擎（快链路 K-V 三元组） |
| 写入 | `addMessages`（消息落库 + gen_mem 模型抽取 / 快链路） | `write`（结构化记录或文本规则抽取，零模型；消息不落库） |
| 召回 | `searchMemory` / `searchUserMemory` / `searchHistorySummary` / `getVariables` 等 | `recall`（K-V 直查 + 句子向量）一口 |
| 用户维度 | `(userId, scopeId)` 二维隔离，scope 配置面十余方法 | **userId 一维**（scope 已删除） |
| 管理 | 变量/记忆/消息/scope 配置十余方法 | `updateRecord` + 两个删除粒度（单条/按用户） |
| 模型回调 | `JniModelProvider`（Custom 端侧模型） | **出面**（写入零模型） |
| 宿主存储 / 向量回调 | `storage(adapter, options)` / `hostEmbedding` | 保留（契约 v4 单表持久化 / 唯一向量通道） |
| Java 类 | `LongTermMemory` / `JniLongTermMemory` | `LongTermMemoryLite` / `JniLongTermMemoryLite` |

## Android 调试日志

在测试设备上查看 `JiuwenMemoryLite` INFO 日志。日志包含记忆文本和三元组，适合用测试数据排查。

```sh
adb shell setprop log.tag.JiuwenMemoryLite INFO
adb logcat -s JiuwenMemoryLite:I
```

- `operation.input/output` 记录 JNI 操作请求和结果，包括写入、召回与错误。
- `storage.commit.input` 记录提交给 adapter 的记录批次，`storage.query.input/output` 记录查询条件和 adapter 返回的实际记录。
- `embedding.input` 记录发给宿主 embedding 的原文及 `kind`（`query` 为召回查询，`documents` 为写入或重建索引的句子）。`embedding.output` 记录返回向量的数量、维度或错误状态。
- 长内容按 `part` 分条输出。验证结束后可执行 `adb shell setprop log.tag.JiuwenMemoryLite WARN` 屏蔽 INFO 日志。

## 验证入口

- Rust 引擎与操作分发：`crates/core/src/memory/long_term_memory_lite/`+ `crates/ffi/jni-memory/src/`单元测试（`cargo test -p openjiuwen-core --lib memory::long_term_memory_lite`、`cargo test -p openjiuwen-memory-jni`）。

AAR 组装：`sh crates/ffi/jni-memory/scripts/android/assemble-aar.sh`（需 `ANDROID_NDK_HOME`，产物在 `crates/ffi/jni-memory/target/android-dist/`）。
