# openjiuwen 长期记忆能力移植手册

> 本文档自包含：执行者不需要访问源 demo（`Jiuwen-BBP/mock_services/memory_demo`）即可完成移植。
> 所有代码模板均已展开，直接复制后替换 `TODO(...)` 占位符即可。

## 0. 给执行 Agent 的硬性指令

1. **不要修改 jiuwen-core 仓库的任何代码**。本任务只做两件事：在 jiuwen-core 侧构建产物（第 3 节）、在目标工程侧接入（第 4、5 节）。
2. 严格按节顺序执行：第 2 节判断 → 第 3 节构建产物 → 第 4 节接入 → 第 5 节平台差异 → 第 6 节验证。
3. 每一步的"确认"条件满足后才进入下一步。
4. API 签名与本手册不符（可能 AAR/jar 版本过旧）、或判断不了目标工程类型时，**停下来询问用户**，不要猜。
5. 密钥（api_key）只放 local.properties / 环境变量 / 配置文件，不写死在代码里，不打印到日志，不提交 git。

## 1. 能力是什么（原理速览，了解即可）

被移植的能力是**长期记忆**：用户对话中的个人事实（姓名、偏好、居住地等）被 LLM 异步抽取后存入 SQLite，后续对话自动召回并注入模型上下文。跨进程、跨 Agent 重建后记忆仍可恢复。

调用链分四层：

```
应用层组装三个对象 → Java API 层（AAR/jar 内）→ JNI 边界（Rust）→ core 引擎（Rust）
```

三个核心对象（Java API，包名 `com.openjiuwen.core.*`）：

| 对象 | 作用 |
|---|---|
| `com.openjiuwen.core.memory.LongTermMemory` | 独立记忆引擎：SQLite 持久化 + LLM 抽取 + 可选向量索引。可独立查询 |
| `com.openjiuwen.core.singleagent.rail.ReActAgentMemoryRail` | 把引擎挂进 Agent 执行流程的"轨道" |
| `com.openjiuwen.core.singleagent.ReActAgent` | 通用执行器。**没有任何记忆专属方法**，只认 `registerRail` / `unregisterRail` / `waitForRails` |

一次 `agent.invoke()` 内部，Rail 自动挂三个钩子：

1. **BeforeInvoke**：按 `(user_id, scope_id)` 检索记忆（变量 + 可选向量）
2. **BeforeModelCall**：把记忆以 system 消息注入模型上下文
3. **InvokeCompleted**：**异步**启动 LLM 抽取写入 → 所以 invoke 返回后必须调 `agent.waitForRails()` 等待落库

关键行为联动：
- **未配置 embedding** → Rail 自动降级为"纯变量模式"（只抽取/召回 `mem_variables` 声明的变量，不发 embedding 请求）
- **隔离模型**：`(user_id, scope_id)` 二元组隔离记忆；`conversation_id` 只隔离聊天上下文、不隔离记忆

## 2. 第一步：判断目标工程形态

| 检查项 | Android 应用 | Java 服务端 |
|---|---|---|
| 构建文件 | 模块下 `build.gradle(.kts)`，plugins 含 `com.android.application` | 根目录 `pom.xml`（Maven）或 Spring Boot |
| 特征文件 | `app/src/main/AndroidManifest.xml` | `@SpringBootApplication` / main 方法 |
| 运行位置 | 安装到手机/模拟器 | PC/服务器 JVM 进程 |

判定后走对应路径：**路径 A（Android）** 或 **路径 B（Java 服务端）**。两条路径的接入 Java 代码完全相同，差别只在产物载体（第 3 节）和平台差异（第 5 节）。

## 3. 第二步：构建产物（在 jiuwen-core 仓库侧）

### 路径 A：Android → 构建 AAR

前置：NDK、`rustup target add aarch64-linux-android`、JDK 17、Maven。在 jiuwen-core 仓库根（Git Bash）执行：

```bash
sh crates/bindings/jni/scripts/android/assemble-aar.sh
```

确认：输出 `crates/bindings/jni/target/android-dist/agent-core-rust-<version>.aar`（含 classes.jar + `jni/arm64-v8a/libjiuwenrust_jni.so`），且命令末尾的 `unzip -l` 列表里有 `classes.jar`。把 AAR 拷到目标工程 `app/libs/`。

### 路径 B：Java 服务端 → 装 Maven jar

在 jiuwen-core 仓库根执行：

```bash
./build.sh --install
```

确认：`~/.m2` 出现 `com/openjiuwen/agent-core-rust/<version>/`。目标工程 pom 添加：

```xml
<dependency>
    <groupId>com.openjiuwen</groupId>
    <artifactId>agent-core-rust</artifactId>
    <version><!-- TODO: 与上一步 ~/.m2 中实际版本一致 --></version>
</dependency>
```

### 通用警告

- **版本必须匹配**：旧构建的 AAR/jar（如 0.1.12 之前的构建产物）可能缺少 Rail API（`registerRail`/`JniReActAgentMemoryRail`）。如果第 4 节代码编译报"找不到符号"，先怀疑产物过旧，重新构建。
- 目标电脑上 jiuwen-core 的路径以那台电脑为准；确认用的是**最新代码**的 checkout。

## 4. 第三步：接入代码（最小移植集）

### 4.1 依赖声明

**路径 A（Android）**——目标模块 `build.gradle.kts`：

```kotlin
android {
    defaultConfig {
        minSdk = 26
        ndk { abiFilters += "arm64-v8a" }
    }
    packaging { jniLibs { useLegacyPackaging = false } }
}

dependencies {
    implementation(files("libs/agent-core-rust-<version>.aar")) // TODO: 实际文件名
    // 本地 AAR 无 POM，运行时依赖必须手工补：
    implementation("com.google.code.gson:gson:2.11.0")
    implementation("com.fasterxml.jackson.core:jackson-databind:2.17.0")
    implementation("io.projectreactor:reactor-core:3.6.2")
    implementation("org.slf4j:slf4j-api:2.0.9")
    implementation("org.slf4j:slf4j-simple:2.0.9")
}
```

**路径 B（Maven）**：见第 3 节路径 B 的依赖块即可（传递依赖由 POM 解决，无需手工补）。

### 4.2 记忆装配类（核心模板，两种路径通用）

在目标工程新建一个类（名字随意，下称 `MemoryAgentService`），整体复制以下内容，替换全部 `TODO(...)`：

```java
import com.openjiuwen.core.common.schema.BridgeMappers;
import com.openjiuwen.core.foundation.llm.schema.ModelClientConfig;
import com.openjiuwen.core.foundation.llm.schema.ModelRequestConfig;
import com.openjiuwen.core.memory.LongTermMemory;
import com.openjiuwen.core.singleagent.ReActAgent;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.rail.ReActAgentMemoryRail;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.List;
import java.util.Map;
import java.util.UUID;

public final class MemoryAgentService implements AutoCloseable {
    private final ReActAgent agent;
    private final LongTermMemory memory;
    private final ReActAgentMemoryRail memoryRail;
    private boolean railRegistered;
    private boolean destroyed;

    /** 一次装配：Agent + 记忆引擎 + 记忆轨道。 */
    public MemoryAgentService(
            String apiBase, String apiKey, String provider, String modelName,
            String sqlitePath, boolean vectorMemory,
            String embeddingApiBase, String embeddingApiKey,
            String embeddingModelName, int embeddingDimension) {
        // ① 模型客户端配置（snake_case 键名必须一致）
        ModelClientConfig client = BridgeMappers.SNAKE.convertValue(Map.of(
                "client_id", UUID.randomUUID().toString(),
                "client_provider", provider,        // TODO: 通常 "openai"
                "api_key", apiKey,                 // TODO: 密钥从配置注入，勿写死
                "api_base", apiBase,               // TODO: 如 https://api.deepseek.com/v1
                "verify_ssl", true), ModelClientConfig.class);
        // ② 模型请求配置（该模型同时用于对话与记忆抽取）
        ModelRequestConfig request = ModelRequestConfig.builder()
                .modelName(modelName)             // TODO: 如 deepseek-chat
                .temperature(0.0)
                .maxTokens(1024)
                .build();

        agent = new ReActAgent(AgentCard.builder()
                .id(UUID.randomUUID().toString())
                .name("Memory Agent").description("long-term memory").build());
        agent.configure(ReActAgentConfig.builder()
                .modelName(request.getModelName())
                .modelClientConfig(client)
                .modelConfigObj(request)
                .maxIterations(8)
                .promptTemplate(List.of(Map.of(
                        "role", "system",
                        // TODO: 按目标 demo 的业务改写；"相关记忆由 MemoryRail 注入"这句保留
                        "content", "你是具有长期记忆的中文助手。个人事实优先使用相关的真实用户记忆，"
                                + "缺失时说明暂无记忆，不要猜测。相关记忆由已注册的 MemoryRail 按需注入。")))
                .build());

        try {
            // ③ 记忆引擎：SQLite 路径 + 抽取模型 + 可选 embedding
            LongTermMemory.Builder builder = LongTermMemory.builder()
                    .sqlitePath(sqlitePath)       // TODO: 可写目录下的 .sqlite 文件
                    .model(client, request);
            if (vectorMemory) {
                builder.embedding(embeddingModelName, embeddingApiBase, embeddingApiKey,
                        embeddingDimension);      // 维度必须与 embedding 服务实际返回一致
            }
            memory = builder.build();

            // ④ 记忆轨道：scope + 行为开关 + 变量声明
            String scopeId = "TODO-default-scope"; // TODO: 业务隔离维度（如租户/应用 ID）
            Map<String, Object> memoryOptions = Map.of(
                    // 五个 enable_*：向量类记忆总开关。未配 embedding 时自动失效，配了就传 true
                    "enable_long_term_mem", vectorMemory,
                    "enable_user_profile", vectorMemory,
                    "enable_semantic_memory", vectorMemory,
                    "enable_episodic_memory", vectorMemory,
                    "enable_summary_memory", vectorMemory,
                    // mem_variables：无论是否有 embedding 都生效；按业务增删
                    "mem_variables", List.of(
                            Map.of("name", "姓名", "description", "用户姓名",
                                    "param_type", "string", "required", false),
                            Map.of("name", "饮品", "description", "用户喜欢喝的饮品",
                                    "param_type", "string", "required", false)));
            memoryRail = new ReActAgentMemoryRail(memory, scopeId, memoryOptions);
            registerRail();                       // 自动召回/写入从此开启
        } catch (RuntimeException failure) {
            try { agent.destroy(); } finally { if (memory != null) memory.close(); }
            throw failure;
        }
    }

    /** 对话。inputs 里 user_id 必传（缺失则跳过记忆召回）；conversation_id 隔离聊天上下文。 */
    public synchronized Map<String, Object> chat(String query, String userId, String conversationId) {
        requireOpen();
        @SuppressWarnings("unchecked")
        Map<String, Object> result = (Map<String, Object>) agent.invoke(
                Map.of("query", query,
                       "user_id", userId,
                       "conversation_id", conversationId), null);
        return result;                            // 取 result.get("output") 为回答文本
    }

    /** invoke 返回后记忆写入还在后台进行。查询/退出/销毁前必须调用。 */
    public synchronized void waitForMemory() {
        requireOpen();
        agent.waitForRails();
    }

    /** 独立查询，不走 Agent。query 传空串 = 只查变量。 */
    public synchronized Map<String, Object> searchMemory(String query, String userId, String scopeId, int limit) {
        requireOpen();
        return memory.searchMemory(query == null ? "" : query, userId, scopeId, limit);
        // 返回结构：{ memories: [...], variables: {姓名:..., ...}, total: n }
    }

    /** 停止自动记忆（数据保留），可重新 registerRail 恢复。 */
    public synchronized void registerRail() {
        requireOpen();
        if (!railRegistered) { agent.registerRail(memoryRail); railRegistered = true; }
    }

    public synchronized void unregisterRail() {
        requireOpen();
        if (railRegistered) { agent.unregisterRail(memoryRail); railRegistered = false; }
    }

    @Override public synchronized void close() { destroy(); }

    public synchronized void destroy() {
        if (destroyed) return;
        try { waitForMemory(); }
        finally {
            destroyed = true;
            try { agent.destroy(); } finally { memory.close(); railRegistered = false; }
        }
    }

    private void requireOpen() {
        if (destroyed) throw new IllegalStateException("MemoryAgentService 已销毁");
    }
}
```

### 4.3 调用时序（必须遵守）

```java
// 1. 装配（每用户/每会话一个实例，或全局单例 + 多 user_id 复用）
MemoryAgentService svc = new MemoryAgentService(/* TODO */);
// 2. 对话
Map<String, Object> answer = svc.chat("请记住：我叫小明，我喜欢喝茉莉花茶。", userId, conversationId);
// 3. 等待记忆落库（chat 返回≠写完）
svc.waitForMemory();
// 4. 独立查询验证
Map<String, Object> hits = svc.searchMemory("", userId, scopeId, 10);
// hits.get("variables") 应含 姓名=小明、饮品=茉莉花茶
// 5. 销毁前
svc.destroy();
```

## 5. 第四步：平台差异处理

### 5.1 路径 A（Android）专属

1. **线程**：`new MemoryAgentService(...)`、`chat`、`searchMemory` 内部有 JNI block_on 和网络请求，**必须放 worker 线程**（如 `Executors.newSingleThreadExecutor()`），主线程调用会 ANR。
2. **CA 证书**（必须，否则 HTTPS 请求失败）：在 `Application.onCreate()` 里、任何 AAR 类加载之前执行：

```java
// Application.onCreate() 最前面：
try { android.system.Os.setenv("RUST_LOG", "off", true); } catch (Exception ignored) {}
System.setProperty("org.slf4j.simpleLogger.defaultLogLevel", "warn");

// 导出 Android 系统信任库为 PEM bundle，供 Rust reqwest 验证 HTTPS 证书链：
try {
    java.io.File dir = new java.io.File(getFilesDir(), "certs");
    if (!dir.isDirectory() && !dir.mkdirs()) throw new IllegalStateException("mkdir failed");
    java.io.File bundle = new java.io.File(dir, "android-system-roots.pem");
    java.security.KeyStore store = java.security.KeyStore.getInstance("AndroidCAStore");
    store.load(null);
    try (java.io.FileOutputStream out = new java.io.FileOutputStream(bundle)) {
        java.util.Enumeration<String> aliases = store.aliases();
        while (aliases.hasMoreElements()) {
            String alias = aliases.nextElement();
            if (!alias.startsWith("system:")) continue;
            java.security.cert.Certificate cert = store.getCertificate(alias);
            if (cert == null) continue;
            String pem = "-----BEGIN CERTIFICATE-----\n"
                    + android.util.Base64.encodeToString(cert.getEncoded(), android.util.Base64.NO_WRAP)
                    + "\n-----END CERTIFICATE-----\n";
            out.write(pem.getBytes(java.nio.charset.StandardCharsets.US_ASCII));
        }
    }
    android.system.Os.setenv("SAFE_CERT_DIR", dir.getCanonicalPath(), true);
} catch (Exception failure) {
    android.util.Log.w("MemoryDemo", "system CA bundle unavailable: " + failure);
}
```

3. **配置注入**：api_base/api_key 等放 git-ignore 的 `local.properties`，经 `buildConfigField` 注入 `BuildConfig`，不要写死代码。
4. SQLite 路径用 `context.getFilesDir() + "/long-term-memory.sqlite"`。

### 5.2 路径 B（Java 服务端）专属

1. **JDK**：桌面 jar 默认 Java 21 bytecode，服务端 JDK ≥ 21。
2. **不需要** CA 导出（JVM 进程用系统证书库）。
3. **并发**：本模板对单实例做了 synchronized；多请求并发时每请求生成新 `conversation_id`，`user_id` 从上游请求透传，Agent 实例按需池化。不要在持锁状态下嵌套调用同实例的同步方法。
4. SQLite 路径用服务可写的本地目录；多实例部署时每实例一份文件（引擎不做跨进程共享锁）。

## 6. 第五步：验证清单（按序执行，全部通过才算完成）

无 embedding 模式即可完成 1–4（只需要一个 OpenAI 兼容聊天模型）：

| # | 操作 | 预期结果 |
|---|---|---|
| 1 | `chat("请记住：我叫小明，我喜欢喝茉莉花茶。", "user-a", "conv-1")` → `waitForMemory()` | 正常返回回答，无异常 |
| 2 | `searchMemory("", "user-a", scope, 10)` | `variables` 含 `姓名=小明`、`饮品=茉莉花茶` |
| 3 | 换新 conversation_id：`chat("我叫什么名字？我喜欢喝什么？", "user-a", "conv-2")` | 回答包含小明/茉莉花茶（从记忆召回，非上下文） |
| 4 | `searchMemory("", "user-b", scope, 10)` | 变量为空、无泄漏（user 隔离生效） |
| 5 | `destroy()` 后用**同一 SQLite 路径**重新装配，再问"我叫什么名字？" | 记忆恢复（持久化生效） |
| 6 | （配了 embedding 才做）发自由文本事实→新会话语义提问 | 语义召回命中（向量路径生效） |
| 7 | （Android 才做）force-stop 进程再启动，问"我叫什么名字？" | 跨进程恢复 |

## 7. 常见坑（执行前通读一遍）

| 坑 | 后果 / 规避 |
|---|---|
| invoke 后不调 `waitForRails()` | 查询/退出时写入未完成 → 看到"记忆丢失"假象。**每次 chat 后、每次销毁前必调** |
| inputs 里漏传 `user_id` | 记忆召回直接跳过（静默）。必传 |
| embedding `dimension` 与服务实际维度不一致 | 向量写入/检索失败。维度必须与 embedding 服务返回值一致（如 text-embedding-v4 = 1024） |
| 产物过旧（AAR/jar 与 jiuwen-core 当前代码不匹配） | 编译报"找不到符号"（registerRail / ReActAgentMemoryRail / LongTermMemory）。重建产物 |
| Android 主线程装配/调用 | ANR。全走 worker 线程 |
| Android 忘做 CA 导出 | HTTPS 报证书错误。见 5.1-2 |
| `memoryOptions` 键名拼错 | 配置被忽略。键名必须精确：`enable_long_term_mem`、`mem_variables` 等（snake_case） |
| `unregisterRail` 后期望查询也停 | 查询是 `memory.searchMemory()` 独立进行的，注销 Rail 只停自动召回/写入，**数据保留、查询仍可用** |
| 把密钥写进代码/日志/提交 | 泄漏。只放 local.properties / 配置文件 |

## 8. 关键源码索引（仅在需要深入原理时查阅）

| 内容 | 位置（jiuwen-core 仓库内，除非注明） |
|---|---|
| 源 demo（完整可运行参考） | Jiuwen-BBP 仓库 `mock_services/memory_demo/app/src/main/java/.../android/{DemoAgent,DemoConfig,MainActivity}.java` |
| Java API：LongTermMemory builder | `crates/bindings/jni/java/com/openjiuwen/core/memory/LongTermMemory.java` |
| Java API：Rail attach/detach | `crates/bindings/jni/java/com/openjiuwen/core/singleagent/rail/ReActAgentMemoryRail.java` |
| Java API：ReActAgent registerRail/waitForRails | `crates/bindings/jni/java/com/openjiuwen/core/singleagent/ReActAgent.java` |
| JNI：记忆句柄注册表 | `crates/bindings/jni/src/long_term_memory.rs` |
| JNI：Rail 装配 | `crates/bindings/jni/src/react_memory_rail.rs` |
| JNI：查询/构建 | `crates/bindings/jni/src/agent_memory.rs` |
| Rust：Rail 三钩子实现 | `crates/core/src/single_agent/rail/react_agent_memory_rail.rs` |
| Rust：记忆引擎本体 | `crates/core/src/memory/long_term/mod.rs` |
| Rust：AgentMemoryConfig 结构 | `crates/core/src/memory/long_term_memory_contract.rs`（约 175 行） |
| AAR 构建脚本 | `crates/bindings/jni/scripts/android/assemble-aar.sh` |
