# openjiuwen-core 接入说明（Android AAR / 桌面 jar）

面向使用本库的 Java 开发者。两个产物来自**同一份 Java 源码 + 同一个 Rust 库**：

| 产物 | 消费方 |
|---|---|
| `agent-core-rust-<version>.jar` | 桌面 / 服务器侧 Java agent |
| `agent-core-rust-<version>-<profile>.aar` | Android 应用（arm64-v8a，minSdk 26），档位为 `l0/l1/l2/cockipt_device/cockipt_device_no_mcp/full` |

桌面默认暴露 Full API；Android 根据配置同时裁剪 Rust JNI 与 Java API。已支持的接口保持相同的
名称和行为，未启用的类与方法不会进入 AAR。本文前半（§1–§2）介绍 Android 接入与打包，
§3 起按 Full 介绍 API 用法；使用低档位时先核对下方能力表。环境差异集中在 §13。

> **只用公开面包**：应用代码只应依赖 `com.openjiuwen.core` 与 `com.openjiuwen.extensions`。
> `com.openjiuwen.jni` 是**内部桥**（只为连 Rust 而存在），不属于对外接口，本文示例一律不用它。
> `com.openjiuwen.spi` 是给扩展实现者的接口面（如自实现存储后端），`com.openjiuwen.harness`
> 是工具基类。§14 有边界现状的交代。

> **本文的口径**：文中每个类名、方法签名、异常行为都对着仓内源码逐条核对过，不是凭记忆写的。
> 每节末尾以 `<small>源码：…</small>` 给出依据。§3 起的示例代码整体过一次 `javac`
> （0 errors，`-Xlint:unchecked` 零警告）。

---

## 1. 产物与 AAR 结构

产物两个，按需取一个：

| 文件 | 用途 |
|---|---|
| `agent-core-rust-<version>-<profile>.aar` | **推荐**，直接作为 AAR 依赖 |
| `agent-core-rust-android-<version>-<profile>-jniLibs.zip` | 自己管 `.so` 的项目：解出 `arm64-v8a/` 放进 `jniLibs/`，必须搭配同档位 Java 类 |

AAR 内容：

```
AndroidManifest.xml                     package=com.openjiuwen.android, minSdkVersion 26
classes.jar                             所选档位的类与方法，Java 17 字节码（主版本 61），不含 native/
jni/arm64-v8a/libjiuwenrust_jni.so       同档位原生库，16 KB 页对齐
build-info.properties                   core_profile / cargo_profile / log_feature
proguard.txt                            消费方 R8 规则，AGP 会自动应用
R.txt                                   空（本 AAR 无资源）
```

**不声明任何权限**。agent 要访问模型或远端 agent，请自行加 `INTERNET`。

### 历史交付指纹（2026-10-18 之前的未分档产物）

以下数字只用于核对历史交付包，不能作为当前分档产物的大小、类数量或指纹。当前脚本使用 JDK
`jar` 创建 ZIP 容器，包内时间戳可能变化；核对当前内容时应读取 `build-info.properties`，
并比较包内 `.so` 的 SHA-256。历史确定值如下：

| 项 | 值 |
|---|---|
| `classes.jar` | 536 个类，主版本 61，不含 `native/` |
| `jni/arm64-v8a/libjiuwenrust_jni.so` | sha256 `356f814b…`（30,700,712 B；AAR 内那份与 `-jniLibs.zip` 内那份**逐字节相同**） |
| `proguard.txt` | 与仓内 `scripts/android/proguard.txt` 逐字节一致 |

包级校验和在你收到交付包时随附（它只对那一份包有效）。

> 本轮内容变了什么：相对上一份产物（`c7bd8f83…`，含持久化修复），本份是在上游刚合并的
> `!40` / `!42`（`9e00c42`「去掉静态 builtin 插件，C ABI 头文件改用 Jiuwen 前缀」）之上重出的。
> Java 侧**零改动**，`classes.jar` 仍是同样的 536 个类；变的只有 `libjiuwenrust_jni.so`
> ——少了静态 builtin 插件那部分代码（30,803,984 → 30,700,712 B），指纹 `e4fd667a…` →
> `c7bd8f83…` → `356f814b…`。插件 ABI 的导出符号前缀随之由 `Taichu*` 改为 `Jiuwen*`
> （ABI 版本仍是 3）；手机上插件本就不加载（见 §13），对 Java 消费方无影响。
>
> ⚠️ **上面这份包早于 rail 桥接修复**（`!45`，2026-10-18 合入）——它的 Java 与 `.so` 两侧都没有
> 单 agent `registerRail` 的那座桥，照 §7.2 写会**静默不生效**。要按 §7 用 rail，请**先重新出包**
> （`scripts/android/assemble-aar.sh` 出 AAR、`build-jar.sh --release` 出桌面 jar），
> 并按本节的口径核一遍新的 `.so` 指纹。

<small>源码：`scripts/android/assemble-aar.sh`（打包口径）、`scripts/android/proguard.txt`</small>

### 构建时选择 Core Feature 档位

Android 构建读取 `scripts/android/android-build.conf`，通过 `core_profile` 同时选择 Core、JNI 注册和 AAR 中的 Java 类 / 方法。`l0/l1/l2/full` 直接转发 Rust Core 同名预设；`cockipt_device` / `cockipt_device_no_mcp` 为 JNI 专用设备组合。

| 档位 | 能力范围 |
| --- | --- |
| `l0` | ReAct、OpenAI 兼容模型、本地工具、上下文、基础 Session / Runner、SysOperation |
| `cockipt_device` | L0 加自定义模型、SQLite、长期记忆、多智能体与 Duplex 本地执行面（`duplex_local` 带入 MCP）；排除 A2A、Workflow、ControllerAgent、外部记忆框架、Redis、HTTP embedding / reranker、DashScope 多模态、Inference Affinity、REST |
| `cockipt_device_no_mcp` | `cockipt_device` 去掉 MCP：多智能体 + Duplex 本地核心（`duplex_core`）、本地函数工具、本地异步工具与合并播报；排除 MCP、A2A、Workflow、ControllerAgent、Redis、HTTP embedding / reranker、DashScope、Inference Affinity、REST |
| `l1` | 转发 Core L1：扩展模型、MCP、REST、SQLite、Redis、HTTP embedding、长期记忆、外部记忆框架和 A2A 基础客户端 |
| `l2` / `full` | 转发 Core 全量能力，增加 Controller、Duplex、Workflow、多智能体、A2A 服务端与远程流式挂载等 |

Core feature 不代表已有完整对应的 Java 包装；以实际 API 为准。SysOperation 全档保留。
`RedisStore` / `JniRedisStore` 当前使用进程内 KV，不代表联网 Redis。设备档保留
`LongTermMemory`，但不包含网络 `Builder.embedding(...)`（依赖 `store-net`），JSON 也拒绝该 HTTP 配置。
可用 `JniEmbeddingProvider.register` + `Builder.hostEmbedding(providerId)` 注入应用侧向量回调。
标准 L1 恢复 A2A 发现 / 卡片转换 / 取消接口；`A2aCapableRemoteAgent` 和流式工厂仍需 L2 / Full。
Android Java 模型客户端的 `java.net.http` 限制仍然适用，模型请求应走 JNI。

原“精简 JNI L1”改用 `cockipt_device`；需要内置 HTTP embedding 时改用标准 `l1`，或继续用宿主回调。
桌面默认 Full，Android 使用独立生成源码裁剪越档成员，Java 越档引用会在编译期失败。
同一应用只依赖一套档位 AAR，切换后重新编译。详细矩阵、配置规则与边界维护见
[JNI 编译特性与功能裁剪](../../../docs/architecture/rust编译特性与功能裁剪/JNI编译特性与功能裁剪.md)。

在仓库根目录使用 Bash（Windows 使用 Git Bash），需要 NDK r28+、Rust Android target、
JDK 21、Maven 和 `file/readelf/nm`。例如设备配置：

```ini
core_profile=cockipt_device
cargo_profile=release
log_feature=max_level_debug
```

```sh
export ANDROID_NDK_HOME="<Android NDK 根目录>"
sh crates/ffi/jni/scripts/android/assemble-aar.sh
# -> crates/ffi/jni/target/android-dist/cockipt_device/agent-core-rust-<version>-cockipt_device.aar

# 六档 Java API 验证；去掉 --java-only 则交叉编译并打包六档 AAR
sh crates/ffi/jni/scripts/android/profile-matrix.sh --java-only
```

`cargo_profile` 可选 `release` / `size`；`ANDROID_BUILD_CONFIG` 可指定其他配置文件。
`--skip-native` 校验配置与 so 指纹，`--skip-java` 仍验证 Java 类集合、类型引用和消费方编译。
新增或删除 Java 文件必须同步 `java-api-tiers.tsv`，共享成员使用
`ANDROID_PROFILE_BEGIN:cockipt_device` / `:l1` / `:l2` / `:workflow` / `:a2a_remote` / `:controller_agent` / `:mcp`
与 `ANDROID_PROFILE_END` 标记能力边界。`cockipt_device` / `cockipt_device_no_mcp` 是非线性档位，其精确 Java
成员集合分别由 `java-api-cockipt-device.tsv` / `java-api-cockipt-device-no-mcp.tsv` 维护；
这些档新增 Java 依赖时必须同步对应文件。`cockipt_device_no_mcp` 使用 `duplex_core`
（无 MCP），因此不链 `rmcp` / `reqwest-sdk`，也不注册 MCP JNI 方法。

---

## 2. Gradle 接入

```gradle
android {
  defaultConfig {
    minSdk 26                              // 本 AAR 按 minSdk 26 切
    ndk { abiFilters 'arm64-v8a' }         // 只出了这一个 ABI
  }
  // 不要开 coreLibraryDesugaringEnabled —— 本 AAR 不需要：
  //   isBlank/strip、List.of/Map.of 等由 D8 自己内联（不挂 desugar 库），
  //   java.time 是 API 26（正好是 minSdk），
  //   record 在 min-api 26 下由 D8/R8 自动反糖。
  packaging { jniLibs { useLegacyPackaging = false } }   // 默认值，保持不动：.so 从 APK 里 mmap
  buildTypes { release { minifyEnabled true } }          // AAR 的 proguard.txt 会自动生效
}

dependencies {
  implementation files('libs/agent-core-rust-<version>-l1.aar')

  // AAR 不带 POM（它是脚本打的，不是 Gradle 打的），用到什么加什么：
  implementation 'com.google.code.gson:gson:2.11.0'                    // 内部 JSON 适配
  implementation 'com.fasterxml.jackson.core:jackson-databind:2.17.0'  // 配置序列化
  implementation 'io.projectreactor:reactor-core:3.6.2'                // Runner 的 Flux/Mono 面
  implementation 'org.slf4j:slf4j-api:2.0.9'                           // 或你们自己的 Android 日志绑定
}
```

### 构建工具下限：AGP 7.4（R8 4.0.63）

AAR 里是 Java 17 字节码，消费方的 R8 要先读进来才能 dex。历史未分档包曾以 536 个类实测：
R8 3.0.73 直接拒绝 v61；3.3.75 能读 v61 但不支持把 sealed 类当程序类（`Result` 是 sealed 接口）；
**4.0.63 起没问题**。这也正是 Android 变体用 `--release 17` 编译的原因——用 21（v65）就得要求 AGP 8.3。

### 不要自己再加 `com.openjiuwen.**` 的 keep 规则

AAR 里的 `proguard.txt` 已经整包 keep 了，而且**必须**整包 keep：

- Rust 侧通过 `JNI_OnLoad` **按名**注册 native 方法（`.so` 里 `Java_*` 导出数是 0）；
- Rust 侧硬编码了 33 个内部类路径，还按名字读 `agentId` 这类字段；
- Java 侧按名字反射自己的**私有**成员（`ControllerAccess`、`TaskScopedAgentSessionApi`、
  `LogManager` 按类名 `Class.forName("…DefaultLogger")`、`StatusCode.valueOf(<名字来自 Rust>)`）；
- JSON 的 key 来自字段名和注解，改了名就是静默改协议。

这些规则用 R8 全模式（shrink + obfuscate + optimize）直接压过这份 `classes.jar`：
R8 4.0.63 与 8.10.21 **都 exit 0**，536 个类全在、名字未变；作为对照，**去掉 keep 规则后
`com.openjiuwen` 的类是 0 个**。要收窄规则是可能的，但**必须在真机上重新验证**。

<small>源码：`scripts/android/proguard.txt`、`pom.xml` 的 android profile</small>

---

## 3. 五分钟上手：最小可运行骨架

```java
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.singleagent.ReActAgent;
import com.openjiuwen.core.singleagent.schema.AgentCard;

// 1) 名片
AgentCard card = AgentCard.builder()
        .id("weather")
        .name("WeatherAgent")
        .description("查天气的 agent")
        .build();

// 2) 建 agent —— 构造即注册进 Rust 全局注册表，之后按 id 或按实例都能跑
ReActAgent agent = new ReActAgent(card);

// 3) 配置（§4）
agent.configure(config);

// 4) 跑
Object result = Runner.runAgent(
        agent, Map.of("query", "北京现在多少度？"), "session-1", null);

// 5) 收尾
agent.destroy();
```

五个必须知道的约定：

1. **`Runner.runAgent(agent, inputs, session, context)` 里的 `session` 不能传 `null`**。
   走 agent 实例这条路径时，Runner 会把它转成 `Session`，而它只认「`Session` 实例」或
   「字符串 id」两种（`Runner.java:583`），`null` 直接抛
   `IllegalArgumentException: Unsupported session for Java agent invocation: null`。
   传一个字符串 id 即可（见第 3 条，这个值在公开 `ReActAgent` 上其实不参与执行）。
2. **`inputs` 必须是 `Map`**，键 `"query"`；**会话身份靠 `inputs` 里的 `"conversation_id"`**
   （`ReActAgent.java:117`、`:158`），不是靠 `session` 参数。同一个 `conversation_id` 就是同一段会话。
3. 也可以绕过 Runner 直接调 agent —— 这条路不校验 session：
   ```java
   Object out = agent.invoke(Map.of("query", "北京现在多少度？"), null);
   ```
   或者用 id 字符串走 Rust 注册表（此时 `session` 参数真的生效）：
   ```java
   Runner.runAgent("weather", Map.of("query", "北京现在多少度？"), "session-1", null);
   ```
4. **没有 `Runner.destroy()`**。进程级收尾是 `Runner.stop()`；单个会话的清理是
   `Runner.release(sessionId)`；单个 agent 用 `agent.destroy()`。
5. **执行失败不抛异常，而是返回一个 `Map`**。比如模型配置没给全时，`invoke` 返回的是
   `{code=181000.0, status=MODEL_SERVICE_CONFIG_ERROR, message=model_client_config is required}`
   而不是抛错。**跑完请检查 `status` / `message`**，不要把非空返回值一律当成成功。

<small>源码：`java/com/openjiuwen/core/singleagent/ReActAgent.java:44,57,72,105`、`java/com/openjiuwen/core/runner/Runner.java:112-124,536-590`、`java/com/openjiuwen/core/singleagent/schema/AgentCard.java:122`</small>

---

## 4. 配置模型

模型配置分两层，**两层都要给**：

| 层 | Java 类 | 装什么 |
|---|---|---|
| 连接层 | `ModelClientConfig` | 走哪个服务商、`api_base`、`api_key`、超时、重试、TLS |
| 请求层 | `ModelRequestConfig` | `model_name`、`temperature`、`top_p`、`max_tokens`… |

### 4.1 用 Builder（推荐）

```java
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;

ModelClientConfig client = ModelClientConfig.builder()
        .clientProvider("dashscope")                      // 见下方服务商清单
        .apiKey(System.getenv("MY_API_KEY"))              // Android 上换成你自己的配置来源
        .apiBase("https://dashscope.aliyuncs.com/compatible-mode/v1")
        .timeout(60.0)                                    // 秒，默认 60.0
        .maxRetries(2)                                    // 默认 3
        .verifySsl(true)                                  // 默认 true
        .build();

ModelRequestConfig request = ModelRequestConfig.builder()
        .modelName("qwen-max")
        .temperature(0.95)                                // 默认 0.95
        .topP(0.1)                                        // 默认 0.1
        .maxTokens(2048)                                  // 可选，默认不限
        .build();
```

`ModelClientConfig.Builder` 的全部可选项：`clientId`、`clientProvider`、`apiKey`、`apiBase`、
`timeout`、`maxRetries`、`verifySsl`、`sslCert`、`headers(Map<String,String>)`、
`extraFields(Map<String,Object>)`。

服务商字符串按 Rust 侧枚举取值：`openai`、`openrouter`、`siliconflow`、`deepseek`、`dashscope`、
`intelli_router`、`inference_affinity`、`dashscope_multimodal`。

### 4.2 装配进 agent

```java
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;

ReActAgentConfig config = ReActAgentConfig.builder()
        .modelName("qwen-max")                            // 下面这组是给 agent 的快捷字段
        .modelProvider("dashscope")
        .apiKey(apiKey)
        .apiBase(apiBase)
        .modelClientConfig(client)                        // 连接层
        .modelConfigObj(request)                          // 请求层
        .maxIterations(5)                                 // 默认 5
        .build();

agent.configure(config);                                  // 直接传 POJO
```

`ReActAgent.configure(Object)` 只接受 `ReActAgentConfig`（传别的类型抛
`IllegalArgumentException`），内部会自己序列化成 Rust 要的形状——**你不需要手搓 JSON**。

> ⚠️ 手写 JSON 拼接配置的做法**不要用**。Rust 侧只认 snake_case 键，手工拼很容易拼错、
> 也很容易漏掉 `verify_ssl`（漏掉就是静默**关掉**证书校验）。走 Builder + `configure(POJO)`
> 不会有这两个问题。

### 4.3 链式写法（等价）

不想用 Builder 的话，`ReActAgentConfig` 的每个 `configure*` 都返回自身，可以链起来：

```java
ReActAgentConfig config = new ReActAgentConfig()
        .configureModel("qwen-max")
        .configureModelProvider("dashscope", apiKey, apiBase)
        .configureModelClient("dashscope", apiKey, apiBase, "qwen-max", true)
        .configureMaxIterations(5);
```

可链的还有：`configurePrompt(String)`（按名字选内置提示词模板）、
`configurePromptTemplate(List<Map<String,String>>)`、
`configureCustomHeaders(Map<String,?>)`、`configureContextEngine(...)`、
`configureContextProcessors(List<Object>)`。

长期记忆不属于 `ReActAgentConfig`。需要记忆时，构造
`ReActAgentMemoryRail(memory, scopeId)` 并调用 `agent.registerRail(rail)`；
调用 `agent.unregisterRail(rail)` 可卸载该 rail。

<small>源码：`java/com/openjiuwen/core/foundation/llm/schema/ModelClientConfig.java`、`ModelRequestConfig.java`、`java/com/openjiuwen/core/singleagent/agents/ReActAgentConfig.java:66,170,208-320`、`java/com/openjiuwen/core/singleagent/ReActAgent.java:72-94`、`crates/core/src/models/model_request_config.rs`、`crates/core/src/react_agent/react_agent.rs:335-341`</small>

---

## 5. 配置工具

两条路，选一条即可（`registerTool` 自己会把工具塞进 `Runner.resourceMgr()`，所以两者不冲突）：

| 方式 | 适用 |
|---|---|
| `agent.registerTool(tool)` | 工具属于某个 agent（**最常用**） |
| `Runner.resourceMgr().addTool(tool, tag)` | 工具在**全网关**共享；`tag` 是归属标记 |

> ⚠️ 上面第一条**只对单 agent `ReActAgent` 成立**：双工 `DuplexReActAgent` 没有 `registerTool`，
> 工具要**两条路一起走**（可执行体 + schema）。见 §8.1。

### 5.1 用 `LocalFunction` 回调（最常用）

```java
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;

// 1) 工具卡片：告诉模型这个工具叫什么、干什么、要什么参数
ToolCard card = ToolCard.builder()
        .id("get_weather")
        .name("get_weather")
        .description("查询指定城市的天气")
        .inputParams(Map.of(
                "type", "object",
                "properties", Map.of(
                        "city", Map.of("type", "string", "description", "城市名")),
                "required", List.of("city")))
        .build();

// 2) 实现：入参 Map 进、结果对象出
Tool weather = new LocalFunction(card, inputs -> {
    String city = String.valueOf(inputs.get("city"));
    return Map.of("city", city, "temp_c", 21, "sky", "clear");
});

// 3) 挂到 agent 上
agent.registerTool(weather);
```

要点：

- `LocalFunction(ToolCard card, Function<Map<String,Object>,Object>)` —— **入参已经是 `Map`**，
  不用自己解 JSON；返回值可以是 `Map` 或任何可序列化对象。
- 想自己控制执行逻辑就实现 `Tool` 抽象类：`getCard()` / `invoke(Map,Map)` / `stream(Map,Map)`。
- 工具卡片的 `inputParams` 就是送给 LLM 的函数声明参数表（JSON Schema 形状）。**描述写清楚**
  ——模型只看得见这里。
- 回调运行在 Rust 的 tokio 工作线程上（见 §12），实现要短、要线程安全。

### 5.2 交给资源管理器注册

需要工具在**全网关**可见（不只属于某个 agent）时用它：

```java
Runner.resourceMgr().addTool(weather, "weather");     // 第二参：owner tag，通常给 agent 的 card id
```

`addTool(Tool tool, String tag)` 会同时按 **tool id** 和 **tool name** 建索引，并在给了 tag 时
额外建一份 `tag:toolId` 索引；同时把工具实例下沉给 Rust 的全局资源管理器。

> 小贴士：`agent.registerTool(tool)` 内部也会调 `Runner.resourceMgr().addTool(tool, card.getId())`，
> 并在每次 `invoke` / `stream` 前把资源管理器里**新增**的工具推给 Rust agent——所以两条路可以混用。

<small>源码：`java/com/openjiuwen/core/foundation/tool/Tool.java:18,37,42,52`、`ToolCard.java:27`、`function/LocalFunction.java:20,30`、`java/com/openjiuwen/core/singleagent/ReActAgent.java:368-381,249-265`、`java/com/openjiuwen/core/runner/resourcemanager/ResourceMgr.java:119,139-152`</small>

---

## 6. 配置 MCP

MCP server 由 Java 侧声明、由 Rust 侧连接并发现工具。

Android HTTPS MCP 还需显式配置受信任的 PEM CA bundle。可在应用启动时通过
`KeyStore.getInstance("AndroidCAStore")` 枚举 `system:` 根证书，按 PEM 格式写入应用私有
`files/certs/android-system-roots.pem`，并用 `android.system.Os.setenv("SAFE_CERT_DIR", certDirectory, true)`
设置证书目录的规范绝对路径。`sslCert` 必须位于该目录内，文件非空且不超过 1 MB。
Rust 会加载 bundle 中的全部根证书，并继续校验证书链及域名。reqwest 0.13 默认 Android
平台验证器需要额外的 JVM 初始化；本实现用显式系统 CA 避免该依赖，未提供 bundle 时返回配置错误。

```java
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.runner.base.Result;

McpServerConfig mcp = McpServerConfig.builder()
        .serverId("my-mcp")                                    // 可省，默认随机 UUID
        .serverName("my-mcp")
        .clientType("streamable_http")                         // ← 必须显式给，见下
        .params(Map.of("url", "https://example.com/mcp"))      // 传输参数，键随 clientType 而定
        .authHeaders(Map.of("Authorization", "Bearer " + token))
        .verifySsl(true)
        .sslCert(caBundlePath)                                 // 上述私有 PEM bundle 的绝对路径
        .build();

// 连接 + 发现工具。第二参 tag 传 agent id —— 这就是「让这个 agent 看得见这些工具」的机制。
// 注意：签名声明的有受检异常，必须 try/catch 或往上抛。
List<Result<String>> results;
try {
    results = Runner.resourceMgr().addMcpServer(mcp, "weather", null);
} catch (Exception e) {
    throw new IllegalStateException("MCP 建连失败: " + e.getMessage(), e);
}
```

`addMcpServer(serverConfig, tag, expiryTime)` 内部会为每个发现的工具调 `addTool(tool, tag)`
并把工具下沉给 Rust——**"这些工具属于哪个 agent"靠的就是 `tag`**（`addTool` 的 javadoc 原话：
"optional owner tag (e.g. agent card id)"）。传 agent 的 card id 即可，不用再手动逐个挂工具。

`McpServerConfig` 的字段：`serverId`、`serverName`、`serverPath`、`clientType`、`params`、
`authHeaders`、`authQueryParams`、`verifySsl`、`sslCert`。

### 三种传输，只有两种能用

`params` 的键**随 `clientType` 而定**（Rust 侧读取）：

| `clientType` | `params` 里的键 | 状态 |
|---|---|---|
| `"streamable_http"` | `url`（必填） | ✅ 走 Rust `StreamableHttpMcpClient`（rmcp 1.7） |
| `"stdio"` | `command`（必填）、`args`（数组，可选）、`env`（对象，可选） | ✅ 走 Rust `StdioMcpClient`，由 Rust 起子进程 |
| `"sse"` | — | ❌ **未接通**，得到一个 `StubMcpClient`（能建起来，`listTools()` 恒空、`callTool` 抛异常） |

**两个必须知道的坑**：

1. **`clientType` 的默认值是 `"sse"`——也就是最不能用的那个。** 忘了给 `clientType`，你会拿到一个
   不报错、但一个工具都没有的 stub。
2. **`stdio` 在 Android 上不可用**（要起子进程，见 §13），手机上只能用 `streamable_http`。

第三个参数是过期时间（秒），`null` 表示不过期。返回 `List<Result<String>>`——**逐个检查**，
建连/发现失败会以 `Error` 形式（而不是抛异常）返回；但方法签名声明了受检异常，调用处必须
`try/catch` 或往上抛。

也可以在 `RunnerConfig` 里批量声明，让 `Runner.start()` 时统一建连：

```java
RunnerConfig cfg = RunnerConfig.builder()
        .mcpServers(List.of(mcp))          // 还有 checkpointerConfig / kvStoreConfig / vectorStoreConfig…
        .build();
Runner.setConfig(cfg);
```

<small>源码：`java/com/openjiuwen/core/foundation/tool/mcp/McpServerConfig.java:27`、`java/com/openjiuwen/core/runner/resourcemanager/ResourceMgr.java:564,158-176`、`java/com/openjiuwen/core/runner/RunnerConfig.java:54,63,70,77,84`、`crates/core/src/tools/mcp/{streamable_http_client,stdio_client}.rs`</small>

---

## 7. 增加自定义 rail（回调）

**这一节最容易踩坑，先读这张表**：

| 你想挂的东西 | 该用哪个 API | 在这条（Rust）路径上生不生效 |
|---|---|---|
| 按事件回调 | `agent.registerCallback(AgentCallbackEvent, Consumer<AgentCallbackContext>, int)` | ✅ **生效**（10 个事件里 8 个能到，见 §7.1） |
| `AgentRail` 子类挂在**单 agent** `ReActAgent` 上 | `agent.registerRail(AgentRail)` | ✅ **生效**（见 §7.2；含 rail 桥接修复的构建起，此前是死路） |
| `AgentRail` 子类挂在**双工** `DuplexReActAgent` 上 | `agent.registerRail(AgentRail)` | ✅ **生效**（同样 override 了这个方法，逐事件桥到 Rust） |

> **两种 agent 都能用 `registerRail`。** **单 agent** `ReActAgent`
> （`com.openjiuwen.core.singleagent.ReActAgent`）和**双工** `DuplexReActAgent`
> （`com.openjiuwen.core.duplexagent.DuplexReActAgent`，应用侧的典型形态是继承它）都 override 了
> `registerRail`：把 rail 里每个**被覆盖的** hook 反射出来（`getCallbacks()`）、逐个包成回调注册进 Rust。
> **jiuwen-bbp 的 demo 走的正是这条路**。整 rail 的注销（`unregisterRail`）见 §7.2，rail 自带的工具见 §7.3，
> 四条边界也都在 §7.2 末尾——**挂之前请读那四条**。
>
> **版本提醒**：单 agent 上的这条桥是 **2026-10-18 才合入**的（`!45`）。在那之前产出的包在单 agent 上
> `registerRail` 仍是死路（rail 只进 Java 侧列表，Rust 循环永远读不到；双工一直正常）——**§1 里记录的那份
> 产物就是这个时点的，Java 侧还没有这条桥**。拿到旧包时同一份 rail 会在双工上正常、在单 agent 上静默
> 无反应；**用本节之前请按 §1 的指纹核一下，或照 §1 的脚本重新出包**。

### 7.1 用 `registerCallback` 按事件回调

```java
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;

agent.registerCallback(AgentCallbackEvent.BEFORE_TOOL_CALL, ctx -> {
    if (ctx.getInputs() instanceof ToolCallInputs tc) {
        System.out.println("[rail] 要调工具了: " + tc.getToolName()
                + " 参数=" + tc.getToolArgs());
    }
}, 50);                                   // priority，大者先跑（见 §7.2 边界 2）
```

约定：

- 第二个参数是 `Consumer<AgentCallbackContext>`，**类型是显式的**——不用 cast、不用传 ordinal。
- `ctx.getInputs()` 在工具事件里是 `ToolCallInputs`，字段
  `toolName` / `toolArgs` / `toolResult` / `toolCall` / `toolMsg`（Lombok `@Data`，有 getter）。
- **触发的事件（实测）**：`BEFORE_INVOKE` / `AFTER_INVOKE` / `BEFORE_MODEL_CALL` /
  `AFTER_MODEL_CALL` / `ON_MODEL_EXCEPTION` 和三个工具类事件都会触发，**不止工具边界**。
  实跑一次「模型连不上」的 invoke，收到的序列是
  `BEFORE_INVOKE → BEFORE_MODEL_CALL → ON_MODEL_EXCEPTION → AFTER_MODEL_CALL → AFTER_INVOKE`
  （失败也会补 `AFTER_MODEL_CALL` / `AFTER_INVOKE`，与 Java 侧 finally 语义一致）。
- **只有两个事件到不了**：`BEFORE_TASK_ITERATION` / `AFTER_TASK_ITERATION`。它们在这条路径上
  注册了也不会回调——Rust 单 agent 循环没有这两个边界。
- 想提前收尾，用 `ctx.requestForceFinish(Map<String,Object> result)`：

```java
agent.registerCallback(AgentCallbackEvent.AFTER_TOOL_CALL, ctx -> {
    if (ctx.getInputs() instanceof ToolCallInputs tc) {
        ctx.requestForceFinish(Map.of("output", tc.getToolResult(), "done", true));
    }
}, 50);
```

### 7.2 用 `registerRail`（一个 rail 打包多个 hook）

```java
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;

class MyRail extends AgentRail {
    @Override public int getPriority() { return 100; }        // 大者先跑，见下面边界 2

    @Override public void beforeToolCall(AgentCallbackContext ctx) {
        if (ctx.getInputs() instanceof ToolCallInputs tc) {
            System.out.println("[rail] 要调工具了: " + tc.getToolName());
        }
    }
    // 想要哪个事件就覆盖哪个 hook，没覆盖的不会被注册
}

MyRail rail = new MyRail();
agent.registerRail(rail);
// ...
agent.unregisterRail(rail);      // 单 agent：已桥接的 hook 与 rail 自带的工具一起摘掉
```

实现口径（`java/com/openjiuwen/core/singleagent/ReActAgent.java:431`）：先 `super.registerRail(rail)` 存 Java 侧，
再把 `rail.getCallbacks()` 里的每个 hook 逐个 `jniAgent.registerCallback(ordinal, cb, priority)`
桥进 Rust 并**记下返回的 key**（`unregisterRail` 靠这些 key 真撤销），最后 `bridgeRailTools(rail)`
（见 §7.3）。**同一个 rail 的用法在双工 `DuplexReActAgent` 上完全一致**——两个类各自 override 了
`registerRail`，jiuwen-bbp 的 demo 走的就是这条路（双工那条是
`JniDuplexReActAgent.registerCallback(ordinal, cb, this, priority)`，多传一个 `this` 供 `ctx.agent` 用）。

**四条边界（挂之前读）**：

1. **只有被覆盖的 hook 会桥接**：`AgentRail.getCallbacks()` 是按方法反射的，没覆盖的 hook 根本不进列表
   （与纯 Java 内核一致）。8 个 hook 一个都没覆盖时 `registerRail` **不报错**，只打一条 WARN
   （`registerRail: <你的 rail 类名> exposes no overridden hook (getCallbacks() is empty);
   nothing was bridged to the Rust agent`）——**看到这条 WARN 就说明你的 rail 什么都没接上**。
2. **优先级是降序：大者先跑**（Rust 侧 `entries.sort_by_key(|e| Reverse(priority))`：priority 降序、
   同优先级按注册序稳定排序）。与 §7.1 `registerCallback` 的 `priority` 参数同一口径。
   ⚠️ 源码里两个 native `registerCallback` 的 javadoc 都还留着 `lower runs first (currently unused)`
   一句，**是错的**（实现为降序、且 priority 一直在用），别照它写——另有一条只挂在
   `JniReActAgent` 上的旧 javadoc 已被订正为 `higher runs first`，两条叠在一起，以订正的那条为准。
3. **`ctx.getAgent()` 在单 agent 上恒为 `null`**（双工侧会注入 `ctx.agent`，见 §16 #6）。rail 里要用 agent
   就自己持有引用。其余成员照常：`getInputs()` / `getSession()` / `getContext()` / `getException()` /
   `getExtra()`，以及 `requestRetry(double)` / `consumeRetryRequest()` / `requestForceFinish(Map)` /
   `consumeForceFinish()` / `hasForceFinishRequest()`。
4. **`BEFORE/AFTER_TASK_ITERATION` 到不了**，与 §7.1 同因：Rust 单 agent 循环没有这两个边界
   （java 侧 `BaseAgent.fireCallbackEvent` 那条派发链在本仓无人调用）。

**两条注意事项**：

- **混用两种挂法**：同一事件上，`registerRail` 的 hook 与 `registerCallback` 的回调**都会被调用**，
  先后由 priority 降序统一决定（不是"rail 整体先于/后于回调"）。
- **只有单 agent 侧的注销是对称的**。`ReActAgent.unregisterRail` 既按 key `unregisterCallback` 摘掉
  已桥接的 hook、又摘掉 rail 自带的工具；**双工侧目前只摘工具、不摘 hook**
  （`DuplexReActAgent.unregisterRail` 移除能力卡，但已注册的回调仍在——`JniDuplexReActAgent.registerCallback`
  不返回 key，没有可撤销的句柄，见 §16 #5）——双工上注销后 rail 的 hook **仍会继续回调**。
  真需要撤销请用单 agent，或避免在双工上注销。

<small>源码：`java/com/openjiuwen/core/singleagent/ReActAgent.java:431-463,586-598`、`java/com/openjiuwen/core/duplexagent/DuplexReActAgent.java:388-413,450-476`、`java/com/openjiuwen/core/singleagent/rail/AgentRail.java:93,181`（`getPriority` / `getCallbacks` 的反射口径）、`java/com/openjiuwen/core/singleagent/BaseAgent.java:139,176`（Java 侧存储与 `fireCallbackEvent`）、`java/com/openjiuwen/jni/JniReActAgent.java:95,103`、`java/com/openjiuwen/jni/JniDuplexReActAgent.java:336`、`crates/core/src/agent_base/agent_callback_manager.rs:368-375`（降序排序）</small>

### 7.3 rail 自带的工具会在 `registerRail` 时挂上 agent

`AgentRail` 可以携带 `ToolCard`——构造函数是 `protected`，所以要在**子类**里 `super(cards)` 传进去
（或覆盖 `getTools()`）：

```java
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentRail;

import java.util.List;

class MyRail extends AgentRail {
    MyRail(List<ToolCard> cards) { super(cards); }
    @Override public void beforeInvoke(AgentCallbackContext ctx) { /* … */ }
}
```

`registerRail` 会把这些卡**同时**放进 Java 能力管理器与 Rust agent——也就是**会出现在发给模型的
`tools[]` 里**，`unregisterRail` 时再摘掉（单 agent 侧）。

- **有实例才可执行**：桥接时按 `id`、再按 `name` 去 `Runner.resourceMgr()` 找可执行的 `Tool` 实例；
  找到就作为**可执行工具**挂上，**找不到则只桥元数据 + 打一条 WARN**
  （`registerRail: rail tool '<key>' has no Tool instance in Runner.resourceMgr(); bridged metadata
  only — the Rust loop cannot execute it`）——模型"看得见"这个工具，真调它会失败。所以 rail 自带工具
  要能跑，请把实例也注册进资源管理器（§5.2），或干脆在 `rail.init(agent)` 里自己 `agent.registerTool(...)`。
- **行为变更**：此前 rail 自带的 `getTools()` **静默不生效**（只进 Java 列表）；现在会真的挂上。
  如果你的 rail 里写了 tools 而从未指望它们生效，升级后模型请求的 `tools[]` 会多出这些条目——请检查一遍。
- **双工侧**也桥工具（`DuplexReActAgent` 有一份自己的 `bridgeRailTools`，`:426`，与单 agent 那份是
  各自独立的实现），同样"有实例才可执行"；但注销只摘工具（见 §7.2 注意事项）。

<small>源码：`java/com/openjiuwen/core/singleagent/ReActAgent.java:477-514`（`bridgeRailTools`）、`:515-542`（`unbridgeRailTools`）、`:543-547`（`railToolKey`）、`:548-571`（`findToolInstance`）</small>

---

## 8. 开发一个 ReAct agent（完整示例）

```java
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.singleagent.ReActAgent;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.List;
import java.util.Map;

public class WeatherAgent {

    public static void main(String[] args) {
        // ---- 1. 模型 ----
        ModelClientConfig client = ModelClientConfig.builder()
                .clientProvider("dashscope")
                .apiKey(System.getenv("DASHSCOPE_API_KEY"))
                .apiBase("https://dashscope.aliyuncs.com/compatible-mode/v1")
                .timeout(60.0)
                .maxRetries(2)
                .build();

        // ---- 2. agent 配置 ----
        ReActAgentConfig config = ReActAgentConfig.builder()
                .modelName("qwen-max")
                .modelProvider("dashscope")
                .apiKey(System.getenv("DASHSCOPE_API_KEY"))
                .apiBase("https://dashscope.aliyuncs.com/compatible-mode/v1")
                .modelClientConfig(client)
                .modelConfigObj(ModelRequestConfig.builder().modelName("qwen-max").build())
                .maxIterations(5)
                .build();

        // ---- 3. 建 agent（构造即注册进 Rust 全局注册表）----
        AgentCard card = AgentCard.builder()
                .id("weather").name("WeatherAgent").description("查天气的 agent")
                .build();
        ReActAgent agent = new ReActAgent(card);
        agent.configure(config);

        // ---- 4. 挂工具 ----
        ToolCard toolCard = ToolCard.builder()
                .id("get_weather").name("get_weather").description("查询指定城市的天气")
                .inputParams(Map.of(
                        "type", "object",
                        "properties", Map.of("city", Map.of("type", "string", "description", "城市名")),
                        "required", List.of("city")))
                .build();

        Tool weather = new LocalFunction(toolCard,
                inputs -> Map.of("city", inputs.get("city"), "temp_c", 21, "sky", "clear"));
        agent.registerTool(weather);

        // ---- 5. 挂一个 rail 看看过程 ----
        agent.registerCallback(AgentCallbackEvent.AFTER_TOOL_CALL, ctx -> {
            if (ctx.getInputs() instanceof ToolCallInputs tc) {
                System.out.println("[tool] " + tc.getToolName() + " -> " + tc.getToolResult());
            }
        }, 50);

        // ---- 6. 跑 ----
        Object result = Runner.runAgent(
                agent,
                Map.of("query", "北京现在多少度？", "conversation_id", "c-1"),
                "c-1",                       // session 参数不能是 null（见 §3 第 1 条）
                null);
        System.out.println(result);          // Map，含 output 键

        // ---- 7. 收尾 ----
        Runner.release("c-1");
        agent.destroy();
    }
}
```

也可以直接调 agent 的方法（不经 Runner）：

```java
Object out = agent.invoke(Map.of("query", "你好"), null);              // 返回 Map
Iterator<Object> it = agent.stream(Map.of("query", "你好"), null, List.of());   // 见 §10
AgentCard c = agent.getCard();
agent.getAbilityManager();                                            // 工具元数据管理
```

<small>源码：`java/com/openjiuwen/core/singleagent/ReActAgent.java:57,72,105,146,368,386`、`java/com/openjiuwen/core/singleagent/BaseAgent.java:60-68`</small>

### 8.1 变体：DuplexReActAgent（system-local 样例）

`DuplexReActAgent` 是 `ReActAgent` 的多会话/控制器版本。**API 与 ReAct 有三处关键差异**，照抄上面的 ReAct 写法会踩坑：

| 差异 | `ReActAgent` | `DuplexReActAgent` |
|---|---|---|
| 配置 | `new ReActAgent(card)` + `agent.configure(config)` | `new DuplexReActAgent(card, runtimeConfig)`，模型/提示词放进 `ReactRuntimeConfig` |
| 挂工具 | `agent.registerTool(tool)` | `Runner.resourceMgr().addTool(tool, agentId)` + `agent.getAbilityManager().add(tool.getCard())` |
| 运行 | `Runner.runAgent(agent, ...)` 或按 id | **必须传 agent 实例**；`runAgent(agentId, ...)` 走 `jni_runner` 注册表，会报 `Agent ... not found in any registry` |

下面这个例子对应 `Jiuwen-BBP/mock_services/system-local-android` 的实现（端侧系统 Agent：两个本地工具 + 云上模型）。

#### 1) 装配 Agent

```java
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.tool.Tool;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

public final class SystemLocalAgent {

    public static final String AGENT_ID = "system-local";

    private static final String PROMPT = """
            你是端侧系统 Agent。只处理设备状态查询与控制。
            查询设备状态用 deviceStatus；调整音量/亮度/屏幕用 deviceControl。
            工具返回后用一句简洁中文回答，不要复述 JSON。
            """;

    public static DuplexReActAgent create(String apiBase, String apiKey, String modelName) {
        ModelClientConfig client = ModelClientConfig.builder()
                .clientProvider("openai")          // 兼容端点按实际服务商改
                .apiKey(apiKey)
                .apiBase(apiBase)
                .timeout(60.0)
                .maxRetries(2)
                .verifySsl(true)
                .build();

        ModelRequestConfig request = ModelRequestConfig.builder()
                .modelName(modelName)
                .temperature(0.0)
                .topP(1.0)
                .maxTokens(1024)
                .build();

        ReActAgentConfig react = ReActAgentConfig.builder()
                .promptTemplate(List.of(Map.of("role", "system", "content", PROMPT)))
                .maxIterations(4)
                .modelName(modelName)
                .modelProvider("openai")
                .apiKey(apiKey)
                .apiBase(apiBase)
                .modelClientConfig(client)
                .modelConfigObj(request)
                .build();

        ReactRuntimeConfig runtime = ReactRuntimeConfig.builder()
                .reactConfig(react)
                .systemPrompt(PROMPT)
                .agentId(AGENT_ID)
                .llmStreaming(true)
                .build();

        AgentCard card = AgentCard.builder()
                .id(AGENT_ID).name(AGENT_ID)
                .description("端侧系统 Agent")
                .build();

        return new DuplexReActAgent(card, runtime);   // 构造即创建 Rust duplex agent
    }
}
```

#### 2) 挂两个本地工具

```java
// DeviceStatePort 是独立顶层接口；registerTools / fields 放在 SystemLocalAgent 内。
public interface DeviceStatePort {
    Map<String, Object> read(List<String> fields);

    Map<String, Object> control(String action, String value);
}

public static void registerTools(DuplexReActAgent agent, DeviceStatePort device) {
    Tool status = new LocalFunction(ToolCard.builder()
            .id("deviceStatus").name("deviceStatus")
            .description("查询设备电量、音量、亮度、屏幕与本地时间")
            .inputParams(Map.of(
                    "type", "object",
                    "properties", Map.of("fields", Map.of(
                            "type", "array",
                            "items", Map.of("type", "string",
                                    "enum", List.of("battery", "volume", "brightness", "screen", "time")),
                            "description", "要查询的字段；不填返回全部"))))
            .build(),
            inputs -> device.read(fields(inputs.get("fields"))));

    Tool control = new LocalFunction(ToolCard.builder()
            .id("deviceControl").name("deviceControl")
            .description("控制设备：setVolume / setBrightness 传 0-100，setScreen 传 on/off")
            .inputParams(Map.of(
                    "type", "object",
                    "required", List.of("action", "value"),
                    "properties", Map.of(
                            "action", Map.of("type", "string",
                                    "enum", List.of("setVolume", "setBrightness", "setScreen")),
                            "value", Map.of("type", "string"))))
            .build(),
            inputs -> device.control(String.valueOf(inputs.get("action")),
                    String.valueOf(inputs.get("value"))));

    for (Tool tool : List.of(status, control)) {
        Runner.resourceMgr().addTool(tool, AGENT_ID);   // 可执行体
        agent.getAbilityManager().add(tool.getCard());  // schema → Java + Rust
    }
}

private static List<String> fields(Object raw) {
    List<String> values = new ArrayList<>();
    if (raw instanceof Iterable<?> iterable) {
        iterable.forEach(item -> values.add(String.valueOf(item)));
    }
    return values;
}
```

> `DuplexReActAgent` 没有 `registerTool`。`Runner.resourceMgr().addTool` 放可执行体，`getAbilityManager().add(card)` 把工具卡片同步给 Rust 的工具列表，两个动作缺一不可。

#### 3) 运行

```java
DuplexReActAgent agent = SystemLocalAgent.create(API_BASE, API_KEY, "qwen3.5-122b-a10b");
SystemLocalAgent.registerTools(agent, new AndroidDeviceStatePort(context));

Object result = Runner.runAgent(
        agent,                                         // 必须传实例，不能传 "system-local"
        Map.of("query", "现在电量和音量是多少",
                "conversation_id", "android-1"),        // 会话身份
        "session-1",                                   // 实例路径下 session 不能为 null
        null);
System.out.println(result);                            // {result_type=answer, output=…}，Gson LinkedTreeMap

Runner.stop();                                         // 收尾；但进程不会自己退出（见 §12）
```

#### 4) Android 侧：真实设备端口 + 后台执行

`AndroidDeviceStatePort` 的最小实现（完整版见样例）：

```java
// imports 省略：android.content.Context / android.media.AudioManager / android.provider.Settings
public final class AndroidDeviceStatePort implements DeviceStatePort {

    private final Context context;
    private final AudioManager audio;

    public AndroidDeviceStatePort(Context context) {
        this.context = context.getApplicationContext();
        this.audio = context.getSystemService(AudioManager.class);
    }

    @Override
    public Map<String, Object> read(List<String> fields) {
        int max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC);
        int volume = Math.round(audio.getStreamVolume(AudioManager.STREAM_MUSIC) * 100f / max);
        int brightness = Math.round(Settings.System.getInt(
                context.getContentResolver(), Settings.System.SCREEN_BRIGHTNESS, 0) * 100f / 255f);
        return Map.of("name", "deviceStatus",
                "result", Map.of("volume", volume, "brightness", brightness));
    }

    @Override
    public Map<String, Object> control(String action, String value) {
        if ("setVolume".equals(action)) {
            int percent = Integer.parseInt(value);
            int max = audio.getStreamMaxVolume(AudioManager.STREAM_MUSIC);
            audio.setStreamVolume(AudioManager.STREAM_MUSIC,
                    Math.round(percent * max / 100f), 0);
            return Map.of("name", "deviceControl",
                    "result", Map.of("ok", true, "action", action, "value", percent));
        }
        if ("setBrightness".equals(action)) {
            if (!Settings.System.canWrite(context)) {
                return Map.of("name", "deviceControl",
                        "result", Map.of("ok", false, "error", "需要 WRITE_SETTINGS 权限"));
            }
            int percent = Integer.parseInt(value);
            Settings.System.putInt(context.getContentResolver(),
                    Settings.System.SCREEN_BRIGHTNESS, Math.round(percent * 255f / 100f));
            return Map.of("name", "deviceControl",
                    "result", Map.of("ok", true, "action", action, "value", percent));
        }
        return Map.of("name", "deviceControl",
                "result", Map.of("ok", false, "error", "unsupported action: " + action));
    }
}
```

> 上面的端口是最小版，只演示音量和亮度；完整样例还实现了电量、充电、网络、屏幕状态，`setScreen` 在普通应用里返回不支持。

Agent 的构建和 `runAgent` 都是阻塞调用，放到后台线程；工具回调运行在 Rust 的 tokio 工作线程上，**更新 UI 必须 post 回主线程**：

```java
// MainActivity 节选
executor.submit(() -> {
    try {
        Object result = Runner.runAgent(agent, inputs, "session-1", null);
        String text = extractText(result);              // 递归找 output / text / content
        runOnUiThread(() -> logView.append(text + "\n"));
    } catch (Throwable failure) {
        runOnUiThread(() -> logView.append("error: " + failure + "\n"));
    }
});

// onDestroy
executor.shutdownNow();
Runner.stop();
```

#### 5) 定义文件

样例把定义放在 `assets/agents/system-local-definition.json`，用 `SystemLocalDefinition.load(InputStream)` 读取：

```json
{
  "agent_id": "system-local",
  "system_prompt": "你是端侧系统 Agent ...",
  "react": {
    "max_iterations": 4,
    "temperature": 0.0,
    "top_p": 1.0,
    "max_tokens": 1024,
    "llm_streaming": true
  }
}
```

#### 6) 这几个坑要注意

- **不要用 `Runner.runAgent(agentId, ...)` 跑 `DuplexReActAgent`**：它只注册在 Rust duplex registry，不在 `jni_runner` 注册表；传 agent 实例才会走 `invokeJavaAgent`。
- **传实例时 `session` 不能是 `null`**：可以传字符串 id（`resolveJavaSession` 会转成 `AgentSessionApi`），也可以传 `Session` 实例。
- **`DuplexReActAgent` 没有 `destroy()`**：进程级收尾用 `Runner.stop()`；单会话释放用 `Runner.release(sessionId)`。
- **双工跑完进程不会自己退出**：即使 `llmStreaming(false)` 也一样（实测残留一个非 daemon 的 `Thread-0`，
  见 §12）——CLI / 单元测试里补 `System.exit(0)`；真机上进程回收不受影响。
- **只使用公开包**：`com.openjiuwen.core.*` / `com.openjiuwen.extensions.*`，不要 import `com.openjiuwen.jni.*`。
- **Android 权限**：`INTERNET`、`ACCESS_NETWORK_STATE`、`MODIFY_AUDIO_SETTINGS`；`setBrightness` 还需要 `WRITE_SETTINGS` 特殊授权；普通应用无法直接 `setScreen`。
- **AAR 只有 `arm64-v8a`**：需要 arm64 真机或 arm64 模拟器。

<small>样例：`Jiuwen-BBP/mock_services/system-local-android`（`MainActivity` / `AndroidDeviceStatePort` / `app/build.gradle.kts`）与 `mock_services/system-local`（`SystemLocalAgentFactory` / `DeviceStatusTool` / `DeviceControlTool`）。源码：`java/com/openjiuwen/core/duplexagent/DuplexReActAgent.java`、`java/com/openjiuwen/core/runner/Runner.java:112-138,536-593`、`java/com/openjiuwen/core/singleagent/ReActAgent.java:368`。</small>

### 8.2 单 Agent turn runtime（可选）

需要「新输入接管旧轮 + 旧轮工具结果并入新轮回答」时，用 `DuplexAgentTurnRuntime` 把通用 turn registry 绑定到单个 `DuplexReActAgent`：

```java
import com.openjiuwen.core.duplexagent.DuplexAgentTurnRuntime;

DuplexAgentTurnRuntime runtime = DuplexAgentTurnRuntime.attach(agent);
runtime.setListener(eventJson -> runOnUiThread(() -> ui.onTurnEvent(eventJson)));

DuplexAgentTurnRuntime.TurnHandle turn =
        runtime.startTurn("session-1", "{\"query\":\"把空调调到24度\"}", "turn-1");
runtime.cancelTurn(turn.turnId());
runtime.close();   // 只解除本门面的监听，不影响进程级 registry
```

约束：

- `attach` 必须在构造 Agent 之后、第一轮 turn 之前调用一次；同一个 Agent 重复 `attach` 是幂等的。
- 一个会话的所有 turn 共享 Agent 的 base session；新 turn 会接管当前 turn，迟到结果由 merge rail 合入后继回答。
- `turnId` 可省略（registry 自动生成）；把它同时用作 local-async 工具的 merge group，迟到结果才能路由回后继 turn。
- 进程级 registry 与团队运行时共用，一个进程只保留一个 `TURN_*` 监听器。
- 该 API 只在 `l2` / `full` / `cockipt_device` / `cockipt_device_no_mcp` 档位提供，`l0` / `l1` AAR 中没有这个类。

---

## 9. 提示词构建

**没有 Java 侧的 `PromptBuilder` 类。** 提示词只有两个口子：

| 配置项 | 类型 | 作用 |
|---|---|---|
| `prompt_template` | `List<Map<String,String>>` | 系统提示词内容 |
| `prompt_mode` | `String` | 要不要拼上框架自带的其余段落 |

### 9.1 系统提示词怎么进去

配置里的 `prompt_template` 里**只有 `"role": "system"` 的条目会被取用**：它们的 `"content"`
以 `"\n\n"` 连接，拼成一个名叫 `identity` 的段落（权重 10），再交给
`SystemPromptBuilder::with_language_mode(<默认语言>, &prompt_mode)`。

```java
ReActAgentConfig config = ReActAgentConfig.builder()
        .modelName("qwen-max")
        .promptTemplate(List.of(
                Map.of("role", "system", "content", "你是一名严谨的气象播报员。"),
                Map.of("role", "system", "content", "回答只给结论，不要解释过程。")))
        .promptMode("minimal")
        .build();
```

上面两条会拼成一段：`"你是一名严谨的气象播报员。\n\n回答只给结论，不要解释过程。"`

### 9.2 `prompt_mode` 的三个取值

| 值 | 含义 |
|---|---|
| `"full"`（默认） | 全部段落 |
| `"minimal"` | 只留白名单段落：`identity`、`safety`、`skills`、`tools`、`runtime`、`memory` |
| `"none"` | 只留 `identity`（即你给的系统提示词） |

空值或无法识别的值一律归一到 `"full"`。

> 想让**完全自己掌控**系统提示词，就用 `"none"`——框架不再往里加任何段落。

`ReActAgentConfig` 上另有便捷方法：`configurePrompt(String promptName)`（按名字选内置模板，
写入 `promptTemplateName`）与 `configurePromptTemplate(List<Map<String,String>>)`。

<small>源码：`java/com/openjiuwen/core/singleagent/agents/ReActAgentConfig.java:50-52,220-226`、`crates/core/src/react_agent/react_agent.rs:237-262`、`crates/core/src/agent_base/prompt_builder.rs:98-135`</small>

---

## 10. 接受流式输出

流式接口统一返回 **`Iterator<Object>`**，每个元素是一个 `Map<String,Object>`，键为 `type` / `payload`。

### 10.1 agent 级

```java
Iterator<Object> it = agent.stream(
        Map.of("query", "北京现在多少度？", "conversation_id", "c-1"),
        null,                       // session：公开 ReActAgent 上不使用
        List.of());                 // streamModes：被忽略（分片由 Rust 决定）

while (it.hasNext()) {
    Map<String, Object> chunk = (Map<String, Object>) it.next();
    String type = (String) chunk.get("type");
    Map<String, Object> payload = (Map<String, Object>) chunk.get("payload");
    System.out.println(type + " :: " + payload);
}
```

### 10.2 Runner 级

```java
Iterator<Object> it = Runner.runAgentStreaming(
        agent,
        Map.of("query", "北京现在多少度？"),
        "c-1",                      // 同样不能传 null
        null,                       // ModelContext
        List.of());
```

想要反应式接口，用 `Runner.runAgentStreamingAsync(...)` → `Flux<Object>`，
或 `Runner.runAgentAsync(...)` → `Mono<Object>`。

### 三个要点

- **`type` 取值**：`llm_output` / `llm_reasoning` / `llm_usage` / `tool_call` / `tool_result` /
  `answer` / `error`。
- **`payload` 已经是解析好的 `Map`**（不是 JSON 字符串），拿 `payload.get("content")` 之类的键即可。
  `llm_output` 的 `content` 是**增量片段**，要自己追加拼接，不要当整句覆盖写。
- **别用 `AgentStreamEvents.cast(...)`**：`core.singleagent.stream` 里那套 `AgentStreamEvent`
  是 Java 事件路径的类型，而这条路径吐的是裸 `Map`，`cast` 会把它们**静默过滤掉**（它的实现是
  `if (item instanceof AgentStreamEvent)`，不是就跳过），你会拿到一个空迭代器。

<small>源码：`java/com/openjiuwen/core/singleagent/ReActAgent.java:146-227`、`java/com/openjiuwen/core/runner/Runner.java:199-217,240-261`、`java/com/openjiuwen/core/singleagent/stream/AgentStreamEvents.java:18-47`</small>

---

## 11. 上下文持久化

### 11.1 会话 id

会话身份在**公开 `ReActAgent`** 上取自 `inputs` 里的 `"conversation_id"`：

```java
Map<String, Object> in = Map.of("query", "北京呢？", "conversation_id", "c-1");
agent.invoke(in, null);                       // 与上一句同会话
Runner.release("c-1");                        // 清掉该会话的检查点状态（幂等）
```

> 如果改用 `Runner.runAgent("weather", inputs, session, ctx)` 的**字符串 id** 形式，
> 那 `session` 参数才参与会话解析（`Runner.java:590`）。

### 11.2 能持久化到哪（实测口径）

**声明式配置就是可用通道，Android 上直接就能落盘：**

```java
// Application.onCreate，或任何 agent 起来之前
String dbPath = new File(getFilesDir(), "agent-context.db").getAbsolutePath();  // 必须绝对路径
Runner.setConfig(RunnerConfig.builder()
        .distributedMode(false)
        .checkpointerConfig(Map.of(
                "type", "persistence",
                "conf", Map.of("db_type", "sqlite", "db_path", dbPath)))
        .build());
Runner.start();          // 必须在 setConfig 之后
```

配好之后，`conversation_id` 就是**跨进程**的会话身份：杀掉进程 / 换一个 JVM，同一个 id 的
下一轮仍然看得到前面的历史（`invoke` 与 `stream` 两条路径都已实测，见 §14）。
`Runner.release("c-1")` 清掉某个会话的检查点状态。

**四条边界：**

1. **`type` 认四个名字**：`in_memory`、`persistence`、`redis`、`redis_checkpointer_cluster`。
   后两个是**别名**（Java 静态初始化里 `redis` 与 `redis_checkpointer_cluster` 同义），
   Rust 侧把它们指向 `persistence` provider。**Rust 侧没有真的 Redis 检查点**——
   名字能解析不等于会去连 Redis。
2. **`persistence` 是否真落盘取决于 `conf`**：有 `db_type` + `db_path` 才落盘；`conf` 里没有
   （例如只给 `{"connection": {"url": …}}`）时，Rust 打一条 WARN 后**回落进程内 InMemory——
   重启即丢**。这条 WARN（`falling back to the in-process InMemory checkpointer`）是判断
   "到底落没落盘"的唯一可靠依据。
3. **`db_path` 必须绝对路径**：Android 没有可写的 CWD，也没有 `~`/`HOME`；用 `getFilesDir()`
   （app 私有目录）或 `getExternalFilesDir(null)`。SQLite 的 `-wal` / `-shm` 旁文件落在同目录。
4. **`kvStoreConfig` / `vectorStoreConfig` / `objectStorageConfig` 当前无效**：Rust 侧没有消费方，
   `Runner::start` 会对"配置里真给了"的槽位打一条 WARN 说明已被忽略。只有 `checkpointerConfig` 生效。

**Java 侧那几个 stub 与本节的关系**：`com.openjiuwen.core.session.checkpointer.CheckpointerFactory`
（默认实现 `NoopCheckpointer`，javadoc 写着 "no-op until a real Rust checkpointer is plumbed"）是
**Java 侧的另一套类，Rust 运行时不看它们**——Rust 有自己的检查点工厂与进程默认检查点，由
`Runner.start()` 按上面的配置装配。另外 `com.openjiuwen.extensions.store.kv.RedisStore` 背后是
Rust 侧的**进程内 map**（不是真 Redis），而装它的入口
`com.openjiuwen.jni.JniCheckpointer.setDefault(BaseKVStore)` 在**内部包**——用公开 API
**装不上**（把 Java 侧存储实例公开地装进去这条缺口见文末）。

> **历史注记（本文件 0.1.12 版及以前）**：本节曾写"要跨进程重启保留上下文，现在得靠自实现存储 +
> 一条公开的安装通道——后者本仓还没有"。那是**错的**：声明式配置这条路一直是通的，缺的只是它没被
> 写进文档。同一版本里还有第二处错——**非流式 `invoke` 完全不维护历史**（同进程第二轮就丢），
> 已经修掉，两条路径行为现在一致。

### 11.3 直接操作消息（上下文引擎）

需要在会话里手工读写历史消息时，用 `ContextEngine` + `ModelContext`：

```java
import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;

ContextEngine engine = new ContextEngine();
ModelContext ctx = engine.createContext("ctx-1", null);    // 第二参 session 可空
// 或 engine.createContext("ctx-1", session); / engine.getContext("ctx-1", sessionId)

ctx.addMessages(List.of(
        new BaseMessage("user", "北京现在多少度？"),
        new BaseMessage("assistant", "21 度，晴。")));

int n = ctx.size();
List<BaseMessage> msgs = ctx.getMessages();               // 默认全量
List<BaseMessage> head = ctx.popMessages(1, true);        // 从头弹出
ctx.clearMessages(true);
// ctx.sessionId() / ctx.contextId() / ctx.statistic() / ctx.getContextWindow()…
```

`ModelContext` 上的布尔参数表示是否连带历史一起取/改。

**注意**：这个 Java `ContextEngine` 与 agent 内部那个上下文引擎**不是同一个实例**，而且
`ContextEngine.saveContexts(session, contextIds)` 在 JNI 绑定里是 **no-op**
（`nativeSaveContexts` 什么都不做，`ContextEngine.java:31` 的 javadoc 也是这么写的）——
**不要指望在这里把历史写回去**。要让会话记住某段历史，走 §11.2 的检查点配置，下一轮
`invoke` / `stream` 会自动 `recover`。

<small>源码：`java/com/openjiuwen/core/session/checkpointer/CheckpointerFactory.java:28,36,41`、`java/com/openjiuwen/extensions/store/kv/RedisStore.java:35`、`java/com/openjiuwen/spi/store/BaseKVStore.java:14`、`java/com/openjiuwen/core/runner/RunnerConfig.java:54,70,77,84`、`java/com/openjiuwen/core/singleagent/ReActAgent.java:117,158`、`java/com/openjiuwen/core/context/{ContextEngine,ModelContext}.java`</small>

---

## 12. 生命周期与线程模型

```java
Runner.start();                    // 进程级标志位翻转，幂等（可重复调）
// … 跑业务 …
Runner.stop();                     // 进程级收尾，同样幂等
Runner.release("c-1");             // 单个会话
agent.destroy();                   // 单个 agent，从注册表摘除
```

`start()` / `stop()` 在 Rust 侧都是**幂等的进程级标志位翻转**。注意示例里**并没有**依赖
`start()`——建好 agent 直接 `runAgent` 就跑通了，所以别把它当成必须的前置步骤；两个方法恒返回
`true`，不反映 Rust 侧结果。

再强调一次：**`Runner` 上没有 `destroy()`**，只有 `stop()` 与 `release(String)`。
另外 `ReActAgent.getConfig()` 在本实现里是**未覆写的桩**，调用会抛
`UnsupportedOperationException("getConfig() must be called on the top-level ReActAgent subclass")`
——配置对象你自己留着即可。

### 线程

- **Java → Rust**：任意线程都可调原生方法。
- **Rust → Java**（rail 回调、工具执行、流式取数）：Rust 先把当前线程 attach 到 JVM，再回调。
  - `registerCallback` 注册的 `Consumer<AgentCallbackContext>`、以及 `LocalFunction` 的函数体，
    都跑在 **tokio 工作线程**上。
  - 实现要**短**、要**线程安全**；不要在回调里做重活或长时间阻塞。
  - `agent.stream(...)` 内部另起一个 daemon 线程喂队列，迭代器在**你的线程**上消费。
- ⚠️ **跑过 `stream`（或双工 `DuplexReActAgent`）之后，JVM 不会自己退出**：Rust 侧
  `attach_current_thread_permanently` 把线程永久 attach 到 JVM，这个线程是**非 daemon** 的
  （只跑单 agent `invoke` 的进程 1.2 s 内正常退出；跑过 `stream` 的、以及**双工跑一轮之后**的进程
  会一直挂着——双工即便 `llmStreaming(false)` 也一样：`jcmd <pid> Thread.print` 里能看到一个非 daemon
  的 `Thread-0`，Java 栈是空的，就是那条 attach 上来的原生线程）。桌面 / CI 里用 `System.exit(0)`
  或 `timeout` 收尾；真机上是 app 进程，正常的 `onDestroy`/进程回收不受影响——
  但**别在单元测试里等它自然退出**。

Rust 在多处使用 `attach_current_thread_permanently`。ART 把「已 attach 的线程退出」视为致命错误，
这是目前最大的运行时未知项——**首次上真机时请把长跑 soak 列入必测**（见 §14）。

<small>源码：`java/com/openjiuwen/core/runner/Runner.java:83-96,461`、`java/com/openjiuwen/core/singleagent/ReActAgent.java:181-195,386`、`java/com/openjiuwen/core/singleagent/agents/ReActAgent.java:36`</small>

---

## 13. 手机上不能用的能力

API 在桌面与手机完全一致，差异只在环境能力：

| 能力 | 桌面 | Android | 原因 |
|---|---|---|---|
| 工具 / rail 回调 / 流式 / 上下文 / MCP(HTTP) | ✅ | ✅ | — |
| MCP **stdio**（起 `npx` / `uvx` 子进程） | ✅ | ❌ | 没有子进程 |
| `SysOperation` 本地 shell / 代码执行 | ✅ | ❌ | App 不能 exec 任意程序 |
| `plugin` 动态库插件 | ✅ | ❌ | API 29 起禁止从应用私有目录 dlopen `.so` |
| `~` / `HOME` 展开、`System.getenv` 取配置 | ✅ | ❌ | 都不存在，**请显式传配置** |
| Java 侧 HTTP model client（`java.net.http`） | ✅ | ❌ | `android.jar` 里没有这个包（见下） |
| JUL / `env_logger` 的 stderr 输出 | ✅ | ❌ | 把 stderr 重定向到 logcat 才能看到 |

### 已知限制：`java.net.http`

有 5 个类引用 `java.net.http`（`BaseModelClient` / `OpenAiCompatibleModelClient` /
`DashScopeModelClient` / `InferenceAffinityModelClient` / `SslUtils`），Android 没有这个包。
它们**没有接进产品路径**：Java 侧 model-client 工厂注册是 no-op，模型调用走 Rust
（reqwest）。所以框架不会去实例化它们；只有宿主自己 `new` 一个才会撞 `NoClassDefFoundError`。
AAR 的 `proguard.txt` 里对它们做了 `-dontwarn`，R8 不会因此报错。
真需要 Java 侧 model client，得改写成 OkHttp / `HttpURLConnection`。

---

## 14. 验证状态（重要）

**还没有在真机上跑过。** 分档构建的自动门禁会检查 Java 17 字节码、类清单、越档类型引用、
外部调用方正反向编译，以及原生库配置与 SHA-256 指纹；完整矩阵还会逐档交叉编译并验证 ELF。

以下是历史未分档产物的验证记录，类数量、R8、lint 和运行时结果不能直接视为新版分档 AAR 的验证结果：

- AAR 结构、536 个类、v61 字节码、`.so` 与 cargo 产物 sha256 一致；
- ELF 是 ARM aarch64、每条 `PT_LOAD` 段 ≥ 16 KB 对齐（Android 15+ 的 16 KB 页设备能 mmap）、
  `JNI_OnLoad` 已导出；
- 消费方 R8 全模式（4.0.63 / 8.10.21）对这份 `classes.jar` 均 exit 0；
- Java 侧独立 lint：0 errors（minSdk 26）；
- 本文 §3 起的示例代码整体过了一次 javac（0 errors，含 `-Xlint:unchecked` 零警告）；
- 本文几条**硬断言在桌面 `.so` 上实跑复核过**（不是读代码推的）：`Runner.runAgent(agent, …,
  session=null, …)` 抛的异常类与消息、`agent.invoke(inputs, null)` 可用、
  `Runner.start()` / `stop()` 幂等且恒返回 `true`、`Runner.release(<未知 id>)` 不抛、
  `agent.getConfig()` 抛 `UnsupportedOperationException`、以及失败返回
  `{code=…, status=…, message=…}` 这个形状。

- **rail 桥接在桌面 JVM 上端到端跑过（假模型服务 + 真 `invoke`）**：**单 agent** `ReActAgent` 上
  `registerRail(AgentRail)` 能收到 hook（invoke / model 两段成对触发）、`unregisterRail` 之后不再回调、
  rail 自带的工具会出现在**发给模型的 `tools[]`** 里且注销后消失；同一批用例里还确认了
  `ctx.getAgent()` 在单 agent 上为 `null`。§7.2 / §7.3 的口径就是这批探针实测的。
- **持久化在桌面 JVM 上端到端跑过（假模型服务 + 两轮对话）**：`persistence` + sqlite 的
  `checkpointerConfig` 能跨进程恢复（第二轮请求里带上了第一轮的 user/assistant）；
  `type` 写 `redis` 或 `redis_checkpointer_cluster` 的名字能解析、`conf` 里没有
  `db_type`/`db_path` 时按 §11.2 打 WARN 并回落；`kvStoreConfig` 等三个槽位被忽略时有 WARN。
  同一批探针还实测出：**非流式 `invoke` 曾经同进程就丢历史**（已修，现在与 `stream` 一致）、
  跑过流式后 JVM 不退出（见 §12）。
- **双工 agent 在桌面 JVM 上端到端跑过（假模型服务 + 两轮对话）**：`new DuplexReActAgent(card, runtimeConfig)`
  → 两步挂工具 → `Runner.runAgent(agent 实例, inputs, session, null)` 全链路通；
  第一轮发给模型的 `tools[]` 里确有挂上的工具，第二轮请求带上了第一轮历史，结果形状为
  `{result_type=answer, output=…}`（Gson `LinkedTreeMap`，**平层就有 `output`**，不用往 `ControllerOutput`
  里找）。§8.1 的代码块就是这份探针跑通后摘出来的，并过了一次 javac。同一批还实测出：
  **双工跑完 JVM 也不自己退出**（即便非流式，见 §12）。

**没验证的**：真机运行。首次上机建议覆盖四项：一次 ReAct 调用、一次流式消费、
一次 MCP 工具调用、一轮长跑。Rust 在多处 `attach_current_thread_permanently` 把线程永久
attach 到 JVM，而 ART 对已 attach 线程退出是致命的——这是目前最大的运行期未知。

有结果随时反馈，我们按需出一版修正。

### 边界现状（内部包与公开包）

本库目前**没有编译期的可见性隔离**——`com.openjiuwen.jni` 等内部包也在 jar/AAR 里，应用代码
技术上能 import。本文示例已全部改用公开面，但"能不能被误用"这件事还没有门禁拦住：

| 包 | 定位 |
|---|---|
| `com.openjiuwen.core` | **公开**——应用接口 |
| `com.openjiuwen.extensions` | **公开**——随库分发的实现（A2A、存储后端） |
| `com.openjiuwen.spi` | **公开（给实现者）**——如 `spi.store.BaseKVStore` |
| `com.openjiuwen.harness` | 工具基类（`AbstractHarnessTool` 等），当前仓内零消费方 |
| `com.openjiuwen.jni` | **内部**——连 Rust 的桥，不属于对外接口 |

**应用请不要 import 它们**——尤其 `com.openjiuwen.jni`：它是连 Rust 的桥，签名跟实现绑定、
随时可能变。维护侧正在把这条边界用门禁固定下来。

---

## 15. 坑位速查

| 症状 | 原因 | 处理 |
|---|---|---|
| `Unsupported session for Java agent invocation: null` | `Runner.runAgent(agent 实例, …, session=null, …)` | `session` 传字符串 id（如 `"c-1"`）或 `Session` 实例；或直接调 `agent.invoke(inputs, null)` |
| 多轮对话没接上上下文 | ①会话身份取自 `inputs` 的 `conversation_id`，不是 `session` 参数；②0.1.12 及以前**非流式 `invoke` 完全不维护历史**（同进程第二轮就丢，已修） | 每轮把同一个 `conversation_id` 放进 `inputs`；升级到修复后的版本 |
| 单 agent 上 `registerRail` 没反应、一个 hook 都不回调 | 手上那份产物里 `singleagent.ReActAgent` 还没 override 它（rail 桥接是 2026-10-18 才合入的），rail 只留在 Java 列表里、无人派发（双工一直正常） | 用含该修复的构建重新出包（§1、§7.2），或临时改用 `agent.registerCallback(事件, Consumer, priority)` |
| `registerRail` 后还是没回调，日志里有 `getCallbacks() is empty` | rail 没有覆盖任何 hook——只有**被覆盖**的 hook 才会被注册 | 覆盖需要的事件方法（§7.2 边界 1）；或改用 `registerCallback` 直接挂单个事件 |
| 双工上 `unregisterRail` 后 rail 的 hook 还在回调 | 双工侧的注销只摘工具卡、不摘已注册的回调（§16 #5） | 单 agent 侧是对称的（§7.2）；双工上暂不要依赖注销，或改用单 agent |
| `registerCallback` 收不到 `BEFORE/AFTER_TASK_ITERATION` | 这两个事件在 Rust 单 agent 循环里没有对应边界 | 用 invoke / model / tool 三类事件替代 |
| `registerCallback` 没有工具事件 | 任务全在模型调用阶段就失败了（如模型连不上） | 先看 `status` / `message`，工具事件只在真的走到工具调用时才发 |
| 流式迭代器一个元素都没有 | 用 `AgentStreamEvents.cast(...)` 包了裸 `Map` 流 | 直接消费 `Map`（`{type, payload}`），`cast` 会静默过滤 |
| MCP 连上了但没工具 | `clientType` 没给，默认 `"sse"` 未接通 | 显式给 `"streamable_http"`（手机）或 `"stdio"`（桌面） |
| 上下文重启后没了 | 三种可能：`type` 名不在四个合法名里、`conf` 里没有 `db_type`/`db_path`、`db_path` 是相对路径 | 按 §11.2 配 `persistence` + sqlite + **绝对** `db_path`；看日志里有没有 `falling back to the in-process InMemory checkpointer` |
| 配了 `kvStoreConfig` / `vectorStoreConfig` / `objectStorageConfig` 没反应 | Rust 侧没有这三个槽位的消费方 | 只有 `checkpointerConfig` 生效；日志里有对应 WARN |
| 跑过流式后进程不退出 | `attach_current_thread_permanently` 留下的非 daemon 线程 | 桌面/CI 用 `System.exit(0)` / `timeout`；真机进程回收不受影响（见 §12） |
| 双工 `DuplexReActAgent` 上 `registerTool` 编译不过 | 它继承 `BaseAgent`，没有这个方法 | 两步挂：`Runner.resourceMgr().addTool(tool, agentId)` + `agent.getAbilityManager().add(tool.getCard())`（§8.1） |
| 双工 `Runner.runAgent("agent-id", …)` 跑不起来 | 双工 agent 在 Rust 的**双工注册表**里，不在 `Runner` 的 id 注册表里 | 第一个参数传 **agent 实例**（§8.1） |
| 双工跑完 JVM 不退出（即使非流式） | 同「跑过流式后进程不退出」——双工同样会 attach 非 daemon 线程 | 同上；桌面/CI 补 `System.exit(0)`（§12） |
| `getConfig()` 抛 `UnsupportedOperationException` | 公开 `ReActAgent` 未覆写它 | 自己持有 config 对象，别从 agent 上取 |
| `configure(...)` 抛 `IllegalArgumentException` | 传的不是 `ReActAgentConfig` | 用 `ReActAgentConfig.builder()` 构造 |
| 手工拼配置 JSON 后 TLS 校验被关掉 | Rust 侧 `verify_ssl` 缺省是 `false` | 别手拼，走 `configure(POJO)` |
| 流式文字重复/错乱 | 把 `llm_output` 的 `payload.content` 当整句覆盖写 | 它是**增量**，要追加拼接 |
| `Runner.destroy()` 编译不过 | 没有这个方法 | `Runner.stop()` / `Runner.release(sessionId)` / `agent.destroy()` |
| 拿到的结果里没有 `output`，只有 `status`/`message` | 执行失败是以 `Map` 返回的，不是抛异常 | 检查 `status`；`MODEL_SERVICE_CONFIG_ERROR` 就是模型配置没给全 |

---

## 16. 已知对外接口缺口（登记在案）

这些是"现在用公开 API 做不到"的事，不是用法问题；逐条都有成因与处置方向：

| # | 缺口 | 现状 | 备注 |
|---|---|---|---|
| 1 | 把 **Java 侧存储实例**（`BaseKVStore`，如 `RedisStore`）装成默认检查点 | `JniCheckpointer.setDefault(BaseKVStore)` 在内部包，公开 API 装不上 | 需要走"门面收窄"那套流程新增公开面；当前替代方案是 §11.2 的声明式配置 |
| 2 | **真 Redis** 检查点 | Rust 侧 `redis` 只是 `persistence` 的**别名**，没有 Redis 协议栈 | 需要宿主注入 KV 客户端（Android 上优先级低） |
| 3 | Java `ContextEngine` 与 agent 内部引擎是**两个实例**，`saveContexts` 为 no-op | 要引入"按 session 找 agent 引擎"的语义 | 当前请走检查点 + `recover`（§11.3） |
| 4 | 跑过流式后 **JVM 不退出** | `attach_current_thread_permanently` 留下非 daemon 线程（**双工跑一轮同样如此**，即便非流式） | 待首次真机结果后再决定是否改成 daemon attach（见 §12、§14） |
| 5 | **双工** `DuplexReActAgent` 上 `unregisterRail` 撤销不彻底 | 它摘掉 rail 自带的工具卡，但**已桥接的 hook 不摘**（`JniDuplexReActAgent.registerCallback` 不返回 key，没有可撤销的句柄） | 单 agent 侧已对称（§7.2）；双工侧待与 native 签名一并整改 |
| 6 | 单 agent rail 里拿不到 **`ctx.getAgent()`** | 单 agent 的回调派发不注入 `ctx.agent`（双工侧经 `JniDuplexReActAgent.registerCallback(…, this, …)` 注入） | rail 要用 agent 请自己持有引用；见 §7.2 边界 3 |
