# A2aSdkAgentCardFactory 对标 rust 文件

## 背景 / 用户意图

`extensions/a2a/common/A2aSdkAgentCardFactory.java`（Java gold）目前**无独立 rust 文件**（能力散在 `a2a_agent_card_builder.rs::build_card_from_json` + `a2a_agent_card_adapter.rs`）。用户明确要求有对标的 rust 文件。

## 决策（已由用户确认）

1. **新建** `crates/openjiuwen-core/src/extension/a2a/common/a2a_sdk_agent_card_factory.rs`（对标 Java 位于 `extensions/a2a/common/`）。
2. **`agent_card_to_map` 镜像 Java wire shape**：顶层 `{name, description, version, url, preferred_transport, default_input_modes, default_output_modes, supported_interfaces:[{protocolBinding, url, protocolVersion}]}`。rust `a2a::AgentCard` 无 `url`/`preferredTransport` 顶层字段 → 从首个 `supported_interfaces[0]` 派生 `url` + 从 protocol_binding 派生 `preferred_transport`（"JSONRPC"）。

## Java gold 方法面（已核实）

```java
public static AgentCapabilities defaultCapabilities()
  // streaming=true, pushNotifications=false, extendedAgentCard=false
public static AgentCard buildJsonRpcCard(
    String name, String description, String version, String jsonRpcUrl,
    List<String> inputModes, List<String> outputModes,
    List<AgentSkill> skills, AgentCapabilities capabilities)
  // modes 空 → A2aConstants.DEFAULT_*；capabilities null → defaultCapabilities()
  // skills null → 空；supportedInterfaces=[AgentInterface("JSONRPC", jsonRpcUrl)]
  // 另设 .url(jsonRpcUrl) / .preferredTransport("JSONRPC")（SDK legacy，rust 无对应字段）
public static Map<String,Object> agentCardToMap(AgentCard card)
  // 顶层 snake_case + supported_interfaces 内部 camelCase（protocolBinding/url/protocolVersion）
```

## 现状核对（rust 侧既有能力）

- `a2a_agent_card_builder.rs::build_card_from_json`：从 JSON 建 `a2a::AgentCard`，已覆盖 server 卡路径（JNI nativeServe 活路径）。modes 已用 `DEFAULT_INPUT_MODES`（对齐 132f92d）；capabilities else 分支 `extended_agent_card: None`（卡里记「能力等价」）。
- `a2a_agent_card_adapter.rs::openjiuwen_agent_card_to_a2a`：openjiuwen AgentCard → A2A 卡（client 卡路径）。
- rust `a2a::AgentCard`：14 字段，`AgentInterface::new(url, binding)` 默认 protocol_version = a2a::VERSION("1.0") = Java DEFAULT_PROTOCOL_VERSION；`TransportProtocol = String` 可直接填 "JSONRPC"。
- rust `AgentCapabilities.extended_agent_card: Option<bool>` 带 `skip_serializing_if=is_none` → `Some(false)` 序列化出 `extendedAgentCard:false`，与 Java 一致。

## 实施步骤

### Step 1 — 新建 `common/a2a_sdk_agent_card_factory.rs`
三个 `pub fn` 镜像 Java：

- `pub fn default_capabilities() -> AgentCapabilities`
  - `streaming: Some(true)`、`push_notifications: Some(false)`、`extensions: None`、`extended_agent_card: Some(false)`
- `pub fn build_json_rpc_card(...) -> AgentCard`
  - 签名（镜像 Java 8 参）：
    ```rust
    pub fn build_json_rpc_card(
        name: String, description: String, version: String, json_rpc_url: String,
        input_modes: Vec<String>, output_modes: Vec<String>,
        skills: Vec<AgentSkill>, capabilities: Option<AgentCapabilities>,
    ) -> AgentCard
    ```
  - input_modes 空 → `DEFAULT_INPUT_MODES`；output_modes 空 → `DEFAULT_OUTPUT_MODES`；capabilities None → `default_capabilities()`
  - `supported_interfaces = vec![AgentInterface::new(json_rpc_url, TRANSPORT_PROTOCOL_JSONRPC)]`
  - 其余字段（provider/doc/icon/security/signatures）置 None/空
- `pub fn agent_card_to_map(card: &AgentCard) -> serde_json::Map<String, serde_json::Value>`
  - 顶层：name/description/version/url/preferred_transport/default_input_modes/default_output_modes
  - `url`：`card.supported_interfaces.first().map(url)` 缺省 `""`；`preferred_transport`：首个 protocol_binding 缺省 `"JSONRPC"`
  - `supported_interfaces`（非空时）：每项 `{protocolBinding, url, protocolVersion}`（camelCase，镜像 Java）
  - 保持插入序（serde_json::Map 天然有序）
- unit tests：default caps 字段、build 缺省 modes/caps/skills 回退、agent_card_to_map 与 Java wire 逐个 key 对比、空 skills/caps 的 map 输出

### Step 2 — 模块接线
- `common/mod.rs`：`pub mod a2a_sdk_agent_card_factory;`
- `extension/a2a/mod.rs`：`pub use common::a2a_sdk_agent_card_factory;`

### Step 3 — 让 `build_card_from_json` 复用 default_capabilities（低风险消除重复）
- `a2a_agent_card_builder.rs` capabilities else 分支改为调 `default_capabilities()`，使 `extended_agent_card` 从 None 变 `Some(false)`（与 Java 补 `extendedAgentCard:false` 一致；卡里「能力等价」升级为字段级对齐）。
- 保持 `build_card_from_json` 其余逻辑不变（它是 superset 解析入口，delegation 只取 capabilities 默认）。

### Step 4 — 验证
- `cargo build -p openjiuwen-core -p openjiuwen-jni`：0 error
- `cargo test -p openjiuwen-core -- extension::a2a::common::a2a_sdk_agent_card_factory --test-threads=1` 绿
- `cargo test -p openjiuwen-core -- --test-threads=1`：全量回归（既有 2688 应 +新增测试数）
- `cargo clippy -p openjiuwen-core`：无新 error（既有 lib.rs clippy error 与本改动无关，不处理）

## 风险 / 边界

- `agent_card_to_map` 的 `url`/`preferred_transport` 是**派生值**（rust AgentCard 无 legacy 字段），语义上镜像 Java（build 时 url=jsonRpcUrl, preferred="JSONRPC"）。有 supported_interfaces 时派生正确。
- `build_card_from_json` 的 capabilities 默认改动会让 rust server 卡 wire 多出 `extendedAgentCard:false` —— 与 Java gold `defaultCapabilities()` 一致，属对齐而非回归。
- 不动 BBP / openjiuwen-extension（gold 基准不动）。
- 不动 `echo_agent_card`（demo，保持 None 语义；如需一致可后续统一）。