# HANDOFF — Phase-3 SystemAgent bridge（cockpit XML align + AgentCard 可执行桥）

> 日期：2026-08-02 晚（续）。状态：**功能路径+前端 SSE 已通；未 commit**。
> 前序文档：`HANDOFF-2c-beta-tool-bridge.md`（β-1~β-10）、`docs/handoff/HANDOFF-a2a-sink-2c-beta-11-12.md`（β-11/12）。
> 本文任务源自 149 套件晨间结果：82/87 失败，全部路由型用例报 "System Agent 未生成可展示内容"。

## 1. 根因链（三层，逐层挖出来的）

### 层 1：SystemAgent 的路由主要靠 LLM XML tool_call，不是 matcher
- demo `SystemAgent.configureMatchers`（BBP `system_agent_service/.../SystemAgent.java:51`）只注册
  `WeatherQaMatcher`（QA 库）+ `CarControlMatcher`（关键词：打开/关闭/调节 × 车窗/空调/天窗/车门）。
- 62 条车控用例（加速踏板/氛围灯/自动驻车…）**不含这些关键词**，java 基线也走
  `no_matcher → react task → LLM 吐 <tool_call><function=carcontrol-agent>...` XML。
- SA system prompt（`system_agent_service/.../agents/system-agent.json`）就是 cockpit XML 协议
  （`<say>`/`<tool_call>`/`<silent/>`/`<reason>`）。

### 层 2：rail 桥是单向的，XML 对齐 rail 从未生效
- java demo 用 `AlignCockpitXmlToolCallsRail`（AFTER_MODEL，priority 5）把 XML 原地改写为原生
  `tool_calls`（`agent_common/.../rail/AlignCockpitXmlToolCallsRail.java` + `cockpit/CockpitXmlOutputAligner.java`）。
- thin-shell `registerRail` 确实双写到 rust（`ReActControllerAgent.java:285` →
  `duplex_native_register_callback` → `JniCallbackRail`），**但**：
  1. `JniReActControllerAgent.dispatchCallback` 的 `parseInputs` **对所有事件一律反序列化成
     `ToolCallInputs`** → rail 的 `ctx.getInputs() instanceof ModelCallInputs` 永假 → 静默 return
     （system.log 里 `[COCKPIT-XML]` 零次即铁证）；
  2. 即便类型对了，java 侧对重建 ctx 的 mutation 也**不会回写 rust**（dispatch 返回 void）。
- navi-agent 不受影响：它的模型走 OpenAI 原生 tool_calls，无需 XML 对齐。

### 层 3：委派工具（AgentCard 能力）在 rust 侧不可执行
- `carcontrol-agent` 等是 **AgentCard 能力**：bootstrap 里
  `remoteAgentRegistry.getRegisteredCards().forEach(abilityManager::add)`。
- java `AbilityManager.executeSingleToolCall` 有 agent 分支
  （`agents` map → `Runner.resourceMgr().getAgent(agentId)` 拿到 demo 远程代理（BaseAgent）→
  `Runner.runAgent` → `resolveJavaAgent` 命中 → java 内直接 invoke → A2A client 到远端服务）。
- rust `single_agent/ability.rs` 只下沉了 tool 分支（agent/mcp 分支 deferred），fallback 到
  `Runner::global().get_tool(name)` → 没有 → `Ability not found in resource_mgr: carcontrol-agent`。
- 注意：`SystemAgentDelegationTools` 只注册 `record_delegation_result`，**不管** carcontrol/navi 委派。

## 1b. 层 4（e2e 挖出）：A2A 服务端 poll 把「空闲 30s」当成「流结束」

冒烟「打开空调」走到 A2A 后：
- 启动期 `register_callback_tool: id=agent_ability_carcontrol-agent` ✅
- `[COCKPIT-XML] aligned 1` + tool start ✅
- client `message_sent` / server `stream_complete` 都卡在 **~30019ms**，tool 结果
  `A2A remote agent invoke failed (...): null`
- **同时** carcontrol 进程还在跑：~37s 才出第一个 LLM tool_call，~45s 才
  `EXECUTOR done`（空调已开启）—— 客户端早已断开。

根因：`JsonRpcTransportWrapper.pollStream` 调
`JniA2aServer.handleRequestPollEvent(handle, 30_000L)`，而 rust
`a2a_native_handle_request_poll_event` 把 **idle timeout 和 stream end 都返回 null**；
Java 见 null 就 `break` → SSE 提前结束。冷启动 DA 首 token >30s 必挂。

### 修复 C：区分 idle timeout / stream end + 加长 poll slice ✅
- rust：`IdleTimeout` → 空串 `""`；`StreamEnded` / 未知 handle → `null`；
  `timeout_ms<=0` → 永久等下一事件。
- java：`eventJson.isEmpty()` → `continue` 重 poll；null 才结束；slice=180s。
- `Runner.invokeA2aRemoteAgent`：cause 链拼错误信息（避免 `getMessage()==null` → `"null"`）。

### 修复 D：前端 SSE `emitted=0`（「未生成可展示内容」）✅
- 根因：`duplex_native_stream` collect-all 返回的 chunk JSON 经 Gson 成 **Map**，
  且 rust `type_` 曾序列化为 `type_`（java 要 `type`）；SSE 提取器对 Map 认不出
  `ControllerOutputChunk`/`llm_output` → `emitted=0`。
- 修复：`ControllerOutput{Chunk,Payload,Output}.type_` 加 `#[serde(rename = "type")]`；
  `ReActControllerAgent.parseStreamChunks` hydrate 成真正的 `ControllerOutputChunk`
  （含 DataFrame text/json）。
- 验证：`POST /api/chat/stream/events`「导航去陆家嘴」→ `rawChunks=27, emitted=26`
  （不再是 0）。页面 http://localhost:5173/ 可再测。

### 冒烟结果
- 阻塞 `/api/chat`：打开空调 / 导航到浦东车管所 ✅
- 前端 SSE：导航去陆家嘴 ✅（有 message 事件；流里仍可能夹带原始 XML，见 §7.1）
- **多轮 POI 选择（2026-08-03）**：`导航去陆家嘴` → `第一个` ✅
  - T2 reply：`这就为您导航去陆家嘴，预计驾车约 25 分钟…`（不再 `missing query` / 导航失败）

## 2. 已实施的修复（agent-core-rust，未提交 —— 见 §5）

### 修复 A：cockpit XML 对齐内联进 rust react loop
- 新文件 `crates/openjiuwen-core/src/duplexagent/react/cockpit_xml_aligner.rs`：
  完整移植 `CockpitXmlOutputAligner` 语义（regex 用 `regex = "1"`，core 已有依赖）：
  - `contains_cockpit_xml` / `align` / `parse_tool_calls`（`subtask`→`query` 镜像、
    `xml-tool-<uuid16>` id、`type="function"`、index 递增）/ `extract_visible_content`
    （去 `<reason>`、拼 `<say>`、剥 `<tool_call>`/`<silent/>`）/ `align_assistant_message`（原地改写）。
  - 10 个单测全过（含 BBP `AlignCockpitXmlToolCallsRailTest` 的 parity 用例）。
- 接入点 `react_loop.rs` `railed_call_model`：`invoke_model_body` 返回后、stash 进 `ctx.inputs`
  **之前**调 `align_assistant_message(&mut response)` —— AFTER_MODEL rails 看到的就是对齐后消息，
  与 java priority=5 最先跑的语义一致。
- **无配置门**：靠 `contains_cockpit_xml` 自检，非 cockpit 内容零影响（navi 等无此 rail 的 agent
  在 java 模式本就不对齐，但其模型不会吐这些标签，实践无分叉）。这是既定"demo rail 内联"先例
  （同 deferred-A2A-handoff 内联）。
- 真机证据：`system.log` 出现 `[COCKPIT-XML] aligned 1 tool call(s) from content XML`，
  工具调用 `carcontrol-agent args={"query":"打开空调","subtask":"打开空调"}` 正确生成。

### 修复 B：AgentCard 能力 → 可执行工具桥
- `crates/openjiuwen-jni/java/com/openjiuwen/core/singleagent/AbilityManager.java`：
  `addSingle` 的 AgentCard 分支新增 `sinkAgentAbilityToRust(agentCard)`：
  把 AM 自己 agent 分支的调用语义（`getAgent` + `Runner.runAgent` + 每次调用新 child session）
  包成 `LocalFunction`（card id=`agent_ability_<agentId>`、name=agent name），经
  `Runner.resourceMgr().addTool(tool, "")` 注册 —— 自动走 β-6 `sinkToolInstanceToRust` 双写进
  rust `Runner::global()`。
- 放在**基类** `AbilityManager` 而非 `BridgingDuplexAbilityManager` 的原因：demo 的
  `SystemAgentAbilityManager extends DuplexAbilityManager`（普通子类，无 sink），放基类则所有
  子类继承，无需改 BBP。java 侧派发不受影响（wrapper 只进 resourceMgr，不进 AM.tools）。
- child / A2A `conversation_id`（续修，2026-08-03）：**不再**每次随机 UUID。
  Rust `DuplexAbilityManager` 在派发前注入 sticky
  `PendingRemoteDelegation.build_child_conversation_id(hostSession, agent)` +
  `subtask→query`；Java wrapper 保留已有 `conversation_id`，否则走
  `DuplexDelegationSession.childConversationId` / pending 复用（`RemoteAgentDelegationRail`
  / `DemoRemoteAgentArgsRail` 语义，因 JNI rail 单向写回失效而内联）。
- 测试：`ToolDispatchBridgeTest.abilityManagerAddAgentCard_sinks_executable_wrapper_to_resource_mgr`
  （4/4 过）。
- 调试日志（保留）：`jni_runner.rs register_callback_tool` 加了
  `log::info!("register_callback_tool: registered id=... name=... tag=... (total=N)")`。

## 3. 4-gate 状态

| gate | 状态 |
|---|---|
| `cargo check -p openjiuwen-core` | ✅ |
| `cargo test -p openjiuwen-core`（2364） | ✅ 全过（含 aligner 10/10） |
| `mvn clean install`（crates/openjiuwen-jni） | ✅（ToolDispatchBridgeTest 4/4） |
| BBP demo 构建 | ✅ 但需 `-DskipTests`（见 §6 队友坏测试） |

## 4. 接手后下一步

冒烟已过。建议：

```bash
# 全量套件（剥代理）
cd /home/liwei/code/Jiuwen-BBP/test
env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY -u all_proxy -u ALL_PROXY \
  python3 execute.py --report report_rust_phase3.json
# 晨间基线：87 跑完 5 过 82 挂。期望车控/导航类大幅转绿。

# 或先 commit Phase-3（用户确认后）
cd /home/liwei/code/agent-core-rust
# 见 §5 文件列表；建议 message：
# feat(duplex): phase-3 cockpit XML align + agent-ability bridge + A2A poll idle fix
```

服务已在跑（9 个）。若需重建：jni `mvn clean install` 后 **必须** `openjiuwen_demo mvn install -DskipTests` 并
`./stop.sh; ./start.sh`（修复 C 在 DA server 侧，只重启 system 不够）。

## 5. 提交状态

- 已提交：`22c49e6` fix(a2a) β-13（RustA2aExecutor duplex registry + llm_output 聚合 +
  status.message 回填）。
- **未提交**（Phase-3 本次工作）：
  - `crates/openjiuwen-core/src/duplexagent/react/cockpit_xml_aligner.rs`（新）
  - `crates/openjiuwen-core/src/duplexagent/react/mod.rs` / `react_loop.rs`
  - `crates/openjiuwen-jni/java/.../AbilityManager.java`（AgentCard 桥）
  - `crates/openjiuwen-jni/java/.../Runner.java`（A2aCapableRemoteAgent 臂 + 错误信息）
  - `crates/openjiuwen-jni/java-test/.../ToolDispatchBridgeTest.java`
  - `crates/openjiuwen-jni/src/jni_runner.rs`（register_callback_tool 调试日志）
  - `crates/openjiuwen-jni/src/jni_a2a.rs` + `JsonRpcTransportWrapper.java`（修复 C）
- 建议 e2e 过后再 commit。注意：**carcontrol 等 DA 也必须吃到新 jni jar**
  （修复 C 在 **server** poll 路径），只重启 system 不够。

## 6. 已知的无关失败 / 环境坑

- BBP 队友的两个坏测试（与本工作无关，构建 demo 用 `-DskipTests` 或跳过）：
  - `agent_common MultimediaMockExecutorTest`：硬编码工具数 73，实际 74；
  - `media-agent-service McpTaskProgressNotifyRailSettlePayloadTest`：反射找 3 参
    `buildSettlePayload`，源码已是 4 参（`McpTaskProgressNotifyRail.java:88`）。
- Cursor shell 偶发 "Execution backend unavailable"（重启后出现过两轮），等 30-60s 重试即可。
- curl 必须剥代理环境变量 + `--noproxy '*'`，否则挂起（老坑）。
- 服务串行启动（start.sh 已处理），避免并发解压 .so 的 SIGBUS。

## 7. 遗留缺口（Phase-3 后续，按优先级）

1. **流式增量里的原始 XML**：对齐发生在完整消息上，已流出的 llm_output deltas 仍带原始 XML
   （阻塞式 /api/chat 的 reply 由 β-9 的 llm_output 聚合而来 → 可能仍显示 XML 尾巴）。
   若套件断言 reply 内容，需要在 converter/完成事件处用对齐后内容覆盖聚合文本。
2. **stop 类 rails 仍单向**：`StopOnRemoteInputRequiredRail` / `StopOnRemoteProgressRail` 等
   靠 mutation 生效的 rail 在 rust 路径无效，可能影响 POI 候选选择（"去第一个"）、
   后台委派进度流。通用修法是 rail 写回桥（dispatch 返回 mutation JSON → rust 应用），工作量大；
   也可按需逐个内联。
3. **关键字 matcher 未桥接**：`WeatherQaMatcher`/`CarControlMatcher`（java 对象）没进 rust
   MatcherRegistry。价值低（只覆盖少数关键词组合），LLM 路径已能兜住这些输入。
4. **通用 model-event rail 写回**：`parseInputs` 按事件反序列化 + mutation 回写
   （`ctx.inputs` → AssistantMessage）。修复 B 之前的备选方案，仍是 stop rails 的正解。
5. SA→DA 多轮连续性（"去第一个"）：**已修（待 e2e 复核）** —— 根因是原生 tool_calls
   只有 `subtask`（`a2a request missing 'query'`）+ wrapper 随机 `conversation_id`。
   现：`transformer` 接受 subtask/question；rust 派发前 sticky context_id + query 镜像；
   AbilityManager wrapper 不再覆盖已有 conversation_id。仍缺：JNI rail 写回（gate/
   stop-on-input_required 等 mutation rails）。
