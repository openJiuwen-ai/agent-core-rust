# Android Lite long-term memory integration

`memory-core-rust-0.2.0.aar` targets arm64-v8a and Android API 26 or later. Add the AAR and Gson 2.11.0 to the host app.

```gradle
dependencies {
    implementation files('libs/memory-core-rust-0.2.0.aar')
    implementation 'com.google.code.gson:gson:2.11.0'
}
```

Implement the v4 `MemoryStorageAdapter` and configure the dictionary and rules through `MemoryStorageOptions.builder().fastPath(fastPathJson)`. Create and invoke `com.openjiuwen.memory.LongTermMemoryLite` on a worker thread.

Implement `memory_users_list` to list users with triples. A SQLite adapter can run `SELECT DISTINCT user_id FROM triples` against the same table. The engine manages write locks in-process.

```java
var options = MemoryStorageOptions.builder().allowCreateTables(true).fastPath(fastPathJson).build();
try (var memory = LongTermMemoryLite.builder().storage(adapter, options).build()) {
    memory.write(userId, "请记住：我喜欢喝茉莉花茶", null);
    var recalled = memory.recall(userId, null, 1, 0.8);
}
```

## Register an embedding provider and run vector recall

The Lite builder keeps the `hostEmbedding("my-embedding")` call from the earlier `LongTermMemory.builder().inMemory().model(...).hostEmbedding("my-embedding").build()` example. Use `LongTermMemoryLite.builder()` with `storage(adapter, options)` for host storage and configure text extraction and validation through `fastPath` in the options. Configure any chat model separately in the host app.

On a worker thread, register the callback in the current process through this AAR's `com.openjiuwen.memory.JniEmbeddingProvider`, then pass the same ID to `hostEmbedding`. This example reuses the `adapter` and `options` above. The host supplies `embeddingCallback`, and `512` is the example model's output dimension.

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

The callback receives `{"texts":["..."],"batch_size":null}` and returns `{"embeddings":[[...],...]}` in input order. Each vector must have the registered dimension. The callback runs synchronously and invokes the host's embedding model, for example an on-device ONNX BGE model. An app that also uses the mainline Core AAR registers callbacks separately for each AAR.

Pass text or triples to `write` and text to `recall`. Lite calls the provider as needed when updating the vector index or running a semantic query, and returns matches that meet the recall criteria in `vector_hits`. For K-V only, omit `hostEmbedding` as in the preceding example. Calling `recall(userId, null, ...)` reads that user's records and variables directly without computing a query vector.

See the [Lite Android API](../../../docs/en/2.开发指南/API文档/jni-memory/memory/long_term_memory.md) for the write, recall, storage, and logging contracts.
