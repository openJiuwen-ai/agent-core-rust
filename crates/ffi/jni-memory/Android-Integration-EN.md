# memory-core-rust Android Integration Guide

`memory-core-rust-<version>.aar` is the **memory-only** Android artifact of the openjiuwen-core long-term memory engine — the lightweight counterpart of the `agent-core-rust` AAR: it ships only the long-term memory public API (one Java facade + one native library compiled with the two-knife feature face: `memory-longterm` / `models-custom`), and carries none of the workflow / a2a / mcp / multi-agent capabilities.

**Commercial narrow face (2026-11-26 slimming)**: the SQLite backend (`sqlitePath`), HTTP embedding (`embedding(...)`), and the direct cloud-OpenAI extraction model (`client_provider: "OpenAI"`) are no longer compiled in — configuring them fails fast with an error that names the replacement. The commercial shape is **host storage + on-device model/vector callbacks + the K-V fast path**: persistence goes through `storage(adapter, options)` (the host's own tables) or `inMemory()` (in-process); vectors go through `hostEmbedding(...)`; the extraction model goes through the `JniModelProvider` callback (`client_provider: "Custom"`). Cloud capabilities, when needed, are wrapped as host-side Java callbacks — the AAR itself stays network-free.
**Measured size (PLR-AL00, 2026-11-27)**: the `.so` shrinks from 9,956,648 to **3,803,128 bytes (3.63 MiB, −61.8%)**; the AAR from 4,466,344 to **1,720,778 bytes (−61.5%)**. Beyond the three leaving knives (rusqlite 1.53MB + network 0.9MB + regex 1MB), the std monomorphization copies and unwind metadata cascade down with them. On-device kv-fastpath (32 checks) / kv-fusion (475 checks) match the pre-slimming baseline exactly.

- Change history: see the `feat(jni-memory)` commit on the branch (stage 5 ports the **long-term memory public API** from upstream `7f189379`: full write / recall / management)
- Mainline counterpart: `crates/ffi/jni` (`agent-core-rust` AAR, pinned to `full`)
- Method-level API docs: `docs/en/2.开发指南/API文档/jni-memory/memory/long_term_memory.md`

## Coordinates

Gradle (local-file dependency; publish to a private Maven repository if you prefer coordinates):

```groovy
dependencies {
    implementation files('libs/memory-core-rust-0.1.0.aar')
    // A locally consumed AAR carries no POM — supply the facade's gson yourself
    // (same rule as the mainline AAR).
    implementation 'com.google.code.gson:gson:2.11.0'
}
```

- `minSdk 26`; ABI `arm64-v8a` only
- Consumer toolchain floor: **AGP 7.4 / R8 4.0.63** (classes.jar is `--release 17` bytecode; see the android-profile measurements in the mainline `crates/ffi/jni/pom.xml`)
- `proguard.txt` ships inside the AAR and applies automatically (keeps `com.openjiuwen.memory.**` — JNI registers by name, so obfuscation means `UnsatisfiedLinkError`)

## API (`com.openjiuwen.memory.LongTermMemory`, implements AutoCloseable)

**Create** (model config JSON is isomorphic to the mainline `fromJson`; the extraction model can only go through the `JniModelProvider` callback — `client_provider: "Custom"`):

```java
// 1) JSON entry (backend is in_memory only; sqlite is out of the face and rejected)
LongTermMemory memory = LongTermMemory.fromJson(clientJson, requestJson,
        "{\"backend\":\"in_memory\"}");
// 2) Builder entry (in-process backend: KV/vector/message stores all in-process)
LongTermMemory memory = LongTermMemory.builder()
        .inMemory()
        .model(clientJson, requestJson)                    // extraction model (may differ from the chat model)
        .build();
//    Note: .sqlitePath(...) / .embedding(...) fail fast in this AAR (see the narrow-face note above).

// 3) On-device / self-managed embedding callback (the only vector channel; the callback
//    registers into this AAR's .so; the registry is invisible to the mainline AAR)
JniEmbeddingProvider.register("my-embedding", 512, requestJson -> {
    // requestJson: {"texts":["..."],"batch_size":null}
    // success -> {"embeddings":[[...],...]}; failure -> {"error":"..."}; runs on a blocking thread
    ...
});
LongTermMemory onDevice = LongTermMemory.builder()
        .inMemory()
        .model(clientJson, requestJson)
        .hostEmbedding("my-embedding")   // must match the registered providerId
        .build();

// 4) On-device / self-managed LLM callback: routes the extraction model to host inference
//    (e.g. on-device MNN; cloud models are likewise wrapped as host-side HTTP callbacks).
//    The registry likewise lives in this AAR's .so; set client_provider to "Custom" and
//    client_id to the registered one; register before creating the LongTermMemory.
JniModelProvider.register("mnn-model", requestJson -> {
    // requestJson: CustomModelRequest JSON (call_id/model/messages/tools/config/stream/timeout_ms)
    // success -> AssistantMessage JSON; failure -> {"error":"..."}; runs on a blocking thread, may block for seconds
    ...
});
String customClientJson = "{\"client_id\":\"mnn-model\",\"client_provider\":\"Custom\","
        + "\"api_key\":\"\",\"api_base\":\"\"}";
LongTermMemory onDeviceLlm = LongTermMemory.builder()
        .inMemory()
        .model(customClientJson, requestJson)
        .hostEmbedding("my-embedding")   // combinable with the on-device embedding
        .build();

// 5) Host-storage mode (the recommended persistent shape): every read/write goes through
//    MemoryStorageAdapter into the host's own tables; the AAR creates no tables and writes
//    no files of its own; fast_path is the K-V fast-path configuration.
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

**Write / recall / manage** (abridged; full list in the API docs linked above):

```java
// Write conversation messages; generateMemory=true triggers async LLM extraction
Map<String, Object> addResult = memory.addMessages(messages, null, userId, scopeId,
        sessionId, Instant.now(), /*generateMemory*/ true, /*historyMessageCount*/ 0);

// Recall
Map<String, Object> aggregate = memory.searchMemory(query, userId, scopeId, 5); // variables + total + semantic hits
List<Map<String, Object>> fragments = memory.searchUserMemory(query, userId, scopeId, 10, 0.0);
List<Map<String, Object>> summaries = memory.searchHistorySummary(query, userId, scopeId, 10, 0.0);
List<Map<String, Object>> recent   = memory.recentMessages(userId, scopeId, sessionId, 10);
Map<String, Object> variables      = memory.getVariables(userId, scopeId, null);

// Manage
memory.updateMemory(memId, userId, scopeId, "new content");
memory.deleteMemory(memId, userId, scopeId);
memory.deleteUserMemory(userId, scopeId);
memory.deleteScopeMemory(scopeId);
memory.deleteMessages(userId, scopeId);
memory.setScopeConfig(scopeId, config); memory.getScopeConfig(scopeId); memory.deleteScopeConfig(scopeId);

// Lifecycle
memory.close();  // releases the Java-side handle; attached consumers keep their own reference
```

Errors surface as `IllegalStateException` (message comes from the native
`{"code":...,"message":...}` JSON; credentials are always redacted). Memory is
isolated by the `(userId, scopeId)` pair; `sessionId` only partitions message
context.

**Differences from the mainline facade** (design D8 of the change):
- `Builder.model(..)` takes JSON strings (the mainline takes typed
  `ModelClientConfig`/`ModelRequestConfig` — this bridge does not ship the
  mainline schema classes, avoiding class collisions when both AARs coexist);
- `sqlitePath(..)` is **unavailable** (store-sqlite is out of the narrow face):
  build()/fromJson() reject it and point to the `storage(adapter, options)`
  host-storage mode;
- `embedding(..)` (HTTP vectors) is **unavailable** (store-net is out of the
  face): build() rejects it and points to hostEmbedding;
- `hostEmbedding(..)` (host-callback embedding, the only vector channel)
  **is supported**: register through this AAR's
  `com.openjiuwen.memory.JniEmbeddingProvider`; the callback protocol matches
  the mainline, but registrations made with the mainline
  `com.openjiuwen.jni.JniEmbeddingProvider` are invisible to this bridge
  (dual-AAR apps register with each AAR separately; the provider id may be
  reused);
- the host-callback extraction model (`client_provider: "Custom"`, the only
  extraction-model channel) **is supported**: register through this AAR's
  `com.openjiuwen.memory.JniModelProvider`; the callback protocol matches the
  mainline, but registrations made with the mainline
  `com.openjiuwen.jni.JniModelProvider` are invisible to this bridge
  (dual-AAR apps register with each AAR separately; the client id may be
  reused). Registration must happen before the `LongTermMemory` is created;
- `inMemory()` uses an in-process Rust message store (the drop-in replacement
  for the former in-memory SQLite: same process-lifetime semantics, keeps all
  message fields);
- the remaining 17 operations correspond one-to-one with the mainline
  `com.openjiuwen.core.memory.LongTermMemory` and behave identically.

## Relation to the mainline AAR

| | `memory-core-rust` | `agent-core-rust` |
|---|---|---|
| Java packages | `com.openjiuwen.memory` | `com.openjiuwen.jni` + `com.openjiuwen.core.**` |
| `.so` | `libjiuwen_memory_jni.so` | `libjiuwenrust_jni.so` |
| core feature face | two knives (memory-longterm / models-custom) | `full` |
| Capabilities | long-term memory public API (write / recall / manage; host storage + on-device callbacks + K-V fast path) | full set (agent / workflow / a2a / mcp / rail integration / ...) |
| Runtime deps | gson 2.11.0 (self-supplied) | gson / jackson / reactor / slf4j (self-supplied) |

Both AARs can coexist in one app (package and library names are isolated; the
`memory_demo` project is the dual-AAR verification host). Memory-only apps need
just this AAR.

## Building it yourself

```sh
# Prereq: ANDROID_NDK_HOME pointing at NDK r28c; rustup target add aarch64-linux-android
sh crates/ffi/jni-memory/scripts/android/assemble-aar.sh
# Output: crates/ffi/jni-memory/target/android-dist/
```
