# Tasks: core-rust-sink

## 分阶段说明

`com.openjiuwen.core` 9 模块 ~45k 行 java 下沉 rust,按**依赖底层先 + 循环依赖协调 + demo 用类保留 java 接口**分 6 阶段。每阶段交付:rust 实现 + JNI bridge + java 薄接口化 + `mvn` rust jar 重建 + `mvn Jiuwen-BBP rust mode` + e2e smoke(navi POI 6/6 基线不破坏)。

**下沉模式 + 全能力下沉原则**(参考已有 9 个 native 类 `JniRunner`/`JniController`/`JniContextEngine`):
- **全部 java 逻辑能力下沉 rust**(用户决策,通用,含 demo 当前未用的),rust 成为能力唯一来源;demo/extensions 用的类保留 java 薄接口(public API 不变,方法体调 native),都不用的 java 可删
- POJO 数据类(如 `llm.schema` 消息类)**保留 java**(数据契约),不下沉 native,rust 侧 JNI 转换;POJO 的逻辑方法下沉
- `sysop`/`workflow`:保留 java 薄壳(用户决策:不全删,便于 extensions 依赖与回退)

**下沉顺序**(用户决策:阶段 1/2 互换,先 foundation 后 session/context):
- `foundation` 阶段 1 先下沉:被 `context`(38)/`controller`(55)/`singleagent`(45) 大依赖,先 rust 化让 `context` 阶段 2 直接用 rust foundation(解 38 依赖)
- `common` 与 `foundation` 同阶段 1(底层工具,foundation 依赖 common 20)
- `foundation` 自身依赖 `controller`(13)/`singleagent`(15)(循环,阶段 3/5 未下沉),通过 rust trait 抽象 + java JNI 回调解耦(见 design.md R-1)
- `controller` 阶段 3 先于 `singleagent` 阶段 5

**阶段 0(已完成)**:9 个核心入口类已 native(`Controller`/`Runner`/`ContextEngine`/`AgentSession`/`TaskScheduler`/`EventQueue`/`SysOperation`/`AgentSessionApi`/`AssistantMessageChunk`)。

---

## 阶段 1: foundation(llm + tool) + common

`foundation` 被 `context`(38)/`controller`(55)/`singleagent`(45) 大依赖,先下沉(用户决策:阶段 1/2 互换)。用户决策:**先 foundation/llm,后 foundation/tool,每子 task 验证**。`foundation` rust 自包含(R-2,只依赖 common),`common` 底层工具同阶段(rust 已实现,java 下沉可后置)。

**全能力下沉原则**(用户决策,通用):openjiuwen-jni 内全部 java 逻辑能力(含 demo 未用)下沉 rust,rust 为唯一来源;demo/extensions 用的类保留 java 薄接口,都不用的 java 可删;POJO 数据类保留 java(数据契约),逻辑方法下沉。详见 design.md §3。

- [x] 1.1 `foundation/llm` 全能力下沉(先 llm,每子 task 验证):
  - [x] 1.1a 补 rust `BaseModelClient` trait `generate_image/speech/video`(default impl 返回 `ModelCallFailed`,匹配 java `UnsupportedOperationException`;java 亦无真实现)+ 新建 `generation.rs`(`GenerationResponse`/`ImageGenerationResponse`/`AudioGenerationResponse`/`VideoGenerationResponse` struct,对应 java POJO);cargo test 54 passed
  - [x] 1.1b 补 rust `ModelCallIdContext`(thread-local set/get/clear,对应 java ThreadLocal;extensions `ModelCallIdBuildRequestParams` 用 get);cargo test 6 passed
  - [x] 1.1c 补 rust `BaseModelClient` `validate_config`/`get_client_name`(`OpenAIModelClient::new` 显式 validate api_key/api_base 非空,对应 java `BaseModelClient.validateConfig`);cargo test 5 passed
  - [x] 1.1d JNI 桥接:`generateImage/speech/video` native(`Model.java` 薄壳调 native,rust 返回错误)+ `ModelCallIdContext` native(set/get/clear 调 rust thread-local,java 薄壳化);rust `Model.generate_image/speech/video` 转发 + jni_model.rs 6 native + `register_model_call_id_methods`;cargo build + mvn clean compile 验证通过
  - [x] 1.1e java 清理:删 `Model.invokeAsync`/`streamAsync`(demo/extensions 均无 `.invokeAsync`/`.streamAsync` 引用,reactive 薄壳)+ 关联 `ReactiveAdapters`/`Mono`/`Flux` import;**保留** `BaseModelClient` concrete(`buildRequestParams`/`buildHttpClient`/`applyConfiguredHeaders`/`convertMessages`/`convertTools`)+ `DefaultModelClientFactories` + `Generation*Response` POJO —— extensions `ModelCallIdObservabilityRegistrar`(`registerFactory`/`ModelClientFactory` SPI/`DefaultModelClientFactories.ensureRegistered`)+`ModelCallIdBuildRequestParams`(调 `convertMessages`/`convertTools`)+`ModelCallIdAware*ModelClient`(override `buildRequestParams`)依赖,属"extensions 用保留 java 接口";下沉后 `Model.invoke/stream/generate*` 走 rust,java `BaseModelClient` 链仅供 extensions observability 编译;mvn clean compile 验证通过(432 files)
  - [x] 1.1f `foundation/llm` 验证:cargo test(434 passed) + `./build.sh --clean --install` + mvn Jiuwen-BBP rust mode(17/17 BUILD SUCCESS) + e2e smoke navi POI 6/6(TC-E2E-0017 100%,6 城市 PASS);**修复 1.1d 运行时 bug**:`nativeGenerateVideo` 注册 sig 漏 `negativePrompt` String(`7 String;IZZI` 应为 `7 String;IZZLjava/lang/String;I`),致 JNI_OnLoad `NoSuchMethodError`、5 服务启动崩溃;修正 sig + 重编 .so + 重启服务全起、e2e 通过
- [x] 1.2 `foundation/tool` 全能力下沉(后 tool,盘点 2026-07-20):4 类(`Tool`/`ToolCard`/`LocalFunction`/`ToolInfo`)盘点结论 -- `Tool.invoke` 执行已通过 `JniCallbackTool` 桥接下沉(prior stage,`ReActAgent.cardJsonFor` GSON 手动 snake_case 键 + `native_add_callback_tool`);剩余真逻辑差距仅 `ToolCard.toolInfo()` blank-fallback;4 类全保留 java(POJO `ToolCard`/`ToolInfo` + abstract `Tool` + 用户 Function 体 `LocalFunction`);零新 native(规避 1.1d sig 陷阱)
  - [x] 1.2a 补 rust `ToolCard::tool_info()` blank-fallback(name 空/空白->id,desc 空/空白->"",对齐 java `ToolCard.toolInfo()`);cargo test 加 `tool_card_tool_info_blank_fallback` 用例;foundation::tool 13 passed/4 ignored
  - [x] 1.2b 文档化:design.md 补 §2.4 foundation/tool 能力盘点(4 类 java 能力 vs rust 状态表 + 保留 java 边界 + `JniCallbackTool` 桥接已下沉说明);`LocalFunction.stream` 死代码(demo/extension main 无 `tool.stream(` 调用)rust 不补 `invoke_as_stream` override 对齐;`ToolInfo.type` 字段 java 有 rust 无(serde 忽略未知字段,`to_openai_tool` 补 type,**勿加** `deny_unknown_fields`);`Tool` constructor 校验留 java abstract(rust trait 无 constructor,`ToolCard::new` 对齐 java ToolCard 无校验)
  - [x] 1.2c 验证(2026-07-23 全过):cargo test 435 passed(+1 blank-fallback) + `./build.sh --install` + mvn Jiuwen-BBP rust mode 17/17 BUILD SUCCESS + e2e smoke navi POI 6/6(TC-E2E-0017 100%,1.2a .so 重启服务后 6 城市 PASS);1.2a 纯 rust 逻辑(无 JNI 改动)对 navi POI 无功能影响(工具 name 非空不触发 fallback),e2e 确认服务不 break
- [x] 1.3 `foundation/tool/mcp` 基础类(17 类,源码验证 2026-07-20):基础 8(`McpClient`/`McpClientFactory`/`McpClientProvider`/`McpServerConfig`/`McpTool`/`McpToolCard`/`McpInvokeResultNormalizer`/`McpToolsChangeListener`)+ Cockpit* 5(`CockpitMcpClientCapabilities`/`CockpitMcpClientRegistrar`/`CockpitMcpClients`/`CockpitMcpToolCard`/`CockpitMcpToolCards`)+ sdk 4(`CockpitSdkMcpClient`/`CockpitSdkTransportSupport`/`OfficialMcpClientFactory`/`SdkMcpToolResultMapper`);**不含** tasks/ 27 类 + `CockpitMcpTool.java`(延后 1.4 R-1)。盘点结论:rust 侧传输层(`streamable_http_client`/`stdio_client`)+ `McpClient` trait + `McpClientProvider` SPI + `build_client`/`create_client` 工厂 + `jni_mcp.rs` 7 native 已自包含(prior stage),1.3 不改传输/JNI 路径;17 类全保留 java(POJO/接口/SPI/反射/官方 SDK 封装,rust trait 不对应 java interface);唯一真差距 `McpToolCard.server_id`(rust list_tools 不设,java SDK 路径设)
  - [x] 1.3a 补 rust `McpToolCard.server_id` 字段(`#[serde(default, skip_serializing_if = "String::is_empty")]`,对齐 java `McpToolCard.serverId` @JsonProperty("server_id"))+ `StdioMcpClient`/`StreamableHttpMcpClient` `list_tools` 设 `server_id: self.config.server_id.clone()`(对齐 java SDK 路径 `CockpitSdkMcpClient.listTools:84` `setServerId(config.getServerId())`)+ 2 处 `runner/resource.rs` test mock 补字段;修复 rust/JniMcpClient 路径 serverId 恒空致 `CockpitMcpToolCards.upgrade:55`(ui-agent-mcp)/`CockpitMcpTool:301,312`(media-agent-mcp)路由失效 + 复合 id `serverId.serverName.toolName` 前导点 bug;`properties` 非差距(java SDK 路径亦不设,rmcp Tool 无此概念,不下沉);cargo test 加 `mcp_tool_card_server_id_round_trip`/`mcp_tool_card_empty_server_id_skipped` 用例;mcp 模块 5 passed/4 ignored
  - [x] 1.3b 文档化:design.md 补 §2.5 foundation/tool/mcp 能力盘点(17 类 java 能力 vs rust 状态表 + 保留 java 边界 + sdk 4 类评估结论);`McpInvokeResultNormalizer` _meta 缺口(rust 路径不经此,保留 java)、`McpToolsChangeListener` 无业务需求(rust rmcp 未暴露 list_changed,保留 java 接口预留)、`CockpitSdkMcpClient` 官方 SDK 封装(rust rmcp 等价传输已下沉,官方 sdk 桥接不下沉)、`CockpitMcpClientCapabilities` task 语义延后 1.4
  - [x] 1.3c 验证(2026-07-24 全过):cargo test 437 passed(+2 server_id) + `./build.sh --install`(.so + jar 0.1.12)+ mvn Jiuwen-BBP rust mode 17/17 BUILD SUCCESS + e2e smoke navi POI 6/6(TC-E2E-0017 100%,78.7s,6 城市 HTTP 200,1.3a .so 重启 6 后端服务无 JNI_OnLoad 崩溃);1.3a 纯 rust struct 字段(无 JNI 改动,1.1f sig 模式不适用),e2e 确认服务不 break
- [ ] 1.4 `foundation/tool/mcp/tasks` + `CockpitMcpTool`:**延后下沉**(关键风险 R-1,2026-07-24 逐文件依赖边界复核修正):tasks/ 子包 27 类 + `CockpitMcpTool` 原笼统标"15 类依赖 controller/singleagent",实际分两档:
  - **7 类真耦合 controller/singleagent/session(延后 6.3 合理)**:`McpAsyncTaskContext`(758 行,import controller+session+singleagent)/`McpAsyncTaskProgressEventPublisher`/`McpAsyncTaskProgressPayload`/`McpAsyncTaskRunner`/`McpInputRespRail`/`McpSessionStreamSupport`/`CockpitMcpTool`(358 行)—— 这些直接 import `controller.*`/`singleagent.*`/`session.*`,必须等阶段 3/5 下沉后才能 rust 化
  - **21 类 0 跨模块依赖纯逻辑/工具/POJO(随消费端下沉,非 R-1 阻塞)**:`McpTaskPoller`/`McpTaskJsonRpc`/`McpInputRespJsonUtil`/`McpPendingInputRegistry`/`McpAsyncTaskPrompts`/`RustCapabilitiesMcpClient`/`McpTaskRpcSteps`/`McpAsyncTaskPollFailures`/`McpAsyncTaskProgressDeliveryLatch`/`McpAsyncTaskProgressHolder`/`McpAsyncTaskResultSink`/`McpElicitSupport`/`McpSdkRpcSupport`/`McpTaskInputContext`/`McpTaskInputHandler`/`McpTaskInputRequiredEvent`/`McpTaskMetadata`/`McpTaskState`/`McpTaskStatus`/`McpTaskStatusMessages`/`McpTaskSupportMode` —— 这些只 import `common`(已 rust)/`foundation`(已 rust)/mcp SDK,**不依赖 controller/singleagent/session/context/runner**;但其 java consumer 分布在:`CockpitMcpTool`(延后 6.3)/`CockpitSdkMcpClient`+`CockpitMcpClientRegistrar`(sdk 4 类,留 java)/`ReactLoop`+`ReActTaskExecutor`+`BackgroundCompletionAsyncEventEmitter`(controller 阶段 3)/`CockpitAbilityManager`+`BackgroundDelegationResultPublisher`(singleagent 阶段 5)。**阶段 1 下沉这 21 类 = rust 死代码**(rust 侧无 consumer 链路,e2e 验证不到,违背每步验证原则),决策:**随消费端下沉**——阶段 3(controller 下沉 `ReactLoop`/`ReActTaskExecutor` 时)或阶段 5(singleagent 下沉 `CockpitAbilityManager` 时)一并 rust 化其引用的 task 类;`CockpitMcpTool`+其消费的 task 类一并留 6.3。详见 design.md R-1 §6.1
- [x] 1.5 `common` 全能力下沉(38 类,源码验证 2026-07-20):constants 1 + exception 28 + logging 5 + reactive 1 + schema 1 + security 1 + utils 1。盘点结论:rust 侧 common 已自包含(`exception.rs` `BaseError`/`StatusCode`/`build_error` + `schema.rs` `BaseCard`/`Param` + `logging.rs` env_logger,625 行),覆盖 rust core 自身需求;38 类全保留 java(POJO/异常层级/thin utility,原"新增 JniCommon bridge"预期修正为 0 新 native);唯一真差距 `BaseCard.id` 格式(java 去横线 32 hex vs rust 带横线 36 字符)
  - [x] 1.5a 补 rust `BaseCard` id 格式对齐:`BaseCard::new`/`Default` 的 `Uuid::new_v4().to_string()`(带横线)改 `.simple().to_string()`(32 hex 去横线),对齐 java `BaseCard:18` `UUID.randomUUID().toString().replace("-", "")`;修复跨边界 id 格式不一致致潜在去重/匹配 bug;cargo test 加强 `base_card_new_generates_uuid`(断言 32 字符无横线)+ 新增 `base_card_default_generates_no_hyphen_uuid`;common::schema 10 passed
  - [x] 1.5b 文档化:design.md 补 §2.6 common 能力盘点(38 类 java 能力 vs rust 状态表 + 保留 java 边界 + UUID 格式跨边界说明);`Loggers`/`SslUtils`/`SchemaUtils`/`ReactiveAdapters` thin utility 留 java(rust 各有等价方案 log crate/reqwest TLS/serde/tokio,两侧各用各的,同 DefaultLogger 定位);exception 28 类 java 异常层级留 java(rust 用 BaseError 3 变体 + StatusCode 单 enum 替代);codegen 三件套(`StatusCodeTemplate`/`StatusCodeSpec`/`ErrorMessageTemplate`)运行时 0 引用,候选阶段 B 清理;**无 JniCommon bridge**(0 新 native);UUID 格式跨边界:java 不一致(部分去横线部分保留),1.5a 仅对齐 BaseCard.id,其他模块 id 各下沉阶段核对
  - [x] 1.5c 验证(2026-07-24 全过):cargo test 438 passed(+1 default uuid) + `./build.sh --install`(.so + jar 0.1.12)+ mvn Jiuwen-BBP rust mode 17/17 BUILD SUCCESS + e2e smoke navi POI 6/6(TC-E2E-0017 100%,61.4s,1.5a .so 重启 6 后端服务无 JNI_OnLoad 崩溃);1.5a 纯 rust struct 字段格式(无 JNI 改动,1.1f sig 模式不适用),e2e 确认服务不 break
- [x] 1.6 **POJO JNI 转换**(关键风险 R-3,跨 foundation):`foundation/llm/schema` 保留 java,rust foundation 调 LLM 需 java POJO <-> rust struct 转换;采用 JSON 中转(java POJO <-> JSON <-> rust struct via serde,复用 `ToolCall` `type` 重命名模式);`Model.java` 已用 jackson JSON 中转(Phase 3d-1),核对字段完备性。详见 design.md R-3
  - [x] 1.6a 修 4 处字段不对齐(14 schema 类逐字段审计):`ModelClientConfig.custom_headers` 加 `#[serde(rename="headers")]`(H1,当前激活,rust `build_request` 实际读此字段发 HTTP header,java 发 "headers" 反序列化到 None 致自定义 header 静默丢失);`ModelRequestConfig` 补 `user`/`seed`/`extra_fields`(`#[serde(flatten)]` 捕获 java `@JsonAnyGetter` 扩展参数 frequency_penalty 等)+ client.rs `merge_request_config`/`build_request_body` 透传到 OpenAI 请求(M1);`AssistantMessageChunk` 补 `finish_reason` + `add()` 取 latter + client.rs stream 解析 `choice.finish_reason`(M5,OpenAI streaming 终止原因 stop/tool_calls/length 不再丢弃);`Audio/VideoGenerationResponse.audio_data`/`video_data` `Vec<u8>`->`String` base64(H2/H3,jackson byte[] 兼容,为 generate_speech/video 实现铺路)
  - [x] 1.6b design.md §7.2 字段对齐补 1.6 审计修复 + "不修"决策(`UsageMetadata` 7 监控字段/`AssistantMessage.parser_content` java 业务产物 rust 不产生;`model_name` `alias="model"` 单向够用;`chunk.content` `Option<String>` 当前 streaming 只 String 无影响);R-3 补 1.6 逐字段审计结论(4 修 3 不修)
  - [x] 1.6c cargo test 448 passed(+10 新测试:headers rename round-trip/user-seed-extra_fields flatten/finish_reason 合并 latter-wins/audio_data String not-array);jni build 成功;待 1.7 全量验证(build.sh --install + mvn + e2e)
- [x] 1.7 阶段 1 验证(clean-build 终态确认,2026-07-24 全过):cargo test 448 passed ✅ + `./build.sh --clean --install`(.so clean 重编 + jar 0.1.12 重装,5 warnings 无 error)✅ + mvn Jiuwen-BBP rust mode `clean install` 17/17 **BUILD SUCCESS**(clean 后全模块重编非假绿)✅ + e2e smoke navi POI 6/6(TC-E2E-0017 100%,74.3s,新 .so 重启 7 服务无 JNI_OnLoad 崩溃,row4 12620ms 正常非 1.6c 首跑 46754ms LLM flaky)✅。**阶段 1 foundation(llm+tool+mcp 基础)+ common 全部完成(1.1+1.2+1.3+1.5+1.6+1.7);1.4 mcp/tasks+CockpitMcpTool 延后 R-1 至阶段 6.3**

## 阶段 2: session + context + sysop + workflow

`context` 依赖 `foundation`(38)已 rust,下沉顺。`session`/`context`/`sysop` 已有 native 入口,补全模块内其余类。

**阶段 2 顺序决策**(2026-07-24,context↔session 依赖分析):context→session 单向 2 处依赖(仅 `Session` 最小接口,docstring "Minimal session interface required by ContextEngine"),session→context 0 处,不构成循环;rust 侧 session 抽象已就位(`session/session.rs` 178 行 + `SessionSnapshot`),被依赖方抽象在,不需先翻完 session。**决策:2.2 context 先于 2.1 session**(rust context 已超量 4661 行 vs java 2522 子模块 8/8 齐全,demo 引用 378 处类基本在 core 树;session rust 缺 1/3、demo 827 处有 15+ 类 core 树没有,工程量 2.3 倍)。详见 design.md R-7 context↔session 依赖。

- [x] 2.2 `context`(19 类,2522 行,逐类盘点 2026-07-24):rust `context_engine/` 已 4661 行(超量 1.85×),JNI 桥接 14 native 已就绪,rust 覆盖度 ~95%。盘点结论:13 类已对齐保留 java(POJO 7:`ContextStats`/`ContextWindow`/`ContextEngineConfig`/`ContextEvent`/`OffloadMessages`+4 子类/`OffloadMixin`;interface/abstract 4:`ModelContext`/`OffloadCapableContext`/`StatefulContext`/`TokenCounter`;并发原语 2:`SessionSharedBufferLock`/`SessionLockedModelContext` JVM ReentrantLock 留 java);4 类已薄壳化不动(`ContextEngine`/`JniModelContext`/`SessionModelContext`/`SimpleTokenCounter`/`ContextUtils`);真差距仅 4 处:
  - [x] 2.2b1 (G1) `ContextEngineConfig` 补 rust `validate()` 镜像 java 4 条 gt=0 校验(max_context_message_num/default_window_message_num/default_window_round_num/context_window_tokens),+5 测试
  - [x] 2.2b2 (G2) `offload_messages` Filesystem 分支接 sysop:rust `SysOperationRuntime` 加同步 `write_file_sync`(core 不能 block_on jni 的 TOKIO_RUNTIME);`ModelContext` 加 `sys_operation: Option<Arc<SysOperationRuntime>>` 字段 + `with_sys_operation` setter;`ProcessorContext` trait 加 `sys_operation()` 默认 None;Filesystem 分支:有 sysop→`write_file_sync`(work_dir resolve),无 sysop→绝对路径 `std::fs::write`(对齐 java `sysOperation==null` Files.writeString fallback),失败回 in-memory;+3 测试(绝对路径写文件/相对路径无 sysop fallback/有 sysop work_dir resolve)
  - [x] 2.2c (G3) `compressContext` JNI 桥接:`jni_context_engine.rs` 补 `ce_context_compress` native + 注册 `nativeContextCompress(String handle, String processorTypesJson, String kwargsJson)String`(rust `context.rs:429` `compress_context` 已实现);`JniContextEngine.java` 加 `nativeContextCompress` 声明 + `compress` wrapper;`JniModelContext.java` override `compressContext` delegate 到 `JniContextEngine.compress`(原 java 抛 UnsupportedOperationException)
  - [x] 2.2d (G4) `SessionLockedModelContext` 补 `unwrapFully(ModelContext)` 公共静态方法(递归 unwrap 到非 SessionLockedModelContext)+ `unwrap()` 改 public,对齐 extension 版本(`UaCommitHelper:206` 真用)
  - [x] 2.2e 验证(2026-07-24 全过):cargo test 456 passed(+8:5 validate + 3 filesystem offload)✅ + `./build.sh --install`(.so 含新 nativeContextCompress + jar 0.1.12)✅ + mvn Jiuwen-BBP rust mode BUILD SUCCESS(extension override 副本与 rust-core 版本同签名兼容)✅ + e2e TC-E2E-0017 navi POI 6/6(重跑 100%,156s,首跑 row4 5/6 LLM flaky 非回归,新 .so 重启 7 服务无 JNI_OnLoad 崩溃)✅。**方向性确认保留 java(非缺口)**:`ContextEngine.contextPool`/`loadStateFromSession`/`coerceMessages`/`processContextId`/`PROCESSOR_REGISTRY`/`registerProcessor` 是有意保留的 per-engine java 缓存层(java 注释"Do NOT consult global Rust CONTEXT_REGISTRY",rust 全局 registry 跨 engine 实例会泄漏,下沉=重复造全局 registry);`CockpitContextEngine` 依赖 `controller.ControllerConfig`+`CockpitControllerConfigSupport` 延后阶段 3;Java host processor 经 JNI 反调桥接(demo UppercaseRoleContextProcessor 当前 disabled 不真生效)独立子任务推迟
- [x] 2.1 `session`(44 类,5163 行,逐类源码验证 2026-07-24,demo 用 18):**0 代码变更,纯文档 + 逐类源码核实**(`JniAgentSessionApi.java` 仅注释更新不改签名)。**架构真相**:rust `Session` minimal struct(`session.rs:19`,178 行)= 活跃生产路径,被 `react_agent`/`controller_agent`/`react_task_executor`/`single_agent/react_agent` 大量 `create_agent_session()` 用,完全镜像 java `Session` interface(64 行,getSessionId/getState/updateState/writeStream);跨 rust↔java 边界**只传 session_id String + event JSON**(rust `JniEventHandler.handle_input`→java `handleInput(eventJson, session_id)`,rust 不拿 java session 对象回来)。java `AgentSessionApi`/`AgentSession`/`CockpitAgentSessionApi` 是 java controller(阶段3)+singleagent(阶段5)的 java 对象图(task-scoped stream routing + ref-counted reopen + reflection 访问私有字段 + callback 反射调度),全绑 JVM 不跨 rust 边界。navi POI 生产路径全 java:`HostReActAgent`→`ReActControllerAgent.invokeController`→java `Controller.invoke`→java `ReactLoop`(1615 行纯 java);rust `react_agent.rs::react_loop_invoke`(592 行真循环)是另一条路径(`JniReActAgent`)navi 不走。`ReactLoop` 22 处方法签名传 `AgentSessionApi` 实际只用 3 个 Session interface method(getSessionId/updateState/writeStream)已 rust 实现。44 类 4 组:A(1)rust Session struct 已覆盖 `Session`;B(17)rust 已有等价 struct(AgentSessionApi/CockpitAgentSessionApi/WorkflowSessionApi/internal.AgentSession/SessionStreamRefRegistry/TraceSchema/AgentCard/Config/SessionState/OutputSchema/StreamMode/AsyncStreamQueue/StreamEmitter/StreamWriter/StreamWriterManager/InMemoryCheckpointer/Checkpointer trait/InteractiveInput/AgentInterrupt/SimpleAgentInteraction 等);C(20)纯 java 类型系统/POJO/常量保留 java(BaseSession abstract/SessionContextHolder ThreadLocal/CallbackManager+BaseHandler java 反射调度/CheckpointerFactory 持 java 对象/PersistenceCheckpointer STUB/state 9 类 java 对象图/CustomSchema+StreamSchema POJO+marker/SessionUtils 527 行 java 工具);D(1)`JniAgentSessionApi` 桥接壳未接线(9 native 声明 + 4 wrapper,rust `agent_session.rs` 1308行孤儿)。**决策(选项 B)**:JniAgentSessionApi 不接线保留作阶段5 预备(注释更新标注),符合 1.4"随消费端下沉"教训——阶段2 接线=无 consumer 半截下沉+双 state 图同步地狱(CockpitAgentSessionApi override/reflection 失效);阶段5 singleagent 下沉 java controller 时 session 对象图与 rust Session 统一,那时接线有真 consumer。详见 design.md §2.10
- [x] 2.3 `sysop`(24 类,1079 行,逐类源码验证 2026-07-24,demo 用 0):**0 代码变更,纯文档+核实**。真下沉已在阶段 0(初始 rust 镜像)+ 2.2b2(`write_file_sync` 同步变体)完成——rust `SysOperationRuntime`(runtime.rs 399 行)覆盖 fs 4(read/write/list/search)+ code 1(execute_code)+ shell 1(execute_cmd)全套 6 method,java `Local*Operation` 已全部薄壳委托 native(`LocalFsOperation`/`LocalShellOperation`/`LocalCodeOperation` 经 `nativeReadFile`/`nativeWriteFile`/`nativeListFiles`/`nativeSearchFiles`/`nativeExecuteCode`/`nativeExecuteCmd`)。逐类分类(24):入口委托已薄壳 1(`SysOperation`)+ 本地操作已薄壳 3(`Local*Operation`)+ 卡片 POJO 1(`SysOperationCard`,rust `card.rs` serde 镜像)+ 抽象基类 4(`Base*Operation` java 类型系统)+ 枚举 1(`OperationMode`)+ 代理 1(`ToolIdProxy`)+ 配置 POJO 2(`LocalWorkConfig`/`SandboxGatewayConfig`)+ 结果 POJO 11(`BaseResult`+10 Data/Result)。**方向性确认(非缺口)**:`shellAllowlist`(`LocalWorkConfig:31` 定义 24 条默认命令)全代码库无消费方(java `executeCmd` 不过滤、rust `execute_cmd` 不过滤),死字段,rust 不镜像是正确的;`SandboxGatewayConfig`(rust 0 consumer)保留 java 配置持有者,sandbox 模式设计未实现不属下沉缺口;`ToolIdProxy` java 反射桥接辅助类保留 java。24 类全保留 java(薄壳 4 + 抽象 4 + POJO 14 + 枚举 1 + 代理 1),符合"POJO/薄壳保留 java"原则,详见 design.md §2.8
- [x] 2.4 `workflow`(2 类,216 行,逐类源码验证 2026-07-24,demo 用 0):**0 代码变更,纯文档+核实**。rust 0 实现 0 consumer(rust 无 `workflow/` 模块,仅 `single_agent/ability.rs:18` 占位 `Workflow(serde_json::Value)`)。逐类:`WorkflowCard`(201 行,`extends BaseCard`,POJO+Builder,保留 java POJO R-3 JSON 中转透明序列化)+ `WorkflowChunk`(15 行,`interface extends StreamSchema`,标记接口保留 java)。真实消费方是 extension `CockpitAbilityManager`(`instanceof WorkflowCard` 类型判别,line 541/544)——属 java 侧类型判别非 rust 执行路径;workflow "编排执行"设计上由上层 singleagent/controller java 薄壳驱动,rust 不持有执行逻辑(符合"sysop/workflow 保留 java 薄壳"原则),rust 0 consumer = 无下沉必要。详见 design.md §2.9
- [ ] 2.5 阶段 2 验证:cargo test + mvn rust jar + Jiuwen-BBP rust mode + e2e smoke

## 阶段 3: controller(编排核心,循环 singleagent)

`Controller`/`TaskScheduler`/`EventQueue` 已 native(3),补全模块内其余类。循环依赖 `singleagent`,先下沉 controller。

- [ ] 3.1 `controller/react`:`ReactLoop`(222 行 rust 重构 relay-raw-chunks,保留 rust 行为)/`ReactRuntimeConfig`/`BackgroundCompletionPolicy`/`SessionHistoryLoader`/`AbandonedCallHistoryFilterRail`/`BackgroundHistoryRail`/`TaskScopedModelFilterRail` 下沉(demo 用 7)
- [ ] 3.2 `controller/modules`:`TaskManager`/`TaskExecutor`/`TaskFilter`/`TaskExecutorDependencies`/`matcher.*` 下沉(`TaskScheduler`/`EventQueue` 已 native,demo 用 8)
- [ ] 3.3 `controller/schema`:`ControllerOutput`/`ControllerOutputChunk`/`ControllerOutputPayload`/`DataFrame`/`Event`/`EventType`/`Task`/`TaskStatus` POJO 保留或下沉(demo 用 8)
- [ ] 3.4 `controller`:`CockpitController`/`CockpitControllerConfig`/`ControllerConfig` 下沉(`Controller` 已 native,demo 用 3);注意 `CockpitControllerUaSupport` 关联类方法签名差异(本会话发现)
- [ ] 3.5 阶段 3 验证:cargo test + mvn rust jar + Jiuwen-BBP rust mode + e2e smoke

## 阶段 4: runner(执行)

`Runner` 已 native(1),补全模块内其余类。

- [ ] 4.1 `runner`:`RunnerConfig`/`base.Result`/`base.TagMatchStrategy`/`drunner.remoteclient.ProtocolEnum`/`drunner.remoteclient.StreamingRemoteAgent` 下沉(demo 用 6);`crates/openjiuwen-core/src/runner/` 已有 2806 行
- [ ] 4.2 阶段 4 验证:cargo test + mvn rust jar + Jiuwen-BBP rust mode + e2e smoke

## 阶段 5: singleagent(最上层,循环 controller/foundation)

demo 用最多(30),最上层,最后下沉。循环依赖 `controller`/`foundation`(已先下沉),此时 foundation 的 `SingleAgentPort` trait 可由 rust 原生 singleagent 实现(替换阶段 1 的 JNI 回调桩)。

- [ ] 5.1 `singleagent`(顶层):`AbilityManager`/`CockpitAbilityManager`/`ReActControllerAgent`/`RemoteToolStreamTracker` 下沉(demo 用 4);注意 `CockpitAbilityManager` 关联类方法签名差异(本会话发现)
- [ ] 5.2 `singleagent/delegation`:`AsyncDelegationBridge`/`AsyncDelegationBridgeRegistry`/`DeferredA2aHandoffSettle`/`RemoteDelegationProgressPayload`/`InFlightDelegation`/`PendingRemoteDelegation*` 等 16 类下沉(demo 用 16,刚同步 cockpit)
- [ ] 5.3 `singleagent/rail`:`AgentRail`/`AgentCallbackContext`/`ModelCallInputs`/`ToolCallInputs`/`CockpitToolCallInputs` 下沉(demo 用 5)
- [ ] 5.4 `singleagent/stream`:`AgentStreamEvent`/`AgentStreamEventEmitter`/`AgentStreamEventType`/`AgentStreamSessionSupport` 下沉(demo 用 4,刚同步 cockpit)
- [ ] 5.5 `singleagent/schema`:`AgentCard` 下沉(demo 用 1)
- [ ] 5.6 **替换 JNI 回调桩**:singleagent 下沉后,foundation 阶段 1 的 `SingleAgentPort` JNI 回调桩替换为 rust 原生实现(消除 JNI 回调开销)
- [ ] 5.7 阶段 5 验证:cargo test + mvn rust jar + Jiuwen-BBP rust mode + e2e smoke

## 阶段 6: 验证 + 清理

- [ ] 6.1 全量 e2e(149 用例)通过率对比 java 模式基线
- [ ] 6.2 `sysop`(23)/`workflow`(2)保留 java 薄壳确认(public API 委托 rust,未删,可供 extensions 依赖)
- [ ] 6.3 **mcp/tasks + CockpitMcpTool 下沉**(延后自阶段 1.6):singleagent/controller 已 rust 化,15 类(`CockpitMcpTool` + 14 tasks)此时可下沉,rust 侧直接用 rust controller/singleagent(无 JNI 回调)
- [ ] 6.4 rust jar 体积对比(java 薄接口化前后)
- [ ] 6.5 双实现消除确认(rust 侧为唯一核心逻辑源,java 仅薄接口)
- [ ] 6.6 循环依赖解耦确认(`controller`↔`singleagent` rust 侧 trait 全部原生实现,无 JNI 回调桩残留;mcp/tasks 已下沉,无 java 残留)

---

## 跨阶段约束

- **不修改 `openjiuwen_demo`**:每阶段 e2e smoke 验证 demo 服务功能正常(navi POI / carcontrol / 跨领域并行)
- **保留 java 接口**:demo 用的 105 类 public API(类名/包名/方法签名/字段)不变,仅方法体改 native
- **POJO 保留 java**:`llm.schema` 消息类等 POJO 不下沉,rust 侧 JNI 转换(用户决策)
- **sysop/workflow 保留薄壳**:demo 不用但不删,public API 委托 rust(用户决策)
- **rust 仓已有实现对齐**:下沉时核对 rust 侧已有实现(`crates/openjiuwen-core/src/`)与 java 行为差异(如 `ReactLoop` relay-raw-chunks),以 rust 为准
- **循环依赖**:严格按阶段顺序(foundation -> controller -> singleagent),foundation 阶段 1 用 trait+JNI 回调桩过渡,阶段 5 替换为原生
- **每阶段独立可验证**:每阶段交付完整(rust + JNI + java 薄接口 + e2e),不依赖后续阶段
