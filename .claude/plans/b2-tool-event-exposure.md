# b2 — Tool event exposure (让 0038/0039 看到 event:tool with toolName)

## 根因(已源码验证)

### rust 侧:emitter 永不启用
- `ReactLoop::register_stream_event_emitter` (react_loop.rs:1056) 是 **no-op stub**(注释:rust `ctx.extra` 是 `HashMap<String, Value>` 存不下 `Arc<AgentStreamEventEmitter>`)
- `ReactLoop::resolve_stream_event_emitter` (react_loop.rs:1070) **恒返回 `None`**
- 6 个 fire 站点(2839 run / 2940 run_from_pending / 2484 execute_loop / 1354 invoke_tools / 1857 invoke_model_body→2027 / 2094 write_stream_chunk)全部经 resolve 取 None
- 结果:ReactLoop 从不发射 `AgentStreamEvent`(tool_call_start/agent_result/agent_end/text_block_delta/model_call_start 全静默)
- rust 完整 AgentStreamEvent 体系(`duplexagent/stream/agent_stream_event.rs` + `agent_stream_event_emitter.rs` + `agent_stream_event_session_support.rs`)闲置

### java 侧:帧还原丢类型
- rust `ParallelControllerStream::next` (duplex_controller.rs:1109) 对非 controller 帧用 fallback:`ControllerOutputChunk{type_:"agent_stream_event", data:[DataFrame::json(payload)]}`
- b1 的 `JniStreamCallback.send_controller_chunk` 把整个 ControllerOutputChunk 序列化作 payloadJson 推给 java
- `DuplexReActAgent.hydrateControllerChunk` (DuplexReActAgent.java:771) **永远还原成 `ControllerOutputChunk`**——对 `payload.type=="agent_stream_event"` 当普通 controller payload
- `AgentStreamChunkUtil.extractStreamEvent` 的 `instanceof ControllerOutputChunk` 分支只调 `ControllerOutputUtil.extractTextFromStreamChunk` → 永远返 "message" 事件
- **关键**:`AgentStreamChunkUtil` 根本不识别 `agent_stream_event` → tool 事件信息丢失

### 正确链路(java 基线)
java `extractClientStreamEvent` 先判 `rawChunk instanceof AgentStreamEvent` → `AgentStreamEventSseUtil.toSseEvent` → 对 `TOOL_CALL_START`(toolName endsWith "-agent")/`TOOL_RESULT_TEXT_DELTA`/`AGENT_RESULT` 产生 `event:tool`/`event:message`。**AgentStreamEvent 是独立于 ControllerOutputChunk 的流通道。**

## wire shape(rust 发出的 agent_stream_event 帧)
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
java 还原路径:`parsed.payload.data[0].data` 即 `AgentStreamEvent.to_map()` 输出 → `AgentStreamEvent.fromMap(thatMap)`。

## 修复方案

### Part R1 — rust: 让 emitter 真正启用(react_loop.rs 自有 task_local 存 Arc)

**位置**:`react_loop.rs` 新增 task_local(避开动 schema 模块;react_loop.rs 已是 emitter 逻辑归属地)

**依赖验证(已确认)**:stream 模块不依赖 schema/react_round_context(无反向引用),所以理论上可放 schema;但放 react_loop.rs 更内聚——register/resolve/fire 全在此,emitter state 也在此,无需跨模块。react_loop.rs 已 import `rrc`(react_round_context),emitter 类型也已在 react_loop 多处全路径引用。

1. 在 `react_loop.rs` 顶部加 task_local:
   ```rust
   use std::sync::Arc;
   use tokio::task_local;

   task_local! {
       static STREAM_EVENT_EMITTER: RefCell<Option<Arc<AgentStreamEventEmitter>>>;
   }
   ```
2. 加 accessor(在 ReactLoop impl 或 free fn):
   ```rust
   fn set_stream_event_emitter(emitter: Arc<AgentStreamEventEmitter>) {
       // 必须在已 enter scope 后调;register 在 run() 内,run 在 bind_task_scope 内
       STREAM_EVENT_EMITTER.with(|c| *c.borrow_mut() = Some(emitter));
   }
   fn current_stream_event_emitter() -> Option<Arc<AgentStreamEventEmitter>> {
       STREAM_EVENT_EMITTER.try_with(|c| c.borrow().clone()).ok().flatten()
   }
   ```
   - **scope 进入**:run/run_from_pending 在 `rrc::bind_task_scope`(react_task_executor:164)内执行,但 STREAM_EVENT_EMITTER 是独立 task_local,需在 register 前 scope enter。最简:register 内用 `STREAM_EVENT_EMITTER.scope(RefCell::new(None), async {...})` 包剩余逻辑不可行(register 非 async)。**改用 `with_state` 模式**:react_round_context 的 `REACT_ROUND` task_local 已 scope-entered,直接给 `ReactRoundState` 加字段更省事(确认 schema→stream 无循环,已验证)。
   - **最终选型**:用 `react_round_context::ReactRoundState` 加 `stream_event_emitter: Option<Arc<AgentStreamEventEmitter>>` 字段(已确认 stream 不反向依赖 schema,无循环)。react_round_context.rs 加 `use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter` + `with_state` setter/getter。ReactLoop 调 `rrc::set_stream_event_emitter(emitter)` / `rrc::current_stream_event_emitter()`。

3. `ReactRoundState` 加 `stream_event_emitter: Option<Arc<AgentStreamEventEmitter>>`(Default 派生 None)
4. react_round_context.rs 加:
   ```rust
   pub fn set_stream_event_emitter(emitter: Arc<AgentStreamEventEmitter>) {
       with_state(|s| { s.stream_event_emitter = Some(emitter); });
   }
   pub fn current_stream_event_emitter() -> Option<Arc<AgentStreamEventEmitter>> {
       with_state(|s| s.stream_event_emitter.clone()).flatten()
   }
   ```
   (`with_state` 已存在,返 Option<R>;注意 set 在无 scope 时静默 no-op,与 java 一致)

5. `ReactLoop::register_stream_event_emitter` 实现真正逻辑:
   ```rust
   pub fn register_stream_event_emitter(&self, _ctx, session: &AgentSessionApi, _ability_manager) {
       let emitter = AgentStreamEventEmitter::maybe_create(Arc::new(session.clone()));
       if let Some(emitter) = emitter {
           rrc::set_stream_event_emitter(emitter.clone());
           emitter.agent_start(); // 镜像 java:register 后立即 agentStart
       }
       // BackgroundCompletionAsyncEventEmitter:demo 非 bg 场景 is_background_completion_round()=false,deferred
   }
   ```
   - `AgentSessionApi` 是 `#[derive(Clone)]`(inner: Arc<AgentSession>),`session.clone()` 廉价,`Arc::new(session.clone())` → `Arc<AgentSessionApi>` ✓(maybe_create 签名确认是 `Arc<AgentSessionApi>`)

6. `ReactLoop::resolve_stream_event_emitter` 改为:
   ```rust
   pub fn resolve_stream_event_emitter(_ctx) -> Option<Arc<AgentStreamEventEmitter>> {
       rrc::current_stream_event_emitter()
   }
   ```

7. 调整 6 个 fire 站点的 emitter 获取与传递(零签名改动):
   - `emit_terminal_outcome`/`invoke_model_body`/`write_stream_chunk` 签名保持 `Option<&AgentStreamEventEmitter>`
   - 调站点:`event_emitter.as_deref()` — `Option<Arc<T>>::as_deref()` → `Option<&T>` ✓(Arc deref to &T)
   - `if let Some(emitter) = &event_emitter { emitter.tool_call_start(...) }`:`emitter` 是 `&Arc<T>`,deref `&T`,方法调用 ✓
   - 具体改 2839/2940/2484/1354 的 `let event_emitter = ...` 类型注解删(推断为 `Option<Arc<...>>`),其后 `.as_ref()`→`.as_deref()`;invoke_tools 1354 的 `if let Some(emitter) = &event_emitter` 无需改

### Part R2 — prepare_llm_streaming_session 补 enable_agent events

**已确认 gap**:`prepare_llm_streaming_session`(react_loop.rs:943)只调 `ensure_stream_modes`,**不调 `enable_agent_events`/`prepare_streaming_session`** → `has_agent_events` 返 false → `maybe_create` 返 None。

修复:`prepare_llm_streaming_session` 末尾加 `stream_support::prepare_streaming_session(session)`(= ensure_stream_modes(Output) + enable_agent_events)。或在 `register_stream_event_emitter` 内调 `stream_support::prepare_streaming_session(session)` 再 maybe_create。**选后者**(register 内自带,prepare_llm_streaming_session 保持纯 LLM streaming 职责):
```rust
pub fn register_stream_event_emitter(&self, _ctx, session, _ability_manager) {
    stream_support::prepare_streaming_session(session); // ensure output + enable agent events
    let emitter = AgentStreamEventEmitter::maybe_create(Arc::new(session.clone()));
    if let Some(emitter) = emitter {
        rrc::set_stream_event_emitter(emitter.clone());
        emitter.agent_start();
    }
}
```
(确认 `stream_support` 已 import;`prepare_streaming_session` 在 `agent_stream_event_session_support`)

### Part J1 — java: hydrateControllerChunk 识别 agent_stream_event 还原成 AgentStreamEvent

**位置**:`DuplexReActAgent.java` 的 `streamViaCallback` onChunk + `hydrateControllerChunk`

两个改动点(择一或都做):
- **方案 J1a**(改 onChunk,推荐):`streamViaCallback` 的 `JniStreamCallback.onChunk` 在 hydrate 前先检测:
  ```java
  Object parsed = GSON.fromJson(payloadJson, Object.class);
  Object chunk = maybeHydrateAgentStreamEvent(parsed);  // 新方法
  if (chunk == null) { chunk = hydrateControllerChunk(parsed); if (chunk == null) chunk = parsed; }
  chunkQueue.put(chunk);
  ```
  `maybeHydrateAgentStreamEvent`:
  ```java
  // payload.type == "agent_stream_event" → data[0].data 是 AgentStreamEvent.toMap()
  Map<String,Object> map = (Map) parsed;
  Map<String,Object> payload = (Map) map.get("payload");
  if (payload == null) return null;
  if (!"agent_stream_event".equals(payload.get("type"))) return null;
  List<?> data = (List<?>) payload.get("data");
  if (data == null || data.isEmpty()) return null;
  Map<String,Object> df = (Map<String,Object>) data.get(0);
  // DataFrame::Json serde: {"type":"json","data":{...}}
  Map<String,Object> eventMap = (Map<String,Object>) df.get("data");
  return AgentStreamEvent.fromMap(eventMap);
  ```
- **方案 J1b**(改 hydrateControllerChunk):检测 payload.type=="agent_stream_event" 返 null,让 onChunk 走 fallback `parsed`——但 `extractStreamEvent` 的 `instanceof Map` 分支也不识别 agent_stream_event。所以 J1a 更对。

**collect-all 路径**(stream 不走 callback 的情况):`hydrateStreamResult`(line 726)同样需识别 agent_stream_event。统一抽 `maybeHydrateAgentStreamEvent` 复用。

### Part J2 — import

`DuplexReActAgent.java` 加 `import com.openjiuwen.core.duplexagent.stream.AgentStreamEvent;`(同 crate 已有,ext overlay)。

## 验证

1. **4-gate**:
   - `cargo check -p openjiuwen-core` 0 error(emitter task_local + as_deref 改动)
   - `cargo test -p openjiuwen-core` 0 fail
   - `cargo build -p openjiuwen-jni` 重建 .so(emitter 改动涉及 react_loop.rs JNI 路径)+ `mvn install` jar
   - BBP `mvn clean install -DskipTests -Prust-mode` BUILD SUCCESS
2. **runtime smoke**:`./start.sh` + SMK-0038(车控 agent,navigation 多轮):
   - 期望:rust 流出现 `event:tool` with `tool_name=carcontrol-agent`(经 AgentStreamEvent.TOOL_CALL_START)+ 最终 `event:message` answer
   - 0038 PASS 的标志:tool 事件出现 + 最终答案匹配
3. **无回归**:SMK-007 仍 PASS(b1 的 stream 流式不被破坏,agent_stream_event 帧经 to_output_schema 折叠进 session stream,b1 的逐 chunk push 仍正常)

## 风险与边界

- **emitter 生命周期**:`bind_task_scope` 在 `react_task_executor.rs:164` 包住整个 run,emitter 存 task_local 与 task 同生命周期。run 结束 task scope 退出,task_local 清理。✓
- **多轮 session**:每轮 run 进入新 bind_task_scope,register 重新创建 emitter(新 reply_id)。✓ 镜像 java
- **AgentStreamEventEmitter 非 Clone**:存 `Arc<Emitter>`,fire 站点 `.as_deref()` 得 `&Emitter`,不克隆。✓
- **schema→stream 循环依赖**:已验证 stream 模块不反向依赖 schema/react_round_context,无循环。`react_round_context` 加 `use crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter` 安全。`agent_stream_event_emitter.rs` 引用 `agent_stream_event_session_support`(同模块),不触 schema ✓
- **java 帧嵌套 depth**:确认 `payload.data[0].data` 路径——DataFrame serde `#[serde(tag="type")]` 产 `{"type":"json","data":{...}}`,嵌套 eventMap 在 `data` key 下。对 TOOL_RESULT_TEXT_DELTA 等同理。
- **不动**:不改 ReactLoop/invoke_model_body/write_stream_chunk/emit_terminal_outcome 签名(零 signature 改动);不改 ControllerOutputChunk/OutputSchema/DataFrame serde(折叠方式不变);不改 demo 代码(BBP 只读)

## 不实现(deferred)
- BackgroundCompletionAsyncEventEmitter(demo 非 bg 场景)
- ReActAgentEvolve(零消费者,2b deferred)
- McpInputRespRail(b2 范围外)
