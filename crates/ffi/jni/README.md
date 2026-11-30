# openjiuwen-jni

JNI bridge that exposes `openjiuwen-core` to Java. Two delivery tracks come out
of this crate, from the same Java sources and the same Rust library:

| Artifact | Consumer |
|---|---|
| `agent-core-rust-<version>.jar` | desktop / server-side Java agents (unchanged) |
| `agent-core-rust-<version>-<profile>.aar` | Android apps (arm64-v8a, minSdk 26), profile: `l0`, `l1`, `l2`, `cockipt_device`, `cockipt_device_no_mcp`, `full` |

The desktop jar keeps its `native/<os>/<arch>/libjiuwenrust_jni.<ext>` layout and
is loaded by `NativeLibLoader` at runtime. The Android AAR is documented below.

**Writing Java against this library?** Read
[`Android-接入说明.md`](Android-接入说明.md) (Chinese) — the single Chinese guide: Android
packaging first (AAR layout, Gradle, R8 keep rules), then the API — model/tool/MCP
configuration, custom rails, building a ReAct agent, prompt construction, streaming, context
persistence — with runnable examples and the on-phone limitations. Desktop exposes Full;
Android exposes only the selected profile's API. The guide labels the required profiles;
this README is the English counterpart for Android packaging.

---

## Android: what you get

```
agent-core-rust-<version>-<profile>.aar
├── AndroidManifest.xml               package=com.openjiuwen.android, minSdkVersion 26
├── classes.jar                       selected Java API, Java 17 bytecode (major version 61), no native/
├── jni/arm64-v8a/libjiuwenrust_jni.so   matching native profile, 16 KB-page aligned
├── build-info.properties             core_profile / cargo_profile / log_feature
├── proguard.txt                      consumer R8 rules — AGP applies them automatically
└── R.txt                             empty (this AAR declares no resources)

agent-core-rust-android-<version>-<profile>-jniLibs.zip
└── arm64-v8a/libjiuwenrust_jni.so    same .so, for projects that place jniLibs themselves
```

The AAR declares **no permissions** — add `android.permission.INTERNET` yourself
if your agent talks to a model or to a remote agent.

`NativeLibLoader` detects Android and loads the library with
`System.loadLibrary("jiuwenrust_jni")` out of the APK's `lib/arm64-v8a/`; it does
**not** unpack to app-private storage (that path is blocked from API 29 on).

## Android: Gradle integration

```gradle
android {
  defaultConfig {
    minSdk 26                                  // the AAR is cut at minSdk 26
    ndk { abiFilters 'arm64-v8a' }              // only this ABI is built
  }
  // Do NOT set coreLibraryDesugaringEnabled — this AAR does not need it:
  //   * String.isBlank/strip*, List.of/Map.of, Objects.requireNonNullElse are
  //     inlined by D8 itself (no desugar library),
  //   * java.time is API 26, i.e. exactly our minSdk,
  //   * records are desugared automatically by D8/R8 at min-api 26.
  packaging { jniLibs { useLegacyPackaging = false } }   // default; leave it — the .so is mmap'd from the APK
  buildTypes { release { minifyEnabled true } }  // the AAR's proguard.txt applies automatically
}

dependencies {
  implementation files('libs/agent-core-rust-<version>-l1.aar')

  // The AAR ships no POM (it is assembled by a script, not by Gradle), so add
  // what you use. All of these are Android-compatible:
  implementation 'com.google.code.gson:gson:2.11.0'                    // streamEvents adapter
  implementation 'com.fasterxml.jackson.core:jackson-databind:2.17.0'  // state serialization
  implementation 'io.projectreactor:reactor-core:3.6.2'                // Runner's Flux/Mono surface
  implementation 'org.slf4j:slf4j-api:2.0.9'                           // or your Android logging binding
}
```

**Build-tooling floor: AGP 7.4 (R8 4.0.63).** The AAR carries Java 17 bytecode
and the consumer's R8 has to read it before dexing. Measured against this
module's historical, unprofiled 536-class tree: R8 3.0.73 rejects v61 outright, 3.3.75 reads v61
but rejects a sealed class used as a program class (`Result` is a sealed
interface), and 4.0.63 and up are fine. Java 21 bytecode would have needed AGP
8.3, which is why the Android variant compiles with `--release 17`.

**Do not add your own keep rules for `com.openjiuwen.**`** — the AAR's
`proguard.txt` already keeps the whole namespace, and it has to: the Rust side
binds native methods by name, looks up 30 hard-coded class paths, reads fields
such as `agentId` by name, and the Java side reflects on private members
(`ControllerAccess`, `TaskScopedAgentSessionApi`, `LogManager`,
`StatusCode.valueOf`) while Jackson/Gson derive JSON keys from field names. The
shipped rules were previously validated by running R8 full mode (shrink + obfuscate +
optimize) directly on the AAR's `classes.jar`: R8 4.0.63 and 8.10.21 both pass,
every kept name survived, and dropping the keep rules shrank all 536 historical classes
away. Narrowing the rules is possible but **must** be re-verified on a device.

## Android: calling in

API names and behavior follow the desktop Full API within the selected profile. **Application code uses
`com.openjiuwen.core` and `com.openjiuwen.extensions` only.** `com.openjiuwen.jni`
is the internal Rust-linking bridge and is not part of the public surface; the
examples below never touch it.

```java
AgentCard card = AgentCard.builder().id("my-agent").name("MyReAct").description("desc").build();
ReActAgent agent = new ReActAgent(card);          // registers itself on construction
agent.configure(config);                          // a ReActAgentConfig POJO
agent.registerTool(tool);                         // com.openjiuwen.core.foundation.tool.Tool
Object result = Runner.runAgent(agent, Map.of("query", "hi"), "session-1", null);
Iterator<Object> stream = agent.stream(Map.of("query", "hi"), null, List.of());
agent.destroy();
```

Note `session` must not be `null` when you pass an agent *instance*
(`Runner.runAgent` throws `IllegalArgumentException`); with the public
`ReActAgent` the conversation identity actually comes from `inputs`'
`"conversation_id"`. See the Chinese guide for the full walkthrough.

**Pass configuration explicitly.** Do not rely on environment variables for
`api_base` / `api_key`: `System.getenv` is empty for apps, and `~` / `HOME` do
not exist.

### Threads

- Java → Rust: call the native methods from any thread.
- Rust → Java (tool execution, rail callbacks, stream chunks): Rust attaches to
  the JVM first, then calls back. Callbacks run on Rust's tokio worker threads —
  keep the lambdas you pass to `LocalFunction`, `registerCallback` and the
  streaming consumer short.

  Callbacks are registered with `agent.registerCallback(AgentCallbackEvent,
  Consumer, priority)`; a whole rail goes in with `agent.registerRail(AgentRail)`.
  Both work on both agents: `ReActAgent` and `DuplexReActAgent` each override
  `registerRail` and bridge every overridden hook into Rust (the single-agent
  bridge goes through `JniReActAgent.registerCallback`, which returns a key that
  `unregisterRail` later removes — the duplex path returns no key, so
  `unregisterRail` there only drops tool cards). Rails carrying tools also
  register those tools with the agent (see the Chinese guide §7.2/§7.3 for the
  boundaries). Eight of the ten events are delivered (invoke / model / tool,
  incl. their exception hooks); `BEFORE_TASK_ITERATION` /
  `AFTER_TASK_ITERATION` have no boundary in the single-agent Rust loop.
  Priority is a *descending* sort — higher runs first.

- The JVM does not exit on its own after `stream`, or after any duplex
  `runAgent` round (even with `llmStreaming(false)`): `attach_current_thread_permanently`
  leaves a non-daemon thread attached.

## Android: what does not work on a phone

| Surface | Why |
|---|---|
| `SysOperation` local shell / code execution (`JniSysOperation`) | apps cannot exec arbitrary programs |
| MCP servers started as **stdio** processes (`npx` / `uvx` style) | no child processes; HTTP-transport MCP works |
| `plugin` dynamic-library plugins (`JniPluginManager`) | loading `.so` from app-private storage is blocked from API 29 |
| `~` / `HOME` expansion, `System.getenv` config | neither exists on Android |
| JUL / `env_logger` stderr output | redirect stderr to logcat to see it |
| Java-side HTTP model clients | `java.net.http` is **not in android.jar** (see below) |

### Known limitation: `java.net.http`

Five classes reference `java.net.http`, which Android does not ship:
`core/foundation/llm/model_clients/{Base,OpenAiCompatible,DashScope,
InferenceAffinity}ModelClient` and `core/common/security/SslUtils`. They are
**not wired into the product** — the Java model-client factory registration is a
no-op and model calls go through `JniModelClient` into Rust (reqwest), so the
framework never instantiates them; only a host that `new`s one directly would hit
`NoClassDefFoundError`. The AAR's `proguard.txt` `-dontwarn`s them so R8 does not
fail the build. If you need Java-side model clients on Android, they must be
rewritten (OkHttp / `HttpURLConnection`).

## Building the artifacts

Run Bash from the repository root (Git Bash on Windows). Configure
`crates/ffi/jni/scripts/android/android-build.conf`, for example:

```ini
core_profile=cockipt_device
cargo_profile=release
log_feature=max_level_debug
```

```sh
export ANDROID_NDK_HOME="<Android NDK root>"
sh crates/ffi/jni/scripts/android/assemble-aar.sh
# -> crates/ffi/jni/target/android-dist/cockipt_device/agent-core-rust-<version>-cockipt_device.aar

# Native only, with the same configuration
sh crates/ffi/jni/build-android.sh

# All six Java profiles; omit --java-only to cross-build and package all six
sh crates/ffi/jni/scripts/android/profile-matrix.sh --java-only
```

| Profile | Capabilities |
| --- | --- |
| L0 | ReAct, OpenAI-compatible models, local tools, context, basic Session / Runner, SysOperation |
| cockipt_device | L0 plus custom models, SQLite, long-term memory, Multi-Agent and local Duplex (`duplex_local`, which brings MCP). Excludes A2A, Workflow, ControllerAgent, external-memory framework, network Redis, HTTP embedding / reranker, DashScope multimodal, Inference Affinity, and REST |
| cockipt_device_no_mcp | `cockipt_device` without MCP: Multi-Agent plus the local Duplex core (`duplex_core`), local-function tools, local async tool runtime and merge/one-speak. Excludes MCP, A2A, Workflow, ControllerAgent, network Redis, HTTP embedding / reranker, DashScope, Inference Affinity and REST |
| Standard L1 | Direct Core L1 forwarding: extended models, MCP, REST, SQLite, Redis, HTTP embedding, long-term and external memory, and the basic A2A client |
| L2 / Full | Direct full Core forwarding; adds Controller, Duplex, Workflow, Multi-Agent, A2A server and remote Agent hosting / streaming |

JNI `l0/l1/l2/full` now directly forward Core presets; `cockipt_device` and
`cockipt_device_no_mcp` are JNI-only and leave Core presets unchanged. A Core
feature does not imply a complete Java wrapper. SysOperation remains in every
profile. `RedisStore` / `JniRedisStore` currently bridge to an in-process KV
implementation, not network Redis. Device memory excludes network
`Builder.embedding(...)` (needs `store-net`) and rejects that HTTP embedding in JSON.
Host-callback vectors are available via `JniEmbeddingProvider.register` and
`Builder.hostEmbedding(providerId)`. A2A discovery / card conversion / cancellation
start at standard L1, while `A2aCapableRemoteAgent` and its streaming factory
require L2 / Full. The Android `java.net.http` limitation above still applies;
model calls should use JNI.

`cockipt_device_no_mcp` targets hosts that only register local-function tools but
still need Multi-Agent + Duplex local execution, local async tools and
merge/one-speak. It compiles `duplex_core` instead of `duplex_local`, so the
native library does not link `rmcp` / `reqwest-sdk`, and no MCP JNI method or
MCP Java API is registered or packaged.

Consumers of the earlier trimmed JNI L1 should choose `cockipt_device`, or
standard `l1` if embedding is needed. Android disables default features, selects
the configured profile and log ceiling, and compiles a separate generated Java
source tree. Desktop remains Full by default. Include one AAR profile per app
and recompile when switching; dynamic configuration must respect Core capabilities.

`cargo_profile=release` or `size` selects optimization and native output paths.
`ANDROID_BUILD_CONFIG` selects another configuration file. `--skip-native` checks
configuration and SHA-256 metadata; `--skip-java` still verifies classes, type
references and positive / negative consumer compilation. Update
`java-api-tiers.tsv` for every added or removed Java source; shared-source regions
use `ANDROID_PROFILE_BEGIN:cockipt_device`, `:l1`, `:l2`, `:workflow`,
`:a2a_remote`, `:controller_agent` or `:mcp` with `ANDROID_PROFILE_END`.
`cockipt_device` and `cockipt_device_no_mcp` are non-linear and read their exact
Java membership from `java-api-cockipt-device.tsv` and
`java-api-cockipt-device-no-mcp.tsv`; add every new Java class those profiles
need there. See the [JNI feature guide](../../../docs/architecture/rust编译特性与功能裁剪/en/JNI编译特性与功能裁剪.md)
for the complete capability matrix, configuration and migration rules.

Prerequisites for the Android track: an Android NDK (r28 or newer; r28 aligns
`LOAD` segments to 16 KB by default), `rustup target add aarch64-linux-android`,
JDK 21, Maven, and `file/readelf/nm`
for ELF checks. **Gradle/AGP are not required** —
the AAR is assembled with the JDK `jar` tool, and the packaging steps assert the ELF machine is ARM aarch64, that every
`LOAD` segment is aligned to at least `0x4000`, and that `JNI_OnLoad` is exported
(there are zero `Java_*` exports by design: every native face is registered by
name from `JNI_OnLoad`).

## Status

The Android track supports profile-specific AAR packaging and consumer R8 rules,
but **has not been run on a device yet**. Packaging checks Java 17 bytecode,
the class inventory, references to excluded types, positive and negative consumer
compilation, and native configuration/SHA-256 metadata. The full profile matrix
also cross-builds and checks the ELF for every profile. Historical R8 and runtime
results above do not establish runtime validation of the profile-specific AARs.

Persistence is available from L1 declaratively — `checkpointerConfig = {"type": "persistence", "conf":
{"db_type": "sqlite", "db_path": <absolute path>}}` before `Runner.start()`;
on Android pass `new File(getFilesDir(), "agent-context.db").getAbsolutePath()`
(there is no writable CWD and no `~`/`HOME`). The `redis` /
`redis_checkpointer_cluster` type names resolve as aliases of `persistence`,
but a `conf` without `db_type`/`db_path` falls back to the in-process
in-memory checkpointer with a warning — nothing survives a restart. The first
on-device pass should cover: a ReAct call, a duplex streaming callback, one
A2A/MCP async callback, and a long-running soak — Rust attaches to the JVM permanently
(`attach_current_thread_permanently`) in several places, and ART treats an
attached thread that exits as fatal, which is the largest remaining runtime
unknown.
