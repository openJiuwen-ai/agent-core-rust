# HANDOFF — core-rust-sink duplexagent 薄壳化 (thin-shell delegation)

> 换机交接文档。本机本地曾领先远端 45 个 commit,全部已随本文档推送到 `origin/main`。
> 接手者:读本文档 + `openspec/changes/core-rust-sink/.plan-duplexagent-thinshell.md`,从「剩余任务」Phase 2c 开始。

---

## 0. 如何接手 (新机器)

```bash
git clone git@atomgit.com:hupii/agent-core-rust.git
cd agent-core-rust
git log --oneline -3   # 顶部应为 296f7f2 (Phase 2b)
```

| 项 | 值 |
|---|---|
| 远端仓库 | `git@atomgit.com:hupii/agent-core-rust.git` (origin/main) |
| 最新 commit | `296f7f2 feat(duplexagent): rail/callback bridge + ctx.agent passthrough for rust ReActLoop (core-rust-sink Phase 2b)` |
| 关联 BBP 仓库(只读,禁止改) | `~/code/Jiuwen-BBP`(含 openjiuwen_demo,8 个 demo agent) |
| 详细计划 | `openspec/changes/core-rust-sink/.plan-duplexagent-thinshell.md` |
| 当前阶段计划 | `openspec/changes/core-rust-sink/.plan-phase2b-rail-bridge.md`(已完成) |
| 详细进度记忆(从原机 memory 拷贝,历史参考) | `docs/handoff/duplexagent-rust-sink-memory.md` |
| 下沉规则记忆 | `docs/handoff/feedback-sink-only-existing-java-capabilities.md` |
| 记忆索引(原机全量) | `docs/handoff/MEMORY-index.md` |

> 注:原机 Claude 的 auto-memory 在 `~/.claude/.../memory/`,**不会随 clone 转移**。关键内容已拷到 `docs/handoff/`。新机器上 Claude 会从空 memory 开始,以本文档为准。

---

## 1. 任务总览

把 `com.openjiuwen.core`(duplexagent)下沉到 rust-native。rust 侧 **Phase 0-8(102 文件)已全部下沉但是死代码**(仅 test 可达);生产活路径跑的是 rust jar 里的**纯 java** `ReActControllerAgent`。

**最终目标(thin-shell)**:把 java `ReActControllerAgent` 改成 JNI 薄壳,委托给 rust `ReActControllerAgent`;让 openjiuwen_demo 的 8 个 agent **不修改一行 demo 代码**直接跑在 rust-native 上。

活路径(薄壳化后):`demo java agent(shell) → rust ReActControllerAgent → rust ReactLoop → rust DuplexController → rust DuplexAbilityManager → AsyncMcpTool → McpTaskClient → mcp.task`。rails 经 JniCallbackRail 回调 java。

---

## 2. 硬约束 (用户钦定,不可违背)

1. **只改 agent-core-rust**,不改 Jiuwen-BBP(含 openjiuwen_demo)一行。(cockpit_eval 目录用户已自删 + 根 pom 清理已授权,属清理非改 demo)
2. demo 8 agent 源码零修改,直接基于 agent-core-rust 运行。
3. 每个 chunk 过 **4-gate**(见第 7 节)。
4. commit on main,带 `Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>`。
5. 回复中文。
6. **下沉规则**:只下 java 现有能力;前向基础设施(零消费者 + java 无对应能力)等有调用方再下沉,勿凭空造能力(教训源:spawn 越权 4ceab50 已回退)。

---

## 3. 当前进度

### 已完成 — rust 侧(死代码,但功能完整)
- **Phase 0-8**:duplexagent 全栈 102 文件下沉到 `crates/openjiuwen-core/src/duplexagent/`。含 ReactLoop(1991 行)、DuplexController、DuplexAbilityManager、scheduler 三件、mcp.task 直连链等。core ~2293 tests pass。
- **END GOAL(1882dc3)**:删反射桥,`JniMcpClient` 直接 impl `McpTaskClientCapabilities`。mcp.task 直连链 rust 侧就位(死代码)。

### 已完成 — thin-shell 前置
- **Phase 1a/1b(B5b,commits f87cf89 + b1271fe)**:补全 duplex rail 子系统。`ReActControllerAgent` 持 `AgentCallbackManager`,`register_rail` 存储,全 8 event fire。
- **Phase 2a additive(fa1ee3a,4-gate 全过)**:JNI bridge for rust ReActControllerAgent。**纯 additive,零 live-path 改动**。
  - `crates/openjiuwen-jni/src/duplex_react_agent.rs`:native_create/invoke/stream/configure/get_config/destroy。
  - `crates/openjiuwen-jni/src/registry.rs`:`DUPLEX_REACT_AGENT_REGISTRY` 存 `Arc<ReActControllerAgent>`(直接 Arc,无内部 Mutex;`&self` 热路径稳健;configure 经 take→`Arc::get_mut`→re-insert)。
  - `crates/openjiuwen-core/src/duplexagent/react/react_controller_agent.rs`:`invoke_controller`/`stream_via_controller` 设 `pub`(`&self` 方法,克隆 controller 不改 self)。
  - `crates/openjiuwen-jni/java/com/openjiuwen/jni/JniReActControllerAgent.java`:薄 bridge 类。

### 已完成 — Phase 2a live 转换 (7298070, 4-gate 全过)
- `crates/openjiuwen-jni/java/com/openjiuwen/core/duplexagent/ReActControllerAgent.java` **已改薄壳**:
  构造建 rust `JniReActControllerAgent` 句柄(SNAKE_CASE 序列化 `ReactRuntimeConfig` 匹配 rust serde snake_case 键);
  invoke/stream/configure 委托 native(失败回退 java 原路径,demo 构造稳健);getConfig 返 java 快照(demo `instanceof DuplexControllerConfig` mutate 不破);
  configure 双轨(java apply 本地快照 + native sync 到 rust)。保留类名+继承+构造器签名;getController/getDuplexController/getContextEngine/getReactLoop/registerRail/getAbilityManager/configureMatchers **暂留 java**(2b/2c/3b 切)。
- `duplex_react_agent.rs` 加 3 个 `#[cfg(test)]`(无 JVM 纯 rust):registry 注册/取回往返(`ptr_eq`)+ missing-agent 查找返 None + configure take/re-insert 契约(覆盖薄壳 rust 侧 live 契约,零网络)。
- 4-gate 全过:core 2302 + jni 3 tests 0 fail;jni `mvn install` + BBP `mvn install` BUILD SUCCESS(demo 零修改基于含薄壳的 rust jar 编译过)。
- **记忆**:jni registry 场景 `Arc::strong_count != 1`(core 层 ==1 断言不适用);configure 走 take→`Arc::get_mut`→re-insert,要求无额外强 Arc clone。详见 memory `duplex-jni-registry-arc-ownership`。

### 已完成 — Phase 2b rail 桥接 + ctx.agent passthrough (296f7f2, 4-gate 全过)
- **rail 回调桥**:demo 注册的 rails 经 `JniCallbackRail` 注册到 rust `ReActControllerAgent`,rust ReactLoop fire 时回调 java。
- **隔离 dispatch(用户钦定)**:`JniCallbackRail` 加 `dispatch_class` + `agent_ref` 字段路由 —— duplex 走 `JniReActControllerAgent.dispatchCallback`(4 参,设 ctx.agent)/ singleagent 走 `JniReActAgent.dispatchCallback`(3 参,**签名/逻辑零改动,完全隔离**)。singleagent `react_agent.rs::native_register_callback` 补两参 `(SINGLEAGENT_DISPATCH_CLASS, None)`,行为不变。
- **ctx.agent 复用 java ReActControllerAgent(关键简化)**:不新建 JniDuplexHostAgent/JniDuplexControllerApi 薄壳 —— java 2a 薄壳 `ReActControllerAgent` 本身已 `implements DuplexHostAgent`(getConfig 返真实 java `DuplexControllerConfig`,getDuplexController 等全已实现)。注册 rail 时把 `this`(那个 java 实例)作 extra 参传给 native `registerCallback`,rust 存 GlobalRef,dispatch 时作第 4 参传回,java `.agent(agent)` 设 ctx.agent → delegation rails(`InFlightLocalToolInterruptRail` 的 `ctx.getAgent() instanceof DuplexHostAgent` → `getDuplexController().getConfig()`)直接通。
- **duplex register_rail 取 mut**:duplex registry 存 `Arc<ReActControllerAgent>` 无 Mutex,`register_rail(&mut self)` 复刻 configure 的 take→`Arc::get_mut`→re-insert(setup 时 strong==1 成立)。
- 4-gate 全过:core 2302 + jni 28 tests 0 fail(singleagent 隔离重跑确认无回归);jni `mvn install` + BBP `mvn install -DskipTests` BUILD SUCCESS。
- 计划细化见 `openspec/changes/core-rust-sink/.plan-phase2b-rail-bridge.md`。

### 未做 — 2c/2d (下一步)
- **2c AbilityManager 薄壳**:java `DuplexAbilityManager` 改薄壳(add/registerAll/setters 委托 rust);`getAbilityManager()` 返该薄壳(保 `DuplexAbilityManager` 类型,SystemAgentBootstrap 强转不破)。
- **2d NaviAgent 端到端 spike**:跑 NaviAgent 全链(SSE 流式 + 工具调用 + rails 回调 java)。**2a/2b 末未验 invoke 真触发 ReactLoop + 序列化往返**(离线需注入 mock model,而 `ReActControllerAgent::new` 无 `with_model` 注入入口,超 2a 范围)→ 2d spike 必测,届时补 `streamCb` 增量 SSE + 验 SNAKE_CASE 序列化对 `ModelRequestConfig`(temperature/topP/maxTokens/enable_thinking)是否真被 rust serde 吃下 + 验 ctx.agent passthrough 在真 ReactLoop fire 下 delegation rails getConfig 路径。

---

## 4. 最新决策:全走 rust (用户钦定,2026-08-01)

用户明确要求「能全走 rust」,**不要 hybrid/incoherent 中间态**(即不要「invoke 先走 rust、tools/rails 留 java」的半成品)。

**全走 rust 形态**:
- rust 编排全部:invoke / model call / tool dispatch / DuplexController / ReactLoop / DuplexAbilityManager 全 rust。
- java `ReActControllerAgent` 变**纯薄壳委托**(构造调 `native_create`;invoke/stream/configure/getConfig/getAbilityManager/getDuplexController 全转发 rust)。
- demo 的 rails 从 rust 触发(经 `JniCallbackRail` 回调 java rail 逻辑,同 singleagent 已跑通模式)。
- MCP 工具走 rust mcp.task 直连链(`AsyncMcpTool → JniMcpClient → mcp.task`)。
- `getAbilityManager()` 返薄壳转发 rust `DuplexAbilityManager`;`getConfig()/configure()` 同步 rust config;rails 调 `getDuplexController()` 返 rust controller(`DuplexControllerApi` 桥)。

**一个 nuance(非阻塞)**:demo 的 custom rails(`DemoMcpSessionMetaRail`/`StopReactAfterToolRail` 等)是 java 代码、无 rust 等价,只能作为 **java 回调**从 rust 触发(编排全 rust,rails 是 java 回调 — 这才是「全走 rust」的实质)。core rails(`BackgroundHistoryRail` 等)demo 注册 java 版,rust agent 不另加自己的,也从 rust 触发,无重复。

**路径**:先建桥(2a 薄壳骨架 + 2b rails 桥 + 2c ability manager 薄壳 + DuplexControllerApi/config 桥),NaviAgent spike 作为**第一个全走 rust 端到端验证**。跳过 incoherent hybrid 中间态。

---

## 5. 剩余任务 (按依赖排序)

### Phase 2 — JNI 薄壳 + 桥接(NaviAgent spike)

**2a. live 转换 ReActControllerAgent.java 为薄壳**(✅ 已完成 7298070):
- java `ReActControllerAgent.java` 改薄壳:构造调 `native_create` 存句柄;invoke/stream/configure/getConfig 改 native 委托;**保留类名 + 继承 + 构造器签名**(demo `extends` 不破)。
- ReactRuntimeConfig 序列化:rust `ReActAgentConfig` snake_case serde,java camelCase。**解法**:java 端 Jackson `SNAKE_CASE` 策略(无需 rust 改)。
- demo 阻抗:`getConfig()` demo 强转 `DuplexControllerConfig` mutate + `configure` 传 java 对象 → getConfig 须返 java + configure 双轨(java apply + native sync)。

**2b. Rail 桥接(复刻 singleagent)**(✅ 已完成 296f7f2):
- rust:`duplex_native_register_callback` for duplex(复刻 `crates/openjiuwen-jni/src/react_agent.rs:329-385`,改查 duplex agent registry,多一参 `Object agent`,take→get_mut→register_rail→re-insert)。
- java:`ReActControllerAgent.registerRail` override → `super.registerRail`(java 存)+ `rail.getCallbacks()` 反射 → 逐 `(event,Consumer)` `jniAgent.registerCallback(event.ordinal(), consumer, this, priority)`(传 `this` 作 ctx.agent)。
- **隔离 dispatch + 复用 java ReActControllerAgent**(plan 调研后简化):不新建 DuplexControllerApi 桥薄壳 —— java 2a 薄壳 ReActControllerAgent 本身已 implements DuplexHostAgent,作 ctx.agent 后 delegation rails 的 `getDuplexController().getConfig()` 直接走 java controller(2a 已 wire)。原 plan 的「DuplexControllerApi 桥」需求被此简化覆盖。

**2c. AbilityManager 薄壳 + 桥接**:
- java `DuplexAbilityManager` 改薄壳:add/registerAll/setters 委托 rust。`getAbilityManager()` 返该薄壳。
- 薄壳必须保留 `DuplexAbilityManager` 类型(demo 强转 `instanceof` 不破)。

**2d. NaviAgent 端到端 spike**:
- 跑 NaviAgent 全链:shell 构造 → 14 rails 注册 → invoke → ReactLoop → mcp.task 直连 → rails 回调 java。
- 验证 SSE 流式 + 工具调用链路(教训:只读 200 ≠ 可用,必测流式 + 工具)。

### Phase 3 — 铺开 + 补齐
- 3a. 铺开其余 7 agent(Media/Hmi/System/Mem/FutureAct/CarControl/Finance)。
- 3b. SystemAgent `configureMatchers` 桥接(`controller.addTaskExecutor(TASK_TYPE, factory)` → JniCallbackTool 模式)。
- 3c. B1-B4/B6 按需(a2a streaming / register_session / reopenStreamIfNeeded / force-finish 跨 java-rust 传播 / `AsyncMcpTool::card()` `unimplemented!()` 补实现;McpInputRespRail 非零消费者须桥接)。

---

## 6. 关键技术洞察 (省去重新调研)

1. **Arc 共享 agent 稳健性**:`ReActControllerAgent::new` 返 `Arc<Self>`,`init()` 传 `Weak<dyn DuplexHostAgent>` back-ref 给 ReActTaskExecutor/RoutingEventHandler(strong count=1)。trait `invoke(&mut self)` 函数体只调 `invoke_controller(&self,...)`(克隆 controller 不改 self),故 JNI 热路径调 `&self` 方法在**克隆的 Arc** 上 — 共享引用,无别名,稳健。后台 weak-upgrade 也产 `&`。只有 `configure` 真改;经 take→`Arc::get_mut`→configure→re-insert(设置时无并发后台任务)。**不能用 `try_unwrap`**(消耗 Arc,使 executor/handler 的 Weak back-ref 失效)。

2. **JniCallbackRail 模式(singleagent 764d557 已跑通)**:`struct { callback_ref: Arc<GlobalRef>, event, priority }`,每实例绑 1 event + 1 java `Consumer<AgentCallbackContext>`。java rail 覆盖 K hook = 注册 K 个 JniCallbackRail。`native_register_callback` 建 GlobalRef → `JniCallbackRail::new` → `agent.register_rail`。**直接复刻给 duplex**。

3. **mcp.task 直连链(END GOAL 1882dc3)**:`DuplexAbilityManager → AsyncMcpTool → JniMcpClient(直接 impl McpTaskClientCapabilities)→ mcp.task`。JniMcpClient port RustTaskMcpClient 5 方法调 `sendCustomRequest` 无反射。活路径(rust controller live 后)无反射无包装。

4. **Rust 强制转换**:`&dyn BaseAgent → &dyn AgentCallbackFirer` 不能 `as`(无超 trait 关系)。经具体 `AgentCallbackManager`:`b.agent_callback_manager() as &dyn AgentCallbackFirer`。

5. **序列化**:`JniControllerAgent`/`JniReActAgent` 在 BBP/demo **未用**(无验证的 configJson 格式)。rust `ReActAgentConfig` snake_case,java camelCase → java 端 Jackson `SNAKE_CASE` 解决,无需 rust 改。

6. **为何 Option A 现在可行(推翻旧 memory)**:旧 memory 结论「Option B 不可行,被 BBP 10 子类深度定制 createReactLoop 堵死」— **stale**。那 10 子类里只有 cockpit_eval 的 HostReActAgent/SaReActAgent 真正 override createReactLoop,**已删**。demo 8 agent 全 `extends ReActControllerAgent` 且都不 override createReactLoop(7 个只 `super()`,SystemAgent 只 override `getAbilityManager`+`configureMatchers`)。→ 基类 createReactLoop=`new ReactLoop(runtimeConfig)` 可直接委托 rust。

7. **demo 对 agent 的全部交互面**(grep 核实,定薄壳边界):`registerRail`(62)/`getAbilityManager`(16)/`getConfig`(3)/`configure`(3)。demo **从不直接调** getController/getReactLoop/getContextEngine/releaseSession。

---

## 7. 4-gate 验证 (每 chunk 必过)

```bash
# gate 1: cargo check 0 error
cargo check -p openjiuwen-core 2>&1 | grep -E '^error' | wc -l   # 须 0
# gate 2: core tests 0 fail
cargo test -p openjiuwen-core 2>&1 | tail -5
# gate 3: jni 编译
cd crates/openjiuwen-jni && mvn clean install -q && cd -          # BUILD SUCCESS
# gate 4: BBP 编译(demo 不改仍编译)
cd ~/code/Jiuwen-BBP && mvn clean install -DskipTests -q && cd -  # BUILD SUCCESS (cockpit_eval 已从根 pom 移除)
```
Phase 2d/3d 额外:NaviAgent/8 agent SSE 流式 + 工具调用端到端 live 验证。

---

## 8. 风险与回退
- **rails 状态分裂风险**:部分 core rails(`DuplexDelegationRails`)用 java 静态 store(`InFlightDelegationRegistry`)与 rust 版可能 split state。NaviAgent spike 单域、无跨域 delegation,重型 rails 不触发;跨域留 Phase 3 验证。
- **若 Phase 2 spike 撞墙**:回退到 Phase 1 成果(rust rail 子系统 functional,死代码可测),不影响 java 活路径。Phase 1 独立有价值。
- **no-BBP 硬约束**:全程不动 BBP;若发现必须改 demo 才能跑,**停下报告用户**(同 1B 走不通经验)。
- **B5b 边界**:duplex ReactLoop 2300 行复杂,补全 5 个缺失 event 边界需对齐 java ReactLoop(faithful port)。已补完(B5b done),spike 时复验。

---

## 9. 关键文件索引

| 文件 | 说明 |
|---|---|
| `openspec/changes/core-rust-sink/.plan-duplexagent-thinshell.md` | 详细任务分解计划 |
| `docs/handoff/duplexagent-rust-sink-memory.md` | 原机详细进度记忆(历史参考,粒度到每轮 commit) |
| `crates/openjiuwen-core/src/duplexagent/react/react_controller_agent.rs` | rust ReActControllerAgent(`invoke_controller`/`stream_via_controller` 已 pub) |
| `crates/openjiuwen-jni/src/duplex_react_agent.rs` | JNI bridge(additive,fa1ee3a) |
| `crates/openjiuwen-jni/src/registry.rs` | `DUPLEX_REACT_AGENT_REGISTRY`(Arc 直接存储) |
| `crates/openjiuwen-jni/java/com/openjiuwen/jni/JniReActControllerAgent.java` | java 薄 bridge 类 |
| `crates/openjiuwen-jni/java/com/openjiuwen/core/duplexagent/ReActControllerAgent.java` | **live 转换目标(未改,仍纯 java)** |
| `crates/openjiuwen-jni/src/react_agent.rs` + `jni_callback_rail.rs` | singleagent JniCallbackRail 先例(复刻源) |
| `openspec/changes/core-rust-sink/{proposal,design,tasks}.md` | openspec change 文档 |

---

## 10. 第一步

**Phase 2a live 已完成**(7298070,4-gate 全过)。接手者从 **Phase 2b Rail 桥接** 开始:
`native_register_callback` for duplex(复刻 singleagent `react_agent.rs:329-385`,改查 `DUPLEX_REACT_AGENT_REGISTRY`)+
java `registerRail(javaRail)` → `getCallbacks()` 反射 → 逐 `(event,Consumer)` `native_registerCallback` → JniCallbackRail → rust `register_rail`。
**新需求(plan 原未覆盖)**:rails 调 `getDuplexController()` 须返 rust controller → 需 **DuplexControllerApi 桥**(java 薄壳转发 rust controller 的 publish*/config)。
详见 `openspec/changes/core-rust-sink/.plan-phase2a-live-thinshell.md` 与第 5 节「未做 — 2b/2c/2d」。
