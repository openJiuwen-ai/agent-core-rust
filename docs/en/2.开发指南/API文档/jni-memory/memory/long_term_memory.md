# com.openjiuwen.memory.LongTermMemoryLite

[Module overview](../memory.README.md) · [中文](../../../../../zh/2.开发指南/API文档/jni-memory/memory/long_term_memory.md)

This page documents the lite long-term-memory API of the memory-only AAR (`memory-core-rust`, 0.2.0+). The AAR compiles only core's `memory-longterm-lite` engine (the fast-path subset split out of the mainline `memory::long_term`, compiled independently): **writes validate supplied triples or run rule-based text extraction, with zero model calls**, recall is K-V lookup plus sentence-vector search, and triple records persist through the host-storage adapter. The Rust engine lives in `crates/core/src/memory/long_term_memory_lite/`.

**userId is the only user dimension** (the scope dimension was removed): writes, recall, updates, and deletes are all isolated by userId, and vector recall only searches that user's sentences.

## Construction and backends

High-level entry: `com.openjiuwen.memory.LongTermMemoryLite`, implements `AutoCloseable`.

**Lite surface (0.2.0, single feature `memory-longterm-lite`)**: no model-extraction path (the `JniModelProvider` host model callback is out of the surface), no raw-message persistence, no built-in storage backend — **host storage mode is the only persistence form**; vectors go through the `hostEmbedding(...)` host callback.

- `builder().storage(adapter, options)`: **required**. The host-storage adapter (`com.openjiuwen.memory.MemoryStorageAdapter`) takes over all persistent reads/writes; `MemoryStorageOptions.allowCreateTables` only controls adapter initialization. **Contract version v4** (persists triples only; see [Triple-record channel](#triple-record-channel-contract-v4) below).
- `builder().hostEmbedding(providerId)`: optional. The only sentence-vector channel (when absent the vector path is off; K-V lookup still works). The callback must first be registered via this AAR's `com.openjiuwen.memory.JniEmbeddingProvider.register(providerId, dimension, callback)` — the registry lives inside `libjiuwen_memory_jni.so` and is invisible to the mainline AAR. Callback protocol: request `{"texts":["..."],"batch_size":null}`, success `{"embeddings":[[...],...]}`; callbacks run synchronously on a blocking thread — never hop to the UI thread to wait.
- `MemoryStorageOptions.Builder.fastPath(fastPathJson)`: Text extraction requires an enabled rule fast path and a dictionary. The dictionary is a core configuration asset; invalid content fails fast at creation.
- On creation the engine reloads all records from the host tables and **rebuilds the sentence-vector index** (when an embedding callback is configured) — the in-process vector index does not persist across restarts; the builder rehydrates it. The index is bucketed by userId and search stays inside one user's bucket (no cross-user hits).
- Runtime dependency: the host supplies `com.google.code.gson:gson:2.11.0`.

## Instance methods

`userId` is required below; every instance method is `synchronized`. Request fields are snake_case, dispatched through `JniLongTermMemoryLite.operate(memoryId, requestJson)`.

| Java method | JNI `operation` | Return value and semantics |
| --- | --- | --- |
| `write(messages, userId)` | `write` | `Map<String,Object>`: `records` (stored triples) + `sentences` (the composed sentence per record) + `rejected` (dictionary-rejected information rows). Directive-gated short-circuits and dictionary misses are both empty results (nothing stored) |
| `recall(userId, query, topK, threshold)` | `recall` | `Map<String,Object>`: `variables` (the `{relation: object}` view of subject=我) + `records` (that user's records, every subject) + `vector_hits` (query-vector hits with `record`/`sentence`/`score`, best first; searched only inside that user's bucket). A null/blank `query` does lookup only; `topK` in `1..100` |
| `updateRecord(userId, subject, relation, newObject)` | `update_record` | `Map<String,Object>`: the normalized `record` (a `key_aliases` relation is normalized to the canonical key; object notations are normalized to canonical values, numerics as "number + unit", so it may differ from the input) + the new `sentence`. `relation` may be a canonical dictionary key or an alias from the entry's `key_aliases`; a rejected value throws `IllegalStateException`; upsert by `(subject, relation)` (created when absent) |
| `deleteRecord(userId, subject, relation)` | `delete_record` | `long`, affected record count (0 or 1). `relation` may be a canonical dictionary key or an alias from the entry's `key_aliases` |
| `deleteUserRecords(userId)` | `delete_user_records` | `long`, that user's whole record count (the vector bucket is also cleared) |
| `close()` / `isClosed()` / `nativeHandle()` | `destroy` | releases the Java handle (idempotent) |

Perform writes and deletions through the engine. It indexes the final queryable records after commit and refreshes changes from other handles before vector recall.

### Unified write entry point

`write(userId, query, records)` accepts either input. A nonempty `records` list takes priority. Each record is validated and normalized directly, and rejection of the entire list does not trigger text extraction. With null or empty records, provide nonblank user text in `query`. The configured fast path applies directive gating, rule extraction, and validation. Both paths share the same normalization rules: `relation` may be a canonical dictionary key or an alias from an entry's `key_aliases`; `object` accepts many notations (`三档`, `24度`, `百分之三十`, `暖光`), and numerics are stored as "number + unit" (`3档`, `24℃`, `30%`). Both paths return `records`, `sentences`, and `rejected`. A configured dictionary enables enum and numeric range checks. Without a dictionary, supplied records receive format checks only. The existing `write(messages, userId)` call remains available.

```java
memory.write(userId, "请记住：氛围灯我喜欢红色", null);
memory.write(userId, null, List.of(
    Map.of("subject", "我", "relation", "氛围灯颜色", "object", "蓝")));
```

The low-level JNI `write` operation accepts `user_id` and selects nonempty `records`, then `query`, then the existing `messages` input.

## K-V rule fast path

The text extraction path for lite writes (mechanically the same lineage as the mainline fastpath, copied and evolving independently): directive gating turns away turns without memory directives, and dictionary hits produce triples with **zero model calls**. The dictionary is a host-owned business asset — read the JSON text from assets (or anywhere) and inject it via `MemoryStorageOptions.Builder.fastPath(...)`; the Rust side only defines the schema and validates on load (blank/duplicate keys or malformed shapes fail fast at creation).

### Configuration shape

The `fast_path` section:

```jsonc
{
  "directive_gated": true,           // gating: no "remember/记住" directive in the user batch → nothing written this turn
  "kv_write_fast_path": true,        // write fast path: dictionary extraction after the gate (without it, lite writes are a no-op)
  "memory_directives": ["记住"],      // optional: directive table override (built-in bilingual table by default)
  "dictionary": {                     // K-V dictionary (required when kv_write_fast_path=true)
    "version": 1,
    "profile_variables": [ ... ],     // open profile slots (name/drink/food/home)
    "dictionary": [                   // vehicle-preference entries: key/type/range/unit/values/triggers/aliases/key_aliases
      { "key": "氛围灯颜色", "type": "enum", "values": ["红", "蓝"],
        "triggers": ["氛围灯颜色", "红色", "蓝色"], "aliases": { "暖光": "红" } },
      { "key": "空调手动风量", "type": "level", "range": { "min": 1, "max": 7 }, "unit": "档",
        "triggers": ["风量"], "key_aliases": ["空调风速"] }   // key_aliases: a relation written as an alias normalizes to the canonical key
    ],
    "fusion": {                       // optional: value-rendering overrides shared by fusion and sentence composition
      "anchors": { "氛围灯": ["氛围灯颜色", "氛围灯模式", "氛围灯亮度"] },
      "modifiers": { "氛围灯颜色": "色" },
      "preference_markers": ["喜欢", "习惯"],
      "command_verbs": ["打开", "关闭"]
    }
  }
}
```

Switch matrix (lite semantics — there is no model path to fall through to):

| `directive_gated` | `kv_write_fast_path` | lite behavior |
| --- | --- | --- |
| false | false | no extraction (`write` is always a no-op) |
| true | false | gating only: short-circuit without a directive; no extraction with one either (A/B control) |
| true | true | gate + dictionary extraction (hits store with zero model calls; gate passed but no hit → empty, nothing stored) |
| false | true | ignore directives, extract directly |

### Sentence composition and vector recall

Every stored triple is composed into a **user-sounding natural sentence** (the distribution match between stored sentences and recall queries is what embedding similarity rides on):

| Case | Triple | Composed sentence |
| --- | --- | --- |
| Preference (enum/percent/level/number) | (我, 氛围灯颜色, 红) | 我喜欢氛围灯颜色为红色 |
| Named subject | (我老婆, 氛围灯颜色, 红) | 我老婆喜欢氛围灯颜色为红色 |
| Profile slot (string type) | (我, 姓名, 小明) | 我的姓名是小明 |

- Value rendering (红→红色, 30→30%亮度, 24→24度) reuses the dictionary `fusion.modifiers` table — one semantics shared with recall fusion, no second table; failed rendering (unknown key, dirty-value guard) falls back to the possessive form `{subject}的{relation}是{object}`.
- At recall the query is embedded through the host callback and scored against **that user's** stored sentences (vec0 convention `max(0,(1+cos)/2)`: 1.0 identical, 0.5 orthogonal); hits below `threshold` are filtered out. The index is bucketed by userId and scores only after the bucket is selected (no cross-user document can squeeze the top-k window).
- Runtime write or query embedding errors are logged, and primary writes or lookup remain usable. An embedding failure during the build-time index rebuild fails construction.

### KvQueryFuser (recall fusion rewrite)

```java
// com.openjiuwen.memory.KvQueryFuser — static pure function, stateless, zero model calls
String fused = KvQueryFuser.fuse(query, variablesJson, dictionaryJson);
// "打开氛围灯" + {"氛围灯颜色":"红"} → "打开红色的氛围灯"
```

- `variablesJson`: the `variables` section of `recall` (a JSON object, string or numeric values);
- `dictionaryJson`: the same dictionary JSON text the engine was configured with (including the optional `fusion` override);
- three iron rules: only command-shaped queries fuse (preference statements/questions/chit-chat return unchanged); the query wins on conflict (recall only fills gaps); dirty recalled values are blocked (out-of-enum / out-of-range);
- fault tolerance: invalid arguments or a dictionary parse failure **return the original query** (no exception; the fusion bypass never blocks the conversation).

## Triple-record channel (contract v4)

The lite engine produces **triple records** `{subject, relation, object}` that pass unified validation/normalization (relation normalized to a canonical dictionary key or profile slot, including aliases listed in an entry's `key_aliases`; enum aliases → canonical values; percent/level/number are range-checked and normalized to "number + entry `unit`" such as `3档`, `30%`, and `24℃`, or to a trailing-zero-trimmed bare number when `unit` is not configured; object notation shares the rules of utterance extraction, so forms such as `三档`, `二十四度半`, `百分之三十`, and `暖光` all parse; `subject` is format-checked only — subject resolution happens on the extraction side, and unattributable subjects are skipped rather than degraded to 我), then committed to the host adapter in structured batches.

- **Numeric canonical values are "number + unit"**: `records` returned by `write`, `records` and `variables` returned by `recall`, and the `record` returned by `updateRecord` all carry numerics with their unit (`3档`, `30%`, `24℃`). Bare-number records already present in host tables remain readable, composable into sentences, and usable in fusion; they switch to the unit-suffixed form the next time the same record is written. Hosts that compare objects against bare numbers must adjust.
- **`key_aliases` uniqueness**: an alias must be unique across all profile and dictionary entries and must not equal any canonical key; otherwise the dictionary fails to load.

- **Rejection semantics**: per-record; rejected rows ride the batch as `memory_records_rejected` information rows (`reason` codes: `empty_field` / `field_too_long` / `unknown_relation` / `enum_value_rejected` / `numeric_value_rejected` / `numeric_value_unparseable`) for host logging/audit — they are not write commands; `write` never fails because of them. Note that the rule extractor enforces value ranges itself, so out-of-range values are dropped at extraction (never reach the information rows); the rows mainly cover candidates that reached the validator, such as unknown relations.
- **Write batch (`commit`, contract v4)**:
  - `memory_records`: validated triples (upsert by `(write_context, subject, relation)`);
  - `memory_record_deletes`: delete filters (`null` field = that dimension is not filtered; all `null` clears that user's records);
  - `write_context`: `{"user_id": "..."}` (required). **user_id is the write context, not a triple field**.
- **Read (the `read` operation `memory_records_query`)**: payload `{"user_id":"...","subject":null}`, answer `{"records":[{subject,relation,object}]}`. The engine uses it for recall's K-V lookup (the variable view plus all records) and for vector-index rebuilds.
- **Adapter contract version**: `HOST_STORAGE_CONTRACT_VERSION = 4` (triple fields only). Adapters may freely rewrite triples and add business fields before persisting to their own tables; **correctness after rewriting is the host's responsibility** (the AAR never re-checks), and `memory_records_query` must be self-consistent with the rewrite. Note the mainline (full engine) contract remains v2 — one adapter implementation cannot serve both engines.
- **Transactions and failure semantics**: `commit` is the transaction boundary; a batch failure is rolled back wholesale by the adapter and the error propagates to the caller.
- **List users**: `read("memory_users_list", {})` returns `{"user_ids":["..."]}`. Return each user with at least one triple exactly once. SQLite can use `SELECT DISTINCT user_id FROM triples`. The engine coordinates writes in-process and the host persists only triples.

## Parameters, errors, and lifecycle

- `userId` non-blank, no `/`, at most 128 Unicode code points; `subject`, `relation`, `newObject` non-blank; `topK` in `1..100`; `threshold` finite; `messages` each require a string `role`.
- Writes, updates, and deletions use an in-process lock per user. Use a single writer process per store.
- Java argument errors throw `IllegalArgumentException`; calls after close and native errors throw `IllegalStateException` (message carries the native error code). `close()` is idempotent and only releases the Java handle — host data is untouched.
- Calls on one Java object are serialized; create and call on worker threads on Android.

## Differences from 0.1.0 (the full surface)

| Aspect | 0.1.0 (memory-longterm + models-custom) | 0.2.0 (memory-longterm-lite) |
| --- | --- | --- |
| Engine | full `LongTermMemory` (model extraction + search + management) | lite engine (fast-path K-V triples) |
| Write | `addMessages` (message persistence + gen_mem model extraction / fast path) | `write` (supplied triples or rule-based text extraction, zero model; no message persistence) |
| Recall | `searchMemory` / `searchUserMemory` / `searchHistorySummary` / `getVariables` etc. | a single `recall` (K-V lookup + sentence vectors) |
| User dimension | `(userId, scopeId)` two-axis isolation, a dozen scope-config methods | **userId alone** (scope removed) |
| Management | a dozen methods across variables/memories/messages/scope config | `updateRecord` + two delete granularities (single record / by user) |
| Model callback | `JniModelProvider` (custom on-device model) | **out of the surface** (zero-model writes) |
| Host storage / vector callback | `storage(adapter, options)` / `hostEmbedding` | kept (contract v4 supports single-table persistence / the only vector channel) |
| Java classes | `LongTermMemory` / `JniLongTermMemory` | `LongTermMemoryLite` / `JniLongTermMemoryLite` |

## Android debug logs

View INFO messages for `JiuwenMemoryLite` on a test device. These logs contain memory text and triples.

```sh
adb shell setprop log.tag.JiuwenMemoryLite INFO
adb logcat -s JiuwenMemoryLite:I
```

- `operation.input/output` logs JNI requests and results, including writes, recall, and errors.
- `storage.commit.input` logs the record batch sent to the adapter. `storage.query.input/output` logs lookup criteria and the actual records returned by the adapter.
- `embedding.input` logs the texts sent to the host embedding callback. The `kind` is `query` for recall text or `documents` for sentences embedded during writes or index rebuilds. `embedding.output` logs the vector count and dimension, or the error status.
- Long payloads span numbered `part` entries. Set `adb shell setprop log.tag.JiuwenMemoryLite WARN` to suppress INFO messages after testing.

## Verification entry points

- Rust engine and operation dispatch: `crates/core/src/memory/long_term_memory_lite/` + `crates/ffi/jni-memory/src/` — `cargo test -p openjiuwen-core --lib memory::long_term_memory_lite`, `cargo test -p openjiuwen-memory-jni`.

AAR assembly: `sh crates/ffi/jni-memory/scripts/android/assemble-aar.sh` (needs `ANDROID_NDK_HOME`; output in `crates/ffi/jni-memory/target/android-dist/`).
