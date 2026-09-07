## Why

agent-core-rust 的 a2a (Agent-to-Agent) 能力当前由 Java 侧通过 `a2a-java-sdk` 装配:`OpenJiuwenA2aServer.build()` (`server/OpenJiuwenA2aServer.java:143-171`) 拉起 19 个 `org.a2aproject.sdk.*` 类构造 JSON-RPC server。而 Rust 端 `crates/openjiuwen-core/src/extension/a2a/server.rs` 已有完整的原生 a2a server 实现(axum + `a2a-server-lf`,挂载 `POST /a2a/jsonrpc/` 与 `GET /.well-known/agent-card.json`),却**仅通过 JNI 暴露了客户端 4 个方法**(`jni_a2a.rs`),服务端 `nativeServe`/`nativeShutdown` 桥接缺失(`server.rs:70-72,103-112` 已预留位置但未实现)。

这造成双实现并存:agent-core-rust jar 强依赖 `a2a-java-sdk-*`(4 个直接依赖 + BOM,`pom.xml:55-61,94-109`),与"Rust 接管 a2a wire 协议"的目标矛盾(连 `pom.xml:157-159` 的注释都已过时地声称"No org.a2aproject.sdk dependency");Java 侧 36 个 a2a 类中 19 个直接耦合 sdk,其中 6 个文件(`JsonRpcTransportWrapper` 34 import 等)占 76% 的 sdk import。下沉 a2a 到 Rust 原生、Java 仅保留 `openjiuwen_demo` 消费的薄接口、移除 sdk 依赖,可消除双实现、收敛协议层到 Rust、降低 jar 体积与维护面。

## What Changes

- **Rust JNI 桥接**:在 `crates/openjiuwen-jni/src/jni_a2a.rs` 新增 `nativeServe`/`nativeShutdown`,调用已有的 `server.rs::serve()` 与 shutdown,把 Rust 原生 a2a server 暴露给 JVM。
- **Java 薄接口化**:`OpenJiuwenA2aServer` 重构为持有 Rust server handle 的薄封装(nativeServe 启动 / nativeShutdown 停止);删除与 sdk 深度耦合的 server 装配类(`JsonRpcTransportWrapper`、`OpenJiuwenA2aRequestHandler`、`OpenJiuwenA2aAgentExecutor`、`JsonRpcTransportMetadata`、`MainEventBusProcessorSupport`、`A2aSdkAgentCardFactory` 等);保留 `openjiuwen_demo` 实际消费的 13 个 a2a 类(其中 `OpenJiuwenA2aServer`/`A2aAgentCardBuilder`/`RedisA2aTaskStore`/`AgentRegistry` 4 个重构为薄桥接,其余 9 个本就无 sdk 依赖)。
- **starter 适配**:`openjiuwen-a2a-spring-boot-starter` 中对 `org.a2aproject.sdk.*` 的 7 处直接引用(`AgentCardController` 返回 `spec.AgentCard`、`A2aJsonRpcController` 用 `A2AResponse`/`JsonUtil`/`JsonProcessingException`、`JiuwenA2aRedisTaskStoreConfiguration` 注入 `server.tasks.TaskStore`、`A2aAgentCardPropertyMapper` 用 `AgentCapabilities`/`AgentSkill`)改为本地 POJO/Map 或 openjiuwen-jni 镜像类型。
- **BREAKING**:`crates/openjiuwen-jni/pom.xml` 移除 `a2a-java-sdk-bom`(import)+ 4 个 `a2a-java-sdk-*` 直接依赖 + property `a2a.sdk.version`;agent-core-rust jar 不再传递 a2a-java-sdk。`openjiuwen_demo` 5 个服务 pom 中仅为拿 `AgentCard`/`TaskStore` 类型而声明的 `a2a-java-sdk-client`/`a2a-java-sdk-server-common` 直接依赖一并移除。
- 清理 `pom.xml:89-93` 与 `:157-159` 的过时注释。

## Capabilities

### New Capabilities

- `a2a-server-native-bridge`: Rust 原生 a2a server 通过 JNI 暴露给 Java;Java 侧保留 `openjiuwen_demo` 消费的薄接口层,删除与 a2a-java-sdk 耦合的 server 装配类。

### Modified Capabilities

- `jni-pom-dependency-expansion`: 原 requirement 要求 jni pom **声明** a2a-java-sdk 依赖(供 36 个迁移类编译);本次反向**移除** `a2a-java-sdk-bom` 及 4 个 `a2a-java-sdk-*` 依赖(协议层下沉 Rust 后不再需要)。mcp/jedis 依赖保留;`protobuf-java` 是否随 sdk 移除待 design 确认。

## Impact

- **agent-core-rust**:
  - `crates/openjiuwen-jni/src/jni_a2a.rs`:新增 2 个 JNI 函数 + 方法注册
  - `crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/`:删除 ~23 个未被 openjiuwen_demo 消费的类,重构 ~13 个保留类(4 个改薄桥接)
  - `crates/openjiuwen-jni/pom.xml`:移除 a2a-sdk 依赖与过时注释
- **Jiuwen-BBP**(跨仓库):
  - `openjiuwen_demo/openjiuwen-a2a-spring-boot-starter`:controller/config/properties 的 7 处 sdk 引用改本地类型
  - 5 个 demo 服务 pom:移除 `a2a-java-sdk-client`/`a2a-java-sdk-server-common` 直接依赖
- **依赖**:agent-core-rust jar 不再传递 `a2a-java-sdk-*`;jar 体积下降;`protobuf-java` 可能随之移除
- **风险**:`RedisA2aTaskStore`(implements sdk `TaskStore`/`TaskStateProvider`)需重新设计为 Rust 桥接或本地接口;starter `AgentCardController` 返回类型变更对前端 `.well-known/agent-card.json` 契约的影响需验证
- **不在范围**:cockpit_eval 的 4 个缺失类(`MqRemoteClient`/`ResourceRegistry`/`DashScopeModelClientFactory`/`OpenAiModelClientFactory`)与 a2a 无关,属独立 mirror 问题,不纳入本次
