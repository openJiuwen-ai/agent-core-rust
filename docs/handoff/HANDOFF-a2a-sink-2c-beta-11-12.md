# HANDOFF — a2a extension 包下沉收尾 (core-rust-sink 2c-β-11 / β-12)

> 换机交接文档。本轮把 `com.openjiuwen.extensions.a2a` 的剩余 Java 下沉/删除干净,并在结尾判定 `RunnerA2aAgentHandler` 无需改动。
> 接手者:读本文档 + `docs/handoff/HANDOFF-2c-beta-tool-bridge.md`(β-1~β-10 + a2a 现状核查),从「剩余任务」继续。

---

## 0. 如何接手 (新机器)

```bash
git clone git@atomgit.com:hupii/agent-core-rust.git
cd agent-core-rust
git log --oneline -5   # 顶部应为 adaf9e7 (2c-β-12)
```

| 项 | 值 |
|---|---|
| 远端仓库 | `git@atomgit.com:hupii/agent-core-rust.git` (origin/main) |
| 最新 commit | `adaf9e7 feat(a2a): sink remaining transformer/url-helpers + purge dead convertutil/eventbus (core-rust-sink 2c-β-12)` |
| 关联 BBP 仓库(只读,**禁止改一行**) | `~/code/Jiuwen-BBP`(含 `openjiuwen_demo` 8 个 demo agent + `openjiuwen_extension`/`openjiuwen_src` 原始 java) |
| 前序交接 | `docs/handoff/HANDOFF-2c-beta-tool-bridge.md`(β-1~β-10 + duplex/tool-bridge) + `HANDOFF.md`(Phase 2b duplex 总览) |
| 本轮提交 | `82150c1`(β-11: Chunks F/G/H/I) + `adaf9e7`(β-12: input-transforms + url-helpers + 死代码清除) |

> 原 Claude auto-memory 在 `~/.claude/.../memory/`,**不随 clone 转移**。本轮关键结论已写进本文 + memory 文件 `runner-a2a-handler-already-rust-backed.md`(在新机器上需重新落盘,见第 5 节)。

---

## 1. 本轮做了什么(一句话)

把 `crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/` 下**所有真实活路径 Java** 改成调 Rust 的薄壳 / 直接删死代码;并判定 `RunnerA2aAgentHandler` **不用改**(它调的 `Runner.runAgent` 在 agent-core-rust 里本身就是 Rust 薄壳)。

### 1.1 下沉到 Rust 的(β-11)

| Java 类 | 去向 |
|---|---|
| `RedisA2aTaskStore` | → Rust `extension/a2a/task_store.rs`(`RedisBackend`+`InMemoryBackend`,`from_redis_url` 工厂,SCAN+MGET list,context_id/status 过滤,timestamp desc nulls-last + id desc 排序,id-token 分页,history 截断)。`JniA2aServer.setTaskStore` 用 Rust store 重建 `DefaultRequestHandler`;`OpenJiuwenA2aServer.build()` 透传 redisUrl。跨 pod 续跑现在走 Rust。 |
| `WellKnownAgentCardResolver` | → Rust `extension/a2a/discovery.rs`(`fetch_well_known_agent_card` 用 reqwest,**无新依赖**;Java 壳用 `JsonUtil.fromJson` 重组 `AgentCard`)。 |
| `A2aEventResultMerger` (508→33 行) | → Rust `transformer.rs::merge_raw_events`(原始 wire-map JSON 合并,区别于已有 typed-enum `merge_events`;派发:artifact-aware → input-required-only → generic text → selectResponseEvent fallback)。 |
| `A2ATransformer.fromA2aResponse` | → Rust `transformer.rs::from_a2a_response`(task/message/status_update/artifact_update 分支 + List[0]+fallback array shape,~30 private helper:string_or_none/extract_text_from_parts/normalize_artifact/to_ojw_status/build_agent_result/message_to_result/task_to_result/is_working_delegation_artifact_update 复用 is_delegation_progress_type+stage=working/prefer_completed_settle_body/is_display_status_noise 修正为 Java `(?m)` 多行 strip 语义)。 |

### 1.2 下沉到 Rust 的(β-12)

| Java 方法 | Rust 对应 |
|---|---|
| `A2ATransformer.toA2aRequest` | `transformer.rs::build_send_message_request_map`(`{message:{message_id,role:"ROLE_USER",context_id?,task_id?,parts:[{text}],metadata?}}` wire-map) |
| `A2ATransformer.fromA2aMessage` | `transformer.rs::from_a2a_message`(parts→query 优先链:parts text → metadata query/question → top-level;sessionId+conversation_id=context_id;task_id;copy metadata) |
| `A2aUrlUtils.appendJsonRpcPath` | `transformer.rs::append_json_rpc_path` |
| `A2aMapUtils.extractTextFromParts` | `transformer.rs::extract_text_from_parts_pub` |
| `A2aClientSpecMapper.resolveUrl/normalizeUrl/fromAgentCard` | Rust `resolve_card_url`(现已兼容 top-level `url` + snake `supported_interfaces`)/`normalize_json_rpc_url`/`from_agent_card` |

JNI 侧(`jni_a2a.rs` + `JniA2aClient.java`)新增 7 个 native + wrapper:`nativeBuildSendMessageRequest` / `nativeFromA2aMessage` / `nativeExtractTextFromParts` / `nativeAppendJsonRpcPath` / `nativeResolveServiceBaseUrl` / `nativeNormalizeJsonRpcUrl` / `nativeFromAgentCard`(签名 `(Ljava/lang/String;)Ljava/lang/String;`)。

### 1.3 删除的死代码(纯 agent-core-rust 树,BBP 自己的副本不动)

| 删除文件 | 原行数 | 死因 |
|---|---|---|
| `OpenJiuwenA2aAgentExecutor.java` | 610 | Chunk D 之后已无 caller,只剩 docstring/comment 引用 |
| `OpenJiuwenA2aRequestHandler.java` | 162 | 同上 |
| `ServerMessageConvertUtil.java` | 166 | executor 删后 0 caller |
| `MainEventBusProcessorSupport.java` | 36 | 0 caller |

### 1.4 判定不改的:`RunnerA2aAgentHandler`(关键结论)

用户问:"agent-core-rust 取代 agent-core-java,rust 版不存在 agent-core-java,把 `RunnerA2aAgentHandler` 改成调 Rust runner 是不是必须的?"

**答:不必须。** 事实链:
1. `RunnerA2aAgentHandler` 只调 `Runner.runAgent`(行 66)/ `Runner.runAgentStreaming`(行 88),不碰 agent-core-java 任何专属 API。
2. agent-core-rust **自己提供** `com.openjiuwen.core.runner.Runner`(`crates/openjiuwen-jni/java/com/openjiuwen/core/runner/Runner.java`),且是 **Rust 薄壳**:
   - `runAgent` → `JniRunner.nativeRunAgent`(`JniRunner.java:79` native 声明)→ Rust `crates/openjiuwen-jni/src/jni_runner.rs` + `crates/openjiuwen-core/src/runner/runner.rs`
   - `runAgentStreaming` → `JniRunner.nativeRunAgentStreaming`(`JniRunner.java:93`)
3. demo pom 里 agent-core-rust 排在 agent-core-java **前面**(Maven first-dependency-wins),所以 `com.openjiuwen.core.runner.Runner` 运行时解析到 agent-core-rust 的薄壳版,不是 agent-core-java 的。

**结论**:删 agent-core-java 后,`Runner` 类还在(agent-core-rust 提供)、签名不变、底下直接 native 进 Rust。`RunnerA2aAgentHandler` 不用动一行,运行时已经走 Rust。判它"JVM-bound 不能沉"是错的(已纠正)。

**唯一边界**:`Runner.runAgent` 内 `resolveJavaAgent` 分支——传纯 Java `BaseAgent`(非 `JniControllerAgent`/`JniReActAgent`,如 cockpit/demo 的 `SystemAgent`)时走 `agent.invoke()` 直调 Java。这条是给 Java agent 留的,rust 版要保留;a2a 场景传的是 `agentId:String`,命中 `nativeRunAgent` 这条 Rust 路径,不受影响。

---

## 2. 最终 a2a 树状态

`crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/` 下:
- **14 个薄壳** Java 类(类名+继承+构造签名保留,方法体委托 `JniA2aClient`/`JniA2aServer` → Rust)
- **4 个已删**(见 1.3)
- **~25 个保留 Java**(合理保留,见第 4 节)

Rust 侧 `crates/openjiuwen-core/src/extension/a2a/`:
- `mod.rs` / `client.rs` / `server.rs` / `transformer.rs`(~2200 行 + 本轮新增 ~1300 行) / `task_store.rs`(新) / `discovery.rs`(新)

---

## 3. 4-gate 验证(β-12 收尾)

| Gate | 结果 |
|---|---|
| `cargo check` (core + jni) | 0 error |
| `cargo test --workspace` | 全绿(core 2343 passed;transformer 37 测含本轮新增的 merge/from_a2a_response/from_a2a_message/build_send_message_request_map) |
| `cd crates/openjiuwen-jni && mvn clean install` | SUCCESS |
| `cd ~/code/Jiuwen-BBP && mvn clean install -DskipTests` | SUCCESS |

> cursor 环境跑法 + 三坑(`CARGO_TARGET_DIR` 劫持 / 沙箱代理 env 致环境敏感测试假失败 / .so 串行重启)见 `HANDOFF-2c-beta-tool-bridge.md` 第 8 节,本机直接跑无需特殊处理。

---

## 4. 合理保留 Java 的(不要再去沉)

这些返回 **SDK sealed 类型 / Java record / Spring bean**,JNI 沉不了,属于合理边界:

| 类 | 保留原因 |
|---|---|
| `A2aSpecConverter` / spec POJO 系列 | 返回 Java record,JNI 不能返回 record |
| `A2aSdkAgentCardFactory` / `A2AAgentCardAdapter` | 返回 SDK `AgentCard`(sealed PermittedSubclasses,只能复用 SDK 子类经 assembler 重建) |
| `A2aAgentCardBuilder` / registry 系列 | Spring `@Component`/`@Bean`,bean 生命周期 JVM 管 |
| `OpenJiuwenA2aServer`(SDK transport) | 用户钦定保留 spring+SDK transport |
| `A2aMapUtils` | BBP lazy-ref 安全网(BBP 类引用其方法,agent-core-rust 删了会 NoSuchMethodError) |
| `RunnerA2aAgentHandler` | 见 1.4,已天然走 Rust |

> A2AResponse 是 **sealed**(PermittedSubclasses),不能 subclass;只能复用 SDK permitted subclasses 经 `A2aResponseAssembler` 重建。rust react loop 已内联消化 deferred handoff。

---

## 5. 剩余任务(接手从这里继续)

a2a 下沉本身**已收口**——所有真实活路径已走 Rust。剩下的是验证 + 收尾性质:

1. **demo server 整链路端到端从未手动跑过**(spring boot + SDK transport + 薄壳 Runner + 真 agent + DeepSeek key)。需要 `DEEPSEEK_API_KEY` 环境变量 + spring boot 起 navi(8083)/system(8082),curl `SendMessage` 验证 round-trip。这是**唯一的真实功能 gap**,但需要 LLM key + spring,非纯代码任务。
2. **per-agent auth/TLS 未透传**:`JniA2aClient` 只接 endpoint,demo 不触发(remote 全 localhost http)。若以后接远端 https agent 需补。
3. **`RustA2aExecutor` + 真 agent + axum 未串测**:造真 agent 要 LLM,无 mock 基建。
4. **agent card discovery / task store / push notification 仍 java**(SDK transport 桓,用户保留)——不是 gap,是边界。
5. (可选,大工程)Phase 3:把 NaviAgent 成功形态扩散到其余 7 个 agent(SystemAgent 有 `configureMatchers` bridge 需处理)。
6. (可选)路 A 彻底 rust 主干:java 注册表演退为纯桥接,所有注册/实例走 rust。

---

## 6. 关键文件索引(本轮改动)

| 文件 | 作用 |
|---|---|
| `crates/openjiuwen-core/src/extension/a2a/transformer.rs` | 本轮主战场;`merge_raw_events`/`from_a2a_response`/`build_send_message_request_map`/`from_a2a_message`/`append_json_rpc_path`/`extract_text_from_parts_pub` + ~30 helper + `resolve_card_url` 兼容扩展 |
| `crates/openjiuwen-core/src/extension/a2a/task_store.rs` | **新**;`RedisA2aTaskStore` Rust 实现 + `RedisBackend`/`InMemoryBackend`/`from_redis_url` |
| `crates/openjiuwen-core/src/extension/a2a/discovery.rs` | **新**;`fetch_well_known_agent_card`(reqwest) |
| `crates/openjiuwen-jni/src/jni_a2a.rs` | 本轮新增 7+ native:`a2a_native_merge_events`/`a2a_native_from_a2a_response`/`a2a_native_resolve_service_base_url`/`a2a_native_normalize_json_rpc_url`/`a2a_native_from_agent_card`/`a2a_native_build_send_message_request`/`a2a_native_from_a2a_message`/`a2a_native_extract_text_from_parts`/`a2a_native_append_json_rpc_path`,全注册在 `register_a2a_methods` |
| `crates/openjiuwen-jni/java/com/openjiuwen/jni/JniA2aClient.java` | 7+ wrapper:`mergeEvents`/`fromA2aResponse`/`resolveServiceBaseUrl`/`normalizeJsonRpcUrl`/`fromAgentCard`/`buildSendMessageRequest`/`fromA2aMessage`/`extractTextFromParts`/`hasTextParts`/`appendJsonRpcPath`(serialize→native→deserialize Map,失败返空 map) |
| `crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/common/A2ATransformer.java` | 重写为薄壳(310→~70 行),所有 public 方法委托 `JniA2aClient` |
| `crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/client/A2aEventResultMerger.java` | 重写(508→33 行),`merge` 委托 `JniA2aClient.mergeEvents` |
| `crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/client/A2aClientSpecMapper.java` | 重写(205→67 行),`hasResolvableUrl`/`resolveServiceBaseUrl`/`normalizeJsonRpcUrl`/`fromAgentCard` 委托 Rust;`toAgentCard`/`toMessage`(返 SDK 类型)删 |
| `crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/common/A2aUrlUtils.java` | 两方法委托 `JniA2aClient` |
| `crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/server/RedisA2aTaskStore.java` | 薄壳,委托 Rust task store |
| `crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/client/discovery/card/WellKnownAgentCardResolver.java` | 薄壳,Rust fetch 后 Java 重组 `AgentCard` |
| `crates/openjiuwen-jni/java/com/openjiuwen/core/runner/Runner.java` | **未改**;已确认是 Rust 薄壳(`runAgent`→`JniRunner.nativeRunAgent`→rust `runner.rs`)。这是 1.4 判定的事实依据 |
| `crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/server/RunnerA2aAgentHandler.java` | **未改**;见 1.4,无需改 |

---

## 7. 安全 / 规则提醒(必须遵守)

- **DeepSeek API key 是真 key**(值见原机环境变量),绝不硬编码进源码;只从 `DEEPSEEK_API_KEY` 环境变量读。绝不放进任何要 commit 的文件——包括交接文档。
- **只改 agent-core-rust**,绝不改 `Jiuwen-BBP/`(含 `openjiuwen_demo`)——一行都不行。`crates/openjiuwen-jni/java/...` 下的 java **在 agent-core-rust 仓库内,可改**;`Jiuwen-BBP/openjiuwen_demo` **不可碰**。
- **commit message footer 必须是** `Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>`。
- **勿跑 `cargo fix --lib`**:会误删 `#[cfg(test)]` 模块的 test-only import,破 gate 2(详见 `HANDOFF-2c-beta-tool-bridge.md` 第 8 节)。
- **改 rust 必须重 `cargo build -p openjiuwen-jni`** 重建 .so,否则 java 跑旧 .so 报 `UnsatisfiedLinkError`。.so 路径 `target/debug/libjiuwenrust_jni.so`。
- **runtime classpath**:demo pom 里 agent-core-rust 排在 `openjiuwen-a2a-spring-boot-starter` **前面**,Maven first-dependency-wins → agent-core-rust 的 a2a 薄壳类**才是运行时加载的**,BBP 自己的同名副本**不加载**;但 BBP 独有类(如删 agent-core-rust 副本后的 `ServerMessageConvertUtil`)在 BBP 里仍加载。
- **lazy method resolution**:BBP 类引用 agent-core-rust 已删的方法,只在**运行时实际调用**时才 `NoSuchMethodError`,死路径永不触发。
