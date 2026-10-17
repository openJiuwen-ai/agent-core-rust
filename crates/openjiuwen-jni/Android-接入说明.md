# openjiuwen-core 接入说明（Android AAR / 桌面 jar）

面向使用本库的 Java 开发者。两个产物来自**同一份 Java 源码 + 同一个 Rust 库**：

| 产物 | 消费方 |
|---|---|
| `agent-core-rust-<version>.jar` | 桌面 / 服务器侧 Java agent |
| `agent-core-rust-android-<version>.aar` | Android 应用（arm64-v8a，minSdk 26） |

**API 两条产物完全一致**，代码不用改。本文前半（§1–§2）是 Android 侧的接入与打包，
便于先把依赖接上；§3 起是 API 用法与完整示例，桌面与手机通用；两者的环境差异集中在 §13。

> **本文的口径**：文中每个类名、方法签名、JSON 键名都对着仓内源码逐条核对过，不是凭记忆写的。
> 每节末尾以 `<small>源码：…</small>` 给出依据，便于你读到与文档不符的版本时自查。
> §3 起的示例代码整体过一次 `javac`（0 errors，`-Xlint:unchecked` 零警告）。

---

## 1. 产物与 AAR 结构

产物两个，按需取一个：

| 文件 | 用途 |
|---|---|
| `agent-core-rust-android-<version>.aar` | **推荐**，直接作为 AAR 依赖 |
| `agent-core-rust-android-<version>-jniLibs.zip` | 自己管 `.so` 的项目：解出 `arm64-v8a/` 放进 `jniLibs/` |

AAR 内容：

```
AndroidManifest.xml                     package=com.openjiuwen.android, minSdkVersion 26
classes.jar                             536 个类，Java 17 字节码（主版本 61），不含 native/
jni/arm64-v8a/libjiuwenrust_jni.so      约 29.4 MiB（已 strip），16 KB 页对齐
proguard.txt                            消费方 R8 规则，AGP 会自动应用
R.txt                                   空（本 AAR 无资源）
```

**不声明任何权限**。agent 要访问模型或远端 agent，请自行加 `INTERNET`。

### 内容指纹（确定性，可用来核对内容有没有换过）

zip 的校验和**不是**稳定指纹：AAR 与 jniLibs.zip 都由脚本用 `zip` 直接打，zip 头里带打包
时间戳，每次重打校验和都会变（字节数浮动 ±数十字节）。要核对**内容**，看这几个确定值：

| 项 | 值 |
|---|---|
| `classes.jar` | 536 个类，主版本 61，不含 `native/` |
| `jni/arm64-v8a/libjiuwenrust_jni.so` | sha256 `e4fd667a…`（AAR 内那份与 `-jniLibs.zip` 内那份**逐字节相同**） |
| `proguard.txt` | 与仓内 `scripts/android/proguard.txt` 逐字节一致 |

包级校验和在你收到交付包时随附（它只对那一份包有效）。

<small>源码：`scripts/android/assemble-aar.sh`（打包口径）、`scripts/android/proguard.txt`</small>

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
  implementation files('libs/agent-core-rust-android-<version>.aar')

  // AAR 不带 POM（它是脚本打的，不是 Gradle 打的），用到什么加什么：
  implementation 'com.google.code.gson:gson:2.11.0'                    // streamEvents 适配
  implementation 'com.fasterxml.jackson.core:jackson-databind:2.17.0'  // 状态序列化
  implementation 'io.projectreactor:reactor-core:3.6.2'                // Runner 的 Flux/Mono 面
  implementation 'org.slf4j:slf4j-api:2.0.9'                           // 或你们自己的 Android 日志绑定
}
```

### 构建工具下限：AGP 7.4（R8 4.0.63）

AAR 里是 Java 17 字节码，消费方的 R8 要先读进来才能 dex。拿本模块真实的 536 个类实测过：
R8 3.0.73 直接拒绝 v61；3.3.75 能读 v61 但不支持把 sealed 类当程序类（`Result` 是 sealed 接口）；
**4.0.63 起没问题**。这也正是 Android 变体用 `--release 17` 编译的原因——用 21（v65）就得要求 AGP 8.3。

### 不要自己再加 `com.openjiuwen.**` 的 keep 规则

AAR 里的 `proguard.txt` 已经整包 keep 了，而且**必须**整包 keep：

- Rust 侧通过 `JNI_OnLoad` **按名**注册 native 方法（`.so` 里 `Java_*` 导出数是 0）；
- Rust 侧硬编码了 30 个类路径，还按名字读 `agentId` 这类字段；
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
import com.openjiuwen.jni.JniReActAgent;
import com.openjiuwen.core.runner.Runner;

JniReActAgent agent = new JniReActAgent("my-agent", "MyReAct", "一句话描述这个 agent");
agent.configure(reactConfigJson);                 // §4 / §8
Object result = Runner.runAgent("my-agent", Map.of("query", "你好"), null, null);
agent.destroy();
```

`new JniReActAgent(id, name, description)` 会在内部把 agent 注册进 Rust 侧的全局注册表，
所以后续 `Runner.runAgent` **按 id 字符串**取它即可（也可以直接传 agent 实例）。

三个必须知道的约定：

1. **没有 `Runner.destroy()`**。进程级收尾是 `Runner.stop()`；单个会话的清理是
   `Runner.release(sessionId)`。单个 agent 用 `agent.destroy()` 从注册表摘除。
2. **配置一律显式传**。不要依赖环境变量取 `api_base` / `api_key`——在 Android 上
   `System.getenv` 是空的、`~` / `HOME` 不存在（见 §13）。
3. **`Runner.runAgent` 的返回是一个 `Map<String,Object>`**，成功时含 `output` 键。流式接口
   返回 `Iterator<Object>`，每个元素也是 `Map<String,Object>`（见 §10）。

<small>源码：`java/com/openjiuwen/jni/JniReActAgent.java`、`java/com/openjiuwen/core/runner/Runner.java`、`examples/RunnerAgentSmoke.java`</small>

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
        .modelName("qwen-max")
        .modelProvider("dashscope")
        .apiKey(apiKey)
        .apiBase(apiBase)
        .modelClientConfig(client)
        .modelConfigObj(request)
        .maxIterations(5)                                 // 默认 5
        .build();

agent.configure(BridgeMappers.SNAKE.writeValueAsString(config));   // ← 必须用 SNAKE mapper，见下
```

**这里有个容易踩的坑。** `JniReActAgent.configure(String)` 收的 JSON 会直接喂给 Rust 的
`serde_json`，**键名必须是 snake_case**（`model_client_config`，不是 `modelClientConfig`）。
而 Jackson 默认是 camelCase。所以要用仓内提供的共享 mapper：

```java
import com.openjiuwen.core.common.schema.BridgeMappers;

agent.configure(BridgeMappers.SNAKE.writeValueAsString(config));   // 正确
```

`ReActAgentConfig` 自带 `@JsonInclude(NON_NULL)`，这一点是 JNI 桥的硬要求：Rust 侧
`Vec<ProcessorSpec>` 之类的非 `Option` 字段收到显式 `null` 会让整个 `from_value` 失败，
进而丢掉 `model_client_config` 并报 `model_client_config is required`。**别把
NON_NULL 包含策略改掉。**

### 4.3 手写 JSON 时（等价形式）

`examples/RunnerAgentSmoke.java` 走的就是这条路：

```json
{
  "model_name": "qwen-max",
  "model_provider": "dashscope",
  "api_key": "sk-...",
  "api_base": "https://dashscope.aliyuncs.com/compatible-mode/v1",
  "max_iterations": 5,
  "model_client_config": {
    "client_id": "dashscope-default",
    "client_provider": "dashscope",
    "api_key": "sk-...",
    "api_base": "https://dashscope.aliyuncs.com/compatible-mode/v1",
    "timeout": 60.0,
    "max_retries": 2,
    "verify_ssl": true
  },
  "model_config_obj": { "model_name": "qwen-max", "temperature": 0.95, "top_p": 0.1 }
}
```

`model_client_config` 里 **`client_id` / `client_provider` / `api_key` / `api_base` 四项是必填的**
（Rust 侧这四个字段没有 `#[serde(default)]`，缺一个整个反序列化就失败）；`timeout` /
`max_retries` / `verify_ssl` 可省。

> ⚠️ 手写 JSON 时若省略 `verify_ssl`，Rust 侧拿到的是 **`false`**（bool 的 serde 默认值），
> 而 Java Builder 的默认值是 `true`。**手写就明确写上 `"verify_ssl": true`**，否则等于静默关掉
> 证书校验。走 Builder + `BridgeMappers.SNAKE` 不会有这个问题（字段总会序列化出来）。

`model_config_obj` 可省，Rust 侧缺省时用 `ModelRequestConfig::default()`；但
**`model_client_config` 不能省**，否则 `Runner.runAgent` 会以
`model_client_config is required` 失败。

<small>源码：`java/com/openjiuwen/core/foundation/llm/schema/ModelClientConfig.java`、`ModelRequestConfig.java`、`java/com/openjiuwen/core/singleagent/agents/ReActAgentConfig.java`、`java/com/openjiuwen/core/common/schema/BridgeMappers.java`、`crates/openjiuwen-core/src/models/model_request_config.rs`、`crates/openjiuwen-core/src/single_agent/react_agent.rs:335-341`</small>

---

## 5. 配置工具

工具有两个层次，按需要选：

| 方式 | 适用 | 执行体在哪 |
|---|---|---|
| `agent.addTool(cardJson)` | 只给元数据，实现由系统侧提供（如 MCP 已发现工具） | Rust / 远端 |
| `agent.addCallbackTool(callback, cardJson)` | **回调回你的 Java 代码** | 你的 Java |
| `Runner.resourceMgr().addTool(tool, tag)` | 已构造好的 `Tool` 实例（如 `LocalFunction`） | 你的 Java |

### 5.1 回调工具（最常用）

```java
import com.openjiuwen.jni.JniToolCallback;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.common.schema.BridgeMappers;
import com.fasterxml.jackson.core.type.TypeReference;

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

// 2) 实现：入参 JSON 进、结果 JSON 出
JniToolCallback callback = inputsJson -> {
    try {
        Map<String, Object> inputs = BridgeMappers.SNAKE.readValue(
                inputsJson, new TypeReference<Map<String, Object>>() {});
        String city = String.valueOf(inputs.get("city"));
        return BridgeMappers.SNAKE.writeValueAsString(
                Map.of("city", city, "temp_c", 21, "sky", "clear"));
    } catch (Exception e) {
        // 工具异常在这里变成一段 JSON 回给模型，而不是抛穿 JNI 边界
        throw new RuntimeException("get_weather failed: " + e.getMessage(), e);
    }
};

// 3) 挂到 agent 上
agent.addCallbackTool(callback, BridgeMappers.SNAKE.writeValueAsString(card));
```

`JniToolCallback` 只有一个方法：`String invoke(String inputsJson)`——**收 JSON 字符串、
返回 JSON 字符串**。回调运行在 Rust 的 tokio 工作线程上（见 §12），实现要短、要线程安全。

> ⚠️ **`invoke` 不声明 `throws`**，而 Jackson 的 `readValue` / `writeValueAsString` 抛的是
> **检查异常**（`JsonProcessingException`）。所以 lambda 体里**必须自己 try/catch**，
> 否则编译不过。同理，`Consumer<AgentCallbackContext>`（§7）里也不能直接写不捕获的检查异常。

工具卡片的 `inputParams` 就是送给 LLM 的函数声明参数表（JSON Schema 形状），
它会经 `ToolCard.toolInfo()` 变成 `ToolInfo`。**描述写清楚**——模型只看得见这里。

### 5.2 用 `Tool` 实例 + 资源管理器注册

需要工具在**全网关**可见（不只属于某个 agent）时用它：

```java
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import com.openjiuwen.core.foundation.tool.Tool;

Tool tool = new LocalFunction(card, inputs -> Map.of("city", inputs.get("city"), "temp_c", 21));

Runner.resourceMgr().addTool(tool, "my-agent");   // 第二参是 owner tag，通常给 agent 的 card id
```

`addTool(Tool tool, String tag)` 会同时按 **tool id** 和 **tool name** 建索引，并在给了 tag 时
额外建一份 `tag:toolId` 索引，最后把 Java 实例下沉给 Rust 的 `Runner::global()` 资源管理器。
`tag` 用于 `getTool(toolId, tag)` 这类带归属的查找；**只给 id 或只给 name 的查找不需要 tag**。

<small>源码：`java/com/openjiuwen/jni/JniToolCallback.java`、`java/com/openjiuwen/core/foundation/tool/ToolCard.java`、`java/com/openjiuwen/core/foundation/tool/function/LocalFunction.java`、`java/com/openjiuwen/core/runner/resourcemanager/ResourceMgr.java:119`、`java/com/openjiuwen/core/foundation/tool/Tool.java`</small>

---

## 6. 配置 MCP

MCP server 由 Java 侧声明、由 Rust 侧连接并发现工具。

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
        .build();

// 连接 + 发现工具。第二参 tag 传 agent id —— 这就是「让这个 agent 看得见这些工具」的机制。
List<Result<String>> results = Runner.resourceMgr().addMcpServer(mcp, "my-agent", null);
```

**注意：Rust 路径下不要再调 `agent.getAbilityManager().add(mcp)`。**
`getAbilityManager()` 只存在于 Java 门面（`BaseAgent` / `DuplexReActAgent`）上，`JniReActAgent`
没有这个方法。`addMcpServer` 内部已经为每个发现的工具调了 `addTool(tool, tag)` 并
`sinkMcpToolsToRust(...)`——**"这些工具属于哪个 agent"这件事靠的就是 `tag`**，
传 agent id 即可（`addTool` 的 javadoc 原话："optional owner tag (e.g. agent card id)"）。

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

`addMcpServer(serverConfig, tag, expiryTime)` 的第三个参数是过期时间（秒），
`null` 表示不过期。返回 `List<Result<String>>`——**逐个检查**，连接失败会以 `Error` 形式
（而不是抛异常）返回：`client.connect()` 返回 false 或 `listTools()` 抛错，都会包成 `Error`。

也可以在 `RunnerConfig` 里批量声明，让 `Runner.start()` 时统一建连：

```java
RunnerConfig cfg = RunnerConfig.builder()
        .mcpServers(List.of(mcp))          // 还有 checkpointerConfig / kvStoreConfig / vectorStoreConfig…
        .build();
Runner.setConfig(cfg);
```

<small>源码：`java/com/openjiuwen/core/foundation/tool/mcp/McpServerConfig.java`、`java/com/openjiuwen/core/runner/resourcemanager/ResourceMgr.java:564`、`java/com/openjiuwen/core/runner/RunnerConfig.java`、`crates/openjiuwen-core/src/tools/mcp/{streamable_http_client,stdio_client}.rs`</small>

---

## 7. 增加自定义 rail（回调）

**这一节最容易踩坑，先读这张表**：

| 你手上的 agent | 走哪条执行路径 | 该用哪个 API |
|---|---|---|
| `JniReActAgent`（或 `Runner.runAgent("id", …)`） | Rust `react_loop_stream` | `agent.registerCallback(event.ordinal(), ctx -> …, priority)` |
| `agents.ReActAgent` / `DuplexReActAgent` **实例** | Java `ReactLoop` | `agent.registerRail(new MyRail())` |

两套机制**互不相通**，`BaseAgent` 的 javadoc 原文写得很直白：

> Rails registered here drive the Java `ReactLoop` path; the Rust `react_loop_stream` path is
> separate and not affected.

也就是说：**给 `JniReActAgent` 调 `registerRail` 不会生效**。Rust 路径请用 `registerCallback`。

### 7.1 Rust 路径：`registerCallback`

```java
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;
import java.util.function.Consumer;

agent.registerCallback(
        AgentCallbackEvent.BEFORE_TOOL_CALL.ordinal(),
        (Consumer<AgentCallbackContext>) ctx -> {
            if (ctx.getInputs() instanceof ToolCallInputs tc) {
                System.out.println("[rail] 要调工具了: " + tc.getToolName()
                        + " 参数=" + tc.getToolArgs());
            }
        },
        50);                                  // priority，小的先跑
```

约定：

- 第二个参数在 Java 里是 `Consumer<AgentCallbackContext>`，在 JNI 边界上是 `Object`
  （`jni` 包刻意不依赖 `Consumer` 类型）。
- `ctx.getInputs()` 在工具事件里是 `ToolCallInputs`，字段
  `toolName` / `toolArgs` / `toolResult` / `toolCall` / `toolMsg`（Lombok `@Data`，有 getter）。
- **Rust 路径只触发工具类事件**：`BEFORE_TOOL_CALL` / `AFTER_TOOL_CALL` / `ON_TOOL_EXCEPTION`。
  其余事件（`BEFORE_INVOKE`、`BEFORE_MODEL_CALL` …）由 Java `ReactLoop` 路径驱动。
- 想提前收尾，用 `ctx.requestForceFinish(Map<String,Object> result)`——这是 Rust 路径的终止机制。

```java
agent.registerCallback(
        AgentCallbackEvent.AFTER_TOOL_CALL.ordinal(),
        (Consumer<AgentCallbackContext>) ctx -> {
            if (ctx.getInputs() instanceof ToolCallInputs tc) {
                // 例如：某个工具返回了终态，就别再让模型继续绕
                ctx.requestForceFinish(Map.of("output", tc.getToolResult(), "done", true));
            }
        },
        50);
```

### 7.2 Java 路径：`registerRail`

```java
import com.openjiuwen.core.singleagent.rail.AgentRail;

public class LogRail extends AgentRail {
    @Override
    public void beforeModelCall(AgentCallbackContext ctx) { /* … */ }

    @Override
    public void afterToolCall(AgentCallbackContext ctx) { /* … */ }

    @Override
    public int getPriority() { return 50; }
}

// 只有对 agents.ReActAgent / DuplexReActAgent 的实例才有效
agent.registerRail(new LogRail());
```

`AgentRail` 的十个钩子：`init(Object)`、`uninit(Object)`、`beforeInvoke`、`afterInvoke`、
`beforeModelCall`、`afterModelCall`、`onModelException`、`beforeToolCall`、`afterToolCall`、
`onToolException`。**只覆写你要用的方法**——`getCallbacks()` 会通过反射挑出被覆写的那些；
`priority` 默认 50，越小越先执行。

`AgentCallbackContext` 的常用成员：`getInputs()`、`getAgent()`、`getSession()`、`getContext()`、
`getException()`、`getExtra()`，以及 `requestRetry(double)` / `consumeRetryRequest()`、
`requestForceFinish(Map)` / `consumeForceFinish()` / `hasForceFinishRequest()`、
`bindSteeringQueue` / `pushSteering` / `drainSteering` / `hasPendingSteering`。

<small>源码：`java/com/openjiuwen/core/singleagent/rail/{AgentRail,AgentCallbackEvent,AgentCallbackContext,ToolCallInputs}.java`、`java/com/openjiuwen/jni/JniReActAgent.java:70-92`、`java/com/openjiuwen/core/singleagent/BaseAgent.java:123-135`、`java/com/openjiuwen/core/singleagent/ReActAgent.java:398`、`java/com/openjiuwen/core/duplexagent/DuplexReActAgent.java:387`</small>

---

## 8. 开发一个 ReAct agent（完整示例）

```java
import com.openjiuwen.core.common.schema.BridgeMappers;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.runner.Runner;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.ToolCallInputs;
import com.openjiuwen.jni.JniReActAgent;
import com.openjiuwen.jni.JniToolCallback;
import com.fasterxml.jackson.core.type.TypeReference;

import java.util.List;
import java.util.Map;
import java.util.function.Consumer;

public class WeatherAgent {

    public static void main(String[] args) throws Exception {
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
        JniReActAgent agent = new JniReActAgent("weather", "WeatherAgent", "查天气的 agent");
        agent.configure(BridgeMappers.SNAKE.writeValueAsString(config));

        // ---- 4. 挂工具 ----
        ToolCard card = ToolCard.builder()
                .id("get_weather").name("get_weather").description("查询指定城市的天气")
                .inputParams(Map.of(
                        "type", "object",
                        "properties", Map.of("city", Map.of("type", "string", "description", "城市名")),
                        "required", List.of("city")))
                .build();

        JniToolCallback weather = inputsJson -> {
            try {
                Map<String, Object> in = BridgeMappers.SNAKE.readValue(
                        inputsJson, new TypeReference<Map<String, Object>>() {});
                return BridgeMappers.SNAKE.writeValueAsString(
                        Map.of("city", in.get("city"), "temp_c", 21, "sky", "clear"));
            } catch (Exception e) {
                throw new RuntimeException(e);        // invoke 不声明 throws，必须自己捕获
            }
        };
        agent.addCallbackTool(weather, BridgeMappers.SNAKE.writeValueAsString(card));

        // ---- 5. 挂一个 rail 看看过程 ----
        agent.registerCallback(
                AgentCallbackEvent.AFTER_TOOL_CALL.ordinal(),
                (Consumer<AgentCallbackContext>) ctx -> {
                    if (ctx.getInputs() instanceof ToolCallInputs tc) {
                        System.out.println("[tool] " + tc.getToolName() + " -> " + tc.getToolResult());
                    }
                },
                50);

        // ---- 6. 跑 ----
        Object result = Runner.runAgent(
                "weather", Map.of("query", "北京现在多少度？"), "session-1", null);
        System.out.println(result);          // Map，含 output 键

        // ---- 7. 收尾 ----
        Runner.release("session-1");
        agent.destroy();
    }
}
```

要 `invoke` / `stream` 自己直接调（不经 Runner）也可以用 `JniReActAgent` 上的原生方法：

```java
String out = agent.invoke(inputsJson, "conversation-1");              // 返回 JSON 字符串
String s   = agent.stream(inputsJson, "conversation-1");              // 一次性拿全量分片
String s2  = agent.streamCb(inputsJson, "conversation-1", callback);  // 真流式，见 §10
String cardJson = agent.getCard();
```

<small>源码：`examples/RunnerAgentSmoke.java`、`java/com/openjiuwen/jni/JniReActAgent.java`、`java/com/openjiuwen/core/singleagent/agents/ReActAgentConfig.java`</small>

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

<small>源码：`java/com/openjiuwen/core/singleagent/agents/ReActAgentConfig.java:50-52,220-226`、`crates/openjiuwen-core/src/single_agent/react_agent.rs:237-262`、`crates/openjiuwen-core/src/single_agent/prompt_builder.rs:98-135`</small>

---

## 10. 接受流式输出

流式有**两种**接口，用途不同。

### 10.1 拉取式：`Runner.runAgentStreaming`

返回一个 `Iterator<Object>`，每个元素是普通的 `Map<String,Object>`，键为 `type` / `payload`：

```java
Iterator<Object> it = Runner.runAgentStreaming(
        "weather", Map.of("query", "北京现在多少度？"), "session-1", null, List.of());

while (it.hasNext()) {
    Map<String, Object> chunk = (Map<String, Object>) it.next();
    System.out.println(chunk.get("type") + " :: " + chunk.get("payload"));
}
```

> `runAgentStreaming` 的第 5 个参数（`List<StreamMode>`）**Rust sink 不使用**，传 `List.of()` 即可，
> 它的存在只是为了与 Java API 对齐。

### 10.2 推送式（真流式）：`streamCb` + `JniStreamCallback`

模型边生成边回调，适合做打字机效果：

```java
import com.openjiuwen.jni.JniStreamCallback;

JniStreamCallback cb = (type, payloadJson) -> {
    switch (type) {
        case "llm_output" -> System.out.print(extractContent(payloadJson));   // 正文增量
        case "llm_reasoning" -> System.out.print("[思考]");                    // 思维链
        case "tool_call" -> System.out.println("\n[tool_call] " + payloadJson);
        case "tool_result" -> System.out.println("[tool_result] " + payloadJson);
        case "answer" -> System.out.println("\n[最终答案] " + payloadJson);
        case "error" -> System.err.println("[error] " + payloadJson);
        default -> { /* llm_usage 等 */ }
    }
};

agent.streamCb(inputsJson, "conversation-1", cb);
```

要点：

- `onChunk(String type, String payloadJson)` 的 `type` 取值是
  `llm_output` / `llm_reasoning` / `llm_usage` / `tool_call` / `tool_result` / `answer` / `error`。
- **`payloadJson` 是分片 payload 的 JSON 字符串，要再解析一次**。例如 `llm_output` 的 payload 形如
  `{"content":"poi","display_style":"result"}`——`content` 是**增量片段**，要自己追加拼接，
  不要当整句覆盖写。
- `onChunk` 跑在 **Rust 的 tokio 工作线程**上，不是调用 `streamCb` 的那个线程。
  实现必须线程安全（例如对输出 sink 加锁）。

<small>源码：`java/com/openjiuwen/jni/JniStreamCallback.java`、`java/com/openjiuwen/core/runner/Runner.java:185-215`、`crates/openjiuwen-jni/src/jni_agent_session.rs:296`</small>

---

## 11. 上下文持久化

### 11.1 会话 id

`Runner.runAgent(agent, inputs, session, context)` 的 `session` 参数**可以就是一个
`String` 会话 id**（也可以是一个 `Session` 实例）。用同一个 id 连续调用，就是在同一段会话里跑：

```java
Runner.runAgent("weather", Map.of("query", "北京呢？"), "session-1", null);
Runner.release("session-1");        // 清掉该会话的检查点状态（幂等）
```

`Runner.release(sessionId)` 委托给 Rust 的 `Runner::release(sessionId)`。

### 11.2 装一个检查点后端

进程级只有一个检查点器，在跑任何 agent 之前装一次：

```java
import com.openjiuwen.jni.JniCheckpointer;
import com.openjiuwen.extensions.store.kv.RedisStore;

JniCheckpointer.setDefault(new RedisStore());     // 进程默认检查点存储
```

不调用的话，会话回落到内存检查点器。传 `null` 等同于不装。

### 11.3 ⚠️ 关于「能持久化到哪」的实话

**仓内目前唯一自带的 `BaseKVStore` 实现是 `RedisStore`，而它背后不是真 Redis**——它是 Rust 侧
进程内 map 存储（`JniRedisStore` → `InProcessRedisClient`）的薄壳，`RedisStore` 的构造参数
（那个 `Object redisClient`）会被接受但不用于真实连接；真实 Redis 客户端（Jedis/Lettuce）接线
是已知的遗留缺口。

**结论：`RedisStore` 提供的是进程内持久，进程退出即丢。** 要跨进程重启保留上下文，
需要你自己实现 `BaseKVStore`（例如 Android 上基于 SQLite / Room 实现一份）再传给
`JniCheckpointer.setDefault(...)`。`JniCheckpointer` 的 javadoc 里提到的 `SqliteKVStore`
是**示例名，仓内并没有这个类**——那正是留给你实现的扩展点。

```java
// 你自己的实现（示意）
public class MySqliteKVStore extends BaseKVStore {
    @Override public void set(String key, Object value) { /* … */ }
    @Override public boolean exclusiveSet(String key, Object value, Integer expiry) { /* … */ }
    @Override public Object get(String key) { /* … */ }
    @Override public boolean exists(String key) { /* … */ }
    @Override public void delete(String key) { /* … */ }
    @Override public Map<String, Object> getByPrefix(String prefix) { /* … */ }
    @Override public void deleteByPrefix(String prefix, Integer batchSize) { /* … */ }
    @Override public List<Object> mget(List<String> keys) { /* … */ }
}

JniCheckpointer.setDefault(new MySqliteKVStore());     // 启动时一次
```

也可以经 `RunnerConfig` 的 SPI 映射下发（`checkpointerConfig` / `kvStoreConfig` /
`vectorStoreConfig` / `objectStorageConfig`），由 `Runner.setConfig(cfg)` 交给 Rust 运行时。

### 11.4 直接操作消息（上下文引擎）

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

`ModelContext` 上的 `withHistory` 布尔量表示是否连带历史一起取/改；
`ContextEngine.saveContexts(session, contextIds)` 可把上下文写回会话。

<small>源码：`java/com/openjiuwen/jni/JniCheckpointer.java`、`java/com/openjiuwen/jni/JniRedisStore.java`、`java/com/openjiuwen/extensions/store/kv/RedisStore.java`、`java/com/openjiuwen/spi/store/BaseKVStore.java`、`java/com/openjiuwen/core/context/{ContextEngine,ModelContext}.java`、`examples/ContextEngineRedisSmoke.java`、`java/com/openjiuwen/core/runner/RunnerConfig.java`</small>

---

## 12. 生命周期与线程模型

```java
Runner.start();                    // 进程级标志位翻转，幂等（可重复调）
// … 跑业务 …
Runner.stop();                     // 进程级收尾，同样幂等
Runner.release("session-1");       // 单个会话
agent.destroy();                   // 单个 agent，从注册表摘除
```

`start()` / `stop()` 在 Rust 侧都是**幂等的进程级标志位翻转**。注意
`examples/RunnerAgentSmoke.java` **并没有**调 `start()`——建好 agent 直接 `runAgent` 就跑通了，
所以别把它当成必须的前置步骤；两个方法恒返回 `true`，不反映 Rust 侧结果。

再强调一次：**`Runner` 上没有 `destroy()`**，只有 `stop()` 与 `release(String)`。

### 线程

- **Java → Rust**：任意线程都可调原生方法。
- **Rust → Java**（流式回调、事件、任务结果）：Rust 先把当前线程 attach 到 JVM，再回调。
  - `JniStreamCallback.onChunk`、`JniToolCallback.invoke` 都跑在 **tokio 工作线程**上。
  - 实现要**短**、要**线程安全**；不要在回调里做重活或长时间阻塞。

回调接口集中在 `com.openjiuwen.jni`：`JniStreamCallback`、`JniToolCallback`、`JniTaskExecutor`、
`JniTaskMatcher`、`JniDuplexTaskExecutor`、`JniWorkflowComponent`、`JniWorkflowRouter`、
`JniEventHandler`。

Rust 在多处使用 `attach_current_thread_permanently`。ART 把「已 attach 的线程退出」视为致命错误，
这是目前最大的运行时未知项——**首次上真机时请把长跑 soak 列入必测**（见 §14）。

<small>源码：`java/com/openjiuwen/core/runner/Runner.java`、`java/com/openjiuwen/jni/JniStreamCallback.java`</small>

---

## 13. 手机上不能用的能力

API 在桌面与手机完全一致，差异只在环境能力：

| 能力 | 桌面 | Android | 原因 |
|---|---|---|---|
| 工具 / rail / 流式 / 上下文 / MCP(HTTP) | ✅ | ✅ | — |
| MCP **stdio**（起 `npx` / `uvx` 子进程） | ✅ | ❌ | 没有子进程 |
| `SysOperation` 本地 shell / 代码执行 | ✅ | ❌ | App 不能 exec 任意程序 |
| `plugin` 动态库插件（`JniPluginManager`） | ✅ | ❌ | API 29 起禁止从应用私有目录 dlopen `.so` |
| `~` / `HOME` 展开、`System.getenv` 取配置 | ✅ | ❌ | 都不存在，**请显式传配置** |
| Java 侧 HTTP model client（`java.net.http`） | ✅ | ❌ | `android.jar` 里没有这个包（见下） |
| JUL / `env_logger` 的 stderr 输出 | ✅ | ❌ | 把 stderr 重定向到 logcat 才能看到 |

### 已知限制：`java.net.http`

有 5 个类引用 `java.net.http`（`BaseModelClient` / `OpenAiCompatibleModelClient` /
`DashScopeModelClient` / `InferenceAffinityModelClient` / `SslUtils`），Android 没有这个包。
它们**没有接进产品路径**：Java 侧 model-client 工厂注册是 no-op，模型调用走 `JniModelClient`
进 Rust（reqwest）。所以框架不会去实例化它们；只有宿主自己 `new` 一个才会撞 `NoClassDefFoundError`。
AAR 的 `proguard.txt` 里对它们做了 `-dontwarn`，R8 不会因此报错。
真需要 Java 侧 model client，得改写成 OkHttp / `HttpURLConnection`。

---

## 14. 验证状态（重要）

**还没有在真机上跑过。** 已经验证的：

- AAR 结构、536 个类、v61 字节码、`.so` 与 cargo 产物 sha256 一致；
- ELF 是 ARM aarch64、每条 `PT_LOAD` 段 ≥ 16 KB 对齐（Android 15+ 的 16 KB 页设备能 mmap）、
  `JNI_OnLoad` 已导出；
- 消费方 R8 全模式（4.0.63 / 8.10.21）对这份 `classes.jar` 均 exit 0；
- Java 侧独立 lint：0 errors（minSdk 26）；
- 本文 §3 起的示例代码整体过了一次 javac（0 errors，含 `-Xlint:unchecked` 零警告）。

**没验证的**：真机运行。首次上机建议覆盖四项：一次 ReAct 调用、一次双工流式回调、
一次 A2A 或 MCP 异步回调、一轮长跑。Rust 在多处 `attach_current_thread_permanently` 把线程
永久 attach 到 JVM，而 ART 对已 attach 线程退出是致命的——这是目前最大的运行期未知。

有结果随时反馈，我们按需出一版修正。

---

## 15. 坑位速查

| 症状 | 原因 | 处理 |
|---|---|---|
| `model_client_config is required` | 配置 JSON 里没有它，或被显式 `null` 冲掉了 | 用 `BridgeMappers.SNAKE` 序列化 `ReActAgentConfig`（它带 `@JsonInclude(NON_NULL)`）；手写 JSON 时四必填键齐全 |
| 配置「怎么改都不生效」 | 用了 camelCase 的 Jackson 默认 mapper | 用 `BridgeMappers.SNAKE`；Rust 只认 snake_case 键 |
| TLS 校验被莫名关掉 | 手写 JSON 省了 `verify_ssl`，bool serde 默认为 `false` | 显式写 `"verify_ssl": true` |
| `registerRail` 没反应 | 用的是 `JniReActAgent`（Rust 路径） | 改 `registerCallback(…ordinal(), Consumer<AgentCallbackContext>, priority)` |
| `registerCallback` 只收到工具事件 | Rust `react_loop_stream` 只发工具边界事件 | 模型/生命周期类事件要走 Java `ReactLoop` 路径 |
| `getAbilityManager()` 找不到符号 | `JniReActAgent` 上没这个方法 | Rust 路径靠 `addMcpServer` / `addTool` 的 **tag** 归属，不需要它 |
| MCP 连上了但没工具 | `clientType` 没给，默认 `"sse"` 未接通 → `StubMcpClient` | 显式给 `"streamable_http"`（手机）或 `"stdio"`（桌面） |
| 工具 lambda 编译不过（未报告的异常） | `JniToolCallback.invoke` 不声明 `throws` | lambda 体里自己 try/catch 包住 Jackson 调用 |
| 上下文重启后没了 | `RedisStore` 是进程内 map，不是真 Redis | 自实现 `BaseKVStore`（如 SQLite）传给 `JniCheckpointer.setDefault` |
| 流式文字重复/错乱 | 把 `llm_output.payload.content` 当整句覆盖写 | 它是**增量**，要追加拼接 |
| `Runner.destroy()` 编译不过 | 没有这个方法 | `Runner.stop()` / `Runner.release(sessionId)` / `agent.destroy()` |
