# openjiuwen-jni

JNI bridge that exposes `openjiuwen-core` to Java. Two delivery tracks come out
of this crate, from the same Java sources and the same Rust library:

| Artifact | Consumer |
|---|---|
| `agent-core-rust-<version>.jar` | desktop / server-side Java agents (unchanged) |
| `agent-core-rust-<version>.aar` | Android apps (arm64-v8a, minSdk 26) |

Same name, different extension — the AAR is this module's artifact for `<version>`,
the Android counterpart of the desktop jar.

The desktop jar keeps its `native/<os>/<arch>/libjiuwenrust_jni.<ext>` layout and
is loaded by `NativeLibLoader` at runtime. The Android AAR is documented below.

**Writing Java against this library?** Read
[`Android-接入说明.md`](Android-接入说明.md) (Chinese) — the single Chinese guide: Android
packaging first (AAR layout, Gradle, R8 keep rules), then the API — model/tool/MCP
configuration, custom rails, building a ReAct agent, prompt construction, streaming, context
persistence — with runnable examples and the on-phone limitations. The API is identical on
desktop and Android, so desktop consumers use the same document; this README stays as the
English counterpart for the Android packaging details.

---

## Android: what you get

```
agent-core-rust-0.1.12.aar
├── AndroidManifest.xml               package=com.openjiuwen.android, minSdkVersion 26
├── classes.jar                       536 classes, Java 17 bytecode (major version 61), no native/
├── jni/arm64-v8a/libjiuwenrust_jni.so   30,700,712 B (29.3 MiB, stripped), 16 KB-page aligned
├── proguard.txt                      consumer R8 rules — AGP applies them automatically
└── R.txt                             empty (this AAR declares no resources)

agent-core-rust-android-0.1.12-jniLibs.zip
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
  implementation files('libs/agent-core-rust-0.1.12.aar')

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
module's real 536-class tree: R8 3.0.73 rejects v61 outright, 3.3.75 reads v61
but rejects a sealed class used as a program class (`Result` is a sealed
interface), and 4.0.63 and up are fine. Java 21 bytecode would have needed AGP
8.3, which is why the Android variant compiles with `--release 17`.

**Do not add your own keep rules for `com.openjiuwen.**`** — the AAR's
`proguard.txt` already keeps the whole namespace, and it has to: the Rust side
binds native methods by name, looks up 30 hard-coded class paths, reads fields
such as `agentId` by name, and the Java side reflects on private members
(`ControllerAccess`, `TaskScopedAgentSessionApi`, `LogManager`,
`StatusCode.valueOf`) while Jackson/Gson derive JSON keys from field names. The
shipped rules were validated by running R8 full mode (shrink + obfuscate +
optimize) directly on the AAR's `classes.jar`: R8 4.0.63 and 8.10.21 both pass,
every kept name survives, and dropping the keep rules shrinks all 536 classes
away. Narrowing the rules is possible but **must** be re-verified on a device.

## Android: calling in

The API is the same as on the desktop — no code changes. **Application code uses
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

```sh
# desktop jar — unchanged, needs cargo + mvn (repo root, see ../../build.sh)
../../build.sh

# Android inner loop: cross-compile the .so only (needs the NDK)
./build-android.sh

# Android full artifact: .so + android classes + AAR and jniLibs.zip
./scripts/android/assemble-aar.sh            # --skip-native / --skip-java / --help
# -> target/android-dist/agent-core-rust-<version>.aar
```

The Android scripts read `scripts/android/android-build.conf`. Set `core_profile`
to `l0`, `l1`, `l2`, or `full`, and set one `log_feature` such as
`max_level_debug`; Android builds disable JNI defaults and enable these two
features explicitly. `cargo_profile` can be `release` or the workspace's
size-oriented `size` profile, which also determines where the scripts look for
the `.so`. Keep `core_profile=full` until the JNI bridge has profile-specific
feature gates.

Prerequisites for the Android track: an Android NDK (r28 or newer; r28 aligns
`LOAD` segments to 16 KB by default), `rustup target add aarch64-linux-android`,
a JDK and Maven. **Gradle/AGP are not required** — the AAR is assembled with
`zip`, and the packaging steps assert the ELF machine is ARM aarch64, that every
`LOAD` segment is aligned to at least `0x4000`, and that `JNI_OnLoad` is exported
(there are zero `Java_*` exports by design: every native face is registered by
name from `JNI_OnLoad`).

## Status

As of 2026-10-18 the Android track is complete through AAR packaging and
consumer R8 rules, but **has not been run on a device yet**. Persistence is
available declaratively — `checkpointerConfig = {"type": "persistence", "conf":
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
