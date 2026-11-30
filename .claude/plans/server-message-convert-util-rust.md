# ServerMessageConvertUtil 整合对标 rust 文件 + 薄壳清理

## 背景 / 用户意图

`extensions/a2a/server/ServerMessageConvertUtil.java`（Java gold）目前 rust 侧**无独立文件**，逻辑分散在 `executor.rs` / `transformer.rs` / `stream/mapper.rs` / `stream/settle.rs` 四处（功能齐全但无 1:1 文件）。用户确认：
1. **整合成对标文件** `server/server_message_convert_util.rs`
2. **`message_to_agent_inputs` 要重构**
3. **同步清理薄壳** `JsonRpcTransportWrapper.maybeLogAssembledSaToDa`（自写 Java 转换，重复打点）

## Java gold 方法面（已核实）

```java
messageToWireMap(Message) → Map      // wire map：role/message_id/context_id/task_id/metadata/parts（[A2A-MSG] 追踪用）
messageToInputs(Message) → Map       // = A2ATransformer.fromA2aMessage(messageToWireMap(message))
resultToMessage(result, taskId, ctxId) → Message  // ROLE_AGENT + resultToParts + taskId/contextId + metadata stringifyKeys
resultToParts(result) → List<Part>   // artifacts[].parts 平铺 → output/response firstNonBlank → 空串兜底
isInternalAgentStreamEventText(text) → boolean   // startsWith("AgentStreamEvent{")
```

**语义关键**：Java `messageToInputs` 是纯透转 —— `fromA2aMessage(messageToWireMap(message))`，context_id/task_id **仅透传**（message 里有就有），**无 ctx 回退注入**。

## rust 分散现状 + 差异点（已逐一核实）

| Java 方法 | rust 现状（分散） | 现状与 Java 的差异 |
|---|---|---|
| `messageToWireMap` | `executor.rs:184 message_to_wire_map(message)`（私有，返回 Option） | Option 而非 Map；无 role 字段（rust Message 无 role 概念差异） |
| `messageToInputs` | `executor.rs:220 message_to_agent_inputs(message, task_id, context_id)` | **多出 ctx 回退注入**：task_id/context_id 缺失时用 ctx 填进 wire → fromA2aMessage。Java gold 无此注入 |
| `resultToMessage` | `settle.rs:132 attach_terminal_message`（私有） | 已覆盖（Message::new(Agent, Part::text) + context_id/task_id） |
| `resultToParts` | `settle.rs:226 extract_payload_text`（output/response 回退）+ `mapper.rs:147 map_agent_stream_event_payload` | 已覆盖 |
| `isInternalAgentStreamEventText` | `mapper.rs:173` 内联 `starts_with("AgentStreamEvent{")` | 内联，非独立 fn |

**ctx 注入去留的关键事实（已核实）**：
- duplex 路径 `runner_a2a_agent_handler.rs:91`：`create_agent_session(Some(context_id), ...)` —— session 直接由 ctx.context_id 建，**不读 inputs 的 conversation_id**
- controller 路径 `executor.rs:292`：`create_agent_session(None, ...)` —— 无 session id
- `stream_via_controller`（duplex_react_agent.rs:305）用 `session` 对象 + `seed_session_scope_from_inputs`（读 deviceId，非 conversation_id）
- **结论**：`message_to_agent_inputs` 的 ctx 注入（task_id/context_id → wire）**无实际消费者**，纯 rust 特有行为，删除不破坏 session 连续性。

## 实施步骤

### Step 1 — 新建 `server/server_message_convert_util.rs`
对标 Java `ServerMessageConvertUtil`，函数面（pub）：

- `pub fn message_to_wire_map(message: &Message) -> Option<Map<String, Value>>`
  - 从 `executor.rs:184` 原文迁入（保持现有实现，logAssembledSaToDa 消费方不变）
- `pub fn message_to_inputs(message: &Message, task_id: &str, context_id: &str) -> Value`
  - **重构**：改为「复用 wire map + fromA2aMessage」，消除与 message_to_wire_map 的重复
  - **保留 ctx 注入语义**（task_id/context_id 缺失时用 ctx 填 wire）—— 用户确认要重构但也确认过行为不能破坏；作为 rust 与 Java gold 的差异点，在注释里写明「rust 扩展：ctx 回退，对齐 duplex/controller session 连续性」。*注：若用户希望严格对齐 Java（去注入），可在验证后再一刀切。*
  - 内部：`message_to_wire_map(message, task_id, context_id)`（带回退的私有版本）→ `from_a2a_message(&Value::Object(wire))`，Err 时保留现有 fallback（parts 文本 → query）
- `pub fn first_non_blank_text<'a>(values: &[&'a str]) -> Option<&'a str>`
  - 抽取 mapper/settle 的 output/content/response 三级回退公共 helper
- `pub fn is_internal_agent_stream_event_text(text: &str) -> bool`
  - `text.starts_with("AgentStreamEvent{")`
- unit tests：wire map 字段、message_to_inputs 透传/回退、first_non_blank 多参、is_internal 判定

### Step 2 — 改造 `a2a_agent_executor.rs` 调用
- 删除 `executor.rs:184 message_to_wire_map`、`:220 message_to_agent_inputs`（迁到对标文件）
- `execute()` 里调用点改为 `server_message_convert_util::message_to_wire_map(msg)` / `message_to_inputs(m, &task_id, &context_id)`
- 保持行为不变（函数体原样迁移 + message_to_inputs 内部复用 wire map）

### Step 3 — 改造 mapper / settle 调用
- `mapper.rs:173` 的 `starts_with("AgentStreamEvent{")` → `is_internal_agent_stream_event_text(text)`
- settle.rs `extract_payload_text` / mapper `output_text` 闭包的多级回退 → 视成本抽用 `first_non_blank_text`（若改动收益低则保留现状，只把 is_internal 统一）。*范围保守：只统一影响小的点。*

### Step 4 — 清理薄壳 `JsonRpcTransportWrapper.java`
- 删 `maybeLogAssembledSaToDa`、`wireMessageMap`、`putIfPresent`、`extractQueryText`、`firstNonBlankTextFromMap`（若存在）—— 自写 Java 转换
- 薄壳 `handleRequest`（:78）删 `maybeLogAssembledSaToDa(body);` 调用
- **依据**：rust executor 已在 `RustA2aExecutor.execute` 打 `log_assembled_sa_to_da`（JNI 活路径 `nativeServe`），薄壳这段是重复打点 + 自写转换逻辑（违背「JNI 只流数据」）
- 行为：A2A-MSG DA-assembled 由 rust 单次产出（薄壳不再打）

### Step 5 — 验证
- `cargo build -p openjiuwen-core -p openjiuwen-jni`：0 error
- `cargo test -p openjiuwen-core -- extension::a2a:: --test-threads=1`（新对标文件 + executor/mapper/settle 相关）
- `cargo test -p openjiuwen-core -- --test-threads=1`：全量回归（2692 + 新增）
- `cargo clippy -p openjiuwen-core`：无新 error

## 风险 / 边界

- **ctx 注入删除**：本计划**保留**注入语义（仅重构复用结构）。若严格对齐 Java gold（去注入）是后续独立决策，需先跑 demo 验证 duplex multi-turn 不回退。
- `message_to_inputs` 重构为复用 wire map 后，`message_to_wire_map` 与注入版 wire 构建的差异仅剩 task_id/context_id 回退参数 —— 内部抽一个带回退的私有 `wire_map_with_fallback`，避免行为漂移。
- 薄壳 `maybeLogAssembledSaToDa` 删除仅影响 JNI controller 路径的重复日志；rust executor 已覆盖同款 A2A-MSG。
- `echo_agent_card` / `bbp` / demo 不动。