# memory-core-rust Android 接入说明

[English](Android-Integration-EN.md)

`memory-core-rust-<version>.aar` 是 openjiuwen-core 长期记忆引擎的
**memory 专属** Android 产物——`agent-core-rust` AAR 的对位轻量版：
只含长期记忆公共 API 的 Java 门面 + 一个只编了两把 feature 刀的
`.so`（`memory-longterm` / `models-custom`），不携带 workflow / a2a /
mcp / multi-agent 等其余能力。

**商用窄面（2026-11-26 瘦身后）**：SQLite 后端（`sqlitePath`）、HTTP
embedding（`embedding(...)`）与云侧 OpenAI 直连抽取模型（
`client_provider: "OpenAI"`）不在面内，配置会被明确拒绝（fail-fast、
错误信息指明替代方案）。商用形态为**宿主存储 + 端侧模型/向量回调 +
K-V 快链路**：存储走 `storage(adapter, options)`（宿主自己的表）或
`inMemory()`（进程内）；向量走 `hostEmbedding(...)`；抽取模型走
`JniModelProvider` 回调（`client_provider: "Custom"`）。需要云侧能力时
在宿主 Java 侧包 HTTP 实现为回调——AAR 保持零网络依赖。
**实测体积（PLR-AL00，2026-11-27）**：so 9,956,648 → **3,803,128 字节
（3.63 MiB，−61.8%）**；AAR 4,466,344 → **1,720,778 字节（−61.5%）**。
三项出图（rusqlite 1.53MB + reqwest 栈 0.9MB + regex 1MB）之外，
std 单态化展开与展开表等元数据段随依赖移除连锁缩水。真机
kv-fastpath（32 checks）/ kv-fusion（475 checks）与瘦身前基线逐项一致。

- 变更记录：见 `feat(jni-memory)` 提交说明（阶段 5 起
  携带 upstream `7f189379` 移植的**长期记忆公共 API**：写入 / 召回 / 管理全套）
- 主线对位：`crates/ffi/jni`（`agent-core-rust` AAR，钉 `full`）
- API 文档（方法级）：`docs/zh/2.开发指南/API文档/jni-memory/memory/long_term_memory.md`

## 依赖坐标

Gradle（建议放 `libs/` 目录本地依赖，或发布到私有 Maven 后按坐标引用）：

```groovy
dependencies {
    implementation files('libs/memory-core-rust-0.1.0.aar')
    // AAR 以 files(...) 方式消费时不带 POM，门面的 gson 需手工补（主线 AAR 同口径）
    implementation 'com.google.code.gson:gson:2.11.0'
}
```

- `minSdk 26`；ABI 仅 `arm64-v8a`
- 消费方构建工具下限：**AGP 7.4 / R8 4.0.63**（classes.jar 为 `--release 17`
  字节码，见主线 `crates/ffi/jni/pom.xml` android profile 的实测记录）
- `proguard.txt` 随 AAR 自动生效（keep `com.openjiuwen.memory.**`——
  JNI 按名注册，混淆即 `UnsatisfiedLinkError`）

## API（`com.openjiuwen.memory.LongTermMemory`，实现 AutoCloseable）

**创建**（模型配置 JSON 与主线 `fromJson` 同构；抽取模型只能经
`JniModelProvider` 回调——`client_provider: "Custom"`）：

```java
// 1) JSON 入口（backend 仅 in_memory；sqlite 已出面，配置被明确拒绝）
LongTermMemory memory = LongTermMemory.fromJson(clientJson, requestJson,
        "{\"backend\":\"in_memory\"}");
// 2) Builder 入口（进程内后端：KV/向量/消息存储全进程内，适合临时/单会话场景）
LongTermMemory memory = LongTermMemory.builder()
        .inMemory()
        .model(clientJson, requestJson)                    // 抽取模型（可与对话模型不同）
        .build();
//    注意：.sqlitePath(...) / .embedding(...) 在本 AAR 会 fail-fast（见上文窄面说明）。

// 3) 端侧/自管 embedding 回调（唯一的向量通道；注册到本 AAR 的 .so，
//    注册表与主线 AAR 互不可见）
JniEmbeddingProvider.register("my-embedding", 512, requestJson -> {
    // requestJson: {"texts":["..."],"batch_size":null}
    // 成功返回 {"embeddings":[[...],...]}，失败返回 {"error":"..."}；回调在阻塞线程执行
    ...
});
LongTermMemory onDevice = LongTermMemory.builder()
        .inMemory()
        .model(clientJson, requestJson)
        .hostEmbedding("my-embedding")   // 与 register 的 providerId 一致
        .build();

// 4) 端侧/自管 LLM 回调：记忆抽取模型走宿主推理（如端侧 MNN；需要云侧
//    时同样在宿主侧包 HTTP 回调）。注册表随本 AAR 的 .so 隔离；
//    client_provider 置 "Custom"，client_id 与 register 的一致；
//    须在创建 LongTermMemory 之前注册。
JniModelProvider.register("mnn-model", requestJson -> {
    // requestJson: CustomModelRequest JSON（call_id/model/messages/tools/config/stream/timeout_ms）
    // 成功返回 AssistantMessage JSON，失败返回 {"error":"..."}；回调在阻塞线程执行，可阻塞数秒
    ...
});
String customClientJson = "{\"client_id\":\"mnn-model\",\"client_provider\":\"Custom\","
        + "\"api_key\":\"\",\"api_base\":\"\"}";
LongTermMemory onDeviceLlm = LongTermMemory.builder()
        .inMemory()
        .model(customClientJson, requestJson)
        .hostEmbedding("my-embedding")   // 可与端侧 embedding 组合
        .build();

// 5) 宿主存储模式（商用推荐的持久化形态）：所有读写经 MemoryStorageAdapter
//    进入宿主自己的表，AAR 不建表不落盘；fast_path 为 K-V 快链路配置。
DemoMemoryStorageAdapter adapter = new DemoMemoryStorageAdapter(database);
LongTermMemory hostMode = LongTermMemory.builder()
        .model(customClientJson, requestJson)
        .storage(adapter, MemoryStorageOptions.builder()
                .allowCreateTables(false)
                .fastPath(fastPathJson)
                .build())
        .hostEmbedding("my-embedding")
        .build();
```

**写入 / 召回 / 管理**（节选，全量见上方 API 文档）：

```java
// 写入对话消息；generateMemory=true 时由抽取模型异步生成记忆片段
Map<String, Object> addResult = memory.addMessages(messages, null, userId, scopeId,
        sessionId, Instant.now(), /*generateMemory*/ true, /*historyMessageCount*/ 0);

// 召回
Map<String, Object> aggregate = memory.searchMemory(query, userId, scopeId, 5); // 变量+总数+语义命中
List<Map<String, Object>> fragments = memory.searchUserMemory(query, userId, scopeId, 10, 0.0);
List<Map<String, Object>> summaries = memory.searchHistorySummary(query, userId, scopeId, 10, 0.0);
List<Map<String, Object>> recent   = memory.recentMessages(userId, scopeId, sessionId, 10);
Map<String, Object> variables      = memory.getVariables(userId, scopeId, null);

// 管理
memory.updateMemory(memId, userId, scopeId, "新内容");
memory.deleteMemory(memId, userId, scopeId);
memory.deleteUserMemory(userId, scopeId);
memory.deleteScopeMemory(scopeId);
memory.deleteMessages(userId, scopeId);
memory.setScopeConfig(scopeId, config); memory.getScopeConfig(scopeId); memory.deleteScopeConfig(scopeId);

// 生命周期
memory.close();  // 释放 Java 侧所有权；已装配消费方自持引用不受影响
```

错误统一 `IllegalStateException`（消息来自 native 的
`{"code":...,"message":...}` JSON，凭据一律脱敏）；`(userId, scopeId)`
双维隔离记忆，`sessionId` 只隔离消息上下文。

**与主线门面的差异**（瘦身决策）：
- `Builder.model(..)` 接受 JSON 字符串（主线是 `ModelClientConfig`/
  `ModelRequestConfig` 类型——本桥不携带主线的 schema 类，避免并存时撞类）；
- `sqlitePath(..)` **不可用**（store-sqlite 已出面）：build()/fromJson()
  fail-fast 拒绝；持久化改用 `storage(adapter, options)` 宿主存储模式；
- `embedding(..)`（HTTP 向量）**不可用**（store-net 已出面）：build() 拒绝；
- `hostEmbedding(..)`（宿主回调 embedding，唯一向量通道）**支持**：注册类为
  本 AAR 的 `com.openjiuwen.memory.JniEmbeddingProvider`，回调协议与主线
  一致；主线 AAR 的 `com.openjiuwen.jni.JniEmbeddingProvider` 注册对本桥
  不可见（双 AAR App 分别注册，provider id 可复用）；
- 宿主回调抽取模型（`client_provider: "Custom"`，唯一抽取模型通道）
  **支持**：注册类为本 AAR 的 `com.openjiuwen.memory.JniModelProvider`，
  回调协议与主线一致；主线 AAR 的 `com.openjiuwen.jni.JniModelProvider`
  注册对本桥不可见（双 AAR App 分别注册，client id 可复用）。注册须发生
  在 `LongTermMemory` 创建之前；
- `inMemory()` 的消息存储为进程内 Rust 实现（原内存 SQLite 的等位替身：
  进程生命周期语义一致，消息全字段保留）；
- 其余 17 个操作方法与主线 `com.openjiuwen.core.memory.LongTermMemory`
  一一对应、行为一致。

## 与主线 AAR 的关系

| | `memory-core-rust` | `agent-core-rust` |
|---|---|---|
| Java 包 | `com.openjiuwen.memory` | `com.openjiuwen.jni` + `com.openjiuwen.core.**` |
| `.so` | `libjiuwen_memory_jni.so` | `libjiuwenrust_jni.so` |
| core feature 面 | 两刀（memory-longterm / models-custom） | `full` |
| 能力 | 长期记忆公共 API（写入/召回/管理，宿主存储 + 端侧回调 + K-V 快链路） | 全量（agent / workflow / a2a / mcp / rail 集成 / ...） |
| 运行时依赖 | gson 2.11.0（自补） | gson / jackson / reactor / slf4j（自补） |

两者可装进同一个 App（类名与库名均隔离，demo `memory_demo` 即双 AAR 并存
验证宿主）。只接 memory 的端用本 AAR 即可，无需主线。

## 自行构建

```sh
# 前置：ANDROID_NDK_HOME 指向 NDK r28c；rustup target add aarch64-linux-android
sh crates/ffi/jni-memory/scripts/android/assemble-aar.sh
# 产物：crates/ffi/jni-memory/target/android-dist/
```
