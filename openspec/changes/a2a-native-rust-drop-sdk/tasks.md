## 分阶段说明

调研发现 D2「删除 `OpenJiuwenA2aAgentExecutor` + 全移除 a2a-java-sdk」被 `DeferredA2aHandoffSettle`(Java-only sticky-session 委派核心,`complete()` 唯一调用点在 Java `ReActTaskExecutor:371`,Rust React 路径不发布 settle)阻塞,server executor 桥是 push 模式(`AttachCurrentThread`+`GlobalRef`,比 client streaming pull 模式高风险,未 spike)。对齐 integration plan §5.2「逐步替代」,本 change 内部分两阶段(单 change 不拆分),详见 `design.md`「分阶段执行」:

- **阶段 A(本轮)**:client 侧去 sdk + AgentCard 本地化(D3/D4/D6-client)。已 spike 1/2 验证可闭环。
- **阶段 B(TODO,下阶段实施)**:server 桥接 + 全下沉 + sdk 全移除(D1/D2/D5/D6-server)。前置:deferred handoff 下沉 Rust + server executor push 桥 spike 3。

## 1. Rust JNI 桥接

### 阶段 A(本轮)

- [x] 1.4a Rust `nativePollEvent` 改调 `transformer::client_event_to_map` 规范化(返回 `{"task"|"message"|"status_update"|"artifact_update"}` wire map,Java 不再需 `A2aClientSpecMapper.clientEventToMap`);`JniA2aClient` 声明 `nativeSendStreamingStart/Poll/Stop` + 3 public 低级包装(`sendStreamingStart`/`pollEvent`/`sendStreamingStop`),mvn compile 通过(Rust 侧 spike 2 `jni_a2a.rs:222-330` 已做)
- [x] 1.4b `A2ARemoteClient.invokeStreaming` poll loop(用 `JniA2aClient` 低级 + terminal/input_required 判断 + onEvent + merge;`handleSdkEvent` 重构接 Map 而非 SDK `ClientEvent`)—— 与 2.4 合并实施
- [x] 1.5 扩展 `transformer.rs` 补 8 项能力:Map↔`AgentCard` 双向 / event->Map 规范化(`{task|message|status_update|artifact_update:{task_id,context_id,status,artifact,final,metadata}}`)/ Map->`Message` 粒度 / `is_terminal_client_event`+`is_terminal_task`(基于 LF SDK `TaskState::is_terminal()`)/ `extract_task_id`(多路径)/ `describe_mapped_event_kind` / URL 规范化 / 结构化合并(`{status,result_type,task_id}`,区分 `input_required` vs `completed`,display-status 噪声过滤)
- [x] 1.6 修 `is_terminal_state` bug(`transformer.rs:157-167` 小写匹配 vs LF SDK `SCREAMING_SNAKE_CASE`),并修 spike 1 test 假阳性断言

### 阶段 B(TODO,下阶段实施)

- [ ] 1.1 `nativeServe(agentCardJson, configJson) -> long handle`,调 `serve()`,handle 存入 server registry // TODO 阶段B
- [ ] 1.2 `nativeShutdown(handle)`,停止 axum + tokio task // TODO 阶段B
- [ ] 1.3 `register_a2a_methods` 注册 server JNI 方法;`server.rs` 暴露 shutdown 句柄(`serve_with_shutdown`) // TODO 阶段B
- [ ] 1.7 Rust 端 Redis TaskStore(impl `a2a-server-lf` TaskStore trait + redis crate),供 `RedisA2aTaskStore` 薄桥接(D5) // TODO 阶段B
- [ ] 1.8 spike 3:server executor push 桥(`JavaCallbackExecutor` impl `AgentExecutor`,`AttachCurrentThread`+`GlobalRef`+emitter 回调 -> mpsc -> `BoxStream`) // TODO 阶段B 新增
- [ ] 1.9 deferred handoff 下沉 Rust(`DeferredA2aHandoffSettle` 等价 + Rust React 路径 `background_delegation_handoff` 出口发布 settle + settling 规则 + `ServerMessageConvertUtil` + cancel `CancellationToken`) // TODO 阶段B 新增

## 2. Java a2a 薄接口化(agent-core-rust 侧)

### 阶段 A(本轮)

- [x] 2.1 新建 `com.openjiuwen.extensions.a2a.spec.AgentCard` + 8 嵌套类型(`AgentCapabilities`/`AgentSkill`/`AgentInterface`/`AgentProvider`/`AgentExtension`/`AgentCardSignature`/`SecurityScheme`/`SecurityRequirement`),1:1 对齐 Rust `a2a::AgentCard` 14 字段(camelCase wire),不含 3 legacy(D3 方案 B)
- [x] 2.4 重构 `A2ARemoteClient` 委托 Rust `JniA2aClient`(`nativeCreate`/`nativeSendMessage`/`nativeSendStreaming`/`nativeGetTask`/`nativeCancelTask`/`nativeDestroy`),保留 `RemoteClient` SPI;`cancelTask` 已改 native(Rust `A2aClient::cancel_task` + JNI `nativeCancelTask` + `JniA2aClient.cancelTask` wrapper,去 SDK client/spec imports + `isTaskAlreadyTerminal`);`invoke`=`invokeStreaming(null)` 走流式合并;`nativeSendMessage`/`nativeGetTask` 暂未用;cargo check + mvn compile 通过
- [ ] 2.5 下沉 `A2aClientSpecMapper`/`A2aClientTaskSupport`/`A2aEventResultMerger` 到 Rust `transformer.rs`(见 1.5/1.6);Java 类删除或改薄壳委托(D4 方案 a)
- [ ] 2.7 重构 `AgentRegistry`/`AgentRegistryService` 用本地 `AgentCard` POJO(去 sdk `AgentCard` 入参)
- [ ] 2.8 删除 client 侧 sdk 耦合/未消费类;server 侧类(`OpenJiuwenA2aServer`/executor/transport 等)保留至阶段 B;grep 确认 `core.*` 引用的 `A2aMapUtils`/`A2ARemoteClient`/`JiuwenA2aRemoteClientFactory` 已保留或重构
- [x] 2.9 验证 `core.*` 3 个类(`StreamingRemoteAgent`/`RemoteA2aStreamBridge`/`RemoteA2aProgressSpeakBridge`)编译通过
- [~] 2.10 ~~重构 `CloudSessionA2ARemoteClient`~~ **已取消**:cockpit_eval 只依赖 agent-core-java/cockpit,不切换 rust;openjiuwen_demo 无 cloud session,remote a2a `cancelTask` 为 dead path。无需改 cockpit_eval(D4)

### 阶段 B(TODO,下阶段实施)

- [ ] 2.2 重构 `OpenJiuwenA2aServer` 为 Rust handle 薄封装(`build()` 构造 agentCard JSON + config JSON 调 `nativeServe`;`stop()` 调 `nativeShutdown`) // TODO 阶段B
- [ ] 2.3 重构 `A2aAgentCardBuilder` 构造 agentCard JSON(去 sdk spec 类型,用本地 POJO) // TODO 阶段B
- [ ] 2.6 重构 `RedisA2aTaskStore` 去 sdk(D5:Rust Redis TaskStore + Java 薄桥接,见 1.7) // TODO 阶段B
- [ ] 2.11 删除 server 侧 sdk 耦合类(`OpenJiuwenA2aServer`/`OpenJiuwenA2aAgentExecutor`/`OpenJiuwenA2aRequestHandler`/`JsonRpcTransportWrapper`/`JsonRpcTransportMetadata`/`MainEventBusProcessorSupport`/`A2aSdkAgentCardFactory` 等) // TODO 阶段B 新增

## 3. agent-core-rust pom 依赖移除

### 阶段 A(本轮)

- [x] 3.1a 从 `crates/openjiuwen-jni/pom.xml` 移除 client 侧 sdk dep:✅已移除 `a2a-java-sdk-client-transport-jsonrpc`(client transport 0 引用)+ `a2a-java-sdk-client`(client.* 0 引用:删 `A2aClientTaskSupport`/`A2aClientSpecMapper` dead SDK `ClientEvent` 方法 + `WellKnownAgentCardResolver` 改本地 `HttpClient` fetch + `JsonUtil` 解析);✅显式加 `a2a-java-sdk-spec`(spec.* 48 引用 server+client 共用,原由 client 传递);保留 `a2a-java-sdk-server-common` + `a2a-java-sdk-transport-jsonrpc`(server 侧,Stage B);property `a2a.sdk.version` 保留(BOM + server deps,Stage B 全清)。mvn compile EXIT=0。
- [x] 3.2 验证 `protobuf-java`:java/ 零直接引用(`com.google.protobuf` count 0),仅 SDK 间接用(spec/server-common/transport-jsonrpc 序列化);client SDK 已移除(3.1a),protobuf 留阶段 B 随 server SDK 移除
- [x] 3.3 清理 `pom.xml` 过时注释:`pom:89-93`(原 "36 classes... a2a clients")3.1a 已改为 spec types 描述;`pom:157-159`(原 "No org.a2aproject.sdk dependency")改为 "client SDK removed in 3.1a, server SDK remain until Stage B"
- [x] 3.4 `./build.sh --clean --install` 验证:✅ EXIT=0(Rust .so `libjiuwenrust_jni.so` + Java jar `agent-core-rust-0.1.12.jar` install ~/.m2);✅ `grep "import org.a2aproject.sdk.client" crates/openjiuwen-jni/java/` 0 匹配(client 侧);✅ mvn compile + cargo check EXIT=0

### 阶段 B(TODO,下阶段实施)

- [ ] 3.1b 移除 `a2a-java-sdk-server-common`(server 侧)+ `a2a-java-sdk-bom`(import) // TODO 阶段B
- [ ] 3.5 `protobuf-java` 移除(若 3.2 确认仅 server 用) // TODO 阶段B

## 4. Jiuwen-BBP starter 适配

### 阶段 A(本轮)

- [x] 4.1 `AgentCardController` 改返回本地 `AgentCard` POJO(去 `org.a2aproject.sdk.spec.AgentCard`)
- [x] 4.4 `A2aAgentCardPropertyMapper` 改 `AgentCapabilities`/`AgentSkill` 为本地 POJO
- [x] 4.6a starter 编译无 client 侧 `org.a2aproject.sdk.client.*` import

### 阶段 B(TODO,下阶段实施)

- [ ] 4.2 `A2aJsonRpcController` 去 `A2AResponse`/`JsonUtil`/`JsonProcessingException`(JSON-RPC 由 Rust server 处理) // TODO 阶段B
- [ ] 4.3 `JiuwenA2aRedisTaskStoreConfiguration` 改 `TaskStore` 为本地接口 // TODO 阶段B
- [ ] 4.5 契约测试:`.well-known/agent-card.json` 下沉前后 JSON 字段一致 // TODO 阶段B
- [ ] 4.6b starter 编译无 server 侧 `org.a2aproject.sdk.server.*` import // TODO 阶段B

## 5. Jiuwen-BBP 服务 pom 移除 sdk

### 阶段 A(本轮)

- [x] 5.1a 从 5 个服务(system/finance/navi/ui/carcontrol)pom 移除 `a2a-java-sdk-client` 直接依赖
- [x] 5.2 各服务编译验证(`agent_common` 调研称无 a2a import,确认无需改)

### 阶段 B(TODO,下阶段实施)

- [ ] 5.1b 5 服务移除 `a2a-java-sdk-server-common` 直接依赖 // TODO 阶段B

## 6. 端到端验证

### 阶段 A(本轮)

- [x] 6.3 a2a client(`A2ARemoteClient` 委托 Rust)调远端 agent(system -> navi)成功 // ✅ 2026-07-21 验证:system->navi native streaming 打通(message_sent→first_event(status_update)→input_required_release→invoke_complete, eventCount=5, reply="您要去第几个？请回复序号。");fix: `A2ARemoteClient.invokeStreamingViaNative` double-transform bug — 原调 `A2ATransformer.toA2aRequest(inputs)` 产 wire `{message:{parts:[{text:query}]}}`,Rust `build_send_message_request` 期望 flat `{query}`,报 "a2a request missing 'query'";改为传 flat `new LinkedHashMap<>(inputs)`,Rust 侧自转 wire
- [~] 6.6 a2a client streaming(`A2ARemoteClient.invokeStreaming` 委托 Rust `nativeSendStreaming`)逐 event 回调 + `cancelTask` task-id 回填验证(D4) // ✅ 逐 event 回调(eventCount=5, onEvent 逐个)+ task-id 回填(activeTaskId 从 navi status_update event 提取=`d51833e9...`, RAIL result task_id 回填)验证通过;⚠️ cancelTask 链路 client 侧已实现(2.4 Rust `nativeCancelTask`→LF SDK `cancel_task`→`tasks/cancel`),但 navi server(Java SDK a2a server)不支持 `tasks/cancel`(-32601 Unsupported JSON-RPC method,SDK method 路由在 `CancelTaskRequest` dispatch 前拒绝),server gap 属 Stage B server bridge;system demo 不调 cancelTask(2.10 dead path,`cancelActiveChat` 只 `interrupt()` 本地 worker),无实际影响

### 阶段 B(TODO,下阶段实施)

- [ ] 6.1 `./switch-agent-core.sh rust` + `./start.sh` 全服务启动,system 8082 a2a endpoint ready // TODO 阶段B
- [ ] 6.2 `GET /.well-known/agent-card.json` 返回正确 JSON // TODO 阶段B
- [ ] 6.4 `RedisA2aTaskStore`(navi)task 持久化验证(D5) // TODO 阶段B
- [ ] 6.5 回滚:`./switch-agent-core.sh java` 切回 java 模式 // TODO 阶段B
