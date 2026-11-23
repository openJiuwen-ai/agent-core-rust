# memory-core-rust Android 接入说明

[English](Android-Integration-EN.md)

`memory-core-rust-<version>.aar` 是 openjiuwen-core 长期记忆引擎的
**memory 专属** Android 产物——`agent-core-rust` AAR 的对位轻量版：
只含长期记忆公共 API 的 Java 门面 + 一个只编了五把 feature 刀的
`.so`（`memory-longterm` / `store-sqlite` / `store-net` /
`models-openai` / `models-custom`），不携带 workflow / a2a / mcp /
multi-agent 等其余能力。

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

**创建**（两种入口，模型配置 JSON 与主线 `fromJson` 同构）：

```java
// 1) JSON 入口
LongTermMemory memory = LongTermMemory.fromJson(clientJson, requestJson,
        "{\"backend\":\"sqlite\",\"sqlite_path\":\"/data/data/<pkg>/files/memory.db\"}");
// 2) Builder 入口（inMemory() 可切换进程内后端，适合临时/单会话场景）
LongTermMemory memory = LongTermMemory.builder()
        .sqlitePath("/data/data/<pkg>/files/memory.db")   // 或 .inMemory()
        .model(clientJson, requestJson)                    // 抽取模型（可与对话模型不同）
        // .embedding("text-embedding-v3", "https://.../v1", "sk-...", 1024)  // 可选语义检索
        .build();

// 3) 端侧/自管 HTTP embedding 回调（可选，与 embedding(...) 二选一）
//    回调注册到本 AAR 的 .so；注册表与主线 AAR 互不可见。
JniEmbeddingProvider.register("my-embedding", 512, requestJson -> {
    // requestJson: {"texts":["..."],"batch_size":null}
    // 成功返回 {"embeddings":[[...],...]}，失败返回 {"error":"..."}；回调在阻塞线程执行
    ...
});
LongTermMemory onDevice = LongTermMemory.builder()
        .sqlitePath("/data/data/<pkg>/files/memory.db")
        .model(clientJson, requestJson)
        .hostEmbedding("my-embedding")   // 与 register 的 providerId 一致
        .build();

// 4) 端侧/自管 LLM 回调（可选）：记忆抽取模型走宿主推理（如端侧 MNN）
//    注册表同样随本 AAR 的 .so 隔离；client_provider 置 "Custom"，
//    client_id 与 register 的一致；须在创建 LongTermMemory 之前注册。
JniModelProvider.register("mnn-model", requestJson -> {
    // requestJson: CustomModelRequest JSON（call_id/model/messages/tools/config/stream/timeout_ms）
    // 成功返回 AssistantMessage JSON，失败返回 {"error":"..."}；回调在阻塞线程执行，可阻塞数秒
    ...
});
String customClientJson = "{\"client_id\":\"mnn-model\",\"client_provider\":\"Custom\","
        + "\"api_key\":\"\",\"api_base\":\"\"}";
LongTermMemory onDeviceLlm = LongTermMemory.builder()
        .sqlitePath("/data/data/<pkg>/files/memory.db")
        .model(customClientJson, requestJson)
        .hostEmbedding("my-embedding")   // 可与端侧 embedding 组合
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
- `hostEmbedding(..)`（宿主回调 embedding）**支持**：注册类为本 AAR 的
  `com.openjiuwen.memory.JniEmbeddingProvider`，回调协议与主线一致；主线 AAR 的
  `com.openjiuwen.jni.JniEmbeddingProvider` 注册对本桥不可见（双 AAR App 分别
  注册，provider id 可复用）；
- 宿主回调抽取模型（`client_provider: "Custom"`）**支持**：注册类为本 AAR 的
  `com.openjiuwen.memory.JniModelProvider`，回调协议与主线一致；主线 AAR 的
  `com.openjiuwen.jni.JniModelProvider` 注册对本桥不可见（双 AAR App 分别注册，
  client id 可复用）。注册须发生在 `LongTermMemory` 创建之前；
- 其余 17 个操作方法与主线 `com.openjiuwen.core.memory.LongTermMemory`
  一一对应、行为一致。

## 与主线 AAR 的关系

| | `memory-core-rust` | `agent-core-rust` |
|---|---|---|
| Java 包 | `com.openjiuwen.memory` | `com.openjiuwen.jni` + `com.openjiuwen.core.**` |
| `.so` | `libjiuwen_memory_jni.so` | `libjiuwenrust_jni.so` |
| core feature 面 | 五刀（memory-longterm / store-sqlite / store-net / models-openai / models-custom） | `full` |
| 能力 | 长期记忆公共 API（写入/召回/管理） | 全量（agent / workflow / a2a / mcp / rail 集成 / ...） |
| 运行时依赖 | gson 2.11.0（自补） | gson / jackson / reactor / slf4j（自补） |

两者可装进同一个 App（类名与库名均隔离，demo `memory_demo` 即双 AAR 并存
验证宿主）。只接 memory 的端用本 AAR 即可，无需主线。

## 自行构建

```sh
# 前置：ANDROID_NDK_HOME 指向 NDK r28c；rustup target add aarch64-linux-android
sh crates/ffi/jni-memory/scripts/android/assemble-aar.sh
# 产物：crates/ffi/jni-memory/target/android-dist/
```
