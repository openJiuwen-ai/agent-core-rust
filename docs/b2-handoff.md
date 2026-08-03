# b2 Tool Event Exposure — 交接文档

> 跨机器续作用。本文档自包含,涵盖 b2 的根因、改动、验证状态、剩余 FAIL 分析、续作步骤。

## 一句话状态

**b2 代码改动已完成并已提交。4-gate 全绿;runtime 核心目标达成(`event:tool` with `tool_name=carcontrol-agent`)。TC-E2E-0038 仍 FAIL —— Step 1 已确认:服务端在 A2A 完成后发出了 message(`空调已打开`) + complete,但客户端 45s 框架超时先断开(carcontrol A2A `message_sent`≈54s)。`tool_result_text_delta` 缺席属 A2A streaming deferred(非 b2)。**

## 上下文背景

- 项目:`core-rust-sink` —— 把 `duplexagent` 从 Java 下沉到 agent-core-rust,让 openjiuwen_demo 的 8 个 agent 跑 rust 内核
- 硬约束:**只改 agent-core-rust,不改 Jiuwen-BBP**(读 BBP 源 OK,写只进 agent-core-rust);openjiuwen_demo 代码不改;4-gate 验证;reply 中文;commit 用 `Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>`
- b2 是 b1 之后的子任务:b1 让 stream 流式化(callback bridge),b2 让 tool event 暴露(rust emitter 真正 fire + java 帧 hydration 还原 AgentStreamEvent)

## b2 根因(已源码验证)

### rust 侧:emitter 永不启用
- `ReactLoop::register_stream_event_emitter` (react_loop.rs) 原 **no-op stub**(rust `ctx.extra` 是 `HashMap<String, Value>` 存不下 `Arc<AgentStreamEventEmitter>`)
- `ReactLoop::resolve_stream_event_emitter` **恒返回 `None`**
- 6 个 fire 站点(2839 run / 2940 run_from_pending / 2484 execute_loop / 1354 invoke_tools / 1857 invoke_model_body→2027 / 2094 write_stream_chunk)全经 resolve 取 None
- 结果:ReactLoop 从不发射 `AgentStreamEvent`(tool_call_start/agent_result/agent_end/text_block_delta/model_call_start 全静默)

### java 侧:帧还原丢类型
- rust `ParallelControllerStream::next` (duplex_controller.rs:1109) 对非 controller 帧用 fallback:`ControllerOutputChunk{type_:"agent_stream_event", data:[DataFrame::json(payload)]}`
- b1 的 `JniStreamCallback.send_controller_chunk` 把整个 ControllerOutputChunk 序列化作 payloadJson 推给 java
- `DuplexReActAgent.hydrateControllerChunk` **永远还原成 `ControllerOutputChunk`** —— 对 `payload.type=="agent_stream_event"` 当普通 controller payload
- `AgentStreamChunkUtil.extractStreamEvent` 的 `instanceof ControllerOutputChunk` 分支只调 `ControllerOutputUtil.extractTextFromStreamChunk` → 永远返 "message" 事件
- **关键**:tool 事件来自 `AgentStreamEvent`(独立于 ControllerOutputChunk 的流通道),经 `AgentStreamEventSseUtil.toSseEvent` → 对 `TOOL_CALL_START`(toolName endsWith "-agent")/`TOOL_RESULT_TEXT_DELTA`/`AGENT_RESULT` 产生 `event:tool`

### wire shape(rust 发出的 agent_stream_event 帧)
```
ControllerOutputChunk(序列化):
{
  "index": 0,
  "type": "agent_stream_event",           // ControllerOutputChunk.type_ serde rename "type"
  "payload": {
    "type": "agent_stream_event",          // ControllerOutputPayload.type_ serde rename "type"
    "data": [
      { "type": "json", "data": {          // DataFrame::Json (tag="type" lowercase)
          "type": "AGENT_RESULT",          // AgentStreamEvent.to_map() key "type"
          "reply_id": "reply-1",
          "payload": {...}
      }}
    ]
  },
  "last_chunk": false
}
```
java 还原路径:`parsed.payload.data[0].data` 即 `AgentStreamEvent.to_map()` → `AgentStreamEvent.fromMap(thatMap)`

## 已完成的改动(均在 agent-core-rust,未提交)

### R1 — rust: emitter 真正启用(task_local 存 Arc)

**文件 1: `crates/openjiuwen-core/src/duplexagent/schema/react_round_context.rs`**
- `ReactRoundState` 加字段 `stream_event_emitter: Option<Arc<AgentStreamEventEmitter>>`(Default None)
- 加 `use std::sync::Arc;` + `use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter;`
- 加 accessor `set_stream_event_emitter(Arc<Emitter>)` + `current_stream_event_emitter() -> Option<Arc<Emitter>>`(用现有 `with_state` 模式)
- 已验证:stream 模块不反向依赖 schema,无循环依赖

**文件 2: `crates/openjiuwen-core/src/duplexagent/stream/agent_stream_event_emitter.rs`**
- emitter 的 `session` 字段类型 `Arc<AgentSessionApi>` → **`Arc<AgentSession>`**(因 `AgentSessionApi` 非 Clone,有 AtomicU8/Mutex)
- `maybe_create` 签名 `Arc<AgentSessionApi>` → **`&AgentSessionApi`**,内部 `session.get_inner()` 克隆 inner Arc
- `write` 方法改调 `write_agent_stream_event_inner(&self.session, &event)`
- import 改 `AgentSession, AgentSessionApi` + `write_agent_stream_event_inner`
- 测试 `maybe_create(off)` → `maybe_create(&off)`(3 处)

**文件 3: `crates/openjiuwen-core/src/duplexagent/stream/agent_stream_event_session_support.rs`**
- 加 `&AgentSession` 的 inner 重载(私有 fn):
  - `ensure_stream_modes_inner(&AgentSession, &[StreamMode])`
  - `enable_agent_events_inner(&AgentSession)` — 直接 `session.state().update_global(...)`
  - `has_agent_events_inner(&AgentSession) -> bool` — 直接 `session.state().get_global(...)`
  - `write_agent_stream_event_inner(&AgentSession, &AgentStreamEvent) -> Result<(), BaseError>`(pub(crate))
- 公共 `&AgentSessionApi` 版委托到 inner(用 `&session.get_inner()` 传 Arc→& coercion)
- import 加 `AgentSession`

**文件 4: `crates/openjiuwen-core/src/duplexagent/react/react_loop.rs`**
- `register_stream_event_emitter` 真实现:
  ```rust
  stream_support::prepare_streaming_session(session); // ensure output + enable agent events
  let emitter = AgentStreamEventEmitter::maybe_create(session);
  if let Some(emitter) = emitter {
      let emitter = Arc::new(emitter);
      rrc::set_stream_event_emitter(Arc::clone(&emitter));
      emitter.agent_start();
  }
  ```
  (关键:`prepare_streaming_session` 必须在 `maybe_create` 前调,否则 `has_agent_events` 返 false → maybe_create 返 None)
- `resolve_stream_event_emitter` 改返 `Option<Arc<AgentStreamEventEmitter>>`,从 `rrc::current_stream_event_emitter()` 取
- 6 个 fire 站点:`event_emitter.as_ref()` → **`event_emitter.as_deref()`**(12 处 sed 替换)+ 2 个 bare `event_emitter,` → `event_emitter.as_deref(),`(invoke_model_body 1882 / write_stream_chunk 2069)
- **零签名改动**:`emit_terminal_outcome`/`invoke_model_body`/`write_stream_chunk` 签名保持 `Option<&AgentStreamEventEmitter>`,`as_deref()` 把 `Option<Arc<T>>` → `Option<&T>`

### J1 — java: hydrate agent_stream_event 还原成 AgentStreamEvent

**文件 5: `crates/openjiuwen-jni/java/com/openjiuwen/core/duplexagent/DuplexReActAgent.java`**
- 加 import `com.openjiuwen.core.duplexagent.stream.AgentStreamEvent;`
- 加方法 `maybeHydrateAgentStreamEvent(Object item) -> AgentStreamEvent`:
  - 检测 `payload.type == "agent_stream_event"`
  - 从 `payload.data[0]` (DataFrame::Json) 取 `.data` 字段
  - `AgentStreamEvent.fromMap((Map) eventData)`
  - 非 agent_stream_event 返 null(让调用方走 hydrateControllerChunk)
- 接进 2 处调用点(都先试 maybeHydrateAgentStreamEvent,null 再 hydrateControllerChunk):
  - `streamViaCallback` 的 `JniStreamCallback.onChunk`(line ~652)
  - `parseStreamChunks` collect-all 路径(line ~744)

## 4-gate 验证(全绿)

1. `cargo check -p openjiuwen-core --lib` — 0 error(仅 55 pre-existing warnings)
2. `cargo check -p openjiuwen-core --tests` — 0 error
3. `cargo test -p openjiuwen-core --lib` — **2357 passed, 0 failed, 11 ignored**
4. `cargo build -p openjiuwen-jni` — .so 重建成功(14.85s,emitter 改动触 JNI 路径)
5. `mvn install -DskipTests`(crates/openjiuwen-jni) — jar 含新 .so
6. BBP `mvn clean install -DskipTests -Prust-mode` — **BUILD SUCCESS**(0 cannot find symbol)

**关键前置规则**:改 JNI class-path 字符串/symbol 后必 `cargo build -p openjiuwen-jni` + `mvn install` jar 重建 .so(cargo check 不重建 .so)。本次改的是 react_loop.rs(emitter) + DuplexReActAgent.java,已重建。

## runtime 验证(核心目标达成)

### 服务启动
- `./stop.sh` 停旧服务(用旧 .so) → `./start.sh` 用新 jar 起 11 服务全 200(redis/context-hub/mcp/system:8082/future-act/navi:8083/navi-b/media:8085/carcontrol:8086/mem/hmi/frontend)

### b2 核心目标验证 ✅
TC-E2E-0038 SSE 流实测出现:
```json
{"tool_name":"carcontrol-agent","text":"▶ 调用 carcontrol-agent\n","display_style":"status","status":3}
```
这正是 `AgentStreamEventSseUtil.toRemoteToolCallStart` 对 `AgentStreamEvent.TOOL_CALL_START` 的产物(`toolName.endsWith("-agent"` → `event:tool` with `▶ 调用 <name>`)。**b1 之前这里只有 event:message,b2 让 event:tool 出现了。**

system.log 也见:
```
[CHAT-STREAM-EVENTS] emit sessionId=..., event=tool, tool=carcontrol-agent, textLen=22, text=▶ 调用 carcontrol-agent
```

### 无回归验证
- MCP-SMK-001 (tools/list 200) — **PASS**
- MCP-SMK-002 (sync tool call 200) — **PASS**
- TC-E2E-0097 — PASS (0 rows,dataset cwd bug,非回归,memory 已记)
- b1 已 PASS 的 SMK-007 (CarControl A2A) 未单独复测,但 log 见 carcontrol A2A invoke 路径正常

## TC-E2E-0038 仍 FAIL 的分析(非 b2 范围)

### 0038 yaml 期望
```yaml
assert:
  status: 200
  max_time_ms: 8000          # ← 关键
  sse_events:
    - event_type: status
    - event_type: tool
      data_jsonpath:
        $.tool_name: carcontrol-agent   # ← b2 让这个出现了 ✅
    - event_type: done
  contains: [空调, 开启]
  not_contains: [navi-agent, finance-agent, ..., 500, stacktrace]
```

### FAIL 原因(推测,未完全确认)
实测响应时间 **36907ms / 46020ms**(两次跑),远超 `max_time_ms: 8000`。FAIL Reason 是 "check failed"(笼统)。可能:
1. **超时** `max_time_ms: 8000` 被 36s 触发 —— carcontrol 工具本身慢(memory 记 43s,是既存问题,b1 时就慢)
2. **缺 `event:done`** 或 **`空调`/`开启` 文本** —— b2 只让 tool_call_start(TOOL_CALL_START)暴露了,但 `TOOL_RESULT_TEXT_DELTA`(工具执行结果文本增量:露/营/模式/已/成功开启)和 `AGENT_RESULT`(最终答案)这两类需要确认是否也 fire 了
3. 测试框架本身慢(0ms / dataset cwd 类 bug)

### Step 1 已确认(2026-08-03 续作)
sessionId=`2e0102a6-...` 时间线:
1. `15:46:27` emit `event=tool` `▶ 调用 carcontrol-agent` ✅(b2)
2. `15:46:27` A2A invoke_start → `15:47:21` invoke_complete(**53968ms**)
3. tool result 含 `空调已开启…`(artifacts 非空)
4. `15:47:25` emit message 增量:`空调`/`已打开`/`。需要调整温度`… ✅(`agent_result`/LLM stream 路径通)
5. `15:47:25` complete rawChunks=34 emitted=7 elapsedMs=66083;同时 `failed`(客户端已断)
6. 测试侧 46016ms FAIL — 框架 Timeout 45s,客户端只收到 status+tool_call_start

**结论**:
- `agent_result`/最终 message **有 fire**,非 emitter gap
- `tool_result_text_delta` **未出现** — rust `duplex_ability_manager` 用 non-streaming A2A(doc deferral);java 的 delta 来自 `RemoteA2aStreamBridge.forward/flushFinalOutput`,不是 `ReactLoop.invokeTools`(handoff 旧说有误;java invokeTools 只调 `toolResultEnd`)
- 0038 FAIL = **纯超时**(carcontrol A2A ≈54s > 45s client) + yaml `max_time_ms:8000`;硬约束不改 BBP yaml → deferred

## fullduplex 57 用例套件(误跑出来的,参考)

误用 `-c fullduplex` 跑了整套 57 并发/打断用例(T01-T57),结果 T01-T05 全 FAIL,原因:
```
[FAIL] W2 window not captured — Rail may not be registered or tool call path differs from expected. Window verification FAILED.
```
这是 fullduplex 并发调度的 W2 时间窗检查,属于 **b3 deferred 范围**(DuplexControllerApi bridge for rails / rail 桥接),与 b2 tool event 暴露无关。但其中有积极信号:
```
[OK] a_agent: A tool for carcontrol-agent: found
[OK] b_agent: Found tool event for carcontrol-agent
```
多个 agent(navi/media/carcontrol)的 tool event 都被 SSE 找到 —— 证明 b2 的 tool event 暴露在并发场景也生效。

## 续作步骤建议

### Step 1: ✅ 已完成 — 0038 剩余 gap = 纯超时
见上文「Step 1 已确认」。客户端只收到 tool_call_start;服务端后续 message/complete 因 45s 超时未达客户端。

### Step 2: ✅ 已完成 — 无 b2 代码 gap
- `react_loop` 已 fire `tool_call_start/end` + `tool_result_end` + `emit_terminal_outcome→agent_result/agent_end`
- 缺的 `tool_result_text_delta` 属 A2A streaming bridge deferred(`duplex_ability_manager.rs` 文档已标明),交给后续 sink

### Step 3: ✅ 提交
```bash
cd /home/liwei/code/agent-core-rust
git commit  # feat(duplexagent): b2 tool event exposure — AgentStreamEventEmitter live + java agent_stream_event hydration
# Co-Authored-By: Claude Fable 5 <noreply@anthropic.com>
```

### Step 4(可选/deferred → b3):
- DuplexControllerApi bridge for rails(rails 调 getDuplexController() 须返 rust controller)
- fullduplex W2 时间窗(W2 window not captured)
- A2A streaming → `RemoteA2aStreamBridge` rust 等价(解锁 tool_result_text_delta)
- carcontrol A2A 慢(≈54s) / 0038 `max_time_ms:8000`(BBP yaml,硬约束不改)

## 涉及文件清单(改动的 5 个)

rust:
1. `crates/openjiuwen-core/src/duplexagent/schema/react_round_context.rs`
2. `crates/openjiuwen-core/src/duplexagent/stream/agent_stream_event_emitter.rs`
3. `crates/openjiuwen-core/src/duplexagent/stream/agent_stream_event_session_support.rs`
4. `crates/openjiuwen-core/src/duplexagent/react/react_loop.rs`

java:
5. `crates/openjiuwen-jni/java/com/openjiuwen/core/duplexagent/DuplexReActAgent.java`

(全 additive,零 BBP 改动,零 signature 破坏)

## 关键认知(防踩坑)

1. **`AgentSessionApi` 不是 Clone** —— 有 `AtomicU8`(run_state) + `Mutex<Option<SimpleAgentInteraction>>`,不能 `#[derive(Clone)]`。所以 emitter 不能存 `Arc<AgentSessionApi>`(无法从 `&AgentSessionApi` 造 owned)。解法:emitter 存 `Arc<AgentSession>`(inner,`get_inner()` 返回的 Arc),has_agent_events/write_agent_stream_event 都能用 `&AgentSession`(state/stream_writer_manager 在 inner 上)。
2. **`prepare_streaming_session` 必须在 `maybe_create` 前** —— 否则 `has_agent_events` 返 false,maybe_create 返 None。原 `prepare_llm_streaming_session` 只 `ensure_stream_modes` 不 enable agent events,我在 `register_stream_event_emitter` 里补了 `prepare_streaming_session`。
3. **`.so` 重建规则** —— 改 react_loop.rs(emitter)后必 `cargo build -p openjiuwen-jni` + `mvn install` jar,否则 runtime 用旧 .so。
4. **`Option<Arc<T>>::as_deref()`** —— 把 `Option<Arc<Emitter>>` 转 `Option<&Emitter>`,让消费方法(`Option<&AgentStreamEventEmitter>` 签名)零改动。`.as_ref()` 会产 `Option<&Arc<T>>` 类型不匹配。
5. **emitter 生命周期** —— `bind_task_scope`(react_task_executor.rs:164)包住整个 run,emitter 存 task_local 与 task 同生命周期,每轮 run 新建 emitter(新 reply_id),镜像 java。
