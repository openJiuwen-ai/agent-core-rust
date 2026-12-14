# Android 长期记忆 Lite 接入

`memory-core-rust-0.2.0.aar` 适用于 arm64-v8a、Android API 26 及以上。宿主 Gradle 工程依赖此 AAR 和 Gson 2.11.0。

```gradle
dependencies {
    implementation files('libs/memory-core-rust-0.2.0.aar')
    implementation 'com.google.code.gson:gson:2.11.0'
}
```

使用 `com.openjiuwen.memory.LongTermMemoryLite`。先实现 v4 `MemoryStorageAdapter`，再通过 `MemoryStorageOptions.builder().fastPath(fastPathJson)` 提供词典和规则配置。创建和调用在 Android 工作线程执行。

Adapter 用 `memory_users_list` 枚举已有三元组的用户，SQLite 可从同一张表执行 `SELECT DISTINCT user_id FROM triples`。写锁在引擎进程内。

```java
var options = MemoryStorageOptions.builder().allowCreateTables(true).fastPath(fastPathJson).build();
try (var memory = LongTermMemoryLite.builder().storage(adapter, options).build()) {
    memory.write(userId, "请记住：我喜欢喝茉莉花茶", null);
    var recalled = memory.recall(userId, null, 1, 0.8);
}
```

## 注入 embedding 并进行向量召回

旧版 `LongTermMemory.builder().inMemory().model(...).hostEmbedding("my-embedding").build()` 中的 `hostEmbedding("my-embedding")` 写法在 Lite 中仍然适用。Lite 使用 `LongTermMemoryLite.builder()`，通过 `storage(adapter, options)` 接入宿主存储，通过 `options` 中的 `fastPath` 配置完成文本抽取和校验。聊天模型仍由宿主单独配置。

在工作线程上，先用本 AAR 的 `com.openjiuwen.memory.JniEmbeddingProvider` 在当前进程注册回调，再把同一个 ID 传给 `hostEmbedding`。下例复用上面的 `adapter` 和 `options`，`embeddingCallback` 由宿主实现，`512` 是示例模型的输出维度。

```java
JniEmbeddingProvider.register("my-embedding", 512, embeddingCallback);

try (var memory = LongTermMemoryLite.builder()
        .storage(adapter, options)
        .hostEmbedding("my-embedding")
        .build()) {
    memory.write(userId, "请记住：我喜欢喝茉莉花茶", null);
    var recalled = memory.recall(userId, "我喜欢喝什么茶？", 1, 0.8);
}
```

回调接收 `{"texts":["..."],"batch_size":null}`，按输入顺序返回 `{"embeddings":[[...],...]}`。每条向量的长度须等于注册时声明的维度。回调同步执行，由宿主调用自己的 embedding 模型，例如端侧 ONNX BGE。与主线 Core AAR 同时使用时，两个 AAR 的回调分别注册。

调用 `write` 或 `recall` 时传文本或三元组即可。Lite 在更新向量索引或处理语义查询时按需调用该回调，并将满足条件的匹配放入 `vector_hits`。只用 K-V 时可按前一个示例省略 `hostEmbedding`。调用 `recall(userId, null, ...)` 直查该用户的记录和变量，无需计算查询向量。

完整的写入、召回、宿主存储和日志契约见 [Lite Android API](../../../docs/zh/2.开发指南/API文档/jni-memory/memory/long_term_memory.md)。
