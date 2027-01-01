# 双工会话接口（AgentCommonSDK 与 Android）

[Java/JNI 双工模块](../duplexagent.README.md) · [Rust 会话契约](../../core/duplexagent/duplexagent.md) · [English](../../../../../en/2.开发指南/API文档/jni/duplexagent/session_engine.md)

桌面 JAR、`l2`、`full` 和 [设备档](../cokpit_device/cokpit_device_api.md) 共用本地文本和语音会话接口。SDK 自定义模型端口、MCP 和 A2A 适配器由桌面 JAR、`l2` 和 `full` 提供。Rust 管理会话代际、轮次调度、执行权限和消息提交。

## 接口范围

包名以 `com.openjiuwen.core` 开头。表中 `api.session`、`sessionloop` 和 `sessionadapter` 均位于 `duplexagent` 下。

| SDK 调用方 | Java 入口 | 行为 |
| --- | --- | --- |
| 会话注册、模型及工具 | `api.session.SessionApi`、`DuplexReActAgent.forSessions`, `sessionloop.SessionEngine.start` | 用 `Definition`、`Bindings` 绑定模型、输出、钩子、匹配器、执行器和回复端口 |
| 上下文及持久化 | `SessionEngine.context` / `contextWithArchive`、`SessionApi.Session.AsyncContextEngine` | 每代独立加载快照，分别读取模型和匹配器窗口，按提交标识持久化和查询回执 |
| 远端委派 | `sessionadapter.A2aCallAdapter`、`A2aIngressAdapter`、`A2aRpcHandler`、`A2aRpcRequest`、`A2aRpcSend`、`A2aRpcPublisher` | 解析路由和请求，按连接键绑定任务，发布进度与终态，处理查询及取消 |
| 工具发现及执行 | `sessionadapter.McpCallAdapter`、`McpCatalog`、`McpToolDescriptor`、`McpPayload`、`McpResult` | 协商协议、校验目录版本、准备实参、轮询任务及解析返回值 |
| 宿主 HTTP 和流回调 | `sessionadapter.RpcTransport`、`RpcCallbacks`、`RpcHttpResponse`、`McpHttp`、`A2aHttp`、`A2aHttpRequest`、`foundation.tool.mcp.client.McpHttpWire` | 支持原生 HTTP、宿主同步响应、分块回调和停止操作 |
| 条件计算 | `awareness.expression.ExpressionEngine.evaluate` | 接受表达式和可选变量表。空表达式返回真。语法或求值错误抛出对应的 `ExpressionError` 子类 |

测试代码还使用既有的 `ModelContext`、消息类型、`ToolCall` 和 `ToolInfo`。实际用到的内部类、构造方法、字段和重载由下文的字节码检查逐项列出。

发现目录时，`A2aCallAdapter.rpc` 接受相对路径或空路径，补齐 `/a2a/jsonrpc`，保留已有的 `/jsonrpc` 后缀。实际发起委派仍需要有效的 HTTP(S) 地址。候选实例必须使用绝对地址，HTTPS 服务不能降级到 HTTP。

## SDK 持续会话

`DuplexReActAgent.forSessions(definition, bindings)` 接入 SA 和 DA 自有的模型、工具、输出和上下文。持有实例至服务注销，按注册名刷新能力，然后复用会话。下面的代码假定调用方已经提供定义、绑定、作用域和输入。

```java
var agent = DuplexReActAgent.forSessions(definition, bindings);
var session = agent.openSession(scope, Map.of()).toCompletableFuture().join();
var first = session.submit(u1);
var next = session.submit(u2);
```

七参数 `SessionApi.Bindings` 默认使用 `ReceiptBoundary.COMMIT`。U1 提交后，U2 可以在旧工具尚未结束时提交，工具结果仍然通过 `SessionOutput.Endpoint` 交付。需要等待关联工具、输出和写入时，用第八个参数选择 `ReceiptBoundary.AFTER_FOLLOW_UPS`。DA 使用委派终态。`completed()` 只给出状态。宿主应保留端点直到输出交付完成，并在结束时释放会话和关闭智能体。

`sessionadapter.RemoteAgent` 为普通 A2A 提供 `invoke` 和 `stream`。将同一个代理传给 `A2aCallAdapter` 可共享协议、任务控制和连接释放。SA 可以合并来自不同 DA 的工具结果，DA 可独立关闭合并。用 `release(scope)` 分离同名会话的不同代次。

### 请求改写

`SessionApi.Input.editableAttribute(String key)` 判断请求属性是否允许业务改写。空值、空白、身份、路由、预算、内部状态以及 `persist.`、`reference.`、`env.`、`sdk.`、`rail.` 前缀的属性返回 `false`，其中 `rail.request.` 允许改写。`Hooks.beforeInvoke` 应通过返回的 `Input.text()` 修改正文，直接写入 `query` 不生效。改变保留字段会使本次改写整体失效。

`Definition.configJson` 中的 `historyLoadTimeoutMs` 默认 2000 毫秒。若允许必选匹配器自身超时后继续，可配置 `{"requiredMatchers":["guard"],"passOnMatcherTimeout":["guard"]}`，并将 `guard` 注册到 PRE 阶段。显式拒绝和回调异常仍阻止执行。详见 [Rust 会话契约](../../core/duplexagent/duplexagent.md)。

### 阶段端口和异步归档

- 实现 `SessionApi.StageHookProvider` 或 `StageToolProvider` 即可为已有钩子或工具执行器提供阶段接口。每个端口实例只绑定一次，同阶段不会再调用旧接口。`HookContext` 携带作用域、代次、有效期和负载。`metadataKeys()` 仅允许可编辑的业务键，`rail.request.*` 默认透传。
- `StageTools.afterToolCall` 按投影暂存有序副作用。`confirm` 只应用本次确认的投影，`revoke` 撤销授权，`releaseGroup` 在工具组退役时释放临时绑定。
- `SessionEngine.contextWithArchive(load, read, prepare, persist, lookup)` 在邮箱外准备完整归档段。回传的 `ArchiveResult` 必须保留请求键、消息身份、顺序和保留元数据。失败或超时时，仍有效的轮次使用完整原稿。`Snapshot.withSegment` 派生新快照，旧历史保持不变。自行实现 `SessionApi.ArchiveEngine` 时，`publishPrepared` 必须保留原历史前缀并一次发布批准的整段，每次写入只调度一次持久化。

## 会话与回执

1. 以 `SA` 或 `DA` 角色调用 `DuplexReActAgent.forSessions`。`DA` 必须注册回复端口。配置和匹配器名称在启动时校验。定义变更通过 `DuplexReActAgent.reloadDefinition` 发布。
2. 调用 `DuplexReActAgent.refreshCapabilities(tenantId, source)`，其中 `source` 为执行器注册名。随后调用 `openSession(scope, initialContext)`。并发打开同一作用域时，同代会话共享 Java 对象。重开后，旧回调不能写入新代。
3. `Session.submit(input)` 返回 `RequestReceipt`。按需观察 `admitted()` 和 `completed()`，并检查 `Receipt.status()` 与 `reason()`。宿主从 `FrameSink` 返回模型帧，从 `BoundCall` 返回带版本的工具事实。异步端口可在不同线程回调，应遵守剩余时间以及 `BooleanSupplier` 提供的有效期。
4. `Session.cancel(target, reason)` 请求取消。宿主通过 `Handle.stopped()` 确认物理任务已经停止。保留的 `BoundCall` 仍绑定原邮箱，重复和迟到的回执由该邮箱判定。A2A 接收者抛出异常时不会提前确认，重试沿用原回执标识。入站任务取消通过 `A2aRpcRequest.control()` 异步返回结果。接收线程不必等待正在交付的终态。
5. 等待 `Session.release(reason)` 或通过 `released()` 观察被动回收。实例注销时调用 `agent.close()`。使用 JNI 的线程应避免在回调内同步等待同一会话。

单工具委派中，如果 `WORKING` 进度带有可提交的预备文本，Rust 会在本地确认工具结果后再发出进度回执。若终态先到并撤销了仍在处理的进度，宿主只收到终态。没有预备文本的状态消息和多工具组的 `CONTROL` 通知仍然直接转发。

[SessionEngineTest](../../../../../../crates/ffi/jni/java-test/com/openjiuwen/jni/SessionEngineTest.java) 展示了不连接外部服务的完整宿主装配和释放流程。[SessionAdapterTest](../../../../../../crates/ffi/jni/java-test/com/openjiuwen/jni/SessionAdapterTest.java) 覆盖表达式、目录版本和委派查询。

### MCP 与 A2A

`McpPayload.requestSchema(metadata, tool)` 读取 `_input_schema` 下指定工具的非空 Schema。`McpCallAdapter` 的重载接受单客户端的 `McpTaskStatusMessagePolicy` 和控制凭证提供者 `ControlAuth`。排队标记可定制，任务状态消息原文保留。停止请求使用独立的凭证刷新次数，只有明确的 HTTP 401、尚无结果帧且凭证已更新时才能重试一次。

`RpcTransport.Failure` 按原因分类。对已绑定任务，只有响应流正常提前结束或传输 I/O 中断才允许向原端点回查一次。超时、取消、协议错误、对端拒绝及本地交付失败均不会重放原请求。

## 验证 SDK 和准备本地金标服务

使用 WSL Ubuntu、Rust 1.86 或更新版本、JDK 21、Maven 3.9 和 Python 3。先准备好 Jiuwen-BBP 的离线 Maven 缓存，包括其 BOM 指定的部署 POM，以及运行金标所需的 Python 虚拟环境。以下命令假定两个仓库为同级目录。缓存位置可由 `--cache` 指定。

```bash
# 在 jiuwen-core 根目录下使用 Bash
cargo build --locked --release -p openjiuwen-jni
mvn -o -B -f crates/ffi/jni/pom.xml -Dnative.target.dir="$PWD/target/release" -Dmaven.resources.overwrite=true -DskipTests package
python3 crates/ffi/jni/scripts/agent-common-sdk.py --bbp-root ../Jiuwen-BBP --services
```

[构建脚本](../../../../../../crates/ffi/jni/scripts/agent-common-sdk.py) 将当前受 Git 管理的源码复制到临时目录。它以 Java 参考实现编译 SDK，运行测试时排除两个旧内核 JAR，并检查每个 Surefire 报告中的类路径。随后仅以 JNI 依赖重新编译 SDK 生产代码和测试。宿主已有的第三方依赖保留在 Spring Boot 包中。省略 `--services` 可仅验证 SDK。

结果位于 `crates/ffi/jni/target/agent-common-sdk/`。

- `interfaces.csv` 给出类名、成员、JVM 描述符和生产、测试调用方。空成员表示类型引用。[检查脚本](../../../../../../scripts/ci/check-agent-common-sdk-jni.py) 读取编译产物，反射拼接的类名不属于静态检查范围。
- 加上 `--services` 后，脚本用 BBP 的组件契约和原始会话判定器检查本轮测试报告、回执消费和调度策略字段，然后生成 SA、媒体、导航和车控服务 JAR。每个包都校验内核的内容摘要，检查其余依赖是否重复提供 SDK 引用的类，并在 Spring Boot 类加载器中完成一次离线会话的创建、提交和释放。探针不启动业务端口。
- `golden-rust` 转发 `golden_wsl.sh` 的原始参数。它在当前进程树内为首次启动和用例重启选用上述服务包，为 SDK、SA 和扩展组件测试指定隔离 Maven 缓存和 JNI 运行时。隔离仓库包括同一工作树构建的 SDK 和扩展模块，供仅用 `-pl` 选择部分模块的测试解析依赖。支持在模块目录运行 Maven，也支持从 BBP 根目录传入 `-f AgentCommonSDK/pom.xml`。移动仓库或切换 JDK 后重新构建启动器。
- 车控和车控预检索服务在启用金标会话探针（`CATALOG_SESSION_DIR`）时，默认用 ` - ` 分隔控制台前缀和正文，便于金标读取原始 `[SESSION]` 事件。如果自行指定 `LOGGING_PATTERN_CONSOLE`，请保留兼容的分隔符。需要独立模型服务的用例（如 `S-94a`）通过 `NODE_BIN` 选择 Node.js，可用 Node.js 22。未指定时使用 `PATH` 中的 `node`。
- 车控工具的参数模式来自 AIEE。复用本地服务或预构建包时，确认 AIEE 的车控目录与当前 BBP 源码一致。若 `set_window_open` 在发往设备前返回 `INVALID_TOOL_ARGUMENTS`，可查看 AIEE 包内的 `mcp-services/carcontrol-agent-mcp.json`。当前目录在 `position.items.enum` 中列出可用位置。旧目录的 `position.enum` 会把整个数组与单个字符串比较。目录过期时，重新构建并重启 AIEE 和车控服务。
- 重复跑使用固定会话 ID 的用例时（如 `S-71b`），如果模型日志出现 `src=fence-retired`，说明模拟器将本轮请求识别成上次用例的迟到请求。等正在执行的批次结束，在独占的本地测试栈上用 BBP 脚本重启 `model-mock` 后重跑。普通的脚本重置会保留这些会话 ID。
- 本地金标中的搜索有时只配置了延迟。此时 `mock-mcp` 可能调用外部搜索，网络超时会改变工具返回顺序。需要离线复验时，仅在启动 `mcp` 模拟服务的进程中取消 `TAVILY_API_KEY`，将 `OPENJIUWEN_API_CONFIG` 指向内容为 `{}` 的临时 JSON 文件。模拟器会使用内置的本地搜索结果。其他服务继续用原配置。

在 WSL 的 **jiuwen-core 根目录** 可执行以下命令。自检无需启动服务。实际跑批前先按 Jiuwen-BBP 的本地栈流程停止已有 Java 服务，避免复用已启动的旧进程。全量运行需要可用的本地栈依赖和模型配置，会按原脚本启动服务并写入报告。

```bash
crates/ffi/jni/target/agent-common-sdk/golden-rust --check-harness
# 只运行指定的金标用例，保留首次判定
crates/ffi/jni/target/agent-common-sdk/golden-rust --only S-01,S-02,S-03 --jobs 1 --retries 0
# 准备完成后运行全量金标
crates/ffi/jni/target/agent-common-sdk/golden-rust
```

核对 Surefire XML 的 `java.class.path`，确认外部内核 JAR 只有 `agent-core-rust`。部分契约直接在 `openjiuwen_extension` 中运行源码单测。Maven 的 `target/classes` 优先于外部 JAR，这些测试仍会执行被测模块的 Java 代码。可在 jiuwen-core 根目录用以下命令独立验证 Rust 协议、会话和 MCP 连接故障处理。

```bash
cargo test --locked -p openjiuwen-core --test duplex_alignment
cargo test --locked -p openjiuwen-core --lib mcp_transport_failures
```

如果自检中的 `test_selected_methods_run_once_and_preserve_their_xml` 将刚生成的模拟报告判为过期，检查 WSL 临时文件的修改时间精度。可以在 Windows 临时目录的 WSL 挂载路径下为本轮自检新建空目录，再用 `PYTEST_ADDOPTS="--basetemp=该目录/pytest"` 执行 `--check-harness`。pytest 会清空指定的子目录，请勿指向已有数据。保留系统默认的 `TMPDIR` 和原判定器的时间检查。

`-Dopenjiuwen.session.trace=true` 启用 `[SESSION]` 和 `[RPC]` 事件。诊断默认关闭，会话事件可能带原始对话。会话和 RPC 的 `at` 以及调度的 `deadline` 使用同一进程内的单调纳秒时钟，不能作为墙上时间或跨进程排序依据。RPC 事件只包含关联标识、方法、时限及必要的命令信息。开启诊断时，`RpcTransport.Observer` 通过 `ServiceLoader` 接收调用前通知，回调应快速返回。仅隔离的媒体测试包接入原金标轮询屏障。

## 本地文本和语音接入

桌面 JAR、`l2`、`full` 和 `cockipt_device` 提供 `DuplexReActAgent`。通过 `ReactRuntimeConfig.builder()` 指定 `reactConfig`、系统提示词和 `llmStreaming`，再传入构造函数。卡片 ID 非空，配置中的 `agentId` 如有设置必须与它相同。`getConfig()` 返回的 `DuplexControllerConfig` 固定开启会话原子提交。`configure` 接受该配置或含 `enableSessionUaAtomicity=true` 的单项 Map。首次开会话前可以调用 `agent.configure(Map.of("mergeWaitMs", 2000L, "mergeWindowExtendMs", 0L))` 固定窗口。`getController()` 用于读取卡片、配置和能力，不提供 Java 任务调度器。

应用在首次开会话前决定窗口和进度策略。例如 `agent.configure(Map.of("mergeWaitMs", 2000L, "mergeWindowExtendMs", 0L, "timeoutSettleEnabled", false))` 会在到期时交付已完成的工具组，其余组等待真实回执。时长为非负毫秒，省略布尔值时默认开启超时进度。用 `Runner.resourceMgr().addTool(tool, agentId)` 注册本地工具并调用 `agent.getAbilityManager().add(tool.getCard())` 声明能力。

下方片段假定已装配本地智能体、输入、观察者和可选的 `SessionApi.Matcher voiceRejector`。示例只在独立工作线程上等待。实际宿主用 `thenCompose` 串接各阶段，以便并行处理下一句。

```java
import com.openjiuwen.core.duplexagent.api.session.SessionApi;
import java.util.Map;

agent.forSessions();
var session = agent.openSession(agent.scope(sessionId), Map.of()).toCompletableFuture().join();
SessionApi.Matcher matcher = pcm == null ? null : voiceRejector;
try (var endpoint = agent.bind(session, turnId, message, pcm, optionsJson, observer, matcher)) {
    var request = session.submit(endpoint.input());
    var receipt = request.completed().toCompletableFuture().join();
}
```

- 设备与 AgentCommonSDK 共用 `JniSession`。已装配本地模型和工具的实例调用 `forSessions()`，也可在首次打开前用 `forSessions(waitMs, extendMs)` 设置非负毫秒窗口。SDK 通过 `forSessions(definition, bindings)` 绑定业务端口。同一实例、作用域和代际复用同一个会话。
- `bind(session, turnId, message, pcm, optionsJson, observer)` 绑定一次输入。文本传非空 `query`，两个音频参数传 `null`。语音在 `message` 中传 `query`（转写文本）和可选的 `utterance_id`，另传整段 PCM16 及含 `fcEndpoint`、`fcModel`、`fcSystemPrompt` 的 JSON。默认采样率为 16000 Hz、单声道。`turnId` 必须非空。绑定不允许跨智能体或跨代使用。
- 文本与语音都先提交。正式用户轮由 `AsyncReactLoop` 并发启动主模型和 RACE 匹配器。可选重载 `bind(session, turnId, message, pcm, optionsJson, observer, matcher)` 将 `SessionApi.Matcher` 绑定到这次语音输入。传 `null` 时保留原有模型行为。绑定阶段不发起推理，普通文本和工具轮不调用此拒识器。
- 拒识器须迅速返回异步结果。只有在仲裁时限内返回的无工具静默 `HIT` 可以否决 FC 计划，可用 `DuplexReActAgent.rejectVoice()` 构造答复。异常、超时、`MISS` 和无效命中沿用主模型。拒识提交用户输入和 `<silent/>`，不执行落败的工具计划。宿主保留旧播报和已提交的工具。
- 本地语音绑定默认在 `Input.attributes` 设置 `duplex.preemptActiveRound=false`。输入立即排队，保留自己的截止时间和合并顺序，不触发对活动推理或待重试输入的抢占。上一轮仅等待工具时可以处理下一句。普通文本和未指定该属性的输入沿用会话默认抢占策略。
- 连续语音可以在 `optionsJson` 中传入 `"interruptibleTool":"工具名"`。非空名称开启本次输入抢占和 `duplex.rejoinTool`。下一次同名计划可将上次被抢占、未播报的整批终态结果并入同一配置版本的窗口。原截止时间必须晚于窗口按输入时配置延长后的结束时间。重合并保留原截止时间，不重复执行工具。进度、重试和委派不参与重合并。
- `ObservedSession.evaluate(input)` 仅供显式只读调用，限无 `replyTo` 的 SA 输入。它返回 `Answer`，不提交历史、不执行工具。使用正式拒识器时直接提交，无需预判。
- `observer` 是同步的 `Function<String,String>`，在原生工作线程执行，不能等待同一会话。`batch.results` 仅包含当前批的 `call_id`、`name`、`output`。文本模式返回 `null` 沿用模型，空串静默，非空字符串作为答复。语音工具事件为 `calls` 和 `result`。`seal` 携带 `source`、`cursor`、`reason`、`text`、`hasTools` 和 `matcher`（获胜匹配器名，可能为空），一次输入可能多次封口。`admitted()` 和 `completed()` 分别报告受理和完成，检查回执的 `status()` 和 `reason()`，正文只消费封口事件。
- 提交后调用 `session.cancel(new Target("INPUT", request.inputId()), reason)`。超时、取消、拒识、异常和完成时都要关闭端点。结束会话时调用 `session.release(reason)`，实例注销时调用 `agent.close()`。

两个 Android 示例通过共享宿主选择当前输入、绑定工具回执模板、恢复旧回答并驱动 TTS 和 DVM。升级时需要配套更新宿主和 AAR。

### 跨实例恢复历史

也可以在首次开启本地会话前调用 `DuplexReActAgent.withHistoryStore(Checkpointer store, UserText texts)` 单独启用实例存储。`store.save`、`recover` 和 `clear` 按作用域键写入、读取和删除 Rust 双工 v1 JSON 字符串，未命中返回 `null`。纯 Java 内核的历史格式不能直接混用。`UserText.resolve(scope, user)` 可并发提供迟到的转写，只影响模型和匹配器本次读取的用户行。返回 `null` 或空白沿用原文。回调不能阻塞或重入当前会话。外部装配、已开启会话或已关闭的实例调用会抛出 `IllegalStateException`。

在 `ReactRuntimeConfig.builder()` 上调用 `enableSessionCheckpoint(true)`，通过 `isSessionCheckpointEnabled()` 查询。默认关闭，关闭时历史随实例释放，`agent.releaseSession(id)` 仍会调用 `Runner.release(id)`。此开关不改变 AgentCommonSDK 提供的上下文端口。

1. 默认使用进程内存。要跨进程恢复，在 `Runner.start()` 前通过 `RunnerConfig.builder().checkpointerConfig(...)` 指定 `type=persistence`，并在 `conf` 中设置 `db_type=sqlite` 和同一个绝对路径 `db_path`。
2. 等待轮次终态，先关闭绑定的运行时，再调用 `agent.close()`。新实例启用相同配置并复用卡片 ID 和会话 ID，即可恢复已提交的问答、打断标记和工具结果。正式轮的拒识历史含用户输入和 `<silent/>`，在途工具不会重跑。每个用户和独立对话使用不同的会话 ID。
3. 启用后，`agent.releaseSession(id)` 仅删除对应双工检查点，普通 ReAct 的同名历史保持不变。`Runner.release(id)` 无法代替这一步。其他实例持有写入权或删除失败时，调用抛出 `IllegalStateException`。跨进程切换前先停止原写入者。
