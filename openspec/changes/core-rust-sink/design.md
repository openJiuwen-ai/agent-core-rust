# Design: core-rust-sink

## 1. 概述

将 `com.openjiuwen.core`(~45k 行 java,9 模块)**全部 java 逻辑能力下沉 rust native**(含 demo 当前未用的),rust 成为能力唯一来源;java 侧仅保留 demo/extensions 用的类作为薄接口(public API 不变,方法体调 native),都不用的 java 可删。本设计含:全能力下沉原则、下沉模式、模块依赖分析、6 阶段顺序设计、循环依赖处理、POJO 转换策略、rust/java 行为对齐、JNI bridge 设计、**关键风险验证(含源码级已验证结论)**。

### 约束(用户明确)

- 不修改 `openjiuwen_demo`;`openjiuwen-jni` 保留 demo/extensions 用的 core 类的类名/包名/方法签名/字段不变
- **全部 java 能力下沉 rust**(用户决策,通用原则):openjiuwen-jni 内全部 java 逻辑能力(含 demo 当前未用的)下沉 rust,rust 为唯一来源;demo/extensions 用的类保留 java 薄接口,都不用的 java 可删;POJO 数据类保留 java(数据契约),逻辑方法下沉。**适用所有模块**(foundation/llm、foundation/tool、context、session、controller、runner、singleagent 等)
- POJO/数据类(`llm.schema` 消息类)**保留 java**(不下沉 native)
- `sysop`/`workflow`:保留 java 薄壳(用户之前决策:不全删,便于 extensions 依赖与回退)
- 本 proposal 只改 `agent-core-rust` 仓;`jiuwen-bbp`(`openjiuwen_extension`/`openjiuwen_src`)只读参考(extensions 用到的 core 类必须保留 java 接口,否则 extensions 编译失败)
- 下沉顺序:foundation 先于 session/context(用户决策,阶段 1/2 互换);foundation 内先 llm 后 tool,每子 task 验证

## 2. 现状分析

### 2.1 双实现并存

| 侧 | 位置 | 规模 | 状态 |
|----|------|------|------|
| java | `crates/openjiuwen-jni/java/com/openjiuwen/core/` | ~45k 行,~340 类 | 9 类 native,其余纯 java 核心逻辑 |
| rust | `crates/openjiuwen-core/src/` | ~28k 行 | 已有完整模块实现,未通过 JNI 全暴露 |

9 个已 native 入口类(阶段 0):`Controller`/`Runner`/`ContextEngine`/`AgentSession`/`TaskScheduler`/`EventQueue`/`SysOperation`/`AgentSessionApi`/`AssistantMessageChunk`。

### 2.2 java 侧依赖矩阵(import 数)

```
模块\依赖      common  context  controller  foundation  runner  session  singleagent  sysop  workflow
common         -       .        .           .           .       .        .            .      .
context        .       -        2           38          .       2        .            4      .
controller     30      21       -           55          .       35       61           .      .
foundation     20      .        13          -           .       11       15           .      .
runner         4       1        .           8           -       3        4            2      .
session        18      .        .           .           .       -        .            .      3
singleagent    22      11       40          45          8       45       -            .      2
sysop          3       .        .           1           .       .        .            -      .
workflow       2       .        .           1           .       1        .            .      -
```

### 2.3 foundation/llm 能力盘点 + 差距(阶段 1 先行模块,源码验证)

foundation/llm 是阶段 1 先下沉模块。源码级盘点 java 能力 vs rust 实现(2026-07-20 验证):

| java 能力 | rust 对应 | 状态 |
|-----------|-----------|------|
| `Model.invoke/stream` | `OpenAIModelClient::invoke/stream` + `jni_model.rs` | ✅ 已下沉(Phase 3d-1) |
| `Model.invoke_with_config/stream_with_config` | `OpenAIModelClient::invoke_with_config/stream_with_config` + `merge_request_config` | ✅ 已下沉 |
| `AssistantMessageChunk.merge` | `chunk.rs` + `jni_chunk_merge.rs` | ✅ 已下沉 |
| `BaseModelClient.buildRequestParams` | `OpenAIModelClient::build_request_body_with_config` + `merge_request_config` | ✅ 能力已在 rust |
| `BaseModelClient.buildHttpClient/applyConfiguredHeaders` | `OpenAIModelClient::new`(http_client) + `build_request`(header) | ✅ 能力已在 rust |
| `BaseModelClient.convertMessagesToDict/convertToolsToDict` | `OpenAIModelClient::build_request_body`(msg_array/tools_json) | ✅ 能力已在 rust |
| `DefaultModelClientFactories.ensureRegistered` | `ensure_default_factories` + `FACTORIES` registry | ✅ 能力已在 rust |
| POJO 转换(AssistantMessage/BaseMessage/ToolCall 等) | jackson JSON 中转(`Model.java`)+ serde | ✅ 已实现(R-3) |
| `BaseModelClient.generateImage/Speech/Video`(abstract,Model throw) | rust trait 无 | ❌ **需补**(rust trait 加方法,default impl 返回错误匹配 java throw) |
| `ModelCallIdContext` set/get/clear(ThreadLocal,extensions 用 get) | rust 无 | ❌ **需补**(rust thread-local + JNI) |
| `BaseModelClient.validateConfig/getClientName` | `OpenAIModelClient::new` 隐式 validate | ⚠️ **需补显式 validate**(api_key/api_base 非空) |
| `BaseOutputParser` parse/streamParse(abstract,无子类,`Model.invoke` 参数契约) | rust 无 | ➖ 保留 java 接口契约(rust `Model.invoke` 不接收 outputParser,无需对应) |
| `Model.invokeAsync/streamAsync`(reactive 包装) | rust `invoke/stream` 已有能力 | ➖ 删 java(demo/extensions 不用);reactive 包装是 java 生态,rust 用 async |

**结论**:foundation/llm 核心已下沉(Phase 3d-1),但按"全能力下沉"原则仍需补 3 项 rust 能力(generateImage/Speech/Video + ModelCallIdContext + validateConfig),并清理 java 死代码(invokeAsync/streamAsync/DefaultModelClientFactories/Generation*Response/BaseModelClient concrete 死代码)。见 tasks.md 1.1a-1.1f。

**保留 java 边界**(demo/extensions 用):`Model`(薄壳,ReactLoop 用)/`AssistantMessageChunk`(薄壳)/schema POJO(数据契约)/`ModelCallIdContext`(薄壳调 native)/`BaseModelClient` abstract(extensions `ModelCallIdBuildRequestParams` 用类型)/`BaseOutputParser`(`Model.invoke` 参数契约)。

关键观察:
- `context` 依赖 `foundation` **38 处**(最大跨模块依赖)
- `controller`↔`singleagent` 互依(61/40,最强循环)
- `foundation` 依赖 `controller`(13)/`singleagent`(15)(java 侧,非 rust 侧,见 §4)

### 2.4 foundation/tool 能力盘点 + 差距(阶段 1,源码验证 2026-07-20)

foundation/tool 4 类(`Tool`/`ToolCard`/`function.LocalFunction`/`schema/ToolInfo`)盘点。**关键发现:`Tool.invoke` 执行逻辑已通过 `JniCallbackTool` 桥接下沉**(prior stage:`ReActAgent.cardJsonFor` GSON 手动 snake_case 键 + `native_add_callback_tool` + `JniCallbackTool::invoke` 回调 java `JniToolCallback.invoke`),1.2 不改此路径。

| java 能力 | rust 对应 | 状态 |
|-----------|-----------|------|
| `Tool.invoke/stream`(abstract + 便利重载) | `Tool` trait `invoke`/`invoke_as_stream` + `JniCallbackTool` 桥接 | ✅ 已下沉(prior stage) |
| `LocalFunction.invoke`(用户 Function 体) | `function.rs::LocalFunction::invoke`(handler) + `JniCallbackTool` fast path(`localFunc.getFunc().apply`) | ✅ 执行路径已下沉(用户 java lambda 体留 java) |
| `ToolCard` POJO + Builder | `base.rs::ToolCard` struct + `new`/`with_params` | ✅ POJO 数据契约(保留 java Builder,demo/extension 大量用) |
| `ToolInfo` POJO | `schema.rs::ToolInfo` struct | ✅ POJO 数据契约(保留 java) |
| `ToolCard.toolInfo()` blank-fallback(name 空->id,desc 空->"") | `base.rs::ToolCard::tool_info()` | ⚠️ **1.2a 补 blank-fallback**(原直接用 name/desc,无 fallback) |
| `Tool` constructor 校验(card 非 null + id 非空) | rust `Tool` trait 无 constructor;`ToolCard::new` 无校验(对齐 java `ToolCard` lombok 无校验) | ➖ 保留 java abstract 契约(子类 super(card) 触发,rust 侧不对应) |
| `LocalFunction.stream`(func 返回 Iterator 则返回,否则抛 `UnsupportedOperationException`) | rust `LocalFunction` 无 `invoke_as_stream` override,用 trait default(invoke once) | ➖ 死代码(demo/extension main 无 `tool.stream(` 调用),rust 不补 override 对齐 |
| `ToolInfo.type` 字段(默认 "function") | rust `ToolInfo` 无 `type` 字段;`to_openai_tool()` 输出补 `type:"function"` | ➖ POJO 契约不对齐(serde 忽略未知字段,java->rust JSON 中转 `type` 被丢弃;**勿加** `deny_unknown_fields` 会 break) |

**结论**:foundation/tool 核心逻辑(invoke 执行)已下沉,1.2 仅补 1 项 rust 逻辑(`tool_info()` blank-fallback,1.2a),其余 4 类全保留 java(POJO `ToolCard`/`ToolInfo` + abstract `Tool` + 用户 Function 体 `LocalFunction`)。**零新 native 方法**(规避 1.1d sig 陷阱)。见 tasks.md 1.2a-1.2c。

**保留 java 边界**(demo/extensions 用):`Tool`(abstract,子类继承链 + `instanceof` + 返回类型契约,不可薄壳化)/`ToolCard`(POJO + Builder,数据契约)/`LocalFunction`(用户 Function 体不可下沉)/`ToolInfo`(POJO,`List<ToolInfo>` 类型签名广泛用)。

### 2.5 foundation/tool/mcp 能力盘点 + 差距(阶段 1,源码验证 2026-07-20)

foundation/tool/mcp 基础类 17 类盘点(基础 8:`McpClient`/`McpClientFactory`/`McpClientProvider`/`McpServerConfig`/`McpTool`/`McpToolCard`/`McpInvokeResultNormalizer`/`McpToolsChangeListener`;Cockpit* 5:`CockpitMcpClientCapabilities`/`CockpitMcpClientRegistrar`/`CockpitMcpClients`/`CockpitMcpToolCard`/`CockpitMcpToolCards`;sdk 4:`CockpitSdkMcpClient`/`CockpitSdkTransportSupport`/`OfficialMcpClientFactory`/`SdkMcpToolResultMapper`;**不含** tasks/ 子包 27 类 + `CockpitMcpTool.java`,延后 1.4 R-1)。**关键发现:rust 侧 MCP 传输层 + client trait + JNI 桥接已自包含**(prior stage:`StdioMcpClient`/`StreamableHttpMcpClient` rmcp 实现 + `McpClient` trait + `build_client`/`create_client` 工厂 + `McpClientProvider` SPI + `jni_mcp.rs` 7 native `nativeCreate`/`Connect`/`Disconnect`/`ListTools`/`CallTool`/`SendCustomRequest`/`Destroy`),1.3 不改传输/JNI 路径。

| java 能力 | rust 对应 | 状态 |
|-----------|-----------|------|
| `McpClient` interface(connect/disconnect/listTools/callTool/getToolInfo/getServerPath/setToolsChangeListener) | `McpClient` trait(全方法除 setToolsChangeListener)+ `StdioMcpClient`/`StreamableHttpMcpClient` rmcp 实现 | ✅ 传输 + 基础 RPC 已下沉(prior stage) |
| `McpServerConfig` POJO(serverId 默认随机 UUID/serverName/serverPath/clientType/params/authHeaders/authQueryParams) | `McpServerConfig` struct(字段全对齐) | ✅ POJO 数据契约(保留 java) |
| `McpToolCard` POJO(extends ToolCard:+ serverName/serverId) | `McpToolCard` struct(id/name/server_name/server_id/description/input_params) | ⚠️ **1.3a 补 `server_id` 字段**(原缺,rust list_tools 不设 serverId 致 java 路由失效) |
| `McpTool` extends Tool(invoke->callTool,stream->抛异常) | `McpTool` struct impl Tool(invoke->call_tool,invoke_as_stream->ToolStreamNotSupported) | ✅ 已下沉(prior stage) |
| `McpClientFactory`(REGISTRY + ServiceLoader + register/create/hasProvider) | `create_client`/`register_provider`/`has_provider`(无 ServiceLoader,rust 显式 register) | ✅ 工厂逻辑已下沉(java REGISTRY 独立注册表保留,注册 java provider 如 CockpitSdkMcpClient) |
| `McpClientProvider` SPI(typeName/create) | `McpClientProvider` trait | ✅ SPI 已下沉(java 接口保留供 CockpitSdkMcpClientProvider 实现) |
| `OfficialMcpClientFactory.create`(按 client_type 路由 JniMcpClient/StubMcpClient) | `build_client`(按 client_type 分发 stdio/streamable_http/stdio fallback) | ✅ 路由逻辑已下沉(java 入口保留,决定 native vs stub) |
| `McpInvokeResultNormalizer`(normalize/extractResponseMeta/extractToolResultContent) | `extract_result_content`(只返回字符串,不提取 _meta) | ➖ 部分(rust 路径 JniMcpClient 不经此,直接返回字符串;_meta 仅 CockpitSdkMcpClient 路径用,保留 java) |
| `McpToolsChangeListener`(@FunctionalInterface,onToolsChanged) | 无 | ➖ 无业务需求(rust rmcp 未暴露 list_changed 给 host;保留 java 接口预留) |
| `CockpitSdkMcpClient`(封装官方 io.modelcontextprotocol McpSyncClient,273 行,含 task RPC) | 无(rust 用 rmcp,非官方 java sdk) | ➖ 官方 SDK 封装保留 java(rust 无对应官方 sdk 桥接;rmcp 等价传输已下沉) |
| `CockpitSdkTransportSupport`/`SdkMcpToolResultMapper`(官方 SDK URI 解析/结果映射) | 无 | ➖ 官方 SDK 专属,随 CockpitSdkMcpClient 保留 java |
| `CockpitMcpClientCapabilities`(task RPC 扩展契约) | `send_custom_request` 通用 RPC 透传(不解释 task 语义) | ➖ task 语义延后 1.4(tasks/ 子包绑定下沉) |
| `CockpitMcpClientRegistrar`/`CockpitMcpClients`/`CockpitMcpToolCard`/`CockpitMcpToolCards`(cockpit 适配层:注册/反射取私有字段/POJO + taskSupport 升级) | 无 | ➖ cockpit 扩展层(java 反射 + taskSupport 概念,依赖 tasks/ 子包,保留 java) |

**结论**:mcp 基础类传输 + client 契约已下沉(prior stage),1.3 仅补 1 项 rust 字段(`McpToolCard.server_id`,1.3a,对齐 java SDK 路径 `CockpitSdkMcpClient.listTools:84` `setServerId(config.getServerId())`),修复 rust/JniMcpClient 路径 serverId 恒空致 `CockpitMcpToolCards.upgrade:55`(ui-agent-mcp)/`CockpitMcpTool:301,312`(media-agent-mcp)路由失效 + 复合 id `serverId.serverName.toolName` 前导点 bug。`properties` 字段非差距(java SDK 路径亦不设,rmcp Tool 无此概念,rust `ToolCard` 已有该字段默认空 Object,不下沉)。**零新 native 方法**(规避 1.1d sig 陷阱;1.3 纯 rust struct 字段 + 2 处 list_tools 设值 + 2 处 test mock,无 JNI bridge 改动)。见 tasks.md 1.3a-1.3c。

**保留 java 边界**(17 类全保留,0 删):POJO(`McpServerConfig`/`McpToolCard`/`CockpitMcpToolCard`,数据契约 + JSON 载体,demo/cockpit_eval 业务用);接口(`McpClient`/`McpClientProvider`/`McpToolsChangeListener`/`CockpitMcpClientCapabilities`,rust trait 不直接对应 java interface,java 侧需接口供 JniMcpClient/CockpitSdkMcpClient 实现);工厂/注册器(`McpClientFactory`/`OfficialMcpClientFactory`/`CockpitMcpClientRegistrar`,java SPI/反射机制,rust 无对应);工具类(`McpInvokeResultNormalizer`/`CockpitMcpClients`/`CockpitMcpToolCards`/`CockpitSdkTransportSupport`/`SdkMcpToolResultMapper`,java 专属逻辑或 rust 缺口补齐);官方 SDK 封装(`CockpitSdkMcpClient`,封装 io.modelcontextprotocol,rust 用 rmcp 等价传输已下沉,官方 sdk 桥接不下沉)。

**sdk 4 类评估结论**:`CockpitSdkMcpClient`/`CockpitSdkTransportSupport`/`OfficialMcpClientFactory`/`SdkMcpToolResultMapper` 位于 sdk/ 子包。`OfficialMcpClientFactory` 路由逻辑已下沉(`build_client`);其余 3 类封装官方 mcp java sdk(io.modelcontextprotocol.*),rust 侧用 rmcp crate(非官方 sdk)已实现等价传输(stdio/streamable_http)。**保留 java**(rust 无官方 sdk 桥接,rmcp 已等价覆盖传输能力;task RPC 语义延后 1.4 随 tasks/ 下沉)。

### 2.6 common 能力盘点 + 差距(阶段 1,源码验证 2026-07-20)

common 38 类盘点(constants 1 + exception 28 + logging 5 + reactive 1 + schema 1 + security 1 + utils 1)。**关键发现:rust 侧 common 已自包含**(`exception.rs` 335 行 `StatusCode` enum ~30 成员 + `BaseError` enum 3 变体(Framework/Validation/Execution)+ `build_error`/`build_error_with_cause` 工厂;`schema.rs` 288 行 `BaseCard` struct + `ParamType`/`Param`;`logging.rs` 66 行 env_logger 后端),覆盖 rust core 自身需求,1.5 不改 exception/logging 路径。

| java 能力 | rust 对应 | 状态 |
|-----------|-----------|------|
| `BaseCard` POJO(id 默认 UUID **去横线** 32 hex/name/description + Builder/copy) | `schema.rs::BaseCard` struct + `new`/`with_id`/`Default` + serde + PartialEq | ⚠️ **1.5a 补 id 格式**(原 `Uuid::new_v4().to_string()` 带横线 36 字符,java 去横线 32 字符 -> 跨边界 id 格式不一致;改 `.simple().to_string()`) |
| `BaseError` + `StatusCode` + `ErrorHelper`/`StatusMapping`(错误类层级 + 工厂 + 码段映射) | `exception.rs::BaseError` enum(3 变体)+ `StatusCode` enum(~30 成员)+ `build_error`/`build_error_with_cause` | ✅ rust core 错误语义已下沉(java 28 类异常层级 + 子类解析留 java,java 异常必须 extends RuntimeException) |
| `Loggers`(18 命名 logger 单例)+ `LogManager`/`LazyLogger`/`DefaultLogger`/`LoggerProtocol` | `logging.rs` env_logger + `log` crate 宏 | ➖ 两侧各用各的(java JDK logging 壳层 + rust log crate;Loggers demo/extensions 重度耦合 166+37 引用,留 java 门面) |
| `SslUtils`(PEM CA 加载 + SAFE_CERT_DIR 校验 + insecure context + HttpClient SSL 配置) | 无独立模块(rust HTTP 走 reqwest + rustls-tls,TLS 内置) | ➖ thin utility 留 java(rust reqwest 自带 TLS;java HttpClient SSL 配置非 core agent 行为,同 DefaultLogger 定位) |
| `SchemaUtils`(JSON Schema 校验 + 默认值填充,Jackson 反射 + pydantic 错误格式) | 无通用校验器(rust 用 serde 反序列化 + `Param.validate()` 针对性校验) | ➖ thin utility 留 java(强 Jackson/pydantic 依赖,rust core 用 serde 自带反序列化;下沉成本中等收益低) |
| `ReactiveAdapters`(阻塞 Iterator/Callable -> Reactor Flux/Mono 适配) | 不需要(rust 原生 async tokio + futures::stream) | ➖ 两侧各用各的(java 壳层 Reactor + rust tokio,流式桥接已在 jni_stream_callback) |
| `Constant`(13 static final 常量:IR 字段键/workflow 标记/安全上限) | 无(rust 内联字面量) | ➖ 纯数据契约,rust 自带字面量,留 java 壳层(31 引用) |
| exception 23 个模块子类(`AgentError`/`ContextError`/`ModelError`/`RunnerError`/`SessionError`/`ToolError`/`WorkflowError`/`GuardrailError` 等,34-82 行纯构造器 POJO) | 归入 `BaseError` 3 变体 + 对应 `StatusCode` 码段 | ➖ java 异常子类层级留 java(StatusMapping 13 子类解析 + ErrorHelper switch case 依赖;rust 用 StatusCode 单 enum 替代) |
| `StatusCodeTemplate`/`StatusCodeSpec`/`ErrorMessageTemplate`(codegen 三件套,0 运行时引用) | 无 | ➖ codegen 工具留 java(运行时 0 引用,候选阶段 B 确认 codegen 管线是否活跃后清理) |

**结论**:common 错误语义(`BaseError`/`StatusCode`/`build_error`)+ `BaseCard` 数据契约已下沉(prior stage),1.5 仅补 1 项 rust 格式对齐(`BaseCard.id` 去横线,1.5a,对齐 java `BaseCard:18` `UUID.randomUUID().toString().replace("-", "")`),修复跨边界 id 格式不一致(rust 带横线 36 字符 vs java 去横线 32 字符)致潜在去重/匹配 bug。**零新 native 方法**(规避 1.1d sig 陷阱;1.5 纯 rust struct 字段格式,无 JNI bridge 改动)。见 tasks.md 1.5a-1.5c。

**保留 java 边界**(38 类全保留,0 删):POJO/数据契约(`BaseCard`/`Constant`/exception 28 类,java 异常必须 extends RuntimeException,rust trait/enum 不对应 java 异常层级);thin utility(`Loggers`/`LogManager`/`LazyLogger`/`DefaultLogger`/`LoggerProtocol`/`SslUtils`/`SchemaUtils`/`ReactiveAdapters`,rust 各有等价方案 log crate/reqwest TLS/serde/tokio,两侧各用各的,同 `DefaultLogger` 注释「thin utility stays in Java」原则);codegen(`StatusCodeTemplate`/`StatusCodeSpec`/`ErrorMessageTemplate`,运行时 0 引用,候选阶段 B 清理)。**无 JniCommon bridge**(38 类无新增 native 需求)。

**UUID 格式跨边界说明**(源码验证):java UUID 格式**不一致**--部分去横线(`BaseCard.id`/`McpServerConfig.serverId`/`BackgroundCompletionAsyncEventEmitter.replyId`/`ContextProcessor.offloadHandle`/`AgentStreamEventEmitter`/`A2ATransformer.message_id`),部分保留横线(`AgentSessionApi.sessionId`/`Event.eventId`/`RunnerConfig.instanceId`/`ModelClientConfig.clientId`/`McpAsyncTaskRunner.correlationId`)。rust 现状全用带横线 `Uuid::new_v4().to_string()`。1.5a 仅对齐 `BaseCard.id`(common 范围,java 去横线);其他模块 rust UUID 生成点(`session`/`event`/`instance`/`client` id)java 对应字段多保留横线,rust 现状已匹配,**各模块下沉阶段(2-5)逐个核对 java 对应字段格式**(若 java 去横线则 rust 同步 `.simple()`)。

### 2.7 context 能力盘点 + 差距(阶段 2.2,逐类源码验证 2026-07-24)

`context` 19 类 2522 行,rust `context_engine/` 4661 行(超量 1.85×),JNI 桥接 14 native 已就绪,rust 覆盖度 ~95%。真差距仅 4 处:

| 差距 | 处置 | 验证 |
|---|---|---|
| (G1)`ContextEngineConfig.validate()` rust 无 | 补 rust `validate() -> Result<(), String>` 镜像 java 4 条 gt=0 校验 | +5 测试 |
| (G2)`offload_messages` Filesystem 分支 no-op fallback | `SysOperationRuntime` 加同步 `write_file_sync`(core 不能 block_on jni TOKIO_RUNTIME);`ModelContext` 加 `sys_operation` 字段;`ProcessorContext` trait 加 `sys_operation()` 默认 None;Filesystem 分支:有 sysop→write_file_sync,无 sysop→绝对路径 std::fs::write(对齐 java `sysOperation==null` Files.writeString),失败回 in-memory | +3 测试 |
| (G3)`compressContext` JNI 桥接缺 | `ce_context_compress` native + 注册(rust `compress_context` 已实现);`JniContextEngine.nativeContextCompress` + `compress` wrapper;`JniModelContext.compressContext` override(原 java 抛 UnsupportedOperationException) | mvn compile + e2e 起服务验证 JNI_OnLoad |
| (G4)`SessionLockedModelContext.unwrapFully` 缺 | 补 `unwrapFully` 公共静态方法 + `unwrap()` 改 public,对齐 extension 版本(`UaCommitHelper:206` 真用) | mvn compile(extension override 副本同签名兼容) |

**保留 java(13 类,已对齐不下沉)**:POJO 7(`ContextStats`/`ContextWindow`/`ContextEngineConfig`/`ContextEvent`/`OffloadMessages`+4 子类/`OffloadMixin` serde 镜像);interface/abstract 4(`ModelContext`/`OffloadCapableContext`/`StatefulContext`/`TokenCounter` rust trait/concrete 对应,java 类型系统保留供 demo 扩展点如 `UppercaseRoleContextProcessor extends ContextProcessor`);并发原语 2(`SessionSharedBufferLock`/`SessionLockedModelContext` JVM ReentrantLock,rust 用 Arc<Mutex> 等价)。

**方向性确认保留 java(非缺口)**:`ContextEngine.contextPool`/`loadStateFromSession`/`coerceMessages`/`processContextId`/`PROCESSOR_REGISTRY`/`registerProcessor` 是**有意保留的 per-engine java 缓存层**(java 注释明确"Do NOT consult global Rust CONTEXT_REGISTRY"——rust `CONTEXT_REGISTRY` 是全局的,跨 engine 实例会泄漏 stale shared-buffer pollution,下沉到 rust = 重复造全局 registry)。`registerProcessor(Class)` 反射路径保留 java,demo 的 Java processor 子类当前 disabled 不真生效,rust `build_processors` 有"warn skip"防御,Java host processor 经 JNI 反调桥接作为独立子任务推迟。

**延后(不在 2.2 范围)**:`CockpitContextEngine` 依赖 `controller.ControllerConfig`+`CockpitControllerConfigSupport` → 阶段 3 controller 下沉后处理;`ContextEngine.loadStateFromSession` rust 化依赖 session 桥接统一;Java host processor 桥接独立子任务。

### 2.8 sysop 能力盘点 + 差距(阶段 2.3,逐类源码验证 2026-07-24)

`sysop` 24 类 1079 行,rust `sys_operation/` 510 行(4 文件:`runtime.rs` 399 + `card.rs` 63 + `config.rs` 45 + `mod.rs` 3)。**真下沉已在阶段 0(初始 rust 镜像)+ 2.2b2(`write_file_sync` 同步变体)完成**——rust `SysOperationRuntime` 覆盖 fs 4(read/write/list/search)+ code 1(execute_code)+ shell 1(execute_cmd)全套,java `Local*Operation` 已全部薄壳委托 native。本阶段(2.3)结论:**0 代码变更,纯文档+核实**。

逐类分类(24 类):

| 分类 | 类(行数) | rust 对应 | 处置 |
|---|---|---|---|
| 入口委托(已薄壳) | `SysOperation`(103,fs/code/shell→Local→native) | `SysOperationRuntime` 全套 | ✅ 已下沉,java 保留薄壳入口供 demo |
| 本地操作(已薄壳) | `LocalFsOperation`(105)/`LocalShellOperation`(46)/`LocalCodeOperation`(49) | rust runtime 6 method | ✅ 已下沉,java 仅委托 native |
| 卡片 POJO | `SysOperationCard`(245) | `card.rs`(63 serde 镜像) | ✅ R-3 JSON 中转,字段已对齐 |
| 抽象基类(java 类型系统) | `BaseOperation`(43)/`BaseFsOperation`(46)/`BaseCodeOperation`(26)/`BaseShellOperation`(27) | rust 无(直接 impl Runtime,无继承层) | 保留 java 抽象层级供 demo 扩展点 |
| 枚举 | `OperationMode`(41,LOCAL/...) | rust 用 enum 等价但内联 | 保留 java 枚举 |
| 代理 | `ToolIdProxy`(47) | rust 无对应(java 反射桥接用) | 保留 java |
| 配置 POJO | `LocalWorkConfig`(39)/`SandboxGatewayConfig`(52) | rust 无 mirror | 保留 java POJO |
| 结果 POJO(11) | `BaseResult`(41)+`ExecuteCmdData/Result`(17/15)+`ExecuteCodeData/Result`(19/18)+`ListFilesResult`(16)+`ReadFileData/Result`(18/19)+`SearchFilesResult`(16)+`WriteFileData/Result`(16/15) | rust Outcome 结构 serde 镜像 | ✅ R-3 JSON 中转,保留 java POJO |

**方向性确认(非缺口)**:
- `shellAllowlist`:`LocalWorkConfig.java:31` 定义 24 条默认命令白名单,**全代码库无消费方**(grep 确认仅定义行,`LocalShellOperation.executeCmd` 不做白名单过滤,直接委托 native;rust `execute_cmd` 也不过滤)。属**死字段**(java 定义了从不用),rust 不镜像是正确的,非安全功能缺失。
- `SandboxGatewayConfig`:`SysOperationCard.gatewayConfig` 字段持纯 java POJO,**rust 0 consumer**(grep 确认 rust 无 `SandboxGateway`/`sandbox_gateway`),保留 java 配置持有者。sandbox 模式为**设计未实现**(无 runtime 消费方),不属 2.3 下沉缺口。
- `ToolIdProxy`:java 反射桥接辅助类,rust 无对应类型系统需求,保留 java。

**保留 java 边界(不下沉)**:所有 24 类保留 java(薄壳入口 4 + 抽象基类 4 + POJO 14 + 枚举 1 + 代理 1),符合"POJO 保留 java / 薄壳保留 java"原则。rust 侧实现完整,无方向性缺口。

### 2.9 workflow 能力盘点 + 差距(阶段 2.4,逐类源码验证 2026-07-24)

`workflow` 2 类 216 行(`WorkflowCard` 201 + `WorkflowChunk` 15),rust **0 实现 0 consumer**(rust 无 `workflow/` 模块,仅 `single_agent/ability.rs:18` 有 `Workflow(serde_json::Value)` 占位 variant)。本阶段(2.4)结论:**0 代码变更,纯文档+核实**。

| 类(行数) | 性质 | rust 对应 | 处置 |
|---|---|---|---|
| `WorkflowCard`(201,`extends BaseCard`) | POJO + Builder | rust 无(占位 `serde_json::Value`) | 保留 java POJO(R-3 JSON 中转时透明序列化) |
| `WorkflowChunk`(15,`interface extends StreamSchema`) | 标记接口 | rust 无对应 | 保留 java 接口 |

**方向性确认(非缺口,设计意图)**:workflow 的真实消费方是 extension `CockpitAbilityManager`(`instanceof WorkflowCard` 做类型判别,line 541/544)——属 java 侧类型判别,非 rust 执行路径。rust `Ability::Workflow` 是占位,设计上 workflow 的"编排执行"能力本就由上层 singleagent/controller(java 薄壳)驱动,rust 不持有 workflow 执行逻辑(符合"sysop/workflow 保留 java 薄壳"原则)。rust 0 consumer = 无下沉必要,保留 java 薄壳 POJO + 标记接口供 demo/extension 类型判别。

### 2.10 session 能力盘点 + 差距(阶段 2.1,逐类源码验证 2026-07-24)

`session` 44 类 5163 行(java)vs rust `session/` 10 文件 3447 行。**rust 已有 22 类对应 struct/enum/trait**,20 类 java 无 rust 对应。本阶段(2.1)结论:**0 代码变更,纯文档 + 逐类源码核实**(`JniAgentSessionApi.java` 仅注释更新,不改 native 声明/方法签名)。核心是**架构真相核实**——决定 java `AgentSessionApi` 全能力是否需要在阶段 2 接线下沉。

#### 架构真相:rust 用 minimal `Session` struct,java 用对象图层,两者不共享对象

- **rust `Session` struct**(`session.rs:19`,178 行)= **活跃生产路径**,被 `react_agent.rs`/`controller_agent.rs`/`react_task_executor.rs`/`single_agent/react_agent.rs` 大量 `create_agent_session()` 构造使用。**完全镜像 java `Session` interface**(64 行,`getSessionId`/`getState`/`updateState`/`writeStream`/`setCurrentOperatorId`/`getCurrentOperatorId`)+ 6 测试。
- **跨 rust↔java 边界只传 `session_id: String` + event JSON**:rust `JniEventHandler.handle_input` 调 java `handleInput(eventJson, session_id)`(`controller_agent.rs:310`),rust `JniTaskExecutor.execute_ability` 调 java `executeAbility(task_id, session_id)`(`controller_agent.rs:482`)。**rust 从不从 java 拿 `AgentSessionApi`/`Session` 对象回来用**(grep 确认 0 hit)。
- **java `AgentSessionApi`/`AgentSession`/`CockpitAgentSessionApi` 是 java controller(阶段 3)+ singleagent(阶段 5)的 java 对象图**:task-scoped stream routing(`CockpitAgentSessionApi.writeStreamForTask`)、ref-counted stream reopen(`SessionStreamRefRegistry.getRefCount`)、java reflection 私有字段访问(`RUN_STATE_FIELD`/`EMITTER_CLOSED_FIELD`)、callback 反射调度(`CallbackManager` 用 `Method.invoke` 调用户 java `BaseHandler` 子类)。全绑 JVM,不跨 rust 边界。

#### navi POI 生产路径核实(全 java controller)

```
HostReActAgent(extends ReActControllerAgent)
  → ReActControllerAgent.invokeController(inputs, session)
  → toAgentSession(session)                    // 包装 java CockpitAgentSessionApi
  → Controller.invoke(inputEvent, agentSession) // 纯 java Controller(Controller.java:302)
    → stream(inputs, session, modes)
      → restoreTaskManagerState(session)       // session.getState("controller")
      → taskScheduler.getSessions().put(sessionId, session)  // java Map 缓存 java 对象
      → eventQueue.subscribe(agentId, sessionId)   // rust JniEventQueue 桥接(阶段0/1 已做)
      → eventQueue.publishEvent(agentId, session, inputs)  // 跨边界只传 sessionId+eventJson
      → emitCompletionSignalIfIdle(session)     // session.writeStream
```

`ReactLoop.java`(1615 行)22 处方法签名传 `AgentSessionApi`,**实际行为调用仅 3 个 `Session` interface method**:`getSessionId`(大量)+ `updateState`(1 处 line 1387)+ `writeStream`(1 处 line 1388)。rust `Session` struct 三者已实现。`Controller.saveTaskManagerState`/`restoreTaskManagerState`/`emitCompletionSignalIfIdle` 同样只用 `getState`/`updateState`/`writeStream`。**rust `single_agent/react_agent.rs::react_loop_invoke`(592 行真 ReAct 循环)是另一条 agent 注册路径(`JniReActAgent`),navi 不走它**。

#### 44 类 4 组分类

| 组 | 类数 | rust 对应 | demo 用 | 处置 |
|---|---|---|---|---|
| **A. rust Session struct 已覆盖** | 1(`Session` interface) | `Session` struct ✅ | 13 | 已下沉,跨边界契约已通 |
| **B. rust 已有等价 struct** | 17(`AgentSessionApi`/`CockpitAgentSessionApi`/`WorkflowSessionApi`/`internal.AgentSession`/`SessionStreamRefRegistry`/`TraceSchema`/`AgentCard`+`Config`+`AgentConfigMeta`/`SessionState`+`State`(via SessionState)/`OutputSchema`+`StreamMode`+`AsyncStreamQueue`+`StreamEmitter`+`StreamWriter`+`StreamWriterManager`/`InMemoryCheckpointer`+`Checkpointer` trait/`SessionSnapshot`+`WorkflowSnapshot`/`InteractiveInput`+`AgentInterrupt`+`SimpleAgentInteraction`) | rust 各 struct/enum/trait ✅ | 多数 | 实现已对齐,java 侧作薄壳/java 对象图保留 |
| **C. 纯 java 类型系统/POJO/常量(无 rust 对应)** | 20 | rust 无(设计性) | 部分 | 保留 java(理由见下) |
| **D. 桥接壳未接线** | 1(`JniAgentSessionApi`) | rust `agent_session.rs` 孤儿 | 0(内部) | 注释更新,保留待阶段5 |

#### C 组 20 类保留 java 的理由(逐类方向性核实)

- **`BaseSession`(abstract,135)**:java 类型系统扩展层(`Session`→全子系统访问),rust 用 `AgentSession` concrete 直接聚合无继承层。保留 java 供 `internal.AgentSession extends BaseSession`。
- **`SessionContextHolder`(49,demo 1)**:`ThreadLocal<Session>` 持 **java Session 对象**,JVM thread-local,rust 等价 `task_local!` 但不持 java 对象。保留 java(被 `CockpitAbilityManager`/`AbilityManager` 用,阶段5)。
- **`CallbackManager`+`BaseHandler`+`TriggerEvent`(281,demo 0)**:**纯 java 反射调度器**(`handler.getClass().getMethods()` + `Method.invoke` 调用户 java `BaseHandler` 子类)。回调 handler 是用户 java 类,**无法下沉 rust**(JVM 反射绑定)。保留 java。
- **`CheckpointerFactory`(46,demo 2)**:静态 `defaultCheckpointer` 持 java `Checkpointer` 对象。rust 已有等价 `set_default_checkpointer`/`get_default_checkpointer`/`has_persistent_default`/`default_inmemory`(`checkpointer/mod.rs`),但持 rust trait 对象。两对象图分离,java factory 供 java controller 用。保留 java。
- **`PersistenceCheckpointer`(53,demo 0)**:**注释明确 STUB**,`save`/`recover`/`clear` 全 no-op("Rust ReActAgent does not currently checkpoint"),jiuwen_sa_java 只构造+设默认。设计未实现。保留 java STUB。
- **state 9 类(745 行)**(`AgentStateCollection`/`CommitStateLike`/`InMemoryCommitState`/`InMemoryState`/`InMemoryStateLike`/`ReadableState`/`RecoverableState`/`State`/`StateLike`/`WorkflowCommitState`/`WorkflowStateCollection`):java state 分区对象图(global/agent/trace),rust 等价 `SessionState`(`state.rs`,update_global/get_global/dump/clear)。但 java `AgentStateCollection` 是 java `AgentSession` 的 java 字段被 java controller 直接操作。保留 java 对象图。
- **`CustomSchema`(65,demo 1)+`StreamSchema`(11,demo 1)**:`CustomSchema` POJO implements `WorkflowChunk`(workflow marker,2.4 已确认保留 java),`StreamSchema` 空 marker interface。纯 POJO,rust `OutputSchema` 已覆盖 schema 类型。保留 java POJO。
- **`SessionUtils`(527,demo 0)**:纯 java 嵌套路径解析工具(`${xxx.yyy}` ref path、`splitNestedPath`、`camelToSnake`),服务 java callback ref-path 解析。rust 无 consumer(callback 反射不下沉)。保留 java 工具。

#### 唯一决策点:`JniAgentSessionApi` 桥接壳(选项 B,不接线,保留待阶段5)

`JniAgentSessionApi.java`(9 native 声明 + 4 wrapper)和 rust `agent_session.rs`(1308 行,79 pub fn)都是**孤儿**——java 桥接壳未调(rust JNI_OnLoad 未注册,无 `jni_agent_session.rs` 文件)、rust `AgentSessionApi` struct 无 consumer。**处置:保留不动**(不删——删了阶段5 要用得重写;留着作阶段5 singleagent 下沉 java controller 时的桥接预备),`JniAgentSessionApi.java` 注释更新标注阶段2 不接线理由 + 阶段5 预案。

**不接线的理由(源码核实)**:
1. java `AgentSessionApi` 真实 consumer 是 java controller(阶段3)+singleagent(阶段5),阶段2 接线 = 无上层 consumer 的半截下沉(1.4 教训重演:rust 实现了但无 consumer 链路 = 死代码)
2. 接线需双 state 图同步:java `CockpitAgentSessionApi` override `writeStream` task-routing + reflection 访问 `runState`/`emitter.isClosed` 私有字段会失效,rust/java 双对象图同步地狱
3. rust `Session` minimal struct 已是活跃生产路径,java `Session` interface 契约已对齐——跨边界已通,navi POI e2e 已验证 6/6
4. 阶段5 singleagent 下沉 java controller 时,java `AgentSessionApi` 的 java 对象图与 rust `Session` 可统一(controller 改走 rust,session 对象图随之 rust 化),`JniAgentSessionApi` 桥接壳那时再接线有明确 consumer;若双图问题阶段5 不可解,可重新设计——阶段2 不接线不阻塞阶段5

#### 延后(不在 2.1 范围)

- `JniAgentSessionApi` 9 native 接线 + rust `jni_agent_session.rs` 注册 → 阶段5 singleagent 下沉 java controller 后处理(那时有真 consumer)
- `CallbackManager` java 反射调度 → 无法下沉(JVM 反射绑定用户 java handler 子类),永久保留 java
- state 9 类 java 对象图 → 阶段5 java controller rust 化时统一
- `SessionUtils` 527 行 → rust 无 consumer(callback 不下沉),保留 java

## 3. 下沉模式详解(JNI bridge)

### 3.1 桥接模式(参考已有 9 native 类)

```
java 类(薄接口)              JNI bridge(rust)           rust 实现
┌──────────────┐  native方法  ┌──────────────┐  调用   ┌──────────────┐
│ ReactLoop    │ ──────────→ │ JniReactLoop │ ──────→ │ react_task   │
│ (public API  │              │ (jni_*.rs)   │         │ _executor.rs │
│  保留,方法体 │ ←────────── │              │ ←────── │              │
│  native)     │  返回值/JNI  │              │  结果   │              │
└──────────────┘  回调 java   └──────────────┘         └──────────────┘
```

- **java 侧**:类/方法签名/字段不变,方法体改 `private native ...` + `System.loadLibrary` 已在 JniRunner 静态块完成
- **JNI bridge**(`crates/openjiuwen-jni/src/jni_*.rs`):`#[no_mangle] pub extern "system" fn Java_com_openjiuwen_core_...`,参数 `JNIEnv`/`JClass`/`JObject`,通过 `JNIEnv` 读 java 字段/调 java 方法(回调),转 rust 调用
- **rust 实现**(`crates/openjiuwen-core/src/`):核心逻辑,接收 rust struct(由 java 对象转换),返回 rust struct(转回 java)

### 3.2 已有 bridge 参考

`JniRunner`/`JniController`/`JniContextEngine` 已建立模式:
- 对象句柄:`JObject` -> 全局引用存 rust 侧 `Box<T>` 或 java 字段存 long handle
- POJO 转换:java POJO <-> JSON string <-> rust struct(serde,见 §7)
- 集合转换:`JList`/`JMap` <-> `Vec`/`HashMap`
- 回调 java:rust 通过 `JNIEnv` 调 java 方法(如 ReactLoop relay chunk 回调 emitter)

## 4. 模块依赖分析(rust 侧,源码验证)

### 4.1 rust 侧依赖链(已通过 grep `use crate::` 验证)

```
common ←── foundation ←── context_engine ←── controller ←── single_agent
                              ↑                  ↑              ↑
                              └── session ───────┴──────────────┘
```

- `foundation` rust **自包含**:仅 `use crate::common::exception::{BaseError, StatusCode}` + `use crate::common::schema::BaseCard`,**不依赖 controller/singleagent/session/context**(R-2 ✅ 验证)
- `context_engine` 依赖 `foundation`(`BaseMessage`/`ToolInfo`/`ToolCall` 多处,R-5 ✅ 验证)
- `controller` 依赖 `context_engine`/`session`/`single_agent`(`AbilityManager`/`AgentCard`/`ReActAgent`)
- `single_agent` 依赖 `foundation`/`controller`/`context_engine`/`session`(最上层,依赖最多)
- **rust 侧循环**:`controller` ↔ `single_agent`(controller 用 single_agent 的 AbilityManager/AgentCard/ReActAgent;single_agent 用 controller 的 Controller/ControllerConfig/EventHandler/InputEvent)

### 4.2 java 侧 foundation 循环的真相(R-1 关键修正)

java 依赖矩阵显示 `foundation` 依赖 `controller`(13)/`singleagent`(15),但源码验证发现:**这些依赖全部集中在 `foundation/tool/mcp/tasks/`(14 类)+ `CockpitMcpTool`**,引用的是:
- controller:`Controller`/`CockpitController`/`controller.schema.*`(`ControllerOutputChunk`/`ControllerOutputPayload`/`InputEvent`/`EventType`/`DataFrame`/`Event`/`Task`)
- singleagent:`rail.*`(`AgentRail`/`AgentCallbackContext`/`ModelCallInputs`/`ToolCallInputs`)、`delegation.*`(`AsyncDelegationBridge`/`AsyncDelegationBridgeRegistry`/`RemoteDelegationProgressPayload`/`InFlightDelegationKeys`/`PendingRemoteDelegationKeys`/`DeferredA2aHandoffSettle`)、`stream.*`(`AgentStreamEvent`/`AgentStreamEventType`)

**结论**:`foundation` 核心部分(`llm`/`tool` 基础/`mcp` client)rust 自包含,无循环。循环仅来自 `mcp/tasks`(异步任务编排,逻辑上更接近 controller/singleagent 编排层)。处理见 §6.1。

## 5. 下沉顺序设计(6 阶段)

### 5.1 顺序与依据

| 阶段 | 模块 | 依据 |
|------|------|------|
| 1 | common + foundation(llm+tool+mcp-client) | foundation rust 自包含(R-2),被 context(38)大依赖,先下沉让 context 阶段 2 直接用 rust foundation(R-5) |
| 2 | session + context + sysop + workflow | context 依赖 foundation(38)已 rust,下沉顺;sysop/workflow 保留薄壳 |
| 3 | controller | 编排核心,循环 singleagent;`Controller`/`TaskScheduler`/`EventQueue` 已 native |
| 4 | runner | `Runner` 已 native,执行层 |
| 5 | singleagent | 最上层,demo 用最多(30);循环 controller/foundation 已先下沉 |
| 6 | 验证 + mcp/tasks 下沉 + 清理 | singleagent 已 rust,mcp/tasks(R-1 延后)此时下沉无循环 |

### 5.2 顺序调整理由(用户决策:阶段 1/2 互换)

原方案先 session/context(阶段 1),后 foundation(阶段 2)。问题:`context` 依赖 `foundation` 38 处,若 context 先下沉,rust context 需 38 处 JNI 回调 java foundation(大量回调,复杂且慢)。

调整后 foundation 先下沉(阶段 1):`context` 阶段 2 下沉时直接用 rust foundation(零 JNI 回调)。`foundation` 自身虽 java 侧 mcp/tasks 依赖 controller/singleagent,但该部分延后(§6.1),foundation 核心下沉无循环。净收益:消除 context→foundation 38 处 JNI 回调,仅引入 mcp/tasks 7 类真耦合延后(可控,另 21 类纯逻辑随消费端在阶段 3/5/6.3 下沉,见 §6.1)。

## 6. 循环依赖处理

### 6.1 mcp/tasks 延后(R-1,阶段 1 → 阶段 6.3,2026-07-24 逐文件复核修正)

`foundation/tool/mcp/tasks`(27 类)+ `CockpitMcpTool` 原笼统标"15 类依赖 controller/singleagent"。逐文件 `import` 边界复核后分两档:

- **7 类真耦合 controller/singleagent/session(延后 6.3)**:`McpAsyncTaskContext`(758 行)/`McpAsyncTaskProgressEventPublisher`/`McpAsyncTaskProgressPayload`/`McpAsyncTaskRunner`/`McpInputRespRail`/`McpSessionStreamSupport`/`CockpitMcpTool`(358 行)—— 直接 import `controller.*`/`singleagent.*`/`session.*`,必须等阶段 3/5 下沉后 rust 化
- **21 类 0 跨模块依赖纯逻辑/工具/POJO(随消费端下沉,非 R-1 阻塞)**:`McpTaskPoller`/`McpTaskJsonRpc`/`McpInputRespJsonUtil`/`McpPendingInputRegistry`/`McpAsyncTaskPrompts`/`RustCapabilitiesMcpClient`/`McpTaskRpcSteps` 等 21 类只 import `common`(已 rust)/`foundation`(已 rust)/mcp SDK,**不依赖 controller/singleagent/session/context/runner**;但其 java consumer 分布在:`CockpitMcpTool`(延后 6.3)/`CockpitSdkMcpClient`+`CockpitMcpClientRegistrar`(sdk 4 类,留 java)/`ReactLoop`+`ReActTaskExecutor`+`BackgroundCompletionAsyncEventEmitter`(controller 阶段 3)/`CockpitAbilityManager`+`BackgroundDelegationResultPublisher`(singleagent 阶段 5)

阶段 1 策略(决策:**21 类随消费端下沉,不在阶段 1 下沉**):
- **保留 java 实现不变**(不下沉、不改薄壳),7 类真耦合 + 21 类纯逻辑均继续纯 java 运行
- **不在阶段 1 下沉 21 类纯逻辑**:rust 侧下沉后无 consumer 链路 = 死代码,e2e 验证不到(POJO 中转那种 JSON 边界触达不到 task 编排逻辑),违背"每步验证"原则;且 `McpAsyncTaskContext`(758 行,真耦合)无论何时都留 6.3,21 类单独下沉价值有限。**21 类随消费端下沉**:阶段 3 controller 下沉 `ReactLoop`/`ReActTaskExecutor` 时一并 rust 化其引用的 task 类,阶段 5 singleagent 下沉 `CockpitAbilityManager` 时同;`CockpitMcpTool`+其消费的 task 类一并留 6.3
- `mcp` client 基础(`McpClient`/`McpClientFactory`/`McpServerConfig`/`McpToolCard`)阶段 1 已下沉(rust `streamable_http_client`/`stdio_client` 自包含,1.3 完成)
- 阶段 6.3:singleagent/controller 已 rust 化,7 类真耦合 + `CockpitMcpTool`+其消费的 task 类此时下沉,rust 侧直接用 rust controller/singleagent(无 JNI 回调);阶段 3/5 已下沉的 task 类此时对齐

**风险**:阶段 1-5 期间 mcp/tasks 是 java,调用已下沉的 rust mcp-client 需 JNI(java mcp/tasks -> native -> rust mcp-client)。可接受(mcp-client 是基础能力,mcp/tasks 是编排,边界清晰)。

### 6.2 controller↔singleagent 循环(R-6,阶段 3/5)

rust 侧真实循环(controller 用 single_agent;single_agent 用 controller)。处理:
- 阶段 3 下沉 controller:controller rust 实现依赖 `single_agent::ability::AbilityManager`/`card::AgentCard`/`react_agent::ReActAgent`(未下沉)。定义 rust trait 抽象 controller 所需的 singleagent 能力(`AgentPort`:提供 ability 查询/agent card/react 执行),controller 调 trait;阶段 3 用 JNI 回调桩实现 trait(回调 java singleagent),阶段 5 singleagent 下沉后替换为 rust 原生实现。
- 阶段 5 下沉 singleagent:singleagent rust 实现依赖 `controller::base::Controller`(已 rust)。此时直接用 rust controller(无回调),并替换阶段 3 的 `AgentPort` JNI 桩为原生。

**接口解耦原则**:循环模块的类保留 java public API(稳定契约),rust 侧通过 trait(port)解耦,下沉顺序保证被依赖方先 rust 化(或用 JNI 桩过渡)。

## 7. POJO 保留 java 的 JNI 转换策略(R-3)

### 7.1 转换模式(JSON 中转)

`foundation/llm/schema` 消息类(`AssistantMessage`/`UserMessage`/`SystemMessage`/`ToolMessage`/`BaseMessage`/`ToolCall`/`ModelRequestConfig`)保留 java POJO。rust foundation 调 LLM 时需 java POJO <-> rust struct 转换:

```
java AssistantMessage ──toJson()──→ JSON string ──serde_json::from_str──→ rust AssistantMessage
rust AssistantMessage ──serde_json::to_string──→ JSON string ──fromJson()──→ java AssistantMessage
```

### 7.2 字段对齐(源码验证 ✅,1.6 审计补全)

rust `BaseMessage`/`AssistantMessage`/`ToolCall` 结构已与 java 对齐:
- `BaseMessage`:role/content/name/tool_call_id/tool_calls/reasoning_content/metadata
- `AssistantMessage`:role/content/tool_calls/usage_metadata/finish_reason/reasoning_content/prompt_token_ids/completion_token_ids/logprobs/name/metadata
- `ToolCall`:id/type_/name/arguments/index,其中 `type_` 用 `#[serde(rename = "type")]`(处理 rust 关键字 <-> java `type`)

**已有经验**:`ToolCall` 注释记载 car_control 用例 120303 错误(`invalid messages json`),根因是 serde 未重命名 `type_` -> `type`,导致 java ToolCall(`"type":"function"`)反序列化失败。已修复。证明 JSON 中转模式成熟。

**1.6 字段完备性审计(14 schema 类逐字段核对)修复**:
- `ModelClientConfig.custom_headers`:加 `#[serde(rename = "headers")]`。rust `OpenAIModelClient::build_request` 实际读此字段发 HTTP header,但 java `@JsonProperty("headers")` 发 "headers" 反序列化到 rust `custom_headers`(无 rename)为 None,自定义 header(鉴权/代理)静默丢失。**当前激活路径**。
- `ModelRequestConfig`:补 `user`/`seed`/`extra_fields`。java POJO 有 user(OpenAI end-user id)/seed(可复现性)/extraFields(`@JsonAnyGetter` 平铺 frequency_penalty/presence_penalty 等),rust 无则 java->rust 丢弃。`extra_fields` 用 `#[serde(flatten)] Option<Value>` 捕获未知 key;`build_request_body_with_config` 透传 user/seed/extra_fields 到 OpenAI 请求。
- `AssistantMessageChunk`:补 `finish_reason`。OpenAI streaming 最后 chunk 的 choice.finish_reason(stop/tool_calls/length)rust 丢弃,java 收不到终止原因。chunk.rs 加字段 + `add()` 取 latter + client.rs stream 解析 choice.finish_reason。
- `AudioGenerationResponse.audio_data`/`VideoGenerationResponse.video_data`:`Vec<u8>` -> `String`(base64)。jackson byte[] 序列化为 base64 字符串,serde Vec<u8> 序列化为 JSON number array,不兼容。当前 rust `generate_speech/video` 抛 not implemented(schema 对齐为后续实现铺路)。

**1.6 审计"不修"决策(方向性核对,避免误报)**:
- `UsageMetadata` java 7 个监控字段(code/errMsg/totalLatency/firstTokenTime/requestStartTime/prompt/taskId):rust `parse_invoke_response` 只从 provider 取 token 计数,**不产生**这些 java 业务监控字段;rust->java 时 jackson 缺失字段用默认值,java 业务层自填。不修。
- `AssistantMessage.parser_content`:java output parser 后处理产物,rust 不产生。不修。
- `ModelRequestConfig.model_name` `alias="model"`:当前只 java->rust 单向(Model 构造),alias 够用,改 rename 无收益引风险。不修。
- `AssistantMessageChunk.content` `Option<String>` vs java `Object`:OpenAI streaming delta.content 都是 String,multimodal 不在 streaming,当前无影响;改类型牵连 `add()` 合并逻辑。不修(标已知限制)。

### 7.3 JniMessageCodec

新增 `crates/openjiuwen-jni/src/jni_message_codec.rs`:
- `jobject_to_message(env, jobj) -> Result<BaseMessage>`:读 java POJO 字段 -> JSON -> serde 反序列化(或直接读字段逐个转)
- `message_to_jobject(env, msg) -> Result<JObject>`:rust struct -> serde 序列化 -> JSON -> java `new AssistantMessage(json)` 或逐字段 set
- 优先 JSON 中转(简单、字段完备性由 serde 保证);性能敏感路径(如 chunk 流)可逐字段转换

## 8. rust/java 行为差异对齐(R-4)

### 8.1 ReactLoop relay-raw-chunks

git log `26f6061 refactor(jni): drop streamEvents/adaptChunk from core ReActAgent, relay raw chunks` 已重构 rust `ReActAgent` 为 relay raw chunks(不再 adaptChunk)。java `controller/react/ReactLoop.java`(222 行)是 cockpit 迁移版本,可能保留旧 adaptChunk 行为。

阶段 3 下沉 `ReactLoop` 时核对:
- rust 侧对应 `controller/modules/react_task_executor.rs`(125 行)+ `single_agent/react_agent.rs`
- 以 **rust 行为为准**(relay raw chunks),java ReactLoop 薄接口化后方法体调 native,rust 实现按 relay-raw-chunks
- 验证:e2e carcontrol(流式工具调用)+ navi POI(stream events)行为对比 java 模式基线

### 8.2 其他已知差异(本会话发现)

- `CockpitControllerUaSupport.wireCheckpointPersist`:cockpit 新增,rust 侧无(本会话批量 cp 致编译错误,已 git checkout 还原)。下沉 controller 时核对。
- `CockpitAbilityManager` `RemoteA2aProgressSpeakBridge.forward` 签名:cockpit 4 参数 vs rust 3 参数。下沉 singleagent 时核对。
- `McpAsyncTaskContext.buildFailedPrompt`:cockpit 新增,rust 无。下沉 mcp/tasks(阶段 6.3)时核对。

下沉原则:**以 rust 仓已有实现为准**,java 薄接口对齐 rust;cockpit 专有新增方法若 demo 不用,java 侧删除(不影响 demo)。

## 9. JNI bridge 设计

### 9.1 新增 bridge 类

| bridge | 阶段 | 对应模块 | 参考 |
|--------|------|----------|------|
| `JniCommon` | 1 | common(Loggers/工具) | - |
| `JniFoundation` | 1 | foundation(llm client/tool base/mcp client) | `JniRunner` |
| `JniMessageCodec` | 1 | POJO 转换(§7) | `jni_chunk_merge.rs` |
| `JniSession` | 2 | session(补全) | `JniContextEngine` |
| `JniContextEngine` 扩展 | 2 | context(补全,已有 1 native) | 已有 |
| `JniSysop` | 2 | sysop 薄壳 | - |
| `JniController` 扩展 | 3 | controller(补全,已有 3 native) | 已有 |
| `JniRunner` 扩展 | 4 | runner(补全,已有 1 native) | 已有 |
| `JniSingleAgent` | 5 | singleagent | `JniController` |
| `JniMcpTasks` | 6 | mcp/tasks(延后) | - |

### 9.2 对象生命周期

- **短生命周期对象**(方法内):JNI 局部引用,方法结束自动释放
- **长生命周期对象**(session/agent):java 字段存 `long handle`(rust `Box::into_raw`),native 方法用 handle 取回 `&T`/`&mut T`;finalize 时 native 释放(`Box::from_raw`)
- **回调 java**:rust 持有 `JNIEnv` + 全局引用(`GlobalRef`),通过 `JNIEnv::call_method` 调 java 方法(如 emitter.emit)

## 10. 关键风险验证

### R-1: mcp/tasks 循环依赖(阶段 1 风险)

- **风险**:`foundation/tool/mcp/tasks`(27 类)+ `CockpitMcpTool` 依赖未下沉的 controller/singleagent,阶段 1 下沉会循环卡住
- **验证(✅ 已完成,源码级,2026-07-24 逐文件复核)**:
  - `grep use crate:: foundation/` 确认 foundation rust 只依赖 `common::exception` + `common::schema::BaseCard`,**不依赖 controller/singleagent**
  - `grep import foundation/ controller|singleagent` 确认 java foundation 对 controller/singleagent 的依赖**集中在 mcp/tasks + CockpitMcpTool**(7 类真耦合:`McpAsyncTaskContext`/`McpAsyncTaskProgressEventPublisher`/`McpAsyncTaskProgressPayload`/`McpAsyncTaskRunner`/`McpInputRespRail`/`McpSessionStreamSupport`/`CockpitMcpTool`);另 21 类纯逻辑 0 跨模块依赖,但 java consumer 在 controller/singleagent/sdk,随消费端阶段 3/5/6.3 下沉(见 §6.1)
- **处理**:阶段 1 延后 mcp/tasks(7 类真耦合保留 java + 21 类纯逻辑随消费端,不下沉),阶段 6.3 下沉 7 类真耦合 + CockpitMcpTool(§6.1)
- **结论**:foundation 核心阶段 1 可独立下沉,无循环阻塞

### R-2: foundation rust 自包含性(阶段 1 风险)

- **风险**:foundation rust 若依赖 java common/session(未下沉),下沉需 JNI 回调 java
- **验证(✅ 已完成)**:`grep "use crate::" foundation/` 确认 foundation rust 仅依赖 `crate::common`(exception/schema),common 与 foundation 同阶段 1 下沉
- **结论**:foundation rust 自包含,阶段 1 下沉零 JNI 回调 java 其他模块

### R-3: POJO JNI 转换正确性(阶段 1 风险)

- **风险**:`llm.schema` 保留 java,rust foundation 调 LLM 需 java POJO <-> rust struct 转换,字段遗漏/类型不符致消息损坏
- **验证(✅ 已完成,1.6 逐字段审计补全)**:
  - rust `BaseMessage`/`AssistantMessage`/`ToolCall` 结构与 java POJO 字段对齐(§7.2)
  - `ToolCall` `#[serde(rename = "type")]` 注解 + car_control 120303 修复注释,证明 JSON 中转模式已验证
  - **1.6**:14 schema 类逐字段核对,修 4 处不对齐(ModelClientConfig headers rename / ModelRequestConfig user-seed-extra_fields / AssistantMessageChunk finish_reason / Generation*Response byte[]->String base64),3 处经方向性核对确认不修(UsageMetadata 监控字段/AssistantMessage.parser_content/ModelRequestConfig.model_name alias,均 java 业务层产物 rust 不产生或当前无回传路径)。详见 §7.2
- **处理**:JSON 中转 + `JniMessageCodec`(§7.3);e2e carcontrol(工具调用)+ navi POI 验证消息完整性
- **结论**:转换模式成熟,风险可控;1.6 审计后字段完备性已闭环

### R-4: ReactLoop 行为对齐(阶段 3 风险,待验证)

- **风险**:java `ReactLoop`(cockpit 迁移版,可能 adaptChunk)与 rust `react_task_executor`/`react_agent`(relay-raw-chunks)行为差异
- **验证(部分完成)**:
  - ✅ rust controller 无 `ReactLoop` 类,对应 `react_task_executor.rs`(125 行)
  - ✅ git log `26f6061` 确认 rust ReActAgent 已 relay raw chunks
  - ⏳ 阶段 3 spike:逐方法对比 java ReactLoop 与 rust react_task_executor,以 rust 为准
- **处理**:阶段 3 下沉时行为对齐(§8.1),e2e carcontrol/navi POI 对比基线
- **结论**:风险识别清晰,阶段 3 处理

### R-5: foundation 先下沉顺序(阶段 1 风险)

- **风险**:foundation 先下沉是否真让 context 阶段 2 受益(避免 JNI 回调)
- **验证(✅ 已完成)**:
  - `grep "use crate::foundation" context_engine/` 确认 context_engine 多处依赖 foundation(`BaseMessage`/`ToolInfo`/`ToolCall`,§4.1)
  - foundation rust 自包含(R-2),可独立先下沉
  - rust 依赖链 foundation <- context_engine <- controller <- single_agent(§4.1)
- **结论**:foundation 先下沉正确,context 阶段 2 直接用 rust foundation,零 JNI 回调

### R-6: controller↔singleagent 循环(阶段 3/5 风险,待验证)

- **风险**:rust 侧 controller↔singleagent 真实循环,下沉顺序错误卡住
- **验证(部分完成)**:
  - ✅ grep 确认 controller 用 single_agent(AbilityManager/AgentCard/ReActAgent),single_agent 用 controller(Controller/ControllerConfig/EventHandler/InputEvent)
  - ⏳ 阶段 3 spike:定义 `AgentPort` trait 抽象 controller 所需 singleagent 能力,验证 JNI 回调桩可行
- **处理**:阶段 3 controller 先下沉(JNI 回调桩),阶段 5 singleagent 下沉(替换原生,§6.2)
- **结论**:rust 循环真实,trait + JNI 桩过渡方案可行(参考阶段 0 已有 9 native 类的 bridge 经验)

## 11. 验证策略

### 11.1 每阶段验证(门禁)

1. `cargo test -p openjiuwen-core`(rust 单测)
2. `./build.sh --clean --install`(rust jar 重建,PyO3 maturin + cargo .so + mvn jar)
3. `mvn Jiuwen-BBP rust mode` BUILD SUCCESS(rust jar 集成)
4. e2e smoke(navi POI 6/6 基线 + carcontrol + 跨领域并行不破坏)

### 11.2 阶段 6 全量验证

- 149 用例 e2e 通过率对比 java 模式基线
- rust jar 体积对比(java 薄接口化前后)
- 双实现消除确认(rust 唯一核心逻辑源)
- 循环依赖解耦确认(controller↔singleagent trait 全原生,mcp/tasks 已下沉)

### 11.3 回退策略

- 每阶段独立 git commit,失败可 `git revert` 单阶段
- java 薄接口化保留 public API,demo 不受影响(最坏情况:java 方法体 fallback 纯 java,但需保留原实现注释)
- rust jar 与 java jar 可共存(`switch-agent-core.py` rust/java 模式切换)

## 12. 不在范围

- `com.openjiuwen.extensions`(依赖 core,core 下沉完成后独立 proposal)
- `openjiuwen_demo`(不修改,仅 e2e 验证)
- `jiuwen-bbp` 仓(`openjiuwen_extension`/`openjiuwen_src` 只读参考)
- `openjiuwen_cockpit_eval`(不修改)

## 13. 关键风险验证总结

| 风险 | 阶段 | 状态 | 结论 |
|------|------|------|------|
| R-1 mcp/tasks 循环 | 1 | ✅ 源码验证 | foundation 核心自包含,mcp/tasks 延后阶段 6.3 |
| R-2 foundation 自包含 | 1 | ✅ 源码验证 | foundation rust 只依赖 common,零 JNI 回调 |
| R-3 POJO 转换 | 1 | ✅ 源码验证 | JSON 中转成熟(ToolCall type 重命名已验证) |
| R-4 ReactLoop 对齐 | 3 | ⏳ 阶段 3 spike | 以 rust relay-raw-chunks 为准 |
| R-5 foundation 先下沉 | 1 | ✅ 源码验证 | context 依赖 foundation 38 处,先下沉正确 |
| R-6 controller↔singleagent | 3/5 | ⏳ 阶段 3 spike | trait + JNI 桩过渡,阶段 5 替换原生 |

**阶段 1 启动门禁**:R-1/R-2/R-3/R-5 已源码验证通过,foundation 阶段 1 可启动实施。R-4/R-6 为阶段 3/5 风险,阶段 1 不阻塞。
