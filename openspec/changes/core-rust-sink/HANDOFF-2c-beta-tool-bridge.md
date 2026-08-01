# 交接文档:core-rust-sink 2c-β 阶段 → 下一台电脑继续

**日期**:2026-08-01
**远端**:`git@atomgit.com:hupii/agent-core-rust.git`(branch `main`,已推送到 87dda47)
**工作目录**:`/home/liwei/code/agent-core-rust`
**BBP 仓库(只读,不改)**:`/home/liwei/Jiuwen-BBP`(含 `openjiuwen_demo` 8 个 demo agent)
**接手环境**:cursor on another machine

---

## 0. 一句话现状

duplex `ReActControllerAgent` 已是 JNI 薄壳,委托 rust-native agent。demo 的 **rail fire + model call + tool_call + tool rails fire + tool result 回喂最终答案** 端到端打通(2c-β-5 已修 tool-result 消息格式 400)。只剩 **tool 实例 dispatch**(2c-β-6:rust 查 `Runner::global()` 空,demo Tool 在 java)一步。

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

### 2c-β-6:tool 实例 dispatch bridge(让 tool 真执行 demo 的 java Tool)

`get_tool_from_resource_mgr` 查 rust `Runner::global()`(空)。两个方向:
- **方向 A(照搬 singleagent `addCallbackTool` 先例)**:java 侧注册 tool 时,除 `Runner.resourceMgr().addTool` 外,也调 `jniAgent.addCallbackTool(callback, cardJson)` 把 Tool 实例下沉为 rust `JniCallbackTool`(`crates/openjiuwen-jni/src/jni_callback_tool.rs` 已存在!它把 java `JniToolCallback` 包成 rust `Tool`,invoke 回调 java)。duplex 需要加 `duplex_native_add_callback_tool`(类比 singleagent `native_add_callback_tool`)+ java `BridgingDuplexAbilityManager.add` 改为接收 Tool 实例(不止 ToolCard)。
  - 但 demo 调的是 `add(tool.getCard())`(传 ToolCard,不是 Tool 实例)—— BridgingDuplexAbilityManager 只拿到 ToolCard。要拿 Tool 实例,得改 demo 调 `registerTool(tool)` —— **违反不改 demo**。需另想办法:在 java 侧 `Runner.resourceMgr().addTool(tool, tag)` 时也下沉(改 `Runner.resourceMgr()` 的 java 实现?它在 agent-core-rust 的 java 里,可改)。
- **方向 B(dispatch 回调 java ResourceMgr)**:rust `get_tool_from_resource_mgr` 找不到时,fallback 经 jni 回调 java `Runner.resourceMgr().getTool(id, tag)` 拿 Tool 实例,包成 `JniCallbackTool` 调用。rust `Runner::global()` 加一个 java 回调钩子(类似路 C 的 schema bridge 反向)。
- **建议先 A**(与 singleagent 一致,rust 主干;但需解决 demo 只传 ToolCard 的问题,可能要下沉 `Runner.resourceMgr` 的 java 实现)。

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

## 7. 4-gate 现状快照(5e08808,cursor 环境跑法见第 8 节末条)

- cargo check:0 error(core + jni)
- core tests:2305 passed / 0 failed(2302 基线 + 3 个 2c-β-5 回归测试)
- jni rust tests:28 passed / 0 failed
- spike:BUILD SUCCESS(step4/step5 均 answer,rails 全 fire,模型消费 tool 结果产出真实答案)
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
