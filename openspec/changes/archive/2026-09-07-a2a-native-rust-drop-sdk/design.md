## Context

agent-core-rust 的 a2a 能力当前双实现:Java 侧 `OpenJiuwenA2aServer.build()`(`server/OpenJiuwenA2aServer.java:143-171`)装配 `a2a-java-sdk` 构造 JSON-RPC server(19 个 sdk 类);Rust 侧 `crates/openjiuwen-core/src/extension/a2a/server.rs` 已有完整原生 a2a server(axum + `a2a-server-lf`,`serve()`/`serve_with_shutdown()` 挂载 `POST /a2a/jsonrpc/` 与 `GET /.well-known/agent-card.json`),但 JNI 仅暴露 client 4 个方法(`jni_a2a.rs`),server 桥接缺失(`server.rs:70-72,103-112` 预留位置未实现)。

`openjiuwen_demo` 经 `openjiuwen-a2a-spring-boot-starter` 消费 13 个 `com.openjiuwen.extensions.a2a.*` 类(其中 4 个深度依赖 sdk)+ 7 个 `org.a2aproject.sdk.*` 类(starter/服务直接引用,仅为 `AgentCard`/`TaskStore`/`JsonUtil` 等类型签名)。36 个 a2a 类中 19 个直接 import sdk,6 个文件(`JsonRpcTransportWrapper` 34 import 等)占 76% sdk import;`org.a2aproject` import 严格封闭在 `extensions/a2a/` 子目录,但 `core.*` 3 个类(`StreamingRemoteAgent`/`RemoteA2aStreamBridge`/`RemoteA2aProgressSpeakBridge`)经本地 wrapper(`A2aMapUtils`/`A2ARemoteClient`/`JiuwenA2aRemoteClientFactory`)间接依赖。

a2a-sdk 依赖全在 `crates/openjiuwen-jni/pom.xml`(agent-core-rust 无根 pom):BOM(`:55-61`)+ 4 个直接 dep(`:94-109`)+ property(`:27`)。`pom.xml:89-93,157-159` 注释已过时(声称无 sdk 依赖,与显式 dep 矛盾)。

## Goals / Non-Goals

**Goals:**
- Rust 原生 a2a server 经 `nativeServe`/`nativeShutdown` JNI 桥接暴露给 JVM
- `OpenJiuwenA2aServer` 重构为持有 Rust handle 的薄封装,删除 sdk 装配链
- a2a client(`A2ARemoteClient`)去 sdk,委托 Rust `JniA2aClient`
- Java 仅保留 `openjiuwen_demo` 消费的 13 个薄接口类,删除 23 个 sdk 耦合/未消费类
- starter 的 7 处 `org.a2aproject.sdk.*` 引用改本地 POJO/接口
- `crates/openjiuwen-jni/pom.xml` 移除 a2a-java-sdk-bom + 4 个 sdk dep + property;5 个服务 pom 移除 sdk 直接 dep

**Non-Goals:**
- 不删除 `openjiuwen_extension` 模块(java core 模式仍需要,Stage 3 取消)
- 不处理 cockpit_eval 4 个缺失类(`MqRemoteClient`/`ResourceRegistry`/`DashScope`/`OpenAi` factory,与 a2a 无关)
- 不改 a2a wire 协议(Rust server.rs 已实现 v1 spec,保持;v0.3 compat 由 Rust 端处理)
- 不改 `openjiuwen_demo` 业务逻辑(仅改 a2a 接口消费方式)
- 不改 PyO3 a2a 暴露(`openjiuwen-py/src/a2a.rs` 不变)

## Decisions

### D1: Rust server 桥接 -- 复用 `server.rs::serve()` + 新增 `nativeServe`/`nativeShutdown`

在 `jni_a2a.rs` 新增 `nativeServe(agentCardJson, configJson) -> long handle`,内部调 `openjiuwen_core::extension::a2a::serve()`(或 `serve_with_shutdown`),handle 存入 server registry(对称 client 的 `A2A_REGISTRY`);`nativeShutdown(handle)` 停止 axum + tokio task。axum 嵌入 JVM 进程(同 tokio runtime,与 client 桥接一致)。

备选:Java 侧自起 HTTP server 调 Rust -- 否,重复 axum、违背"下沉"。备选:Rust server 独立进程 -- 否,部署复杂、与 client 桥接不一致。

### D2: `OpenJiuwenA2aServer` 重构为 Rust handle 薄封装

`OpenJiuwenA2aServer.build()` 改为构造 agentCard JSON + config JSON,调 `nativeServe` 拿 handle;`start()`/`stop()` 调 `nativeShutdown`。删除 sdk 装配链(`OpenJiuwenA2aRequestHandler`/`OpenJiuwenA2aAgentExecutor`/`JsonRpcTransportWrapper`/`JsonRpcTransportMetadata`/`MainEventBusProcessorSupport`/`A2aSdkAgentCardFactory`)。保留 `OpenJiuwenA2aServer` 类名(starter auto-config 契约,`@ConditionalOnClass` 不变),`A2aAgentCardBuilder` 重构为构造 agentCard JSON(去 sdk spec 类型)。

### D3: AgentCard 本地化 -- 新建 `extensions.a2a.spec.AgentCard`,1:1 对齐 Rust(已决策)

**决策:方案 B - 新建 `com.openjiuwen.extensions.a2a.spec.AgentCard`**(独立子包,与 sdk `org.a2aproject.sdk.spec` 包结构对称),字段 1:1 对齐 Rust `a2a::AgentCard` 14 字段(camelCase wire),**不含** Java SDK 的 3 个 legacy 字段(`url`/`preferredTransport`/`additionalInterfaces` -- Rust LF SDK 无,下沉后 wire 由 Rust server 产出,无需保留)。同子包一并定义 8 个嵌套类型:`AgentCapabilities`/`AgentSkill`/`AgentInterface`/`AgentProvider`/`AgentExtension`/`AgentCardSignature`/`SecurityScheme`/`SecurityRequirement`。

不选方案 A(复用 `singleagent.schema.AgentCard`):需扩 11+ A2A 字段污染 `core.singleagent`(反向依赖,其它 extension 被迫看见 a2a 字段)、`inputParams/outputParams` 需 `@JsonIgnore`、两仓库副本不一致(BBP 副本无 `version`)、语义错位(它是内部身份卡,非 A2A manifest)。

落点:starter `AgentCardController` 返回类型 + `A2aAgentCardPropertyMapper` 的 `AgentCapabilities`/`AgentSkill` import 改本地子包;`A2AAgentCardAdapter`(客户端 `A2ARemoteClient` 用)改为在 `singleagent.schema.AgentCard` ↔ `extensions.a2a.spec.AgentCard` 间转换(D4 下沉后客户端走 Rust,Adapter 可简化或删)。Rust `build_card_from_json` 接受本地 POJO 序列化的 JSON(`server.rs:114-169` 当前 5 字段输入需扩展到 14 字段对齐)。

风险:`.well-known/agent-card.json` wire 格式由 Rust server 产出(Rust serde),需字段级契约测试对比下沉前后 JSON(尤其 `AgentCapabilities` 的 `Option<bool>` 省略 vs Java `boolean` 输出 `false`)。

### D4: a2a client 去 sdk -- `A2ARemoteClient` 委托 Rust,helper 下沉 `transformer.rs`(已决策)

**决策:方案 (a) - 下沉 Rust 扩展 `transformer.rs`**,Java 侧 `A2aClientSpecMapper`/`A2aClientTaskSupport` 删除(或改薄壳委托 Rust),`A2ARemoteClient` 重构为内部持有 Rust `JniA2aClient` handle,实现相同 `RemoteClient` SPI。

Rust 端需补的 8 项能力(对应 Java 12 个 public 方法):
1. Map↔`AgentCard` 双向翻译(`toAgentCard`/`fromAgentCard`)
2. 结构化 event -> Map 翻译(`clientEventToMap`,输出 `{task|message|status_update|artifact_update:{task_id,context_id,status,artifact,final,metadata}}` 规范化形状;现状 `stream_response_to_event` 只 `serde_json::to_value` 原样)
3. Map -> Message 粒度翻译(`toMessage` + role/多 Part/task_id/metadata;扩展 `build_send_message_request`)
4. `isTerminalClientEvent`/`isTerminalTask` public API(基于 LF SDK `TaskState::is_terminal()`)
5. `extractTaskId(ClientEvent/Map)`(多路径 `task.id`/`task.task_id`/`status_update.task_id`/`artifact_update.task_id`)
6. `describeMappedEventKind`
7. URL 规范化(`normalizeJsonRpcUrl`/`resolveServiceBaseUrl`/`stripJsonRpcPath`)
8. 结构化合并结果(扩展 `collect_final_text` 产出带 `status`/`result_type`/`task_id` 字段的结构化 Map,区分 `input_required` vs `completed`,过滤 display-status 噪声;对应 Java `A2aEventResultMerger` 508 行)

必修 bug:`is_terminal_state`(`transformer.rs:157-167`)小写匹配 vs LF SDK `TaskState` SCREAMING_SNAKE_CASE 序列化不一致。

JNI 侧需新增:`nativeSendStreaming`(流式,返回事件迭代器/回调;现状 `nativeSendMessage` 只返回最终文本)、`nativeExtractTaskId`/`nativeIsTerminal` 等工具方法(或让 Java 消费 Rust 返回的规范化 Map,不再需 Java helper)。

同步处理:`CloudSessionA2ARemoteClient`(cockpit_eval,extends `A2ARemoteClient`,重写 4 方法走独立路径)需一并重构或下沉;`A2aEventResultMerger`(弱依赖,508 行)随 `A2ARemoteClient` 下沉一并迁移 Rust 或删除。`JiuwenA2aRemoteClientFactory`/`JiuwenA2aRemoteClientProvider`(无 sdk)保留。

不选方案 (b) 直接删除:失去 streaming(`invokeStreaming` 语义变)、`cancelTask` 需外部传 task_id(`activeTaskId` 无法回填)、`CloudSession` 子类重构。不选方案 (c) 薄壳委托:Java 仍留 3 类 + 字段名错位风险,与"下沉"目标背离。

`core.*` 的 `StreamingRemoteAgent`(`instanceof A2ARemoteClient` 向下转型调 `invokeStreaming`/`cancelTask`)语义保持,仅底层从 sdk client 换 Rust client。

风险:`A2aEventResultMerger` 508 行业务逻辑下沉 Rust 易引入回归(display-status 噪声过滤/input_required 分支/artifact chunk 合并) -> 需先补 Java 侧行为快照测试,再在 Rust 复现逐分支对齐;streaming JNI 桥语义(SDK `ClientEvent` 流 vs Rust `A2aEventStream` `Pin<Box<dyn Stream>>`)需桥接为 Java 回调,超时/背压对齐;Java SDK vs Rust LF SDK 字段差异(3 legacy、`isFinal` 语义、`TaskState` 序列化)逐一对齐。

### D5: `RedisA2aTaskStore` -- Rust Redis TaskStore + Java 薄桥接(已决策)

`RedisA2aTaskStore`(implements sdk `TaskStore`/`TaskStateProvider`,navi-agent-service 用)需去 sdk。**决策:选 (a) Rust server 端实现 Redis TaskStore**(`a2a-server-lf` 的 TaskStore trait + redis crate),Java 侧 `RedisA2aTaskStore` 改薄桥接(经 JNI 委托 Rust)。理由:协议层与 task 持久化完全收敛 Rust,Java 不再持有 task 存储逻辑;与 D1/D2"server 下沉 Rust"一致。Rust 端需新增 Redis TaskStore 实现(实现 `a2a-server-lf` TaskStore trait,Redis 读写 task state)。

### D6: 依赖移除 -- a2a-sdk 全移除,protobuf 随移

移除 `a2a-java-sdk-bom`(import)+ 4 个 `a2a-java-sdk-*` + property `a2a.sdk.version`。`protobuf-java`(`:111-115`)仅为 sdk grpc utils 用,随 sdk 移除(验证无其它类引用后)。mcp/jedis 保留。清理 `pom.xml:89-93,157-159` 过时注释。5 个服务 pom 的 `a2a-java-sdk-client`/`a2a-java-sdk-server-common` 直接依赖移除。

## Spike 验证(D4 风险降低)

D4 是本变更最重部分,apply 前做两个 spike 验证可行性(代码已落仓,作为 apply 基础):

### Spike 1: LF SDK 字段对齐(`transformer.rs::spike_lf_sdk_field_alignment`)

实跑确认:
- `is_terminal_state` bug 坐实:`TaskState::Completed` 序列化为 `"TASK_STATE_COMPLETED"`(SCREAMING_SNAKE,LF types.rs:114),`is_terminal_state`(transformer.rs:157)只匹配小写 -> `collect_final_text` 终态重扫分支(line 112)对真实 LF Task 永不触发;现有测试用小写 `"completed"` 是假阳性(输入不会发生)。apply 必修:改 `is_terminal_state` 匹配 SCREAMING_SNAKE 或直接用 `TaskState::is_terminal()`。
- 字段名错位量化:LF SDK 全 camelCase(`taskId`/`contextId`/`status.state="TASK_STATE_*"`),Java `clientEventToMap` 期望 snake_case(`task_id`/`context_id`/小写 state)+ `final` 字段(LF SDK 无,需 Rust 端基于 `is_terminal` 合成)。
- `Task` 用 `id`(非 `taskId`),而 `TaskStatusUpdateEvent`/`TaskArtifactUpdateEvent` 用 `taskId` -- 两种 event 的 task-id 字段名不同,Java `extractTaskId` 多路径(`task.id`/`task.task_id`)正为此;Rust 端规范化需同样多路径。
- `A2aEvent` 经 `stream_response_to_event` 后,LF `StreamResponse` 的 wrapper key(`statusUpdate`/`artifactUpdate`)丢失,存为 `{"kind":"StatusUpdate","event":{内层 struct}}` -- Rust 端规范化需重建 wrapper key 到 Java 期望的 `status_update`/`artifact_update`。

### Spike 2: streaming JNI 桥 pull 模式(`jni_a2a.rs::spike_stream_channel_bridge_pull_mode`)

验证 pull 模式可行(非 push 回调):
- `nativeSendStreamingStart`(spawn tokio task 驱动 `A2aEventStream` -> mpsc channel)+ `nativePollEvent`(block_on timeout recv)+ `nativeSendStreamingStop`(abort + drop)。
- `A2aEventStream` 是 `Send` + 'static(mod.rs:48),可在 tokio task 间移动,spawn 驱动单测通过(3 events 顺序到达 + 流结束 None)。
- **JNIEnv 留 Java 线程,只 JSON 字符串跨界** -- 避免 push 模式的 `AttachCurrentThread`/`GlobalRef` 难点(那才是 streaming 桥真正高风险点)。
- 结论:streaming JNI 桥风险从"高"降为"中"(pull 模式实现已验证编译 + 单测;剩超时/背压/Java 侧 poll loop 语义对齐)。

### apply 必修项(spike 锁定)

1. 修 `is_terminal_state`(匹配 SCREAMING_SNAKE 或改用 `TaskState::is_terminal()`),并修 spike 1 test 的假阳性断言(当前 `assert!(!is_terminal_state("TASK_STATE_COMPLETED"))` 在修复后需反转为 `assert!(is_terminal_state(...))`)。
2. Rust `transformer.rs` 规范化产出 Java 期望形状(`{status_update|artifact_update|task|message:{task_id,context_id,...,final}}`),处理 camelCase->snake_case、Task.id/Event.taskId 多路径、`final` 合成。
3. spike 2 的 pull 模式 JNI 桥作为 D4 streaming 基础(已编译 + 单测),apply 时补 Java 侧 `JniA2aClient.nativeSendStreamingStart/Poll/Stop` 声明 + `A2ARemoteClient.invokeStreaming` poll loop。

## Risks / Trade-offs

- [`.well-known/agent-card.json` wire 格式漂移] -> 本地 AgentCard POJO 字段对齐 sdk record,加契约测试(对比下沉前后 JSON)
- [`RedisA2aTaskStore` 去 sdk 后 task 持久化语义变化] -> D5 决策明确,navi-agent-service 集成测试验证
- [`A2ARemoteClient` 委托 Rust 后流式/超时语义差异] -> Rust `JniA2aClient` 已有 send_message/get_task(同步),对比 sdk client 行为;streaming 由 Rust `transformer.rs` 处理
- [删除 23 个类可能漏判被引用] -> 调研已确认 `org.a2aproject` 封闭在 `extensions/a2a/`,`core.*` 仅经 3 个本地 wrapper 间接依赖(均保留或重构);编译验证 + grep 兜底
- [starter `@ConditionalOnClass(OpenJiuwenA2aServer.class)` 条件] -> 保留类名,条件不变
- [跨仓库协调:agent-core-rust 改 jar 后 Jiuwen-BBP starter/服务 pom 同步] -> 先 agent-core-rust 侧(jar + 薄接口),再 Jiuwen-BBP 侧(starter + pom),分两批

## Migration Plan

1. **agent-core-rust 侧**(本仓):实现 `nativeServe`/`nativeShutdown`;重构 `OpenJiuwenA2aServer`/`A2ARemoteClient`/`RedisA2aTaskStore` 为薄桥接;本地化 AgentCard POJO;删除 23 个类;移除 pom sdk 依赖。`./build.sh --clean --install` 验证 jar 编译 + 无 sdk 传递。
2. **Jiuwen-BBP 侧**(跨仓):starter controller/config/properties 的 7 处 sdk 引用改本地类型;5 个服务 pom 移除 sdk 直接依赖。`./switch-agent-core.sh rust` + `./start.sh` 验证全服务启动 + a2a endpoint。
3. **回滚**:保留 git 历史;若 Rust server 桥接出问题,`switch-agent-core.sh java` 切回 java 模式(`openjiuwen_extension` 仍含完整 sdk a2a 实现,Stage 3 取消保留了它)。

## 分阶段执行(本轮 client 侧 / 下阶段 server 全下沉)

调研发现 D2「删除 `OpenJiuwenA2aAgentExecutor` + 全移除 a2a-java-sdk」被 `DeferredA2aHandoffSettle` 阻塞:它是 Java-only sticky-session 委派核心,`complete()` 唯一调用点在 Java `ReActTaskExecutor:371`,Rust React 路径不发布 settle;executor 610 行编排逻辑(deferred handoff/settling/cancel)短期无法下沉 Rust。且 server executor 桥是 push 模式(Rust 主动调 Java,`AttachCurrentThread`+`GlobalRef`),比 client streaming 的 pull 模式(spike 2 已验证)高风险,未 spike。对齐 integration plan §5.2「逐步替代」,本 change 内部分两阶段(单 change 不拆分):

### 阶段 A(本轮):client 侧去 sdk + AgentCard 本地化

- D3:新建 `extensions.a2a.spec.AgentCard` + 8 嵌套类型(1:1 对齐 Rust 14 字段)
- D4:`A2ARemoteClient` 委托 Rust `JniA2aClient` + helper 下沉 `transformer.rs` + `nativeSendStreaming` pull 桥 Java 侧(spike 2 Rust 侧已做)+ `CloudSessionA2ARemoteClient` lockstep
- 1.5/1.6:`transformer.rs` 补 8 项能力 + 修 `is_terminal_state` bug
- D6(client 侧):pom 移除 `a2a-java-sdk-client` + `-client-transport-jsonrpc` + `-transport-jsonrpc` + property;5 服务 pom 移除 client 直接依赖
- 删除 client 侧 sdk 耦合类(`A2aClientSpecMapper`/`A2aClientTaskSupport`/`A2aEventResultMerger`/`A2AAgentCardAdapter` 等);server 侧类(`OpenJiuwenA2aServer`/`OpenJiuwenA2aAgentExecutor`/transport 等)保留至阶段 B
- client 侧已 spike 1(LF SDK 字段对齐)/ spike 2(pull 模式 streaming 桥)验证,可闭环

### 阶段 B(TODO,下阶段实施):server 桥接 + 全下沉 + sdk 全移除

- D1/D2:`nativeServe`/`nativeShutdown` JNI 桥接 + `OpenJiuwenA2aServer` 重构为 Rust handle 薄封装 + 删 sdk 装配链
- D5:Rust Redis TaskStore + `RedisA2aTaskStore` 薄桥接
- D6(server 侧):pom 移除 `a2a-java-sdk-server-common` + `a2a-java-sdk-bom` + `protobuf-java`(验证无其它引用)+ 删 server 侧 Java 类
- 前置 1(deferred handoff 下沉):Rust 实现 `DeferredA2aHandoffSettle` 等价(`tokio::sync::oneshot` + `HashMap<String, oneshot::Sender>` + task-local `current_a2a_task_id`),在 Rust `ControllerAgent::invoke`/`ReActAgent::react_loop_*` 的 `background_delegation_handoff` 出口发布 settle;下沉 settling 规则 / `ServerMessageConvertUtil` / cancel(`A2aTaskExecutionRegistry` -> `CancellationToken`)
- 前置 2(server executor push 桥 spike 3):验证 Rust `JavaCallbackExecutor` impl `AgentExecutor`,`execute(ctx)` spawn tokio task -> `AttachCurrentThread` -> JNI 调 `OpenJiuwenA2aAgentExecutor.execute(ctx, emitter)`,emitter 用 `GlobalRef` 持有,`addArtifact`/`complete`/`requiresInput`/`fail` 经 JNI 回调 push 到 Rust mpsc -> `BoxStream`(pull)。解决 `JNIEnv` 线程亲和 + `GlobalRef` 生命周期
- 前置 3:`DefaultRequestHandler::new(executor: impl AgentExecutor, ...)` 泛型单态化(非 `Box<dyn>`),`nativeServe` 需具体 executor 类型(或 enum 内部分发)
- 阶段 B 完成后 a2a-java-sdk 全移除,rust jar 摆脱 sdk

## Open Questions

- D5: 已决策 → Rust Redis TaskStore + Java 薄桥接(详见上 D5)。
- D3: 已决策 -> 新建 `extensions.a2a.spec.AgentCard`,1:1 对齐 Rust 14 字段(详见上 D3)。
- D4: 已决策 -> 下沉 Rust 扩展 `transformer.rs`,Java helper 删除/改薄(详见上 D4)。
- `protobuf-java` 移除前需确认无其它类(非 a2a)引用。
