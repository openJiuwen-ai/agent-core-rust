# 交接文档:core-rust-sink 2c-β 阶段 → 下一台电脑继续

**日期**:2026-08-01
**远端**:`git@atomgit.com:hupii/agent-core-rust.git`(branch `main`,已推送到 87dda47)
**工作目录**:`/home/liwei/code/agent-core-rust`
**BBP 仓库(只读,不改)**:`/home/liwei/Jiuwen-BBP`(含 `openjiuwen_demo` 8 个 demo agent)
**接手环境**:cursor on another machine

---

## 0. 一句话现状

duplex `ReActControllerAgent` 已是 JNI 薄壳,委托 rust-native agent。demo 的 **rail fire + model call + tool_call + tool rails fire + tool result 回喂最终答案 + java Tool 实例真执行** 端到端全链路打通,**invoke + stream 两路径均真机验证通过** —— **2c-β 阶段(tool 闭环)收官**(β-1 rail / β-2 configure / β-4 schema / β-5 消息格式 / β-6 dispatch / β-7 stream 验证,共 7 个 commit)。

## 1. 硬约束(用户钦定,全程不变)

1. **只改 `agent-core-rust`**,不改 `Jiuwen-BBP`(含 `openjiuwen_demo`)一行。`agent-core-rust/crates/openjiuwen-jni/java/` 下的 java 源码**可改**(它在 agent-core-rust 仓库内,是下沉版的 java 接口层)。
2. **demo 8 agent 源码零修改**,直接基于 agent-core-rust 运行。
3. **每个 chunk 过 4-gate**:
   - `cargo check -p openjiuwen-core -p openjiuwen-jni` 0 error
   - `cargo test -p openjiuwen-core -p openjiuwen-jni` 0 fail(core 现 2302,jni rust 28)
   - `cd crates/openjiuwen-jni && mvn clean install` BUILD SUCCESS
   - `cd /path/to/Jiuwen-BBP && mvn clean install -DskipTests` BUILD SUCCESS
4. **commit on main**,带 `Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>`。
5. **回复中文**。
6. **下沉规则:只下 java 现有能力,勿凭空造能力**(教训:spawn overreach 4ceab50 曾被 revert)。
7. **双轨不是目标**:java 应是纯接口/薄壳,所有运行实例走 rust。

## 2. 环境准备(新机器)

```bash
git clone git@atomgit.com:hupii/agent-core-rust.git
cd agent-core-rust
# Jiuwen-BBP 放哪都行,记录其绝对路径(下面用 $BBP 指代)
#   git clone <Jiuwen-BBP 远端> ~/code/Jiuwen-BBP  # demo 在这里

# 4-gate 速跑(记住这套,每个 chunk 都跑):
cargo check -p openjiuwen-core -p openjiuwen-jni                    # gate 1
cargo test  -p openjiuwen-core -p openjiuwen-jni 2>&1 | grep "test result"  # gate 2
cargo build -p openjiuwen-jni                                        # 重建 .so(每次改 rust 都要)
cd crates/openjiuwen-jni && mvn clean install                       # gate 3
cd $BBP && mvn clean install -DskipTests                             # gate 4
```

**spike 验证**(real DeepSeek,key 走环境变量,**绝不硬编码进源码或任何被 commit 的文件**):
```bash
cd crates/openjiuwen-jni
DEEPSEEK_API_KEY="<向用户私下索取的真实 key>" \
  mvn test -Dtest=NaviAgentRustSpikeTest \
    -Dsurefire.excludedGroups= -Dsurefire.groups=spike
```
key 来源:向用户私下索取(不要写进文档/源码/commit message)。源码里是 `System.getenv("DEEPSEEK_API_KEY")` + `Assumptions.assumeTrue` 缺失即跳过。**曾因硬编码 key 进文档/源码被 Bash 分类器无条件拦截,不要再犯。**

`.so` 产物:`target/debug/libjiuwenrust_jni.so`,由 `mvn` 经 `java.library.path` 加载。改了 rust 必须重 `cargo build -p openjiuwen-jni` 再 `mvn install`。

## 3. 已完成(按时间序)

| commit | 内容 |
|---|---|
| 7298070 | Phase 2a:java duplex `ReActControllerAgent` 转 JNI 薄壳(`JniReActControllerAgent` native 委托) |
| 296f7f2 | Phase 2b:rail/callback bridge + `ctx.agent` passthrough(rust ReActLoop 能回调 java rail) |
| 0faa317 | Phase 2d spike:`NaviAgentRustSpikeTest` 定位真实 blocker |
| d453164 | 2c-α:java `ReActAgentConfig` 加 `@JsonInclude(NON_NULL)` → rust serde 不再因 null 字段炸 |
| 91098f6 | spike results:2c-α done(model call 通),2c-β 重定为 Arc 所有权 |
| 0edb4bb | **2c-β-1**:`shared_rails` Mutex 收件箱 + `register_rail_shared(&self)` + `execute` 入口 `ctx.set_event` → rails 真 fire(beforeInvoke ✓) |
| f96b922 | docs:2c-β-1 完成 |
| e561e90 | **2c-β-2**:`config` 字段 `Arc<RwLock<…>>` + `configure_shared(&self)` + jni get 不 take → configure 通 |
| 56982bb | docs:2c-β-3 tools fold 跳过(无 caller)+ tool bridge gap 暴露 |
| eebb0d6 | **2c-β-4**:tool schema bridge —— `shared_tool_cards` + `add_tool_shared` + java `BridgingDuplexAbilityManager` 双写下沉 → model tool_call + tool rails fire |
| 87dda47 | docs:2c-β-4 完成 |
| 5e08808 | **2c-β-5**(cursor 接手):tool-result message shaping —— `assistant_persist_base` 保留 tool_calls,6 个持久化点全换 → 第二轮 model call 不再 400,tool 结果回喂最终答案 |
| a3e961e | docs:2c-β-5 完成 + cursor 环境三坑 |
| dc8e08b | **2c-β-6**(cursor 接手):tool dispatch bridge —— `JniRunner.nativeAddCallbackTool` 下沉 java Tool 实例到 rust `Runner::global()`(id+name 双键带 tag)→ echo 真执行,**2c-β 收官** |
| 676a244 | **2c-β-7**(cursor 接手):stream 路径真机验证 —— spike step7 跑 `agent.stream`(duplex_native_stream collect-all),normal chunks=3 / tool-call chunks=9 且 echo 在流式路径真执行;零生产代码变更 |

## 4. 核心架构(接手必读)

### 4.1 双轨现状(路 C 阶段,java 仍是 schema 主干)

- **java 侧**(`crates/openjiuwen-jni/java/com/openjiuwen/core/`):下沉版 java 类(`ReActControllerAgent` 薄壳、`DuplexAbilityManager`、`AbilityManager`、`ReActAgent` 等),demo 依赖这些。它们**有完整 java 实现**(java 注册表、java listToolInfo、java dispatch),不是纯 native stub。
- **rust 侧**(`crates/openjiuwen-core/`):rust-native agent(`ReActControllerAgent`、`DuplexAbilityManager`、`ReactLoop`、`Runner` 等)。jni 构造 rust agent 为主干,但部分子系统的注册表仍 java/rust 双轨。

### 4.2 `Arc::get_mut` 阻抗 + 路 W-narrow(已固化模式,后续 chunk 照搬)

`ReActControllerAgent::new` 返回 `Arc<Self>`,`init()` 往 `ReActTaskExecutor` + `RoutingEventHandler` stash 了 **Weak 回引**(cycle break)。这导致:
- `Arc::get_mut` **永久返回 None**(只要任何 Weak 指向 Arc,无论 strong_count 多少)。
- trait 的 `&mut self` 方法(`register_rail`/`configure`/`add`)在 jni 拿到 `Arc` 后无法 get_mut。

**解法(路 W-narrow,已用 3 次)**:给目标字段加**内部可变性**(Mutex/RwLock 收件箱)+ inherent `*_shared(&self)` 方法 + jni `get`(不 take)调 `*_shared`。三处先例:
- `register_rail_shared`(2c-β-1):`shared_rails: Mutex<Vec<Arc<dyn AgentRail>>>`
- `configure_shared`(2c-β-2):`config: Arc<RwLock<DuplexControllerConfig>>`
- `add_tool_shared`(2c-β-4):`shared_tool_cards: Mutex<HashMap<String, ToolCard>>`

**后续任何 `&mut self` 桥接都先走这个模式。**

### 4.3 `ctx.event` 必须在 `execute` 入口 stamp(2c-β-1 修复,duplex 专属)

duplex ReactLoop 直接调 `agent.fire_callback_event(event, ctx)`(不经过 `AgentCallbackContext::fire`),所以 `ctx.event` 不会被设。`JniCallbackRail.dispatch` 的守卫 `ctx.event != Some(self.event)` 会误判 no-op。`AgentCallbackManager::execute` 入口已加 `ctx.set_event(event)`(对 singleagent `fire` 路径幂等)。**别删。**

### 4.4 tool 子系统现状(下一个 chunk 的主战场)

- **tool schema(已通,2c-β-4)**:demo `agent.getAbilityManager().add(toolCard)` → java `BridgingDuplexAbilityManager.add` 双写 → rust `shared_tool_cards` → `list_tool_info` 合并 → model 看到工具 → tool_call。`beforeToolCall`/`afterToolCall` rails fire。
- **tool 实例(未桥接,gap)**:`DuplexAbilityManager::dispatch_with_kwargs`(rust)查 `self.base.get_ability(name)` → 若 Some(Tool card)→ `invoke_registered_tool` → `get_tool_from_resource_mgr(tool_id, tag)` → **rust `Runner::global()` ResourceMgr(空!)**。demo 的 Tool 实例在 **java `Runner.resourceMgr()`**。tool_call 触发了 rails fire,但 rust dispatch 找不到实例 → `error_entry("Tool instance not found in resource_mgr")`。
- **tool-result 消息(未桥接,gap)**:spike step5 报 LLM 400 `"Messages with role 'tool' must be a response to a preceding message with 'tool_calls'"`。tool result 消息序列格式有 gap(tool result 没紧跟 tool_calls,或 ReactLoop 第二轮 model call 的消息构造漏了 assistant tool_calls)。

## 5. 待办(下一步,按建议顺序)

### ~~2c-β-5~~ 已完成 (commit 5e08808, cursor 接手)

根因:rust 持久化 assistant 用 content-only 投影丢 `tool_calls`(java 直传带 toolCalls 的 `assistantToPersist`)。修法:`assistant_persist_base` 保留 tool_calls,6 个持久化点全换。spike step5 不再 400,模型消费 tool 结果产出真实最终答案(诊断实证 640 字符)。**cursor 环境 gate 跑法见 spike-results 2c-β-5 节(CARGO_TARGET_DIR 劫持 + 沙箱代理/DNS 假失败,必须 `env -u CARGO_TARGET_DIR -u http_proxy ...` 沙箱外跑)。**

### ~~2c-β-6~~ 已完成 (commit dc8e08b, cursor 接手)

方向 A 落地(按交接里的"另想办法"路线):新增 `JniRunner.nativeAddCallbackTool`(静态,进程全局,无需 agent 句柄)→ rust `Runner::global()` 注册 `JniCallbackTool`,**id+name 双键带 tag**(tag=agent card id,对齐 dispatch 的 `get_tool_with_tag(name,[agentTag],All)` 查询);java `ResourceMgr.addTool(tool, tag)` 末尾自动下沉(吞错告警,不破 java 注册)。spike 实证 java echo LocalFunction 真执行(`inputs={text=hello}`)。CI 安全回归 `ToolDispatchBridgeTest`(2 个)+ rust 2 单测。**2c-β 阶段收官。**

### ~~stream 路径真机~~ 已完成 (commit 676a244, cursor 接手)

spike step7:`agent.stream` → rust `duplex_native_stream` collect-all,两查询 chunks 正常,echo 工具流式路径真执行。零生产代码变更。

### ~~NaviAgent demo 端到端~~ 已完成 (2026-08-02, cursor)

三服务跑通,β-8(MCP 工具可见性桥)/β-9(invoke 空回复:保留 llm_output 帧类型 + 聚合回填)/β-10(跨轮上下文:react_loop 从不 `update_context` 回写 engine,4 个保存点全修)三个 gap 全修,**navi A2A 多轮实证**:turn1 搜咖啡店 → 选点提示,turn2 `第一个` → 导航 Manner Coffee。case1 curl 挂起整夜查明为 curl 继承 Cursor 代理 env(非服务问题,`--noproxy '*'` + 剥 env 解决)。细节见 spike-results β-8/9/10 节。

### 下一步候选(2c-β 之外)

- **SystemAgent e2e 收尾**:LLM 出的 XML `<tool_call><function=navi-agent>` 被当纯文本直返 —— 即下面 Phase 3 的 configureMatchers bridge + XML tool_call 解析缺口,冒烟已实测暴露。gated-tool/SA resume 真机。
- **冷启动上下文恢复**(β-10 边界):duplex `prepare_model_context` 只走 in-memory,进程重启后不 recover checkpoint;需加 `recover_context_for_agent_session`(类比既有 save 重载)。

### A2A extension 包下沉(已核查,2026-08-02,无新 commit)

用户要"参考 `Jiuwen-BBP/openjiuwen_extension/.../a2a` 把 a2a rust 化"。核查结论:**下沉早前已完成大半,本次纯验证,未发现需新写 rust 的真实 gap**。
- client 传输已薄壳(`A2ARemoteClient` 439 行委托 `JniA2aClient`→rust `LfA2aClient`,`client/http/*` 3 文件已删)。rust `extension/a2a/{client,server,transformer}.rs` 2200 行全覆盖。
- server agent 执行已薄壳:demo server = spring controller → `OpenJiuwenA2aServer`(SDK transport,用户钦定保留)→ `RunnerA2aAgentHandler` → 薄壳 `Runner.runAgent` → `JniRunner.nativeRunAgent` → rust `Runner::global()`。
- 验证:`cargo test -p openjiuwen-core --lib extension::a2a` 30/0;`probe_a2a_roundtrip` example 端到端绿(echo round-trip);`a2a_server_executor.rs` 映射单测全绿。
- 用户边界:下沉 extension 包(不含 openjiuwen_src 顶层手搓 HttpClient 版,demo client 实际走那套);server transport 保留 spring+SDK;不改 demo;勿凭空造。
- 已知缺口(记 TODO,均勿凭空造):① demo server 整链路(spring+SDK+薄壳 Runner+真 agent)从未手动端到端跑过(需 spring boot + DeepSeek key);② per-agent auth/TLS 未透传(`JniA2aClient` 只接 endpoint,demo 不触发因 remote 全 localhost http);③ `RustA2aExecutor`+真 agent+axum 未串测(造真 agent 要 LLM,无 mock 基建);④ agent card discovery / task store / push notification 仍 java(SDK transport 段,用户保留)。
- 详见 `.plan-phase2d-spike-results.md` 末尾"A2A extension 包下沉现状核查"段。关键文件:`extension/a2a/{mod,client,server,transformer}.rs` + `jni/src/{jni_a2a,jni_a2a_remote_client,a2a_server_executor}.rs` + `jni/java/.../extensions/a2a/`(薄壳)+ `jni/src/jni_runner.rs`(`runner_native_run_agent`)。

### 后续:
- `register_rail_shared` 的 `rail.tools()` fold(仍无 caller,2c-β-3 已跳过;只有 demo 出现带 tools 的 rail 才需做)。
- **Phase 3**:把 NaviAgent 成功形态扩散到其余 7 个 agent(SystemAgent/MediaAgent 等)。SystemAgent 有 `configureMatchers` bridge 需处理(它自定义 formatter,2c-α 的 rust-default 策略对象对它不够)。
- **路 A 彻底 rust 主干**(可选,大工程):java 注册表演退为纯桥接,所有注册/实例走 rust。

## 6. 关键文件索引(接手先看这几个)

| 文件 | 作用 |
|---|---|
| `crates/openjiuwen-core/src/duplexagent/react/react_controller_agent.rs` | rust duplex agent 主体;`register_rail_shared`/`configure_shared`/`add_tool_shared` inherent impl 在此(行 ~440 起的 `impl ReActControllerAgent` 块) |
| `crates/openjiuwen-core/src/duplexagent/duplex_ability_manager.rs` | rust ability manager;`shared_tool_cards` + `add_tool_shared` + `list_tool_info` 合并(行 ~150/651);`dispatch_with_kwargs`(行 ~326)+ `get_tool_from_resource_mgr`(行 ~712)是 2c-β-6 主战场 |
| `crates/openjiuwen-core/src/duplexagent/react/react_loop.rs` | ReactLoop;`execute_loop`(行 ~2488)+ `invoke_model_body`(行 ~1975)+ `fire_before_invoke`(行 784)是 2c-β-5 消息序列调查点 |
| `crates/openjiuwen-core/src/single_agent/agent_callback_manager.rs` | `shared_rails` + `execute`(入口 `ctx.set_event` 别删) |
| `crates/openjiuwen-jni/src/duplex_react_agent.rs` | jni duplex 绑定;`duplex_native_*` 系列(create/invoke/stream/configure/get_config/add_tool/register_callback/destroy);`register_duplex_react_agent_methods` 注册 native 方法表 |
| `crates/openjiuwen-jni/src/jni_callback_rail.rs` | JniCallbackRail(java Consumer → rust AgentRail);`dispatch` 守卫 `ctx.event != Some(self.event)` |
| `crates/openjiuwen-jni/src/jni_callback_tool.rs` | **JniCallbackTool(java JniToolCallback → rust Tool)**,singleagent 先例,2c-β-6 方向 A 复用 |
| `crates/openjiuwen-jni/src/react_agent.rs` | singleagent jni;`native_add_tool`(行 403)/`native_add_callback_tool`(行 435)是 duplex 照搬的先例 |
| `crates/openjiuwen-jni/java/com/openjiuwen/core/duplexagent/ReActControllerAgent.java` | java duplex 薄壳;`BridgingDuplexAbilityManager` 内部类(行 ~659)双写下沉;`registerRail`(行 270)双写 callback 下沉 |
| `crates/openjiuwen-jni/java/com/openjiuwen/jni/JniReActControllerAgent.java` | java native 方法声明;`addTool`/`registerCallback`/`configure`/`invoke`/`stream`/`getConfig`/`destroy`/`nativeCreate` |
| `crates/openjiuwen-jni/java-test/com/openjiuwen/jni/NaviAgentRustSpikeTest.java` | spike test;step1-6 端到端验证(构造/registerRail/add toolCard/invoke normal/invoke tool-call/查 rails fired) |
| `crates/openjiuwen-jni/pom.xml` | test 基建;`surefire.excludedGroups=spike` 默认排除 spike,跑 spike 要 `-Dsurefire.excludedGroups= -Dsurefire.groups=spike` |
| `openspec/changes/core-rust-sink/.plan-phase2d-spike-results.md` | **完整调研日志**(每个 chunk 的根因+修法+spike 结果),接手必读 |
| `openspec/changes/core-rust-sink/.plan-2c-beta-tool-schema-bridge.md` | 2c-β-4 的实现计划(含路 C 方案对比) |
| `openspec/changes/core-rust-sink/HANDOFF-2c-beta-tool-bridge.md` | 本文件 |

## 7. 4-gate 现状快照(2026-08-02 β-10 后,cursor 环境跑法见第 8 节末条)

- cargo check:0 error(core + jni)
- core tests:2311 passed / 0 failed(2305 基线 + β-9 的 5 个 + β-10 的 1 个)
- jni rust tests:30 passed / 0 failed
- jni java tests(默认,CI 安全):3 passed(ToolDispatchBridgeTest 含 β-8 McpServerConfig 用例)
- spike:BUILD SUCCESS(step1-7 全绿:invoke + stream 两路径均 answer,**java echo 两路径真执行 inputs={text=hello}**,stream normal chunks=3 / tool-call chunks=9)
- **demo 真机**:navi A2A 单轮(搜咖啡店→选点提示)+ 多轮(`第一个`→导航 Manner Coffee)通过
- jni `mvn clean install`:SUCCESS
- BBP `mvn clean install -DskipTests`:SUCCESS

## 8. 注意事项 / 坑

- **改 rust 必须重 `cargo build -p openjiuwen-jni`**(重建 .so),否则 java 跑的还是旧 .so,会出现 `UnsatisfiedLinkError` 或行为不符。.so 路径 `target/debug/libjiuwenrust_jni.so`。
- **surefire groups**:默认 `excludedGroups=spike`,spike 不跑。跑 spike 要两个参数都给(`-Dsurefire.excludedGroups= -Dsurefire.groups=spike`)。JUnit Platform 语义:groups ∩ ¬excludedGroups。
- **java `AbilityManager.addSingle` 是 private**,不能在子类 override。`BridgingDuplexAbilityManager` override 的是 public `add(Object)`,内部先 `super.add`(走 addSingle/List 分支),再下沉 ToolCard。别试图改 addSingle 可见性(会影响下沉版 java AbilityManager 的所有用户)。
- **`AddAbilityResult` 是 `AbilityManager` 的 nested record**,java 里要用 `AbilityManager.AddAbilityResult` 全限定(或单独 import),裸名编译不过。
- **初始化顺序**:`duplexAbilityManager` 字段初始化早于 `jniAgent` 赋值(都在构造体里),所以 `BridgingDuplexAbilityManager` 用 `setJniAgentSink` 在构造末尾注入 sink;sink 为 null 时 add 只加 java 不下沉(防御性)。
- **DeepSeek key 走环境变量**,绝不硬编码。曾因硬编码被 Bash 分类器无条件拦截。
- **改 `agent-core-rust/crates/openjiuwen-jni/java/` 下的 java 是允许的**(在仓库内);改 `Jiuwen-BBP/` 下的任何东西**禁止**。
- **cursor 环境三坑**(2c-β-5 实证):① `CARGO_TARGET_DIR` 被劫持到 /tmp 沙箱缓存,`cargo build` 的 .so 不落 `target/debug/` → mvn 加载旧 .so 报 UnsatisfiedLinkError,必须 `env -u CARGO_TARGET_DIR`;② 沙箱注入代理 env + DNS 限制致 4 个环境敏感测试假失败(url_utils/restful_api),沙箱外剥离全部代理变量后 2302/0;③ BBP 在本机 `/home/liwei/code/Jiuwen-BBP`。
- **勿跑 `cargo fix --lib` 清 unused import**(2026-08-02 实证):本 repo 有 62 条 unused import/dead_code warning,`cargo fix --lib` 一键降到 8 条看似成功,但它**误删了 27 处 `#[cfg(test)]` 模块的 import**(典型 `serde_json::json`、还有 `Arc`/`Value`/`StatusCode`/`build_error`/`SessionState`/`AgentSessionApi`/`ControllerConfig`/`BTreeMap` 等),cascade 出 **86 个测试编译错,gate 2 直接破**。根因:`cargo check` 的 lib 构建对 `#[cfg(test)]` 代码不可见,把 test-only import 判为 unused,`cargo fix` 据此删除,但 `cargo test` 编译 test 代码时就缺了。**正确清法**(若真要清):不用 `cargo fix`,逐文件手工——对每个被报 unused 的 import,grep 同文件 `#[cfg(test)]` 区有无使用,有则 `#[cfg(test)]` gate(不删)、无则删,每改一个文件跑 `cargo test --no-run -p openjiuwen-core -p openjiuwen-jni` 验证 0 新错。结论:这批 warning 对功能零影响,4-gate 全绿即可,不值得为纯卫生冒险破 gate。已回滚保留。
- **demo 运维两坑**(β-8/10 实证):① curl 必须剥代理 env + `--noproxy '*'`,否则沙箱外运行时继承 Cursor 代理 env 连不可达代理**挂起无超时假象**;② .so 变更后多服务**串行**重启 —— 并发解包同名新 .so 到 `~/.hupii_agent/native/<hash>/` 会映射到写了一半的文件,JVM `SIGBUS in ld-linux`(exit 134)。
- **openjiuwen A2A 请求格式**:方法名 PascalCase `SendMessage`;role 枚举 `ROLE_USER`;part 是 protobuf oneof `{"text": ...}`(无 `kind`);`messageId` 必填;多轮带 turn1 响应里的 `contextId`。端点 `http://localhost:8083/a2a/jsonrpc`(navi)/ 8082(system)。
