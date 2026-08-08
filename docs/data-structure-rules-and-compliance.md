# 41 数据结构规则符合性总览（2026-08-08）

> 快照日期：2026-08-08 · 基于规则 1-5（本会话定稿版）+ 当时代码状态
> 原则一句话：**gold 是权威参考（不可改），rust JNI 字段名对齐 gold（camelCase），rust core 字段名是 gold 的 snake 形式，wire 契约走 snake_case（对外协议字段除外），Rust 侧不用为别的语言改。**

## 一、规则 1-5

**规则 1：JAVA gold 不直连 rust 的 *.rs**
gold（`Jiuwen-BBP/openjiuwen_src` + `openjiuwen_extension`）只是参考，实际过桥永远走 JNI 信封。

**规则 2：gold 代码不能改**

**规则 3：rust JNI 字段名 = gold 字段名**
两边都是 .java，保持一致，都是 camelCase。

**规则 4：rust core 字段名 = snake_case(gold 字段名)——保持对应**
像 `type` 这种关键字除外（用 `type_` 或者 `event_type` 等非关键字 + serde rename）。

**规则 5：rust core ↔ rust JNI 过桥时采用 snake_case——对外协议字段除外**
如 MCP 协议键 `requestedSchema`、A2A 输入键 `sessionId` 等，保持协议规定的字段名，不强制 snake。

**三层各管各的**：
- 规则 3 管 rust JNI 字段名（= gold camelCase）
- 规则 4 管 rust core 字段名（= snake(gold)，关键字可语义化改名）
- 规则 5 管过桥 wire 键（内部契约强制 snake，协议字段豁免）

## 二、41 个数据结构符合情况

### ✅ 完全符合（无豁免，字段名 + wire 键全对齐）— 29 个

PendingRemoteView、McpServerConfig、McpToolCard、McpTaskToolCard、ToolCard、AgentCard、DuplexGatedToolKeys、McpTaskStatusMessages、MatchContext、MatchResult、Task、UserMessage、SystemMessage、ToolMessage、ToolCallInputs、ModelRequestConfig、ReActAgentConfig、SyntheticTaContent、BackgroundDelegationCompletionPayload、DuplexControllerConfig、Result、ToolCallInputsWithMeta、EventType、StreamMode、AgentStreamEventType、RunnerConfig、TagMatchStrategy、ReactRuntimeConfig、BaseMessage

> 注：McpToolCard 的 `input_params` 经实证（jshell 跑 SNAKE_CASE 序列化）确认 Java 侧发 `input_params`（snake），wire 键 = rust 字段名，无 rename。
>
> 注：ControllerOutput / ControllerOutputPayload / ControllerOutputChunk / DataFrame 不在本类——它们带 `type_` 字段，归规则 4 豁免（见下）。
>
> 注：ReactRuntimeConfig 的 `in_flight_placeholder_formatter` 是 trait object（内部依赖注入，不过桥无 wire 键）；BaseMessage 的 `tool_call_id`/`tool_calls`/`reasoning_content` 是 gold 子类字段的继承平铺（对应 `ToolMessage.toolCallId`、`AssistantMessage.toolCalls`/`reasoningContent`，有真实消费且 wire 匹配）——均无 wire 影响，归本类。

### ✅ 符合（规则 4 豁免——关键字改名，共 8 个）

**为什么豁免**：`type` 是 **Rust 语言关键字**，不能用作字段名（`error: expected identifier, found keyword 'type'`，编译不过）。rust core 字段名 = snake(gold) 遇到 gold 的 `type` 字段时只能换非关键字名。

**不豁免的后果**（两个层面）：
1. **硬用 `type` 作字段名** → 编译错误，整个 crate 无法构建
2. **只改字段名、不保住 wire 键** → serde 默认序列化键 = 字段名（如 `type_`），Java 侧按 gold 契约读 `type` 键 → 解析不到 → 过桥断（如 ControllerStreamHydrator 读 `map.get("type")` 落空）

所以豁免 = 字段名用非关键字（`type_` 机械改法 或 `event_type` 语义化改名），**wire 键必须保持 gold 的 `type`**（serde rename 或手写 map 达成）。字段名形式灵活，wire 契约不动。

| 类型 | 字段 | wire 键 | 豁免形式 |
|---|---|---|---|
| ToolCall | `type_` | `type`（serde rename）| 关键字 → type_（gold 字段 `type`，值 "function"）|
| OutputSchema | `type_` | `type`（serde rename）| 同上 |
| ControllerOutput | `type_` | `type`（serde rename）| 同上 |
| ControllerOutputChunk | `type_` | `type`（serde rename）| 同上 |
| ControllerOutputPayload | `type_` | `type`（serde rename）| 同上 |
| ToolInfo | `type_` | `type`（serde rename）| 同上 |
| DataFrame | —（枚举变体 Text/File/Json）| `type`（serde tag）| 多态 tag 用协议惯例键 `type`（`{"type":"text",...}`），变体名不是字段名 |
| AgentStreamEvent | `event_type` | `type`（to_map 手写）| 关键字 → 语义名：字段类型是 `AgentStreamEventType`，`event_type` 比 `type_` 语义更清晰；wire 键 `type` 由手写 map 保证（规则 4 更新后明确允许语义名）|

### ✅ 符合（规则 5 豁免——对外协议字段，共 1 个）

**为什么豁免**：`requestedSchema` 是 **MCP（Model Context Protocol）协议规定的字段名**——`elicitation/create` JSON-RPC 方法的 params schema 里就叫 `requestedSchema`（camelCase）。MCP 是 Anthropic 主导的开放协议，字段名由协议规范定义，不是项目内部约定。

**不豁免的后果**：
1. **与 MCP 对端无法互操作**：rust 构造 `elicitation/create` 请求发给 MCP server 时，server 按协议找 `requestedSchema` 字段——改成 `requested_schema` 后 server 找不到 → 请求失败/行为异常
2. **Java 侧协议解析断**：`McpTaskRpcSteps.java:124` 按协议读 `params.get("requestedSchema")`，键名改了解析落空
3. **生态不兼容**：任何按 MCP 规范实现的 server/client（其他厂商）都按协议键工作，自创键名 = 方言，脱离协议生态

**类比**：HTTP header `Content-Type`、JSON-RPC 的 `jsonrpc` 字段——协议键不能按内部命名规范改动。

**边界**：豁免只限"协议规定的字段名"。项目自有的 wire 键不豁免——`sa_session_id` 不是协议键（gold 字段 `saSessionId` 的内部约定），已改 snake ✓。

| 类型 | 字段 | 豁免形式 |
|---|---|---|
| McpAsyncTaskProgressPayload | `requestedSchema`（to_notify_map）| MCP elicitation 协议键（协议规定字段名）|

（McpAsyncTaskProgressPayload 其余字段名 ✓ 全部 snake(gold)，`sa_session_id` 已改 snake ✓）

### 🟡 保持现状的特别判定（1 个）

- **ContextEngineConfig** `enable_tiktoken_counter`：gold 用 `@JsonProperty("enable_tiktoken_counter")` 定键，rust 字段名 = gold wire 键（gold 字段名 `isTiktokenCounterEnabled` ≠ gold wire 键的特例）。rust 以 gold 的 wire 键为字段名，过桥匹配，保持现状。

### ⚪ rust 死字段，可留可删（2 个类型，4 个字段）

- **AssistantMessage**：多 `prompt_token_ids`/`completion_token_ids`/`logprobs`（vLLM 风格 token 统计预留，构造恒 `None`、无任何代码读取）
- **ModelCallInputs**：多 `model_context`（构造恒 `None`、无任何代码读取）

## 三、规则豁免对象小结

- **规则 4 豁免是为 8 个类型开的**：7 个 `type_`（ToolCall/OutputSchema/ControllerOutput/ControllerOutputChunk/ControllerOutputPayload/ToolInfo/DataFrame）+ 1 个 `event_type`（AgentStreamEvent）
- **规则 5 豁免是为 1 个类型开的**：`requestedSchema`（McpAsyncTaskProgressPayload，MCP 协议键；A2A 输入键 `sessionId` 同属协议字段，但不在 41 类型内）

