# Stage B 实施计划(方案 Y 全下沉,分 4 批,本轮做第一批)

## 调研结论(决定方案 Y 可行性的关键事实)

1. **agent 执行已走 Rust**:`Runner.runAgent` -> `JniRunner.nativeRunAgent`(Runner.java:118)-> Rust agent.invoke/react_loop(java 模式才走 `invokeJavaAgent`)。**方案 Y 不需切 agent 执行路径**。
2. **Rust controller 极简**:`react_task_executor.rs` 125 行(只 `react_loop_invoke`,无 delegation/settling/cancel);`single_agent/` 无 delegation 子模块;全 core 无 settle/handoff/deferred 实现。
3. **Java controller 完整但 a2a executor 不直接依赖**:ReActTaskExecutor 384 行(含 background delegation/settling/cancel)+ ReactLoop 1615 行;但 navi a2a executor -> `RunnerA2aAgentHandler.invoke` -> `Runner.runAgent` -> Rust agent,**不直接调 ReactLoop**。
4. **deferred handoff 现状**:settle 发布(`DeferredA2aHandoffSettle.complete`)唯一调用点 Java `ReActTaskExecutor:371`;Rust react_loop 无 `background_delegation` 出口(grep 空)。rust 模式下 background delegation 场景可能已 broken(简单同步场景 OK,6.3 验证 input-required 正常)。
5. **AgentExecutor trait(a2a-server-lf)是 pull 模式**:`execute(ctx) -> BoxStream<Result<StreamResponse, A2AError>>`(非 push 回调)。Rust executor 把 agent event stream 映射为 BoxStream<StreamResponse>。
6. **server.rs::serve 已有**:`serve<E: AgentExecutor>`(server.rs:58)+ `DefaultRequestHandler::new(executor, InMemoryTaskStore)` + EchoExecutor 示例。前置 3(泛型单态化)**非阻塞**:`serve::<RustA2aExecutor>()` 单态化即可。
7. **TaskStore trait**(a2a-server-lf-0.4.0):`pub trait TaskStore: Send + Sync + 'static`(D5 Rust 实现目标,第一批用 InMemoryTaskStore)。

## 方案 Y 真实规模

不需切 agent 执行路径(已 Rust)。需:Rust a2a executor + deferred handoff settle 下沉 + nativeServe/nativeShutdown + OpenJiuwenA2aServer 重构 + 删 Java executor + Rust Redis TaskStore + sdk 全移除 + starter 适配 + e2e。分 4 批推进。

## 第一批 Stage B-1(本轮):Rust server 桥接跑通 + 简单 e2e

**目标**:Rust server(nativeServe)接管 navi HTTP/JSON-RPC,用 Rust a2a executor(调 Rust agent),验证 navi 同步导航 + input-required e2e。Java executor 暂保留(过渡),sdk 不全移。

### 步骤

1. **Rust a2a executor**(`crates/openjiuwen-core/src/extension/a2a/server_executor.rs` 新建)
   - `struct RustA2aExecutor { agent_id, agent_handle }` impl `AgentExecutor`(a2a-server-lf)
   - `execute(ctx)`:从 `ExecutorContext`(task_id/context_id/message.parts.text)提取 query -> 根据 agent_id 取 Rust agent(复用 `nativeRunAgent` 的 Rust agent registry 路径)-> `react_loop_stream` -> 映射为 `BoxStream<Result<StreamResponse>>`(artifact_update chunk + status_update + terminal `Task(Completed|InputRequired)`)
   - `cancel(ctx)`:CancellationToken 基础(完整 cancel 留 B-2)
   - 对齐 Java `OpenJiuwenA2aAgentExecutor` 的 streaming/blocking 语义(input-required -> `Task(InputRequired)`;completed -> `Task(Completed)` + artifact;chunk -> `artifact_update`)

2. **nativeServe/nativeShutdown JNI 桥**(`crates/openjiuwen-jni/src/jni_a2a.rs`)
   - `a2a_native_serve(agent_card_json, config_json) -> jlong handle`:调 `server::serve::<RustA2aExecutor>(...)`,handle 存 server registry(对称 client `A2A_REGISTRY`)
   - `a2a_native_shutdown(handle)`:停 axum + tokio task(`serve_with_shutdown`)
   - `JniA2aServer.java` wrapper(nativeServe/nativeShutdown 声明)+ register JNI 方法

3. **build_card_from_json 14 字段扩展**(`server.rs:113`):对齐本地 spec POJO 序列化的 JSON(camelCase 14 字段),供 nativeServe 构造 `AgentCard`

4. **OpenJiuwenA2aServer 重构**(`crates/openjiuwen-jni/java/.../server/OpenJiuwenA2aServer.java`)
   - `build()` 构造 agentCard JSON(本地 spec POJO 序列化)+ config JSON -> 调 `nativeServe` 拿 handle
   - `start()`/`stop()` 调 `nativeShutdown`
   - **保留类名**(starter `@ConditionalOnClass` 契约不变)
   - 删 sdk 装配链调用(`RequestHandler`/`JsonRpcTransportWrapper` 装配 -> Rust nativeServe 替代)

5. **A2aAgentCardBuilder 构造 agentCard JSON**(2.3):用本地 spec POJO 序列化(去 sdk spec 类型),产出 14 字段 camelCase JSON

6. **简单 e2e**:navi 同步导航 + input-required(6.3 场景),验证 Rust server 桥接替代 Java sdk server;`curl navi /.well-known/agent-card.json` 手动契约对比

### 第一批不做(留后续批次)
- deferred handoff settle 下沉(B-2,background delegation 场景)
- 删 Java executor(B-2)
- Rust Redis TaskStore(B-3,第一批用 InMemoryTaskStore)
- sdk 全移除(B-3,第一批 Rust server 接管 transport/handler,Java executor 暂留)
- starter 去 server.* import(B-3/B-4)

## 后续批次(概述,本轮不做)
- **B-2**:deferred handoff settle 下沉 Rust(react_loop `background_delegation` 出口 + `DeferredA2aHandoffSettle` 等价 oneshot+HashMap+task-local + settling/cancel)+ 删 Java executor + server sdk 装配类
- **B-3**:Rust Redis TaskStore(D5,impl TaskStore trait + redis crate)+ pom sdk 全移除 + protobuf + starter 去 server.* import
- **B-4**:全服务 e2e(6.1/6.2/6.4/6.5)+ agent-card.json 契约测试(4.5)+ navi tasks/cancel 支持(6.6 server gap)

## 风险 + 验证
- **Rust executor streaming -> BoxStream 语义**:对齐 Java emitter 回调(addArtifact/complete/requiresInput)-> StreamResponse。验证:navi e2e 对比 6.3 结果(eventCount/ reply)
- **ExecutorContext -> Rust 映射**:task_id/context_id/message.parts.text。验证:navi 收到正确 query
- **build_card_from_json 14 字段**:对齐本地 spec POJO JSON。验证:.well-known/agent-card.json 契约对比
- **nativeServe tokio + axum 嵌入 JVM**:对称 client 桥(已验证)。验证:navi 启动/停止
- **Java executor 过渡期共存**:第一批 Rust executor 接管,Java executor 保留(不删),sdk server transport 随重构移除,sdk executor 相关暂留。验证:grep sdk 引用 + 编译

## 验证命令
- `cargo check -p openjiuwen-core -p openjiuwen-jni`
- `./build.sh --clean --install`(jar + .so)
- `mvn -f crates/openjiuwen-jni/pom.xml clean compile`
- navi e2e:`curl -X POST localhost:8082/api/chat -d '{"message":"帮我导航到陆家嘴"}'`(system -> navi Rust server)+ `curl navi /.well-known/agent-card.json`
