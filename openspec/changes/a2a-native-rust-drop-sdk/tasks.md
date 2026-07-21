## 1. Rust JNI server 桥接

- [ ] 1.1 在 `crates/openjiuwen-jni/src/jni_a2a.rs` 新增 `nativeServe(agentCardJson, configJson) -> long handle`,调 `openjiuwen_core::extension::a2a::serve()`,handle 存入 server registry(对称 client 的 `A2A_REGISTRY`)
- [ ] 1.2 新增 `nativeShutdown(handle)`,停止 axum + tokio task,移除 handle
- [ ] 1.3 在 `register_a2a_methods` 注册新 JNI 方法到 Java 桥接类;必要时重构 `server.rs` 暴露 shutdown 句柄(`serve_with_shutdown`),确认 `lib.rs` `JNI_OnLoad` 调用
- [ ] 1.4 在 `jni_a2a.rs` 新增 `nativeSendStreaming(handle, requestJson, timeout)` 流式事件桥接(Java 回调逐 event;现状 `nativeSendMessage` 只返回最终文本),桥接 Rust `A2aEventStream`(`Pin<Box<dyn Stream>>`)为 Java 回调,超时/背压对齐
- [ ] 1.5 扩展 `transformer.rs` 补 8 项能力:Map↔`AgentCard` 双向 / event→Map 规范化(`{task|message|status_update|artifact_update:{task_id,context_id,status,artifact,final,metadata}}`)/ Map→`Message` 粒度(role/多 Part/task_id/metadata)/ `is_terminal_client_event`+`is_terminal_task`(基于 LF SDK `TaskState::is_terminal()`)/ `extract_task_id`(event+Map 多路径)/ `describe_mapped_event_kind` / URL 规范化 / 结构化合并(`{status,result_type,task_id}`,区分 `input_required` vs `completed`,display-status 噪声过滤)
- [ ] 1.6 修 `is_terminal_state` bug(`transformer.rs:157-167` 小写匹配 vs LF SDK `SCREAMING_SNAKE_CASE` 序列化)
- [ ] 1.7 Rust 端新增 Redis TaskStore(实现 `a2a-server-lf` TaskStore trait + redis crate 读写 task state),供 `RedisA2aTaskStore` 薄桥接(D5)

## 2. Java a2a 薄接口化(agent-core-rust 侧)

- [ ] 2.1 新建 `com.openjiuwen.extensions.a2a.spec.AgentCard` + 8 嵌套类型(`AgentCapabilities`/`AgentSkill`/`AgentInterface`/`AgentProvider`/`AgentExtension`/`AgentCardSignature`/`SecurityScheme`/`SecurityRequirement`),1:1 对齐 Rust `a2a::AgentCard` 14 字段(camelCase wire),不含 3 legacy(`url`/`preferredTransport`/`additionalInterfaces`);不复用 `singleagent.schema.AgentCard`(D3 决策:方案 B)
- [ ] 2.2 重构 `OpenJiuwenA2aServer` 为 Rust handle 薄封装(`build()` 构造 agentCard JSON + config JSON 调 `nativeServe`;`stop()` 调 `nativeShutdown`;保留类名)
- [ ] 2.3 重构 `A2aAgentCardBuilder` 构造 agentCard JSON(去 sdk spec 类型,用本地 POJO)
- [ ] 2.4 重构 `A2ARemoteClient` 委托 Rust `JniA2aClient`(`nativeCreate`/`nativeSendMessage`/`nativeGetTask`/`nativeDestroy`),保留 `RemoteClient` SPI
- [ ] 2.5 下沉 `A2aClientSpecMapper`/`A2aClientTaskSupport`/`A2aEventResultMerger` 到 Rust `transformer.rs`(见 1.5/1.6);Java 类删除或改薄壳委托(D4 决策:方案 a)
- [ ] 2.6 重构 `RedisA2aTaskStore` 去 sdk(D5 决策:Rust Redis TaskStore + Java 薄桥接,见 1.7)
- [ ] 2.7 重构 `AgentRegistry`/`AgentRegistryService` 用本地 `AgentCard` POJO(去 sdk `AgentCard` 入参)
- [ ] 2.8 删除 ~23 个 sdk 耦合/未消费类;grep 确认 `core.*` 引用的 `A2aMapUtils`/`A2ARemoteClient`/`JiuwenA2aRemoteClientFactory` 已保留或重构
- [ ] 2.9 验证 `core.*` 3 个类(`StreamingRemoteAgent`/`RemoteA2aStreamBridge`/`RemoteA2aProgressSpeakBridge`)编译通过
- [ ] 2.10 重构 `CloudSessionA2ARemoteClient`(cockpit_eval,extends `A2ARemoteClient`)重写的 `invoke`/`invokeStreaming`/`cancelTask`/`handleSdkEvent` 去 sdk,与父类 lockstep(D4)

## 3. agent-core-rust pom 依赖移除

- [ ] 3.1 从 `crates/openjiuwen-jni/pom.xml` 移除 `a2a-java-sdk-bom`(import)+ 4 个 `a2a-java-sdk-*` 直接 dep + property `a2a.sdk.version`
- [ ] 3.2 验证 `protobuf-java` 无非 a2a 类引用;若无则移除
- [ ] 3.3 清理 `pom.xml:89-93` 与 `:157-159` 过时注释
- [ ] 3.4 `./build.sh --clean --install` 验证 jar 编译成功;`grep -r "import org.a2aproject" crates/openjiuwen-jni/java/` 返回 0 匹配

## 4. Jiuwen-BBP starter 适配

- [ ] 4.1 `AgentCardController` 改返回本地 `AgentCard` POJO(去 `org.a2aproject.sdk.spec.AgentCard`)
- [ ] 4.2 `A2aJsonRpcController` 去 `A2AResponse`/`JsonUtil`/`JsonProcessingException`(JSON-RPC 由 Rust server 处理,controller 评估是否仍需)
- [ ] 4.3 `JiuwenA2aRedisTaskStoreConfiguration` 改 `TaskStore` 为本地接口
- [ ] 4.4 `A2aAgentCardPropertyMapper` 改 `AgentCapabilities`/`AgentSkill` 为本地 POJO
- [ ] 4.5 契约测试:`.well-known/agent-card.json` 下沉前后 JSON 字段一致
- [ ] 4.6 starter 编译无 `org.a2aproject.sdk.*` import

## 5. Jiuwen-BBP 服务 pom 移除 sdk

- [ ] 5.1 从 5 个服务(system/finance/navi/ui/carcontrol)pom 移除 `a2a-java-sdk-client` + `a2a-java-sdk-server-common` 直接依赖
- [ ] 5.2 各服务编译验证(`agent_common` 调研称无 a2a import,确认无需改)

## 6. 端到端验证

- [ ] 6.1 `./switch-agent-core.sh rust` + `./start.sh` 全服务启动,system 8082 a2a endpoint ready
- [ ] 6.2 `GET /.well-known/agent-card.json` 返回正确 JSON
- [ ] 6.3 a2a client(`A2ARemoteClient` 委托 Rust)调远端 agent(system -> navi)成功
- [ ] 6.4 `RedisA2aTaskStore`(navi)task 持久化验证(D5 方案)
- [ ] 6.5 回滚:`./switch-agent-core.sh java` 切回 java 模式,`openjiuwen_extension` 完整工作
- [ ] 6.6 a2a client streaming(`A2ARemoteClient.invokeStreaming` 委托 Rust `nativeSendStreaming`)逐 event 回调 + `cancelTask` task-id 回填验证(D4)
