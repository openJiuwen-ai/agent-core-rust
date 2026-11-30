# com.openjiuwen.memory.LongTermMemory

[Module overview](../memory.README.md) · [中文](../../../../../zh/2.开发指南/API文档/jni-memory/memory/long_term_memory.md)

This page documents the long-term memory API of the memory-only AAR (`memory-core-rust`). Method signatures are kept identical to the mainline [`com.openjiuwen.core.memory.LongTermMemory`](../../jni/memory/long_term_memory.md); the only differences are listed under "Differences from the mainline facade" below. Native Rust backend injection and construction are covered by the [Rust long-term memory API](../../core/memory/long_term_memory.md).

## Construction and backends

Entry point: `com.openjiuwen.memory.LongTermMemory`, implementing `AutoCloseable`.

**Commercial narrow face (2026-11-26 slimming; the feature face is two knives, memory-longterm + models-custom)**: the SQLite backend, HTTP embedding, and the direct cloud-OpenAI extraction model are not compiled in — configuring them fails fast with an error naming the replacement. Persistence goes through `storage(adapter, options)` (host-storage mode); vectors through `hostEmbedding(...)`; the extraction model through the `JniModelProvider` callback (`client_provider: "Custom"`).

- `fromJson(modelClientJson, modelRequestJson, memoryJson)` — the JSON entry. `backend` defaults to `in_memory` (in-process KV / vector / message stores); `sqlite` requires `store-sqlite` (out of the face) and is rejected at creation. The model client JSON must contain `client_id`, `client_provider`, `api_key`, `api_base` (fully isomorphic to the mainline `fromJson`).
- `builder()` — the `inMemory()` backend or `storage(adapter, options)` host-storage mode (**the recommended persistent shape**); `sqlitePath(path)` is **unavailable** (store-sqlite is out of the face; build() rejects it and points to the storage mode); `model(modelClientJson, modelRequestJson)` takes **JSON strings** (this bridge does not ship the mainline `ModelClientConfig` / `ModelRequestConfig` schema classes); `embedding(modelName, baseUrl, apiKey, dimension)` is **unavailable** (store-net is out of the face; build() rejects it and points to hostEmbedding). `inMemory()` uses an in-process Rust message store (the drop-in replacement for the former in-memory SQLite: same process-lifetime semantics, keeps all message fields).
- `hostEmbedding(providerId)` — **the only vector channel** (optional; omit it for a pure variables/message mode): uses a host-registered on-device / self-managed embedding callback. The callback must first be registered through this AAR's `com.openjiuwen.memory.JniEmbeddingProvider.register(providerId, dimension, callback)` — **the registry lives inside `libjiuwen_memory_jni.so`**, so registrations made with the mainline `com.openjiuwen.jni.JniEmbeddingProvider` are invisible to this bridge (dual-AAR apps register with each AAR separately; the provider id may be reused). The callback protocol matches the mainline: request `{"texts":["..."],"batch_size":null}`, success `{"embeddings":[[...],...]}`, failure `{"error":"..."}`; vector dimensions must match the registered value; the callback runs synchronously on a blocking thread — never hop to the UI thread to wait for it. Cloud-side vectorization is wrapped as a host-side HTTP callback (the AAR itself stays network-free).
- Host model callback `JniModelProvider.register(clientId, callback)` — optional: routes the memory extraction model to on-device / self-managed inference (e.g. on-device MNN) instead of HTTP model calls. The callback must be registered through this AAR's `com.openjiuwen.memory.JniModelProvider.register(clientId, callback)` **before** creating the `LongTermMemory` — the registry likewise lives inside `libjiuwen_memory_jni.so`, so registrations made with the mainline `com.openjiuwen.jni.JniModelProvider` are invisible to this bridge (dual-AAR apps register with each AAR separately; the client id may be reused). The model client JSON uses `"client_provider":"Custom"` + `"client_id":"<registered id>"` (`api_key` / `api_base` may be empty strings); the native side resolves by client id at creation time, so an unregistered id fails the creation immediately. The callback protocol matches the mainline: request is a `CustomModelRequest` JSON (carrying `call_id`/`model`/`messages`/`tools`/`config`/`stream`/`timeout_ms`), success returns an `AssistantMessage` JSON, failure returns `{"error":"..."}`; the callback runs synchronously on a blocking thread and may block for seconds.
- K-V rule fast-path configuration is optional (see [K-V rule fast path](#kv-rule-fast-path) below): `builder.fastPath(fastPathJson)` (default backends) or `MemoryStorageOptions.Builder.fastPath(...)` (host-storage mode); the `fast_path` section of the `fromJson` `memoryJson` is isomorphic. Omitted means disabled — behavior is unchanged from earlier versions.
- Runtime dependency: consumers supply `com.google.code.gson:gson:2.11.0` themselves (a locally consumed AAR carries no transitive dependencies).

## Instance methods and native operations

`userId` and `scopeId` are required in the table below; every instance method is `synchronized`. Request fields use snake_case and are dispatched through the low-level `JniLongTermMemory.operate(memoryId, requestJson)`.

| Java method | JNI `operation` | Return value and semantics |
| --- | --- | --- |
| `searchMemory(query, userId, scopeId, limit)` | — (`search`) | `Map<String,Object>`, aggregate recall: variables + total + semantic hits |
| `searchUserMemory(query, userId, scopeId, limit, threshold)` | `search_user_mem` | `List<Map<String,Object>>`, non-summary fragments |
| `searchHistorySummary(query, userId, scopeId, limit, threshold)` | `search_user_history_summary` | `List<Map<String,Object>>`, summaries |
| `listMemories(userId, scopeId, pageSize, pageIndex, memoryType)` | `get_user_mem_by_page` | `List<Map<String,Object>>`, pages start at 1; `null` type disables filtering |
| `userMemoryTotal(userId, scopeId)` | `user_mem_total_num` | `int`, counts user-profile fragments only; overflow throws `ArithmeticException` |
| `getVariables(userId, scopeId, names)` | `get_variables` | `Map<String,Object>`; `names=null` means all; explicitly requested missing variables keep the key with a null value |
| `updateVariables(userId, scopeId, values)` | `update_variables` | `void`, updates existing variables only, never creates |
| `deleteVariables(userId, scopeId, names)` | `delete_variables` | `void`, deletes by name |
| `updateMemory(memId, userId, scopeId, content)` | `update_mem_by_id` | `void`, no-op for a missing id |
| `deleteMemory(memId, userId, scopeId)` | `delete_mem_by_id` | `void`, deletes one memory |
| `deleteUserMemory(userId, scopeId)` | `delete_mem_by_user_id` | `void`, deletes the user's memories in the scope |
| `deleteScopeMemory(scopeId)` | `delete_mem_by_scope` | `void`, deletes every user's memories in the scope |
| `recentMessages(userId, scopeId, sessionId, limit)` | `get_recent_messages` | `List<Map<String,Object>>`, recent messages in chronological order |
| `deleteMessages(userId, scopeId)` | `delete_messages_by_user_and_scope` | `void`, removes message history across sessions |
| `addMessages(messages, agentConfig, userId, scopeId, sessionId, timestamp, generateMemory, historyMessageCount)` | `add_messages_full` | `Map<String,Object>`, generation result; `timestamp` is a nullable `Instant` |
| `setScopeConfig(scopeId, config)` | `set_scope_config` | `void`, stores the scope config |
| `getScopeConfig(scopeId)` | `get_scope_config` | `Map<String,Object>` or `null`, redacted config |
| `deleteScopeConfig(scopeId)` | `delete_scope_config` | `void`, deletes the config and clears the cache |

`memoryType` values and field conventions (`mem_id`/`content`/`type`/`timestamp`; search items carry `mem_info` + `score`) match the mainline — see the [mainline page](../../jni/memory/long_term_memory.md).

## K-V rule fast path

The write side gains a rule short-circuit layer in front of the model extraction (mechanically aligned with the mainline duplex Matcher fast path): a dictionary-rule hit completes variable persistence with zero model calls, and directive gating skips batches that carry no explicit memory instruction. The dictionary is a host-owned business data asset, never bundled in the AAR — read the JSON text from assets (or any source) and inject it through configuration; the Rust side defines only the schema and validates on load (blank/duplicate keys or malformed content fail fast at creation time).

### Configuration shape

The `fast_path` section (three isomorphic entry points: `builder.fastPath(...)` / the `memoryJson` top level / `MemoryStorageOptions.Builder.fastPath(...)`):

```jsonc
{
  "directive_gated": true,           // directive gating: batch user messages without "remember" etc. skip extraction
  "kv_write_fast_path": true,        // write fast path: after the gate passes, dictionary rule extraction (zero model)
  "memory_directives": ["记住"],      // optional: overrides the directive word list (built-in CN/EN list by default)
  "dictionary": {                     // the K-V dictionary (required when kv_write_fast_path is true)
    "version": 1,
    "profile_variables": [ ... ],     // open profile slots (name / drink / food / residence)
    "dictionary": [                   // vehicle-preference entries: key/type/range/values/triggers/aliases
      { "key": "氛围灯颜色", "type": "enum", "values": ["红", "蓝"],
        "triggers": ["氛围灯颜色", "红色", "蓝色"], "aliases": { "暖光": "红" } }
    ],
    "fusion": {                       // optional: recall-fusion override tables (built-in L0 defaults otherwise)
      "anchors": { "氛围灯": ["氛围灯颜色", "氛围灯模式", "氛围灯亮度"] },
      "modifiers": { "氛围灯颜色": "色" },
      "preference_markers": ["喜欢", "习惯"],
      "command_verbs": ["打开", "关闭"]
    }
  }
}
```

Switch matrix (aligned with the BBP demo host implementation):

| `directive_gated` | `kv_write_fast_path` | Behavior |
| --- | --- | --- |
| false | false | fast path not installed (original model path) |
| true | false | gating only: no directive short-circuits the skip; a present directive passes through to the model (A/B comparison) |
| true | true | gating + dictionary rule extraction (hit persists with zero model calls; miss synthesizes "no key information" and stores nothing) |
| false | true | no gate — rule extraction runs directly |

### KvQueryFuser (recall query fusion)

```java
// com.openjiuwen.memory.KvQueryFuser — static pure function, stateless, zero model
String fused = KvQueryFuser.fuse(query, variablesJson, dictionaryJson);
// "打开氛围灯" + {"氛围灯颜色":"红"} → "打开红色的氛围灯"
```

- `variablesJson` — the `variables` section of the `searchMemory` result (a JSON object; values may be strings or numbers);
- `dictionaryJson` — the same dictionary JSON text used for the engine configuration (optional `fusion` override section included);
- three iron rules: command-only fusion (preference statements / questions / no command verb return the query unchanged); query wins on conflict (recall only fills gaps); dirty-recall guard (out-of-enum / out-of-range values are blocked);
- fault tolerance: invalid arguments or a malformed dictionary return the **original query** (no exception — the fusion bypass never breaks the conversation).

## Parameters, errors, and lifecycle

- `scopeId` must be non-blank, contain no `/`, and be at most 128 Unicode code points; `userId`, `sessionId`, `memId` must be non-blank. Retrieval counts and page sizes are in `1..1000`; pages start at 1; `threshold` must be finite.
- `historyMessageCount >= 0`; `messages` is a list of objects matching the Rust `BaseMessage` structure, each with a string `role`; `agentConfig=null` uses defaults; `timestamp=null` uses the core default, non-null values are passed as RFC 3339.
- Without a `hostEmbedding(...)`, both vector searches validate input and return empty lists; variables, message history, config, and non-vector management operations are unaffected.
- `getScopeConfig` recursively removes `api_key`, `apiKey`, `authorization`, `Authorization`.
- Parameter errors throw `IllegalArgumentException`; calls after close and native errors throw `IllegalStateException` (message carries the native error code). `close()` is idempotent and only releases the Java handle — host-storage data is not deleted.
- Instance calls on the same Java object are serialized; on Android, create and invoke on worker threads.

## Differences from the mainline facade

| Aspect | Mainline (`com.openjiuwen.core.memory`) | This bridge (`com.openjiuwen.memory`) |
| --- | --- | --- |
| `Builder.model(...)` form | typed `ModelClientConfig` / `ModelRequestConfig` objects | **JSON strings** (isomorphic to `fromJson`) |
| `Builder.hostEmbedding(...)` (host callback embedding) | supported (`com.openjiuwen.jni.JniEmbeddingProvider`) | **supported — the only vector channel** (`com.openjiuwen.memory.JniEmbeddingProvider`; the registry is isolated per `.so` — dual-AAR apps register with each AAR separately) |
| Host-callback extraction model (`client_provider: "Custom"`) | supported (`com.openjiuwen.jni.JniModelProvider`) | **supported — the only extraction-model channel** (`com.openjiuwen.memory.JniModelProvider`; the registry is isolated per `.so` — dual-AAR apps register with each AAR separately) |
| `Builder.embedding(...)` HTTP vectors | trimmed per `l1/l2/full` profile | **unavailable** (store-net left the commercial narrow face; build() rejects it) |
| `Builder.sqlitePath(...)` SQLite backend | trimmed per profile | **unavailable** (store-sqlite left the face; build() rejects it — persistence goes through `storage(adapter, options)`) |
| Capabilities | full set (agent / workflow / a2a / mcp / rail integration) | long-term memory public API only (host storage + on-device callbacks + K-V fast path) |
| `.so` / packages | `libjiuwenrust_jni.so` / `com.openjiuwen.jni` etc. | `libjiuwen_memory_jni.so` / `com.openjiuwen.memory` (both AARs can coexist in one app) |

## Verification entry points

- Rust parameter validation and operation dispatch: unit tests in `crates/ffi/jni-memory/src/long_term_memory.rs` / `agent_memory.rs` / `host_storage.rs` / `host_embedding.rs` / `host_model.rs` / `query_fuser.rs` (`cargo test -p openjiuwen-memory-jni`, 35 tests).
- Fast-path rules and engine wiring: unit tests in `crates/core/src/memory/long_term/fastpath/` plus the dataset regression in `crates/core/tests/memory_fastpath.rs` (200 extraction + 50 fusion eval cases + engine contracts; data assets live in `crates/core/tests/data/`).
- Desktop JVM end-to-end smoke: write → read-back → recall → delete → in-memory → scope config → reject-after-close (9 steps, no network).
- On-device entry: the demo project `Jiuwen-BBP/mock_services/memory_context_demo` (dual-AAR coexistence with the mainline; kv-fastpath / kv-fusion phases are covered in the demo docs).

AAR assembly: `sh crates/ffi/jni-memory/scripts/android/assemble-aar.sh` (requires `ANDROID_NDK_HOME`; output lands in `crates/ffi/jni-memory/target/android-dist/`).
